//! The review of a file (docs/03 "import_batch", "import_row"): kept on this Mac only, so nothing
//! here enters the change log. Commit logs the batch whole (docs/05, N-500).
//!
//! No `Debug` on the rows: they hold the text of a file (DEC-504).

use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, Write};

/// An import. The fields of a Commit are zero or `None` until there is one.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ImportBatchRow {
    pub id: String,
    /// The statement's account, or the workbook's default one.
    pub account_id: Option<String>,
    pub profile_id: Option<String>,
    pub file_name: String,
    pub file_sha256: String,
    /// `mapping`, `workbook`, `builtin` or `ai`.
    pub extractor: String,
    /// `staged`, `committed`, `discarded` or `reverted`.
    pub status: String,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// In the account's currency.
    pub closing_minor: Option<i64>,
    pub created_at: String,
    pub committed_at: Option<String>,
    pub reverted_at: Option<String>,
    pub created_count: i64,
    pub merged_count: i64,
    pub skipped_count: i64,
    pub budget_count: i64,
    /// This Mac made it.
    pub is_local: bool,
    pub workbook_year: Option<i64>,
    pub is_prepared: bool,
    /// The user changed something in the review.
    pub has_choices: bool,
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
    /// `YYYY-MM`, as the user typed it.
    pub first_due_month: Option<String>,
    pub issues_json: String,
    /// The reader took it for no movement (DEC-519): it isn't matched unless the user decides so.
    pub is_set_aside: bool,
    pub outcome: ImportOutcome,
}

/// What Commit would do with a row, and why.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    /// Recognises the line when it is imported again; `None` while it can't be read.
    pub line_key: Option<String>,
    /// `imported` or `skipped`, by an earlier import.
    pub seen_before: Option<String>,
    pub decision: String,
    pub pending_reason: Option<String>,
    /// `auto` or `user`; `None` while it is pending.
    pub decided_by: Option<String>,
    pub matched_entry_id: Option<String>,
    pub transfer_account_id: Option<String>,
    pub paired_row_id: Option<String>,
    pub installment_id: Option<String>,
    pub recurring_rule_id: Option<String>,
}

/// Something a row under review may already be. Only its kind's link is set.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportCandidateRow {
    pub row_id: String,
    /// Best first.
    pub position: i64,
    pub kind: String,
    pub entry_id: Option<String>,
    pub staged_row_id: Option<String>,
    pub installment_id: Option<String>,
    pub recurring_rule_id: Option<String>,
    pub occurrence_date: Option<String>,
    pub score: Option<u8>,
    pub not_convertible_reason: Option<String>,
    pub taken_by_row_id: Option<String>,
    pub is_used_by_earlier: bool,
}

const BATCH_COLS: &str = "b.id, b.account_id, b.profile_id, b.file_name, b.file_sha256, b.status, \
                          b.statement_period_start, b.statement_period_end, \
                          b.statement_closing_minor, b.created_at, b.committed_at, b.reverted_at, \
                          b.created_count, b.merged_count, b.skipped_count, b.budget_count, \
                          l.batch_id IS NOT NULL, l.workbook_year, ifnull(l.is_prepared, 0), \
                          ifnull(l.has_choices, 0), b.extractor";
const BATCHES: &str = "import_batch b LEFT JOIN import_batch_local l ON l.batch_id = b.id";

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
        committed_at: r.get(10)?,
        reverted_at: r.get(11)?,
        created_count: r.get(12)?,
        merged_count: r.get(13)?,
        skipped_count: r.get(14)?,
        budget_count: r.get(15)?,
        is_local: r.get(16)?,
        workbook_year: r.get(17)?,
        is_prepared: r.get(18)?,
        has_choices: r.get(19)?,
        extractor: r.get(20)?,
    })
}

const ROW_COLS: &str = "id, batch_id, row_no, source_category, txn_date, \
                        ifnull(description, ''), amount_minor, ifnull(currency_code, ''), \
                        category_id, category_source, rule_id, memo, status, installment_no, \
                        installment_total, issues_json, is_set_aside, line_key, seen_before, \
                        decision, pending_reason, decided_by, matched_entry_id, \
                        transfer_account_id, paired_row_id, installment_id, recurring_rule_id, \
                        first_due_month";

fn row(r: &Row<'_>) -> rusqlite::Result<ImportRowRow> {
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
        first_due_month: r.get(27)?,
        issues_json: r.get(15)?,
        is_set_aside: r.get(16)?,
        outcome: ImportOutcome {
            line_key: r.get(17)?,
            seen_before: r.get(18)?,
            decision: r.get(19)?,
            pending_reason: r.get(20)?,
            decided_by: r.get(21)?,
            matched_entry_id: r.get(22)?,
            transfer_account_id: r.get(23)?,
            paired_row_id: r.get(24)?,
            installment_id: r.get(25)?,
            recurring_rule_id: r.get(26)?,
        },
    })
}

