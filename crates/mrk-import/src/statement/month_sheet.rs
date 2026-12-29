//! One month of the household's workbook: which of its lines are headings, rows or sums, and which
//! rows it can't be sure of (DEC-571, DEC-573).

use std::collections::{HashMap, HashSet};

use mrk_domain::category::normalize_name;
use mrk_domain::recurring::Date;
use mrk_money::Currency;

use super::days::{Columns, DayRows, columns_of_all, day_rows, is_number};
use super::formulas::{Formulas, Refers};
use super::grid::{Cell, Grid, Line};
use super::headings::{
    Beside, Headings, Kind, Named, is_called_a_sum, is_heading_of_days, looks_like_heading,
    parts_of,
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
    OfDays,
    Below,
}

impl Place {
    fn of(line: &Line, day_rows: &[u32]) -> Self {
        match day_rows.first() {
            Some(first) if line.number < *first => Self::Above,
            _ if day_rows.binary_search(&line.number).is_ok() => Self::OfDays,
            _ => Self::Below,
        }
    }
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
        }
    }

    fn is_of_days(&self) -> bool {
        self.place == Place::OfDays
    }

    fn looks_like_heading(&self) -> bool {
        looks_like_heading(&self.name, &self.key)
    }

    /// Whether it adds up rows above it, or is called so and has nothing on its days to lose.
    fn is_sum(&self) -> bool {
        let is_only_a_total = !self.has_amounts && self.total.is_some_and(|total| total != 0);
        self.refers == Some(Refers::SumOfAbove)
            || SUMS.contains(&&*self.key)
            || is_only_a_total && is_called_a_sum(&self.key)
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
            None => fits(&sheet.grid, columns, currency),
        };
        if !is_right {
            return Err(Refusal::DaysUnreadable);
        }
        let sizes = sheet.grid.lines.iter().map(|line| columns.names_size(line));
        names_size += sizes.sum::<usize>();
        if names_size > MAX_NAME_BYTES {
            return Err(Refusal::NotATable);
        }
        Ok(Table::new(sheet, columns, &days.lines, currency))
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
        unsaid.any(|cell| is_amount(cell, currency))
    })
}

/// Whether a sheet without a row of days has the columns of the others: some row's days must add up
/// to its total there, unless the sheet has no amounts.
fn fits(grid: &Grid, columns: Columns, currency: Currency) -> bool {
    let lines = || {
        grid.lines
            .iter()
            .filter(|l| !is_title(columns, l, currency))
    };
    let has_amounts = lines().any(|line| {
        let mut cells = line.cells().filter(|(at, _)| columns.is_from_days(*at));
        cells.any(|(_, cell)| is_amount(cell, currency))
    });
    let is_added_up = |line: &Line| {
        let sum = sum_of_days(&shown(columns, line, currency));
        let total = columns.total(line).and_then(|(_, c)| minor(c, currency));
        sum != 0 && total == Some(sum)
    };
    !has_amounts || lines().any(is_added_up)
}

/// What is above the first row of days: only titles, unless one of its lines has amounts.
struct Above<'a> {
    /// The heading of the rows below, if there are only titles.
    title: Option<String>,
    rows: Vec<&'a Line>,
    titles: Vec<&'a Line>,
}

impl<'a> Above<'a> {
    fn of(lines: Vec<&'a Line>, columns: Columns, currency: Currency) -> Self {
        let has_amounts = |line: &&Line| {
            let mut days = columns.days(line);
            !is_title(columns, line, currency) && days.any(|(_, _, c)| is_amount(c, currency))
        };
        if !lines.iter().any(has_amounts) {
            return Self {
                title: title_in(columns, &lines),
                rows: Vec::new(),
                titles: lines,
            };
        }
        let is_title = |line: &&Line| is_title(columns, line, currency);
        let (titles, rows) = lines.into_iter().partition(is_title);
        Self {
            title: None,
            rows,
            titles,
        }
    }
}

