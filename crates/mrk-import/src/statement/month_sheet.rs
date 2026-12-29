//! One month of the household's workbook: which of its lines are headings, rows or sums, and which
//! rows it can't be sure of (DEC-571, DEC-573). A row is sure only if every line since a certain
//! heading is known: an ordinary row, an empty line or a sum of rows above (DEC-574).

use std::collections::{HashMap, HashSet};

use mrk_domain::category::normalize_name;
use mrk_domain::recurring::Date;
use mrk_money::Currency;

use super::days::{Columns, DayRows, columns_of_all, day_rows, is_number};
use super::formulas::{Formulas, Refers};
use super::grid::{Cell, Grid, Line};
use super::headings::{
    Beside, Headings, Kind, Named, is_called_a_sum, is_heading_of_days, is_title,
    looks_like_heading, parts_of, says_a_part, says_nothing_of_days,
};
use super::{MAX_NAME_BYTES, Refusal, SheetPart, cells};

/// The names, as keys, of a row that adds others up.
pub(super) const SUMS: [&str; 2] = ["total", "totales"];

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

/// A heading and the rows under it.
pub(super) struct Section<'a> {
    /// `None` for the rows above the first one.
    pub(super) heading: Option<String>,
    /// The likeliest, when some of its rows are unsure.
    pub(super) part: SheetPart,
    pub(super) rows: Vec<SheetRow<'a>>,
}

pub(super) struct SheetRow<'a> {
    pub(super) line: &'a Line,
    pub(super) name: Option<String>,
    /// Whether the user must say what it is.
    pub(super) is_unsure: bool,
}

/// What the cells of a line's days say, by day, in the currency's units.
type Days = [i64; 32];

/// Where a line is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Above the first row of days.
    Above,
    /// It says the days or their weekdays.
    OfDays,
    Below,
}

impl Place {
    fn of(line: &Line, columns: Columns, day_rows: &[u32]) -> Self {
        let is_of_days = day_rows.binary_search(&line.number).is_ok() || columns.are_weekdays(line);
        match is_above(line, day_rows) {
            _ if is_of_days => Self::OfDays,
            true => Self::Above,
            false => Self::Below,
        }
    }
}

fn is_above(line: &Line, day_rows: &[u32]) -> bool {
    day_rows.first().is_some_and(|first| line.number < *first)
}

struct Entry<'a> {
    line: &'a Line,
    place: Place,
    /// Its texts before the days, and all of them as its name and its key. Without any, both are
    /// empty.
    names: Vec<String>,
    name: String,
    key: String,
    days: Days,
    /// Whether some day has more than a 0 or a dash, even if it can't be read.
    has_amounts: bool,
    /// `None` when it has none that can be read.
    total: Option<i64>,
    refers: Option<Refers>,
    beside: Beside,
    /// Whether its days are the sum of those of all the rows below it, or of some beside it.
    adds_up_others: bool,
}

impl<'a> Entry<'a> {
    fn new(
        sheet: &'a SheetLines,
        columns: Columns,
        (line, place): (&'a Line, Place),
        currency: Currency,
    ) -> Self {
        let names = columns.names(line);
        let name = names.join(" ");
        let mut days = columns.days(line);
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
            has_amounts: days.any(|(_, _, cell)| !is_nothing(cell, currency)),
            total: columns.total(line).and_then(|(_, c)| minor(c, currency)),
            refers,
            beside: Beside::Nothing,
            adds_up_others: false,
        }
    }

    fn is_of_days(&self) -> bool {
        self.place == Place::OfDays
    }

    fn looks_like_heading(&self) -> bool {
        looks_like_heading(&self.name, &self.key)
    }

    fn is_only_a_total(&self) -> bool {
        !self.has_amounts && self.total.is_some_and(|total| total != 0)
    }

    /// Whether it adds up rows above it, or is called or calculated so and has nothing on its days
    /// to lose.
    fn is_sum(&self) -> bool {
        self.refers == Some(Refers::SumOfAbove)
            || SUMS.contains(&&*self.key)
            || self.is_only_a_total() && (is_called_a_sum(&self.key) || self.is_other_total())
    }

    /// Whether its total comes from other rows, and isn't what those below it add up to.
    fn is_other_total(&self) -> bool {
        self.refers == Some(Refers::Otherwise) && self.beside != Beside::SumOfBelow
    }

