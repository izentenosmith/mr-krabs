//! The sections of a month of the household's workbook: what is under each heading, and under none
//! (DEC-576 to DEC-580).

use std::collections::{HashMap, HashSet};

use super::SheetPart;
use super::entries::{DayCell, Days, Entry};
use super::formulas::Refers;
use super::grid::Line;
use super::headings::is_called_a_sum;
use super::sums::{SumOfRows, Tally};

/// The rows under a heading, or those that no heading has.
pub(super) struct Section<'a> {
    /// Its heading's. Empty for the rows that none has.
    pub(super) key: String,
    /// The last heading so far, which its rows without a name are called as.
    pub(super) heading: Option<String>,
    /// Where it begins.
    pub(super) line: u32,
    /// `None` when nobody has said it, or it depends on the row.
    pub(super) part: Option<SheetPart>,
    pub(super) rows: Vec<SheetRow<'a>>,
}

pub(super) struct SheetRow<'a> {
    pub(super) line: &'a Line,
    pub(super) name: Option<String>,
    /// Those of its days with more than a 0 or a dash.
    pub(super) cells: Vec<DayCell<'a>>,
    /// Whether the user must say what it is.
    pub(super) is_unsure: bool,
    has_total: bool,
}

/// The sections of a month, as its lines are gone through.
pub(super) struct Sections<'a> {
    done: Vec<Section<'a>>,
    open: Section<'a>,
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
}

impl<'a> Sections<'a> {
    pub(super) fn new(days_line: u32, part_of_none: Option<SheetPart>) -> Self {
        Self {
            done: Vec::new(),
            open: Section {
                key: String::new(),
                heading: None,
                line: 0,
                part: part_of_none,
                rows: Vec::new(),
            },
            part_of_none,
            days_line,
            of_section: Tally::default(),
            of_sheet: Tally::default(),
            of_parts: HashMap::new(),
            earlier: HashMap::new(),
            earlier_inexact: Vec::new(),
            earlier_totals: HashSet::new(),
        }
    }

    pub(super) fn heading(&mut self, entry: &Entry, part: Option<SheetPart>) {
        self.start(Section {
            key: entry.short_key.clone(),
            heading: Some(entry.name.clone()),
            line: entry.line.number,
            part,
            rows: Vec::new(),
        });
    }

    /// After a line that closes a section, nobody says what comes until the next heading.
    pub(super) fn close(&mut self, entry: &Entry) {
        self.start(Section {
            key: String::new(),
            heading: self.open.heading.clone(),
            line: entry.line.number,
            part: self.part_of_none,
            rows: Vec::new(),
        });
    }

    fn start(&mut self, next: Section<'a>) {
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
    /// its rows, whatever its saved result.
    pub(super) fn is_closed_by(&self, entry: &Entry) -> bool {
        is_called_a_sum(&entry.key)
            || entry.refers.is_some() && self.is_calculated_from_all(entry)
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
        let has_something = |row: &&SheetRow| row.has_total || !row.cells.is_empty();
        let rows = self.open.rows.iter().filter(has_something);
        let mut lines = rows.map(|row| i64::from(row.line.number)).peekable();
        let is_source = |line: i64| {
            let mut sources = sources.iter();
            sources.any(|(first, last)| (*first..=*last).contains(&line))
        };
        // Calculated from the only row there is, it may be its tip.
        let can_be_all = lines.clone().nth(1).is_some()
            || entry.refers == Some(Refers::SumOfAbove)
            || !entry.has_amounts;
        sources.iter().any(is_outside)
            || can_be_all && lines.peek().is_some() && lines.all(is_source)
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
    pub(super) fn adds_up(&self, entry: &Entry) -> bool {
        let is_sum = |sum: &SumOfRows| sum.is(entry);
        self.tallies().any(|tally| tally.is(entry))
            || self.earlier.get(&entry.days).is_some_and(is_sum)
            || self.earlier_inexact.iter().any(is_sum)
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

    pub(super) fn row(&mut self, entry: &Entry<'a>, is_unsure: bool, may_be_sum: bool) {
        let of_part = self
            .open
            .part
            .map(|part| self.of_parts.entry(part).or_default());
        for tally in [&mut self.of_section, &mut self.of_sheet]
            .into_iter()
            .chain(of_part)
        {
            tally.add(entry, may_be_sum);
        }
        self.open.rows.push(SheetRow {
            line: entry.line,
            name: (!entry.name.is_empty()).then(|| entry.name.clone()),
            cells: entry.cells.clone(),
            is_unsure,
            has_total: entry.is_only_a_total(),
        });
    }

    pub(super) fn finish(mut self) -> Vec<Section<'a>> {
        self.done.push(self.open);
        self.done
    }
}
