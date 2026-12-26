//! The review of a bank's file (REQ-511): what `import_stage` prepares and the review's commands
//! read. Nothing here writes to the ledger; only Commit does (DEC-501 Q3).

use mrk_import::statement::{Statement, StatementRow, recorded_description};
use mrk_money::Money;
use mrk_store::{AccountRow, ImportBatchRow, ImportRowRow};

use crate::api::{
    ImportBatchDto, ImportCountsDto, ImportDecision, ImportFilter, ImportIssueDto, ImportKind,
    ImportRowDto, ImportRowsQuery, ImportStageInput, ImportStatus, ImportStep, InstallmentRefDto,
    LegStatus, MoneyDto, Page,
};
use crate::import_enrich::{EnrichLine, FileCategory, ImportEnricher};
use crate::import_read::open_import_file;
use crate::imports::{built_in, issue_dto};
use crate::support::{Fields, check_id, currency_code, field_error, from_wire, new_id, wire};
use crate::{ApiError, App, ErrorCode};

const LIMIT_DEFAULT: u32 = 100;
const LIMIT_MAX: u32 = 500;

impl App {
    /// Reads a file and leaves its review ready, format included, or nothing at all.
    pub(crate) fn stage(&mut self, input: &ImportStageInput) -> Result<ImportBatchDto, ApiError> {
        let run = self.imports.begin(ImportStep::Reading, None);
        let account = self.importable_account(&input.account_id)?;
        let currency = built_in(&account.currency_code)?;
        let file = open_import_file(&input.path)?;
        let format = self.import_format(&file, &input.profile)?;
        let statement = file.read(&format, currency, &run)?;

        let total = u32::try_from(statement.rows.len()).ok();
        run.step(ImportStep::Preparing, total)?;
        let enricher = self.import_enricher()?;
        let mut batch = ImportBatchRow {
            id: new_id(),
            account_id: Some(account.id.clone()),
            profile_id: None,
            file_name: file.file_name().to_owned(),
            file_sha256: file.sha256().to_owned(),
            status: wire(ImportStatus::Staged),
            period_start: None,
            period_end: None,
            closing_minor: statement.closing_balance.map(|b| b.minor),
            // Always as long, so that it sorts as text.
            created_at: format!("{:.6}", jiff::Timestamp::now()),
        };
        (batch.period_start, batch.period_end) = period(&statement);
        let mut rows = Vec::with_capacity(statement.rows.len());
        for (done, line) in (0..).zip(statement.rows) {
            run.advance(done)?;
            rows.push(staged_row(line, &batch.id, &account, &enricher)?);
        }
        self.store.write(|w| {
            batch.profile_id = Some(App::keep_import_format(w, &format)?);
            w.insert_import_batch(&batch)?;
            w.insert_import_rows(&rows)?;
            // Before the commit: a cancel that was accepted leaves nothing.
            run.finish()
        })?;
        batch_dto(&batch, &rows)
    }

    fn importable_account(&self, id: &str) -> Result<AccountRow, ApiError> {
        check_id(id)?;
        self.store.account(id)?.ok_or_else(|| {
            let message = format!("no account {id}");
            field_error(ErrorCode::NotFound, "accountId", "notFound", message)
        })
    }

    pub(crate) fn import_batch_dto(&self, id: &str) -> Result<ImportBatchDto, ApiError> {
        let batch = self.batch(id)?;
        batch_dto(&batch, &self.store.import_rows(id)?)
    }

    fn batch(&self, id: &str) -> Result<ImportBatchRow, ApiError> {
        check_id(id)?;
        self.store
            .import_batch(id)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no import {id}")))
    }

