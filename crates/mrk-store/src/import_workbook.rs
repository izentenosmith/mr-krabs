//! What the review of the household's workbook keeps besides its rows (docs/03 "import_label",
//! "import_month"): its labels and its months. On this Mac only, so nothing here enters the change
//! log.
//!
//! No `Debug` on a label: it holds the text of a file (DEC-504).

use rusqlite::params;

use crate::{Result, Store, Write};

/// What a workbook's label means.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportLabelRow {
    /// Its name, normalized.
    pub name_key: String,
    /// `income`, `expense` or `savings`; empty when the sheet doesn't say it.
    pub sheet_part: String,
    pub name: String,
    /// `expense`, `income` or `skip`; `None` while the user must say it.
    pub kind: Option<String>,
    pub category_id: Option<String>,
    /// `None` = the batch's.
    pub account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportMonthRow {
    /// `YYYY-MM`.
    pub period: String,
    pub is_included: bool,
    /// What its sheet adds up to; `None` when it doesn't say.
    pub sheet_total_minor: Option<i64>,
}

impl Store {
    /// The labels of a review, in the file's order. A statement has none.
    pub fn import_labels(&self, batch_id: &str) -> Result<Vec<ImportLabelRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT name_key, sheet_part, name, kind, category_id, account_id FROM import_label \
             WHERE batch_id = ?1 ORDER BY position, name_key, sheet_part",
        )?;
        let rows = stmt.query_map([batch_id], |r| {
            Ok(ImportLabelRow {
                name_key: r.get(0)?,
                sheet_part: r.get(1)?,
                name: r.get(2)?,
                kind: r.get(3)?,
                category_id: r.get(4)?,
                account_id: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn import_months(&self, batch_id: &str) -> Result<Vec<ImportMonthRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT period, is_included, sheet_total_minor FROM import_month \
             WHERE batch_id = ?1 ORDER BY period",
        )?;
        let rows = stmt.query_map([batch_id], |r| {
            Ok(ImportMonthRow {
                period: r.get(0)?,
                is_included: r.get(1)?,
                sheet_total_minor: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The day of each live transaction dated `from..=to`, opening balances apart
    /// (`ix_entry_date`).
    pub fn transaction_days(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT entry_date FROM journal_entry \
             WHERE deleted = 0 AND entry_date >= ?1 AND entry_date <= ?2 \
               AND kind <> 'opening_balance'",
        )?;
        let days = stmt.query_map([from, to], |r| r.get(0))?;
        Ok(days.collect::<std::result::Result<_, _>>()?)
    }

    /// Whether an open review of this Mac brings anything to the account: it is the review's, or one
    /// of its labels' or rows'.
    pub fn is_under_review(&self, account_id: &str) -> Result<bool> {
        let mut stmt = self.conn.prepare(
            "SELECT 1 FROM import_batch b JOIN import_batch_local l ON l.batch_id = b.id \
             WHERE b.status = 'staged' AND b.deleted = 0 AND (b.account_id = ?1 \
                 OR EXISTS (SELECT 1 FROM import_label x \
                            WHERE x.batch_id = b.id AND x.account_id = ?1) \
                 OR EXISTS (SELECT 1 FROM import_row r \
                            WHERE r.batch_id = b.id AND (r.account_id = ?1 \
                                OR l.workbook_year IS NOT NULL \
                                   AND r.transfer_account_id = ?1)))",
        )?;
        Ok(stmt.exists([account_id])?)
    }
}

impl Write<'_> {
    /// Local-only: not logged.
    pub fn insert_import_labels(&self, batch_id: &str, labels: &[ImportLabelRow]) -> Result<()> {
        let mut stmt = self.tx().prepare(
            "INSERT INTO import_label (batch_id, name_key, sheet_part, position, name, kind, \
                 category_id, account_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for (position, l) in (0_i64..).zip(labels) {
            stmt.execute(params![
                batch_id,
                l.name_key,
                l.sheet_part,
                position,
                l.name,
                l.kind,
                l.category_id,
                l.account_id
            ])?;
        }
        Ok(())
    }

    /// Writes what the user can change of a label. Local-only: not logged.
    pub fn update_import_label(&self, batch_id: &str, l: &ImportLabelRow) -> Result<()> {
        self.tx().execute(
            "UPDATE import_label SET kind = ?4, category_id = ?5, account_id = ?6, \
                 savings_account_id = NULL \
             WHERE batch_id = ?1 AND name_key = ?2 AND sheet_part = ?3",
            params![
                batch_id,
                l.name_key,
                l.sheet_part,
                l.kind,
                l.category_id,
                l.account_id
            ],
        )?;
        Ok(())
    }

    /// Writes the months of a review, in the place of those it had. Local-only: not logged.
    pub fn set_import_months(&self, batch_id: &str, months: &[ImportMonthRow]) -> Result<()> {
        self.tx()
            .execute("DELETE FROM import_month WHERE batch_id = ?1", [batch_id])?;
        let mut stmt = self.tx().prepare(
            "INSERT INTO import_month (batch_id, period, is_included, sheet_total_minor) \
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for m in months {
            stmt.execute(params![
                batch_id,
                m.period,
                m.is_included,
                m.sheet_total_minor
            ])?;
        }
        Ok(())
    }

    /// Opens or closes a workbook's review. Local-only: not logged.
    pub fn set_import_prepared(&self, batch_id: &str, is_prepared: bool) -> Result<()> {
        self.tx().execute(
            "UPDATE import_batch_local SET is_prepared = ?2 WHERE batch_id = ?1",
            params![batch_id, is_prepared],
        )?;
        Ok(())
    }

    /// The account of the rows and labels that have none of their own. Local-only: not logged.
    pub fn set_import_account(&self, batch_id: &str, account_id: &str) -> Result<()> {
        self.tx().execute(
            "UPDATE import_batch SET account_id = ?2 WHERE id = ?1",
            [batch_id, account_id],
        )?;
        Ok(())
    }
}
