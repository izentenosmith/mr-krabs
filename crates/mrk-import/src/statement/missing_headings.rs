//! The months of the household's workbook that lack a heading: what would be under it is under
//! another there, and nothing in the month says so (DEC-582).

use std::collections::{HashMap, HashSet};

use super::month_sheet::Month;
use mrk_domain::category::normalize_name;

use super::row_names::{RowNames, short_key};
use super::sections::{Section, SheetRow};

/// One bit for each.
type Months = u16;

/// What the year has of a heading.
#[derive(Clone, Copy, Default)]
struct Seen {
    /// The months with its line, but for a summary's.
    months: Months,
    /// Whether it has some amount under it. Nobody was asked about one without any.
    is_used: bool,
}

/// In a month without a heading that most of the others in use have, asks about the rows that no
/// other month has under the heading they are under, and about those that others have under a missing
/// one too.
pub(super) fn ask_where_one_is_missing(months: &mut [Month], names: &RowNames) {
    let mut in_use: Months = 0;
    // By its place here, since a heading can be long and have many rows.
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut headings: Vec<Seen> = Vec::new();
    // As its label is called, and as it is in any month.
    let mut labels: HashMap<(usize, String), Months> = HashMap::new();
    let mut rows: HashMap<(usize, String), Months> = HashMap::new();
    for (number, month) in months.iter().enumerate() {
        for section in &month.sections {
            let place = *places.entry(section.key.clone()).or_insert(headings.len());
            if place == headings.len() {
                headings.push(Seen::default());
            }
            let heading = &mut headings[place];
            if section.is_plain || section.has_amounts_under() {
                heading.months |= 1 << number;
            }
            for row in &section.rows {
                if !row.cells.is_empty() {
                    in_use |= 1 << number;
                    heading.is_used = true;
                }
                // A spare one says nothing of the amounts of the others.
                if row.name.is_some() || !row.cells.is_empty() {
                    let label = label_key(names, section, row);
                    *labels.entry((place, label)).or_default() |= 1 << number;
                    *rows.entry((place, name_key(row))).or_default() |= 1 << number;
                }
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
            let is_asking = |row: &SheetRow| {
                let has = labels.get(&(place, label_key(names, section, row)));
                let is_only_here = has.is_none_or(|has| has & others == 0);
                is_only_here || of_missing.contains(&*name_key(row))
            };
            let asking: Vec<bool> = section.rows.iter().map(is_asking).collect();
            for (row, asks) in section.rows.iter_mut().zip(asking) {
                row.is_unsure |= asks;
            }
        }
    }
}

/// Those without a name count as one.
fn name_key(row: &SheetRow) -> String {
    row.name.as_deref().map(short_key).unwrap_or_default()
}

fn label_key(names: &RowNames, section: &Section, row: &SheetRow) -> String {
    let label = |name: &str| names.shown(name, names.part(name, section.part));
    let label = row.name.as_deref().map(label);
    label.map(|name| normalize_name(&name)).unwrap_or_default()
}