    /// Its total, or its own days when it has none.
    fn total_or_days(&self) -> i64 {
        self.total.unwrap_or_else(|| sum_of_days(&self.days))
    }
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
    let own = (1..)
        .zip(sheets)
        .map(|(month, sheet)| day_rows(&sheet.grid, month));
    let own = own.collect::<Result<Vec<DayRows>, Refusal>>()?;
    let others = columns_of_all(&own);
    let mut names_size = 0;
    let tables = (1..).zip(sheets).zip(own).map(|((month, sheet), days)| {
        let columns = days.columns.or(others).ok_or(Refusal::DaysUnreadable)?;
        let is_right = match days.columns {
            Some(_) => !has_unsaid_days(&sheet.grid, columns, (year, month), currency),
            None => fits(&sheet.grid, columns, year, currency),
        };
        if !is_right {
            return Err(Refusal::DaysUnreadable);
        }
        let sizes = sheet.grid.lines.iter().map(|line| columns.names_size(line));
        names_size += sizes.sum::<usize>();
        if names_size > MAX_NAME_BYTES {
            return Err(Refusal::NotATable);
        }
        Ok(Table::new(sheet, columns, &days.lines, (year, currency)))
    });
    let tables = tables.collect::<Result<Vec<Table>, Refusal>>()?;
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

/// Whether there is an amount on a day that the month has and its row of days doesn't say.
fn has_unsaid_days(grid: &Grid, columns: Columns, month: (i16, u8), currency: Currency) -> bool {
    let (year, month) = month;
    let has_day = |day: &u32| Date::new(year.into(), month.into(), *day).is_some();
    let days = (28..=31).rev().find(has_day).unwrap_or(28);
    let mut lines = grid.lines.iter();
    lines.any(|line| {
        let mut unsaid = columns.unsaid_days(line, days);
        unsaid.any(|cell| matches!(cell, Cell::Date(_)) || stands_for_amount(cell, currency))
    })
}

/// Whether a sheet without a row of days has the columns of the others: some row's days must add up
/// to its total there, and no more rows say otherwise, unless the sheet has no amounts.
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
    !has_amounts || !yes.is_empty() && yes.len() >= no.len()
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
        let (above, lines): (Vec<&Line>, Vec<&Line>) =
            lines.partition(|line| is_above(line, day_rows));
        let Above {
            title,
            rows: rows_above,
            titles,
        } = Above::of(above, columns, year, currency);
        let mut entries: Vec<Entry> = rows_above
            .into_iter()
            .chain(lines)
            .map(|line| (line, Place::of(line, columns, day_rows)))
            .map(|line| Entry::new(sheet, columns, line, currency))
            .collect();
        // The rows between each line and the next name that looks like a heading.
        let mut below = SumOfRows::default();
        for entry in entries.iter_mut().rev() {
            entry.beside = beside(columns, entry, &below, currency);
            entry.adds_up_others = below.is(&entry.days);
            if entry.is_of_days() || entry.looks_like_heading() {
                below = SumOfRows::default();
            } else if !entry.is_sum() {
                below.add(entry);
            }
        }
        // One sum may hide another until it is known, so they are looked for in both directions.
        mark_sums_of_run(entries.iter_mut());
        mark_sums_of_run(entries.iter_mut().rev());
        mark_sums_of_run(entries.iter_mut());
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
                kind => {
                    let lacks_total = states_totals && columns.total(entry.line).is_none();
                    let is_empty = entry.key.is_empty() && entry.beside == Beside::Nothing;
                    let is_ordinary = kind == Kind::Row
                        && entry.names.len() < 2
                        && entry.beside != Beside::Unclear
                        && !lacks_total
                        && !entry.adds_up_others;
                    if !is_ordinary && !is_empty {
                        reading.may_begin_at(entry);
                    }
                    let is_sum = entry.refers.is_some()
                        || is_called_a_sum(&entry.key)
                        || reading.adds_up(&entry.days);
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

/// The sections of a month, as its lines are gone through.
struct Sections<'a> {
    done: Vec<Section<'a>>,
    open: Section<'a>,
    /// The parts that the next row can be of. One is known.
    parts: Vec<SheetPart>,
    /// Whether the last heading that says a part is of income.
    is_in_income: bool,
    of_section: SumOfRows,
    of_sheet: SumOfRows,
    of_parts: HashMap<SheetPart, SumOfRows>,
    /// Of the sections before, by their days: whether some had more than one row.
    earlier: HashMap<Days, bool>,
    /// The totals of those with more than one.
    earlier_totals: HashSet<i64>,
    /// Lines left out because they add others up.
    sums: usize,
}

const PARTS: [SheetPart; 3] = [SheetPart::Income, SheetPart::Expense, SheetPart::Savings];

impl<'a> Sections<'a> {
    fn new() -> Self {
        Self {
            done: Vec::new(),
            open: Section {
                heading: None,
                part: SheetPart::Expense,
                rows: Vec::new(),
            },
            parts: PARTS.to_vec(),
            is_in_income: false,
            of_section: SumOfRows::default(),
            of_sheet: SumOfRows::default(),
            of_parts: HashMap::new(),
            earlier: HashMap::new(),
            earlier_totals: HashSet::new(),
            sums: 0,
        }
    }

