//! What undoing an import reads and writes besides the ledger (REQ-513). What goes back, and what
//! stops it, is decided in `mr-krabs-core`.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, params};

use crate::entries::{ENTRY_COLS, POSTING_COLS, entry_row, posting_row};
use crate::{EntryRow, ImportChangeRow, PostingRow, Result, Store, StoreError, Visibility, Write};

/// When a row of a transaction was last written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryStampRow {
    pub entry_id: String,
    pub hlc: i64,
    /// The last import that changed the row, or its undo; 0 when none did.
    pub import_hlc: i64,
}

/// A line of an import that joined a transaction already there.
#[derive(Clone, PartialEq, Eq)]
pub struct LaterJoinRow {
    pub batch_id: String,
    pub file_name: String,
    pub entry_id: String,
}

/// A date of a recurring item that a transaction of an import paid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPayment {
    pub rule_id: String,
    pub date: String,
    /// When it did, the last time.
    pub hlc: i64,
}

/// One field of what a workbook's import did to an account's opening balance.
#[derive(Clone, PartialEq, Eq)]
pub struct OpeningChangeRow {
    pub batch_id: String,
    pub account_id: String,
    pub field: String,
    pub old_json: String,
    pub new_json: String,
    /// The stamps of the import's record: its first, and that of its undo.
    pub recorded_hlc: i64,
    pub undone_hlc: Option<i64>,
}

impl Store {
    /// The stamp of an import's record, once it was committed: what came later has a larger one.
    pub fn import_stamp(&self, batch_id: &str) -> Result<Option<i64>> {
        let sql = "SELECT committed_hlc FROM import_batch_local WHERE batch_id = ?1";
        let stamp = self.conn.query_row(sql, [batch_id], |r| r.get(0));
        Ok(stamp.optional()?.flatten())
    }

