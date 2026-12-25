//! How a statement seems to be written: what its titles mean, and what its columns hold. No bank is
//! known here (DEC-501 Q2).

use std::collections::BTreeMap;

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::known::{Meaning, meaning};
use super::{AmountColumns, ChargeSign, DateFormat, MAX_ROWS, MappingDraft, titles};

/// How many lines the column of dates is told from.
const SAMPLE: usize = 1_000;
/// A longer text is a section of the statement, not a category.
const LONGEST_CATEGORY: usize = 40;

/// Day first when every date fits both.
const DATE_FORMATS: [DateFormat; 3] = [
    DateFormat::DayMonthYear,
    DateFormat::MonthDayYear,
    DateFormat::YearMonthDay,
];

/// Everything but the sheet, or the encoding and delimiter. `None` when there are no lines.
pub(super) fn columns(grid: &Grid) -> Option<MappingDraft> {
    grid.lines.first()?;
    let date = date_column(&grid.lines);
    let titled = title_line(&grid.lines, date);
    let (above, below) = match titled {
        Some(titles) => (&grid.lines[..titles], &grid.lines[titles + 1..]),
        None => (&grid.lines[..0], &grid.lines[..]),
    };
    let titles = titled.map(|titles| &grid.lines[titles]);
    let has_date = |line: &&Line| date.is_some_and(|c| is_date(line.cell(c)));
    let mut table = Table {
        titles: titles.map(|l| {
            l.cells()
                .map(|(column, cell)| (column, meaning(cell)))
                .collect()
        }),
        // All that can be read: one that says something else changes what is suggested.
        movements: below
            .iter()
            .filter(has_date)
            .take(MAX_ROWS as usize)
            .collect(),
        is_sorted: false,
    };
    let date = date.or_else(|| table.the(Meaning::Date));
    let date_format = date.map_or(DateFormat::DayMonthYear, |c| date_format(&grid.lines, c));
    table.sort(date, date_format);

    // The titles are right above the first movement, and what is read has no others.
    let is_one_table = below.first().is_some_and(|l| has_date(&l))
        && !above.iter().any(|l| is_movement(l, date))
        && !below.iter().any(|l| known_titles(l) > 1);
    let amount = is_one_table.then(|| table.amount(date, below)).flatten();
    let balance = table.the(Meaning::Balance);
    let decimal = match amount {
        Some(amount) => decimal(&table.movements, columns_of(amount).chain(balance)),
        None => decimal(
            &table.movements,
            (0..grid.width()).filter(|c| Some(*c) != date),
        ),
    };
    let suited = |meaning, suits: fn(&Column) -> bool| {
        let column = table.the(meaning);
        column.filter(|c| suits(&table.column(*c)))
    };
    let draft = MappingDraft {
        sheet: None,
        encoding: None,
        delimiter: None,
        header_row: titles.map_or(0, |l| l.number),
        date,
        date_format,
        description: table.description(date, grid.width()),
        decimal,
        amount,
        category: suited(Meaning::Category, |c| c.are_categories()),
        installment: suited(Meaning::Installment, |c| c.is_empty_or_some(is_installment)),
        balance,
    };
    // One that can't be saved isn't suggested.
    let misfit = |mapping| titles::misfit(grid, &mapping).ok().flatten();
    let is_unfit = draft.complete().and_then(misfit).is_some();
    Some(MappingDraft {
        amount: amount.filter(|_| !is_unfit),
        ..draft
    })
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

fn columns_of(amount: AmountColumns) -> impl Iterator<Item = u32> {
    let (one, two) = match amount {
        AmountColumns::Single { column, .. } => (column, None),
        AmountColumns::DebitCredit { debit, credit } => (debit, Some(credit)),
    };
    std::iter::once(one).chain(two)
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

fn date_format(lines: &[Line], column: u32) -> DateFormat {
    let read = |format: DateFormat| {
        let cells = lines.iter().filter_map(|l| l.cell(column));
        cells.filter(|c| cells::date(c, format).is_some()).count()
    };
    let best = DATE_FORMATS.into_iter().rev().max_by_key(|f| read(*f));
    best.unwrap_or(DateFormat::DayMonthYear)
}

fn is_movement(line: &Line, date: Option<u32>) -> bool {
    date.is_some_and(|c| is_date(line.cell(c))) && has_amount(line)
}

/// How many of its cells are a title that is known.
fn known_titles(line: &Line) -> usize {
    line.cells().filter(|(_, c)| meaning(c).is_some()).count()
}

/// The place of the line with known titles that has the most movements below it, up to the next
/// one: a summary has its own, and a date too. On a tie, the one with the most known titles, and
/// the last of them. Without any, titles that nobody knows are right above the first movement.
fn title_line(lines: &[Line], date: Option<u32>) -> Option<usize> {
    // A movement that can't be read has an amount, and titles don't; a heading has fewer cells, or
    // none over the dates.
    let are_titles = |line: &Line| {
        line.cells().count() > 2
            && date.is_none_or(|date| line.cell(date).is_some_and(|c| !is_date(Some(c))))
            && line
                .cells()
                .all(|(_, cell)| matches!(cell, Cell::Text(_)) && !is_amount(cell))
    };
    // The movements below each, its known titles and its place.
    let mut known: Vec<(usize, usize, usize)> = Vec::new();
    for (place, line) in lines.iter().enumerate() {
        if is_movement(line, date) {
            if let Some((movements, ..)) = known.last_mut() {
                *movements += 1;
            }
        } else if known_titles(line) > 1 && are_titles(line) {
            known.push((0, known_titles(line), place));
        }
    }
    if let Some((.., place)) = known.into_iter().max() {
        return Some(place);
    }
    // A heading may have a date too, such as the day it was printed, but no amount.
    let first = lines.iter().position(|l| is_movement(l, date));
    let dated = |line: &Line| date.is_some_and(|c| is_date(line.cell(c)));
    let first = first.or_else(|| lines.iter().position(dated));
    let above = first.unwrap_or(lines.len()).checked_sub(1)?;
    are_titles(&lines[above]).then_some(above)
}

/// What each title means, and the movements, the oldest first where their dates say it.
struct Table<'a> {
    /// `None` when there are none.
    titles: Option<Vec<(u32, Option<Meaning>)>>,
    movements: Vec<&'a Line>,
    /// Whether the dates say it.
    is_sorted: bool,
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
            text.chars().count() > LONGEST_CATEGORY || normalize_name(&text).starts_with("total")
        };
        self.count(is_section) == 0 && self.mostly(|c| matches!(c, Cell::Text(_)) && !is_amount(c))
    }
}

