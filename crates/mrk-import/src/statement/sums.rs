//! Which lines of a month of the household's workbook add others up, though no formula says so
//! (DEC-573).

use mrk_money::Currency;

use super::days::Columns;
use super::entries::{Days, Entry, Place, is_nothing};
use super::formulas::Refers;
use super::grid::Cell;
use super::headings::Beside;

/// Some rows added up, day by day.
#[derive(Clone, Default)]
pub(super) struct SumOfRows {
    pub(super) days: Days,
    pub(super) total: i64,
    /// Those with some amount, even if it can't be read.
    pub(super) rows: u32,
    /// The days with a cell that can't be read, a bit for each.
    unread: u32,
    /// How many amounts of each day were rounded.
    rounded: Days,
}

impl SumOfRows {
    pub(super) fn add(&mut self, entry: &Entry) {
        self.rows += u32::from(entry.has_amounts);
        self.total = self.total.saturating_add(entry.total_or_days());
        self.unread |= entry.unread;
        for (day, amount) in entry.days.iter().enumerate() {
            self.days[day] = self.days[day].saturating_add(*amount);
            self.rounded[day] += i64::from(entry.rounded >> day & 1);
        }
    }

    /// The same without one of its rows, which has no unread cell.
    fn without(&self, entry: &Entry) -> Self {
        let mut rest = self.clone();
        rest.rows -= u32::from(entry.has_amounts);
        rest.total = rest.total.saturating_sub(entry.total_or_days());
        for (day, amount) in entry.days.iter().enumerate() {
            rest.days[day] = rest.days[day].saturating_sub(*amount);
            rest.rounded[day] -= i64::from(entry.rounded >> day & 1);
        }
        rest
    }

    /// Whether nothing of it was lost, so that a sum of it has just its days.
    pub(super) fn is_exact(&self) -> bool {
        self.unread == 0 && self.rounded == [0; 32]
    }

    /// Whether a row's days are this sum. A day with a cell that can't be read says nothing, and
    /// each rounded amount may be half a unit away. One amount like another is no sum: there must be
    /// two rows, or two days.
    pub(super) fn is(&self, entry: &Entry) -> bool {
        let mut proofs = 0;
        for (day, amount) in entry.days.iter().enumerate() {
            if self.is_near(entry, day) {
                proofs += u32::from(*amount != 0);
            } else if (self.unread | entry.unread) >> day & 1 == 0 {
                return false;
            }
        }
        proofs > 1 || proofs == 1 && self.rows > 1
    }

    fn is_near(&self, entry: &Entry, day: usize) -> bool {
        self.excess(entry, day).saturating_abs() <= self.rounding(entry, day)
    }

    /// Whether some day already has more than a row's.
    fn is_over(&self, entry: &Entry) -> bool {
        (1..32).any(|day| self.excess(entry, day) > self.rounding(entry, day))
    }

    /// In halves of a unit.
    fn excess(&self, entry: &Entry, day: usize) -> i64 {
        let excess = self.days[day].saturating_sub(entry.days[day]);
        excess.saturating_mul(2)
    }

    fn rounding(&self, entry: &Entry, day: usize) -> i64 {
        self.rounded[day] + i64::from(entry.rounded >> day & 1)
    }
}

/// The same rows added up with those that may be sums of others, and without them.
#[derive(Clone, Default)]
pub(super) struct Tally {
    pub(super) rows: SumOfRows,
    pub(super) all: SumOfRows,
}

impl Tally {
    pub(super) fn add(&mut self, entry: &Entry, may_be_sum: bool) {
        self.all.add(entry);
        if !may_be_sum {
            self.rows.add(entry);
        }
    }

    /// Takes out a row that was added as one that may be a sum, and turned out to be one.
    pub(super) fn take_out(&mut self, entry: &Entry) {
        self.all = self.all.without(entry);
    }

    pub(super) fn is(&self, entry: &Entry) -> bool {
        self.rows.is(entry) || self.all.is(entry)
    }

    /// Whether it is the sum of the others, being one of them that may be a sum.
    pub(super) fn is_of_others(&self, entry: &Entry) -> bool {
        self.rows.is(entry) || self.all.without(entry).is(entry)
    }
}

/// Says of each line what it is beside its name, and whether it adds up others. It needs the lines
/// around it, so all of them must be there.
pub(super) fn compare(entries: &mut [Entry], columns: Columns, currency: Currency) {
    // The rows between each line and the next heading.
    let mut below = SumOfRows::default();
    let mut steps = MOST_STEPS;
    for at in (0..entries.len()).rev() {
        let (above, after) = entries.split_at_mut(at + 1);
        let entry = &mut above[at];
        // Two rows with the same amounts are no sum of each other.
        entry.adds_up_others = below.rows > 1 && below.is(entry);
        entry.beside = beside(columns, entry, &below, currency);
        let may_be_subtotal = matches!(entry.beside, Beside::OtherTotal | Beside::Something)
            && entry.refers.is_none()
            && entry.looks_like_heading;
        if may_be_subtotal && is_subtotal(entry, after, &mut steps) {
            entry.beside = Beside::SumOfBelow;
        }
        if entry.begins_a_section() {
            below = SumOfRows::default();
        } else if is_row(entry) {
            below.add(entry);
        }
    }
    mark_sums_of_run(entries);
}

/// Whether it can be one of the rows that a heading adds up.
fn is_row(entry: &Entry) -> bool {
    !entry.only_says_names() && !entry.is_sum() && entry.beside != Beside::SumOfBelow
}

