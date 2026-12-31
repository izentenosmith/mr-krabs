//! The household's yearly workbook (REQ-514, DEC-559): its headings, preparing its review, and the
//! page that says what each label is, which months come in and which account they go to.
//! `import_opening` has what it does to the balances. The review itself is a statement's.

use std::collections::{HashMap, HashSet};

use mrk_domain::normalize_name;
use mrk_import::statement::{
    HeadingAnswer, HeadingAnswers, Refusal, SheetPart, Workbook, recorded_description,
};
use mrk_money::{Currency, Money};
use mrk_store::{
    AccountRow, CategoryRow, ImportBatchRow, ImportLabelRow, ImportMonthRow, ImportProfileRow,
    ImportRowRow, Write,
};

use crate::FieldReason;
use crate::api::{
    ImportHeadingAnswer, ImportHeadingAnswerInput, ImportHeadingDto, ImportKind, ImportLabelDto,
    ImportLabelInput, ImportLabelKind, ImportMonthDto, ImportMonthInput, ImportSheetPart,
    ImportStatus, ImportStep, ImportUnusedNameDto, ImportWorkbookDto, ImportWorkbookHeadingsDto,
    ImportWorkbookHeadingsInput, ImportWorkbookStageInput, ImportWorkbookUpdateInput, Locale,
    MoneyDto, ShareScope, Visibility,
};
use crate::import_edit::refused as not_taken;
use crate::import_places::{
    LabelKey, Places, SheetCell, key_of, key_of_input, key_of_row, kind_of, part_of,
};
use crate::import_read::{
    HEADINGS_MISSING, ImportFile, YEAR_EMPTY, free_name, open_import_file, refused,
};
use crate::import_review::new_row;
use crate::import_review_read::show_all;
use crate::imports::issue_dto;
use crate::rules::Categories;
use crate::support::{command, field_error, from_wire, new_id, wire};
use crate::{ApiError, App, ErrorCode, ImportRun};

/// The most that all its amounts can add up to, so that no sum of them is too large.
const MAX_TOTAL: i128 = 1 << 60;
const EXTRACTOR: &str = "workbook";

/// What a review of the workbook keeps besides its rows.
struct Prepared {
    labels: Vec<ImportLabelRow>,
    months: Vec<ImportMonthRow>,
}

/// What a label can go to.
struct Targets {
    categories: Categories,
    accounts: HashMap<String, AccountRow>,
    /// Of `accounts`, those that a label can go to: not archived, nor only their owner's to correct.
    usable: HashSet<String>,
}

impl Targets {
    /// Whether the label still needs the user, whatever its rows.
    fn is_open(&self, label: &ImportLabelRow) -> Result<bool, ApiError> {
        let is_usable = |id: &String| self.categories.refusal(id).is_none();
        Ok(match kind_of(label)? {
            None => true,
            Some(ImportLabelKind::Skip) => false,
            Some(ImportLabelKind::Expense | ImportLabelKind::Income) => {
                let account = label.account_id.as_ref();
                !label.category_id.as_ref().is_some_and(is_usable)
                    || account.is_some_and(|id| !self.usable.contains(id))
            }
        })
    }
}

/// Of the format of a workbook with this default account.
fn starting_scope(default_account: Option<&AccountRow>) -> String {
    let household = wire(ShareScope::Household);
    match default_account.is_some_and(|a| a.scope == household) {
        true => household,
        false => wire(ShareScope::Device),
    }
}

pub(crate) fn is_shared(account: Option<&AccountRow>) -> bool {
    account.is_some_and(|a| a.visibility == wire(Visibility::SharedFull))
}

/// Whether a format with this scope keeps what a label means: not "No importar", nor without its
/// part of the sheet, nor, for the household, when any of its rows is in a transaction with an
/// account that the household doesn't see whole (DEC-509).
pub(crate) fn is_remembered(
    label: &ImportLabelRow,
    scope: &str,
    is_shared: bool,
) -> Result<bool, ApiError> {
    Ok(!label.sheet_part.is_empty()
        && kind_of(label)? != Some(ImportLabelKind::Skip)
        && (scope != wire(ShareScope::Household) || is_shared))
}

fn check_year(year: u16) -> Result<i16, ApiError> {
    let year = i16::try_from(year).ok();
    year.filter(|y| (1900..=9999).contains(y))
        .ok_or_else(|| not_taken("year", FieldReason::OutOfRange))
}

