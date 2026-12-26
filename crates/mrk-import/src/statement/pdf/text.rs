//! Where every letter of a page is.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use super::super::Refusal;
use super::Budget;
use super::file::File;
use super::fonts::Font;
use super::objects::{Dict, Lexer, ONE, Object};

/// Positions are in thousandths of a point, from the page's lower left corner.
pub(super) const POINT: i64 = 1_000;
/// How far from the first letter of a line another may be, up or down.
const LINE: i64 = 1_500;
/// The same between two letters drawn one after the other.
const SAME_HEIGHT: i64 = 100;
/// Text is level when it rises at most one part in this many.
const LEVEL: i64 = 10_000;
/// The gap that parts two texts, and the one that parts two words, in hundredths of the size.
const TEXT_GAP: i64 = 35;
const WORD_GAP: i64 = 20;
/// A table's line has a few dozen.
const MAX_TEXTS_OF_A_LINE: usize = 1_000;
/// Most states kept to go back to. The format asks for 28.
const MAX_STATES: usize = 256;

#[derive(Clone, Copy)]
pub(super) struct Letter {
    pub(super) letter: char,
    pub(super) x: i32,
    end: i32,
    /// The first one drawn after the file says where to go on, spaces aside.
    pub(super) is_placed: bool,
}

/// Letters drawn one after the other on one line.
struct Piece {
    y: i32,
    size: i32,
    letters: Range<usize>,
}

/// A page's letters, and where its lines are among them, from the top.
#[derive(Default)]
pub(super) struct Page {
    letters: Vec<Letter>,
    pieces: Vec<Piece>,
    lines: Vec<Range<usize>>,
}

/// One text of a line.
#[derive(Clone, Copy)]
pub(super) struct Text<'a> {
    pub(super) letters: &'a [Letter],
    size: i32,
}

impl Page {
    /// Each line's height, and its texts from left to right, without the spaces around each.
    pub(super) fn lines(&self) -> impl Iterator<Item = (i64, Vec<Text<'_>>)> {
        self.lines.iter().map(|line| {
            let pieces = &self.pieces[line.clone()];
            let texts = pieces.iter().filter_map(|piece| {
                let letters = &self.letters[piece.letters.clone()];
                let size = piece.size;
                Text { letters, size }.trimmed()
            });
            let mut texts: Vec<Text> = texts.collect();
            texts.sort_by_key(Text::x);
            (pieces.first().map_or(0, |p| p.y.into()), texts)
        })
    }

    pub(super) fn has_text(&self) -> bool {
        self.letters.iter().any(|l| !l.letter.is_whitespace())
    }

    fn add(&mut self, letter: Letter, y: i32, size: i32) {
        let at = self.letters.len();
        let last = self.pieces.last_mut().zip(self.letters.last());
        let goes_on = last.filter(|(piece, last)| {
            let gap = i64::from(letter.x) - i64::from(last.end);
            (i64::from(piece.y) - i64::from(y)).abs() <= SAME_HEIGHT
                && gap.abs() * 100 <= i64::from(piece.size) * TEXT_GAP
        });
        match goes_on {
            Some((piece, _)) => piece.letters.end = at + 1,
            None => self.pieces.push(Piece {
                y,
                size,
                letters: at..at + 1,
            }),
        }
        self.letters.push(letter);
    }

    /// Finds the lines.
    fn sort(&mut self) -> Result<(), Refusal> {
        self.pieces.sort_by_key(|p| std::cmp::Reverse(p.y));
        let mut start = 0;
        while let Some(first) = self.pieces.get(start) {
            let lowest = i64::from(first.y) - LINE;
            let below = &self.pieces[start..];
            let end = start + below.partition_point(|p| i64::from(p.y) >= lowest);
            if end - start > MAX_TEXTS_OF_A_LINE {
                return Err(Refusal::NotATable);
            }
            self.lines.push(start..end);
            start = end;
        }
        Ok(())
    }
}