    fn start(&mut self, heading: &str, key: &str, may_be_row: bool) {
        let parts = parts_of(key);
        if !may_be_row {
            self.parts.clear();
            self.is_in_income = false;
        }
        self.is_in_income |= parts.contains(&SheetPart::Income);
        parts.iter().for_each(|part| self.may_be_of(*part));
        let next = Section {
            heading: Some(heading.to_owned()),
            part: parts[0],
            rows: Vec::new(),
        };
        self.done.push(std::mem::replace(&mut self.open, next));
        let section = std::mem::take(&mut self.of_section);
        if section.rows > 0 {
            *self.earlier.entry(section.days).or_default() |= section.rows > 1;
        }
        if section.rows > 1 {
            self.earlier_totals.insert(section.total);
        }
    }

    fn heading(&mut self, entry: &Entry, may_be_row: bool) {
        self.sums += usize::from(entry.beside == Beside::SumOfBelow);
        self.start(&entry.name, &entry.key, may_be_row);
    }

    /// Whether a heading that says no part may be of the income it is in (DEC-574): right after its
    /// heading, or with one of expenses still to come.
    fn is_unknown_in_income(&self, entry: &Entry, is_expense_later: bool) -> bool {
        let is_first = self.open.rows.iter().all(|row| row.name.is_none());
        self.is_in_income && !says_a_part(&entry.key) && (is_expense_later || is_first)
    }

    /// A line left out because it adds others up. After one that closes a section, nobody says what
    /// comes until the next heading.
    fn sum(&mut self, entry: &Entry) {
        self.sums += 1;
        if is_called_a_sum(&entry.key) {
            self.may_be_any();
        } else if entry.is_other_total() && entry.looks_like_heading() {
            self.start(&entry.name, &entry.key, true);
        } else if entry.refers != Some(Refers::SumOfAbove) || self.is_of_all(entry) {
            self.may_be_any();
        }
    }

    /// Whether it adds up every row so far, of the open section, of a part or of the sheet.
    fn is_of_all(&self, entry: &Entry) -> bool {
        self.sums_so_far().any(|sum| match entry.has_amounts {
            true => sum.days == entry.days,
            false => Some(sum.total) == entry.total,
        })
    }

    /// Below other rows, or with a name that isn't understood, nobody says what is under it.
    fn days_without_heading(&mut self, key: &str) {
        if !self.open.rows.is_empty() || !says_nothing_of_days(key) {
            self.may_be_any();
        }
    }

    /// Under what may be a heading, or have one beside it, the part may be another from here on.
    fn may_begin_at(&mut self, entry: &Entry) {
        let keys = entry.names.iter().map(|name| normalize_name(name));
        for key in keys.chain([entry.key.clone()]) {
            parts_of(&key).iter().for_each(|part| self.may_be_of(*part));
        }
    }

    fn may_be_any(&mut self) {
        PARTS.iter().for_each(|part| self.may_be_of(*part));
    }

    fn may_be_of(&mut self, part: SheetPart) {
        if !self.parts.contains(&part) {
            self.parts.push(part);
        }
    }

    /// Whether these days are the sum of rows before them: of a section, of all those of a part or
    /// of the sheet.
    fn adds_up(&self, days: &Days) -> bool {
        let is_earlier = |has_rows: &bool| is_sum_of(days, *has_rows);
        self.sums_so_far().any(|sum| sum.is(days)) || self.earlier.get(days).is_some_and(is_earlier)
    }

    /// The same of a line that only has its total.
    fn adds_up_totals(&self, entry: &Entry) -> bool {
        let Some(total) = entry.total.filter(|t| *t != 0 && !entry.has_amounts) else {
            return false;
        };
        self.sums_so_far()
            .any(|sum| sum.rows > 1 && sum.total == total)
            || self.earlier_totals.contains(&total)
    }

    /// Of the open section, of each part and of the sheet.
    fn sums_so_far(&self) -> impl Iterator<Item = &SumOfRows> {
        let parts = self.of_parts.values();
        parts.chain([&self.of_section, &self.of_sheet])
    }

