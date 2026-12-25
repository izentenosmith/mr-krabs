//! Acceptance tests for reading statements (REQ-504, REQ-505), one per criterion of the build
//! plan, through `mrk_import::statement` and the generator's files.

mod hostile;
mod known;
mod privacy;
mod sheets;
mod styles;
mod support;
mod unusual;
mod xls;

use std::io::{Cursor, Read, Write};
use std::ops::ControlFlow;

use mrk_fixtures::{self as files, Expected, Format, Layout, StatementLayout, sized};
use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;
use support::*;

/// Slack for a buffer on top of a limit.
const BUFFER: u64 = 64 * 1024;

/// A CSV with its titles on line 1: date, text and one amount.
fn simple(charges: ChargeSign) -> Mapping {
    Mapping {
        sheet: None,
        encoding: Some(TextEncoding::Utf8),
        delimiter: Some(';'),
        header_row: 1,
        date: 0,
        date_format: DateFormat::DayMonthYear,
        description: 1,
        amount: AmountColumns::Single { column: 2, charges },
        decimal: ',',
        category: None,
        installment: None,
        balance: None,
    }
}

fn read_csv(text: &str, mapping: &Mapping) -> Statement {
    read(text.as_bytes(), "csv", mapping, Currency::CLP).expect("it reads")
}

// --- Reading -------------------------------------------------------------------------------

#[test]
fn ac01_a_csv_account_gives_its_rows() {
    let file = fixture("account-csv");
    assert_reads(&file);

    let layout = layout(&file);
    let mut spent = Spent::default();
    let source = open_bytes(&file.bytes(), "csv", &mut spent).unwrap();
    assert_eq!(source.format(), FileFormat::Csv);
    assert_eq!(source.sheets(), [""; 0]);
    let mut told = Vec::new();
    let statement = source
        .read(&mapping(layout), layout.currency, &mut spent, &mut |rows| {
            told.push(rows);
            ControlFlow::Continue(())
        })
        .unwrap();
    let every: Vec<u32> = (1..=40).collect();
    assert_eq!((statement.rows.len(), told), (40, every));
}

#[test]
fn ac02_every_csv_gives_its_rows() {
    for file in accepted(FileFormat::Csv) {
        assert_reads(&file);
    }
}

#[test]
fn ac03_every_xlsx_gives_its_rows() {
    for file in accepted(FileFormat::Xlsx) {
        assert_reads(&file);
    }
    let csv = read_fixture(&fixture("account-csv")).unwrap();
    for name in [
        "account-xlsx",
        "account-text-dates-xlsx",
        "account-1904-xlsx",
    ] {
        let xlsx = read_fixture(&fixture(name)).unwrap();
        assert_eq!(seen(&xlsx), seen(&csv), "{name}");
    }
}

#[test]
fn ac04_every_xls_gives_its_rows() {
    for file in accepted(FileFormat::Xls) {
        assert_reads(&file);
    }
    for (xls, csv) in [
        ("account-xls", "account-csv"),
        ("account-text-dates-xls", "account-csv"),
        ("account-1904-xls", "account-csv"),
        ("card-xls", "card-csv"),
    ] {
        let [xls, csv] = [xls, csv].map(|name| read_fixture(&fixture(name)).unwrap());
        assert_eq!(seen(&xls), seen(&csv));
    }
}

#[test]
fn ac05_a_card_made_to_be_printed_gives_its_rows() {
    let file = fixture("card-sections-xls");
    let bytes = file.bytes();
    let source = open_bytes(&bytes, "xls", &mut Spent::default()).unwrap();
    assert_eq!(source.format(), FileFormat::Xls);
    assert_eq!(source.sheets(), ["Hoja1", "Hoja2", "Hoja3"]);
    assert_reads(&file);
    // 01/01 stays as the file says it.
    let statement = read_fixture(&file).unwrap();
    assert!(statement.rows.iter().any(|r| r.installment == Some((1, 1))));
    assert!(
        statement
            .rows
            .iter()
            .all(|r| r.amount.is_some_and(|a| a.minor < 0))
    );
}

