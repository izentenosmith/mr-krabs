//! Rules, remembered names and ignored suggestions (0005), and what they need of a review and
//! of the change log. Storage only: which rule decides what is worked out in `mrk-domain`.
//!
//! The rows holding a rule's or a file's text have no `Debug`: it never reaches a log (DEC-504).

use rusqlite::{OptionalExtension, params};

use crate::change_log::max_logged_hlc;
use crate::write::Col;
use crate::{Result, Store, Visibility, Write};

#[derive(Clone, PartialEq, Eq)]
pub struct RuleRow {
    pub id: String,
    pub name: String,
    pub stage: String,
    pub priority: i64,
    pub is_enabled: bool,
    /// `household` or `device`.
    pub scope: String,
    pub deleted: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct RuleConditionRow {
    pub id: String,
    pub rule_id: String,
    pub field: String,
    pub op: String,
    pub text_value: Option<String>,
    pub account_id: Option<String>,
    pub amount_min_minor: Option<i64>,
    pub amount_max_minor: Option<i64>,
    pub currency_code: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub deleted: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct RuleActionRow {
    pub id: String,
    pub rule_id: String,
    pub action: String,
    pub category_id: Option<String>,
    pub payee_id: Option<String>,
    pub text_value: Option<String>,
    pub deleted: bool,
}

/// A line of an open review, as rules read it and what they may fill in.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewRow {
    pub id: String,
    pub batch_id: String,
    /// `None`: its label's, or the review's.
    pub account_id: Option<String>,
    pub source_category: Option<String>,
    pub sheet_part: Option<String>,
    pub date: Option<String>,
    /// The file's.
    pub description: Option<String>,
    pub amount_minor: Option<i64>,
    pub currency_code: Option<String>,
    pub decision: String,
    pub category_id: Option<String>,
    pub category_source: Option<String>,
    pub rule_id: Option<String>,
    pub memo: Option<String>,
    pub status: Option<String>,
    /// The recurring item it pays.
    pub recurring_rule_id: Option<String>,
}

/// A label of a workbook under review that has its own account.
#[derive(Clone, PartialEq, Eq)]
pub struct LabelAccountRow {
    pub name_key: String,
    pub sheet_part: String,
    pub account_id: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ImportMappingRow {
    pub id: String,
    pub profile_id: String,
    pub source_name: String,
    pub applies_to: String,
    pub sheet_part: Option<String>,
    pub category_id: Option<String>,
    pub account_id: Option<String>,
    /// Its profile's.
    pub scope: String,
    pub deleted: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct IgnoredSuggestionRow {
    pub id: String,
    pub text_key: String,
    pub text_shown: String,
    pub category_id: String,
}

/// A rule or a saved format of this Mac only is never sent (DEC-504 Q11).
pub(crate) fn scope_visibility(scope: &str) -> Visibility {
    if scope == "household" {
        Visibility::Household
    } else {
        Visibility::Private
    }
}

impl RuleRow {
    /// The change-log visibility of the rule, its conditions and its actions.
    pub fn log_visibility(&self) -> Visibility {
        scope_visibility(&self.scope)
    }
}

const REVIEW_ROW_COLS: &str = "r.id, r.batch_id, r.account_id, r.source_category, r.sheet_part, \
                               r.txn_date, r.description, r.amount_minor, r.currency_code, \
                               r.decision, r.category_id, r.category_source, r.rule_id, r.memo, \
                               r.status, r.recurring_rule_id";

fn review_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ReviewRow> {
    Ok(ReviewRow {
        id: r.get(0)?,
        batch_id: r.get(1)?,
        account_id: r.get(2)?,
        source_category: r.get(3)?,
        sheet_part: r.get(4)?,
        date: r.get(5)?,
        description: r.get(6)?,
        amount_minor: r.get(7)?,
        currency_code: r.get(8)?,
        decision: r.get(9)?,
        category_id: r.get(10)?,
        category_source: r.get(11)?,
        rule_id: r.get(12)?,
        memo: r.get(13)?,
        status: r.get(14)?,
        recurring_rule_id: r.get(15)?,
    })
}

impl Store {
    fn rows<T>(
        &self,
        sql: &str,
        params: impl rusqlite::Params,
        row: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt
            .query_map(params, row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The live rules in the order they apply: stage, priority, id (DEC-508).
    pub fn rules(&self) -> Result<Vec<RuleRow>> {
        self.rows(
            "SELECT id, name, stage, priority, is_enabled, scope FROM rule WHERE deleted = 0 \
             ORDER BY CASE stage WHEN 'pre' THEN 0 WHEN 'default' THEN 1 ELSE 2 END, priority, id",
            [],
            |r| {
                Ok(RuleRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    stage: r.get(2)?,
                    priority: r.get(3)?,
                    is_enabled: r.get(4)?,
                    scope: r.get(5)?,
                    deleted: false,
                })
            },
        )
    }

    /// The live conditions of every rule, by id: the order they were written in.
    pub fn rule_conditions(&self) -> Result<Vec<RuleConditionRow>> {
        self.rows(
            "SELECT id, rule_id, field, op, text_value, account_id, amount_min_minor, \
                    amount_max_minor, currency_code, date_from, date_to \
             FROM rule_condition WHERE deleted = 0 ORDER BY id",
            [],
            |r| {
                Ok(RuleConditionRow {
                    id: r.get(0)?,
                    rule_id: r.get(1)?,
                    field: r.get(2)?,
                    op: r.get(3)?,
                    text_value: r.get(4)?,
                    account_id: r.get(5)?,
                    amount_min_minor: r.get(6)?,
                    amount_max_minor: r.get(7)?,
                    currency_code: r.get(8)?,
                    date_from: r.get(9)?,
                    date_to: r.get(10)?,
                    deleted: false,
                })
            },
        )
    }

    /// The live actions of every rule, by id.
    pub fn rule_actions(&self) -> Result<Vec<RuleActionRow>> {
        self.rows(
            "SELECT id, rule_id, action, category_id, payee_id, text_value \
             FROM rule_action WHERE deleted = 0 ORDER BY id",
            [],
            |r| {
                Ok(RuleActionRow {
                    id: r.get(0)?,
                    rule_id: r.get(1)?,
                    action: r.get(2)?,
                    category_id: r.get(3)?,
                    payee_id: r.get(4)?,
                    text_value: r.get(5)?,
                    deleted: false,
                })
            },
        )
    }

    pub fn payee_name(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT name FROM payee WHERE id = ?1", [id], |r| r.get(0))
            .optional()?)
    }

    /// The highest stamp in the change log: a row stamped later changed after this moment.
    pub fn logged_clock(&self) -> Result<i64> {
        // Stamps are stored as the same integer (`LocalClock::tick`).
        Ok(i64::try_from(max_logged_hlc(&self.conn)?.as_u64()).unwrap_or(i64::MAX))
    }

    /// Whether the log has a change with this stamp. Restoring a backup takes later ones out.
    pub fn is_logged(&self, hlc: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM change_log WHERE hlc = ?1)",
            [hlc],
            |r| r.get(0),
        )?)
    }

