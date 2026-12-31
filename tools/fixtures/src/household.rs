//! The household's yearly workbook as it really is (DEC-559), with invented content: a sheet per
//! month with a column per day, headings in capitals, and a total for each row.

use std::collections::BTreeMap;

use crate::Date;
use crate::random::Random;
use crate::statement::Value;
use crate::text;
use crate::xlsx::{self, Note, Options, Sheet};

const YEAR: i16 = 2026;
const MONTHS: [&str; 12] = [
    "Enero",
    "Febrero",
    "Marzo",
    "Abril",
    "Mayo",
    "Junio",
    "Julio",
    "Agosto",
    "Septiembre",
    "Octubre",
    "Noviembre",
    "Diciembre",
];
/// The one whose sheet lacks its row of days.
const WITHOUT_DAYS: i8 = 8;
/// The row without a total, in any month.
const WITHOUT_TOTAL: &str = "Peajes imaginarios";
const NOTES: usize = 12;
/// How far the styled cells of a month reach, nearly all of them empty.
const STYLED: (usize, usize) = (820, 40);

const INCOME: Heading = Heading {
    name: "INGRESOS",
    part: Part::Income,
    labels: &["Sueldo ficticio", "Otros ingresos inventados"],
};

const HEADINGS: [Heading; 8] = [
    Heading {
        name: "AHORRO E INVERSIONES",
        part: Part::Savings,
        labels: &["Fondo ficticio", "Acciones imaginarias"],
    },
    expenses(
        "GASTOS FIJOS",
        &["Arriendo ficticio", LIGHT, "Agua imaginaria"],
    ),
    expenses(
        "GASTOS VARIABLES",
        &["Farmacia inventada", "Regalos imaginarios"],
    ),
    expenses(
        "COMIDA",
        &[
            "Supermercado ficticio",
            "Feria inventada",
            "Delivery imaginario",
        ],
    ),
    expenses("TRANSPORTE", &["Bencina ficticia", WITHOUT_TOTAL]),
    expenses(
        "SUSCRIPCIONES",
        &["Música inventada", "Películas ficticias"],
    ),
    expenses("OCIO", &[CINEMA, "Viajes inventados"]),
    expenses("DEUDAS", &[BICYCLE, COMPUTER]),
];

/// A name that is in two parts (DEC-511).
const OTHERS: &str = "Otros inventados";
/// Income, savings and expenses, all with amounts.
const MIXED: [Heading; 3] = [
    Heading {
        name: "INGRESOS",
        part: Part::Income,
        labels: &["Sueldo ficticio", OTHERS],
    },
    Heading {
        name: "AHORRO",
        part: Part::Savings,
        labels: &["Fondo ficticio"],
    },
    expenses("COMIDA", &["Feria inventada", OTHERS]),
];
/// The same heading twice in a month: nobody can say its part but the user.
const LOOSE: [Heading; 3] = [
    Heading {
        name: "INGRESOS",
        part: Part::Income,
        labels: &["Sueldo ficticio", BALANCE, SUM],
    },
    expenses("VARIOS", &["Feria inventada"]),
    expenses("VARIOS", &["Cosas inventadas"]),
];
/// A name that says a balance, so its rows ask.
const BALANCE: &str = "Saldo";
/// A name that says a sum, so its rows are not read.
const SUM: &str = "Total";
/// The month of the loose year without an amount.
const EMPTY: i8 = 3;
/// The month of the mixed year where the first row with amounts says a total of one peso more.
const WRONG_TOTAL: i8 = 5;

// Those that the sheets don't write the same all year.
const LIGHT: &str = "Luz inventada";
const CINEMA: &str = "Cine imaginario";
const BICYCLE: &str = "Bicicleta ficticia";
const COMPUTER: &str = "Computador imaginario";

struct Heading {
    name: &'static str,
    part: Part,
    labels: &'static [&'static str],
}

