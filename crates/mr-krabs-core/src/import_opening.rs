//! What a workbook does to the opening balances (DEC-503 Q8, X-503): its movements come out of the
//! opening balance of each account that receives them, so that today's balance stays the same. The
//! other account of a transfer receives its side too (N-565).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mrk_domain::recurring::Date;
use mrk_domain::{OpeningBalance, OpeningMove, opening_after, opening_without};
use mrk_money::{Money, is_within_limit};
use mrk_store::{ImportChangeRow, OpeningChangeRow};

use crate::api::{ImportBalanceDto, ImportDecision, MoneyDto};
use crate::import_commit::json;
use crate::import_match::stored_date;
use crate::import_review_read::{Context, Shown, accounts_written};
use crate::import_undo::{unknown_change, value};
use crate::support::currency_code;
use crate::{ApiError, App, ErrorCode};

/// Of an account that receives rows.
pub(crate) struct OpeningChange {
    pub account_id: String,
    before: Option<OpeningBalance>,
    pub after: OpeningBalance,
    /// The first movement that it receives.
    first: Date,
}

impl OpeningChange {
    /// Whether anything changes: rows that add up to nothing leave no opening balance.
    pub(crate) fn is_one(&self) -> bool {
        match self.before {
            None => !self.after.amount.is_zero(),
            Some(before) => before != self.after,
        }
    }

    /// What its undo needs, also when nothing changed: another import's undo asks for the first
    /// movement of those that stay (DEC-510). An amount of 0 is no opening balance.
    pub(crate) fn fields(&self) -> Result<Vec<(&'static str, String, String)>, ApiError> {
        let before = self.before.map(|b| (b.amount.minor, b.date.to_string()));
        let after = Some(self.after).filter(|after| !after.amount.is_zero());
        let after = after.map(|a| (a.amount.minor, a.date.to_string()));
        let minor = |of: &Option<(i64, String)>| json(of.as_ref().map_or(0, |(minor, _)| *minor));
        let date = |of: &Option<(i64, String)>| json(of.as_ref().map(|(_, date)| date));
        Ok(vec![
            (MINOR, minor(&before)?, minor(&after)?),
            (DATE, date(&before)?, date(&after)?),
            (FIRST, json(None::<String>)?, json(self.first.to_string())?),
        ])
    }
}

/// The `import_change` of an opening balance: its entity, and its fields.
pub(crate) const ACCOUNT: &str = "account";
const MINOR: &str = "opening_minor";
const DATE: &str = "opening_date";
const FIRST: &str = "first_movement";

/// What each account receives, by its id.
type Movements<'a> = BTreeMap<&'a str, Vec<(Date, Money)>>;

/// The opening balance of an account once an import is undone.
pub(crate) struct OpeningUndo {
    pub account_id: String,
    pub before: Option<OpeningBalance>,
    pub after: Option<OpeningBalance>,
}

impl Shown<'_> {
    /// What Commit would add to its account, as far as it is known: a row that still waits counts.
    fn movement(&self) -> Result<Option<(Date, Money)>, ApiError> {
        let minor = match self.decision {
            ImportDecision::Pending => self.row.amount_minor,
            _ => self.recorded_minor(),
        };
        // A row of 0 moves no date either.
        let (Some(date), Some(minor)) = (&self.row.txn_date, minor.filter(|m| *m != 0)) else {
            return Ok(None);
        };
        let amount = Money::new(minor, currency_code(&self.row.currency_code)?);
        Ok(Some((date.parse().map_err(ApiError::internal)?, amount)))
    }
}

