//! Which names of the household's workbook are headings, seen over its whole year (DEC-571).

use std::collections::HashMap;

use mrk_domain::category::normalize_name;

use super::SheetPart;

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

/// The part that a heading's key says by its words. Expenses come first: a tax on income is one.
fn known_part(key: &str) -> Option<SheetPart> {
    let has = |known: &[&str]| words(key).any(|word| known.contains(&word));
    if has(&[
        "gasto",
        "gastos",
        "egreso",
        "egresos",
        "impuesto",
        "impuestos",
    ]) {
        Some(SheetPart::Expense)
    } else if has(&["ingreso", "ingresos"]) {
        Some(SheetPart::Income)
    } else if has(&["ahorro", "ahorros", "inversion", "inversiones"]) {
        Some(SheetPart::Savings)
    } else {
        None
    }
}

fn words(key: &str) -> impl Iterator<Item = &str> {
    let words = key.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty())
}

/// By its words, or an expense's.
pub(super) fn part_of(name: &str) -> SheetPart {
    known_part(&normalize_name(name)).unwrap_or(SheetPart::Expense)
}

fn is_in_capitals(name: &str) -> bool {
    name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase)
}

/// Whether a name can be a heading at all: it is in capitals, or its words say its part.
pub(super) fn can_be_heading(name: &str) -> bool {
    is_in_capitals(name) || known_part(&normalize_name(name)).is_some()
}

/// Whether a name on the row of days is the heading of what is below. Above that row, only words
/// that say a part tell a heading from a title.
pub(super) fn is_heading_of_days(name: &str, is_above: bool) -> bool {
    let key = normalize_name(name);
    let is_title = words(&key)
        .next()
        .is_some_and(|word| TITLES.contains(&word))
        || words(&key).any(|word| {
            super::workbook::MONTHS.contains(&word) || word.bytes().all(|b| b.is_ascii_digit())
        });
    !is_title
        && match is_above {
            true => known_part(&key).is_some(),
            false => can_be_heading(name),
        }
}

/// What a line has beside its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beside {
    /// Nothing, or a stray 0 on a day.
    Nothing,
    /// What the rows below it add up to.
    SumOfBelow,
    /// An amount, or the total that a row has.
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

/// What each name that can be a heading is, by its key.
pub(super) struct Headings(HashMap<String, Kind>);

#[derive(Clone, Copy, Default)]
struct Seen {
    is_in_capitals: bool,
    nothing: bool,
    sum: bool,
    something: bool,
}

impl Headings {
    /// Of every line of the year with such a name.
    pub(super) fn of<'a>(lines: impl Iterator<Item = (&'a str, Beside)>) -> Self {
        let mut names: HashMap<String, Seen> = HashMap::new();
        for (name, beside) in lines {
            let seen = names.entry(normalize_name(name)).or_default();
            seen.is_in_capitals |= is_in_capitals(name);
            match beside {
                Beside::Nothing => seen.nothing = true,
                Beside::SumOfBelow => seen.sum = true,
                Beside::Something => seen.something = true,
            }
        }
        let any = |is: &dyn Fn(&Seen) -> bool| names.values().any(is);
        let has_rows_in_capitals = any(&|seen| seen.is_in_capitals && seen.something);
        let has_headings_in_capitals = any(&|seen| seen.is_in_capitals && !seen.something);
        let kind = |(key, seen): (String, Seen)| {
            let is_known = known_part(&key).is_some();
            let kind = if seen.something {
                match seen.is_in_capitals && (is_known || seen.nothing || seen.sum) {
                    true => Kind::RowOrHeading,
                    false => Kind::Row,
                }
            } else if seen.sum {
                Kind::Heading
            } else {
                // As the other names are written, a row that nobody used would look the same.
                let may_be_row = match seen.is_in_capitals {
                    true => !is_known && has_rows_in_capitals,
                    false => has_headings_in_capitals,
                };
                match may_be_row {
                    true => Kind::HeadingOrRow,
                    false => Kind::Heading,
                }
            };
            (key, kind)
        };
        Self(names.into_iter().map(kind).collect())
    }

    pub(super) fn kind(&self, name: &str) -> Kind {
        let kind = self.0.get(&normalize_name(name)).copied();
        kind.unwrap_or(Kind::Row)
    }
}
