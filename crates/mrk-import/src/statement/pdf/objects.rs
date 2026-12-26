//! What a PDF is written with: numbers, names, texts, lists and dictionaries.

use super::super::Refusal;
use super::{Budget, MAX_DEPTH};

/// Numbers count in millionths, so that none is ever a float.
pub(super) const ONE: i64 = 1_000_000;
/// Most spaces inside `12 0 R`.
const MAX_SPACES: usize = 32;

pub(super) enum Object {
    Null,
    Number(i64),
    Name(Box<[u8]>),
    Text(Box<[u8]>),
    List(Box<[Object]>),
    Dict(Dict),
    /// Another object, by its number.
    Ref(u32),
    /// An operator, or `true` and `false`.
    Word(Box<[u8]>),
}

/// Sorted by key.
#[derive(Default)]
pub(super) struct Dict(Box<[(Box<[u8]>, Object)]>);

impl Dict {
    /// `Null` when it isn't there. Of a repeated key, the last one.
    pub(super) fn get(&self, key: &str) -> &Object {
        self.at(key.as_bytes())
    }

    pub(super) fn at(&self, key: &[u8]) -> &Object {
        let after = self.0.partition_point(|(k, _)| **k <= *key);
        let found = after.checked_sub(1).map(|i| &self.0[i]);
        found
            .filter(|(k, _)| **k == *key)
            .map_or(&Object::Null, |(_, object)| object)
    }
}

impl Object {
    pub(super) fn whole(&self) -> Option<i64> {
        match self {
            Self::Number(n) if n % ONE == 0 => Some(n / ONE),
            _ => None,
        }
    }

    pub(super) fn count(&self) -> Option<usize> {
        self.whole().and_then(|n| usize::try_from(n).ok())
    }

    pub(super) fn is_name(&self, name: &str) -> bool {
        matches!(self, Self::Name(n) if **n == *name.as_bytes())
    }
}

pub(super) fn is_space(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

fn is_mark(byte: u8) -> bool {
    b"()<>[]{}/%".contains(&byte)
}

fn hex(byte: u8) -> Option<u8> {
    let digit = char::from(byte).to_digit(16)?;
    u8::try_from(digit).ok()
}

pub(super) struct Lexer<'a> {
    bytes: &'a [u8],
    pub(super) at: usize,
}