#[test]
fn ac06_one_amount_column_or_two_say_the_same() {
    let movements = files::movements(SEED, 40, files::Currency::CLP);
    let said = |name: &str| {
        let layout = layout(&fixture(name));
        let file = files::statement(layout, &movements);
        let extension = match file_format(layout) {
            FileFormat::Csv => "csv",
            FileFormat::Xlsx => "xlsx",
            FileFormat::Xls => "xls",
        };
        let read = read(&file.bytes, extension, &mapping(layout), layout.currency).unwrap();
        seen(&read)
            .into_iter()
            .filter(|r| !r.is_closing_line)
            .map(|r| (r.date, r.text, r.amount))
            .collect::<Vec<_>>()
    };
    let one = said("account-csv");
    assert_eq!(one.len(), 40);
    for name in [
        "account-cargo-abono-csv",
        "account-cargo-abono-xlsx",
        "account-cargo-abono-xls",
    ] {
        assert_eq!(said(name), one, "{name}");
    }
}

#[test]
fn ac07_a_number_cell_is_rounded_and_a_csv_amount_is_not() {
    let amounts = |name: &str| -> Vec<Option<i64>> {
        let statement = read_fixture(&fixture(name)).unwrap();
        let minor = |r: &StatementRow| r.amount.map(|m| m.minor);
        statement.rows.iter().map(minor).collect()
    };
    let pesos = [-45_990, 1_235, -1_235, 1_235, -2_500, -2_501].map(Some);
    let dollars = [-4_599, 1_001, -1_001, -4_600, -1_234, 1].map(Some);
    for format in ["xlsx", "xls"] {
        assert_eq!(amounts(&format!("decimals-pesos-{format}")), pesos);
        assert_eq!(amounts(&format!("decimals-dollars-{format}")), dollars);
    }

    let statement = read_fixture(&fixture("too-many-decimals-csv")).unwrap();
    let bad = &statement.rows[3];
    assert_eq!(bad.amount, None);
    let [issue] = &bad.issues[..] else {
        panic!("{} issues", bad.issues.len());
    };
    assert_eq!(
        (issue.code, issue.field, issue.cell.as_deref()),
        (IssueCode::AmountUnreadable, Field::Amount, Some("45.995"))
    );
}

#[test]
fn ac09_cuotas_in_each_way_of_writing_them() {
    let with_cuotas = Mapping {
        installment: Some(3),
        ..simple(ChargeSign::Negative)
    };
    let cuota = |text: &str| {
        let csv = format!("Fecha;Detalle;Monto;Cuota\n01/11/2026;Tienda Ficticia;-990;{text}\n");
        let statement = read_csv(&csv, &with_cuotas);
        let row = &statement.rows[0];
        let issues: Vec<_> = row.issues.iter().map(|i| (i.code, i.field)).collect();
        (row.installment, issues)
    };
    for text in ["Cuota 3/12", "03/12", "3/12", "Cuota 3 de 12"] {
        assert_eq!(cuota(text), (Some((3, 12)), vec![]), "{text}");
    }
    assert_eq!(cuota(""), (None, vec![]));
    let bad = vec![(IssueCode::InstallmentUnreadable, Field::Installment)];
    for text in ["13/12", "0/12", "tres/doce", "3/0", "3"] {
        assert_eq!(cuota(text), (None, bad.clone()), "{text}");
    }
}

#[test]
fn ac10_the_sign_of_a_charge_is_what_the_mapping_says() {
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;Tienda Ficticia;5.990\n\
               02/11/2026;Tienda Inventada;-1.000\n";
    let amounts = |charges| {
        let statement = read_csv(csv, &simple(charges));
        let minor = |r: &StatementRow| r.amount.map(|m| m.minor);
        statement.rows.iter().map(minor).collect::<Vec<_>>()
    };
    assert_eq!(amounts(ChargeSign::Positive), [Some(-5_990), Some(1_000)]);
    assert_eq!(amounts(ChargeSign::Negative), [Some(5_990), Some(-1_000)]);
}

