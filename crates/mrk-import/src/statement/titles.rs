//! The titles of a file: what the user sees above each column, and what recognises the next file
//! in the same format.

use std::hash::{DefaultHasher, Hash, Hasher};

use mrk_domain::category::normalize_name;
use mrk_money::Currency;

use super::grid::{Cell, Grid, Line};
use super::{Head, MAX_ROWS, Mapping, MappingDraft, Misfit, Refusal, cells, rows, suggest};

/// A longer blank stretch above the titles isn't shown whole.
const BLANK_LINES: u32 = 1_000;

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

/// A longer text isn't looked into for what it says: one text may be in many cells.
pub(super) const LONGEST_TITLE: usize = 100;

/// Titles to be found again, whatever their case, accents and spaces.
pub(super) struct Titles(Vec<String>);

impl Titles {
    pub(super) fn of(titles: &[Option<String>]) -> Self {
        let compared = |title: &Option<String>| title.as_deref().map(normalize_name);
        Self(
            titles
                .iter()
                .map(|t| compared(t).unwrap_or_default())
                .collect(),
        )
    }

    pub(super) fn of_line(line: &Line) -> Self {
        Self::of(&titles(line))
    }

    /// The same for two lines that say the same, as far as [`LONGEST_TITLE`] lets see.
    pub(super) fn key_of(line: &Line) -> u64 {
        let mut key = DefaultHasher::new();
        for (column, cell) in line.cells() {
            let text = cell.text();
            match text.len() > LONGEST_TITLE {
                true => (column, text.len()).hash(&mut key),
                false => (column, normalize_name(&text)).hash(&mut key),
            }
        }
        key.finish()
    }

    /// Up to the first that differs: a line may be long, and there may be many to look at.
    pub(super) fn are_in(&self, line: &Line) -> bool {
        let has = |(column, title): (u32, &String)| {
            let text = line.cell(column).map(Cell::text).unwrap_or_default();
            normalize_name(&text) == *title
        };
        line.width() as usize == self.0.len() && (0..).zip(&self.0).all(has)
    }
}

/// The line with these titles, whatever their case, accents and spaces; 0 when they are none and
/// neither has this file. None when it lacks a column to read, which may have had no title.
pub(super) fn find(grid: &Grid, mapping: &Mapping, wanted: &[Option<String>]) -> Option<u32> {
    if wanted.iter().all(Option::is_none) {
        let is_as_wide = usize::try_from(grid.width()).ok()? == wanted.len();
        let untitled = Mapping {
            header_row: 0,
            ..mapping.clone()
        };
        return (is_as_wide && has_titles_where_it_says(grid, &untitled)).then_some(0);
    }
    let wanted = Titles::of(wanted);
    let is_it = |line: &&Line| wanted.are_in(line);
    let found = grid.lines.iter().find(is_it)?.number;
    let ([date, description, amount], credit) = mapping.required_columns();
    let amount = credit.map_or(amount, |credit| credit.min(amount));
    let last = date.max(description).max(amount);
    let mut from_titles = grid.lines.iter().filter(|l| l.number >= found);
    from_titles.any(|l| l.width() > last).then_some(found)
}

/// The lines from 1 to `last`. Of the blank ones, only those among the first [`BLANK_LINES`].
pub(super) fn head(
    grid: &Grid,
    mapping: &MappingDraft,
    currency: Currency,
    last: u32,
) -> Result<Head, Refusal> {
    let complete = mapping.complete();
    if let Some(mapping) = &complete {
        check_rows(grid, mapping)?;
    }
    let mut titles = of(grid, mapping.header_row);
    while titles.len() < grid.width() as usize {
        titles.push(None);
    }
    let end = grid.lines.last().map_or(0, |l| l.number).min(last);
    let texts = |number| grid.line(number).map(Line::texts).unwrap_or_default();
    let first = (1..=end.min(BLANK_LINES)).map(|number| (number, texts(number)));
    let shown = || grid.lines.iter().take_while(|l| l.number <= last);
    let others = shown().filter(|l| l.number > BLANK_LINES);
    Ok(Head {
        titles,
        lines: first.chain(others.map(|l| (l.number, l.texts()))).collect(),
        rows: complete.map_or_else(Vec::new, |mapping| {
            let mut rows = rows::shown(grid, &mapping, currency);
            rows.truncate(rows.partition_point(|r| r.line <= last));
            rows
        }),
    })
}

/// The limit that reading them all has.
fn check_rows(grid: &Grid, mapping: &Mapping) -> Result<(), Refusal> {
    match rows::lines(grid, mapping).count() > MAX_ROWS as usize {
        true => Err(Refusal::TooManyRows),
        false => Ok(()),
    }
}

/// Whether a line is a movement in one of the currencies: the account isn't always chosen yet.
fn is_movement(line: &Line, mapping: &Mapping) -> bool {
    Currency::BUILT_IN.into_iter().any(|currency| {
        let row = rows::row(line, mapping, currency);
        row.date.is_some() && row.amount.is_some()
    })
}

/// Whether `line` can be titles: something over the date, the description and the amount, and
/// neither a date nor an amount in their place.
fn are_titles(line: &Line, mapping: &Mapping) -> bool {
    let (required, credit) = mapping.required_columns();
    let [date, _, amount] = required;
    let has_amount = |column| line.cell(column).is_some_and(suggest::is_amount);
    required.into_iter().all(|c| line.cell(c).is_some())
        && !suggest::is_date(line.cell(date))
        && !has_amount(amount)
        && !credit.is_some_and(has_amount)
}

/// Its titles' line has titles; when it says none, there are none above the first movement.
fn has_titles_where_it_says(grid: &Grid, mapping: &Mapping) -> bool {
    if mapping.header_row > 0 {
        let line = grid.line(mapping.header_row);
        // Without a title over one of them, it has to be more than three texts together.
        let is_it =
            |line| are_titles(line, mapping) || suggest::has_known_title(line, mapping.date);
        return line.is_some_and(is_it);
    }
    let first = grid.lines.iter().position(|l| is_movement(l, mapping));
    first.is_some_and(|first| {
        let above = grid.lines[..first].last();
        above.is_none_or(|line| !are_titles(line, mapping))
    })
}

/// What of `mapping` doesn't suit these lines.
pub(super) fn misfit(grid: &Grid, mapping: &Mapping) -> Result<Option<Misfit>, Refusal> {
    check_rows(grid, mapping)?;
    let width = grid.width();
    if let Some(column) = mapping.columns().find(|c| *c >= width) {
        return Ok(Some(Misfit::Column(column)));
    }
    let below = || grid.lines.iter().filter(|l| l.number > mapping.header_row);
    let ([date, _, amount], _) = mapping.required_columns();
    let is_dated = |line: &Line| {
        line.cell(date)
            .is_some_and(|cell| cells::date(cell, mapping.date_format).is_some())
    };
    let misfit = if mapping.header_row > 0 && !has_titles_where_it_says(grid, mapping) {
        Some(Misfit::HeaderRow)
    } else if !below().any(is_dated) {
        Some(Misfit::Unread(date))
    } else if !below().any(|l| is_movement(l, mapping)) {
        Some(Misfit::Unread(amount))
    } else if !has_titles_where_it_says(grid, mapping) {
        Some(Misfit::HeaderRow)
    } else {
        None
    };
    Ok(misfit)
}
