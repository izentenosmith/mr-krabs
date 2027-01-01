//! Accounts (REQ-2): create, update, archive, get and list with balances derived from the
//! ledger in Rust (ADR-0003, design Q8). An account's opening balance is one
//! `opening_balance` entry (DEC-4, ADR-0011), kept for the account's whole life: removing it
//! soft-deletes the entry, adding it back restores the same entry and posting ids.

use std::collections::{BTreeMap, HashMap};

use mrk_domain::card;
use mrk_domain::{
    AccountInfo, BalanceRow, DomainError, LedgerContext, LegStatus, NewTx, OpeningBalance, Posting,
    StoredLeg, account_balances, ensure_unlocked, plan_update, validate_civil_date,
};
use mrk_money::{Currency, Money};
use mrk_store::{AccountRow, EntryRow, PostingRow, Write};

use crate::FieldReason;
use crate::api::{
    AccountDetailDto, AccountDto, AccountInput, AccountKind, AccountListQuery, AccountScope,
    AccountSummaryDto, OpeningBalanceDto, View, Visibility,
};
use crate::household::NAME_MAX;
use crate::shares::RECEIVABLE;
use crate::support::{
    Fields, check_id, command, currency_code, domain_error, field_error, from_wire, new_id,
    parse_amount, posting_row, sort_order, stored_leg, wire,
};
use crate::transactions::SETTLEMENT;
use crate::{ApiError, App, ErrorCode, MoneyDto};

pub(crate) const INSTITUTION_MAX: usize = 100;
pub(crate) const NUMBER_MASK_MAX: usize = 20;
/// A mask shows at most the last four digits (of any script) of a number, never the number.
const NUMBER_MASK_DIGITS: usize = 4;
/// Balances count every live leg, at any date (Q-household-accounts-2).
const ALL_DATES: &str = "9999-12-31";
/// `journal_entry.kind` of an account's opening-balance entry (DEC-4).
pub(crate) const OPENING_BALANCE: &str = "opening_balance";

/// An opening balance as the user set it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Opening {
    amount: Money,
    date: String,
}

/// An account's opening-balance entry as stored, live or deleted.
struct StoredOpening {
    entry: EntryRow,
    postings: Vec<PostingRow>,
}

impl StoredOpening {
    /// The stored postings as domain legs.
    fn legs(&self) -> Result<Vec<StoredLeg>, ApiError> {
        self.postings.iter().map(stored_leg).collect()
    }

    fn live(&self) -> Option<Opening> {
        if self.entry.deleted {
            return None;
        }
        let leg = self.postings.iter().find(|p| p.leg == "account")?;
        Some(Opening {
            amount: Money::new(leg.amount_minor, currency_code(&leg.currency_code).ok()?),
            date: self.entry.entry_date.clone(),
        })
    }
}

impl App {
    pub fn account_create(&mut self, input: AccountInput) -> Result<AccountDto, ApiError> {
        command("account_create", || {
            let me = self.me()?;
            self.check_owner(&input)?;
            let (mut row, opening) = account_from_input(None, &input, &me)?;
            self.set_card_fields(&mut row, &input)?;
            self.store.write(|w| {
                w.insert_account(&row)?;
                if let Some(o) = &opening {
                    insert_opening(w, &row, o)?;
                }
                Ok::<_, ApiError>(())
            })?;
            tracing::debug!(account = %row.id, "account created");
            self.account_dto(&row)
        })
    }

