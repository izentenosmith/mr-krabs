//! What matching an import reads besides the ledger (docs/06 "Matching"): the rows under review,
//! and what earlier imports did. Read only; `mrk-domain` compares.
//!
//! [`StagedLineRow`] and [`LabelRow`] have no `Debug`: they hold the text of a file (DEC-504).

use crate::{Result, Store};

/// A row under review that has a date, an amount and a currency.
#[derive(Clone)]
pub struct StagedLineRow {
    pub id: String,
    pub batch_id: String,
    pub row_no: i64,
    pub txn_date: String,
    pub description: String,
    pub amount_minor: i64,
    /// The user turned the file's sign.
    pub is_flipped: bool,
    pub currency_code: String,
    /// The row's own account.
    pub account_id: Option<String>,
    pub batch_account_id: Option<String>,
    /// With `sheet_part`, a workbook row's label.
    pub source_category: Option<String>,
    /// Every workbook row has one, empty if it doesn't say, and no other row does.
    pub sheet_part: Option<String>,
    pub category_id: Option<String>,
    pub category_source: Option<String>,
    pub installment_no: Option<i64>,
    pub installment_total: Option<i64>,
    pub decision: String,
    pub decided_by: Option<String>,
    pub matched_entry_id: Option<String>,
    pub paired_row_id: Option<String>,
    pub installment_id: Option<String>,
    pub recurring_rule_id: Option<String>,
}

/// What a workbook's label means, as far as matching needs it.
#[derive(Clone)]
pub struct LabelRow {
    pub batch_id: String,
    pub name_key: String,
    /// Empty when the sheet doesn't say it.
    pub sheet_part: String,
    /// `None` while the user must say it.
    pub kind: Option<String>,
    pub account_id: Option<String>,
}

/// A row of a committed import that was the same line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlierLineRow {
    pub line_key: String,
    pub decision: String,
    pub decided_by: Option<String>,
    /// The transaction it wrote or joined, while it is live.
    pub live_entry_id: Option<String>,
    /// The cuota it was recognised as is live, with its purchase.
    pub has_live_installment: bool,
}

/// A transaction that a line of a committed import wrote or joined, on that line's account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedSideRow {
    pub entry_id: String,
    pub is_workbook: bool,
    /// `None` when the row doesn't say.
    pub account_id: Option<String>,
    /// The line's own day, which Commit keeps.
    pub txn_date: Option<String>,
}

impl Store {
    /// The readable rows of every open review of this Mac, by batch and row number. Not those of
    /// a workbook that is still being prepared, nor of its months left out, nor what the reader
    /// set aside and the user didn't decide on.
    pub fn staged_lines(&self) -> Result<Vec<StagedLineRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.batch_id, r.row_no, r.txn_date, ifnull(r.description, ''), \
                    r.amount_minor, r.currency_code, r.account_id, b.account_id, \
                    r.source_category, \
                    CASE WHEN l.workbook_year IS NOT NULL THEN ifnull(r.sheet_part, '') END, \
                    r.category_id, r.category_source, \
                    r.installment_no, r.installment_total, r.decision, r.decided_by, \
                    r.matched_entry_id, r.paired_row_id, r.installment_id, r.recurring_rule_id, \
                    r.is_flipped \
             FROM import_batch b \
             JOIN import_batch_local l ON l.batch_id = b.id \
             JOIN import_row r ON r.batch_id = b.id \
             WHERE b.status = 'staged' AND b.deleted = 0 \
               AND (l.workbook_year IS NULL OR l.is_prepared = 1) \
               AND r.txn_date IS NOT NULL AND r.amount_minor IS NOT NULL \
               AND r.currency_code IS NOT NULL \
               AND (r.is_set_aside = 0 OR r.decided_by = 'user') \
               AND NOT EXISTS (SELECT 1 FROM import_month m WHERE m.batch_id = b.id \
                               AND m.period = \
                                   ifnull(json_extract(r.raw_json, '$.month'), \
                                          substr(r.txn_date, 1, 7)) \
                               AND m.is_included = 0) \
             ORDER BY r.batch_id, r.row_no",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(StagedLineRow {
                    id: r.get(0)?,
                    batch_id: r.get(1)?,
                    row_no: r.get(2)?,
                    txn_date: r.get(3)?,
                    description: r.get(4)?,
                    amount_minor: r.get(5)?,
                    currency_code: r.get(6)?,
                    account_id: r.get(7)?,
                    batch_account_id: r.get(8)?,
                    source_category: r.get(9)?,
                    sheet_part: r.get(10)?,
                    category_id: r.get(11)?,
                    category_source: r.get(12)?,
                    installment_no: r.get(13)?,
                    installment_total: r.get(14)?,
                    decision: r.get(15)?,
                    decided_by: r.get(16)?,
                    matched_entry_id: r.get(17)?,
                    paired_row_id: r.get(18)?,
                    installment_id: r.get(19)?,
                    recurring_rule_id: r.get(20)?,
                    is_flipped: r.get(21)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The labels of the open workbook reviews.
    pub fn staged_labels(&self) -> Result<Vec<LabelRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.batch_id, l.name_key, l.sheet_part, l.kind, l.account_id \
             FROM import_label l JOIN import_batch b ON b.id = l.batch_id \
             WHERE b.status = 'staged' AND b.deleted = 0",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(LabelRow {
                    batch_id: r.get(0)?,
                    name_key: r.get(1)?,
                    sheet_part: r.get(2)?,
                    kind: r.get(3)?,
                    account_id: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The rows of committed imports with one of these keys (`ix_import_row_line`). An undone
    /// import doesn't count.
    pub fn earlier_lines(&self, line_keys: &[String]) -> Result<Vec<EarlierLineRow>> {
        self.rows_by_ids(
            "SELECT r.line_key, r.decision, r.decided_by, \
                    (SELECT e.id FROM journal_entry e \
                     WHERE e.id = r.matched_entry_id AND e.deleted = 0), \
                    EXISTS (SELECT 1 FROM installment i \
                            JOIN installment_plan p ON p.id = i.plan_id AND p.deleted = 0 \
                            JOIN journal_entry e ON e.installment_plan_id = p.id AND e.deleted = 0 \
                            WHERE i.id = r.installment_id AND i.deleted = 0) \
             FROM import_row r JOIN import_batch b ON b.id = r.batch_id \
             WHERE r.line_key IN ({ids}) AND b.status = 'committed' AND b.deleted = 0 \
             ORDER BY r.line_key, r.id",
            line_keys,
            |r| {
                Ok(EarlierLineRow {
                    line_key: r.get(0)?,
                    decision: r.get(1)?,
                    decided_by: r.get(2)?,
                    live_entry_id: r.get(3)?,
                    has_live_installment: r.get(4)?,
                })
            },
        )
    }

