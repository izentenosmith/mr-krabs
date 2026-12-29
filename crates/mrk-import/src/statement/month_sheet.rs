//! One month of the household's workbook: which of its lines are headings, rows or sums, and which
//! rows it can't be sure of (DEC-571, DEC-573). A row is sure only if every line since a certain
//! heading is known: an ordinary row, an empty line or a sum of rows above (DEC-574).

use mrk_domain::category::normalize_name;
use mrk_domain::recurring::Date;
use mrk_money::Currency;

use super::days::{Columns, DayRows, columns_of_all, day_rows, is_number};
use super::entries::{
    Entry, Place, is_above, is_amount, minor, shown, stands_for_amount, sum_of_days,
};
use super::formulas::Formulas;
use super::grid::{Cell, Grid, Line};
use super::headings::{
    Beside, Headings, Kind, Named, is_called_a_sum, is_heading_of_days, is_title, parts_of,
    says_a_part, says_nothing_of_days,
};
use super::sections::{Section, Sections};
use super::sums::compare;
use super::{MAX_NAME_BYTES, MAX_ROWS, Refusal, SheetPart};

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
    pub(super) numbers_outside: usize,
    /// Lines whose sums are left out.
    pub(super) sums: usize,
}

/// A sheet whose headings aren't known yet.
struct Table<'a> {
    columns: Columns,
    has_days: bool,
    /// The heading above its row of days.
    title: Option<String>,
    entries: Vec<Entry<'a>>,
    numbers_outside: usize,
}

/// January to December.
pub(super) fn months(
    sheets: &[SheetLines],
    year: i16,
    currency: Currency,
) -> Result<Vec<Month<'_>>, Refusal> {
    let sizes = sheets.iter().map(|sheet| texts_size(&sheet.grid));
    if sizes.sum::<usize>() > MAX_NAME_BYTES {
        return Err(Refusal::NotATable);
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
    let entries = tables.iter().flat_map(|table| &table.entries);
    let rows = entries.filter(|entry| !entry.is_of_days() && !entry.is_sum());
    // Before they are compared with each other.
    if rows.map(|row| row.amounts).sum::<usize>() > MAX_ROWS as usize {
        return Err(Refusal::TooManyRows);
    }
    for table in &mut tables {
        compare(&mut table.entries, table.columns, currency);
    }
    let entries = tables.iter().flat_map(|table| &table.entries);
    let named = entries.filter(|e| !e.is_of_days() && !e.name.is_empty() && !e.is_sum());
    let headings = Headings::of(named.map(|entry| Named {
        name: &entry.name,
        key: &entry.key,
        beside: entry.beside,
        is_calculated: entry.refers.is_some(),
    }));
    Ok(tables
        .iter()
        .map(|table| table.to_month(&headings))
        .collect())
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
        lines.filter(|line| !has_only_its_year(columns, line, year, currency))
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

/// What is above the first row of days: only titles, unless one of its lines has amounts.
struct Above<'a> {
    /// The heading of the rows below, if there are only titles.
    title: Option<String>,
    rows: Vec<&'a Line>,
    titles: Vec<&'a Line>,
}

impl<'a> Above<'a> {
    fn of(lines: Vec<&'a Line>, columns: Columns, year: i16, currency: Currency) -> Self {
        let is_title = |line: &&Line| has_only_its_year(columns, line, year, currency);
        let has_amounts = |line: &&Line| {
            let mut days = columns.days(line);
            !is_title(line) && days.any(|(_, _, c)| stands_for_amount(c, currency))
        };
        if !lines.iter().any(has_amounts) {
            return Self {
                title: title_in(columns, &lines),
                rows: Vec::new(),
                titles: lines,
            };
        }
        let (titles, rows) = lines.into_iter().partition(is_title);
        Self {
            title: None,
            rows,
            titles,
        }
    }
}

impl<'a> Table<'a> {
    fn new(
        sheet: &'a SheetLines,
        columns: Columns,
        day_rows: &[u32],
        year_and_currency: (i16, Currency),
    ) -> Self {
        let (year, currency) = year_and_currency;
        let lines = sheet.grid.lines.iter();
        let (above, mut lines): (Vec<&Line>, Vec<&Line>) =
            lines.partition(|line| is_above(line, day_rows));
        let Above {
            title,
            rows: rows_above,
            mut titles,
        } = Above::of(above, columns, year, currency);
        if day_rows.is_empty() {
            // Nothing says where its rows begin, so only its first lines can be titles.
            let is_title = |line: &&&Line| has_only_its_year(columns, line, year, currency);
            let first_row = lines.iter().take_while(is_title).count();
            titles.extend(lines.drain(..first_row));
        }
        let entries: Vec<Entry> = rows_above
            .into_iter()
            .chain(lines)
            .map(|line| (line, Place::of(line, columns, day_rows, currency)))
            .map(|line| Entry::new(sheet, columns, line, currency))
            .collect();
        let of_titles = titles.iter().flat_map(|line| line.cells());
        let of_titles = of_titles.filter(|(_, cell)| is_number(cell)).count();
        let rows = entries.iter().filter(|entry| !entry.is_of_days());
        let of_rows: usize = rows.map(|e| columns.numbers_outside(e.line)).sum();
        Self {
            columns,
            has_days: !day_rows.is_empty(),
            title,
            numbers_outside: of_titles + of_rows,
            entries,
        }
    }

