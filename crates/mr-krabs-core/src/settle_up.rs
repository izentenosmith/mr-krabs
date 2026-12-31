//! M3 settle-up (DEC-201 Q4/Q5, DEC-203 Q11, REQ-210): who owes whom between the two members
//! per currency, what friends owe, and the two writes that move them — a settlement between
//! members and a friend's reimbursement. The balance is `mrk_domain::share::settle_up` and a
//! settlement's rules `validate_settlement`; core loads the rows, resolves ids and stores.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::{
    Leg, LegStatus, Net, Participant, Posting, Scope, Settlement, Share, ShareError, SharedEntry,
    StoredLeg, settle_up, validate_balanced, validate_civil_date, validate_settlement,
};
use mrk_money::Money;
use mrk_store::{AccountRow, EntryRow, EntryShareRow, ParticipantRow, PostingRow};

use crate::FieldReason;
use crate::api::{
    NewTxInput, OpenShareDto, ReceivableDto, ReimbursementInput, SettleBalanceDto, SettleUpDto,
    SettleUpEntryDto, SettleUpEntryKind, SettlementInput, TransferInput, TxDetailDto,
};
use crate::shares::{RECEIVABLE, participant_key, participant_of, paying_scope, share_money};
use crate::support::{
    Fields, account_hidden, check_sum, command, currency_code, field_error, new_id, posting_row,
    stored_leg,
};
use crate::transactions::{DESCRIPTION_MAX, REGULAR, SETTLEMENT, check_input, tx_error};
use crate::{ApiError, App, ErrorCode, MoneyDto};

/// Live postings by entry id.
type Legs = BTreeMap<String, Vec<PostingRow>>;

impl App {
    pub fn settle_up_summary(&self) -> Result<SettleUpDto, ApiError> {
        command("settle_up_summary", || {
            self.me()?;
            let accounts: BTreeMap<String, AccountRow> = self
                .store
                .accounts()?
                .into_iter()
                .map(|a| (a.id.clone(), a))
                .collect();
            let mut shares: BTreeMap<String, Vec<EntryShareRow>> = BTreeMap::new();
            for s in self.store.entry_shares()? {
                shares.entry(s.entry_id.clone()).or_default().push(s);
            }
            let settlements = self.store.live_entries_of_kind(SETTLEMENT)?;
            let shared_ids: Vec<String> = shares.keys().cloned().collect();
            let entries: BTreeMap<String, EntryRow> = self
                .store
                .entries_of(&shared_ids)?
                .into_iter()
                .chain(settlements.iter().cloned())
                .map(|e| (e.id.clone(), e))
                .collect();
            let ids: Vec<String> = entries.keys().cloned().collect();
            let mut legs: Legs = BTreeMap::new();
            for p in self
                .store
                .postings_of(&ids)?
                .into_iter()
                .filter(|p| !p.deleted)
            {
                legs.entry(p.entry_id.clone()).or_default().push(p);
            }
            let members = self.store.members()?;
            let (balances, open) = match members.as_slice() {
                [first, second] => between(
                    [first.id.as_str(), second.id.as_str()],
                    &shares,
                    &entries,
                    &settlements,
                    &legs,
                )?,
                // One member has no one to owe (settle-up.md: the invite).
                _ => (Vec::new(), Vec::new()),
            };
            let receivables = receivables(
                &shares,
                &entries,
                &legs,
                &accounts,
                &self.store.participants()?,
            )?;
            Ok(SettleUpDto {
                balances,
                entries: open,
                receivables,
            })
        })
    }

