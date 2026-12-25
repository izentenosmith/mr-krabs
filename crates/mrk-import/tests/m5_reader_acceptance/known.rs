//! An amount is suggested only when the file's titles leave one way to read it (DEC-539).

use mrk_fixtures::layouts::STATEMENTS;
use mrk_fixtures::{self as files, Column, Holds, StatementLayout};
use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::support::*;

fn draft(bytes: &[u8], extension: &str) -> MappingDraft {
    let file = open_bytes(bytes, extension, &mut Spent::default()).unwrap();
    file.suggest().unwrap()
}

fn csv(text: &str) -> MappingDraft {
    draft(text.as_bytes(), "csv")
}

fn single(column: u32, charges: ChargeSign) -> Option<AmountColumns> {
    Some(AmountColumns::Single { column, charges })
}

/// The file of `layout` with `count` movements, and how it is suggested.
fn suggested(layout: &StatementLayout, count: usize) -> MappingDraft {
    let movements = files::movements(SEED, count, layout.currency);
    let extension = match file_format(layout) {
        FileFormat::Csv => "csv",
        FileFormat::Xlsx => "xlsx",
        FileFormat::Xls => "xls",
    };
    draft(&files::statement(layout, &movements).bytes, extension)
}

/// Every layout of the generator, and whether its amount is suggested. Layout A of the owner's
/// files is `card-sections-xls`.
#[test]
fn ac14_every_layout_but_the_one_without_titles_gets_its_amount() {
    let asked: Vec<&str> = STATEMENTS
        .iter()
        .filter(|(_, layout)| suggested(layout, 30).amount.is_none())
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(asked, ["account-no-titles-csv"]);
}

/// Enough for each layout to say how it writes a charge.
const MOVEMENTS: usize = 12;

#[test]
fn ac14_one_unknown_title_anywhere_leaves_the_amount_to_the_user() {
    let mut tried = 0;
    for (name, layout) in STATEMENTS.iter().filter(|(_, layout)| layout.has_titles) {
        assert!(suggested(layout, MOVEMENTS).amount.is_some(), "{name}");
        for title in ["Columna inventada", "US$", "Moneda", "Saldo anterior", ""] {
            for value in ["texto inventado", "1.234"] {
                for place in 0..=layout.columns.len() {
                    let mut columns = layout.columns.to_vec();
                    let holds = Holds::Other(value);
                    columns.insert(place, Column { title, holds });
                    // The description's merged cells would hide what is in them.
                    let format = match layout.format {
                        files::Format::Xls { sheet, dates, .. } => files::Format::Xls {
                            sheet,
                            dates,
                            empty_sheets: &[],
                            merged: &[],
                        },
                        other => other,
                    };
                    let wider = StatementLayout {
                        columns: columns.leak(),
                        format,
                        ..**layout
                    };
                    let amount = suggested(&wider, MOVEMENTS).amount;
                    assert_eq!(amount, None, "{name}: {title:?}, {value:?} at {place}");
                    tried += 1;
                }
            }
        }
    }
    assert!(tried > 1_000, "{tried}");
}

