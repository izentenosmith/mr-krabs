//! Preparing the review of a bank's file (REQ-511): what `import_stage` stores, and what the app
//! proposes for each row. Nothing here writes to the ledger; only Commit does (DEC-501 Q3).
//! `import_review_read` shows it.

use std::collections::{HashMap, HashSet};

use mrk_import::statement::{Statement, StatementRow, recorded_description};
use mrk_money::CurrencyCode;
use mrk_store::{
    AccountRow, ImportBatchRow, ImportCandidateRow, ImportOutcome, ImportRowRow, Write,
};

use crate::FieldReason;
use crate::api::{
    ImportAccountSetInput, ImportBatchDto, ImportCandidateKind, ImportDecision, ImportIssueDto,
    ImportKind, ImportNotConvertible, ImportPendingReason, ImportSeenBefore, ImportStageInput,
    ImportStatus, ImportStep,
};
use crate::import_checks::checks_json;
use crate::import_match::{
    ImportMatch, MatchCandidate, MatchTarget, NotConvertible, Pending, Proposal, TakenBy,
};
use crate::import_places::Places;
use crate::import_prepare::{Preparer, is_left_out, undecided};
use crate::import_read::open_import_file;
use crate::import_split::split_json;
use crate::imports::{built_in, check_currency, issue_dto, last_account_key};
use crate::recurring::ItemTaken;
use crate::support::{check_id, currency_code, field_error, new_id, not_found_on, wire};
use crate::{ApiError, App, ErrorCode, ImportRun};

impl App {
    /// Reads a file and leaves its review ready, format included, or nothing at all.
    pub(crate) fn stage(&mut self, input: &ImportStageInput) -> Result<ImportBatchDto, ApiError> {
        let run = self.imports.begin(ImportStep::Reading, None);
        let account = self.importable_account("accountId", &input.account_id)?;
        let currency = built_in(&account.currency_code)?;
        let file = open_import_file(&input.path, input.password.as_ref())?;
        check_currency(&file, currency)?;
        if let Some(id) = &input.replaces_batch_id {
            self.check_same_file(id, file.sha256(), ImportKind::Statement)?;
        }
        let format = self.import_format(&file, &input.profile, &account.name)?;
        let statement = file.read(&format, currency, &run)?;

        let total = u32::try_from(statement.rows.len()).ok();
        run.step(ImportStep::Matching, total)?;
        let preparer = self.preparer(Places::one_account(&account.id), Some(format.id()), None)?;
        let mut batch = ImportBatchRow {
            id: new_id(),
            account_id: Some(account.id.clone()),
            file_name: file.file_name().to_owned(),
            file_sha256: file.sha256().to_owned(),
            extractor: format.extractor().to_owned(),
            status: wire(ImportStatus::Staged),
            closing_minor: statement.closing_balance.map(|b| b.minor),
            checks_json: checks_json(&statement.totals)?,
            // Always as long, so that it sorts as text.
            created_at: format!("{:.6}", jiff::Timestamp::now()),
            ..ImportBatchRow::default()
        };
        (batch.period_start, batch.period_end) = period(&statement);
        let usual = self.usual_split(&account)?;
        batch.arrived_split_json = split_json(usual.as_ref())?;
        let mut rows = Vec::with_capacity(statement.rows.len());
        for (done, line) in (0..).zip(statement.rows) {
            run.advance(done)?;
            let mut row = staged_row(line, &batch.id, &account, &preparer)?;
            self.share_as_usual(&mut row, &account, usual.as_ref())?;
            rows.push(row);
        }
        self.keep_new_review(&run, input.replaces_batch_id.as_deref(), |w| {
            let profile_id = App::keep_import_format(w, &format)?;
            if file.layout().is_some() {
                w.set_local_setting(&last_account_key(&profile_id), &account.id)?;
            }
            batch.profile_id = Some(profile_id);
            w.insert_import_batch(&batch)?;
            w.insert_import_rows(&rows)?;
            Ok(())
        })?;
        self.import_batch_dto(&batch.id)
    }

