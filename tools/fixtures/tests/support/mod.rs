//! Readers written for these tests from the layouts' documentation, sharing nothing with the
//! generator: a CSV reader, `calamine` and `zip` for XLSX, `cfb` and a list of records for `.xls`,
//! and a text-to-minor-units parser.

use std::io::{Cursor, Read};

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use mrk_fixtures::*;
use zip::ZipArchive;

pub const SEED: u64 = 20_261_224;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    /// A number cell: as `calamine` prints it, or to 15 significant digits in an `.xls`.
    Number(String),
    Date(Date),
    Empty,
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        match self {
            Cell::Empty => true,
            Cell::Text(text) => text.is_empty(),
            _ => false,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Cell::Text(text) | Cell::Number(text) => text.clone(),
            Cell::Date(date) => date.to_string(),
            Cell::Empty => String::new(),
        }
    }
}

/// What a file says in one row, before anything is judged missing or wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadRow {
    pub date: Option<Date>,
    pub text: String,
    pub amount_minor: Option<i64>,
    pub balance_minor: Option<i64>,
    pub installment: Option<Installment>,
    pub category: Option<String>,
}

impl From<&ExpectedRow> for ReadRow {
    fn from(row: &ExpectedRow) -> Self {
        Self {
            date: row.date,
            text: row.text.clone(),
            amount_minor: row.amount_minor,
            balance_minor: row.balance_minor,
            installment: row.installment,
            category: row.category.clone(),
        }
    }
}

pub fn fixture(name: &str) -> Fixture {
    catalogue(SEED)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no {name} in the catalogue"))
}

pub fn statement_layout(fixture: &Fixture) -> &'static StatementLayout {
    match fixture.layout {
        Layout::Statement(layout) => layout,
        other => panic!("{} is not a statement: {other:?}", fixture.name),
    }
}

pub fn expected_rows(fixture: &Fixture) -> &[ExpectedRow] {
    match &fixture.expected {
        Expected::Rows(rows) | Expected::RowsWithIssues(rows) => rows,
        other => panic!("{} has no rows: {other:?}", fixture.name),
    }
}

/// Without the closing lines, which arrive already skipped (DEC-519).
pub fn movement_rows(rows: &[ExpectedRow]) -> impl Iterator<Item = &ExpectedRow> {
    rows.iter().filter(|r| !r.is_skipped)
}

// --- CSV -----------------------------------------------------------------------------------

pub fn decode(bytes: &[u8], encoding: Encoding) -> String {
    match encoding {
        Encoding::Utf8 => {
            assert!(!bytes.starts_with(b"\xEF\xBB\xBF"), "unexpected BOM");
            String::from_utf8(bytes.to_vec()).expect("UTF-8")
        }
        Encoding::Utf8Bom => {
            let rest = bytes.strip_prefix(b"\xEF\xBB\xBF").expect("a BOM");
            String::from_utf8(rest.to_vec()).expect("UTF-8")
        }
        Encoding::Windows1252 => bytes.iter().copied().map(from_windows_1252).collect(),
    }
}

fn from_windows_1252(byte: u8) -> char {
    match byte {
        0x80 => '€',
        0x96 => '–',
        0x81..=0x9F => panic!("byte {byte:#x} is not expected in a synthetic file"),
        _ => char::from(byte), // the rest is Latin-1
    }
}

/// Records of a CSV with `"` quoting; a blank line is a record with one empty field.
pub fn csv_records(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else if c == '"' {
            assert!(field.is_empty(), "a quote in the middle of a bare field");
            quoted = true;
        } else if c == separator {
            record.push(std::mem::take(&mut field));
        } else if c == '\n' {
            record.push(std::mem::take(&mut field));
            records.push(std::mem::take(&mut record));
        } else if c != '\r' {
            field.push(c);
        }
    }
    assert!(!quoted, "a quoted field is never closed");
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}

// --- XLSX ----------------------------------------------------------------------------------

pub fn open(bytes: &[u8]) -> Xlsx<Cursor<&[u8]>> {
    open_workbook_from_rs(Cursor::new(bytes)).expect("calamine opens the file")
}

