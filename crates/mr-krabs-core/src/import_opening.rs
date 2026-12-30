//! What a workbook does to the opening balances (DEC-503 Q8, X-503): its movements come out of the
//! opening balance of each account that receives them, so that today's balance stays the same.

use std::collections::BTreeMap;

use mrk_domain::recurring::Date;
use mrk_domain::{OpeningBalance, opening_after};
use mrk_money::Money;
use mrk_store::ImportBatchRow;

use crate::api::{ImportBalanceDto, ImportDecision, MoneyDto};
use crate::import_review_read::{Context, Shown, show_all};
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
        use ImportDecision as D;
        let is_added = match self.decision {
            D::Pending | D::Create | D::Transfer | D::Convert => true,
            // The workbook has no cuotas: these are already counted.
            D::InstallmentPurchase | D::InstallmentRest => false,
            D::Skip | D::Merge | D::InstallmentKnown | D::InOpeningBalance => false,
        };
        let (Some(date), Some(minor)) = (&self.row.txn_date, self.row.amount_minor) else {
            return Ok(None);
        };
        if !is_added {
            return Ok(None);
        }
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
        for shown in rows {
            if let Some(account) = context.places.account_of(shown.row)
                && let Some(movement) = shown.movement()?
            {
                movements.entry(account).or_default().push(movement);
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

    /// What the page of a workbook shows, before its review is opened too.
    pub(crate) fn balance_dtos(
        &self,
        batch: &ImportBatchRow,
    ) -> Result<Vec<ImportBalanceDto>, ApiError> {
        let (rows, context) = self.imported_rows(batch)?;
        let changes = self.opening_changes(&context, &show_all(&rows, &context)?)?;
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
