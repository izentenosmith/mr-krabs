//! The months of the household's workbook: which of the lines of each are headings, rows or sums, and
//! which rows the user must be asked about (DEC-576 to DEC-580, DEC-582).

use std::ops::ControlFlow;

use mrk_domain::category::normalize_name;
use mrk_domain::recurring::Date;
use mrk_money::Currency;

use super::cells::is_dash;
use super::days::{Columns, DayRows, columns_of_all, day_rows, has_digits, is_number};
use super::entries::{
    DayCell, Entry, Place, is_amount, minor, says_money, shown, stands_for_amount, sum_of_days,
};
use super::formulas::Formulas;
use super::grid::{Cell, Grid, Line};
use super::headings::{Beside, Headings};
use super::sections::{Section, Sections};
use super::sums::compare;
use super::words::{is_called_a_sum, is_title};
use super::{HeadingAnswer, HeadingAnswers, MAX_NAME_BYTES, MAX_ROWS, ReadError, Refusal};

/// The lines of a sheet, and what its formulas refer to.
pub(super) struct SheetLines {
    pub(super) grid: Grid,
    pub(super) formulas: Formulas,
}

pub(super) struct Month<'a> {
    pub(super) columns: Columns,
    /// Whether its columns are its own, and not taken from the other months.
    pub(super) has_days: bool,
    pub(super) sections: Vec<Section<'a>>,
    /// The names of its lines without amounts, but for the headings' and the sums'.
    pub(super) unused: Vec<Unused>,
    pub(super) numbers_outside: usize,
    /// Lines whose sums are left out.
    pub(super) sums: usize,
    /// Lines that only have a total.
    pub(super) only_total: usize,
}

pub(super) struct Unused {
    pub(super) line: u32,
    pub(super) name: String,
}

impl<'a> Month<'a> {
    /// What a heading's line has beside its name.
    fn of_heading<'e>(&mut self, entry: &'e Entry<'a>, reading: &mut Sections<'e, 'a>) {
        if entry.has_amounts && entry.refers.is_none() {
            reading.own_amounts(entry);
        } else if entry.beside == Beside::SumOfBelow {
            self.sums += 1;
        } else if entry.has_amounts {
            // Its section has it, and nobody says what it is.
            reading.row(entry, true, true);
        } else if entry.is_only_a_total() && !entry.only_says_names() {
            self.only_total += 1;
        }
    }
}

/// A sheet whose headings aren't known yet.
pub(super) struct Table<'a> {
    columns: Columns,
    has_days: bool,
    /// Where its first row of days is, or 0.
    days_line: u32,
    entries: Vec<Entry<'a>>,
    numbers_outside: usize,
}

/// January to December. `on_sheet` can stop it before each is compared, which takes longest.
pub(super) fn tables<'a>(
    sheets: &'a [SheetLines],
    year: i16,
    currency: Currency,
    on_sheet: &mut dyn FnMut(u32) -> ControlFlow<()>,
) -> Result<Vec<Table<'a>>, ReadError> {
    let sizes = sheets.iter().map(|sheet| texts_size(&sheet.grid));
    if sizes.sum::<usize>() > MAX_NAME_BYTES {
        return Err(Refusal::NotATable.into());
    }
    let own = (1..)
        .zip(sheets)
        .map(|(month, sheet)| day_rows(&sheet.grid, month));
    let own = own.collect::<Result<Vec<DayRows>, Refusal>>()?;
    let others = columns_of_all(&own);
    let tables = (1..).zip(sheets).zip(own).map(|((month, sheet), days)| {
        let columns = days.columns.or(others).ok_or(Refusal::DaysUnreadable)?;
        let is_right = match days.columns {
            Some(_) => !has_unsaid_days(&sheet.grid, &days, (year, month), currency),
            None => fits(&sheet.grid, columns, year, currency),
        };
        if !is_right {
            return Err(Refusal::DaysUnreadable);
        }
        Ok(Table::new(sheet, columns, &days.lines, (year, currency)))
    });
    let mut tables = tables.collect::<Result<Vec<Table>, Refusal>>()?;
    let rows = entries(&tables).filter(|entry| !entry.is_sum());
    // Before they are compared with each other.
    if rows.map(|row| row.cells.len()).sum::<usize>() > MAX_ROWS as usize {
        return Err(Refusal::TooManyRows.into());
    }
    for table in &mut tables {
        if on_sheet(0).is_break() {
            return Err(ReadError::Stopped);
        }
        compare(&mut table.entries, table.columns, currency);
    }
    Ok(tables)
}

