//! Preparing the review of a bank's file (REQ-511): what `import_stage` stores, and what the app
//! proposes for each row. Nothing here writes to the ledger; only Commit does (DEC-501 Q3).
//! `import_review_read` shows it.

use std::collections::HashMap;

use mrk_domain::normalize_name;
use mrk_import::statement::{Statement, StatementRow, recorded_description};
use mrk_money::Money;
use mrk_store::{
    AccountRow, ImportBatchRow, ImportCandidateRow, ImportMappingRow, ImportOutcome, ImportRowRow,
    Write,
};

use crate::api::{
    ImportAccountSetInput, ImportBatchDto, ImportCandidateKind, ImportDecision, ImportIssueDto,
    ImportNotConvertible, ImportPendingReason, ImportStageInput, ImportStatus, ImportStep,
};
use crate::import_enrich::{EnrichLine, FileCategory, ImportEnricher};
use crate::import_match::{
    ImportMatch, MatchCandidate, MatchTarget, NotConvertible, Pending, Proposal, TakenBy,
};
use crate::import_read::open_import_file;
use crate::imports::{built_in, check_currency, issue_dto, last_account_key};
use crate::support::{check_id, currency_code, field_error, new_id, not_found_on, wire};
use crate::{ApiError, App, ErrorCode, ImportRun};

impl App {
    /// Reads a file and leaves its review ready, format included, or nothing at all.
    pub(crate) fn stage(&mut self, input: &ImportStageInput) -> Result<ImportBatchDto, ApiError> {
        let run = self.imports.begin(ImportStep::Reading, None);
        let account = self.importable_account(&input.account_id)?;
        let currency = built_in(&account.currency_code)?;
        let file = open_import_file(&input.path, input.password.as_ref())?;
        check_currency(&file, currency)?;
        if let Some(id) = &input.replaces_batch_id {
            self.check_same_file(id, file.sha256())?;
        }
        let format = self.import_format(&file, &input.profile, &account.name)?;
        let statement = file.read(&format, currency, &run)?;

        let total = u32::try_from(statement.rows.len()).ok();
        run.step(ImportStep::Matching, total)?;
        let enricher = self.import_enricher()?;
        let names = self.names_of(format.id())?;
        let mut batch = ImportBatchRow {
            id: new_id(),
            account_id: Some(account.id.clone()),
            file_name: file.file_name().to_owned(),
            file_sha256: file.sha256().to_owned(),
            extractor: format.extractor().to_owned(),
            status: wire(ImportStatus::Staged),
            closing_minor: statement.closing_balance.map(|b| b.minor),
            // Always as long, so that it sorts as text.
            created_at: format!("{:.6}", jiff::Timestamp::now()),
            ..ImportBatchRow::default()
        };
        (batch.period_start, batch.period_end) = period(&statement);
        let mut rows = Vec::with_capacity(statement.rows.len());
        for (done, line) in (0..).zip(statement.rows) {
            run.advance(done)?;
            rows.push(staged_row(line, &batch.id, &account, &names, &enricher)?);
        }
        self.store.write(|w| {
            let profile_id = App::keep_import_format(w, &format)?;
            if file.layout().is_some() {
                w.set_local_setting(&last_account_key(&profile_id), &account.id)?;
            }
            batch.profile_id = Some(profile_id);
            if let Some(id) = &input.replaces_batch_id {
                w.delete_import_review(id)?;
            }
            w.insert_import_batch(&batch)?;
            w.insert_import_rows(&rows)?;
            self.match_reviews(w, Some(&run))?;
            // Before the commit: a cancel that was accepted leaves nothing.
            run.finish()
        })?;
        self.import_batch_dto(&batch.id)
    }

    fn names_of(&self, profile_id: &str) -> Result<Names, ApiError> {
        let mut names: HashMap<String, Vec<ImportMappingRow>> = HashMap::new();
        for m in self.store.import_mappings()? {
            // One with a part of the sheet is a workbook's.
            if m.profile_id == profile_id && m.sheet_part.is_none() {
                names
                    .entry(normalize_name(&m.source_name))
                    .or_default()
                    .push(m);
            }
        }
        Ok(Names(names))
    }

    fn importable_account(&self, id: &str) -> Result<AccountRow, ApiError> {
        check_id(id)?;
        let account = self.store.account(id)?.ok_or_else(|| {
            let message = format!("no account {id}");
            field_error(ErrorCode::NotFound, "accountId", "notFound", message)
        })?;
        let refused = |reason, message| {
            Err(field_error(
                ErrorCode::Validation,
                "accountId",
                reason,
                message,
            ))
        };
        if account.is_archived {
            return refused("archived", "the account is archived");
        }
        if account.system_role.is_some() {
            return refused("notAllowed", "no bank has a file of this account");
        }
        Ok(account)
    }

