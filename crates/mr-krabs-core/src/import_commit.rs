//! Recording a review (REQ-512): every row becomes what the review shows, in one transaction, or
//! nothing does and the rows that need the user go back to them.

use std::collections::{HashMap, HashSet};

use mrk_money::format_plain_es_cl;
use mrk_store::{
    ImportBatchRow, ImportCandidateRow, ImportChangeRow, ImportOutcome, ImportRowRow,
    ImportRowShareRow, PostingRow, StoreError, Visibility, Write,
};

use crate::api::{
    CategoryTxInput, ImportCandidateKind as Kind, ImportCommitDto, ImportDecision,
    ImportPendingReason, ImportStatus, ImportStep, InstallmentPurchaseInput, LegStatus, MoneyInput,
    NewTxInput, RefundInput, SplitInput, TransferInput,
};
use crate::import_edit::{OpenReview, by_the_user};
use crate::import_prepare::{is_left_out, undecided};
use crate::import_review_read::{Shown, show_all};
use crate::imports::built_in;
use crate::support::wire;
use crate::transactions::check_input;
use crate::{ApiError, App, ErrorCode, ImportRun};

/// Why a review wasn't recorded.
enum Stop {
    /// These rows need the user again.
    NeedsReview(Vec<String>),
    Failed(ApiError),
}

impl From<ApiError> for Stop {
    fn from(e: ApiError) -> Self {
        Self::Failed(e)
    }
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Self {
        Self::Failed(e.into())
    }
}

/// What one row did to the ledger.
struct Written {
    /// The transaction it wrote or joined.
    entry_id: String,
    vis: Visibility,
    /// What it changed in rows that were there before.
    changes: Vec<Change>,
}

struct Change {
    entity: &'static str,
    id: String,
    /// Each field with its JSON before and after.
    fields: Vec<(&'static str, String, String)>,
}

type Candidates = HashMap<String, Vec<ImportCandidateRow>>;

impl App {
    pub(crate) fn commit_review(&mut self, id: &str) -> Result<ImportCommitDto, ApiError> {
        let run = self.imports.begin(ImportStep::Matching, None);
        let review = self.review_to_change(id)?;
        let lost = lost_since(&show_all(&review.rows, &review.context)?)?;
        let shown = self.candidates_of(&review.rows)?;
        let saved = if review.account.is_archived || !lost.is_empty() {
            Err(Stop::NeedsReview(lost))
        } else {
            self.store.write(|w| {
                self.match_reviews(w, Some(&run))?;
                self.save_review(w, &review, &shown, &run)
            })
        };
        match saved {
            Ok(()) => {}
            Err(Stop::Failed(e)) => return Err(e),
            Err(Stop::NeedsReview(row_ids)) => {
                // A cancel that was accepted leaves the review alone too.
                run.finish()?;
                self.send_back(&review, &row_ids)?;
                return Ok(ImportCommitDto::NeedsReview {
                    row_ids,
                    budgets_changed: false,
                });
            }
        }
        self.rematch_reviews();
        self.forget_deleted_text();
        Ok(ImportCommitDto::Committed {
            batch: Box::new(self.import_batch_dto(id)?),
        })
    }

    fn candidates_of(&self, rows: &[ImportRowRow]) -> Result<Candidates, ApiError> {
        let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
        let mut out = Candidates::new();
        for c in self.store.import_candidates(&ids)? {
            out.entry(c.row_id.clone()).or_default().push(c);
        }
        Ok(out)
    }

    /// Leaves these rows to the user, with what they may be now.
    fn send_back(&self, review: &OpenReview, row_ids: &[String]) -> Result<(), ApiError> {
        if row_ids.is_empty() {
            return Ok(());
        }
        self.store.write(|w| {
            self.match_reviews(w, None)?;
            let candidates = self.candidates_of(&review.rows)?;
            for row in self.store.import_rows_of(row_ids)? {
                let now = candidates
                    .get(&row.id)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let outcome = back_to_the_user(&row, now);
                w.update_import_outcome(&row.id, &outcome)?;
            }
            // The other side of a transfer that went back waits too.
            w.release_import_pairs()?;
            Ok(())
        })
    }

