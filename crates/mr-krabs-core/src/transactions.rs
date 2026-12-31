//! Transactions (REQ-3–REQ-6): two-leg expense, income and transfer entries written through
//! the ledger rules in `mrk-domain` and the store's one entry path (design Q1, Q6, Q8).
//! Opening-balance entries are listed and read here but belong to their account (S4).

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::{
    AccountInfo, DomainError, EntryKind, FxExchange, JournalEntry, LedgerContext, Leg, LegField,
    LegStatus, NewTx, Participant, Posting, StoredLeg, TxType, classify, ensure_unlocked,
    fold_receivable, fx_exchange_legs, plan_update, roles, validate_civil_date,
};
use mrk_money::{Currency, Money};
use mrk_store::{EntryFilter, EntryRow, EntryShareRow, PostingRow, ScopeFilter, Visibility, Write};

mod opened;

use crate::FieldReason;
use crate::accounts::{OPENING_BALANCE, closed_to_me};
use crate::api::{
    self, FxExchangeInput, NewTxInput, Page, TxDetailDto, TxEditDetailsInput, TxKind, TxQuery,
    TxRowDto, View,
};
use crate::cards::{INSTALLMENT_PURCHASE, InstallmentLegs};
use crate::categories::category_tree_of;
use crate::recurring::RuleWrite;
use crate::shares::{
    HouseholdPart, RECEIVABLE, add_up, insert_shares, participant_of, share_money, share_row,
};
use crate::support::{
    Fields, account_hidden, check_id, command, currency_code, domain_error, ensure_no_hidden,
    field_error, is_hidden, new_id, parse_amount, posting_row, stored_leg, wire,
};
use crate::{ApiError, App, ErrorCode, MoneyDto};

pub(crate) const DESCRIPTION_MAX: usize = 500;
pub(crate) const MEMO_MAX: usize = 2_000;
pub(crate) const REGULAR: &str = "regular";
/// `journal_entry.kind` of a settlement between members (DEC-201 Q4): a transfer.
pub(crate) const SETTLEMENT: &str = "settlement";
/// `journal_entry.kind` of an FX exchange (DEC-104 Q10): four legs, read-only once saved.
pub(crate) const FX_EXCHANGE: &str = "fx_exchange";
/// `category.kind` of an expense category.
const EXPENSE: &str = "expense";
const LIMIT_DEFAULT: u32 = 100;
const LIMIT_MAX: u32 = 500;
/// Separates the date and the id in a page cursor.
const CURSOR_SEP: char = '~';
/// MASTER §2: expenses lead with U+2212, never an ASCII hyphen.
const MINUS: char = '\u{2212}';

/// A checked `NewTxInput`: the transaction, its legs and its header.
pub(crate) struct Checked {
    tx: NewTx,
    pub(crate) entry: JournalEntry,
    pub(crate) date: String,
    pub(crate) description: String,
    pub(crate) memo: String,
}

/// A new entry ready to write: only [`App::prepare_entry`] makes one, so it has passed every
/// check.
pub(crate) struct PreparedTx {
    row: EntryRow,
    legs: Vec<PostingRow>,
    vis: Visibility,
    link: Option<RuleWrite>,
    part: HouseholdPart,
}

impl PreparedTx {
    /// As an import brings it: its bank confirms the leg on `account_id`, or not yet.
    pub(crate) fn imported(
        mut self,
        batch_id: &str,
        account_id: &str,
        status: api::LegStatus,
    ) -> Self {
        self.row.import_batch_id = Some(batch_id.to_owned());
        for leg in &mut self.legs {
            if leg.account_id.as_deref() == Some(account_id) {
                leg.status = Some(wire(status));
            }
        }
        self
    }

    pub(crate) fn id(&self) -> &str {
        &self.row.id
    }

    pub(crate) fn visibility(&self) -> Visibility {
        self.vis
    }

    pub(crate) fn accounts(&self) -> Vec<String> {
        let accounts = self.legs.iter().filter_map(|l| l.account_id.clone());
        accounts.collect()
    }
}

impl App {
    pub fn tx_create(&mut self, input: NewTxInput) -> Result<TxDetailDto, ApiError> {
        command("tx_create", || {
            if let NewTxInput::InstallmentPurchase(i) = &input {
                return self.installment_create(i);
            }
            if let NewTxInput::FxExchange(x) = &input {
                return self.create_fx_exchange(x);
            }
            let c = check_input(&input)?;
            // `{ruleId}` pays that rule's next occurrence; `{ruleId: null}` on a new entry
            // links nothing (DEC-103 Q7).
            let link = match recurring_link(&input).and_then(|l| l.rule_id.as_deref()) {
                Some(rule) => Some(self.link_write(rule, &c.entry.postings())?),
                None => None,
            };
            let id = self.create_entry(&input, c, link)?;
            self.detail(&id)
        })
    }

    /// Writes a checked new entry, linked to the rule `link` moves (if any), in one SQL
    /// transaction; answers its id.
    pub(crate) fn create_entry(
        &self,
        input: &NewTxInput,
        c: Checked,
        link: Option<RuleWrite>,
    ) -> Result<String, ApiError> {
        let tx = self.prepare_entry(input, c, link)?;
        self.store.write(|w| {
            self.write_tx(w, &tx)?;
            self.ensure_balances(true)
        })?;
        tracing::debug!(entry = %tx.row.id, "transaction created");
        Ok(tx.row.id)
    }

    /// A checked new entry, resolved against the live accounts and categories: every refusal
    /// but a balance out of range comes from here, before anything is written. It reads the
    /// rule's next date and the owner's "Por cobrar" as they are now, so entries that pay the
    /// same rule or need the same new "Por cobrar" can't be prepared together: each needs the
    /// one before it written.
    pub(crate) fn prepare_entry(
        &self,
        input: &NewTxInput,
        c: Checked,
        link: Option<RuleWrite>,
    ) -> Result<PreparedTx, ApiError> {
        let part = self.checked_part(input, &c.entry)?;
        let row = EntryRow {
            id: new_id(),
            entry_date: c.date,
            kind: REGULAR.into(),
            description: c.description,
            memo: c.memo,
            recurring_rule_id: link.as_ref().map(|l| l.rule.id.clone()),
            recurring_date: link
                .as_ref()
                .and_then(|l| l.pays)
                .map(|date| date.to_string()),
            payer_member_id: part.payer.clone(),
            attributed_member_id: part.attributed.clone(),
            import_batch_id: None,
            deleted: false,
        };
        self.prepare_tx(Some(input), row, &c.entry, link, part)
    }

    pub fn tx_get(&self, id: String) -> Result<TxDetailDto, ApiError> {
        command("tx_get", || self.detail(&id))
    }

    pub fn tx_list(&self, query: TxQuery) -> Result<Page<TxRowDto>, ApiError> {
        command("tx_list", || self.list_page(&query))
    }

    /// One page of `tx_list`, outside its command span: the CSV export (M9 E1) reads every
    /// page through here under its own.
    pub(crate) fn list_page(&self, query: &TxQuery) -> Result<Page<TxRowDto>, ApiError> {
        let limit = query.limit.unwrap_or(LIMIT_DEFAULT);
        let Some(filter) = self.list_filter(query, limit)? else {
            return Ok(Page {
                items: Vec::new(),
                next_cursor: None,
            });
        };
        let mut entries = self.store.entry_page(&filter)?;
        let next_cursor = (entries.len() > limit as usize).then(|| {
            entries.truncate(limit as usize);
            entries
                .last()
                .map(|e| format!("{}{CURSOR_SEP}{}", e.entry_date, e.id))
                .unwrap_or_default()
        });
        let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        let installment: BTreeSet<&str> = entries
            .iter()
            .filter(|e| e.kind == INSTALLMENT_PURCHASE)
            .map(|e| e.id.as_str())
            .collect();
        let mut legs: BTreeMap<String, Vec<StoredLeg>> = BTreeMap::new();
        // An installment purchase's row reads its raw legs (3 of them, ADR-0013).
        let mut rows: BTreeMap<String, Vec<PostingRow>> = BTreeMap::new();
        for p in self
            .store
            .postings_of(&ids)?
            .into_iter()
            .filter(|p| !p.deleted)
        {
            if installment.contains(p.entry_id.as_str()) {
                rows.entry(p.entry_id.clone()).or_default().push(p);
            } else {
                legs.entry(p.entry_id.clone())
                    .or_default()
                    .push(stored_leg(&p)?);
            }
        }
        let names = self.names_for(&ids)?;
        let items = entries
            .iter()
            .map(|e| {
                if e.kind == INSTALLMENT_PURCHASE {
                    let legs = rows.get(&e.id).map(Vec::as_slice).unwrap_or_default();
                    let n = self.installment_count(&e.id)?;
                    return installment_row(e, legs, filter.category_ids.as_deref(), n, &names);
                }
                let legs = legs.get(&e.id).map(Vec::as_slice).unwrap_or_default();
                tx_row(e, legs, query.account_id.as_deref(), &names)
            })
            .collect::<Result<_, _>>()?;
        Ok(Page { items, next_cursor })
    }

