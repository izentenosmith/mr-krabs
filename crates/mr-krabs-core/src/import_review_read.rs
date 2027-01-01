//! Reading the review of a bank's file (REQ-511): its figures, and its rows by filter and page.
//!
//! What a row takes from the recurring item it pays (category and split, N-531) and the category
//! it still lacks are worked out here on each reading, so they are never out of date. Commit has
//! to ask the same [`Shown`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mrk_domain::import_match::may_be_card_payment;
use mrk_import::statement::PdfLayout;
use mrk_money::Money;
use mrk_store::{
    AccountRow, EntryRow, ImportBatchRow, ImportCandidateRow, ImportRowRow, InstallmentPlanRow,
    InstallmentRow, PostingRow,
};

use crate::FieldReason;
use crate::api::{
    CategorySource, ImportBatchDto, ImportCandidateDto, ImportCandidateKind, ImportCheckDto,
    ImportCheckKind, ImportClosingDto, ImportCountsDto, ImportDecision, ImportField, ImportFilter,
    ImportIssueDto, ImportKind, ImportNotConvertible, ImportPendingReason, ImportRowDto,
    ImportRowSelection, ImportRowsQuery, ImportStatus, ImportTransferKind, ImportWarningCode,
    ImportWarningDto, InstallmentRefDto, LegStatus, MoneyDto, Page, SharePartInput, SplitInput,
    TxKind,
};
use crate::import_checks::stored_checks;
use crate::import_edit::OpenReview;
use crate::import_opening::OpeningChange;
use crate::import_places::Places;
use crate::import_read::stored_layout;
use crate::import_row::{RowPurchase, has_interest, is_unread, is_zero, options, row_issues};
use crate::import_split::{is_card, stored_split};
use crate::recurring::{ItemFacts, ItemTaken};
use crate::rules::Categories;
use crate::support::{Fields, check_id, currency_code, from_wire, wire};
use crate::{ApiError, App, ErrorCode, transactions};

const LIMIT_DEFAULT: u32 = 100;
const LIMIT_MAX: u32 = 500;

/// A row as the user sees it, which is also what Commit writes.
pub(crate) struct Shown<'a> {
    pub row: &'a ImportRowRow,
    /// Of the live item it pays.
    item: Option<&'a ItemTaken>,
    pub category_id: Option<&'a str>,
    pub category_source: Option<CategorySource>,
    pub decision: ImportDecision,
    pub pending_reason: Option<ImportPendingReason>,
    needs_first_due_month: bool,
    /// The one typed, while the card has no days to work it out from.
    pub first_due_month: Option<&'a str>,
    issues: Vec<ImportIssueDto>,
    pub is_unread: bool,
    /// What it would create on a card.
    pub purchase: Option<RowPurchase>,
    /// A new expense from a personal account.
    can_share: bool,
    pub split: Option<&'a SplitInput>,
    /// It has a split, and its account is nobody's now.
    pub has_lost_split: bool,
    /// A credit in an expense category, which pays no item.
    pub is_refund: bool,
}

type Items = HashMap<String, ItemFacts>;

/// What the rows of a review need to be shown, besides themselves.
pub(crate) struct Context {
    /// What each row took from the item it pays.
    items: HashMap<String, ItemTaken>,
    pub places: Places,
    /// The accounts of its rows, and its own.
    sides: HashMap<String, Side>,
    nowhere: Side,
    /// The splits the user set, by row.
    pub splits: HashMap<String, SplitInput>,
    /// The one its purchases arrived with.
    pub arrived: Option<SplitInput>,
    /// The account has one for its next imports.
    has_usual_split: bool,
    /// Of an open review, where what a row lacks is worked out. What was committed stays.
    pub categories: Option<Categories>,
}

/// The account of a row, as far as the row depends on it.
#[derive(Default)]
pub(crate) struct Side {
    pub is_card: bool,
    /// The first month of a purchase can be worked out from the card's days.
    pub has_card_days: bool,
    /// The account's expenses can be shared: somebody owns it.
    pub has_payer: bool,
}

impl Context {
    pub(crate) fn side(&self, row: &ImportRowRow) -> &Side {
        self.side_of(self.places.account_of(row))
    }

    /// The review's own account.
    pub(crate) fn default_side(&self) -> &Side {
        self.side_of(self.places.default_account())
    }

    /// Knows one more account, that a row is about to go to.
    pub(crate) fn add_side(&mut self, account_id: String, side: Side) {
        self.sides.insert(account_id, side);
    }

    fn side_of(&self, account_id: Option<&str>) -> &Side {
        let side = account_id.and_then(|id| self.sides.get(id));
        side.unwrap_or(&self.nowhere)
    }
}

/// What each row took from the item it pays, while the item is there. One that hasn't been matched
/// since this is kept shows the item's.
fn taken_items(rows: &[ImportRowRow], items: Items) -> HashMap<String, ItemTaken> {
    let mut out = HashMap::new();
    for row in rows {
        let paid = row.outcome.recurring_rule_id.as_ref();
        let Some((id, item)) = paid.and_then(|id| items.get_key_value(id)) else {
            continue;
        };
        let taken = match ItemTaken::from_json(row.item_json.as_deref()) {
            Ok(Some(taken)) if taken.rule_id == *id => taken,
            Ok(_) => ItemTaken {
                rule_id: id.clone(),
                category_id: item.category_id.clone(),
                split: item.split.clone(),
            },
            // It can't be read: nothing, until matching sends the row back.
            Err(_) => ItemTaken {
                rule_id: id.clone(),
                category_id: None,
                split: None,
            },
        };
        out.insert(row.id.clone(), taken);
    }
    out
}

