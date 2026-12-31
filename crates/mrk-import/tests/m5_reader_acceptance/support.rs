//! Reads the generator's files through `mrk_import::statement`, and puts what comes out and what
//! the generator expects in one shape.

use std::io::Cursor;
use std::ops::ControlFlow;
use std::time::Duration;

use mrk_fixtures as files;
use mrk_fixtures::{
    Column, Expected, ExpectedRow, Fixture, Format, Holds, Layout, StatementLayout,
};
use mrk_import::statement::*;
use mrk_money::Currency;
use rustix::time::{ClockId, clock_gettime};

pub const SEED: u64 = 20_261_224;

pub fn fixture(name: &str) -> Fixture {
    files::catalogue(SEED)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no {name} in the catalogue"))
}

/// Does `work` in less than `limit` seconds of this thread's processor time, which leaves out what it
/// waits for others on a busy machine (X-592). On a slow core it can still take three times as long, so
/// alone it should take less than a third of its limit. Nothing here reads on another thread.
pub fn within<T>(limit: u64, work: impl FnOnce() -> T) -> T {
    let now = || Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).unwrap();
    let start = now();
    let done = work();
    let took = now() - start;
    println!("{took:.1?} of {limit} s");
    assert!(took < Duration::from_secs(limit), "{took:?}");
    done
}

pub fn extension(fixture: &Fixture) -> &str {
    fixture.file_name.rsplit_once('.').expect("an extension").1
}

pub fn layout(fixture: &Fixture) -> &'static StatementLayout {
    match fixture.layout {
        Layout::Statement(layout) => layout,
        _ => panic!("{} is not a statement", fixture.name),
    }
}

/// The accepted statements of the catalogue in one format.
pub fn accepted(wanted: FileFormat) -> Vec<Fixture> {
    let found: Vec<Fixture> = files::catalogue(SEED)
        .into_iter()
        .filter(|f| matches!(f.expected, Expected::Rows(_) | Expected::RowsWithIssues(_)))
        .filter(|f| file_format(layout(f)) == wanted)
        .collect();
    assert!(found.len() >= 8, "only {} files", found.len());
    found
}

pub fn file_format(layout: &StatementLayout) -> FileFormat {
    match layout.format {
        Format::Csv { .. } => FileFormat::Csv,
        Format::Xlsx { .. } => FileFormat::Xlsx,
        Format::Xls { .. } => FileFormat::Xls,
    }
}

/// What a user would answer about a file in `layout`.
pub fn mapping(layout: &StatementLayout) -> Mapping {
    let find = |wanted: &dyn Fn(Holds) -> bool| {
        let index = layout.columns.iter().position(|c: &Column| wanted(c.holds));
        index.map(|i| u32::try_from(i).unwrap())
    };
    let is = |wanted: Holds| find(&|h| h == wanted);
    let single = |sign: files::ChargeSign, charges| {
        is(Holds::Amount(sign)).map(|column| AmountColumns::Single { column, charges })
    };
    let (sheet, encoding, delimiter) = match layout.format {
        Format::Csv {
            separator,
            encoding,
        } => {
            let encoding = match encoding {
                files::Encoding::Windows1252 => TextEncoding::Windows1252,
                _ => TextEncoding::Utf8,
            };
            (None, Some(encoding), Some(separator))
        }
        Format::Xlsx { sheet, .. } | Format::Xls { sheet, .. } => (Some(sheet.into()), None, None),
    };
    Mapping {
        sheet,
        encoding,
        delimiter,
        header_row: if layout.has_titles {
            u32::try_from(layout.above.len() + 1).unwrap()
        } else {
            0
        },
        date: is(Holds::Date).unwrap(),
        date_format: match layout.date {
            files::DateStyle::DayMonthYear => DateFormat::DayMonthYear,
            files::DateStyle::MonthDayYear => DateFormat::MonthDayYear,
            files::DateStyle::YearMonthDay => DateFormat::YearMonthDay,
        },
        description: is(Holds::Text).unwrap(),
        amount: single(files::ChargeSign::Negative, ChargeSign::Negative)
            .or_else(|| single(files::ChargeSign::Positive, ChargeSign::Positive))
            .unwrap_or_else(|| AmountColumns::DebitCredit {
                debit: is(Holds::Charge).unwrap(),
                credit: is(Holds::Credit).unwrap(),
            }),
        decimal: layout.decimal,
        category: is(Holds::Category),
        installment: is(Holds::Installment),
        balance: is(Holds::Balance),
    }
}

/// One row, whoever says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: u32,
    pub date: Option<(i64, u32, u32)>,
    pub text: String,
    pub amount: Option<(i64, String)>,
    pub balance: Option<i64>,
    pub installment: Option<(u8, u8)>,
    pub category: Option<String>,
    /// Each reason once, in a fixed order.
    pub issues: Vec<String>,
    pub is_skipped: bool,
}

