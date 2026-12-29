//! Which names of the household's workbook are headings, seen over its whole year, and the part that
//! each one's words say (DEC-576 to DEC-580).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use super::entries::{Entry, Place};
use super::formulas::Refers;
use super::row_names::without_remarks;
use super::{HeadingAnswer, HeadingAnswers, SheetPart};

/// What titles the sheet or its names.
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
const SUM_WORDS: [&str; 14] = [
    "total",
    "totales",
    "subtotal",
    "subtotales",
    "saldo",
    "saldos",
    "balance",
    "balances",
    "disponible",
    "disponibles",
    "sobrante",
    "sobrantes",
    "diferencia",
    "diferencias",
];

/// What households spend on (DEC-579), as `normalize_name` leaves it. Left out on purpose: what can
/// be income too, such as rents, loans or refunds.
static SPENDING: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    HashSet::from([
        "alimentacion",
        "alimentaciones",
        "comida",
        "comidas",
        "supermercado",
        "supermercados",
        "feria",
        "ferias",
        "almacen",
        "almacenes",
        "restaurante",
        "restaurantes",
        "delivery",
        "deliveries",
        "casa",
        "casas",
        "hogar",
        "hogares",
        "aseo",
        "aseos",
        "limpieza",
        "limpiezas",
        "mueble",
        "muebles",
        "mantencion",
        "mantenciones",
        "reparacion",
        "reparaciones",
        "cuenta",
        "cuentas",
        "servicio",
        "servicios",
        "luz",
        "luces",
        "agua",
        "aguas",
        "gas",
        "gases",
        "internet",
        "telefono",
        "telefonos",
        "celular",
        "celulares",
        "suscripcion",
        "suscripciones",
        "subscripcion",
        "subscripciones",
        "seguro",
        "seguros",
        "deuda",
        "deudas",
        "tarjeta",
        "tarjetas",
        "comision",
        "comisiones",
        "multa",
        "multas",
        "transporte",
        "transportes",
        "movilizacion",
        "movilizaciones",
        "auto",
        "autos",
        "vehiculo",
        "vehiculos",
        "bencina",
        "bencinas",
        "combustible",
        "combustibles",
        "peaje",
        "peajes",
        "estacionamiento",
        "estacionamientos",
        "salud",
        "medico",
        "medicos",
        "farmacia",
        "farmacias",
        "dentista",
        "dentistas",
        "educacion",
        "colegio",
        "colegios",
        "universidad",
        "universidades",
        "curso",
        "cursos",
        "hijo",
        "hijos",
        "niño",
        "niños",
        "mascota",
        "mascotas",
        "ropa",
        "ropas",
        "vestuario",
        "vestuarios",
        "belleza",
        "peluqueria",
        "peluquerias",
        "deporte",
        "deportes",
        "gimnasio",
        "gimnasios",
        "ocio",
        "entretencion",
        "entretenciones",
        "diversion",
        "diversiones",
        "salida",
        "salidas",
        "paseo",
        "paseos",
        "viaje",
        "viajes",
        "vacacion",
        "vacaciones",
        "regalo",
        "regalos",
        "compra",
        "compras",
    ])
});

/// What only says more of another word.
const BESIDE_ANOTHER: [&str; 18] = [
    "basico",
    "basicos",
    "basica",
    "basicas",
    "fijo",
    "fijos",
    "fija",
    "fijas",
    "variable",
    "variables",
    "personal",
    "personales",
    "familiar",
    "familiares",
    "mensual",
    "mensuales",
    "extra",
    "extras",
];

const PREPOSITIONS: [&str; 10] = [
    "a", "al", "de", "del", "en", "para", "por", "sobre", "con", "sin",
];
const ARTICLES: [&str; 4] = ["el", "la", "los", "las"];

/// What a word of a name says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Word {
    Part(SheetPart),
    Spending,
    /// Nothing by itself.
    More,
    /// "y", or a sign such as `/` in its place.
    And,
    Of,
    Unknown,
}

impl Word {
    fn of(word: &str) -> Self {
        match word {
            "gasto" | "gastos" | "egreso" | "egresos" | "impuesto" | "impuestos" => {
                Self::Part(SheetPart::Expense)
            }
            "ingreso" | "ingresos" | "haberes" | "sueldos" | "remuneraciones" => {
                Self::Part(SheetPart::Income)
            }
            "ahorro" | "ahorros" | "inversion" | "inversiones" => Self::Part(SheetPart::Savings),
            "y" | "e" | "o" | "u" => Self::And,
            _ if SPENDING.contains(word) => Self::Spending,
            _ if BESIDE_ANOTHER.contains(&word) => Self::More,
            _ if ARTICLES.contains(&word) => Self::More,
            _ if PREPOSITIONS.contains(&word) => Self::Of,
            _ => Self::Unknown,
        }
    }

