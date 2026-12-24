//! The exchange-rate CSV (DEC-104 Q10): one `fecha;valor` row per line, parsed all-or-nothing.
//!
//! Pure: the caller reads the file (with the size cap) and writes the rows; this only turns
//! text into dated rates or names the first line that is wrong.

use std::collections::HashMap;

use mrk_domain::validate_civil_date;
use mrk_money::{Decimal, parse_rate_es_cl};

/// Largest input accepted, in bytes (1 MiB; design Security).
pub const MAX_RATE_CSV_BYTES: usize = 1_048_576;
/// Most data rows accepted (design Security).
pub const MAX_RATE_CSV_ROWS: usize = 10_000;

/// One rate of the file: `date` is an ISO civil date (`YYYY-MM-DD`), `rate` an exact positive
/// value of "1 base = rate quote" for the pair the caller imports into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateRow {
    pub date: String,
    pub rate: Decimal,
}

/// Why a rate CSV was refused. Line numbers are 1-based physical lines of the input,
/// counting the header and blank lines.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RateCsvError {
    #[error("file is larger than {max_bytes} bytes")]
    TooLarge { max_bytes: usize },
    #[error("line {line}: more than {max_rows} rows")]
    TooManyRows { max_rows: usize, line: usize },
    #[error("line {line}: {problem}")]
    Line {
        line: usize,
        problem: RateCsvProblem,
    },
}

/// What is wrong with one line.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RateCsvProblem {
    #[error("expected 2 fields separated by ';', found {found}")]
    FieldCount { found: usize },
    #[error("invalid date {0:?} (DD-MM-YYYY or YYYY-MM-DD)")]
    InvalidDate(String),
    #[error("invalid rate {0:?}")]
    InvalidRate(String),
    /// A well-formed number that is zero or negative (F1, DEC-114 wire reason `nonPositive`).
    #[error("rate {0:?} is not greater than zero")]
    NonPositiveRate(String),
    #[error("date {date} already on line {first_line}")]
    DuplicateDate { date: String, first_line: usize },
}

/// Parses a rate CSV:
///
/// * one `fecha;valor` row per line; `fecha` is `DD-MM-YYYY` or `YYYY-MM-DD` and must exist
///   in the calendar, `valor` is es-CL rate text (`950,12`, `38.123,4567`) greater than zero;
///   fields are trimmed;
/// * blank lines are ignored; `\n` or `\r\n` endings; a leading UTF-8 BOM is skipped;
/// * the first non-blank line is a header, and skipped, when it has no ASCII digit;
/// * a date may appear once (in either form);
/// * at most [`MAX_RATE_CSV_BYTES`] bytes and [`MAX_RATE_CSV_ROWS`] rows.
///
/// Rows come back in file order. The first bad line fails the whole parse.
pub fn parse_rate_csv(input: &str) -> Result<Vec<RateRow>, RateCsvError> {
    if input.len() > MAX_RATE_CSV_BYTES {
        return Err(RateCsvError::TooLarge {
            max_bytes: MAX_RATE_CSV_BYTES,
        });
    }
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);

    let mut rows = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut header_possible = true;
    for (index, raw) in input.lines().enumerate() {
        let line = index + 1;
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        if std::mem::take(&mut header_possible) && !text.bytes().any(|b| b.is_ascii_digit()) {
            continue;
        }
        if rows.len() == MAX_RATE_CSV_ROWS {
            return Err(RateCsvError::TooManyRows {
                max_rows: MAX_RATE_CSV_ROWS,
                line,
            });
        }
        let row = parse_row(text).map_err(|problem| RateCsvError::Line { line, problem })?;
        if let Some(&first_line) = seen.get(&row.date) {
            return Err(RateCsvError::Line {
                line,
                problem: RateCsvProblem::DuplicateDate {
                    date: row.date,
                    first_line,
                },
            });
        }
        seen.insert(row.date.clone(), line);
        rows.push(row);
    }
    Ok(rows)
}

fn parse_row(text: &str) -> Result<RateRow, RateCsvProblem> {
    let fields: Vec<&str> = text.split(';').map(str::trim).collect();
    let [date, value] = fields[..] else {
        return Err(RateCsvProblem::FieldCount {
            found: fields.len(),
        });
    };
    let date = iso_date(date).ok_or_else(|| RateCsvProblem::InvalidDate(date.to_owned()))?;
    let rate = parse_rate_es_cl(value).map_err(|_| {
        if non_positive(value) {
            RateCsvProblem::NonPositiveRate(value.to_owned())
        } else {
            RateCsvProblem::InvalidRate(value.to_owned())
        }
    })?;
    Ok(RateRow { date, rate })
}

/// Rate text that is a number, written as es-CL, but zero (`0`, `0,00`) or negative (`-950,12`).
fn non_positive(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    // A zero is well-formed es-CL when "1" in front of it is (the parser refuses ≤ 0 itself).
    let zero = parse_rate_es_cl(&format!("1{unsigned}")).is_ok()
        && unsigned.bytes().all(|b| matches!(b, b'0' | b'.' | b','))
        && unsigned.starts_with('0');
    zero || (text.starts_with('-') && parse_rate_es_cl(unsigned).is_ok())
}

/// `DD-MM-YYYY` is rewritten to `YYYY-MM-DD`; either way the ledger's date rule decides.
fn iso_date(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let iso = if text.is_ascii() && b.len() == 10 && b[2] == b'-' && b[5] == b'-' {
        format!("{}-{}-{}", &text[6..], &text[3..5], &text[..2])
    } else {
        text.to_owned()
    };
    validate_civil_date(&iso).ok().map(|()| iso)
}