fn answers_of(answers: &[ImportHeadingAnswerInput]) -> Result<HeadingAnswers, ApiError> {
    let mut out = HeadingAnswers::new();
    for given in answers {
        let answer = given.answer.map(|answer| match answer {
            ImportHeadingAnswer::Income => HeadingAnswer::Part(SheetPart::Income),
            ImportHeadingAnswer::Expense => HeadingAnswer::Part(SheetPart::Expense),
            ImportHeadingAnswer::Savings => HeadingAnswer::Part(SheetPart::Savings),
            ImportHeadingAnswer::NotHeading => HeadingAnswer::NotHeading,
            ImportHeadingAnswer::DependsOnRow => HeadingAnswer::DependsOnRow,
        });
        if out.insert(given.key.clone(), answer).is_some() {
            return Err(not_taken("answers", FieldReason::Duplicate));
        }
    }
    Ok(out)
}

fn answer_dto(answer: HeadingAnswer) -> ImportHeadingAnswer {
    match answer {
        HeadingAnswer::Part(SheetPart::Income) => ImportHeadingAnswer::Income,
        HeadingAnswer::Part(SheetPart::Expense) => ImportHeadingAnswer::Expense,
        HeadingAnswer::Part(SheetPart::Savings) => ImportHeadingAnswer::Savings,
        HeadingAnswer::NotHeading => ImportHeadingAnswer::NotHeading,
        HeadingAnswer::DependsOnRow => ImportHeadingAnswer::DependsOnRow,
    }
}

fn part_dto(part: SheetPart) -> ImportSheetPart {
    match part {
        SheetPart::Income => ImportSheetPart::Income,
        SheetPart::Expense => ImportSheetPart::Expense,
        SheetPart::Savings => ImportSheetPart::Savings,
    }
}

fn year_empty() -> ApiError {
    let message = "the workbook has nothing in that year";
    ApiError::new(ErrorCode::ImportParse, message).with_detail("year", YEAR_EMPTY)
}

/// It has a sheet for each month.
fn check_months(file: &ImportFile) -> Result<(), ApiError> {
    let months = file.month_sheets()?;
    months
        .map(|_| ())
        .ok_or_else(|| refused(Refusal::SheetsMissing))
}

impl Prepared {
    /// The labels that need the user before the review can open: those with rows in a ticked month.
    fn missing(
        &self,
        rows: &[ImportRowRow],
        targets: &Targets,
    ) -> Result<HashSet<LabelKey>, ApiError> {
        let used = labels_in_use(rows, &self.months)?;
        let mut out = HashSet::new();
        for label in &self.labels {
            let key = key_of(label);
            if used.contains(&key) && targets.is_open(label)? {
                out.insert(key);
            }
        }
        Ok(out)
    }
}

/// Those with rows in a ticked month.
fn labels_in_use(
    rows: &[ImportRowRow],
    months: &[ImportMonthRow],
) -> Result<HashSet<LabelKey>, ApiError> {
    let ticked = months.iter().filter(|m| m.is_included);
    let ticked: HashSet<&str> = ticked.map(|m| m.period.as_str()).collect();
    let mut out = HashSet::new();
    for row in rows {
        let month = SheetCell::of(row)?.map(|cell| cell.month);
        if month.is_some_and(|m| ticked.contains(m.as_str())) {
            out.insert(key_of_row(row));
        }
    }
    Ok(out)
}

impl App {
    /// What is under each heading of a workbook's year, without keeping anything.
    pub fn import_workbook_headings(
        &self,
        input: ImportWorkbookHeadingsInput,
    ) -> Result<ImportWorkbookHeadingsDto, ApiError> {
        command("import_workbook_headings", || {
            let run = self.imports.begin(ImportStep::Reading, None);
            self.headings(&input, &run)
        })
    }

    /// Reads a workbook, with an answer for each of its headings, into a review.
    pub fn import_workbook_stage(
        &mut self,
        input: ImportWorkbookStageInput,
    ) -> Result<ImportWorkbookDto, ApiError> {
        command("import_workbook_stage", || self.stage_workbook(&input))
    }

    /// What the page of a workbook's review shows.
    pub fn import_workbook_get(&self, id: String) -> Result<ImportWorkbookDto, ApiError> {
        command("import_workbook_get", || self.workbook_dto(&id))
    }

    /// Changes labels, months or the default account, or opens the review.
    pub fn import_workbook_update(
        &mut self,
        input: ImportWorkbookUpdateInput,
    ) -> Result<ImportWorkbookDto, ApiError> {
        command("import_workbook_update", || self.update_workbook(&input))
    }

