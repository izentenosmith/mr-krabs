//! How the rows of the household's workbook are called all year, when its sheets add remarks to
//! their names (DEC-565).

use std::collections::{HashMap, HashSet};

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::month_sheet::Month;

/// Which names can't lose their remarks.
pub(super) struct RowNames {
    /// The key without remarks, and the part, of rows that would be taken for one another.
    ambiguous: HashSet<(String, SheetPart)>,
}

impl RowNames {
    pub(super) fn of(months: &[Month]) -> Self {
        let mut ambiguous = HashSet::new();
        for month in months {
            // The whole name that each one without remarks comes from.
            let mut whole = HashMap::new();
            let rows = month
                .sections
                .iter()
                .flat_map(|s| s.rows.iter().map(|r| (s.part, r)));
            for (part, row) in rows {
                let Some(name) = &row.name else { continue };
                let short = (normalize_name(without_remarks(name)), part);
                let name = normalize_name(name);
                if *whole.entry(short.clone()).or_insert_with(|| name.clone()) != name {
                    ambiguous.insert(short);
                }
            }
        }
        Self { ambiguous }
    }

    /// Without its remarks, unless two rows of a month would then have the same name.
    pub(super) fn shown(&self, name: &str, part: SheetPart) -> String {
        let short = without_remarks(name);
        match self.ambiguous.contains(&(normalize_name(short), part)) {
            true => name.to_owned(),
            false => short.to_owned(),
        }
    }
}

/// Cuts every remark in brackets and every `$ amount` at the end of a name, if anything is left.
pub(super) fn without_remarks(name: &str) -> &str {
    let mut short = name.trim();
    while let Some(shorter) = before_brackets(short).or_else(|| before_amount(short)) {
        let shorter = shorter.trim_end();
        if shorter.is_empty() {
            return name.trim();
        }
        short = shorter;
    }
    short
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
