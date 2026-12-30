//! Bank and card statements: a CSV, XLSX or `.xls` file in, rows out (DEC-501 Q2, DEC-504 Q12,
//! DEC-531). Pure: the caller opens the file and keeps the rows.
//!
//! A file is untrusted. Its limits are counted while it is read, and nothing it holds shows in a
//! `Debug` text, an error or a log.

#![deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)]

use std::fmt;
use std::io::Read;
use std::ops::ControlFlow;

use mrk_domain::recurring::Date;
use mrk_money::{Currency, Money};

use grid::Grid;
pub use pdf::{
    Check, CheckKind, MAX_DEPTH, MAX_LETTERS, MAX_OBJECTS, MAX_PAGES, MAX_PDF_UNPACKED_BYTES,
    MAX_VALUES, Password, PdfLayout, Totals,
};

/// `Debug` that shows only the type's name.
macro_rules! redacted {
    ($($t:ident),+ $(,)?) => {$(
        impl fmt::Debug for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($t), " { .. }"))
            }
        }
    )+};
}

pub use cells::installment;
pub use workbook::{
    HeadingAnswer, HeadingAnswers, MAX_NOTE, MonthSheets, ROWS_SHOWN, SheetPart, UnusedName,
    Workbook, WorkbookCounts, WorkbookHeading, WorkbookHeadings, WorkbookLabel, WorkbookRow,
};

mod cells;
mod csv;
mod days;
mod entries;
mod formulas;
mod grid;
mod heading_list;
mod headings;
mod missing_headings;
mod month_sheet;
mod notes;
mod package;
mod pdf;
mod quiet;
mod row_names;
mod rows;
mod sections;
mod spreadsheet;
mod suggest;
mod sums;
mod titles;
mod words;
mod workbook;
mod xls;
mod xlsx;

/// Largest file, in bytes.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Most bytes a file may unpack to; also the most text its cells may add up to, since a small
/// spreadsheet can repeat one long text in every cell.
pub const MAX_UNPACKED_BYTES: u64 = 100 * 1024 * 1024;
/// Most lines below the titles, blank ones aside.
pub const MAX_ROWS: u32 = 20_000;

/// Most bytes of an XLSX, unpacked, that are neither its sheets nor its shared texts (N-535).
pub const MAX_OTHER_BYTES: u64 = 20 * 1024 * 1024;
/// Most bytes that the library may keep of an XLSX's styles (N-535).
pub const MAX_STYLE_BYTES: u64 = 200 * 1024 * 1024;
/// Most shared texts of an XLSX: every cell of a full sheet with one of its own (N-536).
pub const MAX_SHARED_TEXTS: u64 = MAX_ROWS as u64 * grid::MAX_COLUMNS as u64;
/// Most bytes that the library may move to join the pieces of an `.xls`'s records. A whole file of
/// full pieces takes 14 MB each time it is opened.
pub const MAX_MOVED_BYTES: u64 = 2_000_000_000;
/// Most bytes that may be gone through to choose a sheet, but for the last one tried, and then to
/// read a workbook's months. Many can be the same large part.
pub const MAX_SEARCHED_BYTES: u64 = 2 * MAX_UNPACKED_BYTES;
/// Longest description of a transaction, in characters.
const MAX_DESCRIPTION: usize = 500;
/// Most bytes of the texts of a workbook's months, each time one is written. They are gone through
/// many times to tell them apart; 1,000 rows a month with names of 160 letters fit.
const MAX_NAME_BYTES: usize = 2_000_000;
/// Most notes on the cells of a workbook: one for each row it may have.
pub const MAX_NOTES: u64 = MAX_ROWS as u64;

/// A file's description as a transaction keeps it: cut to what one can hold (N-533, Q-m5-reader-6).
pub fn recorded_description(text: &str) -> &str {
    let end = text.char_indices().nth(MAX_DESCRIPTION);
    end.map_or(text, |(end, _)| &text[..end])
}

redacted!(
    SourceFile,
    Head,
    Mapping,
    MappingDraft,
    Statement,
    StatementRow,
    CellIssue
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    Csv,
    Xlsx,
    Xls,
    Pdf,
}