#[test]
fn ac11_cargo_and_abono_both_filled_are_two_issues() {
    let (debit, credit) = (2, 3);
    let two = Mapping {
        amount: AmountColumns::DebitCredit { debit, credit },
        ..simple(ChargeSign::Negative)
    };
    let csv = "Fecha;Detalle;Cargo;Abono\n\
               01/11/2026;Tienda Ficticia;990;\n\
               02/11/2026;Abono Ficticio;;1.500\n\
               03/11/2026;Tienda Inventada;700;800\n";
    let statement = read_csv(csv, &two);
    let amounts: Vec<_> = statement
        .rows
        .iter()
        .map(|r| r.amount.map(|m| m.minor))
        .collect();
    assert_eq!(amounts, [Some(-990), Some(1_500), None]);
    let mut issues: Vec<_> = statement.rows[2]
        .issues
        .iter()
        .map(|i| (i.cell.as_deref(), i.is_charge, i.code, i.field))
        .collect();
    issues.sort_by_key(|i| i.0);
    let (code, field) = (IssueCode::BothAmounts, Field::Amount);
    assert_eq!(
        issues,
        [
            (Some("700"), Some(true), code, field),
            (Some("800"), Some(false), code, field),
        ]
    );
}

type Issue = (IssueCode, Option<String>, Option<bool>);

/// Each row's amount, and what is wrong with it.
fn cargo_and_abono(rows: &str) -> Vec<(Option<i64>, Vec<Issue>)> {
    let (debit, credit) = (2, 3);
    let two = Mapping {
        amount: AmountColumns::DebitCredit { debit, credit },
        ..simple(ChargeSign::Negative)
    };
    let statement = read_csv(&format!("Fecha;Detalle;Cargo;Abono\n{rows}"), &two);
    let rows = statement.rows.into_iter().map(|row| {
        let issues = row.issues.into_iter();
        let issues = issues.map(|i| (i.code, i.cell, i.is_charge)).collect();
        (row.amount.map(|m| m.minor), issues)
    });
    rows.collect()
}

#[test]
fn ac11_a_zero_beside_an_amount_is_an_empty_cell() {
    let rows = cargo_and_abono(
        "01/11/2026;Tienda Ficticia;990;0\n\
         02/11/2026;Abono Ficticio;0;1.500\n\
         03/11/2026;Tienda Inventada;0;0\n\
         04/11/2026;Tienda Inventada;0;\n\
         05/11/2026;Tienda Inventada;;-0\n\
         06/11/2026;Tienda Inventada;0;s/i\n",
    );
    let missing = || (None, vec![(IssueCode::AmountMissing, None, None)]);
    let unreadable = (IssueCode::AmountUnreadable, Some("s/i".into()), Some(false));
    assert_eq!(
        rows,
        [
            (Some(-990), vec![]),
            (Some(1_500), vec![]),
            missing(),
            missing(),
            missing(),
            (None, vec![unreadable]),
        ]
    );
}

#[test]
fn ac12_a_minus_in_cargo_is_money_out_and_in_abono_is_asked() {
    let rows = cargo_and_abono(
        "01/11/2026;Tienda Ficticia;-990;\n\
         02/11/2026;Tienda Ficticia;990;\n\
         03/11/2026;Abono Ficticio;;-1.500\n\
         04/11/2026;Abono Ficticio;;1.500\n\
         05/11/2026;Tienda Ficticia;-700;0\n",
    );
    let asked = (
        IssueCode::AmountUnreadable,
        Some("-1.500".into()),
        Some(false),
    );
    assert_eq!(
        rows,
        [
            (Some(-990), vec![]),
            (Some(-990), vec![]),
            (None, vec![asked]),
            (Some(1_500), vec![]),
            (Some(-700), vec![]),
        ]
    );
}

