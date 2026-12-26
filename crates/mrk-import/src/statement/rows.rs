//! Lines into rows, with the columns a [`Mapping`] says.

use std::cmp::Ordering;
use std::ops::ControlFlow;

use mrk_domain::recurring::Date;
use mrk_money::{Currency, Money};

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::suggest;
use super::titles::Titles;
use super::{
    AmountColumns, CellIssue, ChargeSign, Field, IssueCode, MAX_ROWS, Mapping, ReadError, Refusal,
    Statement, StatementRow, Totals,
};

pub(super) fn read(
    grid: &Grid,
    mapping: &Mapping,
    currency: Currency,
    on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
) -> Result<Statement, ReadError> {
    let mut rows = Vec::new();
    for (count, row) in (1..).zip(of_lines(grid, mapping, currency)) {
        if count > MAX_ROWS {
            return Err(Refusal::TooManyRows.into());
        }
        rows.push(row);
        if on_row(count).is_break() {
            return Err(ReadError::Stopped);
        }
    }
    sign_balances(&mut rows, mapping);
    let above = rows.partition_point(|r| r.line <= mapping.header_row);
    let (above, below) = rows.split_at_mut(above);
    if below.iter().all(|r| r.date.is_none()) {
        let below = grid.lines.iter().filter(|l| l.number > mapping.header_row);
        return Err(without_dates(below.filter_map(|l| l.cell(mapping.date))).into());
    }
    let (movements, after) = mark_closing_lines(below);
    // A movement whose date can't be read may be the last one; a total has no digit there.
    let is_undated = |r: &StatementRow| {
        r.amount.is_some() && (!r.is_skipped || r.issues.iter().any(is_unreadable_date))
    };
    // Any of the others may be the last one too.
    let is_whole = above.is_empty()
        && !after.iter().any(is_undated)
        && movements.iter().chain(after).all(is_own);
    Ok(Statement {
        closing_balance: closing_balance(movements).filter(|_| is_whole),
        totals: Totals::Unchecked,
        rows,
    })
}

/// The rows of the file, as [`read`] gives them, for a mapping that may not suit it yet.
pub(super) fn shown(grid: &Grid, mapping: &Mapping, currency: Currency) -> Vec<StatementRow> {
    let mut rows: Vec<_> = of_lines(grid, mapping, currency).collect();
    sign_balances(&mut rows, mapping);
    let above = rows.partition_point(|r| r.line <= mapping.header_row);
    if rows[above..].iter().any(|r| r.date.is_some()) {
        mark_closing_lines(&mut rows[above..]);
    }
    rows
}

/// Those after the last dated row arrive skipped (DEC-519), apart from another table's (DEC-543)
/// and movements without their date (DEC-545), which wait for the user. Gives the rows up to that
/// one, and the rest.
fn mark_closing_lines(below: &mut [StatementRow]) -> (&[StatementRow], &[StatementRow]) {
    let last = below.iter().rposition(|r| r.date.is_some() && is_own(r));
    let (movements, after) = below.split_at_mut(last.map_or(0, |last| last + 1));
    // A total has the balance that is already there, or none.
    let closing = closing_balance(movements);
    let is_whole = |r: &StatementRow| r.amount.is_some() && r.balance.is_some();
    let is_moved = |r: &StatementRow| is_whole(r) && r.balance != closing;
    let has_movements = after.iter().any(is_moved);
    for row in after.iter_mut().filter(|r| is_own(r)) {
        row.is_skipped = !(has_movements && is_whole(row));
    }
    (movements, after)
}

/// Whether it is of the file's own table.
fn is_own(row: &StatementRow) -> bool {
    !row.issues.iter().any(|i| i.code == IssueCode::OtherTable)
}