    /// Writes the review, matched again just now. `before` and `shown` are how the user left it.
    fn save_review(
        &self,
        w: &Write<'_>,
        before: &OpenReview,
        shown: &Candidates,
        run: &ImportRun,
    ) -> Result<(), Stop> {
        let review = self.review_to_change(&before.batch.id)?;
        let rows = show_all(&review.rows, &review.context)?;
        let now = self.candidates_of(&review.rows)?;
        let none = Vec::new();
        let mut back = Vec::new();
        for (old, row) in before.rows.iter().zip(&rows) {
            let of = |c: &'_ Candidates| c.get(&old.id).unwrap_or(&none).clone();
            if row.decision == ImportDecision::Pending
                || !is_same_choice(&old.outcome, &row.row.outcome)
                || !still_holds(row, &of(shown), &of(&now))
            {
                back.push(old.id.clone());
            }
        }
        if !back.is_empty() {
            return Err(Stop::NeedsReview(back));
        }

        run.step(ImportStep::Saving, u32::try_from(rows.len()).ok())?;
        let mut order: Vec<&Shown<'_>> = rows.iter().collect();
        // By day, so that those of one day stay in the file's order.
        order.sort_by_key(|s| (&s.row.txn_date, s.row.row_no));
        let mut batch = ImportBatchRow {
            status: wire(ImportStatus::Committed),
            committed_at: Some(format!("{:.6}", jiff::Timestamp::now())),
            ..review.batch.clone()
        };
        let mut vis = review.account.log_visibility();
        if review.account.visibility != "shared_full" {
            vis = Visibility::Private;
        }
        let mut changes = Vec::new();
        for (done, row) in (1..).zip(order) {
            let written = match self.write_row(w, &review, row, &now) {
                Ok(written) => written,
                Err(e) if e.code == ErrorCode::Internal => return Err(e.into()),
                // What it uses isn't what it was. The others are tried, to name them all.
                Err(_) => {
                    back.push(row.row.id.clone());
                    continue;
                }
            };
            let count = match (row.is_new(), row.is_written()) {
                (true, _) => &mut batch.created_count,
                (false, true) => &mut batch.merged_count,
                (false, false) => &mut batch.skipped_count,
            };
            *count += 1;
            self.keep_row(w, row, written.as_ref())?;
            if let Some(written) = written {
                if self.is_hidden(&review, row)? || written.vis == Visibility::Private {
                    vis = Visibility::Private;
                }
                units(&mut changes, written.changes);
            }
            run.advance(done)?;
        }
        if !back.is_empty() {
            return Err(Stop::NeedsReview(back));
        }
        self.ensure_balances(true)?;
        self.remember_names(w, &review)?;
        w.insert_import_changes(&batch.id, &changes)?;
        w.clear_import_review(&batch.id)?;
        w.commit_import_batch(&batch, vis)?;
        Ok(())
    }

    /// Whether the other account of a row isn't fully shared.
    fn is_hidden(&self, review: &OpenReview, row: &Shown<'_>) -> Result<bool, ApiError> {
        let other = match row.decision {
            ImportDecision::Transfer => row.row.outcome.transfer_account_id.clone(),
            ImportDecision::Convert => {
                let entry = row
                    .row
                    .outcome
                    .matched_entry_id
                    .as_deref()
                    .unwrap_or_default();
                let legs = self.store.entry_postings(entry)?.into_iter();
                let mut accounts = legs.filter(|l| !l.deleted).filter_map(|l| l.account_id);
                accounts.find(|a| *a != review.account.id)
            }
            _ => None,
        };
        let other = other.map(|id| self.store.account(&id)).transpose()?;
        Ok(other
            .flatten()
            .is_some_and(|a| a.visibility != "shared_full"))
    }

    fn write_row(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
        row: &Shown<'_>,
        candidates: &Candidates,
    ) -> Result<Option<Written>, ApiError> {
        use ImportDecision as D;
        Ok(Some(match row.decision {
            D::Create | D::Transfer => self.create(w, review, row, candidates)?,
            D::InstallmentPurchase | D::InstallmentRest => self.buy(w, review, row)?,
            D::Merge => self.join(w, review, row)?,
            D::Convert => self.convert(w, review, row)?,
            D::Skip | D::InstallmentKnown | D::InOpeningBalance => return Ok(None),
            D::Pending => return Err(ApiError::internal("an undecided row")),
        }))
    }

