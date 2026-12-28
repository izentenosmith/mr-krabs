//! One month of the household's workbook: where its days and its total are, and which of its lines
//! are headings.

use std::collections::HashSet;

use mrk_domain::category::normalize_name;

use super::grid::{Cell, Grid, Line};
use super::{Refusal, SheetPart};

const LAST_DAY: u32 = 31;
/// The names, as keys, of a row that adds others up.
const SUMS: [&str; 2] = ["total", "totales"];

/// Where a sheet has its days and its total. The names come before.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Columns {
    first_day: u32,
    total: Option<u32>,
}

impl Columns {
    /// Of the row of days: 1 to 31, one after another.
    fn of(line: &Line) -> Option<Self> {
        let says = |column, day: u32| {
            line.cell(column)
                .is_some_and(|c| c.text() == day.to_string())
        };
        let are_days = |first: &u32| (0..LAST_DAY).all(|n| says(first + n, n + 1));
        let first_day = line.cells().map(|(column, _)| column).find(are_days)?;
        let mut after = line.cells().filter(|(at, _)| *at >= first_day + LAST_DAY);
        let total = after.find(|(_, cell)| normalize_name(&cell.text()).starts_with("total"));
        Some(Self {
            first_day,
            total: total.map(|(column, _)| column),
        })
    }

    fn day(self, column: u32) -> Option<u8> {
        let day = column.checked_sub(self.first_day)? + 1;
        u8::try_from(day).ok().filter(|_| day <= LAST_DAY)
    }

    /// The cells of a line's days, each with its day and its column.
    pub(super) fn days(self, line: &Line) -> impl Iterator<Item = (u8, u32, &Cell)> {
        let cells = line.cells();
        cells.filter_map(move |(column, cell)| Some((self.day(column)?, column, cell)))
    }

    pub(super) fn total(self, line: &Line) -> Option<&Cell> {
        line.cell(self.total?)
    }

    /// As the sheet writes it, but for its spaces.
    fn name(self, line: &Line) -> Option<String> {
        let before = line
            .cells()
            .take_while(|(column, _)| *column < self.first_day);
        let mut texts = before.map(|(_, cell)| cell.text());
        let name = texts.find(|text| !text.is_empty())?;
        Some(name.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn numbers_outside(self, line: &Line) -> usize {
        let is_outside = |column: u32| {
            column >= self.first_day && self.day(column).is_none() && Some(column) != self.total
        };
        let numbers = line.cells().filter(|(_, cell)| is_number(cell));
        numbers.filter(|(column, _)| is_outside(*column)).count()
    }
}

fn is_number(cell: &Cell) -> bool {
    matches!(cell, Cell::Number(_))
}

pub(super) struct Month<'a> {
    pub(super) columns: Columns,
    /// Whether its columns are its own, and not taken from the other months.
    pub(super) has_days: bool,
    pub(super) sections: Vec<Section<'a>>,
    pub(super) numbers_outside: u32,
    /// Lines left out because they add others up.
    pub(super) sums: u32,
}

/// A heading and the rows under it.
pub(super) struct Section<'a> {
    /// `None` for the rows above the first one.
    pub(super) heading: Option<String>,
    pub(super) part: SheetPart,
    pub(super) rows: Vec<SheetRow<'a>>,
}

pub(super) struct SheetRow<'a> {
    pub(super) line: &'a Line,
    pub(super) name: Option<String>,
}

/// A sheet whose headings aren't known yet.
struct Table<'a> {
    columns: Columns,
    has_days: bool,
    lines: Vec<(&'a Line, Option<String>)>,
    numbers_outside: usize,
    sums: usize,
}

pub(super) fn months(grids: &[Grid]) -> Result<Vec<Month<'_>>, Refusal> {
    let own: Vec<Option<(u32, Columns)>> = grids.iter().map(row_of_days).collect();
    let others = columns_of_all(&own);
    let tables = grids.iter().zip(own).map(|(grid, own)| {
        let (number, columns) = match (own, others) {
            (Some(own), _) => own,
            (None, Some(others)) => (0, others),
            (None, None) => return Err(Refusal::SheetsMissing),
        };
        Ok(Table::new(grid, number, columns, own.is_some()))
    });
    let tables = tables.collect::<Result<Vec<Table>, Refusal>>()?;
    let rows_in_capitals = rows_in_capitals(&tables);
    Ok(tables
        .into_iter()
        .map(|t| t.into_month(&rows_in_capitals))
        .collect())
}