    pub(crate) fn review_page(
        &self,
        query: &ImportRowsQuery,
    ) -> Result<Page<ImportRowDto>, ApiError> {
        let mut f = Fields::default();
        let limit = query.limit.unwrap_or(LIMIT_DEFAULT);
        if !(1..=LIMIT_MAX).contains(&limit) {
            f.add("limit", "outOfRange");
        }
        // The last line of the page before.
        let after = query.cursor.as_deref().map(str::parse::<i64>);
        if matches!(after, Some(Err(_))) {
            f.add("cursor", "invalid");
        }
        f.finish()?;
        let after = after.and_then(Result::ok);
        let batch = self.batch(&query.batch_id)?;
        let mut rows = self.store.import_rows(&batch.id)?;
        rows.retain(|r| after.is_none_or(|after| r.row_no > after));
        let mut shown = Vec::new();
        for row in &rows {
            let decision: ImportDecision = from_wire(&row.decision)?;
            if is_in(query.filter, decision, row) {
                shown.push(row);
            }
        }
        let limit = limit as usize;
        let next_cursor = (shown.len() > limit).then(|| shown[limit - 1].row_no.to_string());
        shown.truncate(limit);
        let account = batch.account_id.as_deref();
        let items = shown.into_iter().map(|r| row_dto(r, account));
        Ok(Page {
            items: items.collect::<Result<_, _>>()?,
            next_cursor,
        })
    }
}

/// The first and last day of its movements.
fn period(statement: &Statement) -> (Option<String>, Option<String>) {
    let movements = statement.rows.iter().filter(|r| !r.is_skipped);
    let dates = movements.filter_map(|r| r.date);
    let text = |d: Option<mrk_domain::recurring::Date>| d.map(|d| d.to_string());
    (text(dates.clone().min()), text(dates.max()))
}

fn staged_row(
    line: StatementRow,
    batch_id: &str,
    account: &AccountRow,
    enricher: &ImportEnricher,
) -> Result<ImportRowRow, ApiError> {
    let description = recorded_description(&line.description).to_owned();
    let name = line.category.filter(|c| !c.trim().is_empty());
    let enriched = line.date.zip(line.amount).map(|(date, amount)| {
        enricher.enrich(&EnrichLine {
            description: &description,
            amount,
            account_id: &account.id,
            date,
            file_category: match name {
                Some(_) => FileCategory::Unknown,
                None => FileCategory::Absent,
            },
        })
    });
    let (category, memo, status) =
        enriched.map_or((None, None, None), |e| (e.category, e.memo, e.status));
    let (category_id, category_source, rule_id) = category.map_or((None, None, None), |c| {
        (Some(c.category_id), Some(wire(c.source)), c.rule_id)
    });
    let issues: Vec<ImportIssueDto> = line.issues.into_iter().map(issue_dto).collect();
    let (decision, decided_by) = match line.is_skipped {
        true => (ImportDecision::Skip, Some("auto".to_owned())),
        false => (ImportDecision::Pending, None),
    };
    Ok(ImportRowRow {
        id: new_id(),
        batch_id: batch_id.to_owned(),
        row_no: i64::from(line.line),
        source_category: name,
        txn_date: line.date.map(|d| d.to_string()),
        description,
        amount_minor: line.amount.map(|a| a.minor),
        currency_code: account.currency_code.clone(),
        category_id,
        category_source,
        rule_id,
        memo: memo.map(|m| m.value),
        status: status.map(|s| wire(s.value)),
        installment_no: line.installment.map(|(number, _)| i64::from(number)),
        installment_total: line.installment.map(|(_, total)| i64::from(total)),
        decision: wire(decision),
        decided_by,
        issues_json: serde_json::to_string(&issues).map_err(ApiError::internal)?,
    })
}

/// Whether the app or the user still has to read a cell of it.
fn has_errors(row: &ImportRowRow) -> bool {
    row.decision != wire(ImportDecision::Skip) && row.issues_json != "[]"
}

fn is_in(filter: ImportFilter, decision: ImportDecision, row: &ImportRowRow) -> bool {
    match filter {
        ImportFilter::Unresolved => decision == ImportDecision::Pending,
        ImportFilter::Duplicates => decision == ImportDecision::Merge,
        ImportFilter::Transfers => {
            matches!(decision, ImportDecision::Transfer | ImportDecision::Convert)
        }
        ImportFilter::Errors => has_errors(row),
        ImportFilter::All => true,
    }
}