    /// Saves a new review with its rows, in place of the one it `replaces`, and matches it.
    pub(crate) fn keep_new_review(
        &self,
        run: &ImportRun,
        replaces: Option<&str>,
        insert: impl FnOnce(&Write<'_>) -> Result<(), ApiError>,
    ) -> Result<(), ApiError> {
        let saved = self.store.write(|w| {
            if let Some(id) = replaces {
                w.delete_import_review(id)?;
            }
            insert(w)?;
            self.match_reviews(w, Some(run))?;
            // Before the commit: a cancel that was accepted leaves nothing.
            run.finish()
        });
        // One that failed can have left the file's text in the log too.
        if saved.is_err() || replaces.is_some() {
            self.forget_deleted_text();
        }
        saved
    }

    pub(crate) fn importable_account(&self, field: &str, id: &str) -> Result<AccountRow, ApiError> {
        check_id(id)?;
        let account = self.store.account(id)?.ok_or_else(|| {
            let message = format!("no account {id}");
            field_error(ErrorCode::NotFound, field, FieldReason::NotFound, message)
        })?;
        let refused =
            |reason, message| Err(field_error(ErrorCode::Validation, field, reason, message));
        if account.is_archived {
            return refused(FieldReason::Archived, "the account is archived");
        }
        if account.system_role.is_some() {
            return refused(
                FieldReason::NotAllowed,
                "no bank has a file of this account",
            );
        }
        Ok(account)
    }

    /// The same for a workbook, which moves the opening balance of each account it goes to.
    pub(crate) fn account_for_workbook(
        &self,
        field: &str,
        id: &str,
    ) -> Result<AccountRow, ApiError> {
        let account = self.importable_account(field, id)?;
        if self.is_closed_to_me(&account)? {
            return Err(field_error(
                ErrorCode::Validation,
                field,
                FieldReason::OwnerOnly,
                "only its owner changes what is on this account",
            ));
        }
        Ok(account)
    }

    /// An open review; `NOT_FOUND` for any other id.
    pub(crate) fn open_review(&self, id: &str) -> Result<ImportBatchRow, ApiError> {
        let batch = self.batch(id)?;
        if batch.status != wire(ImportStatus::Staged) || !batch.is_local {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "no open review has this id",
            ));
        }
        Ok(batch)
    }

    /// A review is replaced by another reading of the same kind of its file.
    pub(crate) fn check_same_file(
        &self,
        id: &str,
        sha256: &str,
        kind: ImportKind,
    ) -> Result<(), ApiError> {
        let review = self
            .open_review(id)
            .map_err(not_found_on("replacesBatchId"))?;
        let is_workbook = review.workbook_year.is_some();
        if review.file_sha256 == sha256 && is_workbook == (kind == ImportKind::Workbook) {
            return Ok(());
        }
        Err(field_error(
            ErrorCode::Validation,
            "replacesBatchId",
            FieldReason::NotAllowed,
            "the review is of another file",
        ))
    }

    /// Prepares a review again for another account, from its stored rows.
    pub(crate) fn move_review(
        &mut self,
        input: &ImportAccountSetInput,
    ) -> Result<ImportBatchDto, ApiError> {
        let batch = self.open_review(&input.batch_id)?;
        if batch.workbook_year.is_some() {
            return Err(field_error(
                ErrorCode::Validation,
                "batchId",
                FieldReason::NotAllowed,
                "a workbook's account is changed on its page",
            ));
        }
        let account = self.importable_account("accountId", &input.account_id)?;
        let rows = self.store.import_rows(&batch.id)?;
        // The stored amounts are in the first account's (N-544).
        if rows
            .iter()
            .any(|r| r.currency_code != account.currency_code)
        {
            return Err(field_error(
                ErrorCode::CurrencyMismatch,
                "accountId",
                FieldReason::CurrencyMismatch,
                "the review's amounts are in another currency",
            ));
        }
        let places = Places::one_account(&account.id);
        let preparer = self.preparer(places, batch.profile_id.as_deref(), None)?;
        let usual = self.usual_split(&account)?;
        let arrived = split_json(usual.as_ref())?;
        self.store.write(|w| {
            w.move_import_batch(&batch.id, &account.id, arrived.as_deref())?;
            if let Some(id) = &batch.profile_id
                && batch.extractor == "builtin"
            {
                w.set_local_setting(&last_account_key(id), &account.id)?;
            }
            for mut row in rows {
                preparer.prepare(&mut row)?;
                self.share_as_usual(&mut row, &account, usual.as_ref())?;
                w.update_import_row(&row)?;
            }
            self.match_reviews(w, None)
        })?;
        self.import_batch_dto(&batch.id)
    }

    /// Deletes a review. Its format stays.
    pub(crate) fn discard_review(&mut self, id: &str) -> Result<(), ApiError> {
        let batch = self.open_review(id)?;
        self.store.write(|w| w.delete_import_review(&batch.id))?;
        self.rematch_reviews();
        self.forget_deleted_text();
        Ok(())
    }

    /// What was deleted is zeros in the database, but the log still has it (DEC-549). The review
    /// is gone already, so a log that can't be emptied is no error.
    pub(crate) fn forget_deleted_text(&self) {
        if self.store.empty_log().is_err() {
            tracing::warn!("the write-ahead log was not emptied");
        }
    }

    /// Matches every open review after a change made elsewhere. Apart from that change, so that
    /// nothing wrong with a review keeps it: their rows wait until the next one matches them.
    pub(crate) fn rematch_reviews(&self) {
        if let Err(e) = self.store.write(|w| self.match_reviews(w, None)) {
            tracing::warn!(code = ?e.code, "the open reviews were not matched");
        }
    }

    pub(crate) fn has_open_review(&self, account_id: &str) -> Result<bool, ApiError> {
        Ok(self.store.is_under_review(account_id)?)
    }

    /// Compares every open review with the ledger, with each other and with earlier imports, and
    /// stores what the app proposes. What the user decided stays.
    pub(crate) fn match_reviews(
        &self,
        w: &Write<'_>,
        run: Option<&ImportRun>,
    ) -> Result<(), ApiError> {
        let open = self.store.open_import_batches()?;
        if open.is_empty() {
            return Ok(());
        }
        self.close_unmatched_workbooks(w, &open)?;
        let mut before = HashMap::new();
        let accounts = self.store.accounts()?.into_iter();
        let archived: HashSet<String> = accounts.filter(|a| a.is_archived).map(|a| a.id).collect();
        // A workbook doesn't take the others, as if they were archived (DEC-593).
        let open_to_me = self.accounts_open_to_me()?;
        let mut of_a_workbook = HashSet::new();
        for batch in open {
            let places = self.places(&batch)?;
            let closed_in = |r: &ImportRowRow| {
                let account = places.account_of(r);
                let is_archived = account.is_some_and(|id| archived.contains(id));
                (
                    is_archived,
                    account.is_some_and(|id| !open_to_me.contains(id)),
                )
            };
            let rows = self.store.import_rows(&batch.id)?;
            if batch.workbook_year.is_some() {
                of_a_workbook.extend(rows.iter().map(|r| r.id.clone()));
            }
            before.extend(rows.into_iter().map(|r| (r.id.clone(), (closed_in(&r), r))));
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
        let mut is_freeing = false;
        let mut paying = Vec::new();
        for (done, m) in (0..).zip(matches) {
            if let Some(run) = run {
                run.advance(done)?;
            }
            let ((is_archived, is_owner_only), row) = before
                .remove(&m.row_id)
                .ok_or_else(|| ApiError::internal("a match for a row of no open review"))?;
            let candidates = candidate_rows(&m);
            let known = shown.remove(&m.row_id).unwrap_or_default();
            if known != candidates {
                w.set_import_candidates(&m.row_id, &candidates)?;
            }
            let mut new = ImportOutcome {
                line_key: Some(m.line_key),
                seen_before: m.seen_before.map(wire),
                ..outcome(m.proposal, &row.outcome)
            };
            let other = new.transfer_account_id.as_ref();
            // Whichever of the two is the workbook's.
            let is_in_workbook = of_a_workbook.contains(&m.row_id)
                || new
                    .paired_row_id
                    .as_ref()
                    .is_some_and(|id| of_a_workbook.contains(id));
            let is_closed = is_archived
                || other.is_some_and(|id| archived.contains(id))
                || is_in_workbook
                    && (is_owner_only || other.is_some_and(|id| !open_to_me.contains(id)));
            if is_closed && new.paired_row_id.is_some() && new.decided_by.as_deref() == Some("auto")
            {
                // No transfer can be recorded there until the account is back, or shared whole.
                new = ImportOutcome {
                    line_key: new.line_key,
                    seen_before: new.seen_before,
                    pending_reason: Some(wire(ImportPendingReason::AccountMissing)),
                    decided_by: Some("auto".to_owned()),
                    ..undecided(ImportDecision::Pending)
                };
            } else if is_news(&row.outcome, &new, &known, &candidates) {
                let seen = ImportRowRow {
                    outcome: new,
                    ..row.clone()
                };
                new = back_to_the_user(&seen, &candidates);
                is_freeing = true;
            }
            let taken = ItemTaken::from_json(row.item_json.as_deref());
            if taken.is_err() && new.recurring_rule_id.is_some() {
                // What the user saw is lost, and what the item has now may be something else.
                let seen = ImportRowRow {
                    outcome: new,
                    ..row.clone()
                };
                new = back_to_the_user(&seen, &candidates);
            }
            let taken = taken.ok().flatten();
            if new != row.outcome {
                w.update_import_outcome(&m.row_id, &new)?;
            }
            match new.recurring_rule_id {
                // What it took stays, whatever the item is now (N-549).
                Some(id) if taken.is_none_or(|t| t.rule_id != id) => paying.push((m.row_id, id)),
                None if row.item_json.is_some() => w.set_import_row_item(&m.row_id, None)?,
                _ => {}
            }
        }
        self.take_items(w, &paying)?;
        if is_freeing {
            w.release_import_pairs()?;
        }
        Ok(())
    }

    /// Keeps for each row what the item it starts to pay has now (N-549).
    fn take_items(&self, w: &Write<'_>, paying: &[(String, String)]) -> Result<(), ApiError> {
        let items = self.item_facts(&paying.iter().map(|(_, id)| id.as_str()).collect())?;
        for (row_id, id) in paying {
            let Some(item) = items.get(id) else {
                continue;
            };
            let taken = serde_json::to_string(&ItemTaken {
                rule_id: id.clone(),
                category_id: item.category_id.clone(),
                split: item.split.clone(),
            });
            let taken = taken.map_err(ApiError::internal)?;
            w.set_import_row_item(row_id, Some(&taken))?;
        }
        Ok(())
    }
}

