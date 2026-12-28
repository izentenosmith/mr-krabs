//! What recording an import writes besides the ledger (REQ-512): the import's own record, the
//! names its format remembers, and what its undo needs.

use rusqlite::{OptionalExtension, params};

use crate::{ImportBatchRow, ImportMappingRow, Result, Store, StoreError, Visibility, Write};

/// One field that an import changed in a row it doesn't own, for its undo (docs/03
/// "import_change"). Those of one unit go back together or not at all. Values are JSON.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportChangeRow {
    pub unit: i64,
    pub entity: &'static str,
    pub entity_id: String,
    pub field: &'static str,
    pub old_json: String,
    pub new_json: String,
}

impl Store {
    /// The id of the live name that a format remembers for one side of a statement.
    fn mapping_id(&self, profile_id: &str, key: &str, applies_to: &str) -> Result<Option<String>> {
        let sql = "SELECT id FROM import_category_mapping \
                   WHERE profile_id = ?1 AND source_name_key = ?2 AND applies_to = ?3 \
                       AND sheet_part IS NULL AND deleted = 0";
        let id = self
            .conn
            .query_row(sql, [profile_id, key, applies_to], |r| r.get(0));
        Ok(id.optional()?)
    }
}

impl Write<'_> {
    /// Remembers what a name of a statement means. `m.id` is the one it gets when the format
    /// never had the name; one that was forgotten comes back.
    pub fn remember_import_name(&self, m: &ImportMappingRow, key: &str) -> Result<()> {
        let live = self.store().mapping_id(&m.profile_id, key, &m.applies_to)?;
        let id = live.unwrap_or_else(|| m.id.clone());
        if Store::row(self.tx(), "import_category_mapping", &id)?.is_some() {
            return self.update_import_mapping(&ImportMappingRow { id, ..m.clone() });
        }
        self.insert(
            "import_category_mapping",
            &id,
            crate::rules::scope_visibility(&m.scope),
            &[
                ("id", &id),
                ("profile_id", &m.profile_id),
                ("source_name_key", &key),
                ("source_name", &m.source_name),
                ("applies_to", &m.applies_to),
                ("category_id", &m.category_id),
                ("account_id", &m.account_id),
                ("deleted", &m.deleted),
            ],
        )
    }

    /// Keeps what an import changed, in order. Local-only: not logged.
    pub fn insert_import_changes(&self, batch_id: &str, changes: &[ImportChangeRow]) -> Result<()> {
        let mut stmt = self.tx().prepare(
            "INSERT INTO import_change (batch_id, seq, unit, entity, entity_id, op, field, \
                 old_json, new_json) VALUES (?1, ?2, ?3, ?4, ?5, 'updated', ?6, ?7, ?8)",
        )?;
        for (seq, c) in (1_i64..).zip(changes) {
            stmt.execute(params![
                batch_id,
                seq,
                c.unit,
                c.entity,
                c.entity_id,
                c.field,
                c.old_json,
                c.new_json
            ])?;
        }
        Ok(())
    }

    /// Clears the text and the amounts that a review took from the file (DEC-504): only what
    /// history, undo and later matching need is left. Local-only: not logged.
    pub fn clear_import_review(&self, batch_id: &str) -> Result<()> {
        const ROWS: &str = "(SELECT id FROM import_row WHERE batch_id = ?1)";
        for sql in [
            "UPDATE import_row SET raw_json = NULL, source_category = NULL, description = NULL, \
                 edited_description = NULL, memo = NULL, amount_minor = NULL, \
                 cash_price_minor = NULL, item_json = NULL, issues_json = '[]' WHERE batch_id = ?1"
                .to_owned(),
            format!("DELETE FROM import_row_candidate WHERE row_id IN {ROWS}"),
            "DELETE FROM import_name WHERE batch_id = ?1".to_owned(),
            "UPDATE import_batch_local SET arrived_split_json = NULL, checks_json = NULL \
                 WHERE batch_id = ?1"
                .to_owned(),
        ] {
            self.tx().execute(&sql, [batch_id])?;
        }
        Ok(())
    }

    /// Records the import, which enters the change log here for the first time, whole (docs/05).
    /// Last of all: a row stamped after it was edited since.
    pub fn commit_import_batch(&self, b: &ImportBatchRow, visibility: Visibility) -> Result<()> {
        self.tx().execute(
            "UPDATE import_batch SET status = ?2, committed_at = ?3, created_count = ?4, \
                 merged_count = ?5, skipped_count = ?6 WHERE id = ?1",
            params![
                b.id,
                b.status,
                b.committed_at,
                b.created_count,
                b.merged_count,
                b.skipped_count
            ],
        )?;
        let missing = || StoreError::NotTracked {
            entity: "import_batch".into(),
            id: b.id.clone(),
        };
        let row = Store::row(self.tx(), "import_batch", &b.id)?.ok_or_else(missing)?;
        let stamp =
            self.store()
                .record_change(self.tx(), "import_batch", visibility, None, &row)?;
        self.tx().execute(
            "UPDATE import_batch_local SET committed_hlc = ?2 WHERE batch_id = ?1",
            params![b.id, stamp.map(|s| s.hlc)],
        )?;
        Ok(())
    }
}
