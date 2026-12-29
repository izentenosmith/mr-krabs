//! The lines of a month of the household's workbook, each with what its own cells say.

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::cells;
use super::days::Columns;
use super::formulas::{Formulas, Refers};
use super::grid::{Cell, Line};
use super::headings::{Beside, is_called_a_sum, is_known_heading, looks_like_heading};
use super::month_sheet::SheetLines;
use super::row_names::short_key;

/// The names, as keys, of a row that adds others up.
pub(super) const SUMS: [&str; 2] = ["total", "totales"];

/// What the cells of a line's days say, by day, in the currency's units.
pub(super) type Days = [i64; 32];

/// Where a line is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Above the first row of days, with some amount.
    Above,
    /// There, or on the first lines of a sheet without that row: it only says what things are.
    Title,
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

/// A day's cell: its day, its column and what it has.
pub(super) type DayCell<'a> = (u8, u32, &'a Cell);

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
    /// The key of its name without remarks, by which it can be a heading.
    pub(super) short_key: String,
    pub(super) looks_like_heading: bool,
    /// Whether it does, and its words say its part.
    pub(super) is_known_heading: bool,
    /// Those of its days that have more than a 0 or a dash.
    pub(super) cells: Vec<DayCell<'a>>,
    pub(super) days: Days,
    /// The days whose cell can't be read, and those whose amount was rounded: a bit for each.
    pub(super) unread: u32,
    pub(super) rounded: u32,
    /// Whether it has some of those cells, even if none can be read.
    pub(super) has_amounts: bool,
    /// `None` when it has none that can be read.
    pub(super) total: Option<i64>,
    pub(super) refers: Option<Refers>,
    /// The lines that its formulas name, from the first to the last of each run. `None` when it
    /// isn't known which.
    pub(super) sources: Option<Vec<(i64, i64)>>,
    pub(super) beside: Beside,
    /// Whether its days are the sum of those of all the rows below it, or of some beside it.
    pub(super) adds_up_others: bool,
}

impl<'a> Entry<'a> {
    /// Of a line and what its days have.
    pub(super) fn new(
        sheet: &'a SheetLines,
        columns: Columns,
        (line, place): (&'a Line, Place),
        mut cells: Vec<DayCell<'a>>,
        currency: Currency,
    ) -> Self {
        let names = columns.names(line);
        let name = names.join(" ");
        let short_key = short_key(&name);
        cells.retain(|(_, _, cell)| !is_nothing(cell, currency));
        let days_where = |is_so: &dyn Fn(&Cell) -> bool| {
            let days = cells.iter().filter(|(_, _, cell)| is_so(cell));
            days.fold(0_u32, |bits, (day, ..)| bits | 1 << day)
        };
        let mut days = [0; 32];
        for (day, _, cell) in &cells {
            days[usize::from(*day)] = minor(cell, currency).unwrap_or(0);
        }
        let formulas = &sheet.formulas;
        let (refers, sources) = match place {
            Place::OfDays => (None, None),
            _ => (
                refers(columns, formulas, line, currency),
                sources(columns, formulas, line),
            ),
        };
        Self {
            line,
            place,
            key: normalize_name(&name),
            looks_like_heading: looks_like_heading(&name, &short_key),
            is_known_heading: is_known_heading(&name, &short_key),
            short_key,
            names,
            name,
            days,
            unread: days_where(&|cell| minor(cell, currency).is_none()),
            rounded: days_where(&|cell| cells::is_rounded(cell, currency)),
            has_amounts: !cells.is_empty(),
            cells,
            total: columns.total(line).and_then(|(_, c)| minor(c, currency)),
            refers,
            sources,
            beside: Beside::Nothing,
            adds_up_others: false,
        }
    }

    /// Whether it is no row, whatever it says.
    pub(super) fn only_says_names(&self) -> bool {
        matches!(self.place, Place::OfDays | Place::Title)
    }

    /// Whether it is where a heading's rows end: a name that looks like one, with nothing of its own.
    pub(super) fn begins_a_section(&self) -> bool {
        let is_free =
            matches!(self.beside, Beside::Nothing | Beside::SumOfBelow) || self.is_known_heading;
        !self.has_amounts && self.looks_like_heading && is_free
    }

    pub(super) fn is_only_a_total(&self) -> bool {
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

/// Whether a cell above the days is money: what stands for an amount, or digits with words that
/// don't say a date.
pub(super) fn says_money(cell: &Cell, currency: Currency) -> bool {
    let has_a_figure =
        |text: &str| text.contains(|c: char| c.is_ascii_digit()) && !says_a_date(text);
    stands_for_amount(cell, currency) || matches!(cell, Cell::Text(text) if has_a_figure(text))
}

/// Whether the numbers of a text are of a date, as in "Semana 1", "3 de junio" or "Año 2026".
fn says_a_date(text: &str) -> bool {
    const WORDS: [&str; 11] = [
        "año",
        "dia",
        "dias",
        "lunes",
        "martes",
        "miercoles",
        "jueves",
        "viernes",
        "sabado",
        "domingo",
        "semana",
    ];
    let key = normalize_name(text);
    let words = || {
        let words = key.split(|c: char| !c.is_alphanumeric());
        words.filter(|word| !word.is_empty())
    };
    let is_month = |word: &str| {
        let mut months = super::workbook::MONTHS.iter();
        months.any(|month| *month == word || month[..3] == *word)
    };
    let is_year =
        |word: &str| word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
    let mut numbers = words().filter(|word| word.contains(|c: char| c.is_ascii_digit()));
    let has_a_date = words().any(|word| WORDS.contains(&word) || is_month(word));
    !text.contains('$') && (has_a_date || numbers.all(is_year))
}

/// What the formulas of a line do with others: those of its days, or of its total when it has no
/// days. `Otherwise` when they don't all do the same. A 0 or a dash that nobody calculated says
/// nothing.
fn refers(
    columns: Columns,
    formulas: &Formulas,
    line: &Line,
    currency: Currency,
) -> Option<Refers> {
    let days = columns.days(line);
    let days = days.map(|(_, column, cell)| (formulas.get(line.number, column), cell));
    let days = days.filter(|(refers, cell)| refers.is_some() || !is_nothing(cell, currency));
    let mut days = days.map(|(refers, _)| refers);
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

/// The lines that the formulas of a line name, those of its days and of its total.
fn sources(columns: Columns, formulas: &Formulas, line: &Line) -> Option<Vec<(i64, i64)>> {
    let total = columns.total(line).map(|(column, _)| column);
    let cells = columns.days(line).map(|(_, column, _)| column).chain(total);
    let mut sources = Vec::new();
    for column in cells {
        if let Some(of_cell) = formulas.sources(line.number, column) {
            sources.extend(of_cell.lines()?);
        }
    }
    sources.sort_unstable();
    sources.dedup();
    Some(sources)
}