    /// An edit form also sends the entry as it was when it opened: only what differs is saved
    /// (REQ-720).
    pub fn tx_update(
        &mut self,
        id: String,
        input: NewTxInput,
        opened: Option<NewTxInput>,
    ) -> Result<TxDetailDto, ApiError> {
        command("tx_update", || {
            let (input, opened) = match opened {
                Some(opened) => (
                    opened::normalized(input),
                    Some(opened::normalized(opened)),
                ),
                None => (input, None),
            };
            if opened.as_ref() == Some(&input) {
                let (entry, _) = self.editable(&id)?;
                if entry.deleted {
                    return Err(not_found(&id));
                }
                return self.detail(&id);
            }
            // DEC-109: an installment purchase is read-only; delete and re-enter it (C0b F1).
            // Any id answers the same, unknown ones too (C0b F11), but an entry with a hidden
            // part, which refuses every input alike (REQ-705).
            if matches!(input, NewTxInput::InstallmentPurchase(_)) {
                let has_hidden_part = self
                    .stored_entry(&id)
                    .is_ok_and(|(e, legs)| !e.deleted && legs.iter().any(is_hidden));
                return Err(match has_hidden_part {
                    true => account_hidden(),
                    false => installment_not_editable(),
                });
            }
            let (entry, stored) = self.editable(&id)?;
            if entry.deleted {
                return Err(not_found(&id));
            }
            ensure_no_hidden(&stored)?;
            let only_words = self.is_only_words_mine(&entry, &stored)?;
            // A shared expense's receivable leg folds back into its category leg: the entry
            // is edited as its two-leg form, then split again (DEC-203 Q11 (2)).
            let (legs, receivable_leg) = self.fold(&stored)?;
            if entry.kind == INSTALLMENT_PURCHASE {
                return Err(installment_not_editable());
            }
            // Locked before anything else: a reconciled entry answers CONFLICT whatever the
            // edit, header-only included (X-6 F1), its receivable leg too (F17).
            ensure_unlocked(&stored).map_err(domain_error)?;
            // DEC-109: an FX exchange is deleted and re-entered, never edited, and no entry
            // becomes one by an edit.
            if entry.kind == FX_EXCHANGE || matches!(input, NewTxInput::FxExchange(_)) {
                return Err(not_editable());
            }
            // A settlement or a reimbursement is deleted and recorded again, never edited
            // (pages/transactions.md, K2).
            if entry.kind == SETTLEMENT || self.is_reimbursement(&entry, &stored)? {
                return Err(recorded_again());
            }
            let input = match opened {
                Some(opened) => opened::with_only_edits(input, opened, self.detail(&id)?),
                None => input,
            };
            // The header is checked even when the legs don't change (X-6 F15).
            let c = check_input(&input)?;
            let ctx = self.ledger_context(&c.entry.postings())?;
            let plan = plan_update(&legs, &c.tx, &ctx).map_err(|e| tx_error(Some(&input), e))?;
            // An income and a refund have the same legs: only the category's kind tells them
            // apart, so it is checked again when the edit turns one into the other.
            let kind = self.kind_of(&entry, &legs)?;
            let to_refund = matches!(input, NewTxInput::Refund(_));
            if !plan.counter_leg.changes.is_empty() || (kind == TxKind::Refund) != to_refund {
                // An entry already in a category archived since keeps it (REQ-18): only a
                // new target must be unarchived.
                let retargeted = plan.counter_leg.changes.contains(&LegField::Target);
                self.check_category(&plan.entry, retargeted)?;
            }
            // Omitted or the same rule: the link stays, and changed legs must stay on its
            // template (ledger F4, F9); `{ruleId: null}` clears it (nothing else moves,
            // DEC-118); another `{ruleId}` pays that rule's next occurrence.
            let current = entry.recurring_rule_id.clone();
            let new_postings = plan.entry.postings();
            let (rule_id, link) = match recurring_link(&input).map(|l| l.rule_id.clone()) {
                // A refund pays nothing; the date an expense paid may come back (DEC-523).
                None if to_refund => (None, self.reopen_write(&entry, kind)?),
                None => (current, None),
                Some(None) => (None, None),
                Some(Some(rule)) if current.as_deref() == Some(&rule) => (current, None),
                Some(Some(rule)) => {
                    let write = self.link_write(&rule, &new_postings)?;
                    (Some(rule), Some(write))
                }
            };
            // The date it paid stays with an unchanged link. A link made here records none
            // (DEC-525).
            let recurring_date = entry
                .recurring_date
                .clone()
                .filter(|_| rule_id == entry.recurring_rule_id);
            if let (Some(rule), None) = (&rule_id, &link) {
                let old: Vec<_> = legs.iter().map(|l| l.posting.clone()).collect();
                self.keep_link(rule, &old, &new_postings)?;
            }
            let old_shares = self.shares_of(&id)?;
            let mut part =
                self.household_part(category_input(&input), &plan.entry, classify(&new_postings))?;
            // The "Por cobrar" the entry already uses stays as it is, archived or not, while
            // each friend owes there what they owed (F14); an edit that changes who owes or how
            // much unarchives it like a new need (F42, F46).
            if let Some(s) = part.split.as_mut()
                && let Some(r) = s.receivable.as_mut()
                && receivable_leg.as_ref().and_then(|l| account_of(&l.posting))
                    == Some(r.account.id.as_str())
                && friend_debts(
                    old_shares
                        .iter()
                        .map(|o| (o.participant_id.as_deref(), o.amount_minor)),
                ) == friend_debts(s.shares.iter().map(|n| match &n.participant {
                    Participant::External(id) => (Some(id.as_str()), n.amount.minor),
                    Participant::Member(_) => (None, n.amount.minor),
                }))
            {
                r.write = false;
            }
            ensure_reimbursed_kept(&old_shares, &part)?;
            let postings = part.postings(&plan.entry)?;
            // A reimbursement was paid into the old "Por cobrar": its friend's share cannot
            // move to another one (DEC-210).
            if old_shares.iter().any(|s| s.settled_entry_id.is_some())
                && receivable_leg.as_ref().and_then(|l| account_of(&l.posting))
                    != postings.get(2).and_then(account_of)
            {
                return Err(reimbursed());
            }
            if only_words {
                let is_same_kind = (kind == TxKind::Refund) == to_refund;
                if !is_same_kind || !has_same_money(&entry, &stored, &old_shares, &postings, &part)?
                {
                    return Err(closed_to_me());
                }
            }
            for (leg, posting) in [&plan.account_leg, &plan.counter_leg]
                .into_iter()
                .zip(&postings)
            {
                let old = legs.iter().find(|l| l.id == leg.id);
                let old = old.and_then(|l| account_of(&l.posting));
                self.ensure_not_taken_out_of_sight(old, account_of(posting))?;
            }
            let vis = self.visibility(&postings)?;
            self.store.write(|w| {
                self.write_part(w, &part)?;
                w.update_entry(
                    &EntryRow {
                        entry_date: c.date,
                        description: c.description,
                        memo: c.memo,
                        recurring_rule_id: rule_id,
                        recurring_date,
                        payer_member_id: part.payer.clone(),
                        attributed_member_id: part.attributed.clone(),
                        ..entry.clone()
                    },
                    vis,
                )?;
                if let Some(l) = &link {
                    w.update_recurring_rule(&l.rule, l.vis)?;
                }
                // In place, ids kept (Q6). A leg that becomes an account leg is cleared; one
                // that stops being one loses its status (X-6 F4, `posting_row`).
                for (leg, posting) in [&plan.account_leg, &plan.counter_leg]
                    .into_iter()
                    .zip(&postings)
                {
                    let status = legs
                        .iter()
                        .find(|l| l.id == leg.id)
                        .and_then(|l| l.status)
                        .unwrap_or(LegStatus::Cleared);
                    w.update_posting(
                        &posting_row(leg.id.clone(), &entry.id, posting, status),
                        vis,
                    )?;
                }
                write_receivable_leg(w, &entry.id, receivable_leg.as_ref(), postings.get(2), vis)?;
                replace_shares(w, &entry.id, &old_shares, &part, vis)?;
                self.ensure_balances(true)
            })?;
            tracing::debug!(entry = %id, "transaction updated");
            self.detail(&id)
        })
    }