/// The sheet from A1, so that the first row is row 1 of the file.
pub fn sheet_rows(bytes: &[u8], sheet: &str) -> Vec<Vec<Cell>> {
    let range = open(bytes).worksheet_range(sheet).expect("the sheet reads");
    let Some((last_row, last_column)) = range.end() else {
        return Vec::new();
    };
    (0..=last_row)
        .map(|row| {
            (0..=last_column)
                .map(|column| range.get_value((row, column)).map_or(Cell::Empty, cell))
                .collect()
        })
        .collect()
}

fn cell(data: &Data) -> Cell {
    match data {
        Data::Empty => Cell::Empty,
        Data::String(text) => Cell::Text(text.clone()),
        Data::DateTime(value) => {
            let (year, month, day, ..) = value.to_ymd_hms_milli();
            Cell::Date(date(year.into(), month.into(), day.into()).expect("a date cell"))
        }
        // Int and Float both print as the shortest exact decimal.
        other => Cell::Number(other.to_string()),
    }
}

pub fn zip(bytes: &[u8]) -> ZipArchive<Cursor<&[u8]>> {
    ZipArchive::new(Cursor::new(bytes)).expect("a ZIP archive")
}

/// Every part of the archive, unpacked. Not for the oversized files.
pub fn parts(bytes: &[u8]) -> Vec<(String, String)> {
    let mut archive = zip(bytes);
    (0..archive.len())
        .map(|index| {
            let mut part = archive.by_index(index).unwrap();
            let name = part.name().unwrap().into_owned();
            let mut text = String::new();
            part.read_to_string(&mut text).unwrap();
            (name, text)
        })
        .collect()
}

/// (bytes the archive declares, bytes it really unpacks to), over all parts, in a small buffer.
pub fn unpacked_sizes(bytes: &[u8]) -> (u64, u64) {
    use miniz_oxide::inflate::stream::{InflateState, inflate};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};

    let mut archive = zip(bytes);
    let (mut declared, mut real) = (0u64, 0u64);
    let mut buffer = vec![0u8; 64 * 1024];
    for index in 0..archive.len() {
        let mut part = archive.by_index_raw(index).unwrap();
        declared += part.size();
        let stored = part.compression() == zip::CompressionMethod::Stored;
        let mut raw = Vec::new();
        part.read_to_end(&mut raw).unwrap();
        if stored {
            real += raw.len() as u64;
            continue;
        }
        let mut state = InflateState::new_boxed(DataFormat::Raw);
        let mut input = raw.as_slice();
        loop {
            let step = inflate(&mut state, input, &mut buffer, MZFlush::None);
            input = &input[step.bytes_consumed..];
            real += step.bytes_written as u64;
            match step.status.expect("valid deflate data") {
                MZStatus::StreamEnd => break,
                _ => assert!(
                    step.bytes_consumed + step.bytes_written > 0,
                    "deflate data ends early"
                ),
            }
        }
    }
    (declared, real)
}

// --- XLS -----------------------------------------------------------------------------------

