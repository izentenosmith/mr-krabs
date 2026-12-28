//! A PDF's index, its lock and its streams. Nothing outside the file is ever read, and what it
//! asks to be run or opened is not looked at.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use flate2::read::ZlibDecoder;
use md5::{Digest, Md5};

use super::super::Refusal;
use super::objects::{Dict, Lexer, Object};
use super::{Budget, Password};

/// How far the file's first bytes may be from its start.
const HEADER_WITHIN: usize = 1_024;
/// Most objects that only name another.
const MAX_HOPS: u32 = 8;
/// What the format completes a short password with.
const PADDING: [u8; 32] = *b"\x28\xBF\x4E\x5E\x4E\x75\x8A\x41\x64\x00\x4E\x56\xFF\xFA\x01\x08\
                             \x2E\x2E\x00\xB6\xD0\x68\x3E\x80\x2F\x0C\xA9\xFE\x64\x53\x69\x7A";

pub(super) struct File<'a> {
    bytes: &'a [u8],
    objects: BTreeMap<u32, Entry>,
    key: Option<[u8; 5]>,
    trailer: Dict,
}

struct Entry {
    object: Object,
    generation: u16,
    /// Where its stream's content starts.
    stream: Option<usize>,
}

/// Where the index says that an object is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Unused,
    At(usize),
    /// In the stream of this object.
    In(u32),
}