    /// Money on the other member's own account doesn't go to one they can't see: their Mac would not
    /// take it off theirs, and the two would differ (DEC-764). Whoever corrects it deletes it there
    /// and records it here.
    fn ensure_not_taken_out_of_sight(
        &self,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<(), ApiError> {
        let (Some(from), Some(to)) = (from, to) else {
            return Ok(());
        };
        let (Some(from), Some(to), Some(me)) = (
            self.store.account(from)?,
            self.store.account(to)?,
            self.store.local_member_id()?,
        ) else {
            return Ok(());
        };
        let owner = from
            .owner_member_id
            .filter(|o| from.scope == "personal" && *o != me);
        let is_seen_there = to.scope == "household"
            || to.visibility == "shared_full"
            || to.owner_member_id == owner;
        match owner {
            Some(owner) if !is_seen_there && self.store.has_joined(&owner)? => Err(ApiError::new(
                ErrorCode::Conflict,
                "the other member could not see where this transaction went",
            )),
            _ => Ok(()),
        }
    }

    /// A transfer between this member's private account and the other one's, which neither sees whole
    /// (DEC-768). On this Mac a friend's reimbursement may look the same, but it closes a share.
    fn is_between_private(&self, entry: &EntryRow, legs: &[StoredLeg]) -> Result<bool, ApiError> {
        let is_category = |l: &StoredLeg| matches!(l.posting.leg, Leg::Category(_));
        if entry.kind != REGULAR || !legs.iter().any(is_hidden) || legs.iter().any(is_category) {
            return Ok(false);
        }
        let me = self.store.local_member_id()?;
        let mut has_mine = false;
        for id in accounts_of(legs) {
            has_mine |= self.store.account(id)?.is_some_and(|a| {
                a.scope == "personal"
                    && a.owner_member_id == me
                    && a.visibility != "shared_full"
                    && a.system_role.is_none()
            });
        }
        let closed = std::slice::from_ref(&entry.id);
        Ok(has_mine && self.store.shares_settled_by(closed)?.is_empty())
    }

    /// Whether this member may change only the words of this entry: part of it is on an account of
    /// the other one's that they don't see whole, and the entry is one they still see (DEC-706).
    /// `CONFLICT` when they no longer see it (DEC-759, N-725).
    fn is_only_words_mine(&self, entry: &EntryRow, legs: &[StoredLeg]) -> Result<bool, ApiError> {
        let (mut has_closed, mut has_open) = (false, false);
        for id in accounts_of(legs) {
            if let Some(account) = self.store.account(id)? {
                let is_closed = self.is_closed_to_me(&account)?;
                has_closed |= is_closed;
                has_open |= !is_closed;
            }
        }
        if !has_closed {
            return Ok(false);
        }
        let is_shared = !self.store.shares_of_entry(&entry.id)?.is_empty();
        if has_open || is_shared || entry.kind == SETTLEMENT {
            Ok(true)
        } else {
            Err(closed_to_me())
        }
    }

    /// Changes what a member may change of an entry whose account is hidden from them: its date,
    /// texts and category (REQ-705). Its amounts, accounts and shares are not in the input.
    /// `opened` as in [`App::tx_update`].
    pub fn tx_edit_details(
        &mut self,
        input: TxEditDetailsInput,
        opened: Option<TxEditDetailsInput>,
    ) -> Result<TxDetailDto, ApiError> {
        command("tx_edit_details", || {
            let (entry, stored) = self.editable(&input.id)?;
            if entry.deleted {
                return Err(not_found(&input.id));
            }
            let input = match opened {
                Some(opened) if input == opened => return self.detail(&input.id),
                Some(opened) => {
                    let now = self.detail(&input.id)?;
                    opened::details_with_only_edits(input, &opened, now)
                }
                None => input,
            };
            if !stored.iter().any(is_hidden) {
                return Err(ApiError::new(
                    ErrorCode::Validation,
                    "tx_update edits a transaction whose accounts are all here",
                ));
            }
            // Settlements, purchases in cuotas and reimbursements are read-only here (DEC-712).
            if entry.kind != REGULAR {
                return Err(account_hidden());
            }
            let legs = self.folded(&stored)?;
            let (account, counter) = roles(&legs).map_err(internal)?;
            let Leg::Category(category) = &counter.posting.leg else {
                return Err(account_hidden());
            };
            let mut f = Fields::default();
            let (description, memo) = check_header(
                &mut f,
                &input.date,
                Some(&input.description),
                Some(&input.memo),
            );
            f.finish()?;
            let edited = JournalEntry {
                tx_type: match self.kind_of(&entry, &legs)? {
                    TxKind::Income => TxType::Income,
                    _ => TxType::Expense,
                },
                account_leg: account.posting.clone(),
                counter_leg: Posting::category(&input.category_id, counter.posting.amount),
            };
            // As in `tx_update`: the category it has may be archived, a new one may not.
            self.check_category(&edited, input.category_id != *category)?;
            if let Some(rule) = self.live_link(&entry)? {
                let old: Vec<Posting> = legs.iter().map(|l| l.posting.clone()).collect();
                self.keep_link(&rule, &old, &edited.postings())?;
            }
            let row = self
                .store
                .entry_postings(&entry.id)?
                .into_iter()
                .find(|p| p.id == counter.id)
                .ok_or_else(|| ApiError::internal("the category leg was read"))?;
            let vis = self.entry_visibility(&entry.id)?;
            self.store.write(|w| {
                w.update_entry(
                    &EntryRow {
                        entry_date: input.date,
                        description,
                        memo,
                        ..entry.clone()
                    },
                    vis,
                )?;
                w.update_posting(
                    &PostingRow {
                        category_id: Some(input.category_id),
                        ..row
                    },
                    vis,
                )?;
                Ok::<_, ApiError>(())
            })?;
            tracing::debug!(entry = %entry.id, "transaction details updated");
            self.detail(&entry.id)
        })
    }

    pub fn tx_delete(&mut self, id: String) -> Result<(), ApiError> {
        command("tx_delete", || {
            let (entry, legs) = self.editable(&id)?;
            if entry.deleted {
                return Ok(());
            }
            // Either member may delete a settlement, or a transfer between their private accounts,
            // from the Mac with their side of it (DEC-712, DEC-768); any other entry, only from the
            // Mac with its account.
            let is_my_settlement =
                entry.kind == SETTLEMENT && legs.iter().any(|l| account_of(&l.posting).is_some());
            if !is_my_settlement && !self.is_between_private(&entry, &legs)? {
                ensure_no_hidden(&legs)?;
                self.ensure_open_to_me(accounts_of(&legs))?;
            }
            ensure_unlocked(&legs).map_err(domain_error)?;
            // A friend's reimbursed share stays on its entry (DEC-203 Q11 (3)).
            if self
                .shares_of(&id)?
                .iter()
                .any(|s| s.settled_entry_id.is_some())
            {
                return Err(reimbursed());
            }
            // Deleting a reimbursement reopens the shares it closed (DEC-203 Q11 (3), DEC-244).
            let reopened = self.store.shares_settled_by(std::slice::from_ref(&id))?;
            self.set_deleted(&entry, &legs, true, &reopened)
        })
    }

    pub fn tx_restore(&mut self, id: String) -> Result<(), ApiError> {
        command("tx_restore", || {
            let (entry, legs) = self.editable(&id)?;
            if !entry.deleted {
                return Ok(());
            }
            ensure_no_hidden(&legs)?;
            self.ensure_open_to_me(accounts_of(&legs))?;
            ensure_unlocked(&legs).map_err(domain_error)?;
            // Its shares were reopened when it was deleted: it is recorded again (DEC-244).
            if self.is_reimbursement(&entry, &legs)? {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "a deleted reimbursement is recorded again, not restored",
                ));
            }
            self.ensure_shares_add_up(&entry, &legs)?;
            if entry.kind == INSTALLMENT_PURCHASE {
                self.check_installment_restorable(&entry.id)?;
                // A shared installment purchase is a shared expense like any other: its card
                // must still be its payer's (F37).
                if let Some(card) = legs
                    .iter()
                    .map(|l| &l.posting.leg)
                    .find(|l| matches!(l, Leg::Account(_)))
                {
                    self.ensure_payer_still_owns(&entry, card)?;
                }
                return self.set_deleted(&entry, &legs, false, &[]);
            }
            if entry.kind == FX_EXCHANGE {
                let x = FxExchange::of_legs(&legs).map_err(internal)?;
                let postings = x.postings().map_err(internal)?;
                x.validate(&self.ledger_context(&postings)?)
                    .map_err(|e| fx_error(None, e))?;
                return self.set_deleted(&entry, &legs, false, &[]);
            }
            // The accounts and category may have changed since: the entry must still be one
            // that could be written today.
            let folded = self.folded(&legs)?;
            let (account, counter) = roles(&folded).map_err(internal)?;
            let journal = JournalEntry {
                tx_type: match self.kind_of(&entry, &legs)? {
                    TxKind::Expense => TxType::Expense,
                    TxKind::Income => TxType::Income,
                    TxKind::Transfer => TxType::Transfer,
                    TxKind::OpeningBalance => TxType::OpeningBalance,
                    TxKind::Refund => TxType::Refund,
                },
                account_leg: account.posting.clone(),
                counter_leg: counter.posting.clone(),
            };
            journal
                .validate(&self.ledger_context(&journal.postings())?)
                .map_err(|e| tx_error(None, e))?;
            self.check_category(&journal, true)?;
            self.ensure_payer_still_owns(&entry, &account.posting.leg)?;
            if entry.kind == SETTLEMENT {
                self.check_settlement_restorable(&entry, &folded)?;
            }
            self.set_deleted(&entry, &legs, false, &[])
        })
    }

    /// One that came deleted from the other Mac was never checked: it had nothing to add up yet.
    fn ensure_shares_add_up(&self, entry: &EntryRow, legs: &[StoredLeg]) -> Result<(), ApiError> {
        let shares = self.store.shares_of_entry(&entry.id)?;
        let is_right = if entry.kind == INSTALLMENT_PURCHASE {
            add_up(&shares, legs)?
        } else {
            add_up(&shares, &self.fold(legs)?.0)?
        };
        if is_right {
            Ok(())
        } else {
            Err(ApiError::new(
                ErrorCode::Conflict,
                "the shares of this expense don't add up to what it spent",
            ))
        }
    }

    /// A shared expense comes back only on a personal account its payer still owns: the AC 17
    /// lock does not see a deleted entry, so its account may have moved meanwhile (F3,
    /// DEC-203 Q11 (4)).
    fn ensure_payer_still_owns(&self, entry: &EntryRow, paid_from: &Leg) -> Result<(), ApiError> {
        if self.store.shares_of_entry(&entry.id)?.is_empty() {
            return Ok(());
        }
        let account = match paid_from {
            Leg::Account(id) => self.store.account(id)?,
            _ => None,
        };
        let owned = account
            .is_some_and(|a| a.scope == "personal" && a.owner_member_id == entry.payer_member_id);
        if owned {
            Ok(())
        } else {
            Err(ApiError::new(
                ErrorCode::Conflict,
                "the shared expense's account changed scope or owner since it was deleted",
            ))
        }
    }

    /// Writes an FX exchange: one `fx_exchange` entry of four legs (DEC-104 Q10).
    fn create_fx_exchange(&self, x: &FxExchangeInput) -> Result<TxDetailDto, ApiError> {
        let mut f = Fields::default();
        let (description, memo) =
            check_header(&mut f, &x.date, x.description.as_deref(), x.memo.as_deref());
        let from_currency = f.currency("fromAmount", &x.from_amount.currency);
        let to_currency = f.currency("toAmount", &x.to_amount.currency);
        f.finish()?;
        let (from_currency, to_currency) = from_currency
            .zip(to_currency)
            .ok_or_else(|| ApiError::internal("currencies checked"))?;
        let from_amount = positive_amount("fromAmount", &x.from_amount.amount, from_currency)?;
        let to_amount = positive_amount("toAmount", &x.to_amount.amount, to_currency)?;
        if from_amount.currency == to_amount.currency {
            return Err(field_error(
                ErrorCode::Validation,
                "toAmount",
                FieldReason::SameCurrency,
                DomainError::SameCurrencyExchange,
            ));
        }
        let exchange = FxExchange {
            from: checked_id(&x.from_account_id)?,
            from_amount,
            to: checked_id(&x.to_account_id)?,
            to_amount,
        };
        let postings = exchange.postings().map_err(|e| fx_error(Some(x), e))?;
        exchange
            .validate(&self.ledger_context(&postings)?)
            .map_err(|e| fx_error(Some(x), e))?;
        let row = EntryRow {
            id: new_id(),
            entry_date: x.date.clone(),
            kind: FX_EXCHANGE.into(),
            description,
            memo,
            payer_member_id: None,
            attributed_member_id: None,
            deleted: false,
            // An FX exchange pays no recurring rule (R1: no link on its input).
            recurring_rule_id: None,
            recurring_date: None,
            import_batch_id: None,
        };
        let rows: Vec<PostingRow> = postings
            .iter()
            .map(|p| posting_row(new_id(), &row.id, p, LegStatus::Cleared))
            .collect();
        let vis = self.visibility(&postings)?;
        self.store.write(|w| {
            w.insert_entry(&row, &rows, vis)?;
            // A balance pushed out of range names the exchange's own amount fields (F28).
            self.ensure_balances(false).map_err(|e| match e.code {
                ErrorCode::Validation => e
                    .with_field("fromAmount", FieldReason::OutOfRange)
                    .with_field("toAmount", FieldReason::OutOfRange),
                _ => e,
            })
        })?;
        tracing::debug!(entry = %row.id, "fx exchange created");
        self.detail(&row.id)
    }

    /// A regular entry the `tx_*` commands may change: opening balances belong to their
    /// account (`account_update`, Q-transactions-2).
    fn editable(&self, id: &str) -> Result<(EntryRow, Vec<StoredLeg>), ApiError> {
        let (entry, legs) = self.stored_entry(id)?;
        if entry.kind == OPENING_BALANCE {
            return Err(ApiError::new(
                ErrorCode::Validation,
                "an opening balance is edited on its account",
            ));
        }
        Ok((entry, legs))
    }

    /// Soft-deletes or restores the entry and its postings in one transaction (FR-TX-08);
    /// `reopened` are the friend shares a deleted reimbursement closed, reopened in the same
    /// write (DEC-244).
    fn set_deleted(
        &self,
        entry: &EntryRow,
        legs: &[StoredLeg],
        deleted: bool,
        reopened: &[EntryShareRow],
    ) -> Result<(), ApiError> {
        let postings: Vec<Posting> = legs.iter().map(|l| l.posting.clone()).collect();
        let vis = self.visibility(&postings)?;
        // Only the legs given: a restore must not bring back a leg an edit removed (F1).
        let rows: Vec<PostingRow> = self
            .store
            .entry_postings(&entry.id)?
            .into_iter()
            .filter(|p| legs.iter().any(|l| l.id == p.id))
            .collect();
        let receivables = self.receivable_ids()?;
        let mut share_vis = Vec::with_capacity(reopened.len());
        for s in reopened {
            share_vis.push((s.id.as_str(), self.entry_visibility(&s.entry_id)?));
        }
        let mut archived_receivables = Vec::new();
        for p in &rows {
            if let Some(a) = p.account_id.as_ref().filter(|a| receivables.contains(a))
                && let Some(row) = self.store.account(a)?.filter(|r| r.is_archived)
            {
                archived_receivables.push(row);
            }
        }
        self.store.write(|w| {
            self.write_deleted(w, entry, &rows, deleted, vis)?;
            for (share, v) in &share_vis {
                w.set_share_settled(share, None, *v)?;
            }
            // The "Por cobrar" comes back whenever a friend owes there again: a restored friend
            // split (F13), or a deleted reimbursement whose shares reopen (X-1005). Deleting
            // a split adds no debt, so its account stays as it is.
            if !deleted || !reopened.is_empty() {
                for mut a in archived_receivables {
                    a.is_archived = false;
                    w.update_account(&a)?;
                }
            }
            self.ensure_balances(false)
        })?;
        tracing::debug!(entry = %entry.id, deleted, "transaction deleted flag set");
        Ok(())
    }

    /// The entry, these postings and its plan, inside a write.
    pub(crate) fn write_deleted(
        &self,
        w: &Write<'_>,
        entry: &EntryRow,
        rows: &[PostingRow],
        deleted: bool,
        vis: Visibility,
    ) -> Result<(), ApiError> {
        let entry = EntryRow {
            deleted,
            ..entry.clone()
        };
        w.update_entry(&entry, vis)?;
        for p in rows {
            let p = PostingRow {
                deleted,
                ..p.clone()
            };
            w.update_posting(&p, vis)?;
        }
        if entry.kind == INSTALLMENT_PURCHASE {
            self.set_plan_deleted(w, &entry.id, deleted, vis)?;
        }
        Ok(())
    }

    /// Checks a `tx_list` query and turns it into the store's page filter; `None` when the
    /// query can match nothing (a personal view before there is a member).
    fn list_filter(&self, query: &TxQuery, limit: u32) -> Result<Option<EntryFilter>, ApiError> {
        let mut f = Fields::default();
        if !(1..=LIMIT_MAX).contains(&limit) {
            f.add("limit", FieldReason::OutOfRange);
        }
        for (field, date) in [("from", &query.from), ("to", &query.to)] {
            if date
                .as_deref()
                .is_some_and(|d| validate_civil_date(d).is_err())
            {
                f.add(field, FieldReason::InvalidDate);
            }
        }
        let after = query.cursor.as_deref().map(decode_cursor);
        if after.as_ref().is_some_and(Option::is_none) {
            f.add("cursor", FieldReason::Invalid);
        }
        f.finish()?;
        if let Some(a) = &query.account_id {
            check_id(a)?;
            if self.store.account(a)?.is_none() {
                return Err(ApiError::new(
                    ErrorCode::NotFound,
                    format!("no account {a}"),
                ));
            }
        }
        let category_ids = match &query.category_id {
            Some(id) => Some(self.category_subtree(id)?),
            None => None,
        };
        if let Some(m) = &query.member_id {
            self.check_member_filter(m)?;
        }
        // Each view lists its own accounts' entries plus the shared entries it counts: all of
        // them in Household (DEC-207, F7), the ones I hold a share of in Mío (DEC-233, F6).
        let (mut share_member_id, mut shared_any) = (None, false);
        let scope = match query.view {
            View::Combined => None,
            View::Household => {
                shared_any = true;
                Some(ScopeFilter {
                    scope: "household".into(),
                    owner_member_id: None,
                })
            }
            View::Personal => match self.store.local_member_id()? {
                Some(me) => {
                    share_member_id = Some(me.clone());
                    Some(ScopeFilter {
                        scope: "personal".into(),
                        owner_member_id: Some(me),
                    })
                }
                None => return Ok(None),
            },
        };
        Ok(Some(EntryFilter {
            account_id: query.account_id.clone(),
            from: query.from.clone(),
            to: query.to.clone(),
            scope,
            category_ids,
            attributed_member_id: query.member_id.clone(),
            share_member_id,
            shared_any,
            after: after.flatten(),
            // One more than the page: its presence says there is a next page.
            limit: limit + 1,
        }))
    }

    /// A category and every live category placed under it in the report tree (X-16): the
    /// drill-down set of a report cell (REQ-26). `VALIDATION` on a malformed id, `NOT_FOUND`
    /// when no live category has it.
    fn category_subtree(&self, id: &str) -> Result<Vec<String>, ApiError> {
        if check_id(id).is_err() {
            return Err(field_error(
                ErrorCode::Validation,
                "categoryId",
                FieldReason::Invalid,
                "categoryId is not a UUID",
            ));
        }
        category_tree_of(&self.store.category_rows()?)?
            .subtree(id)
            .map(|ids| ids.into_iter().map(str::to_owned).collect())
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no category {id}")))
    }

    /// Display names of every account and category, for rows.
    /// Display names and the receivable accounts, without shares: for what shows no entry row.
    pub(crate) fn names(&self) -> Result<Names, ApiError> {
        self.names_for(&[])
    }

    /// [`App::names`] with the live shares of the entries about to be shown, read by entry id
    /// rather than every share (F25, DEC-236).
    pub(crate) fn names_for(&self, entry_ids: &[String]) -> Result<Names, ApiError> {
        let mut shares: BTreeMap<String, Vec<EntryShareRow>> = BTreeMap::new();
        for s in self.store.entry_shares_of(entry_ids)? {
            shares.entry(s.entry_id.clone()).or_default().push(s);
        }
        let categories = self.store.category_rows()?;
        let mut reimbursed = BTreeMap::new();
        for s in self.store.shares_settled_by(entry_ids)? {
            if let (Some(by), Some(friend)) = (s.settled_entry_id, s.participant_id) {
                reimbursed.entry(by).or_insert(friend);
            }
        }
        Ok(Names {
            accounts: self
                .store
                .accounts()?
                .into_iter()
                .map(|a| (a.id, a.name))
                .collect(),
            expense_categories: categories
                .iter()
                .filter(|c| c.kind == EXPENSE)
                .map(|c| c.id.clone())
                .collect(),
            categories: categories.into_iter().map(|c| (c.id, c.name)).collect(),
            receivables: self.receivable_ids()?.into_iter().collect(),
            shares,
            me: self.store.local_member_id()?,
            reimbursed,
            hidden_owner: self.hidden_owner()?,
        })
    }

    /// Whose accounts the hidden ones are. A Mac has every account of its own member and a
    /// household has two members, so they are the other one's; `None` with no other member.
    pub(crate) fn hidden_owner(&self) -> Result<Option<String>, ApiError> {
        let me = self.store.local_member_id()?;
        let members = self.store.members()?.into_iter().map(|m| m.id);
        Ok(members.into_iter().find(|id| Some(id) != me.as_ref()))
    }

    /// Validates `entry` against the live accounts and categories it posts to.
    fn prepare_tx(
        &self,
        input: Option<&NewTxInput>,
        row: EntryRow,
        entry: &JournalEntry,
        link: Option<RuleWrite>,
        part: HouseholdPart,
    ) -> Result<PreparedTx, ApiError> {
        entry
            .validate(&self.ledger_context(&entry.postings())?)
            .map_err(|e| tx_error(input, e))?;
        self.check_category(entry, true)?;
        let postings = part.postings(entry)?;
        Ok(PreparedTx {
            legs: postings
                .iter()
                .map(|p| posting_row(new_id(), &row.id, p, LegStatus::Cleared))
                .collect(),
            vis: self.visibility(&postings)?,
            row,
            link,
            part,
        })
    }

    /// Writes a prepared entry inside a write already open, so several commit or roll back
    /// together. The caller ends its write with [`App::ensure_balances`], once for all of them.
    pub(crate) fn write_tx(
        &self,
        w: &mrk_store::Write<'_>,
        tx: &PreparedTx,
    ) -> Result<(), ApiError> {
        self.write_part(w, &tx.part)?;
        w.insert_entry(&tx.row, &tx.legs, tx.vis)?;
        if let Some(s) = &tx.part.split {
            insert_shares(w, &tx.row.id, &s.shares, tx.vis)?;
        }
        if let Some(l) = &tx.link {
            w.update_recurring_rule(&l.rule, l.vis)?;
        }
        Ok(())
    }

    /// Validates a new entry and resolves its household part (split, attribution).
    fn checked_part(
        &self,
        input: &NewTxInput,
        entry: &JournalEntry,
    ) -> Result<HouseholdPart, ApiError> {
        let Some(c) = category_input(input) else {
            return Ok(HouseholdPart::default());
        };
        if c.split.is_none() && c.attributed_member_id.is_none() {
            return Ok(HouseholdPart::default());
        }
        entry
            .validate(&self.ledger_context(&entry.postings())?)
            .map_err(|e| tx_error(Some(input), e))?;
        self.check_category(entry, true)?;
        self.household_part(Some(c), entry, classify(&entry.postings()))
    }

    /// Stores what a split creates before its entry: new friends and the receivable.
    fn write_part(&self, w: &mrk_store::Write<'_>, part: &HouseholdPart) -> Result<(), ApiError> {
        let Some(s) = &part.split else {
            return Ok(());
        };
        for p in &s.new_participants {
            w.insert_participant(p)?;
        }
        if let Some(r) = s.receivable.as_ref().filter(|r| r.write) {
            if self.store.account(&r.account.id)?.is_some() {
                w.update_account(&r.account)?;
            } else {
                w.insert_account(&r.account)?;
            }
        }
        Ok(())
    }

    /// The legs as edited and read: a shared expense's receivable leg folded back into its
    /// category leg (`fold_receivable`), and that receivable leg.
    pub(crate) fn fold(
        &self,
        legs: &[StoredLeg],
    ) -> Result<(Vec<StoredLeg>, Option<StoredLeg>), ApiError> {
        let receivables = self.receivable_ids()?;
        fold_receivable(legs, |a| receivables.iter().any(|r| r == a)).map_err(internal)
    }

    /// The legs as edited and read, without the receivable leg (see [`App::fold`]).
    pub(crate) fn folded(&self, legs: &[StoredLeg]) -> Result<Vec<StoredLeg>, ApiError> {
        Ok(self.fold(legs)?.0)
    }

    /// Run inside a write, after it: every balance must still be representable, or the write
    /// rolls back (F1). The reads see the transaction's own rows (one connection).
    pub(crate) fn ensure_balances(&self, has_input: bool) -> Result<(), ApiError> {
        match self.balances() {
            Ok(_) => Ok(()),
            Err(e) if has_input && e.code == ErrorCode::Validation => {
                Err(e.with_field("amount", FieldReason::OutOfRange))
            }
            Err(e) => Err(e),
        }
    }

    /// The accounts the postings touch, live ones only (X-6): an unknown id stays out, so
    /// validation answers `UnknownAccount`. A "Por cobrar" is app-owned, so validation refuses
    /// it (F2): only a split's receivable leg posts to it, written after this check.
    pub(crate) fn ledger_context(&self, postings: &[Posting]) -> Result<LedgerContext, ApiError> {
        let mut ctx = LedgerContext::default();
        for p in postings {
            if let Leg::Account(id) = &p.leg {
                check_id(id)?;
                if let Some(a) = self.store.account(id)? {
                    ctx.accounts.insert(
                        a.id.clone(),
                        AccountInfo {
                            currency: currency_code(&a.currency_code)?,
                            archived: a.is_archived,
                            app_owned: a.system_role.as_deref() == Some(RECEIVABLE),
                        },
                    );
                }
            }
        }
        Ok(ctx)
    }

    /// An expense or income posts to a live category of its own kind; with `refuse_archived`,
    /// one not archived itself or through an ancestor (REQ-18).
    pub(crate) fn check_category(
        &self,
        entry: &JournalEntry,
        refuse_archived: bool,
    ) -> Result<(), ApiError> {
        let Leg::Category(id) = &entry.counter_leg.leg else {
            return Ok(());
        };
        check_id(id)?;
        let expected = match entry.tx_type {
            TxType::Income => "income",
            _ => EXPENSE,
        };
        match self.store.category(id)? {
            Some(c) if !c.deleted => {
                if c.kind != expected {
                    Err(field_error(
                        ErrorCode::Validation,
                        "categoryId",
                        FieldReason::WrongKind,
                        format!("the category is not an {expected} category"),
                    ))
                } else if refuse_archived && self.category_archived_in_effect(id)? {
                    Err(field_error(
                        ErrorCode::Validation,
                        "categoryId",
                        FieldReason::Archived,
                        "the category is archived",
                    ))
                } else {
                    Ok(())
                }
            }
            _ => Err(field_error(
                ErrorCode::NotFound,
                "categoryId",
                FieldReason::NotFound,
                "no such category",
            )),
        }
    }

    /// Change-log visibility of an entry's rows (DEC-9): private when it touches a private
    /// account, otherwise household. An entry with a hidden account came from the other Mac,
    /// which must get back what changes here.
    pub(crate) fn visibility(&self, postings: &[Posting]) -> Result<Visibility, ApiError> {
        if postings.iter().any(|p| p.leg == Leg::Hidden) {
            return Ok(Visibility::Household);
        }
        for p in postings {
            if let Leg::Account(id) = &p.leg
                && let Some(a) = self.store.account(id)?
                && a.log_visibility() == Visibility::Private
            {
                return Ok(Visibility::Private);
            }
        }
        Ok(Visibility::Household)
    }

    /// An entry by id with the postings that share its liveness.
    pub(crate) fn stored_entry(&self, id: &str) -> Result<(EntryRow, Vec<StoredLeg>), ApiError> {
        check_id(id)?;
        let entry = self.store.entry(id)?.ok_or_else(|| not_found(id))?;
        let rows = self.store.entry_postings(id)?;
        let mut rows: Vec<&PostingRow> =
            rows.iter().filter(|p| p.deleted == entry.deleted).collect();
        if entry.deleted {
            rows = self.legs_when_deleted(id, rows)?;
        }
        let legs = rows
            .into_iter()
            .map(stored_leg)
            .collect::<Result<Vec<_>, _>>()?;
        Ok((entry, legs))
    }

    /// A deleted entry's legs as they stood when it was deleted. Its deleted postings also hold
    /// receivable legs an earlier edit removed (an unshare), while an edit keeps every other
    /// leg's id; its shares are untouched by the delete. So the newest receivable leg belongs
    /// to it while a friend still holds a share, and none does otherwise (F1).
    fn legs_when_deleted<'a>(
        &self,
        id: &str,
        rows: Vec<&'a PostingRow>,
    ) -> Result<Vec<&'a PostingRow>, ApiError> {
        let receivables = self.receivable_ids()?;
        // Beside a category, the hidden leg money goes into is the friends' part.
        let has_category = rows.iter().any(|p| p.leg == "category");
        let is_receivable = |p: &PostingRow| {
            (has_category && p.leg == "hidden" && p.amount_minor > 0)
                || p.account_id
                    .as_ref()
                    .is_some_and(|a| receivables.contains(a))
        };
        // A reimbursement (X-210, K1 F43): one receivable leg and one other account leg, no
        // category leg. It is never edited, so its deleted legs are exactly its legs.
        if !has_category
            && rows.iter().filter(|p| is_receivable(p)).count() == 1
            && rows.iter().filter(|p| !is_receivable(p)).count() == 1
        {
            return Ok(rows);
        }
        let (receivable, mut legs): (Vec<&PostingRow>, Vec<&PostingRow>) =
            rows.into_iter().partition(|p| is_receivable(p));
        let shares = self.store.shares_of_entry(id)?;
        if shares.iter().any(|s| s.participant_id.is_some()) {
            // Ids are UUIDv7, so the greatest is the newest.
            legs.extend(receivable.into_iter().max_by(|a, b| a.id.cmp(&b.id)));
        }
        Ok(legs)
    }

    /// [`tx_kind`] of one entry, reading its category.
    pub(crate) fn kind_of(&self, entry: &EntryRow, legs: &[StoredLeg]) -> Result<TxKind, ApiError> {
        let mut expense_categories = BTreeSet::new();
        for l in legs {
            if let Leg::Category(id) = &l.posting.leg
                && self.store.category(id)?.is_some_and(|c| c.kind == EXPENSE)
            {
                expense_categories.insert(id.as_str());
            }
        }
        tx_kind(entry, legs, |c| expense_categories.contains(c))
    }

    pub(crate) fn detail(&self, id: &str) -> Result<TxDetailDto, ApiError> {
        let (entry, legs) = self.stored_entry(id)?;
        if entry.kind == INSTALLMENT_PURCHASE {
            return self.installment_detail(id);
        }
        if entry.kind == FX_EXCHANGE {
            let x = FxExchange::of_legs(&legs).map_err(internal)?;
            let (from, to) = fx_exchange_legs(&legs).map_err(internal)?;
            let owner = self.hidden_owner()?;
            return Ok(TxDetailDto {
                id: entry.id,
                kind: TxKind::Transfer,
                date: entry.entry_date,
                description: entry.description,
                memo: entry.memo,
                account_id: x.from,
                category_id: None,
                to_account_id: target(&to.posting.leg),
                amount: MoneyDto::from_money(x.from_amount),
                status: entry_status(&legs),
                recurring_rule_id: None,
                installment: None,
                to_amount: Some(MoneyDto::from_money(x.to_amount)),
                deleted: entry.deleted,
                payer_member_id: None,
                attributed_member_id: None,
                split: None,
                is_settlement: false,
                reimbursed_participant_id: None,
                refund_reopens_date: false,
                is_account_hidden: is_hidden(from),
                hidden_account_member_id: hidden_member(from, owner.as_deref()),
                is_counter_account_hidden: is_hidden(to),
                hidden_counter_account_member_id: hidden_member(to, owner.as_deref()),
                is_receivable_hidden: false,
            });
        }
        let (legs, receivable) = self.fold(&legs)?;
        let (account, counter) = roles(&legs).map_err(internal)?;
        let kind = self.kind_of(&entry, &legs)?;
        let recurring_rule_id = self.live_link(&entry)?;
        let split = self.split_dto(
            &self.shares_of(&entry.id)?,
            abs(account.posting.amount)?,
            entry.payer_member_id.as_deref(),
        )?;
        let amount = if kind == TxKind::OpeningBalance {
            account.posting.amount
        } else {
            abs(account.posting.amount)?
        };
        let reimbursed_participant_id = self.reimbursed_participant(&entry.id)?;
        let refund_reopens_date = self.reopen_write(&entry, kind)?.is_some();
        let owner = self.hidden_owner()?;
        Ok(TxDetailDto {
            id: entry.id,
            kind,
            date: entry.entry_date,
            description: entry.description,
            memo: entry.memo,
            account_id: target(&account.posting.leg).unwrap_or_default(),
            category_id: match &counter.posting.leg {
                Leg::Category(c) => Some(c.clone()),
                _ => None,
            },
            to_account_id: match &counter.posting.leg {
                Leg::Account(a) => Some(a.clone()),
                _ => None,
            },
            amount: MoneyDto::from_money(amount),
            status: entry_status(&legs),
            recurring_rule_id,
            installment: None,
            to_amount: None,
            deleted: entry.deleted,
            payer_member_id: entry.payer_member_id.clone(),
            attributed_member_id: entry.attributed_member_id.clone(),
            split,
            is_settlement: entry.kind == SETTLEMENT,
            reimbursed_participant_id,
            refund_reopens_date,
            is_account_hidden: is_hidden(account),
            hidden_account_member_id: hidden_member(account, owner.as_deref()),
            is_counter_account_hidden: is_hidden(counter),
            hidden_counter_account_member_id: hidden_member(counter, owner.as_deref()),
            is_receivable_hidden: receivable.as_ref().is_some_and(is_hidden),
        })
    }

    /// The friend whose shares the entry closed, when it is a live reimbursement (DEC-242).
    fn reimbursed_participant(&self, entry_id: &str) -> Result<Option<String>, ApiError> {
        Ok(self
            .store
            .shares_settled_by(&[entry_id.to_owned()])?
            .into_iter()
            .find_map(|s| s.participant_id))
    }

    /// A friend's reimbursement (DEC-201 Q5): a regular entry of two account legs, one of them
    /// on a "Por cobrar" account, and no category leg. Users cannot post to a "Por cobrar"
    /// (F2), so nothing else has that shape.
    pub(crate) fn is_reimbursement(
        &self,
        entry: &EntryRow,
        legs: &[StoredLeg],
    ) -> Result<bool, ApiError> {
        if entry.kind != REGULAR || legs.len() != 2 {
            return Ok(false);
        }
        let receivables = self.receivable_ids()?;
        let accounts: Vec<&str> = legs.iter().filter_map(|l| account_of(&l.posting)).collect();
        Ok(accounts.len() == 2
            && accounts
                .iter()
                .filter(|a| receivables.iter().any(|r| r == *a))
                .count()
                == 1)
    }

    /// The change-log visibility of an entry's live rows (its shares follow it, K1).
    pub(crate) fn entry_visibility(&self, entry_id: &str) -> Result<Visibility, ApiError> {
        let postings = self
            .store
            .entry_postings(entry_id)?
            .iter()
            .filter(|p| !p.deleted)
            .map(|p| Ok(stored_leg(p)?.posting))
            .collect::<Result<Vec<Posting>, ApiError>>()?;
        self.visibility(&postings)
    }
}

