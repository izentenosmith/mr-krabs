//! The review of a file (docs/03 "import_batch", "import_row"): kept on this Mac only, so nothing
//! here enters the change log. Commit logs the batch whole (docs/05, N-500).
//!
//! No `Debug` on the rows: they hold the text of a file (DEC-504).

use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, Write};

/// An import made on this Mac.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportBatchRow {
    pub id: String,
    /// The statement's account, or the workbook's default one.
    pub account_id: Option<String>,
    pub profile_id: Option<String>,
    pub file_name: String,
    pub file_sha256: String,
    /// `staged`, `committed`, `discarded` or `reverted`.
    pub status: String,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// In the account's currency.
    pub closing_minor: Option<i64>,
    pub created_at: String,
}

/// A line of a file under review.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportRowRow {
    pub id: String,
    pub batch_id: String,
    /// The line of the file.
    pub row_no: i64,
    /// The file's category name.
    pub source_category: Option<String>,
    pub txn_date: Option<String>,
    pub description: String,
    pub amount_minor: Option<i64>,
    pub currency_code: String,
    pub category_id: Option<String>,
    pub category_source: Option<String>,
    pub rule_id: Option<String>,
    /// `None` until a rule or the user sets it; `""` is one the user emptied.
    pub memo: Option<String>,
    /// `None` until a rule or the user sets it.
    pub status: Option<String>,
    pub installment_no: Option<i64>,
    pub installment_total: Option<i64>,
    pub decision: String,
    /// `auto` or `user`; `None` while it is pending.
    pub decided_by: Option<String>,
    pub issues_json: String,
}

const BATCH_COLS: &str = "b.id, b.account_id, b.profile_id, b.file_name, b.file_sha256, b.status, \
                          b.statement_period_start, b.statement_period_end, \
                          b.statement_closing_minor, b.created_at";

fn batch(r: &Row<'_>) -> rusqlite::Result<ImportBatchRow> {
    Ok(ImportBatchRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        profile_id: r.get(2)?,
        file_name: r.get(3)?,
        file_sha256: r.get(4)?,
        status: r.get(5)?,
        period_start: r.get(6)?,
        period_end: r.get(7)?,
        closing_minor: r.get(8)?,
        created_at: r.get(9)?,
    })
}

impl Store {
    pub fn import_batch(&self, id: &str) -> Result<Option<ImportBatchRow>> {
        let sql =
            format!("SELECT {BATCH_COLS} FROM import_batch b WHERE b.id = ?1 AND b.deleted = 0");
        Ok(self.conn.query_row(&sql, [id], batch).optional()?)
    }

    /// Every row of a review, in the file's order.
    pub fn import_rows(&self, batch_id: &str) -> Result<Vec<ImportRowRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, batch_id, row_no, source_category, txn_date, ifnull(description, ''), \
                    amount_minor, ifnull(currency_code, ''), category_id, category_source, \
                    rule_id, memo, status, installment_no, installment_total, decision, \
                    decided_by, issues_json \
             FROM import_row WHERE batch_id = ?1 ORDER BY row_no",
        )?;
        let rows = stmt
            .query_map([batch_id], |r| {
                Ok(ImportRowRow {
                    id: r.get(0)?,
                    batch_id: r.get(1)?,
                    row_no: r.get(2)?,
                    source_category: r.get(3)?,
                    txn_date: r.get(4)?,
                    description: r.get(5)?,
                    amount_minor: r.get(6)?,
                    currency_code: r.get(7)?,
                    category_id: r.get(8)?,
                    category_source: r.get(9)?,
                    rule_id: r.get(10)?,
                    memo: r.get(11)?,
                    status: r.get(12)?,
                    installment_no: r.get(13)?,
                    installment_total: r.get(14)?,
                    decision: r.get(15)?,
                    decided_by: r.get(16)?,
                    issues_json: r.get(17)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }
}

impl Write<'_> {
    /// Opens the review of a statement. Local-only: not logged.
    pub fn insert_import_batch(&self, b: &ImportBatchRow) -> Result<()> {
        self.tx().execute(
            "INSERT INTO import_batch (id, account_id, profile_id, file_name, file_sha256, \
                 extractor, status, statement_period_start, statement_period_end, \
                 statement_closing_minor, created_at, hlc, hlc_device) \
             VALUES (?1, ?2, ?3, ?4, ?5, 'mapping', ?6, ?7, ?8, ?9, ?10, 0, '')",
            params![
                b.id,
                b.account_id,
                b.profile_id,
                b.file_name,
                b.file_sha256,
                b.status,
                b.period_start,
                b.period_end,
                b.closing_minor,
                b.created_at
            ],
        )?;
        self.tx().execute(
            "INSERT INTO import_batch_local (batch_id) VALUES (?1)",
            [&b.id],
        )?;
        Ok(())
    }

    /// Local-only: not logged.
    pub fn insert_import_rows(&self, rows: &[ImportRowRow]) -> Result<()> {
        let mut stmt = self.tx().prepare(
            "INSERT INTO import_row (id, batch_id, row_no, source_category, txn_date, description, \
                 amount_minor, currency_code, category_id, category_source, rule_id, memo, status, \
                 installment_no, installment_total, decision, decided_by, issues_json) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
                 ?18)",
        )?;
        for r in rows {
            stmt.execute(params![
                r.id,
                r.batch_id,
                r.row_no,
                r.source_category,
                r.txn_date,
                r.description,
                r.amount_minor,
                r.currency_code,
                r.category_id,
                r.category_source,
                r.rule_id,
                r.memo,
                r.status,
                r.installment_no,
                r.installment_total,
                r.decision,
                r.decided_by,
                r.issues_json
            ])?;
        }
        Ok(())
    }
}
