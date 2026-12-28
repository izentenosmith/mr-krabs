//! FX rates (DEC-104 Q10, REQ-45/46): list, upsert, delete and CSV import over `fx_rate`.
//! A rate reads "1 base = rate quote", is parsed and formatted by `mrk-money` and stored as
//! its exact decimal text. The FX exchange itself is `NewTxInput::FxExchange` in `tx_create`.

use std::io::Read;

use mrk_domain::fx::Rates;
use mrk_domain::validate_civil_date;
use mrk_import::{MAX_RATE_CSV_BYTES, RateCsvError, RateCsvProblem, parse_rate_csv};
use mrk_money::{
    Currency, Decimal, FxRate, format_rate_es_cl, format_rate_stored, parse_rate_es_cl,
    parse_rate_stored,
};
use mrk_store::{FxRateFilter, FxRateRow};

use crate::FieldReason;
use crate::api::{
    FxImportInput, FxImportResultDto, FxRateDto, FxRateInput, FxRateQuery, FxRateSource,
};
use crate::support::{Fields, check_id, command, from_wire, new_id, wire};
use crate::{ApiError, App, ErrorCode};

impl App {
    /// Every live rate, loaded once for a report to convert with (ADR-0014). A row whose
    /// currency is not built in or whose text does not parse (only sync or a hand edit can
    /// store one) is skipped, as reports skip rows they cannot read.
    pub(crate) fn rates(&self) -> Result<Rates, ApiError> {
        let rows = self.store.fx_rates(&FxRateFilter::default())?;
        Ok(Rates::new(rows.into_iter().filter_map(|r| {
            let base = Currency::built_in(&r.base_code)?;
            let quote = Currency::built_in(&r.quote_code)?;
            let rate = FxRate::from_stored(base, quote, &r.rate).ok()?;
            Some((r.rate_date, rate))
        })))
    }

    pub fn fx_rate_list(&self, query: FxRateQuery) -> Result<Vec<FxRateDto>, ApiError> {
        command("fx_rate_list", || {
            let mut f = Fields::default();
            for (field, code) in [("base", &query.base), ("quote", &query.quote)] {
                if let Some(code) = code {
                    f.currency(field, code);
                }
            }
            for (field, date) in [("from", &query.from), ("to", &query.to)] {
                if date
                    .as_deref()
                    .is_some_and(|d| validate_civil_date(d).is_err())
                {
                    f.add(field, FieldReason::InvalidDate);
                }
            }
            f.finish()?;
            self.store
                .fx_rates(&FxRateFilter {
                    base_code: query.base,
                    quote_code: query.quote,
                    from: query.from,
                    to: query.to,
                })?
                .iter()
                .map(rate_dto)
                .collect()
        })
    }

    pub fn fx_rate_upsert(&mut self, input: FxRateInput) -> Result<FxRateDto, ApiError> {
        command("fx_rate_upsert", || {
            let mut f = Fields::default();
            let pair = check_pair(&mut f, &input.base, &input.quote);
            if validate_civil_date(&input.date).is_err() {
                f.add("date", FieldReason::InvalidDate);
            }
            let value = parse_rate_es_cl(&input.rate).ok();
            if value.is_none() {
                f.add("rate", FieldReason::InvalidRate);
            }
            f.finish()?;
            let ((base, quote), value) = pair
                .zip(value)
                .ok_or_else(|| ApiError::internal("rate checked"))?;
            let stored = format_rate_stored(value);
            let source = wire(FxRateSource::Manual);
            let existing = self.store.live_fx_rate(base, quote, &input.date)?;
            // The same text (scale included, AC3) is no change: nothing written, the row
            // keeps its source, an imported one too (F22).
            if let Some(row) = existing.as_ref().filter(|r| r.rate == stored) {
                return rate_dto(row);
            }
            let id = self.store.write(|w| -> Result<String, ApiError> {
                Ok(match &existing {
                    Some(r) => {
                        w.update_fx_rate(&r.id, &stored, &source)?;
                        r.id.clone()
                    }
                    None => {
                        let row = FxRateRow {
                            id: new_id(),
                            base_code: base.to_owned(),
                            quote_code: quote.to_owned(),
                            rate_date: input.date.clone(),
                            rate: stored.clone(),
                            source: source.clone(),
                        };
                        w.insert_fx_rate(&row)?;
                        row.id
                    }
                })
            })?;
            let row = self
                .store
                .fx_rate(&id)?
                .ok_or_else(|| ApiError::internal("rate just written"))?;
            rate_dto(&row)
        })
    }

    pub fn fx_rate_delete(&mut self, id: String) -> Result<(), ApiError> {
        command("fx_rate_delete", || {
            check_id(&id)?;
            if self.store.fx_rate(&id)?.is_none() {
                return Err(ApiError::new(ErrorCode::NotFound, format!("no rate {id}")));
            }
            self.store
                .write(|w| w.delete_fx_rate(&id).map_err(ApiError::from))
        })
    }