/// What rows need beside their entries: display names, the receivable accounts (to fold a
/// shared expense's third leg) and the live shares.
pub(crate) struct Names {
    pub(crate) accounts: BTreeMap<String, String>,
    pub(crate) categories: BTreeMap<String, String>,
    /// The expense categories, which tell a refund from an income.
    expense_categories: BTreeSet<String>,
    pub(crate) receivables: BTreeSet<String>,
    /// The live shares of the entries being shown, by entry id.
    pub(crate) shares: BTreeMap<String, Vec<EntryShareRow>>,
    /// This device's member, whose share a row shows (DEC-207).
    pub(crate) me: Option<String>,
    /// The friend each shown reimbursement paid back, by its entry id (DEC-242).
    pub(crate) reimbursed: BTreeMap<String, String>,
    /// Whose accounts the hidden ones are ([`App::hidden_owner`]).
    hidden_owner: Option<String>,
}

impl Names {
    fn of(map: &BTreeMap<String, String>, id: &str) -> String {
        map.get(id).cloned().unwrap_or_default()
    }

    fn is_shared(&self, entry_id: &str) -> bool {
        self.shares.contains_key(entry_id)
    }

    /// My share of a shared entry, the sum of my member shares (DEC-207: the row keeps the
    /// full amount); `None` when the entry is not shared.
    fn my_share(&self, entry_id: &str) -> Result<Option<MoneyDto>, ApiError> {
        let shares = self
            .shares
            .get(entry_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let Some(first) = shares.first() else {
            return Ok(None);
        };
        let mut mine = Money::zero(share_money(first)?.currency);
        for s in shares
            .iter()
            .filter(|s| s.member_id.is_some() && s.member_id == self.me)
        {
            mine = mine
                .checked_add(share_money(s)?)
                .map_err(ApiError::internal)?;
        }
        Ok(Some(MoneyDto::from_money(mine)))
    }
}

/// A cursor the server issued: `<entry_date>~<id>`. Anything else is `None`.
fn decode_cursor(cursor: &str) -> Option<(String, String)> {
    let (date, id) = cursor.split_once(CURSOR_SEP)?;
    validate_civil_date(date).ok()?;
    check_id(id).ok()?;
    Some((date.to_owned(), id.to_owned()))
}

/// One row, seen from `account` when the entry has a leg on it, else from its account leg.
pub(crate) fn tx_row(
    entry: &EntryRow,
    legs: &[StoredLeg],
    account: Option<&str>,
    names: &Names,
) -> Result<TxRowDto, ApiError> {
    let (legs, _) = fold_receivable(legs, |a| names.receivables.contains(a)).map_err(internal)?;
    let legs = legs.as_slice();
    // An FX exchange's account legs play the roles of a transfer's (from, to).
    let (account_leg, counter) = if entry.kind == FX_EXCHANGE {
        fx_exchange_legs(legs)
    } else {
        roles(legs)
    }
    .map_err(internal)?;
    let seen_from_counter = account.is_some()
        && matches!(&counter.posting.leg, Leg::Account(a) if Some(a.as_str()) == account);
    let (seen, other) = if seen_from_counter {
        (counter, account_leg)
    } else {
        (account_leg, counter)
    };
    let kind = tx_kind(entry, legs, |c| names.expense_categories.contains(c))?;
    let account_id = target(&seen.posting.leg).unwrap_or_default();
    let (category_id, counter_account_id) = match &other.posting.leg {
        Leg::Category(c) => (Some(c.clone()), None),
        Leg::Account(a) => (None, Some(a.clone())),
        Leg::FxTrading | Leg::Hidden => (None, None),
    };
    // A hidden account has no status here: the entry shows its visible account's.
    let status = seen.status.or(other.status).unwrap_or(LegStatus::Cleared);
    let owner = names.hidden_owner.as_deref();
    Ok(TxRowDto {
        id: entry.id.clone(),
        date: entry.entry_date.clone(),
        kind,
        description: entry.description.clone(),
        account_name: Names::of(&names.accounts, &account_id),
        account_id,
        category_name: category_id
            .as_deref()
            .map(|c| Names::of(&names.categories, c)),
        category_id,
        counter_account_name: counter_account_id
            .as_deref()
            .map(|a| Names::of(&names.accounts, a)),
        counter_account_id,
        amount: row_amount(kind, seen.posting.amount)?,
        status: api_status(status),
        installments: None,
        fx_amounts: if entry.kind == FX_EXCHANGE {
            Some(api::FxAmountsDto {
                out: MoneyDto::from_money(abs(account_leg.posting.amount)?),
                in_: MoneyDto::from_money(abs(counter.posting.amount)?),
            })
        } else {
            None
        },
        payer_member_id: entry.payer_member_id.clone(),
        attributed_member_id: entry.attributed_member_id.clone(),
        is_shared: names.is_shared(&entry.id),
        is_settlement: entry.kind == SETTLEMENT,
        my_share: names.my_share(&entry.id)?,
        reimbursed_participant_id: names.reimbursed.get(&entry.id).cloned(),
        is_account_hidden: is_hidden(seen),
        hidden_account_member_id: hidden_member(seen, owner),
        is_counter_account_hidden: is_hidden(other),
        hidden_counter_account_member_id: hidden_member(other, owner),
    })
}

/// An installment purchase's row (pages/transactions.md): on its card, with the card leg
/// (what the card owes for it, price + interest) and the purchase category; filtered by
/// categories, the legs that matched, signed as an expense, under the first one's category
/// (F1, F10).
fn installment_row(
    entry: &EntryRow,
    legs: &[PostingRow],
    categories: Option<&[String]>,
    installments: u8,
    names: &Names,
) -> Result<TxRowDto, ApiError> {
    let parts = InstallmentLegs::of(legs)?;
    let card = stored_leg(parts.account)?;
    let account_id = parts.account.account_id.clone().unwrap_or_default();
    // The legs the filter matched; when it matches both (a group holding both categories)
    // the row is their sum, so drill-down rows add up to the report (F10).
    let matched: Vec<&PostingRow> = match categories {
        Some(ids) => std::iter::once(parts.price)
            .chain(parts.interest)
            .filter(|l| l.category_id.as_ref().is_some_and(|c| ids.contains(c)))
            .collect(),
        None => Vec::new(),
    };
    let (category_id, minor) = match matched.first() {
        Some(first) => (
            first.category_id.clone(),
            matched
                .iter()
                .try_fold(0i64, |sum, l| sum.checked_sub(l.amount_minor))
                .ok_or_else(|| ApiError::internal("amount out of range"))?,
        ),
        None => (parts.price.category_id.clone(), parts.account.amount_minor),
    };
    let amount = Money::new(minor, currency_code(&parts.account.currency_code)?);
    Ok(TxRowDto {
        id: entry.id.clone(),
        date: entry.entry_date.clone(),
        kind: TxKind::Expense,
        description: entry.description.clone(),
        account_name: Names::of(&names.accounts, &account_id),
        account_id,
        category_name: category_id
            .as_deref()
            .map(|c| Names::of(&names.categories, c)),
        category_id,
        counter_account_id: None,
        counter_account_name: None,
        amount: row_amount(TxKind::Expense, amount)?,
        status: status_of(parts.account)?,
        installments: Some(installments),
        fx_amounts: None,
        payer_member_id: entry.payer_member_id.clone(),
        attributed_member_id: None,
        is_shared: names.is_shared(&entry.id),
        is_settlement: false,
        my_share: names.my_share(&entry.id)?,
        reimbursed_participant_id: None,
        is_account_hidden: is_hidden(&card),
        hidden_account_member_id: hidden_member(&card, names.hidden_owner.as_deref()),
        is_counter_account_hidden: false,
        hidden_counter_account_member_id: None,
    })
}

/// The status of a stored account leg; a hidden one has none and reads as cleared.
pub(crate) fn status_of(p: &PostingRow) -> Result<api::LegStatus, ApiError> {
    let status = stored_leg(p)?.status.unwrap_or(LegStatus::Cleared);
    Ok(api_status(status))
}

/// Whose account a hidden leg is on: `owner` is [`App::hidden_owner`].
pub(crate) fn hidden_member(leg: &StoredLeg, owner: Option<&str>) -> Option<String> {
    owner.filter(|_| is_hidden(leg)).map(str::to_owned)
}

/// The row's money: `minor` signed as seen from its account; `display` per MASTER §2 (X-7):
/// expense `−$45.990`, income `+$1.000`, transfer unsigned, opening balance by its sign.
pub(crate) fn row_amount(kind: TxKind, amount: Money) -> Result<MoneyDto, ApiError> {
    let unsigned = abs(amount)?.display_es_cl();
    let sign = match kind {
        TxKind::Expense => Some(MINUS),
        TxKind::Income | TxKind::Refund => Some('+'),
        TxKind::Transfer => None,
        TxKind::OpeningBalance if amount.minor < 0 => Some(MINUS),
        TxKind::OpeningBalance => Some('+'),
    };
    Ok(MoneyDto {
        display: sign.map_or_else(|| unsigned.clone(), |s| format!("{s}{unsigned}")),
        ..MoneyDto::from_money(amount)
    })
}

/// An imported line's money, before its kind is known: "+" in, "−" out, and no sign on $0.
pub(crate) fn signed(amount: Money) -> Result<MoneyDto, ApiError> {
    match amount.minor {
        0 => Ok(MoneyDto::from_money(amount)),
        1.. => row_amount(TxKind::Income, amount),
        _ => row_amount(TxKind::Expense, amount),
    }
}

fn api_status(s: LegStatus) -> api::LegStatus {
    match s {
        LegStatus::Pending => api::LegStatus::Pending,
        LegStatus::Cleared => api::LegStatus::Cleared,
        LegStatus::Reconciled => api::LegStatus::Reconciled,
    }
}

/// DEC-109: an installment purchase is never edited, as an entry or as an edit's input.
fn installment_not_editable() -> ApiError {
    field_error(
        ErrorCode::Validation,
        "type",
        FieldReason::NotEditable,
        "an installment purchase cannot be edited",
    )
}

/// The M4 parts of a transaction input whose slices have not landed (installment purchase:
/// K1, FX exchange: F1, recurring link: R1) answer `NOT_IMPLEMENTED` before anything is read
/// or written, rather than being ignored.
/// The recurring link a new or edited entry carries, if any (`recurringLink`).
fn recurring_link(input: &NewTxInput) -> Option<&api::RecurringLinkPatch> {
    match input {
        NewTxInput::Expense(c) | NewTxInput::Income(c) => c.recurring_link.as_ref(),
        NewTxInput::Transfer(t) => t.recurring_link.as_ref(),
        NewTxInput::InstallmentPurchase(_) | NewTxInput::FxExchange(_) | NewTxInput::Refund(_) => {
            None
        }
    }
}

/// The input of an expense or income, the only types that carry a split or attribution.
fn category_input(input: &NewTxInput) -> Option<&api::CategoryTxInput> {
    match input {
        NewTxInput::Expense(c) | NewTxInput::Income(c) => Some(c),
        _ => None,
    }
}

/// The account an account leg posts to.
fn account_of(p: &Posting) -> Option<&str> {
    match &p.leg {
        Leg::Account(a) => Some(a.as_str()),
        _ => None,
    }
}

/// A settlement or reimbursement is changed by deleting and recording it again (K2).
fn recorded_again() -> ApiError {
    ApiError::new(
        ErrorCode::Validation,
        "a settlement or reimbursement cannot be edited: delete it and record it again",
    )
}

fn reimbursed() -> ApiError {
    ApiError::new(
        ErrorCode::Conflict,
        "a friend's share of this entry has been reimbursed",
    )
}

/// What each friend owes on an entry, by friend: the member shares left out.
fn friend_debts<'a>(shares: impl Iterator<Item = (Option<&'a str>, i64)>) -> Vec<(&'a str, i64)> {
    let mut debts: Vec<(&str, i64)> = shares
        .filter_map(|(who, minor)| Some((who?, minor)))
        .collect();
    debts.sort_unstable();
    debts
}