    /// The latest stamp of any rule, condition or action, deleted ones included.
    pub fn rules_clock(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT max((SELECT ifnull(max(hlc), 0) FROM rule), \
                        (SELECT ifnull(max(hlc), 0) FROM rule_condition), \
                        (SELECT ifnull(max(hlc), 0) FROM rule_action))",
            [],
            |r| r.get(0),
        )?)
    }

    /// The stamps of the given entries and of their postings and shares, deleted ones included,
    /// and of the deletion of the recurring item they paid, which frees their category.
    pub fn entry_stamps(&self, entry_ids: &[String]) -> Result<Vec<(String, i64)>> {
        let mut stamps = Vec::new();
        for (table, column) in [
            ("journal_entry", "id"),
            ("posting", "entry_id"),
            ("entry_share", "entry_id"),
        ] {
            stamps.extend(self.rows_by_ids(
                &format!("SELECT {column}, hlc FROM {table} WHERE {column} IN ({{ids}})"),
                entry_ids,
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?);
        }
        stamps.extend(self.rows_by_ids(
            "SELECT e.id, r.hlc FROM journal_entry e \
             JOIN recurring_rule r ON r.id = e.recurring_rule_id \
             WHERE r.deleted = 1 AND e.id IN ({ids})",
            entry_ids,
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?);
        Ok(stamps)
    }

    /// The account of an open review; the outer `None` when `id` is not one.
    pub fn open_review_account(&self, id: &str) -> Result<Option<Option<String>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT account_id FROM import_batch \
                 WHERE id = ?1 AND status = 'staged' AND deleted = 0",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn review_rows(&self, batch_id: &str) -> Result<Vec<ReviewRow>> {
        self.rows(
            &format!(
                "SELECT {REVIEW_ROW_COLS} FROM import_row r WHERE r.batch_id = ?1 ORDER BY r.row_no"
            ),
            [batch_id],
            review_row,
        )
    }

    /// The lines of open reviews that have `category_id` as a suggestion.
    pub fn suggested_rows(&self, category_id: &str) -> Result<Vec<ReviewRow>> {
        self.rows(
            &format!(
                "SELECT {REVIEW_ROW_COLS} FROM import_row r \
                 JOIN import_batch b ON b.id = r.batch_id \
                 WHERE b.status = 'staged' AND b.deleted = 0 \
                   AND r.category_source = 'suggested' AND r.category_id = ?1 ORDER BY r.id"
            ),
            [category_id],
            review_row,
        )
    }

    pub fn review_row(&self, id: &str) -> Result<Option<ReviewRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {REVIEW_ROW_COLS} FROM import_row r WHERE r.id = ?1"),
                [id],
                review_row,
            )
            .optional()?)
    }

    pub fn label_accounts(&self, batch_id: &str) -> Result<Vec<LabelAccountRow>> {
        self.rows(
            "SELECT name_key, sheet_part, account_id FROM import_label \
             WHERE batch_id = ?1 AND account_id IS NOT NULL ORDER BY name_key, sheet_part",
            [batch_id],
            |r| {
                Ok(LabelAccountRow {
                    name_key: r.get(0)?,
                    sheet_part: r.get(1)?,
                    account_id: r.get(2)?,
                })
            },
        )
    }

    /// The names the live saved formats remember, by format and name.
    pub fn import_mappings(&self) -> Result<Vec<ImportMappingRow>> {
        self.rows(
            "SELECT m.id, m.profile_id, m.source_name, m.applies_to, m.sheet_part, \
                    m.category_id, m.account_id, p.scope \
             FROM import_category_mapping m JOIN import_profile p ON p.id = m.profile_id \
             WHERE m.deleted = 0 AND p.deleted = 0 \
             ORDER BY p.name, p.id, m.source_name_key, m.applies_to, m.sheet_part, m.id",
            [],
            |r| {
                Ok(ImportMappingRow {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    source_name: r.get(2)?,
                    applies_to: r.get(3)?,
                    sheet_part: r.get(4)?,
                    category_id: r.get(5)?,
                    account_id: r.get(6)?,
                    scope: r.get(7)?,
                    deleted: false,
                })
            },
        )
    }

    pub fn ignored_suggestions(&self) -> Result<Vec<IgnoredSuggestionRow>> {
        self.rows(
            "SELECT id, text_key, text_shown, category_id FROM ignored_suggestion \
             ORDER BY text_key, id",
            [],
            |r| {
                Ok(IgnoredSuggestionRow {
                    id: r.get(0)?,
                    text_key: r.get(1)?,
                    text_shown: r.get(2)?,
                    category_id: r.get(3)?,
                })
            },
        )
    }
}

