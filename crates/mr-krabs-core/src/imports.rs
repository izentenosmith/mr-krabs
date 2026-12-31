//! Importing statements (M5): formats, the review, commit and undo.
//! The commands from `import_stage` on answer `NOT_IMPLEMENTED` until their slice lands (REQ-500).

use std::cmp::Reverse;
use std::collections::HashMap;

use mrk_domain::category::normalize_name;
use mrk_import::statement::{
    CellIssue, Field, Head, IssueCode, MappingDraft, Statement, StatementRow,
};
use mrk_money::Currency;
use mrk_store::ImportProfileRow;

use crate::FieldReason;
use crate::api::{
    ColumnMapping, ImportAccountSetInput, ImportBatchDto, ImportCategoryResolveInput,
    ImportCommitDto, ImportDetectDto, ImportDetectInput, ImportField, ImportIssueCode,
    ImportIssueDto, ImportKind, ImportPreviewDto, ImportPreviewInput, ImportPreviewLineDto,
    ImportPreviewRowDto, ImportProfileDto, ImportProfileSaveInput, ImportRowDto,
    ImportRowsChangeDto, ImportRowsQuery, ImportRowsShareInput, ImportRowsUpdateInput,
    ImportStageInput, ImportStep, ImportUndoDto, ImportUndoInput, ImportUndoPreviewDto, Page,
    UnknownCategoryDto,
};
use crate::import_checks::checks_dto;
use crate::import_read::{
    ImportFile, check_mapping, draft_dto, draft_of, no_format, open_import_file, stored_layout,
    stored_mapping,
};
use crate::support::{Fields, check_id, command, field_error, from_wire};
use crate::transactions::signed;
use crate::{ApiError, App, ErrorCode, ImportControl, ImportRun};

/// How many lines the preview shows after the titles (DEC-534).
const PREVIEW_LINES: u32 = 20;

/// The last import with each format, by its id.
type Uses = HashMap<String, Use>;

struct Use {
    /// The more recent, the higher.
    order: usize,
    /// While it is live and not archived.
    account_id: Option<String>,
}

/// Where this Mac keeps the account last chosen for a PDF layout, whatever happens to its reviews
/// (DEC-549, DEC-550).
pub(crate) fn last_account_key(profile_id: &str) -> String {
    format!("import_last_account.{profile_id}")
}

impl App {
    pub(crate) fn household_currency(&self) -> Result<Currency, ApiError> {
        built_in(&self.household_row()?.base_currency_code)
    }

    fn last_uses(&self) -> Result<Uses, ApiError> {
        let accounts = self.store.accounts()?;
        let is_open = |id: &String| accounts.iter().any(|a| a.id == *id && !a.is_archived);
        let uses = self.store.import_profile_uses()?.into_iter().enumerate();
        // The oldest come first, so the last one stays.
        let mut uses: Uses = uses
            .map(|(order, used)| {
                let account_id = used.account_id.filter(is_open);
                (used.profile_id, Use { order, account_id })
            })
            .collect();
        for format in self.store.import_profiles()? {
            if stored_layout(&format).is_some()
                && let Some(id) = self.store.local_setting(&last_account_key(&format.id))?
            {
                let used = uses.entry(format.id).or_insert(Use {
                    order: 0,
                    account_id: None,
                });
                used.account_id = Some(id).filter(is_open);
            }
        }
        Ok(uses)
    }

    /// The saved formats this file is in, the last one used first and the unused by name.
    fn formats_that_fit(
        &self,
        file: &ImportFile,
        run: &ImportRun,
    ) -> Result<Vec<ImportProfileDto>, ApiError> {
        let used = self.last_uses()?;
        let mut rows = self.store.import_profiles()?;
        rows.sort_by_cached_key(|p| {
            let last = used.get(&p.id).map(|u| u.order);
            (Reverse(last), normalize_name(&p.name))
        });
        let mut fits = Vec::new();
        for row in &rows {
            // Each may read another sheet of the file.
            run.advance(0)?;
            let mapping = file.recognise(row);
            let is_its_layout = file.layout().is_some() && file.layout() == stored_layout(row);
            if mapping.is_some() || is_its_layout {
                fits.extend(profile_dto(row, mapping, &used));
            }
        }
        Ok(fits)
    }
}

pub(crate) fn check_currency(file: &ImportFile, currency: Currency) -> Result<(), ApiError> {
    if file.layout().is_none() || currency == Currency::CLP {
        return Ok(());
    }
    let message = "a PDF's amounts are pesos";
    let code = ErrorCode::CurrencyMismatch;
    Err(field_error(
        code,
        "accountId",
        FieldReason::CurrencyMismatch,
        message,
    ))
}

