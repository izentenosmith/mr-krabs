//! The sections of a month of the household's workbook: what is under each heading, and under none
//! (DEC-576 to DEC-580).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::entries::{DayCell, Days, Entry};
use super::formulas::Refers;
use super::grid::Line;
use super::headings::is_plain;
use super::sums::{SumOfRows, Tally};
use super::words::{first_part, is_called_a_sum};

/// The rows under a heading, or those that no heading has.
pub(super) struct Section<'a> {
    /// Its heading's. Empty for the rows that none has.
    pub(super) key: String,
    /// The last heading so far, which its rows without a name are called as.
    pub(super) heading: Option<Rc<str>>,
    /// Where it begins.
    pub(super) line: u32,
    /// Whether its line is a heading even if it has nothing under it.
    pub(super) is_plain: bool,
    /// `None` when nobody has said it, or it depends on the row.
    pub(super) part: Option<SheetPart>,
    pub(super) rows: Vec<SheetRow<'a>>,
}

pub(super) struct SheetRow<'a> {
    pub(super) line: &'a Line,
    pub(super) name: Option<Rc<str>>,
    /// Those of its days with more than a 0 or a dash.
    pub(super) cells: Vec<DayCell<'a>>,
    /// Whether the user must say what it is.
    pub(super) is_unsure: bool,
}

impl Section<'_> {
    /// Whether some row has amounts, without its heading's own and those called a sum.
    pub(super) fn has_amounts_under(&self) -> bool {
        let is_sum = |name: &str| is_called_a_sum(&normalize_name(name));
        let mut rows = self.rows.iter().filter(|row| !row.cells.is_empty());
        rows.any(|row| row.line.number != self.line && !row.name.as_deref().is_some_and(is_sum))
    }
}

/// The sections of a month, as its lines are gone through.
pub(super) struct Sections<'e, 'a> {
    done: Vec<Section<'a>>,
    open: Section<'a>,
    /// The lines of its rows that have something, in order, without its heading's.
    used_lines: Vec<i64>,
    /// Its heading's line, if it has typed amounts.
    own: Option<&'e Entry<'a>>,
    /// Headings whose amounts were what their rows add up to.
    subtotals: usize,
    /// That of the rows that no heading has.
    part_of_none: Option<SheetPart>,
    /// Where the first row of days is: what is above it is of no section.
    days_line: u32,
    of_section: Tally,
    of_sheet: Tally,
    of_parts: HashMap<SheetPart, Tally>,
    /// Of the sections before, by their days: one with more than one row, if there is.
    earlier: HashMap<Days, SumOfRows>,
    /// Those with something that was lost, which their days alone don't tell.
    earlier_inexact: Vec<SumOfRows>,
    /// The totals of those with more than one.
    earlier_totals: HashSet<i64>,
    /// How many more times a row can be compared with one of `earlier_inexact`.
    steps: u32,
}

/// Most of those comparisons in a sheet. An ordinary year of 20,000 rows needs fewer; past them, a
/// row may be a sum, and asks.
const MOST_STEPS: u32 = 200_000;

impl<'e, 'a> Sections<'e, 'a> {
    pub(super) fn new(days_line: u32, part_of_none: Option<SheetPart>) -> Self {
        Self {
            done: Vec::new(),
            open: Section {
                key: String::new(),
                heading: None,
                line: 0,
                is_plain: false,
                part: part_of_none,
                rows: Vec::new(),
            },
            used_lines: Vec::new(),
            own: None,
            subtotals: 0,
            part_of_none,
            days_line,
            of_section: Tally::default(),
            of_sheet: Tally::default(),
            of_parts: HashMap::new(),
            earlier: HashMap::new(),
            earlier_inexact: Vec::new(),
            earlier_totals: HashSet::new(),
            steps: MOST_STEPS,
        }
    }

    pub(super) fn heading(&mut self, entry: &Entry, part: Option<SheetPart>) {
        self.start(Section {
            key: entry.short_key.clone(),
            heading: Some(entry.name.clone()),
            line: entry.line.number,
            is_plain: is_plain(entry),
            part,
            rows: Vec::new(),
        });
    }

    /// What the heading of the open section has typed on its days. It is a row that may be the sum of
    /// the others, which is known at the section's end.
    pub(super) fn own_amounts(&mut self, entry: &'e Entry<'a>) {
        self.row(entry, true, true);
        // The other rows can be added up without it.
        self.used_lines.clear();
        self.own = Some(entry);
    }

    /// The heading's amounts are left out only if they are what all its rows add up to, and none of
    /// them is unread. If not, they are one more row, and nobody says what they are.
    fn settle_own(&mut self) {
        let Some(own) = self.own.take() else { return };
        if own.unread != 0 || !self.of_section.is_of_others(own) {
            return;
        }
        self.subtotals += 1;
        self.open.rows.remove(0);
        for tally in self.tallies_of_open() {
            tally.take_out(own);
        }
    }

    /// Those that have the rows of the open section.
    fn tallies_of_open(&mut self) -> impl Iterator<Item = &mut Tally> {
        let part = self.open.part;
        let of_part = part.map(|part| self.of_parts.entry(part).or_default());
        let tallies = [&mut self.of_section, &mut self.of_sheet];
        tallies.into_iter().chain(of_part)
    }

