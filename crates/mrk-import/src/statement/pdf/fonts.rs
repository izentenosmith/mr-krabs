//! What the bytes of a text say, and how wide they are.

use std::collections::HashMap;

use encoding_rs::WINDOWS_1252;

use super::super::Refusal;
use super::Budget;
use super::file::File;
use super::objects::{Dict, Lexer, ONE, Object};

/// Most letters that one code stands for, as `ffi` in one sign.
const MAX_LETTERS_OF_A_CODE: usize = 4;
/// What stands for a code that the file doesn't explain.
const UNKNOWN: &str = "\u{FFFD}";
/// The width of a letter when the file gives none, in thousandths.
const USUAL_WIDTH: i64 = 500;

pub(super) struct Font {
    /// Two bytes to a letter.
    is_wide: bool,
    letters: HashMap<u32, Box<str>>,
    /// In thousandths of the size, times [`ONE`].
    widths: HashMap<u32, i64>,
    other_width: i64,
}

/// One code of a text.
pub(super) struct Shown<'a> {
    pub(super) letters: &'a str,
    pub(super) width: i64,
    /// The one that the space between words is added to.
    pub(super) is_space: bool,
}

impl Font {
    /// One whose letters can't be told.
    pub(super) fn unknown() -> Self {
        Self {
            is_wide: false,
            letters: HashMap::new(),
            widths: HashMap::new(),
            other_width: USUAL_WIDTH * ONE,
        }
    }

    pub(super) fn read(file: &File, font: &Object, budget: &mut Budget) -> Result<Self, Refusal> {
        let Object::Dict(font) = file.resolve(font)? else {
            return Ok(Self::unknown());
        };
        let mut read = Self::unknown();
        let kind = file.resolve(font.get("Subtype"))?;
        if kind.is_name("Type0") {
            read.is_wide = true;
            if !file.resolve(font.get("Encoding"))?.is_name("Identity-H") {
                return Ok(read);
            }
            read.wide_widths(file, font, budget)?;
        } else if kind.is_name("Type1") || kind.is_name("TrueType") {
            budget.values(256)?;
            if !read.narrow(file, font)? {
                return Ok(Self::unknown());
            }
        } else {
            return Ok(read);
        }
        if let Object::Null = file.resolve(font.get("ToUnicode"))? {
            return Ok(read);
        }
        let map = file.stream(font.get("ToUnicode"), budget)?;
        read.map(&map, budget)?;
        Ok(read)
    }

    pub(super) fn show<'a>(&'a self, text: &'a [u8]) -> impl Iterator<Item = Shown<'a>> {
        let bytes = if self.is_wide { 2 } else { 1 };
        text.chunks_exact(bytes).map(move |code| {
            let code = number(code);
            Shown {
                letters: self.letters.get(&code).map_or(UNKNOWN, |l| l),
                width: self.widths.get(&code).copied().unwrap_or(self.other_width),
                is_space: !self.is_wide && code == 32,
            }
        })
    }

    /// `[first [width…] first last width …]`
    fn wide_widths(
        &mut self,
        file: &File,
        font: &Dict,
        budget: &mut Budget,
    ) -> Result<(), Refusal> {
        let below = match file.resolve(font.get("DescendantFonts"))? {
            Object::List(fonts) => fonts.first().unwrap_or(&Object::Null),
            _ => &Object::Null,
        };
        let Object::Dict(below) = file.resolve(below)? else {
            return Ok(());
        };
        let width = |object: &Object| match object {
            Object::Number(width) => Some(*width),
            _ => None,
        };
        self.other_width = width(file.resolve(below.get("DW"))?).unwrap_or(1_000 * ONE);
        let Object::List(widths) = file.resolve(below.get("W"))? else {
            return Ok(());
        };
        let code = |object: Option<&Object>| {
            let code = object.and_then(Object::whole);
            code.and_then(|n| u32::try_from(n).ok())
                .ok_or(Refusal::Damaged)
        };
        let mut parts = widths.iter();
        while let Some(first) = parts.next() {
            let first = code(Some(first))?;
            let next = parts.next().ok_or(Refusal::Damaged)?;
            if let Object::List(each) = file.resolve(next)? {
                budget.values(each.len())?;
                self.widths
                    .extend((first..=u32::MAX).zip(each.iter().filter_map(width)));
            } else {
                let last = code(Some(next))?;
                let each = parts.next().and_then(width).ok_or(Refusal::Damaged)?;
                for code in codes(first, last, budget)? {
                    self.widths.insert(code, each);
                }
            }
        }
        Ok(())
    }

