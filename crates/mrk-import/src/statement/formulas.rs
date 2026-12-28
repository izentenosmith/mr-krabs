//! Which cells of a sheet add up other lines, by their formulas.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use calamine::XlsxFormulaMetadata;

use super::grid::place;

/// The lines that a formula adds up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Adds {
    Above,
    Below,
    /// It takes some away, or has lines on both sides.
    Unclear,
}

/// By line, from 1, and column, from 0.
#[derive(Default)]
pub(super) struct Formulas {
    cells: HashMap<(u32, u32), Adds>,
    /// What the formula that others copy does, by its number. A copy moves with its cell, so it does
    /// the same.
    shared: HashMap<usize, Option<Adds>>,
}

impl Formulas {
    /// What a cell has, in place of what it had: of two in one place, the later one counts.
    pub(super) fn set(&mut self, line: u32, column: u32, formula: Option<&XlsxFormulaMetadata>) {
        self.cells.remove(&(line, column));
        if let Some(formula) = formula {
            self.add(line, column, formula);
        }
    }

    fn add(&mut self, line: u32, column: u32, formula: &XlsxFormulaMetadata) {
        let adds = match formula {
            XlsxFormulaMetadata::Normal { formula } => adds(formula, line, column),
            XlsxFormulaMetadata::Shared {
                shared_index,
                formula,
                ..
            } => {
                let adds = adds(formula, line, column);
                self.shared.insert(*shared_index, adds);
                adds
            }
            XlsxFormulaMetadata::SharedDerived { shared_index } => {
                self.shared.get(shared_index).copied().flatten()
            }
            _ => None,
        };
        if let Some(adds) = adds {
            self.cells.insert((line, column), adds);
        }
    }

    pub(super) fn get(&self, line: u32, column: u32) -> Option<Adds> {
        self.cells.get(&(line, column)).copied()
    }
}

/// As it is written. A copy has none.
pub(super) fn text(formula: &XlsxFormulaMetadata) -> &str {
    match formula {
        XlsxFormulaMetadata::Normal { formula } | XlsxFormulaMetadata::Shared { formula, .. } => {
            formula
        }
        _ => "",
    }
}

/// `None` unless it is only a sum of cells of its own column in other lines, such as `SUM(B3:B9)`
/// or `B3+B7`. One cell alone is a copy and no sum.
fn adds(formula: &str, line: u32, column: u32) -> Option<Adds> {
    let formula: String = formula.chars().filter(|c| !c.is_whitespace()).collect();
    let formula = formula.trim_start_matches(['=', '+']);
    let (mut lines, mut is_sum, mut takes_away) = (Vec::new(), false, false);
    let mut rest = formula;
    loop {
        // Up to the next sign that isn't inside a `SUM(…)`.
        let end = rest.find(['(', '+', '-']).unwrap_or(rest.len());
        let end = match rest[end..].starts_with('(') {
            true => rest[end..].find(')').map(|close| end + close + 1)?,
            false => end,
        };
        let (term, after) = rest.split_at(end);
        match sum_of(term) {
            Some(cells) => {
                is_sum = true;
                for cells in cells.split([',', ';']) {
                    lines.push(lines_of(cells, column)?);
                }
            }
            None => lines.push(lines_of(term, column)?),
        }
        rest = match after.chars().next() {
            None => break,
            Some(sign @ ('+' | '-')) => {
                takes_away |= sign == '-';
                &after[1..]
            }
            Some(_) => return None,
        };
    }
    if !is_sum && lines.len() < 2 {
        return None;
    }
    if lines.iter().any(|lines| lines.contains(&line)) {
        return None;
    }
    let all_above = lines.iter().all(|lines| *lines.end() < line);
    let all_below = lines.iter().all(|lines| *lines.start() > line);
    Some(match (takes_away, all_above, all_below) {
        (false, true, _) => Adds::Above,
        (false, _, true) => Adds::Below,
        _ => Adds::Unclear,
    })
}

/// What a `SUM(…)` or a `SUBTOTAL(9,…)` has inside.
fn sum_of(term: &str) -> Option<&str> {
    let (name, inside) = term.strip_suffix(')')?.split_once('(')?;
    match name.to_ascii_uppercase().as_str() {
        "SUM" => Some(inside),
        "SUBTOTAL" => ["9,", "109,"]
            .into_iter()
            .find_map(|sum| inside.strip_prefix(sum)),
        _ => None,
    }
}

/// The lines of `B3` or `B3:B9`, if they are in `column`.
fn lines_of(cells: &str, column: u32) -> Option<RangeInclusive<u32>> {
    let (first, last) = cells.split_once(':').unwrap_or((cells, cells));
    let line = |cell: &str| {
        let (line, of_cell) = place(&cell.replace('$', ""))?;
        (of_cell == column).then_some(line)
    };
    let (first, last) = (line(first)?, line(last)?);
    Some(first.min(last)..=first.max(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sum_of_other_lines_of_its_column_adds_up() {
        // In line 10 of column B.
        for (formula, wanted) in [
            ("SUM(B3:B9)", Some(Adds::Above)),
            ("=sum( $B$3 : B9 )", Some(Adds::Above)),
            ("SUM(B3,B5:B6)", Some(Adds::Above)),
            ("SUM(B3;B5:B6)", Some(Adds::Above)),
            ("SUM(B9)", Some(Adds::Above)),
            ("B3+B7", Some(Adds::Above)),
            ("+B3+SUM(B5:B6)", Some(Adds::Above)),
            ("SUBTOTAL(9,B3:B9)", Some(Adds::Above)),
            ("SUBTOTAL(109,B3:B9)", Some(Adds::Above)),
            ("SUM(B9:B3)", Some(Adds::Above)),
            ("SUM(B11:B15)", Some(Adds::Below)),
            ("B3-B7", Some(Adds::Unclear)),
            ("SUM(B3:B9)-B12", Some(Adds::Unclear)),
            ("B3+B12", Some(Adds::Unclear)),
            // Its own line, another column, a copy, a price and what isn't a sum.
            ("SUM(B3:B10)", None),
            ("SUM(B12:B3)", None),
            ("SUM(B10:AF10)", None),
            ("SUM(C3:C9)", None),
            ("SUM(B3:C9)", None),
            ("B3", None),
            ("B3*2", None),
            ("B3+500", None),
            ("1200+300", None),
            ("SUM(B3:B9)*2", None),
            ("SUM(B3:B9", None),
            ("AVERAGE(B3:B9)", None),
            ("SUBTOTAL(1,B3:B9)", None),
            ("SUM(Hoja!B3:B9)", None),
            ("SUM()", None),
            ("", None),
            ("+", None),
        ] {
            assert_eq!(adds(formula, 10, 1), wanted, "{formula}");
        }
        assert_eq!(adds("SUM(AG3:AG9)", 10, 32), Some(Adds::Above));
    }

    #[test]
    fn a_copied_formula_does_what_the_first_one_does() {
        let mut formulas = Formulas::default();
        let first = XlsxFormulaMetadata::Shared {
            shared_index: 4,
            range: None,
            formula: "SUM(B3:B9)".into(),
        };
        formulas.add(10, 1, &first);
        formulas.add(
            10,
            2,
            &XlsxFormulaMetadata::SharedDerived { shared_index: 4 },
        );
        formulas.add(
            10,
            3,
            &XlsxFormulaMetadata::SharedDerived { shared_index: 5 },
        );
        let found = [1, 2, 3].map(|column| formulas.get(10, column));
        assert_eq!(found, [Some(Adds::Above), Some(Adds::Above), None]);
    }
}