#[test]
fn ac13_what_follows_the_last_date_is_a_closing_line() {
    for name in ["account-cargo-abono-csv", "last-date-unreadable-csv"] {
        let file = fixture(name);
        assert_reads(&file);
        let statement = read_fixture(&file).unwrap();
        let (last, before) = statement.rows.split_last().unwrap();
        assert!(last.is_closing_line && !last.issues.is_empty(), "{name}");
        assert!(!before[0].is_closing_line, "{name}");
    }
    // A bad date with a good one after it is a bad row, not a closing line.
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;Tienda Ficticia;-1\n\
               ayer;Tienda Inventada;-2\n\
               03/11/2026;Tienda Imaginaria;-3\n\
               \n\
               ;Total ficticio;-6\n";
    let statement = read_csv(csv, &simple(ChargeSign::Negative));
    let lines: Vec<_> = statement
        .rows
        .iter()
        .map(|r| (r.line, r.is_closing_line, r.issues.len()))
        .collect();
    assert_eq!(
        lines,
        [(2, false, 0), (3, false, 1), (4, false, 0), (6, true, 1)]
    );
    for name in ["no-movements-csv", "closing-lines-only-csv"] {
        let read = read_fixture(&fixture(name));
        assert!(matches!(read, Err(ReadError::Refused(Refusal::NoRows))));
    }
}

// --- Suggesting a mapping ------------------------------------------------------------------

/// Files whose content can't tell how to read them, and why.
const UNTELLABLE: [(&str, &str); 5] = [
    (
        "account-no-titles-csv",
        "its columns have no titles (DEC-539)",
    ),
    ("decimals-pesos-xlsx", CONTRADICTED),
    ("decimals-dollars-xlsx", CONTRADICTED),
    ("decimals-pesos-xls", CONTRADICTED),
    ("decimals-dollars-xls", CONTRADICTED),
];
const CONTRADICTED: &str = "some amounts were changed and their balances weren't (DEC-537)";

#[test]
fn ac14_the_suggestion_reads_every_statement() {
    for format in [FileFormat::Csv, FileFormat::Xlsx, FileFormat::Xls] {
        for file in accepted(format) {
            let bytes = file.bytes();
            let source = open_bytes(&bytes, extension(&file), &mut Spent::default()).unwrap();
            if let Some((name, why)) = UNTELLABLE.iter().find(|(name, _)| *name == file.name) {
                let amount = source.suggest().unwrap().amount;
                assert_eq!(amount, None, "{name}: {why}");
                continue;
            }
            let suggested = source.suggest().and_then(|s| s.complete());
            let suggested = suggested.unwrap_or_else(|| panic!("{}: not complete", file.name));
            let currency = layout(&file).currency;
            let statement = read(&bytes, extension(&file), &suggested, currency).unwrap();
            assert_eq!(seen(&statement), expected(&file), "{}", file.name);
        }
    }
}

#[test]
fn ac15_a_section_is_not_suggested_as_a_category() {
    let suggested = |name: &str| {
        let file = fixture(name);
        let source = open_bytes(&file.bytes(), extension(&file), &mut Spent::default()).unwrap();
        source.suggest().expect("a suggestion")
    };
    let card = suggested("card-sections-xls");
    assert_eq!(card.sheet.as_deref(), Some("Hoja1"));
    assert_eq!(card.header_row, 18);
    assert_eq!(card.date_format, DateFormat::DayMonthYear);
    let charges = ChargeSign::Positive;
    assert_eq!(
        card.amount,
        Some(AmountColumns::Single { column: 7, charges })
    );
    assert_eq!(
        (card.date, card.description, card.installment, card.category),
        (Some(2), Some(3), Some(6), None)
    );
    assert_eq!(suggested("card-xlsx").category, Some(2));
}

// --- Refusing files ------------------------------------------------------------------------

/// The catalogue's refused files, and whether they are about `.xls`.
fn assert_refused(names: &[&str]) {
    for name in names {
        let file = fixture(name);
        let Expected::Refused(wanted) = file.expected else {
            panic!("{name} is accepted");
        };
        let mapping = match file.layout {
            Layout::Statement(layout) => Some(mapping(layout)),
            _ => None,
        };
        let reason = refusal(&file.bytes(), extension(&file), mapping.as_ref());
        let wanted = match wanted {
            files::Refusal::TooLarge => Refusal::TooLarge,
            files::Refusal::UnpacksTooLarge => Refusal::TooLargeUnpacked,
            files::Refusal::TooManyRows => Refusal::TooManyRows,
            files::Refusal::Damaged => Refusal::Damaged,
            files::Refusal::Password => Refusal::Password,
            files::Refusal::TypeMismatch => Refusal::TypeMismatch,
            files::Refusal::NoRows => Refusal::NoRows,
            files::Refusal::OldExcel => panic!("{name}: no file of the catalogue is that old"),
        };
        assert_eq!(reason, Some(wanted), "{name}");
    }
}