    fn to_month(&self, headings: &Headings) -> Month<'a> {
        let columns = self.columns;
        let states_totals = self.states_totals(headings);
        let mut reading = Sections::new();
        if let Some(title) = &self.title {
            reading.start(title, &normalize_name(title), false);
        }
        let begins_expenses = |entry: &Entry| begins_expenses(entry, headings);
        let last_of_expenses = self.entries.iter().rposition(begins_expenses);
        for (at, entry) in self.entries.iter().enumerate() {
            if entry.is_of_days() {
                match is_heading_of_days(&entry.key) {
                    true => reading.start(&entry.name, &entry.key, false),
                    false => reading.days_without_heading(&entry.key),
                }
                continue;
            }
            if entry.is_sum() {
                reading.sum(entry);
                continue;
            }
            let has_its_own = matches!(entry.beside, Beside::Something | Beside::Unclear);
            match headings.kind(&entry.key) {
                Kind::Heading if !has_its_own => {
                    let is_expense_later = last_of_expenses.is_some_and(|last| at < last);
                    let may_be_income = reading.is_unknown_in_income(entry, is_expense_later);
                    reading.heading(entry, may_be_income);
                }
                Kind::HeadingOrRow if !has_its_own => reading.heading(entry, true),
                Kind::Title if !has_its_own => {
                    reading.sums += usize::from(entry.beside == Beside::SumOfBelow);
                    reading.may_be_any();
                }
                kind if entry.beside == Beside::SumOfBelow
                    && (!entry.has_amounts
                        || kind == Kind::RowOrHeading && entry.looks_like_heading()) =>
                {
                    reading.may_begin_at(entry);
                    reading.sums += 1;
                }
                _ if reading.adds_up_totals(entry) => {
                    reading.sums += 1;
                    reading.may_be_any();
                }
                kind => self.row(entry, kind, states_totals, &mut reading),
            }
        }
        Month {
            columns,
            has_days: self.has_days,
            numbers_outside: self.numbers_outside,
            sums: reading.sums,
            sections: reading.finish(),
        }
    }

    /// Whatever is no heading and no sum: an amount, that may be unsure or leave those below so.
    fn row(&self, entry: &Entry<'a>, kind: Kind, states_totals: bool, reading: &mut Sections<'a>) {
        let lacks_total = states_totals && self.columns.total(entry.line).is_none();
        let is_empty = entry.key.is_empty() && entry.beside == Beside::Nothing;
        let is_ordinary = kind == Kind::Row
            && entry.names.len() < 2
            && entry.beside != Beside::Unclear
            && !lacks_total
            && !entry.adds_up_others;
        if !is_ordinary && !is_empty {
            reading.may_begin_at(entry);
        }
        let is_sum =
            entry.refers.is_some() || is_called_a_sum(&entry.key) || reading.adds_up(entry);
        let is_unsure = is_sum
            || entry.adds_up_others
            || entry.place == Place::Above
            || entry.names.len() > 1
            || lacks_total;
        reading.row(entry, is_unsure, is_sum || entry.adds_up_others);
        if is_sum {
            reading.may_be_any();
        }
    }

    /// Whether some row says its total, so that one without it stands out.
    fn states_totals(&self, headings: &Headings) -> bool {
        let rows = self
            .entries
            .iter()
            .filter(|e| !e.is_of_days() && !e.is_sum());
        let is_row = |e: &&Entry| {
            let kind = headings.kind(&e.key);
            kind == Kind::Row || kind == Kind::RowOrHeading && !e.looks_like_heading()
        };
        let mut rows = rows.filter(is_row);
        rows.any(|e| self.columns.total(e.line).is_some())
    }
}

/// The heading above the row of days: the nearest name that says something of what is below.
fn title_in(columns: Columns, above: &[&Line]) -> Option<String> {
    let names = above.iter().rev().map(|line| columns.names(line).join(" "));
    let mut names = names.map(|name| (normalize_name(&name), name));
    let (key, name) = names.find(|(key, _)| !says_nothing_of_days(key))?;
    is_heading_of_days(&key).then_some(name)
}

/// Whether a line begins expenses, or may, and says so.
fn begins_expenses(entry: &Entry, headings: &Headings) -> bool {
    let is_heading = match entry.is_of_days() {
        true => is_heading_of_days(&entry.key),
        false if entry.is_sum() => !is_called_a_sum(&entry.key),
        false => matches!(
            headings.kind(&entry.key),
            Kind::Heading | Kind::HeadingOrRow
        ),
    };
    is_heading && says_a_part(&entry.key) && parts_of(&entry.key).contains(&SheetPart::Expense)
}

/// Whether the only number on a line's days is the workbook's year, beside a title or no name, as in
/// "Planilla 2026", and it has no total.
fn has_only_its_year(columns: Columns, line: &Line, year: i16, currency: Currency) -> bool {
    let days = columns.days(line).map(|(_, _, cell)| cell);
    let mut amounts = days.filter_map(|cell| minor(cell, currency));
    let year = Cell::Number(year.to_string().into());
    let is_year = amounts
        .next()
        .is_some_and(|a| Some(a) == minor(&year, currency));
    let is_titled = || {
        let key = normalize_name(&columns.names(line).join(" "));
        key.is_empty() || is_title(&key)
    };
    is_year && amounts.next().is_none() && columns.total(line).is_none() && is_titled()
}
