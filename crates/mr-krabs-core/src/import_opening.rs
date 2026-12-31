//! What a workbook does to the opening balances (DEC-503 Q8, X-503): its movements come out of the
//! opening balance of each account that receives them, so that today's balance stays the same. The
//! other account of a transfer receives its side too (N-565).

use std::collections::{BTreeMap, HashMap, HashSet};

use mrk_domain::recurring::Date;
use mrk_domain::{OpeningBalance, opening_after};
use mrk_money::Money;

use crate::api::{ImportBalanceDto, ImportDecision, MoneyDto};
use crate::import_review_read::{Context, Shown};
use crate::support::currency_code;
use crate::{ApiError, App};

/// Of an account that receives rows.
pub(crate) struct OpeningChange {
    pub account_id: String,
    before: Option<OpeningBalance>,
    after: OpeningBalance,
}

impl OpeningChange {
    /// Whether anything changes: rows that add up to nothing leave no opening balance.
    pub(crate) fn is_one(&self) -> bool {
        match self.before {
            None => !self.after.amount.is_zero(),
            Some(before) => before != self.after,
        }
    }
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
    /// left out.
    pub(crate) fn opening_changes(
        &self,
        context: &Context,
        rows: &[Shown<'_>],
    ) -> Result<Vec<OpeningChange>, ApiError> {
        let mut movements: BTreeMap<&str, Vec<(Date, Money)>> = BTreeMap::new();
        let dates: HashMap<&str, &str> = rows
            .iter()
            .filter_map(|s| Some((s.row.id.as_str(), s.row.txn_date.as_deref()?)))
            .collect();
        let brought = self.sides_in_statements(rows)?;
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
            if let Some(account) = context.places.account_of(shown.row) {
                movements.entry(account).or_default().push((date, amount));
            }
            if let Some(other) = other.filter(|_| !brought.contains(&shown.row.id)) {
                let amount = amount.checked_neg().map_err(ApiError::internal)?;
                movements.entry(other).or_default().push((date, amount));
            }
        }
        let mut changes = Vec::new();
        for (account_id, movements) in movements {
            let before = self.opening_of(account_id)?;
            if let Ok(Some(after)) = opening_after(before, &movements) {
                changes.push(OpeningChange {
                    account_id: account_id.to_owned(),
                    before,
                    after,
                });
            }
        }
        Ok(changes)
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
        context: &Context,
        rows: &[Shown<'_>],
    ) -> Result<Vec<ImportBalanceDto>, ApiError> {
        let changes = self.opening_changes(context, rows)?;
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
