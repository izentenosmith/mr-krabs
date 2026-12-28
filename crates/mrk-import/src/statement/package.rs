//! The parts of an XLSX, gone through before the library reads any: it keeps far more than their
//! size, and stops at nothing.

use std::collections::BTreeSet;
use std::io::{BufReader, Cursor, Read};

use quick_xml::Reader as XmlReader;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::{
    MAX_OTHER_BYTES, MAX_SHARED_TEXTS, MAX_STYLE_BYTES, MAX_UNPACKED_BYTES, Refusal, Spent,
};

const SHARED_TEXTS: &[u8] = b"sharedstrings.xml";
/// How the kind of relationship that names a workbook ends.
const WORKBOOK: &str = "/relationships/officeDocument";
const BUFFER: usize = 64 * 1024;

pub(super) type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// Unpacks every part to its end, which also checks its size and its checksum (N-520), and gives
/// back the size of the largest. Then counts what the library will keep of them.
pub(super) fn check(bytes: &[u8], spent: &mut Spent) -> Result<u64, Refusal> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Refusal::Damaged)?;
    let parts = unpack(&mut archive, spent)?;
    // Before too, so that the targets are not too many to keep.
    check_others(&parts, &Roots::default())?;
    let roots = roots(&mut archive, parts.iter().map(|(name, _)| name))?;
    check_others(&parts, &roots)?;

    // Those of a sheet, such as its links, are read with it.
    let is_relations = |(name, _): &&(Vec<u8>, u64)| {
        name.ends_with(b".rels")
            && (!folder(name).ends_with(b"worksheets/_rels") || roots.relations.contains(name))
    };
    let relations = parts.iter().filter(is_relations).map(|(_, size)| *size);
    let relations = relations.max().unwrap_or(0);
    let mut sheets = 0;
    for (index, (name, _)) in parts.iter().enumerate() {
        if name.ends_with(b"styles.xml") {
            count_styles(&mut archive, index, spent)?;
        }
        if name.ends_with(SHARED_TEXTS) {
            count_shared_texts(&mut archive, index, spent)?;
        }
        if roots.names.contains(name) || name.ends_with(b"workbook.xml") {
            // The library copies the target of each sheet, and many can have the same.
            each_tag(&mut archive, index, |tag| {
                sheets += u64::from(tag.local_name().as_ref() == "sheet");
                match sheets * relations > MAX_STYLE_BYTES {
                    true => Err(Refusal::NotATable),
                    false => Ok(()),
                }
            })?;
        }
    }
    Ok(parts.iter().map(|(_, size)| *size).max().unwrap_or(0))
}

/// The name and size of each part.
fn unpack(archive: &mut Archive, spent: &mut Spent) -> Result<Vec<(Vec<u8>, u64)>, Refusal> {
    let mut buffer = vec![0; BUFFER];
    let mut parts = Vec::new();
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).map_err(|_| Refusal::Damaged)?;
        let mut doctype = Doctype::default();
        let mut size = 0;
        loop {
            let count = part.read(&mut buffer).map_err(|_| Refusal::Damaged)?;
            if count == 0 {
                break;
            }
            size += count as u64;
            spent.unpacked_bytes += count as u64;
            // In a part of any name: a relationship can call anything a sheet.
            if size > part.size() || doctype.is_in(&buffer[..count]) {
                return Err(Refusal::Damaged);
            }
            if spent.unpacked_bytes > MAX_UNPACKED_BYTES {
                return Err(Refusal::TooLargeUnpacked);
            }
        }
        parts.push((looked_up(part.name_raw()), size));
    }
    Ok(parts)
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
pub(super) fn looked_up(name: &[u8]) -> Vec<u8> {
    let name = name.to_ascii_lowercase().into_iter();
    name.map(|b| if b == b'\\' { b'/' } else { b }).collect()
}

fn folder(name: &[u8]) -> &[u8] {
    let end = name.iter().rposition(|b| *b == b'/');
    end.map_or(&[], |end| &name[..end])
}