pub struct Xls {
    /// In the file's order, each from A1.
    pub sheets: Vec<(String, Vec<Vec<Cell>>)>,
    /// First and last row, first and last column, of every sheet together.
    pub merged: Vec<[u16; 4]>,
    /// Row and column of the formulas of every sheet together.
    pub formulas: Vec<(u16, u16)>,
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(data[at..at + 2].try_into().unwrap())
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

/// The workbook inside the container.
pub fn xls_stream(bytes: &[u8]) -> Vec<u8> {
    let mut container = cfb::CompoundFile::open_strict(Cursor::new(bytes)).expect("a container");
    let mut stream = Vec::new();
    let mut workbook = container.open_stream("Workbook").expect("a workbook");
    workbook.read_to_end(&mut stream).unwrap();
    stream
}

/// Kind and content of each record from `at` to the end of its part.
pub fn xls_records(stream: &[u8], mut at: usize) -> Vec<(u16, &[u8])> {
    let mut records = Vec::new();
    loop {
        let (kind, length) = (u16_at(stream, at), usize::from(u16_at(stream, at + 2)));
        records.push((kind, &stream[at + 4..at + 4 + length]));
        at += 4 + length;
        if kind == 0x000A {
            return records;
        }
    }
}

pub fn read_xls(bytes: &[u8]) -> Xls {
    let stream = xls_stream(bytes);
    let start = xls_records(&stream, 0);
    let mut book = Xls {
        sheets: Vec::new(),
        merged: Vec::new(),
        formulas: Vec::new(),
    };
    let mut from_1904 = false;
    let mut date_formats = Vec::new();
    let mut texts = Vec::new();
    for (index, (kind, data)) in start.iter().enumerate() {
        match kind {
            0x0809 if index == 0 => assert_eq!((u16_at(data, 0), u16_at(data, 2)), (0x0600, 5)),
            0x0022 => from_1904 = u16_at(data, 0) == 1,
            0x00E0 => date_formats.push(u16_at(data, 2) == 14),
            0x00FC => {
                let more = start[index + 1..].iter().take_while(|(k, _)| *k == 0x003C);
                let pieces: Vec<&[u8]> = [*data].into_iter().chain(more.map(|m| m.1)).collect();
                texts = shared_texts(&pieces);
            }
            _ => {}
        }
    }
    for (_, sheet) in start.iter().filter(|(kind, _)| *kind == 0x0085) {
        assert_eq!((sheet[4], sheet[5], sheet[7]), (0, 0, 0), "a visible sheet");
        let name = String::from_utf8(sheet[8..].to_vec()).unwrap();
        assert_eq!(name.len(), usize::from(sheet[6]));
        let records = xls_records(&stream, u32_at(sheet, 0) as usize);
        assert_eq!((records[0].0, u16_at(records[0].1, 2)), (0x0809, 0x0010));
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        for (kind, data) in records {
            let number = |text: String| {
                if date_formats[usize::from(u16_at(data, 4))] {
                    let start = if from_1904 {
                        (1904, 1, 1)
                    } else {
                        (1899, 12, 30)
                    };
                    let days: i64 = text.parse().expect("a whole day");
                    let day = date(start.0, start.1, start.2).unwrap();
                    Cell::Date(day + jiff::Span::new().days(days))
                } else {
                    Cell::Number(text)
                }
            };
            let cell = match kind {
                0x00FD => Cell::Text(texts[u32_at(data, 6) as usize].clone()),
                0x027E => number(small_number(u32_at(data, 6))),
                0x0203 => number(fifteen_digits(data[6..14].try_into().unwrap())),
                0x0006 => {
                    book.formulas.push((u16_at(data, 0), u16_at(data, 2)));
                    if data[12..14] == [0xFF, 0xFF] {
                        Cell::Empty
                    } else {
                        number(fifteen_digits(data[6..14].try_into().unwrap()))
                    }
                }
                0x00E5 => {
                    assert_eq!(data.len(), 2 + 8 * usize::from(u16_at(data, 0)));
                    let areas = data[2..].chunks(8);
                    book.merged
                        .extend(areas.map(|a| [0, 2, 4, 6].map(|at| u16_at(a, at))));
                    continue;
                }
                0x0809 | 0x0200 | 0x000A => continue,
                other => panic!("a record nobody expects: {other:#x}"),
            };
            let (row, column) = (usize::from(u16_at(data, 0)), usize::from(u16_at(data, 2)));
            rows.resize(rows.len().max(row + 1), Vec::new());
            let line = &mut rows[row];
            line.resize(line.len().max(column + 1), Cell::Empty);
            line[column] = cell;
        }
        book.sheets.push((name, rows));
    }
    book
}

fn shared_texts(pieces: &[&[u8]]) -> Vec<String> {
    let count = u32_at(pieces[0], 4);
    let (mut piece, mut at) = (0, 8);
    let mut texts = Vec::new();
    for _ in 0..count {
        if at == pieces[piece].len() {
            (piece, at) = (piece + 1, 0);
        }
        let mut left = u16_at(pieces[piece], at);
        let mut wide = pieces[piece][at + 2] == 1;
        at += 3;
        let mut letters = Vec::new();
        while left > 0 {
            if at == pieces[piece].len() {
                (piece, at) = (piece + 1, 1);
                wide = pieces[piece][0] == 1;
            }
            if wide {
                letters.push(u16_at(pieces[piece], at));
                at += 2;
            } else {
                letters.push(u16::from(pieces[piece][at]));
                at += 1;
            }
            left -= 1;
        }
        texts.push(String::from_utf16(&letters).unwrap());
    }
    assert_eq!((piece + 1, at), (pieces.len(), pieces[piece].len()));
    texts
}

fn small_number(raw: u32) -> String {
    let whole = raw.cast_signed() >> 2;
    match raw & 3 {
        2 => whole.to_string(),
        3 => decimal(whole < 0, whole.unsigned_abs().into(), 2),
        kind => panic!("a small number of kind {kind}"),
    }
}

/// A 64-bit binary number, rounded to 15 significant digits.
fn fifteen_digits(raw: [u8; 8]) -> String {
    let bits = u64::from_le_bytes(raw);
    if bits << 1 == 0 {
        return "0".into();
    }
    let exponent = i32::try_from(bits >> 52 & 0x7FF).unwrap() - 1023 - 52;
    let fraction = u128::from(bits & ((1 << 52) - 1) | 1 << 52);
    // Tens until 15 digits are whole, then the nearest whole number.
    for places in 0..=18u32 {
        let scaled = fraction * 10u128.pow(places);
        let whole = if exponent >= 0 {
            scaled << exponent
        } else {
            let shift = exponent.unsigned_abs();
            (scaled + (1 << (shift - 1))) >> shift
        };
        if whole >= 10u128.pow(14) || places == 18 {
            return decimal(bits >> 63 == 1, whole, places as usize);
        }
    }
    unreachable!()
}

/// Without zeros at the end.
fn decimal(is_negative: bool, digits: u128, places: usize) -> String {
    let text = format!("{digits:0>width$}", width = places + 1);
    let (whole, decimals) = text.split_at(text.len() - places);
    let decimals = decimals.trim_end_matches('0');
    let sign = if is_negative { "-" } else { "" };
    let mark = if decimals.is_empty() { "" } else { "." };
    format!("{sign}{whole}{mark}{decimals}")
}

// --- Rows ----------------------------------------------------------------------------------

/// Every line of a statement as cells, title and footer lines included.
pub fn lines(layout: &StatementLayout, bytes: &[u8]) -> Vec<Vec<Cell>> {
    match layout.format {
        Format::Csv {
            separator,
            encoding,
        } => csv_records(&decode(bytes, encoding), separator)
            .into_iter()
            .map(|record| record.into_iter().map(Cell::Text).collect())
            .collect(),
        Format::Xlsx { sheet, .. } => sheet_rows(bytes, sheet),
        Format::Xls { sheet, .. } => {
            let (name, rows) = read_xls(bytes).sheets.remove(0);
            assert_eq!(name, sheet);
            rows
        }
    }
}

pub fn column(layout: &StatementLayout, wanted: impl Fn(Holds) -> bool) -> Option<usize> {
    layout.columns.iter().position(|c| wanted(c.holds))
}

pub fn cell_at(line: &[Cell], column: Option<usize>) -> Cell {
    column
        .and_then(|c| line.get(c).cloned())
        .unwrap_or(Cell::Empty)
}

/// Reads one line; what is empty or unreadable comes back as `None`.
pub fn read_row(layout: &StatementLayout, line: &[Cell]) -> ReadRow {
    let at = |wanted: Holds| cell_at(line, column(layout, |h| h == wanted));
    let amount = match layout.columns.iter().find_map(|c| match c.holds {
        Holds::Amount(sign) => Some(sign),
        _ => None,
    }) {
        Some(sign) => {
            let written = minor(layout, &at(Holds::Amount(sign)));
            match sign {
                ChargeSign::Negative => written,
                ChargeSign::Positive => written.map(|m| -m),
            }
        }
        None => {
            let (charge, credit) = (at(Holds::Charge), at(Holds::Credit));
            match (charge.is_empty(), credit.is_empty()) {
                (false, true) => minor(layout, &charge).map(|m| -m),
                (true, false) => minor(layout, &credit),
                _ => None,
            }
        }
    };
    let category = at(Holds::Category);
    ReadRow {
        date: match at(Holds::Date) {
            Cell::Date(date) => Some(date),
            other => parse_date(layout.date, &other.text()),
        },
        text: at(Holds::Text).text(),
        amount_minor: amount,
        balance_minor: minor(layout, &at(Holds::Balance)),
        installment: parse_installment(layout.installments, &at(Holds::Installment).text()),
        category: (!category.is_empty()).then(|| category.text()),
    }
}

/// Reads every line below the titles, after checking that `rows` lists each one.
pub fn read_statement(
    layout: &StatementLayout,
    bytes: &[u8],
    rows: &[ExpectedRow],
) -> Vec<ReadRow> {
    let lines = lines(layout, bytes);
    let first = layout.above.len() + usize::from(layout.has_titles);
    assert_eq!(
        lines.len(),
        first + rows.len(),
        "a line that no row expects"
    );
    if layout.has_titles {
        let titles: Vec<String> = lines[first - 1].iter().map(Cell::text).collect();
        let wanted: Vec<&str> = layout.columns.iter().map(|c| c.title).collect();
        assert_eq!(titles, wanted);
    }
    let numbers: Vec<usize> = rows.iter().map(|r| r.row as usize).collect();
    let wanted: Vec<usize> = (first + 1..=first + rows.len()).collect();
    assert_eq!(numbers, wanted, "row numbers");
    numbers
        .into_iter()
        .map(|number| read_row(layout, &lines[number - 1]))
        .collect()
}

pub fn assert_reads_back(layout: &StatementLayout, bytes: &[u8], rows: &[ExpectedRow]) {
    let wanted: Vec<ReadRow> = rows.iter().map(ReadRow::from).collect();
    pretty_assertions::assert_eq!(read_statement(layout, bytes, rows), wanted);
}

/// What a file in `layout` should say about `movements`.
pub fn seen_through(layout: &StatementLayout, movements: &[Movement]) -> Vec<ReadRow> {
    let has = |wanted: Holds| column(layout, |h| h == wanted).is_some();
    movements
        .iter()
        .map(|m| ReadRow {
            date: Some(m.date),
            text: m.text.clone(),
            amount_minor: Some(m.amount_minor),
            balance_minor: has(Holds::Balance).then_some(m.balance_minor),
            installment: m.installment.filter(|_| has(Holds::Installment)),
            category: m.category.clone().filter(|_| has(Holds::Category)),
        })
        .collect()
}

pub fn date(year: i32, month: i32, day: i32) -> Option<Date> {
    Date::new(
        year.try_into().ok()?,
        month.try_into().ok()?,
        day.try_into().ok()?,
    )
    .ok()
}

pub fn parse_date(style: DateStyle, text: &str) -> Option<Date> {
    let mark = match style {
        DateStyle::YearMonthDay => '-',
        _ => '/',
    };
    let numbers: Vec<i32> = text
        .split(mark)
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let [a, b, c] = numbers[..] else { return None };
    match style {
        DateStyle::DayMonthYear => date(c, b, a),
        DateStyle::MonthDayYear => date(c, a, b),
        DateStyle::YearMonthDay => date(a, b, c),
    }
}

fn parse_installment(style: InstallmentStyle, text: &str) -> Option<Installment> {
    let (number, of) = match style {
        InstallmentStyle::Short => text.split_once('/')?,
        InstallmentStyle::Long => text.strip_prefix("Cuota ")?.split_once(" de ")?,
    };
    Some(Installment {
        number: number.parse().ok()?,
        of: of.parse().ok()?,
    })
}

pub fn minor(layout: &StatementLayout, cell: &Cell) -> Option<i64> {
    let units = usize::from(layout.currency.minor_units);
    match cell {
        Cell::Number(text) => text_to_minor(text, None, '.', units),
        Cell::Text(text) => text_to_minor(text, layout.thousands, layout.decimal, units),
        _ => None,
    }
}

fn text_to_minor(text: &str, thousands: Option<char>, decimal: char, units: usize) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, cents) = digits.split_once(decimal).unwrap_or((digits, ""));
    let whole = match thousands {
        Some(mark) => {
            let groups: Vec<&str> = whole.split(mark).collect();
            let grouped = groups[1..].iter().all(|g| g.len() == 3) && groups[0].len() <= 3;
            if !grouped {
                return None;
            }
            groups.concat()
        }
        None => whole.to_owned(),
    };
    let is_number = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !is_number(&whole) || !is_number(cents) || cents.len() > units {
        return None;
    }
    let value: i64 = format!("{whole}{cents:0<units$}").parse().ok()?;
    Some(if negative { -value } else { value })
}