impl Store {
    pub fn import_batch(&self, id: &str) -> Result<Option<ImportBatchRow>> {
        let sql = format!("SELECT {BATCH_COLS} FROM {BATCHES} WHERE b.id = ?1 AND b.deleted = 0");
        Ok(self.conn.query_row(&sql, [id], batch).optional()?)
    }

    /// Every open review of this Mac.
    pub fn open_import_batches(&self) -> Result<Vec<ImportBatchRow>> {
        let mut batches = self.import_batches()?;
        batches.retain(|b| b.status == "staged" && b.is_local);
        Ok(batches)
    }

    /// The months that committed workbooks brought (`YYYY-MM`).
    pub fn imported_workbook_months(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT m.period FROM import_month m JOIN import_batch b ON b.id = m.batch_id \
             WHERE b.status = 'committed' AND b.deleted = 0 AND m.is_included = 1 ORDER BY m.period",
        )?;
        let months = stmt.query_map([], |r| r.get(0))?;
        Ok(months.collect::<std::result::Result<_, _>>()?)
    }

    /// Every import, newest first.
    pub fn import_batches(&self) -> Result<Vec<ImportBatchRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {BATCH_COLS} FROM {BATCHES} WHERE b.deleted = 0 \
             ORDER BY b.created_at DESC, b.id DESC"
        ))?;
        let rows = stmt
            .query_map([], batch)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Every row of a review, in the file's order.
    pub fn import_rows(&self, batch_id: &str) -> Result<Vec<ImportRowRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLS} FROM import_row WHERE batch_id = ?1 ORDER BY row_no"
        ))?;
        let rows = stmt
            .query_map([batch_id], row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    pub fn import_rows_of(&self, ids: &[String]) -> Result<Vec<ImportRowRow>> {
        let sql = format!("SELECT {ROW_COLS} FROM import_row WHERE id IN ({{ids}}) ORDER BY id");
        self.rows_by_ids(&sql, ids, row)
    }

    /// The candidates of these rows, by row and best first.
    pub fn import_candidates(&self, row_ids: &[String]) -> Result<Vec<ImportCandidateRow>> {
        self.rows_by_ids(
            "SELECT row_id, position, kind, entry_id, staged_row_id, installment_id, \
                    recurring_rule_id, occurrence_date, score, not_convertible_reason, \
                    taken_by_row_id, is_used_by_earlier \
             FROM import_row_candidate WHERE row_id IN ({ids}) ORDER BY row_id, position",
            row_ids,
            |r| {
                Ok(ImportCandidateRow {
                    row_id: r.get(0)?,
                    position: r.get(1)?,
                    kind: r.get(2)?,
                    entry_id: r.get(3)?,
                    staged_row_id: r.get(4)?,
                    installment_id: r.get(5)?,
                    recurring_rule_id: r.get(6)?,
                    occurrence_date: r.get(7)?,
                    score: r.get(8)?,
                    not_convertible_reason: r.get(9)?,
                    taken_by_row_id: r.get(10)?,
                    is_used_by_earlier: r.get(11)?,
                })
            },
        )
    }
}