    /// An open review; `NOT_FOUND` for any other id.
    fn open_review(&self, id: &str) -> Result<ImportBatchRow, ApiError> {
        let batch = self.batch(id)?;
        if batch.status != wire(ImportStatus::Staged) || !batch.is_local {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "no open review has this id",
            ));
        }
        Ok(batch)
    }

    fn check_same_file(&self, id: &str, sha256: &str) -> Result<(), ApiError> {
        let review = self
            .open_review(id)
            .map_err(not_found_on("replacesBatchId"))?;
        if review.file_sha256 == sha256 {
            return Ok(());
        }
        Err(field_error(
            ErrorCode::Validation,
            "replacesBatchId",
            "notAllowed",
            "the review is of another file",
        ))
    }

    /// Prepares a review again for another account, from its stored rows.
    pub(crate) fn move_review(
        &mut self,
        input: &ImportAccountSetInput,
    ) -> Result<ImportBatchDto, ApiError> {
        let batch = self.open_review(&input.batch_id)?;
        let account = self.importable_account(&input.account_id)?;
        let rows = self.store.import_rows(&batch.id)?;
        // The stored amounts are in the first account's (N-544).
        if rows
            .iter()
            .any(|r| r.currency_code != account.currency_code)
        {
            return Err(field_error(
                ErrorCode::CurrencyMismatch,
                "accountId",
                "currencyMismatch",
                "the review's amounts are in another currency",
            ));
        }
        let enricher = self.import_enricher()?;
        let names = self.names_of(batch.profile_id.as_deref().unwrap_or_default())?;
        self.store.write(|w| {
            w.move_import_batch(&batch.id, &account.id)?;
            if let Some(id) = &batch.profile_id
                && batch.extractor == "builtin"
            {
                w.set_local_setting(&last_account_key(id), &account.id)?;
            }
            for mut row in rows {
                prepare(&mut row, &account.id, &names, &enricher)?;
                w.reset_import_row(&row)?;
            }
            self.match_reviews(w, None)
        })?;
        self.import_batch_dto(&batch.id)
    }

    /// Deletes a review. Its format stays.
    pub(crate) fn discard_review(&mut self, id: &str) -> Result<(), ApiError> {
        let batch = self.open_review(id)?;
        self.store.write(|w| w.delete_import_review(&batch.id))?;
        // Apart, so that nothing wrong with the others keeps it. Their rows that it left undecided
        // wait until the next change matches them.
        if let Err(e) = self.store.write(|w| self.match_reviews(w, None)) {
            tracing::warn!(code = ?e.code, "the other reviews were not matched after a discard");
        }
        Ok(())
    }

    pub(crate) fn has_open_review(&self, account_id: &str) -> Result<bool, ApiError> {
        let open = self.store.open_import_batches()?;
        Ok(open
            .iter()
            .any(|b| b.account_id.as_deref() == Some(account_id)))
    }

    /// Compares every open review with the ledger, with each other and with earlier imports, and
    /// stores what the app proposes. What the user decided stays.
    fn match_reviews(&self, w: &Write<'_>, run: Option<&ImportRun>) -> Result<(), ApiError> {
        let mut before = HashMap::new();
        for batch in self.store.open_import_batches()? {
            let rows = self.store.import_rows(&batch.id)?;
            before.extend(rows.into_iter().map(|r| (r.id, r.outcome)));
        }
        let matches = self.import_match()?;
        let ids: Vec<String> = matches.iter().map(|m| m.row_id.clone()).collect();
        let mut shown: HashMap<String, Vec<ImportCandidateRow>> = HashMap::new();
        for c in self.store.import_candidates(&ids)? {
            shown.entry(c.row_id.clone()).or_default().push(c);
        }
        if let Some(run) = run {
            run.step(ImportStep::Preparing, u32::try_from(matches.len()).ok())?;
        }
        for (done, m) in (0..).zip(matches) {
            if let Some(run) = run {
                run.advance(done)?;
            }
            let old = before
                .remove(&m.row_id)
                .ok_or_else(|| ApiError::internal("a match for a row of no open review"))?;
            let candidates = candidate_rows(&m);
            if shown.remove(&m.row_id).unwrap_or_default() != candidates {
                w.set_import_candidates(&m.row_id, &candidates)?;
            }
            let new = outcome(m.proposal, &old);
            let new = ImportOutcome {
                line_key: Some(m.line_key),
                seen_before: m.seen_before.map(wire),
                ..new
            };
            if new != old {
                w.update_import_outcome(&m.row_id, &new)?;
            }
        }
        Ok(())
    }
}