/// An edit keeps every reimbursed friend's share as it is: same friend, same amount
/// (DEC-203 Q11 (3), X-200 g).
fn ensure_reimbursed_kept(old: &[EntryShareRow], part: &HouseholdPart) -> Result<(), ApiError> {
    let new = part
        .split
        .as_ref()
        .map(|s| s.shares.as_slice())
        .unwrap_or_default();
    for o in old.iter().filter(|o| o.settled_entry_id.is_some()) {
        let (who, amount) = (participant_of(o)?, share_money(o)?);
        if !new
            .iter()
            .any(|n| n.participant == who && n.amount == amount)
        {
            return Err(reimbursed());
        }
    }
    Ok(())
}

/// Replaces an entry's shares with the new split's: a share whose person and amount are
/// unchanged keeps its row (and a friend's reimbursement link); the others are deleted or
/// added (DEC-203 Q11 (2)).
/// A shared expense's receivable leg after an edit: rewritten in place, added, or removed
/// with the friends.
fn write_receivable_leg(
    w: &mrk_store::Write<'_>,
    entry_id: &str,
    old: Option<&StoredLeg>,
    new: Option<&Posting>,
    vis: Visibility,
) -> Result<(), ApiError> {
    match (old, new) {
        (Some(old), Some(new)) => w.update_posting(
            &posting_row(old.id.clone(), entry_id, new, LegStatus::Cleared),
            vis,
        )?,
        (None, Some(new)) => w.insert_posting(
            &posting_row(new_id(), entry_id, new, LegStatus::Cleared),
            vis,
        )?,
        (Some(old), None) => w.update_posting(
            &PostingRow {
                deleted: true,
                ..posting_row(old.id.clone(), entry_id, &old.posting, LegStatus::Cleared)
            },
            vis,
        )?,
        (None, None) => {}
    }
    Ok(())
}