    /// Whether the letters and widths of a font of one byte are known.
    fn narrow(&mut self, file: &File, font: &Dict) -> Result<bool, Refusal> {
        let has_map = !matches!(font.get("ToUnicode"), Object::Null);
        let encoding = file.resolve(font.get("Encoding"))?;
        if !has_map && !encoding.is_name("WinAnsiEncoding") {
            return Ok(false);
        }
        for byte in 0..=u8::MAX {
            let code = [byte];
            let (letter, _) = WINDOWS_1252.decode_without_bom_handling(&code);
            self.letters.insert(byte.into(), letter.into());
        }
        if let Object::List(widths) = file.resolve(font.get("Widths"))? {
            let first = file.resolve(font.get("FirstChar"))?.whole().unwrap_or(0);
            let first = u32::try_from(first).map_err(|_| Refusal::Damaged)?;
            for (code, width) in (first..256).zip(widths.iter()) {
                if let Object::Number(width) = file.resolve(width)? {
                    self.widths.insert(code, *width);
                }
            }
            return Ok(true);
        }
        let name = file.resolve(font.get("BaseFont"))?;
        let widths = if name.is_name("Helvetica") {
            HELVETICA
        } else if name.is_name("Helvetica-Bold") {
            HELVETICA_BOLD
        } else {
            return Ok(false);
        };
        let widths = widths.map(|width| i64::from(width) * ONE);
        self.widths.extend((32..).zip(widths));
        Ok(true)
    }

    /// Reads what the file says that its codes stand for.
    fn map(&mut self, map: &[u8], budget: &mut Budget) -> Result<(), Refusal> {
        let mut lexer = Lexer::new(map, 0);
        let mut parts = Vec::new();
        while let Some(part) = lexer.next(budget)? {
            let Object::Word(word) = part else {
                parts.push(part);
                continue;
            };
            match &*word {
                b"endbfchar" => {
                    for pair in parts.as_chunks::<2>().0 {
                        if let [Object::Text(code), Object::Text(letters)] = pair {
                            self.letters.insert(number(code), decoded(letters, 0));
                        }
                    }
                }
                b"endbfrange" => {
                    for part in parts.as_chunks::<3>().0 {
                        self.map_range(part, budget)?;
                    }
                }
                _ => {}
            }
            parts.clear();
        }
        Ok(())
    }

    fn map_range(&mut self, range: &[Object; 3], budget: &mut Budget) -> Result<(), Refusal> {
        let [Object::Text(first), Object::Text(last), to] = range else {
            return Err(Refusal::Damaged);
        };
        let all = codes(number(first), number(last), budget)?;
        match to {
            Object::Text(letters) => {
                for (code, more) in all.zip(0..=u16::MAX) {
                    self.letters.insert(code, decoded(letters, more));
                }
            }
            Object::List(each) => {
                for (code, letters) in all.zip(each.iter()) {
                    if let Object::Text(letters) = letters {
                        self.letters.insert(code, decoded(letters, 0));
                    }
                }
            }
            _ => return Err(Refusal::Damaged),
        }
        Ok(())
    }
}

/// From `first` to `last`, each counted: a short text can name every code there is.
fn codes(
    first: u32,
    last: u32,
    budget: &mut Budget,
) -> Result<std::ops::RangeInclusive<u32>, Refusal> {
    let last = last.min(u16::MAX.into());
    budget.values(usize::try_from(last.saturating_sub(first)).map_err(|_| Refusal::Damaged)?)?;
    Ok(first..=last)
}

/// Codes have one or two bytes: of a longer one, the last four tell.
fn number(code: &[u8]) -> u32 {
    code.iter().fold(0, |n, byte| n << 8 | u32::from(*byte))
}

/// UTF-16, its last unit moved on by `more`.
fn decoded(letters: &[u8], more: u16) -> Box<str> {
    let units = letters.as_chunks::<2>().0.iter();
    let units = units.map(|unit| u16::from_be_bytes(*unit));
    let mut units: Vec<u16> = units.take(MAX_LETTERS_OF_A_CODE).collect();
    if let Some(last) = units.last_mut() {
        *last = last.wrapping_add(more);
    }
    String::from_utf16_lossy(&units).into()
}

/// Its widths in thousandths of the size, by WinAnsi code from 32.
#[rustfmt::skip]
const HELVETICA: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 0,
    556, 0, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0,
    0, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 0, 500, 667,
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];

/// The same, of its bold.
#[rustfmt::skip]
const HELVETICA_BOLD: [u16; 224] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611,
    975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556,
    333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611,
    611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 0,
    556, 0, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0,
    0, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 0, 500, 667,
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
    611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
];