/// Gives each opening tag of a part, as the library sees them, and says whether all of them were
/// closed: the library doesn't mind.
pub(super) fn each_tag(
    archive: &mut Archive,
    index: usize,
    mut on_tag: impl FnMut(&BytesStart) -> Result<(), Refusal>,
) -> Result<bool, Refusal> {
    let part = archive.by_index(index).map_err(|_| Refusal::Damaged)?;
    let mut xml = XmlReader::from_reader(BufReader::new(part));
    let config = xml.config_mut();
    config.check_end_names = false;
    config.expand_empty_elements = true;
    let mut buffer = Vec::new();
    let mut open = 0_i64;
    loop {
        buffer.clear();
        match xml.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) => {
                open += 1;
                on_tag(&tag)?;
            }
            Ok(Event::End(_)) => open -= 1,
            Ok(Event::Eof) => return Ok(open == 0),
            Ok(_) => {}
            Err(_) => return Err(Refusal::Damaged),
        }
    }
}

/// The workbooks that the file names. They may have any name, but no sheet is beside one, nor
/// above it.
#[derive(Default)]
pub(super) struct Roots {
    pub(super) names: BTreeSet<Vec<u8>>,
    /// Where the library looks for the relationships of each.
    pub(super) relations: BTreeSet<Vec<u8>>,
    folders: BTreeSet<Vec<u8>>,
}

pub(super) fn roots<'a>(
    archive: &mut Archive,
    parts: impl Iterator<Item = &'a Vec<u8>>,
) -> Result<Roots, Refusal> {
    let mut roots = Roots::default();
    // Two names can be the same one for the library, which opens either.
    for (index, _) in parts
        .enumerate()
        .filter(|(_, name)| *name == b"_rels/.rels")
    {
        each_tag(archive, index, |tag| {
            let (mut is_workbook, mut targets) = (false, Vec::new());
            for attribute in tag.attributes().with_checks(false) {
                let attribute = attribute.map_err(|_| Refusal::Damaged)?;
                match attribute.key.as_ref() {
                    "Type" => is_workbook |= attribute.value.ends_with(WORKBOOK),
                    "Target" => targets.push(attribute.value),
                    _ => {}
                }
            }
            let mut targets = targets.iter().filter(|_| is_workbook);
            targets.try_for_each(|target| roots.add(target))
        })?;
    }
    Ok(roots)
}

impl Roots {
    fn add(&mut self, target: &str) -> Result<(), Refusal> {
        let target = unescape(target).map_err(|_| Refusal::Damaged)?;
        let target = target.strip_prefix('/').unwrap_or(&target);
        // The library cuts it at its last `/`, and only later takes `\` for one.
        let (beside, own) = target.rsplit_once('/').unwrap_or(("", target));
        self.folders.insert(looked_up(beside.as_bytes()));
        let own = if own.is_empty() { "workbook.xml" } else { own };
        let relations = match beside {
            "" => format!("_rels/{own}.rels"),
            _ => format!("{beside}/_rels/{own}.rels"),
        };
        self.relations.insert(looked_up(relations.as_bytes()));
        let name = looked_up(target.as_bytes());
        self.folders.insert(folder(&name).to_vec());
        self.names.insert(name);
        Ok(())
    }
}

/// The library builds each `<xf>` a style of its own, with a copy of a font's name and of a number
/// format's code. Both come from attributes, so neither is longer than the longest tag before it.
fn count_styles(archive: &mut Archive, index: usize, spent: &mut Spent) -> Result<(), Refusal> {
    const STYLE: u64 = 300;
    // The first tag holds the namespaces and no name to copy.
    let mut longest = None;
    each_tag(archive, index, |tag| {
        if tag.local_name().as_ref() == "xf" {
            spent.style_bytes += STYLE + 2 * longest.unwrap_or(0);
            if spent.style_bytes > MAX_STYLE_BYTES {
                return Err(Refusal::NotATable);
            }
        }
        longest = Some(longest.map_or(0, |longest: u64| longest.max(tag.len() as u64)));
        Ok(())
    })?;
    Ok(())
}

/// The library keeps one for each `<si>`, even an empty one.
fn count_shared_texts(
    archive: &mut Archive,
    index: usize,
    spent: &mut Spent,
) -> Result<(), Refusal> {
    each_tag(archive, index, |tag| {
        spent.shared_texts += u64::from(tag.local_name().as_ref() == "si");
        match spent.shared_texts > MAX_SHARED_TEXTS {
            true => Err(Refusal::NotATable),
            false => Ok(()),
        }
    })?;
    Ok(())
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