    fn is_spending(self) -> bool {
        matches!(self, Self::Spending | Self::Part(SheetPart::Expense))
    }
}

fn words(key: &str) -> impl Iterator<Item = &str> {
    let words = key.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty())
}

/// What each word of a key says, with the signs that join them.
fn said(key: &str) -> Vec<Word> {
    let words = key.split_inclusive(|c: char| !c.is_alphanumeric());
    let words = words.flat_map(|word| {
        let and = word.ends_with(['/', '+', '&', '-', ',']);
        let word = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        let word = (!word.is_empty()).then(|| Word::of(word));
        word.into_iter().chain(and.then_some(Word::And))
    });
    words.collect()
}

/// The part that the first word says, with an "otros" before it or not. None if something that is
/// added to it may be of another.
fn part_said(key: &str) -> Option<SheetPart> {
    let first = words(key).next()?;
    let is_other = matches!(first, "otro" | "otros" | "otra" | "otras");
    let said = said(key);
    let mut said = said.into_iter().skip(usize::from(is_other));
    let Some(Word::Part(part)) = said.next() else {
        return None;
    };
    let fits = |word: Word| match word {
        Word::Part(other) => other == part,
        Word::Spending => part == SheetPart::Expense,
        _ => false,
    };
    // What comes after a preposition only says more of what is before it: a tax on income is an
    // expense.
    let (mut is_added, mut says_more) = (false, false);
    for word in said {
        match word {
            Word::And => (is_added, says_more) = (true, false),
            Word::Of => says_more = true,
            Word::More => {}
            word if says_more || fits(word) => {}
            Word::Part(_) => return None,
            Word::Spending | Word::Unknown if is_added => return None,
            Word::Spending | Word::Unknown => {}
        }
    }
    Some(part)
}

/// Whether all its words are of what households spend on.
fn is_all_spending(key: &str) -> bool {
    let said = said(key);
    let is_known =
        |word: &Word| word.is_spending() || !matches!(word, Word::Part(_) | Word::Unknown);
    said.iter().any(|word| word.is_spending()) && said.iter().all(is_known)
}

fn part_proposed(key: &str) -> Option<SheetPart> {
    part_said(key).or_else(|| is_all_spending(key).then_some(SheetPart::Expense))
}

/// Whether it is called as a sum or a balance, such as "Total gastos" (DEC-573).
pub(super) fn is_called_a_sum(key: &str) -> bool {
    let first = words(key).next();
    first.is_some_and(|word| SUM_WORDS.contains(&word))
}

fn is_in_capitals(name: &str) -> bool {
    let name = without_remarks(name);
    name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase)
}

/// Whether it says a part and nothing else, such as "Ingresos" or "Ahorro e inversiones".
fn says_only_a_part(key: &str) -> bool {
    let is_part = |word: &Word| matches!(word, Word::Part(_) | Word::And);
    part_said(key).is_some() && said(key).iter().all(is_part)
}

/// Whether a name looks like a heading's: it is in capitals, or all its words say its part.
pub(super) fn looks_like_heading(name: &str, short_key: &str) -> bool {
    let is_known = || says_only_a_part(short_key) || is_all_spending(short_key);
    !is_called_a_sum(short_key) && (is_in_capitals(name) || is_known())
}

/// Whether it does, and says its part, so that a total of its own doesn't make it a row.
pub(super) fn is_known_heading(name: &str, short_key: &str) -> bool {
    let is_clear = is_in_capitals(name) || says_only_a_part(short_key);
    is_clear && !is_called_a_sum(short_key) && part_proposed(short_key).is_some()
}

/// Whether it titles a sheet or its names, such as "Planilla enero".
pub(super) fn is_title(key: &str) -> bool {
    words(key).any(|word| {
        TITLES.contains(&word)
            || super::workbook::MONTHS.contains(&word)
            || word.bytes().all(|b| b.is_ascii_digit())
    })
}

/// What a line has beside its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beside {
    /// Nothing, or a stray 0 on a day.
    Nothing,
    /// Only a total that is 0, a dash or a formula without a result.
    EmptyTotal,
    /// The same, with no amounts below it either.
    EmptyTotalOfNothing,
    /// What the rows below it add up to.
    SumOfBelow,
    /// Another total.
    OtherTotal,
    /// Something on a day, as an ordinary row, even if it can't be read.
    Something,
}