    pub fn account_update(
        &mut self,
        id: String,
        input: AccountInput,
    ) -> Result<AccountDto, ApiError> {
        command("account_update", || {
            let me = self.me()?;
            self.check_owner(&input)?;
            let existing = self.live_account(&id)?;
            // "Por cobrar" is core's (Q-household-commands-4 A): archived, never edited.
            if existing.system_role.is_some() {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "a receivable account is kept by the app",
                ));
            }
            self.ensure_open_to_me([id.as_str()])?;
            let (mut row, opening) = account_from_input(Some(&existing), &input, &me)?;
            self.ensure_mine_to_change(&existing, &row, &me)?;
            // Who paid a shared expense or a settlement is its account's owner
            // (DEC-203 Q11 (4), DEC-243).
            if (row.scope != existing.scope || row.owner_member_id != existing.owner_member_id)
                && self.has_member_bound_legs(&id)?
            {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "the account paid shared expenses or settlements: its scope and owner are \
                     fixed",
                ));
            }
            self.set_card_fields(&mut row, &input)?;
            let stored = self.stored_opening(&id)?;
            let currency_changed = row.currency_code != existing.currency_code;
            // The amounts under review are in it too.
            if currency_changed && self.has_open_review(&id)? {
                return Err(field_error(
                    ErrorCode::CurrencyMismatch,
                    "currency",
                    FieldReason::UnderReview,
                    "the account has a review in its currency",
                ));
            }
            // Its lines were prepared as a card's, or as another account's (N-547).
            if row.kind != existing.kind && self.has_open_review(&id)? {
                return Err(field_error(
                    ErrorCode::Validation,
                    "kind",
                    FieldReason::UnderReview,
                    "the account has a review open",
                ));
            }
            // Unchanged = same amount (currency included) and date, however it was typed (X-8).
            let opening_changed = opening != stored.as_ref().and_then(StoredOpening::live);
            let own = stored.as_ref().map(|s| s.entry.id.as_str());
            let is_locked = if currency_changed {
                // Deleted ones keep their amounts in it, whatever happened to their import.
                self.store.account_has_postings_outside(&id, own)?
            } else {
                opening_changed && self.store.account_has_transactions_outside(&id, own)?
            };
            if is_locked {
                return Err(if currency_changed {
                    field_error(
                        ErrorCode::CurrencyMismatch,
                        "currency",
                        FieldReason::LockedByPostings,
                        "the account has transactions in its currency",
                    )
                } else {
                    field_error(
                        ErrorCode::Validation,
                        "openingBalance.amount",
                        FieldReason::LockedByPostings,
                        "the account has transactions: its opening balance is fixed",
                    )
                });
            }
            self.store.write(|w| {
                if currency_changed {
                    // The account's (id, currency) is the postings' foreign key: both move.
                    w.defer_foreign_keys()?;
                }
                w.update_account(&row)?;
                save_opening(w, &row, stored, opening.as_ref())
            })?;
            self.account_dto(&row)
        })
    }

    /// Once both Macs are paired, who sees a personal account, whose it is and its type are its
    /// owner's to change (DEC-739, DEC-747); an account of the household becomes somebody's only by
    /// who created it (DEC-766); and no currency changes (DEC-767).
    fn ensure_mine_to_change(
        &self,
        old: &AccountRow,
        new: &AccountRow,
        me: &str,
    ) -> Result<(), ApiError> {
        let has_joined = |member: &Option<String>| -> Result<bool, ApiError> {
            Ok(match member {
                Some(m) if m != me => self.store.has_joined(m)?,
                _ => false,
            })
        };
        let conflict = |message: &str| Err(ApiError::new(ErrorCode::Conflict, message));
        let of = |a: &AccountRow| {
            [
                a.scope.clone(),
                a.visibility.clone(),
                a.kind.clone(),
                a.owner_member_id.clone().unwrap_or_default(),
            ]
        };
        if of(old) != of(new) && has_joined(&old.owner_member_id)? {
            return conflict(
                "only its owner changes who sees the account, whose it is and its type",
            );
        }
        if old.scope != new.scope
            && old.scope == "household"
            && has_joined(&self.store.account_creator(&old.id)?)?
        {
            return conflict("only who created an account of the household can make it somebody's");
        }
        if old.currency_code != new.currency_code {
            for member in self.store.members()? {
                if has_joined(&Some(member.id))? {
                    return conflict("an account's currency is fixed once both Macs are paired");
                }
            }
        }
        Ok(())
    }

    /// The other member's private account, or one of which this member sees only the balance, once
    /// their Mac has joined: what is there is theirs to correct (DEC-759). New entries still go in.
    pub(crate) fn is_closed_to_me(&self, account: &AccountRow) -> Result<bool, ApiError> {
        let Some(owner) = &account.owner_member_id else {
            return Ok(false);
        };
        Ok(account.scope == "personal"
            && account.visibility != "shared_full"
            && self.store.local_member_id()?.is_some_and(|me| me != *owner)
            && self.store.has_joined(owner)?)
    }

    /// The accounts that this Mac has, archived ones too, and whether this member corrects each.
    pub(crate) fn accounts_open_to_me(&self) -> Result<HashMap<String, bool>, ApiError> {
        let mut open = HashMap::new();
        for account in self.store.accounts()? {
            let is_open = !self.is_closed_to_me(&account)?;
            open.insert(account.id, is_open);
        }
        Ok(open)
    }

    /// Every command that changes an account, or the money or existence of an entry already on it,
    /// asks this first. The words of an entry this member still sees stay open (N-725).
    pub(crate) fn ensure_open_to_me<'a>(
        &self,
        accounts: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), ApiError> {
        for id in accounts {
            if let Some(account) = self.store.account(id)?
                && self.is_closed_to_me(&account)?
            {
                return Err(closed_to_me());
            }
        }
        Ok(())
    }

    /// Of these accounts, one that a workbook can't change (DEC-589): only its owner corrects it,
    /// or this Mac doesn't have it any more. One that can be named comes first.
    pub(crate) fn owner_only_among<'a>(
        &self,
        accounts: impl IntoIterator<Item = &'a str>,
    ) -> Result<Option<OwnerOnly>, ApiError> {
        let mut gone = None;
        for id in accounts {
            match self.store.account(id)? {
                None => gone = Some(OwnerOnly { account_id: None }),
                Some(account) if self.is_closed_to_me(&account)? => {
                    return Ok(Some(OwnerOnly {
                        account_id: Some(account.id),
                    }));
                }
                Some(_) => {}
            }
        }
        Ok(gone)
    }

    /// Asked for every account that a workbook, or its undo, would change.
    pub(crate) fn ensure_shared_whole<'a>(
        &self,
        accounts: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), ApiError> {
        match self.owner_only_among(accounts)? {
            Some(closed) => Err(closed.refusal()),
            None => Ok(()),
        }
    }

    fn account_dto(&self, a: &AccountRow) -> Result<AccountDto, ApiError> {
        Ok(AccountDto {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: from_wire(&a.kind)?,
            currency: a.currency_code.clone(),
            scope: from_wire(&a.scope)?,
            owner_member_id: a.owner_member_id.clone(),
            visibility: from_wire(&a.visibility)?,
            institution: a.institution.clone(),
            number_mask: a.number_mask.clone(),
            is_archived: a.is_archived,
            sort_order: sort_order(a.sort_order)?,
            credit_limit: a
                .credit_limit_minor
                .map(|minor| {
                    Ok::<_, ApiError>(MoneyDto::from_money(Money::new(
                        minor,
                        currency_code(&a.currency_code)?,
                    )))
                })
                .transpose()?,
            statement_day: a.statement_day,
            due_day: a.due_day,
            linked_account_id: a.linked_account_id.clone(),
            system_role: a.system_role.as_deref().map(from_wire).transpose()?,
            owner_only: self.is_closed_to_me(a)?,
        })
    }

    pub fn account_archive(&mut self, id: String) -> Result<AccountDto, ApiError> {
        command("account_archive", || {
            let account = self.set_archived(&id, true)?;
            // A workbook's label that goes there needs another one.
            self.close_workbooks();
            Ok(account)
        })
    }

    /// Brings back this account only: a linked USD section archived on its own stays archived.
    /// Its days, links and recurring rules were never removed (X-118).
    pub fn account_unarchive(&mut self, id: String) -> Result<AccountDto, ApiError> {
        command("account_unarchive", || {
            let account = self.set_archived(&id, false)?;
            // A transfer under review may have been waiting for it.
            self.rematch_reviews();
            Ok(account)
        })
    }

    fn set_archived(&mut self, id: &str, archived: bool) -> Result<AccountDto, ApiError> {
        let mut row = self.live_account(id)?;
        if row.is_archived != archived {
            self.ensure_open_to_me([id])?;
            row.is_archived = archived;
            self.store.write(|w| w.update_account(&row))?;
        }
        self.account_dto(&row)
    }

    pub fn account_get(&self, id: String) -> Result<AccountDetailDto, ApiError> {
        command("account_get", || {
            let row = self.live_account(&id)?;
            let opening =
                self.stored_opening(&id)?
                    .and_then(|s| s.live())
                    .map(|o| OpeningBalanceDto {
                        amount: MoneyDto::from_money(o.amount),
                        date: o.date,
                    });
            Ok(AccountDetailDto {
                balance: self.balance_of(&row, &self.balances()?)?,
                account: self.account_dto(&row)?,
                opening_balance: opening,
            })
        })
    }

    pub fn account_list(
        &self,
        query: AccountListQuery,
    ) -> Result<Vec<AccountSummaryDto>, ApiError> {
        command("account_list", || {
            let include_archived = query.include_archived.unwrap_or(false);
            let me = self.store.local_member_id()?;
            let balances = self.balances()?;
            self.store
                .accounts()?
                .into_iter()
                .filter(|a| include_archived || !a.is_archived)
                .filter(|a| match query.view {
                    View::Combined => true,
                    View::Household => a.scope == "household",
                    View::Personal => {
                        a.scope == "personal"
                            && a.owner_member_id.is_some()
                            && a.owner_member_id == me
                    }
                })
                .map(|a| {
                    Ok(AccountSummaryDto {
                        balance: self.balance_of(&a, &balances)?,
                        account: self.account_dto(&a)?,
                    })
                })
                .collect()
        })
    }

    /// Checks the input's card fields against the account about to be written and the
    /// household's other accounts (DEC-102 Q4), and sets them on `row`.
    fn set_card_fields(&self, row: &mut AccountRow, input: &AccountInput) -> Result<(), ApiError> {
        let is_card = input.kind == AccountKind::CreditCard;
        let currency = currency_code(&row.currency_code)?;
        let mut f = Fields::default();
        if !is_card {
            for (field, set) in [
                ("creditLimit", input.credit_limit.is_some()),
                ("statementDay", input.statement_day.is_some()),
                ("dueDay", input.due_day.is_some()),
                ("linkedAccountId", input.linked_account_id.is_some()),
            ] {
                if set {
                    f.add(field, FieldReason::NotACard);
                }
            }
        }
        for (field, day) in [
            ("statementDay", input.statement_day),
            ("dueDay", input.due_day),
        ] {
            if day.is_some_and(|d| !card::DAYS.contains(&d)) {
                f.add(field, FieldReason::OutOfRange);
            }
        }
        let limit = match &input.credit_limit {
            Some(l) if is_card => {
                if l.currency != row.currency_code {
                    return Err(field_error(
                        ErrorCode::CurrencyMismatch,
                        "creditLimit",
                        FieldReason::CurrencyMismatch,
                        "the limit must be in the account's currency",
                    ));
                }
                let c = Currency::built_in(&row.currency_code)
                    .ok_or_else(|| ApiError::internal("currency checked"))?;
                let amount = parse_amount("creditLimit", &l.amount, c)?;
                if amount.minor < 0 {
                    f.add("creditLimit", FieldReason::OutOfRange);
                }
                Some(amount.minor)
            }
            _ => None,
        };
        // A card holding installment purchases, deleted ones included (their delete can be
        // undone), stays a card (F5, F11).
        if !is_card && self.store.account_has_plans(&row.id)? {
            f.add("kind", FieldReason::HasInstallments);
        }
        let accounts = self.store.accounts()?;
        // The card this account is the section of, if any.
        let parent = accounts
            .iter()
            .find(|a| a.id != row.id && a.linked_account_id.as_deref() == Some(row.id.as_str()));
        if let Some(parent) = parent {
            if !is_card {
                f.add("kind", FieldReason::LinkedSection);
            }
            if parent.currency_code == row.currency_code {
                f.add("currency", FieldReason::LinkedSection);
            }
        }
        if let (true, Some(target)) = (is_card, input.linked_account_id.as_deref()) {
            let reason = match accounts.iter().find(|a| a.id == target) {
                _ if target == row.id => Some(FieldReason::SelfLink),
                None => Some(FieldReason::NotFound),
                Some(t) if t.is_archived => Some(FieldReason::Archived),
                Some(t) if t.kind != wire(AccountKind::CreditCard) => Some(FieldReason::NotACard),
                Some(t) if t.currency_code == currency.as_str() => Some(FieldReason::SameCurrency),
                Some(t) if t.linked_account_id.is_some() || parent.is_some() => {
                    Some(FieldReason::Chained)
                }
                Some(_)
                    if accounts.iter().any(|a| {
                        a.id != row.id && a.linked_account_id.as_deref() == Some(target)
                    }) =>
                {
                    Some(FieldReason::AlreadyLinked)
                }
                Some(_) => None,
            };
            if let Some(reason) = reason {
                f.add("linkedAccountId", reason);
            }
        }
        f.finish()?;
        row.credit_limit_minor = limit;
        row.statement_day = input.statement_day.filter(|_| is_card);
        row.due_day = input.due_day.filter(|_| is_card);
        row.linked_account_id = input.linked_account_id.clone().filter(|_| is_card);
        Ok(())
    }

    fn live_account(&self, id: &str) -> Result<AccountRow, ApiError> {
        check_id(id)?;
        self.store
            .account(id)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no account {id}")))
    }

    fn stored_opening(&self, account_id: &str) -> Result<Option<StoredOpening>, ApiError> {
        let Some(entry) = self.store.opening_balance_entry(account_id)? else {
            return Ok(None);
        };
        let postings = self.store.entry_postings(&entry.id)?;
        Ok(Some(StoredOpening { entry, postings }))
    }

    /// The account's live opening balance.
    pub(crate) fn opening_of(&self, id: &str) -> Result<Option<OpeningBalance>, ApiError> {
        let opening = self.stored_opening(id)?.and_then(|s| s.live());
        let opening = opening.map(|o| {
            Ok(OpeningBalance {
                amount: o.amount,
                date: o.date.parse().map_err(ApiError::internal)?,
            })
        });
        opening.transpose()
    }

    /// Leaves the account with this opening balance, or none when it is 0, as an import or its undo
    /// does: they move it under the transactions that `account_update` fixes it for. Also of an
    /// account archived since, which an undo still has to put right.
    pub(crate) fn set_opening(
        &self,
        w: &Write<'_>,
        account_id: &str,
        opening: Option<OpeningBalance>,
    ) -> Result<(), ApiError> {
        let row = AccountRow {
            is_archived: false,
            ..self.live_account(account_id)?
        };
        let stored = self.stored_opening(account_id)?;
        let opening = opening.filter(|o| !o.amount.is_zero()).map(|o| Opening {
            amount: o.amount,
            date: o.date.to_string(),
        });
        if opening == stored.as_ref().and_then(StoredOpening::live) {
            return Ok(());
        }
        save_opening(w, &row, stored, opening.as_ref())
    }

    /// Balance of every account with a counted leg (no SQL aggregation, rule 3).
    pub(crate) fn balances(&self) -> Result<BTreeMap<String, Money>, ApiError> {
        account_balances(&self.balance_rows()?, ALL_DATES).map_err(domain_error)
    }

    /// The account's balance at the end of `date`, in minor units; `None` when it is too large.
    /// Nothing wrong with another account's stops it.
    pub(crate) fn balance_until(&self, id: &str, date: &str) -> Result<Option<i64>, ApiError> {
        let legs = self.store.account_legs()?;
        let sum: i128 = legs
            .iter()
            .filter(|l| l.live && l.account_id == id && l.entry_date.as_str() <= date)
            .map(|l| i128::from(l.amount_minor))
            .sum();
        Ok(i64::try_from(sum).ok())
    }

    /// Every account leg with its entry's date and liveness, as balances read them.
    pub(crate) fn balance_rows(&self) -> Result<Vec<BalanceRow>, ApiError> {
        self.store
            .account_legs()?
            .into_iter()
            .map(|l| {
                Ok(BalanceRow {
                    posting: Posting::account(
                        &l.account_id,
                        Money::new(l.amount_minor, currency_code(&l.currency_code)?),
                    ),
                    entry_date: l.entry_date,
                    live: l.live,
                })
            })
            .collect()
    }

    fn balance_of(
        &self,
        a: &AccountRow,
        all: &BTreeMap<String, Money>,
    ) -> Result<MoneyDto, ApiError> {
        let zero = Money::zero(currency_code(&a.currency_code)?);
        Ok(MoneyDto::from_money(
            all.get(&a.id).copied().unwrap_or(zero),
        ))
    }
}

