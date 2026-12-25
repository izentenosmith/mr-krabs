//! What an XLSX and an `.xls` have in common.

use std::io::Cursor;

use calamine::{ExcelDateTime, Sheet, SheetType};
use cfb::CompoundFile;
use mrk_domain::recurring::Date;

use super::Refusal;
use super::grid::{Cell, Grid};

const ZIP: &[u8] = b"PK\x03\x04";
/// The container of an `.xls`, and of any Office file with a password.
const COMPOUND: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";

pub(super) fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(ZIP)
}

pub(super) struct Opened<B> {
    pub(super) book: B,
    /// The names of its worksheets.
    pub(super) sheets: Vec<String>,
    /// The first one with something in it.
    pub(super) first: usize,
    pub(super) grid: Grid,
}

/// `None` when the file is something else.
pub(super) fn container(bytes: &[u8]) -> Result<Option<CompoundFile<Cursor<&[u8]>>>, Refusal> {
    if !bytes.starts_with(COMPOUND) {
        return Ok(None);
    }
    let container = CompoundFile::open(Cursor::new(bytes)).map_err(|_| Refusal::Damaged)?;
    if container.is_stream("EncryptionInfo") {
        return Err(Refusal::Password);
    }
    Ok(Some(container))
}

/// Charts and macros aren't lists of cells.
pub(super) fn worksheets(sheets: &[Sheet]) -> Vec<String> {
    let cells = sheets.iter().filter(|s| s.typ == SheetType::WorkSheet);
    cells.map(|s| s.name.clone()).collect()
}

/// A number shown as a date. One that is no date, or is a length of time, stays a number.
pub(super) fn date(moment: &ExcelDateTime) -> Cell {
    let (year, month, day, ..) = moment.to_ymd_hms_milli();
    let date = Date::new(year.into(), month.into(), day.into());
    match date.filter(|_| moment.is_datetime()) {
        Some(date) => Cell::Date(date),
        None => Cell::Number(moment.to_string().into()),
    }
}
