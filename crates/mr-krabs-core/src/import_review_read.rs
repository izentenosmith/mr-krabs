//! Reading the review of a bank's file (REQ-511): its figures, and its rows by filter and page.
//!
//! What a row takes from the recurring item it pays (category and split, N-531) and the category
//! it still lacks are worked out here on each reading, so they are never out of date. Commit has
//! to ask the same [`Shown`].

use std::collections::{BTreeSet, HashMap};

use mrk_money::Money;
use mrk_store::{
    EntryRow, ImportBatchRow, ImportCandidateRow, ImportRowRow, InstallmentPlanRow, InstallmentRow,
    PostingRow,
};

use crate::api::{
    CategorySource, ImportBatchDto, ImportCandidateDto, ImportClosingDto, ImportCountsDto,
    ImportDecision, ImportFilter, ImportKind, ImportPendingReason, ImportRowDto, ImportRowsQuery,
    ImportStatus, ImportWarningCode, ImportWarningDto, InstallmentRefDto, LegStatus, MoneyDto,
    Page, SplitInput,
};
use crate::recurring::ItemFacts;
use crate::rules::Categories;
use crate::support::{Fields, check_id, currency_code, from_wire, wire};
use crate::{ApiError, App, ErrorCode};

const LIMIT_DEFAULT: u32 = 100;
const LIMIT_MAX: u32 = 500;

/// A row as the user sees it, which is also what Commit writes.
struct Shown<'a> {
    row: &'a ImportRowRow,
    /// Of the live item it pays.
    item: Option<&'a ItemFacts>,
    category_id: Option<&'a str>,
    category_source: Option<CategorySource>,
    decision: ImportDecision,
    pending_reason: Option<ImportPendingReason>,
    needs_first_due_month: bool,
}

type Items = HashMap<String, ItemFacts>;

/// What the rows of a review need to be shown, besides themselves.
struct Context {
    /// The recurring items they pay.
    items: Items,
    /// The first month of a purchase can be worked out from the card's days.
    has_card_days: bool,
    /// Of an open review, where what a row lacks is worked out. What was committed stays.
    categories: Option<Categories>,
}

fn show<'a>(row: &'a ImportRowRow, context: &'a Context) -> Result<Shown<'a>, ApiError> {
    use ImportDecision as D;
    let source: Option<CategorySource> =
        row.category_source.as_deref().map(from_wire).transpose()?;
    let paid = row.outcome.recurring_rule_id.as_ref();
    let item = paid.and_then(|id| context.items.get(id));
    let open = context.categories.as_ref();
    let is_usable = |id: &&str| open.is_none_or(|c| c.refusal(id).is_none());
    let items = item.and_then(|i| i.category_id.as_deref());
    let own = row.category_id.as_deref().filter(is_usable);
    // The item's, unless the user chose another.
    let (category_id, category_source) = match items.filter(is_usable) {
        Some(id) if source != Some(CategorySource::User) => (Some(id), None),
        _ => (own, source.filter(|_| own.is_some())),
    };
    let stored = from_wire(&row.outcome.decision)?;
    let is_purchase =
        open.is_some() && matches!(stored, D::InstallmentPurchase | D::InstallmentRest);
    let needs_first_due_month = is_purchase && !context.has_card_days;
    let (decision, pending_reason) =
        if (is_purchase || open.is_some() && stored == D::Create) && category_id.is_none() {
            (D::Pending, Some(ImportPendingReason::CategoryMissing))
        } else if needs_first_due_month && row.first_due_month.is_none() {
            (D::Pending, Some(ImportPendingReason::FirstDueMissing))
        } else {
            let reason = row.outcome.pending_reason.as_deref();
            (stored, reason.map(from_wire).transpose()?)
        };
    Ok(Shown {
        row,
        item,
        category_id,
        category_source,
        decision,
        pending_reason,
        needs_first_due_month,
    })
}

fn show_all<'a>(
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

