//! How a statement seems to be written: what its titles mean, and what its columns hold. No bank is
//! known here (DEC-501 Q2).

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use mrk_domain::category::normalize_name;

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::titles::{LONGEST_TITLE, Titles};
use super::{DateFormat, MAX_ROWS, MappingDraft};

/// How many lines the column of dates is told from.
const SAMPLE: usize = 1_000;
/// A longer text is a section of the statement, not a category.
const LONGEST_CATEGORY: usize = 40;

const DATE_FORMATS: [DateFormat; 3] = [
    DateFormat::DayMonthYear,
    DateFormat::MonthDayYear,
    DateFormat::YearMonthDay,
];

/// What a column's title says it holds. Never the amount, which the user chooses (DEC-541).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Meaning {
    Date,
    Description,
    Installment,
    Category,
    Balance,
}

/// As [`normalize_name`] leaves them, and whole: `saldo anterior` is something else.
const TITLES: [(Meaning, &[&str]); 5] = [
    (Meaning::Date, &["fecha", "date"]),
    (
        Meaning::Description,
        &[
            "descripcion",
            "detalle",
            "glosa",
            "comercio",
            "concepto",
            "description",
            "details",
            "merchant",
        ],
    ),
    (
        Meaning::Installment,
        &["cuota", "cuotas", "installment", "installments"],
    ),
    (Meaning::Category, &["categoria", "category"]),
    (Meaning::Balance, &["saldo", "balance"]),
];

fn meaning(cell: &Cell) -> Option<Meaning> {
    let Cell::Text(text) = cell else {
        return None;
    };
    if text.len() > LONGEST_TITLE {
        return None;
    }
    let title = normalize_name(text);
    let mut titles = TITLES.iter();
    titles
        .find(|(_, titles)| titles.contains(&title.as_str()))
        .map(|(meaning, _)| *meaning)
}

/// Everything but the amount, and the sheet or the encoding and delimiter. `None` when there are
/// no lines.
pub(super) fn columns(grid: &Grid) -> Option<MappingDraft> {
    grid.lines.first()?;
    let mut date = date_column(&grid.lines);
    let mut table = Table::of(&grid.lines, date);
    // The column titled as the date is the date, even when another has more of them.
    let titled = table
        .the(Meaning::Date)
        .filter(|c| table.has_something(&grid.lines, *c));
    if titled.is_some() && titled != date {
        date = titled;
        table = Table::of(&grid.lines, date);
    }
    let suited = |meaning, suits: fn(&Column) -> bool| {
        let column = table.the(meaning);
        column.filter(|c| suits(&table.column(*c)))
    };
    Some(MappingDraft {
        sheet: None,
        encoding: None,
        delimiter: None,
        header_row: table.place.map_or(0, |place| grid.lines[place].number),
        date,
        date_format: date.and_then(|date| table.date_format(date)),
        description: table.description(date, grid.width()),
        amount: None,
        decimal: table.decimal(date),
        category: suited(Meaning::Category, |c| c.are_categories()),
        installment: suited(Meaning::Installment, |c| c.is_empty_or_some(is_installment)),
        balance: table.the(Meaning::Balance),
    })
}

pub(super) fn is_words(cell: &Cell) -> bool {
    let is_dated = |text: &str| {
        DATE_FORMATS
            .iter()
            .any(|f| cells::begins_with_date(text, *f))
    };
    matches!(cell, Cell::Text(text) if !is_dated(text)) && !is_amount(cell)
}

/// [`are_texts`], with something over the dates that is none.
pub(super) fn is_like_titles(line: &Line, date: Option<u32>) -> bool {
    date.is_none_or(|date| line.cell(date).is_some_and(|c| !is_date(Some(c)))) && are_texts(line)
}

/// [`is_like_titles`], and one of them known: a heading with an account's holder and number isn't.
pub(super) fn has_known_title(line: &Line, date: u32) -> bool {
    is_like_titles(line, Some(date)) && line.cells().any(|(_, cell)| meaning(cell).is_some())
}

/// Three cells or more, all of them texts and none an amount or a date. A movement has an amount,
/// even one that can't be read otherwise; a heading has fewer cells.
pub(super) fn are_texts(line: &Line) -> bool {
    line.cells().count() > 2 && line.cells().all(|(_, cell)| is_words(cell))
}

