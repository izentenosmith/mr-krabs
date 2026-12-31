//! Category and seed writes. Storage only: what to write is decided in `mrk-domain`
//! (tree rules, merge plan) and `mr-krabs-core` (seed catalogue); this module reads rows
//! and applies those decisions in one transaction each.
//!
//! User edits are logged through [`Store::track`] (docs/05, ADR-0010); seed rows never are
//! (ADR-0008).

use rusqlite::{OptionalExtension, ToSql, Transaction, params};

use crate::{Result, Store, Visibility, Write};

/// HLC timestamp and device a change is stamped with (issued by the local clock).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub hlc: i64,
    pub device: String,
}

impl Stamp {
    /// The stamp of seeded rows: older than any user edit, so every edit wins (ADR-0008).
    pub fn seed() -> Self {
        Self {
            hlc: 0,
            device: "seed".into(),
        }
    }
}

/// A seeded category, parents listed before their children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedCategory {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: &'static str,
    pub name: String,
    pub name_key: String,
    pub seed_key: String,
    pub sort_order: i64,
}

/// A seeded household account (savings and investments are accounts, docs/01 seed note).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedAccount {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub currency_code: String,
    pub sort_order: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeedReport {
    pub categories_inserted: usize,
    /// Seed categories whose name a live user category already has in the same place;
    /// that category is used instead (its seeded children attach under it).
    pub categories_kept_existing: usize,
    pub accounts_inserted: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub name: String,
    /// `mrk_domain::normalize_name(name)`; live siblings' keys are unique.
    pub name_key: String,
    pub icon: Option<String>,
    pub is_archived: bool,
    pub sort_order: i64,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetLineAmount {
    pub id: String,
    pub category_id: String,
    pub period: String,
    pub scope: String,
    pub member_id: Option<String>,
    pub amount_minor: i64,
    pub currency_code: String,
}

/// The writes of a category merge, as planned by `mrk_domain::plan_merge`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryMergeWrite {
    pub from: String,
    pub into: String,
    pub reparent: Vec<String>,
    /// Re-parented children whose own archived flag gets set: they were archived in effect
    /// before the merge (DEC-63).
    pub archive: Vec<String>,
    pub move_budget_lines: Vec<String>,
    /// `(target line id, new amount in minor units, absorbed line id)`.
    pub sum_budget_lines: Vec<(String, i64, String)>,
    /// Rows under review whose suggestion is, once merged, one the user turned off.
    pub clear_suggestions: Vec<String>,
}

/// The category an import row took from its recurring item. SQLite fails the whole statement on
/// malformed JSON, and one damaged row must not stop every category change.
const ITEM_CATEGORY: &str = "CASE WHEN json_valid(item_json) THEN item_json ->> '$.categoryId' END";

/// A change `c` of an import whose undo gives a transaction its category `?1` back (DEC-553).
const UNDO_CATEGORY: &str =
    "c.entity = 'posting' AND c.field = 'category_id' AND c.old_json = json_quote(?1)";

const CATEGORY_COLS: &str =
    "id, parent_id, kind, name, name_key, icon, is_archived, sort_order, deleted";

fn category_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<CategoryRow> {
    Ok(CategoryRow {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        kind: r.get(2)?,
        name: r.get(3)?,
        name_key: r.get(4)?,
        icon: r.get(5)?,
        is_archived: r.get(6)?,
        sort_order: r.get(7)?,
        deleted: r.get(8)?,
    })
}

impl Store {
    /// Inserts the default categories and accounts in their own transaction (see
    /// [`Write::seed_defaults`]).
    pub fn seed_defaults(
        &mut self,
        categories: &[SeedCategory],
        accounts: &[SeedAccount],
    ) -> Result<SeedReport> {
        self.write(|w| w.seed_defaults(categories, accounts))
    }

