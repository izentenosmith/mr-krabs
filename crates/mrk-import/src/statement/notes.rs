//! The notes on the cells of an XLSX's sheets, which the library doesn't read. The parts were
//! checked when the file was opened: they are whole and have no `<!DOCTYPE`.

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor};

use quick_xml::Reader as XmlReader;
use quick_xml::escape::{resolve_xml_entity, unescape};
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::grid::MAX_CELL_CHARS;
use super::package::{Archive, each_tag, looked_up, roots};
use super::{MAX_NOTE, MAX_NOTES, MAX_UNPACKED_BYTES, Refusal, Spent};

/// How the kind of relationship to a sheet's notes ends.
const NOTES: &str = "/comments";
/// The library takes a sheet from a relationship of any kind.
const ANY: &str = "";

/// By line, from 1, and column, from 0. `None` for a blank one.
pub(super) type Notes = HashMap<(u32, u32), Option<String>>;

/// The notes of each of the sheets called `names`.
pub(super) fn read(
    bytes: &[u8],
    names: &[&String],
    spent: &mut Spent,
) -> Result<Vec<Notes>, Refusal> {
    let mut parts = Parts::new(bytes)?;
    let sheets = parts.sheets()?;
    let read = |name: &&String| {
        let sheet = sheets.get(*name).ok_or(Refusal::Damaged)?;
        let mut notes = Notes::new();
        let mut targets = parts.related(sheet, NOTES)?;
        if let Some((_, target)) = targets.next() {
            parts.notes(&target, &mut notes, spent)?;
        }
        // A sheet has one part of them, and each more would be gone through whole.
        if targets.next().is_some() {
            return Err(Refusal::Damaged);
        }
        Ok(notes)
    };
    names.iter().map(read).collect()
}

/// The parts of the file, each by its name as the library compares it.
struct Parts<'a> {
    archive: Archive<'a>,
    places: HashMap<Vec<u8>, usize>,
    workbook: String,
}

impl<'a> Parts<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, Refusal> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Refusal::Damaged)?;
        let mut names = Vec::new();
        for index in 0..archive.len() {
            let part = archive.by_index_raw(index).map_err(|_| Refusal::Damaged)?;
            names.push(looked_up(part.name_raw()));
        }
        let roots = roots(&mut archive, names.iter())?;
        let workbook = roots
            .names
            .first()
            .map(|name| String::from_utf8_lossy(name));
        let workbook = workbook.map_or_else(|| "xl/workbook.xml".to_owned(), Into::into);
        let places = names
            .into_iter()
            .enumerate()
            .map(|(index, name)| (name, index));
        Ok(Self {
            archive,
            places: places.collect(),
            workbook,
        })
    }

    fn place(&self, name: &str) -> Option<usize> {
        self.places.get(&looked_up(name.as_bytes())).copied()
    }

    /// The part of each worksheet, by the sheet's name.
    fn sheets(&mut self) -> Result<HashMap<String, String>, Refusal> {
        let workbook = self.workbook.clone();
        let targets: HashMap<String, String> = self.related(&workbook, ANY)?.collect();
        let mut sheets = HashMap::new();
        let place = self.place(&workbook).ok_or(Refusal::Damaged)?;
        each_tag(&mut self.archive, place, |tag| {
            if tag.local_name().as_ref() == "sheet" {
                let id = attribute(tag, "id")?;
                let target = id.and_then(|id| targets.get(&id));
                if let (Some(name), Some(target)) = (attribute(tag, "name")?, target) {
                    sheets.insert(name, target.clone());
                }
            }
            Ok(())
        })?;
        Ok(sheets)
    }

    /// The parts that `part` names as of a kind that ends in `kind`, each with its id. None when it names no part.
    fn related(
        &mut self,
        part: &str,
        kind: &str,
    ) -> Result<impl Iterator<Item = (String, String)> + use<>, Refusal> {
        let (folder, own) = part.rsplit_once('/').unwrap_or(("", part));
        let mut related = Vec::new();
        if let Some(place) = self.place(&resolved(folder, &format!("_rels/{own}.rels"))) {
            each_tag(&mut self.archive, place, |tag| {
                if attribute(tag, "Type")?.is_some_and(|found| found.ends_with(kind)) {
                    let id = attribute(tag, "Id")?.unwrap_or_default();
                    let target = attribute(tag, "Target")?.ok_or(Refusal::Damaged)?;
                    related.push((id, resolved(folder, &target)));
                }
                Ok(())
            })?;
        }
        Ok(related.into_iter())
    }

    fn notes(&mut self, part: &str, notes: &mut Notes, spent: &mut Spent) -> Result<(), Refusal> {
        let place = self.place(part).ok_or(Refusal::Damaged)?;
        let part = (self.archive.by_index(place)).map_err(|_| Refusal::Damaged)?;
        let mut xml = XmlReader::from_reader(BufReader::new(part));
        xml.config_mut().expand_empty_elements = true;
        let mut reading = Reading::default();
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match xml
                .read_event_into(&mut buffer)
                .map_err(|_| Refusal::Damaged)?
            {
                Event::Start(tag) => reading.start(&tag, spent)?,
                Event::End(_) => {
                    if let Some((at, note)) = reading.end() {
                        notes.insert(at, note);
                    }
                }
                Event::Text(text) => reading.text(&text.xml10_content(), spent)?,
                Event::CData(text) => reading.text(&text.xml10_content(), spent)?,
                Event::GeneralRef(entity) => {
                    let letter = entity.resolve_char_ref().map_err(|_| Refusal::Damaged)?;
                    match letter {
                        Some(letter) => reading.text(letter.encode_utf8(&mut [0; 4]), spent)?,
                        None => {
                            let known = resolve_xml_entity(&entity.xml10_content());
                            reading.text(known.ok_or(Refusal::Damaged)?, spent)?;
                        }
                    }
                }
                // It ends inside something.
                Event::Eof if !reading.open.is_empty() => return Err(Refusal::Damaged),
                Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }
}