/// Whether some line has a date and a number, beside a description.
pub(super) fn has_movements(grid: &Grid, columns: &MappingDraft) -> bool {
    let is_dated = |line: &&Line| columns.date.is_some_and(|c| is_date(line.cell(c)));
    let mut dated = grid.lines.iter().filter(is_dated);
    columns.description.is_some() && dated.any(has_amount)
}

fn has_amount(line: &Line) -> bool {
    line.cells().any(|(_, cell)| is_amount(cell))
}

pub(super) fn is_date(cell: Option<&Cell>) -> bool {
    cell.is_some_and(|cell| DATE_FORMATS.iter().any(|f| cells::date(cell, *f).is_some()))
}

pub(super) fn is_text_date(text: &str) -> bool {
    let is_date = |f: &DateFormat| cells::text_date(text, *f).is_some();
    DATE_FORMATS.iter().any(is_date)
}

/// The one with the most dates; the first of them on a tie.
fn date_column(lines: &[Line]) -> Option<u32> {
    let mut counts = BTreeMap::<u32, usize>::new();
    // Dates may start after a long heading.
    for line in lines.iter().take(2 * SAMPLE) {
        for (column, _) in line.cells().filter(|(_, cell)| is_date(Some(cell))) {
            *counts.entry(column).or_default() += 1;
        }
    }
    let most = counts.into_iter().rev().max_by_key(|(_, count)| *count);
    most.map(|(column, _)| column)
}

fn is_total(text: &str) -> bool {
    let name = normalize_name(text);
    let first = name.split(|c: char| !c.is_alphanumeric()).next();
    matches!(first, Some("total" | "totales"))
}

fn has_total(line: &Line) -> bool {
    let is_total = |cell: &Cell| matches!(cell, Cell::Text(text) if text.len() <= LONGEST_TITLE && is_total(text));
    line.cells().any(|(_, cell)| is_total(cell))
}

fn is_movement(line: &Line, date: Option<u32>) -> bool {
    date.is_some_and(|c| is_date(line.cell(c))) && has_amount(line)
}

/// How many of its cells are a title that is known.
fn known_titles(line: &Line) -> usize {
    line.cells().filter(|(_, c)| meaning(c).is_some()).count()
}

/// The place of the titles with the most movements below them, up to other ones: a summary has its
/// own, and a date too. The same titles again add to the first, as in another page. On a tie, those
/// that come the fewest times, as a summary's come with each of its rows; then those with the most
/// known titles, in all their lines, and the last of them. Titles that nobody knows
/// count only right above the first movement or as the second line of others: among the movements,
/// a line of texts is one that can't be read.
fn title_line(lines: &[Line], date: Option<u32>) -> Option<usize> {
    // A heading may have a date too, such as the day it was printed, but no amount.
    let first = lines.iter().position(|l| is_movement(l, date));
    let dated = |line: &Line| date.is_some_and(|c| is_date(line.cell(c)));
    let first = first.or_else(|| lines.iter().position(dated));
    let above_first = first.unwrap_or(lines.len()).checked_sub(1);
    // By what they say: the movements below them, how many times they come, their known titles and
    // their first place.
    let mut titles = HashMap::<u64, (usize, Reverse<usize>, usize, usize)>::new();
    let mut current = None;
    // The last line of titles, and how many are known up to it.
    let mut last_titles = None;
    for (place, line) in lines.iter().enumerate() {
        let is_undated = date.is_some_and(|c| line.cell(c).is_none());
        let found = current.and_then(|key| titles.get_mut(&key));
        if is_movement(line, date) {
            if let Some(found) = found {
                found.0 += 1;
            }
            continue;
        }
        // The date may be written once a day (DEC-546), but a total has none.
        if is_undated && has_amount(line) {
            let found = found.filter(|found| found.0 > 0 && !has_total(line));
            if let Some(found) = found {
                found.0 += 1;
            }
            continue;
        }
        let first_line = last_titles.filter(|(last, _)| last + 1 == place);
        let is_second = first_line.is_some();
        let known = known_titles(line) + first_line.map_or(0, |(_, known)| known);
        let may_be = known > 0 || is_second || Some(place) == above_first;
        if may_be && is_like_titles(line, date) {
            let key = Titles::key_of(line);
            let found = titles.entry(key).or_insert((0, Reverse(0), known, place));
            found.1.0 += 1;
            current = Some(key);
            last_titles = Some((place, known));
        } else if is_undated && are_texts(line) && !is_second {
            // Another table without a title over its dates.
            current = current.filter(|key| titles.get(key).is_some_and(|found| found.0 == 0));
        }
    }
    let (.., place) = titles.into_values().max()?;
    // An earlier section may have the same titles and no date that can be read.
    let same = Titles::of_line(&lines[place]);
    lines.iter().position(|line| same.are_in(line))
}

