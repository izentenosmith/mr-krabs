//! XLSX: a zip of XML parts, checked whole before the library reads any.

use std::io::Cursor;

use calamine::{DataRef, Reader, Xlsx};

use super::formulas::{Formulas, text};
use super::grid::{Builder, Cell, Grid, check_length};
use super::month_sheet::SheetLines;
use super::notes::{Notes, Parts};
use super::package::check;
use super::spreadsheet::{Opened, container, date, first_table, is_zip, worksheets};
use super::workbook::month_places;
use super::{DateFormat, MAX_SEARCHED_BYTES, Refusal, Spent, cells};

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
    // The movements of a workbook with its months are in them, whatever its other sheets have.
    let searched: Vec<usize> = match month_places(&sheets) {
        Some(months) => vec![months[0]],
        None => (0..sheets.len()).collect(),
    };
    let (first, grid) = first_table(searched.len(), |at| {
        if spent.searched_bytes > MAX_SEARCHED_BYTES {
            return Ok(None);
        }
        spent.searched_bytes += largest;
        lines(&mut library, &sheets[searched[at]], false, spent).map(|lines| Some(lines.grid))
    })?;
    drop(library);
    let book = Book {
        bytes,
        sheets: sheets.clone(),
    };
    Ok(Opened {
        book,
        sheets,
        first: searched.get(first).copied().unwrap_or(0),
        grid,
    })
}

impl Book {
    pub(super) fn lines(&self, sheet: usize, spent: &mut Spent) -> Result<Grid, Refusal> {
        let name = self.sheets.get(sheet).ok_or(Refusal::NoRows)?;
        lines(&mut library(&self.bytes)?, name, false, spent).map(|lines| lines.grid)
    }

    /// Those of each of `sheets`, with what their formulas add up and the notes on their cells.
    pub(super) fn months(
        &self,
        sheets: &[usize],
        spent: &mut Spent,
    ) -> Result<Vec<(SheetLines, Notes)>, Refusal> {
        let mut parts = Parts::new(&self.bytes, spent)?;
        let mut library = library(&self.bytes)?;
        let read = |sheet: &usize| {
            let name = self.sheets.get(*sheet).ok_or(Refusal::NoRows)?;
            parts.count(name, spent)?;
            let lines = lines(&mut library, name, true, spent)?;
            Ok((lines, parts.notes(name, spent)?))
        };
        sheets.iter().map(read).collect()
    }
}

type Library<'a> = Xlsx<Cursor<&'a [u8]>>;

fn library(bytes: &[u8]) -> Result<Library<'_>, Refusal> {
    Xlsx::new(Cursor::new(bytes)).map_err(|_| Refusal::Damaged)
}

/// Only a workbook's months have a use for their formulas.
fn lines(
    library: &mut Library,
    sheet: &str,
    keeps_formulas: bool,
    spent: &mut Spent,
) -> Result<SheetLines, Refusal> {
    let mut grid = Builder::new(spent);
    let mut formulas = Formulas::default();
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
        let line = row.saturating_add(1);
        let is_kept = grid.add(line, column, cell)?;
        if keeps_formulas {
            let formula = read.formula.as_ref();
            let written = formula.map_or("", text);
            grid.count_text(written)?;
            check_length(written)?;
            if is_kept {
                formulas.set(line, column, formula);
            }
        }
    }
    Ok(SheetLines {
        grid: grid.finish(),
        formulas,
    })
}