fn replace_shares(
    w: &mrk_store::Write<'_>,
    entry_id: &str,
    old: &[EntryShareRow],
    part: &HouseholdPart,
    vis: Visibility,
) -> Result<(), ApiError> {
    let new = part
        .split
        .as_ref()
        .map(|s| s.shares.as_slice())
        .unwrap_or_default();
    let mut kept = vec![false; new.len()];
    for o in old {
        let (who, amount) = (participant_of(o)?, share_money(o)?);
        match new
            .iter()
            .enumerate()
            .find(|(i, n)| !kept[*i] && n.participant == who && n.amount == amount)
        {
            Some((i, _)) => kept[i] = true,
            None => w.delete_share(&o.id, vis)?,
        }
    }
    for (share, _) in new.iter().zip(&kept).filter(|(_, k)| !**k) {
        w.insert_share(&share_row(entry_id, share), vis)?;
    }
    Ok(())
}

/// `tx_create` and `tx_update` route these types to their own paths before checking.
const OWN_PATH: &str = "a transaction type with its own path reached check_input";

/// Checks the header and amount, then expands the input into its legs.
pub(crate) fn check_input(input: &NewTxInput) -> Result<Checked, ApiError> {
    let (amount, date, description, memo) = match input {
        NewTxInput::Expense(c) | NewTxInput::Income(c) => {
            (&c.amount, &c.date, &c.description, &c.memo)
        }
        NewTxInput::Transfer(t) => (&t.amount, &t.date, &t.description, &t.memo),
        NewTxInput::Refund(r) => (&r.amount, &r.date, &r.description, &r.memo),
        NewTxInput::InstallmentPurchase(_) | NewTxInput::FxExchange(_) => {
            return Err(ApiError::internal(OWN_PATH));
        }
    };
    let mut f = Fields::default();
    let (description, memo) = check_header(&mut f, date, description.as_deref(), memo.as_deref());
    let currency = f.currency("amount", &amount.currency);
    f.finish()?;
    let currency = currency.ok_or_else(|| ApiError::internal("currency checked"))?;
    let amount = parse_amount("amount", &amount.amount, currency)?;
    let tx = match input {
        NewTxInput::Expense(c) => NewTx::Expense {
            account: checked_id(&c.account_id)?,
            category: checked_id(&c.category_id)?,
            amount,
        },
        NewTxInput::Income(c) => NewTx::Income {
            account: checked_id(&c.account_id)?,
            category: checked_id(&c.category_id)?,
            amount,
        },
        NewTxInput::Transfer(t) => NewTx::Transfer {
            from: checked_id(&t.from_account_id)?,
            to: checked_id(&t.to_account_id)?,
            amount,
        },
        NewTxInput::Refund(r) => NewTx::Refund {
            account: checked_id(&r.account_id)?,
            category: checked_id(&r.category_id)?,
            amount,
        },
        NewTxInput::InstallmentPurchase(_) | NewTxInput::FxExchange(_) => {
            return Err(ApiError::internal(OWN_PATH));
        }
    };
    Ok(Checked {
        entry: tx.expand().map_err(|e| tx_error(Some(input), e))?,
        tx,
        date: date.clone(),
        description,
        memo,
    })
}

