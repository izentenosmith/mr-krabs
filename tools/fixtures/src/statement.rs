//! A statement as a table of cells, so that a damaged one can change a cell before it is written.

use crate::layout::*;
use crate::xlsx::{self, Options, Part, Sheet};
use crate::{Date, ExpectedRow, Movement, RowIssue, StatementFile, compound, csv, text, xls};

#[derive(Clone, Debug)]
pub(crate) enum Value {
    Empty,
    Text(String),
    /// Minor units of the layout's currency.
    Amount(i64),
    Date(Date),
    /// Only in a spreadsheet: `text` this many times over.
    Repeated {
        text: &'static str,
        times: usize,
    },
    /// Only in an `.xls`: a formula of this many bytes, and its result.
    LongFormula {
        bytes: usize,
        saved: i64,
    },
    /// Only in a spreadsheet: a number cell with exactly this text.
    Number(&'static str),
    /// Only in a spreadsheet. `saved` is the amount the file keeps as its result.
    Formula {
        formula: String,
        saved: Option<i64>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Table {
    pub(crate) lines: Vec<Vec<Value>>,
    pub(crate) rows: Vec<ExpectedRow>,
}

impl Table {
    pub(crate) fn new(layout: &StatementLayout, movements: &[Movement]) -> Self {
        let has = |wanted: Holds| layout.columns.iter().any(|c| c.holds == wanted);
        let words = |line: &[&str]| -> Vec<Value> {
            line.iter()
                .map(|word| match *word {
                    "" => Value::Empty,
                    word => Value::Text(word.into()),
                })
                .collect()
        };
        let mut lines: Vec<Vec<Value>> = layout.above.iter().map(|line| words(line)).collect();
        if layout.has_titles {
            let titles: Vec<&str> = layout.columns.iter().map(|c| c.title).collect();
            lines.push(words(&titles));
        }
        let mut rows = Vec::with_capacity(movements.len());
        for movement in movements {
            let cells = layout
                .columns
                .iter()
                .map(|c| value(layout, c.holds, movement));
            lines.push(cells.collect());
            rows.push(ExpectedRow {
                row: u32::try_from(lines.len()).expect("a row number"),
                date: Some(movement.date),
                text: movement.text.clone(),
                amount_minor: Some(movement.amount_minor),
                currency: layout.currency,
                balance_minor: has(Holds::Balance).then_some(movement.balance_minor),
                installment: movement.installment.filter(|_| has(Holds::Installment)),
                category: movement.category.clone().filter(|_| has(Holds::Category)),
                issues: Vec::new(),
                is_skipped: false,
                case: None,
            });
        }
        for line in layout.below {
            lines.push(match line {
                FooterLine::Text(line) => words(line),
                FooterLine::Totals(label) => totals(layout, label, movements),
            });
            let line = lines.last().expect("the line");
            // A blank line is not a row.
            if line.iter().any(|value| !matches!(value, Value::Empty)) {
                let row = u32::try_from(lines.len()).expect("a row number");
                rows.push(closing_row(layout, row, line));
            }
        }
        Self { lines, rows }
    }

    pub(crate) fn write(&self, layout: &StatementLayout) -> Vec<u8> {
        match layout.format {
            Format::Csv {
                separator,
                encoding,
            } => csv::write(&self.records(layout), separator, encoding),
            Format::Xlsx { .. } => xlsx::zip(&self.parts(layout, None)),
            Format::Xls { .. } => compound::write(&[("Workbook", &self.workbook(layout, &[]))]),
        }
    }

    /// The records of the `.xls`, with `extra` right after the first one.
    pub(crate) fn workbook(&self, layout: &StatementLayout, extra: &[u8]) -> Vec<u8> {
        let Format::Xls {
            sheet,
            dates,
            empty_sheets,
            merged,
        } = layout.format
        else {
            panic!("a layout for .xls");
        };
        let lines = self.sheet_lines(layout, dates);
        let options = xls::Options {
            decimals: layout.currency.minor_units,
            dates_from_1904: dates == DateCells::From1904,
        };
        let empty = empty_sheets.iter().map(|name| xls::Sheet {
            name,
            lines: &[],
            merged: &[],
        });
        let mut sheets = vec![xls::Sheet {
            name: sheet,
            lines: &lines,
            merged,
        }];
        sheets.extend(empty);
        xls::workbook(&sheets, options, extra)
    }

    /// The lines as a spreadsheet holds them.
    fn sheet_lines(&self, layout: &StatementLayout, dates: DateCells) -> Vec<Vec<Value>> {
        let mut lines = self.lines.clone();
        if dates == DateCells::Text {
            for value in lines.iter_mut().flatten() {
                if let Value::Date(date) = value {
                    *value = Value::Text(text::date(*date, layout.date));
                }
            }
        }
        lines
    }

    /// The files inside the XLSX. `external_link` is the workbook that formulas call `[1]`.
    pub(crate) fn parts(
        &self,
        layout: &StatementLayout,
        external_link: Option<&'static str>,
    ) -> Vec<Part> {
        let Format::Xlsx { sheet, dates } = layout.format else {
            panic!("a layout for XLSX");
        };
        let lines = self.sheet_lines(layout, dates);
        let options = Options {
            decimals: layout.currency.minor_units,
            dates_from_1904: dates == DateCells::From1904,
            external_link,
        };
        let sheet = Sheet {
            name: sheet,
            lines: &lines,
            ..Sheet::default()
        };
        xlsx::parts(&[sheet], options)
    }

    pub(crate) fn records(&self, layout: &StatementLayout) -> Vec<Vec<String>> {
        let field = |value: &Value| written(layout, value);
        let record = |line: &Vec<Value>| line.iter().map(field).collect();
        self.lines.iter().map(record).collect()
    }
}

pub(crate) fn file(layout: &StatementLayout, movements: &[Movement]) -> StatementFile {
    let table = Table::new(layout, movements);
    StatementFile {
        bytes: table.write(layout),
        rows: with_skipped(table.rows),
    }
}

/// Marks the rows after the last readable date, which arrive already skipped (DEC-519), but a
/// movement with its own balance doesn't: it waits for the user (DEC-545).
pub(crate) fn with_skipped(mut rows: Vec<ExpectedRow>) -> Vec<ExpectedRow> {
    let movements = rows
        .iter()
        .rposition(|r| r.date.is_some())
        .map_or(0, |i| i + 1);
    let (movements, after) = rows.split_at_mut(movements);
    let closing = movements.last().and_then(|r| r.balance_minor);
    for row in after {
        let is_moved = row.balance_minor.is_some() && row.balance_minor != closing;
        row.is_skipped = !(row.amount_minor.is_some() && is_moved);
    }
    rows
}

/// What a reader finds in a line below the movements, read as one more row.
fn closing_row(layout: &StatementLayout, row: u32, line: &[Value]) -> ExpectedRow {
    let cell = |wanted: &dyn Fn(Holds) -> bool| {
        let index = layout.columns.iter().position(|c| wanted(c.holds));
        index.and_then(|i| line.get(i)).unwrap_or(&Value::Empty)
    };
    let words = |wanted: Holds| match cell(&|h| h == wanted) {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    };
    let mut issues = vec![match cell(&|h| h == Holds::Date) {
        Value::Empty => RowIssue::DateMissing,
        _ => RowIssue::DateUnreadable,
    }];
    let single = layout.columns.iter().find_map(|c| match c.holds {
        Holds::Amount(sign) => Some(sign),
        _ => None,
    });
    let amount = match single {
        Some(sign) => match cell(&|h| h == Holds::Amount(sign)) {
            Value::Amount(minor) => Ok(signed(sign, *minor)),
            Value::Empty => Err(RowIssue::AmountMissing),
            _ => Err(RowIssue::AmountUnreadable),
        },
        None => match (cell(&|h| h == Holds::Charge), cell(&|h| h == Holds::Credit)) {
            (Value::Empty, Value::Empty) => Err(RowIssue::AmountMissing),
            (Value::Amount(minor), Value::Empty) => Ok(-minor),
            (Value::Empty, Value::Amount(minor)) => Ok(*minor),
            (Value::Empty, _) | (_, Value::Empty) => Err(RowIssue::AmountUnreadable),
            _ => Err(RowIssue::BothAmounts),
        },
    };
    issues.extend(amount.err());
    if words(Holds::Installment).is_some() {
        issues.push(RowIssue::InstallmentUnreadable);
    }
    ExpectedRow {
        row,
        date: None,
        text: words(Holds::Text).unwrap_or_default(),
        amount_minor: amount.ok(),
        currency: layout.currency,
        balance_minor: None,
        installment: None,
        category: words(Holds::Category),
        issues,
        is_skipped: false,
        case: None,
    }
}

/// A cell's text in the layout's marks and date style.
fn written(layout: &StatementLayout, value: &Value) -> String {
    match value {
        Value::Empty => String::new(),
        Value::Text(text) => text.clone(),
        Value::Amount(minor) => text::amount(
            *minor,
            layout.currency.minor_units,
            layout.decimal,
            layout.thousands,
        ),
        Value::Date(date) => text::date(*date, layout.date),
        Value::Repeated { .. }
        | Value::Number(_)
        | Value::Formula { .. }
        | Value::LongFormula { .. } => {
            panic!("only a spreadsheet has these cells")
        }
    }
}

fn signed(sign: ChargeSign, minor: i64) -> i64 {
    match sign {
        ChargeSign::Negative => minor,
        ChargeSign::Positive => -minor,
    }
}

fn value(layout: &StatementLayout, holds: Holds, movement: &Movement) -> Value {
    let amount = movement.amount_minor;
    match holds {
        Holds::Date => Value::Date(movement.date),
        Holds::Text => Value::Text(movement.text.clone()),
        Holds::Amount(sign) => Value::Amount(signed(sign, amount)),
        Holds::Charge if amount < 0 => Value::Amount(-amount),
        Holds::Credit if amount >= 0 => Value::Amount(amount),
        Holds::Charge | Holds::Credit => Value::Empty,
        Holds::Balance => Value::Amount(movement.balance_minor),
        Holds::Installment => movement.installment.map_or(Value::Empty, |cuota| {
            Value::Text(text::installment(cuota, layout.installments))
        }),
        Holds::Category => movement.category.clone().map_or(Value::Empty, Value::Text),
        Holds::Other("") => Value::Empty,
        Holds::Other(text) => Value::Text(text.into()),
    }
}

fn totals(layout: &StatementLayout, label: &str, movements: &[Movement]) -> Vec<Value> {
    let amounts = || movements.iter().map(|m| m.amount_minor);
    // A 0 beside the other column's sum could be read as a second amount.
    let column_total = |sum: i64| {
        if sum == 0 {
            Value::Empty
        } else {
            Value::Amount(sum)
        }
    };
    let cells = layout.columns.iter().map(|column| match column.holds {
        Holds::Text => Value::Text(label.into()),
        Holds::Amount(sign) => Value::Amount(signed(sign, amounts().sum())),
        Holds::Charge => column_total(-amounts().filter(|a| *a < 0).sum::<i64>()),
        Holds::Credit => column_total(amounts().filter(|a| *a >= 0).sum()),
        _ => Value::Empty,
    });
    cells.collect()
}