/// Whether a line that would be a new transaction may have been recorded meanwhile, by hand or by
/// another import, and nobody has been asked about it (X-506). What the row was shown isn't asked
/// again, whichever row the app gives it to.
fn is_news(
    old: &ImportOutcome,
    new: &ImportOutcome,
    known: &[ImportCandidateRow],
    candidates: &[ImportCandidateRow],
) -> bool {
    let is_new = |o: &ImportOutcome| {
        use ImportDecision as D;
        let new = [
            D::Create,
            D::Transfer,
            D::InstallmentPurchase,
            D::InstallmentRest,
        ];
        new.iter().any(|d| wire(*d) == o.decision)
    };
    if !is_new(old) || !is_new(new) {
        return false;
    }
    let imported = Some(wire(ImportSeenBefore::Imported));
    let was_imported = old.seen_before == imported;
    if new.seen_before == imported && !was_imported {
        return true;
    }
    // The user who brings back a line already imported knows about that import's, though a line
    // left out was shown no match.
    let is_known =
        |c: &ImportCandidateRow| was_imported && known.is_empty() && c.is_used_by_earlier;
    let recorded = |c: &ImportCandidateRow| c.entry_id.clone().or(c.installment_id.clone());
    let shown: HashSet<String> = known.iter().filter_map(recorded).collect();
    let mut found = candidates
        .iter()
        .filter(|c| !is_known(c))
        .filter_map(recorded);
    found.any(|id| !shown.contains(&id))
}