fn reasons(issues: impl Iterator<Item = String>) -> Vec<String> {
    let mut reasons: Vec<String> = issues.collect();
    reasons.sort();
    reasons.dedup();
    reasons
}

pub fn wanted(rows: &[ExpectedRow]) -> Vec<Row> {
    let number = |n: i8| u32::try_from(n).unwrap();
    rows.iter()
        .map(|r| Row {
            line: r.row,
            date: r
                .date
                .map(|d| (d.year().into(), number(d.month()), number(d.day()))),
            text: r.text.clone(),
            amount: r
                .amount_minor
                .map(|minor| (minor, r.currency.code.as_str().to_owned())),
            balance: r.balance_minor,
            installment: r.installment.map(|i| (i.number, i.of)),
            category: r.category.clone(),
            issues: reasons(r.issues.iter().map(|i| format!("{i:?}"))),
            is_skipped: r.is_skipped,
        })
        .collect()
}

pub fn expected(fixture: &Fixture) -> Vec<Row> {
    match &fixture.expected {
        Expected::Rows(rows) | Expected::RowsWithIssues(rows) => wanted(rows),
        other => panic!("{} has no rows: {other:?}", fixture.name),
    }
}

pub fn seen(statement: &Statement) -> Vec<Row> {
    statement
        .rows
        .iter()
        .map(|r| Row {
            line: r.line,
            date: r.date.map(|d| (d.year(), d.month(), d.day())),
            text: r.description.clone(),
            amount: r.amount.map(|m| (m.minor, m.currency.as_str().to_owned())),
            balance: r.balance.map(|m| m.minor),
            installment: r.installment,
            category: r.category.clone(),
            issues: reasons(r.issues.iter().map(|i| format!("{:?}", i.code))),
            is_skipped: r.is_skipped,
        })
        .collect()
}

pub fn open_bytes(bytes: &[u8], extension: &str, spent: &mut Spent) -> Result<SourceFile, Refusal> {
    crate::privacy::listen();
    open(&mut Cursor::new(bytes), extension, None, spent)
}

/// Opens and reads a whole file.
pub fn read(
    bytes: &[u8],
    extension: &str,
    mapping: &Mapping,
    currency: Currency,
) -> Result<Statement, ReadError> {
    let mut spent = Spent::default();
    let file = open_bytes(bytes, extension, &mut spent)?;
    file.read(mapping, currency, &mut spent, &mut |_| {
        ControlFlow::Continue(())
    })
}

pub fn read_fixture(fixture: &Fixture) -> Result<Statement, ReadError> {
    let layout = layout(fixture);
    read(
        &fixture.bytes(),
        extension(fixture),
        &mapping(layout),
        layout.currency,
    )
}

/// What a suggestion leaves to the user, answered: the amount always, and the date's format when
/// the file's dates fit more than one. `None` when more is missing.
pub fn answered(
    draft: MappingDraft,
    amount: AmountColumns,
    date_format: DateFormat,
) -> Option<Mapping> {
    MappingDraft {
        amount: Some(amount),
        date_format: draft.date_format.or(Some(date_format)),
        ..draft
    }
    .complete()
}

/// The usual answers: the third column with its sign, and the day first.
pub fn usual(draft: MappingDraft) -> Option<Mapping> {
    let charges = ChargeSign::Negative;
    let amount = AmountColumns::Single { column: 2, charges };
    answered(draft, amount, DateFormat::DayMonthYear)
}

/// The rows the generator expects of `fixture`, read with its layout's columns.
pub fn assert_reads(fixture: &Fixture) {
    let statement = read_fixture(fixture).unwrap_or_else(|e| panic!("{}: {e}", fixture.name));
    pretty_assertions::assert_eq!(seen(&statement), expected(fixture), "{}", fixture.name);
}

/// The reason for refusing a file, whether on opening or on reading it with `mapping`; without
/// one, with its own suggestion and the usual answers.
pub fn refusal(bytes: &[u8], extension: &str, with: Option<&Mapping>) -> Option<Refusal> {
    let mut spent = Spent::default();
    let file = match open_bytes(bytes, extension, &mut spent) {
        Err(reason) => return Some(reason),
        Ok(file) => file,
    };
    let suggested = file.suggest().and_then(usual);
    let mapping = with.or(suggested.as_ref())?;
    let read = file.read(mapping, Currency::CLP, &mut spent, &mut |_| {
        ControlFlow::Continue(())
    });
    match read {
        Err(ReadError::Refused(reason)) => Some(reason),
        Err(ReadError::Stopped) => panic!("nobody stopped it"),
        Ok(_) => None,
    }
}
