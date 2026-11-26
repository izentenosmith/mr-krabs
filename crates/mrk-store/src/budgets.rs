//! Budget lines (FR-BU-02): reads by slot or month, and tracked writes. What to write is
//! decided in `mrk_domain::budget`; every write here is logged by [`Store::track`]
//! (ADR-0010). Budget lines are labelled `household` in the log: only rows of private
//! accounts are labelled `private` (docs/05, DEC-9), and sync re-derives visibility at send.

use rusqlite::{OptionalExtension, params};

use crate::{BudgetLineAmount, Result, Store, Visibility, Write};

const COLS: &str = "id, category_id, period, scope, member_id, amount_minor, currency_code";

fn line(r: &rusqlite::Row<'_>) -> rusqlite::Result<BudgetLineAmount> {
    Ok(BudgetLineAmount {
        id: r.get(0)?,
        category_id: r.get(1)?,
        period: r.get(2)?,
        scope: r.get(3)?,
        member_id: r.get(4)?,
        amount_minor: r.get(5)?,
        currency_code: r.get(6)?,
    })
}

impl Store {
    /// The live line of one slot, if any (`ux_budget_line` allows at most one).
    pub fn live_budget_line(
        &self,
        period: &str,
        category_id: &str,
        scope: &str,
        member_id: Option<&str>,
    ) -> Result<Option<BudgetLineAmount>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLS} FROM budget_line
                     WHERE deleted = 0 AND period = ?1 AND category_id = ?2 AND scope = ?3
                       AND member_id IS ?4"
                ),
                params![period, category_id, scope, member_id],
                line,
            )
            .optional()?)
    }

    /// Every live line of a `YYYY-MM` period, ordered by id.
    pub fn live_budget_lines_in(&self, period: &str) -> Result<Vec<BudgetLineAmount>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLS} FROM budget_line WHERE deleted = 0 AND period = ?1 ORDER BY id"
        ))?;
        let rows = stmt
            .query_map([period], line)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }
}

impl Write<'_> {
    pub fn insert_budget_line(&self, l: &BudgetLineAmount) -> Result<()> {
        self.insert(
            "budget_line",
            &l.id,
            Visibility::Household,
            &[
                ("id", &l.id),
                ("category_id", &l.category_id),
                ("period", &l.period),
                ("scope", &l.scope),
                ("member_id", &l.member_id),
                ("amount_minor", &l.amount_minor),
                ("currency_code", &l.currency_code),
            ],
        )
    }

    /// Sets a live line's amount; only what changed is logged.
    pub fn update_budget_amount(&self, id: &str, amount_minor: i64, currency: &str) -> Result<()> {
        self.update(
            "budget_line",
            id,
            Visibility::Household,
            &[
                ("amount_minor", &amount_minor),
                ("currency_code", &currency),
            ],
        )
    }

    /// Tombstones a line (soft delete, so sync can carry it).
    pub fn delete_budget_line(&self, id: &str) -> Result<()> {
        self.update("budget_line", id, Visibility::Household, &[("deleted", &1)])
    }
}