    /// After a line that closes a section, nobody says what comes until the next heading.
    pub(super) fn close(&mut self, entry: &Entry) {
        self.start(Section {
            key: String::new(),
            heading: self.open.heading.clone(),
            line: entry.line.number,
            is_plain: false,
            part: self.part_of_none,
            rows: Vec::new(),
        });
    }

    fn start(&mut self, next: Section<'a>) {
        self.settle_own();
        self.used_lines.clear();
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

    /// Whether a line ends the open section: it is called a sum, or calculated from, or equal to, all
    /// its rows, whatever its saved result. A sum of the rows below it doesn't.
    pub(super) fn is_closed_by(&self, entry: &Entry) -> bool {
        is_called_a_sum(&entry.key)
            || !matches!(entry.refers, None | Some(Refers::SumOfBelow))
                && self.is_calculated_from_all(entry)
            || self.is_sum_of_all(entry)
    }

    /// From rows of other sections too, it says nothing of this one alone.
    fn is_calculated_from_all(&self, entry: &Entry) -> bool {
        let Some(sources) = &entry.sources else {
            return true;
        };
        let own = i64::from(entry.line.number);
        let is_outside = |(first, last): &(i64, i64)| {
            let begins = i64::from(self.open.line).max(i64::from(self.days_line) + 1);
            *last > own || *first < begins && *last > i64::from(self.days_line)
        };
        // Calculated from the only row there is, it may be its tip.
        let is_named = |line: i64| sources.iter().any(|(a, b)| (*a..=*b).contains(&line));
        let has_own = || self.own.is_some_and(|own| is_named(own.line.number.into()));
        let can_be_all = self.used_lines.len() > 1
            || has_own()
            || entry.refers == Some(Refers::SumOfAbove)
            || !entry.has_amounts;
        // Both are in order, and no row is in two runs.
        let up_to = |line: i64| self.used_lines.partition_point(|used| *used <= line);
        let named = sources
            .iter()
            .map(|(first, last)| up_to(*last) - up_to(first - 1));
        let is_from_all = || named.sum::<usize>() == self.used_lines.len();
        sources.iter().any(is_outside) || can_be_all && !self.used_lines.is_empty() && is_from_all()
    }

    /// Of the open section or of the sheet.
    fn is_sum_of_all(&self, entry: &Entry) -> bool {
        [&self.of_section, &self.of_sheet].iter().any(|tally| {
            let sums = [&tally.rows, &tally.all];
            sums.iter().any(|sum| {
                let is_equal = match entry.has_amounts {
                    true => sum.is(entry),
                    false => entry.is_only_a_total() && entry.total == Some(sum.total),
                };
                sum.rows > 1 && is_equal
            })
        })
    }

    /// Whether these days are the sum of rows before them: of a section, of all those of a part or
    /// of the sheet.
    pub(super) fn adds_up(&mut self, entry: &Entry) -> bool {
        let is_sum = |sum: &SumOfRows| sum.is(entry);
        if self.tallies().any(|tally| tally.is(entry))
            || self.earlier.get(&entry.days).is_some_and(is_sum)
        {
            return true;
        }
        let compared = u32::try_from(self.earlier_inexact.len()).unwrap_or(u32::MAX);
        let Some(left) = self.steps.checked_sub(compared) else {
            return true;
        };
        self.steps = left;
        self.earlier_inexact.iter().any(is_sum)
    }

    /// The same of a line that only has its total.
    pub(super) fn adds_up_totals(&self, entry: &Entry) -> bool {
        let Some(total) = entry.total.filter(|_| entry.is_only_a_total()) else {
            return false;
        };
        let mut sums = self.tallies().map(|tally| &tally.rows);
        sums.any(|sum| sum.rows > 1 && sum.total == total) || self.earlier_totals.contains(&total)
    }

    /// Of the open section, of each part and of the sheet.
    fn tallies(&self) -> impl Iterator<Item = &Tally> {
        let parts = self.of_parts.values();
        parts.chain([&self.of_section, &self.of_sheet])
    }

    /// Whether its name says a part of the other direction (DEC-585).
    fn is_of_other_direction(&self, entry: &Entry) -> bool {
        let is_income = |part: SheetPart| part == SheetPart::Income;
        let parts = first_part(&entry.short_key).zip(self.open.part);
        parts.is_some_and(|(said, of_section)| is_income(said) != is_income(of_section))
    }

    pub(super) fn row(&mut self, entry: &Entry<'a>, is_unsure: bool, may_be_sum: bool) {
        let is_unsure = is_unsure || self.is_of_other_direction(entry);
        for tally in self.tallies_of_open() {
            tally.add(entry, may_be_sum);
        }
        if entry.has_amounts || entry.is_only_a_total() {
            self.used_lines.push(entry.line.number.into());
        }
        self.open.rows.push(SheetRow {
            line: entry.line,
            name: (!entry.name.is_empty()).then(|| entry.name.clone()),
            cells: entry.cells.clone(),
            is_unsure,
        });
    }

    /// The sections, and how many headings had amounts that are what their rows add up to.
    pub(super) fn finish(mut self) -> (Vec<Section<'a>>, usize) {
        self.settle_own();
        self.done.push(self.open);
        (self.done, self.subtotals)
    }
}
