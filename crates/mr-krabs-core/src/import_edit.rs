//! Changing the rows of a review (docs/06, REQ-511). A row takes the whole change or stays as it
//! was; then every open review is matched again. Nothing here writes to the ledger.

use std::collections::{HashMap, HashSet};

use mrk_domain::EntryKind;
use mrk_domain::card::INSTALLMENTS;
use mrk_domain::recurring::Date;
use mrk_domain::report::Month;
use mrk_import::statement::installment;
use mrk_money::Money;
use mrk_store::{AccountRow, ImportBatchRow, ImportOutcome, ImportRowRow, ImportRowShareRow};

use crate::api::{
    CategorySource, ImportAskedAgainDto, ImportCandidateDto, ImportCandidateKind as Kind,
    ImportDecision, ImportDirection, ImportDroppedField as Dropped, ImportField,
    ImportRowChoice as Choice, ImportRowDto, ImportRowPatch, ImportRowSelection,
    ImportRowsChangeDto, ImportRowsShareInput, ImportRowsUpdateInput, RuleStatus, ShareMode,
    SplitInput,
};
use crate::import_prepare::{Preparer, is_left_out, undecided};
use crate::import_review_read::Context;
use crate::import_row::{RowPurchase, has_friend, has_interest, is_taken};
use crate::imports::built_in;
use crate::shares::split_error;
use crate::support::{Fields, field_error, parse_amount, wire};
use crate::{ApiError, App, ErrorCode};

const DESCRIPTION_MAX: usize = 500;
const MEMO_MAX: usize = 2_000;
/// Large enough for any percentage of it to be something.
const ANY_TOTAL: i64 = 1_000_000_000_000;

/// A review while its rows change.
pub(crate) struct OpenReview {
    pub batch: ImportBatchRow,
    pub account: AccountRow,
    pub rows: Vec<ImportRowRow>,
    pub context: Context,
}

/// What the user sends, checked as far as it can be without a row. `None` = left as it is.
struct Patch<'a> {
    choice: Option<&'a Choice>,
    category_id: Option<&'a String>,
    /// Empty = the file's.
    description: Option<String>,
    memo: Option<String>,
    status: Option<RuleStatus>,
    date: Option<String>,
    amount: Option<i64>,
    installment: Option<Option<(u8, u8)>>,
    direction: Option<ImportDirection>,
    first_due_month: Option<&'a String>,
    cash_price: Option<Option<i64>>,
    interest_category_id: Option<&'a String>,
}

struct Editor<'a> {
    review: &'a OpenReview,
    patch: Patch<'a>,
    preparer: Preparer,
    /// The transactions, cuotas, items and rows that this same change already gave to a row.
    used: HashSet<String>,
}

/// A row as the change leaves it.
struct Change {
    row: ImportRowRow,
    /// The other side of a transfer the user chose.
    pairs_with: Option<String>,
    restart: Option<Restart>,
}

/// What a row that starts again had.
struct Restart {
    /// The choice that the user had marked, with its cuota.
    marked: Option<(ImportOutcome, Cuota)>,
    /// The split that the user had set, or `None` inside when they had removed it.
    split: Option<Option<SplitInput>>,
    dropped: Vec<Dropped>,
    check_cash_price: bool,
}

type Cuota = (Option<i64>, Option<i64>);
/// Each changed row as it was, and what became of it.
type Changes<'a, T> = Vec<(&'a ImportRowRow, T)>;

fn cuota(row: &ImportRowRow) -> Cuota {
    (row.installment_no, row.installment_total)
}

fn refused(field: &str, reason: &str) -> ApiError {
    let code = match reason {
        "notFound" => ErrorCode::NotFound,
        "currencyMismatch" => ErrorCode::CurrencyMismatch,
        _ => ErrorCode::Validation,
    };
    field_error(code, field, reason, "the row can't take this")
}

impl App {
    pub(crate) fn review_to_change(&self, id: &str) -> Result<OpenReview, ApiError> {
        let batch = self.open_review(id)?;
        let account = batch.account_id.as_deref();
        let account = account.map(|id| self.store.account(id)).transpose()?;
        let account = account.flatten();
        let rows = self.store.import_rows(&batch.id)?;
        let context = self.context(&batch, &rows)?;
        Ok(OpenReview {
            account: account.ok_or_else(|| ApiError::internal("a review of no account"))?,
            batch,
            rows,
            context,
        })
    }

