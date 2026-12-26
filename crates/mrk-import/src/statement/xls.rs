//! `.xls` (BIFF8, Excel 97 to 2003): a list of binary records inside a container (DEC-531).
//!
//! The library reads every sheet at once, copies a shared text for each cell that has it, and
//! writes out every formula, so a small file could take many GB. It is given a copy instead,
//! with one sheet, no formulas' text, no names, and each shared text used once. The cells of the
//! copy are packed one after the other, so that two far apart don't make a huge table.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use calamine::{Data, Reader, Xls};
use cfb::CompoundFile;

use super::grid::{Builder, Cell, Grid};
use super::spreadsheet::{Opened, container, date, first_table, worksheets};
use super::{MAX_MOVED_BYTES, MAX_SEARCHED_BYTES, Refusal, Spent};

/// Kinds of record (MS-XLS 2.3).
mod kind {
    pub(super) const START: u16 = 0x0809;
    pub(super) const END: u16 = 0x000A;
    pub(super) const CONTINUE: u16 = 0x003C;

    pub(super) const PASSWORD: u16 = 0x002F;
    pub(super) const DATES_FROM_1904: u16 = 0x0022;
    pub(super) const NUMBER_FORMAT: u16 = 0x041E;
    pub(super) const CELL_FORMAT: u16 = 0x00E0;
    pub(super) const SHEET: u16 = 0x0085;
    pub(super) const SHARED_TEXTS: u16 = 0x00FC;

    pub(super) const NUMBER: u16 = 0x0203;
    pub(super) const SMALL_NUMBER: u16 = 0x027E;
    pub(super) const SMALL_NUMBERS: u16 = 0x00BD;
    pub(super) const TEXT: u16 = 0x0204;
    pub(super) const TEXT_IN_PARTS: u16 = 0x00D6;
    pub(super) const SHARED_TEXT: u16 = 0x00FD;
    pub(super) const TRUE_OR_ERROR: u16 = 0x0205;
    pub(super) const FORMULA: u16 = 0x0006;
    pub(super) const FORMULA_TEXT: u16 = 0x0207;
    /// Follow a formula, before its text: a formula that many cells share, and a data table.
    pub(super) const OF_A_FORMULA: [u16; 3] = [0x04BC, 0x0221, 0x0236];
    pub(super) const MERGED: u16 = 0x00E5;
}

const BIFF8: u16 = 0x0600;
/// Excel 5 and 95.
const BIFF5: u16 = 0x0500;
/// How a file of Excel 2, 3 or 4 starts: its records had no container.
const BEFORE_CONTAINERS: [&[u8]; 3] = [b"\x09\x00", b"\x09\x02", b"\x09\x04"];
/// Pieces after the first of one record. A whole file has 1,300 full ones; the library takes each
/// one out from the front of a list, so the time grows with their square.
const MOST_PIECES: u32 = 10_000;
/// The columns of the copy.
const COLUMNS: u32 = 256;

pub(super) struct Book {
    records: Vec<u8>,
    /// What the copy keeps of the start: formats and shared texts.
    start: Vec<u8>,
    /// What joining the records of the start moves, each time the library opens a copy.
    moved: u64,
    sheets: Vec<Listed>,
}

/// A worksheet in the list at the start.
struct Listed {
    /// Where its records are.
    at: usize,
    /// Its record in the list, whole.
    record: Vec<u8>,
}

pub(super) fn open(bytes: Vec<u8>, spent: &mut Spent) -> Result<Opened<Book>, Refusal> {
    let book = Book::new(&stream(&bytes)?)?;
    drop(bytes);
    if book.sheets.is_empty() {
        return Err(Refusal::Damaged);
    }
    let mut sheets = Vec::new();
    let (first, grid) = first_table(book.sheets.len(), |index| {
        // The first one is always tried, and says why if it can't be.
        let is_too_long = index > 0 && spent.moved_bytes + book.moved > MAX_MOVED_BYTES;
        if spent.searched_bytes > MAX_SEARCHED_BYTES || is_too_long {
            return Ok(None);
        }
        // Without cells the library isn't called, but its names are needed once.
        let (walked, has_cells) = book.walk(index);
        spent.searched_bytes += walked;
        if !has_cells? && !sheets.is_empty() {
            return Ok(Some(Grid::default()));
        }
        spent.searched_bytes += book.records.len() as u64;
        let (names, grid) = book.lines(index, spent)?;
        sheets = names;
        Ok(Some(grid))
    })?;
    Ok(Opened {
        book,
        sheets,
        first,
        grid,
    })
}

