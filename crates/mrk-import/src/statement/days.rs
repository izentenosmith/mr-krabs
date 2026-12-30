//! Where a month's sheet has its days and its total.

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::Refusal;
use super::entries::{SUMS, stands_for_amount};
use super::grid::{Cell, Grid, Line};

const LAST_DAY: u32 = 31;
/// The days of the shortest month, which any row of days has.
const FEWEST_DAYS: u32 = 28;
/// How many days one after another make a line one that says the days, however it does it.
const DAYS_IN_A_ROW: u32 = 7;

/// The names come before the days.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Columns {
    first_day: u32,
    last_day: u32,
    /// Up to where there are no other titles, as if it said 31.
    last_cell: u32,
    /// Up to where its dates go on into the next month.
    last_date: u32,
    total: Option<u32>,
}

impl Columns {
    /// Of a row of days: 1 to the last one of a month, one after another.
    fn of(line: &Line, month: u8) -> Option<Self> {
        let says = |column, day| line.cell(column).and_then(|c| day_of(c, month)) == Some(day);
        let days_from = |first: u32| (0..LAST_DAY).take_while(|n| says(first + n, n + 1)).count();
        let mut starts = line.cells().map(|(column, _)| column);
        let (first_day, days) = starts.find_map(|first| {
            let days = u32::try_from(days_from(first)).ok()?;
            (days >= FEWEST_DAYS).then_some((first, days))
        })?;
        let last_day = first_day + days - 1;
        let is_other_date = |column: &u32| match line.cell(*column) {
            Some(Cell::Date(date)) => date.month() != u32::from(month),
            _ => false,
        };
        let last_date = (last_day + 1..).take_while(is_other_date).last();
        // A day that can't be read is not the end of them.
        let next = line.cell(last_day + 1).filter(|_| last_date.is_none());
        let next = next.map(Cell::text).unwrap_or_default();
        let is_total = normalize_name(&next).starts_with("total");
        if days < LAST_DAY && !is_total && next.contains(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let after = line.cells().filter(|(at, _)| *at > last_day);
        let titles = after.map(|(at, cell)| (at, normalize_name(&cell.text())));
        let totals = titles.filter(|(_, title)| title.starts_with("total"));
        // The first one, but one that only says so goes before a "total acumulado".
        let total = totals.min_by_key(|(_, title)| !SUMS.contains(&title.as_str()));
        let is_free = |column: &u32| line.cell(*column).is_none() || is_other_date(column);
        let unsaid = (last_day + 1..first_day + LAST_DAY).take_while(is_free);
        Some(Self {
            first_day,
            last_day,
            last_cell: unsaid.last().unwrap_or(last_day),
            last_date: last_date.unwrap_or(last_day),
            total: total.map(|(column, _)| column),
        })
    }

    /// Whether another row of days says the same. It may not say where the total is.
    fn agrees(self, other: Self) -> bool {
        self.first_day == other.first_day && (other.total.is_none() || self.total == other.total)
    }

    fn day(self, column: u32) -> Option<u8> {
        let is_day = (self.first_day..=self.last_cell).contains(&column);
        u8::try_from(column.checked_sub(self.first_day)? + 1)
            .ok()
            .filter(|_| is_day)
    }

    /// The cells of a line's days, each with its day and its column. After the last day that is
    /// said, only what may be an amount, or a
    /// date in its place.
    pub(super) fn days(self, line: &Line) -> impl Iterator<Item = (u8, u32, &Cell)> {
        let is_said = move |column| column <= self.last_day;
        let cells = line.cells();
        let cells = cells.filter(move |(at, cell)| {
            is_said(*at) || has_digits(cell) || matches!(cell, Cell::Date(_))
        });
        cells.filter_map(move |(column, cell)| Some((self.day(column)?, column, cell)))
    }

    pub(super) fn total(self, line: &Line) -> Option<(u32, &Cell)> {
        let column = self.total?;
        Some((column, line.cell(column)?))
    }

    /// The texts before its days, but for their spaces, as the sheet writes them. A number or a
    /// date there is no name.
    pub(super) fn names(self, line: &Line) -> Vec<String> {
        let before = line
            .cells()
            .take_while(|(column, _)| *column < self.first_day);
        let texts = before.filter(|(_, cell)| matches!(cell, Cell::Text(_)));
        let texts = texts.map(|(_, cell)| {
            let text = cell.text();
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        });
        texts.filter(|text| !text.is_empty()).collect()
    }

    /// The cells after its days and before its total, up to where a month of `days` would end or
    /// the dates of the next one do.
    pub(super) fn unsaid_days(self, line: &Line, days: u32) -> impl Iterator<Item = &Cell> {
        let end = (self.first_day + days).max(self.last_date + 1);
        let end = self.total.map_or(end, |total| total.min(end));
        (self.last_day + 1..end).filter_map(|column| line.cell(column))
    }

    /// The cells of its days and all those after them, with their columns.
    pub(super) fn days_and_after(self, line: &Line) -> impl Iterator<Item = (u32, &Cell)> {
        line.cells().filter(move |(at, _)| *at >= self.first_day)
    }

    /// Whether a column is after the one of the total.
    pub(super) fn is_after_total(self, column: u32) -> bool {
        self.total.is_some_and(|total| column > total)
    }

    /// Whether a line only has weekdays on its days, in their order and a week of them at least, and
    /// adds nothing up.
    pub(super) fn are_weekdays(self, line: &Line, currency: Currency) -> bool {
        let has_a_week = self.days(line).nth(DAYS_IN_A_ROW as usize - 1).is_some();
        let has_total = self.total(line).is_some_and(|(_, cell)| {
            !matches!(cell, Cell::NoResult) && stands_for_amount(cell, currency)
        });
        // Any day of the week may be the first of the month.
        let are_from = |first: usize| {
            let mut days = self.days(line);
            days.all(|(day, _, cell)| is_weekday(cell, (first + usize::from(day)) % 7))
        };
        has_a_week && !has_total && (0..7).any(are_from)
    }

    /// Numbers that are neither a day's nor the total.
    pub(super) fn numbers_outside(self, line: &Line) -> usize {
        let numbers = line.cells().filter(|(_, cell)| is_number(cell));
        let is_outside = |column| self.day(column).is_none() && Some(column) != self.total;
        numbers.filter(|(column, _)| is_outside(*column)).count()
    }
}

/// Whether a cell has a number, whatever else it says, or had one.
pub(super) fn has_digits(cell: &Cell) -> bool {
    match cell {
        Cell::Number(_) | Cell::NoResult => true,
        Cell::Text(text) => text.contains(|c: char| c.is_ascii_digit()),
        Cell::Date(_) => false,
    }
}

pub(super) fn is_number(cell: &Cell) -> bool {
    matches!(cell, Cell::Number(_))
}

/// Whether it is that day of the week, from Monday: whole, such as "Lunes", or cut to three, two or
/// one of its letters.
fn is_weekday(cell: &Cell, day: usize) -> bool {
    const DAYS: [&str; 7] = [
        "lunes",
        "martes",
        "miercoles",
        "jueves",
        "viernes",
        "sabado",
        "domingo",
    ];
    let word = normalize_name(&cell.text());
    let word = word.trim_end_matches('.');
    let is_cut = (1..=3).contains(&word.len()) && DAYS[day].starts_with(word);
    // An X tells Wednesday from Tuesday.
    word == DAYS[day] || is_cut || word == "x" && DAYS[day] == "miercoles"
}

/// Written `1`, `01` or as a date of that month.
fn day_of(cell: &Cell, month: u8) -> Option<u32> {
    match cell {
        Cell::Date(date) => (date.month() == u32::from(month)).then(|| date.day()),
        Cell::Number(text) | Cell::Text(text) => {
            let text = text.trim();
            let is_short = text.len() <= 2 && text.bytes().all(|b| b.is_ascii_digit());
            text.parse().ok().filter(|_| is_short)
        }
        Cell::NoResult => None,
    }
}

/// The only number of a cell, such as that of `Lun 1`, or the day of any date.
fn number_in(cell: &Cell) -> Option<u32> {
    if let Cell::Date(date) = cell {
        return Some(date.day());
    }
    let text = cell.text();
    let numbers = text.split(|c: char| !c.is_ascii_digit());
    let mut numbers = numbers.filter(|number| !number.is_empty());
    let number = numbers.next()?.parse().ok()?;
    numbers.next().is_none().then_some(number)
}

/// Whether a line says days, though it may not be known where: some of them one after another, from
/// any of them, since one may be missing.
fn seems_of_days(line: &Line) -> bool {
    let (mut last, mut in_a_row) = (None, 0);
    line.cells().any(|(_, cell)| {
        let day = number_in(cell).filter(|day| (1..=LAST_DAY).contains(day));
        in_a_row = match (last, day) {
            (Some(last), Some(day)) if day == last + 1 => in_a_row + 1,
            (_, Some(_)) => 1,
            (_, None) => 0,
        };
        last = day;
        in_a_row == DAYS_IN_A_ROW
    })
}

/// The rows of days of a month's sheet, by their number, and what they say.
pub(super) struct DayRows {
    pub(super) lines: Vec<u32>,
    pub(super) columns: Option<Columns>,
}

/// Refuses one that can't be understood, or that says something else than the first.
pub(super) fn day_rows(grid: &Grid, month: u8) -> Result<DayRows, Refusal> {
    let mut rows = DayRows {
        lines: Vec::new(),
        columns: None,
    };
    for line in grid.lines.iter().filter(|line| seems_of_days(line)) {
        let columns = Columns::of(line, month).ok_or(Refusal::DaysUnreadable)?;
        let first = *rows.columns.get_or_insert(columns);
        if !first.agrees(columns) {
            return Err(Refusal::DaysUnreadable);
        }
        rows.lines.push(line.number);
    }
    Ok(rows)
}

/// Those of a month without a row of days: what all the others say, with the longest of them.
/// `None` when they don't all say the same, or none says it.
pub(super) fn columns_of_all(own: &[DayRows]) -> Option<Columns> {
    let mut known = own.iter().filter_map(|rows| rows.columns);
    let first = known.next()?;
    known.try_fold(first, |longest, columns| {
        let is_same = (longest.first_day, longest.total) == (columns.first_day, columns.total);
        let last_day = longest.last_day.max(columns.last_day);
        is_same.then_some(Columns {
            last_day,
            last_cell: longest.last_cell.min(columns.last_cell).max(last_day),
            ..longest
        })
    })
}