impl Text<'_> {
    /// Without the spaces around it; `None` when it has nothing else.
    pub(super) fn trimmed(self) -> Option<Self> {
        let is_ink = |l: &Letter| !l.letter.is_whitespace();
        let start = self.letters.iter().position(is_ink)?;
        let end = self.letters.iter().rposition(is_ink)?;
        let letters = &self.letters[start..=end];
        Some(Self { letters, ..self })
    }

    pub(super) fn x(&self) -> i64 {
        self.letters.first().map_or(0, |l| l.x.into())
    }

    /// Where its last letter ends.
    pub(super) fn end(&self) -> i64 {
        self.letters.last().map_or(0, |l| l.end.into())
    }

    /// What it says, with one space between words.
    pub(super) fn text(&self) -> String {
        let mut text = String::new();
        let mut end = None;
        for letter in self.letters {
            let gap = end.map_or(0, |end| i64::from(letter.x) - end);
            if gap * 100 > i64::from(self.size) * WORD_GAP {
                text.push(' ');
            }
            text.push(letter.letter);
            end = Some(i64::from(letter.end));
        }
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The letters before `at`, and the others.
    pub(super) fn split_at(self, at: usize) -> (Self, Self) {
        let (before, after) = self.letters.split_at(at);
        let of = |letters| Self { letters, ..self };
        (of(before), of(after))
    }
}

/// The text of every page.
pub(super) fn read(file: &File, budget: &mut Budget) -> Result<Vec<Page>, Refusal> {
    // By number: pages share their fonts.
    let mut fonts = HashMap::new();
    let mut pages = Vec::new();
    for (page, resources) in file.pages(budget)? {
        let content = content(file, page, budget)?;
        let resources = file.resolve(resources)?;
        let mut drawing = Drawing {
            file,
            fonts: match resources {
                Object::Dict(resources) => file.resolve(resources.get("Font"))?,
                _ => &Object::Null,
            },
            known: &mut fonts,
            own: HashMap::new(),
            page: Page::default(),
            state: State::new(),
            states: Vec::new(),
            line: START,
            at: START,
            is_placed: true,
        };
        drawing.run(&content, budget)?;
        drawing.page.sort()?;
        pages.push(drawing.page);
    }
    Ok(pages)
}

/// What a page draws: one stream, or several that go on where the one before ends.
fn content(file: &File, page: &Dict, budget: &mut Budget) -> Result<Vec<u8>, Refusal> {
    let contents = page.get("Contents");
    if let Object::Null = contents {
        return Ok(Vec::new());
    }
    let Object::List(parts) = file.resolve(contents)? else {
        return file.stream(contents, budget);
    };
    let mut content = Vec::new();
    for part in parts {
        content.extend(file.stream(part, budget)?);
        content.push(b'\n');
    }
    Ok(content)
}

/// How a place is moved, turned and grown: `[a b c d e f]`.
type Matrix = [i64; 6];
const START: Matrix = [ONE, 0, 0, ONE, 0, 0];

/// Of numbers in millionths. One too large to be on a page stays at the largest.
fn times(a: i64, b: i64) -> i64 {
    let product = i128::from(a) * i128::from(b) / i128::from(ONE);
    i64::try_from(product).unwrap_or(if product < 0 { i64::MIN } else { i64::MAX })
}

/// `first`, then `second`.
fn both(first: &Matrix, second: &Matrix) -> Matrix {
    let [a, b, c, d, e, f] = *second;
    let moved = |x, y| {
        (
            times(x, a).saturating_add(times(y, c)),
            times(x, b).saturating_add(times(y, d)),
        )
    };
    let (right, up) = (moved(first[0], first[1]), moved(first[2], first[3]));
    let place = moved(first[4], first[5]);
    [
        right.0,
        right.1,
        up.0,
        up.1,
        place.0.saturating_add(e),
        place.1.saturating_add(f),
    ]
}

/// In thousandths, or `None` when it is far out of any page.
fn on_page(millionths: i64) -> Option<i32> {
    i32::try_from(millionths / (ONE / POINT)).ok()
}