const REFUSED: [&str; 16] = [
    "no-movements-csv",
    "closing-lines-only-csv",
    "over-10mb-csv",
    "over-20000-rows-csv",
    "over-100mb-unpacked-xlsx",
    "false-size-xlsx",
    "truncated-xlsx",
    "wrong-checksum-xlsx",
    "broken-sheet-xlsx",
    "missing-sheet-xlsx",
    "doctype-xlsx",
    "text-named-xlsx",
    "xlsx-named-csv",
    "utf16-csv",
    "password-xlsx",
    "repeated-text-xlsx",
];
const REFUSED_XLS: [&str; 13] = [
    "old-excel-xls",
    "password-xls",
    "truncated-xls",
    "sector-loop-xls",
    "false-size-xls",
    "sheet-outside-xls",
    "false-merge-xls",
    "text-named-xls",
    "page-named-xls",
    "xlsx-named-xls",
    "xls-named-xlsx",
    "xls-named-csv",
    "repeated-text-xls",
];

#[test]
fn ac16_refused_files_say_why() {
    let refused = files::catalogue(SEED);
    let refused = refused
        .iter()
        .filter(|f| matches!(f.expected, Expected::Refused(_)));
    let mut listed: Vec<&str> = REFUSED.into_iter().chain(REFUSED_XLS).collect();
    let mut every: Vec<&str> = refused.map(|f| f.name).collect();
    listed.sort_unstable();
    every.sort_unstable();
    assert_eq!(listed, every, "a refused file nobody reads");
    assert_refused(&REFUSED);
}

#[test]
fn ac17_refused_xls_files_say_why() {
    assert_refused(&REFUSED_XLS);
}

#[test]
fn ac18_each_limit_takes_its_own_value_and_not_one_more() {
    let account = mapping(layout(&fixture("account-csv")));
    let ten = usize::try_from(MAX_BYTES).unwrap();
    let csv = |bytes: usize| refusal(&sized::csv_of_bytes(SEED, bytes), "csv", Some(&account));
    assert_eq!(csv(ten), None);
    assert_eq!(csv(ten + 1), Some(Refusal::TooLarge));

    let xlsx = mapping(layout(&fixture("account-xlsx")));
    let unpacking = |bytes| {
        let file = sized::xlsx_unpacking_to(SEED, bytes);
        refusal(&file, "xlsx", Some(&xlsx))
    };
    assert_eq!(unpacking(MAX_UNPACKED_BYTES), None);
    assert_eq!(
        unpacking(MAX_UNPACKED_BYTES + 1),
        Some(Refusal::TooLargeUnpacked)
    );

    // A closing line that isn't blank counts too (Q-m5-reader-1): the card has two.
    for name in ["account-csv", "account-xlsx", "account-xls", "card-csv"] {
        let layout = layout(&fixture(name));
        let movements = files::movements(SEED, 20_001, layout.currency);
        let closing = layout.below.len();
        let extension = name.rsplit_once('-').unwrap().1;
        let with = |rows: usize| {
            let file = files::statement(layout, &movements[..rows - closing]);
            assert_eq!(file.rows.len(), rows);
            refusal(&file.bytes, extension, Some(&mapping(layout)))
        };
        assert_eq!(with(20_000), None, "{name}");
        assert_eq!(with(20_001), Some(Refusal::TooManyRows), "{name}");
    }
}

/// Counts what is taken from it.
struct Counted<R> {
    source: R,
    taken: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.source.read(buffer)?;
        self.taken += count as u64;
        Ok(count)
    }
}

