//! The notes on the cells of an XLSX's sheets, which the library doesn't read. The parts were
//! checked when the file was opened: they have their size and checksum, and no `<!DOCTYPE`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor};

use quick_xml::Reader as XmlReader;
use quick_xml::escape::{resolve_xml_entity, unescape};
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::grid::{MAX_CELL_CHARS, place};
use super::package::{Archive, each_tag, looked_up, roots};
use super::{MAX_NOTE, MAX_NOTES, MAX_SEARCHED_BYTES, MAX_UNPACKED_BYTES, Refusal, Spent};

/// By line, from 1, and column, from 0. `None` for a blank one.
pub(super) type Notes = HashMap<(u32, u32), Option<String>>;

/// How the notes of a sheet are written.
#[derive(Clone, Copy)]
struct Writing {
    /// How the kind of relationship to their part ends.
    relationship: &'static str,
    /// The tag of each one, and that of its text.
    note: &'static str,
    text: &'static str,
}

const PLAIN: Writing = Writing {
    relationship: "/comments",
    note: "comment",
    text: "t",
};
/// A modern comment and its answers. The sheet has a plain note too, with a notice for the
/// programs that can't read this.
const THREADED: Writing = Writing {
    relationship: "/threadedComment",
    note: "threadedComment",
    text: "text",
};

/// The parts of the file, each by its name as the library compares it.
pub(super) struct Parts<'a> {
    archive: Archive<'a>,
    places: HashMap<Vec<u8>, usize>,
    /// The part of each sheet, by the sheet's name.
    sheets: HashMap<String, String>,
}

impl<'a> Parts<'a> {
    pub(super) fn new(bytes: &'a [u8], spent: &mut Spent) -> Result<Self, Refusal> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Refusal::Damaged)?;
        let mut names = Vec::new();
        for index in 0..archive.len() {
            let part = archive.by_index_raw(index).map_err(|_| Refusal::Damaged)?;
            names.push(looked_up(part.name_raw()));
        }
        let roots = roots(&mut archive, names.iter())?;
        // The library would open one of them, and nothing says which.
        if roots.names.len() > 1 {
            return Err(Refusal::Damaged);
        }
        let workbook = roots.names.first();
        let workbook = workbook.map(|name| String::from_utf8_lossy(name).into_owned());
        let places = names.into_iter().enumerate();
        let mut parts = Self {
            archive,
            places: places.map(|(index, name)| (name, index)).collect(),
            sheets: HashMap::new(),
        };
        let workbook = workbook.unwrap_or_else(|| "xl/workbook.xml".to_owned());
        // The library takes the name as it is written: it must look for the same relationships.
        let relations = relations_of(&workbook);
        if !roots.names.is_empty() && !roots.relations.contains(relations.as_bytes()) {
            return Err(Refusal::Damaged);
        }
        parts.find_sheets(&workbook, spent)?;
        Ok(parts)
    }

    fn place(&self, name: &str) -> Option<usize> {
        self.places.get(&looked_up(name.as_bytes())).copied()
    }