    fn headings(
        &self,
        input: &ImportWorkbookHeadingsInput,
        run: &ImportRun,
    ) -> Result<ImportWorkbookHeadingsDto, ApiError> {
        let year = check_year(input.year)?;
        let answers = answers_of(&input.answers)?;
        let file = open_import_file(&input.path, None)?;
        check_months(&file)?;
        let list = file.workbook_headings(year, self.household_currency()?, &answers, run)?;
        if list.headings.iter().all(|h| h.amounts == 0) {
            return Err(year_empty());
        }
        let headings = list.headings.into_iter().map(|h| ImportHeadingDto {
            key: h.key,
            name: h.name,
            rows: h.rows,
            more_row_count: h.more_rows,
            amount_count: h.amounts,
            month_count: h.months,
            total: h.total.map(MoneyDto::from_money),
            proposed: h.proposed.map(answer_dto),
            may_depend: h.may_depend,
        });
        let unused = list.unused.into_iter().map(|name| ImportUnusedNameDto {
            key: name.key,
            name: name.name,
        });
        // A cancel that was accepted has no answer.
        run.finish()?;
        Ok(ImportWorkbookHeadingsDto {
            fingerprint: file.sha256().to_owned(),
            headings: headings.collect(),
            unused: unused.collect(),
        })
    }

    fn stage_workbook(
        &mut self,
        input: &ImportWorkbookStageInput,
    ) -> Result<ImportWorkbookDto, ApiError> {
        let run = self.imports.begin(ImportStep::Reading, None);
        let year = check_year(input.year)?;
        let currency = self.household_currency()?;
        let account = self.workbook_account("accountId", &input.account_id, currency)?;
        let answers = answers_of(&input.answers)?;
        let file = open_import_file(&input.path, None)?;
        if file.sha256() != input.fingerprint {
            return Err(refused(Refusal::HeadingsChanged));
        }
        if let Some(id) = &input.replaces_batch_id {
            self.check_same_file(id, file.sha256(), ImportKind::Workbook)?;
        }
        check_months(&file)?;
        let list = file.workbook_headings(year, currency, &answers, &run)?;
        if list.headings.iter().all(|h| h.amounts == 0) {
            return Err(year_empty());
        }
        let is_answered = |key: &String| answers.get(key).is_some_and(Option::is_some);
        if !list.headings.iter().all(|h| is_answered(&h.key)) {
            let message = "a heading has no answer";
            return Err(ApiError::new(ErrorCode::ImportParse, message)
                .with_detail("headings", HEADINGS_MISSING));
        }
        let workbook = file.read_workbook(year, currency, &answers, &run)?;
        if workbook.rows.is_empty() {
            return Err(year_empty());
        }
        let amounts = workbook.rows.iter().filter_map(|r| r.amount);
        let total: i128 = amounts.map(|a| i128::from(a.minor).abs()).sum();
        if total > MAX_TOTAL {
            return Err(refused(Refusal::Damaged));
        }

        run.step(
            ImportStep::Matching,
            u32::try_from(workbook.rows.len()).ok(),
        )?;
        let prepared = Prepared {
            labels: self.starting_labels(&workbook)?,
            months: self.starting_months(&workbook, year)?,
        };
        let dates = workbook.rows.iter().filter_map(|r| r.date);
        let day = |date: Option<mrk_domain::recurring::Date>| date.map(|d| d.to_string());
        let batch = ImportBatchRow {
            id: new_id(),
            account_id: Some(account.id.clone()),
            profile_id: self.workbook_profile()?.map(|p| p.id),
            file_name: file.file_name().to_owned(),
            file_sha256: file.sha256().to_owned(),
            extractor: EXTRACTOR.to_owned(),
            status: wire(ImportStatus::Staged),
            period_start: day(dates.clone().min()),
            period_end: day(dates.max()),
            // Always as long, so that it sorts as text.
            created_at: format!("{:.6}", jiff::Timestamp::now()),
            workbook_year: Some(i64::from(year)),
            sums_left_out: Some(i64::from(workbook.counts.sums)),
            ..ImportBatchRow::default()
        };
        let places = Places::of_labels(&account.id, &prepared.labels);
        let preparer = self.preparer(places, None, None)?;
        let mut rows = workbook_rows(workbook, &batch.id, year, currency)?;
        for (done, row) in (0..).zip(&mut rows) {
            run.advance(done)?;
            preparer.prepare(row)?;
        }
        self.keep_new_review(&run, input.replaces_batch_id.as_deref(), |w| {
            w.insert_import_batch(&batch)?;
            w.insert_import_rows(&rows)?;
            w.insert_import_labels(&batch.id, &prepared.labels)?;
            w.set_import_months(&batch.id, &prepared.months)?;
            Ok(())
        })?;
        self.workbook_dto(&batch.id)
    }