impl Write<'_> {
    pub fn insert_rule(&self, r: &RuleRow) -> Result<()> {
        self.insert("rule", &r.id, r.log_visibility(), &rule_cols(r))
    }

    pub fn update_rule(&self, r: &RuleRow) -> Result<()> {
        self.update("rule", &r.id, r.log_visibility(), &rule_cols(r)[1..])
    }

    pub fn insert_rule_condition(&self, c: &RuleConditionRow, vis: Visibility) -> Result<()> {
        self.insert("rule_condition", &c.id, vis, &condition_cols(c))
    }

    pub fn delete_rule_condition(&self, id: &str, vis: Visibility) -> Result<()> {
        self.update("rule_condition", id, vis, &[("deleted", &true)])
    }

    pub fn insert_rule_action(&self, a: &RuleActionRow, vis: Visibility) -> Result<()> {
        self.insert("rule_action", &a.id, vis, &action_cols(a))
    }

    pub fn update_rule_action(&self, a: &RuleActionRow, vis: Visibility) -> Result<()> {
        self.update("rule_action", &a.id, vis, &action_cols(a)[1..])
    }

    /// Writes what a rule may fill in on a line under review. Local-only: not logged.
    pub fn update_review_row(&self, r: &ReviewRow) -> Result<()> {
        self.tx().execute(
            "UPDATE import_row SET category_id = ?2, category_source = ?3, rule_id = ?4, \
                    memo = ?5, status = ?6 WHERE id = ?1",
            params![
                r.id,
                r.category_id,
                r.category_source,
                r.rule_id,
                r.memo,
                r.status
            ],
        )?;
        Ok(())
    }

    /// Writes a remembered name's target and whether it is forgotten.
    pub fn update_import_mapping(&self, m: &ImportMappingRow) -> Result<()> {
        self.update(
            "import_category_mapping",
            &m.id,
            scope_visibility(&m.scope),
            &[
                ("category_id", &m.category_id),
                ("account_id", &m.account_id),
                ("deleted", &m.deleted),
            ],
        )
    }

    /// Once per text and category. Local-only: not logged.
    pub fn insert_ignored_suggestion(&self, s: &IgnoredSuggestionRow) -> Result<()> {
        self.tx().execute(
            "INSERT INTO ignored_suggestion (id, text_key, text_shown, category_id) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (text_key, category_id) DO NOTHING",
            params![s.id, s.text_key, s.text_shown, s.category_id],
        )?;
        Ok(())
    }

    /// Whether there was one.
    pub fn delete_ignored_suggestion(&self, id: &str) -> Result<bool> {
        let deleted = self
            .tx()
            .execute("DELETE FROM ignored_suggestion WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }
}

fn rule_cols(r: &RuleRow) -> [Col<'_>; 7] {
    [
        ("id", &r.id),
        ("name", &r.name),
        ("stage", &r.stage),
        ("priority", &r.priority),
        ("is_enabled", &r.is_enabled),
        ("scope", &r.scope),
        ("deleted", &r.deleted),
    ]
}

fn condition_cols(c: &RuleConditionRow) -> [Col<'_>; 12] {
    [
        ("id", &c.id),
        ("rule_id", &c.rule_id),
        ("field", &c.field),
        ("op", &c.op),
        ("text_value", &c.text_value),
        ("account_id", &c.account_id),
        ("amount_min_minor", &c.amount_min_minor),
        ("amount_max_minor", &c.amount_max_minor),
        ("currency_code", &c.currency_code),
        ("date_from", &c.date_from),
        ("date_to", &c.date_to),
        ("deleted", &c.deleted),
    ]
}

fn action_cols(a: &RuleActionRow) -> [Col<'_>; 7] {
    [
        ("id", &a.id),
        ("rule_id", &a.rule_id),
        ("action", &a.action),
        ("category_id", &a.category_id),
        ("payee_id", &a.payee_id),
        ("text_value", &a.text_value),
        ("deleted", &a.deleted),
    ]
}