/// Which names are headings in the whole year. `with_rejected` has those that the user said are
/// none too.
pub(super) fn headings(
    tables: &[Table],
    answers: &HeadingAnswers,
    with_rejected: bool,
) -> Headings {
    let headings = Headings::of(entries(tables), answers, with_rejected);
    if !headings.need_rows() {
        return headings;
    }
    let months = months(tables, &headings, answers);
    let sections = months.iter().flat_map(|month| &month.sections);
    let used = sections.filter(|section| section.has_amounts_under());
    let used = used.map(|section| &*section.key);
    headings.only_used(&used.collect())
}

/// Every name that can be one, whatever is under it and whatever the user says.
pub(super) fn possible_headings(tables: &[Table]) -> Headings {
    Headings::of(entries(tables), &HeadingAnswers::new(), false)
}

fn entries<'t, 'a>(tables: &'t [Table<'a>]) -> impl Iterator<Item = &'t Entry<'a>> {
    tables.iter().flat_map(|table| &table.entries)
}

pub(super) fn months<'a>(
    tables: &[Table<'a>],
    headings: &Headings,
    answers: &HeadingAnswers,
) -> Vec<Month<'a>> {
    let tables = tables.iter();
    tables
        .map(|table| table.to_month(headings, answers))
        .collect()
}

/// The bytes of a sheet's texts. A number never has many: the library writes its digits.
fn texts_size(grid: &Grid) -> usize {
    let size = |cell: &Cell| match cell {
        Cell::Text(text) => text.len(),
        Cell::Number(_) | Cell::Date(_) | Cell::NoResult => 0,
    };
    let cells = grid.lines.iter().flat_map(|line| line.cells());
    cells.map(|(_, cell)| size(cell)).sum()
}

/// Whether there is an amount on a day that the month has and its row of days doesn't say, or under
/// a date of the next month.
fn has_unsaid_days(grid: &Grid, own: &DayRows, month: (i16, u8), currency: Currency) -> bool {
    let Some(columns) = own.columns else {
        return false;
    };
    let (year, month) = month;
    let has_day = |day: &u32| Date::new(year.into(), month.into(), *day).is_some();
    let days = (28..=31).rev().find(has_day).unwrap_or(28);
    let is_row = |line: &&Line| own.lines.binary_search(&line.number).is_err();
    let mut lines = grid.lines.iter().filter(is_row);
    lines.any(|line| {
        let mut unsaid = columns.unsaid_days(line, days);
        unsaid.any(|cell| matches!(cell, Cell::Date(_)) || stands_for_amount(cell, currency))
    })
}

/// Whether a sheet without a row of days has the columns of the others: some row's days must add up
/// to its total there, no more rows say otherwise and fewer say nothing, unless the sheet has no
/// amounts.
fn fits(grid: &Grid, columns: Columns, year: i16, currency: Currency) -> bool {
    let lines = || {
        let lines = grid.lines.iter();
        lines.filter(|line| !is_only_its_year(columns, line, year, currency))
    };
    let has_amounts = lines().any(|line| {
        let mut cells = columns.days_and_after(line);
        cells.any(|(_, cell)| is_amount(cell, currency))
    });
    let agrees = |line: &Line| {
        // What adds up to a number after the total is all the days: they are somewhere else.
        let mut sum = 0_i64;
        for (column, cell) in columns.days_and_after(line) {
            let amount = minor(cell, currency).unwrap_or(0);
            if columns.is_after_total(column) && sum != 0 && amount == sum {
                return Some(false);
            }
            sum = sum.saturating_add(amount);
        }
        let days = sum_of_days(&shown(columns, line, currency));
        let total = columns.total(line).and_then(|(_, c)| minor(c, currency));
        total.filter(|_| days != 0).map(|total| total == days)
    };
    let (yes, no): (Vec<bool>, Vec<bool>) = lines().filter_map(agrees).partition(|agrees| *agrees);
    let says_nothing = |line: &&Line| {
        let has_days = || shown(columns, line, currency).iter().any(|day| *day != 0);
        agrees(line).is_none() && has_days()
    };
    let silent = lines().filter(says_nothing).count();
    !has_amounts || yes.len() >= no.len() && yes.len() > silent
}

