//! One month of the household's workbook: which of its lines are headings, rows or sums, and which
//! rows it can't be sure of (DEC-571).

use mrk_money::Currency;

use super::days::{Columns, DayRows, columns_of_all, day_rows, is_number};
use super::formulas::{Adds, Formulas};
use super::grid::{Cell, Grid, Line};
use super::headings::{Beside, Headings, Kind, can_be_heading, is_heading_of_days, part_of};
use super::{MAX_NAME_BYTES, Refusal, SheetPart, cells};
use mrk_domain::category::normalize_name;

/// The names, as keys, of a row that adds others up.
pub(super) const SUMS: [&str; 2] = ["total", "totales"];

/// The lines of a sheet, and what its formulas add up.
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

struct Entry<'a> {
    line: &'a Line,
    /// Its texts before the days.
    names: Vec<String>,
    is_of_days: bool,
    days: Days,
    adds: Option<Adds>,
    beside: Beside,
}

impl Entry<'_> {
    fn name(&self) -> Option<String> {
        (!self.names.is_empty()).then(|| self.names.join(" "))
    }

    /// Its name, if it can be a heading's.
    fn heading(&self) -> Option<String> {
        self.name()
            .filter(|name| !self.is_of_days && can_be_heading(name))
    }

    /// A name that can't be a heading's is a row's.
    fn kind(&self, headings: &Headings) -> Kind {
        self.heading()
            .map_or(Kind::Row, |name| headings.kind(&name))
    }

    fn is_sum(&self) -> bool {
        let is_called_so = |name: String| SUMS.contains(&normalize_name(&name).as_str());
        self.adds == Some(Adds::Above) || self.name().is_some_and(is_called_so)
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
pub(super) fn months(sheets: &[SheetLines], currency: Currency) -> Result<Vec<Month<'_>>, Refusal> {
    let own = (1..)
        .zip(sheets)
        .map(|(month, sheet)| day_rows(&sheet.grid, month));
    let own = own.collect::<Result<Vec<DayRows>, Refusal>>()?;
    let others = columns_of_all(&own);
    let mut names_size = 0;
    let tables = sheets.iter().zip(own).map(|(sheet, days)| {
        let columns = days.columns.or(others).ok_or(Refusal::DaysUnreadable)?;
        let sizes = sheet.grid.lines.iter().map(|line| columns.names_size(line));
        names_size += sizes.sum::<usize>();
        if names_size > MAX_NAME_BYTES {
            return Err(Refusal::NotATable);
        }
        Ok(Table::new(sheet, columns, &days.lines, currency))
    });
    let tables = tables.collect::<Result<Vec<Table>, Refusal>>()?;
    let entries = tables.iter().flat_map(|table| &table.entries);
    let named = entries.filter(|entry| !entry.is_sum());
    let named: Vec<_> = named
        .filter_map(|entry| Some((entry.heading()?, entry.beside)))
        .collect();
    let headings = Headings::of(named.iter().map(|(name, beside)| (&**name, *beside)));
    Ok(tables
        .into_iter()
        .map(|table| table.into_month(&headings))
        .collect())
}