#[derive(Clone)]
struct State {
    page: Matrix,
    font: Rc<Font>,
    size: i64,
    between_letters: i64,
    between_words: i64,
    /// How wide the letters are drawn; `ONE` is as they are.
    stretch: i64,
    leading: i64,
    /// How far above its line the text is.
    rise: i64,
    is_seen: bool,
}

impl State {
    fn new() -> Self {
        Self {
            page: START,
            font: Rc::new(Font::unknown()),
            size: 0,
            between_letters: 0,
            between_words: 0,
            stretch: ONE,
            leading: 0,
            rise: 0,
            is_seen: true,
        }
    }
}

struct Drawing<'a> {
    file: &'a File<'a>,
    fonts: &'a Object,
    known: &'a mut HashMap<u32, Rc<Font>>,
    /// Fonts written in the page itself, by name.
    own: HashMap<Box<[u8]>, Rc<Font>>,
    page: Page,
    state: State,
    states: Vec<State>,
    /// Where the line starts, and where the next letter goes.
    line: Matrix,
    at: Matrix,
    /// Whether no letter was drawn since the file said where to go on.
    is_placed: bool,
}

impl Drawing<'_> {
    fn run(&mut self, content: &[u8], budget: &mut Budget) -> Result<(), Refusal> {
        let mut lexer = Lexer::new(content, 0);
        let mut given = Vec::new();
        while let Some(part) = lexer.next(budget)? {
            let Object::Word(word) = part else {
                given.push(part);
                continue;
            };
            if *word == *b"ID" {
                skip_image(&mut lexer, content)?;
            } else {
                self.draw(&word, &given, budget)?;
            }
            given.clear();
        }
        Ok(())
    }

    fn draw(&mut self, word: &[u8], given: &[Object], budget: &mut Budget) -> Result<(), Refusal> {
        use Object::{List, Name, Number, Text};
        match (word, given) {
            (b"q", _) => {
                if self.states.len() == MAX_STATES {
                    return Err(Refusal::NotATable);
                }
                self.states.push(self.state.clone());
            }
            (b"Q", _) => {
                if let Some(state) = self.states.pop() {
                    self.state = state;
                }
            }
            (b"cm", _) => {
                if let Some(matrix) = matrix(given) {
                    self.state.page = both(&matrix, &self.state.page);
                }
            }
            (b"BT", _) => self.start_line(START),
            (b"Tm", _) => {
                if let Some(matrix) = matrix(given) {
                    self.start_line(matrix);
                }
            }
            (b"Td", [Number(x), Number(y)]) => self.next_line(*x, *y),
            (b"TD", [Number(x), Number(y)]) => {
                self.state.leading = y.saturating_neg();
                self.next_line(*x, *y);
            }
            (b"T*", _) => self.next_line(0, self.state.leading.saturating_neg()),
            (b"Tf", [Name(name), Number(size)]) => {
                self.state.font = self.font(name, budget)?;
                self.state.size = *size;
            }
            (b"Tc", [Number(n)]) => self.state.between_letters = *n,
            (b"Tw", [Number(n)]) => self.state.between_words = *n,
            (b"Tz", [Number(n)]) => self.state.stretch = n / 100,
            (b"TL", [Number(n)]) => self.state.leading = *n,
            (b"Ts", [Number(n)]) => self.state.rise = *n,
            // Neither filled nor outlined.
            (b"Tr", [Number(n)]) => self.state.is_seen = ![3 * ONE, 7 * ONE].contains(n),
            (b"Tj", [Text(text)]) => self.show(text, budget)?,
            (b"'", [Text(text)]) => {
                self.next_line(0, self.state.leading.saturating_neg());
                self.show(text, budget)?;
            }
            (b"\"", [Number(words), Number(letters), Text(text)]) => {
                self.state.between_words = *words;
                self.state.between_letters = *letters;
                self.next_line(0, self.state.leading.saturating_neg());
                self.show(text, budget)?;
            }
            (b"TJ", [List(parts)]) => {
                for part in parts {
                    match part {
                        Text(text) => self.show(text, budget)?,
                        // In thousandths of the size, backwards.
                        Number(back) => {
                            let back = times(back / 1_000, self.state.size);
                            self.advance(times(back, self.state.stretch).saturating_neg());
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn start_line(&mut self, at: Matrix) {
        self.line = at;
        self.at = at;
        self.is_placed = true;
    }

    fn next_line(&mut self, x: i64, y: i64) {
        self.start_line(both(&[ONE, 0, 0, ONE, x, y], &self.line));
    }

    fn advance(&mut self, by: i64) {
        self.at = both(&[ONE, 0, 0, ONE, by, 0], &self.at);
    }

    fn font(&mut self, name: &[u8], budget: &mut Budget) -> Result<Rc<Font>, Refusal> {
        let Object::Dict(fonts) = self.fonts else {
            return Ok(Rc::new(Font::unknown()));
        };
        let object = fonts.at(name);
        let known = match object {
            Object::Ref(id) => self.known.get(id),
            _ => self.own.get(name),
        };
        if let Some(font) = known {
            return Ok(Rc::clone(font));
        }
        let font = Rc::new(Font::read(self.file, object, budget)?);
        match object {
            Object::Ref(id) => self.known.insert(*id, Rc::clone(&font)),
            _ => self.own.insert(name.into(), Rc::clone(&font)),
        };
        Ok(font)
    }

    fn show(&mut self, text: &[u8], budget: &mut Budget) -> Result<(), Refusal> {
        let state = &self.state;
        let font = Rc::clone(&state.font);
        let (size, stretch) = (state.size, state.stretch);
        let (letters, words) = (state.between_letters, state.between_words);
        // Less than a letter up or down is a mark in the same line.
        let is_mark = state.rise.saturating_abs() < size.saturating_abs();
        let rise = if is_mark { 0 } else { state.rise };
        for shown in font.show(text) {
            let width = times(shown.width / 1_000, size);
            let raised = both(&[ONE, 0, 0, ONE, 0, rise], &self.at);
            let place = both(&raised, &self.state.page);
            let end = both(&[ONE, 0, 0, ONE, times(width, stretch), 0], &place);
            let height = times(size, place[3]).saturating_abs();
            // Text that is turned is in no table.
            let is_level = place[0] > 0 && place[1].saturating_abs() <= place[0] / LEVEL;
            let is_drawn = is_level && self.state.is_seen;
            let place = (on_page(place[4]), on_page(end[4]), on_page(place[5]));
            budget.letters(shown.letters.chars().count().max(1))?;
            let mut is_first = true;
            for letter in shown.letters.chars() {
                if let (Some(x), Some(end), Some(y)) = place
                    && let Some(height) = on_page(height)
                    && is_drawn
                {
                    let letter = Letter {
                        letter: if letter.is_control() { ' ' } else { letter },
                        x: if is_first { x } else { end },
                        end,
                        is_placed: self.is_placed && !letter.is_whitespace(),
                    };
                    self.is_placed &= letter.letter.is_whitespace();
                    self.page.add(letter, y, height);
                }
                is_first = false;
            }
            let space = if shown.is_space { words } else { 0 };
            let more = letters.saturating_add(space);
            self.advance(times(width.saturating_add(more), stretch));
        }
        Ok(())
    }
}

fn matrix(given: &[Object]) -> Option<Matrix> {
    let numbers = given.iter().map(|part| match part {
        Object::Number(n) => Some(*n),
        _ => None,
    });
    numbers.collect::<Option<Vec<i64>>>()?.try_into().ok()
}

/// An image written among the drawing's words may hold any byte, up to its `EI`.
fn skip_image(lexer: &mut Lexer, content: &[u8]) -> Result<(), Refusal> {
    let rest = content.get(lexer.at..).unwrap_or_default();
    let is_end = |w: &[u8]| {
        let [before, b'E', b'I', after] = w else {
            return false;
        };
        before.is_ascii_whitespace() && after.is_ascii_whitespace()
    };
    let end = rest.windows(4).position(is_end).ok_or(Refusal::Damaged)?;
    lexer.at += end + 3;
    Ok(())
}