/// What each title means, and the lines below them that have a date.
struct Table<'a> {
    /// Where the titles are; `None` when there are none.
    place: Option<usize>,
    /// `None` when there are none.
    titles: Option<Vec<(u32, Option<Meaning>)>>,
    movements: Vec<&'a Line>,
}

/// The cells of one column that aren't empty, in the movements.
struct Column<'a>(Vec<&'a Cell>);

impl Column<'_> {
    fn count(&self, is: impl Fn(&Cell) -> bool) -> usize {
        self.0.iter().filter(|c| is(c)).count()
    }

    fn is_empty_or_some(&self, is: impl Fn(&Cell) -> bool) -> bool {
        self.0.is_empty() || self.count(is) > 0
    }

    fn mostly(&self, is: impl Fn(&Cell) -> bool) -> bool {
        !self.0.is_empty() && 2 * self.count(is) >= self.0.len()
    }

    fn are_categories(&self) -> bool {
        let is_section = |cell: &Cell| {
            let text = cell.text();
            text.chars().count() > LONGEST_CATEGORY || is_total(&text)
        };
        self.count(is_section) == 0 && self.mostly(|c| matches!(c, Cell::Text(_)) && !is_amount(c))
    }
}

impl<'a> Table<'a> {
    /// The one with the most movements in these lines, by the column of their dates.
    fn of(lines: &'a [Line], date: Option<u32>) -> Self {
        let place = title_line(lines, date);
        let has_date = |line: &&Line| date.is_some_and(|c| is_date(line.cell(c)));
        let below = lines[place.map_or(0, |place| place + 1)..].iter();
        let meanings = |line: &Line| line.cells().map(|(c, cell)| (c, meaning(cell))).collect();
        Self {
            place,
            titles: place.map(|place| meanings(&lines[place])),
            movements: below.filter(has_date).take(MAX_ROWS as usize).collect(),
        }
    }

    /// Whether some line below the titles has something in a column.
    fn has_something(&self, lines: &[Line], column: u32) -> bool {
        let below = self.place.map_or(0, |place| place + 1);
        lines[below..].iter().any(|l| l.cell(column).is_some())
    }

    /// The only column whose title means this.
    fn the(&self, meaning: Meaning) -> Option<u32> {
        let mut titled = self
            .titles
            .iter()
            .flatten()
            .filter(|(_, m)| *m == Some(meaning));
        let (column, _) = titled.next()?;
        titled.next().is_none().then_some(*column)
    }

    fn column(&self, column: u32) -> Column<'_> {
        let cells = self.movements.iter().filter_map(|l| l.cell(column));
        let is_something = |c: &&Cell| !matches!(c, Cell::NoResult) && !cells::is_dash(c);
        Column(cells.filter(is_something).collect())
    }

    /// The one that reads the most dates. `None` when another reads as many and they differ in
    /// some: only the user knows which is right (DEC-541).
    fn date_format(&self, column: u32) -> Option<DateFormat> {
        let cells = || self.movements.iter().filter_map(|l| l.cell(column));
        let read = |format| cells().map(move |cell| cells::date(cell, format));
        let count = |format| read(format).flatten().count();
        let best = DATE_FORMATS.into_iter().rev().max_by_key(|f| count(*f))?;
        let is_doubt =
            |other: DateFormat| count(other) == count(best) && read(other).ne(read(best));
        (!DATE_FORMATS.into_iter().any(is_doubt)).then_some(best)
    }

    /// What most amounts written as text say; `,` when they don't.
    fn decimal(&self, date: Option<u32>) -> char {
        let (mut points, mut commas) = (0, 0);
        for line in &self.movements {
            for (_, cell) in line.cells().filter(|(column, _)| Some(*column) != date) {
                if let Cell::Text(text) = cell {
                    match digits(text).and_then(decimal_of) {
                        Some('.') => points += 1,
                        Some(_) => commas += 1,
                        None => {}
                    }
                }
            }
        }
        if points > commas { '.' } else { ',' }
    }

    /// By its title, or the column with the most text among those that no title says otherwise.
    fn description(&self, date: Option<u32>, width: u32) -> Option<u32> {
        let titled = self.the(Meaning::Description);
        let titled = titled.filter(|c| self.column(*c).is_empty_or_some(is_words));
        titled.or_else(|| {
            let may_be = |column: &u32| match &self.titles {
                None => true,
                Some(titles) => titles.iter().any(|(c, meaning)| {
                    c == column && matches!(meaning, None | Some(Meaning::Description))
                }),
            };
            let free = (0..width).filter(|c| Some(*c) != date).filter(may_be);
            let texts = free.map(|c| (c, self.column(c)));
            let texts = texts.filter(|(_, t)| t.mostly(is_words));
            let length = |c: &Column| c.0.iter().map(|c| c.text().len()).sum::<usize>();
            // The first of them on a tie.
            let sized = texts.map(|(column, c)| (length(&c), Reverse(column)));
            sized.max().map(|(_, column)| column.0)
        })
    }
}