/// Checks an input and builds the row to store (keeping an existing account's id, archive
/// flag and sort order) and the opening balance it asks for (`None` for none or zero).
fn account_from_input(
    existing: Option<&AccountRow>,
    input: &AccountInput,
    me: &str,
) -> Result<(AccountRow, Option<Opening>), ApiError> {
    let mut f = Fields::default();
    let name = f.name("name", &input.name, NAME_MAX);
    let currency = f.currency("currency", &input.currency);
    let institution = f.optional("institution", input.institution.as_deref(), INSTITUTION_MAX);
    let number_mask = f.optional("numberMask", input.number_mask.as_deref(), NUMBER_MASK_MAX);
    if let Some(mask) = &number_mask
        && is_full_number(mask)
    {
        f.add("numberMask", FieldReason::FullNumber);
    }
    let scope = input.scope.unwrap_or(AccountScope::Household);
    if scope == AccountScope::Household && input.owner_member_id.is_some() {
        f.add("ownerMemberId", FieldReason::NotAllowed);
    }
    let visibility = match scope {
        AccountScope::Household => {
            if input
                .visibility
                .is_some_and(|v| v != Visibility::SharedFull)
            {
                f.add("visibility", FieldReason::NotAllowed);
            }
            Visibility::SharedFull
        }
        AccountScope::Personal => input.visibility.unwrap_or(Visibility::SharedSummary),
    };
    let opening_date = input.opening_balance.as_ref().map(|o| o.date.clone());
    f.finish()?;
    let currency = currency.ok_or_else(|| ApiError::internal("currency checked"))?;

    let opening = match &input.opening_balance {
        None => None,
        Some(o) => {
            if o.amount.currency != currency.code.as_str() {
                return Err(field_error(
                    ErrorCode::CurrencyMismatch,
                    "openingBalance.amount",
                    FieldReason::CurrencyMismatch,
                    "the opening balance must be in the account's currency",
                ));
            }
            let amount = parse_amount("openingBalance.amount", &o.amount.amount, currency)?;
            if !amount.is_zero() {
                // The ledger's one date rule for every entry_date written (X-6).
                validate_civil_date(&o.date).map_err(opening_error)?;
            }
            (!amount.is_zero()).then(|| Opening {
                amount,
                date: opening_date.unwrap_or_default(),
            })
        }
    };
    let row = AccountRow {
        id: existing.map_or_else(new_id, |a| a.id.clone()),
        name,
        kind: wire(input.kind),
        currency_code: currency.code.to_string(),
        scope: wire(scope),
        // The owner named, else a personal account keeps its owner; a new one (or one
        // becoming personal) is mine (DEC-201 Q4, Q-m3-contract-5 A).
        owner_member_id: (scope == AccountScope::Personal).then(|| {
            input
                .owner_member_id
                .clone()
                .or_else(|| existing.and_then(|a| a.owner_member_id.clone()))
                .unwrap_or_else(|| me.to_owned())
        }),
        visibility: wire(visibility),
        institution,
        number_mask,
        is_archived: existing.is_some_and(|a| a.is_archived),
        sort_order: existing.map_or(0, |a| a.sort_order),
        // Set by `set_card_fields`.
        credit_limit_minor: None,
        statement_day: None,
        due_day: None,
        linked_account_id: None,
        system_role: existing.and_then(|a| a.system_role.clone()),
        usual_split_json: existing.and_then(|a| a.usual_split_json.clone()),
    };
    if let Some(o) = &opening {
        // Expanding checks the date and the legs before anything is written.
        opening_tx(&row, o).expand().map_err(opening_error)?;
    }
    Ok((row, opening))
}

