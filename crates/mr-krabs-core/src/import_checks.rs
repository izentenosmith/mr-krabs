//! A PDF's own sums beside those of the rows read from it (REQ-521, DEC-548): as the preview shows
//! them, and as a review keeps them on this Mac. A difference is a warning and blocks nothing.
//!
//! No `Debug` on a sum: it is a file's (DEC-504).

use mrk_domain::recurring::Date;
use mrk_import::statement::{CheckKind, Totals};
use mrk_money::{CurrencyCode, Money};
use serde::{Deserialize, Serialize};

use crate::ApiError;
use crate::api::{ImportCheckDto, ImportCheckKind, MoneyDto};

/// In the review's currency.
#[derive(Serialize, Deserialize)]
struct Sum {
    kind: ImportCheckKind,
    date: Option<String>,
    file_minor: i64,
    read_minor: i64,
}

/// `None` when the PDF's sums were not found.
fn sums(totals: &Totals) -> Option<Vec<Sum>> {
    let checks = match totals {
        Totals::NotFound => return None,
        Totals::Unchecked => &[][..],
        Totals::Compared(checks) => checks,
    };
    let sum = checks.iter().map(|check| {
        let (kind, date) = match check.kind {
            CheckKind::Billed => (ImportCheckKind::Billed, None),
            CheckKind::Charges => (ImportCheckKind::Charges, None),
            CheckKind::Credits => (ImportCheckKind::Credits, None),
            CheckKind::Closing => (ImportCheckKind::Closing, None),
            CheckKind::DayBalance(day) => (ImportCheckKind::DayBalance, Some(day.to_string())),
        };
        Sum {
            kind,
            date,
            file_minor: check.file.minor,
            read_minor: check.read.minor,
        }
    });
    Some(sum.collect())
}

fn dtos(sums: Option<Vec<Sum>>, currency: CurrencyCode) -> Option<Vec<ImportCheckDto>> {
    let money = |minor| MoneyDto::from_money(Money::new(minor, currency));
    let dto = |sum: Sum| ImportCheckDto {
        kind: sum.kind,
        date: sum.date,
        matches: sum.file_minor == sum.read_minor,
        file: money(sum.file_minor),
        read: money(sum.read_minor),
    };
    Some(sums?.into_iter().map(dto).collect())
}

pub(crate) fn checks_dto(totals: &Totals, currency: CurrencyCode) -> Option<Vec<ImportCheckDto>> {
    dtos(sums(totals), currency)
}

/// What a review keeps: nothing for a file that isn't a PDF.
pub(crate) fn checks_json(totals: &Totals) -> Result<Option<String>, ApiError> {
    if *totals == Totals::Unchecked {
        return Ok(None);
    }
    let json = serde_json::to_string(&sums(totals));
    json.map(Some).map_err(ApiError::internal)
}

/// What a review kept. They only inform, so ones that can't be read back were not found.
pub(crate) fn stored_checks(json: &str, currency: CurrencyCode) -> Option<Vec<ImportCheckDto>> {
    let is_whole = |sum: &Sum| match (sum.kind, &sum.date) {
        (ImportCheckKind::DayBalance, Some(day)) => day.parse::<Date>().is_ok(),
        (ImportCheckKind::DayBalance, None) => false,
        (_, date) => date.is_none(),
    };
    let sums = serde_json::from_str::<Option<Vec<Sum>>>(json).ok();
    let sums = sums.filter(|sums| sums.iter().flatten().all(is_whole));
    if sums.is_none() {
        // serde's message quotes what is stored.
        tracing::warn!("a review's sums can't be read");
    }
    dtos(sums?, currency)
}
