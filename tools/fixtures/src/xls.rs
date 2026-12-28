//! Tables to `.xls` (BIFF8, Excel 97 to 2003): a list of binary records inside a container.
//! Numbers are written from integers and text, never through a float.

use std::collections::HashMap;

use crate::statement::Value;
use crate::xlsx;

pub(crate) struct Sheet<'a> {
    pub(crate) name: &'a str,
    pub(crate) lines: &'a [Vec<Value>],
    /// Columns merged into one in every line, first and last.
    pub(crate) merged: &'a [(u8, u8)],
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Options {
    /// Decimals of the currency.
    pub(crate) decimals: u8,
    pub(crate) dates_from_1904: bool,
}

const START: u16 = 0x0809;
const END: u16 = 0x000A;
pub(crate) const PASSWORD: u16 = 0x002F;
pub(crate) const SHEET: u16 = 0x0085;
const CONTINUE: u16 = 0x003C;
const STRINGS: u16 = 0x00FC;
const FORMULA: u16 = 0x0006;
pub(crate) const MERGED: u16 = 0x00E5;
/// The most a record holds; longer ones go on in others.
const LONGEST: usize = 8224;

/// Cell formats: 15 the format asks for, then general and date.
const GENERAL: u16 = 15;
const DATE: u16 = 16;

/// The records of the whole workbook. `extra` go right after the first one.
pub(crate) fn workbook(sheets: &[Sheet], options: Options, extra: &[u8]) -> Vec<u8> {
    let mut strings = Strings::default();
    let bodies: Vec<Vec<u8>> = sheets
        .iter()
        .map(|sheet| records(sheet, options, &mut strings))
        .collect();

    let mut start = Vec::new();
    push(&mut start, START, &beginning(0x0005));
    start.extend(extra);
    push(&mut start, 0x0042, &1200u16.to_le_bytes()); // text as UTF-16
    push(
        &mut start,
        0x0022,
        &u16::from(options.dates_from_1904).to_le_bytes(),
    );
    for _ in 0..4 {
        // Height, no marks, automatic color, weight, and the name.
        let mut font = Vec::new();
        for field in [220u16, 0, 0x7FFF, 400, 0, 0, 0] {
            font.extend(field.to_le_bytes());
        }
        font.extend([5, 0]);
        font.extend(b"Arial");
        push(&mut start, 0x0031, &font);
    }
    for index in 0..=DATE {
        // Font 0, general or date, and whether it is a style or a cell's.
        let mut format = Vec::new();
        for field in [
            0u16,
            if index == DATE { 14 } else { 0 },
            if index < GENERAL { 0xFFF5 } else { 1 },
        ] {
            format.extend(field.to_le_bytes());
        }
        format.resize(20, 0);
        push(&mut start, 0x00E0, &format);
    }
    let listed: usize = sheets.iter().map(|s| 4 + 6 + short(s.name).len()).sum();
    let strings = strings.records();
    let mut at = start.len() + listed + strings.len() + 4;
    for (sheet, body) in sheets.iter().zip(&bodies) {
        let mut about = u32::try_from(at)
            .expect("under 4 GB")
            .to_le_bytes()
            .to_vec();
        about.extend([0, 0]); // visible, a worksheet
        about.extend(short(sheet.name));
        push(&mut start, SHEET, &about);
        at += body.len();
    }
    start.extend(strings);
    push(&mut start, END, &[]);
    for body in bodies {
        start.extend(body);
    }
    start
}

/// Where the content of the first record of this kind is.
pub(crate) fn find(records: &[u8], kind: u16) -> usize {
    let mut at = 0;
    loop {
        let field = |at: usize| u16::from_le_bytes([records[at], records[at + 1]]);
        if field(at) == kind {
            return at + 4;
        }
        at += 4 + usize::from(field(at + 2));
    }
}

fn beginning(kind: u16) -> Vec<u8> {
    let mut data = Vec::new();
    // BIFF8, workbook or sheet, and the version that wrote it.
    for field in [0x0600, kind, 0x0DBB, 0x07CC, 0, 0, 6, 0] {
        data.extend(u16::to_le_bytes(field));
    }
    data
}

pub(crate) fn push(records: &mut Vec<u8>, kind: u16, data: &[u8]) {
    assert!(data.len() <= LONGEST, "a record in one piece");
    records.extend(kind.to_le_bytes());
    records.extend(u16::try_from(data.len()).expect("a length").to_le_bytes());
    records.extend(data);
}