    pub fn settlement_create(&mut self, input: SettlementInput) -> Result<TxDetailDto, ApiError> {
        command("settlement_create", || {
            // A settlement is a transfer (M2/DEC-29 Q7): the transfer path checks its shape and
            // accounts, naming the same fields.
            let transfer = NewTxInput::Transfer(TransferInput {
                from_account_id: input.from_account_id.clone(),
                to_account_id: input.to_account_id.clone(),
                amount: input.amount.clone(),
                date: input.date.clone(),
                description: input.description.clone(),
                memo: None,
                recurring_link: None,
            });
            let c = check_input(&transfer)?;
            let postings = c.entry.postings().to_vec();
            c.entry
                .validate(&self.ledger_context(&postings)?)
                .map_err(|e| as_validation(tx_error(Some(&transfer), e)))?;
            let from = self.live_account_row(&input.from_account_id)?;
            let to = self.live_account_row(&input.to_account_id)?;
            let amount = positive_leg(&postings)?;
            validate_settlement(
                &paying_scope(&from),
                &paying_scope(&to),
                currency_code(&from.currency_code)?,
                currency_code(&to.currency_code)?,
                amount,
            )
            .map_err(|e| settlement_error(e, &from))?;
            let row = EntryRow {
                id: new_id(),
                entry_date: c.date,
                kind: SETTLEMENT.into(),
                description: c.description,
                memo: c.memo,
                recurring_rule_id: None,
                recurring_date: None,
                import_batch_id: None,
                // The debtor: who paid it (DEC-201 Q4).
                payer_member_id: from.owner_member_id.clone(),
                attributed_member_id: None,
                deleted: false,
            };
            let rows: Vec<PostingRow> = postings
                .iter()
                .map(|p| posting_row(new_id(), &row.id, p, LegStatus::Cleared))
                .collect();
            let vis = self.visibility(&postings)?;
            self.store.write(|w| {
                w.insert_entry(&row, &rows, vis)?;
                self.ensure_balances(true)
            })?;
            tracing::debug!(entry = %row.id, "settlement created");
            self.detail(&row.id)
        })
    }

    pub fn reimbursement_create(
        &mut self,
        input: ReimbursementInput,
    ) -> Result<TxDetailDto, ApiError> {
        command("reimbursement_create", || {
            let mut f = Fields::default();
            if validate_civil_date(&input.date).is_err() {
                f.add("date", FieldReason::InvalidDate);
            }
            let description =
                f.optional("description", input.description.as_deref(), DESCRIPTION_MAX);
            if input.share_ids.is_empty() {
                f.add("shareIds", FieldReason::Required);
            }
            f.finish()?;
            let chosen = self.open_shares(&input.participant_id, &input.share_ids)?;
            let receivable = self.receivable_holding(&chosen)?;
            // What a friend owes the partner is collected on their Mac (DEC-759).
            self.ensure_open_to_me([receivable.id.as_str()])?;
            let mut amount = Money::zero(currency_code(&receivable.currency_code)?);
            for s in &chosen {
                amount = amount
                    .checked_add(share_money(s)?)
                    .map_err(ApiError::internal)?;
            }
            check_sum("shareIds", amount)?;
            let to = self.reimbursement_target(&input.to_account_id, &receivable)?;
            let postings = vec![
                Posting::account(&to.id, amount),
                Posting::account(
                    &receivable.id,
                    amount.checked_neg().map_err(ApiError::internal)?,
                ),
            ];
            validate_balanced(&postings).map_err(ApiError::internal)?;
            let row = EntryRow {
                id: new_id(),
                entry_date: input.date.clone(),
                kind: REGULAR.into(),
                description: description.unwrap_or_default(),
                memo: String::new(),
                recurring_rule_id: None,
                recurring_date: None,
                import_batch_id: None,
                payer_member_id: None,
                attributed_member_id: None,
                deleted: false,
            };
            let rows: Vec<PostingRow> = postings
                .iter()
                .map(|p| posting_row(new_id(), &row.id, p, LegStatus::Cleared))
                .collect();
            let vis = self.visibility(&postings)?;
            let mut closed = Vec::with_capacity(chosen.len());
            for s in &chosen {
                closed.push((s.id.as_str(), self.entry_visibility(&s.entry_id)?));
            }
            self.store.write(|w| {
                // No live leg on an archived account: a reimbursement reuses its "Por cobrar"
                // as a new split does, unarchiving it (K1).
                if receivable.is_archived {
                    w.update_account(&AccountRow {
                        is_archived: false,
                        ..receivable.clone()
                    })?;
                }
                w.insert_entry(&row, &rows, vis)?;
                for (share, v) in &closed {
                    w.set_share_settled(share, Some(row.id.as_str()), *v)?;
                }
                self.ensure_balances(false)
            })?;
            tracing::debug!(entry = %row.id, shares = closed.len(), "reimbursement created");
            self.detail(&row.id)
        })
    }

