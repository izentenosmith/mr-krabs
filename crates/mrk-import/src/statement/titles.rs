//! The titles of a file: what the user sees above each column, and what recognises the next file
//! in the same format.

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::grid::{Grid, Line};
use super::{Head, Mapping, MappingDraft, rows};

pub(super) fn of(grid: &Grid, header_row: u32) -> Vec<Option<String>> {
    if header_row == 0 {
        return (0..grid.width()).map(|_| None).collect();
    }
    grid.line(header_row).map(titles).unwrap_or_default()
}

fn titles(line: &Line) -> Vec<Option<String>> {
    let titles = line.texts().into_iter();
    titles.map(|t| (!t.is_empty()).then_some(t)).collect()
}

/// The line with these titles, whatever their case, accents and spaces; 0 when they are none and
/// the first line is already a row.
pub(super) fn find(grid: &Grid, mapping: &Mapping, wanted: &[Option<String>]) -> Option<u32> {
    let key = |titles: &[Option<String>]| -> Vec<String> {
        let keys = titles.iter().map(|t| t.as_deref().map(normalize_name));
        keys.map(Option::unwrap_or_default).collect()
    };
    if wanted.iter().all(Option::is_none) {
        let is_as_wide = usize::try_from(grid.width()).ok()? == wanted.len();
        let first = grid.lines.first()?;
        // The account, and with it the currency, isn't chosen yet.
        let is_row = |currency| {
            let row = rows::row(first, mapping, currency);
            row.date.is_some() && row.amount.is_some()
        };
        let currencies = [Currency::CLP, Currency::USD, Currency::EUR, Currency::CLF];
        return (is_as_wide && currencies.into_iter().any(is_row)).then_some(0);
    }
    let wanted = key(wanted);
    let is_it = |line: &&Line| key(&titles(line)) == wanted;
    grid.lines.iter().find(is_it).map(|l| l.number)
}

pub(super) fn head(grid: &Grid, mapping: &MappingDraft, currency: Currency, last: u32) -> Head {
    let mut titles = of(grid, mapping.header_row);
    while titles.len() < grid.width() as usize {
        titles.push(None);
    }
    let end = grid.lines.last().map_or(0, |l| l.number).min(last);
    let texts = |number| grid.line(number).map(Line::texts).unwrap_or_default();
    let shown = grid.lines.iter().take_while(|l| l.number <= last);
    let below = shown.filter(|l| l.number > mapping.header_row);
    Head {
        titles,
        lines: (1..=end).map(|number| (number, texts(number))).collect(),
        rows: mapping.complete().map_or_else(Vec::new, |mapping| {
            below.map(|l| rows::row(l, &mapping, currency)).collect()
        }),
    }
}