/// Text with its length in one byte.
fn short(text: &str) -> Vec<u8> {
    assert!(text.is_ascii() && text.len() < 32, "a sheet's name");
    let length = u8::try_from(text.len()).expect("a length");
    [&[length, 0], text.as_bytes()].concat()
}

fn records(sheet: &Sheet, options: Options, strings: &mut Strings) -> Vec<u8> {
    let small = |n: usize| u16::try_from(n).expect("within the sheet");
    let rows = small(sheet.lines.len());
    let columns = small(sheet.lines.iter().map(Vec::len).max().unwrap_or(0));
    let mut data = Vec::new();
    push(&mut data, START, &beginning(0x0010));
    let mut size = Vec::new();
    size.extend(0u32.to_le_bytes());
    size.extend(u32::from(rows).to_le_bytes());
    for field in [0, columns, 0] {
        size.extend(field.to_le_bytes());
    }
    push(&mut data, 0x0200, &size);
    for (row, line) in sheet.lines.iter().enumerate() {
        for (column, value) in line.iter().enumerate() {
            cell(
                &mut data,
                (small(row), small(column)),
                value,
                options,
                strings,
            );
        }
    }
    let merged: Vec<[u16; 4]> = (0..rows)
        .flat_map(|row| {
            let across =
                move |(first, last): &(u8, u8)| [row, row, (*first).into(), (*last).into()];
            sheet.merged.iter().map(across)
        })
        .collect();
    for some in merged.chunks(1_000) {
        let mut areas = small(some.len()).to_le_bytes().to_vec();
        areas.extend(some.iter().flatten().flat_map(|n| n.to_le_bytes()));
        push(&mut data, MERGED, &areas);
    }
    push(&mut data, END, &[]);
    data
}

fn cell(
    records: &mut Vec<u8>,
    (row, column): (u16, u16),
    value: &Value,
    options: Options,
    strings: &mut Strings,
) {
    let mut at = |kind: u16, format: u16, content: &[u8]| {
        let mut data = Vec::new();
        for field in [row, column, format] {
            data.extend(field.to_le_bytes());
        }
        data.extend(content);
        push(records, kind, &data);
    };
    match value {
        Value::Empty => {}
        Value::Text(text) => at(0x00FD, GENERAL, &strings.index(text).to_le_bytes()),
        Value::Repeated { text, times } => {
            let index = strings.index(&text.repeat(*times));
            at(0x00FD, GENERAL, &index.to_le_bytes());
        }
        Value::Amount(minor) => match small_number(*minor, options.decimals) {
            Some(number) => at(0x027E, GENERAL, &number.to_le_bytes()),
            None => at(0x0203, GENERAL, &amount(*minor, options.decimals)),
        },
        Value::Date(date) => {
            let serial = xlsx::serial(*date, options.dates_from_1904);
            let number = small_number(serial.into(), 0).expect("a day");
            at(0x027E, DATE, &number.to_le_bytes());
        }
        Value::Number(number) => at(0x0203, GENERAL, &double(number)),
        Value::Formula { saved, .. } => {
            let mut data = match saved {
                Some(minor) => amount(*minor, options.decimals).to_vec(),
                // Says that its result is a text in the next record, which isn't there.
                None => vec![0, 0, 0, 0, 0, 0, 0xFF, 0xFF],
            };
            data.extend([0; 6]);
            // The formula itself: the number 1, which is not the saved result.
            data.extend([3, 0, 0x1E, 1, 0]);
            at(FORMULA, GENERAL, &data);
        }
        Value::LongFormula { bytes, saved } => {
            let mut data = amount(*saved, options.decimals).to_vec();
            data.extend([0; 6]);
            data.extend(u16::try_from(*bytes).expect("a length").to_le_bytes());
            // A text, then as many of the "+" that leaves a value as it is.
            let text = b"TIENDA FICTICIA";
            data.extend([0x17, 15, 0]);
            data.extend(text);
            data.resize(8 + 6 + 2 + bytes, 0x12);
            at(FORMULA, GENERAL, &data);
        }
    }
}

/// A whole number of up to 30 bits, or one of hundredths, as spreadsheets save most amounts.
fn small_number(minor: i64, decimals: u8) -> Option<u32> {
    let kind = match decimals {
        0 => 2,
        2 => 3,
        _ => return None,
    };
    let number = i32::try_from(minor).ok()?;
    let fits = (-(1 << 29)..1 << 29).contains(&number);
    fits.then(|| ((number << 2) | kind).cast_unsigned())
}