/// `target` as named from `folder`. One that begins with `/` is named from the root.
fn resolved(folder: &str, target: &str) -> String {
    let target = target.replace('\\', "/");
    let mut path: Vec<&str> = match target.starts_with('/') {
        true => Vec::new(),
        false => folder.split('/').collect(),
    };
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => drop(path.pop()),
            step => path.push(step),
        }
    }
    path.retain(|step| !step.is_empty());
    path.join("/")
}

/// By its name without its prefix: `r:id` is `id`.
fn attribute(tag: &BytesStart, name: &str) -> Result<Option<String>, Refusal> {
    for attribute in tag.attributes().with_checks(false) {
        let attribute = attribute.map_err(|_| Refusal::Damaged)?;
        if attribute.key.local_name().as_ref() == name {
            let value = unescape(&attribute.value).map_err(|_| Refusal::Damaged)?;
            return Ok(Some(value.into_owned()));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Author,
    Note,
    Text,
    /// How a piece of the text is pronounced.
    Phonetic,
    Other,
}

/// A part of notes, up to where it was read.
#[derive(Default)]
struct Reading {
    open: Vec<Tag>,
    authors: HashSet<String>,
    author: String,
    /// The note that is open: its cell, its text and how many characters it has.
    at: (u32, u32),
    note: String,
    letters: usize,
}

impl Reading {
    fn start(&mut self, tag: &BytesStart, spent: &mut Spent) -> Result<(), Refusal> {
        let kind = match tag.local_name().as_ref() {
            "author" => Tag::Author,
            "comment" => Tag::Note,
            "t" => Tag::Text,
            "rPh" => Tag::Phonetic,
            _ => Tag::Other,
        };
        if kind == Tag::Note {
            spent.notes += 1;
            if spent.notes > MAX_NOTES {
                return Err(Refusal::TooManyRows);
            }
            let cell = attribute(tag, "ref")?;
            self.at = cell.and_then(|cell| place(&cell)).ok_or(Refusal::Damaged)?;
            self.letters = 0;
        }
        self.open.push(kind);
        Ok(())
    }

    fn text(&mut self, text: &str, spent: &mut Spent) -> Result<(), Refusal> {
        let is_said = self.open.last() == Some(&Tag::Text)
            && self.open.contains(&Tag::Note)
            && !self.open.contains(&Tag::Phonetic);
        let is_author = self.open.last() == Some(&Tag::Author);
        if !is_said && !is_author {
            return Ok(());
        }
        spent.text_bytes += text.len() as u64;
        if spent.text_bytes > MAX_UNPACKED_BYTES {
            return Err(Refusal::TooLargeUnpacked);
        }
        if is_author {
            self.author.push_str(text);
            return Ok(());
        }
        self.letters += text.chars().count();
        if self.letters > MAX_CELL_CHARS {
            return Err(Refusal::NotATable);
        }
        self.note.push_str(text);
        Ok(())
    }

    /// The note that ends here, if one does.
    fn end(&mut self) -> Option<((u32, u32), Option<String>)> {
        match self.open.pop()? {
            Tag::Author => {
                let author = std::mem::take(&mut self.author);
                self.authors.insert(author.trim().to_owned());
                None
            }
            Tag::Note => {
                let note = std::mem::take(&mut self.note);
                let said = without_author(&note, &self.authors);
                let kept: String = said.trim().chars().take(MAX_NOTE).collect();
                Some((self.at, Some(kept).filter(|kept| !kept.is_empty())))
            }
            _ => None,
        }
    }
}

/// A spreadsheet begins a note with a line that says who writes it.
fn without_author<'a>(note: &'a str, authors: &HashSet<String>) -> &'a str {
    let (first, rest) = note.split_once('\n').unwrap_or((note, ""));
    let author = first.trim().strip_suffix(':');
    match author.is_some_and(|author| authors.contains(author.trim())) {
        true => rest,
        false => note,
    }
}

/// `C3`: its line, from 1, and its column, from 0.
fn place(cell: &str) -> Option<(u32, u32)> {
    let digits = cell.find(|c: char| c.is_ascii_digit())?;
    let (letters, line) = cell.split_at(digits);
    if !(1..=3).contains(&letters.len()) || !line.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let column = letters.bytes().try_fold(0_u32, |column, letter| {
        let letter = letter.to_ascii_uppercase();
        let place = letter.is_ascii_uppercase().then(|| letter - b'A')?;
        Some(column * 26 + u32::from(place) + 1)
    })?;
    Some((line.parse().ok()?, column - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_named_from_its_folder_or_from_the_root() {
        let sheets = "xl/worksheets";
        for target in ["../comments1.xml", "/xl/comments1.xml", "..\\comments1.xml"] {
            assert_eq!(resolved(sheets, target), "xl/comments1.xml", "{target}");
        }
        assert_eq!(resolved(sheets, "./a/b.xml"), "xl/worksheets/a/b.xml");
        assert_eq!(resolved("", "_rels/a.rels"), "_rels/a.rels");
        assert_eq!(resolved("xl", "../../../a.xml"), "a.xml");
    }

    #[test]
    fn a_cell_s_place() {
        assert_eq!(place("A1"), Some((1, 0)));
        assert_eq!(place("af12"), Some((12, 31)));
        assert_eq!(place("XFD1048576"), Some((1_048_576, 16_383)));
        for cell in ["", "A", "7", "ABCD1", "A1:B2", "$A$1", "ñ1", "A99999999999"] {
            assert_eq!(place(cell), None, "{cell}");
        }
    }
}
