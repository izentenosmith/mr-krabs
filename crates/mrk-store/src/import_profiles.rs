//! Saved import formats (docs/03 "import_profile") and what their imports say of them. What a
//! format holds is core's: here it is text.

use std::fmt;

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store, Visibility, Write};

#[derive(Clone, PartialEq, Eq)]
pub struct ImportProfileRow {
    pub id: String,
    pub name: String,
    /// `csv` or `xlsx`; an `.xls` is `xlsx` here and its own format in `mapping_json`.
    pub format: String,
    /// `mapping`, `workbook`, `builtin` or `ai`.
    pub parser_kind: String,
    pub mapping_json: Option<String>,
    /// `household` or `device`.
    pub scope: String,
}

/// Its name and titles come from a file.
impl fmt::Debug for ImportProfileRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportProfileRow")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl ImportProfileRow {
    /// A format of this Mac only is never sent (DEC-504 Q11).
    fn log_visibility(&self) -> Visibility {
        if self.scope == "household" {
            Visibility::Household
        } else {
            Visibility::Private
        }
    }
}

/// The last import that used a format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileUseRow {
    pub profile_id: String,
    pub account_id: Option<String>,
}

impl Store {
    /// Every live format.
    pub fn import_profiles(&self) -> Result<Vec<ImportProfileRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, format, parser_kind, mapping_json, scope
             FROM import_profile WHERE deleted = 0 ORDER BY name, id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ImportProfileRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    format: r.get(2)?,
                    parser_kind: r.get(3)?,
                    mapping_json: r.get(4)?,
                    scope: r.get(5)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Every import with a saved format that wasn't discarded, oldest first.
    pub fn import_profile_uses(&self) -> Result<Vec<ProfileUseRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT profile_id, account_id FROM import_batch
             WHERE deleted = 0 AND status <> 'discarded' AND profile_id IS NOT NULL
             ORDER BY created_at, id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ProfileUseRow {
                    profile_id: r.get(0)?,
                    account_id: r.get(1)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The newest open review of the file with this hash.
    pub fn open_import_of(&self, file_sha256: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM import_batch
                 WHERE file_sha256 = ?1 AND status = 'staged' AND deleted = 0
                 ORDER BY created_at DESC, id DESC LIMIT 1",
                params![file_sha256],
                |r| r.get(0),
            )
            .optional()?)
    }
}

impl Write<'_> {
    pub fn insert_import_profile(&self, p: &ImportProfileRow) -> Result<()> {
        self.insert(
            "import_profile",
            &p.id,
            p.log_visibility(),
            &[
                ("id", &p.id),
                ("name", &p.name),
                ("format", &p.format),
                ("parser_kind", &p.parser_kind),
                ("mapping_json", &p.mapping_json),
                ("scope", &p.scope),
            ],
        )
    }

    pub fn update_import_profile(&self, p: &ImportProfileRow) -> Result<()> {
        self.update(
            "import_profile",
            &p.id,
            p.log_visibility(),
            &[
                ("name", &p.name),
                ("format", &p.format),
                ("mapping_json", &p.mapping_json),
                ("scope", &p.scope),
            ],
        )
    }

    /// Deletes a format and the names it remembers; its imports stay.
    pub fn delete_import_profile(&self, p: &ImportProfileRow) -> Result<()> {
        let names: Vec<String> = self
            .tx()
            .prepare(
                "SELECT id FROM import_category_mapping WHERE profile_id = ?1 AND deleted = 0",
            )?
            .query_map([&p.id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for id in names {
            let deleted: &[(&'static str, &dyn rusqlite::ToSql)] = &[("deleted", &1)];
            self.update("import_category_mapping", &id, p.log_visibility(), deleted)?;
        }
        self.update(
            "import_profile",
            &p.id,
            p.log_visibility(),
            &[("deleted", &1)],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_shows_only_its_id() {
        let row = ImportProfileRow {
            id: "p1".into(),
            name: "Cuenta Ficticia".into(),
            format: "csv".into(),
            parser_kind: "mapping".into(),
            mapping_json: Some("{\"titles\":[\"Fecha\"]}".into()),
            scope: "device".into(),
        };
        assert_eq!(format!("{row:?}"), "ImportProfileRow { id: \"p1\", .. }");
    }
}