/// The number of the line that says the days, and what it says.
fn row_of_days(grid: &Grid) -> Option<(u32, Columns)> {
    let mut lines = grid.lines.iter();
    lines.find_map(|line| Some((line.number, Columns::of(line)?)))
}

/// `None` when they don't all say the same, or none says it.
fn columns_of_all(own: &[Option<(u32, Columns)>]) -> Option<Columns> {
    let mut known = own.iter().flatten().map(|(_, columns)| *columns);
    let first = known.next()?;
    known.all(|columns| columns == first).then_some(first)
}

/// The names in capitals that have something beside them in some month: headings have nothing.
fn rows_in_capitals(tables: &[Table]) -> HashSet<String> {
    let mut rows = HashSet::new();
    for table in tables {
        for (line, name) in &table.lines {
            let name = name.as_deref().filter(|name| is_in_capitals(name));
            let has_something =
                table.columns.days(line).next().is_some() || table.columns.total(line).is_some();
            rows.extend(name.filter(|_| has_something).map(normalize_name));
        }
    }
    rows
}

fn is_in_capitals(name: &str) -> bool {
    name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase)
}

impl<'a> Table<'a> {
    /// `days` is the number of the line that says them, or 0. The table starts below it.
    fn new(grid: &'a Grid, days: u32, columns: Columns, has_days: bool) -> Self {
        let above = grid.lines.iter().filter(|line| line.number < days);
        let above: usize = above
            .map(|line| line.cells().filter(|(_, cell)| is_number(cell)).count())
            .sum();
        let lines = grid.lines.iter().filter(|line| line.number > days);
        let beside: usize = lines
            .clone()
            .map(|line| columns.numbers_outside(line))
            .sum();
        let named = lines.map(|line| (line, columns.name(line)));
        let (sums, lines): (Vec<_>, Vec<_>) =
            named.partition(|(_, name)| name.as_deref().is_some_and(is_sum));
        Self {
            columns,
            has_days,
            lines,
            numbers_outside: above + beside,
            sums: sums.len(),
        }
    }

    fn into_month(self, rows_in_capitals: &HashSet<String>) -> Month<'a> {
        let mut sections = Vec::new();
        let mut section = Section {
            heading: None,
            part: SheetPart::Expense,
            rows: Vec::new(),
        };
        for (line, name) in self.lines {
            let key = name.as_deref().filter(|name| is_in_capitals(name));
            let key = key.map(normalize_name);
            match key.filter(|key| !rows_in_capitals.contains(key)) {
                Some(key) => {
                    let next = Section {
                        heading: name,
                        part: part_of(&key),
                        rows: Vec::new(),
                    };
                    sections.push(std::mem::replace(&mut section, next));
                }
                None => section.rows.push(SheetRow { line, name }),
            }
        }
        sections.push(section);
        Month {
            columns: self.columns,
            has_days: self.has_days,
            sections,
            numbers_outside: u32::try_from(self.numbers_outside).unwrap_or(u32::MAX),
            sums: u32::try_from(self.sums).unwrap_or(u32::MAX),
        }
    }
}

fn is_sum(name: &str) -> bool {
    SUMS.contains(&normalize_name(name).as_str())
}

/// By the words of a heading's key.
fn part_of(heading: &str) -> SheetPart {
    let has = |known: &[&str]| {
        let mut words = heading.split(|c: char| !c.is_alphanumeric());
        words.any(|word| known.contains(&word))
    };
    if has(&["ingreso", "ingresos"]) {
        SheetPart::Income
    } else if has(&["ahorro", "ahorros", "inversion", "inversiones"]) {
        SheetPart::Savings
    } else {
        SheetPart::Expense
    }
}