impl App {
    pub(crate) fn import_batch_dto(&self, id: &str) -> Result<ImportBatchDto, ApiError> {
        let batch = self.batch(id)?;
        let rows = self.store.import_rows(id)?;
        let context = self.context(&batch, &rows)?;
        let shown = show_all(&rows, &context)?;
        let mut dto = batch_dto(&batch, &shown)?;
        if dto.status == ImportStatus::Staged {
            dto.closing = self.closing(&batch, &shown)?;
            dto.warnings = self.warnings(&batch, &shown)?;
            let is_archived = |w: &ImportWarningDto| w.code == ImportWarningCode::AccountArchived;
            dto.can_commit &= !dto.warnings.iter().any(is_archived);
        }
        Ok(dto)
    }

    /// Every import, newest first, without what needs the ledger.
    pub(crate) fn import_batch_dtos(&self) -> Result<Vec<ImportBatchDto>, ApiError> {
        let batches = self.store.import_batches()?;
        let dtos = batches.iter().map(|batch| {
            let rows = self.store.import_rows(&batch.id)?;
            let context = self.context(batch, &rows)?;
            let shown = show_all(&rows, &context)?;
            let mut dto = batch_dto(batch, &shown)?;
            if let Some(account_id) = batch.account_id.as_ref().filter(|_| dto.can_commit) {
                dto.can_commit = self.archived_accounts(account_id, &shown)?.is_none();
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
    ) -> Result<Vec<ImportWarningDto>, ApiError> {
        let mut warnings: Vec<_> = self.workbook_months(rows)?.into_iter().collect();
        if let Some(account_id) = &batch.account_id {
            warnings.extend(self.before_opening_balance(account_id, rows)?);
            warnings.extend(self.archived_accounts(account_id, rows)?);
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

    /// The review's account and those of its transfers, when archived.
    fn archived_accounts(
        &self,
        account_id: &str,
        rows: &[Shown<'_>],
    ) -> Result<Option<ImportWarningDto>, ApiError> {
        let mut used: BTreeSet<&str> = rows
            .iter()
            .filter(|s| s.is_written())
            .filter_map(|s| s.row.outcome.transfer_account_id.as_deref())
            .collect();
        used.insert(account_id);
        let accounts = self.store.accounts()?;
        let account_ids: Vec<String> = accounts
            .into_iter()
            .filter(|a| a.is_archived && used.contains(a.id.as_str()))
            .map(|a| a.id)
            .collect();
        Ok((!account_ids.is_empty()).then(|| ImportWarningDto {
            account_ids,
            ..warning(ImportWarningCode::AccountArchived)
        }))
    }

    fn context(&self, batch: &ImportBatchRow, rows: &[ImportRowRow]) -> Result<Context, ApiError> {
        let ids = rows
            .iter()
            .filter_map(|r| r.outcome.recurring_rule_id.as_deref());
        let account = batch.account_id.as_deref();
        let account = account.map(|id| self.store.account(id)).transpose()?;
        let days = account.flatten().map(|a| self.card_days(&a)).transpose()?;
        Ok(Context {
            items: self.item_facts(&ids.collect())?,
            has_card_days: days.flatten().is_some(),
            categories: match batch.status == wire(ImportStatus::Staged) {
                true => Some(self.categories()?),
                false => None,
            },
        })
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
        let rows = self.store.import_rows(&batch.id)?;
        let context = self.context(&batch, &rows)?;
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
        let ids: Vec<String> = page.iter().map(|s| s.row.id.clone()).collect();
        let facts = self.candidate_facts(&batch, self.store.import_candidates(&ids)?)?;
        let items = page.iter().map(|s| row_dto(s, &batch, &facts));
        Ok(Page {
            items: items.collect::<Result<_, _>>()?,
            next_cursor,
        })
    }

    /// The candidates of some rows of a review, with what each one is.
    fn candidate_facts(
        &self,
        batch: &ImportBatchRow,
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
            plans = self.store.plans_on(batch.account_id.as_slice())?;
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
        let rows = self.store.import_rows_of(&row_ids)?;
        let batches = self.store.open_import_batches()?;
        let mut by_row: HashMap<String, Vec<ImportCandidateRow>> = HashMap::new();
        for c in candidates {
            by_row.entry(c.row_id.clone()).or_default().push(c);
        }
        Ok(CandidateFacts {
            by_row,
            entries: entries
                .into_iter()
                .filter(|e| !e.deleted)
                .map(|e| (e.id.clone(), e))
                .collect(),
            legs,
            rows: rows.into_iter().map(|r| (r.id.clone(), r)).collect(),
            batches: batches.into_iter().map(|b| (b.id.clone(), b)).collect(),
            plans: plans
                .into_iter()
                .map(|(p, entry)| (p.id.clone(), (p, entry)))
                .collect(),
            cuotas,
            items,
        })
    }
}

/// What the candidates of a page point at.
struct CandidateFacts {
    by_row: HashMap<String, Vec<ImportCandidateRow>>,
    entries: HashMap<String, EntryRow>,
    legs: HashMap<String, Vec<PostingRow>>,
    rows: HashMap<String, ImportRowRow>,
    batches: HashMap<String, ImportBatchRow>,
    /// With its purchase's entry.
    plans: HashMap<String, (InstallmentPlanRow, String)>,
    cuotas: HashMap<String, InstallmentRow>,
    items: Items,
}

impl CandidateFacts {
    /// `None` when what it points at was deleted meanwhile.
    fn dto(
        &self,
        c: &ImportCandidateRow,
        batch: &ImportBatchRow,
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
            not_convertible_reason: c
                .not_convertible_reason
                .as_deref()
                .map(from_wire)
                .transpose()?,
        };
        if let Some(taker) = c.taken_by_row_id.as_ref().and_then(|id| self.rows.get(id)) {
            dto.taken_by_date = taker
                .txn_date
                .clone()
                .filter(|_| taker.batch_id == batch.id);
        }
        let is_live = if let Some(id) = &c.entry_id {
            self.describe_entry(&mut dto, id, batch)?
        } else if let Some(id) = &c.staged_row_id {
            self.describe_row(&mut dto, id, batch)?
        } else if let Some(id) = &c.installment_id {
            self.describe_installment(&mut dto, id, batch)?
        } else if let Some(id) = &c.recurring_rule_id {
            self.describe_item(&mut dto, id, c.occurrence_date.as_deref())
        } else {
            false
        };
        Ok(is_live.then_some(dto))
    }

    /// Seen from the review's account when it is there, else from the other one.
    fn describe_entry(
        &self,
        dto: &mut ImportCandidateDto,
        id: &str,
        batch: &ImportBatchRow,
    ) -> Result<bool, ApiError> {
        let Some(entry) = self.entries.get(id) else {
            return Ok(false);
        };
        dto.date = entry.entry_date.clone();
        dto.description = entry.description.clone();
        let legs = self.legs.get(id).map(Vec::as_slice).unwrap_or_default();
        let on_accounts = || legs.iter().filter(|l| l.account_id.is_some());
        let own = on_accounts().find(|l| l.account_id == batch.account_id);
        if let Some(leg) = own.or_else(|| on_accounts().next()) {
            dto.account_id = leg.account_id.clone();
            dto.amount = Some(money(leg.amount_minor, &leg.currency_code)?);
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
        let Some(other) = self.batches.get(&row.batch_id) else {
            return Ok(false);
        };
        dto.date = row.txn_date.clone().unwrap_or_default();
        dto.description = row.description.clone();
        dto.account_id = other.account_id.clone();
        dto.category_id = row.category_id.clone();
        dto.amount = row_amount(row)?;
        dto.file_name = (other.id != batch.id).then(|| other.file_name.clone());
        Ok(true)
    }

    fn describe_installment(
        &self,
        dto: &mut ImportCandidateDto,
        id: &str,
        batch: &ImportBatchRow,
    ) -> Result<bool, ApiError> {
        let Some(cuota) = self.cuotas.get(id) else {
            return Ok(false);
        };
        let Some((plan, entry)) = self.plans.get(&cuota.plan_id) else {
            return Ok(false);
        };
        let is_live = self.describe_entry(dto, entry, batch)?;
        dto.amount = Some(money(-cuota.amount_minor, &plan.currency_code)?);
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

impl Shown<'_> {
    /// Whether the app or the user still has to read a cell of it.
    fn has_errors(&self) -> bool {
        self.decision != ImportDecision::Skip && self.row.issues_json != "[]"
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
    fn is_new(&self) -> bool {
        use ImportDecision as D;
        match self.decision {
            D::Create | D::Transfer | D::InstallmentPurchase | D::InstallmentRest => true,
            D::Merge | D::Convert => false,
            D::Pending | D::Skip | D::InstallmentKnown | D::InOpeningBalance => false,
        }
    }

    /// Whether Commit creates or changes a transaction with it.
    fn is_written(&self) -> bool {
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
        use ImportDecision as D;
        let amount = self.row.amount_minor.unwrap_or_default();
        let total = self.row.installment_total.unwrap_or(1);
        let cuotas = match self.decision {
            D::Create | D::Transfer | D::Convert => 1,
            D::InstallmentPurchase => total,
            D::InstallmentRest => total - self.row.installment_no.unwrap_or(1) + 1,
            D::Merge => {
                let entry = self.row.outcome.matched_entry_id.as_ref();
                i64::from(entry.is_some_and(|id| later.contains(id)))
            }
            D::Pending | D::Skip | D::InstallmentKnown | D::InOpeningBalance => 0,
        };
        amount.checked_mul(cuotas)
    }

    fn split(&self) -> Option<SplitInput> {
        self.item.and_then(|i| i.split.clone())
    }
}

fn batch_dto(batch: &ImportBatchRow, rows: &[Shown<'_>]) -> Result<ImportBatchDto, ApiError> {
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
        counts,
        suggested_count,
        can_commit: status == ImportStatus::Staged && counts.unresolved == 0,
        transaction_count,
        budget_count: count(batch.budget_count)?,
        opening_balance_count: 0,
        created_count: count(batch.created_count)?,
        merged_count: count(batch.merged_count)?,
        skipped_count: count(batch.skipped_count)?,
        closing: None,
        warnings: Vec::new(),
    })
}

fn row_dto(
    shown: &Shown<'_>,
    batch: &ImportBatchRow,
    facts: &CandidateFacts,
) -> Result<ImportRowDto, ApiError> {
    let row = shown.row;
    let installment = match (row.installment_no, row.installment_total) {
        (Some(number), Some(total)) => Some(installment_ref(number, total)?),
        _ => None,
    };
    let candidates = facts.by_row.get(&row.id).into_iter().flatten();
    let candidates = candidates.filter_map(|c| facts.dto(c, batch).transpose());
    let status = row.status.as_deref().map(from_wire).transpose()?;
    let seen = row.outcome.seen_before.as_deref();
    Ok(ImportRowDto {
        id: row.id.clone(),
        line: u32::try_from(row.row_no).map_err(ApiError::internal)?,
        date: row.txn_date.clone(),
        file_description: row.description.clone(),
        description: row.description.clone(),
        amount: row_amount(row)?,
        account_id: batch.account_id.clone(),
        category_id: shown.category_id.map(str::to_owned),
        category_source: shown.category_source,
        rule_id: row
            .rule_id
            .clone()
            .filter(|_| shown.category_source == Some(CategorySource::Rule)),
        memo: row.memo.clone().unwrap_or_default(),
        status: status.unwrap_or(LegStatus::Cleared),
        installment,
        first_due_month: row.first_due_month.clone(),
        needs_first_due_month: shown.needs_first_due_month,
        cash_price: None,
        has_interest: false,
        interest_category_id: None,
        decision: shown.decision,
        pending_reason: shown.pending_reason,
        options: Vec::new(),
        is_refund: false,
        seen_before: seen.map(from_wire).transpose()?,
        can_share: false,
        split: shown.split(),
        matched_entry_id: row.outcome.matched_entry_id.clone(),
        installment_id: row.outcome.installment_id.clone(),
        recurring_rule_id: row
            .outcome
            .recurring_rule_id
            .clone()
            .filter(|_| shown.item.is_some()),
        transfer_account_id: row.outcome.transfer_account_id.clone(),
        paired_row_id: row.outcome.paired_row_id.clone(),
        candidates: candidates.collect::<Result<_, _>>()?,
        issues: serde_json::from_str(&row.issues_json).map_err(ApiError::internal)?,
    })
}

fn row_amount(row: &ImportRowRow) -> Result<Option<MoneyDto>, ApiError> {
    let amount = row
        .amount_minor
        .map(|minor| money(minor, &row.currency_code));
    amount.transpose()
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
