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
    CategorySource, ImportBatchDto, ImportCandidateDto, ImportCountsDto, ImportDecision,
    ImportFilter, ImportKind, ImportPendingReason, ImportRowDto, ImportRowsQuery, ImportStatus,
    InstallmentRefDto, LegStatus, MoneyDto, Page, SplitInput,
};
use crate::recurring::ItemFacts;
use crate::support::{Fields, check_id, currency_code, from_wire};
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
}

type Items = HashMap<String, ItemFacts>;

fn show<'a>(row: &'a ImportRowRow, items: &'a Items) -> Result<Shown<'a>, ApiError> {
    use ImportDecision as D;
    let source: Option<CategorySource> =
        row.category_source.as_deref().map(from_wire).transpose()?;
    let paid = row.outcome.recurring_rule_id.as_ref();
    let item = paid.and_then(|id| items.get(id));
    // The item's, unless the user chose another.
    let (category_id, category_source) = match item.and_then(|i| i.category_id.as_deref()) {
        Some(id) if source != Some(CategorySource::User) => (Some(id), None),
        _ => (row.category_id.as_deref(), source),
    };
    let stored = from_wire(&row.outcome.decision)?;
    let needs_category = matches!(
        stored,
        D::Create | D::InstallmentPurchase | D::InstallmentRest
    );
    let (decision, pending_reason) = if needs_category && category_id.is_none() {
        (D::Pending, Some(ImportPendingReason::CategoryMissing))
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
    })
}

impl App {
    pub(crate) fn import_batch_dto(&self, id: &str) -> Result<ImportBatchDto, ApiError> {
        let batch = self.batch(id)?;
        let rows = self.store.import_rows(id)?;
        let items = self.items_paid_by(&rows)?;
        let shown: Vec<Shown<'_>> = rows
            .iter()
            .map(|r| show(r, &items))
            .collect::<Result<_, _>>()?;
        batch_dto(&batch, &shown)
    }

    fn batch(&self, id: &str) -> Result<ImportBatchRow, ApiError> {
        check_id(id)?;
        self.store
            .import_batch(id)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no import {id}")))
    }

    fn items_paid_by(&self, rows: &[ImportRowRow]) -> Result<Items, ApiError> {
        let ids = rows
            .iter()
            .filter_map(|r| r.outcome.recurring_rule_id.as_deref());
        self.item_facts(&ids.collect())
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
        let items = self.items_paid_by(&rows)?;
        let mut page = Vec::new();
        for row in rows.iter().filter(|r| after.is_none_or(|a| r.row_no > a)) {
            let shown = show(row, &items)?;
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

    /// Whether Commit creates or changes a transaction with it.
    fn is_written(&self) -> bool {
        use ImportDecision as D;
        match self.decision {
            D::Create | D::Merge | D::Convert | D::Transfer => true,
            D::InstallmentPurchase | D::InstallmentRest => true,
            D::Pending | D::Skip | D::InstallmentKnown | D::InOpeningBalance => false,
        }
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
        suggested_count += u32::from(row.category_source == Some(CategorySource::Suggested));
        transaction_count += u32::from(row.is_written());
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
        first_due_month: None,
        needs_first_due_month: false,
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