impl App {
    /// One for each account that receives rows, by its id. One whose amounts are too large to add is
    /// left out, and so is one that this Mac doesn't have any more.
    pub(crate) fn opening_changes(
        &self,
        context: &Context,
        rows: &[Shown<'_>],
    ) -> Result<Vec<OpeningChange>, ApiError> {
        let mut changes = Vec::new();
        for (id, movements) in self.movements(context, rows)? {
            if self.store.account(id)?.is_some() {
                changes.extend(self.opening_change(id, &movements)?);
            }
        }
        Ok(changes)
    }

    /// The same, to be recorded: refused when an account's amounts are too large to add. Ask before
    /// anything is written, which changes what the other side of a transfer is.
    pub(crate) fn openings_to_record(
        &self,
        context: &Context,
        rows: &[Shown<'_>],
    ) -> Result<Vec<OpeningChange>, ApiError> {
        let movements = self.movements(context, rows)?;
        // Commit asks only of those whether this member may change them (DEC-589).
        debug_assert!(
            {
                let written = accounts_written(context, rows);
                movements.keys().all(|id| written.contains_key(id))
            },
            "an opening balance moves on an account that Commit didn't check"
        );
        let changes = movements.into_iter().map(|(id, movements)| {
            self.opening_change(id, &movements)?.ok_or_else(|| {
                let message = "an opening balance is out of range";
                ApiError::new(ErrorCode::Validation, message)
            })
        });
        changes.collect()
    }

    /// `None` when its amounts are too large to add, or add up to over the limit of one.
    fn opening_change(
        &self,
        account_id: &str,
        movements: &[(Date, Money)],
    ) -> Result<Option<OpeningChange>, ApiError> {
        let before = self.opening_of(account_id)?;
        let after = opening_after(before, movements).ok().flatten();
        let after = after.filter(|after| is_within_limit(after.amount.minor));
        let first = movements.iter().map(|(date, _)| *date).min();
        Ok(after.zip(first).map(|(after, first)| OpeningChange {
            account_id: account_id.to_owned(),
            before,
            after,
            first,
        }))
    }

    /// What each account receives, by its id.
    fn movements<'a>(
        &self,
        context: &'a Context,
        rows: &'a [Shown<'_>],
    ) -> Result<Movements<'a>, ApiError> {
        let mut movements = Movements::new();
        let dates: HashMap<&str, &str> = rows
            .iter()
            .filter_map(|s| Some((s.row.id.as_str(), s.row.txn_date.as_deref()?)))
            .collect();
        let brought = self.sides_in_statements(rows)?;
        let converted = self.days_of_converted(rows)?;
        for shown in rows {
            let Some((mut date, amount)) = shown.movement()? else {
                continue;
            };
            let outcome = &shown.row.outcome;
            let other = outcome.transfer_account_id.as_deref();
            let mut other = other.filter(|_| shown.decision == ImportDecision::Transfer);
            let pair = outcome.paired_row_id.as_deref().filter(|_| other.is_some());
            if let Some(of_pair) = pair.and_then(|id| dates.get(id)) {
                // Its other side is another of these rows, which counts itself. They are recorded as
                // one, on the day of either.
                date = date.min(of_pair.parse().map_err(ApiError::internal)?);
                other = None;
            }
            let entry = shown.row.outcome.matched_entry_id.as_ref();
            if let Some(recorded) = entry.and_then(|id| converted.get(id)) {
                // It keeps the day it was recorded with.
                date = *recorded;
            }
            if let Some(account) = context.places.account_of(shown.row) {
                movements.entry(account).or_default().push((date, amount));
            }
            if let Some(other) = other.filter(|_| !brought.contains(&shown.row.id)) {
                let amount = amount.checked_neg().map_err(ApiError::internal)?;
                movements.entry(other).or_default().push((date, amount));
            }
        }
        Ok(movements)
    }

    /// What undoing an import does to the opening balances it moved.
    pub(crate) fn opening_undos(
        &self,
        batch_id: &str,
        changes: &[ImportChangeRow],
    ) -> Result<Vec<OpeningUndo>, ApiError> {
        let ids: BTreeSet<String> = changes.iter().map(|c| c.entity_id.clone()).collect();
        let changes = self.store.opening_changes_of(&Vec::from_iter(ids))?;
        let mut undos = Vec::new();
        for of_account in changes.chunk_by(|a, b| a.account_id == b.account_id) {
            let (mut own, mut others) = (None, Vec::new());
            for of_import in of_account.chunk_by(|a, b| a.batch_id == b.batch_id) {
                let moved = self.opening_move(of_import)?;
                match of_import.iter().any(|c| c.batch_id == batch_id) {
                    true => own = Some(moved),
                    false => others.push(moved),
                }
            }
            let own = own.ok_or_else(unknown_change)?;
            let account_id = of_account.iter().map(|c| c.account_id.clone()).next();
            let account_id = account_id.unwrap_or_default();
            let before = self.opening_of(&account_id)?;
            undos.push(OpeningUndo {
                after: opening_without(before, &own, &others)
                    .map_err(|e| ApiError::new(ErrorCode::Validation, e.to_string()))?,
                account_id,
                before,
            });
        }
        Ok(undos)
    }

    fn opening_move(&self, fields: &[OpeningChangeRow]) -> Result<OpeningMove, ApiError> {
        let of = |field: &str| {
            let found = fields.iter().find(|c| c.field == field);
            found.ok_or_else(unknown_change)
        };
        let (minor, date, first) = (of(MINOR)?, of(DATE)?, of(FIRST)?);
        let account = self.store.account(&minor.account_id)?;
        let account = account.ok_or_else(unknown_change)?;
        let moved = value::<i64>(&minor.new_json)?.checked_sub(value(&minor.old_json)?);
        let moved = moved.ok_or_else(unknown_change)?;
        Ok(OpeningMove {
            moved: Money::new(moved, currency_code(&account.currency_code)?),
            date_before: value::<Option<String>>(&date.old_json)?
                .map(|date| stored_date(&date))
                .transpose()?,
            first: stored_date(&value::<String>(&first.new_json)?)?,
            recorded_at: minor.recorded_hlc,
            undone_at: minor.undone_hlc,
        })
    }

    /// The day of each recorded transaction that a row turns into a transfer.
    fn days_of_converted(&self, rows: &[Shown<'_>]) -> Result<HashMap<String, Date>, ApiError> {
        let converting = rows
            .iter()
            .filter(|s| s.decision == ImportDecision::Convert);
        let ids: Vec<String> = converting
            .filter_map(|s| s.row.outcome.matched_entry_id.clone())
            .collect();
        let entries = self.store.entries_of(&ids)?.into_iter();
        let days = entries.map(|e| Ok((e.id, stored_date(&e.entry_date)?)));
        days.collect()
    }

    /// The rows whose other side is a row of an open statement, which says so too. Another workbook
    /// would find the transfer recorded, and leave its opening balance as it is.
    fn sides_in_statements(&self, rows: &[Shown<'_>]) -> Result<HashSet<String>, ApiError> {
        let pairs = rows
            .iter()
            .filter_map(|s| s.row.outcome.paired_row_id.clone());
        let pairs: Vec<String> = pairs.collect();
        if pairs.is_empty() {
            return Ok(HashSet::new());
        }
        let open = self.store.open_import_batches()?.into_iter();
        let statements = open.filter(|b| b.workbook_year.is_none()).map(|b| b.id);
        let statements: HashSet<String> = statements.collect();
        let pairs = self.store.import_rows_of(&pairs)?.into_iter();
        let pairs = pairs.filter(|row| statements.contains(&row.batch_id));
        Ok(pairs.filter_map(|row| row.outcome.paired_row_id).collect())
    }

    /// What the page of a workbook shows, before its review is opened too.
    pub(crate) fn balance_dtos(
        &self,
        changes: Vec<OpeningChange>,
    ) -> Result<Vec<ImportBalanceDto>, ApiError> {
        let today = self.balances()?;
        let balances = changes.into_iter().map(|change| {
            let zero = Money::zero(change.after.amount.currency);
            let now = today.get(&change.account_id).copied().unwrap_or(zero);
            ImportBalanceDto {
                account_id: change.account_id,
                opening_before: change.before.map(|b| MoneyDto::from_money(b.amount)),
                opening_before_date: change.before.map(|b| b.date.to_string()),
                opening_after: MoneyDto::from_money(change.after.amount),
                opening_after_date: change.after.date.to_string(),
                today: MoneyDto::from_money(now),
            }
        });
        Ok(balances.collect())
    }
}