#[test]
fn ac14_what_changes_an_amount_is_asked_about() {
    for text in [
        // The total of a purchase beside its month's.
        "Fecha;Comercio;Monto operación;Cuotas;Cuota mensual\n\
         03/12/2026;Tienda Ficticia;120.000;03/12;10.000\n",
        "Fecha;Comercio;Monto;Cuotas;Cuota mensual\n\
         03/12/2026;Tienda Ficticia;120.000;03/12;10.000\n",
        // Another currency.
        "Fecha;Comercio;Cuotas;Monto $;US$\n03/12/2026;Tienda Ficticia;01/01;5.990;0\n\
         04/12/2026;Hotel Ficticio;01/01;0;45,00\n",
        "Fecha;Comercio;Cuotas;Moneda;Monto\n03/12/2026;Tienda Ficticia;01/01;CLP;5.990\n\
         04/12/2026;Hotel Ficticio;01/01;USD;45,00\n",
        "Fecha;Comercio;Cuotas;Monto US$\n03/12/2026;Tienda Ficticia;01/01;45,00\n",
        // Two of a kind.
        "Fecha;Detalle;Monto;Saldo;Saldo\n03/12/2026;Tienda;-10;90;900\n\
         04/12/2026;Cine;-20;70;880\n",
        "Fecha;Fecha;Detalle;Cargo;Abono\n03/12/2026;02/12/2026;Tienda;10;\n",
        "Fecha;Detalle;Cargo;Abono;Cargo;Abono\n03/12/2026;Tienda;10;;;\n04/12/2026;Hotel;;;5;\n",
        "Fecha;Detalle;Monto;Cargo;Abono\n03/12/2026;Tienda;10;10;\n",
        "Fecha;Detalle;Cuotas;Monto;Saldo;Saldo\n03/12/2026;Tienda;01/01;10;90;900\n",
        "Fecha;Detalle;Comercio;Cargo;Abono\n03/12/2026;Compra;Tienda;10;\n",
        // Its dates are in another column, or its amounts can't be read.
        "Fecha;N° documento;Detalle;Cargo;Abono\n3-dic;03/12/2026;Tienda;10;\n",
        "Fecha;Detalle;Cargo;Abono\n03/12/2026;Tienda;5990 pesos;\n",
        // A word that says which came in.
        "Date,Description,Amount,Type\n12/13/2026,Fictional Shop,12.50,Withdrawal\n\
         12/14/2026,Salary,900.00,Deposit\n",
        // Nothing says how a charge is written.
        "Fecha;Detalle;Monto\n03/12/2026;Tienda;5.990\n04/12/2026;Sueldo;7.000\n",
        "Fecha;Detalle;Monto\n03/12/2026;Pago;-5.990\n04/12/2026;Pago;-7.000\n",
        "Fecha;Detalle;Monto\n03/12/2026;Tienda;+5.990\n04/12/2026;Pago;-7.000\n",
        // Its purchases and its balance say the opposite.
        "Fecha;Detalle;Cuotas;Monto;Saldo\n03/12/2026;Tienda;01/01;10;90\n\
         04/12/2026;Cine;01/01;20;110\n",
        // A payment without a sign, or a purchase that isn't in cuotas.
        "Fecha;Comercio;Cuotas;Monto\n03/12/2026;Tienda Ficticia;01/01;5.990\n\
         04/12/2026;Pago;;100.000\n",
        // No titles.
        "03/12/2026;Tienda Ficticia;123456;$5.990.-\n04/12/2026;Cine Ficticio;123457;$7.000.-\n",
        "03/12/2026;Tienda Ficticia;-5.990;94.010\n04/12/2026;Cine Ficticio;-1.000;93.010\n",
    ] {
        assert_eq!(csv(text).amount, None, "{text}");
    }
}

#[test]
fn ac14_the_titles_are_those_of_the_movements_and_not_of_a_summary() {
    let titles = "Fecha;Descripción;Cargo;Abono;Saldo\n";
    let movements = "03/12/2026;Tienda Ficticia;5.990;;94.010\n04/12/2026;Sueldo;;7.000;101.010\n";
    for (summary, header_row) in [
        (
            "Cartola Ficticia\nFecha corte;Cuenta;Total cargos;Total abonos;Saldo final\n\
             31/12/2026;Cuenta Vista;6.990;7.000;100.010\n",
            4,
        ),
        // One with the same titles.
        (
            "Fecha;Detalle;Cargos;Abonos;Saldo\n31/12/2026;Resumen;6.990;7.000;100.010\n",
            3,
        ),
        ("30/12/2026;Total facturado;12.990\n", 2),
    ] {
        let draft = csv(&format!("{summary}{titles}{movements}"));
        assert_eq!(draft.header_row, header_row, "{summary}");
        assert_eq!((draft.date, draft.description), (Some(0), Some(1)));
        // What is above the titles isn't read, and that line may be a movement.
        assert_eq!(draft.amount, None, "{summary}");
    }
    let above = "Cartola Ficticia\n30/12/2026;Persona Imaginaria\n";
    let draft = csv(&format!("{above}{titles}{movements}"));
    let (debit, credit) = (2, 3);
    let wanted = AmountColumns::DebitCredit { debit, credit };
    assert_eq!((draft.header_row, draft.amount), (3, Some(wanted)));
}