/// An account that only its owner corrects, as this member may know of it.
pub(crate) struct OwnerOnly {
    /// Only while this Mac has it, so that a refusal never names one that was hidden since.
    pub account_id: Option<String>,
}

impl OwnerOnly {
    /// The page says why, and names the account from the user's own list (DEC-593).
    pub(crate) fn refusal(self) -> ApiError {
        match self.account_id {
            Some(id) => closed_to_me().with_detail("account", id),
            None => closed_to_me(),
        }
    }
}

/// The one refusal of DEC-759, with its reason: a `CONFLICT` has others.
pub(crate) fn closed_to_me() -> ApiError {
    ApiError::new(
        ErrorCode::Conflict,
        "only its owner changes what is on this account",
    )
    .with_detail("reason", FieldReason::OwnerOnly.as_str())
}

/// It has more digits, of any script, than a mask may show.
pub(crate) fn is_full_number(mask: &str) -> bool {
    mask.chars().filter(|c| c.is_numeric()).count() > NUMBER_MASK_DIGITS
}

fn opening_tx(row: &AccountRow, o: &Opening) -> NewTx {
    NewTx::OpeningBalance {
        account: row.id.clone(),
        amount: o.amount,
        date: o.date.clone(),
    }
}

fn opening_error(e: DomainError) -> ApiError {
    match e {
        DomainError::InvalidDate(_) => field_error(
            ErrorCode::Validation,
            "openingBalance.date",
            FieldReason::InvalidDate,
            e,
        ),
        e => domain_error(e),
    }
}