impl Table<'_> {
    fn titles(&self) -> &[(u32, Option<Meaning>)] {
        self.titles.as_deref().unwrap_or_default()
    }

    /// The only column whose title means this.
    fn the(&self, meaning: Meaning) -> Option<u32> {
        let mut titled = self.titles().iter().filter(|(_, m)| *m == Some(meaning));
        let (column, _) = titled.next()?;
        titled.next().is_none().then_some(*column)
    }

    fn column(&self, column: u32) -> Column<'_> {
        let cells = self.movements.iter().filter_map(|l| l.cell(column));
        let is_something = |c: &&Cell| !matches!(c, Cell::NoResult) && !cells::is_dash(c);
        Column(cells.filter(is_something).collect())
    }

    fn sort(&mut self, date: Option<u32>, format: DateFormat) {
        let read = |line: &&Line| cells::date(line.cell(date?)?, format);
        let dates: Vec<_> = self.movements.iter().map(read).collect();
        let is_newest_first = dates.is_sorted_by(|a, b| a >= b);
        self.is_sorted = is_newest_first != dates.is_sorted();
        if self.is_sorted && is_newest_first {
            self.movements.reverse();
        }
    }

    /// Cargo and abono, or one amount whose signs the file tells: only when every title is known
    /// and no two mean the same, so that there is one way to read them (DEC-539).
    fn amount(&self, date: Option<u32>, below: &[Line]) -> Option<AmountColumns> {
        let titles = self.titles();
        let is_titled = |column: u32| titles.binary_search_by_key(&column, |(c, _)| *c).is_ok();
        let are_known = titles.iter().all(|(column, meaning)| {
            meaning.is_some_and(|m| m == Meaning::Beside || self.the(m) == Some(*column))
        });
        let are_titled = below.iter().all(|l| l.cells().all(|(c, _)| is_titled(c)));
        if !are_known || !are_titled || date != self.the(Meaning::Date) {
            return None;
        }
        let [debit, credit, amount] =
            [Meaning::Charge, Meaning::Credit, Meaning::Amount].map(|m| self.the(m));
        match (debit, credit, amount) {
            (Some(debit), Some(credit), None) => Some(AmountColumns::DebitCredit { debit, credit }),
            (None, None, Some(column)) => {
                let charges = self.charges(column)?;
                Some(AmountColumns::Single { column, charges })
            }
            _ => None,
        }
    }

    /// How charges are written in `column`: as the purchases in cuotas are, or as the balance
    /// moves. A sign alone doesn't say it: a month may have only payments.
    fn charges(&self, column: u32) -> Option<ChargeSign> {
        let cuotas = self.the(Meaning::Installment);
        let is_purchase = |line: &&&Line| {
            let cuota = cuotas.and_then(|c| line.cell(c));
            cuota.is_some_and(is_installment)
        };
        let filled = |line: &&Line| line.cell(column).filter(|c| is_filled(c)).map(is_negative);
        let purchases = self.movements.iter().filter(is_purchase);
        let purchases: Vec<bool> = purchases.filter_map(filled).collect();
        let all: Vec<bool> = self.movements.iter().filter_map(filled).collect();
        let by_purchases = match purchases.first() {
            Some(is_minus) if purchases.iter().any(|p| p != is_minus) => return None,
            // The rest may be payments written alike, unless some have the other sign.
            Some(is_minus) if all.len() > purchases.len() && !all.contains(&!is_minus) => None,
            Some(true) => Some(ChargeSign::Negative),
            Some(false) => Some(ChargeSign::Positive),
            None => None,
        };
        let by_balance = self.the(Meaning::Balance).and_then(|balance| {
            let decimal = decimal(&self.movements, [column, balance]);
            self.sign(
                &self.amounts(column, decimal),
                &self.balances(balance, decimal),
            )
        });
        match (by_purchases, by_balance) {
            (Some(one), Some(other)) if one != other => None,
            (one, other) => one.or(other),
        }
    }

    /// What each movement moves, an empty cell being nothing; `None` when it can't be read.
    fn amounts(&self, column: u32, decimal: char) -> Vec<Option<i64>> {
        let read = |line: &&Line| match line.cell(column).filter(|c| !cells::is_dash(c)) {
            Some(cell) => value(cell, decimal),
            None => Some(0),
        };
        self.movements.iter().map(read).collect()
    }

    fn balances(&self, column: u32, decimal: char) -> Vec<Option<i64>> {
        let read = |line: &&Line| value(line.cell(column)?, decimal);
        self.movements.iter().map(read).collect()
    }

    /// How charges are written when each amount is what the balance moved, between lines next to
    /// each other: on every line, and in one way only.
    fn sign(&self, amounts: &[Option<i64>], balances: &[Option<i64>]) -> Option<ChargeSign> {
        let read = || amounts.iter().zip(balances).map(|(a, b)| (*a).zip(*b));
        let pairs = read().zip(read().skip(1));
        let pairs: Vec<_> = pairs.filter_map(|(a, b)| a.zip(b)).collect();
        let adds_up = |is_oldest_first: bool, sign: i64| {
            let mut has_moved = false;
            let is_sum = pairs.iter().all(|(first, second)| {
                let (from, to) = match is_oldest_first {
                    true => (first, second),
                    false => (second, first),
                };
                has_moved |= to.0 != 0;
                let moved = to.1.checked_sub(from.1);
                moved.is_some() && moved == to.0.checked_mul(sign)
            });
            is_sum && has_moved
        };
        let either = |sign| adds_up(true, sign) || !self.is_sorted && adds_up(false, sign);
        match (either(1), either(-1)) {
            (true, false) => Some(ChargeSign::Negative),
            (false, true) => Some(ChargeSign::Positive),
            _ => None,
        }
    }

    /// By its title, or the column with the most text among those that no title says otherwise.
    fn description(&self, date: Option<u32>, width: u32) -> Option<u32> {
        let is_text =
            |cell: &Cell| matches!(cell, Cell::Text(_)) && !is_amount(cell) && !is_date(Some(cell));
        let titled = self.the(Meaning::Description);
        let titled = titled.filter(|c| self.column(*c).is_empty_or_some(is_text));
        titled.or_else(|| {
            let may_be = |column: &u32| match &self.titles {
                None => true,
                Some(titles) => titles.iter().any(|(c, meaning)| {
                    c == column && matches!(meaning, None | Some(Meaning::Description))
                }),
            };
            let free = (0..width).filter(|c| Some(*c) != date).filter(may_be);
            let texts = free.map(|c| (c, self.column(c)));
            let texts = texts.filter(|(_, t)| t.mostly(is_text));
            let length = |c: &Column| c.0.iter().map(|c| c.text().len()).sum::<usize>();
            // The first of them on a tie.
            let sized = texts.map(|(column, c)| (length(&c), std::cmp::Reverse(column)));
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

/// An amount other than zero, which some files write in a cell they don't use.
fn is_filled(cell: &Cell) -> bool {
    is_amount(cell) && cell.text().contains(|c| matches!(c, '1'..='9'))
}

/// An amount to add up with others of its file, whatever the mark of its currency: in the
/// built-in one with the most decimals.
fn value(cell: &Cell, decimal: char) -> Option<i64> {
    let text = cell.text();
    let amount = |cell| Some(cells::amount(cell, decimal, Currency::CLF)?.minor);
    match cell {
        Cell::Text(_) => {
            let value = amount(&Cell::Text(digits(&text)?.into()))?;
            if is_negative(cell) {
                value.checked_neg()
            } else {
                Some(value)
            }
        }
        _ => amount(cell),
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

fn is_negative(cell: &Cell) -> bool {
    let text = cell.text();
    is_amount(cell) && text.contains(['-', '\u{2212}', '('])
}

/// What most amounts written as text say; `,` when they don't.
fn decimal(movements: &[&Line], columns: impl IntoIterator<Item = u32>) -> char {
    let columns: Vec<u32> = columns.into_iter().collect();
    let (mut points, mut commas) = (0, 0);
    for line in movements {
        for cell in columns.iter().filter_map(|c| line.cell(*c)) {
            match cell {
                Cell::Text(text) => match digits(text).and_then(decimal_of) {
                    Some('.') => points += 1,
                    Some(_) => commas += 1,
                    None => {}
                },
                Cell::Number(_) | Cell::Date(_) | Cell::NoResult => {}
            }
        }
    }
    if points > commas { '.' } else { ',' }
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
