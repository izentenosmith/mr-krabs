//! Which cells of a sheet refer to other lines, by their formulas.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use calamine::XlsxFormulaMetadata;

use super::grid::place;

/// What a formula does with other rows. One that has none to do with them has none of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refers {
    /// It only adds up lines above it, in its own column.
    SumOfAbove,
    SumOfBelow,
    /// In any other way: a copy, a balance, a percentage.
    Otherwise,
    /// To what this reader doesn't see: another sheet, or a name.
    Elsewhere,
}

/// What the formula that others copy does.
#[derive(Clone, Copy)]
struct Shared {
    refers: Option<Refers>,
    line: u32,
    column: u32,
    has_fixed_column: bool,
    has_fixed_line: bool,
}

impl Shared {
    /// It moves with its cell, but for what is fixed: a line, or the column that it adds up.
    fn does_the_same_at(&self, line: u32, column: u32) -> bool {
        let is_of_its_column = matches!(self.refers, Some(Refers::SumOfAbove | Refers::SumOfBelow));
        (!self.has_fixed_line || self.line == line)
            && (!self.has_fixed_column || !is_of_its_column || self.column == column)
    }
}

/// By line, from 1, and column, from 0.
#[derive(Default)]
pub(super) struct Formulas {
    cells: HashMap<(u32, u32), Refers>,
    /// By its number.
    shared: HashMap<usize, Shared>,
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
        let refers = match formula {
            XlsxFormulaMetadata::Normal { formula } => refers(formula, line, column),
            XlsxFormulaMetadata::Shared {
                shared_index,
                formula,
                ..
            } => {
                let refers = refers(formula, line, column);
                let fixed = |before: fn(char) -> bool| {
                    let mut last = ' ';
                    formula.chars().any(|c| {
                        let is_fixed = last == '$' && before(c);
                        last = c;
                        is_fixed
                    })
                };
                let shared = Shared {
                    refers,
                    line,
                    column,
                    has_fixed_column: fixed(|c| c.is_ascii_alphabetic()),
                    has_fixed_line: fixed(|c| c.is_ascii_digit()),
                };
                self.shared.insert(*shared_index, shared);
                refers
            }
            XlsxFormulaMetadata::SharedDerived { shared_index } => {
                match self.shared.get(shared_index) {
                    Some(first) if first.does_the_same_at(line, column) => first.refers,
                    _ => Some(Refers::Otherwise),
                }
            }
            _ => Some(Refers::Otherwise),
        };
        if let Some(refers) = refers {
            self.cells.insert((line, column), refers);
        }
    }

    pub(super) fn get(&self, line: u32, column: u32) -> Option<Refers> {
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

/// `None` when it only has numbers and cells of its own line.
fn refers(formula: &str, line: u32, column: u32) -> Option<Refers> {
    let formula: String = formula.chars().filter(|c| !c.is_whitespace()).collect();
    let formula = formula.trim_start_matches(['=', '+']);
    sum(formula, line, column).or_else(|| otherwise(formula, line))
}

/// Functions that only look at the cells they name.
const PLAIN: [&str; 10] = [
    "ABS", "AVERAGE", "IF", "INT", "MAX", "MIN", "PRODUCT", "ROUND", "ROUNDUP", "SUM",
];

/// Whether something of a formula is not of its own line. Whatever isn't known could be of another.
fn otherwise(formula: &str, line: u32) -> Option<Refers> {
    let is_word =
        |c: char| !c.is_ascii() || c.is_ascii_alphanumeric() || "$._!':\"[]#{}@\\?".contains(c);
    let mut found = None;
    let mut rest = formula;
    while let Some(start) = rest.find(is_word) {
        let word = &rest[start..];
        let end = word.find(|c| !is_word(c)).unwrap_or(word.len());
        let (word, after) = word.split_at(end);
        rest = after;
        let is_number = word.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        if is_number || after.starts_with('(') && PLAIN.contains(&&*word.to_ascii_uppercase()) {
            continue;
        }
        let of_cell = |cell: &str| place(&cell.replace('$', "")).map(|(line, _)| line);
        let (first, last) = word.split_once(':').unwrap_or((word, word));
        match (of_cell(first), of_cell(last)) {
            (Some(first), Some(last)) if first == line && last == line => {}
            (Some(_), Some(_)) => return Some(Refers::Otherwise),
            // `3:4` or `C:C` are of this sheet too.
            _ if word.contains(':') && !word.contains('!') => return Some(Refers::Otherwise),
            _ => found = Some(Refers::Elsewhere),
        }
    }
    found
}

/// Only a sum of cells of its own column in other lines, such as `SUM(B3:B9)` or `B3+B7`. One cell
/// alone is a copy and no sum.
fn sum(formula: &str, line: u32, column: u32) -> Option<Refers> {
    let (mut lines, mut is_sum) = (Vec::new(), false);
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
            Some('+') => &after[1..],
            Some(_) => return None,
        };
    }
    if !is_sum && lines.len() < 2 {
        return None;
    }
    if lines.iter().all(|lines| *lines.end() < line) {
        return Some(Refers::SumOfAbove);
    }
    let all_below = lines.iter().all(|lines| *lines.start() > line);
    all_below.then_some(Refers::SumOfBelow)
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
            ("SUM(B3:B9)", Some(Refers::SumOfAbove)),
            ("=sum( $B$3 : B9 )", Some(Refers::SumOfAbove)),
            ("SUM(B3,B5:B6)", Some(Refers::SumOfAbove)),
            ("SUM(B3;B5:B6)", Some(Refers::SumOfAbove)),
            ("SUM(B9)", Some(Refers::SumOfAbove)),
            ("B3+B7", Some(Refers::SumOfAbove)),
            ("+B3+SUM(B5:B6)", Some(Refers::SumOfAbove)),
            ("SUBTOTAL(9,B3:B9)", Some(Refers::SumOfAbove)),
            ("SUBTOTAL(109,B3:B9)", Some(Refers::SumOfAbove)),
            ("SUM(B9:B3)", Some(Refers::SumOfAbove)),
            ("SUM(B11:B15)", Some(Refers::SumOfBelow)),
            ("B3-B7", Some(Refers::Otherwise)),
            ("SUM(B3:B9)-B12", Some(Refers::Otherwise)),
            ("B3+B12", Some(Refers::Otherwise)),
            // Other uses of other lines, and what only has its own.
            ("SUM(B3:B10)", Some(Refers::Otherwise)),
            ("SUM(B12:B3)", Some(Refers::Otherwise)),
            ("SUM(B10:AF10)", None),
            ("SUM(C3:C9)", Some(Refers::Otherwise)),
            ("SUM(B3:C9)", Some(Refers::Otherwise)),
            ("B3", Some(Refers::Otherwise)),
            ("B3*2", Some(Refers::Otherwise)),
            ("B3+500", Some(Refers::Otherwise)),
            ("1200+300", None),
            ("SUM(B3:B9)*2", Some(Refers::Otherwise)),
            ("SUM(B3:B9", Some(Refers::Otherwise)),
            ("AVERAGE(B3:B9)", Some(Refers::Otherwise)),
            ("SUBTOTAL(1,B3:B9)", Some(Refers::Otherwise)),
            ("SUM(Hoja!B3:B9)", Some(Refers::Elsewhere)),
            ("SUM(B:B)", Some(Refers::Otherwise)),
            ("SUM(3:4)", Some(Refers::Otherwise)),
            ("SUM()", None),
            ("", None),
            ("+", None),
        ] {
            assert_eq!(refers(formula, 10, 1), wanted, "{formula}");
        }
        assert_eq!(refers("SUM(AG3:AG9)", 10, 32), Some(Refers::SumOfAbove));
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
        assert_eq!(
            found,
            [
                Some(Refers::SumOfAbove),
                Some(Refers::SumOfAbove),
                Some(Refers::Otherwise)
            ]
        );
        // With a fixed column, only the first one adds up its own.
        let fixed = XlsxFormulaMetadata::Shared {
            shared_index: 6,
            range: None,
            formula: "SUM($B3:$B9)".into(),
        };
        formulas.add(10, 1, &fixed);
        let copy = XlsxFormulaMetadata::SharedDerived { shared_index: 6 };
        formulas.add(10, 2, &copy);
        let found = [1, 2].map(|column| formulas.get(10, column));
        assert_eq!(found, [Some(Refers::SumOfAbove), Some(Refers::Otherwise)]);
        // Down its own column it adds up that one, and with cells of its own line it is the same.
        let copy = XlsxFormulaMetadata::SharedDerived { shared_index: 6 };
        formulas.add(11, 1, &copy);
        assert_eq!(formulas.get(11, 1), Some(Refers::SumOfAbove));
        let own = XlsxFormulaMetadata::Shared {
            shared_index: 7,
            range: None,
            formula: "$D12*2".into(),
        };
        formulas.add(12, 1, &own);
        let copy = XlsxFormulaMetadata::SharedDerived { shared_index: 7 };
        formulas.add(12, 2, &copy);
        assert_eq!(formulas.get(12, 2), None);
    }
}