    /// One that the household's amounts can go to.
    fn workbook_account(
        &self,
        field: &str,
        id: &str,
        currency: Currency,
    ) -> Result<AccountRow, ApiError> {
        let account = self.account_for_workbook(field, id)?;
        if account.currency_code != currency.code.as_str() {
            return Err(field_error(
                ErrorCode::CurrencyMismatch,
                field,
                FieldReason::CurrencyMismatch,
                "a workbook is in the household's currency",
            ));
        }
        Ok(account)
    }

    /// The format that remembers what a workbook's labels mean, with its scope.
    pub(crate) fn workbook_profile(&self) -> Result<Option<ImportProfileRow>, ApiError> {
        let mut profiles = self.store.import_profiles()?.into_iter();
        Ok(profiles.find(|p| p.parser_kind == EXTRACTOR))
    }

    /// The first one, of the household when the default account is (DEC-504 Q11).
    pub(crate) fn new_workbook_profile(
        &self,
        default_account: &AccountRow,
    ) -> Result<ImportProfileRow, ApiError> {
        let name = match from_wire(&self.household_row()?.locale)? {
            Locale::EsCl => "Planilla del hogar",
            Locale::En => "Household workbook",
        };
        let name = free_name(&self.store.import_profiles()?, name, "");
        Ok(ImportProfileRow {
            id: new_id(),
            name: name.ok_or_else(|| ApiError::internal("a format with no name"))?,
            format: "xlsx".to_owned(),
            parser_kind: EXTRACTOR.to_owned(),
            bank: None,
            doc_type: None,
            mapping_json: None,
            scope: starting_scope(Some(default_account)),
        })
    }

    fn targets(&self) -> Result<Targets, ApiError> {
        let accounts = self.store.accounts()?;
        let mut usable = HashSet::new();
        for account in accounts.iter().filter(|a| !a.is_archived) {
            if !self.is_closed_to_me(account)? {
                usable.insert(account.id.clone());
            }
        }
        Ok(Targets {
            categories: self.categories()?,
            accounts: accounts.into_iter().map(|a| (a.id.clone(), a)).collect(),
            usable,
        })
    }

    /// Refuses a workbook that waits because one of its labels goes to an account that only its
    /// owner corrects.
    pub(crate) fn ensure_labels_shared_whole(&self, batch_id: &str) -> Result<(), ApiError> {
        let prepared = Prepared {
            labels: self.store.import_labels(batch_id)?,
            months: self.store.import_months(batch_id)?,
        };
        let rows = self.store.import_rows(batch_id)?;
        let missing = prepared.missing(&rows, &self.targets()?)?;
        let missing = prepared
            .labels
            .iter()
            .filter(|l| missing.contains(&key_of(l)));
        self.ensure_shared_whole(missing.filter_map(|l| l.account_id.as_deref()))
    }

    /// What each label starts as. One that asks waits, whatever is remembered of it: the doubt is
    /// about this file (DEC-577).
    fn starting_labels(&self, workbook: &Workbook) -> Result<Vec<ImportLabelRow>, ApiError> {
        let categories = self.categories()?;
        let profile = self.workbook_profile()?.map(|p| p.id);
        let mut remembered = HashMap::new();
        for m in self.store.import_mappings()? {
            if Some(&m.profile_id) == profile.as_ref()
                && let (Some(part), Some(category)) = (m.sheet_part, m.category_id)
                && categories.refusal(&category).is_none()
            {
                remembered.insert((normalize_name(&m.source_name), part), category);
            }
        }
        let mut by_name: HashMap<(String, String), Vec<String>> = HashMap::new();
        let usable = |c: &CategoryRow| categories.refusal(&c.id).is_none();
        for c in self.store.category_rows()?.into_iter().filter(usable) {
            by_name.entry((c.name_key, c.kind)).or_default().push(c.id);
        }
        let labels = workbook.labels.iter().map(|label| {
            let name_key = normalize_name(&label.name);
            let part = label.part.map(part_dto);
            let sheet_part = part.map(wire).unwrap_or_default();
            let key = (name_key.clone(), sheet_part.clone());
            let (kind, category_id) = match part.filter(|_| !label.is_unsure) {
                None => (None, None),
                Some(part) => match (remembered.get(&key), part) {
                    (Some(id), _) => {
                        let is_income = categories.is_income(id) == Some(true);
                        let kind = match is_income {
                            true => ImportLabelKind::Income,
                            false => ImportLabelKind::Expense,
                        };
                        (Some(kind), Some(id.clone()))
                    }
                    (None, ImportSheetPart::Savings) => (Some(ImportLabelKind::Skip), None),
                    (None, part) => {
                        let kind = match part {
                            ImportSheetPart::Income => ImportLabelKind::Income,
                            _ => ImportLabelKind::Expense,
                        };
                        // Of several, the user says which.
                        let named = by_name.get(&key).map(Vec::as_slice);
                        let category = match named {
                            Some([only]) => Some(only.clone()),
                            _ => None,
                        };
                        (Some(kind), category)
                    }
                },
            };
            ImportLabelRow {
                name_key,
                sheet_part,
                name: label.name.clone(),
                kind: kind.map(wire),
                category_id,
                account_id: None,
            }
        });
        Ok(labels.collect())
    }