    pub(crate) fn update_rows(
        &mut self,
        input: &ImportRowsUpdateInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        let review = self.review_to_change(&input.batch_id)?;
        let chosen = self.select_rows(&review, &input.rows)?;
        let profile_id = review.batch.profile_id.as_deref();
        let mut editor = Editor {
            patch: self.check_patch(&review.account, &input.patch)?,
            preparer: self.preparer(&review.account.id, profile_id, Some(&review.batch.id))?,
            review: &review,
            used: HashSet::new(),
        };
        let (changes, skipped) = each_row(&review, &input.rows, &chosen, |row, dto| {
            editor.change(row, dto)
        })?;
        if !changes.is_empty() {
            self.save_changes(&review, &changes)?;
        }
        let asked_again = self.asked_again(&review.batch.id, &changes)?;
        self.rows_change(&review.batch.id, changes.len(), skipped, asked_again)
    }

    fn save_changes(
        &self,
        review: &OpenReview,
        changes: &[(&ImportRowRow, Change)],
    ) -> Result<(), ApiError> {
        self.store.write(|w| {
            for (old, change) in changes {
                if change.row != **old {
                    w.update_import_row(&change.row)?;
                }
                if change.restart.is_some() {
                    w.set_import_row_shares(&old.id, &[])?;
                }
            }
            for (row, change) in changes {
                let other = self.store.import_rows_of(change.pairs_with.as_slice())?;
                for other in other {
                    let outcome = ImportOutcome {
                        line_key: other.outcome.line_key,
                        seen_before: other.outcome.seen_before,
                        transfer_account_id: Some(review.account.id.clone()),
                        paired_row_id: Some(row.id.clone()),
                        ..by_the_user(ImportDecision::Transfer)
                    };
                    w.update_import_outcome(&other.id, &outcome)?;
                    w.mark_import_choices(&other.batch_id)?;
                }
            }
            w.release_import_pairs()?;
            w.mark_import_choices(&review.batch.id)?;
            self.match_reviews(w, None)
        })
    }

    pub(crate) fn rows_change(
        &self,
        batch_id: &str,
        changed: usize,
        skipped: usize,
        asked_again: Vec<ImportAskedAgainDto>,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        Ok(ImportRowsChangeDto {
            batch: self.import_batch_dto(batch_id)?,
            changed: u32::try_from(changed).map_err(ApiError::internal)?,
            skipped: u32::try_from(skipped).map_err(ApiError::internal)?,
            asked_again,
        })
    }

    /// The rows that started again and need to be looked at.
    fn asked_again(
        &self,
        batch_id: &str,
        changes: &[(&ImportRowRow, Change)],
    ) -> Result<Vec<ImportAskedAgainDto>, ApiError> {
        let restarts: HashMap<&str, &Restart> = changes
            .iter()
            .filter_map(|(row, c)| Some((row.id.as_str(), c.restart.as_ref()?)))
            .collect();
        if restarts.is_empty() {
            return Ok(Vec::new());
        }
        let review = self.review_to_change(batch_id)?;
        let ids = restarts.keys().map(|id| (*id).to_owned()).collect();
        let shown = self.select_rows(&review, &ImportRowSelection::Ids { ids })?;
        let rows: HashMap<&str, &ImportRowRow> =
            review.rows.iter().map(|r| (r.id.as_str(), r)).collect();
        let mut asked = Vec::new();
        for dto in shown {
            let (Some(restart), Some(row)) =
                (restarts.get(dto.id.as_str()), rows.get(dto.id.as_str()))
            else {
                continue;
            };
            let mut dropped = Vec::new();
            if restart.marked.as_ref().is_some_and(|m| !is_same(m, row)) {
                dropped.push(Dropped::Choice);
            }
            if restart.split.as_ref().is_some_and(|s| *s != dto.split) {
                dropped.push(Dropped::Split);
            }
            dropped.extend(&restart.dropped);
            let is_pending = dto.decision == ImportDecision::Pending;
            if is_pending || !dropped.is_empty() || restart.check_cash_price {
                asked.push(ImportAskedAgainDto {
                    row: dto,
                    dropped,
                    check_cash_price: restart.check_cash_price,
                });
            }
        }
        Ok(asked)
    }