/// The ledger as the account about to be written sees it (X-6: a live account only).
fn context(row: &AccountRow) -> Result<LedgerContext, ApiError> {
    let mut ctx = LedgerContext::default();
    ctx.accounts.insert(
        row.id.clone(),
        AccountInfo {
            currency: currency_code(&row.currency_code)?,
            archived: row.is_archived,
            app_owned: row.system_role.as_deref() == Some(RECEIVABLE),
        },
    );
    Ok(ctx)
}

fn insert_opening(w: &Write<'_>, row: &AccountRow, o: &Opening) -> Result<(), ApiError> {
    let entry = opening_tx(row, o).expand().map_err(opening_error)?;
    entry.validate(&context(row)?).map_err(domain_error)?;
    let e = EntryRow {
        id: new_id(),
        entry_date: o.date.clone(),
        kind: OPENING_BALANCE.into(),
        description: String::new(),
        memo: String::new(),
        payer_member_id: None,
        attributed_member_id: None,
        deleted: false,
        recurring_rule_id: None,
        recurring_date: None,
        import_batch_id: None,
    };
    let postings: Vec<PostingRow> = entry
        .postings()
        .iter()
        .map(|p| posting_row(new_id(), &e.id, p, LegStatus::Cleared))
        .collect();
    w.insert_entry(&e, &postings, row.log_visibility())?;
    Ok(())
}

