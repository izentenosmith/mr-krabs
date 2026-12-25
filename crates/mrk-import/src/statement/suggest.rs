//! How a statement seems to be written: its titles in Spanish or English, and what its columns
//! hold. No bank is known here (DEC-501 Q2).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::{AmountColumns, ChargeSign, DateFormat, MappingDraft};

/// How many lines the columns are told from.
const SAMPLE: usize = 1_000;
/// How many columns of numbers are compared with each other.
const MOST_NUMBERS: usize = 10;
/// A longer text is a section of the statement, not a category.
const LONGEST_CATEGORY: usize = 40;

/// Day first when every date fits both.
const DATE_FORMATS: [DateFormat; 3] = [
    DateFormat::DayMonthYear,
    DateFormat::MonthDayYear,
    DateFormat::YearMonthDay,
];

/// Words of a title, without accents, the surest first.
mod words {
    pub(super) const DATE: &[&str] = &["fecha", "date"];
    pub(super) const DESCRIPTION: &[&str] = &[
        "descripcion",
        "detalle",
        "glosa",
        "comercio",
        "concepto",
        "movimiento",
        "transaccion",
        "description",
        "details",
        "merchant",
    ];
    pub(super) const CHARGE: &[&str] = &[
        "cargo",
        "cargos",
        "debito",
        "debitos",
        "cheques",
        "giros",
        "egreso",
        "egresos",
        "retiro",
        "retiros",
        "debit",
        "debits",
        "withdrawals",
    ];
    pub(super) const CREDIT: &[&str] = &[
        "abono",
        "abonos",
        "deposito",
        "depositos",
        "credito",
        "creditos",
        "ingreso",
        "ingresos",
        "credit",
        "credits",
        "deposits",
    ];
    pub(super) const AMOUNT: &[&str] = &["monto", "importe", "amount", "valor", "total"];
    pub(super) const BALANCE: &[&str] = &["saldo", "balance"];
    pub(super) const INSTALLMENT: &[&str] = &["cuota", "cuotas", "installment", "installments"];
    pub(super) const CATEGORY: &[&str] = &["categoria", "rubro", "category"];

    /// Of a column in another currency, which has its twin in the account's.
    pub(super) const FOREIGN: &[&str] = &[
        "us", "usd", "dolar", "dolares", "eur", "euro", "euros", "origen",
    ];
    /// Of a balance that is owed.
    pub(super) const DEBT: &[&str] = &["deuda", "adeudado", "utilizado"];

    pub(super) const ALL: [&[&str]; 8] = [
        DATE,
        DESCRIPTION,
        CHARGE,
        CREDIT,
        AMOUNT,
        BALANCE,
        INSTALLMENT,
        CATEGORY,
    ];
}