pub(crate) fn is_free(c: &ImportCandidateRow) -> bool {
    c.taken_by_row_id.is_none() && !c.is_used_by_earlier
}

/// A row to decide again. The app doesn't record it as new by itself meanwhile.
pub(crate) fn back_to_the_user(
    row: &ImportRowRow,
    candidates: &[ImportCandidateRow],
) -> ImportOutcome {
    let has_match = candidates.iter().any(|c| {
        c.taken_by_row_id.is_none() && (c.entry_id.is_some() || c.installment_id.is_some())
    });
    let is_transfer = row.outcome.decision == wire(ImportDecision::Transfer);
    let reason = match (has_match, is_transfer) {
        (true, _) => Some(ImportPendingReason::ChooseMatch),
        (false, true) => Some(ImportPendingReason::AccountMissing),
        (false, false) => None,
    };
    let who = if is_left_out(row) { "user" } else { "auto" };
    ImportOutcome {
        line_key: row.outcome.line_key.clone(),
        seen_before: row.outcome.seen_before.clone(),
        // Else the one that matching has just given.
        pending_reason: reason
            .map(wire)
            .or_else(|| row.outcome.pending_reason.clone()),
        decided_by: Some(who.to_owned()),
        ..undecided(ImportDecision::Pending)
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
    // The other side of a transfer that the user undid waits until it fits something.
    let is_freed = old.decision == wire(D::Pending) && old.decided_by.as_deref() == Some("auto");
    match proposal {
        Proposal::Create { .. } | Proposal::InstallmentPurchase if is_freed => auto(D::Pending),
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
                Pending::MaybePayment => ImportPendingReason::MaybePayment,
            })),
            decided_by: is_freed.then(|| "auto".to_owned()),
            ..undecided(D::Pending)
        },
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

