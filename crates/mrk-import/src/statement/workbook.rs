//! The household's yearly workbook: a sheet per month, a column per day and a row per label
//! (DEC-559). Budgets and planned savings are not read.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::ops::{ControlFlow, Deref, DerefMut};
use std::rc::Rc;

use mrk_domain::category::normalize_name;
use mrk_domain::recurring::Date;
use mrk_money::{Currency, Money};

use super::days::Columns;
use super::grid::Cell;
use super::heading_list::heading_list;
use super::headings::Headings;
use super::missing_headings::ask_where_one_is_missing;
use super::month_sheet::{Month, SheetLines, headings, months, possible_headings, tables};
use super::notes::Notes;
use super::row_names::{RowNames, short_key};
use super::sections::Section;
use super::words::MONTHS;
use super::{
    CellIssue, Field, IssueCode, MAX_ROWS, ReadError, Refusal, Source, SourceFile, Spent, cells,
    quiet, recorded_description,
};

/// Most characters of a cell's note that are kept: what a transaction's note can hold.
pub const MAX_NOTE: usize = 2_000;

/// A file with a sheet for each month.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthSheets {
    /// The one that its summary's name says.
    pub year: Option<i16>,
}

/// The part of the sheet that a label is in, as the user confirms it for its heading (DEC-576).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SheetPart {
    Income,
    Expense,
    Savings,
}

/// What the user says of a name that looks like a heading (DEC-577, DEC-579).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadingAnswer {
    Part(SheetPart),
    /// Its line is a row, and what is under it is of the heading before.
    NotHeading,
    /// Each label under it must be asked about.
    DependsOnRow,
}

/// By [`WorkbookHeading::key`], which is a text of the file. `None` says that a name is a heading, and
/// not yet of what.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HeadingAnswers(BTreeMap<String, Option<HeadingAnswer>>);