/// Whether Commit creates or changes a transaction with it.
fn is_written(decision: ImportDecision) -> bool {
    use ImportDecision as D;
    match decision {
        D::Create | D::Merge | D::Convert | D::Transfer => true,
        D::InstallmentPurchase | D::InstallmentRest => true,
        D::Pending | D::Skip | D::InstallmentKnown | D::InOpeningBalance => false,
    }
}

fn batch_dto(batch: &ImportBatchRow, rows: &[ImportRowRow]) -> Result<ImportBatchDto, ApiError> {
    let mut counts = ImportCountsDto {
        unresolved: 0,
        duplicates: 0,
        transfers: 0,
        errors: 0,
        all: 0,
    };
    let (mut suggested_count, mut transaction_count) = (0, 0);
    for row in rows {
        let decision = from_wire(&row.decision)?;
        let is = |filter| u32::from(is_in(filter, decision, row));
        counts.unresolved += is(ImportFilter::Unresolved);
        counts.duplicates += is(ImportFilter::Duplicates);
        counts.transfers += is(ImportFilter::Transfers);
        counts.errors += is(ImportFilter::Errors);
        counts.all += 1;
        suggested_count += u32::from(row.category_source.as_deref() == Some("suggested"));
        transaction_count += u32::from(is_written(decision));
    }
    let status: ImportStatus = from_wire(&batch.status)?;
    Ok(ImportBatchDto {
        id: batch.id.clone(),
        kind: ImportKind::Statement,
        status,
        file_name: batch.file_name.clone(),
        account_id: batch.account_id.clone(),
        profile_id: batch.profile_id.clone(),
        year: None,
        period_start: batch.period_start.clone(),
        period_end: batch.period_end.clone(),
        created_at: batch.created_at.clone(),
        committed_at: None,
        reverted_at: None,
        can_undo: false,
        is_prepared: false,
        has_choices: false,
        counts,
        suggested_count,
        can_commit: status == ImportStatus::Staged && counts.unresolved == 0,
        transaction_count,
        budget_count: 0,
        opening_balance_count: 0,
        created_count: 0,
        merged_count: 0,
        skipped_count: 0,
        closing: None,
        warnings: Vec::new(),
    })
}

fn row_dto(row: &ImportRowRow, batch_account: Option<&str>) -> Result<ImportRowDto, ApiError> {
    let small = |n: i64| u8::try_from(n).map_err(ApiError::internal);
    let amount = match row.amount_minor {
        Some(minor) => Some(MoneyDto::from_money(Money::new(
            minor,
            currency_code(&row.currency_code)?,
        ))),
        None => None,
    };
    let installment = match (row.installment_no, row.installment_total) {
        (Some(number), Some(total)) => Some(InstallmentRefDto {
            number: small(number)?,
            total: small(total)?,
        }),
        _ => None,
    };
    let status = row.status.as_deref().map(from_wire).transpose()?;
    Ok(ImportRowDto {
        id: row.id.clone(),
        line: u32::try_from(row.row_no).map_err(ApiError::internal)?,
        date: row.txn_date.clone(),
        file_description: row.description.clone(),
        description: row.description.clone(),
        amount,
        account_id: batch_account.map(str::to_owned),
        category_id: row.category_id.clone(),
        category_source: row.category_source.as_deref().map(from_wire).transpose()?,
        rule_id: row.rule_id.clone(),
        memo: row.memo.clone().unwrap_or_default(),
        status: status.unwrap_or(LegStatus::Cleared),
        installment,
        first_due_month: None,
        needs_first_due_month: false,
        cash_price: None,
        has_interest: false,
        interest_category_id: None,
        decision: from_wire(&row.decision)?,
        pending_reason: None,
        options: Vec::new(),
        is_refund: false,
        seen_before: None,
        can_share: false,
        split: None,
        matched_entry_id: None,
        installment_id: None,
        recurring_rule_id: None,
        transfer_account_id: None,
        paired_row_id: None,
        candidates: Vec::new(),
        issues: serde_json::from_str(&row.issues_json).map_err(ApiError::internal)?,
    })
}