/// A line of the file as a row that nothing has matched yet.
fn staged_row(
    line: StatementRow,
    batch_id: &str,
    account: &AccountRow,
    preparer: &Preparer,
) -> Result<ImportRowRow, ApiError> {
    let cut = |text: String| recorded_description(&text).to_owned();
    let is_set_aside = line.is_skipped || line.is_zero();
    let issues = line.issues.into_iter().map(|mut issue| {
        issue.cell = issue.cell.map(cut);
        issue_dto(issue)
    });
    let issues: Vec<ImportIssueDto> = issues.collect();
    let currency = currency_code(&account.currency_code)?;
    let mut row = ImportRowRow {
        source_category: line.category.filter(|c| !c.trim().is_empty()).map(cut),
        txn_date: line.date.map(|d| d.to_string()),
        amount_minor: line.amount.map(|a| a.minor),
        installment_no: line.installment.map(|(number, _)| i64::from(number)),
        installment_total: line.installment.map(|(_, total)| i64::from(total)),
        is_set_aside,
        ..new_row(
            batch_id,
            line.line,
            cut(line.description),
            currency,
            &issues,
        )?
    };
    preparer.prepare(&mut row)?;
    Ok(row)
}

/// A row with its text and nothing else read, prepared or decided.
pub(crate) fn new_row(
    batch_id: &str,
    line: u32,
    description: String,
    currency: CurrencyCode,
    issues: &[ImportIssueDto],
) -> Result<ImportRowRow, ApiError> {
    Ok(ImportRowRow {
        id: new_id(),
        batch_id: batch_id.to_owned(),
        row_no: i64::from(line),
        source_category: None,
        sheet_part: None,
        raw_json: None,
        account_id: None,
        txn_date: None,
        description,
        edited_description: None,
        is_flipped: false,
        amount_minor: None,
        currency_code: currency.as_str().to_owned(),
        category_id: None,
        category_source: None,
        rule_id: None,
        memo: None,
        status: None,
        installment_no: None,
        installment_total: None,
        first_due_month: None,
        cash_price_minor: None,
        interest_category_id: None,
        share_mode: None,
        is_share_edited: false,
        item_json: None,
        issues_json: serde_json::to_string(issues).map_err(ApiError::internal)?,
        is_set_aside: false,
        outcome: undecided(ImportDecision::Pending),
    })
}