/// What a proposal decides; what the user decided stays.
fn outcome(proposal: Option<Proposal>, old: &ImportOutcome) -> ImportOutcome {
    use ImportDecision as D;
    let Some(proposal) = proposal else {
        return old.clone();
    };
    let auto = |decision: ImportDecision| ImportOutcome {
        decided_by: Some("auto".to_owned()),
        ..undecided(decision)
    };
    match proposal {
        Proposal::Skip => auto(D::Skip),
        Proposal::Merge { entry_id } => ImportOutcome {
            matched_entry_id: Some(entry_id),
            ..auto(D::Merge)
        },
        Proposal::Transfer { account_id, row_id } => ImportOutcome {
            transfer_account_id: Some(account_id),
            paired_row_id: Some(row_id),
            ..auto(D::Transfer)
        },
        Proposal::InstallmentKnown { installment_id } => ImportOutcome {
            installment_id: Some(installment_id),
            ..auto(D::InstallmentKnown)
        },
        Proposal::InstallmentPurchase => auto(D::InstallmentPurchase),
        Proposal::Create { recurring_rule_id } => ImportOutcome {
            recurring_rule_id,
            ..auto(D::Create)
        },
        Proposal::Pending(reason) => ImportOutcome {
            pending_reason: Some(wire(match reason {
                Pending::ChooseMatch => ImportPendingReason::ChooseMatch,
                Pending::AccountMissing => ImportPendingReason::AccountMissing,
                Pending::ChooseInstallment => ImportPendingReason::ChooseInstallment,
            })),
            ..undecided(D::Pending)
        },
    }
}

/// `decision`, with nothing that it points at.
fn undecided(decision: ImportDecision) -> ImportOutcome {
    ImportOutcome {
        line_key: None,
        seen_before: None,
        decision: wire(decision),
        pending_reason: None,
        decided_by: None,
        matched_entry_id: None,
        transfer_account_id: None,
        paired_row_id: None,
        installment_id: None,
        recurring_rule_id: None,
    }
}

fn candidate_rows(m: &ImportMatch) -> Vec<ImportCandidateRow> {
    let rows = (0..).zip(&m.candidates);
    rows.map(|(position, c)| candidate_row(&m.row_id, position, c))
        .collect()
}

fn candidate_row(row_id: &str, position: i64, c: &MatchCandidate) -> ImportCandidateRow {
    let mut row = ImportCandidateRow {
        row_id: row_id.to_owned(),
        position,
        kind: String::new(),
        entry_id: None,
        staged_row_id: None,
        installment_id: None,
        recurring_rule_id: None,
        occurrence_date: None,
        score: c.score,
        not_convertible_reason: None,
        taken_by_row_id: None,
        is_used_by_earlier: false,
    };
    match &c.taken {
        Some(TakenBy::Row(id)) => row.taken_by_row_id = Some(id.clone()),
        Some(TakenBy::EarlierImport) => row.is_used_by_earlier = true,
        None => {}
    }
    let kind = match &c.target {
        MatchTarget::Duplicate { entry_id } => {
            row.entry_id = Some(entry_id.clone());
            ImportCandidateKind::Duplicate
        }
        MatchTarget::RecordedTransfer { entry_id } => {
            row.entry_id = Some(entry_id.clone());
            ImportCandidateKind::RecordedTransfer
        }
        MatchTarget::Convertible { entry_id } => {
            row.entry_id = Some(entry_id.clone());
            ImportCandidateKind::Convertible
        }
        MatchTarget::WholePurchase { entry_id } => {
            row.entry_id = Some(entry_id.clone());
            ImportCandidateKind::WholePurchase
        }
        MatchTarget::NotConvertible { entry_id, reason } => {
            row.entry_id = Some(entry_id.clone());
            row.not_convertible_reason = Some(wire(match reason {
                NotConvertible::Shared => ImportNotConvertible::Shared,
                NotConvertible::Refund => ImportNotConvertible::Refund,
                NotConvertible::InstallmentPurchase => ImportNotConvertible::InstallmentPurchase,
                NotConvertible::Reconciled => ImportNotConvertible::Reconciled,
                NotConvertible::PaysRecurring => ImportNotConvertible::PaysRecurring,
            }));
            ImportCandidateKind::NotConvertible
        }
        MatchTarget::StagedRow { row_id } => {
            row.staged_row_id = Some(row_id.clone());
            ImportCandidateKind::StagedRow
        }
        MatchTarget::Installment { installment_id } => {
            row.installment_id = Some(installment_id.clone());
            ImportCandidateKind::Installment
        }
        MatchTarget::Recurring {
            rule_id,
            occurrence_date,
        } => {
            row.recurring_rule_id = Some(rule_id.clone());
            row.occurrence_date = Some(occurrence_date.to_string());
            ImportCandidateKind::Recurring
        }
    };
    row.kind = wire(kind);
    row
}