#[test]
fn ac19_a_file_too_large_is_not_read_whole() {
    privacy::listen();
    for extension in ["csv", "txt", "xlsx", "xls"] {
        // It never ends.
        let mut endless = Counted {
            source: std::io::repeat(b'x'),
            taken: 0,
        };
        let opened = open(&mut endless, extension, &mut Spent::default());
        assert!(matches!(opened, Err(Refusal::TooLarge)), "{extension}");
        assert!(endless.taken <= MAX_BYTES + BUFFER, "{}", endless.taken);
    }
    let bomb = sized::xlsx_unpacking_to(SEED, 3 * MAX_UNPACKED_BYTES);
    let mut spent = Spent::default();
    let opened = open_bytes(&bomb, "xlsx", &mut spent);
    assert!(matches!(opened, Err(Refusal::TooLargeUnpacked)));
    let limit = MAX_UNPACKED_BYTES..=MAX_UNPACKED_BYTES + BUFFER;
    assert!(limit.contains(&spent.unpacked_bytes), "{spent:?}");
}

#[test]
fn ac20_a_text_repeated_in_many_cells_counts_each_time() {
    for (name, twin) in [
        ("repeated-text-xls", "account-xls"),
        ("repeated-text-xlsx", "account-xlsx"),
    ] {
        let file = fixture(name);
        let bytes = file.bytes();
        let mapping = mapping(layout(&fixture(twin)));
        let mut spent = Spent::default();
        let mut rows = 0;
        let read = open_bytes(&bytes, extension(&file), &mut spent)
            .map_err(ReadError::from)
            .and_then(|source| {
                source.read(&mapping, Currency::CLP, &mut spent, &mut |count| {
                    rows = count;
                    ControlFlow::Continue(())
                })
            });
        let refused = matches!(read, Err(ReadError::Refused(Refusal::TooLargeUnpacked)));
        assert!(refused, "{name}");
        // It stops at the cell that goes over, about the 3,277th of 4,000.
        let limit = MAX_UNPACKED_BYTES..=MAX_UNPACKED_BYTES + BUFFER;
        assert!(limit.contains(&spent.text_bytes), "{name}: {spent:?}");
        assert!(spent.cells < 4 * 3_300, "{name}: {spent:?}");
        assert!(rows < 3_300, "{name}: {rows} rows");
    }
}

/// N-534: only its result is kept, so a longer formula leaves the same behind.
#[test]
fn ac20_a_long_formula_costs_nothing() {
    let layout = layout(&fixture("account-xls"));
    let costs = |bytes: usize| {
        let file = sized::xls_with_formulas_of(SEED, 2_000, bytes);
        let mut spent = Spent::default();
        let source = open_bytes(&file.bytes, "xls", &mut spent).unwrap();
        let read = source.read(&mapping(layout), layout.currency, &mut spent, &mut |_| {
            ControlFlow::Continue(())
        });
        assert_eq!(seen(&read.unwrap()), wanted(&file.rows));
        // Going through the file does depend on its size, once.
        let searched = 2 * file.bytes.len() as u64;
        assert!(spent.searched_bytes < searched, "{spent:?}");
        spent.searched_bytes = 0;
        (file.bytes.len(), spent)
    };
    let ((small, short), (large, long)) = (costs(20), costs(1_500));
    assert!(large > small + 5_000_000, "{small} and {large} bytes");
    assert_eq!(short, long);
    // What is handed over is counted too.
    assert!(long.unpacked_bytes > 0 && long.unpacked_bytes < 1_000_000);
}

/// SplitMix64, as the generator's.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % end as u64).unwrap()
    }

    /// Changes, cuts, repeats or removes a few bytes.
    fn spoil(&mut self, bytes: &mut Vec<u8>) {
        for _ in 0..=self.below(4) {
            if bytes.is_empty() {
                return;
            }
            let at = self.below(bytes.len());
            let end = (at + 1 + self.below(64)).min(bytes.len());
            match self.below(6) {
                0 => bytes.truncate(at),
                1 => {
                    let piece = bytes[at..end].to_vec();
                    bytes.splice(at..at, piece);
                }
                2 => drop(bytes.drain(at..end)),
                // Lengths and counts at their largest.
                3 => bytes[at..end.min(at + 4)].fill(0xFF),
                _ => bytes[at] = u8::try_from(self.below(256)).unwrap(),
            }
        }
    }
}