type Index = BTreeMap<u32, Place>;
/// An object, with its number and entry when it has them.
type Found<'a> = (&'a Object, Option<(u32, &'a Entry)>);

impl<'a> File<'a> {
    pub(super) fn open(
        bytes: &'a [u8],
        password: Option<&Password>,
        budget: &mut Budget,
    ) -> Result<Self, Refusal> {
        let head = &bytes[..bytes.len().min(HEADER_WITHIN)];
        if !head.windows(5).any(|w| w == b"%PDF-") {
            return Err(Refusal::TypeMismatch);
        }
        let mut file = Self {
            bytes,
            objects: BTreeMap::new(),
            key: None,
            trailer: Dict::default(),
        };
        let index = file.index(budget)?;
        for (id, place) in &index {
            if let Place::At(at) = place
                && let Some((found, entry)) = file.entry(*at, budget)?
                && found == *id
            {
                file.objects.insert(*id, entry);
            }
        }
        file.key = file.unlock(password)?;
        file.unpack(&index, budget)?;
        Ok(file)
    }

    /// The newest part of the index first: what it says of an object stands.
    fn index(&mut self, budget: &mut Budget) -> Result<Index, Refusal> {
        const START: &[u8] = b"startxref";
        let starts = self.bytes.windows(START.len());
        let start = starts.rev().position(|w| w == START);
        let start = self.bytes.len() - start.ok_or(Refusal::Damaged)?;
        let mut next = Lexer::new(self.bytes, start).digits();
        if next.is_none() {
            return Err(Refusal::Damaged);
        }
        let (mut index, mut seen) = (Index::new(), BTreeSet::new());
        while let Some(at) = next.filter(|at| seen.insert(*at)) {
            let mut lexer = Lexer::new(self.bytes, at);
            let trailer = if lexer.word() == b"xref" {
                let trailer = self.table(&mut lexer, &mut index, budget)?;
                // Many can be inside each other.
                budget.gone_through(lexer.at - at)?;
                trailer
            } else {
                self.index_stream(at, &mut index, budget)?
            };
            next = trailer.get("Prev").count();
            if seen.len() == 1 {
                self.trailer = trailer;
            }
        }
        Ok(index)
    }

    fn table(
        &self,
        lexer: &mut Lexer,
        index: &mut Index,
        budget: &mut Budget,
    ) -> Result<Dict, Refusal> {
        loop {
            let from = lexer.at;
            if lexer.word() == b"trailer" {
                return match lexer.next(budget)? {
                    Some(Object::Dict(trailer)) => Ok(trailer),
                    _ => Err(Refusal::Damaged),
                };
            }
            lexer.at = from;
            let (Some(first), Some(count)) = (lexer.digits(), lexer.digits()) else {
                return Err(Refusal::Damaged);
            };
            for id in ids(first)?.take(count) {
                let (at, _) = (lexer.digits(), lexer.digits());
                let place = match (at, lexer.word()) {
                    (Some(at), b"n") => Place::At(at),
                    (Some(_), b"f") => Place::Unused,
                    _ => return Err(Refusal::Damaged),
                };
                add(index, id, place, budget)?;
            }
        }
    }

    fn index_stream(
        &self,
        at: usize,
        index: &mut Index,
        budget: &mut Budget,
    ) -> Result<Dict, Refusal> {
        let Some((_, entry)) = self.entry(at, budget)? else {
            return Err(Refusal::Damaged);
        };
        let (Object::Dict(dict), Some(start)) = (entry.object, entry.stream) else {
            return Err(Refusal::Damaged);
        };
        let rows = self.content(&dict, start, None, budget)?;
        let Object::List(widths) = dict.get("W") else {
            return Err(Refusal::Damaged);
        };
        let widths: Vec<usize> = widths.iter().filter_map(Object::count).collect();
        let [kind, place, last] = widths[..] else {
            return Err(Refusal::Damaged);
        };
        if place == 0 || widths.iter().any(|w| *w > 8) {
            return Err(Refusal::Damaged);
        }
        let mut rows = rows.chunks_exact(kind + place + last);
        let number = |bytes: &[u8]| bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b));
        let mut section = |first: Option<usize>, count: Option<usize>| {
            let (first, count) = (first.ok_or(Refusal::Damaged)?, count.unwrap_or(0));
            for (id, row) in ids(first)?.zip(rows.by_ref().take(count)) {
                let (kind, rest) = row.split_at(kind);
                let at = number(&rest[..place]);
                let place = match (kind.is_empty(), number(kind)) {
                    (true, _) | (_, 1) => usize::try_from(at).map_or(Place::Unused, Place::At),
                    (_, 2) => u32::try_from(at).map_or(Place::Unused, Place::In),
                    _ => Place::Unused,
                };
                add(index, id, place, budget)?;
            }
            Ok(())
        };
        match dict.get("Index") {
            Object::List(parts) => {
                for part in parts.as_chunks::<2>().0 {
                    section(part[0].count(), part[1].count())?;
                }
            }
            _ => section(Some(0), dict.get("Size").count())?,
        }
        Ok(dict)
    }

    /// The object written at a place, with its number; `None` when there is none.
    fn entry(&self, at: usize, budget: &mut Budget) -> Result<Option<(u32, Entry)>, Refusal> {
        let mut lexer = Lexer::new(self.bytes, at);
        let entry = Self::entry_from(&mut lexer, budget)?;
        // Many can be said to be at one place, or inside each other.
        budget.gone_through(lexer.at.saturating_sub(at))?;
        Ok(entry)
    }

    fn entry_from(lexer: &mut Lexer, budget: &mut Budget) -> Result<Option<(u32, Entry)>, Refusal> {
        let (id, generation) = (lexer.digits(), lexer.digits());
        let id = id.and_then(|n| u32::try_from(n).ok());
        let generation = generation.and_then(|n| u16::try_from(n).ok());
        let (Some(id), Some(generation), b"obj") = (id, generation, lexer.word()) else {
            return Ok(None);
        };
        let object = lexer.next(budget)?.ok_or(Refusal::Damaged)?;
        lexer.skip_spaces();
        let stream = lexer.has(b"stream").then(|| {
            lexer.at += b"stream".len();
            lexer.at += usize::from(lexer.has(b"\r"));
            lexer.at += usize::from(lexer.has(b"\n"));
            lexer.at
        });
        let entry = Entry {
            object,
            generation,
            stream,
        };
        Ok(Some((id, entry)))
    }

    /// Adds the objects that are inside streams.
    fn unpack(&mut self, index: &Index, budget: &mut Budget) -> Result<(), Refusal> {
        let packs = index.values().filter_map(|place| match place {
            Place::In(pack) => Some(*pack),
            _ => None,
        });
        for pack in packs.collect::<BTreeSet<u32>>() {
            let named = Object::Ref(pack);
            let content = self.stream(&named, budget)?;
            let Object::Dict(dict) = self.resolve(&named)? else {
                return Err(Refusal::Damaged);
            };
            let (Some(count), Some(first)) = (dict.get("N").count(), dict.get("First").count())
            else {
                return Err(Refusal::Damaged);
            };
            let mut heads = Lexer::new(&content, 0);
            for _ in 0..count {
                let (Some(id), Some(at)) = (heads.digits(), heads.digits()) else {
                    return Err(Refusal::Damaged);
                };
                let id = u32::try_from(id).map_err(|_| Refusal::Damaged)?;
                let mut body = Lexer::new(&content, first.saturating_add(at));
                let from = body.at;
                let object = body.next(budget)?.unwrap_or(Object::Null);
                budget.gone_through(body.at - from)?;
                if index.get(&id) == Some(&Place::In(pack)) {
                    let entry = Entry {
                        object,
                        generation: 0,
                        stream: None,
                    };
                    self.objects.insert(id, entry);
                }
            }
        }
        Ok(())
    }

    /// The key of the file's streams, when it is locked. Only the oldest lock is known: RC4 with
    /// 40 bits, V1 R2.
    fn unlock(&self, password: Option<&Password>) -> Result<Option<[u8; 5]>, Refusal> {
        let lock = match self.resolve(self.trailer.get("Encrypt"))? {
            Object::Null => return Ok(None),
            Object::Dict(lock) => lock,
            _ => return Err(Refusal::Damaged),
        };
        let version = (lock.get("V").whole(), lock.get("R").whole());
        if !lock.get("Filter").is_name("Standard") || version != (Some(1), Some(2)) {
            return Err(Refusal::LockUnsupported);
        }
        let (Object::Text(owner), Object::Text(user)) = (lock.get("O"), lock.get("U")) else {
            return Err(Refusal::Damaged);
        };
        // Written with its sign or without it.
        let permissions = lock.get("P").whole().ok_or(Refusal::Damaged)?;
        let id = match self.resolve(self.trailer.get("ID"))? {
            Object::List(ids) => match ids.first() {
                Some(Object::Text(id)) => &**id,
                _ => &[],
            },
            _ => &[],
        };
        let wrong = match password {
            None => Refusal::PasswordNeeded,
            Some(_) => Refusal::PasswordWrong,
        };
        // One with a letter that the format can't write opens nothing.
        let typed = password.map_or("", |p| p.0.as_str()).chars();
        let typed: Result<Vec<u8>, _> = typed.map(u8::try_from).collect();
        let padded = typed.map_err(|_| wrong)?.into_iter().chain(PADDING);
        let sum = Md5::new()
            .chain_update(padded.take(PADDING.len()).collect::<Vec<u8>>())
            .chain_update(owner)
            .chain_update(&permissions.to_le_bytes()[..4])
            .chain_update(id)
            .finalize();
        let mut key = [0; 5];
        key.copy_from_slice(&sum[..5]);
        if rc4(&key, &PADDING)[..] == **user {
            Ok(Some(key))
        } else {
            Err(wrong)
        }
    }

    /// What `object` is, or what it names; `Null` when that isn't in the file.
    pub(super) fn resolve<'b>(&'b self, object: &'b Object) -> Result<&'b Object, Refusal> {
        Ok(self.follow(object)?.0)
    }

    /// The same, with its number and entry when it has them.
    fn follow<'b>(&'b self, mut object: &'b Object) -> Result<Found<'b>, Refusal> {
        let mut found = None;
        for _ in 0..MAX_HOPS {
            let Object::Ref(id) = object else {
                return Ok((object, found));
            };
            let Some(entry) = self.objects.get(id) else {
                return Ok((&Object::Null, None));
            };
            object = &entry.object;
            found = Some((*id, entry));
        }
        Err(Refusal::Damaged)
    }

    /// The content of the stream that `object` names.
    pub(super) fn stream(&self, object: &Object, budget: &mut Budget) -> Result<Vec<u8>, Refusal> {
        let (Object::Dict(dict), Some((id, entry))) = self.follow(object)? else {
            return Err(Refusal::Damaged);
        };
        let start = entry.stream.ok_or(Refusal::Damaged)?;
        let key = self.key.map(|key| {
            Md5::new()
                .chain_update(key)
                .chain_update(&id.to_le_bytes()[..3])
                .chain_update(entry.generation.to_le_bytes())
                .finalize()
        });
        self.content(dict, start, key.as_ref().map(|key| &key[..10]), budget)
    }

    fn content(
        &self,
        dict: &Dict,
        start: usize,
        key: Option<&[u8]>,
        budget: &mut Budget,
    ) -> Result<Vec<u8>, Refusal> {
        let length = self.resolve(dict.get("Length"))?.count();
        let end = length.and_then(|length| start.checked_add(length));
        let end = end.ok_or(Refusal::Damaged)?;
        let raw = self.bytes.get(start..end).ok_or(Refusal::Damaged)?;
        let mut after = Lexer::new(self.bytes, end);
        if after.word() != b"endstream" {
            return Err(Refusal::Damaged);
        }
        budget.object()?;
        budget.gone_through(after.at - start)?;
        let unlocked = key.map(|key| rc4(key, raw));
        let raw = unlocked.as_deref().unwrap_or(raw);

        let only = |object| -> Result<&Object, Refusal> {
            match self.resolve(object)? {
                Object::List(items) => match &**items {
                    [] => Ok(&Object::Null),
                    [item] => self.resolve(item),
                    _ => Err(Refusal::NotATable),
                },
                other => Ok(other),
            }
        };
        let filter = only(dict.get("Filter"))?;
        if matches!(filter, Object::Null) {
            budget.unpacked(raw.len())?;
            return Ok(raw.to_vec());
        }
        if !filter.is_name("FlateDecode") {
            return Err(Refusal::NotATable);
        }
        let mut content = Vec::new();
        // One more than may be left, which is what refuses it.
        let mut unpacking = ZlibDecoder::new(raw).take(budget.unpacked_left() + 1);
        let unpacked = unpacking.read_to_end(&mut content);
        unpacked.map_err(|_| Refusal::Damaged)?;
        budget.unpacked(content.len())?;
        match only(dict.get("DecodeParms"))? {
            Object::Dict(how) => match how.get("Predictor").whole().unwrap_or(1) {
                1 => Ok(content),
                10..=15 if !self.is_a_byte_each(how)? => Err(Refusal::NotATable),
                10..=15 => from_differences(&content, how.get("Columns").count().unwrap_or(1)),
                _ => Err(Refusal::NotATable),
            },
            _ => Ok(content),
        }
    }

    /// Whether each column of the rows takes one byte, as [`from_differences`] needs.
    fn is_a_byte_each(&self, how: &Dict) -> Result<bool, Refusal> {
        for (key, usual) in [("Colors", 1), ("BitsPerComponent", 8)] {
            let given = self.resolve(how.get(key))?;
            if !matches!(given, Object::Null) && given.whole() != Some(usual) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Every page, with the resources it has or was given by the list it is in.
    pub(super) fn pages(&self, budget: &mut Budget) -> Result<Vec<(&Dict, &Object)>, Refusal> {
        let Object::Dict(root) = self.resolve(self.trailer.get("Root"))? else {
            return Err(Refusal::Damaged);
        };
        let (mut pages, mut seen) = (Vec::new(), BTreeSet::new());
        let mut left = vec![(root.get("Pages"), &Object::Null)];
        while let Some((object, given)) = left.pop() {
            if let Object::Ref(id) = object
                && !seen.insert(*id)
            {
                return Err(Refusal::Damaged);
            }
            let Object::Dict(node) = self.resolve(object)? else {
                return Err(Refusal::Damaged);
            };
            let resources = match node.get("Resources") {
                Object::Null => given,
                own => own,
            };
            match self.resolve(node.get("Kids"))? {
                Object::List(kids) => {
                    // Written in place, a list can be in itself.
                    budget.values(kids.len())?;
                    left.extend(kids.iter().rev().map(|kid| (kid, resources)));
                }
                _ => {
                    budget.page()?;
                    pages.push((node, resources));
                }
            }
        }
        Ok(pages)
    }
}

fn add(index: &mut Index, id: u32, place: Place, budget: &mut Budget) -> Result<(), Refusal> {
    budget.object()?;
    index.entry(id).or_insert(place);
    Ok(())
}

/// The numbers of the objects from `first`.
fn ids(first: usize) -> Result<std::ops::RangeInclusive<u32>, Refusal> {
    let first = u32::try_from(first).map_err(|_| Refusal::Damaged)?;
    Ok(first..=u32::MAX)
}

/// Undoes predictors 10 to 15: every row starts with how its bytes were taken from their
/// neighbours, `columns` to a row.
fn from_differences(content: &[u8], columns: usize) -> Result<Vec<u8>, Refusal> {
    if columns == 0 || columns > content.len() {
        return Err(Refusal::Damaged);
    }
    let mut whole = Vec::with_capacity(content.len());
    let mut above = vec![0; columns];
    for row in content.chunks(columns + 1) {
        let (how, bytes) = (row[0], &row[1..]);
        let (mut left, mut above_left) = (0_u8, 0_u8);
        for (byte, above) in bytes.iter().zip(&mut above) {
            let guess = match how {
                0 => 0,
                1 => left,
                2 => *above,
                3 => left.midpoint(*above),
                4 => nearest(left, *above, above_left),
                _ => return Err(Refusal::Damaged),
            };
            above_left = *above;
            left = byte.wrapping_add(guess);
            *above = left;
            whole.push(left);
        }
    }
    Ok(whole)
}

/// Of the three neighbours, the one nearest to `left + above - above_left`.
fn nearest(left: u8, above: u8, above_left: u8) -> u8 {
    let guess = i16::from(left) + i16::from(above) - i16::from(above_left);
    let distance = |byte: u8| (guess - i16::from(byte)).abs();
    // The first of the nearest.
    let nearest = [left, above, above_left].into_iter();
    nearest.min_by_key(|b| distance(*b)).unwrap_or(left)
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut state: [u8; 256] = std::array::from_fn(|i| u8::try_from(i).unwrap_or(0));
    let mut j = 0_u8;
    for (i, key) in (0..256).zip(key.iter().cycle()) {
        j = j.wrapping_add(state[i]).wrapping_add(*key);
        state.swap(i, usize::from(j));
    }
    let (mut i, mut j) = (0_u8, 0_u8);
    let unlocked = data.iter().map(|byte| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(state[usize::from(i)]);
        state.swap(usize::from(i), usize::from(j));
        let at = state[usize::from(i)].wrapping_add(state[usize::from(j)]);
        byte ^ state[usize::from(at)]
    });
    unlocked.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_written_as_differences_are_made_whole() {
        // One row of each kind, three bytes to a row.
        let rows = [
            [0, 1, 2, 3],
            [1, 1, 1, 1],
            [2, 1, 1, 1],
            [3, 1, 1, 1],
            [4, 1, 1, 1],
        ];
        let whole = from_differences(rows.as_flattened(), 3).unwrap();
        let wanted = [[1, 2, 3], [1, 2, 3], [2, 3, 4], [2, 3, 4], [3, 4, 5]];
        assert_eq!(whole, wanted.as_flattened());
        assert!(from_differences(&[5, 0], 1).is_err());
        assert!(from_differences(&[0, 0], 0).is_err());
    }

    #[test]
    fn rc4_gives_a_known_text() {
        let known = [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3];
        assert_eq!(rc4(b"Key", b"Plaintext"), known);
    }
}