/// The lines that are rows: all below the titles and, above them, those that may be movements
/// (DEC-543): an amount with a date or, below other titles, whatever has something as its amount
/// (DEC-545).
pub(super) fn lines<'a>(
    grid: &'a Grid,
    mapping: &'a Mapping,
) -> impl Iterator<Item = &'a Line> + 'a {
    let date = mapping.date;
    let mut is_table = false;
    grid.lines.iter().filter(move |line| {
        if line.number > mapping.header_row {
            return true;
        }
        // Titles are none of its rows, unless a digit says that they may be an amount in words.
        let has_digit = |cell: &Cell| cell.text().contains(|c: char| c.is_ascii_digit());
        let is_in_table =
            is_table && (!suggest::are_texts(line) || amount_cells(line, mapping).any(has_digit));
        is_table |= suggest::is_like_titles(line, Some(date));
        let is_dated = || suggest::is_date(line.cell(date));
        match is_in_table && line.number < mapping.header_row {
            true => amount_cells(line, mapping).next().is_some(),
            false => amount_cells(line, mapping).any(suggest::is_amount) && is_dated(),
        }
    })
}

fn amount_cells<'a>(line: &'a Line, mapping: &Mapping) -> impl Iterator<Item = &'a Cell> {
    let ([.., amount], credit) = mapping.required_columns();
    let columns = [Some(amount), credit].into_iter().flatten();
    columns.filter_map(|c| line.cell(c))
}

/// Every row. Below other titles they are of another table, until the file's own come again:
/// nothing says that a column holds the same there (DEC-541).
fn of_lines<'a>(
    grid: &'a Grid,
    mapping: &'a Mapping,
    currency: Currency,
) -> impl Iterator<Item = StatementRow> + 'a {
    let titles = grid.line(mapping.header_row).map(Titles::of_line);
    let mut is_below_titles = true;
    let mut is_other = false;
    lines(grid, mapping).map(move |line| {
        let mut row = row(line, mapping, currency);
        if line.number <= mapping.header_row {
            row.is_skipped = true;
            return row;
        }
        let was_below_titles = std::mem::take(&mut is_below_titles);
        if titles.as_ref().is_some_and(|titles| titles.are_in(line)) {
            is_below_titles = true;
            is_other = false;
        } else if suggest::are_texts(line) {
            // Right below the titles and with nothing over the dates, it is their second line.
            is_other |= !was_below_titles || line.cell(mapping.date).is_some();
        } else if is_other {
            row.issues.retain(|issue| issue.field != Field::Amount);
            row.issues.push(CellIssue {
                code: IssueCode::OtherTable,
                field: Field::Amount,
                cell: amount_cells(line, mapping)
                    .map(Cell::text)
                    .find(|text| !text.is_empty()),
                is_charge: None,
            });
            row.amount = None;
            row.balance = None;
        }
        row
    })
}

fn is_unreadable_date(issue: &CellIssue) -> bool {
    let has_digit = |text: &String| text.contains(|c: char| c.is_ascii_digit());
    issue.field == Field::Date && issue.cell.as_ref().is_some_and(has_digit)
}

/// A file that writes charges without a sign writes what is owed so too, unless its own sums say
/// that its balance is money held.
fn sign_balances(rows: &mut [StatementRow], mapping: &Mapping) {
    let AmountColumns::Single {
        charges: ChargeSign::Positive,
        ..
    } = mapping.amount
    else {
        return;
    };
    let count = |adds_up: fn(&StatementRow, &StatementRow) -> bool| {
        let pairs = rows.windows(2).filter(|pair| {
            let (a, b) = (&pair[0], &pair[1]);
            // Their dates say which came first; on one day it may be either.
            let order = a.date.zip(b.date).map(|(a, b)| a.cmp(&b));
            (order != Some(Ordering::Greater) && adds_up(a, b))
                || (order != Some(Ordering::Less) && adds_up(b, a))
        });
        pairs.count()
    };
    if count(adds_up) > count(adds_up_owed) {
        return;
    }
    for row in rows {
        row.balance = row.balance.and_then(negated);
    }
}

/// Whether the balance of `from` and the movement `to` give the balance of `to`.
fn adds_up(from: &StatementRow, to: &StatementRow) -> bool {
    let sums = from.balance.zip(to.amount).zip(to.balance);
    sums.is_some_and(|((from, amount), to)| from.minor.checked_add(amount.minor) == Some(to.minor))
}