/// Most cells: 20,000 rows of 256 columns.
pub const MAX_CELLS: u64 = MAX_SHARED_TEXTS;

/// Why a whole file is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("the file could not be read")]
    CannotOpen,
    #[error("the file is too large")]
    TooLarge,
    #[error("the file unpacks to too much")]
    TooLargeUnpacked,
    #[error("the file has too many rows")]
    TooManyRows,
    #[error("the file is damaged")]
    Damaged,
    #[error("the file has a password")]
    Password,
    #[error("the content is not of the file's type")]
    TypeMismatch,
    #[error("the file is from an Excel older than 97")]
    OldExcel,
    #[error("the file doesn't look like a list of movements")]
    NotATable,
    #[error("no date in the file can be read")]
    NoDates,
    #[error("the file has no movements")]
    NoRows,
    #[error("the PDF asks for its password")]
    PasswordNeeded,
    #[error("the password doesn't open the PDF")]
    PasswordWrong,
    #[error("the PDF is locked in a way that can't be opened")]
    LockUnsupported,
    #[error("the PDF has no text")]
    NoText,
    #[error("the PDF is not in a known layout")]
    UnknownLayout,
    #[error("the workbook doesn't have a sheet for each month")]
    SheetsMissing,
    #[error("the workbook's days, or the name of an amount, can't be read")]
    DaysUnreadable,
    #[error("the workbook's headings are not the ones that were answered")]
    HeadingsChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("the reading was stopped")]
    Stopped,
}

/// The work a file took, counted as it is done: what the limits are checked against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    /// Bytes unpacked from an XLSX, or of the records of an `.xls` handed to the library.
    pub unpacked_bytes: u64,
    /// Bytes of text in the cells, a shared one as many times as it is used.
    pub text_bytes: u64,
    pub cells: u64,
    /// What the library keeps of an XLSX's styles, as an upper estimate.
    pub style_bytes: u64,
    /// Texts that an XLSX lists for its cells to share, used or not.
    pub shared_texts: u64,
    /// Notes on the cells of a workbook's months.
    pub notes: u64,
    /// Bytes that the library moves to join the pieces of an `.xls`'s records.
    pub moved_bytes: u64,
    /// Bytes gone through to choose a sheet, one that is refused included, and of a workbook's
    /// months.
    pub searched_bytes: u64,
    /// Of a PDF, as the next three.
    pub pages: u64,
    pub objects: u64,
    pub values: u64,
    pub letters: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Windows1252,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateFormat {
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
}

/// How charges are written in a single amount column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeSign {
    Negative,
    Positive,
}

/// Columns count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmountColumns {
    DebitCredit { debit: u32, credit: u32 },
    Single { column: u32, charges: ChargeSign },
}

/// How a statement is read. Columns count from 0.
#[derive(Clone, PartialEq, Eq)]
pub struct Mapping {
    /// Spreadsheets only.
    pub sheet: Option<String>,
    /// CSV only.
    pub encoding: Option<TextEncoding>,
    /// CSV only.
    pub delimiter: Option<char>,
    /// 1-based line of the titles; 0 = the file has none.
    pub header_row: u32,
    pub date: u32,
    pub date_format: DateFormat,
    pub description: u32,
    pub amount: AmountColumns,
    /// `,` or `.`; a spreadsheet's number cells ignore it.
    pub decimal: char,
    pub category: Option<u32>,
    pub installment: Option<u32>,
    pub balance: Option<u32>,
}

/// A [`Mapping`] whose date, its format, description or amounts may be missing.
#[derive(Clone, PartialEq, Eq)]
pub struct MappingDraft {
    pub sheet: Option<String>,
    pub encoding: Option<TextEncoding>,
    pub delimiter: Option<char>,
    pub header_row: u32,
    pub date: Option<u32>,
    /// `None` when the file's dates fit more than one (DEC-541).
    pub date_format: Option<DateFormat>,
    pub description: Option<u32>,
    pub amount: Option<AmountColumns>,
    pub decimal: char,
    pub category: Option<u32>,
    pub installment: Option<u32>,
    pub balance: Option<u32>,
}