impl<'a> Table<'a> {
    fn new(
        sheet: &'a SheetLines,
        columns: Columns,
        day_rows: &[u32],
        (year, currency): (i16, Currency),
    ) -> Self {
        let is_title = |line: &&Line| {
            // Without a row of days nothing says where its rows begin: only its first lines can be.
            day_rows.is_empty() && is_only_its_year(columns, line, year, currency)
        };
        let titles = sheet.grid.lines.iter().take_while(is_title).count();
        let mut numbers_outside = 0;
        let entries = sheet.grid.lines.iter().enumerate().map(|(at, line)| {
            let place = Place::of(line, columns, day_rows, currency);
            let numbers = columns.numbers_outside(line);
            let (place, cells): (Place, Vec<DayCell>) = match place {
                Place::OfDays => (place, Vec::new()),
                Place::Below if at >= titles => {
                    numbers_outside += numbers;
                    (place, columns.days(line).collect())
                }
                _ => {
                    let (cells, left) = cells_above(columns, line, year, currency);
                    let place = match cells.is_empty() {
                        true => Place::Title,
                        false => Place::Above,
                    };
                    // Nothing reads the total of a title.
                    let total = columns
                        .total(line)
                        .filter(|(_, cell)| is_number(cell) || is_amount(cell, currency));
                    let unread = usize::from(total.is_some() && cells.is_empty());
                    numbers_outside += numbers + left + unread;
                    (place, cells)
                }
            };
            Entry::new(sheet, columns, (line, place), cells, currency)
        });
        let entries = entries.collect();
        Self {
            columns,
            has_days: !day_rows.is_empty(),
            days_line: day_rows.first().copied().unwrap_or(0),
            entries,
            numbers_outside,
        }
    }