/// The XLSX with one part spoiled and every checksum right, so that the damage reaches the reader.
fn spoil_part(bytes: &[u8], random: &mut Random) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let chosen = random.below(archive.len());
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut content = Vec::new();
        part.read_to_end(&mut content).unwrap();
        if index == chosen {
            random.spoil(&mut content);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&content).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn ac22_a_spoiled_file_gives_rows_or_a_reason() {
    const EACH: usize = 3_000;
    let work = || {
        for (format, names) in [
            (
                FileFormat::Csv,
                ["bad-rows-csv", "account-cargo-abono-csv", "card-csv"],
            ),
            (
                FileFormat::Xlsx,
                ["bad-rows-xlsx", "formulas-xlsx", "account-1904-xlsx"],
            ),
            (
                FileFormat::Xls,
                ["bad-rows-xls", "formulas-xls", "card-sections-xls"],
            ),
        ] {
            let bases = names.map(|name| {
                let file = fixture(name);
                (file.bytes(), mapping(layout(&file)))
            });
            let extension = names[0].rsplit_once('-').unwrap().1;
            let (mut read, mut refused) = (0, 0);
            for seed in 0..EACH {
                let mut random = Random(seed as u64);
                let (whole, mapping) = &bases[seed % bases.len()];
                let mut bytes = whole.clone();
                if format == FileFormat::Xlsx && seed % 2 == 0 {
                    bytes = spoil_part(&bytes, &mut random);
                } else {
                    random.spoil(&mut bytes);
                }
                let mut spent = Spent::default();
                let mut rows = 0;
                let outcome = open_bytes(&bytes, extension, &mut spent)
                    .map_err(ReadError::from)
                    .and_then(|file| {
                        file.suggest();
                        file.read(mapping, Currency::CLP, &mut spent, &mut |count| {
                            rows = count;
                            ControlFlow::Continue(())
                        })
                    });
                let what = format!("{format:?} {seed}: {spent:?}");
                match outcome {
                    Ok(_) => read += 1,
                    Err(ReadError::Refused(_)) => refused += 1,
                    Err(ReadError::Stopped) => panic!("{what}: nobody stopped it"),
                }
                assert!(
                    spent.unpacked_bytes <= MAX_UNPACKED_BYTES + BUFFER,
                    "{what}"
                );
                assert!(spent.text_bytes <= MAX_UNPACKED_BYTES + BUFFER, "{what}");
                // 256 columns in every row, those of the lines above the titles too.
                assert!(spent.cells <= 256 * 65_536, "{what}");
                assert!(rows <= MAX_ROWS, "{what}");
            }
            // The damage reaches both ends.
            assert!(read > 100 && refused > 100, "{format:?}: {read}, {refused}");
        }
    };
    // Only against hanging: what a file costs is counted, not timed (N-533).
    let (done, wait) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        work();
        done.send(()).unwrap();
    });
    let ended = wait.recv_timeout(std::time::Duration::from_secs(600));
    assert!(
        ended != Err(std::sync::mpsc::RecvTimeoutError::Timeout),
        "a file never ends"
    );
    worker.join().expect("no panic");
}

#[test]
fn ac25_a_formula_is_its_saved_result() {
    for name in [
        "formulas-xlsx",
        "formulas-xls",
        "external-link-xlsx",
        "no-results-xlsx",
        "no-results-xls",
    ] {
        assert_reads(&fixture(name));
    }
    for name in ["no-results-xlsx", "no-results-xls"] {
        let statement = read_fixture(&fixture(name)).unwrap();
        for (row, field) in [
            (1, Field::Date),
            (3, Field::Description),
            (5, Field::Installment),
        ] {
            let issues: Vec<_> = statement.rows[row]
                .issues
                .iter()
                .map(|i| (i.code, i.field))
                .collect();
            assert_eq!(issues, [(IssueCode::FormulaNoResult, field)], "{name}");
        }
    }
    for name in ["bad-rows-xlsx", "bad-rows-xls"] {
        let statement = read_fixture(&fixture(name)).unwrap();
        let issue = &statement.rows[5].issues[0];
        assert_eq!(
            (issue.code, issue.field),
            (IssueCode::FormulaNoResult, Field::Amount)
        );
    }
}