impl<'a> Lexer<'a> {
    /// From `at`, or from the end when that is past it: the file says where things are.
    pub(super) fn new(bytes: &'a [u8], at: usize) -> Self {
        let at = at.min(bytes.len());
        Self { bytes, at }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn take(&mut self) -> Result<u8, Refusal> {
        let byte = self.peek().ok_or(Refusal::Damaged)?;
        self.at += 1;
        Ok(byte)
    }

    pub(super) fn has(&self, text: &[u8]) -> bool {
        self.bytes
            .get(self.at..)
            .is_some_and(|b| b.starts_with(text))
    }

    pub(super) fn skip_spaces(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b'%' {
                while self.peek().is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.at += 1;
                }
            } else if is_space(byte) {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    /// Up to the next space or mark; empty at the end. It counts for nothing: it isn't kept.
    pub(super) fn word(&mut self) -> &'a [u8] {
        self.skip_spaces();
        let start = self.at;
        while self.peek().is_some_and(|b| !is_space(b) && !is_mark(b)) {
            self.at += 1;
        }
        &self.bytes[start..self.at]
    }

    /// The next word, as a number without sign or point.
    pub(super) fn digits(&mut self) -> Option<usize> {
        let word = self.word();
        let is_number = !word.is_empty() && word.iter().all(u8::is_ascii_digit);
        let text = std::str::from_utf8(word).ok().filter(|_| is_number)?;
        text.parse().ok()
    }

    /// `None` at the end.
    pub(super) fn next(&mut self, budget: &mut Budget) -> Result<Option<Object>, Refusal> {
        self.inside(0, budget)
    }

    fn inside(&mut self, depth: u32, budget: &mut Budget) -> Result<Option<Object>, Refusal> {
        self.skip_spaces();
        let Some(byte) = self.peek() else {
            return Ok(None);
        };
        budget.values(1)?;
        let is_dict = self.has(b"<<");
        if is_dict || byte == b'[' {
            if depth == MAX_DEPTH {
                return Err(Refusal::NotATable);
            }
            self.at += if is_dict { 2 } else { 1 };
            return if is_dict {
                self.dict(depth + 1, budget)
            } else {
                self.list(depth + 1, budget)
            }
            .map(Some);
        }
        Ok(Some(match byte {
            b'/' => {
                self.at += 1;
                Object::Name(self.name())
            }
            b'(' => {
                self.at += 1;
                Object::Text(self.text()?)
            }
            b'<' => {
                self.at += 1;
                Object::Text(self.hex_text()?)
            }
            _ if is_mark(byte) => return Err(Refusal::Damaged),
            _ => self.number_or_word(),
        }))
    }

    fn list(&mut self, depth: u32, budget: &mut Budget) -> Result<Object, Refusal> {
        let mut items = Vec::new();
        loop {
            self.skip_spaces();
            if self.has(b"]") {
                self.at += 1;
                return Ok(Object::List(items.into()));
            }
            items.push(self.inside(depth, budget)?.ok_or(Refusal::Damaged)?);
        }
    }

    fn dict(&mut self, depth: u32, budget: &mut Budget) -> Result<Object, Refusal> {
        let mut items = Vec::new();
        loop {
            self.skip_spaces();
            if self.has(b">>") {
                self.at += 2;
                // Keeps the order of equal keys.
                items.sort_by(|(a, _): &(Box<[u8]>, _), (b, _)| a.cmp(b));
                return Ok(Object::Dict(Dict(items.into())));
            }
            let Some(Object::Name(key)) = self.inside(depth, budget)? else {
                return Err(Refusal::Damaged);
            };
            items.push((key, self.inside(depth, budget)?.ok_or(Refusal::Damaged)?));
        }
    }

    fn name(&mut self) -> Box<[u8]> {
        let mut name = Vec::new();
        while let Some(byte) = self.peek().filter(|b| !is_space(*b) && !is_mark(*b)) {
            self.at += 1;
            let digit = |at: usize| self.bytes.get(at).copied().and_then(hex);
            match (byte, digit(self.at), digit(self.at + 1)) {
                (b'#', Some(high), Some(low)) => {
                    name.push(high << 4 | low);
                    self.at += 2;
                }
                _ => name.push(byte),
            }
        }
        name.into()
    }

    fn text(&mut self) -> Result<Box<[u8]>, Refusal> {
        let (mut text, mut open) = (Vec::new(), 1_u32);
        loop {
            let byte = self.take()?;
            match byte {
                b'(' => open += 1,
                b')' => open -= 1,
                b'\\' => {
                    self.escaped(&mut text)?;
                    continue;
                }
                _ => {}
            }
            if open == 0 {
                return Ok(text.into());
            }
            text.push(byte);
        }
    }

    fn escaped(&mut self, text: &mut Vec<u8>) -> Result<(), Refusal> {
        let byte = self.take()?;
        text.push(match byte {
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'b' => 8,
            b'f' => 12,
            // The line goes on.
            b'\n' => return Ok(()),
            b'\r' => {
                self.at += usize::from(self.has(b"\n"));
                return Ok(());
            }
            b'0'..=b'7' => {
                let mut code = byte - b'0';
                for _ in 0..2 {
                    let Some(digit @ b'0'..=b'7') = self.peek() else {
                        break;
                    };
                    code = code.wrapping_mul(8).wrapping_add(digit - b'0');
                    self.at += 1;
                }
                code
            }
            other => other,
        });
        Ok(())
    }

    fn hex_text(&mut self) -> Result<Box<[u8]>, Refusal> {
        let (mut text, mut high) = (Vec::new(), None);
        loop {
            let byte = self.take()?;
            if byte == b'>' {
                text.extend(high);
                return Ok(text.into());
            }
            if is_space(byte) {
                continue;
            }
            let digit = hex(byte).ok_or(Refusal::Damaged)?;
            match high.take() {
                None => high = Some(digit << 4),
                Some(high) => text.push(high | digit),
            }
        }
    }

    fn number_or_word(&mut self) -> Object {
        let word = self.word();
        let Some(number) = millionths(word) else {
            return match word {
                b"null" => Object::Null,
                _ => Object::Word(word.into()),
            };
        };
        let number = Object::Number(number);
        // `12 0 R`
        let mut ahead = Lexer::new(self.bytes, self.at);
        let id = number.whole().and_then(|n| u32::try_from(n).ok());
        if let Some(id) = id
            && ahead.ends_reference()
        {
            self.at = ahead.at;
            return Object::Ref(id);
        }
        number
    }

    /// Whether up to five digits and an `R` come next, each after a few spaces. It looks no
    /// further, since it runs after every number.
    fn ends_reference(&mut self) -> bool {
        let is_generation = self.few_spaces() && {
            let ahead = self.bytes.get(self.at..).unwrap_or_default();
            let digits = ahead.iter().take(6);
            let digits = digits.take_while(|b| b.is_ascii_digit()).count();
            self.at += digits;
            (1..=5).contains(&digits)
        };
        if !is_generation || !self.few_spaces() || !self.has(b"R") {
            return false;
        }
        self.at += 1;
        self.peek().is_none_or(|b| is_space(b) || is_mark(b))
    }

    fn few_spaces(&mut self) -> bool {
        let ahead = self.bytes.get(self.at..).unwrap_or_default();
        let spaces = ahead
            .iter()
            .take(MAX_SPACES)
            .take_while(|b| is_space(**b))
            .count();
        self.at += spaces;
        spaces > 0
    }
}

fn millionths(word: &[u8]) -> Option<i64> {
    let (is_negative, digits) = match word {
        [b'-', digits @ ..] => (true, digits),
        [b'+', digits @ ..] => (false, digits),
        digits => (false, digits),
    };
    let (mut number, mut place, mut is_number) = (0_i64, None, false);
    for byte in digits {
        match (byte, &mut place) {
            (b'0'..=b'9', place) => {
                is_number = true;
                let digit = i64::from(byte - b'0');
                match place {
                    None => number = number.checked_mul(10)?.checked_add(digit * ONE)?,
                    Some(place) => {
                        number = number.checked_add(digit * *place)?;
                        *place /= 10;
                    }
                }
            }
            (b'.', None) => place = Some(ONE / 10),
            _ => return None,
        }
    }
    is_number.then_some(if is_negative { -number } else { number })
}