/// Checks an entry's date and texts; gives the description and the memo as stored.
fn check_header(
    f: &mut Fields,
    date: &str,
    description: Option<&str>,
    memo: Option<&str>,
) -> (String, String) {
    // The ledger's one date rule for every entry_date written (X-6 F19).
    if validate_civil_date(date).is_err() {
        f.add("date", FieldReason::InvalidDate);
    }
    let description = f.optional("description", description, DESCRIPTION_MAX);
    let memo = f.optional("memo", memo, MEMO_MAX);
    (description.unwrap_or_default(), memo.unwrap_or_default())
}

/// User-typed money in `currency` that must be greater than zero; `invalidAmount` on `field`.
fn positive_amount(field: &str, text: &str, currency: Currency) -> Result<Money, ApiError> {
    let m = parse_amount(field, text, currency)?;
    if m.minor <= 0 {
        return Err(field_error(
            ErrorCode::Validation,
            field,
            FieldReason::InvalidAmount,
            DomainError::NonPositiveAmount,
        ));
    }
    Ok(m)
}

fn checked_id(id: &str) -> Result<String, ApiError> {
    check_id(id)?;
    Ok(id.to_owned())
}

/// A ledger refusal as its wire code (design Q6), with the input field it concerns.
pub(crate) fn tx_error(input: Option<&NewTxInput>, e: DomainError) -> ApiError {
    let field = |reason: FieldReason, account: &str| {
        let path = match input {
            Some(NewTxInput::Transfer(t)) if t.from_account_id == account => "fromAccountId",
            Some(NewTxInput::Transfer(_)) => "toAccountId",
            _ => "accountId",
        };
        (path, reason)
    };
    let target = match &e {
        DomainError::NonPositiveAmount | DomainError::ZeroAmount => {
            Some(("amount", FieldReason::InvalidAmount))
        }
        DomainError::Money(_) => Some(("amount", FieldReason::InvalidAmount)),
        DomainError::SameAccountTransfer => Some(("toAccountId", FieldReason::SameAccount)),
        DomainError::InvalidDate(_) => Some(("date", FieldReason::InvalidDate)),
        // The amount carries the source's currency check; a transfer that passes it and still
        // mismatches is the destination's (F9).
        DomainError::CurrencyMismatch { account, .. } => match input {
            Some(NewTxInput::Transfer(t)) if t.to_account_id == *account => {
                Some(("toAccountId", FieldReason::CurrencyMismatch))
            }
            _ => Some(("amount", FieldReason::CurrencyMismatch)),
        },
        DomainError::ArchivedAccount(a) => Some(field(FieldReason::Archived, a)),
        DomainError::AppOwnedAccount(a) => Some(field(FieldReason::NotAllowed, a)),
        DomainError::UnknownAccount(a) => Some(field(FieldReason::NotFound, a)),
        _ => None,
    };
    let api = domain_error(e);
    match (input, target) {
        (Some(_), Some((path, reason))) => api.with_field(path, reason),
        _ => api,
    }
}