pub(crate) fn built_in(code: &str) -> Result<Currency, ApiError> {
    Currency::built_in(code).ok_or_else(|| ApiError::internal("a stored currency is unknown"))
}

/// `None` for one that this version can't read (its columns are missing).
fn profile_dto(
    row: &ImportProfileRow,
    mapping: Option<ColumnMapping>,
    used: &Uses,
) -> Option<ImportProfileDto> {
    let kind = match row.parser_kind.as_str() {
        "mapping" if mapping.is_some() => ImportKind::Statement,
        "builtin" if stored_layout(row).is_some() => ImportKind::Statement,
        "workbook" => ImportKind::Workbook,
        _ => return None,
    };
    Some(ImportProfileDto {
        id: row.id.clone(),
        name: row.name.clone(),
        scope: from_wire(&row.scope).ok()?,
        kind,
        mapping,
        last_account_id: used.get(&row.id).and_then(|u| u.account_id.clone()),
    })
}

fn preview_of(
    file: &ImportFile,
    mapping: &MappingDraft,
    currency: Currency,
) -> Result<Head, ApiError> {
    let last = mapping.header_row.saturating_add(PREVIEW_LINES);
    file.head(mapping, currency, last)
}

fn preview_dto(head: Head) -> Result<ImportPreviewDto, ApiError> {
    let line = |(line, cells)| ImportPreviewLineDto { line, cells };
    Ok(ImportPreviewDto {
        columns: head.titles,
        lines: head.lines.into_iter().map(line).collect(),
        rows: head
            .rows
            .into_iter()
            .map(preview_row_dto)
            .collect::<Result<_, _>>()?,
        checks: Some(Vec::new()),
    })
}

/// The first movements of a PDF, and its sums: it has no columns or lines to show.
fn pdf_preview_dto(statement: Statement) -> Result<ImportPreviewDto, ApiError> {
    let checks = checks_dto(&statement.totals, Currency::CLP.code);
    let rows = statement.rows.into_iter().take(PREVIEW_LINES as usize);
    Ok(ImportPreviewDto {
        columns: Vec::new(),
        lines: Vec::new(),
        rows: rows.map(preview_row_dto).collect::<Result<_, _>>()?,
        checks,
    })
}

fn preview_row_dto(row: StatementRow) -> Result<ImportPreviewRowDto, ApiError> {
    let is_skipped = row.is_skipped || row.is_zero();
    Ok(ImportPreviewRowDto {
        line: row.line,
        date: row.date.map(|d| d.to_string()),
        description: row.description,
        amount: row.amount.map(signed).transpose()?,
        category: row.category,
        issues: row.issues.into_iter().map(issue_dto).collect(),
        is_skipped,
    })
}

pub(crate) fn issue_dto(issue: CellIssue) -> ImportIssueDto {
    ImportIssueDto {
        code: match issue.code {
            IssueCode::DateUnreadable => ImportIssueCode::DateUnreadable,
            IssueCode::DateMissing => ImportIssueCode::DateMissing,
            IssueCode::AmountUnreadable => ImportIssueCode::AmountUnreadable,
            IssueCode::AmountMissing => ImportIssueCode::AmountMissing,
            IssueCode::BothAmounts => ImportIssueCode::BothAmounts,
            IssueCode::FormulaNoResult => ImportIssueCode::FormulaNoResult,
            IssueCode::InstallmentUnreadable => ImportIssueCode::InstallmentUnreadable,
            IssueCode::OtherTable => ImportIssueCode::OtherTable,
        },
        field: match issue.field {
            Field::Date => ImportField::Date,
            Field::Description => ImportField::Description,
            Field::Amount => ImportField::Amount,
            Field::Installment => ImportField::Installment,
            Field::Category => ImportField::Category,
        },
        cell: issue.cell,
        is_charge: issue.is_charge,
        is_corrected: false,
    }
}

impl App {
    /// The progress and cancel of this app's imports, for the shells to keep beside it: they
    /// answer without waiting for the app (N-502).
    pub fn import_control(&self) -> ImportControl {
        self.imports.clone()
    }

    /// Reads a file and says what it is, without keeping anything.
    pub fn import_detect(&self, input: ImportDetectInput) -> Result<ImportDetectDto, ApiError> {
        command("import_detect", || {
            let run = self.imports.begin(ImportStep::Reading, None);
            let detected = self.detect(&input, &run);
            // Before any reason: a cancel that was accepted ends as one.
            run.finish()?;
            detected
        })
    }

