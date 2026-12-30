//! The months of the household's workbook that lack a heading: what would be under it is under
//! another there, and nothing in the month says so (DEC-582, DEC-585).

use std::collections::{BTreeSet, HashMap, HashSet};

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::month_sheet::Month;
use super::row_names::{RowNames, short_key};
use super::sections::{Section, SheetRow};

/// One bit for each.
type Months = u16;

/// What the year has of a heading, or of the rows that none has.
struct Seen {
    /// Its lines in each month, but for a summary's.
    lines: [u32; 12],
    /// Whether it has some amount under it. Nobody was asked about one without any.
    is_used: bool,
    part: Option<SheetPart>,
}

/// Asks about the rows of a month where a heading of another part is there fewer times than in most
/// of the others in use: those that no month with more of it has under the heading they are under, and
/// those that others have under the missing one too.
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
                headings.push(Seen {
                    lines: [0; 12],
                    is_used: false,
                    part: section.part,
                });
            }
            let heading = &mut headings[place];
            // What no heading has can't lack its line.
            let is_heading = !section.key.is_empty();
            if is_heading && (section.is_plain || section.has_amounts_under()) {
                heading.lines[number] += 1;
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
    headings
        .iter_mut()
        .filter(|h| !h.is_used)
        .for_each(|h| h.lines = [0; 12]);
    for (number, month) in months.iter_mut().enumerate() {
        let others = in_use & !(1 << number);
        // Those with more of a heading's lines than this month, if they are most.
        let with_more = |heading: &Seen| {
            let more = (0..12).filter(|at| heading.lines[*at] > heading.lines[number]);
            let more = more.fold(0, |months: Months, at| months | 1 << at) & others;
            (more.count_ones() * 2 > others.count_ones()).then_some(more)
        };
        let missing: Vec<(usize, Months)> = headings
            .iter()
            .enumerate()
            .filter_map(|(place, heading)| Some((place, with_more(heading)?)))
            .collect();
        if missing.is_empty() {
            continue;
        }
        for part in [SheetPart::Income, SheetPart::Expense, SheetPart::Savings] {
            // Under one of the same part everything would be the same.
            let of_others = missing
                .iter()
                .filter(|(at, _)| headings[*at].part != Some(part));
            let (missing, with_more): (HashSet<usize>, BTreeSet<Months>) =
                of_others.copied().unzip();
            if missing.is_empty() {
                continue;
            }
            let of_missing = rows
                .iter()
                .filter(|((place, _), has)| missing.contains(place) && *has & others != 0);
            let of_missing: HashSet<&str> =
                of_missing.map(|((_, name), _)| name.as_str()).collect();
            // By the months that have a label: there are far fewer of them than of rows.
            let mut proven: HashMap<Months, bool> = HashMap::new();
            // One that depends on the row asks already.
            let sections = month.sections.iter_mut().filter(|s| s.part == Some(part));
            for section in sections {
                let place = places[&section.key];
                let mut is_asking = |row: &SheetRow| {
                    let has = labels.get(&(place, label_key(names, section, row)));
                    let has = has.copied().unwrap_or_default();
                    let is_proven = *proven
                        .entry(has)
                        .or_insert_with(|| with_more.iter().all(|months| has & months != 0));
                    !is_proven || of_missing.contains(&*name_key(row))
                };
                let asking: Vec<bool> = section.rows.iter().map(&mut is_asking).collect();
                for (row, asks) in section.rows.iter_mut().zip(asking) {
                    row.is_unsure |= asks;
                }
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
