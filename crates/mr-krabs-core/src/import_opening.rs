//! What a workbook does to the opening balances (DEC-503 Q8, X-503): its movements come out of the
//! opening balance of each account that receives them, so that today's balance stays the same. The
//! other account of a transfer receives its side too (N-565).

use std::collections::{BTreeMap, HashSet};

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
        let ids: HashSet<&str> = rows.iter().map(|s| s.row.id.as_str()).collect();
        for shown in rows {
            let Some((date, amount)) = shown.movement()? else {
                continue;
            };
            if let Some(account) = context.places.account_of(shown.row) {
                movements.entry(account).or_default().push((date, amount));
            }
            if let Some(other) = self.unseen_side(shown, &ids)? {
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

    /// The other account of a transfer, unless a row brings that side: one of these, or one of a
    /// statement, whose account is the bank's to say. Another workbook would find it recorded, and
    /// leave its opening balance as it is.
    fn unseen_side<'a>(
        &self,
        shown: &Shown<'a>,
        ids: &HashSet<&str>,
    ) -> Result<Option<&'a str>, ApiError> {
        let outcome = &shown.row.outcome;
        let other = outcome.transfer_account_id.as_deref();
        let other = other.filter(|_| shown.decision == ImportDecision::Transfer);
        let (Some(_), Some(pair)) = (other, outcome.paired_row_id.as_deref()) else {
            return Ok(other);
        };
        if ids.contains(pair) {
            return Ok(None);
        }
        let batch = match self.store.review_row(pair)? {
            Some(row) => self.store.import_batch(&row.batch_id)?,
            None => None,
        };
        let is_of_statement = batch.is_some_and(|b| b.workbook_year.is_none());
        Ok(other.filter(|_| !is_of_statement))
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