    /// Two sheets with one name, or two targets with one id, could be either for the library.
    fn find_sheets(&mut self, workbook: &str, spent: &mut Spent) -> Result<(), Refusal> {
        let mut targets = HashMap::new();
        self.each_relationship(workbook, |relationship| {
            count_text(relationship.folder.len() + relationship.target.len(), spent)?;
            let named = relationship.target;
            let is_plain = is_plain(named.strip_prefix('/').unwrap_or(named));
            let target = (relationship.part()?, is_plain);
            match targets.insert(relationship.id.to_owned(), target) {
                Some(_) => Err(Refusal::Damaged),
                None => Ok(()),
            }
        })?;
        let place = self.place(workbook).ok_or(Refusal::Damaged)?;
        let sheets = &mut self.sheets;
        each_tag(&mut self.archive, place, |tag| {
            if tag.local_name().as_ref() != "sheet" {
                return Ok(());
            }
            let id = attribute(tag, "id")?;
            let target = id.and_then(|id| targets.get(id.as_ref()));
            if let (Some(name), Some((target, is_plain))) = (attribute(tag, "name")?, target) {
                if !is_plain {
                    return Err(Refusal::Damaged);
                }
                count_text(target.len(), spent)?;
                let name = unescape(&name).map_err(|_| Refusal::Damaged)?;
                if sheets.insert(name.into_owned(), target.clone()).is_some() {
                    return Err(Refusal::Damaged);
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Counts a sheet's bytes before it is gone through: many can be the same large part.
    pub(super) fn count(&mut self, sheet: &str, spent: &mut Spent) -> Result<(), Refusal> {
        let place = self.sheets.get(sheet).and_then(|part| self.place(part));
        self.count_part(place.ok_or(Refusal::Damaged)?, spent)
    }

    fn count_part(&mut self, place: usize, spent: &mut Spent) -> Result<(), Refusal> {
        let part = self.archive.by_index_raw(place);
        let size = part.map_err(|_| Refusal::Damaged)?.size();
        spent.searched_bytes = spent.searched_bytes.saturating_add(size);
        match spent.searched_bytes > MAX_SEARCHED_BYTES {
            true => Err(Refusal::NotATable),
            false => Ok(()),
        }
    }

    /// The notes on the cells of a sheet.
    pub(super) fn notes(&mut self, sheet: &str, spent: &mut Spent) -> Result<Notes, Refusal> {
        let sheet = self.sheets.get(sheet).ok_or(Refusal::Damaged)?.clone();
        let mut found = [(PLAIN, None), (THREADED, None)];
        self.each_relationship(&sheet, |relationship| {
            for (writing, part) in &mut found {
                // A sheet has one part of each, and more would be gone through whole.
                if relationship.kind.ends_with(writing.relationship)
                    && part.replace(relationship.part()?).is_some()
                {
                    return Err(Refusal::Damaged);
                }
            }
            Ok(())
        })?;
        let mut notes = Notes::new();
        if found.iter().all(|(_, part)| part.is_none()) {
            self.check_drawing(&sheet)?;
        }
        for (writing, part) in found {
            if let Some(part) = part {
                notes.extend(self.written(writing, &part, spent)?);
            }
        }
        Ok(notes)
    }

    /// The notes of a sheet have a drawing, which it names by the id of a relationship. One that is
    /// not there says that the relationships were lost, and its notes with them.
    fn check_drawing(&mut self, sheet: &str) -> Result<(), Refusal> {
        let place = self.place(sheet).ok_or(Refusal::Damaged)?;
        let mut drawing = None;
        let is_whole = each_tag(&mut self.archive, place, |tag| {
            if tag.local_name().as_ref() == "legacyDrawing" {
                drawing = attribute(tag, "id")?.map(Cow::into_owned);
            }
            Ok(())
        })?;
        let mut is_there = drawing.is_none();
        self.each_relationship(sheet, |relationship| {
            is_there |= Some(relationship.id) == drawing.as_deref();
            Ok(())
        })?;
        (is_whole && is_there).then_some(()).ok_or(Refusal::Damaged)
    }

    /// Those that `part` names. None when it names no part.
    fn each_relationship(
        &mut self,
        part: &str,
        mut on_each: impl FnMut(Relationship) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        let folder = part.rsplit_once('/').map_or("", |(folder, _)| folder);
        let Some(place) = self.place(&relations_of(part)) else {
            return Ok(());
        };
        let is_whole = each_tag(&mut self.archive, place, |tag| {
            let Some(kind) = attribute(tag, "Type")? else {
                return Ok(());
            };
            let id = attribute(tag, "Id")?.unwrap_or_default();
            let target = attribute(tag, "Target")?.ok_or(Refusal::Damaged)?;
            // The library takes it as it is written.
            if id.contains('&') {
                return Err(Refusal::Damaged);
            }
            on_each(Relationship {
                id: &id,
                kind: &kind,
                folder,
                target: &target,
            })
        })?;
        is_whole.then_some(()).ok_or(Refusal::Damaged)
    }

    /// The notes of a part. A cell with several has them one below another.
    fn written(
        &mut self,
        writing: Writing,
        part: &str,
        spent: &mut Spent,
    ) -> Result<Notes, Refusal> {
        let place = self.place(part).ok_or(Refusal::Damaged)?;
        self.count_part(place, spent)?;
        let part = (self.archive.by_index(place)).map_err(|_| Refusal::Damaged)?;
        let mut xml = XmlReader::from_reader(BufReader::new(part));
        xml.config_mut().expand_empty_elements = true;
        let mut notes = Notes::new();
        let mut reading = Reading::new(writing);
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
                        let before = notes.remove(&at).flatten();
                        let both = before.into_iter().chain(note).collect::<Vec<_>>();
                        let both = cut(&both.join("\n"));
                        notes.insert(at, Some(both).filter(|note| !note.is_empty()));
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
                Event::Eof => return Ok(notes),
                _ => {}
            }
        }
    }
}

struct Relationship<'a> {
    id: &'a str,
    kind: &'a str,
    folder: &'a str,
    target: &'a str,
}

impl Relationship<'_> {
    /// The library takes a target as it is written, so one with an entity could be two parts.
    fn part(&self) -> Result<String, Refusal> {
        match self.target.contains('&') {
            true => Err(Refusal::Damaged),
            false => Ok(resolved(self.folder, self.target)),
        }
    }
}

fn count_text(bytes: usize, spent: &mut Spent) -> Result<(), Refusal> {
    spent.text_bytes += bytes as u64;
    match spent.text_bytes > MAX_UNPACKED_BYTES {
        true => Err(Refusal::TooLargeUnpacked),
        false => Ok(()),
    }
}

/// Where the relationships of a part are.
fn relations_of(part: &str) -> String {
    let (folder, own) = part.rsplit_once('/').unwrap_or(("", part));
    resolved(folder, &format!("_rels/{own}.rels"))
}

/// Whether the library, which takes a name as it is written, looks for the same part.
fn is_plain(name: &str) -> bool {
    let mut steps = name.split(['/', '\\']);
    steps.all(|step| !matches!(step, "" | "." | ".."))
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

/// As it is written, by its name without its prefix: `r:id` is `id`. The library may take either of
/// two with one name.
fn attribute<'a>(tag: &'a BytesStart, name: &str) -> Result<Option<Cow<'a, str>>, Refusal> {
    let mut found = None;
    for attribute in tag.attributes().with_checks(false) {
        let attribute = attribute.map_err(|_| Refusal::Damaged)?;
        if attribute.key.local_name().as_ref() == name && found.replace(attribute.value).is_some() {
            return Err(Refusal::Damaged);
        }
    }
    Ok(found)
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
struct Reading {
    writing: Writing,
    open: Vec<Tag>,
    /// How many of these are open, so that a text needn't look for them.
    notes_open: usize,
    phonetics_open: usize,
    authors: HashSet<String>,
    author: String,
    /// The note that is open: its cell, its text and how many characters it has.
    at: (u32, u32),
    note: String,
    letters: usize,
}

impl Reading {
    fn new(writing: Writing) -> Self {
        Self {
            writing,
            open: Vec::new(),
            notes_open: 0,
            phonetics_open: 0,
            authors: HashSet::new(),
            author: String::new(),
            at: (0, 0),
            note: String::new(),
            letters: 0,
        }
    }

