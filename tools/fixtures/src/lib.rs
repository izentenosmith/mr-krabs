//! Synthetic bank statements, a synthetic household workbook, and damaged or hostile files, for
//! development and tests only (`docs/06-statement-ingestion.md`, "Test fixtures").
//!
//! Everything here is invented. The same seed gives the same bytes. Amounts are `i64` minor units
//! and are written with this crate's own formatter, never with the app's, so a parser is not
//! checked against itself.

pub mod layouts;
pub mod sized;

mod archive;
mod catalogue;
mod compound;
mod csv;
mod household;
mod household_year;
mod invented;
mod layout;
mod month;
mod pdf;
mod pdf_aes;
mod pdf_statement;
mod random;
mod spoiled;
mod statement;
mod text;
mod xls;
mod xlsx;

use std::io;
use std::path::{Path, PathBuf};

pub use jiff::civil::Date;
pub use mrk_money::Currency;

pub use household_year::*;
pub use layout::*;
pub use month::*;
pub use pdf::{PDF_OWNER, PdfLock, PdfObject, pdf_of};
pub use pdf_statement::*;

use catalogue::Content;
use statement::Table;

/// One generated file, and what a reader is expected to make of it. Its bytes are only built by
/// [`Fixture::bytes`], so listing the catalogue does not build the large files.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub name: &'static str,
    /// As the user would choose it; its extension can disagree with the content.
    pub file_name: String,
    pub purpose: &'static str,
    pub layout: Layout,
    pub expected: Expected,
    content: Content,
}

impl Fixture {
    fn statement(
        name: &'static str,
        purpose: &'static str,
        layout: &'static StatementLayout,
        table: &Table,
    ) -> Self {
        let rows = statement::with_skipped(table.rows.clone());
        let is_good = rows.iter().all(|r| r.is_skipped || r.issues.is_empty());
        Self {
            name,
            file_name: catalogue::file_name(name),
            purpose,
            layout: Layout::Statement(layout),
            expected: if is_good {
                Expected::Rows(rows)
            } else {
                Expected::RowsWithIssues(rows)
            },
            content: Content::Ready(table.write(layout)),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        match &self.content {
            Content::Ready(bytes) => bytes.clone(),
            Content::Large { seed, make } => make(*seed),
        }
    }

    /// Writes the file into `dir`, which must exist, and returns its path.
    pub fn write_to(&self, dir: &Path) -> io::Result<PathBuf> {
        let path = dir.join(&self.file_name);
        std::fs::write(&path, self.bytes())?;
        Ok(path)
    }
}

/// How the file is laid out: what a user would answer when matching its columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Statement(&'static StatementLayout),
    Workbook(&'static WorkbookLayout),
    /// Not readable as either.
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// Accepted, and every row is readable but the skipped ones.
    Rows(Vec<ExpectedRow>),
    /// Accepted, with at least one bad row that is not skipped.
    RowsWithIssues(Vec<ExpectedRow>),
    Workbook(WorkbookContent),
    Refused(Refusal),
}

/// Why a file is refused (`pages/importar.md`, "A refused file").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    TooLarge,
    UnpacksTooLarge,
    TooManyRows,
    Damaged,
    Password,
    TypeMismatch,
    OldExcel,
    NoRows,
}

/// Why a row is bad. Same names as `ImportIssueCode` in `mr-krabs-core`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowIssue {
    DateUnreadable,
    DateMissing,
    AmountUnreadable,
    AmountMissing,
    BothAmounts,
    FormulaNoResult,
    InstallmentUnreadable,
}

/// One line below the titles, as a reader should find it: a movement or a closing line. A field the layout has no column for is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedRow {
    /// Counted from 1, blank lines included. In a CSV, a record with a line break counts once.
    pub row: u32,
    /// `None` when the date is one of `issues`.
    pub date: Option<Date>,
    /// Exactly as in the file.
    pub text: String,
    /// Minor units, money out negative. `None` when the amount is one of `issues`.
    pub amount_minor: Option<i64>,
    pub currency: Currency,
    pub balance_minor: Option<i64>,
    pub installment: Option<Installment>,
    pub category: Option<String>,
    pub issues: Vec<RowIssue>,
    /// After the last line with a readable date: it arrives already skipped (DEC-519), unless
    /// it has an amount and its own balance (DEC-545).
    pub is_skipped: bool,
    /// The matching rule this row is here for; only in [`month`]'s files.
    pub case: Option<Case>,
}

/// "3 of 12".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Installment {
    pub number: u8,
    pub of: u8,
}

/// A movement to put in a statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    pub date: Date,
    pub text: String,
    /// Minor units of the layout's currency, money out negative.
    pub amount_minor: i64,
    /// The account's balance after this movement.
    pub balance_minor: i64,
    pub installment: Option<Installment>,
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementFile {
    pub bytes: Vec<u8>,
    pub rows: Vec<ExpectedRow>,
}

/// Every named file, in a fixed order.
pub fn catalogue(seed: u64) -> Vec<Fixture> {
    catalogue::all(seed)
}

/// `count` ordinary movements, oldest first: charges and credits, some in cuotas, some with a
/// category, with accents and `€`, separators, quotes and line breaks among their texts.
pub fn movements(seed: u64, count: usize, currency: Currency) -> Vec<Movement> {
    invented::movements(seed, count, currency)
}

/// Writes `movements` in `layout`.
pub fn statement(layout: &StatementLayout, movements: &[Movement]) -> StatementFile {
    statement::file(layout, movements)
}

/// Writes `content` as an XLSX workbook in `layout`. A total listed in `wrong_totals` is written
/// different from the sum of its rows.
pub fn workbook(layout: &WorkbookLayout, content: &WorkbookContent) -> Vec<u8> {
    household::write(layout, content)
}