/// Whether a heading's own amounts are the sum of the rows below it, up to some name that looks like
/// another heading, or a row of days.
fn is_subtotal(heading: &Entry, after: &[Entry], steps: &mut u32) -> bool {
    let mut below = SumOfRows::default();
    let is_of_heading = |below: &SumOfRows| match heading.has_amounts {
        true => below.is(heading),
        false => heading.total == Some(below.total),
    };
    for entry in after {
        let Some(left) = steps.checked_sub(1) else {
            return false;
        };
        *steps = left;
        let may_end = entry.looks_like_heading || entry.place == Place::OfDays;
        if may_end && is_of_heading(&below) {
            return true;
        }
        if entry.begins_a_section() {
            return false;
        }
        if is_row(entry) {
            below.add(entry);
        }
    }
    is_of_heading(&below)
}

/// Most rows that a run has, and of them, that may be sums of others.
const LONGEST_RUN: usize = 200;
const MOST_SUMS: u32 = 12;
/// Most ways of adding up one run.
const MOST_WAYS: usize = 32;
/// Most rows added up in one sheet, over all its runs. An ordinary year of 20,000 rows needs fewer;
/// past them, a typed sum isn't looked for among the rows next to it.
const MOST_STEPS: u32 = 2_000_000;

/// Marks each row whose days are the sum of two or more rows right before it or right after it. A
/// row between them that may be a sum itself, or just looks like one, is tried in and out.
fn mark_sums_of_run(entries: &mut [Entry]) {
    let is_of_run = |at: &usize| entries[*at].has_amounts && is_row(&entries[*at]);
    let rows: Vec<usize> = (0..entries.len()).filter(is_of_run).collect();
    let has_same_days = |a: usize, b: usize| entries[rows[a]].days == entries[rows[b]].days;
    // The subtotal of one row is no sum by itself, since two purchases can cost the same.
    let is_like_next: Vec<bool> = (1..rows.len())
        .map(|at| has_same_days(at - 1, at))
        .collect();
    let is_like_another = |at: usize| {
        let is_like_last = at > 0 && is_like_next[at - 1];
        is_like_last || is_like_next.get(at).is_some_and(|is_like| *is_like)
    };
    let can_go_down = rows
        .iter()
        .any(|at| entries[*at].days.iter().any(|day| *day < 0));
    // One sum may hide another until it is known.
    let mut is_done = false;
    let mut steps = MOST_STEPS;
    while !is_done && steps > 0 {
        is_done = true;
        for (at, of_row) in rows.iter().enumerate() {
            if entries[*of_row].adds_up_others {
                continue;
            }
            let run = |at: usize| {
                let entry = &entries[rows[at]];
                (entry, entry.adds_up_others || is_like_another(at))
            };
            let row = &entries[*of_row];
            let before = (0..at).rev().map(run);
            let after = (at + 1..rows.len()).map(run);
            if is_sum_of_run(row, before, can_go_down, &mut steps)
                || is_sum_of_run(row, after, can_go_down, &mut steps)
            {
                entries[*of_row].adds_up_others = true;
                is_done = false;
            }
        }
    }
}

/// Whether a row adds up the first rows of a run, each with whether it may be left out.
fn is_sum_of_run<'e, 'a: 'e>(
    row: &Entry,
    run: impl Iterator<Item = (&'e Entry<'a>, bool)>,
    can_go_down: bool,
    steps: &mut u32,
) -> bool {
    let mut ways = vec![(SumOfRows::default(), 0)];
    for (entry, may_be_sum) in run.take(LONGEST_RUN) {
        let mut next: Vec<(SumOfRows, u32)> = Vec::new();
        for (sum, left_out) in ways {
            let Some(left) = steps.checked_sub(1) else {
                return false;
            };
            *steps = left;
            let mut with = sum.clone();
            with.add(entry);
            if with.rows > 1 && with.is(row) {
                return true;
            }
            // The same price as one row's: with more rows, such as a purchase and its refund, it
            // would add up to the same.
            let is_same_price = with.rows == 1 && with.days == row.days;
            let is_new = |sum: &SumOfRows| next.iter().all(|(other, _)| other.days != sum.days);
            let is_way = !is_same_price && (can_go_down || !with.is_over(row)) && is_new(&with);
            let is_other_way = may_be_sum && left_out < MOST_SUMS && is_new(&sum);
            if is_way {
                next.push((with, left_out));
            }
            if is_other_way {
                next.push((sum, left_out + 1));
            }
        }
        next.truncate(MOST_WAYS);
        ways = next;
        if ways.is_empty() {
            break;
        }
    }
    false
}

/// What a line has beside its name, with the rows below it, up to the next heading.
fn beside(columns: Columns, entry: &Entry, below: &SumOfRows, currency: Currency) -> Beside {
    if entry.refers == Some(Refers::SumOfBelow) {
        return Beside::SumOfBelow;
    }
    if entry.has_amounts {
        return Beside::Something;
    }
    if entry.place == Place::OfDays {
        return Beside::Nothing;
    }
    match columns.total(entry.line) {
        None => return Beside::Nothing,
        Some((_, Cell::NoResult)) => return Beside::EmptyTotal,
        Some((_, cell)) if is_nothing(cell, currency) => {
            return match below.rows {
                0 => Beside::EmptyTotalOfNothing,
                _ => Beside::EmptyTotal,
            };
        }
        Some(_) => {}
    }
    // The same total as one row's proves nothing, unless its name is a heading's.
    let can_be_subtotal = entry.looks_like_heading || below.rows > 1;
    match can_be_subtotal && entry.total == Some(below.total) {
        true => Beside::SumOfBelow,
        false => Beside::OtherTotal,
    }
}
