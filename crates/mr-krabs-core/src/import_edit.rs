//! Changing the rows of a review (docs/06, REQ-511). A row takes the whole change or stays as it
//! was; then every open review is matched again. Nothing here writes to the ledger.

use std::collections::{BTreeMap, HashMap, HashSet};

use mrk_domain::card::INSTALLMENTS;
use mrk_domain::recurring::Date;
use mrk_domain::report::Month;
use mrk_import::statement::installment;
use mrk_store::{AccountRow, ImportBatchRow, ImportOutcome, ImportRowRow};

use crate::FieldReason;
use crate::accounts::OwnerOnly;
use crate::api::{
    CategorySource, ImportAskedAgainDto, ImportCandidateDto, ImportCandidateKind as Kind,
    ImportDecision, ImportDirection, ImportDroppedField as Dropped, ImportField,
    ImportRowChoice as Choice, ImportRowDto, ImportRowPatch, ImportRowSelection,
    ImportRowsChangeDto, ImportRowsUpdateInput, RuleStatus, SplitInput,
};
use crate::import_prepare::{Preparer, is_left_out, omitted, undecided};
use crate::import_review_read::Context;
use crate::import_row::{RowPurchase, has_interest, is_taken, is_zero};
use crate::imports::built_in;
use crate::support::{Fields, field_error, parse_amount, wire};
use crate::{ApiError, App, ErrorCode};

const DESCRIPTION_MAX: usize = 500;
const MEMO_MAX: usize = 2_000;

/// A review while its rows change.
pub(crate) struct OpenReview {
    pub batch: ImportBatchRow,
    /// Each row of a workbook can have another: [`OpenReview::account_of`].
    pub default_account: AccountRow,
    pub accounts: BTreeMap<String, AccountRow>,
    pub rows: Vec<ImportRowRow>,
    pub context: Context,
}

impl OpenReview {
    /// The account that a row goes to.
    pub(crate) fn account_of(&self, row: &ImportRowRow) -> Result<&AccountRow, ApiError> {
        let account = self.context.places.account_of(row);
        account
            .and_then(|id| self.accounts.get(id))
            .ok_or_else(|| ApiError::internal("a row of no account"))
    }
}

/// What the user sends, checked as far as it can be without a row. `None` = left as it is.
struct Patch<'a> {
    choice: Option<&'a Choice>,
    /// A workbook's row alone goes to it.
    account_id: Option<&'a String>,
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
    app: &'a App,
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
    /// The split that the user had set.
    split: Option<SplitInput>,
    dropped: Vec<Dropped>,
    check_cash_price: bool,
}

type Cuota = (Option<i64>, Option<i64>);
/// Each changed row as it was, and what became of it.
type Changes<'a, T> = Vec<(&'a ImportRowRow, T)>;

fn cuota(row: &ImportRowRow) -> Cuota {
    (row.installment_no, row.installment_total)
}

pub(crate) fn refused(field: &str, reason: FieldReason) -> ApiError {
    let code = match reason {
        FieldReason::NotFound => ErrorCode::NotFound,
        FieldReason::CurrencyMismatch => ErrorCode::CurrencyMismatch,
        _ => ErrorCode::Validation,
    };
    field_error(code, field, reason, "the review can't take this")
}

impl App {
    pub(crate) fn review_to_change(&self, id: &str) -> Result<OpenReview, ApiError> {
        let batch = self.open_review(id)?;
        let accounts = self.accounts_by_id()?;
        let account = batch.account_id.as_ref().and_then(|id| accounts.get(id));
        let account = account.cloned();
        let (rows, context) = self.rows_in_context(&batch)?;
        Ok(OpenReview {
            default_account: account.ok_or_else(|| match batch.workbook_year {
                // It was hidden from this person since.
                Some(_) => OwnerOnly { account_id: None }.refusal(),
                None => ApiError::internal("a review of no account"),
            })?,
            accounts,
            batch,
            rows,
            context,
        })
    }

