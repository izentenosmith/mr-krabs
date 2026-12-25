//! How a statement seems to be written: its titles in Spanish or English, and what its columns
//! hold. No bank is known here (DEC-501 Q2).

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::category::normalize_name;

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::{AmountColumns, ChargeSign, DateFormat, MappingDraft};

/// How many lines the columns are told from.
const SAMPLE: usize = 1_000;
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
        "credit",
        "credits",
        "deposits",
    ];
    pub(super) const AMOUNT: &[&str] = &["monto", "importe", "amount", "valor", "total"];
    pub(super) const BALANCE: &[&str] = &["saldo", "balance"];
    pub(super) const INSTALLMENT: &[&str] = &["cuota", "cuotas", "installment", "installments"];
    pub(super) const CATEGORY: &[&str] = &["categoria", "rubro", "category"];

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
    let first = grid.lines.iter().position(|l| has_date(&l));
    let titles = titles(&grid.lines[..first.unwrap_or(grid.lines.len())]);
    let movements: Vec<&Line> = grid.lines.iter().filter(has_date).take(SAMPLE).collect();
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
    let amount = table.amount(balance.is_some());
    match amount {
        Some(AmountColumns::Single { column, .. }) => table.take(Some(column)),
        Some(AmountColumns::DebitCredit { debit, credit }) => {
            table.take(Some(debit));
            table.take(Some(credit));
        }
        None => {}
    }
    // Without titles, an account's other number is its balance.
    let balance = balance.or_else(|| table.untitled_balance());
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

fn is_date(cell: Option<&Cell>) -> bool {
    cell.is_some_and(|cell| DATE_FORMATS.iter().any(|f| cells::date(cell, *f).is_some()))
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
/// on a tie. A row whose date can't be read has an amount, and titles don't.
fn titles(above: &[Line]) -> Option<&Line> {
    let are_titles = |line: &&Line| {
        line.cells().count() > 1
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
    above.iter().filter(are_titles).max_by_key(known)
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
        Column(cells.filter(|c| !matches!(c, Cell::NoResult)).collect())
    }

    /// The free column with the surest title whose cells suit it.
    fn titled(&self, words: &[&str], suits: impl Fn(&Column) -> bool) -> Option<u32> {
        let free = self.titles.iter().filter(|(c, _)| self.columns.contains(c));
        let ranked = free.filter_map(|(column, title)| Some((rank(title, words)?, *column)));
        let suited = ranked.filter(|(_, column)| suits(&self.column(*column)));
        suited.min().map(|(_, column)| column)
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

    fn amount(&self, has_balance: bool) -> Option<AmountColumns> {
        let titled = |words| self.titled(words, |t| t.all_blank_or_some(is_amount));
        let two = titled(words::CHARGE).zip(titled(words::CREDIT));
        if let Some((debit, credit)) = two.filter(|(debit, credit)| debit != credit) {
            return Some(AmountColumns::DebitCredit { debit, credit });
        }
        let single = titled(words::AMOUNT)
            .or_else(|| titled(words::CHARGE))
            .or_else(|| self.numbers().next());
        // Two neighbours that are never both filled, nor both empty.
        let next = single.and_then(|s| self.numbers().find(|c| *c > s));
        if let Some((debit, credit)) = single.zip(next)
            && self.titles.is_empty()
            && self
                .movements
                .iter()
                .all(|l| l.cell(debit).is_some() != l.cell(credit).is_some())
        {
            return Some(AmountColumns::DebitCredit { debit, credit });
        }
        let column = single?;
        let charges = self.charges(column, has_balance || next.is_some());
        Some(AmountColumns::Single { column, charges })
    }

    fn numbers(&self) -> impl Iterator<Item = u32> {
        self.free()
            .filter(|(_, c)| c.mostly(is_amount))
            .map(|(c, _)| c)
    }

    fn untitled_balance(&self) -> Option<u32> {
        self.numbers().next().filter(|_| self.titles.is_empty())
    }

    /// Without a minus anywhere, charges have none. In an account, which has a balance, a minus
    /// is a charge; in a card there are more charges than refunds.
    fn charges(&self, column: u32, is_account: bool) -> ChargeSign {
        let cells = self.column(column);
        let negative = cells.count(is_negative);
        let positive = cells.count(is_amount) - negative;
        if negative > 0 && (is_account || negative > positive) {
            ChargeSign::Negative
        } else {
            ChargeSign::Positive
        }
    }

    /// By its title, or the column with the most text.
    fn description(&self) -> Option<u32> {
        let is_text = |cell: &Cell| matches!(cell, Cell::Text(_)) && !is_amount(cell);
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
fn is_amount(cell: &Cell) -> bool {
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
        .all(|c| is_digit(c) || matches!(c, '.' | ','));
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
