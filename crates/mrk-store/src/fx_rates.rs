//! Exchange rates (DEC-104 Q10): plain reads of `fx_rate` and tracked writes. Which rate to
//! write, and whether it changes, is decided in core; the value is the stored decimal text
//! (`mrk_money::format_rate_stored`). Rates are labelled `household` in the change log.

use rusqlite::{OptionalExtension, ToSql, params, params_from_iter};

use crate::{Result, Store, Visibility, Write};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxRateRow {
    pub id: String,
    pub base_code: String,
    pub quote_code: String,
    pub rate_date: String,
    /// Decimal text: 1 base = rate quote.
    pub rate: String,
    /// `manual`, `import` or `fetched`.
    pub source: String,
}

/// `fx_rates`' optional filters; dates inclusive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FxRateFilter {
    pub base_code: Option<String>,
    pub quote_code: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

const COLS: &str = "id, base_code, quote_code, rate_date, rate, source";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<FxRateRow> {
    Ok(FxRateRow {
        id: r.get(0)?,
        base_code: r.get(1)?,
        quote_code: r.get(2)?,
        rate_date: r.get(3)?,
        rate: r.get(4)?,
        source: r.get(5)?,
    })
}

impl Store {
    /// Live rates matching `f`, newest first (then base, quote).
    pub fn fx_rates(&self, f: &FxRateFilter) -> Result<Vec<FxRateRow>> {
        let mut sql = format!("SELECT {COLS} FROM fx_rate WHERE deleted = 0");
        let mut values: Vec<&dyn ToSql> = Vec::new();
        for (clause, value) in [
            ("base_code = ?", &f.base_code),
            ("quote_code = ?", &f.quote_code),
            ("rate_date >= ?", &f.from),
            ("rate_date <= ?", &f.to),
        ] {
            if let Some(v) = value {
                values.push(v);
                sql.push_str(&format!(" AND {clause}{}", values.len()));
            }
        }
        sql.push_str(" ORDER BY rate_date DESC, base_code, quote_code");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(values), row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The live rate of one (base, quote, date), if any (`ux_fx_rate` allows at most one).
    pub fn live_fx_rate(&self, base: &str, quote: &str, date: &str) -> Result<Option<FxRateRow>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLS} FROM fx_rate
                     WHERE deleted = 0 AND base_code = ?1 AND quote_code = ?2 AND rate_date = ?3"
                ),
                params![base, quote, date],
                row,
            )
            .optional()?)
    }

    /// A live rate by id.
    pub fn fx_rate(&self, id: &str) -> Result<Option<FxRateRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLS} FROM fx_rate WHERE deleted = 0 AND id = ?1"),
                [id],
                row,
            )
            .optional()?)
    }
}

impl Write<'_> {
    pub fn insert_fx_rate(&self, r: &FxRateRow) -> Result<()> {
        self.insert(
            "fx_rate",
            &r.id,
            Visibility::Household,
            &[
                ("id", &r.id),
                ("base_code", &r.base_code),
                ("quote_code", &r.quote_code),
                ("rate_date", &r.rate_date),
                ("rate", &r.rate),
                ("source", &r.source),
            ],
        )
    }

    /// Sets a live rate's value and source; only what changed is logged.
    pub fn update_fx_rate(&self, id: &str, rate: &str, source: &str) -> Result<()> {
        self.update(
            "fx_rate",
            id,
            Visibility::Household,
            &[("rate", &rate), ("source", &source)],
        )
    }

    /// Tombstones a rate (soft delete, so sync can carry it).
    pub fn delete_fx_rate(&self, id: &str) -> Result<()> {
        self.update("fx_rate", id, Visibility::Household, &[("deleted", &1)])
    }
}
