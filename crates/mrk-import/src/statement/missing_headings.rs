//! The months of the household's workbook that lack a heading: what would be under it is under
//! another there, and nothing in the month says so (DEC-582).

use std::collections::{HashMap, HashSet};

use super::month_sheet::Month;
use super::row_names::short_key;
use super::sections::SheetRow;

/// One bit for each.
type Months = u16;

/// What the year has of a heading.
#[derive(Clone, Copy, Default)]
struct Seen {
    /// The months with its line.
    months: Months,
    /// Whether it has some amount under it. Nobody was asked about one without any.
    is_used: bool,
}

/// In a month without a heading that most of the others in use have, asks about the rows that no
/// other month has under the heading they are under, and about those that others have under a missing
/// one too.
pub(super) fn ask_where_one_is_missing(months: &mut [Month]) {
    let mut in_use: Months = 0;
    // By its place here, since a heading can be long and have many rows.
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut headings: Vec<Seen> = Vec::new();
    let mut rows: HashMap<(usize, String), Months> = HashMap::new();
    for (number, month) in months.iter().enumerate() {
        for section in &month.sections {
            let place = *places.entry(section.key.clone()).or_insert(headings.len());
            if place == headings.len() {
                headings.push(Seen::default());
            }
            let heading = &mut headings[place];
            heading.months |= 1 << number;
            for row in &section.rows {
                if !row.cells.is_empty() {
                    in_use |= 1 << number;
                    heading.is_used = true;
                }
                *rows.entry((place, key_of(row))).or_default() |= 1 << number;
            }
        }
    }
    for (number, month) in months.iter_mut().enumerate() {
        let others = in_use & !(1 << number);
        let most_have = |has: Months| (has & others).count_ones() * 2 > others.count_ones();
        let is_missing = |(key, place): (&String, &usize)| {
            let Seen { months, is_used } = headings[*place];
            // What no heading has can't lack its line.
            let is_heading = !key.is_empty() && is_used;
            (is_heading && months & 1 << number == 0 && most_have(months)).then_some(*place)
        };
        let missing: HashSet<usize> = places.iter().filter_map(is_missing).collect();
        if missing.is_empty() {
            continue;
        }
        let of_missing = rows
            .iter()
            .filter(|((place, _), has)| missing.contains(place) && *has & others != 0);
        let of_missing: HashSet<&str> = of_missing.map(|((_, name), _)| name.as_str()).collect();
        for section in &mut month.sections {
            let place = places[&section.key];
            for row in &mut section.rows {
                let name = key_of(row);
                let is_of_missing = of_missing.contains(&*name);
                let has = rows.get(&(place, name)).copied().unwrap_or_default();
                row.is_unsure |= is_of_missing || has & others == 0;
            }
        }
    }
}

/// Those without a name count as one.
fn key_of(row: &SheetRow) -> String {
    row.name.as_deref().map(short_key).unwrap_or_default()
}