/// [`adds_up`] when the balance is what is owed.
fn adds_up_owed(from: &StatementRow, to: &StatementRow) -> bool {
    let sums = from.balance.zip(to.amount).zip(to.balance);
    sums.is_some_and(|((from, amount), to)| from.minor.checked_sub(amount.minor) == Some(to.minor))
}

/// The balance on the last movement in time: of its day, the last row, or the first when the newest
/// come first. The movements of that day say which by their own sums, or else the other days do.
fn closing_balance(rows: &[StatementRow]) -> Option<Money> {
    let first = rows.iter().position(|r| r.date.is_some())?;
    let (above, movements) = rows.split_at(first);
    // A movement whose date can't be read may be the last one.
    if above.iter().any(|r| r.amount.is_some()) {
        return None;
    }
    let dates: Vec<Date> = movements.iter().filter_map(|r| r.date).collect();
    let is_oldest_first = dates.is_sorted();
    let is_newest_first = dates.is_sorted_by(|a, b| a >= b);
    let latest = dates.iter().max().copied();
    let is_latest = |r: &StatementRow| r.date == latest;
    let day = match (is_oldest_first, is_newest_first) {
        (false, false) => return None,
        (_, false) => &movements[movements.iter().position(is_latest)?..],
        // With the rest of that day, when its date is written once.
        (_, true) => {
            let (day, others) = movements.split_at(movements.iter().rposition(is_latest)? + 1);
            let undated = others.iter().take_while(|r| r.date.is_none()).count();
            &movements[..day.len() + undated]
        }
    };
    let last = match (
        day.is_sorted_by(adds_up),
        day.is_sorted_by(|a, b| adds_up(b, a)),
    ) {
        (true, false) => day.last(),
        (false, true) => day.first(),
        _ if day.len() == 1 || !is_newest_first => day.last(),
        _ if !is_oldest_first => day.first(),
        _ => None,
    };
    last?.balance
}

/// A row being read, and what went wrong with it.
struct Reading<'a> {
    line: &'a Line,
    mapping: &'a Mapping,
    currency: Currency,
    issues: Vec<CellIssue>,
}

/// Why there are no movements when none of these cells is a date. With a digit, they may be dates
/// written in another way (DEC-534).
pub(super) fn without_dates<'a>(mut cells: impl Iterator<Item = &'a Cell>) -> Refusal {
    match cells.any(|cell| cell.text().contains(|c: char| c.is_ascii_digit())) {
        true => Refusal::NoDates,
        false => Refusal::NoRows,
    }
}

/// One line, whatever table it is in.
pub(super) fn row(line: &Line, mapping: &Mapping, currency: Currency) -> StatementRow {
    let mut reading = Reading {
        line,
        mapping,
        currency,
        issues: Vec::new(),
    };
    let date = reading.date();
    let description = reading.description();
    let amount = match mapping.amount {
        AmountColumns::Single { column, charges } => reading.single(column, charges),
        AmountColumns::DebitCredit { debit, credit } => reading.two(debit, credit),
    };
    let installment = reading.installment();
    let category = reading.category();
    let optional = |column: Option<u32>| column.and_then(|c| line.cell(c));
    StatementRow {
        line: line.number,
        date,
        description,
        amount,
        category,
        installment,
        balance: optional(mapping.balance)
            .and_then(|cell| cells::amount(cell, mapping.decimal, currency)),
        issues: reading.issues,
        is_skipped: false,
    }
}

impl<'a> Reading<'a> {
    fn issue(
        &mut self,
        code: IssueCode,
        field: Field,
        cell: Option<&Cell>,
        is_charge: Option<bool>,
    ) {
        self.issues.push(CellIssue {
            code,
            field,
            cell: cell.map(Cell::text).filter(|text| !text.is_empty()),
            is_charge,
        });
    }

    /// `unreadable`, unless the cell is a formula without a result.
    fn unreadable(
        &mut self,
        unreadable: IssueCode,
        field: Field,
        cell: &Cell,
        is_charge: Option<bool>,
    ) {
        let code = match cell {
            Cell::NoResult => IssueCode::FormulaNoResult,
            _ => unreadable,
        };
        self.issue(code, field, Some(cell), is_charge);
    }