    /// Which of these cuotas a line of a committed statement accounts for: it was recognised as
    /// the cuota (`ix_import_row_installment`), or it created the purchase, whose cuotas count
    /// from that line's (docs/06; `ix_import_row_matched`).
    pub fn used_installments(&self, installment_ids: &[String]) -> Result<Vec<String>> {
        self.rows_by_ids(
            "SELECT r.installment_id \
             FROM import_row r JOIN import_batch b ON b.id = r.batch_id \
             WHERE r.installment_id IN ({ids}) AND r.decision = 'installment_known' \
               AND b.status = 'committed' AND b.deleted = 0 \
             UNION \
             SELECT i.id FROM installment i \
             JOIN journal_entry e ON e.installment_plan_id = i.plan_id AND e.deleted = 0 \
             JOIN import_row r ON r.matched_entry_id = e.id \
               AND r.decision IN ('installment_purchase', 'installment_rest') \
             JOIN import_batch b ON b.id = r.batch_id \
             WHERE i.id IN ({ids}) AND i.number = 1 \
               AND b.status = 'committed' AND b.deleted = 0 \
             ORDER BY 1",
            installment_ids,
            |r| r.get(0),
        )
    }

    /// Which of these entries a committed import already wrote or joined
    /// (`ix_import_row_matched`). A workbook row's account may be its label's, which Commit
    /// deletes, so the batch's doesn't stand in for it.
    pub fn used_sides(&self, entry_ids: &[String]) -> Result<Vec<UsedSideRow>> {
        self.rows_by_ids(
            "SELECT DISTINCT r.matched_entry_id, l.workbook_year IS NOT NULL, \
                    CASE WHEN l.workbook_year IS NULL THEN ifnull(r.account_id, b.account_id) \
                         ELSE r.account_id END, \
                    r.txn_date \
             FROM import_row r JOIN import_batch b ON b.id = r.batch_id \
             LEFT JOIN import_batch_local l ON l.batch_id = b.id \
             WHERE r.matched_entry_id IN ({ids}) AND b.status = 'committed' AND b.deleted = 0 \
               AND r.decision NOT IN ('pending', 'skip') \
             ORDER BY r.matched_entry_id",
            entry_ids,
            |r| {
                Ok(UsedSideRow {
                    entry_id: r.get(0)?,
                    is_workbook: r.get(1)?,
                    account_id: r.get(2)?,
                    txn_date: r.get(3)?,
                })
            },
        )
    }
}