fn show<'a>(row: &'a ImportRowRow, context: &'a Context) -> Result<Shown<'a>, ApiError> {
    use ImportDecision as D;
    let side = context.side(row);
    let source: Option<CategorySource> =
        row.category_source.as_deref().map(from_wire).transpose()?;
    let paid = row.outcome.recurring_rule_id.as_ref();
    let item = paid.and_then(|_| context.items.get(&row.id));
    let open = context.categories.as_ref();
    let is_usable = |id: &&str| open.is_none_or(|c| c.refusal(id).is_none());
    let items = item.and_then(|i| i.category_id.as_deref());
    let own = row.category_id.as_deref().filter(is_usable);
    // The item's, unless the user chose another. What was committed keeps the one it had.
    let items = items.filter(|_| open.is_some());
    let (category_id, category_source) = match items {
        // One that is gone is missing: another one isn't what the user saw.
        Some(id) if source != Some(CategorySource::User) => (Some(id).filter(is_usable), None),
        _ => (own, source.filter(|_| own.is_some())),
    };
    let is_income = category_id.and_then(|id| open?.is_income(id));
    let is_refund = is_income == Some(false) && row.amount_minor.is_some_and(|minor| minor > 0);
    let item = item.filter(|_| !is_refund);
    let stored = from_wire(&row.outcome.decision)?;
    let mut issues = row_issues(row)?;
    let is_unread = is_unread(row, &issues);
    let purchase = RowPurchase::of(row, side.is_card)?;
    let is_purchase = matches!(stored, D::InstallmentPurchase | D::InstallmentRest);
    let is_new = is_purchase || stored == D::Create;
    let needs_first_due_month = open.is_some() && purchase.is_some() && !side.has_card_days;
    let is_worked_out = open.is_some() && side.has_card_days;
    let first_due_month = row.first_due_month.as_deref();
    let first_due_month = first_due_month.filter(|_| !is_worked_out);
    let has_interest = has_interest(row, purchase);
    let interest = row.interest_category_id.as_deref().filter(is_usable);
    let missing = |reason| (D::Pending, Some(reason));
    let (decision, pending_reason) = if open.is_some() && stored != D::Skip && is_unread {
        (D::Pending, None)
    } else if open.is_some() && is_new && category_id.is_none() {
        missing(ImportPendingReason::CategoryMissing)
    } else if is_purchase && needs_first_due_month && row.first_due_month.is_none() {
        missing(ImportPendingReason::FirstDueMissing)
    } else if open.is_some() && is_purchase && has_interest && interest.is_none() {
        missing(ImportPendingReason::CategoryMissing)
    } else {
        let reason = row.outcome.pending_reason.as_deref();
        (stored, reason.map(from_wire).transpose()?)
    };
    // What the row became says what the cell didn't: a category, or something that takes none.
    let is_answered = category_id.is_some() || decision != D::Pending;
    for issue in issues.iter_mut() {
        if issue.field == ImportField::Category {
            issue.is_corrected = is_answered;
        }
    }
    let is_expense = row.amount_minor.is_some_and(|minor| minor < 0);
    let can_share = side.has_payer && is_new && is_expense && !is_unread;
    // What the user did wins, a split removed included (N-516).
    let split = match row.is_share_edited {
        true => context.splits.get(&row.id),
        false => item.and_then(|i| i.split.as_ref()).or_else(|| {
            let arrived = context.arrived.as_ref();
            arrived.filter(|_| row.share_mode.is_some())
        }),
    };
    let has_lost_split = split.is_some() && is_new && !side.has_payer;
    // Kept aside while the row can't use it.
    let split = split.filter(|_| can_share || open.is_none());
    Ok(Shown {
        row,
        item,
        category_id,
        category_source,
        decision,
        pending_reason,
        needs_first_due_month,
        first_due_month,
        issues,
        is_unread,
        purchase,
        can_share,
        split,
        has_lost_split,
        is_refund,
    })
}

pub(crate) fn show_all<'a>(
    rows: &'a [ImportRowRow],
    context: &'a Context,
) -> Result<Vec<Shown<'a>>, ApiError> {
    rows.iter().map(|r| show(r, context)).collect()
}

fn warning(code: ImportWarningCode) -> ImportWarningDto {
    ImportWarningDto {
        code,
        row_count: 0,
        row_ids: Vec::new(),
        account_ids: Vec::new(),
        months: Vec::new(),
        date: None,
    }
}

/// The accounts whose opening balance a workbook changes.
fn opening_balance_changes(openings: &[OpeningChange]) -> Option<ImportWarningDto> {
    let changed = openings.iter().filter(|c| c.is_one());
    let account_ids: Vec<String> = changed.map(|c| c.account_id.clone()).collect();
    (!account_ids.is_empty()).then(|| ImportWarningDto {
        account_ids,
        ..warning(ImportWarningCode::OpeningBalanceChanges)
    })
}

impl App {
    pub(crate) fn import_batch_dto(&self, id: &str) -> Result<ImportBatchDto, ApiError> {
        let batch = self.batch(id)?;
        let (rows, context) = self.rows_in_context(&batch)?;
        let shown = show_all(&rows, &context)?;
        let is_open = batch.workbook_year.is_some() && batch.status == wire(ImportStatus::Staged);
        let openings = match is_open {
            true => self.opening_changes(&context, &shown)?,
            false => Vec::new(),
        };
        self.shown_batch_dto(&batch, &context, &shown, &openings)
    }