impl HeadingAnswers {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Deref for HeadingAnswers {
    type Target = BTreeMap<String, Option<HeadingAnswer>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for HeadingAnswers {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl FromIterator<(String, Option<HeadingAnswer>)> for HeadingAnswers {
    fn from_iter<T: IntoIterator<Item = (String, Option<HeadingAnswer>)>>(answers: T) -> Self {
        Self(answers.into_iter().collect())
    }
}

/// A name that looks like a heading and has amounts under it, all year.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkbookHeading {
    /// What its answer goes by. Empty for the rows that no heading has.
    pub key: String,
    /// As the file has it where it first has amounts under it; `None` for the rows that no heading has.
    pub name: Option<String>,
    /// The first of the names under it that have amounts, up to [`ROWS_SHOWN`].
    pub rows: Vec<String>,
    pub more_rows: u32,
    pub amounts: u32,
    /// How many have some of its amounts.
    pub months: u32,
    /// Of its cells as they are written, since nobody has said their direction. `None` when it is
    /// too much to add.
    pub total: Option<Money>,
    /// `None` when its words don't say it, and the user must.
    pub proposed: Option<HeadingAnswer>,
    /// Whether what is under it can be of both directions: it is twice in some month, or no
    /// heading at all.
    pub may_depend: bool,
}

/// A name without amounts all year, that may be a heading written as a row.
#[derive(Clone, PartialEq, Eq)]
pub struct UnusedName {
    pub key: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkbookHeadings {
    /// In the file's order.
    pub headings: Vec<WorkbookHeading>,
    pub unused: Vec<UnusedName>,
}

/// Most names that say what is under a heading.
pub const ROWS_SHOWN: usize = 3;

/// Told apart by its name and its part (DEC-511).
#[derive(Clone, PartialEq, Eq)]
pub struct WorkbookLabel {
    pub name: String,
    /// `None` when its heading's answer is that it depends on the row, or when it has no rows and
    /// its heading doesn't say.
    pub part: Option<SheetPart>,
    /// Whether the sheet doesn't say what some row of it is, so that the user must (DEC-571,
    /// DEC-573).
    pub is_unsure: bool,
}

/// An amount in a day's cell.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkbookRow {
    /// 1 to 12.
    pub month: u8,
    /// Its column's: 1 to 31.
    pub day: u8,
    /// `None` when the month doesn't have that day in that year.
    pub date: Option<Date>,
    /// Its place in [`Workbook::labels`].
    pub label: usize,
    /// Money out is negative.
    pub amount: Option<Money>,
    /// Of its cell, up to [`MAX_NOTE`] characters.
    pub note: Option<String>,
    pub issues: Vec<CellIssue>,
}

/// How many of each the file has. Nothing it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkbookCounts {
    /// Months without their row of days.
    pub without_days: u32,
    /// Labels that some month doesn't have.
    pub not_in_every_month: u32,
    /// Notes on cells that are no row.
    pub notes_elsewhere: u32,
    /// In any column but the days' and the total's, or in a title above the row of days.
    pub numbers_outside: u32,
    /// Rows whose line has no name.
    pub without_name: u32,
    /// Named lines without a total, in every month.
    pub without_total: u32,
    /// Lines that only have a total, which is no row.
    pub only_total: u32,
    /// Lines that add others up, by their formulas, their amounts or their names, headings'
    /// subtotals included. They are not read.
    pub sums: u32,
    /// Labels that the user must say what they are.
    pub unsure: u32,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Workbook {
    /// In the file's order.
    pub labels: Vec<WorkbookLabel>,
    /// What each month's sheet adds up to, by its own totals, with the signs of the rows. `None`
    /// when it states none, or they are too much to add.
    pub sheet_totals: [Option<Money>; 12],
    /// January to December, each from top to bottom and then by day.
    pub rows: Vec<WorkbookRow>,
    pub counts: WorkbookCounts,
}

redacted!(
    HeadingAnswers,
    WorkbookHeading,
    UnusedName,
    WorkbookHeadings,
    WorkbookLabel,
    WorkbookRow,
    Workbook
);

const SUMMARY: &str = "resumen";

impl SourceFile {
    /// Whether it is a workbook with a sheet for each month; `None` when it is a statement.
    pub fn month_sheets(&self) -> Result<Option<MonthSheets>, Refusal> {
        let Source::Xlsx(_) = &self.source else {
            return Ok(None);
        };
        let names: Vec<String> = self.sheets.iter().map(|s| normalize_name(s)).collect();
        let summaries = names.iter().filter(|name| name.starts_with(SUMMARY));
        if month_places(&self.sheets).is_some() {
            // Those that say one must agree.
            let mut years = summaries.filter_map(|name| year_in(name));
            let year = years
                .next()
                .filter(|first| years.all(|year| year == *first));
            return Ok(Some(MonthSheets { year }));
        }
        let found: BTreeSet<usize> = names.iter().filter_map(|name| month_of(name)).collect();
        // With its year, a month alone can be the name of a statement's sheet.
        let has_month = names.iter().any(|name| MONTHS.contains(&name.as_str()));
        if found.len() == 12 || (has_month && summaries.count() > 0) {
            return Err(Refusal::SheetsMissing);
        }
        Ok(None)
    }