fn amount(minor: i64, decimals: u8) -> [u8; 8] {
    double(&xlsx::number(minor, decimals))
}

/// The 64-bit binary number closest to a decimal text such as `-45.99` or `9.5E-3`.
pub(crate) fn double(text: &str) -> [u8; 8] {
    let (text, exponent) = text.split_once('E').unwrap_or((text, "0"));
    let exponent: i32 = exponent.parse().expect("an exponent");
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => (1u64, rest),
        None => (0, text),
    };
    let (whole, decimals) = text.split_once('.').unwrap_or((text, ""));
    let digits: u128 = format!("{whole}{decimals}").parse().expect("digits");
    if digits == 0 {
        return (sign << 63).to_le_bytes();
    }
    let places = i32::try_from(decimals.len()).expect("few decimals") - exponent;
    let divisor = 10u128.pow(u32::try_from(places).expect("no big exponent"));

    // `digits / divisor` as 53 bits times a power of two, a tie going to the even one.
    let mut power = 0i32;
    let mut top = digits;
    while top / divisor < 1 << 52 {
        top <<= 1;
        power -= 1;
    }
    let (mut bits, rest) = (top / divisor, top % divisor);
    assert!(bits < 1 << 53, "under 2^53");
    if (rest * 2, bits % 2) > (divisor, 0) {
        bits += 1;
    }
    if bits == 1 << 53 {
        bits >>= 1;
        power += 1;
    }
    let exponent = u64::try_from(power + 52 + 1023).expect("a normal number");
    let fraction = u64::try_from(bits).expect("53 bits") & ((1 << 52) - 1);
    (sign << 63 | exponent << 52 | fraction).to_le_bytes()
}

/// Every different text once, as spreadsheets save them.
#[derive(Default)]
struct Strings {
    indexes: HashMap<String, u32>,
    items: Vec<String>,
}

impl Strings {
    fn index(&mut self, text: &str) -> u32 {
        let next = u32::try_from(self.items.len()).expect("few texts");
        *self.indexes.entry(text.into()).or_insert_with(|| {
            self.items.push(text.into());
            next
        })
    }

    /// One record, going on in others where it is too long. A text cut in two says again how its
    /// letters are written: one byte each, or two.
    fn records(&self) -> Vec<u8> {
        let count = u32::try_from(self.items.len()).expect("few texts");
        let mut pieces = vec![[count.to_le_bytes(), count.to_le_bytes()].concat()];
        for text in &self.items {
            let letters: Vec<u16> = text.encode_utf16().collect();
            let is_wide = letters.iter().any(|l| *l > 0xFF);
            let width = if is_wide { 2 } else { 1 };
            let length = u16::try_from(letters.len()).expect("a cell's text");
            if pieces.last().is_none_or(|p| p.len() + 3 + width > LONGEST) {
                pieces.push(Vec::new());
            }
            let piece = pieces.last_mut().expect("a piece");
            piece.extend(length.to_le_bytes());
            piece.push(u8::from(is_wide));
            for letter in letters {
                if pieces.last().is_some_and(|p| p.len() + width > LONGEST) {
                    pieces.push(vec![u8::from(is_wide)]);
                }
                let piece = pieces.last_mut().expect("a piece");
                piece.extend(&letter.to_le_bytes()[..width]);
            }
        }
        let mut records = Vec::new();
        for (index, piece) in pieces.iter().enumerate() {
            push(
                &mut records,
                if index == 0 { STRINGS } else { CONTINUE },
                piece,
            );
        }
        records
    }
}

#[cfg(test)]
mod tests {
    use super::double;

    /// Known patterns, from the format's definition.
    #[test]
    fn writes_the_closest_binary_number() {
        for (text, bits) in [
            ("0", 0),
            ("1", 0x3FF0_0000_0000_0000),
            ("-2", 0xC000_0000_0000_0000),
            ("0.5", 0x3FE0_0000_0000_0000),
            ("0.1", 0x3FB9_9999_9999_999A),
            ("1E-1", 0x3FB9_9999_9999_999A),
            ("0.3", 0x3FD3_3333_3333_3333),
            ("100", 0x4059_0000_0000_0000),
            ("0.30000000000000004", 0x3FD3_3333_3333_3334),
        ] {
            assert_eq!(double(text), u64::to_le_bytes(bits), "{text}");
        }
    }
}