    fn date(&mut self) -> Option<Date> {
        let Some(cell) = self.line.cell(self.mapping.date) else {
            self.issue(IssueCode::DateMissing, Field::Date, None, None);
            return None;
        };
        let date = cells::date(cell, self.mapping.date_format);
        if date.is_none() {
            self.unreadable(IssueCode::DateUnreadable, Field::Date, cell, None);
        }
        date
    }

    fn description(&mut self) -> String {
        let cell = self.line.cell(self.mapping.description);
        if let Some(cell @ Cell::NoResult) = cell {
            self.issue(
                IssueCode::FormulaNoResult,
                Field::Description,
                Some(cell),
                None,
            );
        }
        cell.map(Cell::text).unwrap_or_default()
    }

    fn category(&mut self) -> Option<String> {
        let cell = self.line.cell(self.mapping.category?)?;
        if let Cell::NoResult = cell {
            let code = IssueCode::FormulaNoResult;
            self.issue(code, Field::Category, Some(cell), None);
        }
        Some(cell.text()).filter(|text| !text.is_empty())
    }

    fn installment(&mut self) -> Option<(u8, u8)> {
        let cell = self.line.cell(self.mapping.installment?)?;
        let installment = cells::installment(&cell.text());
        if installment.is_none() {
            let code = IssueCode::InstallmentUnreadable;
            self.unreadable(code, Field::Installment, cell, None);
        }
        installment
    }

    /// The amount as it is written. A cell that has none adds its issue.
    fn amount(&mut self, cell: &Cell, is_charge: Option<bool>) -> Option<Money> {
        let amount = cells::amount(cell, self.mapping.decimal, self.currency);
        if amount.is_none() {
            let code = IssueCode::AmountUnreadable;
            self.unreadable(code, Field::Amount, cell, is_charge);
        }
        amount
    }

    /// Of cargo and abono, the unused one may be written as a zero (DEC-533) or a dash.
    fn filled(&self, column: u32) -> Option<&'a Cell> {
        let is_zero = |cell: &Cell| {
            let amount = cells::amount(cell, self.mapping.decimal, self.currency);
            amount.is_some_and(|a| a.minor == 0)
        };
        self.line
            .cell(column)
            .filter(|cell| !is_zero(cell) && !cells::is_dash(cell))
    }

    fn missing(&mut self) -> Option<Money> {
        self.issue(IssueCode::AmountMissing, Field::Amount, None, None);
        None
    }

    fn single(&mut self, column: u32, charges: ChargeSign) -> Option<Money> {
        let Some(cell) = self.line.cell(column) else {
            return self.missing();
        };
        let written = self.amount(cell, None)?;
        match charges {
            ChargeSign::Negative => Some(written),
            ChargeSign::Positive => negated(written),
        }
    }

    fn two(&mut self, debit: u32, credit: u32) -> Option<Money> {
        let (debit, credit) = (self.filled(debit), self.filled(credit));
        let (cell, is_charge) = match (debit, credit) {
            (None, None) => return self.missing(),
            (Some(cell), None) => (cell, true),
            (None, Some(cell)) => (cell, false),
            (Some(debit), Some(credit)) => {
                for (cell, is_charge) in [(debit, true), (credit, false)] {
                    self.issue(
                        IssueCode::BothAmounts,
                        Field::Amount,
                        Some(cell),
                        Some(is_charge),
                    );
                }
                return None;
            }
        };
        let written = self.amount(cell, Some(is_charge))?;
        match (is_charge, written.minor < 0) {
            // Some files write a charge with its minus.
            (true, true) | (false, false) => Some(written),
            (true, false) => negated(written),
            (false, true) => {
                let code = IssueCode::AmountUnreadable;
                self.issue(code, Field::Amount, Some(cell), Some(is_charge));
                None
            }
        }
    }
}

fn negated(amount: Money) -> Option<Money> {
    let minor = amount.minor.checked_neg()?;
    Some(Money::new(minor, amount.currency))
}