    /// The shares a reimbursement closes: each listed once, of a known participant, an open
    /// share of that friend on a live entry (DEC-201 Q5), in the order given.
    fn open_shares(
        &self,
        participant_id: &str,
        share_ids: &[String],
    ) -> Result<Vec<EntryShareRow>, ApiError> {
        let mut seen = BTreeSet::new();
        if !share_ids.iter().all(|s| seen.insert(s.as_str())) {
            return Err(shares_error(
                FieldReason::Duplicate,
                "a share is listed twice",
            ));
        }
        if !self
            .store
            .participants()?
            .iter()
            .any(|p| p.id == participant_id)
        {
            return Err(field_error(
                ErrorCode::NotFound,
                "participantId",
                FieldReason::NotFound,
                "no such participant",
            ));
        }
        let mut live: BTreeMap<String, EntryShareRow> = self
            .store
            .entry_shares()?
            .into_iter()
            .map(|s| (s.id.clone(), s))
            .collect();
        let mut chosen = Vec::with_capacity(share_ids.len());
        for id in share_ids {
            match live.remove(id) {
                Some(s) if s.participant_id.as_deref() == Some(participant_id) => {
                    if s.settled_entry_id.is_some() {
                        return Err(ApiError::new(
                            ErrorCode::Conflict,
                            "a share has already been reimbursed",
                        ));
                    }
                    chosen.push(s);
                }
                _ => {
                    return Err(shares_error(
                        FieldReason::Invalid,
                        "not a share of this participant",
                    ));
                }
            }
        }
        Ok(chosen)
    }

    /// The one "Por cobrar" account the shares sit in: one owner, one currency (X-200 e).
    fn receivable_holding(&self, chosen: &[EntryShareRow]) -> Result<AccountRow, ApiError> {
        let receivables: BTreeMap<String, AccountRow> = self
            .store
            .accounts()?
            .into_iter()
            .filter(|a| a.system_role.as_deref() == Some(RECEIVABLE))
            .map(|a| (a.id.clone(), a))
            .collect();
        let entry_ids: Vec<String> = chosen.iter().map(|s| s.entry_id.clone()).collect();
        let postings = self.store.postings_of(&entry_ids)?;
        let mut held_in: Option<&AccountRow> = None;
        for s in chosen {
            let of_entry = postings.iter().filter(|p| p.entry_id == s.entry_id);
            let account =
                receivable_of(of_entry, &receivables, &s.id)?.ok_or_else(account_hidden)?;
            if let Some(a) = held_in
                && a.id != account.id
            {
                return Err(shares_error(
                    FieldReason::Mixed,
                    "the shares sit in two receivable accounts",
                ));
            }
            held_in = Some(account);
        }
        held_in
            .cloned()
            .ok_or_else(|| ApiError::internal("shares checked"))
    }

    /// Where a reimbursement goes: one of the receivable owner's own live personal accounts in
    /// its currency, never a system account.
    fn reimbursement_target(
        &self,
        to_account_id: &str,
        receivable: &AccountRow,
    ) -> Result<AccountRow, ApiError> {
        self.store
            .account(to_account_id)?
            .filter(|t| {
                !t.is_archived
                    && t.system_role.is_none()
                    && t.scope == "personal"
                    && t.owner_member_id == receivable.owner_member_id
                    && t.currency_code == receivable.currency_code
            })
            .ok_or_else(|| {
                field_error(
                    ErrorCode::Validation,
                    "toAccountId",
                    FieldReason::NotAllowed,
                    "a reimbursement goes to a live personal account of the receivable's owner \
                     in its currency",
                )
            })
    }

