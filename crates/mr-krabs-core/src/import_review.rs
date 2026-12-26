//! Preparing the review of a bank's file (REQ-511): what `import_stage` stores, and what the app
//! proposes for each row. Nothing here writes to the ledger; only Commit does (DEC-501 Q3).
//! `import_review_read` shows it.

use std::collections::HashMap;

use mrk_import::statement::{Statement, StatementRow, recorded_description};
use mrk_store::{
    AccountRow, ImportBatchRow, ImportCandidateRow, ImportOutcome, ImportRowRow, Write,
};

use crate::api::{
    ImportBatchDto, ImportCandidateKind, ImportDecision, ImportIssueDto, ImportNotConvertible,
    ImportPendingReason, ImportStageInput, ImportStatus, ImportStep,
};
use crate::import_enrich::{EnrichLine, FileCategory, ImportEnricher};
use crate::import_match::{
    ImportMatch, MatchCandidate, MatchTarget, NotConvertible, Pending, Proposal, TakenBy,
};
use crate::import_read::open_import_file;
use crate::imports::{built_in, issue_dto};
use crate::support::{check_id, field_error, new_id, wire};
use crate::{ApiError, App, ErrorCode, ImportRun};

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
        run.step(ImportStep::Matching, total)?;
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
            self.match_reviews(w, &run)?;
            // Before the commit: a cancel that was accepted leaves nothing.
            run.finish()
        })?;
        self.import_batch_dto(&batch.id)
    }

    fn importable_account(&self, id: &str) -> Result<AccountRow, ApiError> {
        check_id(id)?;
        self.store.account(id)?.ok_or_else(|| {
            let message = format!("no account {id}");
            field_error(ErrorCode::NotFound, "accountId", "notFound", message)
        })
    }

    /// Compares every open review with the ledger, with each other and with earlier imports, and
    /// stores what the app proposes. What the user decided stays.
    fn match_reviews(&self, w: &Write<'_>, run: &ImportRun) -> Result<(), ApiError> {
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
        run.step(ImportStep::Preparing, u32::try_from(matches.len()).ok())?;
        for (done, m) in (0..).zip(matches) {
            run.advance(done)?;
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
    let outcome = if line.is_skipped {
        ImportOutcome {
            decided_by: Some("auto".to_owned()),
            ..undecided(ImportDecision::Skip)
        }
    } else {
        undecided(ImportDecision::Pending)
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
        issues_json: serde_json::to_string(&issues).map_err(ApiError::internal)?,
        is_set_aside: line.is_skipped,
        outcome,
    })
}