    /// The headings of its months, as the answers so far leave them. An answer for a name that isn't
    /// one says nothing. `on_sheet` can stop it.
    pub fn workbook_headings(
        &self,
        year: i16,
        currency: Currency,
        answers: &HeadingAnswers,
        spent: &mut Spent,
        on_sheet: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<WorkbookHeadings, ReadError> {
        let (sheets, _) = self.month_lines(spent)?;
        quiet::while_reading(|| {
            let tables = tables(&sheets, year, currency, on_sheet)?;
            Ok(heading_list(&tables, answers, currency)?)
        })
    }

    /// Reads every amount of its months as of `year`, telling `on_row` how many there are so far;
    /// it can stop the reading. A workbook without amounts gives no rows. Each of its headings must
    /// have its answer, and nothing else may have one.
    pub fn read_workbook(
        &self,
        year: i16,
        currency: Currency,
        answers: &HeadingAnswers,
        spent: &mut Spent,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<Workbook, ReadError> {
        let (sheets, notes) = self.month_lines(spent)?;
        quiet::while_reading(|| {
            let tables = tables(&sheets, year, currency, on_row)?;
            let list = heading_list(&tables, answers, currency)?;
            if !are_all_answered(&list, &possible_headings(&tables), answers) {
                return Err(Refusal::HeadingsChanged.into());
            }
            let mut months = months(&tables, &headings(&tables, answers, false), answers);
            let names = RowNames::of(&months);
            ask_where_one_is_missing(&mut months, &names);
            let mut reading = Reading::new(&months, names, year, currency);
            for ((number, month), notes) in (1..).zip(&months).zip(notes) {
                reading.notes = notes;
                reading.month(number, month, on_row)?;
                reading.workbook.counts.notes_elsewhere += count(reading.notes.len());
            }
            Ok(reading.finish())
        })
    }

    fn month_lines(&self, spent: &mut Spent) -> Result<(Vec<SheetLines>, Vec<Notes>), Refusal> {
        let Source::Xlsx(book) = &self.source else {
            return Err(Refusal::SheetsMissing);
        };
        let places = month_places(&self.sheets).ok_or(Refusal::SheetsMissing)?;
        let read = quiet::while_reading(|| book.months(&places, spent))?;
        Ok(read.into_iter().unzip())
    }
}

/// Whether each heading listed has its answer, and no other name has one. Of two names together that
/// are said to be no headings, one can have all that was under the other, which is `known` as one and
/// isn't listed then (DEC-582). Without its answer it would be a heading again, so it keeps it.
fn are_all_answered(list: &WorkbookHeadings, known: &Headings, answers: &HeadingAnswers) -> bool {
    let is_answered = |heading: &WorkbookHeading| match answers.get(&heading.key) {
        // What no heading has can't be told that it is none.
        Some(Some(HeadingAnswer::NotHeading)) => heading.name.is_some(),
        Some(answer) => answer.is_some(),
        None => false,
    };
    let listed: HashSet<&str> = list.headings.iter().map(|h| h.key.as_str()).collect();
    let is_expected = |(key, answer): (&String, &Option<HeadingAnswer>)| {
        listed.contains(key.as_str())
            || *answer == Some(HeadingAnswer::NotHeading) && known.has(key)
    };
    list.headings.iter().all(is_answered) && answers.iter().all(is_expected)
}

/// Where the sheet of each month is, when each has one.
pub(super) fn month_places(sheets: &[String]) -> Option<[usize; 12]> {
    let mut places = [None; 12];
    for (place, name) in sheets.iter().enumerate() {
        if let Some(month) = month_of(&normalize_name(name))
            && places[month].replace(place).is_some()
        {
            return None;
        }
    }
    let places: Vec<usize> = places.into_iter().flatten().collect();
    places.try_into().ok()
}

/// From 0. The name may have the year after it.
fn month_of(sheet: &str) -> Option<usize> {
    let year = |year: &str| year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit());
    let name = sheet.rsplit_once(' ').filter(|(_, last)| year(last));
    let name = name.map_or(sheet, |(name, _)| name);
    MONTHS.iter().position(|month| *month == name)
}

/// The only number of four digits in a summary's name.
fn year_in(name: &str) -> Option<i16> {
    let numbers = name.split(|c: char| !c.is_ascii_digit());
    let mut years = numbers.filter(|number| number.len() == 4);
    let year = years.next()?.parse().ok()?;
    years.next().is_none().then_some(year)
}

pub(super) fn count(things: usize) -> u32 {
    u32::try_from(things).unwrap_or(u32::MAX)
}

/// What a month's sheet adds up to, so far.
struct MonthTotal {
    /// `None` when it is too much to add.
    sum: Option<i64>,
    is_stated: bool,
    /// Whether some row's direction isn't known.
    is_doubtful: bool,
}

impl MonthTotal {
    /// A row that states no total counts as its own days.
    fn add(&mut self, stated: Option<Money>, days: &[WorkbookRow]) {
        self.is_stated |= stated.is_some();
        let of_its_days = || {
            let mut amounts = days.iter().filter_map(|row| row.amount);
            amounts.try_fold(0_i64, |sum, amount| sum.checked_add(amount.minor))
        };
        let row = stated.map(|total| total.minor).or_else(of_its_days);
        let sums = self.sum.zip(row);
        self.sum = sums.and_then(|(sum, row)| sum.checked_add(row));
    }

