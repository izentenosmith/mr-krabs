//! Lines into rows, with the columns a [`Mapping`] says.

use std::ops::ControlFlow;

use mrk_domain::recurring::Date;
use mrk_money::{Currency, Money};

use super::cells;
use super::grid::{Cell, Grid, Line};
use super::suggest;
use super::titles::Titles;
use super::{
    AmountColumns, CellIssue, ChargeSign, Field, IssueCode, MAX_ROWS, Mapping, ReadError, Refusal,
    Statement, StatementRow,
};

pub(super) fn read(
    grid: &Grid,
    mapping: &Mapping,
    currency: Currency,
    on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
) -> Result<Statement, ReadError> {
    let mut rows = Vec::new();
    for (count, row) in (1..).zip(below(grid, mapping, currency)) {
        if count > MAX_ROWS {
            return Err(Refusal::TooManyRows.into());
        }
        rows.push(row);
        if on_row(count).is_break() {
            return Err(ReadError::Stopped);
        }
    }
    let last = rows.iter().rposition(|r| r.date.is_some());
    let Some(last) = last else {
        let below = grid.lines.iter().filter(|l| l.number > mapping.header_row);
        return Err(without_dates(below.filter_map(|l| l.cell(mapping.date))).into());
    };
    let mut is_dated_below = false;
    for row in &mut rows[last + 1..] {
        row.is_closing_line = true;
        // A movement whose date can't be read may be the last one; a total has no digit there.
        is_dated_below |= row.amount.is_some() && row.issues.iter().any(is_unreadable_date);
    }
    Ok(Statement {
        closing_balance: closing_balance(&rows[..=last]).filter(|_| !is_dated_below),
        rows,
    })
}

/// The rows below the titles. Those after other titles are of another table, until the file's own
/// come again: nothing says that a column holds the same there (DEC-541).
pub(super) fn below<'a>(
    grid: &'a Grid,
    mapping: &'a Mapping,
    currency: Currency,
) -> impl Iterator<Item = StatementRow> + 'a {
    let titles = grid.line(mapping.header_row);
    let titles =
        titles.map(|line| Titles::of(&line.texts().into_iter().map(Some).collect::<Vec<_>>()));
    let mut is_other = false;
    let lines = grid.lines.iter().filter(|l| l.number > mapping.header_row);
    lines.map(move |line| {
        let mut row = row(line, mapping, currency);
        if titles.as_ref().is_some_and(|titles| titles.are_in(line)) {
            is_other = false;
        } else if suggest::is_like_titles(line, Some(mapping.date)) {
            is_other = true;
        } else if is_other {
            let (required, credit) = mapping.required_columns();
            let amounts = [Some(required[2]), credit].into_iter().flatten();
            let mut texts = amounts.filter_map(|c| line.cell(c)).map(Cell::text);
            row.issues.retain(|issue| issue.field != Field::Amount);
            row.issues.push(CellIssue {
                code: IssueCode::OtherTable,
                field: Field::Amount,
                cell: texts.find(|text| !text.is_empty()),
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
        (_, true) => &movements[..=movements.iter().rposition(is_latest)?],
    };
    let adds_up = |from: &StatementRow, to: &StatementRow| {
        let sums = from.balance.zip(to.amount).zip(to.balance);
        sums.is_some_and(|((from, amount), to)| {
            from.minor.checked_add(amount.minor) == Some(to.minor)
        })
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
        is_closing_line: false,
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
