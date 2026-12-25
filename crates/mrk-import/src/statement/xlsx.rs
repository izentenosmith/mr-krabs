//! XLSX: a zip of XML parts, checked whole before the library reads any.

use std::io::{Cursor, Read};

use calamine::{DataRef, Reader, Xlsx};
use zip::ZipArchive;

use super::grid::{Builder, Cell, Grid};
use super::spreadsheet::{Opened, container, date, is_zip, worksheets};
use super::{DateFormat, MAX_UNPACKED_BYTES, Refusal, Spent, cells};

const BUFFER: usize = 64 * 1024;
/// How much XML may be gone through to find the first sheet that isn't empty. Many sheets can
/// be the same large part.
const MOST_SEARCHED: u64 = 10 * MAX_UNPACKED_BYTES;

pub(super) struct Book {
    bytes: Vec<u8>,
    sheets: Vec<String>,
}

pub(super) fn open(bytes: Vec<u8>, spent: &mut Spent) -> Result<Opened<Book>, Refusal> {
    if !is_zip(&bytes) {
        container(&bytes)?;
        return Err(Refusal::TypeMismatch);
    }
    let largest = check(&bytes, spent)?;
    let mut library = library(&bytes)?;
    let sheets = worksheets(library.sheets_metadata());
    let (mut first, mut grid) = (0, Grid::default());
    let mut searched = 0;
    for (index, name) in sheets.iter().enumerate() {
        grid = lines(&mut library, name, spent)?;
        if !grid.lines.is_empty() {
            first = index;
            break;
        }
        searched += largest;
        if searched > MOST_SEARCHED {
            break;
        }
    }
    drop(library);
    let book = Book {
        bytes,
        sheets: sheets.clone(),
    };
    Ok(Opened {
        book,
        sheets,
        first,
        grid,
    })
}

impl Book {
    pub(super) fn lines(&self, sheet: usize, spent: &mut Spent) -> Result<Grid, Refusal> {
        let name = self.sheets.get(sheet).ok_or(Refusal::NoRows)?;
        lines(&mut library(&self.bytes)?, name, spent)
    }
}

/// Unpacks every part to its end, which also checks its size and its checksum (N-520), and gives
/// back the size of the largest.
fn check(bytes: &[u8], spent: &mut Spent) -> Result<u64, Refusal> {
    let damaged = |_| Refusal::Damaged;
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?;
    let mut buffer = vec![0; BUFFER];
    let mut largest = 0;
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).map_err(damaged)?;
        let name = part.name().map_err(damaged)?.to_ascii_lowercase();
        let is_xml = name.ends_with(".xml") || name.ends_with(".rels");
        let mut doctype = Doctype::default();
        let mut size = 0;
        loop {
            let count = part.read(&mut buffer).map_err(|_| Refusal::Damaged)?;
            if count == 0 {
                break;
            }
            size += count as u64;
            spent.unpacked_bytes += count as u64;
            if size > part.size() || (is_xml && doctype.is_in(&buffer[..count])) {
                return Err(Refusal::Damaged);
            }
            if spent.unpacked_bytes > MAX_UNPACKED_BYTES {
                return Err(Refusal::TooLargeUnpacked);
            }
        }
        largest = largest.max(size);
    }
    Ok(largest)
}

/// Looks for a `<!DOCTYPE`, which no spreadsheet has, over pieces of a part.
#[derive(Default)]
struct Doctype {
    /// How much of it the last piece ended with.
    matched: usize,
}

impl Doctype {
    fn is_in(&mut self, piece: &[u8]) -> bool {
        const MARK: &[u8] = b"<!DOCTYPE";
        for byte in piece {
            if byte.eq_ignore_ascii_case(&MARK[self.matched]) {
                self.matched += 1;
                if self.matched == MARK.len() {
                    return true;
                }
            } else {
                // Only its first character can start it again.
                self.matched = usize::from(*byte == MARK[0]);
            }
        }
        false
    }
}

type Library<'a> = Xlsx<Cursor<&'a [u8]>>;

fn library(bytes: &[u8]) -> Result<Library<'_>, Refusal> {
    Xlsx::new(Cursor::new(bytes)).map_err(|_| Refusal::Damaged)
}

fn lines(library: &mut Library, sheet: &str, spent: &mut Spent) -> Result<Grid, Refusal> {
    let mut grid = Builder::new(spent);
    let mut reader = library
        .worksheet_cells_reader(sheet)
        .map_err(|_| Refusal::Damaged)?;
    while let Some(read) = reader
        .next_cell_with_formula_metadata()
        .map_err(|_| Refusal::Damaged)?
    {
        let cell = match read.value {
            DataRef::Empty if read.formula.is_some() => Cell::NoResult,
            DataRef::Empty => continue,
            DataRef::Error(_) => Cell::NoResult,
            DataRef::String(text) => Cell::Text(text.into()),
            DataRef::SharedString(text) => Cell::Text(text.into()),
            DataRef::Int(number) => Cell::Number(number.to_string().into()),
            DataRef::Float(number) => Cell::Number(number.to_string().into()),
            DataRef::Bool(value) => Cell::Text(value.to_string().into()),
            DataRef::DateTime(moment) => date(&moment),
            DataRef::DateTimeIso(text) => match cells::text_date(&text, DateFormat::YearMonthDay) {
                Some(date) => Cell::Date(date),
                None => Cell::Text(text.into()),
            },
            DataRef::DurationIso(text) => Cell::Text(text.into()),
        };
        let (row, column) = read.pos;
        grid.add(row.saturating_add(1), column, cell)?;
    }
    Ok(grid.finish())
}