    /// `None` when no row states one.
    fn stated(self) -> Option<i64> {
        self.sum.filter(|_| self.is_stated && !self.is_doubtful)
    }
}

/// Where a day's cell is.
struct Place {
    line: u32,
    column: u32,
    month: u8,
    day: u8,
    part: Option<SheetPart>,
    /// `None` when neither its row nor a heading has a name.
    label: Option<usize>,
    has_name: bool,
    is_unsure: bool,
}

struct Reading {
    year: i16,
    currency: Currency,
    names: RowNames,
    /// Those of the month being read that no row took yet.
    notes: Notes,
    /// Where each label is in the workbook's, by its name's key and its part.
    places: HashMap<(String, Option<SheetPart>), usize>,
    /// The months that have each label, one bit for each.
    label_months: Vec<u16>,
    /// Those where it has some amount.
    amount_months: Vec<u16>,
    last_heading: Option<(Rc<str>, Option<SheetPart>, usize)>,
    workbook: Workbook,
}

impl Reading {
    fn new(months: &[Month], names: RowNames, year: i16, currency: Currency) -> Self {
        let counts = WorkbookCounts {
            without_days: count(months.iter().filter(|m| !m.has_days).count()),
            numbers_outside: count(months.iter().map(|m| m.numbers_outside).sum()),
            sums: count(months.iter().map(|m| m.sums).sum()),
            only_total: count(months.iter().map(|m| m.only_total).sum()),
            ..WorkbookCounts::default()
        };
        Self {
            year,
            currency,
            names,
            notes: Notes::new(),
            places: HashMap::new(),
            label_months: Vec::new(),
            amount_months: Vec::new(),
            last_heading: None,
            workbook: Workbook {
                labels: Vec::new(),
                sheet_totals: [None; 12],
                rows: Vec::new(),
                counts,
            },
        }
    }

