//! Which names of the household's workbook are headings, seen over its whole year, and the part that
//! is proposed for each (DEC-576 to DEC-580, DEC-582).

use std::collections::{HashMap, HashSet};

use super::entries::{Entry, Place};
use super::formulas::Refers;
use super::words::{
    begins_with_a_part, has_unknown_words, is_called_a_sum, part_proposed, part_said,
};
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
    calculated_days: u32,
}

/// A name that is a heading.
struct Heading {
    /// What its words say, if nothing else it has makes it doubtful.
    said: Option<SheetPart>,
    /// Whether it is one only if it has amounts under it: most of its lines have amounts of their own,
    /// but it says a part (DEC-582).
    needs_rows: bool,
}

/// Those of the year, by their short key, as the answers so far leave them.
pub(super) struct Headings(HashMap<String, Heading>);

impl Headings {
    /// Of every line of the year. `with_rejected` has those that the user said are none.
    pub(super) fn of<'e, 'a: 'e>(
        entries: impl Iterator<Item = &'e Entry<'a>>,
        answers: &HeadingAnswers,
        with_rejected: bool,
    ) -> Self {
        let mut names: HashMap<&str, Seen> = HashMap::new();
        // What is above the days with amounts is a summary's too.
        let can_be = |e: &&Entry| {
            !e.short_key.is_empty() && !is_called_a_sum(&e.short_key) && e.place != Place::Above
        };
        for entry in entries.filter(can_be) {
            let seen = names.entry(&entry.short_key).or_default();
            seen.looks_like_heading |= entry.looks_like_heading;
            seen.is_known |= entry.is_known_heading;
            let of_line = match entry.beside {
                _ if entry.refers == Some(Refers::SumOfAbove) => continue,
                Beside::Nothing | Beside::SumOfBelow => &mut seen.free,
                // A summary's, which doesn't stop another line from being a heading.
                _ if is_calculated(entry) && !entry.has_amounts => &mut seen.calculated_totals,
                Beside::Something if is_calculated(entry) => &mut seen.calculated_days,
                Beside::Something => &mut seen.something,
                Beside::EmptyTotal | Beside::OtherTotal => &mut seen.totals,
                Beside::EmptyTotalOfNothing => &mut seen.empty_totals_of_nothing,
            };
            *of_line += 1;
        }
        let headings = names.into_iter().filter_map(|(key, seen)| {
            let answer = answers.get(key);
            let is_rejected = answer == Some(&Some(HeadingAnswer::NotHeading));
            let is_chosen = answer.is_some() && !is_rejected && seen.something == 0;
            let is_heading = seen.is_heading(key) || is_chosen;
            let has_own = seen.something + seen.calculated_days > 0;
            let says_a_part = seen.looks_like_heading && has_own && begins_with_a_part(key);
            let heading = Heading {
                said: seen.said(key).filter(|_| is_heading),
                // Once it has a part, its own amounts keep it.
                needs_rows: !is_heading && (is_rejected || answer.is_none()),
            };
            let is_left_out = is_rejected && !with_rejected;
            (!is_left_out && (is_heading || says_a_part)).then(|| (key.to_owned(), heading))
        });
        Self(headings.collect())
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    pub(super) fn need_rows(&self) -> bool {
        self.0.values().any(|heading| heading.needs_rows)
    }

    /// Without those that need amounts under them and aren't in `used`.
    pub(super) fn only_used(mut self, used: &HashSet<&str>) -> Self {
        let is_kept = |key: &str, heading: &Heading| !heading.needs_rows || used.contains(key);
        self.0.retain(|key, heading| is_kept(key, heading));
        self
    }

    pub(super) fn said(&self, key: &str) -> Option<SheetPart> {
        self.0.get(key)?.said
    }

    /// Nothing for a name with a word that isn't known (DEC-582).
    pub(super) fn proposed(&self, key: &str) -> Option<SheetPart> {
        self.said(key).filter(|_| !has_unknown_words(key))
    }

    /// Whether each of a month's lines begins a heading's section. One that is calculated from others
    /// does when it is in the heading's place: below the days, in a month without another line for it.
    pub(super) fn begin_at(&self, entries: &[Entry]) -> Vec<bool> {
        let can_begin = |entry: &Entry| {
            let is_other = entry.refers == Some(Refers::SumOfAbove) || entry.place == Place::Above;
            self.has(&entry.short_key) && !is_other
        };
        let written = entries.iter().filter(|e| can_begin(e) && !is_calculated(e));
        let written: HashSet<&str> = written.map(|entry| entry.short_key.as_str()).collect();
        let is_in_place =
            |entry: &Entry| entry.place == Place::Below && !written.contains(&*entry.short_key);
        let begins =
            |entry: &Entry| can_begin(entry) && (!is_calculated(entry) || is_in_place(entry));
        entries.iter().map(begins).collect()
    }

    /// Whether a line that begins no section says a heading's name again, calculated: it may be a
    /// summary's or the heading itself, so nobody knows what is under it.
    pub(super) fn is_repeated_by(&self, entry: &Entry) -> bool {
        self.has(&entry.short_key) && is_calculated(entry) && entry.place == Place::Below
    }
}

/// Whether a line that begins a section is a heading even with nothing under it, and not a summary's:
/// it is below the days and has no total but that of its rows.
pub(super) fn is_plain(entry: &Entry) -> bool {
    let has_other = matches!(entry.beside, Beside::OtherTotal | Beside::Something);
    entry.place == Place::Below && !has_other && !is_calculated(entry)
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

    fn said(&self, key: &str) -> Option<SheetPart> {
        if self.totals > 0 || self.is_only_calculated() {
            return None;
        }
        match self.something {
            0 => part_proposed(key),
            // Then it may be what the rows are, and not what they are under.
            _ => part_said(key),
        }
    }
}