/// Everything but the sheet, or the encoding and delimiter. `None` when there are no lines.
pub(super) fn columns(grid: &Grid) -> Option<MappingDraft> {
    let date = date_column(&grid.lines);
    let has_date = |line: &&Line| date.is_some_and(|c| is_date(line.cell(c)));
    // A heading may have a date too, such as the day it was printed, but no amount.
    let has_amount = |line: &Line| line.cells().any(|(_, cell)| is_amount(cell));
    let first = grid
        .lines
        .iter()
        .position(|l| has_date(&l) && has_amount(l));
    let first = first.or_else(|| grid.lines.iter().position(|l| has_date(&l)));
    let (above, below) = grid.lines.split_at(first.unwrap_or(grid.lines.len()));
    let titles = titles(above.iter().filter(|l| !has_date(l)), date, below.first());
    let movements: Vec<&Line> = below.iter().filter(has_date).take(SAMPLE).collect();
    let mut table = Table {
        titles: titles.map(words_of).unwrap_or_default(),
        columns: grid
            .lines
            .iter()
            .take(SAMPLE)
            .flat_map(|l| l.cells().map(|(column, _)| column))
            .collect(),
        movements,
    };
    let date = date.or_else(|| table.titled(words::DATE, |_| true));
    table.take(date);

    let installment = table.installment();
    table.take(installment);
    let balance = table.titled(words::BALANCE, |t| t.all_blank_or_some(is_amount));
    table.take(balance);
    let amount = table.amount(balance, installment.is_some());
    match amount {
        Some(AmountColumns::Single { column, .. }) => table.take(Some(column)),
        Some(AmountColumns::DebitCredit { debit, credit }) => {
            table.take(Some(debit));
            table.take(Some(credit));
        }
        None => {}
    }
    // Without titles, an account's other number is its balance.
    let balance = balance.or_else(|| table.untitled_balance(amount));
    table.take(balance);
    let category = table.titled(words::CATEGORY, |t| t.are_categories());
    table.take(category);

    grid.lines.first()?;
    Some(MappingDraft {
        sheet: None,
        encoding: None,
        delimiter: None,
        header_row: titles.map_or(0, |l| l.number),
        date,
        date_format: date.map_or(DateFormat::DayMonthYear, |c| date_format(&grid.lines, c)),
        description: table.description(),
        decimal: decimal(&table.movements, amount, balance),
        amount,
        category,
        installment,
        balance,
    })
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

/// Of the lines above the first movement, the one with the most known titles; the last of them
/// on a tie. A row whose date can't be read has an amount, and titles don't; a heading has fewer
/// cells, or none over the dates. Titles that nobody knows are over each cell of the `first`
/// movement.
fn titles<'a>(
    above: impl Iterator<Item = &'a Line>,
    date: Option<u32>,
    first: Option<&Line>,
) -> Option<&'a Line> {
    let are_titles = |line: &&Line| {
        line.cells().count() > 2
            && date.is_none_or(|date| line.cell(date).is_some())
            && line
                .cells()
                .all(|(_, cell)| matches!(cell, Cell::Text(_)) && !is_amount(cell))
    };
    let known = |line: &&Line| {
        let titles = words_of(line);
        let is_known =
            |words: &&&[&str]| titles.iter().any(|(_, title)| rank(title, words).is_some());
        words::ALL.iter().filter(is_known).count()
    };
    let is_over = |line: &Line| {
        first.is_some_and(|first| first.cells().all(|(column, _)| line.cell(column).is_some()))
    };
    let are_known = |line: &&Line| known(line) > 0 || is_over(line);
    above.filter(are_titles).filter(are_known).max_by_key(known)
}

type Title = (u32, Vec<String>);

fn words_of(line: &Line) -> Vec<Title> {
    let words = |cell: &Cell| {
        let title = normalize_name(&cell.text());
        let words = title.split(|c: char| !c.is_alphanumeric());
        words.map(str::to_owned).collect()
    };
    line.cells()
        .map(|(column, cell)| (column, words(cell)))
        .collect()
}

/// The place in `words` of the surest one that the title has.
fn rank(title: &[String], words: &[&str]) -> Option<usize> {
    words
        .iter()
        .position(|word| title.iter().any(|t| t == word))
}

/// The movements, and the columns nobody has taken yet.
struct Table<'a> {
    titles: Vec<Title>,
    columns: BTreeSet<u32>,
    movements: Vec<&'a Line>,
}

/// The cells of one column that aren't empty, in the movements.
struct Column<'a>(Vec<&'a Cell>);