    /// The same, for who already has the rows that the review shows, and what they do to the
    /// opening balances: nothing, but for an open workbook's.
    pub(crate) fn shown_batch_dto(
        &self,
        batch: &ImportBatchRow,
        context: &Context,
        shown: &[Shown<'_>],
        openings: &[OpeningChange],
    ) -> Result<ImportBatchDto, ApiError> {
        let mut dto = batch_dto(batch, context, shown)?;
        if dto.status == ImportStatus::Staged {
            dto.closing = self.closing(batch, shown)?;
            dto.checks = self.checks(batch)?;
            dto.totals_exclude_payments =
                self.totals_exclude_payments(batch, context, dto.checks.as_deref())?;
            dto.warnings = self.warnings(batch, shown, openings)?;
            let blocked = self.blocked_accounts(batch, context, shown)?;
            dto.can_commit &= blocked.is_empty();
            dto.warnings.extend(blocked);
            let changes =
                |w: &&ImportWarningDto| w.code == ImportWarningCode::OpeningBalanceChanges;
            let changed = dto.warnings.iter().find(changes);
            let changed = changed.map_or(0, |w| w.account_ids.len());
            dto.opening_balance_count = u32::try_from(changed).map_err(ApiError::internal)?;
        }
        Ok(dto)
    }

    /// Every import, newest first, without what needs the ledger.
    pub(crate) fn import_batch_dtos(&self) -> Result<Vec<ImportBatchDto>, ApiError> {
        let batches = self.store.import_batches()?;
        let dtos = batches.iter().map(|batch| {
            let (rows, context) = self.rows_in_context(batch)?;
            let shown = show_all(&rows, &context)?;
            let mut dto = batch_dto(batch, &context, &shown)?;
            if dto.can_commit {
                dto.can_commit = self.blocked_accounts(batch, &context, &shown)?.is_empty();
            }
            Ok(dto)
        });
        dtos.collect()
    }

    pub(crate) fn batch(&self, id: &str) -> Result<ImportBatchRow, ApiError> {
        check_id(id)?;
        self.store
            .import_batch(id)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no import {id}")))
    }

    /// The file's own sums, `None` when a PDF has none to show (DEC-548).
    fn checks(&self, batch: &ImportBatchRow) -> Result<Option<Vec<ImportCheckDto>>, ApiError> {
        let account = match &batch.account_id {
            Some(id) => self.store.account(id)?,
            None => None,
        };
        let Some(account) = account else {
            return Ok(Some(Vec::new()));
        };
        let currency = currency_code(&account.currency_code)?;
        Ok(match &batch.checks_json {
            Some(json) => stored_checks(json, currency),
            // Of a PDF, it is from before they were kept.
            None if batch.extractor == "builtin" => None,
            None => Some(Vec::new()),
        })
    }

    /// Whether they are a card's, by its layout or its sums; without either, by its account.
    fn totals_exclude_payments(
        &self,
        batch: &ImportBatchRow,
        context: &Context,
        checks: Option<&[ImportCheckDto]>,
    ) -> Result<bool, ApiError> {
        if batch.extractor != "builtin" {
            return Ok(false);
        }
        let is_cards = match checks {
            Some(checks) => checks.iter().any(|c| c.kind == ImportCheckKind::Billed),
            None => context.default_side().is_card,
        };
        if is_cards {
            return Ok(true);
        }
        // The one that read it may be deleted by now.
        let profile = batch.profile_id.as_deref();
        let profile = profile
            .map(|id| self.store.import_profile(id))
            .transpose()?;
        let layout = profile.flatten().as_ref().and_then(stored_layout);
        Ok(matches!(
            layout,
            Some(PdfLayout::CardOne | PdfLayout::CardTwo)
        ))
    }

    /// The file's closing balance beside the app's on the period's last day, with what Commit
    /// would add; `None` when either is unknown or too large. It informs; it never blocks
    /// (DEC-503).
    fn closing(
        &self,
        batch: &ImportBatchRow,
        rows: &[Shown<'_>],
    ) -> Result<Option<ImportClosingDto>, ApiError> {
        let (Some(minor), Some(date), Some(account)) =
            (batch.closing_minor, &batch.period_end, &batch.account_id)
        else {
            return Ok(None);
        };
        let Some(account) = self.store.account(account)? else {
            return Ok(None);
        };
        let currency = currency_code(&account.currency_code)?;
        let recorded = self.balance_until(&account.id, date)?;
        let merged = rows.iter().filter(|s| s.decision == ImportDecision::Merge);
        let merged = merged.filter_map(|s| s.row.outcome.matched_entry_id.clone());
        let entries = self.store.entries_of(&merged.collect::<Vec<_>>())?;
        let later = entries.into_iter().filter(|e| e.entry_date > *date);
        let later: BTreeSet<String> = later.map(|e| e.id).collect();
        let app = recorded.and_then(|start| {
            rows.iter()
                .try_fold(start, |sum, row| sum.checked_add(row.added_minor(&later)?))
        });
        let Some(app) = app.map(|minor| Money::new(minor, currency)) else {
            return Ok(None);
        };
        let file = Money::new(minor, currency);
        Ok(Some(ImportClosingDto {
            date: date.clone(),
            file: MoneyDto::from_money(file),
            app: MoneyDto::from_money(app),
            agrees: file == app,
        }))
    }

    fn warnings(
        &self,
        batch: &ImportBatchRow,
        rows: &[Shown<'_>],
        openings: &[OpeningChange],
    ) -> Result<Vec<ImportWarningDto>, ApiError> {
        let mut warnings = Vec::new();
        if batch.workbook_year.is_some() {
            warnings.extend(opening_balance_changes(openings));
        } else {
            warnings.extend(self.workbook_months(rows)?);
            if let Some(account_id) = &batch.account_id {
                warnings.extend(self.before_opening_balance(account_id, rows)?);
            }
        }
        Ok(warnings)
    }

    /// Months of the file that a workbook already brought.
    fn workbook_months(&self, rows: &[Shown<'_>]) -> Result<Option<ImportWarningDto>, ApiError> {
        let of_file: BTreeSet<&str> = rows
            .iter()
            .filter(|s| !s.row.is_set_aside)
            .filter_map(|s| s.row.txn_date.as_deref()?.get(..7))
            .collect();
        let mut months = self.store.imported_workbook_months()?;
        months.retain(|m| of_file.contains(m.as_str()));
        Ok((!months.is_empty()).then(|| ImportWarningDto {
            months,
            ..warning(ImportWarningCode::WorkbookMonths)
        }))
    }

    /// New rows from before the account's opening balance, which may already count them.
    fn before_opening_balance(
        &self,
        account_id: &str,
        rows: &[Shown<'_>],
    ) -> Result<Option<ImportWarningDto>, ApiError> {
        let opening = self.store.opening_balance_entry(account_id)?;
        let Some(opening) = opening.filter(|e| !e.deleted) else {
            return Ok(None);
        };
        let is_before = |s: &&Shown<'_>| {
            let date = s.row.txn_date.as_ref();
            s.is_new() && date.is_some_and(|d| *d < opening.entry_date)
        };
        let early = rows.iter().filter(is_before);
        let row_ids: Vec<String> = early.map(|s| s.row.id.clone()).collect();
        if row_ids.is_empty() {
            return Ok(None);
        }
        Ok(Some(ImportWarningDto {
            row_count: u32::try_from(row_ids.len()).map_err(ApiError::internal)?,
            row_ids,
            account_ids: vec![account_id.to_owned()],
            date: Some(opening.entry_date),
            ..warning(ImportWarningCode::BeforeOpeningBalance)
        }))
    }

    /// The accounts that Commit waits for: archived ones and, of a workbook, those that only their
    /// owner corrects, with the rows that go there and, apart, those that convert a transaction of
    /// theirs. The review's own comes without rows, except for those that reach it as another account.
    fn blocked_accounts(
        &self,
        batch: &ImportBatchRow,
        context: &Context,
        rows: &[Shown<'_>],
    ) -> Result<Vec<ImportWarningDto>, ApiError> {
        let about = |code, account_ids, row_ids: Vec<String>| {
            Ok::<_, ApiError>(ImportWarningDto {
                row_count: u32::try_from(row_ids.len()).map_err(ApiError::internal)?,
                row_ids,
                account_ids,
                ..warning(code)
            })
        };
        let is_workbook = batch.workbook_year.is_some();
        let mut going = accounts_written(context, rows);
        let mut warnings = Vec::new();
        for account in self.store.accounts()? {
            let Some(row_ids) = going.remove(account.id.as_str()) else {
                continue;
            };
            // Archived too, it says this: bringing it back would not be enough.
            let code = if is_workbook && self.is_closed_to_me(&account)? {
                ImportWarningCode::AccountOwnerOnly
            } else if account.is_archived {
                ImportWarningCode::AccountArchived
            } else {
                continue;
            };
            warnings.push(about(code, vec![account.id], row_ids)?);
        }
        // What is left goes to accounts that this Mac doesn't have any more.
        if is_workbook {
            let code = ImportWarningCode::AccountOwnerOnly;
            // Apart from the rest: until it is another, no row can be changed.
            let own = context.places.default_account();
            if own.and_then(|id| going.remove(id)).is_some() {
                warnings.push(about(code, Vec::new(), Vec::new())?);
            }
            let hidden: BTreeSet<String> = going.into_values().flatten().collect();
            if !hidden.is_empty() {
                warnings.push(about(code, Vec::new(), hidden.into_iter().collect())?);
            }
            let code = ImportWarningCode::ConvertsOwnerOnly;
            for (account_id, row_ids) in self.closed_converted(rows)? {
                warnings.push(about(code, account_id.into_iter().collect(), row_ids)?);
            }
        }
        Ok(warnings)
    }

    /// The rows that convert a transaction of an account that only its owner corrects, by account;
    /// by none, those of accounts that this Mac doesn't have any more.
    fn closed_converted(
        &self,
        rows: &[Shown<'_>],
    ) -> Result<BTreeMap<Option<String>, Vec<String>>, ApiError> {
        let converting = rows
            .iter()
            .filter(|s| s.decision == ImportDecision::Convert);
        let converting: HashMap<&str, &str> = converting
            .filter_map(|s| {
                let entry_id = s.row.outcome.matched_entry_id.as_deref()?;
                Some((entry_id, s.row.id.as_str()))
            })
            .collect();
        let mut closed: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
        if converting.is_empty() {
            return Ok(closed);
        }
        let accounts = self.accounts_open_to_me()?;
        let ids: Vec<String> = converting.keys().map(|id| (*id).to_owned()).collect();
        for posting in self.store.postings_of(&ids)? {
            let (Some(row_id), Some(account_id), false) = (
                converting.get(posting.entry_id.as_str()),
                posting.account_id,
                posting.deleted,
            ) else {
                continue;
            };
            let account = match accounts.get(&account_id) {
                Some(true) => continue,
                Some(false) => Some(account_id),
                None => None,
            };
            closed
                .entry(account)
                .or_default()
                .push((*row_id).to_owned());
        }
        Ok(closed)
    }

    /// Whether a workbook can't change a transaction: only its owner corrects one of its accounts.
    pub(crate) fn is_owner_only_entry(&self, entry_id: &str) -> Result<bool, ApiError> {
        let postings = self.store.entry_postings(entry_id)?;
        let live = postings.iter().filter(|p| !p.deleted);
        let accounts = live.filter_map(|p| p.account_id.as_deref());
        Ok(self.owner_only_among(accounts)?.is_some())
    }

    /// Every row of a review, with what it takes to show them. A workbook has none until it is
    /// opened.
    pub(crate) fn rows_in_context(
        &self,
        batch: &ImportBatchRow,
    ) -> Result<(Vec<ImportRowRow>, Context), ApiError> {
        let is_closed = batch.workbook_year.is_some()
            && batch.status == wire(ImportStatus::Staged)
            && !batch.is_prepared;
        if is_closed {
            let context = self.context(batch, self.places(batch)?, &[])?;
            return Ok((Vec::new(), context));
        }
        self.imported_rows(batch, self.store.import_rows(&batch.id)?)
    }

    /// The same out of `all` its rows, whether a workbook is opened or not.
    pub(crate) fn imported_rows(
        &self,
        batch: &ImportBatchRow,
        all: Vec<ImportRowRow>,
    ) -> Result<(Vec<ImportRowRow>, Context), ApiError> {
        let places = self.places(batch)?;
        let mut rows = Vec::new();
        for row in all {
            if places.has(&row)? {
                rows.push(row);
            }
        }
        let context = self.context(batch, places, &rows)?;
        Ok((rows, context))
    }

    fn context(
        &self,
        batch: &ImportBatchRow,
        places: Places,
        rows: &[ImportRowRow],
    ) -> Result<Context, ApiError> {
        let ids = rows
            .iter()
            .filter_map(|r| r.outcome.recurring_rule_id.as_deref());
        let account = batch.account_id.as_deref();
        let account = account.map(|id| self.store.account(id)).transpose()?;
        let account = account.flatten();
        let accounts = rows.iter().filter_map(|r| places.account_of(r));
        let accounts: BTreeSet<&str> = accounts.chain(places.default_account()).collect();
        let mut sides = HashMap::new();
        for id in accounts {
            if let Some(account) = self.store.account(id)? {
                sides.insert(id.to_owned(), self.side_of(&account)?);
            }
        }
        Ok(Context {
            sides,
            nowhere: Side::default(),
            places,
            // A workbook's rows don't arrive shared: they can be of several accounts.
            has_usual_split: batch.workbook_year.is_none()
                && account.is_some_and(|a| a.usual_split_json.is_some()),
            arrived: stored_split(batch.arrived_split_json.as_deref())?,
            splits: self.row_splits(&batch.id, rows)?,
            items: taken_items(rows, self.item_facts(&ids.collect())?),
            categories: match batch.status == wire(ImportStatus::Staged) {
                true => Some(self.categories()?),
                false => None,
            },
        })
    }

    pub(crate) fn side_of(&self, account: &AccountRow) -> Result<Side, ApiError> {
        Ok(Side {
            is_card: is_card(account),
            has_card_days: self.card_days(account)?.is_some(),
            has_payer: self.payer_of_account(&account.id)?.is_some(),
        })
    }

    /// The splits that the user set in a review, as typed.
    fn row_splits(
        &self,
        batch_id: &str,
        rows: &[ImportRowRow],
    ) -> Result<HashMap<String, SplitInput>, ApiError> {
        let mut splits = HashMap::new();
        for row in rows {
            if let Some(mode) = row.share_mode.as_ref().filter(|_| row.is_share_edited) {
                let (mode, parts) = (from_wire(mode)?, Vec::new());
                splits.insert(row.id.clone(), SplitInput { mode, parts });
            }
        }
        if splits.is_empty() {
            return Ok(splits);
        }
        for part in self.store.import_row_shares(batch_id)? {
            if let Some(split) = splits.get_mut(&part.row_id) {
                split.parts.push(SharePartInput {
                    member_id: part.member_id,
                    participant_id: part.participant_id,
                    new_participant_name: part.new_participant_name,
                    value: part.value,
                });
            }
        }
        Ok(splits)
    }

    pub(crate) fn review_page(
        &self,
        query: &ImportRowsQuery,
    ) -> Result<Page<ImportRowDto>, ApiError> {
        let mut f = Fields::default();
        let limit = query.limit.unwrap_or(LIMIT_DEFAULT);
        if !(1..=LIMIT_MAX).contains(&limit) {
            f.add("limit", FieldReason::OutOfRange);
        }
        // The last line of the page before.
        let after = query.cursor.as_deref().map(str::parse::<i64>);
        if matches!(after, Some(Err(_))) {
            f.add("cursor", FieldReason::Invalid);
        }
        f.finish()?;
        let after = after.and_then(Result::ok);
        let batch = self.batch(&query.batch_id)?;
        let (rows, context) = self.rows_in_context(&batch)?;
        let mut page = Vec::new();
        for row in rows.iter().filter(|r| after.is_none_or(|a| r.row_no > a)) {
            let shown = show(row, &context)?;
            if shown.is_in(query.filter) {
                page.push(shown);
            }
        }
        let limit = limit as usize;
        let next_cursor = (page.len() > limit).then(|| page[limit - 1].row.row_no.to_string());
        page.truncate(limit);
        Ok(Page {
            items: self.row_dtos(&batch, &context, &page)?,
            next_cursor,
        })
    }

    fn row_dtos(
        &self,
        batch: &ImportBatchRow,
        context: &Context,
        rows: &[Shown<'_>],
    ) -> Result<Vec<ImportRowDto>, ApiError> {
        let ids: Vec<String> = rows.iter().map(|s| s.row.id.clone()).collect();
        let accounts = rows.iter().filter_map(|s| context.places.account_of(s.row));
        let accounts: BTreeSet<String> = accounts.map(str::to_owned).collect();
        let accounts: Vec<String> = accounts.into_iter().collect();
        let candidates = self.store.import_candidates(&ids)?;
        let facts = self.candidate_facts(batch, &accounts, candidates)?;
        rows.iter()
            .map(|s| row_dto(s, batch, context, &facts))
            .collect()
    }

    /// The chosen rows, in the file's order; `NOT_FOUND` when one of the ids is not of a row of
    /// the review.
    pub(crate) fn select_rows(
        &self,
        review: &OpenReview,
        selection: &ImportRowSelection,
    ) -> Result<Vec<ImportRowDto>, ApiError> {
        let (filter, ids) = match selection {
            ImportRowSelection::Ids { ids } => (None, ids),
            ImportRowSelection::Filter { filter, except_ids } => (Some(*filter), except_ids),
        };
        let mut unseen: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut rows = show_all(&review.rows, &review.context)?;
        rows.retain(|s| {
            let is_named = unseen.remove(s.row.id.as_str());
            filter.map_or(is_named, |f| !is_named && s.is_in(f))
        });
        if !unseen.is_empty() {
            let message = "a row is not in this review";
            return Err(ApiError::new(ErrorCode::NotFound, message));
        }
        self.row_dtos(&review.batch, &review.context, &rows)
    }

    /// The candidates of some rows of a review, with what each one is.
    fn candidate_facts(
        &self,
        batch: &ImportBatchRow,
        accounts: &[String],
        candidates: Vec<ImportCandidateRow>,
    ) -> Result<CandidateFacts, ApiError> {
        let links = |link: fn(&ImportCandidateRow) -> Option<&String>| -> Vec<String> {
            candidates.iter().filter_map(link).cloned().collect()
        };
        let mut plans = Vec::new();
        let mut cuotas = HashMap::new();
        let installments: BTreeSet<String> =
            links(|c| c.installment_id.as_ref()).into_iter().collect();
        if !installments.is_empty() {
            plans = self.store.plans_on(accounts)?;
            let ids: Vec<String> = plans.iter().map(|(p, _)| p.id.clone()).collect();
            for i in self.store.installments_of(&ids)? {
                if installments.contains(&i.id) {
                    cuotas.insert(i.id.clone(), i);
                }
            }
        }
        let mut entry_ids = links(|c| c.entry_id.as_ref());
        entry_ids.extend(plans.iter().map(|(_, entry)| entry.clone()));
        let mut legs: HashMap<String, Vec<PostingRow>> = HashMap::new();
        for p in self.store.postings_of_entries(&entry_ids)? {
            let p = p.posting;
            legs.entry(p.entry_id.clone()).or_default().push(p);
        }
        let mut row_ids = links(|c| c.staged_row_id.as_ref());
        row_ids.extend(links(|c| c.taken_by_row_id.as_ref()));
        let recurring = links(|c| c.recurring_rule_id.as_ref());
        let items = self.item_facts(&recurring.iter().map(String::as_str).collect())?;
        let entries = self.store.entries_of(&entry_ids)?;
        let settled = self.store.shares_settled_by(&entry_ids)?;
        let reimbursements = settled.into_iter().filter_map(|s| s.settled_entry_id);
        let reimbursements = reimbursements.collect();
        let rows = self.store.import_rows_of(&row_ids)?;
        let mut batches = HashMap::new();
        for batch in self.store.open_import_batches()? {
            let places = self.places(&batch)?;
            batches.insert(batch.id.clone(), (batch, places));
        }
        let mut by_row: HashMap<String, Vec<ImportCandidateRow>> = HashMap::new();
        for c in candidates {
            by_row.entry(c.row_id.clone()).or_default().push(c);
        }
        let is_workbook = batch.workbook_year.is_some();
        Ok(CandidateFacts {
            open_to_me: is_workbook
                .then(|| self.accounts_open_to_me())
                .transpose()?,
            by_row,
            entries: entries
                .into_iter()
                .filter(|e| !e.deleted)
                .map(|e| (e.id.clone(), e))
                .collect(),
            legs,
            rows: rows.into_iter().map(|r| (r.id.clone(), r)).collect(),
            batches,
            plans: plans
                .into_iter()
                .map(|(p, entry)| (p.id.clone(), (p, entry)))
                .collect(),
            cuotas,
            items,
            reimbursements,
        })
    }
}

/// What the candidates of a page point at.
struct CandidateFacts {
    /// Of a workbook, which can't change what only its owner corrects (DEC-593): the accounts that
    /// this Mac has, and whether this member corrects each.
    open_to_me: Option<HashMap<String, bool>>,
    by_row: HashMap<String, Vec<ImportCandidateRow>>,
    entries: HashMap<String, EntryRow>,
    legs: HashMap<String, Vec<PostingRow>>,
    rows: HashMap<String, ImportRowRow>,
    batches: HashMap<String, (ImportBatchRow, Places)>,
    /// With its purchase's entry.
    plans: HashMap<String, (InstallmentPlanRow, String)>,
    cuotas: HashMap<String, InstallmentRow>,
    items: Items,
    /// The entries with which a friend paid back their share.
    reimbursements: HashSet<String>,
}

impl CandidateFacts {
    /// What a recorded entry moves, when it is in no category. A side on a hidden account is no
    /// category either.
    fn transfer(&self, entry_id: &str) -> Option<ImportTransferKind> {
        let entry = self.entries.get(entry_id)?;
        let legs = self.legs.get(entry_id)?;
        if legs.iter().any(|l| l.category_id.is_some()) {
            return None;
        }
        if entry.kind == transactions::SETTLEMENT || self.reimbursements.contains(entry_id) {
            Some(ImportTransferKind::BetweenPeople)
        } else {
            Some(ImportTransferKind::OwnAccounts)
        }
    }

    /// `None` when what it points at was deleted meanwhile, or a workbook would convert what is in
    /// an account that this Mac doesn't have any more.
    fn dto(
        &self,
        c: &ImportCandidateRow,
        batch: &ImportBatchRow,
        account_id: Option<&str>,
    ) -> Result<Option<ImportCandidateDto>, ApiError> {
        let mut dto = ImportCandidateDto {
            kind: from_wire(&c.kind)?,
            entry_id: c.entry_id.clone(),
            row_id: c.staged_row_id.clone(),
            installment_id: c.installment_id.clone(),
            recurring_rule_id: c.recurring_rule_id.clone(),
            score: c.score,
            date: String::new(),
            description: String::new(),
            account_id: None,
            category_id: None,
            amount: None,
            installment: None,
            file_name: None,
            taken_by_date: None,
            is_used_by_earlier_import: c.is_used_by_earlier,
            is_used_by_another_review: false,
            not_convertible_reason: c
                .not_convertible_reason
                .as_deref()
                .map(from_wire)
                .transpose()?,
        };
        if let (ImportCandidateKind::Convertible, Some(entry_id), Some(accounts)) =
            (dto.kind, &c.entry_id, &self.open_to_me)
        {
            let legs = self.legs.get(entry_id).into_iter().flatten();
            for account_id in legs.filter_map(|l| l.account_id.as_ref()) {
                match accounts.get(account_id) {
                    Some(true) => {}
                    Some(false) => {
                        dto.kind = ImportCandidateKind::NotConvertible;
                        dto.not_convertible_reason = Some(ImportNotConvertible::OwnerOnly);
                    }
                    None => return Ok(None),
                }
            }
        }
        if let Some(taker) = c.taken_by_row_id.as_ref().and_then(|id| self.rows.get(id)) {
            if taker.batch_id == batch.id {
                dto.taken_by_date = taker.txn_date.clone();
            } else {
                dto.is_used_by_another_review = true;
            }
        }
        let is_live = if let Some(id) = &c.entry_id {
            self.describe_entry(&mut dto, id, account_id)?
        } else if let Some(id) = &c.staged_row_id {
            self.describe_row(&mut dto, id, batch)?
        } else if let Some(id) = &c.installment_id {
            self.describe_installment(&mut dto, id, account_id)?
        } else if let Some(id) = &c.recurring_rule_id {
            self.describe_item(&mut dto, id, c.occurrence_date.as_deref())
        } else {
            false
        };
        Ok(is_live.then_some(dto))
    }

    /// Seen from the row's account when it is there, else from the other one.
    fn describe_entry(
        &self,
        dto: &mut ImportCandidateDto,
        id: &str,
        account_id: Option<&str>,
    ) -> Result<bool, ApiError> {
        let Some(entry) = self.entries.get(id) else {
            return Ok(false);
        };
        dto.date = entry.entry_date.clone();
        dto.description = entry.description.clone();
        let legs = self.legs.get(id).map(Vec::as_slice).unwrap_or_default();
        let on_accounts = || legs.iter().filter(|l| l.account_id.is_some());
        let own = on_accounts().find(|l| l.account_id.as_deref() == account_id);
        if let Some(leg) = own.or_else(|| on_accounts().next()) {
            dto.account_id = leg.account_id.clone();
            dto.amount = Some(if self.transfer(id).is_some() {
                unsigned(leg.amount_minor, &leg.currency_code)?
            } else {
                signed(leg.amount_minor, &leg.currency_code)?
            });
        }
        let mut categories = legs.iter().filter_map(|l| l.category_id.as_ref());
        // Split over several, it has no one category to show.
        dto.category_id = categories.next().cloned();
        if categories.next().is_some() {
            dto.category_id = None;
        }
        Ok(true)
    }

    fn describe_row(
        &self,
        dto: &mut ImportCandidateDto,
        id: &str,
        batch: &ImportBatchRow,
    ) -> Result<bool, ApiError> {
        let Some(row) = self.rows.get(id) else {
            return Ok(false);
        };
        let Some((other, places)) = self.batches.get(&row.batch_id) else {
            return Ok(false);
        };
        dto.date = row.txn_date.clone().unwrap_or_default();
        dto.description = row.description.clone();
        dto.account_id = places.account_of(row).map(str::to_owned);
        dto.category_id = row.category_id.clone();
        dto.amount = row_amount(row)?;
        dto.file_name = (other.id != batch.id).then(|| other.file_name.clone());
        Ok(true)
    }

    fn describe_installment(
        &self,
        dto: &mut ImportCandidateDto,
        id: &str,
        account_id: Option<&str>,
    ) -> Result<bool, ApiError> {
        let Some(cuota) = self.cuotas.get(id) else {
            return Ok(false);
        };
        let Some((plan, entry)) = self.plans.get(&cuota.plan_id) else {
            return Ok(false);
        };
        let is_live = self.describe_entry(dto, entry, account_id)?;
        dto.amount = Some(signed(-cuota.amount_minor, &plan.currency_code)?);
        dto.installment = Some(installment_ref(cuota.number, plan.installments)?);
        Ok(is_live)
    }

    fn describe_item(&self, dto: &mut ImportCandidateDto, id: &str, date: Option<&str>) -> bool {
        let Some(item) = self.items.get(id) else {
            return false;
        };
        dto.date = date.unwrap_or_default().to_owned();
        dto.description = item.name.clone();
        dto.account_id = Some(item.account_id.clone());
        dto.category_id = item.category_id.clone();
        dto.amount = item.amount.map(MoneyDto::from_money);
        true
    }
}

/// The accounts that the rows go to, whose opening balance a workbook may move: each with the rows
/// that say so themselves. The review's own is always one.
pub(crate) fn accounts_written<'a>(
    context: &'a Context,
    rows: &[Shown<'a>],
) -> BTreeMap<&'a str, Vec<String>> {
    let own = context.places.default_account();
    let mut going: BTreeMap<&str, Vec<String>> =
        own.map(|id| (id, Vec::new())).into_iter().collect();
    for s in rows.iter().filter(|s| s.is_written()) {
        let account = context.places.account_of(s.row);
        if let Some(id) = account.filter(|id| Some(*id) != own) {
            going.entry(id).or_default().push(s.row.id.clone());
        }
        if let Some(id) = s.row.outcome.transfer_account_id.as_deref() {
            going.entry(id).or_default().push(s.row.id.clone());
        }
    }
    going
}

impl Shown<'_> {
    /// Whether the app or the user still has to read a cell of it.
    fn has_errors(&self) -> bool {
        self.decision != ImportDecision::Skip && self.issues.iter().any(|i| !i.is_corrected)
    }

    fn is_in(&self, filter: ImportFilter) -> bool {
        use ImportDecision as D;
        match filter {
            ImportFilter::Unresolved => self.decision == D::Pending,
            ImportFilter::Duplicates => self.decision == D::Merge,
            ImportFilter::Transfers => matches!(self.decision, D::Transfer | D::Convert),
            ImportFilter::Errors => self.has_errors(),
            ImportFilter::All => true,
        }
    }

    /// Whether Commit creates a transaction with it.
    pub(crate) fn is_new(&self) -> bool {
        use ImportDecision as D;
        match self.decision {
            D::Create | D::Transfer | D::InstallmentPurchase | D::InstallmentRest => true,
            D::Merge | D::Convert => false,
            D::Pending | D::Skip | D::InstallmentKnown | D::InOpeningBalance => false,
        }
    }

    /// Whether Commit creates or changes a transaction with it.
    pub(crate) fn is_written(&self) -> bool {
        self.is_new()
            || matches!(
                self.decision,
                ImportDecision::Merge | ImportDecision::Convert
            )
    }

    /// What Commit adds to the review's account: a purchase in cuotas owes all of them at once,
    /// and a transaction it merges with is already counted, unless it is among the `later` ones,
    /// recorded after the period. `None` when it is too large.
    fn added_minor(&self, later: &BTreeSet<String>) -> Option<i64> {
        let entry = self.row.outcome.matched_entry_id.as_ref();
        let is_later = entry.is_some_and(|id| later.contains(id));
        match self.decision {
            ImportDecision::Merge if is_later => Some(self.row.amount_minor.unwrap_or_default()),
            _ => self.recorded_minor(),
        }
    }

    /// What Commit adds to the row's own account; `None` when it isn't known.
    pub(crate) fn recorded_minor(&self) -> Option<i64> {
        use ImportDecision as D;
        Some(match self.decision {
            D::Create | D::Transfer | D::Convert => self.row.amount_minor.unwrap_or_default(),
            D::InstallmentPurchase | D::InstallmentRest => -self.purchase?.total_minor,
            D::Pending | D::Skip | D::Merge | D::InstallmentKnown | D::InOpeningBalance => 0,
        })
    }
}

fn batch_dto(
    batch: &ImportBatchRow,
    context: &Context,
    rows: &[Shown<'_>],
) -> Result<ImportBatchDto, ApiError> {
    let mut counts = ImportCountsDto {
        unresolved: 0,
        duplicates: 0,
        transfers: 0,
        errors: 0,
        all: 0,
    };
    let (mut suggested_count, mut transaction_count) = (0, 0);
    for row in rows {
        let is = |filter| u32::from(row.is_in(filter));
        counts.unresolved += is(ImportFilter::Unresolved);
        counts.duplicates += is(ImportFilter::Duplicates);
        counts.transfers += is(ImportFilter::Transfers);
        counts.errors += is(ImportFilter::Errors);
        counts.all += 1;
        let is_suggested = row.category_source == Some(CategorySource::Suggested);
        // A transfer has no category.
        let is_new = row.is_new() && row.decision != ImportDecision::Transfer;
        let is_used = is_new || row.decision == ImportDecision::Pending;
        suggested_count += u32::from(is_suggested && is_used);
        transaction_count += u32::from(row.is_written());
    }
    let status: ImportStatus = from_wire(&batch.status)?;
    let count = |n: i64| u32::try_from(n).map_err(ApiError::internal);
    Ok(ImportBatchDto {
        id: batch.id.clone(),
        kind: match batch.workbook_year {
            Some(_) => ImportKind::Workbook,
            None => ImportKind::Statement,
        },
        status,
        file_name: batch.file_name.clone(),
        account_id: batch.account_id.clone(),
        profile_id: batch.profile_id.clone(),
        year: batch
            .workbook_year
            .map(|y| u16::try_from(y).map_err(ApiError::internal))
            .transpose()?,
        period_start: batch.period_start.clone(),
        period_end: batch.period_end.clone(),
        created_at: batch.created_at.clone(),
        committed_at: batch.committed_at.clone(),
        reverted_at: batch.reverted_at.clone(),
        can_undo: status == ImportStatus::Committed && batch.is_local,
        is_prepared: batch.is_prepared,
        has_choices: batch.has_choices,
        arrived_split: context
            .arrived
            .clone()
            .filter(|_| status == ImportStatus::Staged),
        has_usual_split: context.has_usual_split,
        counts,
        suggested_count,
        can_commit: status == ImportStatus::Staged
            && counts.unresolved == 0
            && (batch.workbook_year.is_none() || batch.is_prepared && counts.all > 0),
        transaction_count,
        opening_balance_count: 0,
        created_count: count(batch.created_count)?,
        merged_count: count(batch.merged_count)?,
        skipped_count: count(batch.skipped_count)?,
        closing: None,
        checks: Some(Vec::new()),
        totals_exclude_payments: false,
        warnings: Vec::new(),
    })
}

fn row_dto(
    shown: &Shown<'_>,
    batch: &ImportBatchRow,
    context: &Context,
    facts: &CandidateFacts,
) -> Result<ImportRowDto, ApiError> {
    let row = shown.row;
    let account_id = context.places.account_of(row);
    let installment = match (row.installment_no, row.installment_total) {
        (Some(number), Some(total)) => Some(installment_ref(number, total)?),
        _ => None,
    };
    let candidates = facts.by_row.get(&row.id).into_iter().flatten();
    let candidates = candidates.filter_map(|c| facts.dto(c, batch, account_id).transpose());
    let candidates = candidates.collect::<Result<Vec<_>, _>>()?;
    let total = shown.purchase.map(|p| p.total_minor);
    let cash_price =
        total.map(|total| money(row.cash_price_minor.unwrap_or(total), &row.currency_code));
    let joined = row.outcome.matched_entry_id.as_deref();
    let transfer = match shown.decision {
        ImportDecision::Transfer | ImportDecision::Convert => Some(ImportTransferKind::OwnAccounts),
        ImportDecision::Merge => joined.and_then(|entry| facts.transfer(entry)),
        _ => None,
    };
    let status = row.status.as_deref().map(from_wire).transpose()?;
    let seen = row.outcome.seen_before.as_deref();
    let is_omitted = shown.decision == ImportDecision::Skip;
    let later = shown.purchase.filter(|p| p.number > 1);
    Ok(ImportRowDto {
        id: row.id.clone(),
        line: u32::try_from(row.row_no).map_err(ApiError::internal)?,
        date: row.txn_date.clone(),
        file_description: row.description.clone(),
        description: row
            .edited_description
            .clone()
            .unwrap_or_else(|| row.description.clone()),
        amount: shown_amount(row, transfer)?,
        transfer,
        account_id: account_id.map(str::to_owned),
        category_id: shown.category_id.map(str::to_owned),
        category_source: shown.category_source,
        rule_id: row
            .rule_id
            .clone()
            .filter(|_| shown.category_source == Some(CategorySource::Rule)),
        memo: row.memo.clone().unwrap_or_default(),
        status: status.unwrap_or(LegStatus::Cleared),
        installment,
        first_due_month: shown.first_due_month.map(str::to_owned),
        needs_first_due_month: shown.needs_first_due_month,
        cash_price: cash_price.transpose()?,
        purchase_total: total
            .map(|total| money(total, &row.currency_code))
            .transpose()?,
        has_interest: has_interest(row, shown.purchase),
        interest_category_id: row.interest_category_id.clone(),
        decision: shown.decision,
        pending_reason: shown.pending_reason,
        options: options(
            shown.is_unread || is_zero(shown.row),
            shown.purchase,
            &candidates,
        ),
        may_be_payment: may_be_payment(row, context.side(row).is_card)?,
        can_restore: is_omitted && !is_zero(row) && batch.status == wire(ImportStatus::Staged),
        is_not_movement: is_omitted && (row.is_set_aside || is_zero(row)),
        rest_count: later.map(|p| p.cuotas),
        is_refund: shown.is_refund,
        seen_before: seen.map(from_wire).transpose()?,
        can_share: shown.can_share,
        split: shown.split.cloned(),
        matched_entry_id: row.outcome.matched_entry_id.clone(),
        installment_id: row.outcome.installment_id.clone(),
        recurring_rule_id: row
            .outcome
            .recurring_rule_id
            .clone()
            .filter(|_| shown.item.is_some()),
        transfer_account_id: row.outcome.transfer_account_id.clone(),
        paired_row_id: row.outcome.paired_row_id.clone(),
        candidates,
        issues: shown.issues.clone(),
    })
}

/// The row's money as Transacciones writes it (MASTER §2): no sign for a transfer.
fn shown_amount(
    row: &ImportRowRow,
    transfer: Option<ImportTransferKind>,
) -> Result<Option<MoneyDto>, ApiError> {
    if transfer.is_none() {
        return row_amount(row);
    }
    let amount = row
        .amount_minor
        .map(|minor| unsigned(minor, &row.currency_code));
    amount.transpose()
}

fn may_be_payment(row: &ImportRowRow, is_card: bool) -> Result<bool, ApiError> {
    let Some(minor) = row.amount_minor else {
        return Ok(false);
    };
    let amount = Money::new(minor, currency_code(&row.currency_code)?);
    let is_cuota = row.installment_no.is_some();
    Ok(may_be_card_payment(
        is_card,
        amount,
        is_cuota,
        &row.description,
    ))
}

fn row_amount(row: &ImportRowRow) -> Result<Option<MoneyDto>, ApiError> {
    let amount = row
        .amount_minor
        .map(|minor| signed(minor, &row.currency_code));
    amount.transpose()
}

fn signed(minor: i64, currency: &str) -> Result<MoneyDto, ApiError> {
    transactions::signed(Money::new(minor, currency_code(currency)?))
}

/// A transfer's.
fn unsigned(minor: i64, currency: &str) -> Result<MoneyDto, ApiError> {
    let amount = Money::new(minor, currency_code(currency)?);
    transactions::row_amount(TxKind::Transfer, amount)
}

fn money(minor: i64, currency: &str) -> Result<MoneyDto, ApiError> {
    Ok(MoneyDto::from_money(Money::new(
        minor,
        currency_code(currency)?,
    )))
}

fn installment_ref(number: i64, total: i64) -> Result<InstallmentRefDto, ApiError> {
    let small = |n: i64| u8::try_from(n).map_err(ApiError::internal);
    Ok(InstallmentRefDto {
        number: small(number)?,
        total: small(total)?,
    })
}