fn save_opening(
    w: &Write<'_>,
    row: &AccountRow,
    stored: Option<StoredOpening>,
    opening: Option<&Opening>,
) -> Result<(), ApiError> {
    match (stored, opening) {
        (None, None) => Ok(()),
        (None, Some(o)) => insert_opening(w, row, o),
        (Some(s), Some(o)) => rewrite_opening(w, row, s, o),
        (Some(s), None) => remove_opening(w, row, s),
    }
}

/// Rewrites the stored entry in place as `o`, keeping its posting ids, and makes it live.
fn rewrite_opening(
    w: &Write<'_>,
    row: &AccountRow,
    s: StoredOpening,
    o: &Opening,
) -> Result<(), ApiError> {
    let legs = s.legs()?;
    let plan = plan_update(&legs, &opening_tx(row, o), &context(row)?).map_err(opening_error)?;
    let vis = row.log_visibility();
    w.update_entry(
        &EntryRow {
            entry_date: o.date.clone(),
            deleted: false,
            ..s.entry.clone()
        },
        vis,
    )?;
    for leg in [plan.account_leg, plan.counter_leg] {
        let status = legs
            .iter()
            .find(|l| l.id == leg.id)
            .and_then(|l| l.status)
            .unwrap_or(LegStatus::Cleared);
        w.update_posting(&posting_row(leg.id, &s.entry.id, &leg.posting, status), vis)?;
    }
    Ok(())
}