    fn start(&mut self, tag: &BytesStart, spent: &mut Spent) -> Result<(), Refusal> {
        let kind = match tag.local_name().as_ref() {
            "author" => Tag::Author,
            name if name == self.writing.note => Tag::Note,
            name if name == self.writing.text => Tag::Text,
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
        self.notes_open += usize::from(kind == Tag::Note);
        self.phonetics_open += usize::from(kind == Tag::Phonetic);
        self.open.push(kind);
        Ok(())
    }

    fn text(&mut self, text: &str, spent: &mut Spent) -> Result<(), Refusal> {
        let is_said =
            self.open.last() == Some(&Tag::Text) && self.notes_open > 0 && self.phonetics_open == 0;
        let is_author = self.open.last() == Some(&Tag::Author);
        if !is_said && !is_author {
            return Ok(());
        }
        count_text(text.len(), spent)?;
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
                self.notes_open -= 1;
                let note = decoded(&std::mem::take(&mut self.note));
                let kept = cut(without_author(&note, &self.authors));
                Some((self.at, Some(kept).filter(|kept| !kept.is_empty())))
            }
            Tag::Phonetic => {
                self.phonetics_open -= 1;
                None
            }
            Tag::Text | Tag::Other => None,
        }
    }
}

fn cut(note: &str) -> String {
    note.trim().chars().take(MAX_NOTE).collect()
}

/// A spreadsheet writes `_x00E9_` for a character that it can't write, and ends some lines with
/// `_x000D_`.
fn decoded(note: &str) -> String {
    let mut text = String::with_capacity(note.len());
    let mut rest = note;
    while let Some(at) = rest.find("_x") {
        let code = rest
            .get(at + 2..at + 6)
            .filter(|_| rest.as_bytes().get(at + 6) == Some(&b'_'));
        let code = code.filter(|code| code.bytes().all(|b| b.is_ascii_hexdigit()));
        let letter = code.and_then(|code| char::from_u32(u32::from_str_radix(code, 16).ok()?));
        let (before, after) = match letter {
            Some(_) => (&rest[..at], &rest[at + 7..]),
            None => rest.split_at(at + 2),
        };
        text.push_str(before);
        text.extend(letter);
        rest = after;
    }
    text.push_str(rest);
    text.replace("\r\n", "\n").replace('\r', "\n")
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
}