    /// Every category row, live and deleted, for the tree rules.
    pub fn category_rows(&self) -> Result<Vec<CategoryRow>> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {CATEGORY_COLS} FROM category ORDER BY id"))?;
        let rows = stmt
            .query_map([], category_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// A category by id, live or deleted.
    pub fn category(&self, id: &str) -> Result<Option<CategoryRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {CATEGORY_COLS} FROM category WHERE id = ?1"),
                [id],
                category_row,
            )
            .optional()?)
    }

    /// Live budget lines of the given categories.
    pub fn live_budget_lines(&self, category_ids: &[&str]) -> Result<Vec<BudgetLineAmount>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, category_id, period, scope, member_id, amount_minor, currency_code
             FROM budget_line WHERE deleted = 0 AND category_id = ?1 ORDER BY id",
        )?;
        let mut out = Vec::new();
        for id in category_ids {
            let rows = stmt.query_map([id], |r| {
                Ok(BudgetLineAmount {
                    id: r.get(0)?,
                    category_id: r.get(1)?,
                    period: r.get(2)?,
                    scope: r.get(3)?,
                    member_id: r.get(4)?,
                    amount_minor: r.get(5)?,
                    currency_code: r.get(6)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// How many rows a merge would re-point (`apply_category_merge`): postings and recurring
    /// postings (soft-deleted ones too, so a deleted transaction stays restorable), payee
    /// defaults, rows of any import and what the undo of one may give back, plus live rule
    /// actions, remembered import categories, budget lines and children. Ignored suggestions and
    /// the rest of a workbook under review follow a merge but never ask for one
    /// (`delete_category` resets them).
    /// Zero means the category can be deleted without a merge target.
    pub fn category_reference_count(&self, id: &str) -> Result<i64> {
        let sql = format!(
            "SELECT (SELECT count(*) FROM posting                WHERE category_id = ?1)
                  + (SELECT count(*) FROM recurring_rule_posting WHERE category_id = ?1)
                  + (SELECT count(*) FROM payee                  WHERE default_category_id = ?1)
                  + (SELECT count(*) FROM rule_action             WHERE deleted = 0 AND category_id = ?1)
                  + (SELECT count(*) FROM import_category_mapping WHERE deleted = 0 AND category_id = ?1)
                  + (SELECT count(*) FROM import_row WHERE ?1 IN (category_id, interest_category_id,
                                                                  {ITEM_CATEGORY}))
                  + (SELECT count(*) FROM import_name WHERE category_id = ?1)
                  + (SELECT count(*) FROM import_change c JOIN import_batch b ON b.id = c.batch_id
                     WHERE {UNDO_CATEGORY} AND b.status = 'committed')
                  + (SELECT count(*) FROM budget_line WHERE deleted = 0 AND category_id = ?1)
                  + (SELECT count(*) FROM category    WHERE deleted = 0 AND parent_id   = ?1)"
        );
        Ok(self.conn.query_row(&sql, [id], |r| r.get(0))?)
    }

    /// Soft-deletes a category nothing live references, and logs it.
    pub fn delete_category(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.track(&tx, "category", id, Visibility::Household, |tx| {
            tx.execute("UPDATE category SET deleted = 1 WHERE id = ?1", [id])?;
            Ok(())
        })?;
        // An open workbook that named it goes back to "not chosen yet". Local-only: not logged.
        const OPEN: &str = "category_id = ?1
             AND batch_id IN (SELECT id FROM import_batch WHERE status = 'staged')";
        tx.execute(
            &format!("UPDATE import_label SET category_id = NULL WHERE {OPEN}"),
            [id],
        )?;
        tx.execute(
            &format!(
                "UPDATE import_budget_row SET category_id = NULL,
                     decision = CASE decision WHEN 'accept' THEN 'pending' ELSE decision END
                 WHERE {OPEN}"
            ),
            [id],
        )?;
        tx.execute(
            "DELETE FROM ignored_suggestion WHERE category_id = ?1",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Applies a merge in one transaction (FR-BU-07): every reference to `from` moves to
    /// `into`, then `from` is tombstoned with `merged_into_id = into` so references that
    /// arrive later (sync) can follow it (design D-18). Every touched row is logged.
    pub fn apply_category_merge(&mut self, m: &CategoryMergeWrite) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let set_as = |visibility,
                      tx: &Transaction<'_>,
                      table: &str,
                      column: &str,
                      id: &str,
                      value: &dyn ToSql| {
            self.track(tx, table, id, visibility, |tx| {
                tx.execute(
                    &format!("UPDATE {table} SET {column} = ?2 WHERE id = ?1"),
                    params![id, value],
                )?;
                Ok(())
            })
        };
        let set = |tx: &Transaction<'_>, table: &str, column: &str, id: &str, value: &dyn ToSql| {
            set_as(Visibility::Household, tx, table, column, id, value)
        };
        for child in &m.reparent {
            set(&tx, "category", "parent_id", child, &m.into)?;
        }
        for child in &m.archive {
            set(&tx, "category", "is_archived", child, &true)?;
        }
        for line in &m.move_budget_lines {
            set(&tx, "budget_line", "category_id", line, &m.into)?;
        }
        for (target, amount, absorbed) in &m.sum_budget_lines {
            set(&tx, "budget_line", "deleted", absorbed, &1)?;
            set(&tx, "budget_line", "amount_minor", target, amount)?;
        }
        // Postings and recurring templates are private when their entry or rule touches a
        // private account (docs/05 "Visibility filtering").
        for (table, parent) in [
            ("posting", "entry_id"),
            ("recurring_rule_posting", "rule_id"),
        ] {
            for (id, private) in rows_referencing(&tx, table, parent, &m.from)? {
                set_as(
                    visibility_of(private),
                    &tx,
                    table,
                    "category_id",
                    &id,
                    &m.into,
                )?;
            }
        }
        // A rule or a file profile kept to this Mac makes its rows private (DEC-504 Q11).
        for (table, column, only_here) in [
            ("payee", "default_category_id", "0"),
            (
                "rule_action",
                "category_id",
                "(SELECT scope = 'device' FROM rule WHERE id = t.rule_id)",
            ),
            (
                "import_category_mapping",
                "category_id",
                "(SELECT scope = 'device' FROM import_profile WHERE id = t.profile_id)",
            ),
        ] {
            for (id, private) in ids_where(&tx, table, column, only_here, &m.from)? {
                set_as(visibility_of(private), &tx, table, column, &id, &m.into)?;
            }
        }
        for row in &m.clear_suggestions {
            tx.execute(
                "UPDATE import_row SET category_id = NULL, category_source = NULL WHERE id = ?1",
                [row],
            )?;
        }
        // The tables of an import under review and the ignored suggestions are local-only and
        // carry no sync columns: not logged.
        for (table, column) in [
            ("import_row", "category_id"),
            ("import_row", "interest_category_id"),
            ("import_label", "category_id"),
            ("import_budget_row", "category_id"),
            ("import_name", "category_id"),
        ] {
            tx.execute(
                &format!("UPDATE {table} SET {column} = ?2 WHERE {column} = ?1"),
                params![m.from, m.into],
            )?;
        }
        // What a row took from its recurring item is one too.
        tx.execute(
            &format!(
                "UPDATE import_row SET item_json = json_set(item_json, '$.categoryId', ?2)
                 WHERE {ITEM_CATEGORY} = ?1"
            ),
            params![m.from, m.into],
        )?;
        tx.execute(
            &format!(
                "UPDATE import_change AS c SET old_json = json_quote(?2) WHERE {UNDO_CATEGORY}"
            ),
            params![m.from, m.into],
        )?;
        // A text ignored for both categories stays ignored once.
        tx.execute(
            "DELETE FROM ignored_suggestion WHERE category_id = ?1 AND text_key IN
                 (SELECT text_key FROM ignored_suggestion WHERE category_id = ?2)",
            params![m.from, m.into],
        )?;
        tx.execute(
            "UPDATE ignored_suggestion SET category_id = ?2 WHERE category_id = ?1",
            params![m.from, m.into],
        )?;
        self.track(&tx, "category", &m.from, Visibility::Household, |tx| {
            tx.execute(
                "UPDATE category SET deleted = 1, merged_into_id = ?2 WHERE id = ?1",
                params![m.from, m.into],
            )?;
            Ok(())
        })?;
        tx.commit()?;
        Ok(())
    }
}

impl Write<'_> {
    /// Inserts a user category and logs it (ADR-0010).
    pub fn insert_category(&self, c: &CategoryRow) -> Result<()> {
        self.insert("category", &c.id, Visibility::Household, &category_cols(c))
    }

    /// Writes a category's editable fields (parent, name, icon, archive flag, position) and
    /// logs the ones that changed; kind and deletion are never changed here.
    pub fn update_category(&self, c: &CategoryRow) -> Result<()> {
        self.update(
            "category",
            &c.id,
            Visibility::Household,
            &category_cols(c)[2..],
        )
    }

    /// Inserts the default categories and accounts. Idempotent: a row whose id exists, live
    /// or deleted, is left alone, so deleted seed rows are never resurrected (ADR-0008). Seeds are never logged.
    pub fn seed_defaults(
        &self,
        categories: &[SeedCategory],
        accounts: &[SeedAccount],
    ) -> Result<SeedReport> {
        let seed = Stamp::seed();
        let tx = self.tx();
        let mut report = SeedReport::default();
        // Seed id → id actually used (differs when a user category already holds the name).
        let mut resolved: std::collections::HashMap<String, String> = Default::default();
        for c in categories {
            let parent = c
                .parent_id
                .as_ref()
                .map(|p| resolved.get(p).cloned().unwrap_or_else(|| p.clone()));
            let existing: Option<String> = tx
                .query_row(
                    "SELECT id FROM category
                     WHERE deleted = 0 AND kind = ?1 AND ifnull(parent_id, '') = ifnull(?2, '')
                       AND name_key = ?3 AND id <> ?4",
                    params![c.kind, parent, c.name_key, c.id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                resolved.insert(c.id.clone(), id);
                report.categories_kept_existing += 1;
                continue;
            }
            report.categories_inserted += tx.execute(
                "INSERT INTO category (id, parent_id, kind, name, name_key, seed_key, sort_order, hlc, hlc_device)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO NOTHING",
                params![
                    c.id, parent, c.kind, c.name, c.name_key, c.seed_key, c.sort_order, seed.hlc,
                    seed.device
                ],
            )?;
        }
        for a in accounts {
            report.accounts_inserted += tx.execute(
                "INSERT INTO account (id, name, kind, currency_code, scope, visibility, sort_order,
                                      created_by_member_id, hlc, hlc_device)
                 VALUES (?1, ?2, ?3, ?4, 'household', 'shared_full', ?5,
                         (SELECT member_id FROM device WHERE is_local = 1), ?6, ?7)
                 ON CONFLICT (id) DO NOTHING",
                params![
                    a.id,
                    a.name,
                    a.kind,
                    a.currency_code,
                    a.sort_order,
                    seed.hlc,
                    seed.device
                ],
            )?;
        }
        Ok(report)
    }
}

/// `id`, `kind`, then the editable columns.
fn category_cols(c: &CategoryRow) -> [crate::write::Col<'_>; 8] {
    [
        ("id", &c.id),
        ("kind", &c.kind),
        ("parent_id", &c.parent_id),
        ("name", &c.name),
        ("name_key", &c.name_key),
        ("icon", &c.icon),
        ("is_archived", &c.is_archived),
        ("sort_order", &c.sort_order),
    ]
}

fn visibility_of(private: bool) -> Visibility {
    if private {
        Visibility::Private
    } else {
        Visibility::Household
    }
}

/// Ids of the rows of `table` (as `t`) whose `column` is `category`, each with `private`, an SQL
/// condition on that row.
fn ids_where(
    tx: &Transaction<'_>,
    table: &str,
    column: &str,
    private: &str,
    category: &str,
) -> Result<Vec<(String, bool)>> {
    let mut stmt = tx.prepare(&format!(
        "SELECT t.id, {private} FROM {table} t WHERE t.{column} = ?1 ORDER BY t.id"
    ))?;
    let rows = stmt
        .query_map([category], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows)
}

/// Rows of `table` whose `category_id` is `category`, each with whether a sibling row (same
/// `parent`) is on a private account.
fn rows_referencing(
    tx: &Transaction<'_>,
    table: &str,
    parent: &str,
    category: &str,
) -> Result<Vec<(String, bool)>> {
    let mut stmt = tx.prepare(&format!(
        "SELECT r.id, EXISTS (SELECT 1 FROM {table} q JOIN account a ON a.id = q.account_id
                              WHERE q.{parent} = r.{parent} AND a.visibility = 'private')
         FROM {table} r WHERE r.category_id = ?1 ORDER BY r.id"
    ))?;
    let rows = stmt
        .query_map([category], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows)
}