impl Write<'_> {
    /// Opens the review of a statement. Local-only: not logged.
    pub fn insert_import_batch(&self, b: &ImportBatchRow) -> Result<()> {
        self.tx().execute(
            "INSERT INTO import_batch (id, account_id, profile_id, file_name, file_sha256, \
                 extractor, status, statement_period_start, statement_period_end, \
                 statement_closing_minor, created_at, hlc, hlc_device) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, '')",
            params![
                b.id,
                b.account_id,
                b.profile_id,
                b.file_name,
                b.file_sha256,
                b.extractor,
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

    /// Moves a review to another account, with none of the user's choices. Its rows are reset
    /// apart. Local-only: not logged.
    pub fn move_import_batch(&self, id: &str, account_id: &str) -> Result<()> {
        let tx = self.tx();
        tx.execute(
            "UPDATE import_batch SET account_id = ?2 WHERE id = ?1",
            [id, account_id],
        )?;
        tx.execute(
            "UPDATE import_batch_local SET has_choices = 0 WHERE batch_id = ?1",
            [id],
        )?;
        tx.execute(
            "DELETE FROM import_row_share WHERE row_id IN (SELECT id FROM import_row WHERE batch_id = ?1)",
            [id],
        )?;
        tx.execute("DELETE FROM import_name WHERE batch_id = ?1", [id])?;
        Ok(())
    }

    /// Writes what preparing a row decides, and drops what the user entered in it. Local-only:
    /// not logged.
    pub fn reset_import_row(&self, r: &ImportRowRow) -> Result<()> {
        self.tx()
            .prepare_cached(
                "UPDATE import_row SET category_id = ?2, category_source = ?3, rule_id = ?4, \
                     memo = ?5, status = ?6, edited_description = NULL, first_due_month = NULL, \
                     cash_price_minor = NULL, interest_category_id = NULL, share_mode = NULL, \
                     is_share_edited = 0 WHERE id = ?1",
            )?
            .execute(params![
                r.id,
                r.category_id,
                r.category_source,
                r.rule_id,
                r.memo,
                r.status
            ])?;
        self.update_import_outcome(&r.id, &r.outcome)
    }

    /// Deletes a review and everything it holds. A row of another review that was the other side
    /// of one of its transfers is left undecided. Match the open reviews again after this.
    /// Local-only: not logged.
    pub fn delete_import_review(&self, id: &str) -> Result<()> {
        const ROWS: &str = "(SELECT id FROM import_row WHERE batch_id = ?1)";
        for sql in [
            format!(
                "UPDATE import_row SET decision = 'pending', decided_by = NULL, \
                     transfer_account_id = NULL, paired_row_id = NULL WHERE paired_row_id IN {ROWS}"
            ),
            format!(
                "DELETE FROM import_row_candidate WHERE row_id IN {ROWS} OR staged_row_id IN {ROWS} \
                     OR taken_by_row_id IN {ROWS}"
            ),
            format!("DELETE FROM import_row_share WHERE row_id IN {ROWS}"),
        ] {
            self.tx().execute(&sql, [id])?;
        }
        for table in [
            "import_row",
            "import_name",
            "import_label",
            "import_month",
            "import_budget_row",
            "import_batch_local",
        ] {
            let sql = format!("DELETE FROM {table} WHERE batch_id = ?1");
            self.tx().execute(&sql, [id])?;
        }
        self.tx()
            .execute("DELETE FROM import_batch WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Rows nothing has matched yet: of `outcome`, only the decision is written. Local-only: not
    /// logged.
    pub fn insert_import_rows(&self, rows: &[ImportRowRow]) -> Result<()> {
        let mut stmt = self.tx().prepare(
            "INSERT INTO import_row (id, batch_id, row_no, source_category, txn_date, description, \
                 amount_minor, currency_code, category_id, category_source, rule_id, memo, status, \
                 installment_no, installment_total, issues_json, is_set_aside, decision, \
                 decided_by) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
                 ?18, ?19)",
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
                r.issues_json,
                r.is_set_aside,
                r.outcome.decision,
                r.outcome.decided_by
            ])?;
        }
        Ok(())
    }

    /// Local-only: not logged.
    pub fn update_import_outcome(&self, row_id: &str, o: &ImportOutcome) -> Result<()> {
        self.tx()
            .prepare_cached(
                "UPDATE import_row SET line_key = ?2, seen_before = ?3, decision = ?4, \
                     pending_reason = ?5, decided_by = ?6, matched_entry_id = ?7, \
                     transfer_account_id = ?8, paired_row_id = ?9, installment_id = ?10, \
                     recurring_rule_id = ?11 WHERE id = ?1",
            )?
            .execute(params![
                row_id,
                o.line_key,
                o.seen_before,
                o.decision,
                o.pending_reason,
                o.decided_by,
                o.matched_entry_id,
                o.transfer_account_id,
                o.paired_row_id,
                o.installment_id,
                o.recurring_rule_id
            ])?;
        Ok(())
    }

    /// Puts `candidates` in the place of the row's. Local-only: not logged.
    pub fn set_import_candidates(
        &self,
        row_id: &str,
        candidates: &[ImportCandidateRow],
    ) -> Result<()> {
        self.tx()
            .prepare_cached("DELETE FROM import_row_candidate WHERE row_id = ?1")?
            .execute([row_id])?;
        let mut stmt = self.tx().prepare_cached(
            "INSERT INTO import_row_candidate (row_id, position, kind, entry_id, staged_row_id, \
                 installment_id, recurring_rule_id, occurrence_date, score, \
                 not_convertible_reason, taken_by_row_id, is_used_by_earlier) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        for c in candidates {
            stmt.execute(params![
                c.row_id,
                c.position,
                c.kind,
                c.entry_id,
                c.staged_row_id,
                c.installment_id,
                c.recurring_rule_id,
                c.occurrence_date,
                c.score,
                c.not_convertible_reason,
                c.taken_by_row_id,
                c.is_used_by_earlier
            ])?;
        }
        Ok(())
    }
}