    /// The transactions already recorded in each month of a year, in any account.
    fn recorded_in(&self, year: i64) -> Result<HashMap<String, u32>, ApiError> {
        let (from, to) = (format!("{year:04}-01-01"), format!("{year:04}-12-31"));
        let mut out = HashMap::new();
        for day in self.store.transaction_days(&from, &to)? {
            let month = day.get(..7).unwrap_or_default().to_owned();
            *out.entry(month).or_default() += 1;
        }
        Ok(out)
    }

    /// One where something is already recorded starts unticked (DEC-503).
    fn starting_months(
        &self,
        workbook: &Workbook,
        year: i16,
    ) -> Result<Vec<ImportMonthRow>, ApiError> {
        let recorded = self.recorded_in(i64::from(year))?;
        let with_rows: HashSet<u8> = workbook.rows.iter().map(|r| r.month).collect();
        let months = (1..).zip(&workbook.sheet_totals).map(|(month, total)| {
            let period = period(year, month);
            ImportMonthRow {
                is_included: with_rows.contains(&month) && !recorded.contains_key(&period),
                sheet_total_minor: total.map(|t| t.minor),
                period,
            }
        });
        Ok(months.collect())
    }

    /// `NOT_FOUND` for a statement's.
    fn open_workbook(&self, id: &str) -> Result<ImportBatchRow, ApiError> {
        let batch = self.open_review(id)?;
        if batch.workbook_year.is_none() {
            let message = "no open workbook has this id";
            return Err(ApiError::new(ErrorCode::NotFound, message));
        }
        Ok(batch)
    }

    fn workbook_dto(&self, id: &str) -> Result<ImportWorkbookDto, ApiError> {
        let batch = self.open_workbook(id)?;
        let prepared = Prepared {
            labels: self.store.import_labels(id)?,
            months: self.store.import_months(id)?,
        };
        let rows = self.store.import_rows(id)?;
        let labels = self.label_dtos(&batch, &prepared, &rows)?;
        let months = self.month_dtos(&batch, &prepared.months, &rows)?;
        let (rows, context) = self.imported_rows(&batch, rows)?;
        let shown = show_all(&rows, &context)?;
        let openings = self.opening_changes(&context, &shown)?;
        let missing = labels.iter().filter(|l| l.is_missing).count();
        Ok(ImportWorkbookDto {
            missing_count: u32::try_from(missing).map_err(ApiError::internal)?,
            sums_left_out_count: u32::try_from(batch.sums_left_out.unwrap_or_default())
                .map_err(ApiError::internal)?,
            labels,
            months,
            // The review shows nothing until it is opened.
            batch: match batch.is_prepared {
                true => self.shown_batch_dto(&batch, &context, &shown, &openings)?,
                false => self.import_batch_dto(id)?,
            },
            balances: self.balance_dtos(openings)?,
        })
    }

    /// The labels with a row whose transaction has an account that isn't shared: its own, the other
    /// one of its transfer, or one of what it joins.
    pub(crate) fn labels_out_of_sight(
        &self,
        rows: &[ImportRowRow],
    ) -> Result<HashSet<LabelKey>, ApiError> {
        let accounts = self.accounts_by_id()?;
        let is_hidden = |id: &String| !is_shared(accounts.get(id));
        let joined = |row: &ImportRowRow| row.outcome.matched_entry_id.clone();
        let joined: Vec<String> = rows.iter().filter_map(joined).collect();
        let legs = self.store.postings_of(&joined)?.into_iter();
        let legs = legs.filter(|p| !p.deleted && p.account_id.as_ref().is_some_and(is_hidden));
        let private: HashSet<String> = legs.map(|p| p.entry_id).collect();
        let is_private = |row: &&ImportRowRow| {
            let outcome = &row.outcome;
            row.account_id.as_ref().is_some_and(is_hidden)
                || outcome.transfer_account_id.as_ref().is_some_and(is_hidden)
                || outcome
                    .matched_entry_id
                    .as_ref()
                    .is_some_and(|id| private.contains(id))
        };
        Ok(rows.iter().filter(is_private).map(key_of_row).collect())
    }