    fn detect(
        &self,
        input: &ImportDetectInput,
        run: &ImportRun,
    ) -> Result<ImportDetectDto, ApiError> {
        let file = open_import_file(&input.path, input.password.as_ref())?;
        run.advance(0)?;
        let months = file.month_sheets()?;
        let is_workbook = months.is_some();
        let open_batch_id = self.store.open_import_of(file.sha256(), is_workbook)?;
        if let Some(months) = months {
            return Ok(ImportDetectDto {
                file_name: file.file_name().to_owned(),
                kind: ImportKind::Workbook,
                format: file.format(),
                sheets: file.sheets().to_vec(),
                mapping: None,
                preview: ImportPreviewDto {
                    columns: Vec::new(),
                    lines: Vec::new(),
                    rows: Vec::new(),
                    checks: Some(Vec::new()),
                },
                profiles: Vec::new(),
                year: months.year.and_then(|y| u16::try_from(y).ok()),
                open_batch_id,
            });
        }
        let (mapping, preview) = if file.layout().is_some() {
            let statement = file.read_pdf(&mut |rows| run.advance(rows))?;
            (None, pdf_preview_dto(statement)?)
        } else {
            // Without a date anywhere, no columns would give a row.
            let suggested = file.suggest().filter(|s| s.date.is_some());
            let mapping = suggested.ok_or_else(|| file.without_dates())?;
            let head = preview_of(&file, &mapping, self.household_currency()?)?;
            (Some(draft_dto(file.format(), mapping)), preview_dto(head)?)
        };
        let profiles = self.formats_that_fit(&file, run)?;
        Ok(ImportDetectDto {
            file_name: file.file_name().to_owned(),
            kind: ImportKind::Statement,
            format: file.format(),
            sheets: file.sheets().to_vec(),
            mapping,
            preview,
            profiles,
            year: None,
            open_batch_id,
        })
    }

    /// Reads the file again with a changed mapping.
    pub fn import_preview(&self, input: ImportPreviewInput) -> Result<ImportPreviewDto, ApiError> {
        command("import_preview", || {
            let file = open_import_file(&input.path, input.password.as_ref())?;
            if file.layout().is_some() {
                if input.mapping.is_some() {
                    let message = "a PDF has no columns to choose";
                    let code = ErrorCode::Validation;
                    return Err(field_error(
                        code,
                        "mapping",
                        FieldReason::NotAllowed,
                        message,
                    ));
                }
                if let Some(currency) = self.currency_of(&input)? {
                    check_currency(&file, currency)?;
                }
                return pdf_preview_dto(file.read_pdf(&mut |_| Ok(()))?);
            }
            let mapping = input.mapping.as_ref().ok_or_else(|| {
                let message = "the file needs its columns";
                field_error(
                    ErrorCode::Validation,
                    "mapping",
                    FieldReason::Required,
                    message,
                )
            })?;
            if file.format() != mapping.format {
                let message = "the file has another format";
                let field = "mapping.format";
                return Err(field_error(
                    ErrorCode::Validation,
                    field,
                    FieldReason::NotAllowed,
                    message,
                ));
            }
            let currency = match self.currency_of(&input)? {
                None => self.household_currency()?,
                Some(currency) => currency,
            };
            let head = preview_of(&file, &draft_of(mapping), currency)?;
            preview_dto(head)
        })
    }

    /// Of the account the file is for, when it is known.
    fn currency_of(&self, input: &ImportPreviewInput) -> Result<Option<Currency>, ApiError> {
        let Some(id) = &input.account_id else {
            return Ok(None);
        };
        check_id(id)?;
        let account = self.store.account(id)?;
        let account = account
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no account {id}")))?;
        built_in(&account.currency_code).map(Some)
    }

    /// The saved formats, by name.
    pub fn import_profile_list(&self) -> Result<Vec<ImportProfileDto>, ApiError> {
        command("import_profile_list", || {
            let used = self.last_uses()?;
            let mut rows = self.store.import_profiles()?;
            rows.sort_by_cached_key(|p| normalize_name(&p.name));
            Ok(rows
                .iter()
                .filter_map(|p| profile_dto(p, stored_mapping(p), &used))
                .collect())
        })
    }