    /// What an import changed in rows that were there before, in order.
    pub fn import_changes(&self, batch_id: &str) -> Result<Vec<ImportChangeRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT unit, entity, entity_id, field, old_json, new_json \
             FROM import_change WHERE batch_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map([batch_id], |r| {
            Ok(ImportChangeRow {
                unit: r.get(0)?,
                entity: r.get(1)?,
                entity_id: r.get(2)?,
                field: r.get(3)?,
                old_json: r.get(4)?,
                new_json: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// What the imports of this Mac did to the opening balances of these accounts, those undone
    /// since too (X-510): by account and import, each one's fields in order.
    pub fn opening_changes_of(&self, account_ids: &[String]) -> Result<Vec<OpeningChangeRow>> {
        self.rows_by_ids(
            "SELECT c.batch_id, c.entity_id, c.field, c.old_json, c.new_json, \
                    (SELECT min(l.hlc) FROM change_log l \
                     WHERE l.entity = 'import_batch' AND l.entity_id = c.batch_id), \
                    CASE b.status WHEN 'reverted' THEN x.committed_hlc END \
             FROM import_change c JOIN import_batch b ON b.id = c.batch_id \
             JOIN import_batch_local x ON x.batch_id = b.id \
             WHERE c.entity = 'account' AND c.entity_id IN ({ids}) \
               AND b.status IN ('committed', 'reverted') \
             ORDER BY c.entity_id, c.batch_id, c.seq",
            account_ids,
            |r| {
                Ok(OpeningChangeRow {
                    batch_id: r.get(0)?,
                    account_id: r.get(1)?,
                    field: r.get(2)?,
                    old_json: r.get(3)?,
                    new_json: r.get(4)?,
                    recorded_hlc: r.get(5)?,
                    undone_hlc: r.get(6)?,
                })
            },
        )
    }

    /// The live transactions an import created, by id (`ix_entry_batch`).
    pub fn entries_of_import(&self, batch_id: &str) -> Result<Vec<EntryRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ENTRY_COLS} FROM journal_entry e \
             WHERE e.import_batch_id = ?1 AND e.deleted = 0 ORDER BY e.id"
        ))?;
        let rows = stmt.query_map([batch_id], entry_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn postings_by_id(&self, ids: &[String]) -> Result<Vec<PostingRow>> {
        let sql = format!("SELECT {POSTING_COLS} FROM posting WHERE id IN ({{ids}}) ORDER BY id");
        self.rows_by_ids(&sql, ids, posting_row)
    }

    /// The stamps of these transactions, their postings and their shares.
    pub fn entry_row_stamps(&self, entry_ids: &[String]) -> Result<Vec<EntryStampRow>> {
        const BY_IMPORT: &str = "SELECT ifnull(max(l.committed_hlc), 0) FROM import_change c \
                                 JOIN import_batch_local l ON l.batch_id = c.batch_id";
        self.rows_by_ids(
            &format!(
                "SELECT e.id, e.hlc, ({BY_IMPORT} \
                     WHERE c.entity = 'journal_entry' AND c.entity_id = e.id) \
                 FROM journal_entry e WHERE e.id IN ({{ids}}) \
                 UNION ALL \
                 SELECT p.entry_id, p.hlc, ({BY_IMPORT} \
                     WHERE c.entity = 'posting' AND c.entity_id = p.id) \
                 FROM posting p WHERE p.entry_id IN ({{ids}}) \
                 UNION ALL \
                 SELECT s.entry_id, s.hlc, 0 FROM entry_share s WHERE s.entry_id IN ({{ids}}) \
                 ORDER BY 1, 2"
            ),
            entry_ids,
            |r| {
                Ok(EntryStampRow {
                    entry_id: r.get(0)?,
                    hlc: r.get(1)?,
                    import_hlc: r.get(2)?,
                })
            },
        )
    }

    /// The lines of imports recorded after `stamp`, and not undone, that joined one of these
    /// transactions (`ix_import_row_matched`).
    pub fn later_joins(&self, stamp: i64, entry_ids: &[String]) -> Result<Vec<LaterJoinRow>> {
        let mut rows = self.rows_by_ids(
            "SELECT r.matched_entry_id, b.id, b.file_name, l.committed_hlc \
             FROM import_row r JOIN import_batch b ON b.id = r.batch_id \
             JOIN import_batch_local l ON l.batch_id = b.id \
             WHERE r.matched_entry_id IN ({ids}) AND r.decision NOT IN ('pending', 'skip') \
               AND b.status = 'committed' AND b.deleted = 0 \
             ORDER BY r.matched_entry_id, r.id",
            entry_ids,
            |r| {
                let join = LaterJoinRow {
                    entry_id: r.get(0)?,
                    batch_id: r.get(1)?,
                    file_name: r.get(2)?,
                };
                Ok((r.get::<_, Option<i64>>(3)?, join))
            },
        )?;
        rows.retain(|(committed, _)| committed.is_some_and(|c| c > stamp));
        Ok(rows.into_iter().map(|(_, join)| join).collect())
    }

    /// The dates of recurring items that an import's transactions paid, with the last time each did:
    /// from the log, so also of those deleted or unlinked since. By item and date.
    pub fn payments_of_import(&self, batch_id: &str) -> Result<Vec<ImportPayment>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.id, c.hlc, \
                    c.fields_json -> '$.recurring_rule_id' IS NOT NULL AS has_rule, \
                    c.fields_json ->> '$.recurring_rule_id.new', \
                    c.fields_json -> '$.recurring_date' IS NOT NULL AS has_date, \
                    c.fields_json ->> '$.recurring_date.new' \
             FROM journal_entry e \
             JOIN change_log c ON c.entity = 'journal_entry' AND c.entity_id = e.id \
             WHERE e.import_batch_id = ?1 AND (has_rule OR has_date) \
             ORDER BY e.id, c.hlc",
        )?;
        let mut rows = stmt.query([batch_id])?;
        let mut last = BTreeMap::new();
        // The log has only what changed: a link to another item may keep the date.
        let mut link: (String, Option<String>, Option<String>) = Default::default();
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            if link.0 != id {
                link = (id, None, None);
            }
            if r.get(2)? {
                link.1 = r.get(3)?;
            }
            if r.get(4)? {
                link.2 = r.get(5)?;
            }
            if let (_, Some(rule_id), Some(date)) = &link {
                let hlc: i64 = r.get(1)?;
                let paid = last.entry((rule_id.clone(), date.clone())).or_insert(hlc);
                *paid = hlc.max(*paid);
            }
        }
        let payments = last.into_iter();
        Ok(payments
            .map(|((rule_id, date), hlc)| ImportPayment { rule_id, date, hlc })
            .collect())
    }

    /// Whether a recurring item got this date as its next one after `stamp`
    /// (`ix_change_log_entity`).
    pub fn was_due_since(&self, rule_id: &str, date: &str, stamp: i64) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM change_log WHERE entity = 'recurring_rule' \
                     AND entity_id = ?1 AND hlc > ?3 AND fields_json ->> '$.next_date.new' = ?2)";
        let row = self
            .conn
            .query_row(sql, params![rule_id, date, stamp], |r| r.get(0));
        Ok(row?)
    }

    /// The currencies of the live entries of one kind recorded or changed after `stamp`.
    pub fn currencies_of_kind_since(&self, kind: &str, stamp: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT p.currency_code FROM journal_entry e \
             JOIN posting p ON p.entry_id = e.id AND p.deleted = 0 \
             WHERE e.kind = ?1 AND e.deleted = 0 AND e.hlc > ?2 ORDER BY 1",
        )?;
        let rows = stmt.query_map(params![kind, stamp], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

impl Write<'_> {
    /// Marks an import undone, as private as its record was or as `now`, the more private of the
    /// two. Last of all: its stamp then counts as the import's, so what the undo wrote isn't
    /// taken for the user's.
    pub fn revert_import_batch(&self, id: &str, reverted_at: &str, now: Visibility) -> Result<()> {
        let recorded: Option<String> = self
            .tx()
            .query_row(
                "SELECT visibility FROM change_log WHERE entity = 'import_batch' \
                     AND entity_id = ?1 ORDER BY seq DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let visibility = match recorded.as_deref() {
            Some("household") => now,
            _ => Visibility::Private,
        };
        let status = "reverted";
        self.update(
            "import_batch",
            id,
            visibility,
            &[("status", &status), ("reverted_at", &reverted_at)],
        )?;
        let changed = self.tx().execute(
            "UPDATE import_batch_local SET committed_hlc = \
                 (SELECT hlc FROM import_batch WHERE id = ?1) WHERE batch_id = ?1",
            [id],
        )?;
        match changed {
            1 => Ok(()),
            _ => Err(StoreError::NotTracked {
                entity: "import_batch".into(),
                id: id.into(),
            }),
        }
    }
}