    /// A new expense, income, refund or transfer.
    fn create(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
        shown: &Shown<'_>,
        candidates: &Candidates,
    ) -> Result<Written, ApiError> {
        let row = shown.row;
        let minor = row.amount_minor.unwrap_or_default();
        let amount = typed(minor.checked_abs(), &row.currency_code)?;
        let account_id = review.account.id.clone();
        let (date, description, memo) = header(row);
        let input = if shown.decision == ImportDecision::Transfer {
            let other = row.outcome.transfer_account_id.clone().unwrap_or_default();
            let (from_account_id, to_account_id) = match minor < 0 {
                true => (account_id, other),
                false => (other, account_id),
            };
            NewTxInput::Transfer(TransferInput {
                from_account_id,
                to_account_id,
                amount,
                date,
                description,
                memo,
                recurring_link: None,
            })
        } else {
            let category_id = shown.category_id.unwrap_or_default().to_owned();
            let categories = review.context.categories.as_ref();
            let is_income = categories.and_then(|c| c.is_income(&category_id)) == Some(true);
            if minor > 0 && !is_income {
                NewTxInput::Refund(RefundInput {
                    account_id,
                    category_id,
                    amount,
                    date,
                    description,
                    memo,
                })
            } else {
                let input = CategoryTxInput {
                    account_id,
                    category_id,
                    amount,
                    date,
                    description,
                    memo,
                    recurring_link: None,
                    split: shown.split.cloned(),
                    attributed_member_id: None,
                };
                match minor < 0 {
                    true => NewTxInput::Expense(input),
                    false => NewTxInput::Income(input),
                }
            }
        };
        let mut changes = Vec::new();
        let paid = row.outcome.recurring_rule_id.as_deref();
        let link = match paid.filter(|_| shown.decision == ImportDecision::Create) {
            None => None,
            Some(rule_id) => {
                let due = due_date(row, candidates.get(&row.id));
                let (write, was_due) = self.pay_item(rule_id)?;
                if due != Some(was_due.as_str()) {
                    return Err(ApiError::new(ErrorCode::Validation, "the item was paid"));
                }
                changes.push(Change {
                    entity: "recurring_rule",
                    id: rule_id.to_owned(),
                    fields: vec![("next_date", json(&was_due)?, json(&write.rule.next_date)?)],
                });
                Some(write)
            }
        };
        let tx = self
            .prepare_entry(&input, check_input(&input)?, link)?
            .imported(&review.batch.id, &review.account.id, status(row));
        self.write_tx(w, &tx)?;
        if let Some(other) = &row.outcome.paired_row_id {
            self.join_other_side(w, other, tx.id())?;
        }
        Ok(Written {
            entry_id: tx.id().to_owned(),
            vis: tx.visibility(),
            changes,
        })
    }

    /// The other side of a transfer, in another review, is now the user's merge with it.
    fn join_other_side(&self, w: &Write<'_>, row_id: &str, entry: &str) -> Result<(), ApiError> {
        for other in self.store.import_rows_of(&[row_id.to_owned()])? {
            let outcome = ImportOutcome {
                line_key: other.outcome.line_key,
                seen_before: other.outcome.seen_before,
                matched_entry_id: Some(entry.to_owned()),
                ..by_the_user(ImportDecision::Merge)
            };
            w.update_import_outcome(&other.id, &outcome)?;
            w.mark_import_choices(&other.batch_id)?;
        }
        Ok(())
    }