    fn label_dtos(
        &self,
        batch: &ImportBatchRow,
        prepared: &Prepared,
        rows: &[ImportRowRow],
    ) -> Result<Vec<ImportLabelDto>, ApiError> {
        let targets = self.targets()?;
        let missing = prepared.missing(rows, &targets)?;
        let mut counts: HashMap<LabelKey, u32> = HashMap::new();
        for row in rows {
            *counts.entry(key_of_row(row)).or_default() += 1;
        }
        let account = |id: Option<&String>| id.and_then(|id| targets.accounts.get(id));
        let default = account(batch.account_id.as_ref());
        // Its format is made on Commit, of the household when its default account is (DEC-504 Q11).
        let scope = match self.workbook_profile()? {
            Some(profile) => profile.scope,
            None => starting_scope(default),
        };
        let hidden = self.labels_out_of_sight(rows)?;
        let mut out = Vec::new();
        for label in &prepared.labels {
            let goes_to = account(label.account_id.as_ref()).or(default);
            let part = part_of(&label.sheet_part)?;
            let kind = kind_of(label)?;
            let key = key_of(label);
            out.push(ImportLabelDto {
                name: label.name.clone(),
                part,
                kind,
                category_id: label.category_id.clone(),
                account_id: label.account_id.clone(),
                row_count: counts.get(&key).copied().unwrap_or_default(),
                is_missing: missing.contains(&key),
                is_remembered: is_remembered(
                    label,
                    &scope,
                    is_shared(goes_to) && !hidden.contains(&key),
                )?,
            });
        }
        // It keeps the file's order otherwise.
        out.sort_by_key(|l| !l.is_missing);
        Ok(out)
    }

    fn month_dtos(
        &self,
        batch: &ImportBatchRow,
        months: &[ImportMonthRow],
        rows: &[ImportRowRow],
    ) -> Result<Vec<ImportMonthDto>, ApiError> {
        let currency = self.household_currency()?.code;
        let recorded = self.recorded_in(batch.workbook_year.unwrap_or_default())?;
        let mut sums: HashMap<String, (u32, i64)> = HashMap::new();
        for row in rows {
            let Some(cell) = SheetCell::of(row)? else {
                continue;
            };
            let part = part_of(row.sheet_part.as_deref().unwrap_or_default())?;
            let minor = cell.as_read(part).unwrap_or_default();
            let (count, sum) = sums.entry(cell.month).or_default();
            *count += 1;
            // Never too large: `MAX_TOTAL`.
            *sum += minor;
        }
        let months = months.iter().map(|m| {
            let (row_count, sum) = sums.get(&m.period).copied().unwrap_or_default();
            let money = |minor| MoneyDto::from_money(Money::new(minor, currency));
            ImportMonthDto {
                period: m.period.clone(),
                is_included: m.is_included,
                row_count,
                existing_count: recorded.get(&m.period).copied().unwrap_or_default(),
                rows_total: money(sum),
                sheet_total: m.sheet_total_minor.map(money),
                agrees: m.sheet_total_minor.is_none_or(|total| total == sum),
            }
        });
        Ok(months.collect())
    }

    /// Closes each workbook's review with a label that needs the user again: its category or its
    /// account was archived, say. What was chosen in the review stays.
    pub(crate) fn close_unmatched_workbooks(
        &self,
        w: &Write<'_>,
        open: &[ImportBatchRow],
    ) -> Result<(), ApiError> {
        let is_opened = |b: &&ImportBatchRow| b.workbook_year.is_some() && b.is_prepared;
        let mut opened = open.iter().filter(is_opened).peekable();
        if opened.peek().is_none() {
            return Ok(());
        }
        let targets = self.targets()?;
        for batch in opened {
            let prepared = Prepared {
                labels: self.store.import_labels(&batch.id)?,
                months: self.store.import_months(&batch.id)?,
            };
            let rows = self.store.import_rows(&batch.id)?;
            if !prepared.missing(&rows, &targets)?.is_empty() {
                w.set_import_prepared(&batch.id, false)?;
            }
        }
        Ok(())
    }

