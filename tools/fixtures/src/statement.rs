//! A statement as a table of cells, so that a damaged one can change a cell before it is written.

use crate::layout::*;
use crate::{Date, ExpectedRow, Movement, StatementFile, csv, text};

#[derive(Clone, Debug)]
pub(crate) enum Value {
    Empty,
    Text(String),
    /// Minor units of the layout's currency.
    Amount(i64),
    Date(Date),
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
                .map(|word| Value::Text((*word).into()))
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
                case: None,
            });
        }
        for line in layout.below {
            lines.push(match line {
                FooterLine::Text(line) => words(line),
                FooterLine::Totals(label) => totals(layout, label, movements),
            });
        }
        Self { lines, rows }
    }

    pub(crate) fn write(&self, layout: &StatementLayout) -> Vec<u8> {
        match layout.format {
            Format::Csv {
                separator,
                encoding,
            } => csv::write(&self.records(layout), separator, encoding),
            Format::Xlsx { .. } => todo!("G1"),
        }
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
        rows: table.rows,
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
        Holds::Other(text) => Value::Text(text.into()),
    }
}

fn totals(layout: &StatementLayout, label: &str, movements: &[Movement]) -> Vec<Value> {
    let amounts = || movements.iter().map(|m| m.amount_minor);
    let cells = layout.columns.iter().map(|column| match column.holds {
        Holds::Text => Value::Text(label.into()),
        Holds::Amount(sign) => Value::Amount(signed(sign, amounts().sum())),
        Holds::Charge => Value::Amount(-amounts().filter(|a| *a < 0).sum::<i64>()),
        Holds::Credit => Value::Amount(amounts().filter(|a| *a >= 0).sum()),
        _ => Value::Empty,
    });
    cells.collect()
}