    /// A deleted settlement comes back only while its accounts still make one
    /// (DEC-203 Q11 (6)) and its from account is still its payer's.
    pub(crate) fn check_settlement_restorable(
        &self,
        entry: &EntryRow,
        legs: &[StoredLeg],
    ) -> Result<(), ApiError> {
        let account = |positive: bool| {
            legs.iter()
                .find(|l| (l.posting.amount.minor > 0) == positive)
                .and_then(|l| match &l.posting.leg {
                    Leg::Account(a) => Some(a.clone()),
                    _ => None,
                })
                .ok_or_else(|| ApiError::internal(format!("settlement {} legs", entry.id)))
        };
        let from = self.live_account_row(&account(false)?)?;
        let to = self.live_account_row(&account(true)?)?;
        let postings: Vec<Posting> = legs.iter().map(|l| l.posting.clone()).collect();
        validate_settlement(
            &paying_scope(&from),
            &paying_scope(&to),
            currency_code(&from.currency_code)?,
            currency_code(&to.currency_code)?,
            positive_leg(&postings)?,
        )
        .map_err(|e| settlement_error(e, &from))?;
        if from.owner_member_id != entry.payer_member_id {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the settlement's account changed owner since it was deleted",
            ));
        }
        Ok(())
    }

    /// An account the ledger has already accepted.
    fn live_account_row(&self, id: &str) -> Result<AccountRow, ApiError> {
        self.store
            .account(id)?
            .ok_or_else(|| ApiError::internal(format!("account {id} was validated")))
    }
}

/// The balance per currency and the entries since each last zero, newest first.
fn between(
    members: [&str; 2],
    shares: &BTreeMap<String, Vec<EntryShareRow>>,
    entries: &BTreeMap<String, EntryRow>,
    settlements: &[EntryRow],
    legs: &Legs,
) -> Result<(Vec<SettleBalanceDto>, Vec<SettleUpEntryDto>), ApiError> {
    let mut shared = Vec::with_capacity(shares.len());
    for (id, rows) in shares {
        let entry = entry_of(entries, id)?;
        let payer = entry
            .payer_member_id
            .clone()
            .ok_or_else(|| ApiError::internal(format!("shared entry {id} has no payer")))?;
        let parts = rows
            .iter()
            .map(|r| {
                Ok(Share {
                    participant: participant_of(r)?,
                    amount: share_money(r)?,
                })
            })
            .collect::<Result<Vec<_>, ApiError>>()?;
        shared.push(SharedEntry {
            id: id.clone(),
            date: entry.entry_date.clone(),
            payer,
            shares: parts,
        });
    }
    let mut paid = Vec::with_capacity(settlements.len());
    for s in settlements {
        let from = s
            .payer_member_id
            .clone()
            .ok_or_else(|| ApiError::internal(format!("settlement {} has no payer", s.id)))?;
        // Exactly two members: a settlement goes to the other one (DEC-200 Q1).
        let to = members
            .iter()
            .copied()
            .find(|m| *m != from.as_str())
            .unwrap_or_default()
            .to_owned();
        let postings: Vec<Posting> = legs
            .get(&s.id)
            .into_iter()
            .flatten()
            .map(|p| Ok(stored_leg(p)?.posting))
            .collect::<Result<_, ApiError>>()?;
        paid.push(Settlement {
            id: s.id.clone(),
            date: s.entry_date.clone(),
            from,
            to,
            amount: positive_leg(&postings)?,
        });
    }
    let balances = settle_up(members, &shared, &paid).map_err(ApiError::internal)?;
    let shared: BTreeMap<&str, &SharedEntry> = shared.iter().map(|e| (e.id.as_str(), e)).collect();
    let paid: BTreeMap<&str, &Settlement> = paid.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut out = Vec::with_capacity(balances.len());
    let mut open = Vec::new();
    for b in balances {
        let currency = b.currency.to_string();
        out.push(match b.net {
            Net::Even => SettleBalanceDto {
                currency: currency.clone(),
                debtor_member_id: None,
                creditor_member_id: None,
                amount: MoneyDto::from_money(Money::zero(b.currency)),
            },
            Net::Owes {
                debtor,
                creditor,
                amount,
            } => SettleBalanceDto {
                currency: currency.clone(),
                debtor_member_id: Some(debtor),
                creditor_member_id: Some(creditor),
                amount: MoneyDto::from_money(amount),
            },
        });
        for id in &b.open_entries {
            let e = shared
                .get(id.as_str())
                .ok_or_else(|| ApiError::internal(format!("open entry {id}")))?;
            // What the other member owes its payer: their share.
            let mut owed = Money::zero(b.currency);
            for s in &e.shares {
                if matches!(&s.participant, Participant::Member(m) if *m != e.payer) {
                    owed = owed.checked_add(s.amount).map_err(ApiError::internal)?;
                }
            }
            open.push(SettleUpEntryDto {
                entry_id: id.clone(),
                date: e.date.clone(),
                description: entry_of(entries, id)?.description.clone(),
                currency: currency.clone(),
                kind: SettleUpEntryKind::Shared,
                payer_member_id: e.payer.clone(),
                amount: MoneyDto::from_money(owed),
            });
        }
        for id in &b.open_settlements {
            let s = paid
                .get(id.as_str())
                .ok_or_else(|| ApiError::internal(format!("open settlement {id}")))?;
            open.push(SettleUpEntryDto {
                entry_id: id.clone(),
                date: s.date.clone(),
                description: entry_of(entries, id)?.description.clone(),
                currency: currency.clone(),
                kind: SettleUpEntryKind::Settlement,
                payer_member_id: s.from.clone(),
                amount: MoneyDto::from_money(s.amount),
            });
        }
    }
    open.sort_by(|x, y| (&y.date, &y.entry_id).cmp(&(&x.date, &x.entry_id)));
    Ok((out, open))
}

