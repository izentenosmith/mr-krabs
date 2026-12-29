//! How the rows of the household's workbook are called all year, when its sheets add remarks to
//! their names (DEC-565).

use std::collections::{HashMap, HashSet};

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::month_sheet::Month;

/// Which names can't lose their remarks, and which part each one has.
pub(super) struct RowNames {
    /// The key without remarks, and the part, of rows that would be taken for one another.
    ambiguous: HashSet<(String, Option<SheetPart>)>,
    /// Those that its headings say, by the key without remarks.
    parts: HashMap<String, Vec<SheetPart>>,
}

impl RowNames {
    pub(super) fn of(months: &[Month]) -> Self {
        let mut parts: HashMap<String, Vec<SheetPart>> = HashMap::new();
        let sections = || months.iter().flat_map(|month| &month.sections);
        // Nobody was asked about a heading without amounts.
        let used = sections().filter(|s| s.rows.iter().any(|row| !row.cells.is_empty()));
        let used: HashSet<&str> = used.map(|section| section.key.as_str()).collect();
        let answered = sections().filter(|section| used.contains(&*section.key));
        for (part, section) in answered.filter_map(|s| Some((s.part?, s))) {
            for name in section.rows.iter().filter_map(|row| row.name.as_deref()) {
                let known = parts.entry(short_key(name)).or_default();
                if !known.contains(&part) {
                    known.push(part);
                }
            }
        }
        let mut names = Self {
            ambiguous: HashSet::new(),
            parts,
        };
        for month in months {
            // The whole name that each one without remarks comes from.
            let mut whole = HashMap::new();
            let rows = month
                .sections
                .iter()
                .flat_map(|s| s.rows.iter().map(|r| (s.part, r)));
            for (part, row) in rows {
                let Some(name) = &row.name else { continue };
                let short = (short_key(name), names.part(name, part));
                let name = normalize_name(name);
                if *whole.entry(short.clone()).or_insert_with(|| name.clone()) != name {
                    names.ambiguous.insert(short);
                }
            }
        }
        names
    }

    /// The part of a row: its heading's or, when that depends on the row, the only one that its
    /// name has under others.
    pub(super) fn part(&self, name: &str, of_heading: Option<SheetPart>) -> Option<SheetPart> {
        let known = || match self.parts.get(&short_key(name)).map(Vec::as_slice) {
            Some([part]) => Some(*part),
            _ => None,
        };
        of_heading.or_else(known)
    }

    /// Without its remarks, unless two rows of a month would then have the same name.
    pub(super) fn shown(&self, name: &str, part: Option<SheetPart>) -> String {
        let short = without_remarks(name);
        match self.ambiguous.contains(&(short_key(name), part)) {
            true => name.to_owned(),
            false => short.to_owned(),
        }
    }
}

/// What a name is known by, all year.
pub(super) fn short_key(name: &str) -> String {
    normalize_name(without_remarks(name))
}

/// Cuts every remark in brackets and every `$ amount` at the end of a name, if anything is left.
pub(super) fn without_remarks(name: &str) -> &str {
    split_remarks(name).0
}

/// What its remarks in brackets say, to tell them apart.
pub(super) fn remarks_key(name: &str) -> String {
    normalize_name(&split_remarks(name).1.concat())
}

/// A name without its remarks, and those in brackets, from the last to the first.
fn split_remarks(name: &str) -> (&str, Vec<&str>) {
    let (mut short, mut remarks) = (name.trim(), Vec::new());
    loop {
        let before = before_brackets(short);
        let remark = before.map(|before| &short[before.len()..]);
        let Some(shorter) = before.or_else(|| before_amount(short)) else {
            return (short, remarks);
        };
        let shorter = shorter.trim_end();
        if shorter.is_empty() {
            return (name.trim(), Vec::new());
        }
        remarks.extend(remark);
        short = shorter;
    }
}

fn before_brackets(name: &str) -> Option<&str> {
    let mut open = 0_u32;
    for (at, c) in name.ends_with(')').then(|| name.char_indices().rev())? {
        match c {
            ')' => open += 1,
            '(' if open == 1 => return Some(&name[..at]),
            '(' => open -= 1,
            _ => {}
        }
    }
    None
}

/// The `$` of `US$` is part of another currency's mark.
fn before_amount(name: &str) -> Option<&str> {
    let (before, amount) = name.rsplit_once('$')?;
    let amount = amount.trim_start();
    let is_amount = amount.starts_with(|c: char| c.is_ascii_digit())
        && amount
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
    (is_amount && !before.ends_with(char::is_alphanumeric)).then_some(before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_ends_a_name_is_a_remark() {
        for (name, short) in [
            ("Bici ($ 9.990 c/cuota (x3))", "Bici"),
            ("Bici (azul) $ 9.990 (pagada)", "Bici"),
            ("Bici azul)", "Bici azul)"),
            ("Bici (azul", "Bici (azul"),
            ("Bici (azul) grande", "Bici (azul) grande"),
            ("Bici US$ 90", "Bici US$ 90"),
            ("Bici $ 90 mensual", "Bici $ 90 mensual"),
            ("Bici $", "Bici $"),
            ("(una) (dos)", "(una) (dos)"),
        ] {
            assert_eq!(without_remarks(name), short, "{name}");
        }
    }
}
