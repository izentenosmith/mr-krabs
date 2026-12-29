//! Which lines of a month of the household's workbook add others up, though no formula says so
//! (DEC-573).

use std::collections::HashMap;

use mrk_money::Currency;

use super::days::Columns;
use super::entries::{Days, Entry, is_nothing};
use super::formulas::Refers;
use super::grid::Cell;
use super::headings::Beside;

/// Some rows added up, day by day.
#[derive(Default)]
pub(super) struct SumOfRows {
    pub(super) days: Days,
    pub(super) total: i64,
    /// Those with some amount.
    pub(super) rows: u32,
}

impl SumOfRows {
    pub(super) fn add(&mut self, entry: &Entry) {
        self.rows += u32::from(entry.days.iter().any(|amount| *amount != 0));
        self.total = self.total.saturating_add(entry.total_or_days());
        for (sum, amount) in self.days.iter_mut().zip(entry.days) {
            *sum = sum.saturating_add(amount);
        }
    }

    pub(super) fn is(&self, days: &Days) -> bool {
        *days == self.days && is_sum_of(days, self.rows > 1)
    }
}

/// One amount like another is no sum: there must be two rows, or two days.
pub(super) fn is_sum_of(days: &Days, has_rows: bool) -> bool {
    let amounts = days.iter().filter(|amount| **amount != 0).count();
    amounts > 0 && (has_rows || amounts > 1)
}

/// Says of each line what it is beside its name, and whether it adds up others. It needs the lines
/// around it, so all of them must be there.
pub(super) fn compare(entries: &mut [Entry], columns: Columns, currency: Currency) {
    // The rows between each line and the next name that looks like a heading.
    let mut below = SumOfRows::default();
    for entry in entries.iter_mut().rev() {
        entry.beside = beside(columns, entry, &below, currency);
        entry.adds_up_others = below.is(&entry.days);
        if entry.is_of_days() || entry.looks_like_heading() {
            below = SumOfRows::default();
        } else if !entry.is_sum() {
            below.add(entry);
        }
    }
    // One sum may hide another until it is known, so they are looked for in both directions.
    mark_sums_of_run(entries.iter_mut());
    mark_sums_of_run(entries.iter_mut().rev());
    mark_sums_of_run(entries.iter_mut());
}

/// Marks each row whose days are the sum of two or more rows right before it, in the order given,
/// but for other sums.
fn mark_sums_of_run<'e, 'a: 'e>(entries: impl Iterator<Item = &'e mut Entry<'a>>) {
    let (mut days, mut rows): (Days, u32) = ([0; 32], 0);
    // What was added up at each row, and how many of them had amounts. Only a difference is used,
    // so one too large to add does no harm.
    let mut before = HashMap::from([(days, rows)]);
    let is_row = |entry: &&mut Entry| {
        let has_amounts = entry.days.iter().any(|amount| *amount != 0);
        has_amounts && !entry.is_sum() && entry.beside != Beside::SumOfBelow
    };
    for entry in entries.filter(is_row) {
        let mut start = days;
        for (sum, amount) in start.iter_mut().zip(entry.days) {
            *sum = sum.wrapping_sub(amount);
        }
        entry.adds_up_others |= before.get(&start).is_some_and(|first| rows - first > 1);
        if !entry.adds_up_others {
            for (sum, amount) in days.iter_mut().zip(entry.days) {
                *sum = sum.wrapping_add(amount);
            }
            rows += 1;
            before.insert(days, rows);
        }
    }
}

/// What a line has beside its name, with the rows below it, up to the next heading.
fn beside(columns: Columns, entry: &Entry, below: &SumOfRows, currency: Currency) -> Beside {
    if entry.refers == Some(Refers::SumOfBelow) {
        return Beside::SumOfBelow;
    }
    if entry.has_amounts {
        return match entry.days.iter().any(|amount| *amount != 0) {
            true => Beside::Something,
            false => Beside::Unclear,
        };
    }
    match columns.total(entry.line) {
        None => return Beside::Nothing,
        Some((_, Cell::NoResult)) => return Beside::EmptyTotal,
        Some((_, cell)) if is_nothing(cell, currency) => return Beside::EmptyTotal,
        Some(_) => {}
    }
    // The same total as one row's proves nothing, unless its name is a heading's.
    let can_be_subtotal = entry.looks_like_heading() || below.rows > 1;
    match can_be_subtotal && entry.total == Some(below.total) {
        true => Beside::SumOfBelow,
        false => Beside::Unclear,
    }
}
