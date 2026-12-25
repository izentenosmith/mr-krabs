//! The titles whose meaning is known, whole (DEC-539). The list is in docs/06 too, and a test
//! compares them. A doubtful one is left out: that costs the user one question, and a wrong
//! meaning costs an amount read wrong.

use mrk_domain::category::normalize_name;

use super::grid::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Meaning {
    Date,
    Description,
    Charge,
    Credit,
    Amount,
    Balance,
    Installment,
    Category,
    /// Says nothing about the amount.
    Beside,
}

/// Without accents, in lower case.
const TITLES: [(Meaning, &[&str]); 9] = [
    (Meaning::Date, &["fecha", "date"]),
    (
        Meaning::Description,
        &[
            "descripcion",
            "detalle",
            "glosa",
            "comercio",
            "concepto",
            "description",
            "details",
            "merchant",
        ],
    ),
    (
        Meaning::Charge,
        &[
            "cargo",
            "cargos",
            "debito",
            "debitos",
            "egreso",
            "egresos",
            "giro",
            "giros",
            "retiro",
            "retiros",
            "debit",
            "debits",
            "withdrawal",
            "withdrawals",
        ],
    ),
    (
        Meaning::Credit,
        &[
            "abono",
            "abonos",
            "credito",
            "creditos",
            "deposito",
            "depositos",
            "ingreso",
            "ingresos",
            "credit",
            "credits",
            "deposit",
            "deposits",
        ],
    ),
    (
        Meaning::Amount,
        &["monto", "monto ($)", "monto $", "importe", "amount"],
    ),
    (Meaning::Balance, &["saldo", "balance"]),
    (
        Meaning::Installment,
        &["cuota", "cuotas", "installment", "installments"],
    ),
    (Meaning::Category, &["categoria", "category"]),
    (
        Meaning::Beside,
        &[
            "sucursal",
            "n° documento",
            "numero de documento",
            "branch",
            "document number",
        ],
    ),
];
/// In bytes, with room for accents and spaces. A longer text isn't looked at: one that many cells
/// share would be gone through for each.
const LONGEST: usize = 100;

pub(super) fn meaning(cell: &Cell) -> Option<Meaning> {
    let Cell::Text(text) = cell else {
        return None;
    };
    // No title has a digit, and most cells do.
    if text.len() > LONGEST || text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let title = normalize_name(text);
    let known = TITLES.iter().find(|(_, t)| t.contains(&&*title));
    known.map(|(meaning, _)| *meaning)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_known_titles_are_those_of_the_docs() {
        let docs = include_str!("../../../../docs/06-statement-ingestion.md");
        let table = docs.split("| Known titles | Meaning |").nth(1).unwrap();
        let rows = table.lines().skip(2).take_while(|l| l.starts_with('|'));
        let documented: Vec<Vec<String>> = rows
            .map(|row| {
                let titles = row.split('`').skip(1).step_by(2);
                titles.map(normalize_name).collect()
            })
            .collect();
        let known: Vec<Vec<&str>> = TITLES.iter().map(|(_, t)| t.to_vec()).collect();
        assert_eq!(documented, known);
    }

    #[test]
    fn a_title_is_known_whole_and_only_once() {
        let title = |text: &str| meaning(&Cell::Text(text.into()));
        for text in [
            "Monto operación",
            "Monto US$",
            "Saldo anterior",
            "Valor",
            "",
        ] {
            assert_eq!(title(text), None, "{text}");
        }
        assert_eq!(title("  DESCRIPCIÓN "), Some(Meaning::Description));
        for (wanted, titles) in TITLES {
            for text in titles {
                assert_eq!(title(text), Some(wanted), "{text}");
            }
        }
    }
}