impl<'a> Table<'a> {
    fn new(sheet: &'a SheetLines, columns: Columns, day_rows: &[u32], currency: Currency) -> Self {
        let is_above = |line: &&Line| Place::of(line, day_rows) == Place::Above;
        let (above, lines): (Vec<&Line>, Vec<&Line>) = sheet.grid.lines.iter().partition(is_above);
        let Above {
            title,
            rows: rows_above,
            titles,
        } = Above::of(above, columns, currency);
        let mut entries: Vec<Entry> = rows_above
            .into_iter()
            .chain(lines)
            .map(|line| (line, Place::of(line, day_rows)))
            .map(|line| Entry::new(sheet, columns, line, currency))
            .collect();
        let beside: Vec<Beside> = (0..entries.len())
            .map(|at| beside(columns, &entries[at..], currency))
            .collect();
        for (entry, beside) in entries.iter_mut().zip(beside) {
            entry.beside = beside;
        }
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
        for (at, entry) in self.entries.iter().enumerate() {
            if entry.is_of_days() {
                match is_heading_of_days(&entry.key) {
                    true => reading.start(&entry.name, &entry.key, false),
                    false => reading.days_without_heading(),
                }
                continue;
            }
            if entry.is_sum() {
                reading.sums += 1;
                continue;
            }
            match headings.kind(&entry.key) {
                Kind::Heading => reading.heading(entry, false),
                Kind::HeadingOrRow => reading.heading(entry, true),
                Kind::RowOrHeading
                    if entry.beside == Beside::SumOfBelow && entry.looks_like_heading() =>
                {
                    reading.may_begin_at(entry, true);
                    reading.sums += 1;
                }
                Kind::Row | Kind::RowOrHeading if reading.adds_up_totals(entry) => {
                    reading.sums += 1;
                }
                kind @ (Kind::Row | Kind::RowOrHeading) => {
                    reading.may_begin_at(entry, kind == Kind::RowOrHeading);
                    let adds_up = entry.refers.is_some()
                        || is_called_a_sum(&entry.key)
                        || reading.adds_up(&entry.days)
                        || entry.looks_like_heading() && adds_up_below(&self.entries[at..]);
                    let is_unsure = adds_up
                        || entry.place == Place::Above
                        || entry.names.len() > 1
                        || states_totals && columns.total(entry.line).is_none();
                    reading.row(entry, is_unsure, adds_up);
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
        }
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

    /// Below other rows, nobody says what is under it.
    fn days_without_heading(&mut self) {
        if !self.open.rows.is_empty() {
            PARTS.iter().for_each(|part| self.may_be_of(*part));
        }
    }

    /// Under what may be a heading, or beside one, the part may be another from here on.
    fn may_begin_at(&mut self, entry: &Entry, is_whole: bool) {
        let beside = entry.names.iter().filter(|_| entry.names.len() > 1);
        let beside = beside.map(|name| (name, normalize_name(name)));
        let beside = beside.filter(|(name, key)| looks_like_heading(name, key));
        let keys = beside.map(|(_, key)| key);
        for key in keys.chain(is_whole.then(|| entry.key.clone())) {
            parts_of(&key).iter().for_each(|part| self.may_be_of(*part));
        }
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

/// One amount like another is no sum: there must be two rows, or two days.
fn is_sum_of(days: &Days, has_rows: bool) -> bool {
    let amounts = days.iter().filter(|amount| **amount != 0).count();
    amounts > 0 && (has_rows || amounts > 1)
}

/// The heading above the row of days: the nearest one.
fn title_in(columns: Columns, above: &[&Line]) -> Option<String> {
    above.iter().rev().find_map(|line| {
        let name = columns.names(line).join(" ");
        is_heading_of_days(&normalize_name(&name)).then_some(name)
    })
}

/// Whether the only number on a line's days is a year, as in "Planilla 2026", and it has no total.
fn is_title(columns: Columns, line: &Line, currency: Currency) -> bool {
    let amounts = columns
        .days(line)
        .filter_map(|(_, _, c)| minor(c, currency));
    let amounts: Vec<i64> = amounts.collect();
    let is_year = matches!(amounts[..], [year] if (1900..=2100).contains(&year));
    is_year && columns.total(line).is_none()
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

/// What the formulas of a line do with others: those of its days, or of its total when it has no
/// days. `Otherwise` when they don't all do the same.
fn refers(columns: Columns, formulas: &Formulas, line: &Line) -> Option<Refers> {
    let days = columns.days(line);
    let mut days = days.map(|(_, column, _)| formulas.get(line.number, column));
    let Some(first) = days.next() else {
        let (column, _) = columns.total(line)?;
        return match formulas.get(line.number, column)? {
            Refers::SumOfBelow => Some(Refers::SumOfBelow),
            // It has no amounts to lose.
            Refers::SumOfAbove | Refers::Otherwise => Some(Refers::SumOfAbove),
            // It may be money that says no day.
            Refers::Elsewhere => None,
        };
    };
    let is_mixed = |day: Option<Refers>| day != first;
    match days.any(is_mixed) {
        true => Some(Refers::Otherwise),
        false => first,
    }
}

/// What the first of `entries` has beside its name.
fn beside(columns: Columns, entries: &[Entry], currency: Currency) -> Beside {
    let entry = &entries[0];
    if entry.refers == Some(Refers::SumOfBelow) {
        return Beside::SumOfBelow;
    }
    if entry.has_amounts {
        return Beside::Something;
    }
    match columns.total(entry.line) {
        None => return Beside::Nothing,
        Some((_, Cell::NoResult)) => return Beside::EmptyTotal,
        Some((_, cell)) if is_nothing(cell, currency) => return Beside::EmptyTotal,
        Some(_) => {}
    }
    let is_subtotal = || {
        let below = rows_below(entries).map(Entry::total_or_days);
        entry.total == Some(below.fold(0_i64, i64::saturating_add))
    };
    match entry.looks_like_heading() && !entry.is_of_days() && is_subtotal() {
        true => Beside::SumOfBelow,
        false => Beside::Something,
    }
}

/// The rows between the first of `entries` and the next name that looks like a heading.
fn rows_below<'e, 'a>(entries: &'e [Entry<'a>]) -> impl Iterator<Item = &'e Entry<'a>> {
    let below = entries.iter().skip(1);
    let below = below.take_while(|entry| !entry.is_of_days() && !entry.looks_like_heading());
    below.filter(|entry| !entry.is_sum())
}

fn adds_up_below(entries: &[Entry]) -> bool {
    let mut below = SumOfRows::default();
    rows_below(entries).for_each(|entry| below.add(entry));
    below.is(&entries[0].days)
}