    fn check_patch<'a>(
        &self,
        account: &AccountRow,
        patch: &'a ImportRowPatch,
    ) -> Result<Patch<'a>, ApiError> {
        let mut f = Fields::default();
        let currency = built_in(&account.currency_code)?;
        let mut text = |field, value: &Option<String>, max| {
            let value = value.as_deref()?;
            Some(f.optional(field, Some(value), max).unwrap_or_default())
        };
        let description = text("description", &patch.description, DESCRIPTION_MAX);
        let memo = text("memo", &patch.memo, MEMO_MAX);
        // A statement has one account.
        if patch.account_id.is_some() {
            f.add("accountId", "notAllowed");
        }
        let date = patch.date.as_ref().map(|d| d.trim().parse::<Date>());
        if matches!(date, Some(Err(_))) {
            f.add("date", "invalidDate");
        }
        let cuota = patch.installment.as_ref().map(|text| match text.trim() {
            "" => Ok(None),
            text => installment(text)
                .filter(|(_, total)| INSTALLMENTS.contains(total))
                .map(Some)
                .ok_or(()),
        });
        if matches!(cuota, Some(Err(()))) {
            f.add("installment", "invalid");
        }
        if let Some(month) = &patch.first_due_month
            && Month::parse(month).is_err()
        {
            f.add("firstDueMonth", "invalid");
        }
        f.finish()?;
        let amount = |field, text: &String, is_ok: fn(i64) -> bool| {
            let amount = parse_amount(field, text, currency)?.minor;
            is_ok(amount)
                .then_some(amount)
                .ok_or_else(|| refused(field, "invalidAmount"))
        };
        let cash_price = patch.cash_price.as_ref().map(|text| {
            (!text.trim().is_empty())
                .then(|| amount("cashPrice", text, |minor| minor > 0))
                .transpose()
        });
        if let Some(Choice::Transfer { account_id, .. }) = &patch.choice {
            let other = self.importable_account("choice.accountId", account_id)?;
            if other.id == account.id {
                return Err(refused("choice.accountId", "sameAccount"));
            }
            if other.currency_code != account.currency_code {
                return Err(refused("choice.accountId", "currencyMismatch"));
            }
        }
        Ok(Patch {
            choice: patch.choice.as_ref(),
            category_id: patch.category_id.as_ref(),
            description,
            memo,
            status: patch.status,
            date: date.and_then(Result::ok).map(|d| d.to_string()),
            amount: patch
                .amount
                .as_ref()
                .map(|text| amount("amount", text, |minor| minor != 0))
                .transpose()?,
            installment: cuota.and_then(Result::ok),
            direction: patch.direction,
            first_due_month: patch.first_due_month.as_ref(),
            cash_price: cash_price.transpose()?,
            interest_category_id: patch.interest_category_id.as_ref(),
        })
    }

    pub(crate) fn share_rows(
        &mut self,
        input: &ImportRowsShareInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        let review = self.review_to_change(&input.batch_id)?;
        let chosen = self.select_rows(&review, &input.rows)?;
        let split = input.split.as_ref();
        let account = &review.account;
        let plan = |split, minor| {
            let total = Money::new(minor, built_in(&account.currency_code)?.code);
            self.plan_split(account, EntryKind::Expense, total, split)
        };
        if let Some(split) = split.filter(|_| !is_one(&input.rows)) {
            if split.mode == ShareMode::Fixed {
                return Err(split_error("notAllowed", "each row has its own amount"));
            }
            // Wrong for all of them, not for a row.
            if review.context.has_payer {
                plan(split, ANY_TOTAL)?;
            }
        }
        let (changes, skipped) = each_row(&review, &input.rows, &chosen, |row, dto| {
            if !dto.can_share {
                let reason = match review.context.has_payer {
                    true => "notAnExpense",
                    false => "householdAccount",
                };
                return Err(split_error(reason, "the row can't be shared"));
            }
            let Some(split) = split else {
                return Ok(());
            };
            let purchase = RowPurchase::of(row, review.context.is_card)?;
            if purchase.is_some() && has_friend(split) {
                let message = "an installment purchase is shared between members only";
                return Err(split_error("notWithInstallments", message));
            }
            let own = row.amount_minor.and_then(i64::checked_neg);
            let total = purchase.map(|p| p.total_minor).or(own).unwrap_or_default();
            plan(split, total).map(|_| ())
        })?;
        self.store.write(|w| {
            for (row, ()) in &changes {
                w.update_import_row(&ImportRowRow {
                    is_share_edited: true,
                    share_mode: split.map(|s| wire(s.mode)),
                    ..(*row).clone()
                })?;
                let parts = split.map(|s| s.parts.as_slice()).unwrap_or_default();
                let parts = parts.iter().map(|p| ImportRowShareRow {
                    row_id: row.id.clone(),
                    member_id: p.member_id.clone(),
                    participant_id: p.participant_id.clone(),
                    new_participant_name: p.new_participant_name.clone(),
                    value: p.value.clone(),
                });
                w.set_import_row_shares(&row.id, &parts.collect::<Vec<_>>())?;
            }
            if !changes.is_empty() {
                w.mark_import_choices(&review.batch.id)?;
            }
            Ok::<_, ApiError>(())
        })?;
        self.rows_change(&review.batch.id, changes.len(), skipped, Vec::new())
    }
}