impl Column<'_> {
    fn count(&self, is: impl Fn(&Cell) -> bool) -> usize {
        self.0.iter().filter(|c| is(c)).count()
    }

    fn all_blank_or_some(&self, is: impl Fn(&Cell) -> bool) -> bool {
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
    fn take(&mut self, column: Option<u32>) {
        if let Some(column) = column {
            self.columns.remove(&column);
        }
    }

    fn column(&self, column: u32) -> Column<'_> {
        let cells = self.movements.iter().filter_map(|l| l.cell(column));
        let is_something = |c: &&Cell| !matches!(c, Cell::NoResult) && !cells::is_dash(c);
        Column(cells.filter(is_something).collect())
    }

    /// The free column with the surest title whose cells suit it, in the account's currency if
    /// there is one.
    fn titled(&self, words: &[&str], suits: impl Fn(&Column) -> bool) -> Option<u32> {
        let free = self.titles.iter().filter(|(c, _)| self.columns.contains(c));
        let ranked = free.filter_map(|(column, title)| {
            let is_foreign = rank(title, words::FOREIGN).is_some();
            Some((is_foreign, rank(title, words)?, *column))
        });
        let suited = ranked.filter(|(.., column)| suits(&self.column(*column)));
        suited.min().map(|(.., column)| column)
    }

    fn free(&self) -> impl Iterator<Item = (u32, Column<'_>)> {
        self.columns.iter().map(|c| (*c, self.column(*c)))
    }

    fn installment(&self) -> Option<u32> {
        self.titled(words::INSTALLMENT, |t| t.all_blank_or_some(is_installment))
            .or_else(|| {
                let mut free = self.free();
                free.find(|(_, c)| c.mostly(is_installment)).map(|(c, _)| c)
            })
    }

    /// Of a purchase in cuotas, what this month brings (DEC-523), and whether every line has it.
    fn amount_of_cuota(&self) -> Option<(u32, bool)> {
        let mut free = self.titles.iter().filter(|(c, _)| self.columns.contains(c));
        let is_it = |(_, title): &&Title| {
            rank(title, words::AMOUNT).is_some() && rank(title, words::INSTALLMENT).is_some()
        };
        let (column, _) = free.find(is_it)?;
        let filled = self.column(*column).count(is_filled);
        (filled > 0).then_some((*column, filled == self.movements.len()))
    }

    fn amount(&self, balance: Option<u32>, has_cuotas: bool) -> Option<AmountColumns> {
        let titled = |words| self.titled(words, |t| t.all_blank_or_some(is_amount));
        let two = titled(words::CHARGE).zip(titled(words::CREDIT));
        if let Some((debit, credit)) = two.filter(|(debit, credit)| debit != credit) {
            return Some(AmountColumns::DebitCredit { debit, credit });
        }
        if self.titles.is_empty()
            && let Some(amount) = self.two_halves().or_else(|| self.sums())
        {
            return Some(amount);
        }
        let of_cuota = self.amount_of_cuota().filter(|_| has_cuotas);
        // The total is wrong for some lines and the cuota for the others: nobody can choose both.
        if let Some((_, false)) = of_cuota {
            return None;
        }
        let column = of_cuota
            .map(|(column, _)| column)
            .or_else(|| titled(words::AMOUNT))
            .or_else(|| titled(words::CHARGE))
            .or_else(|| self.numbers().next())?;
        let charges = self.charges(column, balance);
        Some(AmountColumns::Single { column, charges })
    }

    /// Two neighbours of which each movement fills one, and both are filled at some time.
    fn two_halves(&self) -> Option<AmountColumns> {
        let numbers: Vec<u32> = self.numbers().collect();
        let fills = |line: &Line, column| line.cell(column).is_some_and(is_filled);
        let are_halves = |pair: &&[u32]| {
            let lines = || {
                self.movements
                    .iter()
                    .map(|l| (fills(l, pair[0]), fills(l, pair[1])))
            };
            lines().all(|(debit, credit)| debit != credit)
                && lines().any(|(debit, _)| debit)
                && lines().any(|(_, credit)| credit)
        };
        let halves = numbers.windows(2).find(are_halves)?;
        Some(AmountColumns::DebitCredit {
            debit: halves[0],
            credit: halves[1],
        })
    }

    fn numbers(&self) -> impl Iterator<Item = u32> {
        self.free()
            .filter(|(_, c)| c.mostly(is_amount))
            .map(|(c, _)| c)
    }

    /// The first amount that adds up to a balance, without titles to say which they are.
    fn sums(&self) -> Option<AmountColumns> {
        let mut numbers = self.numbers().take(MOST_NUMBERS);
        numbers.find_map(|column| {
            let charges = self.any_balance_says(column)?;
            Some(AmountColumns::Single { column, charges })
        })
    }

    /// How charges are written in `column`, when it adds up to some other column of numbers. One
    /// that only counts lines adds up to any other that grows by one.
    fn any_balance_says(&self, column: u32) -> Option<ChargeSign> {
        if self.column(column).0.iter().all(|c| c.text() == "1") {
            return None;
        }
        let others = self.numbers().filter(|c| *c != column).take(MOST_NUMBERS);
        let amount = AmountColumns::Single {
            column,
            charges: ChargeSign::Negative,
        };
        others
            .into_iter()
            .find_map(|balance| self.adds_up(amount, balance))
    }

    fn untitled_balance(&self, amount: Option<AmountColumns>) -> Option<u32> {
        if !self.titles.is_empty() {
            return None;
        }
        let amount = amount?;
        self.numbers().find(|b| self.adds_up(amount, *b).is_some())
    }

    /// How charges are written, when the balance goes up or down by most of the amounts. The
    /// movements may be in either order. Two columns say it themselves: a charge is negative.
    fn adds_up(&self, amount: AmountColumns, balance: u32) -> Option<ChargeSign> {
        let decimal = decimal(&self.movements, Some(amount), Some(balance));
        let read = |line: &Line, column| value(line.cell(column)?, decimal);
        let moved = |line: &Line| match amount {
            AmountColumns::Single { column, .. } => read(line, column),
            AmountColumns::DebitCredit { debit, credit } => {
                let charged = read(line, debit).unwrap_or(0).checked_abs()?;
                read(line, credit).unwrap_or(0).checked_sub(charged)
            }
        };
        let read = |line: &&Line| moved(line).zip(read(line, balance));
        let read: Vec<Option<(i64, i64)>> = self.movements.iter().map(read).collect();
        // Only movements next to each other.
        let pairs = || {
            let pairs = read.iter().zip(read.iter().skip(1));
            pairs.filter_map(|(first, second)| Some((first.as_ref()?, second.as_ref()?)))
        };
        // How many agree, by the order of the movements and by the sign of a charge.
        let agree = |is_newest_first: bool, sign: i64| {
            let is_sum = |(first, second): &(&(i64, i64), &(i64, i64))| {
                let (from, to) = match is_newest_first {
                    true => (second, first),
                    false => (first, second),
                };
                let moved = to.1.checked_sub(from.1);
                to.0 != 0 && moved.is_some() && moved == to.0.checked_mul(sign)
            };
            pairs().filter(is_sum).count()
        };
        let negative = agree(false, 1).max(agree(true, 1));
        let positive = agree(false, -1).max(agree(true, -1));
        let is_most = |count: usize| 2 * count > pairs().count();
        match negative.cmp(&positive) {
            Ordering::Greater if is_most(negative) => Some(ChargeSign::Negative),
            Ordering::Less if is_most(positive) => Some(ChargeSign::Positive),
            _ => None,
        }
    }

    /// What the balance says, or else a written `+`. Without a minus anywhere, charges have none.
    /// In an account, which has a balance, a minus is a charge; in a card there are more charges
    /// than refunds.
    fn charges(&self, column: u32, balance: Option<u32>) -> ChargeSign {
        let cells = self.column(column);
        // What is owed goes up with each charge.
        let is_debt =
            |(c, title): &Title| Some(*c) == balance && rank(title, words::DEBT).is_some();
        let balance = balance.filter(|_| !self.titles.iter().any(is_debt));
        let amount = AmountColumns::Single {
            column,
            charges: ChargeSign::Negative,
        };
        let said = balance.and_then(|b| self.adds_up(amount, b));
        if let Some(sign) = said.or_else(|| self.any_balance_says(column)) {
            return sign;
        }
        if cells.count(|c| is_amount(c) && c.text().contains('+')) > 0 {
            return ChargeSign::Negative;
        }
        let negative = cells.count(is_negative);
        let positive = cells.count(is_amount) - negative;
        if negative > 0 && (balance.is_some() || negative > positive) {
            ChargeSign::Negative
        } else {
            ChargeSign::Positive
        }
    }

    /// By its title, or the column with the most text.
    fn description(&self) -> Option<u32> {
        let is_text =
            |cell: &Cell| matches!(cell, Cell::Text(_)) && !is_amount(cell) && !is_date(Some(cell));
        self.titled(words::DESCRIPTION, |t| t.all_blank_or_some(is_text))
            .or_else(|| {
                let texts = self.free().filter(|(_, c)| c.mostly(is_text));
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
fn decimal(movements: &[&Line], amount: Option<AmountColumns>, balance: Option<u32>) -> char {
    let (one, two) = match amount {
        Some(AmountColumns::Single { column, .. }) => (Some(column), None),
        Some(AmountColumns::DebitCredit { debit, credit }) => (Some(debit), Some(credit)),
        None => (None, None),
    };
    let columns = [one, two, balance];
    let (mut points, mut commas) = (0, 0);
    for line in movements {
        for cell in columns.iter().flatten().filter_map(|c| line.cell(*c)) {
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