    fn to_month(&self, headings: &Headings, answers: &HeadingAnswers) -> Month<'a> {
        let begins = headings.begin_at(&self.entries);
        let states_totals = self.states_totals(&begins);
        let part = |key: &str| match answers.get(key) {
            Some(Some(HeadingAnswer::Part(part))) => Some(*part),
            Some(Some(_)) => None,
            // It has no amounts, or nobody has answered yet.
            _ => headings.said(key),
        };
        let mut reading = Sections::new(self.days_line, part(""));
        let mut month = Month {
            columns: self.columns,
            has_days: self.has_days,
            sections: Vec::new(),
            unused: Vec::new(),
            numbers_outside: self.numbers_outside,
            sums: 0,
            only_total: 0,
        };
        for (entry, begins) in self.entries.iter().zip(begins) {
            if begins {
                reading.heading(entry, part(&entry.short_key));
                month.of_heading(entry, &mut reading);
            } else {
                let is_repeated = headings.is_repeated_by(entry);
                self.other(entry, states_totals, &mut month, &mut reading);
                if is_repeated {
                    reading.close(entry);
                }
            }
        }
        let (sections, subtotals) = reading.finish();
        month.sections = sections;
        month.sums += subtotals;
        month
    }

    /// A line that begins no section: a sum, a name that nothing uses, or a row. Any of them can
    /// close the section.
    fn other<'e>(
        &'e self,
        entry: &'e Entry<'a>,
        states_totals: bool,
        month: &mut Month,
        reading: &mut Sections<'e, 'a>,
    ) {
        let is_subtotal = entry.beside == Beside::SumOfBelow;
        let is_called_so = is_called_a_sum(&entry.key);
        // Before the line is one of its rows.
        let closes = is_called_so || !entry.only_says_names() && reading.is_closed_by(entry);
        let is_left_out =
            entry.is_sum() || !entry.has_amounts && (is_subtotal || reading.adds_up_totals(entry));
        let is_unused = !entry.has_amounts && !is_called_so && !entry.name.is_empty();
        if is_unused && (is_subtotal || !is_left_out) {
            month.unused.push(Unused {
                line: entry.line.number,
                name: entry.name.to_string(),
            });
        }
        if is_left_out {
            month.sums += usize::from(!entry.only_says_names());
        } else if !entry.only_says_names() && (entry.has_amounts || !is_called_so) {
            self.row(entry, states_totals, reading);
            month.only_total += usize::from(entry.is_only_a_total());
        }
        if closes {
            reading.close(entry);
        }
    }

    /// Whatever is no heading and no sum. The user must say what it is when it can be a sum of
    /// others, or when the sheet doesn't place it as the rest.
    fn row(&self, entry: &Entry<'a>, states_totals: bool, reading: &mut Sections<'_, 'a>) {
        let may_be_sum = entry.refers.is_some()
            || is_called_a_sum(&entry.key)
            || entry.adds_up_others
            || entry.beside == Beside::SumOfBelow
            || reading.adds_up(entry);
        let lacks_total = states_totals && self.columns.total(entry.line).is_none();
        let is_unsure =
            may_be_sum || lacks_total || entry.place == Place::Above || entry.names.len() > 1;
        reading.row(entry, is_unsure, may_be_sum);
    }

    /// Whether some row says its total, so that one without it stands out.
    fn states_totals(&self, begins: &[bool]) -> bool {
        let is_row = |e: &Entry| !e.only_says_names() && !e.is_sum() && !is_called_a_sum(&e.key);
        let rows = self.entries.iter().zip(begins);
        let mut rows = rows.filter(|(entry, begins)| !**begins && is_row(entry));
        rows.any(|(row, _)| {
            let total = self.columns.total(row.line);
            total.is_some_and(|(_, cell)| has_digits(cell) || is_dash(cell))
        })
    }
}

/// The day cells of a line above the days that say money, and how many others have figures that
/// nobody reads: those of a line without a name, and the year of the workbook.
fn cells_above(
    columns: Columns,
    line: &Line,
    year: i16,
    currency: Currency,
) -> (Vec<DayCell<'_>>, usize) {
    let of_year = year_of_title(columns, line, year, currency);
    let is_named = !columns.names(line).is_empty();
    let cells = columns.days(line).filter(|(_, at, _)| Some(*at) != of_year);
    let money = cells.filter(|(_, _, cell)| says_money(cell, currency));
    let (read, left): (Vec<DayCell>, Vec<DayCell>) =
        money.partition(|(_, _, cell)| is_named || stands_for_amount(cell, currency));
    (read, left.len() + usize::from(of_year.is_some()))
}

/// Where the only amount on a line's days is, if it is the workbook's year beside a title or no
/// name, as in "Planilla 2026", and the line has no total.
fn year_of_title(columns: Columns, line: &Line, year: i16, currency: Currency) -> Option<u32> {
    let amounts = columns.days(line);
    let mut amounts = amounts.filter_map(|(_, at, cell)| Some((at, minor(cell, currency)?)));
    let (at, amount) = amounts.next()?;
    let year = Cell::Number(year.to_string().into());
    let is_titled = || {
        let key = normalize_name(&columns.names(line).join(" "));
        key.is_empty() || is_title(&key)
    };
    let is_year = Some(amount) == minor(&year, currency)
        && amounts.next().is_none()
        && columns.total(line).is_none()
        && is_titled();
    is_year.then_some(at)
}

/// Whether a line has nothing else on its days that says money.
fn is_only_its_year(columns: Columns, line: &Line, year: i16, currency: Currency) -> bool {
    let of_year = year_of_title(columns, line, year, currency);
    let mut others = columns.days(line).filter(|(_, at, _)| Some(*at) != of_year);
    of_year.is_some() && !others.any(|(_, _, cell)| says_money(cell, currency))
}
