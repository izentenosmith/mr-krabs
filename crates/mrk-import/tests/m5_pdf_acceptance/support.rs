//! Reads the generator's PDFs through `mrk_import::statement`, and puts what comes out and what the
//! generator expects in one shape.

use std::io::Cursor;
use std::ops::ControlFlow;

use mrk_fixtures::{self as files, ExpectedRow, PdfFile, PdfLock, PdfOptions, pdf_statement};
use mrk_import::statement::*;
use mrk_money::{Currency, Money};

pub const PASSWORD: &str = "clave-de-prueba-481";

/// The four layouts, as the generator and as the reader call them.
pub const LAYOUTS: [(files::PdfLayout, PdfLayout); 4] = [
    (files::PdfLayout::CardOne, PdfLayout::CardOne),
    (files::PdfLayout::CardTwo, PdfLayout::CardTwo),
    (files::PdfLayout::AccountOne, PdfLayout::AccountOne),
    (files::PdfLayout::AccountTwo, PdfLayout::AccountTwo),
];

pub fn password(text: &str) -> Password {
    Password::new(text.into()).expect("a short password")
}

pub fn locked(options: PdfOptions) -> PdfOptions {
    PdfOptions {
        password: Some((PdfLock::Rc4With40Bits, PASSWORD)),
        ..options
    }
}

/// A file kept as text.
pub fn from_hex(text: &str) -> Vec<u8> {
    let hex = text.replace('\n', "");
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

pub fn open_pdf(
    bytes: &[u8],
    password: Option<&Password>,
    spent: &mut Spent,
) -> Result<SourceFile, Refusal> {
    crate::privacy::listen();
    open(&mut Cursor::new(bytes), "pdf", password, spent)
}

/// Opens and reads a whole file, with what it took.
pub fn read_with(
    bytes: &[u8],
    password: Option<&Password>,
) -> (Result<(PdfLayout, Statement), Refusal>, Spent) {
    let mut spent = Spent::default();
    let mut read = || {
        let file = open_pdf(bytes, password, &mut spent)?;
        assert_eq!(file.format(), FileFormat::Pdf);
        let layout = file.layout().expect("a PDF has a layout");
        let statement = file.read_pdf(&mut spent, &mut |_| ControlFlow::Continue(()));
        match statement {
            Ok(statement) => Ok((layout, statement)),
            Err(ReadError::Refused(reason)) => Err(reason),
            Err(ReadError::Stopped) => panic!("nobody stopped it"),
        }
    };
    (read(), spent)
}

/// The reason for refusing a file, whether on opening or on reading it.
pub fn refusal(bytes: &[u8], password: Option<&Password>) -> Option<Refusal> {
    read_with(bytes, password).0.err()
}

/// One row, whoever says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: u32,
    pub date: Option<String>,
    pub text: String,
    pub amount: Option<i64>,
    pub balance: Option<i64>,
    pub installment: Option<(u8, u8)>,
    pub issues: Vec<String>,
    pub is_skipped: bool,
}

fn sorted(texts: impl Iterator<Item = String>) -> Vec<String> {
    let mut texts: Vec<String> = texts.collect();
    texts.sort();
    texts
}

pub fn wanted(rows: &[ExpectedRow]) -> Vec<Row> {
    let row = |r: &ExpectedRow| Row {
        line: r.row,
        date: r.date.map(|d| d.to_string()),
        text: r.text.clone(),
        amount: r.amount_minor,
        balance: r.balance_minor,
        installment: r.installment.map(|i| (i.number, i.of)),
        issues: sorted(r.issues.iter().map(|i| format!("{i:?}"))),
        is_skipped: r.is_skipped,
    };
    rows.iter().map(row).collect()
}

fn pesos(money: Money) -> i64 {
    assert_eq!(money.currency, Currency::CLP.code);
    money.minor
}

pub fn seen(statement: &Statement) -> Vec<Row> {
    let row = |r: &StatementRow| {
        assert_eq!(r.category, None);
        Row {
            line: r.line,
            date: r
                .date
                .map(|d| format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())),
            text: r.description.clone(),
            amount: r.amount.map(pesos),
            balance: r.balance.map(pesos),
            installment: r.installment,
            issues: sorted(r.issues.iter().map(|i| format!("{:?}", i.code))),
            is_skipped: r.is_skipped,
        }
    };
    statement.rows.iter().map(row).collect()
}

/// Each sum: what it is, the file's amount and the one its rows give.
pub type Sum = (String, i64, i64);

pub fn wanted_sums(file: &PdfFile) -> Vec<Sum> {
    let kind = |kind| match kind {
        files::PdfCheckKind::DayBalance(day) => format!("DayBalance {day}"),
        other => format!("{other:?}"),
    };
    let mut sums: Vec<Sum> = file
        .checks
        .iter()
        .map(|c| (kind(c.kind), c.file_minor, c.read_minor))
        .collect();
    sums.sort();
    sums
}

/// Panics when the file's sums were not found.
pub fn seen_sums(statement: &Statement) -> Vec<Sum> {
    let Totals::Compared(checks) = &statement.totals else {
        panic!("its sums were not compared");
    };
    let kind = |kind| match kind {
        CheckKind::DayBalance(d) => {
            format!("DayBalance {:04}-{:02}-{:02}", d.year(), d.month(), d.day())
        }
        other => format!("{other:?}"),
    };
    let mut sums: Vec<Sum> = checks
        .iter()
        .map(|c| {
            assert_eq!(c.matches(), c.file == c.read);
            (kind(c.kind), pesos(c.file), pesos(c.read))
        })
        .collect();
    sums.sort();
    sums
}

/// Reads a statement written with `options`: it is in its layout, and has the rows, the sums and
/// the closing balance the generator expects.
pub fn assert_reads(
    (written, read): (files::PdfLayout, PdfLayout),
    options: &PdfOptions,
) -> Statement {
    let file = pdf_statement(written, options);
    let key = options.password.map(|(_, text)| password(text));
    let (layout, statement) = read_with(&file.bytes, key.as_ref())
        .0
        .unwrap_or_else(|e| panic!("{written:?}: {e}"));
    assert_eq!(layout, read);
    pretty_assertions::assert_eq!(seen(&statement), wanted(&file.rows), "{written:?}");
    if options.has_no_totals {
        assert!(statement.totals == Totals::NotFound, "{written:?}");
    } else {
        pretty_assertions::assert_eq!(seen_sums(&statement), wanted_sums(&file), "{written:?}");
    }
    let closing = statement.closing_balance.map(pesos);
    assert_eq!(closing, file.closing_minor, "{written:?}");
    statement
}