    pub(crate) fn update_rows(
        &mut self,
        input: &ImportRowsUpdateInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        let mut review = self.review_to_change(&input.batch_id)?;
        let patch = self.check_patch(&review, &input.patch)?;
        if let Some(id) = patch.account_id {
            let account = self.account_for_workbook("accountId", id)?;
            if account.currency_code != review.default_account.currency_code {
                return Err(refused("accountId", FieldReason::CurrencyMismatch));
            }
            let side = self.side_of(&account)?;
            review.context.add_side(account.id, side);
        }
        let chosen = self.select_rows(&review, &input.rows)?;
        let profile_id = review.batch.profile_id.as_deref();
        let places = self.places(&review.batch)?;
        let mut editor = Editor {
            app: self,
            patch,
            preparer: self.preparer(places, profile_id, Some(&review.batch.id))?,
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
                let account_id = review.context.places.account_of(&change.row);
                let other = self.store.import_rows_of(change.pairs_with.as_slice())?;
                for other in other {
                    let outcome = ImportOutcome {
                        line_key: other.outcome.line_key,
                        seen_before: other.outcome.seen_before,
                        transfer_account_id: account_id.map(str::to_owned),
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
            if restart.split.is_some() && restart.split != dto.split {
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
        review: &OpenReview,
        patch: &'a ImportRowPatch,
    ) -> Result<Patch<'a>, ApiError> {
        let account = &review.default_account;
        let is_workbook = review.batch.workbook_year.is_some();
        let mut f = Fields::default();
        let currency = built_in(&account.currency_code)?;
        let mut text = |field, value: &Option<String>, max| {
            let value = value.as_deref()?;
            Some(f.optional(field, Some(value), max).unwrap_or_default())
        };
        let description = text("description", &patch.description, DESCRIPTION_MAX);
        let memo = text("memo", &patch.memo, MEMO_MAX);
        // A statement has one account.
        if patch.account_id.is_some() && !is_workbook {
            f.add("accountId", FieldReason::NotAllowed);
        }
        let date = patch.date.as_ref().map(|d| d.trim().parse::<Date>());
        if matches!(date, Some(Err(_))) {
            f.add("date", FieldReason::InvalidDate);
        }
        let cuota = patch.installment.as_ref().map(|text| match text.trim() {
            "" => Ok(None),
            text => installment(text)
                .filter(|(_, total)| INSTALLMENTS.contains(total))
                .map(Some)
                .ok_or(()),
        });
        if matches!(cuota, Some(Err(()))) {
            f.add("installment", FieldReason::Invalid);
        }
        if let Some(month) = &patch.first_due_month
            && Month::parse(month).is_err()
        {
            f.add("firstDueMonth", FieldReason::Invalid);
        }
        f.finish()?;
        let amount = |field, text: &String, is_ok: fn(i64) -> bool| {
            let amount = parse_amount(field, text, currency)?.minor;
            is_ok(amount)
                .then_some(amount)
                .ok_or_else(|| refused(field, FieldReason::InvalidAmount))
        };
        let cash_price = patch.cash_price.as_ref().map(|text| {
            (!text.trim().is_empty())
                .then(|| amount("cashPrice", text, |minor| minor > 0))
                .transpose()
        });
        if let Some(Choice::Transfer { account_id, .. }) = &patch.choice {
            let field = "choice.accountId";
            let other = match is_workbook {
                true => self.account_for_workbook(field, account_id)?,
                false => self.importable_account(field, account_id)?,
            };
            // A workbook's rows can be of several: each one is checked.
            if !is_workbook && other.id == account.id {
                return Err(refused("choice.accountId", FieldReason::SameAccount));
            }
            if other.currency_code != account.currency_code {
                return Err(refused("choice.accountId", FieldReason::CurrencyMismatch));
            }
        }
        Ok(Patch {
            choice: patch.choice.as_ref(),
            account_id: patch.account_id.as_ref(),
            category_id: patch.category_id.as_ref(),
            description,
            memo,
            status: patch.status,
            date: date.and_then(Result::ok).map(|d| d.to_string()),
            amount: patch
                .amount
                .as_ref()
                .map(|text| amount("amount", text, |minor| !matches!(minor, 0 | i64::MIN)))
                .transpose()?,
            installment: cuota.and_then(Result::ok),
            direction: patch.direction,
            first_due_month: patch.first_due_month.as_ref(),
            cash_price: cash_price.transpose()?,
            interest_category_id: patch.interest_category_id.as_ref(),
        })
    }
}

pub(crate) fn is_one(rows: &ImportRowSelection) -> bool {
    matches!(rows, ImportRowSelection::Ids { ids } if ids.len() == 1)
}

/// Changes each chosen row. One alone says why it can't; of several, those are left and counted.
pub(crate) fn each_row<'a, T>(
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

pub(crate) fn by_the_user(decision: ImportDecision) -> ImportOutcome {
    ImportOutcome {
        decided_by: Some("user".to_owned()),
        ..undecided(decision)
    }
}

fn pays_an_item(row: &ImportRowRow) -> bool {
    row.outcome.recurring_rule_id.is_some()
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
        if is_zero(old) && matches!(self.patch.choice, Some(Choice::Restore {})) {
            return Err(refused("choice", FieldReason::NotAllowed));
        }
        let mut row = old.clone();
        let is_moved = self.go_to_account(&mut row);
        if let Some(Choice::Transfer { account_id, .. }) = self.patch.choice
            && self.review.context.places.account_of(&row) == Some(account_id.as_str())
        {
            return Err(refused("choice.accountId", FieldReason::SameAccount));
        }
        let is_corrected = self.correct(&mut row, dto)? || is_moved;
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
                let had_the_rules = TAKES_RULES.map(wire).contains(&old.outcome.decision);
                decide(&mut row, outcome);
                // Another one may have missed a rule that was saved meanwhile.
                if !had_the_rules {
                    self.preparer.refresh(&mut row, old)?;
                }
            }
            // A refund pays no item, and stays the plain one it shows whatever category it takes next.
            let is_plain = self.patch.choice.is_none() && dto.recurring_rule_id.is_none();
            let is_plain = is_plain || self.makes_a_refund(&row);
            if is_plain && self.patch.category_id.is_some() && pays_an_item(&row) {
                decide(&mut row, by_the_user(ImportDecision::Create));
                row.item_json = None;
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

    /// Whether the row goes to another account than it did: what it was compared with is another's.
    fn go_to_account(&self, row: &mut ImportRowRow) -> bool {
        let Some(id) = self.patch.account_id else {
            return false;
        };
        let places = &self.review.context.places;
        let is_moved = places.account_of(row) != Some(id.as_str());
        // Its label's own: it follows the label again.
        row.account_id = (places.usual_account(row) != Some(id.as_str())).then(|| id.clone());
        is_moved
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
                return Err(refused(name, FieldReason::NotAllowed));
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
        if let Some(text) = &patch.description {
            let unread = issues.iter_mut();
            for issue in unread.filter(|i| i.field == ImportField::Description) {
                is_changed |= !text.is_empty() && !issue.is_corrected;
                issue.is_corrected = !text.is_empty();
            }
        }
        if issues != dto.issues {
            row.issues_json = serde_json::to_string(&issues).map_err(ApiError::internal)?;
        }
        if let Some(direction) = patch.direction {
            let amount = row.amount_minor.filter(|minor| *minor != 0);
            let turned = amount.and_then(i64::checked_neg);
            let (Some(amount), Some(turned)) = (amount, turned) else {
                return Err(refused("direction", FieldReason::NotAllowed));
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
        // The app never proposes anything for a line that the reader set aside, nor leaves out
        // again one already imported that the user brought back.
        let is_back = match self.patch.choice {
            Some(choice) => !matches!(choice, Choice::Skip {}),
            None => {
                let was = &old.outcome;
                was.decided_by.as_deref() == Some("user")
                    && was.decision != wire(ImportDecision::Skip)
            }
        };
        let outcome = if is_zero(row) {
            omitted()
        } else if row.is_set_aside || is_back && is_left_out(old) {
            by_the_user(ImportDecision::Pending)
        } else {
            undecided(ImportDecision::Pending)
        };
        decide(row, outcome);
        let splits = &self.review.context.splits;
        let split = splits.get(&row.id).cloned();
        // One that the user removed stays removed.
        row.is_share_edited &= row.share_mode.is_none();
        row.share_mode = None;
        // It takes its item's again.
        row.item_json = None;

        self.set_entered(row);
        let mut dropped = Vec::new();
        for field in ENTERED {
            if self.misfit(field, row)?.is_some() {
                clear(field, row);
                dropped.push(field);
            }
        }
        self.preparer.refresh(row, old)?;
        let arrived = self.review.context.arrived.as_ref();
        let arrived = arrived.filter(|_| !row.is_share_edited);
        self.app
            .share_as_usual(row, &self.review.default_account, arrived)?;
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
        // No option any more, but the user may have read the row before. A statement gets its row
        // back at Commit instead (DEC-593).
        if let Choice::Convert { entry_id } = choice
            && self.review.batch.workbook_year.is_some()
            && self.app.is_owner_only_entry(entry_id)?
        {
            return Err(refused("choice.entryId", FieldReason::OwnerOnly));
        }
        let is_option = |o: &ImportOutcome| dto.options.iter().any(|d| wire(*d) == o.decision);
        if outcome_of(choice).is_some_and(|o| !is_option(&o)) {
            return Err(refused("choice", FieldReason::NotAllowed));
        }
        type Link = fn(&ImportCandidateDto) -> Option<&String>;
        let find = |kinds: &[Kind], link: Link, id: &String, field: &str| {
            let is_free = |c: &&ImportCandidateDto| {
                kinds.contains(&c.kind) && link(c) == Some(id) && !is_taken(c)
            };
            let found = dto.candidates.iter().find(is_free);
            found
                .filter(|_| !self.used.contains(id))
                .ok_or_else(|| refused(field, FieldReason::NotFound))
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
                    return Err(refused("choice.accountId", FieldReason::Mismatch));
                }
                id
            }
            // A cuota is not a transfer, unless the other side says so.
            Choice::Transfer { row_id: None, .. }
                if !dto.options.contains(&ImportDecision::Create) =>
            {
                return Err(refused("choice.rowId", FieldReason::Required));
            }
            _ => return Ok(None),
        };
        Ok(Some(id.clone()))
    }

    /// Money in that the patch gives an expense category.
    fn makes_a_refund(&self, row: &ImportRowRow) -> bool {
        let categories = self.review.context.categories.as_ref();
        let category = self.patch.category_id.cloned();
        let is_income = category.and_then(|id| categories?.is_income(&id));
        is_income == Some(false) && row.amount_minor.is_some_and(|minor| minor > 0)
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
            return Err(refused("categoryId", FieldReason::NotAllowed));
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
        RowPurchase::of(row, self.review.context.side(row).is_card)
    }

    /// Why the row can't keep what the user entered in this field.
    fn misfit(&self, field: Dropped, row: &ImportRowRow) -> Result<Option<FieldReason>, ApiError> {
        let categories = self.review.context.categories.as_ref();
        let categories =
            categories.ok_or_else(|| ApiError::internal("an open review has its categories"))?;
        let purchase = self.purchase(row)?;
        let refusal = |id: &String, is_charge: bool| {
            let is_wrong = is_charge && categories.is_income(id) == Some(true);
            categories
                .refusal(id)
                .or(is_wrong.then_some(FieldReason::WrongKind))
        };
        Ok(match field {
            Dropped::Category => {
                let is_user = row.category_source == Some(wire(CategorySource::User));
                let is_charge = row.amount_minor.is_some_and(|minor| minor < 0);
                let id = row.category_id.as_ref().filter(|_| is_user);
                id.and_then(|id| refusal(id, is_charge))
            }
            Dropped::CashPrice => row.cash_price_minor.and_then(|price| match purchase {
                None => Some(FieldReason::NotAllowed),
                Some(p) => (price > p.total_minor).then_some(FieldReason::OutOfRange),
            }),
            Dropped::InterestCategory => {
                let id = row.interest_category_id.as_ref();
                id.and_then(|id| match has_interest(row, purchase) {
                    true => refusal(id, true),
                    false => Some(FieldReason::NotAllowed),
                })
            }
            _ => row.first_due_month.as_ref().and_then(|month| {
                let bought = row.txn_date.as_ref().and_then(|d| d.get(..7));
                if purchase.is_none() || self.review.context.side(row).has_card_days {
                    Some(FieldReason::NotAllowed)
                } else {
                    // A plan never owes a cuota from before it was bought.
                    let is_early = bought.is_some_and(|b| month.as_str() < b);
                    is_early.then_some(FieldReason::BeforePurchase)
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

/// What takes its category from a rule as soon as it is saved.
const TAKES_RULES: [ImportDecision; 4] = [
    ImportDecision::Pending,
    ImportDecision::Create,
    ImportDecision::InstallmentPurchase,
    ImportDecision::InstallmentRest,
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
