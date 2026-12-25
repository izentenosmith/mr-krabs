//! What a file looks like, as data: adding a layout is adding a value.

use mrk_money::Currency;

/// A bank or card statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatementLayout {
    pub format: Format,
    pub currency: Currency,
    /// Lines above the titles; an empty one is a blank line.
    pub above: &'static [&'static [&'static str]],
    pub has_titles: bool,
    pub columns: &'static [Column],
    /// Decimal mark of amounts written as text; a spreadsheet's number cells ignore it.
    pub decimal: char,
    pub thousands: Option<char>,
    pub date: DateStyle,
    pub installments: InstallmentStyle,
    /// Lines after the last movement, such as totals. None has a date, so all arrive skipped.
    pub below: &'static [FooterLine],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv {
        separator: char,
        encoding: Encoding,
    },
    Xlsx {
        sheet: &'static str,
        dates: DateCells,
    },
    /// Excel 97 to 2003.
    Xls {
        sheet: &'static str,
        dates: DateCells,
        /// Sheets with nothing in them, after the first one.
        empty_sheets: &'static [&'static str],
        /// Columns merged into one in every line, first and last.
        merged: &'static [(u8, u8)],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Windows1252,
}

/// How a spreadsheet holds its dates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateCells {
    /// Date cells counted from 1900, as usual.
    From1900,
    /// Date cells counted from 1904, as old Excel for Mac did.
    From1904,
    /// Text in the layout's [`DateStyle`].
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub title: &'static str,
    pub holds: Holds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Date,
    Text,
    /// One column for both directions.
    Amount(ChargeSign),
    /// Money out, without a sign; empty for a credit.
    Charge,
    /// Money in, without a sign; empty for a charge.
    Credit,
    Balance,
    Installment,
    Category,
    /// The same value in every row, of no interest to a reader; nothing when it is `""`.
    Other(&'static str),
}

/// How a charge is written in a single amount column; a credit has the other sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeSign {
    Negative,
    Positive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateStyle {
    /// `31/12/2026`
    DayMonthYear,
    /// `12/31/2026`
    MonthDayYear,
    /// `2026-12-31`
    YearMonthDay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallmentStyle {
    /// `03/12`
    Short,
    /// `Cuota 3 de 12`
    Long,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FooterLine {
    /// Words, none of them a date or an amount.
    Text(&'static [&'static str]),
    /// This label in the text column, and the sums in the amount columns; a cargo or abono
    /// column with nothing to add up stays empty.
    Totals(&'static str),
}

/// A household workbook. Column A holds titles and labels; each part is a title row, one row per
/// label and a total row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkbookLayout {
    pub year: i16,
    pub months: Months,
    pub parts: &'static [PartLayout],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Months {
    /// Twelve sheets, January first. Day `d` is the `d`th column after the labels and the row's
    /// total is the 32nd. In `summary`, planned amounts: month `m` is the `m`th after the labels.
    SheetEach {
        sheets: [&'static str; 12],
        summary: &'static str,
    },
    /// One sheet. After the labels, two columns per month: planned, then actual.
    Columns { sheet: &'static str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartLayout {
    pub part: Part,
    pub title: &'static str,
    pub labels: &'static [&'static str],
    pub total: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Income,
    Expense,
    Savings,
}

/// Amounts are whole pesos, positive, as the sheet shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkbookContent {
    pub actual: Vec<ActualAmount>,
    pub planned: Vec<PlannedAmount>,
    /// Totals of actual amounts that don't match their rows.
    pub wrong_totals: Vec<WrongTotal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActualAmount {
    pub part: Part,
    pub label: &'static str,
    pub month: i8,
    /// `None` when the layout only has monthly amounts.
    pub day: Option<i8>,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedAmount {
    pub part: Part,
    pub label: &'static str,
    pub month: i8,
    pub amount_minor: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongTotal {
    pub part: Part,
    pub month: i8,
}
