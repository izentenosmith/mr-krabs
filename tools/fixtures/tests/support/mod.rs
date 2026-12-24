//! Readers written for these tests from the layouts' documentation, sharing nothing with the
//! generator: a CSV reader, `calamine` and `zip` for XLSX, and a text-to-minor-units parser.

use std::io::{Cursor, Read};

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use mrk_fixtures::*;
use zip::ZipArchive;

pub const SEED: u64 = 20_261_224;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    /// A number cell, as `calamine` prints it.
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