fn is_installment(cell: &Cell) -> bool {
    cells::installment(&cell.text()).is_some()
}

/// Digits and their marks, with a sign and up to three letters or symbols of a currency.
pub(super) fn is_amount(cell: &Cell) -> bool {
    match cell {
        Cell::Number(_) => true,
        Cell::Text(text) => digits(text).is_some(),
        Cell::Date(_) | Cell::NoResult => false,
    }
}

fn digits(text: &str) -> Option<&str> {
    let is_digit = |c: char| c.is_ascii_digit();
    let start = text.find(is_digit)?;
    let end = text.rfind(is_digit)? + 1;
    let (before, digits, after) = (&text[..start], &text[start..end], &text[end..]);
    let is_currency = |text: &str| {
        let is_mark = |c: &char| !c.is_whitespace() && !"+-\u{2212}()$€".contains(*c);
        let mut letters = text.chars().filter(is_mark);
        letters.clone().count() <= 3 && letters.all(|c| c.is_ascii_alphabetic())
    };
    let is_number = digits
        .chars()
        .all(|c| is_digit(c) || matches!(c, '.' | ',') || c.is_whitespace())
        && cells::are_grouped(digits);
    (is_number && is_currency(before) && is_currency(after)).then_some(digits)
}

/// `1.234,56` and `1.234` say `,`; `1,234.56` and `12.5` say `.`; `1234` says nothing.
fn decimal_of(digits: &str) -> Option<char> {
    let is_mark = |c| matches!(c, '.' | ',');
    let last = digits.rfind(is_mark)?;
    let mark = if digits[last..].starts_with('.') {
        '.'
    } else {
        ','
    };
    let other = if mark == '.' { ',' } else { '.' };
    let decimals = digits.len() - last - 1;
    // No thousands start with a zero.
    if &digits[..last] == "0" {
        return Some(mark);
    }
    let is_repeated = digits[..last].contains(mark);
    if digits.contains(other) {
        (!is_repeated).then_some(mark)
    } else if decimals == 3 {
        Some(other)
    } else {
        (!is_repeated).then_some(mark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_known_whole_and_up_to_a_length() {
        let known = |text: &str| meaning(&Cell::Text(text.into())).is_some();
        assert!(known(" FECHA ") && known("Categoría"));
        assert!(!known("Fecha contable") && !known("Monto"));
        assert!(!known(&format!("Fecha{}", " ".repeat(LONGEST_TITLE))));
    }

    #[test]
    fn an_amount_says_its_decimal_mark() {
        for (digits, mark) in [
            ("1.234,56", Some(',')),
            ("1,234.56", Some('.')),
            ("1.234", Some(',')),
            ("1.234.567", Some(',')),
            ("1,234", Some('.')),
            ("12.5", Some('.')),
            ("1234", None),
            ("12.34.56", None),
        ] {
            assert_eq!(decimal_of(digits), mark, "{digits}");
        }
    }

    #[test]
    fn a_text_is_an_amount_only_with_its_marks() {
        for text in ["-5.990", "US$ 12.50", "(1,5)", "27.990 CLP", "7"] {
            assert!(digits(text).is_some(), "{text}");
        }
        for text in ["", "s/i", "Tienda 45", "03/12", "45 € Aerolínea"] {
            assert!(digits(text).is_none(), "{text}");
        }
    }
}