const fn expenses(name: &'static str, labels: &'static [&'static str]) -> Heading {
    Heading {
        name,
        part: Part::Expense,
        labels,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Income,
    Expense,
    Savings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HouseholdYear {
    pub year: i16,
    /// Every amount: January to December, each from top to bottom and then by day.
    pub rows: Vec<HouseholdRow>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HouseholdRow {
    pub month: i8,
    pub day: i8,
    pub part: Part,
    pub heading: &'static str,
    /// The same all year.
    pub label: &'static str,
    /// The label as this month's sheet writes it, which may say more.
    pub written: String,
    /// Whole pesos, positive, as the sheet shows them.
    pub amount_minor: i64,
    /// The lines of its cell's note, without the author's.
    pub note: Option<String>,
}

/// A year in use: eight headings, names that change, notes, a month without its row of days.
pub fn household_year(seed: u64) -> HouseholdYear {
    let rows = rows(seed);
    HouseholdYear {
        year: YEAR,
        bytes: write(&HEADINGS.each_ref(), &rows, None),
        rows,
    }
}

/// A year with amounts in the three parts, one label in two of them, and in May a total that is
/// not the sum of its row.
pub fn household_mixed(seed: u64) -> HouseholdYear {
    let rows = rows_of(seed, &MIXED.each_ref());
    HouseholdYear {
        year: YEAR,
        bytes: write(&MIXED.each_ref(), &rows, Some(WRONG_TOTAL)),
        rows,
    }
}

/// A year with a heading that is twice in each month, a row that may be a balance, one of sums
/// that isn't in `rows`, and no amounts in March.
pub fn household_loose(seed: u64) -> HouseholdYear {
    let headings = LOOSE.each_ref();
    let mut rows = rows_of(seed, &headings);
    rows.retain(|r| r.month != EMPTY);
    let bytes = write(&headings, &rows, None);
    rows.retain(|r| r.label != SUM);
    HouseholdYear {
        year: YEAR,
        bytes,
        rows,
    }
}

/// A year with an amount every day in each of its labels, so 365 times as many rows.
pub fn household_full(seed: u64, labels: usize) -> HouseholdYear {
    let names = (1..=labels).map(|n| &*Box::leak(format!("Gasto inventado {n}").into_boxed_str()));
    let heading = expenses("GASTOS", Box::leak(names.collect()));
    let mut random = Random::new(seed, "household");
    let mut rows = Vec::new();
    for month in 1..=12 {
        for label in heading.labels {
            for day in 1..=Date::constant(YEAR, month, 1).days_in_month() {
                rows.push(HouseholdRow {
                    month,
                    day,
                    part: heading.part,
                    heading: heading.name,
                    label,
                    written: (*label).into(),
                    amount_minor: random.between(1_000, 1_999),
                    note: None,
                });
            }
        }
    }
    HouseholdYear {
        year: YEAR,
        bytes: write(&[&heading], &rows, None),
        rows,
    }
}

/// The empty template: the same, with a heading of income and no amounts.
pub fn household_template(_seed: u64) -> HouseholdYear {
    let headings: Vec<&Heading> = std::iter::once(&INCOME).chain(&HEADINGS).collect();
    HouseholdYear {
        year: YEAR,
        rows: Vec::new(),
        bytes: write(&headings, &[], None),
    }
}

pub(crate) fn rows(seed: u64) -> Vec<HouseholdRow> {
    let expenses = HEADINGS.iter().filter(|h| h.part == Part::Expense);
    rows_of(seed, &expenses.collect::<Vec<_>>())
}

pub(crate) fn mixed_rows(seed: u64) -> Vec<HouseholdRow> {
    rows_of(seed, &MIXED.each_ref())
}

fn rows_of(seed: u64, headings: &[&Heading]) -> Vec<HouseholdRow> {
    let mut random = Random::new(seed, "household");
    let mut rows = Vec::new();
    for month in 1..=12 {
        for heading in headings {
            for label in heading.labels {
                let count = match *label {
                    BICYCLE | COMPUTER => 1,
                    _ => usize::try_from(random.between(1, 3)).expect("a count"),
                };
                let last = Date::constant(YEAR, month, 1).days_in_month();
                let days = [(1, 9), (10, 18), (19, i64::from(last))];
                for (low, high) in days.into_iter().take(count) {
                    let amount_minor = random.between(990, 189_990);
                    let day = match *label {
                        BICYCLE | COMPUTER => 1,
                        _ => i8::try_from(random.between(low, high)).expect("a day"),
                    };
                    rows.push(HouseholdRow {
                        month,
                        day,
                        part: heading.part,
                        heading: heading.name,
                        label,
                        written: written(label, month, Some(amount_minor)),
                        amount_minor,
                        note: None,
                    });
                }
            }
        }
    }
    let every = rows.len() / NOTES;
    for (n, row) in rows.iter_mut().step_by(every).take(NOTES).enumerate() {
        let more = if n % 3 == 0 {
            "\nRegalo inventado: 5.000"
        } else {
            ""
        };
        row.note = Some(format!("Compra ficticia {n}{more}"));
    }
    rows
}

/// A label as a month's sheet writes it.
fn written(label: &str, month: i8, amount_minor: Option<i64>) -> String {
    match label {
        LIGHT if month % 3 == 0 => format!("{label} (20.000 - 30.000)"),
        CINEMA if month > 9 => format!("{label} "),
        BICYCLE if month > 6 => format!("{label} (pagada)"),
        BICYCLE => format!("{label} ($ 15.990 c/cuota x6)"),
        COMPUTER => match amount_minor {
            Some(minor) => format!("{label} $ {}", text::amount(minor, 0, ',', Some('.'))),
            None => label.into(),
        },
        _ => label.into(),
    }
}

fn write(headings: &[&Heading], rows: &[HouseholdRow], wrong_total: Option<i8>) -> Vec<u8> {
    let summary_name = format!("RESUMEN {YEAR}");
    let summary = summary(headings, rows);
    let months: Vec<_> = (1i8..=12)
        .map(|month| month_sheet(headings, rows, month, wrong_total == Some(month)))
        .collect();
    let mut sheets = vec![Sheet {
        name: &summary_name,
        lines: &summary,
        ..Sheet::default()
    }];
    sheets.extend(MONTHS.iter().zip(&months).map(|(name, month)| Sheet {
        name,
        lines: &month.0,
        notes: &month.1,
        styled: STYLED,
    }));
    xlsx::write(&sheets, Options::default())
}

fn month_sheet(
    headings: &[&Heading],
    rows: &[HouseholdRow],
    month: i8,
    mut has_wrong_total: bool,
) -> (Vec<Vec<Value>>, Vec<Note>) {
    let (mut lines, mut notes) = (Vec::new(), Vec::new());
    if month != WITHOUT_DAYS {
        let days = (1..=31).map(Value::Amount);
        let days = std::iter::once(Value::Empty).chain(days);
        lines.push(days.chain([Value::Text("TOTAL".into())]).collect());
    }
    for heading in headings {
        lines.push(vec![Value::Text(heading.name.into())]);
        for label in heading.labels {
            let is_here = |r: &&HouseholdRow| {
                r.month == month && r.heading == heading.name && r.label == *label
            };
            let here: Vec<&HouseholdRow> = rows.iter().filter(is_here).collect();
            let name = here.first().map(|r| r.written.clone());
            let name = name.unwrap_or_else(|| written(label, month, None));
            let at = lines.len();
            let noted = here
                .iter()
                .filter_map(|r| r.note.as_ref().map(|n| (r.day, n)));
            notes.extend(noted.map(|(day, text)| Note {
                line: at,
                column: day.unsigned_abs().into(),
                text: text.clone(),
            }));
            let days = here.iter().map(|r| (r.day, r.amount_minor)).collect();
            let mut line = line(Value::Text(name), &days, *label != WITHOUT_TOTAL, at);
            if let Some(Value::Formula {
                saved: Some(total), ..
            }) = line.last_mut()
                && std::mem::take(&mut has_wrong_total)
            {
                *total += 1;
            }
            lines.push(line);
        }
        // Kept for a row to come.
        let at = lines.len();
        lines.push(line(Value::Empty, &BTreeMap::new(), true, at));
    }
    (lines, notes)
}

fn line(name: Value, days: &BTreeMap<i8, i64>, has_total: bool, at: usize) -> Vec<Value> {
    let amount = |day: i8| days.get(&day).map_or(Value::Empty, |a| Value::Amount(*a));
    let mut line: Vec<Value> = std::iter::once(name).chain((1..=31).map(amount)).collect();
    if has_total {
        let row = at + 1;
        line.push(Value::Formula {
            formula: format!("SUM(B{row}:AF{row})"),
            saved: Some(days.values().sum()),
        });
    }
    line
}

/// A column of sums for each month, beside text that nobody should import.
fn summary(headings: &[&Heading], rows: &[HouseholdRow]) -> Vec<Vec<Value>> {
    let text = |text: &str| Value::Text(text.into());
    let mut lines = vec![vec![Value::Empty, text("DETALLE")]];
    lines[0].extend(MONTHS.map(text));
    for heading in headings {
        lines.push(vec![text(heading.name)]);
        for label in heading.labels {
            let sum = |month: i8| {
                let here = rows
                    .iter()
                    .filter(|r| r.month == month && r.heading == heading.name && r.label == *label);
                Value::Amount(here.map(|r| r.amount_minor).sum())
            };
            let mut line = vec![text(label), text("Servicio inventado 000-1")];
            line.extend((1..=12).map(sum));
            lines.push(line);
        }
    }
    lines
}
