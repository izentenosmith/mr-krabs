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

/// A live share (`entry_share`) of a live entry: exactly one of `member_id` and
/// `participant_id` is set (schema CHECK).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryShareRow {
    pub id: String,
    pub entry_id: String,
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    pub amount_minor: i64,
    pub currency_code: String,
    /// The reimbursement that closed a friend's share (DEC-201 Q5).
    pub settled_entry_id: Option<String>,
}

const SHARE_COLS: &str = "s.id, s.entry_id, s.member_id, s.participant_id, s.amount_minor, \
     s.currency_code, s.settled_entry_id";

fn share_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EntryShareRow> {
    Ok(EntryShareRow {
        id: r.get(0)?,
        entry_id: r.get(1)?,
        member_id: r.get(2)?,
        participant_id: r.get(3)?,
        amount_minor: r.get(4)?,
        currency_code: r.get(5)?,
        settled_entry_id: r.get(6)?,
    })
}

impl Store {
    /// Every live share of every live entry, by entry and share id. Reports keep the ones of
    /// the entries they read (~5 000 entries a year: a full read is cheap).
    pub fn entry_shares(&self) -> Result<Vec<EntryShareRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SHARE_COLS} FROM entry_share s JOIN journal_entry e ON e.id = s.entry_id \
             WHERE s.deleted = 0 AND e.deleted = 0 \
             ORDER BY s.entry_id, s.id"
        ))?;
        let rows = stmt
            .query_map([], share_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The live shares of the given live entries, by entry and share id (`ix_entry_share_entry`):
    /// what a page of rows or one entry's detail reads, instead of every share (F25, DEC-236).
    /// The ids go in sorted chunks under SQLite's bound-parameter limit, like `postings_of`.
    pub fn entry_shares_of(&self, entry_ids: &[String]) -> Result<Vec<EntryShareRow>> {
        let mut ids: Vec<&String> = entry_ids.iter().collect();
        ids.sort();
        ids.dedup();
        let mut rows = Vec::new();
        for chunk in ids.chunks(crate::entries::IDS_PER_STATEMENT) {
            let marks: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
            let mut stmt = self.conn.prepare(&format!(
                "SELECT {SHARE_COLS} FROM entry_share s JOIN journal_entry e ON e.id = s.entry_id \
                 WHERE s.entry_id IN ({}) AND s.deleted = 0 AND e.deleted = 0 \
                 ORDER BY s.entry_id, s.id",
                marks.join(", ")
            ))?;
            for row in stmt.query_map(rusqlite::params_from_iter(chunk), share_row)? {
                rows.push(row?);
            }
        }
        Ok(rows)
    }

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
