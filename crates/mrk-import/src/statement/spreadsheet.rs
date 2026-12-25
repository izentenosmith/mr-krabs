//! What an XLSX and an `.xls` have in common.

use std::io::Cursor;

use calamine::{ExcelDateTime, Sheet, SheetType};
use cfb::CompoundFile;
use mrk_domain::recurring::Date;

use super::grid::{Cell, Grid};
use super::{MAX_UNPACKED_BYTES, Refusal, suggest};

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
    /// The one that [`first_table`] chose.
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

/// Bytes that may be gone through to choose a sheet. Many can be the same large part.
pub(super) const MOST_SEARCHED: u64 = 2 * MAX_UNPACKED_BYTES;

/// The first sheet that seems to have movements; without one, the first with a date, or else with
/// anything. One that is refused is passed over, unless no other has a date. `lines` gives `None`
/// to end the search.
pub(super) fn first_table(
    sheets: usize,
    mut lines: impl FnMut(usize) -> Result<Option<Grid>, Refusal>,
) -> Result<(usize, Grid), Refusal> {
    let mut best = (0, Grid::default());
    let mut found = Found::Nothing;
    let mut refused = None;
    for index in 0..sheets {
        let grid = match lines(index) {
            Ok(Some(grid)) => grid,
            Ok(None) => break,
            Err(reason) => {
                refused.get_or_insert(reason);
                continue;
            }
        };
        let has = match suggest::columns(&grid) {
            None => Found::Nothing,
            Some(columns) if columns.complete().is_some() => return Ok((index, grid)),
            Some(columns) if columns.date.is_some() => Found::Date,
            Some(_) => Found::Something,
        };
        if has > found {
            (best, found) = ((index, grid), has);
        }
    }
    match refused {
        Some(reason) if found < Found::Date => Err(reason),
        _ => Ok(best),
    }
}

#[derive(PartialEq, PartialOrd)]
enum Found {
    Nothing,
    Something,
    Date,
}

/// Charts and macros aren't lists of cells.
pub(super) fn worksheets(sheets: &[Sheet]) -> Vec<String> {
    let cells = sheets.iter().filter(|s| s.typ == SheetType::WorkSheet);
    cells.map(|s| s.name.clone()).collect()
}

/// A number shown as a date. One that is no date, a time alone, or a length of time, stays a
/// number: a formula over an empty cell gives 0, which would be the last day of 1899.
pub(super) fn date(moment: &ExcelDateTime) -> Cell {
    let (year, month, day, ..) = moment.to_ymd_hms_milli();
    let date = Date::new(year.into(), month.into(), day.into());
    let number = moment.to_string();
    match date.filter(|_| moment.is_datetime() && !number.starts_with(['0', '-'])) {
        Some(date) => Cell::Date(date),
        None => Cell::Number(number.into()),
    }
}
