//! XLSX: a zip of XML parts, checked whole before the library reads any.

use std::io::Cursor;

use calamine::{DataRef, Reader, Xlsx};

use super::grid::{Builder, Cell, Grid};
use super::package::check;
use super::spreadsheet::{Opened, container, date, is_zip, worksheets};
use super::{DateFormat, MAX_UNPACKED_BYTES, Refusal, Spent, cells};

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