    /// A purchase in cuotas; from a later cuota, only the ones that are left, counted from 1.
    fn buy(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
        shown: &Shown<'_>,
    ) -> Result<Written, ApiError> {
        let row = shown.row;
        let purchase = shown.purchase;
        let purchase = purchase.ok_or_else(|| ApiError::internal("a purchase with no cuotas"))?;
        let total = row.installment_total.and_then(|n| u8::try_from(n).ok());
        let left = total.and_then(|total| total.checked_sub(purchase.number)?.checked_add(1));
        let cuota = row.amount_minor.and_then(i64::checked_neg);
        let price = row.cash_price_minor.unwrap_or(purchase.total_minor);
        let (date, description, memo) = header(row);
        let tx = self
            .prepare_installment(&InstallmentPurchaseInput {
                account_id: review.account.id.clone(),
                category_id: shown.category_id.unwrap_or_default().to_owned(),
                price: typed(Some(price), &row.currency_code)?,
                installments: left.ok_or_else(|| ApiError::internal("a count of cuotas"))?,
                installment_amount: typed(cuota, &row.currency_code)?,
                interest_category_id: row.interest_category_id.clone(),
                interest_rate: None,
                budget_mode: None,
                first_due_month: row.first_due_month.clone(),
                date,
                description,
                memo,
                split: shown.split.cloned(),
            })?
            .imported(&review.batch.id, status(row));
        self.write_installment(w, &tx)?;
        Ok(Written {
            entry_id: tx.id().to_owned(),
            vis: tx.visibility(),
            changes: Vec::new(),
        })
    }

    /// Joins a recorded transaction: the bank confirms the leg on its account, nothing else.
    fn join(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
        shown: &Shown<'_>,
    ) -> Result<Written, ApiError> {
        let entry_id = matched(shown)?;
        let vis = self.entry_visibility(&entry_id)?;
        let mut changes = Vec::new();
        for leg in self.store.entry_postings(&entry_id)? {
            let is_own = !leg.deleted && leg.account_id.as_ref() == Some(&review.account.id);
            if is_own && leg.status == Some(wire(LegStatus::Pending)) {
                let new = PostingRow {
                    status: Some(wire(LegStatus::Cleared)),
                    ..leg.clone()
                };
                w.update_posting(&new, vis)?;
                changes.push(posting_change(&leg, &new)?);
            }
        }
        Ok(Written {
            entry_id,
            vis,
            changes,
        })
    }

    /// Makes a recorded expense or income the transfer it was: its category leg moves to the
    /// review's account.
    fn convert(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
        shown: &Shown<'_>,
    ) -> Result<Written, ApiError> {
        let entry_id = matched(shown)?;
        let (mut entry, _) = self.stored_entry(&entry_id)?;
        let legs = self.store.entry_postings(&entry_id)?.into_iter();
        let mut legs = legs.filter(|l| !l.deleted && l.category_id.is_some());
        // The match just made says it has only one.
        let (Some(leg), None) = (legs.next(), legs.next()) else {
            return Err(ApiError::internal("a conversion of several categories"));
        };
        let new = PostingRow {
            leg: "account".to_owned(),
            account_id: Some(review.account.id.clone()),
            category_id: None,
            status: Some(wire(status(shown.row))),
            ..leg.clone()
        };
        let mut change = vec![posting_change(&leg, &new)?];
        // As private as the more private of what it was and what it is.
        let before = self.entry_visibility(&entry_id)?;
        let vis = match review.account.log_visibility() {
            Visibility::Private => Visibility::Private,
            _ => before,
        };
        w.update_posting(&new, vis)?;
        // Only an expense is somebody's.
        if let Some(member) = entry.attributed_member_id.take() {
            w.update_entry(&entry, vis)?;
            change.push(Change {
                entity: "journal_entry",
                id: entry_id.clone(),
                fields: vec![("attributed_member_id", json(&member)?, "null".to_owned())],
            });
        }
        Ok(Written {
            entry_id,
            vis,
            changes: change,
        })
    }