#[test]
fn ac14_a_second_table_or_second_titles_are_asked_about() {
    let titles = "Fecha;Descripción;Cargo;Abono\n";
    let movements = "03/12/2026;Tienda Ficticia;5.990;\n04/12/2026;Sueldo;;7.000\n";
    for text in [
        // The second section may be in another currency.
        format!("{titles}{movements}Movimientos internacionales\n{titles}{movements}"),
        format!("{titles}{movements}Fecha;Descripción;Monto US$;\n05/12/2026;Hotel;45;\n"),
        // Something between the titles and the first movement.
        format!("{titles};;US$;US$\n{movements}"),
    ] {
        assert_eq!(csv(&text).amount, None, "{text}");
    }
    assert!(csv(&format!("{titles}{movements}")).amount.is_some());
}

#[test]
fn ac14_known_titles_get_their_amount() {
    let two = |debit, credit| Some(AmountColumns::DebitCredit { debit, credit });
    for (text, wanted) in [
        (
            "Date,Description,Withdrawal,Deposit,Balance\n12/13/2026,Fictional Shop,12.50,,87.50\n\
             12/14/2026,Salary,,900.00,987.50\n",
            two(2, 3),
        ),
        (
            "Fecha;Descripción;Giro;Depósito;Saldo\n03/12/2026;Tienda Ficticia;5.990;;94.010\n",
            two(2, 3),
        ),
        (
            "FECHA;  Detalle ;N° documento;Monto;Saldo\n03/12/2026;Tienda;123456;-5.990;94.010\n\
             04/12/2026;Sueldo;123457;7.000;101.010\n",
            single(3, ChargeSign::Negative),
        ),
        (
            "Fecha;Comercio;Cuotas;Monto ($)\n03/12/2026;Tienda Ficticia;03/12;5.990\n\
             04/12/2026;Pago;;-100.000\n",
            single(3, ChargeSign::Positive),
        ),
    ] {
        assert_eq!(csv(text).amount, wanted, "{text}");
    }
}

#[test]
fn ac01_a_last_date_that_cannot_be_read_leaves_no_closing_balance() {
    let closing = |last: &str| {
        let text = format!(
            "Fecha;Detalle;Monto;Saldo\n03/12/2026;Tienda Ficticia;-10;90\n\
             04/12/2026;Cine Ficticio;-20;70\n{last}\n"
        );
        let mapping = csv(&text).complete().unwrap();
        let read = read(text.as_bytes(), "csv", &mapping, Currency::CLP).unwrap();
        read.closing_balance.map(|m| m.minor)
    };
    assert_eq!(closing("05-dic-2026;Sueldo;50;120"), None);
    assert_eq!(closing("Total;;-30;70"), Some(70));
    assert_eq!(closing(";Total;-30;70"), Some(70));
}

#[test]
fn ac01_the_closing_balance_is_never_the_previous_one() {
    let text = "Fecha;Descripción;Saldo anterior;Cargo;Abono;Saldo\n\
                03/12/2026;Tienda Ficticia;100.000;5.990;;94.010\n\
                04/12/2026;Sueldo;94.010;;7.000;101.010\n";
    assert_eq!(csv(text).balance, Some(5));
    let text = text.replace("Saldo\n", "Saldo final\n");
    assert_eq!(csv(&text).balance, None);
}