impl<'a> Table<'a> {
    /// It starts at the first row of days, or at the top when the month has none.
    fn new(sheet: &'a SheetLines, columns: Columns, day_rows: &[u32], currency: Currency) -> Self {
        let start = day_rows.first().copied().unwrap_or(0);
        let (above, lines): (Vec<&Line>, Vec<&Line>) = sheet
            .grid
            .lines
            .iter()
            .partition(|line| line.number < start);
        let title = title_in(columns, &above);
        let above = above.iter().flat_map(|line| line.cells());
        let above = above.filter(|(_, cell)| is_number(cell)).count();
        let entry = |line: &&'a Line| {
            let is_of_days = day_rows.binary_search(&line.number).is_ok();
            Entry {
                line,
                names: columns.names(line),
                is_of_days,
                days: match is_of_days {
                    true => [0; 32],
                    false => shown(columns, line, currency),
                },
                adds: adds(columns, &sheet.formulas, line).filter(|_| !is_of_days),
                beside: Beside::Nothing,
            }
        };
        let mut entries: Vec<Entry> = lines.iter().map(entry).collect();
        let beside: Vec<Beside> = (0..entries.len())
            .map(|at| beside(columns, &entries[at..], currency))
            .collect();
        for (entry, beside) in entries.iter_mut().zip(beside) {
            entry.beside = beside;
        }
        let lines = entries.iter().filter(|entry| !entry.is_of_days);
        let outside: usize = lines.map(|e| columns.numbers_outside(e.line)).sum();
        Self {
            columns,
            has_days: !day_rows.is_empty(),
            title,
            entries,
            numbers_outside: above + outside,
        }
    }

    fn into_month(mut self, headings: &Headings) -> Month<'a> {
        let columns = self.columns;
        let states_totals = self.states_totals(headings);
        let mut reading = Sections::new();
        if let Some(title) = self.title.take() {
            reading.start(title, false);
        }
        for (at, entry) in self.entries.iter().enumerate() {
            if entry.is_of_days {
                let name = entry.name().filter(|name| is_heading_of_days(name, false));
                name.into_iter().for_each(|name| reading.start(name, false));
                continue;
            }
            if entry.is_sum() {
                reading.sums += 1;
                continue;
            }
            match entry.kind(headings) {
                Kind::Heading => reading.heading(entry, false),
                Kind::HeadingOrRow => reading.heading(entry, true),
                Kind::RowOrHeading if entry.beside == Beside::SumOfBelow => {
                    reading.may_begin_at(entry);
                    reading.sums += 1;
                }
                kind @ (Kind::Row | Kind::RowOrHeading) => {
                    if kind == Kind::RowOrHeading || entry.names.len() > 1 {
                        reading.may_begin_at(entry);
                    }
                    let adds_up = entry.adds.is_some()
                        || reading.adds_up(&entry.days)
                        || entry.heading().is_some() && adds_up_below(&self.entries[at..]);
                    let is_unsure = adds_up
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
        let rows = self.entries.iter().filter(|e| !e.is_of_days && !e.is_sum());
        let mut rows = rows.filter(|e| e.kind(headings) == Kind::Row);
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
    /// Lines left out because they add others up.
    sums: usize,
}

impl<'a> Sections<'a> {
    fn new() -> Self {
        Self {
            done: Vec::new(),
            open: Section {
                heading: None,
                part: SheetPart::Expense,
                rows: Vec::new(),
            },
            parts: vec![SheetPart::Income, SheetPart::Expense, SheetPart::Savings],
            of_section: SumOfRows::default(),
            of_sheet: SumOfRows::default(),
            sums: 0,
        }
    }

    fn start(&mut self, heading: String, may_be_row: bool) {
        let part = part_of(&heading);
        if !may_be_row {
            self.parts.clear();
        }
        self.may_be_of(part);
        let next = Section {
            heading: Some(heading),
            part,
            rows: Vec::new(),
        };
        self.done.push(std::mem::replace(&mut self.open, next));
        self.of_section = SumOfRows::default();
    }

    fn heading(&mut self, entry: &Entry, may_be_row: bool) {
        self.sums += usize::from(entry.beside == Beside::SumOfBelow);
        if let Some(name) = entry.name() {
            self.start(name, may_be_row);
        }
    }

    /// Under what may be a heading, or beside one, the part may be another from here on.
    fn may_begin_at(&mut self, entry: &Entry) {
        let names = entry.names.iter().filter(|name| can_be_heading(name));
        names.for_each(|name| self.may_be_of(part_of(name)));
    }

    fn may_be_of(&mut self, part: SheetPart) {
        if !self.parts.contains(&part) {
            self.parts.push(part);
        }
    }

    /// Whether these days are the sum of the rows before them, of its section or of the sheet.
    fn adds_up(&self, days: &Days) -> bool {
        self.of_section.is(days) || self.of_sheet.is(days)
    }

    fn row(&mut self, entry: &Entry<'a>, is_unsure: bool, is_sum: bool) {
        if !is_sum {
            self.of_section.add(&entry.days);
            self.of_sheet.add(&entry.days);
        }
        self.open.rows.push(SheetRow {
            line: entry.line,
            name: entry.name(),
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
    rows: u32,
}

impl SumOfRows {
    fn add(&mut self, days: &Days) {
        self.rows += u32::from(days.iter().any(|amount| *amount != 0));
        for (sum, amount) in self.days.iter_mut().zip(days) {
            *sum = sum.saturating_add(*amount);
        }
    }

    /// One amount like another is no sum: there must be two rows, or two days.
    fn is(&self, days: &Days) -> bool {
        let amounts = days.iter().filter(|amount| **amount != 0).count();
        *days == self.days && amounts > 0 && (self.rows > 1 || amounts > 1)
    }
}

/// The heading above the row of days: the nearest one, that has no amounts.
fn title_in(columns: Columns, above: &[&Line]) -> Option<String> {
    let titles = above.iter().rev();
    let mut titles = titles.filter(|line| columns.days(line).next().is_none());
    titles.find_map(|line| {
        let name = columns.names(line).join(" ");
        is_heading_of_days(&name, true).then_some(name)
    })
}

fn shown(columns: Columns, line: &Line, currency: Currency) -> Days {
    let mut days = [0; 32];
    for (day, _, cell) in columns.days(line) {
        days[usize::from(day)] = minor(cell, currency).unwrap_or(0);
    }
    days
}

fn minor(cell: &Cell, currency: Currency) -> Option<i64> {
    cells::amount(cell, ',', currency).map(|amount| amount.minor)
}

fn is_nothing(cell: &Cell, currency: Currency) -> bool {
    cells::is_dash(cell) || minor(cell, currency) == Some(0)
}

/// What the formulas of a line add up: those of its days, or of its total when it has no days.
/// `Unclear` when only some of its days do.
fn adds(columns: Columns, formulas: &Formulas, line: &Line) -> Option<Adds> {
    let mut days = columns
        .days(line)
        .map(|(_, column, _)| formulas.get(line.number, column));
    let Some(first) = days.next() else {
        let (column, _) = columns.total(line)?;
        // It has no amounts to lose.
        return formulas.get(line.number, column).map(|adds| match adds {
            Adds::Below => Adds::Below,
            Adds::Above | Adds::Unclear => Adds::Above,
        });
    };
    let mut is_mixed = false;
    let mut adds = first;
    for day in days {
        is_mixed |= day != first;
        adds = adds.or(day);
    }
    adds.map(|adds| if is_mixed { Adds::Unclear } else { adds })
}

/// What the first of `entries` has beside its name.
fn beside(columns: Columns, entries: &[Entry], currency: Currency) -> Beside {
    let entry = &entries[0];
    if entry.is_of_days || entry.heading().is_none() {
        return Beside::Something;
    }
    if entry.adds == Some(Adds::Below) {
        return Beside::SumOfBelow;
    }
    let mut days = columns.days(entry.line);
    if days.any(|(_, _, cell)| !is_nothing(cell, currency)) {
        return Beside::Something;
    }
    let Some((_, total)) = columns.total(entry.line) else {
        return Beside::Nothing;
    };
    let own_days = |days: &Days| days.iter().fold(0_i64, |sum, day| sum.saturating_add(*day));
    let below = rows_below(entries).map(|row| {
        let total = columns.total(row.line);
        let total = total.and_then(|(_, cell)| minor(cell, currency));
        total.unwrap_or_else(|| own_days(&row.days))
    });
    let below = below.fold(0_i64, i64::saturating_add);
    match minor(total, currency) {
        Some(total) if total != 0 && total == below => Beside::SumOfBelow,
        _ => Beside::Something,
    }
}

/// The rows between the first of `entries` and the next name that can be a heading.
fn rows_below<'e, 'a>(entries: &'e [Entry<'a>]) -> impl Iterator<Item = &'e Entry<'a>> {
    let below = entries.iter().skip(1);
    let below = below.take_while(|entry| !entry.is_of_days && entry.heading().is_none());
    below.filter(|entry| !entry.is_sum())
}

fn adds_up_below(entries: &[Entry]) -> bool {
    let mut below = SumOfRows::default();
    rows_below(entries).for_each(|entry| below.add(&entry.days));
    below.is(&entries[0].days)
}
