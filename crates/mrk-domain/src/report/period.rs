//! Report periods: years, `YYYY-MM` months and civil date ranges, validated at the boundary.

use super::ReportError;
use crate::date::{days_in_month, validate_civil_date};

const YEARS: std::ops::RangeInclusive<u32> = 1970..=9999;

/// A calendar month of a year in 1970–9999, built only by `parse` (or from a valid date).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month {
    pub(crate) year: u32,
    pub(crate) month: u32,
}

impl Month {
    /// Parses `YYYY-MM`; anything else is `InvalidMonth`.
    pub fn parse(s: &str) -> Result<Self, ReportError> {
        let invalid = || ReportError::InvalidMonth(s.to_owned());
        let b = s.as_bytes();
        if b.len() != 7 || b[4] != b'-' {
            return Err(invalid());
        }
        match (digits(&b[0..4]), digits(&b[5..7])) {
            (Some(year), Some(month)) if YEARS.contains(&year) && (1..=12).contains(&month) => {
                Ok(Self { year, month })
            }
            _ => Err(invalid()),
        }
    }

    /// The month a civil `YYYY-MM-DD` date (already validated) falls in.
    pub(crate) fn of_date(date: &str) -> Self {
        let b = date.as_bytes();
        Self {
            year: digits(&b[0..4]).unwrap_or(0),
            month: digits(&b[5..7]).unwrap_or(0),
        }
    }

    pub fn days(self) -> u32 {
        days_in_month(self.year, self.month).unwrap_or(0)
    }

    pub fn first_day(self) -> String {
        format!("{self}-01")
    }

    pub fn last_day(self) -> String {
        format!("{self}-{:02}", self.days())
    }

    /// The month after this one; `None` past 9999-12.
    pub fn checked_next(self) -> Option<Self> {
        (self.year < *YEARS.end() || self.month < 12).then(|| self.next())
    }

    fn next(self) -> Self {
        if self.month == 12 {
            Self {
                year: self.year + 1,
                month: 1,
            }
        } else {
            Self {
                month: self.month + 1,
                ..self
            }
        }
    }
}

/// The day of month of a civil `YYYY-MM-DD` date (already validated).
pub(crate) fn day_of(date: &str) -> u32 {
    digits(&date.as_bytes()[8..10]).unwrap_or(0)
}

/// The number written by ASCII digits; `None` when any byte is not a digit.
fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |n, c| {
        c.is_ascii_digit().then(|| n * 10 + u32::from(c - b'0'))
    })
}

impl std::fmt::Display for Month {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

/// Checks a report year (1970–9999) and returns its months, January first.
pub(crate) fn year_months(year: i32) -> Result<Vec<Month>, ReportError> {
    match u32::try_from(year) {
        Ok(y) if YEARS.contains(&y) => Ok((1..=12).map(|month| Month { year: y, month }).collect()),
        _ => Err(ReportError::InvalidYear(year)),
    }
}

/// An inclusive range of civil dates, `from ≤ to`. Civil dates compare as strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DateRange {
    pub from: String,
    pub to: String,
}

impl DateRange {
    pub fn parse(from: &str, to: &str) -> Result<Self, ReportError> {
        for d in [from, to] {
            // Civil, and not before 1970: the same floor as years and months (F10).
            if validate_civil_date(d).is_err() || d < "1970-01-01" {
                return Err(ReportError::InvalidDate(d.to_owned()));
            }
        }
        if from > to {
            return Err(ReportError::InvalidRange {
                from: from.to_owned(),
                to: to.to_owned(),
            });
        }
        Ok(Self {
            from: from.to_owned(),
            to: to.to_owned(),
        })
    }

    /// The whole of the given months, first to last (built from validated months).
    pub fn of_months(first: Month, last: Month) -> Self {
        Self {
            from: first.first_day(),
            to: last.last_day(),
        }
    }

    pub fn contains(&self, date: &str) -> bool {
        self.from.as_str() <= date && date <= self.to.as_str()
    }

    /// Every calendar month the range touches, in order.
    pub fn months(&self) -> Vec<Month> {
        let last = Month::of_date(&self.to);
        let mut m = Month::of_date(&self.from);
        let mut out = vec![m];
        while m < last {
            m = m.next();
            out.push(m);
        }
        out
    }
}