    /// Creates or edits a saved format.
    pub fn import_profile_save(
        &mut self,
        input: ImportProfileSaveInput,
    ) -> Result<ImportProfileDto, ApiError> {
        command("import_profile_save", || {
            let used = self.last_uses()?;
            let saved = match &input.id {
                Some(id) => {
                    let saved = self.live_profile(id)?;
                    // A later version of the app may have saved it: it isn't listed or changed.
                    if profile_dto(&saved, stored_mapping(&saved), &used).is_none() {
                        return Err(no_format(id));
                    }
                    Some(saved)
                }
                None => None,
            };
            let mut f = Fields::default();
            let is_new = saved.is_none();
            let has_columns = saved.as_ref().is_none_or(|p| p.parser_kind == "mapping");
            let mut row = self.new_profile(&mut f, saved, &input.name, input.scope)?;
            match (&input.mapping, &input.path) {
                (None, path) if input.id.is_none() || path.is_some() => {
                    f.add("mapping", FieldReason::Required)
                }
                (Some(_), None) => f.add("path", FieldReason::Required),
                _ => {}
            }
            match &input.mapping {
                Some(mapping) if has_columns => check_mapping(&mut f, mapping),
                Some(_) => f.add("mapping", FieldReason::NotAllowed),
                None => {}
            }
            f.finish()?;
            if let Some((mapping, path)) = input.mapping.as_ref().zip(input.path.as_ref()) {
                row = open_import_file(path, None)?.with_columns(row, mapping)?;
            }
            // Before writing: one that can't be read back is not kept.
            let dto = profile_dto(&row, stored_mapping(&row), &used)
                .ok_or_else(|| ApiError::internal("a format that can't be read back"))?;
            self.store.write(|w| match is_new {
                true => w.insert_import_profile(&row),
                false => w.update_import_profile(&row),
            })?;
            Ok(dto)
        })
    }

    /// Deletes a saved format; its imports stay.
    pub fn import_profile_delete(&mut self, id: String) -> Result<(), ApiError> {
        command("import_profile_delete", || {
            let row = self.live_profile(&id)?;
            self.store.write(|w| w.delete_import_profile(&row))?;
            Ok(())
        })
    }

    /// Reads a statement into a review.
    pub fn import_stage(&mut self, input: ImportStageInput) -> Result<ImportBatchDto, ApiError> {
        command("import_stage", || self.stage(&input))
    }

    /// Every import, newest first, without its closing balance or warnings.
    pub fn import_list(&self) -> Result<Vec<ImportBatchDto>, ApiError> {
        command("import_list", || self.import_batch_dtos())
    }

    /// One import, with its warnings and closing balance.
    pub fn import_get(&self, id: String) -> Result<ImportBatchDto, ApiError> {
        command("import_get", || self.import_batch_dto(&id))
    }

    /// Changes a review's account and prepares its rows again.
    pub fn import_account_set(
        &mut self,
        input: ImportAccountSetInput,
    ) -> Result<ImportBatchDto, ApiError> {
        command("import_account_set", || self.move_review(&input))
    }

    /// A page of a review's rows.
    pub fn import_rows(&self, query: ImportRowsQuery) -> Result<Page<ImportRowDto>, ApiError> {
        command("import_rows", || self.review_page(&query))
    }

    /// Changes rows of a review.
    pub fn import_rows_update(
        &mut self,
        input: ImportRowsUpdateInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        command("import_rows_update", || self.update_rows(&input))
    }

    /// Shares rows of a review, or stops sharing them.
    pub fn import_rows_share(
        &mut self,
        input: ImportRowsShareInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        command("import_rows_share", || self.share_rows(&input))
    }

    /// The file's category names that mean nothing yet.
    pub fn import_unknown_categories(
        &self,
        id: String,
    ) -> Result<Vec<UnknownCategoryDto>, ApiError> {
        command("import_unknown_categories", || self.unknown_categories(&id))
    }

    /// Says what one of the file's names means, and remembers it.
    pub fn import_category_resolve(
        &mut self,
        input: ImportCategoryResolveInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        command("import_category_resolve", || self.resolve_category(&input))
    }

    /// Discards a review.
    pub fn import_discard(&mut self, id: String) -> Result<(), ApiError> {
        command("import_discard", || self.discard_review(&id))
    }

    /// Writes a review's rows, all or none.
    pub fn import_commit(&mut self, id: String) -> Result<ImportCommitDto, ApiError> {
        command("import_commit", || {
            // Its opening balances are not written yet (REQ-514).
            if self.open_review(&id)?.workbook_year.is_some() {
                return Err(ApiError::not_implemented("import_commit of a workbook"));
            }
            self.commit_review(&id)
        })
    }

    /// What undoing an import would do.
    pub fn import_undo_preview(&self, id: String) -> Result<ImportUndoPreviewDto, ApiError> {
        command("import_undo_preview", || self.undo_preview(&id))
    }

    /// Undoes an import, if its preview still holds.
    pub fn import_undo(&mut self, input: ImportUndoInput) -> Result<ImportUndoDto, ApiError> {
        command("import_undo", || self.undo_import(&input))
    }
}