/// The first and last day of its movements.
fn period(statement: &Statement) -> (Option<String>, Option<String>) {
    let movements = statement.rows.iter().filter(|r| !r.is_skipped);
    let dates = movements.filter_map(|r| r.date);
    let text = |d: Option<mrk_domain::recurring::Date>| d.map(|d| d.to_string());
    (text(dates.clone().min()), text(dates.max()))
}

/// What the format remembers each category name of its files to mean.
struct Names(HashMap<String, Vec<ImportMappingRow>>);

impl Names {
    fn category(&self, name: &str, amount: Money) -> FileCategory<'_> {
        let side = if amount.minor < 0 {
            "charges"
        } else {
            "credits"
        };
        let named = self.0.get(&normalize_name(name)).into_iter().flatten();
        named
            .filter(|m| m.applies_to == side || m.applies_to == "both")
            .find_map(|m| m.category_id.as_deref())
            .map_or(FileCategory::Unknown, FileCategory::Known)
    }
}

/// A line of the file as a row that nothing has matched yet.
fn staged_row(
    line: StatementRow,
    batch_id: &str,
    account: &AccountRow,
    names: &Names,
    enricher: &ImportEnricher,
) -> Result<ImportRowRow, ApiError> {
    let cut = |text: String| recorded_description(&text).to_owned();
    let issues = line.issues.into_iter().map(|mut issue| {
        issue.cell = issue.cell.map(cut);
        issue_dto(issue)
    });
    let issues: Vec<ImportIssueDto> = issues.collect();
    let mut row = ImportRowRow {
        id: new_id(),
        batch_id: batch_id.to_owned(),
        row_no: i64::from(line.line),
        source_category: line.category.filter(|c| !c.trim().is_empty()).map(cut),
        txn_date: line.date.map(|d| d.to_string()),
        description: cut(line.description),
        amount_minor: line.amount.map(|a| a.minor),
        currency_code: account.currency_code.clone(),
        category_id: None,
        category_source: None,
        rule_id: None,
        memo: None,
        status: None,
        installment_no: line.installment.map(|(number, _)| i64::from(number)),
        installment_total: line.installment.map(|(_, total)| i64::from(total)),
        first_due_month: None,
        issues_json: serde_json::to_string(&issues).map_err(ApiError::internal)?,
        is_set_aside: line.is_skipped,
        outcome: undecided(ImportDecision::Pending),
    };
    prepare(&mut row, &account.id, names, enricher)?;
    Ok(row)
}

/// Decides what doesn't depend on other rows: its category, note and status, and that a line the
/// reader set aside is skipped.
fn prepare(
    row: &mut ImportRowRow,
    account_id: &str,
    names: &Names,
    enricher: &ImportEnricher,
) -> Result<(), ApiError> {
    row.outcome = if row.is_set_aside {
        ImportOutcome {
            decided_by: Some("auto".to_owned()),
            ..undecided(ImportDecision::Skip)
        }
    } else {
        undecided(ImportDecision::Pending)
    };
    (row.category_id, row.category_source, row.rule_id) = (None, None, None);
    (row.memo, row.status, row.first_due_month) = (None, None, None);
    let (Some(date), Some(minor)) = (&row.txn_date, row.amount_minor) else {
        return Ok(());
    };
    let amount = Money::new(minor, currency_code(&row.currency_code)?);
    let enriched = enricher.enrich(&EnrichLine {
        description: &row.description,
        amount,
        account_id,
        date: date.parse().map_err(ApiError::internal)?,
        file_category: match &row.source_category {
            Some(name) => names.category(name, amount),
            None => FileCategory::Absent,
        },
    });
    if let Some(c) = enriched.category {
        row.category_id = Some(c.category_id);
        row.category_source = Some(wire(c.source));
        row.rule_id = c.rule_id;
    }
    row.memo = enriched.memo.map(|m| m.value);
    row.status = enriched.status.map(|s| wire(s.value));
    Ok(())
}
