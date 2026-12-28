//! The household's yearly workbook: a sheet per month, a column per day and a row per label
//! (DEC-559). Budgets and planned savings are not read.

use std::fmt;
use std::ops::ControlFlow;

use mrk_domain::recurring::Date;
use mrk_money::{Currency, Money};

use super::{CellIssue, ReadError, Refusal, SourceFile, Spent};

/// Most characters of a cell's note that are kept: what a transaction's note can hold.
pub const MAX_NOTE: usize = 2_000;

/// A file with a sheet for each month.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthSheets {
    /// The one that its summary's name says.
    pub year: Option<i16>,
}

/// The part of the sheet that a label is in, by its heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SheetPart {
    Income,
    /// Any heading that isn't known as one of the others.
    Expense,
    Savings,
}

/// Told apart by its name and its part (DEC-511).
#[derive(Clone, PartialEq, Eq)]
pub struct WorkbookLabel {
    pub name: String,
    pub part: SheetPart,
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
    /// Different ones.
    pub headings: u32,
    /// Months without their row of days.
    pub without_days: u32,
    /// Labels that some month doesn't have.
    pub not_in_every_month: u32,
    /// Notes on cells that are no row.
    pub notes_elsewhere: u32,
    /// To the right of the total.
    pub numbers_outside: u32,
    /// Rows whose line has no name.
    pub without_name: u32,
    /// Named lines without a total, in every month.
    pub without_total: u32,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Workbook {
    /// In the file's order.
    pub labels: Vec<WorkbookLabel>,
    /// What each month's sheet adds up to, by its own totals, with the signs of the rows. `None`
    /// when it states none.
    pub sheet_totals: [Option<Money>; 12],
    /// January to December, each from top to bottom and then by day.
    pub rows: Vec<WorkbookRow>,
    pub counts: WorkbookCounts,
}

redacted!(WorkbookLabel, WorkbookRow, Workbook);

impl SourceFile {
    /// Whether it is a workbook with a sheet for each month; `None` when it is a statement.
    pub fn month_sheets(&self) -> Result<Option<MonthSheets>, Refusal> {
        Ok(None)
    }

    /// Reads every amount of its months as of `year`, telling `on_row` how many there are so far;
    /// it can stop the reading. A workbook without amounts gives no rows.
    pub fn read_workbook(
        &self,
        _year: i16,
        _currency: Currency,
        _spent: &mut Spent,
        _on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<Workbook, ReadError> {
        Err(Refusal::SheetsMissing.into())
    }
}
