//! Which cells of a sheet refer to other lines, by their formulas.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::rc::Rc;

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

/// Most runs of lines that are kept of one formula, or of a line's, since there can be many.
pub(super) const MOST_RUNS: usize = 100;

/// The lines of its own sheet that a formula names, in order and without repeating any.
#[derive(Clone)]
pub(super) struct Sources {
    /// `None` when it isn't known which.
    lines: Option<Rc<[(i64, i64)]>>,
    /// How many lines below the one that was written it was copied.
    moved: i64,
}

impl Sources {
    fn of(formula: &str) -> Self {
        let formula: String = formula.chars().filter(|c| !c.is_whitespace()).collect();
        let own = names(&formula).filter(|word| !word.contains('!'));
        let own = own.map(|word| lines_named(word).map(|(a, b)| (a.into(), b.into())));
        let lines: Option<Vec<(i64, i64)>> = own.collect();
        let lines = lines.map(joined).filter(|lines| lines.len() <= MOST_RUNS);
        Self {
            lines: lines.map(Into::into),
            moved: 0,
        }
    }

    /// The first and the last of each run of them.
    pub(super) fn lines(&self) -> Option<impl Iterator<Item = (i64, i64)>> {
        let lines = self.lines.as_deref()?.iter();
        Some(lines.map(|(first, last)| (first + self.moved, last + self.moved)))
    }

    /// Whether it is a copy of another one, on the same line.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        let lines = self.lines.as_ref().zip(other.lines.as_ref());
        self.moved == other.moved && lines.is_some_and(|(one, other)| Rc::ptr_eq(one, other))
    }
}

/// Runs of lines in order, with those that touch as one.
pub(super) fn joined(mut lines: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    lines.sort_unstable();
    lines.dedup_by(|next, last| {
        let goes_on = next.0 <= last.1 + 1;
        if goes_on {
            last.1 = last.1.max(next.1);
        }
        goes_on
    });
    lines
}

/// What the formula that others copy does.
#[derive(Clone)]
struct Shared {
    refers: Option<Refers>,
    sources: Sources,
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
    cells: HashMap<(u32, u32), (Refers, Sources)>,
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
        let unknown = Sources {
            lines: None,
            moved: 0,
        };
        let (refers, sources) = match formula {
            XlsxFormulaMetadata::Normal { formula } => {
                (refers(formula, line, column), Sources::of(formula))
            }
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
                let sources = Sources::of(formula);
                let shared = Shared {
                    refers,
                    sources: sources.clone(),
                    line,
                    column,
                    has_fixed_column: fixed(|c| c.is_ascii_alphabetic()),
                    has_fixed_line: fixed(|c| c.is_ascii_digit()),
                };
                self.shared.insert(*shared_index, shared);
                (refers, sources)
            }
            XlsxFormulaMetadata::SharedDerived { shared_index } => {
                match self.shared.get(shared_index) {
                    Some(first) if first.does_the_same_at(line, column) => {
                        let moved = i64::from(line) - i64::from(first.line);
                        let lines = first.sources.lines.clone();
                        (first.refers, Sources { lines, moved })
                    }
                    _ => (Some(Refers::Otherwise), unknown),
                }
            }
            _ => (Some(Refers::Otherwise), unknown),
        };
        if let Some(refers) = refers {
            self.cells.insert((line, column), (refers, sources));
        }
    }

    pub(super) fn get(&self, line: u32, column: u32) -> Option<Refers> {
        self.cells.get(&(line, column)).map(|(refers, _)| *refers)
    }

    pub(super) fn sources(&self, line: u32, column: u32) -> Option<&Sources> {
        self.cells.get(&(line, column)).map(|(_, sources)| sources)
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
const PLAIN: [&str; 11] = [
    "ABS", "AVERAGE", "IF", "INT", "MAX", "MIN", "PRODUCT", "ROUND", "ROUNDUP", "SUBTOTAL", "SUM",
];

/// The words of a formula that name cells, or something that isn't known.
fn names(formula: &str) -> impl Iterator<Item = &str> {
    let is_word =
        |c: char| !c.is_ascii() || c.is_ascii_alphanumeric() || "$._!':\"[]#{}@\\?".contains(c);
    let mut rest = formula;
    std::iter::from_fn(move || {
        loop {
            let word = &rest[rest.find(is_word)?..];
            let end = word.find(|c| !is_word(c)).unwrap_or(word.len());
            let (word, after) = word.split_at(end);
            rest = after;
            let is_number = word.bytes().all(|b| b.is_ascii_digit() || b == b'.');
            let is_plain = after.starts_with('(') && PLAIN.contains(&&*word.to_ascii_uppercase());
            if !is_number && !is_plain {
                return Some(word);
            }
        }
    })
}

/// The first and the last line of `B3` or `B3:C9`.
fn lines_named(word: &str) -> Option<(u32, u32)> {
    let of_cell = |cell: &str| place(&cell.replace('$', "")).map(|(line, _)| line);
    let (first, last) = word.split_once(':').unwrap_or((word, word));
    let (first, last) = (of_cell(first)?, of_cell(last)?);
    Some((first.min(last), first.max(last)))
}

/// Whether something of a formula is not of its own line. Whatever isn't known could be of another.
fn otherwise(formula: &str, line: u32) -> Option<Refers> {
    let mut found = None;
    for word in names(formula) {
        match lines_named(word) {
            Some(lines) if lines == (line, line) => {}
            Some(_) => return Some(Refers::Otherwise),
            // `3:4` or `C:C` are of this sheet too.
            None if word.contains(':') && !word.contains('!') => return Some(Refers::Otherwise),
            None => found = Some(Refers::Elsewhere),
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

    #[test]
    fn a_copied_formula_names_the_lines_beside_its_own() {
        let mut formulas = Formulas::default();
        let first = XlsxFormulaMetadata::Shared {
            shared_index: 4,
            range: None,
            formula: "B3+B4+B7*2".into(),
        };
        formulas.add(10, 1, &first);
        let copy = XlsxFormulaMetadata::SharedDerived { shared_index: 4 };
        formulas.add(12, 1, &copy);
        let lines = |line| {
            let lines = formulas.sources(line, 1).and_then(Sources::lines);
            lines.map(Iterator::collect::<Vec<_>>)
        };
        // Those that touch are one run.
        assert_eq!(lines(10), Some(vec![(3, 4), (7, 7)]));
        assert_eq!(lines(12), Some(vec![(5, 6), (9, 9)]));
    }
}