/// An FX exchange refused by the ledger, on the input field it concerns.
fn fx_error(input: Option<&FxExchangeInput>, e: DomainError) -> ApiError {
    let side = |account: &str, from: &'static str, to: &'static str| match input {
        Some(x) if x.from_account_id == account => Some(from),
        Some(_) => Some(to),
        None => None,
    };
    let target = match &e {
        DomainError::CurrencyMismatch { account, .. } => {
            side(account, "fromAmount", "toAmount").map(|f| (f, FieldReason::CurrencyMismatch))
        }
        DomainError::ArchivedAccount(a) => {
            side(a, "fromAccountId", "toAccountId").map(|f| (f, FieldReason::Archived))
        }
        DomainError::AppOwnedAccount(a) => {
            side(a, "fromAccountId", "toAccountId").map(|f| (f, FieldReason::NotAllowed))
        }
        DomainError::UnknownAccount(a) => {
            side(a, "fromAccountId", "toAccountId").map(|f| (f, FieldReason::NotFound))
        }
        DomainError::SameAccountTransfer => Some(("toAccountId", FieldReason::SameAccount)),
        _ => None,
    };
    let api = domain_error(e);
    match target {
        Some((path, reason)) => api.with_field(path, reason),
        None => api,
    }
}

/// DEC-109: installment purchases and FX exchanges are read-only once saved.
fn not_editable() -> ApiError {
    ApiError::new(
        ErrorCode::Validation,
        "an FX exchange cannot be edited: delete it and enter it again",
    )
}

fn not_found(id: &str) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("no transaction {id}"))
}

fn internal(e: DomainError) -> ApiError {
    ApiError::internal(e)
}

fn target(leg: &Leg) -> Option<String> {
    match leg {
        Leg::Account(a) | Leg::Category(a) => Some(a.clone()),
        Leg::FxTrading | Leg::Hidden => None,
    }
}

fn abs(m: Money) -> Result<Money, ApiError> {
    m.minor
        .checked_abs()
        .map(|minor| Money::new(minor, m.currency))
        .ok_or_else(|| ApiError::internal("amount out of range"))
}

/// What an entry is: an opening balance by its kind, otherwise derived from its legs
/// (ADR-0009: `journal_entry.kind` records intent only). Money in against an expense category
/// is a refund (DEC-501).
fn tx_kind(
    entry: &EntryRow,
    legs: &[StoredLeg],
    is_expense_category: impl Fn(&str) -> bool,
) -> Result<TxKind, ApiError> {
    if entry.kind == OPENING_BALANCE {
        return Ok(TxKind::OpeningBalance);
    }
    let postings: Vec<Posting> = legs.iter().map(|l| l.posting.clone()).collect();
    match classify(&postings) {
        EntryKind::Expense => Ok(TxKind::Expense),
        EntryKind::Income => {
            let refund = postings
                .iter()
                .any(|p| matches!(&p.leg, Leg::Category(c) if is_expense_category(c)));
            Ok(if refund {
                TxKind::Refund
            } else {
                TxKind::Income
            })
        }
        EntryKind::Transfer => Ok(TxKind::Transfer),
        EntryKind::Mixed => Err(ApiError::internal(format!(
            "entry {} mixes income and expense",
            entry.id
        ))),
    }
}

/// Whether an edit leaves alone everything that isn't words: accounts, amounts, who paid, whose it
/// is and the split.
fn has_same_money(
    entry: &EntryRow,
    stored: &[StoredLeg],
    old_shares: &[EntryShareRow],
    postings: &[Posting],
    part: &HouseholdPart,
) -> Result<bool, ApiError> {
    let money = |legs: &mut dyn Iterator<Item = &Posting>| {
        let mut money: Vec<_> = legs
            .map(|p| {
                let account = account_of(p).map(str::to_owned);
                (account, p.amount.currency, p.amount.minor)
            })
            .collect();
        money.sort();
        money
    };
    let split = part.split.as_ref();
    let new = split.map(|s| s.shares.as_slice()).unwrap_or_default();
    let mut is_same_split = old_shares.len() == new.len();
    for old in old_shares {
        let (who, amount) = (participant_of(old)?, share_money(old)?);
        is_same_split &= new
            .iter()
            .any(|n| n.participant == who && n.amount == amount);
    }
    Ok(is_same_split
        && entry.payer_member_id == part.payer
        && entry.attributed_member_id == part.attributed
        && money(&mut stored.iter().map(|l| &l.posting)) == money(&mut postings.iter()))
}

pub(crate) fn accounts_of(legs: &[StoredLeg]) -> impl Iterator<Item = &str> {
    legs.iter().filter_map(|l| account_of(&l.posting))
}

/// Whether an entry of this kind, with these live legs, is one that a command writes, so that the
/// lists and the settling up can show it. A friends' part is folded first; the legs of a purchase
/// in cuotas are checked with its plan.
pub(crate) fn has_known_shape(entry: &EntryRow, legs: &[StoredLeg], is_shared: bool) -> bool {
    let counter = || roles(legs).ok().map(|(_, counter)| &counter.posting.leg);
    let is_between_accounts = || {
        roles(legs).is_ok_and(|(from, to)| match (&from.posting.leg, &to.posting.leg) {
            (Leg::Account(from), Leg::Account(to)) => from != to,
            (_, to) => matches!(to, Leg::Account(_) | Leg::Hidden),
        })
    };
    let has_payer = entry.payer_member_id.is_some();
    match entry.kind.as_str() {
        REGULAR => match counter() {
            Some(Leg::Category(_)) => !is_shared || has_payer,
            Some(Leg::Account(_) | Leg::Hidden) => !is_shared && is_between_accounts(),
            _ => false,
        },
        SETTLEMENT => !is_shared && has_payer && is_between_accounts(),
        OPENING_BALANCE => !is_shared && counter() == Some(&Leg::FxTrading),
        FX_EXCHANGE => !is_shared && fx_exchange_legs(legs).is_ok(),
        INSTALLMENT_PURCHASE => !is_shared || has_payer,
        _ => false,
    }
}

/// An entry's status from its account legs (ADR-0009, X-4 D4): pending while any leg is
/// pending, reconciled once every leg is, cleared otherwise.
fn entry_status(legs: &[StoredLeg]) -> api::LegStatus {
    let statuses: Vec<LegStatus> = legs.iter().filter_map(|l| l.status).collect();
    api_status(if statuses.contains(&LegStatus::Pending) {
        LegStatus::Pending
    } else if !statuses.is_empty() && statuses.iter().all(|s| *s == LegStatus::Reconciled) {
        LegStatus::Reconciled
    } else {
        LegStatus::Cleared
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{AccountInput, AccountKind, HouseholdInput};
    use mrk_money::Currency;
    use pretty_assertions::assert_eq;

    fn count(app: &App, table: &str) -> i64 {
        app.store
            .connection()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// An onboarded app and its one checking account.
    fn with_account() -> (App, String) {
        let mut app = App::open_in_memory().unwrap();
        app.household_create(HouseholdInput {
            name: "Casa".into(),
            my_name: "Yo".into(),
            base_currency: "CLP".into(),
            locale: None,
        })
        .unwrap();
        let account = app
            .account_create(AccountInput {
                name: "Cuenta".into(),
                kind: AccountKind::Checking,
                currency: "CLP".into(),
                scope: None,
                visibility: None,
                institution: None,
                number_mask: None,
                opening_balance: None,
                credit_limit: None,
                statement_day: None,
                due_day: None,
                linked_account_id: None,
                owner_member_id: None,
            })
            .unwrap()
            .id;
        (app, account)
    }

    /// UNBALANCED_ENTRY can't be reached through `dispatch` (a two-leg input expands
    /// balanced), so it is proven here, at the write path every transaction goes through
    /// (Q-transactions-3).
    #[test]
    fn an_unbalanced_entry_is_refused_at_the_write_path_and_writes_nothing() {
        let (app, account) = with_account();
        let clp = |minor| Money::new(minor, Currency::CLP.code);
        let unbalanced = JournalEntry {
            tx_type: TxType::Expense,
            account_leg: Posting::account(&account, clp(-10_000)),
            counter_leg: Posting::category(&crate::seed::seed_id("expense.food"), clp(9_999)),
        };
        let row = EntryRow {
            id: new_id(),
            entry_date: "2026-11-21".into(),
            kind: REGULAR.into(),
            description: String::new(),
            memo: String::new(),
            payer_member_id: None,
            attributed_member_id: None,
            deleted: false,
            recurring_rule_id: None,
            recurring_date: None,
            import_batch_id: None,
        };
        let before = (
            count(&app, "journal_entry"),
            count(&app, "posting"),
            count(&app, "change_log"),
        );
        let e = app
            .prepare_tx(None, row, &unbalanced, None, HouseholdPart::default())
            .err()
            .unwrap();
        assert_eq!(e.code, ErrorCode::UnbalancedEntry, "{e}");
        assert_eq!(
            (
                count(&app, "journal_entry"),
                count(&app, "posting"),
                count(&app, "change_log")
            ),
            before
        );
    }

    /// AC13: import commits a refund with the other rows of its statement or not at all.
    #[test]
    fn a_refund_and_an_expense_commit_or_roll_back_in_one_write() {
        let (app, account) = with_account();
        let prepared = |kind: &str, amount: &str| {
            let input: NewTxInput = serde_json::from_value(serde_json::json!({
                "type": kind, "accountId": account,
                "categoryId": crate::seed::seed_id("expense.food"),
                "amount": { "amount": amount, "currency": "CLP" }, "date": "2026-12-20"
            }))
            .unwrap();
            app.prepare_entry(&input, check_input(&input).unwrap(), None)
                .unwrap()
        };
        let txs = [prepared("refund", "4.000"), prepared("expense", "10.000")];
        let write_both = |then: Result<(), ApiError>| {
            app.store.write(|w| {
                for tx in &txs {
                    app.write_tx(w, tx)?;
                }
                app.ensure_balances(true)?;
                then
            })
        };
        let before = count(&app, "change_log");

        write_both(Err(ApiError::internal("a later row failed"))).unwrap_err();
        assert_eq!(
            [
                count(&app, "journal_entry"),
                count(&app, "posting"),
                count(&app, "change_log")
            ],
            [0, 0, before]
        );

        write_both(Ok(())).unwrap();
        let kinds = txs
            .each_ref()
            .map(|tx| app.detail(&tx.row.id).unwrap().kind);
        assert_eq!(kinds, [TxKind::Refund, TxKind::Expense]);
        assert_eq!(count(&app, "posting"), 4);
    }
}
