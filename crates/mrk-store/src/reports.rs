//! Read-only loaders for the M2 reports (DEC-31): plain `SELECT … WHERE` by date or period
//! range on indexed keys. Nothing is aggregated here (ADR-0002/0003); `mrk-domain` adds up.

use crate::categories::BudgetLineAmount;
use crate::entries::posting_row;
use crate::{PostingRow, Result, Store};

/// A live posting of a live entry, with its entry's date and kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatedPosting {
    pub posting: PostingRow,
    /// Civil `YYYY-MM-DD`.
    pub entry_date: String,
    /// `entry_kind` code (`regular`, `opening_balance`, …).
    pub entry_kind: String,
}

impl Store {
    /// Every live posting of every live entry dated `from..=to` (civil dates), by date, entry
    /// and posting id (`ix_entry_date`).
    pub fn postings_between(&self, from: &str, to: &str) -> Result<Vec<DatedPosting>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.entry_id, p.leg, p.account_id, p.category_id, p.amount_minor, \
                    p.currency_code, p.status, p.deleted, e.entry_date, e.kind \
             FROM journal_entry e JOIN posting p ON p.entry_id = e.id \
             WHERE e.deleted = 0 AND p.deleted = 0 \
               AND e.entry_date >= ?1 AND e.entry_date <= ?2 \
             ORDER BY e.entry_date, e.id, p.id",
        )?;
        let rows = stmt
            .query_map([from, to], |r| {
                Ok(DatedPosting {
                    posting: posting_row(r)?,
                    entry_date: r.get(9)?,
                    entry_kind: r.get(10)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Every live posting of the given live entries, by date, entry and posting id.
    pub fn postings_of_entries(&self, entry_ids: &[String]) -> Result<Vec<DatedPosting>> {
        if entry_ids.is_empty() {
            return Ok(Vec::new());
        }
        let marks = (1..=entry_ids.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT p.id, p.entry_id, p.leg, p.account_id, p.category_id, p.amount_minor, \
                    p.currency_code, p.status, p.deleted, e.entry_date, e.kind \
             FROM journal_entry e JOIN posting p ON p.entry_id = e.id \
             WHERE e.deleted = 0 AND p.deleted = 0 AND e.id IN ({marks}) \
             ORDER BY e.entry_date, e.id, p.id"
        ))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(entry_ids), |r| {
                Ok(DatedPosting {
                    posting: posting_row(r)?,
                    entry_date: r.get(9)?,
                    entry_kind: r.get(10)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Every live budget line whose period is `from..=to` (`YYYY-MM`), by period and id.
    pub fn budget_lines_between(&self, from: &str, to: &str) -> Result<Vec<BudgetLineAmount>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, category_id, period, scope, member_id, amount_minor, currency_code \
             FROM budget_line WHERE deleted = 0 AND period >= ?1 AND period <= ?2 \
             ORDER BY period, id",
        )?;
        let rows = stmt
            .query_map([from, to], |r| {
                Ok(BudgetLineAmount {
                    id: r.get(0)?,
                    category_id: r.get(1)?,
                    period: r.get(2)?,
                    scope: r.get(3)?,
                    member_id: r.get(4)?,
                    amount_minor: r.get(5)?,
                    currency_code: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }
}