/// The workbook's records.
fn stream(bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    if BEFORE_CONTAINERS.iter().any(|b| bytes.starts_with(b)) {
        return Err(Refusal::OldExcel);
    }
    let mut container = container(bytes)?.ok_or(Refusal::TypeMismatch)?;
    // The second is the name before Excel 97, which some programs still use.
    let name = ["Workbook", "Book"]
        .into_iter()
        .find(|name| container.is_stream(name))
        .ok_or(Refusal::TypeMismatch)?;
    let mut stream = container.open_stream(name).map_err(|_| Refusal::Damaged)?;
    // No stream is longer than its file, whatever it says.
    let size = usize::try_from(stream.len()).map_err(|_| Refusal::Damaged)?;
    if size > bytes.len() {
        return Err(Refusal::Damaged);
    }
    let mut records = Vec::with_capacity(size);
    stream
        .read_to_end(&mut records)
        .map_err(|_| Refusal::Damaged)?;
    if records.len() == size {
        Ok(records)
    } else {
        Err(Refusal::Damaged)
    }
}

#[derive(Clone, Copy)]
struct Record<'a> {
    kind: u16,
    data: &'a [u8],
    /// With its head, and the records that continue it.
    whole: &'a [u8],
    /// Bytes that the library moves to join it with them: it takes each one out from the front of
    /// a list.
    moved: u64,
}

/// Walks the records from one place on. One that is cut ends it with an error.
struct Records<'a>(&'a [u8]);