/// How many lines of a name have each thing, in the year.
#[derive(Default)]
struct Seen {
    looks_like_heading: bool,
    is_known: bool,
    free: u32,
    totals: u32,
    empty_totals_of_nothing: u32,
    something: u32,
    calculated_totals: u32,
}

struct Heading {
    /// What its words say, if nothing else it has makes it doubtful.
    proposed: Option<SheetPart>,
    /// Whether even its calculated totals begin it: it has no other lines.
    is_only_calculated: bool,
}

/// The names that are headings, by their short key, as the answers so far leave them.
pub(super) struct Headings(HashMap<String, Heading>);

impl Headings {
    /// Of every line of the year. `with_rejected` has those that the user said are none.
    pub(super) fn of<'e, 'a: 'e>(
        entries: impl Iterator<Item = &'e Entry<'a>>,
        answers: &HeadingAnswers,
        with_rejected: bool,
    ) -> Self {
        let mut names: HashMap<&str, Seen> = HashMap::new();
        for entry in entries.filter(|e| !e.short_key.is_empty() && !is_called_a_sum(&e.short_key)) {
            let seen = names.entry(&entry.short_key).or_default();
            seen.looks_like_heading |= entry.looks_like_heading;
            seen.is_known |= entry.is_known_heading;
            let of_line = match entry.beside {
                _ if entry.refers == Some(Refers::SumOfAbove) => continue,
                Beside::Nothing | Beside::SumOfBelow => &mut seen.free,
                // A summary's, which doesn't stop another line from being a heading.
                _ if is_calculated(entry) && !entry.has_amounts => &mut seen.calculated_totals,
                Beside::Something if is_calculated(entry) => continue,
                Beside::Something => &mut seen.something,
                Beside::EmptyTotal | Beside::OtherTotal => &mut seen.totals,
                Beside::EmptyTotalOfNothing => &mut seen.empty_totals_of_nothing,
            };
            *of_line += 1;
        }
        let headings = names.into_iter().filter_map(|(key, seen)| {
            let answer = answers.get(key);
            let is_heading = match answer {
                Some(Some(HeadingAnswer::NotHeading)) => with_rejected && seen.is_heading(key),
                Some(_) => seen.is_heading(key) || seen.something == 0,
                None => seen.is_heading(key),
            };
            is_heading.then(|| (key.to_owned(), seen.heading(key)))
        });
        Self(headings.collect())
    }

    pub(super) fn proposed(&self, key: &str) -> Option<SheetPart> {
        self.0.get(key)?.proposed
    }

    /// Whether a line begins a heading's section.
    pub(super) fn begin_at(&self, entry: &Entry) -> bool {
        let Some(heading) = self.0.get(&entry.short_key) else {
            return false;
        };
        entry.refers != Some(Refers::SumOfAbove)
            && (!is_calculated(entry) || heading.is_only_calculated && !entry.has_amounts)
    }
}

/// Whether it comes from other rows, and isn't what those below it add up to.
fn is_calculated(entry: &Entry) -> bool {
    let is_so = matches!(entry.refers, Some(Refers::Otherwise | Refers::Elsewhere));
    is_so && entry.beside != Beside::SumOfBelow && entry.place != Place::OfDays
}

impl Seen {
    /// It has nothing beside it in most of its lines (DEC-580). A total of its own is a row's,
    /// unless the name is known and nothing else says that it is one.
    fn is_heading(&self, key: &str) -> bool {
        let totals = self.totals + self.empty_totals_of_nothing;
        let is_known = self.is_known && (self.something == 0 || part_said(key).is_some());
        let (free, other) = match is_known {
            true => (self.free + totals, self.something),
            false if self.free > 0 => (self.free, self.something + self.totals),
            false => (0, self.something + totals),
        };
        self.looks_like_heading && (free > other || self.is_only_calculated() && self.is_known)
    }

    fn is_only_calculated(&self) -> bool {
        let others = [
            self.free,
            self.totals,
            self.empty_totals_of_nothing,
            self.something,
        ];
        self.calculated_totals > 0 && others.iter().all(|lines| *lines == 0)
    }

    fn heading(&self, key: &str) -> Heading {
        let is_only_calculated = self.is_only_calculated();
        let is_doubtful = self.totals > 0 || is_only_calculated;
        let proposed = match self.something {
            0 => part_proposed(key),
            // Then it may be what the rows are, and not what they are under.
            _ => part_said(key),
        };
        Heading {
            proposed: proposed.filter(|_| !is_doubtful),
            is_only_calculated,
        }
    }
}
