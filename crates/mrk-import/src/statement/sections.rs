//! The sections of a month of the household's workbook, and the part that each row can be of
//! (DEC-571, DEC-574).

use std::collections::{HashMap, HashSet};

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::entries::{Days, Entry};
use super::formulas::Refers;
use super::grid::Line;
use super::headings::{Beside, is_called_a_sum, parts_of, says_a_part, says_nothing_of_days};
use super::sums::{SumOfRows, Tally};

/// A heading and the rows under it.
pub(super) struct Section<'a> {
    /// `None` for the rows above the first one.
    pub(super) heading: Option<String>,
    /// The likeliest, when some of its rows are unsure.
    pub(super) part: SheetPart,
    pub(super) rows: Vec<SheetRow<'a>>,
}

pub(super) struct SheetRow<'a> {
    pub(super) line: &'a Line,
    pub(super) name: Option<String>,
    /// Whether the user must say what it is.
    pub(super) is_unsure: bool,
}

/// The sections of a month, as its lines are gone through.
pub(super) struct Sections<'a> {
    done: Vec<Section<'a>>,
    open: Section<'a>,
    /// The parts that the next row can be of. One is known.
    parts: Vec<SheetPart>,
    /// Whether the last heading that says a part is of income.
    is_in_income: bool,
    of_section: Tally,
    of_sheet: Tally,
    of_parts: HashMap<SheetPart, Tally>,
    /// Of the sections before, by their days: one with more than one row, if there is.
    earlier: HashMap<Days, SumOfRows>,
    /// Those with something that was lost, which their days alone don't tell.
    earlier_inexact: Vec<SumOfRows>,
    /// The totals of those with more than one.
    earlier_totals: HashSet<i64>,
    /// Lines left out because they add others up.
    pub(super) sums: usize,
}

const PARTS: [SheetPart; 3] = [SheetPart::Income, SheetPart::Expense, SheetPart::Savings];

impl<'a> Sections<'a> {
    pub(super) fn new() -> Self {
        Self {
            done: Vec::new(),
            open: Section {
                heading: None,
                part: SheetPart::Expense,
                rows: Vec::new(),
            },
            parts: PARTS.to_vec(),
            is_in_income: false,
            of_section: Tally::default(),
            of_sheet: Tally::default(),
            of_parts: HashMap::new(),
            earlier: HashMap::new(),
            earlier_inexact: Vec::new(),
            earlier_totals: HashSet::new(),
            sums: 0,
        }
    }

    pub(super) fn start(&mut self, heading: &str, key: &str, may_be_row: bool) {
        let parts = parts_of(key);
        if !may_be_row {
            self.parts.clear();
            self.is_in_income = false;
        }
        self.is_in_income |= parts.contains(&SheetPart::Income);
        parts.iter().for_each(|part| self.may_be_of(*part));
        let next = Section {
            heading: Some(heading.to_owned()),
            part: parts[0],
            rows: Vec::new(),
        };
        self.done.push(std::mem::replace(&mut self.open, next));
        let section = std::mem::take(&mut self.of_section);
        if section.rows.rows > 1 {
            self.earlier_totals.insert(section.rows.total);
        }
        for sum in [section.rows, section.all] {
            if !sum.is_exact() {
                self.earlier_inexact.push(sum);
            } else if sum.rows > 0 {
                let known = self.earlier.entry(sum.days).or_insert_with(|| sum.clone());
                known.rows = known.rows.max(sum.rows);
            }
        }
    }

    pub(super) fn heading(&mut self, entry: &Entry, may_be_row: bool) {
        self.sums += usize::from(entry.beside == Beside::SumOfBelow);
        self.start(&entry.name, &entry.key, may_be_row);
    }

    /// Whether a heading that says no part may be of the income it is in (DEC-574): right after its
    /// heading, or with one of expenses still to come.
    pub(super) fn is_unknown_in_income(&self, entry: &Entry, is_expense_later: bool) -> bool {
        let is_first = self.open.rows.iter().all(|row| row.name.is_none());
        self.is_in_income && !says_a_part(&entry.key) && (is_expense_later || is_first)
    }

    /// A line left out because it adds others up. After one that closes a section, nobody says what
    /// comes until the next heading.
    pub(super) fn sum(&mut self, entry: &Entry) {
        self.sums += 1;
        if is_called_a_sum(&entry.key) {
            self.may_be_any();
        } else if entry.is_other_total() && entry.looks_like_heading() {
            self.start(&entry.name, &entry.key, true);
        } else if entry.refers != Some(Refers::SumOfAbove) || self.is_of_all(entry) {
            self.may_be_any();
        }
    }

    /// Whether it adds up every row so far, of the open section, of a part or of the sheet.
    fn is_of_all(&self, entry: &Entry) -> bool {
        self.sums_so_far().any(|sum| match entry.has_amounts {
            true => sum.days == entry.days,
            false => Some(sum.total) == entry.total,
        })
    }

    /// Below other rows, or with a name that isn't understood, nobody says what is under it.
    pub(super) fn days_without_heading(&mut self, key: &str) {
        if !self.open.rows.is_empty() || !says_nothing_of_days(key) {
            self.may_be_any();
        }
    }

    /// Under what may be a heading, or have one beside it, the part may be another from here on.
    pub(super) fn may_begin_at(&mut self, entry: &Entry) {
        let keys = entry.names.iter().map(|name| normalize_name(name));
        for key in keys.chain([entry.key.clone()]) {
            parts_of(&key).iter().for_each(|part| self.may_be_of(*part));
        }
    }

    pub(super) fn may_be_any(&mut self) {
        PARTS.iter().for_each(|part| self.may_be_of(*part));
    }

    fn may_be_of(&mut self, part: SheetPart) {
        if !self.parts.contains(&part) {
            self.parts.push(part);
        }
    }

    /// Whether these days are the sum of rows before them: of a section, of all those of a part or
    /// of the sheet.
    pub(super) fn adds_up(&self, entry: &Entry) -> bool {
        let is_sum = |sum: &SumOfRows| sum.is(entry);
        self.tallies().any(|tally| tally.is(entry))
            || self.earlier.get(&entry.days).is_some_and(is_sum)
            || self.earlier_inexact.iter().any(is_sum)
    }

    /// The same of a line that only has its total.
    pub(super) fn adds_up_totals(&self, entry: &Entry) -> bool {
        let Some(total) = entry.total.filter(|t| *t != 0 && !entry.has_amounts) else {
            return false;
        };
        self.sums_so_far()
            .any(|sum| sum.rows > 1 && sum.total == total)
            || self.earlier_totals.contains(&total)
    }

    /// Of the open section, of each part and of the sheet.
    fn tallies(&self) -> impl Iterator<Item = &Tally> {
        let parts = self.of_parts.values();
        parts.chain([&self.of_section, &self.of_sheet])
    }

    fn sums_so_far(&self) -> impl Iterator<Item = &SumOfRows> {
        self.tallies().map(|tally| &tally.rows)
    }

    pub(super) fn row(&mut self, entry: &Entry<'a>, is_unsure: bool, is_sum: bool) {
        let of_part = self.of_parts.entry(self.open.part).or_default();
        for tally in [&mut self.of_section, &mut self.of_sheet, of_part] {
            tally.add(entry, is_sum);
        }
        self.open.rows.push(SheetRow {
            line: entry.line,
            name: (!entry.name.is_empty()).then(|| entry.name.clone()),
            is_unsure: is_unsure || self.parts.len() > 1,
        });
    }

    pub(super) fn finish(mut self) -> Vec<Section<'a>> {
        self.done.push(self.open);
        self.done
    }
}