fn is_one(rows: &ImportRowSelection) -> bool {
    matches!(rows, ImportRowSelection::Ids { ids } if ids.len() == 1)
}

/// Changes each chosen row. One alone says why it can't; of several, those are left and counted.
fn each_row<'a, T>(
    review: &'a OpenReview,
    selection: &ImportRowSelection,
    chosen: &[ImportRowDto],
    mut change: impl FnMut(&'a ImportRowRow, &ImportRowDto) -> Result<T, ApiError>,
) -> Result<(Changes<'a, T>, usize), ApiError> {
    let rows: HashMap<&str, &ImportRowRow> =
        review.rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut changes = Vec::new();
    let mut skipped = 0;
    for dto in chosen {
        let row = rows
            .get(dto.id.as_str())
            .ok_or_else(|| ApiError::internal("a chosen row of no review"))?;
        match change(row, dto) {
            Ok(done) => changes.push((*row, done)),
            Err(e) if is_one(selection) || e.code == ErrorCode::Internal => return Err(e),
            Err(_) => skipped += 1,
        }
    }
    Ok((changes, skipped))
}

fn by_the_user(decision: ImportDecision) -> ImportOutcome {
    ImportOutcome {
        decided_by: Some("user".to_owned()),
        ..undecided(decision)
    }
}

/// What a choice decides; `None` for the one that gives the row back to the app.
fn outcome_of(choice: &Choice) -> Option<ImportOutcome> {
    use ImportDecision as D;
    let user = by_the_user;
    Some(match choice.clone() {
        Choice::Restore {} => return None,
        Choice::Skip {} => user(D::Skip),
        Choice::Create { recurring_rule_id } => ImportOutcome {
            recurring_rule_id,
            ..user(D::Create)
        },
        Choice::Merge { entry_id } => ImportOutcome {
            matched_entry_id: Some(entry_id),
            ..user(D::Merge)
        },
        Choice::Convert { entry_id } => ImportOutcome {
            matched_entry_id: Some(entry_id),
            ..user(D::Convert)
        },
        Choice::Transfer { account_id, row_id } => ImportOutcome {
            transfer_account_id: Some(account_id),
            paired_row_id: row_id,
            ..user(D::Transfer)
        },
        Choice::InstallmentKnown { installment_id } => ImportOutcome {
            installment_id: Some(installment_id),
            ..user(D::InstallmentKnown)
        },
        Choice::InstallmentPurchase {} => user(D::InstallmentPurchase),
        Choice::InstallmentRest {} => user(D::InstallmentRest),
        Choice::InOpeningBalance {} => user(D::InOpeningBalance),
    })
}

fn decision_of(choice: &Choice) -> Option<ImportDecision> {
    use ImportDecision as D;
    Some(match choice {
        Choice::Restore {} => return None,
        Choice::Skip {} => D::Skip,
        Choice::Create { .. } => D::Create,
        Choice::Merge { .. } => D::Merge,
        Choice::Convert { .. } => D::Convert,
        Choice::Transfer { .. } => D::Transfer,
        Choice::InstallmentKnown { .. } => D::InstallmentKnown,
        Choice::InstallmentPurchase {} => D::InstallmentPurchase,
        Choice::InstallmentRest {} => D::InstallmentRest,
        Choice::InOpeningBalance {} => D::InOpeningBalance,
    })
}