/// What friends owe: their open shares, one group per friend, "Por cobrar" owner and currency
/// (X-200 e), by friend name, owner and currency; each group's shares newest first.
fn receivables(
    shares: &BTreeMap<String, Vec<EntryShareRow>>,
    entries: &BTreeMap<String, EntryRow>,
    legs: &Legs,
    accounts: &BTreeMap<String, AccountRow>,
    participants: &[ParticipantRow],
) -> Result<Vec<ReceivableDto>, ApiError> {
    // (name key, owner, currency, friend id, hidden) → (friend name, its open shares).
    type Key = (String, String, String, String, bool);
    type Group<'r> = (String, Vec<(&'r EntryRow, &'r EntryShareRow)>);
    let mut groups: BTreeMap<Key, Group<'_>> = BTreeMap::new();
    for (id, rows) in shares {
        for r in rows.iter().filter(|r| r.settled_entry_id.is_none()) {
            let Some(friend) = &r.participant_id else {
                continue;
            };
            let entry = entry_of(entries, id)?;
            let receivable = receivable_of(legs.get(id).into_iter().flatten(), accounts, &r.id)?;
            // A hidden "Por cobrar" is the payer's, as a visible one is.
            let owner = match receivable {
                Some(a) => &a.owner_member_id,
                None => &entry.payer_member_id,
            };
            let owner = owner.clone().ok_or_else(|| {
                ApiError::internal(format!("receivable of share {} has no owner", r.id))
            })?;
            let name = participants
                .iter()
                .find(|p| &p.id == friend)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let key = (
                participant_key(&name),
                owner,
                r.currency_code.clone(),
                friend.clone(),
                receivable.is_none(),
            );
            groups
                .entry(key)
                .or_insert_with(|| (name, Vec::new()))
                .1
                .push((entry, r));
        }
    }
    groups
        .into_iter()
        .map(
            |((_, owner, currency, friend, is_hidden), (name, mut items))| -> Result<ReceivableDto, ApiError> {
                items.sort_by(|(a, x), (b, y)| {
                    (&b.entry_date, &b.id, &y.id).cmp(&(&a.entry_date, &a.id, &x.id))
                });
                let mut total = Money::zero(currency_code(&currency)?);
                let mut open = Vec::with_capacity(items.len());
                for (e, r) in items {
                    let amount = share_money(r)?;
                    total = total.checked_add(amount).map_err(ApiError::internal)?;
                    open.push(OpenShareDto {
                        share_id: r.id.clone(),
                        entry_id: e.id.clone(),
                        date: e.entry_date.clone(),
                        description: e.description.clone(),
                        amount: MoneyDto::from_money(amount),
                    });
                }
                Ok(ReceivableDto {
                    owner_member_id: owner,
                    participant_id: friend,
                    participant_name: name,
                    currency,
                    amount: MoneyDto::from_money(total),
                    shares: open,
                    is_account_hidden: is_hidden,
                })
            },
        )
        .collect()
}

