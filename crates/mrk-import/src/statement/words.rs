//! What the words of the workbook's names say: a part, what households spend on, a sum, a title or a
//! date (DEC-576 to DEC-580). Every list is as `normalize_name` leaves it.

use std::collections::HashSet;
use std::sync::LazyLock;

use mrk_domain::category::normalize_name;

use super::SheetPart;
use super::row_names::without_remarks;

pub(super) const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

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
    /// "y" or "menos", or a sign such as `/` in their place.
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
            "y" | "e" | "o" | "u" | "menos" => Self::And,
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
        let and = word.ends_with(['/', '+', '&', '-', '–', '—', ',']);
        let word = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        let word = (!word.is_empty()).then(|| Word::of(word));
        word.into_iter().chain(and.then_some(Word::And))
    });
    words.collect()
}

/// The part that the first word says, with an "otros" before it or not. None if something that is
/// added to it may be of another.
pub(super) fn part_said(key: &str) -> Option<SheetPart> {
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

pub(super) fn part_proposed(key: &str) -> Option<SheetPart> {
    part_said(key).or_else(|| is_all_spending(key).then_some(SheetPart::Expense))
}

/// The part that its first word says, with an "otros" before it or not, whatever the rest says.
pub(super) fn first_part(key: &str) -> Option<SheetPart> {
    let is_other = |word: &&str| matches!(*word, "otro" | "otros" | "otra" | "otras");
    let mut words = words(key).peekable();
    words.next_if(is_other);
    match Word::of(words.next()?) {
        Word::Part(part) => Some(part),
        _ => None,
    }
}

/// Whether it has a word that no list here has, which can turn round what the others say, as in
/// "Gastos reembolsados" (DEC-582). A number is none, nor is an "otros" before the rest.
pub(super) fn has_unknown_words(key: &str) -> bool {
    let is_other = |word: &str| matches!(word, "otro" | "otros" | "otra" | "otras");
    let is_number = |word: &str| word.bytes().all(|b| b.is_ascii_digit());
    let mut words = words(key).enumerate();
    words.any(|(at, word)| {
        let is_left_out = is_number(word) || at == 0 && is_other(word);
        !is_left_out && Word::of(word) == Word::Unknown
    })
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
        TITLES.contains(&word) || MONTHS.contains(&word) || word.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Whether the numbers of a text are of a date, as in "Semana 1", "3 de junio" or "Año 2026".
pub(super) fn says_a_date(text: &str) -> bool {
    const WORDS: [&str; 11] = [
        "año",
        "dia",
        "dias",
        "lunes",
        "martes",
        "miercoles",
        "jueves",
        "viernes",
        "sabado",
        "domingo",
        "semana",
    ];
    let key = normalize_name(text);
    let is_month = |word: &str| {
        let mut months = MONTHS.iter();
        months.any(|month| *month == word || month[..3] == *word)
    };
    let is_year =
        |word: &str| word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
    let mut numbers = words(&key).filter(|word| word.contains(|c: char| c.is_ascii_digit()));
    let has_a_date = words(&key).any(|word| WORDS.contains(&word) || is_month(word));
    !text.contains('$') && (has_a_date || numbers.all(is_year))
}
