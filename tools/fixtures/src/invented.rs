//! The movements of most files. Every shop and person in them says that it is invented, as do the
//! names in `month`, `layouts` and `spoiled`: a test checks them all.

use jiff::ToSpan;

use crate::random::Random;
use crate::{Currency, Date, Installment, Movement};

struct Line {
    text: &'static str,
    /// Category in the file, if it names one.
    category: Option<&'static str>,
    is_credit: bool,
    /// Bought in this many cuotas.
    installments: Option<u8>,
}

const fn charge(text: &'static str, category: &'static str) -> Line {
    Line {
        text,
        category: Some(category),
        is_credit: false,
        installments: None,
    }
}

const fn credit(text: &'static str, category: Option<&'static str>) -> Line {
    Line {
        text,
        category,
        is_credit: true,
        installments: None,
    }
}

const fn in_installments(text: &'static str, category: &'static str, of: u8) -> Line {
    Line {
        text,
        category: Some(category),
        is_credit: false,
        installments: Some(of),
    }
}

/// Between them they hold accents, `€`, quotes, a line break and every separator.
const LINES: [Line; 14] = [
    charge("COMPRA ALMACÉN INVENTADO", "Supermercado"),
    charge("Panadería Imaginaria, local 3", "Supermercado"),
    in_installments("Mueblería Inventada", "Casa", 12),
    credit("SUELDO EMPRESA FICTICIA LTDA", Some("Sueldo")),
    charge("Librería \"Páginas Ficticias\"", "Educación"),
    charge("Farmacia Inventada; turno noche", "Salud"),
    charge("Cafetería Ficticia|Centro", "Restaurantes"),
    charge("Ferretería Imaginaria\tcaja 2", "Casa"),
    credit("Transferencia de Persona Imaginaria", None),
    charge("Aerolínea Ficticia 45 €", "Viajes"),
    charge("Arriendo casa señora Inventada\nmes en curso", "Arriendo"),
    in_installments("Zapatería Ñandú Imaginario", "Ropa", 3),
    credit("DEVOLUCIÓN ALMACÉN INVENTADO", Some("Supermercado")),
    charge("CUENTA LUZ ELÉCTRICA FICTICIA", "Cuentas"),
];

pub(crate) fn movements(seed: u64, count: usize, currency: Currency) -> Vec<Movement> {
    let mut random = Random::new(seed, "movements");
    let unit = 10_i64.pow(currency.minor_units.into());
    // At most 20 a day, so 20,000 movements take under three years.
    let days = i64::try_from((count / 20).max(28)).expect("a number of days");
    let end = Date::constant(2026, 11, 28);
    let first_line = random.between(0, 13);
    let mut balance = 2_500_000 * unit;
    (0..count)
        .map(|index| {
            let position = i64::try_from(index).expect("an index");
            let line = &LINES[usize::try_from((first_line + position) % 14).expect("a line")];
            let day = position * days / i64::try_from(count).expect("a count");
            // Pesos in the thousands, dollars with cents.
            let (low, high) = if unit == 1 {
                (990, 189_990)
            } else {
                (199, 99_999)
            };
            let size = random.between(low, high);
            let amount = if line.is_credit { size * 3 } else { -size };
            balance += amount;
            Movement {
                date: end - (days - 1 - day).days(),
                text: line.text.into(),
                amount_minor: amount,
                balance_minor: balance,
                installment: line.installments.map(|of| Installment {
                    number: u8::try_from(random.between(1, of.into())).expect("a cuota"),
                    of,
                }),
                category: line.category.map(Into::into),
            }
        })
        .collect()
}