#[test]
fn ac21_dates_in_another_format_are_said_to_be_that() {
    let say = |dates: [&str; 2]| {
        let [a, b] = dates;
        let csv = format!("Fecha;Detalle;Monto\n{a};Tienda Ficticia;-1\n{b};Tienda Inventada;-2\n");
        refusal(csv.as_bytes(), "csv", Some(&simple(ChargeSign::Negative)))
    };
    assert_eq!(say(["2026-11-01", "2026-11-02"]), Some(Refusal::NoDates));
    assert_eq!(say(["Total", "31 de noviembre"]), Some(Refusal::NoDates));
    assert_eq!(say(["Total", ""]), Some(Refusal::NoRows));
    assert_eq!(say(["Total", "01/11/2026"]), None);
}

#[test]
fn ac26_a_category_without_a_result_is_an_issue_and_a_balance_is_not() {
    let sheet = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
        <sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>01/11/2026</t></is></c>\
        <c r=\"B1\" t=\"inlineStr\"><is><t>Tienda Ficticia</t></is></c><c r=\"C1\"><v>-990</v></c>\
        <c r=\"D1\"><f>A9</f></c><c r=\"E1\"><f>A9</f></c></row></sheetData></worksheet>";
    let file = styles::with_part("xl/worksheets/sheet1.xml", sheet);
    let mapping = Mapping {
        encoding: None,
        delimiter: None,
        header_row: 0,
        category: Some(3),
        balance: Some(4),
        ..simple(ChargeSign::Negative)
    };
    let statement = support::read(&file, "xlsx", &mapping, Currency::CLP).unwrap();
    let [row] = &statement.rows[..] else {
        panic!("{} rows", statement.rows.len())
    };
    let issues: Vec<_> = row.issues.iter().map(|i| (i.code, i.field)).collect();
    assert_eq!(issues, [(IssueCode::FormulaNoResult, Field::Category)]);
    assert_eq!((&row.category, row.balance), (&None, None));
    assert_eq!(statement.closing_balance, None);
}

#[test]
fn ac33_a_reading_stops_when_told() {
    let file = fixture("account-csv");
    let layout = layout(&file);
    let mut spent = Spent::default();
    let source = open_bytes(&file.bytes(), "csv", &mut spent).unwrap();
    let mut told = 0;
    let read = source.read(&mapping(layout), layout.currency, &mut spent, &mut |rows| {
        told = rows;
        if rows == 5 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert!(matches!(read, Err(ReadError::Stopped)));
    assert_eq!(told, 5);
}

/// The three downloads of one card, each read with its own suggestion.
#[test]
fn journey_the_same_month_downloaded_in_three_formats_reads_the_same() {
    let formats: [(&str, &str); 3] = [
        ("card-csv", "csv"),
        ("card-xlsx", "xlsx"),
        ("card-xls", "XLS"),
    ];
    let mut read_with_suggestion = Vec::new();
    for (name, extension) in formats {
        let file = fixture(name);
        let layout: &StatementLayout = layout(&file);
        assert!(matches!(
            (layout.format, extension),
            (Format::Csv { .. }, "csv")
                | (Format::Xlsx { .. }, "xlsx")
                | (Format::Xls { .. }, "XLS")
        ));
        let bytes = file.bytes();
        let source = open_bytes(&bytes, extension, &mut Spent::default()).unwrap();
        let mapping = source.suggest().and_then(|s| s.complete()).unwrap();
        let statement = read(&bytes, extension, &mapping, layout.currency).unwrap();
        read_with_suggestion.push(seen(&statement));
    }
    assert_eq!(read_with_suggestion[0], read_with_suggestion[1]);
    assert_eq!(read_with_suggestion[0], read_with_suggestion[2]);
}