    fn row(&mut self, entry: &Entry<'a>, is_unsure: bool, is_sum: bool) {
        if !is_sum {
            self.of_section.add(entry);
            self.of_sheet.add(entry);
            self.of_parts.entry(self.open.part).or_default().add(entry);
        }
        self.open.rows.push(SheetRow {
            line: entry.line,
            name: (!entry.name.is_empty()).then(|| entry.name.clone()),
            is_unsure: is_unsure || self.parts.len() > 1,
        });
    }

    fn finish(mut self) -> Vec<Section<'a>> {
        self.done.push(self.open);
        self.done
    }
}

/// Some rows added up, day by day.
#[derive(Default)]
struct SumOfRows {
    days: Days,
    total: i64,
    /// Those with some amount.
    rows: u32,
}

impl SumOfRows {
    fn add(&mut self, entry: &Entry) {
        self.rows += u32::from(entry.days.iter().any(|amount| *amount != 0));
        self.total = self.total.saturating_add(entry.total_or_days());
        for (sum, amount) in self.days.iter_mut().zip(entry.days) {
            *sum = sum.saturating_add(amount);
        }
    }

    fn is(&self, days: &Days) -> bool {
        *days == self.days && is_sum_of(days, self.rows > 1)
    }
}

/// Marks each row whose days are the sum of two or more rows right before it, in the order given,
/// but for other sums.
fn mark_sums_of_run<'e, 'a: 'e>(entries: impl Iterator<Item = &'e mut Entry<'a>>) {
    let (mut days, mut rows): (Days, u32) = ([0; 32], 0);
    // What was added up at each row, and how many of them had amounts. Only a difference is used,
    // so one too large to add does no harm.
    let mut before = HashMap::from([(days, rows)]);
    let is_row = |entry: &&mut Entry| {
        let has_amounts = entry.days.iter().any(|amount| *amount != 0);
        has_amounts && !entry.is_sum() && entry.beside != Beside::SumOfBelow
    };
    for entry in entries.filter(is_row) {
        let mut start = days;
        for (sum, amount) in start.iter_mut().zip(entry.days) {
            *sum = sum.wrapping_sub(amount);
        }
        entry.adds_up_others |= before.get(&start).is_some_and(|first| rows - first > 1);
        if !entry.adds_up_others {
            for (sum, amount) in days.iter_mut().zip(entry.days) {
                *sum = sum.wrapping_add(amount);
            }
            rows += 1;
            before.insert(days, rows);
        }
    }
}

/// One amount like another is no sum: there must be two rows, or two days.
fn is_sum_of(days: &Days, has_rows: bool) -> bool {
    let amounts = days.iter().filter(|amount| **amount != 0).count();
    amounts > 0 && (has_rows || amounts > 1)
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

fn shown(columns: Columns, line: &Line, currency: Currency) -> Days {
    let mut days = [0; 32];
    for (day, _, cell) in columns.days(line) {
        days[usize::from(day)] = minor(cell, currency).unwrap_or(0);
    }
    days
}

fn sum_of_days(days: &Days) -> i64 {
    days.iter().copied().fold(0, i64::saturating_add)
}

fn minor(cell: &Cell, currency: Currency) -> Option<i64> {
    cells::amount(cell, ',', currency).map(|amount| amount.minor)
}

fn is_nothing(cell: &Cell, currency: Currency) -> bool {
    cells::is_dash(cell) || minor(cell, currency) == Some(0)
}

fn is_amount(cell: &Cell, currency: Currency) -> bool {
    minor(cell, currency).is_some_and(|amount| amount != 0)
}

/// Whether it is an amount, or was one: a formula without a result, or digits that nobody can read.
fn stands_for_amount(cell: &Cell, currency: Currency) -> bool {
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

/// What a line has beside its name, with the rows below it, up to the next heading.
fn beside(columns: Columns, entry: &Entry, below: &SumOfRows, currency: Currency) -> Beside {
    if entry.refers == Some(Refers::SumOfBelow) {
        return Beside::SumOfBelow;
    }
    if entry.has_amounts {
        return match entry.days.iter().any(|amount| *amount != 0) {
            true => Beside::Something,
            false => Beside::Unclear,
        };
    }
    match columns.total(entry.line) {
        None => return Beside::Nothing,
        Some((_, Cell::NoResult)) => return Beside::EmptyTotal,
        Some((_, cell)) if is_nothing(cell, currency) => return Beside::EmptyTotal,
        Some(_) => {}
    }
    // The same total as one row's proves nothing, unless its name is a heading's.
    let can_be_subtotal = entry.looks_like_heading() || below.rows > 1;
    match can_be_subtotal && entry.total == Some(below.total) {
        true => Beside::SumOfBelow,
        false => Beside::Unclear,
    }
}