/// The "Por cobrar" a shared entry's friend shares sit in: the account of its live receivable
/// leg, among `accounts`, or `None` when that leg is hidden. Every friend share has one (K1);
/// its absence is an internal error.
fn receivable_of<'p, 'a>(
    postings: impl IntoIterator<Item = &'p PostingRow>,
    accounts: &'a BTreeMap<String, AccountRow>,
    share_id: &str,
) -> Result<Option<&'a AccountRow>, ApiError> {
    let mut is_hidden = false;
    for p in postings.into_iter().filter(|p| !p.deleted) {
        let account = p.account_id.as_ref().and_then(|a| accounts.get(a));
        if let Some(a) = account.filter(|a| a.system_role.as_deref() == Some(RECEIVABLE)) {
            return Ok(Some(a));
        }
        is_hidden |= p.leg == "hidden" && p.amount_minor > 0;
    }
    if is_hidden {
        return Ok(None);
    }
    Err(ApiError::internal(format!(
        "friend share {share_id} has no receivable leg"
    )))
}

fn entry_of<'e>(
    entries: &'e BTreeMap<String, EntryRow>,
    id: &str,
) -> Result<&'e EntryRow, ApiError> {
    entries
        .get(id)
        .ok_or_else(|| ApiError::internal(format!("no entry {id}")))
}

/// What a settlement moves: its positive account leg.
fn positive_leg(postings: &[Posting]) -> Result<Money, ApiError> {
    postings
        .iter()
        .map(|p| p.amount)
        .find(|m| m.minor > 0)
        .ok_or_else(|| ApiError::internal("a settlement has no positive leg"))
}

/// A currency mismatch is a settlement's `VALIDATION` (DEC-203 Q11 (6)), on the same field.
fn as_validation(mut e: ApiError) -> ApiError {
    if e.code == ErrorCode::CurrencyMismatch {
        e.code = ErrorCode::Validation;
    }
    e
}

/// A settlement rule's refusal on the field it concerns (settle-up.md, Registrar pago).
fn settlement_error(e: ShareError, from: &AccountRow) -> ApiError {
    let from_personal = matches!(paying_scope(from), Scope::Personal { .. });
    let target = match &e {
        ShareError::SettlementNotPersonal if !from_personal => {
            Some(("fromAccountId", FieldReason::NotPersonal))
        }
        ShareError::SettlementNotPersonal => Some(("toAccountId", FieldReason::NotPersonal)),
        ShareError::SettlementSameMember => Some(("toAccountId", FieldReason::SameMember)),
        ShareError::CurrencyMismatch => Some(("toAccountId", FieldReason::CurrencyMismatch)),
        ShareError::NotPositive => Some(("amount", FieldReason::InvalidAmount)),
        _ => None,
    };
    match target {
        Some((field, reason)) => field_error(ErrorCode::Validation, field, reason, e),
        None => ApiError::internal(e),
    }
}

/// `VALIDATION` on `shareIds` with `errors.field.<reason>`; no amount or name in the message.
fn shares_error(reason: FieldReason, message: &str) -> ApiError {
    field_error(ErrorCode::Validation, "shareIds", reason, message)
}