impl Mapping {
    /// Its date, description and amount, and the credits when they have their own.
    fn required_columns(&self) -> ([u32; 3], Option<u32>) {
        let (first, second) = match self.amount {
            AmountColumns::Single { column, .. } => (column, None),
            AmountColumns::DebitCredit { debit, credit } => (debit, Some(credit)),
        };
        ([self.date, self.description, first], second)
    }

    /// Every column it uses.
    fn columns(&self) -> impl Iterator<Item = u32> {
        let (required, credit) = self.required_columns();
        let optional = [credit, self.category, self.installment, self.balance];
        required.into_iter().chain(optional.into_iter().flatten())
    }
}

impl MappingDraft {
    /// `None` while its date, its format, description or amounts are missing.
    pub fn complete(&self) -> Option<Mapping> {
        Some(Mapping {
            sheet: self.sheet.clone(),
            encoding: self.encoding,
            delimiter: self.delimiter,
            header_row: self.header_row,
            date: self.date?,
            date_format: self.date_format?,
            description: self.description?,
            amount: self.amount?,
            decimal: self.decimal,
            category: self.category,
            installment: self.installment,
            balance: self.balance,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueCode {
    DateUnreadable,
    DateMissing,
    AmountUnreadable,
    AmountMissing,
    BothAmounts,
    FormulaNoResult,
    InstallmentUnreadable,
    /// The row comes after other titles than the file's: its amount isn't read, since nothing says
    /// that the column holds the same (DEC-541).
    OtherTable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Date,
    Description,
    Amount,
    Installment,
    Category,
}

/// A cell that could not be read. A row with both amounts has two, one for each cell.
#[derive(Clone, PartialEq, Eq)]
pub struct CellIssue {
    pub code: IssueCode,
    pub field: Field,
    /// The cell's text; `None` when it is empty.
    pub cell: Option<String>,
    /// For an amount: whether its column holds charges or credits, when the file says so.
    pub is_charge: Option<bool>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct StatementRow {
    /// Counted from 1, blank lines included. A CSV record with a line break counts once.
    pub line: u32,
    pub date: Option<Date>,
    /// The file's whole text.
    pub description: String,
    /// A charge is negative.
    pub amount: Option<Money>,
    pub category: Option<String>,
    pub installment: Option<(u8, u8)>,
    /// What is owed is negative.
    pub balance: Option<Money>,
    pub issues: Vec<CellIssue>,
    /// It arrives set to be skipped: after the last line with a readable date (DEC-519), or above
    /// the titles with a date and an amount (DEC-543).
    pub is_skipped: bool,
}

impl StatementRow {
    /// Whether it moves no money, so it can't be a transaction (DEC-553).
    pub fn is_zero(&self) -> bool {
        self.amount.is_some_and(|a| a.minor == 0)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Statement {
    /// In the file's order.
    pub rows: Vec<StatementRow>,
    /// The balance on the last movement in time; `None` when the dates follow no order.
    pub closing_balance: Option<Money>,
    /// Whether the rows give the file's own sums.
    pub totals: Totals,
}

/// Why a mapping gives nothing useful for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// Its titles' line has a movement or no titles, or there are titles and it says none.
    HeaderRow,
    /// Nothing in this column of dates or amounts can be read, so there is no movement.
    Unread(u32),
    /// The file is not that wide.
    Column(u32),
}

/// A file that passed its first checks.
pub struct SourceFile {
    format: FileFormat,
    source: Source,
    sheets: Vec<String>,
    /// What [`open`] read already: a CSV as it seems to be written, or the first sheet that
    /// seems to have movements.
    first: (View, Grid),
}

/// The file's content, to be read again in another way.
enum Source {
    Csv(Vec<u8>),
    Xlsx(xlsx::Book),
    Xls(xls::Book),
    Pdf(pdf::Document),
}

/// One way of reading a file into lines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Csv(TextEncoding, char),
    /// By its place in [`SourceFile::sheets`].
    Sheet(usize),
}

/// The first lines of a file, as they come and as they are read.
pub struct Head {
    /// The title of each column, `None` where it has none.
    pub titles: Vec<Option<String>>,
    /// Each line's number, from 1, and its cells; a blank one has none.
    pub lines: Vec<(u32, Vec<String>)>,
    /// Empty while the mapping lacks its date, its format, description or amounts.
    pub rows: Vec<StatementRow>,
}

/// Reads a file named with `extension` (`csv`, `txt`, `xlsx`, `xls` or `pdf`, in any case), taking
/// no more from `source` than it takes to know that it is too large. Only a locked PDF uses
/// `password`.
pub fn open(
    source: &mut dyn Read,
    extension: &str,
    password: Option<&Password>,
    spent: &mut Spent,
) -> Result<SourceFile, Refusal> {
    let mut bytes = Vec::new();
    let taken = source.take(MAX_BYTES + 1).read_to_end(&mut bytes);
    if taken.map_err(|_| Refusal::CannotOpen)? as u64 > MAX_BYTES {
        return Err(Refusal::TooLarge);
    }
    match extension.to_ascii_lowercase().as_str() {
        "csv" | "txt" => {
            let (encoding, delimiter) = csv::detect(&bytes)?;
            let view = View::Csv(encoding, delimiter);
            let source = Source::Csv(bytes);
            let grid = source.lines(view, spent)?;
            Ok(SourceFile {
                format: FileFormat::Csv,
                source,
                sheets: Vec::new(),
                first: (view, grid),
            })
        }
        "xlsx" => quiet::while_reading(|| {
            let opened = xlsx::open(bytes, spent)?;
            Ok(opened.into_file(FileFormat::Xlsx, Source::Xlsx))
        }),
        "xls" => quiet::while_reading(|| {
            let opened = xls::open(bytes, spent)?;
            Ok(opened.into_file(FileFormat::Xls, Source::Xls))
        }),
        "pdf" => Ok(SourceFile {
            format: FileFormat::Pdf,
            source: Source::Pdf(pdf::Document::open(&bytes, password, spent)?),
            sheets: Vec::new(),
            first: (View::Sheet(0), Grid::default()),
        }),
        _ => Err(Refusal::TypeMismatch),
    }
}

impl<B> spreadsheet::Opened<B> {
    fn into_file(self, format: FileFormat, source: fn(B) -> Source) -> SourceFile {
        SourceFile {
            format,
            source: source(self.book),
            sheets: self.sheets,
            first: (View::Sheet(self.first), self.grid),
        }
    }
}

impl Source {
    fn lines(&self, view: View, spent: &mut Spent) -> Result<Grid, Refusal> {
        match (self, view) {
            (Self::Csv(bytes), View::Csv(encoding, delimiter)) => {
                csv::lines(bytes, encoding, delimiter, spent)
            }
            (Self::Xlsx(book), View::Sheet(sheet)) => {
                quiet::while_reading(|| book.lines(sheet, spent))
            }
            (Self::Xls(book), View::Sheet(sheet)) => {
                quiet::while_reading(|| book.lines(sheet, spent).map(|(_, grid)| grid))
            }
            // A PDF has no lines of cells: its layout says where everything is.
            (Self::Pdf(_) | Self::Csv(_), View::Sheet(_)) | (_, View::Csv(..)) => {
                Err(Refusal::NoRows)
            }
        }
    }
}

impl SourceFile {
    pub fn format(&self) -> FileFormat {
        self.format
    }

    /// `None` when it is not a PDF.
    pub fn layout(&self) -> Option<PdfLayout> {
        match &self.source {
            Source::Pdf(document) => Some(document.layout()),
            _ => None,
        }
    }

    /// In the file's order; empty for a CSV.
    pub fn sheets(&self) -> &[String] {
        &self.sheets
    }

    /// Why it can't be a statement when no date was found to suggest.
    pub fn without_dates(&self) -> Refusal {
        let lines = self.first.1.lines.iter();
        rows::without_dates(lines.flat_map(|l| l.cells().map(|(_, cell)| cell)))
    }

    /// How to read it, from its content alone; `None` when it is empty.
    pub fn suggest(&self) -> Option<MappingDraft> {
        let (view, grid) = &self.first;
        let columns = suggest::columns(grid)?;
        Some(match *view {
            View::Csv(encoding, delimiter) => MappingDraft {
                encoding: Some(encoding),
                delimiter: Some(delimiter),
                ..columns
            },
            View::Sheet(sheet) => MappingDraft {
                sheet: self.sheets.get(sheet).cloned(),
                ..columns
            },
        })
    }

    /// Reads every row, telling `on_row` how many there are so far; it can stop the reading.
    pub fn read(
        &self,
        mapping: &Mapping,
        currency: Currency,
        spent: &mut Spent,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<Statement, ReadError> {
        let view = self.view(&mapping.sheet, mapping.encoding, mapping.delimiter)?;
        self.with_lines(view, spent, |grid| {
            rows::read(grid, mapping, currency, on_row)
        })?
    }

    /// As [`Self::read`], for a PDF: its layout says where everything is, and its amounts are
    /// pesos. A row's line is its place among the movements.
    pub fn read_pdf(
        &self,
        spent: &mut Spent,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<Statement, ReadError> {
        match &self.source {
            Source::Pdf(document) => document.read(spent, on_row),
            _ => Err(Refusal::TypeMismatch.into()),
        }
    }

    /// The lines from 1 to `last`. Unlike [`Self::read`], it doesn't refuse a mapping that reads
    /// no row: the user is still choosing it.
    pub fn head(
        &self,
        mapping: &MappingDraft,
        currency: Currency,
        last: u32,
        spent: &mut Spent,
    ) -> Result<Head, Refusal> {
        let view = self.view(&mapping.sheet, mapping.encoding, mapping.delimiter)?;
        self.with_lines(view, spent, |grid| {
            titles::head(grid, mapping, currency, last)
        })?
    }

    /// What recognises another file in this format: its titles, or as many `None` as it has
    /// columns.
    pub fn titles(
        &self,
        mapping: &Mapping,
        spent: &mut Spent,
    ) -> Result<Vec<Option<String>>, Refusal> {
        let view = self.view(&mapping.sheet, mapping.encoding, mapping.delimiter)?;
        self.with_lines(view, spent, |grid| titles::of(grid, mapping.header_row))
    }

    /// The same columns where this file has them, when it has the same `titles`. `None` when it
    /// is in another format.
    pub fn locate(
        &self,
        mapping: &Mapping,
        titles: &[Option<String>],
        spent: &mut Spent,
    ) -> Option<Mapping> {
        let is_there = |sheet: &String| self.sheets.contains(sheet);
        let sheet = mapping.sheet.clone().filter(is_there);
        // Its encoding is its own: a month without accents is UTF-8 whatever the bank writes.
        let view = self.view(&sheet, None, mapping.delimiter).ok()?;
        let header_row = self
            .with_lines(view, spent, |grid| titles::find(grid, mapping, titles))
            .ok()??;
        let (sheet, encoding) = match view {
            View::Csv(encoding, _) => (None, Some(encoding)),
            View::Sheet(sheet) => (self.sheets.get(sheet).cloned(), None),
        };
        Some(Mapping {
            sheet,
            encoding,
            header_row,
            ..mapping.clone()
        })
    }

    /// What of `mapping` doesn't suit this file, to be told before keeping it.
    pub fn misfit(&self, mapping: &Mapping, spent: &mut Spent) -> Result<Option<Misfit>, Refusal> {
        let view = self.view(&mapping.sheet, mapping.encoding, mapping.delimiter)?;
        self.with_lines(view, spent, |grid| titles::misfit(grid, mapping))?
    }

    fn with_lines<T>(
        &self,
        view: View,
        spent: &mut Spent,
        read: impl FnOnce(&Grid) -> T,
    ) -> Result<T, Refusal> {
        let (first, grid) = &self.first;
        if view == *first {
            return Ok(read(grid));
        }
        Ok(read(&self.source.lines(view, spent)?))
    }

    /// What is left out is as it was found. A sheet that isn't there has no rows.
    fn view(
        &self,
        sheet: &Option<String>,
        encoding: Option<TextEncoding>,
        delimiter: Option<char>,
    ) -> Result<View, Refusal> {
        Ok(match (self.first.0, sheet) {
            (View::Csv(found, mark), _) => {
                View::Csv(encoding.unwrap_or(found), delimiter.unwrap_or(mark))
            }
            (found, None) => found,
            (_, Some(name)) => {
                let sheet = self.sheets.iter().position(|s| s == name);
                View::Sheet(sheet.ok_or(Refusal::NoRows)?)
            }
        })
    }
}