impl<'a> Records<'a> {
    fn next(&mut self) -> Result<Record<'a>, Refusal> {
        let from = self.0;
        let (kind, data) = self.one()?;
        let mut pieces: u32 = 0;
        while u16_at(self.0, 0) == Some(kind::CONTINUE) {
            self.one()?;
            pieces += 1;
            if pieces > MOST_PIECES {
                return Err(Refusal::NotATable);
            }
        }
        Ok(Record {
            kind,
            data,
            whole: &from[..from.len() - self.0.len()],
            moved: u64::from(pieces).pow(2) * 8,
        })
    }

    fn one(&mut self) -> Result<(u16, &'a [u8]), Refusal> {
        let head = u16_at(self.0, 0).zip(u16_at(self.0, 2));
        let (kind, size) = head.ok_or(Refusal::Damaged)?;
        let end = 4 + usize::from(size);
        let data = self.0.get(4..end).ok_or(Refusal::Damaged)?;
        self.0 = &self.0[end..];
        Ok((kind, data))
    }

    fn start_sheet(&mut self) -> Result<(), Refusal> {
        match self.next()?.kind {
            kind::START => Ok(()),
            _ => Err(Refusal::Damaged),
        }
    }

    /// Whether a sheet that starts here has some cell; it stops at the first one.
    fn has_cells(&mut self) -> Result<bool, Refusal> {
        self.start_sheet()?;
        while let Some(record) = self.next_in_sheet()? {
            if is_cell(record.kind) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The next record of a sheet, without the charts inside it; `None` at its end.
    fn next_in_sheet(&mut self) -> Result<Option<Record<'a>>, Refusal> {
        let mut inside = 0;
        loop {
            let record = self.next()?;
            match record.kind {
                kind::START => inside += 1,
                kind::END if inside == 0 => return Ok(None),
                kind::END => inside -= 1,
                _ if inside == 0 => return Ok(Some(record)),
                _ => {}
            }
        }
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn push(records: &mut Vec<u8>, kind: u16, pieces: &[&[u8]]) -> Result<(), Refusal> {
    let size: usize = pieces.iter().map(|p| p.len()).sum();
    let size = u16::try_from(size).map_err(|_| Refusal::Damaged)?;
    records.extend(kind.to_le_bytes());
    records.extend(size.to_le_bytes());
    for piece in pieces {
        records.extend(*piece);
    }
    Ok(())
}

fn push_sheet_start(records: &mut Vec<u8>) -> Result<(), Refusal> {
    push(records, kind::START, &[&BIFF8.to_le_bytes(), &[0x10, 0]])
}

impl Book {
    fn new(records: &[u8]) -> Result<Self, Refusal> {
        let mut walk = Records(records);
        let beginning = walk.next()?;
        match (beginning.kind, u16_at(beginning.data, 0)) {
            (kind::START, Some(BIFF8)) => {}
            (kind::START, Some(BIFF5)) => return Err(Refusal::OldExcel),
            _ => return Err(Refusal::Damaged),
        }
        let mut start = beginning.whole.to_vec();
        let mut moved = beginning.moved;
        let mut sheets = Vec::new();
        loop {
            let record = walk.next()?;
            match record.kind {
                kind::END => break,
                kind::PASSWORD => return Err(Refusal::Password),
                kind::DATES_FROM_1904
                | kind::NUMBER_FORMAT
                | kind::CELL_FORMAT
                | kind::SHARED_TEXTS => {
                    start.extend(record.whole);
                    moved += record.moved;
                }
                kind::SHEET => {
                    let at = u32_at(record.data, 0).ok_or(Refusal::Damaged)?;
                    // The sixth byte tells worksheets from charts and macros.
                    if record.data.get(5) == Some(&0) {
                        moved += record.moved;
                        sheets.push(Listed {
                            at: usize::try_from(at).map_err(|_| Refusal::Damaged)?,
                            record: record.whole.to_vec(),
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            records: records.to_vec(),
            start,
            moved,
            sheets,
        })
    }

    /// The records of a sheet, after its first one.
    fn sheet(&self, sheet: &Listed) -> Result<Records<'_>, Refusal> {
        let mut walk = Records(self.records.get(sheet.at..).ok_or(Refusal::Damaged)?);
        walk.start_sheet()?;
        Ok(walk)
    }

    /// Bytes gone through to know whether a sheet has cells: up to the first one, to its end, or to
    /// where it is cut.
    fn walk(&self, sheet: usize) -> (u64, Result<bool, Refusal>) {
        let at = self.sheets.get(sheet).map(|s| s.at);
        let Some(records) = at.and_then(|at| self.records.get(at..)) else {
            return (0, Err(Refusal::Damaged));
        };
        let mut walk = Records(records);
        let has_cells = walk.has_cells();
        ((records.len() - walk.0.len()) as u64, has_cells)
    }

    /// The names of all the sheets, and the lines of one.
    pub(super) fn lines(
        &self,
        sheet: usize,
        spent: &mut Spent,
    ) -> Result<(Vec<String>, Grid), Refusal> {
        spent.moved_bytes += self.moved;
        if spent.moved_bytes > MAX_MOVED_BYTES {
            return Err(Refusal::NotATable);
        }
        let chosen = self.sheets.get(sheet).ok_or(Refusal::Damaged)?;
        let copy = Copy::new(self.sheet(chosen)?)?;
        let records = self.with_sheet(sheet, &copy.records)?;
        spent.unpacked_bytes += records.len() as u64;
        let mut library = library(&records)?;
        let sheets = worksheets(library.sheets_metadata());
        let name = sheets.get(sheet).ok_or(Refusal::Damaged)?;
        let read = library
            .worksheet_range(name)
            .map_err(|_| Refusal::Damaged)?;

        let mut grid = Builder::new(spent);
        for place in copy.places {
            let cell = match place.holds {
                Holds::NoResult => Cell::NoResult,
                Holds::Cell(index) => {
                    let at = (index / COLUMNS, index % COLUMNS);
                    match read.get_value(at).ok_or(Refusal::Damaged)? {
                        // The copy has no empty cells: this one points at nothing.
                        Data::Empty => return Err(Refusal::Damaged),
                        Data::Error(_) => Cell::NoResult,
                        Data::String(text) | Data::DurationIso(text) | Data::DateTimeIso(text) => {
                            // Told apart before copying it, as each use counts.
                            Cell::Text(text.as_str().into())
                        }
                        Data::Int(number) => Cell::Number(number.to_string().into()),
                        Data::Float(number) => Cell::Number(number.to_string().into()),
                        Data::Bool(value) => Cell::Text(value.to_string().into()),
                        Data::DateTime(moment) => date(moment),
                    }
                }
            };
            grid.add(u32::from(place.row) + 1, place.column, cell)?;
        }
        Ok((sheets, grid.finish()))
    }

    /// The start, the list of sheets, and the records of one of them; the others are empty.
    fn with_sheet(&self, chosen: usize, sheet: &[u8]) -> Result<Vec<u8>, Refusal> {
        let place = |at: usize| u32::try_from(at).map_err(|_| Refusal::Damaged);
        let mut records = self.start.clone();
        let listed: usize = self.sheets.iter().map(|s| s.record.len()).sum();
        let empty = records.len() + listed + 4;
        let mut nothing = Vec::new();
        push_sheet_start(&mut nothing)?;
        push(&mut nothing, kind::END, &[])?;
        for (index, listed) in self.sheets.iter().enumerate() {
            let at = if index == chosen {
                empty + nothing.len()
            } else {
                empty
            };
            let from = records.len() + 4;
            records.extend(&listed.record);
            records[from..from + 4].copy_from_slice(&place(at)?.to_le_bytes());
        }
        push(&mut records, kind::END, &[])?;
        records.extend(nothing);
        records.extend(sheet);
        Ok(records)
    }
}

fn library(records: &[u8]) -> Result<Xls<Cursor<Vec<u8>>>, Refusal> {
    let damaged = |_| Refusal::Damaged;
    let mut container = CompoundFile::create(Cursor::new(Vec::new())).map_err(damaged)?;
    let mut stream = container.create_stream("Workbook").map_err(damaged)?;
    stream.write_all(records).map_err(damaged)?;
    stream.flush().map_err(damaged)?;
    drop(stream);
    let mut file = container.into_inner();
    file.set_position(0);
    Xls::new(file).map_err(|_| Refusal::Damaged)
}

fn is_cell(kind: u16) -> bool {
    [
        kind::NUMBER,
        kind::SMALL_NUMBER,
        kind::SMALL_NUMBERS,
        kind::TEXT,
        kind::TEXT_IN_PARTS,
        kind::SHARED_TEXT,
        kind::TRUE_OR_ERROR,
        kind::FORMULA,
    ]
    .contains(&kind)
}

/// Where a cell of the file is, and what it holds.
struct Place {
    row: u16,
    /// Of several numbers in one record, some may be past the last column there is.
    column: u32,
    holds: Holds,
}

#[derive(Clone, Copy)]
enum Holds {
    /// The cell of the copy with this number, row by row.
    Cell(u32),
    NoResult,
}

/// The records of one sheet for the library, and where its cells were.
#[derive(Default)]
struct Copy {
    records: Vec<u8>,
    cells: u32,
    places: Vec<Place>,
    shared: HashMap<u32, u32>,
}

impl Copy {
    fn new(mut walk: Records) -> Result<Self, Refusal> {
        let mut copy = Self::default();
        push_sheet_start(&mut copy.records)?;
        while let Some(record) = walk.next_in_sheet()? {
            copy.take(record, &mut walk)?;
        }
        push(&mut copy.records, kind::END, &[])?;
        Ok(copy)
    }

    fn take(&mut self, record: Record, walk: &mut Records) -> Result<(), Refusal> {
        let Record { kind, data, .. } = record;
        if kind == kind::MERGED {
            return push(&mut self.records, kind, &[data]);
        }
        if !is_cell(kind) {
            return Ok(());
        }
        let place = u16_at(data, 0).zip(u16_at(data, 2));
        let (row, column) = place.ok_or(Refusal::Damaged)?;
        let column = u32::from(column);
        let content = data.get(4..).ok_or(Refusal::Damaged)?;
        let holds = match kind {
            // From one column on, each with its format; the last column at the end.
            kind::SMALL_NUMBERS => {
                let numbers = content.len().checked_sub(2).ok_or(Refusal::Damaged)?;
                for (column, number) in (column..).zip(content[..numbers].as_chunks::<6>().0) {
                    let holds = self.cell(kind::SMALL_NUMBER, &[number])?;
                    self.places.push(Place { row, column, holds });
                }
                return Ok(());
            }
            kind::SHARED_TEXT => {
                let index = u32_at(content, 2).ok_or(Refusal::Damaged)?;
                match self.shared.get(&index) {
                    Some(cell) => Holds::Cell(*cell),
                    None => {
                        let cell = self.cells;
                        self.shared.insert(index, cell);
                        self.cell(kind, &[content])?
                    }
                }
            }
            kind::TEXT | kind::TEXT_IN_PARTS => {
                let (format, text) = content.split_at_checked(2).ok_or(Refusal::Damaged)?;
                let length = true_length(text)?.to_le_bytes();
                self.cell(kind::TEXT, &[format, &length, &text[2..]])?
            }
            kind::FORMULA => self.formula(content, walk)?,
            _ => self.cell(kind, &[content])?,
        };
        self.places.push(Place { row, column, holds });
        Ok(())
    }

    /// Its saved result, which for a text is in a record after it.
    fn formula(&mut self, content: &[u8], walk: &mut Records) -> Result<Holds, Refusal> {
        let result = content.get(2..10).ok_or(Refusal::Damaged)?;
        let is_text = result[0] == 0 && result[6..] == [0xFF, 0xFF];
        if !is_text {
            // Its format and result, and a formula of no length.
            return self.cell(kind::FORMULA, &[&content[..10], &[0; 8]]);
        }
        loop {
            let mut ahead = Records(walk.0);
            let next = ahead.next()?;
            if kind::OF_A_FORMULA.contains(&next.kind) {
                *walk = ahead;
            } else if next.kind == kind::FORMULA_TEXT {
                *walk = ahead;
                let length = true_length(next.data)?.to_le_bytes();
                let text = next.data.get(2..).ok_or(Refusal::Damaged)?;
                return self.cell(kind::TEXT, &[&content[..2], &length, text]);
            } else {
                return Ok(Holds::NoResult);
            }
        }
    }

    fn cell(&mut self, kind: u16, content: &[&[u8]]) -> Result<Holds, Refusal> {
        let index = self.cells;
        let part = |n: u32| u16::try_from(n).map_err(|_| Refusal::Damaged);
        let row = part(index / COLUMNS)?.to_le_bytes();
        let column = part(index % COLUMNS)?.to_le_bytes();
        let pieces = [&[&row[..], &column[..]], content].concat();
        push(&mut self.records, kind, &pieces)?;
        self.cells += 1;
        Ok(Holds::Cell(index))
    }
}

/// The letters a text says it has, or those that are there: the library makes room for as many as
/// it says. After the count, a mark tells one byte a letter from two.
fn true_length(text: &[u8]) -> Result<u16, Refusal> {
    let said = u16_at(text, 0).ok_or(Refusal::Damaged)?;
    let Some((mark, letters)) = text[2..].split_first() else {
        return Ok(0);
    };
    let there = letters.len() / if mark & 1 == 0 { 1 } else { 2 };
    Ok(u16::try_from(there).unwrap_or(u16::MAX).min(said))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(cells: &[(u16, &[&[u8]])]) -> Copy {
        let mut records = Vec::new();
        for (kind, pieces) in cells {
            push(&mut records, *kind, pieces).unwrap();
        }
        push(&mut records, kind::END, &[]).unwrap();
        Copy::new(Records(&records)).unwrap()
    }

    #[test]
    fn a_shared_text_is_given_to_the_library_once() {
        let cell = |row: u8, text: u8| [row, 0, 0, 0, 0, 0, text, 0, 0, 0];
        let cells: Vec<[u8; 10]> = (0..100).map(|row| cell(row, row % 2)).collect();
        let pieces: Vec<[&[u8]; 1]> = cells.iter().map(|c| [&c[..]]).collect();
        let records: Vec<_> = pieces.iter().map(|p| (kind::SHARED_TEXT, &p[..])).collect();
        let copy = copy(&records);
        assert_eq!((copy.places.len(), copy.cells), (100, 2));
    }

    /// A record holds 8,224 bytes, and a longer text goes on in the next one, which is left out.
    #[test]
    fn a_text_longer_than_its_record_keeps_what_the_record_holds() {
        const HELD: usize = 8_224 - 3;
        let result = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF];
        let said = u16::try_from(HELD + 5).unwrap().to_le_bytes();
        let letters = [b'a'; HELD];
        let copy = copy(&[
            (kind::FORMULA, &[&result, &[0; 8]]),
            (kind::FORMULA_TEXT, &[&said, &[0], &letters]),
            (kind::CONTINUE, &[&[0], b"bbbbb"]),
        ]);
        let mut walk = Records(&copy.records);
        walk.next().unwrap();
        let text = walk.next().unwrap();
        assert_eq!(text.kind, kind::TEXT);
        // After its row, column and format.
        assert_eq!(u16_at(text.data, 6).map(usize::from), Some(HELD));
        assert_eq!(&text.data[9..], letters);
    }

    /// The library makes room for as many letters as a text says it has.
    #[test]
    fn a_text_has_no_more_letters_than_there_are() {
        assert_eq!(true_length(b"\xFF\xFF\x00abc"), Ok(3));
        assert_eq!(true_length(b"\xFF\xFF\x01a\x00b\x00"), Ok(2));
        assert_eq!(true_length(b"\x02\x00\x00abc"), Ok(2));
        assert_eq!(true_length(b"\x00\x00"), Ok(0));
        assert_eq!(true_length(b"\x00"), Err(Refusal::Damaged));
    }
}
