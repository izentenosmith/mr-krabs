//! The headings of the household's workbook that the user confirms, with what is under each
//! (DEC-576 to DEC-580).

use std::collections::{HashMap, HashSet};

use mrk_money::{Currency, Money};

use super::entries::minor;
use super::headings::Headings;
use super::month_sheet::{Month, Table, headings, months};
use super::row_names::{remarks_key, short_key, without_remarks};
use super::sections::Section;
use super::workbook::count;
use super::{
    HeadingAnswer, HeadingAnswers, ROWS_SHOWN, Refusal, SheetPart, UnusedName, WorkbookHeading,
    WorkbookHeadings,
};

/// Where a line is: its month and its number.
type Place = (usize, u32);

/// What the year has under one heading.
struct Under<'m> {
    at: Place,
    /// The first with amounts, as the file has it.
    name: Option<&'m str>,
    /// Those of that name.
    remarks: String,
    /// Whether another has other remarks, which can say the opposite (DEC-582).
    has_other_remarks: bool,
    /// Without repeating any, and with their keys.
    rows: Vec<&'m str>,
    known: HashSet<String>,
    amounts: usize,
    /// The months with some amount, one bit for each.
    months: u16,
    /// `None` when it is too much to add.
    total: Option<i64>,
    is_twice: bool,
}

/// As the answers so far leave them.
pub(super) fn heading_list(
    tables: &[Table],
    answers: &HeadingAnswers,
    currency: Currency,
) -> Result<WorkbookHeadings, Refusal> {
    let kept = headings(tables, answers, false);
    let months_kept = months(tables, &kept, answers);
    let mut found = list(&months_kept, &kept, currency)?;
    let is_rejected = |key: &str| answers.get(key) == Some(&Some(HeadingAnswer::NotHeading));
    if answers.keys().any(|key| is_rejected(key)) {
        // With what they would have, so that the answer can be changed.
        let all = headings(tables, answers, true);
        let rejected = list(&months(tables, &all, answers), &all, currency)?;
        found.extend(rejected.into_iter().filter(|(_, h)| is_rejected(&h.key)));
        found.sort_by_key(|(at, _)| *at);
    }
    let headings: Vec<WorkbookHeading> = found.into_iter().map(|(_, heading)| heading).collect();
    let unused = unused(&months_kept, &headings);
    Ok(WorkbookHeadings { headings, unused })
}

/// Those with some amount under them, in the file's order.
fn list(
    months: &[Month],
    headings: &Headings,
    currency: Currency,
) -> Result<Vec<(Place, WorkbookHeading)>, Refusal> {
    let mut found: HashMap<&str, Under> = HashMap::new();
    for (number, month) in months.iter().enumerate() {
        let mut in_month = HashSet::new();
        for section in &month.sections {
            let is_used = section.rows.iter().any(|row| !row.cells.is_empty());
            if section.key.is_empty() && !is_used {
                continue;
            }
            let under = found
                .entry(&section.key)
                .or_insert_with(|| Under::new((number, section.line)));
            if is_used {
                under.is_twice |= !in_month.insert(&section.key);
                under.months |= 1 << number;
                under.name_of(section);
                under.add(section, currency)?;
            }
        }
    }
    let found = found.into_iter().filter(|(_, under)| under.amounts > 0);
    let mut list: Vec<(Place, WorkbookHeading)> = found
        .map(|(key, under)| {
            (
                under.at,
                under.listed(key, headings.proposed(key), currency),
            )
        })
        .collect();
    list.sort_by_key(|(at, _)| *at);
    Ok(list)
}

impl<'m> Under<'m> {
    fn new(at: Place) -> Self {
        Self {
            at,
            name: None,
            remarks: String::new(),
            has_other_remarks: false,
            rows: Vec::new(),
            known: HashSet::new(),
            amounts: 0,
            months: 0,
            total: Some(0),
            is_twice: false,
        }
    }

    fn listed(
        &self,
        key: &str,
        proposed: Option<SheetPart>,
        currency: Currency,
    ) -> WorkbookHeading {
        let rows = self.rows.iter().take(ROWS_SHOWN);
        let is_clear = !self.is_twice && !self.has_other_remarks;
        WorkbookHeading {
            key: key.to_owned(),
            name: self.name.map(str::to_owned),
            rows: rows.map(|name| (*name).to_owned()).collect(),
            more_rows: count(self.rows.len().saturating_sub(ROWS_SHOWN)),
            amounts: count(self.amounts),
            months: self.months.count_ones(),
            total: self.total.map(|minor| Money::new(minor, currency.code)),
            // Twice in a month, it may be of both directions.
            proposed: proposed.filter(|_| is_clear).map(HeadingAnswer::Part),
            may_depend: self.is_twice || key.is_empty(),
        }
    }

    /// The rows that no heading has are called as none.
    fn name_of(&mut self, section: &'m Section) {
        let name = section.heading.as_deref();
        let Some(name) = name.filter(|_| !section.key.is_empty()) else {
            return;
        };
        let remarks = remarks_key(name);
        if self.name.is_none() {
            (self.name, self.remarks) = (Some(name), remarks);
        } else {
            self.has_other_remarks |= self.remarks != remarks;
        }
    }

    fn add(&mut self, section: &'m Section, currency: Currency) -> Result<(), Refusal> {
        for row in section.rows.iter().filter(|row| !row.cells.is_empty()) {
            match row.name.as_deref().map(without_remarks) {
                Some(name) if self.known.insert(short_key(name)) => self.rows.push(name),
                Some(_) => {}
                // The user can only be told to write a name.
                None if section.heading.is_none() => return Err(Refusal::DaysUnreadable),
                None => {}
            }
            self.amounts += row.cells.len();
            for (_, _, cell) in &row.cells {
                let amount = minor(cell, currency).unwrap_or(0);
                self.total = self.total.and_then(|total| total.checked_add(amount));
            }
        }
        Ok(())
    }
}

/// The names without amounts all year that are no heading of the list and no sum, once each.
fn unused(months: &[Month], headings: &[WorkbookHeading]) -> Vec<UnusedName> {
    let rows = months
        .iter()
        .flat_map(|m| &m.sections)
        .flat_map(|s| &s.rows);
    let used = rows.filter(|row| !row.cells.is_empty());
    let used = used.filter_map(|row| row.name.as_deref().map(short_key));
    let mut known: HashSet<String> = used.collect();
    known.extend(headings.iter().map(|heading| heading.key.clone()));
    let mut unused = Vec::new();
    for month in months {
        let mut names: Vec<(u32, &str)> = month
            .unused
            .iter()
            .map(|unused| (unused.line, unused.name.as_str()))
            .collect();
        // A heading with nothing under it is one more of them.
        let sections = month.sections.iter().filter(|s| !s.key.is_empty());
        names.extend(sections.filter_map(|s| Some((s.line, s.heading.as_deref()?))));
        names.sort_unstable();
        for (_, name) in names {
            let key = short_key(name);
            if known.insert(key.clone()) {
                let name = without_remarks(name).to_owned();
                unused.push(UnusedName { key, name });
            }
        }
    }
    unused
}
