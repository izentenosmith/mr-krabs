//! Which names of the household's workbook are headings, seen over its whole year, and the part that
//! is proposed for each (DEC-576 to DEC-580).

use std::collections::HashMap;

use super::entries::{Entry, Place};
use super::formulas::Refers;
use super::words::{is_called_a_sum, part_proposed, part_said};
use super::{HeadingAnswer, HeadingAnswers, SheetPart};

/// What a line has beside its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beside {
    /// Nothing, or a stray 0 on a day.
    Nothing,
    /// Only a total that is 0, a dash or a formula without a result.
    EmptyTotal,
    /// The same, with no amounts below it either.
    EmptyTotalOfNothing,
    /// What the rows below it add up to.
    SumOfBelow,
    /// Another total.
    OtherTotal,
    /// Something on a day, as an ordinary row, even if it can't be read.
    Something,
}

/// How many lines of a name have each thing, in the year.
#[derive(Default)]
struct Seen {
    looks_like_heading: bool,
    is_known: bool,
    free: u32,
    totals: u32,
    empty_totals_of_nothing: u32,
    something: u32,
    calculated_totals: u32,
}

struct Heading {
    /// What its words say, if nothing else it has makes it doubtful.
    proposed: Option<SheetPart>,
    /// Whether even its calculated totals begin it: it has no other lines.
    is_only_calculated: bool,
}

/// The names that are headings, by their short key, as the answers so far leave them.
pub(super) struct Headings(HashMap<String, Heading>);

impl Headings {
    /// Of every line of the year. `with_rejected` has those that the user said are none.
    pub(super) fn of<'e, 'a: 'e>(
        entries: impl Iterator<Item = &'e Entry<'a>>,
        answers: &HeadingAnswers,
        with_rejected: bool,
    ) -> Self {
        let mut names: HashMap<&str, Seen> = HashMap::new();
        for entry in entries.filter(|e| !e.short_key.is_empty() && !is_called_a_sum(&e.short_key)) {
            let seen = names.entry(&entry.short_key).or_default();
            seen.looks_like_heading |= entry.looks_like_heading;
            seen.is_known |= entry.is_known_heading;
            let of_line = match entry.beside {
                _ if entry.refers == Some(Refers::SumOfAbove) => continue,
                Beside::Nothing | Beside::SumOfBelow => &mut seen.free,
                // A summary's, which doesn't stop another line from being a heading.
                _ if is_calculated(entry) && !entry.has_amounts => &mut seen.calculated_totals,
                Beside::Something if is_calculated(entry) => continue,
                Beside::Something => &mut seen.something,
                Beside::EmptyTotal | Beside::OtherTotal => &mut seen.totals,
                Beside::EmptyTotalOfNothing => &mut seen.empty_totals_of_nothing,
            };
            *of_line += 1;
        }
        let headings = names.into_iter().filter_map(|(key, seen)| {
            let answer = answers.get(key);
            let is_heading = match answer {
                Some(Some(HeadingAnswer::NotHeading)) => with_rejected && seen.is_heading(key),
                Some(_) => seen.is_heading(key) || seen.something == 0,
                None => seen.is_heading(key),
            };
            is_heading.then(|| (key.to_owned(), seen.heading(key)))
        });
        Self(headings.collect())
    }

    pub(super) fn proposed(&self, key: &str) -> Option<SheetPart> {
        self.0.get(key)?.proposed
    }

    /// Whether a line begins a heading's section.
    pub(super) fn begin_at(&self, entry: &Entry) -> bool {
        let Some(heading) = self.0.get(&entry.short_key) else {
            return false;
        };
        entry.refers != Some(Refers::SumOfAbove)
            && (!is_calculated(entry) || heading.is_only_calculated && !entry.has_amounts)
    }
}

/// Whether it comes from other rows, and isn't what those below it add up to.
fn is_calculated(entry: &Entry) -> bool {
    let is_so = matches!(entry.refers, Some(Refers::Otherwise | Refers::Elsewhere));
    is_so && entry.beside != Beside::SumOfBelow && entry.place != Place::OfDays
}

impl Seen {
    /// It has nothing beside it in most of its lines (DEC-580). A total of its own is a row's,
    /// unless the name is known and nothing else says that it is one.
    fn is_heading(&self, key: &str) -> bool {
        let totals = self.totals + self.empty_totals_of_nothing;
        let is_known = self.is_known && (self.something == 0 || part_said(key).is_some());
        let (free, other) = match is_known {
            true => (self.free + totals, self.something),
            false if self.free > 0 => (self.free, self.something + self.totals),
            false => (0, self.something + totals),
        };
        self.looks_like_heading && (free > other || self.is_only_calculated() && self.is_known)
    }

    fn is_only_calculated(&self) -> bool {
        let others = [
            self.free,
            self.totals,
            self.empty_totals_of_nothing,
            self.something,
        ];
        self.calculated_totals > 0 && others.iter().all(|lines| *lines == 0)
    }

    fn heading(&self, key: &str) -> Heading {
        let is_only_calculated = self.is_only_calculated();
        let is_doubtful = self.totals > 0 || is_only_calculated;
        let proposed = match self.something {
            0 => part_proposed(key),
            // Then it may be what the rows are, and not what they are under.
            _ => part_said(key),
        };
        Heading {
            proposed: proposed.filter(|_| !is_doubtful),
            is_only_calculated,
        }
    }
}
