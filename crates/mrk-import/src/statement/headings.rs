//! Which names of the household's workbook are headings, seen over its whole year (DEC-571, DEC-573,
//! DEC-574).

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
        "ingreso" | "ingresos" | "haberes" | "sueldos" | "entradas" | "remuneraciones" => {
            Some(SheetPart::Income)
        }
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

pub(super) fn says_a_part(key: &str) -> bool {
    !parts_said(key).is_empty()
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
    is_in_capitals(name) || says_a_part(key)
}

/// Whether it says a part and nothing else, such as "Ingresos (líquidos)" or "Ahorro e inversiones".
fn says_only_a_part(name: &str) -> bool {
    let key = normalize_name(without_remarks(name));
    let mut words = words(&key);
    parts_said(&key).len() == 1
        && words.all(|word| part_said(word).is_some() || matches!(word, "y" | "e"))
}

/// Whether it titles a sheet or its names, such as "Planilla enero", and so is no heading.
pub(super) fn is_title(key: &str) -> bool {
    words(key).any(|word| {
        TITLES.contains(&word)
            || super::workbook::MONTHS.contains(&word)
            || word.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Whether a name on the row of days, or above it, is the heading of what is below: it says one
/// part, and is no title (DEC-573).
pub(super) fn is_heading_of_days(key: &str) -> bool {
    parts_said(key).len() == 1 && !is_title(key)
}

/// Whether a name there says nothing of what is below.
pub(super) fn says_nothing_of_days(key: &str) -> bool {
    key.is_empty() || is_title(key) && !says_a_part(key)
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
    /// Another total, or cells of its days that nobody can read.
    Unclear,
    /// An amount on a day, as an ordinary row.
    Something,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Heading,
    Row,
    /// Nothing says which, though the first seems likelier.
    HeadingOrRow,
    RowOrHeading,
    /// Neither: a title, or a sum's name with nothing beside it.
    Title,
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
    unclear: bool,
    something: bool,
    is_calculated: bool,
}

impl<'a> Headings<'a> {
    /// Of every line of the year with a name. Whatever could be of either kind says so (DEC-573).
    pub(super) fn of(lines: impl Iterator<Item = Named<'a>>) -> Self {
        let mut names: HashMap<&str, Seen> = HashMap::new();
        let mut has_other_rows = false;
        for line in lines {
            let is_in_capitals = is_in_capitals(line.name);
            let seen = names.entry(line.key).or_default();
            seen.is_in_capitals |= is_in_capitals;
            seen.says_only_a_part |= says_only_a_part(line.name);
            match line.beside {
                Beside::Something | Beside::Unclear if line.is_calculated => {
                    seen.is_calculated = true;
                }
                Beside::Nothing => seen.nothing = true,
                Beside::EmptyTotal => seen.empty_total = true,
                Beside::SumOfBelow => seen.sum = true,
                Beside::Unclear => seen.unclear = true,
                Beside::Something => {
                    seen.something = true;
                    has_other_rows |= !is_in_capitals && !is_called_a_sum(line.key);
                }
            }
        }
        for seen in names.values_mut() {
            // A calculated line, as in a summary, doesn't stop another one from being a heading.
            let is_else = seen.nothing || seen.empty_total || seen.sum || seen.unclear;
            seen.something |= seen.is_calculated && !is_else;
        }
        let is_heading = |(key, seen): (&&str, &Seen)| {
            seen.is_in_capitals && !seen.something && !seen.unclear && !is_title(key)
        };
        let has_headings_in_capitals = names.iter().any(is_heading);
        let kind = |(key, seen): (&'a str, Seen)| {
            let is_known = says_a_part(key);
            let has_only_nothing =
                !(seen.something || seen.unclear || seen.sum || seen.empty_total);
            let kind = if is_called_a_sum(key) {
                match has_only_nothing {
                    true => Kind::Title,
                    false => Kind::Row,
                }
            } else if seen.something {
                // An ordinary row has something in some months.
                let looks_like_both = seen.is_in_capitals
                    && (seen.nothing || seen.sum || seen.unclear || has_other_rows);
                match is_known || looks_like_both {
                    true => Kind::RowOrHeading,
                    false => Kind::Row,
                }
            } else if seen.unclear {
                Kind::RowOrHeading
            } else if is_title(key) && (seen.sum || has_only_nothing) {
                Kind::Title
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
                Kind::Heading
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
