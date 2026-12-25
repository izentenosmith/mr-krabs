//! XLSX: a zip of XML parts, checked whole before the library reads any.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Cursor, Read};

use calamine::{DataRef, Reader, Xlsx};
use quick_xml::Reader as XmlReader;
use quick_xml::escape::unescape;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::grid::{Builder, Cell, Grid};
use super::spreadsheet::{Opened, container, date, is_zip, worksheets};
use super::{
    DateFormat, MAX_OTHER_BYTES, MAX_SHARED_TEXTS, MAX_STYLE_BYTES, MAX_UNPACKED_BYTES, Refusal,
    Spent, cells,
};

const SHARED_TEXTS: &[u8] = b"sharedstrings.xml";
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
/// back the size of the largest. Then counts what the library will keep of the others.
fn check(bytes: &[u8], spent: &mut Spent) -> Result<u64, Refusal> {
    let damaged = |_| Refusal::Damaged;
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?;
    let mut buffer = vec![0; BUFFER];
    let mut largest = 0;
    let mut parts = Vec::new();
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).map_err(damaged)?;
        let name = looked_up(part.name_raw());
        let is_xml = name.ends_with(b".xml") || name.ends_with(b".rels");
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
        parts.push((name, size));
    }

    // Before too, so that the targets are not too many to keep.
    let mut roots = Roots::default();
    check_others(&parts, &roots)?;
    for (index, (name, _)) in parts.iter().enumerate() {
        if name == b"_rels/.rels" {
            let part = archive.by_index(index).map_err(damaged)?;
            roots.read(BufReader::new(part))?;
        }
        if name.ends_with(b"styles.xml") {
            let part = archive.by_index(index).map_err(damaged)?;
            count_styles(BufReader::new(part), spent)?;
        }
        if name.ends_with(SHARED_TEXTS) {
            let part = archive.by_index(index).map_err(damaged)?;
            count_shared_texts(BufReader::new(part), spent)?;
        }
    }
    check_others(&parts, &roots)?;
    Ok(largest)
}

/// The sheets aren't kept by the library, and the shared texts take little more than their size.
/// The rest takes many times its own.
fn check_others(parts: &[(Vec<u8>, u64)], roots: &Roots) -> Result<(), Refusal> {
    let others = parts.iter().filter(|(name, _)| {
        let is_sheet = name.windows(11).any(|w| w == b"worksheets/")
            && !name.ends_with(b".rels")
            && !roots.folders.contains(folder(name));
        let is_texts = name.ends_with(SHARED_TEXTS) && !roots.names.contains(name);
        !is_sheet && !is_texts
    });
    if others.map(|(_, size)| size).sum::<u64>() > MAX_OTHER_BYTES {
        return Err(Refusal::NotATable);
    }
    Ok(())
}

/// A part's name as the library compares it.
fn looked_up(name: &[u8]) -> Vec<u8> {
    let name = name.to_ascii_lowercase().into_iter();
    name.map(|b| if b == b'\\' { b'/' } else { b }).collect()
}

fn folder(name: &[u8]) -> &[u8] {
    let end = name.iter().rposition(|b| *b == b'/');
    end.map_or(&[], |end| &name[..end])
}

fn xml_reader<R: BufRead>(part: R) -> XmlReader<R> {
    let mut xml = XmlReader::from_reader(part);
    // As the library sets it.
    let config = xml.config_mut();
    config.check_end_names = false;
    config.expand_empty_elements = true;
    xml
}

/// The parts that the file names first, its workbook among them. It may give it any name, but no
/// sheet is beside it.
#[derive(Default)]
struct Roots {
    names: BTreeSet<Vec<u8>>,
    folders: BTreeSet<Vec<u8>>,
}

impl Roots {
    fn read(&mut self, part: impl BufRead) -> Result<(), Refusal> {
        let mut xml = xml_reader(part);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match xml.read_event_into(&mut buffer) {
                Ok(Event::Start(tag)) => {
                    for attribute in tag.attributes().with_checks(false) {
                        let attribute = attribute.map_err(|_| Refusal::Damaged)?;
                        if attribute.key.as_ref() == "Target" {
                            self.add(&attribute.value)?;
                        }
                    }
                }
                Ok(Event::Eof) => return Ok(()),
                Ok(_) => {}
                Err(_) => return Err(Refusal::Damaged),
            }
        }
    }

    fn add(&mut self, target: &str) -> Result<(), Refusal> {
        let target = unescape(target).map_err(|_| Refusal::Damaged)?;
        let name = looked_up(target.strip_prefix('/').unwrap_or(&target).as_bytes());
        self.folders.insert(folder(&name).to_vec());
        self.names.insert(name);
        Ok(())
    }
}

/// The library builds each `<xf>` a style of its own, with a copy of a font's name and of a number
/// format's code. Both come from attributes, so neither is longer than the longest tag before it.
fn count_styles(part: impl BufRead, spent: &mut Spent) -> Result<(), Refusal> {
    const STYLE: u64 = 300;
    let mut xml = xml_reader(part);
    let mut buffer = Vec::new();
    // The first tag holds the namespaces and no name to copy.
    let mut longest = None;
    loop {
        buffer.clear();
        match xml.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) => {
                if tag.local_name().as_ref() == "xf" {
                    spent.style_bytes += STYLE + 2 * longest.unwrap_or(0);
                    if spent.style_bytes > MAX_STYLE_BYTES {
                        return Err(Refusal::NotATable);
                    }
                }
                longest = Some(longest.map_or(0, |longest: u64| longest.max(tag.len() as u64)));
            }
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err(Refusal::Damaged),
        }
    }
}

/// The library keeps one for each `<si>`, even an empty one.
fn count_shared_texts(part: impl BufRead, spent: &mut Spent) -> Result<(), Refusal> {
    let mut xml = xml_reader(part);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match xml.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) if tag.local_name().as_ref() == "si" => {
                spent.shared_texts += 1;
                if spent.shared_texts > MAX_SHARED_TEXTS {
                    return Err(Refusal::NotATable);
                }
            }
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err(Refusal::Damaged),
        }
    }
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