    /// The same after an account is archived. Apart from it, so that nothing wrong with a review
    /// keeps it: matching closes them too.
    pub(crate) fn close_workbooks(&self) {
        let closed = self.store.write(|w| {
            let open = self.store.open_import_batches()?;
            self.close_unmatched_workbooks(w, &open)
        });
        if let Err(e) = closed {
            tracing::warn!(code = ?e.code, "the open workbooks were not checked");
        }
    }

    fn update_workbook(
        &mut self,
        input: &ImportWorkbookUpdateInput,
    ) -> Result<ImportWorkbookDto, ApiError> {
        let batch = self.open_workbook(&input.batch_id)?;
        let id = batch.id.as_str();
        let old_account = batch.account_id.clone().unwrap_or_default();
        let old = Prepared {
            labels: self.store.import_labels(id)?,
            months: self.store.import_months(id)?,
        };
        let rows = self.store.import_rows(id)?;
        let targets = self.targets()?;
        let currency = self.household_currency()?;
        let account = match &input.account_id {
            Some(new) if *new != old_account => {
                self.workbook_account("accountId", new, currency)?.id
            }
            _ => old_account.clone(),
        };
        let new = self.changed(&old, input, &rows, &targets, currency)?;
        let is_missing = !new.missing(&rows, &targets)?.is_empty();
        if input.is_prepared == Some(true) && is_missing {
            return Err(not_taken("isPrepared", FieldReason::NotAllowed));
        }
        // Matching closes it when a label is missing.
        let is_prepared = input.is_prepared.unwrap_or(batch.is_prepared);

        let before = Places::of_labels(&old_account, &old.labels).in_months(&old.months);
        let after = Places::of_labels(&account, &new.labels).in_months(&new.months);
        let Touched {
            mut again,
            mut refreshed,
            has_kept,
        } = touched(rows, &before, &after)?;
        let preparer = self.preparer(after, batch.profile_id.as_deref(), None)?;
        self.store.write(|w| {
            if account != old_account {
                w.set_import_account(id, &account)?;
            }
            for (old, new) in old.labels.iter().zip(&new.labels) {
                if old != new {
                    w.update_import_label(id, new)?;
                }
            }
            if old.months != new.months {
                w.set_import_months(id, &new.months)?;
            }
            if is_prepared != batch.is_prepared {
                w.set_import_prepared(id, is_prepared)?;
            }
            for row in &mut again {
                preparer.prepare(row)?;
                w.update_import_row(row)?;
                w.set_import_row_shares(&row.id, &[])?;
                w.set_import_candidates(&row.id, &[])?;
            }
            for row in &mut refreshed {
                let was = row.clone();
                preparer.refresh(row, &was)?;
                w.update_import_row(row)?;
            }
            if !again.is_empty() {
                w.release_import_pairs()?;
                if !has_kept {
                    w.clear_import_choices(id)?;
                }
            }
            self.match_reviews(w, None)
        })?;
        self.workbook_dto(id)
    }

    /// The labels and months as the update leaves them. Each is said once.
    fn changed(
        &self,
        old: &Prepared,
        input: &ImportWorkbookUpdateInput,
        rows: &[ImportRowRow],
        targets: &Targets,
        currency: Currency,
    ) -> Result<Prepared, ApiError> {
        let (mut labels, mut months) = (old.labels.clone(), old.months.clone());
        let mut given = HashSet::new();
        for (i, label) in input.labels.iter().flatten().enumerate() {
            if !given.insert(key_of_input(label)) {
                return Err(not_taken(
                    &format!("labels.{i}.name"),
                    FieldReason::Duplicate,
                ));
            }
            self.change_label(&mut labels, i, label, targets, currency)?;
        }
        let mut with_rows = HashSet::new();
        for row in rows.iter().filter(|_| input.months.is_some()) {
            with_rows.extend(SheetCell::of(row)?.map(|cell| cell.month));
        }
        let mut given = HashSet::new();
        for (i, month) in input.months.iter().flatten().enumerate() {
            if !given.insert(&month.period) {
                return Err(not_taken(
                    &format!("months.{i}.period"),
                    FieldReason::Duplicate,
                ));
            }
            change_month(&mut months, i, month, &with_rows)?;
        }
        Ok(Prepared { labels, months })
    }

