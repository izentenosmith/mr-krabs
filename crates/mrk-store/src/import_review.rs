//! The review of a file (docs/03 "import_batch", "import_row"): kept on this Mac only, so nothing
//! here enters the change log. Commit logs the batch whole (docs/05, N-500).
//!
//! No `Debug` on the rows: they hold the text of a file (DEC-504).

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, Row, params, params_from_iter};

use crate::entries::IDS_PER_STATEMENT;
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
    /// This Mac made it.
    pub is_local: bool,
    pub workbook_year: Option<i64>,
    pub is_prepared: bool,
    /// The user changed something in the review.
    pub has_choices: bool,
    /// How its purchases arrived shared, as JSON (DEC-550).
    pub arrived_split_json: Option<String>,
    /// A PDF's own sums beside those of its rows, as JSON; `None` for another file, or a
    /// review from before they were kept.
    pub checks_json: Option<String>,
    /// The rows of a workbook that only add others up, which were not read (DEC-571).
    pub sums_left_out: Option<i64>,
}

/// A line of a file under review.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportRowRow {
    pub id: String,
    pub batch_id: String,
    /// The line of the file.
    pub row_no: i64,
    /// The file's category name, or the name of a workbook's label.
    pub source_category: Option<String>,
    /// Of a workbook's label; `None` also when it has none.
    pub sheet_part: Option<String>,
    /// What a workbook says of the row besides its cells, as JSON.
    pub raw_json: Option<String>,
    /// Its own, in a workbook; `None` = its label's, else the batch's.
    pub account_id: Option<String>,
    pub txn_date: Option<String>,
    pub description: String,
    /// The user's.
    pub edited_description: Option<String>,
    /// As it counts: with the sign turned when `is_flipped`.
    pub amount_minor: Option<i64>,
    pub is_flipped: bool,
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
    /// Only what the user typed.
    pub cash_price_minor: Option<i64>,
    pub interest_category_id: Option<String>,
    /// `equal`, `percent` or `fixed`, of the split the user set. Its parts are apart
    /// ([`Store::import_row_shares`]).
    pub share_mode: Option<String>,
    /// The user set the split, or removed it when there is no `share_mode`.
    pub is_share_edited: bool,
    /// What it took from the recurring item it pays (N-549).
    pub item_json: Option<String>,
    pub issues_json: String,
    /// It arrived omitted as no movement (DEC-519, DEC-553): it isn't matched unless the user
    /// decides so.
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
    /// `auto` or `user`; `None` while it is pending, unless the user brought back a line that the
    /// app left out: then it is `user`, and the app doesn't leave it out again.
    pub decided_by: Option<String>,
    pub matched_entry_id: Option<String>,
    pub transfer_account_id: Option<String>,
    pub paired_row_id: Option<String>,
    pub installment_id: Option<String>,
    pub recurring_rule_id: Option<String>,
}

/// One person's part of the split the user gave a row; only one of the three says who.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportRowShareRow {
    pub row_id: String,
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    pub new_participant_name: Option<String>,
    /// As typed.
    pub value: Option<String>,
}

/// What a review takes one of the file's category names to mean.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportNameRow {
    /// Normalized.
    pub name_key: String,
    /// `charges`, `credits` or `both`, which never lives beside the others.
    pub applies_to: String,
    pub category_id: String,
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
                          b.created_count, b.merged_count, b.skipped_count, \
                          l.batch_id IS NOT NULL, l.workbook_year, ifnull(l.is_prepared, 0), \
                          ifnull(l.has_choices, 0), l.arrived_split_json, \
                          b.extractor, l.checks_json, l.sums_left_out";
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
        is_local: r.get(15)?,
        workbook_year: r.get(16)?,
        is_prepared: r.get(17)?,
        has_choices: r.get(18)?,
        arrived_split_json: r.get(19)?,
        extractor: r.get(20)?,
        checks_json: r.get(21)?,
        sums_left_out: r.get(22)?,
    })
}

