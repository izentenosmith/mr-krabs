//! CSV text into cells.

use std::borrow::Cow;
use std::collections::BTreeSet;

use encoding_rs::{UTF_8, WINDOWS_1252};

use super::grid::{Builder, Cell, Grid};
use super::suggest::is_text_date;
use super::{Refusal, Spent, TextEncoding};

const DELIMITERS: [char; 4] = [';', ',', '\t', '|'];
/// How much of the file the delimiter is told from.
const SAMPLE_RECORDS: usize = 200;

/// UTF-8 when all of it is; otherwise Windows-1252, whole (N-518).
pub(super) fn detect(bytes: &[u8]) -> Result<(TextEncoding, char), Refusal> {
    // UTF-16, and any other binary file, has zeros.
    let is_text = !bytes.contains(&0)
        && ![
            &b"PK\x03\x04"[..],
            b"\xD0\xCF\x11\xE0",
            b"%PDF-",
            b"\xFF\xFE",
            b"\xFE\xFF",
        ]
        .iter()
        .any(|start| bytes.starts_with(start));
    if !is_text {
        return Err(Refusal::TypeMismatch);
    }
    let encoding = if std::str::from_utf8(bytes).is_ok() {
        TextEncoding::Utf8
    } else {
        TextEncoding::Windows1252
    };
    Ok((encoding, delimiter(&decode(bytes, encoding))))
}

fn decode(bytes: &[u8], encoding: TextEncoding) -> Cow<'_, str> {
    match encoding {
        TextEncoding::Utf8 => UTF_8.decode_with_bom_removal(bytes).0,
        TextEncoding::Windows1252 => WINDOWS_1252.decode_without_bom_handling(bytes).0,
    }
}

/// The one that leaves a date alone in the most records, or else cuts the most of them into the
/// same number of fields.
fn delimiter(text: &str) -> char {
    // Its time may follow it, but no other field.
    let is_date = |field: &str| is_text_date(field) && !field.contains(DELIMITERS);
    let agreeing = |delimiter: char| {
        let mut widths: Vec<u32> = Vec::new();
        // Records with a date, the last of them perhaps in one piece so far.
        let mut dated = BTreeSet::new();
        let mut whole = None;
        let _ = records(text, delimiter, &mut |record, column, field| {
            if column == 0 {
                widths.push(1);
            }
            if let Some(last) = widths.last_mut() {
                *last = column + 1;
            }
            // A line that isn't cut may start with its date too.
            if column == 0 {
                whole = is_date(field).then_some(record);
            } else if is_date(field) || whole.take().is_some() {
                dated.insert(record);
            }
            if record as usize > SAMPLE_RECORDS {
                return Err(Refusal::TooManyRows);
            }
            Ok(())
        });
        widths.retain(|w| *w > 1);
        widths.sort_unstable();
        let same = widths.chunk_by(|a, b| a == b);
        let most = same.map(|same| (same.len(), same[0])).max();
        (dated.len(), most.unwrap_or_default())
    };
    // The first of the list on a tie.
    let best = DELIMITERS.into_iter().rev().max_by_key(|d| agreeing(*d));
    best.unwrap_or(';')
}

pub(super) fn lines(
    bytes: &[u8],
    encoding: TextEncoding,
    delimiter: char,
    spent: &mut Spent,
) -> Result<Grid, Refusal> {
    let text = decode(bytes, encoding);
    let mut grid = Builder::new(spent);
    records(&text, delimiter, &mut |record, column, field| {
        grid.add(record, column, Cell::Text(field.into()))?;
        Ok(())
    })?;
    Ok(grid.finish())
}

/// Gives each field with its record, counted from 1, and its column, from 0. A blank line is a
/// record. A quote opens a quoted field only at its start, and only when the field ends where it
/// closes; otherwise it is a letter, so that it takes no other movement with it.
fn records(
    text: &str,
    delimiter: char,
    on_field: &mut dyn FnMut(u32, u32, &str) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let (mut record, mut column) = (1, 0);
    let mut field = String::new();
    let mut is_quoted = false;
    let mut letters = text.char_indices().peekable();
    // Whether anything of the current field has been seen, its quotes included.
    let mut is_started = false;
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' if is_quoted => {
                if letters.next_if(|(_, next)| *next == '"').is_some() {
                    field.push('"');
                } else {
                    is_quoted = false;
                }
            }
            _ if is_quoted => field.push(letter),
            '"' if !is_started && is_closed(&text[at + 1..], delimiter) => is_quoted = true,
            '\n' | '\r' => {
                if letter == '\r' {
                    letters.next_if(|(_, next)| *next == '\n');
                }
                on_field(record, column, &field)?;
                field.clear();
                is_started = false;
                record += 1;
                column = 0;
                continue;
            }
            _ if letter == delimiter => {
                on_field(record, column, &field)?;
                field.clear();
                is_started = false;
                column += 1;
                continue;
            }
            _ => field.push(letter),
        }
        is_started = true;
    }
    if is_started || column > 0 {
        on_field(record, column, &field)?;
    }
    Ok(())
}

/// Whether a quoted field that starts here ends with its quote, without a movement inside.
fn is_closed(text: &str, delimiter: char) -> bool {
    let mut letters = text.char_indices();
    while let Some((at, _)) = letters.find(|(_, c)| *c == '"') {
        let after = &text[at + 1..];
        if after.starts_with('"') {
            letters.next();
            continue;
        }
        let after = after.trim_start_matches(' ').chars().next();
        let is_end = after.is_none_or(|c| c == delimiter || matches!(c, '\n' | '\r'));
        return is_end && !has_movement(&text[..at], delimiter);
    }
    false
}

/// Whether a line after the first one has a date of its own among other fields.
fn has_movement(field: &str, delimiter: char) -> bool {
    let mut lines = field.split(['\n', '\r']).skip(1);
    lines.any(|line| line.contains(delimiter) && line.split(delimiter).any(is_text_date))
}