    /// Checks a label as the page now shows it. What it already had stays, also when it was archived
    /// since.
    fn change_label(
        &self,
        labels: &mut [ImportLabelRow],
        at: usize,
        input: &ImportLabelInput,
        targets: &Targets,
        currency: Currency,
    ) -> Result<(), ApiError> {
        let field = |name: &str| format!("labels.{at}.{name}");
        let key = key_of_input(input);
        let label = labels
            .iter_mut()
            .find(|l| key_of(l) == key)
            .ok_or_else(|| not_taken(&field("name"), FieldReason::NotFound))?;
        if let Some(id) = &input.category_id {
            let reason = match input.kind {
                None | Some(ImportLabelKind::Skip) => Some(FieldReason::NotAllowed),
                Some(kind) => {
                    let is_income = targets.categories.is_income(id);
                    let is_wrong =
                        is_income.is_some_and(|i| i != (kind == ImportLabelKind::Income));
                    let is_same = label.category_id.as_ref() == Some(id);
                    let refusal = targets.categories.refusal(id);
                    let refusal = refusal.filter(|r| !is_same || *r != FieldReason::Archived);
                    refusal.or(is_wrong.then_some(FieldReason::WrongKind))
                }
            };
            if let Some(reason) = reason {
                return Err(not_taken(&field("categoryId"), reason));
            }
        }
        if let Some(id) = input.account_id.as_ref()
            && label.account_id.as_ref() != Some(id)
        {
            self.workbook_account(&field("accountId"), id, currency)?;
        }
        label.kind = input.kind.map(wire);
        label.category_id.clone_from(&input.category_id);
        label.account_id.clone_from(&input.account_id);
        Ok(())
    }
}

/// The rows that a change of the page reaches.
struct Touched {
    /// They start again.
    again: Vec<ImportRowRow>,
    /// Only their label's category is another.
    refreshed: Vec<ImportRowRow>,
    /// The review keeps a row as the user left it.
    has_kept: bool,
}

fn touched(rows: Vec<ImportRowRow>, before: &Places, after: &Places) -> Result<Touched, ApiError> {
    let mut out = Touched {
        again: Vec::new(),
        refreshed: Vec::new(),
        has_kept: false,
    };
    for row in rows {
        let was = before.has(&row)?;
        // One that comes in may have missed a rule, and one out of the review has no choices.
        let comes_or_goes = was != after.has(&row)?;
        let (old, new) = (before.label(&row), after.label(&row));
        let is_other_kind = old.map(|l| &l.kind) != new.map(|l| &l.kind);
        let is_elsewhere = before.usual_account(&row) != after.usual_account(&row);
        let is_other_category = old.map(|l| &l.category_id) != new.map(|l| &l.category_id);
        if comes_or_goes || is_other_kind || is_elsewhere {
            out.again.push(row);
            continue;
        }
        out.has_kept |= was;
        if is_other_category {
            out.refreshed.push(row);
        }
    }
    Ok(out)
}

fn period(year: i16, month: u8) -> String {
    format!("{year:04}-{month:02}")
}

fn change_month(
    months: &mut [ImportMonthRow],
    at: usize,
    input: &ImportMonthInput,
    with_rows: &HashSet<String>,
) -> Result<(), ApiError> {
    let field = |name: &str| format!("months.{at}.{name}");
    let month = months
        .iter_mut()
        .find(|m| m.period == input.period)
        .ok_or_else(|| not_taken(&field("period"), FieldReason::NotFound))?;
    if input.is_included && !with_rows.contains(&month.period) {
        return Err(not_taken(&field("isIncluded"), FieldReason::NotAllowed));
    }
    month.is_included = input.is_included;
    Ok(())
}

/// Every amount as a row that nothing has prepared yet, in the file's order.
fn workbook_rows(
    workbook: Workbook,
    batch_id: &str,
    year: i16,
    currency: Currency,
) -> Result<Vec<ImportRowRow>, ApiError> {
    let labels = &workbook.labels;
    let rows = (1..).zip(workbook.rows).map(|(line, read)| {
        let label = labels
            .get(read.label)
            .ok_or_else(|| ApiError::internal("a row of no label"))?;
        let part = label.part.map(part_dto);
        let mut cell = SheetCell {
            month: period(year, read.month),
            minor: read.amount.map(|a| a.minor),
            note: read.note,
        };
        // Turned twice it is the same: from what the reader gives to what the cell says.
        cell.minor = cell.as_read(part);
        let issues = read.issues.into_iter().map(|mut issue| {
            issue.cell = issue
                .cell
                .map(|text| recorded_description(&text).to_owned());
            issue_dto(issue)
        });
        Ok(ImportRowRow {
            source_category: Some(label.name.clone()),
            sheet_part: part.map(wire),
            raw_json: Some(cell.json()?),
            txn_date: read.date.map(|d| d.to_string()),
            amount_minor: read.amount.map(|a| a.minor),
            ..new_row(
                batch_id,
                line,
                label.name.clone(),
                currency.code,
                &issues.collect::<Vec<_>>(),
            )?
        })
    });
    rows.collect()
}
