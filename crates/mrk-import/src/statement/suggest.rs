//! How a statement seems to be written: its titles in Spanish or English, and what its columns
//! hold. No bank is known here (DEC-501 Q2).

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::{AmountColumns, ChargeSign, DateFormat, MAX_ROWS, MappingDraft, titles};

/// How many lines the column of dates is told from.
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

    /// Of a balance that is owed, which goes up with each charge.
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
    let first = grid
        .lines
        .iter()
        .position(|l| has_date(&l) && has_amount(l));
    let first = first.or_else(|| grid.lines.iter().position(|l| has_date(&l)));
    let (above, below) = grid.lines.split_at(first.unwrap_or(grid.lines.len()));
    let titles = titles(above, date);
    // All that can be read: one that says something else changes what is suggested.
    let movements: Vec<&Line> = below
        .iter()
        .filter(has_date)
        .take(MAX_ROWS as usize)
        .collect();
    let mut table = Table {
        titles: titles.map(words_of).unwrap_or_default(),
        columns: (0..grid.width()).collect(),
        movements,
        is_sorted: false,
    };
    let date = date.or_else(|| table.titled(words::DATE, |_| true));
    table.take(date);
    let date_format = date.map_or(DateFormat::DayMonthYear, |c| date_format(&grid.lines, c));
    table.sort(date, date_format);

    let installment = table.titled(words::INSTALLMENT, |t| t.all_blank_or_some(is_installment));
    table.take(installment);
    let (amount, balance) = if table.titles.is_empty() {
        table.untitled_amount()
    } else {
        let balance = table.balance();
        table.take(balance);
        (table.amount(balance, installment), balance)
    };
    table.take(balance);
    let decimal = match amount {
        Some(amount) => decimal(&table.movements, columns_of(amount).chain(balance)),
        None => decimal(&table.movements, table.numbers().into_iter().chain(balance)),
    };
    for column in amount.into_iter().flat_map(columns_of) {
        table.take(Some(column));
    }
    let category = table.titled(words::CATEGORY, |t| t.are_categories());
    table.take(category);

    grid.lines.first()?;
    let draft = MappingDraft {
        sheet: None,
        encoding: None,
        delimiter: None,
        header_row: titles.map_or(0, |l| l.number),
        date,
        date_format,
        description: table.description(),
        decimal,
        amount,
        category,
        installment,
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

/// Of the lines above the first movement, the one with the most known titles; the last of them
/// on a tie. A row whose date can't be read has an amount, and titles don't; a heading has fewer
/// cells, or none over the dates. Titles that nobody knows are right above the first movement.
fn titles(above: &[Line], date: Option<u32>) -> Option<&Line> {
    let are_titles = |line: &&Line| {
        line.cells().count() > 2
            && date.is_none_or(|date| line.cell(date).is_some_and(|c| !is_date(Some(c))))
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
    let last = above.last().map(|l| l.number);
    let are_known = |line: &&Line| known(line) > 0 || Some(line.number) == last;
    let titles = above.iter().filter(are_titles).filter(are_known);
    titles.max_by_key(known)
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

/// The movements, the oldest first where their dates say it, and the columns nobody has taken yet.
struct Table<'a> {
    titles: Vec<Title>,
    columns: BTreeSet<u32>,
    movements: Vec<&'a Line>,
    /// Whether the dates say it.
    is_sorted: bool,
}

/// How some amounts add up to a balance.
#[derive(Default)]
struct Sums {
    /// Every line does, with charges as negative amounts.
    are_signed: bool,
    /// Every line does, with charges as positive ones.
    are_unsigned: bool,
    /// Some line does, or no two lines tell.
    is_any: bool,
}

impl Sums {
    fn sign(&self) -> Option<ChargeSign> {
        match (self.are_signed, self.are_unsigned) {
            (true, false) => Some(ChargeSign::Negative),
            (false, true) => Some(ChargeSign::Positive),
            _ => None,
        }
    }

    fn are_none(&self) -> bool {
        !self.is_any
    }
}

/// Cargo and abono as one amount, when no line has both and each has some.
fn both(debits: &[Option<i64>], credits: &[Option<i64>]) -> Option<Vec<Option<i64>>> {
    let is_used = |amounts: &[Option<i64>]| amounts.iter().flatten().any(|a| *a != 0);
    if !is_used(debits) || !is_used(credits) {
        return None;
    }
    let one = |(debit, credit): (&Option<i64>, &Option<i64>)| {
        let (debit, credit) = ((*debit)?.checked_abs()?, (*credit)?);
        (debit == 0 || credit == 0).then(|| Some(credit - debit))
    };
    debits.iter().zip(credits).map(one).collect()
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

    fn sort(&mut self, date: Option<u32>, format: DateFormat) {
        let read = |line: &&Line| cells::date(line.cell(date?)?, format);
        let dates: Vec<_> = self.movements.iter().map(read).collect();
        let is_newest_first = dates.is_sorted_by(|a, b| a >= b);
        self.is_sorted = is_newest_first != dates.is_sorted();
        if self.is_sorted && is_newest_first {
            self.movements.reverse();
        }
    }

    /// The free columns with one of these words in their title.
    fn all_titled(&self, words: &[&str]) -> Vec<(usize, u32)> {
        let free = self.titles.iter().filter(|(c, _)| self.columns.contains(c));
        let ranked = free.filter_map(|(column, title)| Some((rank(title, words)?, *column)));
        ranked.collect()
    }

    /// The one of them with the surest title whose cells suit it.
    fn titled(&self, words: &[&str], suits: impl Fn(&Column) -> bool) -> Option<u32> {
        let ranked = self.all_titled(words).into_iter();
        let suited = ranked.filter(|(_, column)| suits(&self.column(*column)));
        suited.min().map(|(_, column)| column)
    }

    fn free(&self) -> impl Iterator<Item = (u32, Column<'_>)> {
        self.columns.iter().map(|c| (*c, self.column(*c)))
    }

    fn balance(&self) -> Option<u32> {
        let debts = self.all_titled(words::DEBT);
        let is_debt = |column| debts.iter().any(|(_, debt)| *debt == column);
        let titled = self.all_titled(words::BALANCE).into_iter();
        let suited = titled.filter(|(_, column)| {
            !is_debt(*column) && self.column(*column).all_blank_or_some(is_amount)
        });
        suited.min().map(|(_, column)| column)
    }

    fn numbers(&self) -> Vec<u32> {
        let numbers = self.free().filter(|(_, c)| c.count(is_amount) > 0);
        numbers.map(|(column, _)| column).collect()
    }

    /// Cargo and abono, or one amount whose signs the file tells. With another that could be it,
    /// such as one in another currency or the total of a purchase in cuotas, nobody but the user
    /// can choose (DEC-537).
    fn amount(&self, balance: Option<u32>, cuotas: Option<u32>) -> Option<AmountColumns> {
        let titled = |words| -> Vec<u32> {
            let titled = self.all_titled(words).into_iter().map(|(_, column)| column);
            let suited = titled.filter(|c| self.column(*c).all_blank_or_some(is_amount));
            suited.collect()
        };
        let (debits, credits) = (titled(words::CHARGE), titled(words::CREDIT));
        match (&debits[..], &credits[..], &titled(words::AMOUNT)[..]) {
            ([debit], [credit], _) if debit != credit => Some(AmountColumns::DebitCredit {
                debit: *debit,
                credit: *credit,
            }),
            ([], [], [column]) => {
                let charges = self.charges(*column, balance, cuotas)?;
                Some(AmountColumns::Single {
                    column: *column,
                    charges,
                })
            }
            _ => None,
        }
    }

    /// How charges are written in `column`: as the purchases in cuotas are, as its balance says,
    /// or all with their sign. Without any sign, all are charges, when nothing else says anything.
    fn charges(
        &self,
        column: u32,
        balance: Option<u32>,
        cuotas: Option<u32>,
    ) -> Option<ChargeSign> {
        let is_purchase = |line: &Line| {
            let cuota = cuotas.and_then(|c| line.cell(c));
            cuota.is_some_and(is_installment)
        };
        let purchases = self.movements.iter().filter(|l| is_purchase(l));
        let purchases = purchases.filter_map(|l| l.cell(column));
        let purchases = Column(purchases.filter(|c| is_filled(c)).collect());
        if !purchases.0.is_empty() {
            return match purchases.count(is_negative) {
                0 => Some(ChargeSign::Positive),
                all if all == purchases.0.len() => Some(ChargeSign::Negative),
                _ => None,
            };
        }
        let sums = |other: u32| {
            let decimal = decimal(&self.movements, [column, other]);
            let amounts = self.amounts(column, decimal);
            self.sums(&amounts, &self.balances(other, decimal))
        };
        if let Some(sign) = balance.and_then(|b| sums(b).sign()) {
            return Some(sign);
        }
        let cells = self.column(column);
        let is_signed = |c: &Cell| is_filled(c) && (is_negative(c) || c.text().contains('+'));
        match cells.count(is_signed) {
            0 if balance.is_none() && !self.has_abono() => {
                let numbers = self.numbers();
                let mut others = numbers.iter().filter(|c| **c != column);
                let is_alone =
                    numbers.len() <= MOST_NUMBERS && others.all(|other| sums(*other).are_none());
                is_alone.then_some(ChargeSign::Positive)
            }
            signed if signed > 0 && signed == cells.count(is_filled) => Some(ChargeSign::Negative),
            _ => None,
        }
    }

    /// Whether some cell only says that its movement came in.
    fn has_abono(&self) -> bool {
        let is_abono = |cell: &Cell| words::CREDIT.contains(&&*normalize_name(&cell.text()));
        self.free().any(|(_, c)| c.count(is_abono) > 0)
    }

    /// The only number there is, or else the only one, or the only pair, that adds up to a balance
    /// on every line; and that balance.
    fn untitled_amount(&self) -> (Option<AmountColumns>, Option<u32>) {
        let numbers = self.numbers();
        if let [column] = numbers[..] {
            let charges = self.charges(column, None, None);
            let amount = charges.map(|charges| AmountColumns::Single { column, charges });
            return (amount, None);
        }
        if numbers.len() > MOST_NUMBERS {
            return (None, None);
        }
        let decimal = decimal(&self.movements, numbers.iter().copied());
        let amounts: Vec<_> = numbers.iter().map(|c| self.amounts(*c, decimal)).collect();
        let columns = || numbers.iter().copied().zip(&amounts);
        let mut found = Vec::new();
        for balance in numbers.iter().copied() {
            let balances = self.balances(balance, decimal);
            if balances.contains(&None) {
                continue;
            }
            let others = || columns().filter(|(column, _)| *column != balance);
            for (column, amounts) in others() {
                // One that is always the same may only count the lines.
                let is_count = amounts.iter().all(|a| *a == amounts[0]);
                let sign = self.sums(amounts, &balances).sign();
                if let Some(charges) = sign.filter(|_| !is_count && !amounts.contains(&None)) {
                    found.push((AmountColumns::Single { column, charges }, balance));
                }
                for (credit, credits) in others().filter(|(credit, _)| *credit != column) {
                    let Some(both) = both(amounts, credits) else {
                        continue;
                    };
                    if self.sums(&both, &balances).sign() == Some(ChargeSign::Negative) {
                        let debit = column;
                        found.push((AmountColumns::DebitCredit { debit, credit }, balance));
                    }
                }
            }
        }
        match found[..] {
            [(amount, balance), ref others @ ..] if others.iter().all(|(a, _)| *a == amount) => {
                (Some(amount), Some(balance))
            }
            _ => (None, None),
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

    /// Compares each amount with what the balance moved, between lines next to each other.
    fn sums(&self, amounts: &[Option<i64>], balances: &[Option<i64>]) -> Sums {
        let read = || amounts.iter().zip(balances).map(|(a, b)| (*a).zip(*b));
        let pairs = read().zip(read().skip(1));
        let pairs: Vec<_> = pairs.filter_map(|(a, b)| a.zip(b)).collect();
        let ways = [(true, 1), (true, -1), (false, 1), (false, -1)];
        let ways = ways
            .into_iter()
            .filter(|(is_oldest_first, _)| *is_oldest_first || !self.is_sorted);
        let mut sums = Sums::default();
        for (is_oldest_first, sign) in ways {
            let moved = pairs.iter().map(|(first, second)| {
                let (from, to) = if is_oldest_first {
                    (first, second)
                } else {
                    (second, first)
                };
                (to.0, to.1.checked_sub(from.1))
            });
            let is_sum = |(amount, moved): &(i64, Option<i64>)| {
                moved.is_some() && *moved == amount.checked_mul(sign)
            };
            let agree = moved
                .clone()
                .filter(is_sum)
                .filter(|(amount, _)| *amount != 0)
                .count();
            sums.is_any |= agree > 0 || pairs.is_empty();
            if agree > 0 && moved.clone().all(|step| is_sum(&step)) {
                match sign {
                    1 => sums.are_signed = true,
                    _ => sums.are_unsigned = true,
                }
            }
        }
        sums
    }

    /// By its title, or the titled column with the most text; without titles, any.
    fn description(&self) -> Option<u32> {
        let is_text =
            |cell: &Cell| matches!(cell, Cell::Text(_)) && !is_amount(cell) && !is_date(Some(cell));
        self.titled(words::DESCRIPTION, |t| t.all_blank_or_some(is_text))
            .or_else(|| {
                let is_titled = |column: u32| {
                    self.titles.is_empty() || self.titles.iter().any(|(c, _)| *c == column)
                };
                let texts = self
                    .free()
                    .filter(|(c, t)| is_titled(*c) && t.mostly(is_text));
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