/// Whether the row is again what the user had marked. The same choice of something else, or of
/// another number of cuotas, is not.
fn is_same((marked, its_cuota): &(ImportOutcome, Cuota), row: &ImportRowRow) -> bool {
    let now = &row.outcome;
    let row_id = &marked.paired_row_id;
    marked.decision == now.decision
        && marked.matched_entry_id == now.matched_entry_id
        && marked.recurring_rule_id == now.recurring_rule_id
        && marked.installment_id == now.installment_id
        && marked.transfer_account_id == now.transfer_account_id
        && (row_id.is_none() || *row_id == now.paired_row_id)
        && *its_cuota == cuota(row)
}

impl Editor<'_> {
    fn change(&mut self, old: &ImportRowRow, dto: &ImportRowDto) -> Result<Change, ApiError> {
        let mut row = old.clone();
        let is_corrected = self.correct(&mut row, dto)?;
        let mut target = None;
        let restart = if is_corrected {
            Some(self.restart(old, &mut row)?)
        } else {
            if let Some(choice) = self.patch.choice {
                target = self.check_choice(choice, dto)?;
                let outcome = outcome_of(choice).unwrap_or_else(|| match is_left_out(old) {
                    true => by_the_user(ImportDecision::Pending),
                    false => undecided(ImportDecision::Pending),
                });
                decide(&mut row, outcome);
            }
            self.set_entered(&mut row);
            self.check_entered(&mut row)?;
            None
        };
        let patch = &self.patch;
        if let Some(text) = &patch.description {
            let is_edited = !text.is_empty() && *text != row.description;
            row.edited_description = is_edited.then(|| text.clone());
        }
        if patch.memo.is_some() {
            row.memo.clone_from(&patch.memo);
        }
        if let Some(status) = patch.status {
            row.status = Some(wire(status));
        }
        self.used.extend(target);
        let is_chosen = restart.is_none() && patch.choice.is_some();
        Ok(Change {
            pairs_with: row.outcome.paired_row_id.clone().filter(|_| is_chosen),
            row,
            restart,
        })
    }

    /// Writes the cells that couldn't be read, and turns the sign. Whether anything changed: the
    /// first value a cell gets always does.
    fn correct(&self, row: &mut ImportRowRow, dto: &ImportRowDto) -> Result<bool, ApiError> {
        let patch = &self.patch;
        let mut issues = dto.issues.clone();
        let mut is_changed = false;
        let mut correct = |field, name: &str, is_new: bool| {
            let mut failed = issues.iter_mut().filter(|i| i.field == field).peekable();
            if failed.peek().is_none() {
                return Err(refused(name, "notAllowed"));
            }
            for issue in failed {
                is_changed |= is_new || !issue.is_corrected;
                issue.is_corrected = true;
            }
            Ok(())
        };
        if patch.date.is_some() {
            correct(ImportField::Date, "date", patch.date != row.txn_date)?;
            row.txn_date.clone_from(&patch.date);
        }
        if let Some(amount) = patch.amount {
            // One that was typed and then turned is another amount.
            let is_new = Some(amount) != row.amount_minor;
            correct(ImportField::Amount, "amount", is_new)?;
            row.amount_minor = Some(amount);
            row.is_flipped &= !is_new;
        }
        if let Some(typed) = patch.installment {
            let typed = typed.map(|(number, total)| (i64::from(number), i64::from(total)));
            let typed = (typed.map(|t| t.0), typed.map(|t| t.1));
            correct(ImportField::Installment, "installment", typed != cuota(row))?;
            (row.installment_no, row.installment_total) = typed;
        }
        if is_changed {
            row.issues_json = serde_json::to_string(&issues).map_err(ApiError::internal)?;
        }
        if let Some(direction) = patch.direction {
            let amount = row.amount_minor.filter(|minor| *minor != 0);
            let turned = amount.and_then(i64::checked_neg);
            let (Some(amount), Some(turned)) = (amount, turned) else {
                return Err(refused("direction", "notAllowed"));
            };
            if (amount < 0) != (direction == ImportDirection::Charge) {
                row.amount_minor = Some(turned);
                row.is_flipped = !row.is_flipped;
                is_changed = true;
            }
        }
        Ok(is_changed)
    }

    /// Prepares a corrected row as if the file had said so all along, keeping what the user
    /// entered while it fits (DEC-511).
    fn restart(&self, old: &ImportRowRow, row: &mut ImportRowRow) -> Result<Restart, ApiError> {
        let is_marked = |o: &&ImportOutcome| {
            o.decided_by.as_deref() == Some("user") && o.decision != wire(ImportDecision::Pending)
        };
        let marked = match self.patch.choice {
            Some(choice) => outcome_of(choice).map(|o| (o, cuota(row))),
            None => Some(&old.outcome)
                .filter(is_marked)
                .map(|o| (o.clone(), cuota(old))),
        };
        // The app never proposes anything for a line that the reader set aside.
        let outcome = match row.is_set_aside {
            true => by_the_user(ImportDecision::Pending),
            false => undecided(ImportDecision::Pending),
        };
        decide(row, outcome);
        let splits = &self.review.context.splits;
        let split = row.is_share_edited.then(|| splits.get(&row.id).cloned());
        (row.share_mode, row.is_share_edited) = (None, false);

        self.set_entered(row);
        let mut dropped = Vec::new();
        for field in ENTERED {
            if self.misfit(field, row)?.is_some() {
                clear(field, row);
                dropped.push(field);
            }
        }
        self.preparer.refresh(row, old)?;
        let is_other = row.amount_minor != old.amount_minor || cuota(row) != cuota(old);
        Ok(Restart {
            marked,
            split,
            dropped,
            check_cash_price: is_other
                && self.patch.cash_price.is_none()
                && row.cash_price_minor.is_some(),
        })
    }

    /// Whether the row can take it. The answer is what no other row can take in this change.
    fn check_choice(
        &self,
        choice: &Choice,
        dto: &ImportRowDto,
    ) -> Result<Option<String>, ApiError> {
        if decision_of(choice).is_some_and(|d| !dto.options.contains(&d)) {
            return Err(refused("choice", "notAllowed"));
        }
        type Link = fn(&ImportCandidateDto) -> Option<&String>;
        let find = |kinds: &[Kind], link: Link, id: &String, field: &str| {
            let is_free = |c: &&ImportCandidateDto| {
                kinds.contains(&c.kind) && link(c) == Some(id) && !is_taken(c)
            };
            let found = dto.candidates.iter().find(is_free);
            found
                .filter(|_| !self.used.contains(id))
                .ok_or_else(|| refused(field, "notFound"))
        };
        let entry: Link = |c| c.entry_id.as_ref();
        let id = match choice {
            Choice::Merge { entry_id } => {
                let kinds = [Kind::Duplicate, Kind::RecordedTransfer];
                find(&kinds, entry, entry_id, "choice.entryId")?;
                entry_id
            }
            Choice::Convert { entry_id } => {
                find(&[Kind::Convertible], entry, entry_id, "choice.entryId")?;
                entry_id
            }
            Choice::InstallmentKnown { installment_id: id } => {
                let link: Link = |c| c.installment_id.as_ref();
                find(&[Kind::Installment], link, id, "choice.installmentId")?;
                id
            }
            Choice::Create {
                recurring_rule_id: Some(id),
            } => {
                let link: Link = |c| c.recurring_rule_id.as_ref();
                find(&[Kind::Recurring], link, id, "choice.recurringRuleId")?;
                id
            }
            Choice::Transfer {
                account_id,
                row_id: Some(id),
            } => {
                let link: Link = |c| c.row_id.as_ref();
                let side = find(&[Kind::StagedRow], link, id, "choice.rowId")?;
                if side.account_id.as_ref() != Some(account_id) {
                    return Err(refused("choice.accountId", "mismatch"));
                }
                id
            }
            // A cuota is not a transfer, unless the other side says so.
            Choice::Transfer { row_id: None, .. }
                if !dto.options.contains(&ImportDecision::Create) =>
            {
                return Err(refused("choice.rowId", "required"));
            }
            _ => return Ok(None),
        };
        Ok(Some(id.clone()))
    }

    /// Writes what was sent, whether it fits or not.
    fn set_entered(&self, row: &mut ImportRowRow) {
        let patch = &self.patch;
        if patch.category_id.is_some() {
            row.category_id = patch.category_id.cloned();
            row.category_source = Some(wire(CategorySource::User));
            row.rule_id = None;
        }
        if let Some(price) = patch.cash_price {
            row.cash_price_minor = price;
        }
        if patch.interest_category_id.is_some() {
            row.interest_category_id = patch.interest_category_id.cloned();
        }
        if patch.first_due_month.is_some() {
            row.first_due_month = patch.first_due_month.cloned();
        }
    }

    /// Refuses what was sent and doesn't fit.
    fn check_entered(&self, row: &mut ImportRowRow) -> Result<(), ApiError> {
        use ImportDecision as D;
        let patch = &self.patch;
        let takes = [
            D::Pending,
            D::Create,
            D::InstallmentPurchase,
            D::InstallmentRest,
        ];
        if patch.category_id.is_some() && !takes.map(wire).contains(&row.outcome.decision) {
            return Err(refused("categoryId", "notAllowed"));
        }
        for field in ENTERED {
            let (is_sent, name) = match field {
                Dropped::Category => (patch.category_id.is_some(), "categoryId"),
                Dropped::CashPrice => (matches!(patch.cash_price, Some(Some(_))), "cashPrice"),
                Dropped::InterestCategory => {
                    (patch.interest_category_id.is_some(), "interestCategoryId")
                }
                _ => (patch.first_due_month.is_some(), "firstDueMonth"),
            };
            if let Some(reason) = self.misfit(field, row)?.filter(|_| is_sent) {
                return Err(refused(name, reason));
            }
        }
        // It went with the price.
        if !has_interest(row, self.purchase(row)?) {
            row.interest_category_id = None;
        }
        Ok(())
    }

    fn purchase(&self, row: &ImportRowRow) -> Result<Option<RowPurchase>, ApiError> {
        RowPurchase::of(row, self.review.context.is_card)
    }

    /// Why the row can't keep what the user entered in this field.
    fn misfit(&self, field: Dropped, row: &ImportRowRow) -> Result<Option<&'static str>, ApiError> {
        let categories = self.review.context.categories.as_ref();
        let categories =
            categories.ok_or_else(|| ApiError::internal("an open review has its categories"))?;
        let purchase = self.purchase(row)?;
        let refusal = |id: &String, is_charge: bool| {
            let is_wrong = is_charge && categories.is_income(id) == Some(true);
            categories.refusal(id).or(is_wrong.then_some("wrongKind"))
        };
        Ok(match field {
            Dropped::Category => {
                let is_user = row.category_source == Some(wire(CategorySource::User));
                let is_charge = row.amount_minor.is_some_and(|minor| minor < 0);
                let id = row.category_id.as_ref().filter(|_| is_user);
                id.and_then(|id| refusal(id, is_charge))
            }
            Dropped::CashPrice => row.cash_price_minor.and_then(|price| match purchase {
                None => Some("notAllowed"),
                Some(p) => (price > p.total_minor).then_some("outOfRange"),
            }),
            Dropped::InterestCategory => {
                let id = row.interest_category_id.as_ref();
                id.and_then(|id| match has_interest(row, purchase) {
                    true => refusal(id, true),
                    false => Some("notAllowed"),
                })
            }
            _ => row.first_due_month.as_ref().and_then(|month| {
                let bought = row.txn_date.as_ref().and_then(|d| d.get(..7));
                if purchase.is_none() || self.review.context.has_card_days {
                    Some("notAllowed")
                } else {
                    // A plan never owes a cuota from before it was bought.
                    let is_early = bought.is_some_and(|b| month.as_str() < b);
                    is_early.then_some("beforePurchase")
                }
            }),
        })
    }
}

/// What a corrected row keeps while it fits, each after what it depends on.
const ENTERED: [Dropped; 4] = [
    Dropped::Category,
    Dropped::CashPrice,
    Dropped::InterestCategory,
    Dropped::FirstDueMonth,
];

fn clear(field: Dropped, row: &mut ImportRowRow) {
    match field {
        Dropped::Category => (row.category_id, row.category_source) = (None, None),
        Dropped::CashPrice => row.cash_price_minor = None,
        Dropped::InterestCategory => row.interest_category_id = None,
        Dropped::FirstDueMonth => row.first_due_month = None,
        Dropped::Choice | Dropped::Split | Dropped::Account => {}
    }
}

/// Decides the row, which stays the same line.
fn decide(row: &mut ImportRowRow, outcome: ImportOutcome) {
    row.outcome = ImportOutcome {
        line_key: row.outcome.line_key.take(),
        seen_before: row.outcome.seen_before.take(),
        ..outcome
    };
}
