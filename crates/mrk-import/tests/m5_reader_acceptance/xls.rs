//! `.xls` files with the records that Excel and other programs write and the generator doesn't
//! (MS-XLS 2.4), put together by hand.

use std::io::{Cursor, Write};

use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::support::*;

const BIFF8: u16 = 0x0600;

pub fn record(kind: u16, data: &[u8]) -> Vec<u8> {
    let size = u16::try_from(data.len()).unwrap();
    [&kind.to_le_bytes()[..], &size.to_le_bytes(), data].concat()
}

fn start(version: u16, of: u16) -> Vec<u8> {
    let data = [version.to_le_bytes(), of.to_le_bytes(), [0; 2], [0; 2]].concat();
    record(0x0809, &data)
}

/// A text with its count of letters in two bytes, one byte a letter.
fn text(text: &str) -> Vec<u8> {
    let count = u16::try_from(text.len()).unwrap();
    [&count.to_le_bytes()[..], &[0], text.as_bytes()].concat()
}

/// Its row, column and format, before its content.
pub fn cell(kind: u16, row: u16, column: u16, format: u16, content: &[u8]) -> Vec<u8> {
    let place = [row, column, format].map(u16::to_le_bytes).concat();
    record(kind, &[&place[..], content].concat())
}

pub fn label(row: u16, column: u16, content: &str) -> Vec<u8> {
    cell(0x0204, row, column, 0, &text(content))
}

pub fn number(row: u16, column: u16, format: u16, value: &[u8; 8]) -> Vec<u8> {
    cell(0x0203, row, column, format, value)
}

/// 46,327: 2026-11-01.
pub const FIRST_OF_NOVEMBER: [u8; 8] = [0, 0, 0, 0, 0xE0, 0x9E, 0xE6, 0x40];

/// A whole number as a short one: 30 bits, and the mark of a whole.
fn short(value: i32) -> [u8; 4] {
    ((value << 2) | 2).to_le_bytes()
}

/// Several short numbers side by side.
pub fn shorts(row: u16, first: u16, values: &[i32]) -> Vec<u8> {
    let last = first + u16::try_from(values.len()).unwrap() - 1;
    let numbers = values
        .iter()
        .flat_map(|v| [&[0, 0][..], &short(*v)].concat());
    let mut data = [row.to_le_bytes(), first.to_le_bytes()].concat();
    data.extend(numbers);
    data.extend(last.to_le_bytes());
    record(0x00BD, &data)
}

/// A formula whose result is a text, which comes in a record of its own.
fn text_formula(row: u16, column: u16, between: &[u8], result: &str) -> Vec<u8> {
    let content = [&[0, 0, 0, 0, 0, 0, 0xFF, 0xFF][..], &[0; 8]].concat();
    let formula = cell(0x0006, row, column, 0, &content);
    [&formula[..], between, &record(0x0207, &text(result))].concat()
}

/// The records of a workbook: the second cell format shows a date in a format of its own.
pub fn workbook(extra: &[u8], sheets: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut head = start(BIFF8, 0x0005);
    head.extend(extra);
    let format = [&164u16.to_le_bytes()[..], &text("dd/mm/yyyy;@")].concat();
    head.extend(record(0x041E, &format));
    for shown_as in [0u16, 164] {
        let mut data = [0; 20];
        data[2..4].copy_from_slice(&shown_as.to_le_bytes());
        head.extend(record(0x00E0, &data));
    }
    let listed: usize = sheets.iter().map(|(name, _)| 4 + 8 + name.len()).sum();
    let mut at = head.len() + listed + 4;
    let mut all = Vec::new();
    for (name, cells) in sheets {
        let place = u32::try_from(at).unwrap().to_le_bytes();
        let length = u8::try_from(name.len()).unwrap();
        let data = [&place[..], &[0, 0, length, 0], name.as_bytes()].concat();
        head.extend(record(0x0085, &data));
        let sheet = [start(BIFF8, 0x0010), cells.clone(), record(0x000A, &[])].concat();
        at += sheet.len();
        all.extend(sheet);
    }
    head.extend(record(0x000A, &[]));
    head.extend(all);
    head
}

pub fn container(stream: &str, records: &[u8]) -> Vec<u8> {
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    let mut out = file.create_stream(stream).unwrap();
    out.write_all(records).unwrap();
    out.flush().unwrap();
    drop(out);
    file.into_inner().into_inner()
}

pub fn titles() -> Vec<u8> {
    let titles = ["Fecha", "Detalle", "Monto", "Saldo"];
    (0..)
        .zip(titles)
        .flat_map(|(c, t)| label(0, c, t))
        .collect()
}

/// Titles, then two movements, in the records a real program uses.
pub fn statement() -> Vec<u8> {
    // Its count of letters, its text, and then where its formats change.
    let rich = [&text("Tienda Inventada")[..], &[1, 0], &[0, 0, 1, 0]].concat();
    [
        titles(),
        number(1, 0, 1, &FIRST_OF_NOVEMBER),
        text_formula(1, 1, &record(0x04BC, &[0; 10]), "Tienda Ficticia"),
        shorts(1, 2, &[-990, 99_010]),
        number(2, 0, 1, &FIRST_OF_NOVEMBER),
        cell(0x00D6, 2, 1, 0, &rich),
        shorts(2, 2, &[-1_010, 98_000]),
    ]
    .concat()
}

pub fn assert_two_movements(file: &[u8]) {
    let mut spent = Spent::default();
    let source = open_bytes(file, "xls", &mut spent).unwrap();
    let mapping = source.suggest().unwrap().complete().unwrap();
    let statement = read(file, "xls", &mapping, Currency::CLP).unwrap();
    let row = |line, text: &str, amount, balance| Row {
        line,
        date: Some((2026, 11, 1)),
        text: text.into(),
        amount: Some((amount, "CLP".into())),
        balance: Some(balance),
        installment: None,
        category: None,
        issues: Vec::new(),
        is_closing_line: false,
    };
    assert_eq!(
        seen(&statement),
        [
            row(2, "Tienda Ficticia", -990, 99_010),
            row(3, "Tienda Inventada", -1_010, 98_000),
        ]
    );
}

#[test]
fn ac04_the_records_that_real_programs_write() {
    let records = workbook(&[], &[("Hoja1", statement())]);
    assert_two_movements(&container("Workbook", &records));
}

#[test]
fn ac32_only_an_excel_before_97_is_an_old_one() {
    let refused = |file: &[u8]| refusal(file, "xls", None);
    // Excel 5 and 95, then 2, 3 and 4, which had no container.
    let excel_95 = [start(0x0500, 0x0005), record(0x000A, &[])].concat();
    for stream in ["Book", "Workbook"] {
        let file = container(stream, &excel_95);
        assert_eq!(refused(&file), Some(Refusal::OldExcel), "{stream}");
    }
    for kind in [0x0009, 0x0209, 0x0409] {
        let file = record(kind, &[0, 0, 0x10, 0, 0, 0]);
        assert_eq!(refused(&file), Some(Refusal::OldExcel), "{kind:04X}");
    }
    let later = container("Workbook", &start(0x0700, 0x0005));
    assert_eq!(refused(&later), Some(Refusal::Damaged));
    // Some programs keep the old name with today's records.
    let records = workbook(&[], &[("Hoja1", statement())]);
    assert_two_movements(&container("Book", &records));
    // Another Office document.
    let letter = container("WordDocument", b"Carta inventada");
    assert_eq!(refused(&letter), Some(Refusal::TypeMismatch));
}
