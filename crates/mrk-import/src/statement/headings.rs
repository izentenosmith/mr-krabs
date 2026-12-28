//! Which names of the household's workbook are headings, seen over its whole year (DEC-571, DEC-573).

use std::collections::HashMap;

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::row_names::without_remarks;

/// What titles the sheet or its names, and is no heading.
const TITLES: [&str; 13] = [
    "categoria",
    "categorias",
    "concepto",
    "conceptos",
    "descripcion",
    "detalle",
    "dia",
    "dias",
    "item",
    "nombre",
    "planilla",
    "presupuesto",
    "resumen",
];

/// The first words of what adds others up or takes them away.
const SUM_WORDS: [&str; 8] = [
    "total",
    "totales",
    "subtotal",
    "subtotales",
    "saldo",
    "saldos",
    "balance",
    "balances",
];

/// The part that a word says.
fn part_said(word: &str) -> Option<SheetPart> {
    match word {
        "gasto" | "gastos" | "egreso" | "egresos" | "impuesto" | "impuestos" => {
            Some(SheetPart::Expense)
        }
        "ingreso" | "ingresos" => Some(SheetPart::Income),
        "ahorro" | "ahorros" | "inversion" | "inversiones" => Some(SheetPart::Savings),
        _ => None,
    }
}

/// The parts that a key says by its words, each once. What comes after a preposition only says more
/// of what is before it: a tax on income is an expense.
fn parts_said(key: &str) -> Vec<SheetPart> {
    let (mut parts, mut says_more) = (Vec::new(), false);
    for word in words(key) {
        match (part_said(word), word) {
            (Some(part), _) => {
                if !parts.contains(&part) && (parts.is_empty() || !says_more) {
                    parts.push(part);
                }
                says_more = false;
            }
            (None, "a" | "al" | "de" | "del" | "en" | "para" | "por" | "sobre" | "con" | "sin") => {
                says_more = true;
            }
            (None, "y" | "e" | "o" | "u") => says_more = false,
            (None, _) => {}
        }
    }
    parts
}

fn words(key: &str) -> impl Iterator<Item = &str> {
    let words = key.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty())
}

/// Those that its words say, or an expense's.
pub(super) fn parts_of(key: &str) -> Vec<SheetPart> {
    let parts = parts_said(key);
    match parts.is_empty() {
        true => vec![SheetPart::Expense],
        false => parts,
    }
}

/// Whether it is called as a sum or a balance, such as "Total gastos" (DEC-573).
pub(super) fn is_called_a_sum(key: &str) -> bool {
    words(key)
        .next()
        .is_some_and(|word| SUM_WORDS.contains(&word))
}

fn is_in_capitals(name: &str) -> bool {
    let name = without_remarks(name);
    name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase)
}

/// Whether a name looks like a heading's: it is in capitals, or its words say its part.
pub(super) fn looks_like_heading(name: &str, key: &str) -> bool {
    is_in_capitals(name) || !parts_said(key).is_empty()
}

/// Whether it says a part and nothing else, such as "Ingresos (líquidos)" or "Ahorro e inversiones".
fn says_only_a_part(name: &str) -> bool {
    let key = normalize_name(without_remarks(name));
    let mut words = words(&key);
    parts_said(&key).len() == 1
        && words.all(|word| part_said(word).is_some() || matches!(word, "y" | "e"))
}

/// Whether a name on the row of days, or above it, is the heading of what is below: it says one
/// part, and is no title (DEC-573).
pub(super) fn is_heading_of_days(key: &str) -> bool {
    let is_of_title = |word: &str| {
        TITLES.contains(&word)
            || super::workbook::MONTHS.contains(&word)
            || word.bytes().all(|b| b.is_ascii_digit())
    };
    parts_said(key).len() == 1 && !words(key).any(is_of_title)
}

/// What a line has beside its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beside {
    /// Nothing, or a stray 0 on a day.
    Nothing,
    /// Only a total that is 0, a dash or a formula without a result.
    EmptyTotal,
    /// What the rows below it add up to.
    SumOfBelow,
    /// An amount, or a total that isn't 0.
    Something,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Heading,
    Row,
    /// Nothing says which, though the first seems likelier.
    HeadingOrRow,
    RowOrHeading,
}

/// A line of the year that has a name.
pub(super) struct Named<'a> {
    pub(super) name: &'a str,
    pub(super) key: &'a str,
    pub(super) beside: Beside,
    /// Whether its formulas refer to other rows, so that it is not an ordinary one.
    pub(super) is_calculated: bool,
}

/// What each name is, by its key. One that isn't there is a row's.
pub(super) struct Headings<'a>(HashMap<&'a str, Kind>);

#[derive(Clone, Copy, Default)]
struct Seen {
    is_in_capitals: bool,
    says_only_a_part: bool,
    nothing: bool,
    empty_total: bool,
    sum: bool,
    something: bool,
}

impl<'a> Headings<'a> {
    /// Of every line of the year with a name. Whatever could be of either kind says so (DEC-573).
    pub(super) fn of(lines: impl Iterator<Item = Named<'a>>) -> Self {
        let mut names: HashMap<&str, Seen> = HashMap::new();
        let (mut has_rows_in_capitals, mut has_other_rows) = (false, false);
        for line in lines {
            let is_in_capitals = is_in_capitals(line.name);
            let seen = names.entry(line.key).or_default();
            seen.is_in_capitals |= is_in_capitals;
            seen.says_only_a_part |= says_only_a_part(line.name);
            match line.beside {
                Beside::Nothing => seen.nothing = true,
                Beside::EmptyTotal => seen.empty_total = true,
                Beside::SumOfBelow => seen.sum = true,
                Beside::Something => seen.something = true,
            }
            if line.beside == Beside::Something && !line.is_calculated && !is_called_a_sum(line.key)
            {
                has_rows_in_capitals |= is_in_capitals;
                has_other_rows |= !is_in_capitals;
            }
        }
        let mut seen = names.values();
        let has_headings_in_capitals = seen.any(|seen| seen.is_in_capitals && !seen.something);
        let kind = |(key, seen): (&'a str, Seen)| {
            let is_known = !parts_said(key).is_empty();
            let is_unused = !seen.something && !seen.sum;
            let kind = if is_called_a_sum(key) && !(is_unused && !seen.empty_total) {
                Kind::Row
            } else if seen.something {
                // An ordinary row has something in some months.
                let looks_like_both =
                    seen.is_in_capitals && (seen.nothing || seen.sum || has_other_rows);
                match is_known || looks_like_both {
                    true => Kind::RowOrHeading,
                    false => Kind::Row,
                }
            } else if seen.sum {
                match is_known || seen.is_in_capitals {
                    true => Kind::Heading,
                    false => Kind::RowOrHeading,
                }
            } else if seen.empty_total {
                match is_known && (seen.is_in_capitals || seen.says_only_a_part) {
                    true => Kind::HeadingOrRow,
                    false => Kind::RowOrHeading,
                }
            } else if seen.is_in_capitals {
                match !is_known && has_rows_in_capitals {
                    true => Kind::HeadingOrRow,
                    false => Kind::Heading,
                }
            } else if is_known {
                match seen.says_only_a_part && !has_headings_in_capitals {
                    true => Kind::Heading,
                    false => Kind::HeadingOrRow,
                }
            } else {
                Kind::RowOrHeading
            };
            (key, kind)
        };
        Self(names.into_iter().map(kind).collect())
    }

    pub(super) fn kind(&self, key: &str) -> Kind {
        self.0.get(key).copied().unwrap_or(Kind::Row)
    }
}