    /// Reads a `fecha;valor` file into the pair, all-or-nothing in one transaction (X-101:
    /// size checked before reading, UTF-8 only). Logs row counts only.
    pub fn fx_rate_import_csv(
        &mut self,
        input: FxImportInput,
    ) -> Result<FxImportResultDto, ApiError> {
        command("fx_rate_import_csv", || {
            let mut f = Fields::default();
            let pair = check_pair(&mut f, &input.base, &input.quote);
            f.finish()?;
            let (base, quote) = pair.ok_or_else(|| ApiError::internal("pair checked"))?;
            let text = read_rate_file(&input.path)?;
            let rows = parse_rate_csv(&text).map_err(csv_error)?;
            let source = wire(FxRateSource::Import);
            let mut result = FxImportResultDto {
                added: 0,
                replaced: 0,
                unchanged: 0,
            };
            self.store.write(|w| -> Result<(), ApiError> {
                for r in &rows {
                    let stored = format_rate_stored(r.rate);
                    match self.store.live_fx_rate(base, quote, &r.date)? {
                        None => {
                            w.insert_fx_rate(&FxRateRow {
                                id: new_id(),
                                base_code: base.to_owned(),
                                quote_code: quote.to_owned(),
                                rate_date: r.date.clone(),
                                rate: stored,
                                source: source.clone(),
                            })?;
                            result.added += 1;
                        }
                        Some(old) if input.overwrite && stored_value(&old)? != r.rate => {
                            w.update_fx_rate(&old.id, &stored, &source)?;
                            result.replaced += 1;
                        }
                        Some(_) => result.unchanged += 1,
                    }
                }
                Ok(())
            })?;
            tracing::debug!(
                added = result.added,
                replaced = result.replaced,
                unchanged = result.unchanged,
                "rates imported"
            );
            Ok(result)
        })
    }
}

/// Two different built-in currencies, as `(base, quote)` codes.
fn check_pair<'a>(f: &mut Fields, base: &'a str, quote: &'a str) -> Option<(&'a str, &'a str)> {
    let b = f.currency("base", base);
    let q = f.currency("quote", quote);
    if b.is_some() && base == quote {
        f.add("quote", FieldReason::SameCurrency);
        return None;
    }
    b.zip(q).map(|_| (base, quote))
}

fn stored_value(row: &FxRateRow) -> Result<Decimal, ApiError> {
    parse_rate_stored(&row.rate)
        .map_err(|e| ApiError::internal(format!("stored rate {}: {e}", row.id)))
}

fn rate_dto(row: &FxRateRow) -> Result<FxRateDto, ApiError> {
    let builtin = |code: &str| {
        Currency::built_in(code)
            .ok_or_else(|| ApiError::internal(format!("stored rate {}: currency {code}", row.id)))
    };
    builtin(&row.base_code)?;
    builtin(&row.quote_code)?;
    Ok(FxRateDto {
        id: row.id.clone(),
        base: row.base_code.clone(),
        quote: row.quote_code.clone(),
        date: row.rate_date.clone(),
        rate: format_rate_es_cl(stored_value(row)?),
        source: from_wire(&row.source)?,
    })
}

/// A rejected file (DEC-114 wire shape, agreed with U3): `VALIDATION` with
/// `fields {file: <reasonKey>, line: "<n>"}`; `line` only for a reason on one line.
fn import_error(reason: &str, line: Option<usize>, message: String) -> ApiError {
    let e = ApiError::new(ErrorCode::Validation, message).with_detail("file", reason);
    match line {
        Some(n) => e.with_detail("line", n.to_string()),
        None => e,
    }
}

/// The file's text: its size is checked before anything is read (and the read stops past the
/// cap anyway, should it grow meanwhile), and it must be UTF-8 (X-101, no Latin-1 guess).
fn read_rate_file(path: &str) -> Result<String, ApiError> {
    let unreadable = || import_error("unreadable", None, "the file cannot be read".into());
    let too_large = || {
        import_error(
            "tooLarge",
            None,
            format!("the file is larger than {MAX_RATE_CSV_BYTES} bytes"),
        )
    };
    let cap = u64::try_from(MAX_RATE_CSV_BYTES).map_err(ApiError::internal)?;
    if path.is_empty() {
        return Err(unreadable());
    }
    let meta = std::fs::metadata(path).map_err(|_| unreadable())?;
    if !meta.is_file() {
        return Err(unreadable());
    }
    if meta.len() > cap {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(cap + 1).read_to_end(&mut bytes))
        .map_err(|_| unreadable())?;
    if bytes.len() > MAX_RATE_CSV_BYTES {
        return Err(too_large());
    }
    String::from_utf8(bytes).map_err(|_| {
        import_error(
            "encoding",
            None,
            "the file is not UTF-8 (save it as UTF-8)".into(),
        )
    })
}

fn csv_error(e: RateCsvError) -> ApiError {
    match e {
        RateCsvError::TooLarge { .. } => import_error("tooLarge", None, e.to_string()),
        RateCsvError::TooManyRows { .. } => import_error("tooManyRows", None, e.to_string()),
        // The message names the reason and the line, never a field from the file (F4).
        RateCsvError::Line { line, problem } => {
            let (reason, what) = match problem {
                RateCsvProblem::FieldCount { .. } => {
                    ("columns", "expected 2 fields separated by ';'".to_owned())
                }
                RateCsvProblem::InvalidDate(_) => ("date", "invalid date".to_owned()),
                RateCsvProblem::InvalidRate(_) => ("value", "invalid rate".to_owned()),
                RateCsvProblem::NonPositiveRate(_) => {
                    ("nonPositive", "rate not greater than zero".to_owned())
                }
                RateCsvProblem::DuplicateDate { first_line, .. } => (
                    "duplicateDate",
                    format!("date already on line {first_line}"),
                ),
            };
            import_error(reason, Some(line), format!("line {line}: {what}"))
        }
    }
}