    fn month(
        &mut self,
        number: u8,
        month: &Month,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<(), ReadError> {
        let mut total = MonthTotal {
            sum: Some(0),
            is_stated: false,
            is_doubtful: false,
        };
        for section in &month.sections {
            self.section(number, month.columns, section, &mut total, on_row)?;
        }
        self.workbook.sheet_totals[usize::from(number) - 1] = total
            .stated()
            .map(|minor| Money::new(minor, self.currency.code));
        Ok(())
    }

    fn section(
        &mut self,
        number: u8,
        columns: Columns,
        section: &Section,
        month_total: &mut MonthTotal,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<(), ReadError> {
        for row in &section.rows {
            let before = self.workbook.rows.len();
            let part = match &row.name {
                Some(name) => self.names.part(name, section.part),
                None => section.part,
            };
            // Even without amounts, so that they are in the file's order.
            let label = match &row.name {
                Some(name) => {
                    let label = self.label(self.names.shown(name, part), part);
                    self.label_months[label] |= 1 << number;
                    Some(label)
                }
                None => {
                    let heading = section.heading.as_ref();
                    heading.map(|heading| self.heading_label(heading, part))
                }
            };
            for (day, at, cell) in &row.cells {
                let place = Place {
                    line: row.line.number,
                    column: *at,
                    month: number,
                    day: *day,
                    part,
                    label,
                    has_name: row.name.is_some(),
                    is_unsure: row.is_unsure || section.part.is_none(),
                };
                self.cell(place, cell, on_row)?;
            }
            let total = columns.total(row.line);
            let total = total.and_then(|(_, cell)| self.amount(cell, part));
            if total.is_none() && row.name.is_some() {
                self.workbook.counts.without_total += 1;
            }
            let is_empty = row.cells.is_empty() && total.is_none_or(|total| total.minor == 0);
            month_total.is_doubtful |= section.part.is_none() && !is_empty;
            month_total.add(total, &self.workbook.rows[before..]);
        }
        Ok(())
    }

    /// The row of a day's cell.
    fn cell(
        &mut self,
        place: Place,
        cell: &Cell,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<(), ReadError> {
        let Place {
            month, day, part, ..
        } = place;
        let amount = self.amount(cell, part);
        let rows = count(self.workbook.rows.len());
        if rows >= MAX_ROWS {
            return Err(Refusal::TooManyRows.into());
        }
        // The user can only be told to write a name.
        let label = place.label.ok_or(Refusal::DaysUnreadable)?;
        self.workbook.labels[label].is_unsure |= place.is_unsure;
        self.label_months[label] |= 1 << month;
        self.amount_months[label] |= 1 << month;
        self.workbook.counts.without_name += u32::from(!place.has_name);
        let date = Date::new(self.year.into(), month.into(), day.into());
        let mut issues = Vec::new();
        if date.is_none() {
            issues.push(CellIssue {
                code: IssueCode::DateUnreadable,
                field: Field::Date,
                cell: Some(day.to_string()),
                is_charge: None,
            });
        }
        if amount.is_none() {
            issues.push(CellIssue {
                code: match cell {
                    Cell::NoResult => IssueCode::FormulaNoResult,
                    _ => IssueCode::AmountUnreadable,
                },
                field: Field::Amount,
                cell: Some(cell.text()).filter(|text| !text.is_empty()),
                is_charge: part.map(|part| part != SheetPart::Income),
            });
        }
        self.workbook.rows.push(WorkbookRow {
            month,
            day,
            date,
            label,
            amount,
            note: self.notes.remove(&(place.line, place.column)).flatten(),
            issues,
        });
        match on_row(rows + 1) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(()) => Err(ReadError::Stopped),
        }
    }

    /// Money out is negative. Without a part, it is as its cell says.
    fn amount(&self, cell: &Cell, part: Option<SheetPart>) -> Option<Money> {
        let shown = cells::amount(cell, ',', self.currency)?;
        let minor = match part {
            Some(SheetPart::Income) | None => shown.minor,
            Some(SheetPart::Expense | SheetPart::Savings) => shown.minor.checked_neg()?,
        };
        Some(Money::new(minor, shown.currency))
    }

    /// That of a row without a name. A long heading may have many, in sections that sums close.
    fn heading_label(&mut self, heading: &Rc<str>, part: Option<SheetPart>) -> usize {
        match &self.last_heading {
            Some((last, of, label)) if Rc::ptr_eq(last, heading) && *of == part => *label,
            _ => {
                let label = self.label(heading.to_string(), part);
                self.last_heading = Some((heading.clone(), part, label));
                label
            }
        }
    }

    /// The place of a label, which is called as it was the first time. Each of its rows is recorded
    /// with its name, so it is no longer than a description.
    fn label(&mut self, name: String, part: Option<SheetPart>) -> usize {
        let name = recorded_description(&name).to_owned();
        let place = self.places.entry((normalize_name(&name), part));
        *place.or_insert_with(|| {
            self.workbook.labels.push(WorkbookLabel {
                name,
                part,
                is_unsure: false,
            });
            self.label_months.push(0);
            self.amount_months.push(0);
            self.label_months.len() - 1
        })
    }

    /// A name that is only income in some months, and never in others, may be under the wrong heading
    /// in one of them.
    fn ask_about_both_ways(&mut self) {
        // Of its income and of the rest: the months that have it, and those with some amount. A name
        // may have lost its remarks on one side only.
        let mut names: HashMap<String, [(u16, u16); 2]> = HashMap::new();
        for ((name, part), place) in &self.places {
            let Some(part) = part else { continue };
            let ways = names.entry(short_key(name)).or_default();
            let way = &mut ways[usize::from(*part != SheetPart::Income)];
            way.0 |= self.label_months[*place];
            way.1 |= self.amount_months[*place];
        }
        for ((name, part), place) in &self.places {
            let [income, rest] = names.get(&short_key(name)).copied().unwrap_or_default();
            // One amount is enough, if the name is alone on the other side in some month.
            let is_apart =
                |one: (u16, u16), other: (u16, u16)| one.1 & !other.0 != 0 && other.0 & !one.0 != 0;
            let is_both = is_apart(income, rest) || is_apart(rest, income);
            self.workbook.labels[*place].is_unsure |= part.is_some() && is_both;
        }
    }

    fn finish(mut self) -> Workbook {
        self.ask_about_both_ways();
        let mut workbook = self.workbook;
        // Those of spare rows without a name, which nobody used.
        let is_used = |place: usize| self.label_months[place] != 0;
        let unused_before: Vec<usize> = (0..workbook.labels.len())
            .scan(0, |unused, place| {
                *unused += usize::from(!is_used(place));
                Some(*unused)
            })
            .collect();
        for row in &mut workbook.rows {
            row.label -= unused_before[row.label];
        }
        let labels = workbook.labels.into_iter().enumerate();
        let labels = labels.filter(|(place, _)| is_used(*place));
        workbook.labels = labels.map(|(_, label)| label).collect();
        let is_partial = |months: &&u16| (1..12).contains(&months.count_ones());
        let partial = self.label_months.iter().filter(is_partial);
        workbook.counts.not_in_every_month = count(partial.count());
        workbook.counts.unsure = count(workbook.labels.iter().filter(|l| l.is_unsure).count());
        workbook
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_year_is_the_only_number_of_four_digits() {
        assert_eq!(year_in("resumen 2026"), Some(2026));
        assert_eq!(year_in("resumen anual (2026) v2"), Some(2026));
        for name in [
            "resumen",
            "resumen 26",
            "resumen 20260",
            "resumen 2025-2026",
        ] {
            assert_eq!(year_in(name), None, "{name}");
        }
    }
}