    /// Leaves in the row what it was recorded with: its transaction, category and split, which
    /// don't follow the recurring item any more.
    fn keep_row(
        &self,
        w: &Write<'_>,
        shown: &Shown<'_>,
        written: Option<&Written>,
    ) -> Result<(), ApiError> {
        let entry_id = written.map(|written| written.entry_id.clone());
        let split = shown.split.filter(|_| written.is_some());
        let had_parts = shown.row.share_mode.is_some() && shown.row.is_share_edited;
        if had_parts || split.is_some() {
            let parts = match split {
                Some(split) => self.stored_parts(&shown.row.id, split)?,
                None => Vec::new(),
            };
            w.set_import_row_shares(&shown.row.id, &parts)?;
        }
        w.update_import_row(&ImportRowRow {
            category_id: shown.category_id.map(str::to_owned),
            category_source: shown.category_source.map(wire),
            share_mode: split.map(|s| wire(s.mode)),
            is_share_edited: true,
            outcome: ImportOutcome {
                matched_entry_id: entry_id,
                paired_row_id: None,
                ..shown.row.outcome.clone()
            },
            ..shown.row.clone()
        })?;
        Ok(())
    }

    /// The parts of a split, with the friends that were new by now recorded.
    fn stored_parts(
        &self,
        row_id: &str,
        split: &SplitInput,
    ) -> Result<Vec<ImportRowShareRow>, ApiError> {
        let mut parts = Vec::with_capacity(split.parts.len());
        for part in &split.parts {
            let participant_id = match &part.new_participant_name {
                Some(name) => self.participant_named(name)?,
                None => part.participant_id.clone(),
            };
            parts.push(ImportRowShareRow {
                row_id: row_id.to_owned(),
                member_id: part.member_id.clone(),
                participant_id,
                new_participant_name: None,
                value: part.value.clone(),
            });
        }
        Ok(parts)
    }
}

/// The rows that lost what they had been given. `VALIDATION` when one was never resolved.
fn lost_since(rows: &[Shown<'_>]) -> Result<Vec<String>, ApiError> {
    let mut lost = Vec::new();
    for shown in rows {
        if shown.decision != ImportDecision::Pending {
            continue;
        }
        let row = shown.row;
        // Something is stored that no longer serves. With a category that does, it is the
        // interest's that is missing.
        let had_category = match shown.category_id {
            Some(_) => row.interest_category_id.is_some(),
            None => row.category_id.is_some() || row.outcome.recurring_rule_id.is_some(),
        };
        let was_resolved = row.outcome.decision != wire(ImportDecision::Pending)
            && had_category
            && !shown.is_unread;
        if !was_resolved || shown.pending_reason == Some(ImportPendingReason::FirstDueMissing) {
            let message = "a row still needs a decision";
            return Err(ApiError::new(ErrorCode::Validation, message));
        }
        lost.push(row.id.clone());
    }
    Ok(lost)
}

/// Whether matching again decided the same.
fn is_same_choice(old: &ImportOutcome, new: &ImportOutcome) -> bool {
    old.decision == new.decision
        && old.matched_entry_id == new.matched_entry_id
        && old.transfer_account_id == new.transfer_account_id
        && old.paired_row_id == new.paired_row_id
        && old.installment_id == new.installment_id
        && old.recurring_rule_id == new.recurring_rule_id
}

/// Whether what the row uses is still there and nobody else's, and nothing was recorded since that
/// it may be (X-506).
fn still_holds(shown: &Shown<'_>, old: &[ImportCandidateRow], now: &[ImportCandidateRow]) -> bool {
    use ImportDecision as D;
    let outcome = &shown.row.outcome;
    let has = |kinds: &[Kind], is_it: &dyn Fn(&ImportCandidateRow) -> bool| {
        let mut free = now.iter().filter(|c| is_free(c));
        free.any(|c| kinds.iter().any(|k| wire(*k) == c.kind) && is_it(c))
    };
    let entry = |c: &ImportCandidateRow| c.entry_id == outcome.matched_entry_id;
    let uses = match shown.decision {
        D::Merge => has(&[Kind::Duplicate, Kind::RecordedTransfer], &entry),
        D::Convert => has(&[Kind::Convertible], &entry),
        D::InstallmentKnown => has(&[Kind::Installment], &|c| {
            c.installment_id == outcome.installment_id
        }),
        D::Transfer if outcome.paired_row_id.is_some() => has(&[Kind::StagedRow], &|c| {
            c.staged_row_id == outcome.paired_row_id
        }),
        // The same date of the item, not only the item.
        D::Create if outcome.recurring_rule_id.is_some() => {
            due_date(shown.row, Some(old)) == due_date(shown.row, Some(now))
                && has(&[Kind::Recurring], &|c| {
                    c.recurring_rule_id == outcome.recurring_rule_id
                })
        }
        _ => true,
    };
    let recorded = |c: &ImportCandidateRow| c.entry_id.clone().or(c.installment_id.clone());
    let known: HashSet<String> = old.iter().filter_map(recorded).collect();
    let mut fresh = now.iter().filter(|c| is_free(c)).filter_map(recorded);
    uses && (!shown.is_new() || fresh.all(|id| known.contains(&id)))
}

fn is_free(c: &ImportCandidateRow) -> bool {
    c.taken_by_row_id.is_none() && !c.is_used_by_earlier
}

/// The date of the recurring item that the row was shown to pay.
fn due_date<'a>(
    row: &ImportRowRow,
    candidates: Option<impl IntoIterator<Item = &'a ImportCandidateRow>>,
) -> Option<&'a str> {
    let mut candidates = candidates?.into_iter();
    let item = candidates.find(|c| {
        c.recurring_rule_id.is_some() && c.recurring_rule_id == row.outcome.recurring_rule_id
    });
    item?.occurrence_date.as_deref()
}