const ROW_COLS: &str = "id, batch_id, row_no, source_category, txn_date, \
                        ifnull(description, ''), amount_minor, ifnull(currency_code, ''), \
                        category_id, category_source, rule_id, memo, status, installment_no, \
                        installment_total, issues_json, is_set_aside, line_key, seen_before, \
                        decision, pending_reason, decided_by, matched_entry_id, \
                        transfer_account_id, paired_row_id, installment_id, recurring_rule_id, \
                        first_due_month, edited_description, is_flipped, cash_price_minor, \
                        interest_category_id, share_mode, is_share_edited, item_json, \
                        sheet_part, raw_json, account_id";

/// Leaves undecided a row that lost the other side of its transfer. A line that the app would
/// leave out keeps being the user's, who brought it back (F19). Each use says which others wait
/// for the user (`'auto'`) and which the app may decide again.
const RELEASE: &str = "UPDATE import_row SET decision = 'pending', pending_reason = NULL, \
                           transfer_account_id = NULL, paired_row_id = NULL, \
                           decided_by = CASE WHEN is_set_aside = 1 OR seen_before = 'imported' \
                                             THEN 'user'";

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
        edited_description: r.get(28)?,
        is_flipped: r.get(29)?,
        cash_price_minor: r.get(30)?,
        interest_category_id: r.get(31)?,
        share_mode: r.get(32)?,
        is_share_edited: r.get(33)?,
        item_json: r.get(34)?,
        sheet_part: r.get(35)?,
        raw_json: r.get(36)?,
        account_id: r.get(37)?,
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

    /// The parts of every split the user set in a review, by row and in their order.
    pub fn import_row_shares(&self, batch_id: &str) -> Result<Vec<ImportRowShareRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.row_id, s.member_id, s.participant_id, s.new_participant_name, s.value \
             FROM import_row_share s JOIN import_row r ON r.id = s.row_id \
             WHERE r.batch_id = ?1 ORDER BY s.row_id, s.position",
        )?;
        let rows = stmt.query_map([batch_id], |r| {
            Ok(ImportRowShareRow {
                row_id: r.get(0)?,
                member_id: r.get(1)?,
                participant_id: r.get(2)?,
                new_participant_name: r.get(3)?,
                value: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The names that a review resolved.
    pub fn import_names(&self, batch_id: &str) -> Result<Vec<ImportNameRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_name_key, applies_to, category_id FROM import_name \
             WHERE batch_id = ?1 ORDER BY source_name_key, applies_to",
        )?;
        let rows = stmt.query_map([batch_id], |r| {
            Ok(ImportNameRow {
                name_key: r.get(0)?,
                applies_to: r.get(1)?,
                category_id: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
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

/// What a row refers to, apart from its outcome.
fn links_of(r: &ImportRowRow) -> [&Option<String>; 4] {
    [
        &r.category_id,
        &r.rule_id,
        &r.interest_category_id,
        &r.account_id,
    ]
}

impl Write<'_> {
    /// Opens the review of a file. Local-only: not logged.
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
            "INSERT INTO import_batch_local (batch_id, arrived_split_json, checks_json, \
                 workbook_year, sums_left_out) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                b.id,
                b.arrived_split_json,
                b.checks_json,
                b.workbook_year,
                b.sums_left_out
            ],
        )?;
        Ok(())
    }

    /// Moves a review to another account, with none of the user's choices, and leaves undecided
    /// the rows of other reviews that were the other side of one of its transfers. Its rows are
    /// written apart. Local-only: not logged.
    pub fn move_import_batch(
        &self,
        id: &str,
        account_id: &str,
        arrived_split_json: Option<&str>,
    ) -> Result<()> {
        self.release_pairs_of(id)?;
        for sql in [
            "UPDATE import_batch_local SET has_choices = 0 WHERE batch_id = ?1",
            "DELETE FROM import_row_candidate WHERE row_id IN \
                 (SELECT id FROM import_row WHERE batch_id = ?1)",
            "DELETE FROM import_row_share WHERE row_id IN \
                 (SELECT id FROM import_row WHERE batch_id = ?1)",
            "DELETE FROM import_name WHERE batch_id = ?1",
        ] {
            self.tx().execute(sql, [id])?;
        }
        self.tx().execute(
            "UPDATE import_batch SET account_id = ?2 WHERE id = ?1",
            [id, account_id],
        )?;
        self.tx().execute(
            "UPDATE import_batch_local SET arrived_split_json = ?2 WHERE batch_id = ?1",
            params![id, arrived_split_json],
        )?;
        Ok(())
    }

    fn release_pairs_of(&self, batch_id: &str) -> Result<()> {
        let sql = format!(
            "{RELEASE} WHEN decided_by = 'user' THEN 'auto' END \
             WHERE paired_row_id IN (SELECT id FROM import_row WHERE batch_id = ?1)"
        );
        self.tx().execute(&sql, [batch_id])?;
        Ok(())
    }

    /// Leaves undecided every row under review whose other side is no longer paired with it.
    /// Local-only: not logged.
    pub fn release_import_pairs(&self) -> Result<()> {
        let sql = format!(
            "{RELEASE} ELSE 'auto' END WHERE paired_row_id IS NOT NULL \
             AND batch_id IN (SELECT id FROM import_batch WHERE status = 'staged' AND deleted = 0) \
             AND NOT EXISTS (SELECT 1 FROM import_row o WHERE o.id = import_row.paired_row_id \
                             AND o.paired_row_id = import_row.id)"
        );
        self.tx().execute(&sql, [])?;
        Ok(())
    }

    /// The user changed something in the review. Local-only: not logged.
    pub fn mark_import_choices(&self, batch_id: &str) -> Result<()> {
        self.tx().execute(
            "UPDATE import_batch_local SET has_choices = 1 WHERE batch_id = ?1",
            [batch_id],
        )?;
        Ok(())
    }

    /// Nothing the user changed in the review is left. Local-only: not logged.
    pub fn clear_import_choices(&self, batch_id: &str) -> Result<()> {
        self.tx().execute(
            "UPDATE import_batch_local SET has_choices = 0 WHERE batch_id = ?1",
            [batch_id],
        )?;
        Ok(())
    }

    /// [`Write::update_import_rows`] of one.
    pub fn update_import_row(&self, r: &ImportRowRow) -> Result<()> {
        self.update_import_rows([(None, r)])
    }

    /// Writes everything of these rows that can change after they are read. Each comes with the row
    /// as it is stored, if the caller has it: an outcome or links that stay are not written again.
    /// Local-only: not logged.
    pub fn update_import_rows<'a>(
        &self,
        rows: impl IntoIterator<Item = (Option<&'a ImportRowRow>, &'a ImportRowRow)>,
    ) -> Result<()> {
        let mut linked: BTreeMap<_, Vec<&str>> = BTreeMap::new();
        for (stored, r) in rows {
            self.tx()
                .prepare_cached(
                    "UPDATE import_row SET category_source = ?2, memo = ?3, status = ?4, \
                         edited_description = ?5, first_due_month = ?6, cash_price_minor = ?7, \
                         share_mode = ?8, is_share_edited = ?9, txn_date = ?10, \
                         amount_minor = ?11, is_flipped = ?12, installment_no = ?13, \
                         installment_total = ?14, issues_json = ?15, item_json = ?16 \
                     WHERE id = ?1",
                )?
                .execute(params![
                    r.id,
                    r.category_source,
                    r.memo,
                    r.status,
                    r.edited_description,
                    r.first_due_month,
                    r.cash_price_minor,
                    r.share_mode,
                    r.is_share_edited,
                    r.txn_date,
                    r.amount_minor,
                    r.is_flipped,
                    r.installment_no,
                    r.installment_total,
                    r.issues_json,
                    r.item_json
                ])?;
            if stored.is_none_or(|s| s.outcome != r.outcome) {
                self.update_import_outcome(&r.id, &r.outcome)?;
            }
            if stored.is_none_or(|s| links_of(s) != links_of(r)) {
                linked.entry(links_of(r)).or_default().push(&r.id);
            }
        }
        // Apart, for the reason in `update_import_outcome`, and the rows with the same links
        // together: the copy is made once for each statement.
        for (links, ids) in &linked {
            for chunk in ids.chunks(IDS_PER_STATEMENT) {
                let marks: Vec<String> = (5..).take(chunk.len()).map(|i| format!("?{i}")).collect();
                let sql = format!(
                    "UPDATE import_row SET category_id = ?1, rule_id = ?2, \
                         interest_category_id = ?3, account_id = ?4 \
                     WHERE id IN ({}) AND (category_id, rule_id, interest_category_id, account_id) \
                         IS NOT (?1, ?2, ?3, ?4)",
                    marks.join(", ")
                );
                let links = links.iter().map(|link| link.as_deref());
                let ids = chunk.iter().map(|id| Some(*id));
                self.tx()
                    .prepare_cached(&sql)?
                    .execute(params_from_iter(links.chain(ids)))?;
            }
        }
        Ok(())
    }

    /// Local-only: not logged.
    pub fn set_import_row_item(&self, row_id: &str, item_json: Option<&str>) -> Result<()> {
        self.tx()
            .prepare_cached("UPDATE import_row SET item_json = ?2 WHERE id = ?1")?
            .execute(params![row_id, item_json])?;
        Ok(())
    }

    /// Puts `parts` in the place of the row's. Local-only: not logged.
    pub fn set_import_row_shares(&self, row_id: &str, parts: &[ImportRowShareRow]) -> Result<()> {
        self.tx()
            .prepare_cached("DELETE FROM import_row_share WHERE row_id = ?1")?
            .execute([row_id])?;
        let mut stmt = self.tx().prepare_cached(
            "INSERT INTO import_row_share (row_id, position, member_id, participant_id, \
                 new_participant_name, value) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (position, p) in (0_i64..).zip(parts) {
            stmt.execute(params![
                row_id,
                position,
                p.member_id,
                p.participant_id,
                p.new_participant_name,
                p.value
            ])?;
        }
        Ok(())
    }

    /// Puts `meanings` in the place of what the review took this name to mean. Local-only: not
    /// logged.
    pub fn set_import_name(
        &self,
        batch_id: &str,
        name_key: &str,
        meanings: &[ImportNameRow],
    ) -> Result<()> {
        self.tx().execute(
            "DELETE FROM import_name WHERE batch_id = ?1 AND source_name_key = ?2",
            [batch_id, name_key],
        )?;
        for m in meanings {
            self.tx().execute(
                "INSERT INTO import_name (batch_id, source_name_key, applies_to, category_id) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![batch_id, name_key, m.applies_to, m.category_id],
            )?;
        }
        Ok(())
    }

    /// Deletes a review and everything it holds. A row of another review that was the other side
    /// of one of its transfers is left undecided. Match the open reviews again after this.
    /// Local-only: not logged.
    pub fn delete_import_review(&self, id: &str) -> Result<()> {
        const ROWS: &str = "(SELECT id FROM import_row WHERE batch_id = ?1)";
        self.release_pairs_of(id)?;
        for sql in [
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
                 decided_by, share_mode, sheet_part, raw_json, account_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
                 ?18, ?19, ?20, ?21, ?22, ?23)",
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
                r.outcome.decided_by,
                r.share_mode,
                r.sheet_part,
                r.raw_json,
                r.account_id
            ])?;
        }
        Ok(())
    }

    /// Local-only: not logged.
    pub fn update_import_outcome(&self, row_id: &str, o: &ImportOutcome) -> Result<()> {
        // The links only when they change: setting a foreign key makes SQLite copy the pages it
        // touches to a temporary file, which took half the time of a review of 20,000 rows.
        let linked = self
            .tx()
            .prepare_cached(
                "UPDATE import_row SET line_key = ?2, seen_before = ?3, decision = ?4, \
                     pending_reason = ?5, decided_by = ?6, matched_entry_id = ?7, \
                     transfer_account_id = ?8, paired_row_id = ?9, installment_id = ?10, \
                     recurring_rule_id = ?11 \
                 WHERE id = ?1 AND (matched_entry_id, transfer_account_id, paired_row_id, \
                     installment_id, recurring_rule_id) IS NOT (?7, ?8, ?9, ?10, ?11)",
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
        if linked == 0 {
            self.tx()
                .prepare_cached(
                    "UPDATE import_row SET line_key = ?2, seen_before = ?3, decision = ?4, \
                         pending_reason = ?5, decided_by = ?6 WHERE id = ?1",
                )?
                .execute(params![
                    row_id,
                    o.line_key,
                    o.seen_before,
                    o.decision,
                    o.pending_reason,
                    o.decided_by
                ])?;
        }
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