/// Soft-deletes the entry and its postings (moving their currency with the account's, so a
/// later restore stays valid).
fn remove_opening(w: &Write<'_>, row: &AccountRow, s: StoredOpening) -> Result<(), ApiError> {
    if !s.entry.deleted {
        ensure_unlocked(&s.legs()?).map_err(domain_error)?;
    }
    let vis = row.log_visibility();
    w.update_entry(
        &EntryRow {
            deleted: true,
            ..s.entry.clone()
        },
        vis,
    )?;
    for p in &s.postings {
        w.update_posting(
            &PostingRow {
                deleted: true,
                currency_code: row.currency_code.clone(),
                ..p.clone()
            },
            vis,
        )?;
    }
    Ok(())
}

impl App {
    /// A named owner is a member of the household (DEC-201 Q4).
    fn check_owner(&self, input: &AccountInput) -> Result<(), ApiError> {
        match &input.owner_member_id {
            Some(id)
                if check_id(id).is_err() || !self.store.members()?.iter().any(|m| &m.id == id) =>
            {
                Err(field_error(
                    ErrorCode::Validation,
                    "ownerMemberId",
                    FieldReason::Unknown,
                    "no such member",
                ))
            }
            _ => Ok(()),
        }
    }

    /// Whether a live shared expense or settlement has a leg on the account: either one's
    /// payer is the account's owner.
    fn has_member_bound_legs(&self, id: &str) -> Result<bool, ApiError> {
        let mut shared: Vec<String> = self
            .store
            .entry_shares()?
            .into_iter()
            .map(|s| s.entry_id)
            .chain(
                self.store
                    .live_entries_of_kind(SETTLEMENT)?
                    .into_iter()
                    .map(|e| e.id),
            )
            .collect();
        shared.sort();
        shared.dedup();
        Ok(self
            .store
            .postings_of(&shared)?
            .iter()
            .any(|p| !p.deleted && p.account_id.as_deref() == Some(id)))
    }
}