/// A row to decide again. The app doesn't record it as new by itself meanwhile.
fn back_to_the_user(row: &ImportRowRow, candidates: &[ImportCandidateRow]) -> ImportOutcome {
    let has_match = candidates
        .iter()
        .any(|c| is_free(c) && (c.entry_id.is_some() || c.installment_id.is_some()));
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
        pending_reason: reason.map(wire),
        decided_by: Some(who.to_owned()),
        ..undecided(ImportDecision::Pending)
    }
}

/// An amount as the commands take it.
fn typed(minor: Option<i64>, currency: &str) -> Result<MoneyInput, ApiError> {
    let code = ErrorCode::Validation;
    let minor = minor.ok_or_else(|| ApiError::new(code, "a row's amount is too large"))?;
    Ok(MoneyInput {
        amount: format_plain_es_cl(minor, built_in(currency)?.minor_units),
        currency: currency.to_owned(),
    })
}

/// The date, text and memo that the row is shown with.
fn header(row: &ImportRowRow) -> (String, Option<String>, Option<String>) {
    let text = row.edited_description.as_ref().unwrap_or(&row.description);
    let date = row.txn_date.clone().unwrap_or_default();
    (date, Some(text.clone()), row.memo.clone())
}

fn status(row: &ImportRowRow) -> LegStatus {
    match row.status.as_deref() {
        Some("pending") => LegStatus::Pending,
        _ => LegStatus::Cleared,
    }
}

fn matched(shown: &Shown<'_>) -> Result<String, ApiError> {
    let entry = shown.row.outcome.matched_entry_id.clone();
    entry.ok_or_else(|| ApiError::internal("a match with no transaction"))
}

fn json<T: serde::Serialize>(value: T) -> Result<String, ApiError> {
    serde_json::to_string(&value).map_err(ApiError::internal)
}

/// What differs between two versions of a posting that an import may change.
fn posting_change(old: &PostingRow, new: &PostingRow) -> Result<Change, ApiError> {
    let mut fields = Vec::new();
    if old.leg != new.leg {
        fields.push(("leg", json(&old.leg)?, json(&new.leg)?));
    }
    for (field, old, new) in [
        ("account_id", &old.account_id, &new.account_id),
        ("category_id", &old.category_id, &new.category_id),
        ("status", &old.status, &new.status),
    ] {
        if old != new {
            fields.push((field, json(old)?, json(new)?));
        }
    }
    Ok(Change {
        entity: "posting",
        id: old.id.clone(),
        fields,
    })
}

/// Adds what one row changed, as one unit.
fn units(all: &mut Vec<ImportChangeRow>, changes: Vec<Change>) {
    let unit = all.last().map_or(1, |c| c.unit + 1);
    for change in changes {
        for (field, old_json, new_json) in change.fields {
            all.push(ImportChangeRow {
                unit,
                entity: change.entity,
                entity_id: change.id.clone(),
                field,
                old_json,
                new_json,
            });
        }
    }
}
