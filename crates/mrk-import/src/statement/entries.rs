//! The lines of a month of the household's workbook, each with what its own cells say.

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::cells;
use super::days::Columns;
use super::formulas::{Formulas, Refers};
use super::grid::{Cell, Line};
use super::headings::{Beside, is_called_a_sum, looks_like_heading};
use super::month_sheet::SheetLines;

/// The names, as keys, of a row that adds others up.
pub(super) const SUMS: [&str; 2] = ["total", "totales"];

/// What the cells of a line's days say, by day, in the currency's units.
pub(super) type Days = [i64; 32];

/// Where a line is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Above the first row of days.
    Above,
    /// It says the days or their weekdays.
    OfDays,
    Below,
}

impl Place {
    pub(super) fn of(line: &Line, columns: Columns, day_rows: &[u32], currency: Currency) -> Self {
        let is_of_days =
            day_rows.binary_search(&line.number).is_ok() || columns.are_weekdays(line, currency);
        match is_above(line, day_rows) {
            _ if is_of_days => Self::OfDays,
            true => Self::Above,
            false => Self::Below,
        }
    }
}

pub(super) fn is_above(line: &Line, day_rows: &[u32]) -> bool {
    day_rows.first().is_some_and(|first| line.number < *first)
}

pub(super) struct Entry<'a> {
    pub(super) line: &'a Line,
    pub(super) place: Place,
    /// Its texts before the days, and all of them as its name and its key. Without any, both are
    /// empty.
    pub(super) names: Vec<String>,
    pub(super) name: String,
    pub(super) key: String,
    pub(super) days: Days,
    /// The days whose cell can't be read, and those whose amount was rounded: a bit for each.
    pub(super) unread: u32,
    pub(super) rounded: u32,
    /// How many days have more than a 0 or a dash, even if it can't be read.
    pub(super) amounts: usize,
    pub(super) has_amounts: bool,
    /// `None` when it has none that can be read.
    pub(super) total: Option<i64>,
    pub(super) refers: Option<Refers>,
    pub(super) beside: Beside,
    /// Whether its days are the sum of those of all the rows below it, or of some beside it.
    pub(super) adds_up_others: bool,
}

impl<'a> Entry<'a> {
    pub(super) fn new(
        sheet: &'a SheetLines,
        columns: Columns,
        (line, place): (&'a Line, Place),
        currency: Currency,
    ) -> Self {
        let names = columns.names(line);
        let name = names.join(" ");
        let days_where = |is_so: &dyn Fn(&Cell) -> bool| {
            let days = columns.days(line).filter(|(_, _, cell)| is_so(cell));
            days.fold(0_u32, |bits, (day, ..)| bits | 1 << day)
        };
        let amounts = days_where(&|cell| !is_nothing(cell, currency));
        let (own_days, refers) = match place {
            Place::OfDays => ([0; 32], None),
            Place::Above | Place::Below => (
                shown(columns, line, currency),
                refers(columns, &sheet.formulas, line),
            ),
        };
        Self {
            line,
            place,
            key: normalize_name(&name),
            names,
            name,
            days: own_days,
            unread: amounts & days_where(&|cell| minor(cell, currency).is_none()),
            rounded: days_where(&|cell| cells::is_rounded(cell, currency)),
            amounts: amounts.count_ones() as usize,
            has_amounts: amounts != 0,
            total: columns.total(line).and_then(|(_, c)| minor(c, currency)),
            refers,
            beside: Beside::Nothing,
            adds_up_others: false,
        }
    }

    pub(super) fn is_of_days(&self) -> bool {
        self.place == Place::OfDays
    }

    pub(super) fn looks_like_heading(&self) -> bool {
        looks_like_heading(&self.name, &self.key)
    }

    fn is_only_a_total(&self) -> bool {
        !self.has_amounts && self.total.is_some_and(|total| total != 0)
    }

    /// Whether it adds up rows above it, or is called or calculated so and has nothing on its days
    /// to lose.
    pub(super) fn is_sum(&self) -> bool {
        self.refers == Some(Refers::SumOfAbove)
            || SUMS.contains(&&*self.key)
            || self.is_only_a_total() && (is_called_a_sum(&self.key) || self.is_other_total())
    }

    /// Whether its total comes from other rows, and isn't what those below it add up to.
    pub(super) fn is_other_total(&self) -> bool {
        self.refers == Some(Refers::Otherwise) && self.beside != Beside::SumOfBelow
    }

    /// Its total, or its own days when it has none.
    pub(super) fn total_or_days(&self) -> i64 {
        self.total.unwrap_or_else(|| sum_of_days(&self.days))
    }
}

pub(super) fn shown(columns: Columns, line: &Line, currency: Currency) -> Days {
    let mut days = [0; 32];
    for (day, _, cell) in columns.days(line) {
        days[usize::from(day)] = minor(cell, currency).unwrap_or(0);
    }
    days
}

pub(super) fn sum_of_days(days: &Days) -> i64 {
    days.iter().copied().fold(0, i64::saturating_add)
}

pub(super) fn minor(cell: &Cell, currency: Currency) -> Option<i64> {
    cells::amount(cell, ',', currency).map(|amount| amount.minor)
}

pub(super) fn is_nothing(cell: &Cell, currency: Currency) -> bool {
    cells::is_dash(cell) || minor(cell, currency) == Some(0)
}

pub(super) fn is_amount(cell: &Cell, currency: Currency) -> bool {
    minor(cell, currency).is_some_and(|amount| amount != 0)
}

/// Whether it is an amount, or was one: a formula without a result, or digits that nobody can read.
pub(super) fn stands_for_amount(cell: &Cell, currency: Currency) -> bool {
    let is_spoiled = || match cell {
        Cell::NoResult => true,
        Cell::Text(text) => {
            text.contains(|c: char| c.is_ascii_digit()) && !text.contains(char::is_alphabetic)
        }
        Cell::Number(_) | Cell::Date(_) => false,
    };
    match minor(cell, currency) {
        Some(amount) => amount != 0,
        None => is_spoiled(),
    }
}

/// What the formulas of a line do with others: those of its days, or of its total when it has no
/// days. `Otherwise` when they don't all do the same.
fn refers(columns: Columns, formulas: &Formulas, line: &Line) -> Option<Refers> {
    let days = columns.days(line);
    let mut days = days.map(|(_, column, _)| formulas.get(line.number, column));
    let Some(first) = days.next() else {
        let (column, _) = columns.total(line)?;
        // From elsewhere, it may be money that says no day.
        let refers = formulas.get(line.number, column);
        return refers.filter(|refers| *refers != Refers::Elsewhere);
    };
    let is_mixed = |day: Option<Refers>| day != first;
    match days.any(is_mixed) {
        true => Some(Refers::Otherwise),
        false => first,
    }
}
