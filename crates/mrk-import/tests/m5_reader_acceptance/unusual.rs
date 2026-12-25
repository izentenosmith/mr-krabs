//! Files that a bank may well write and the generator doesn't: each is suggested and read, and
//! nothing in it is taken for something else without a word.

use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::support::*;

/// Line, description, amount and balance of each row, read as it is suggested.
type Seen = (u32, String, Option<i64>, Option<i64>);

fn suggested(csv: &str) -> (SourceFile, Mapping) {
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let mapping = file.suggest().unwrap().complete().expect(csv);
    (file, mapping)
}

fn statement(csv: &str, currency: Currency) -> Statement {
    read(csv.as_bytes(), "csv", &suggested(csv).1, currency).expect(csv)
}

fn rows(csv: &str) -> Vec<Seen> {
    let rows = statement(csv, Currency::CLP).rows.into_iter();
    let minor = |money: Option<mrk_money::Money>| money.map(|m| m.minor);
    rows.map(|r| (r.line, r.description, minor(r.amount), minor(r.balance)))
        .collect()
}

fn row(line: u32, text: &str, amount: i64, balance: impl Into<Option<i64>>) -> Seen {
    (line, text.into(), Some(amount), balance.into())
}

/// The file doesn't say which its amount is, or how it writes a charge.
fn asks(csv: &str) {
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    assert_eq!(file.suggest().unwrap().amount, None, "{csv}");
}

#[test]
fn ac14_the_signs_are_suggested_only_when_the_file_says_them() {
    for title in ["Cuotas", "N° documento"] {
        let csv = format!(
            "Fecha;Comercio;Monto;{title}\n03/12/2026;Tienda Ficticia;5.990;1\n\
             04/12/2026;Cine Ficticio;7.000;3\n"
        );
        assert_eq!(amounts(&csv), [Some(-5_990), Some(-7_000)], "{title}");
        // Some with a minus and some without a sign: a card's payment, or an account's charge.
        asks(&format!("{csv}05/12/2026;Pago;-100.000;1\n"));
    }
    // What is in cuotas is a purchase, so it says how a charge is written.
    let card = "Fecha;Comercio;Cuotas;Monto\n03/12/2026;Tienda Ficticia;03/12;5.990\n";
    let csv = format!("{card}04/12/2026;Pago;;-100.000\n");
    assert_eq!(amounts(&csv), [Some(-5_990), Some(100_000)]);
    let csv = csv
        .replace("5.990", "-5.990")
        .replace("-100.000", "100.000");
    assert_eq!(amounts(&csv), [Some(-5_990), Some(100_000)]);
    asks(&format!("{card}04/12/2026;Cine Ficticio;01/03;-1.000\n"));
    // Another date is no cuota.
    let csv = "Fecha;Detalle;Fecha contable;Monto\n03/12/2026;Sueldo;03/12;+5.990\n";
    assert_eq!(suggested(csv).1.installment, None);
    // One line with a balance doesn't say whether it went up or down.
    let line = "03/12/2026;Sueldo;1.000;1.500\n";
    for title in ["Saldo", "Disponible"] {
        asks(&format!("Fecha;Detalle;Monto;{title}\n{line}"));
    }
    // A balance that some line contradicts says nothing.
    asks(&format!(
        "Fecha;Detalle;Monto;Saldo\n{line}04/12/2026;Otro;70;1.570\n05/12/2026;Cine;10;1.560\n"
    ));
    // A line that is called a deposit isn't a charge.
    asks("Fecha;Detalle;Monto;Tipo\n03/12/2026;Tienda;1.000;Cargo\n04/12/2026;Sueldo;70;Abono\n");
}

#[test]
fn ac14_the_signs_are_those_of_every_line() {
    let many = "03/12/2026;Tienda Ficticia;5.990\n".repeat(19_999);
    let csv = format!("Fecha;Comercio;Monto\n{many}");
    let charges = ChargeSign::Positive;
    let wanted = AmountColumns::Single { column: 2, charges };
    assert_eq!(suggested(&csv).1.amount, wanted);
    asks(&format!("{csv}04/12/2026;Pago;-100.000\n"));
}

#[test]
fn ac14_two_equal_deposits_are_told_by_their_dates() {
    let csv = |second: &str| {
        format!(
            "Fecha;Detalle;Monto;Saldo\n15/12/2026;Sueldo;1.000;1.500\n\
             {second}/12/2026;Sueldo;1.000;2.500\n"
        )
    };
    assert_eq!(amounts(&csv("16")), [Some(1_000), Some(1_000)]);
    assert_eq!(amounts(&csv("14")), [Some(-1_000), Some(-1_000)]);
    asks(&csv("15"));
}

#[test]
fn ac14_the_amount_is_suggested_only_when_there_is_no_other() {
    for (titles, line) in [
        ("Monto US$;Monto $", "12,00;11.400"),
        ("Monto moneda origen;Monto US$", "45,00;52,30"),
        ("Monto total;N° cuotas;Valor cuota", "120.000;12;10.000"),
        (
            "Monto operación;Cuota;Valor cuota mensual",
            "120.000;03/12;10.000",
        ),
        ("N° documento;Pesos", "123456;-5.990"),
        ("N° documento;Monto", "123456;sin monto"),
        ("Cargo;Cargo US$;Abono", "5.990;;"),
        ("Monto;Abono", "5.990;"),
        ("Pesos", "-5.990"),
        ("Cupo utilizado", "5.990"),
    ] {
        asks(&format!(
            "Fecha;Comercio;{titles}\n03/12/2026;Tienda Ficticia;{line}\n"
        ));
    }
    // Without titles: a document beside a deposit only, and more than one number on one line.
    asks("03/12/2026;Tienda Ficticia;123456;-5.990;94.010\n");
    asks("03/12/2026;Tienda Ficticia;-5.990;94.010\n");
    let csv = "03/12/2026;Tienda;;5.990;;94.010\n04/12/2026;Transferencia;123456;;7.000;101.010\n\
               05/12/2026;Cine;;1.000;;100.010\n06/12/2026;Kiosco;;500;;99.510\n";
    let wanted = [-5_990, 7_000, -1_000, -500].map(Some);
    assert_eq!(amounts(csv), wanted);
    // The balance to start from has neither.
    let csv = "01/12/2026;Saldo inicial;0;0;100.000\n03/12/2026;Tienda;5.990;0;94.010\n\
               04/12/2026;Cine;1.000;0;93.010\n05/12/2026;Sueldo;0;7.000;100.010\n";
    assert_eq!(
        amounts(csv),
        [None, Some(-5_990), Some(-1_000), Some(7_000)]
    );
}

#[test]
fn ac14_what_is_suggested_can_be_saved() {
    let suits = |csv: &str| {
        let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
        let draft = file.suggest().unwrap();
        if let Some(mapping) = draft.complete() {
            let misfit = file.misfit(&mapping, &mut Spent::default()).unwrap();
            assert_eq!(misfit, None, "{csv}");
        }
        draft
    };
    let untitled = suits("Fecha;;Monto;Saldo\n03/12/2026;Tienda;-5.990;94.010\n");
    assert_eq!(untitled.description, None);
    suits("Fecha;Descripción;;Saldo\n03/12/2026;Tienda;-990;9010\n");
    let unknown =
        suits("Día;Lugar;Plata\n03/12/2026;Tienda;-990;9010\n04/12/2026;Cine;-500;8510\n");
    assert_eq!((unknown.header_row, unknown.amount), (1, None));
    suits("Banco;Cuenta;Titular;123\n03/12/2026;Tienda;-990\n04/12/2026;Cine;-500\n");
}

#[test]
fn ac14_without_titles_the_amount_and_the_balance_add_up() {
    let oldest_first = "03/12/2026;Tienda Ficticia;123456;-5.990;94.010\n\
                        04/12/2026;Cine Ficticio;123457;-1.000;93.010\n\
                        05/12/2026;Sueldo;123458;7.000;100.010\n";
    let wanted = [
        row(1, "Tienda Ficticia", -5_990, 94_010),
        row(2, "Cine Ficticio", -1_000, 93_010),
        row(3, "Sueldo", 7_000, 100_010),
    ];
    assert_eq!(rows(oldest_first), wanted);
    let newest_first: Vec<&str> = oldest_first.lines().rev().collect();
    let amounts: Vec<_> = rows(&newest_first.join("\n"))
        .into_iter()
        .map(|r| r.2)
        .collect();
    assert_eq!(amounts, [Some(7_000), Some(-1_000), Some(-5_990)]);
}

#[test]
fn ac14_a_date_above_the_titles_does_not_hide_them() {
    let csv = "Cuenta;000-1\n30/12/2026;Banco Ficticio\n\
               Fecha;Descripción;N° documento;Monto;Saldo\n\
               03/12/2026;Tienda Ficticia;123456;-5.990;94.010\n\
               04/12/2026;Cine Ficticio;123457;-1.000;93.010\n";
    assert_eq!(suggested(csv).1.header_row, 3);
    assert_eq!(
        rows(csv),
        [
            row(4, "Tienda Ficticia", -5_990, 94_010),
            row(5, "Cine Ficticio", -1_000, 93_010)
        ]
    );
}

#[test]
fn ac14_the_balance_or_a_plus_says_which_amounts_came_in() {
    let titles = "Fecha;Descripción;Monto;Saldo\n";
    // Only deposits, and nothing else to tell them by.
    let csv = format!("{titles}15/12/2026;Sueldo;1.000;1.500\n16/12/2026;Otro;70;1.570\n");
    assert_eq!(
        rows(&csv),
        [row(2, "Sueldo", 1_000, 1_500), row(3, "Otro", 70, 1_570)]
    );
    // Only charges, written without a sign.
    let csv = format!("{titles}15/12/2026;Tienda;1.000;1.500\n16/12/2026;Cine;70;1.430\n");
    assert_eq!(
        rows(&csv),
        [row(2, "Tienda", -1_000, 1_500), row(3, "Cine", -70, 1_430)]
    );
    let csv = format!("{titles}15/12/2026;Sueldo;+1.000;1.500\n");
    assert_eq!(rows(&csv), [row(2, "Sueldo", 1_000, 1_500)]);
    let csv = "Fecha;Descripción;Monto\n15/12/2026;Tienda;-10\n16/12/2026;Sueldo;+20\n\
               17/12/2026;Sueldo;+30\n";
    let amounts: Vec<_> = rows(csv).into_iter().map(|r| r.2).collect();
    assert_eq!(amounts, [Some(-10), Some(20), Some(30)]);
}

#[test]
fn ac14_other_usual_titles_and_marks_are_known() {
    let csv = "Fecha;Detalle;Egresos;Ingresos;Saldo\n03/12/2026;Tienda Ficticia;5.990;;10\n\
               04/12/2026;Sueldo;;1.000;1.010\n";
    assert_eq!(
        rows(csv),
        [
            row(2, "Tienda Ficticia", -5_990, 10),
            row(3, "Sueldo", 1_000, 1_010)
        ]
    );
    let csv = "Fecha contable;Fecha transacción;Lugar;Monto\n\
               03/12/2026;02/12/2026;Tienda Ficticia;-5 990\n\
               03/12/2026;02/12/2026;Cine Ficticio;-12 500\n";
    assert_eq!(
        rows(csv),
        [
            row(2, "Tienda Ficticia", -5_990, None),
            row(3, "Cine Ficticio", -12_500, None)
        ]
    );
    // Four decimals: 0,1230 UF.
    let csv = "Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;0.123\n";
    let read = statement(csv, Currency::CLF);
    assert_eq!(read.rows[0].amount.unwrap().minor, -1_230);
}

#[test]
fn ac07_an_amount_is_read_wherever_its_sign_is() {
    let amount = |text: &str, currency: Currency| {
        let csv = format!("Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;{text}\n");
        let mapping = Mapping {
            sheet: None,
            encoding: Some(TextEncoding::Utf8),
            delimiter: Some(';'),
            header_row: 1,
            date: 0,
            date_format: DateFormat::DayMonthYear,
            description: 1,
            amount: AmountColumns::Single {
                column: 2,
                charges: ChargeSign::Negative,
            },
            decimal: if currency == Currency::CLP { ',' } else { '.' },
            category: None,
            installment: None,
            balance: None,
        };
        let read = read(csv.as_bytes(), "csv", &mapping, currency).unwrap();
        read.rows[0].amount.map(|m| m.minor)
    };
    let pesos = |text: &str| amount(text, Currency::CLP);
    for text in [
        "-5.990",
        "$-5.990",
        "$ -5.990",
        "-$5.990",
        "5.990-",
        "$ 5.990 -",
        "(5.990)",
        "($5.990)",
        "-5 990",
        "-5.990,00",
    ] {
        assert_eq!(pesos(text), Some(-5_990), "{text}");
    }
    for text in ["5.990", "+5.990", "$+5.990", "5990,00"] {
        assert_eq!(pesos(text), Some(5_990), "{text}");
    }
    for text in [
        "(-5.990)",
        "--5.990",
        "-5.990-",
        "+-5.990",
        "5-990",
        "5.990,50",
        "5.990,000",
        "-",
        "$",
        "\"5.990\n500\"",
        "5990 10",
        "100 3",
    ] {
        assert_eq!(pesos(text), None, "{text}");
    }
    let dollars = |text: &str| amount(text, Currency::USD);
    assert_eq!(dollars("$12.50"), Some(1_250));
    assert_eq!(dollars("-US$12.50"), Some(-1_250));
    assert_eq!(dollars("CLP 12.50"), None);
}

#[test]
fn ac11_a_dash_beside_an_amount_is_an_empty_cell() {
    let csv = "Fecha;Detalle;Cargo;Abono\n03/12/2026;Tienda Ficticia;5.990;-\n\
               04/12/2026;Sueldo;–;1.000\n";
    assert_eq!(
        rows(csv),
        [
            row(2, "Tienda Ficticia", -5_990, None),
            row(3, "Sueldo", 1_000, None)
        ]
    );
}

#[test]
fn ac02_a_quote_inside_a_text_loses_no_movement() {
    let csv = "Fecha;Detalle;Monto;Saldo\n03/12/2026;\"Tienda El Sol;-5.990;94.010\n\
               04/12/2026;Cine 3\" estreno;-7.000;87.010\n05/12/2026;\"Con; todo\";-10;87.000\n\
               06/12/2026;\"Sin cerrar;-1;86.999\n";
    assert_eq!(
        rows(csv),
        [
            row(2, "\"Tienda El Sol", -5_990, 94_010),
            row(3, "Cine 3\" estreno", -7_000, 87_010),
            row(4, "Con; todo", -10, 87_000),
            row(5, "\"Sin cerrar", -1, 86_999),
        ]
    );
}

#[test]
fn ac01_the_closing_balance_is_the_last_one_in_time() {
    let closing = |lines: &[&str]| {
        let csv = format!("Fecha;Detalle;Monto;Saldo\n{}\n", lines.join("\n"));
        let mapping = Mapping {
            amount: AmountColumns::Single {
                column: 2,
                charges: ChargeSign::Negative,
            },
            ..suggested("Fecha;Detalle;Monto;Saldo\n03/12/2026;Tienda Ficticia;-10;90\n").1
        };
        let read = read(csv.as_bytes(), "csv", &mapping, Currency::CLP).unwrap();
        read.closing_balance.map(|m| m.minor)
    };
    let (a, b, c) = (
        "03/12/2026;Tienda Ficticia;-10;90",
        "04/12/2026;Cine Ficticio;-20;70",
        "05/12/2026;Sueldo;50;120",
    );
    assert_eq!(closing(&[a, b, c]), Some(120));
    assert_eq!(closing(&[c, b, a]), Some(120));
    assert_eq!(closing(&[a, c, b]), None);
    assert_eq!(closing(&[a]), Some(90));
    // A movement above the first date that can be read may be the last one.
    assert_eq!(closing(&["05-dic-2026;Sueldo;50;120", b, a]), None);
    assert_eq!(closing(&["Saldos en pesos", b, a]), Some(70));
    let [a, b, c] = [a, b, c].map(|line| format!("03{}", &line[2..]));
    assert_eq!(closing(&[&a, &b, &c]), Some(120));
    assert_eq!(closing(&[&c, &b, &a]), Some(120));
    assert_eq!(closing(&[&a, &c, &b]), None);
}

#[test]
fn ac13_a_date_cell_that_holds_nothing_is_no_date() {
    let text = |place: &str, text: &str| {
        format!("<c r=\"{place}\" t=\"inlineStr\"><is><t>{text}</t></is></c>")
    };
    // The generator's second style shows a date.
    for (value, is_date) in [("0", false), ("0.5", false), ("1", true)] {
        let rows = format!(
            "<row r=\"1\">{}{}<c r=\"C1\"><v>-10</v></c></row>\
             <row r=\"2\"><c r=\"A2\" s=\"1\"><v>{value}</v></c>{}<c r=\"C2\"><v>-10</v></c></row>",
            text("A1", "03/12/2026"),
            text("B1", "Tienda Ficticia"),
            text("B2", "Total"),
        );
        let file =
            crate::styles::with_part("xl/worksheets/sheet1.xml", &crate::hostile::sheet(&rows));
        let source = open_bytes(&file, "xlsx", &mut Spent::default()).unwrap();
        let mapping = source.suggest().unwrap().complete().unwrap();
        let read = read(&file, "xlsx", &mapping, Currency::CLP).unwrap();
        let last = &read.rows[1];
        assert_eq!(
            (last.date.is_some(), last.is_closing_line),
            (is_date, !is_date),
            "{value}"
        );
    }
}

#[test]
fn ac27_a_format_without_titles_is_recognised_in_any_currency() {
    for (line, currency) in [
        ("03/12/2026;Tienda Ficticia;-$ 5.990", Currency::CLP),
        ("03/12/2026;Tienda Ficticia;5.990 CLP", Currency::CLP),
        ("03/12/2026;Tienda Ficticia;-12,3456", Currency::CLF),
        ("03/12/2026;Tienda Ficticia;-US$ 12,34", Currency::USD),
    ] {
        let (file, mapping) = suggested(line);
        assert_eq!(statement(line, currency).rows[0].issues.len(), 0, "{line}");
        let mut spent = Spent::default();
        let titles = file.titles(&mapping, &mut spent).unwrap();
        assert_eq!(titles, [None, None, None]);
        let next = open_bytes(format!("{line}\n{line}").as_bytes(), "csv", &mut spent).unwrap();
        let found = next.locate(&mapping, &titles, &mut spent).expect(line);
        assert_eq!(found.header_row, 0);
        let wider = open_bytes(format!("{line};1").as_bytes(), "csv", &mut spent).unwrap();
        assert!(
            wider.locate(&mapping, &titles, &mut spent).is_none(),
            "{line}"
        );
    }
}

#[test]
fn ac15_a_category_has_40_characters_at_most() {
    let category = |length: usize| {
        let name = "c".repeat(length);
        suggested(&format!(
            "Fecha;Detalle;Categoría;Monto\n03/12/2026;Tienda Ficticia;{name};-10\n"
        ))
        .1
        .category
    };
    assert_eq!((category(40), category(41)), (Some(2), None));
}

#[test]
fn ac30_a_mapping_that_does_not_suit_the_file_says_where() {
    let csv = "Banco Ficticio;000-1\nFecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;-$ 5.990\n\
               04/12/2026;Cine Ficticio;-1.000\n";
    let (file, good) = suggested(csv);
    let says =
        |file: &SourceFile, mapping: &Mapping| file.misfit(mapping, &mut Spent::default()).unwrap();
    assert_eq!(says(&file, &good), None);
    // A movement would be kept as titles; an empty line has none; without them, there are some.
    for header_row in [3, 4, 5, 0] {
        let mapping = Mapping {
            header_row,
            ..good.clone()
        };
        assert_eq!(
            says(&file, &mapping),
            Some(Misfit::HeaderRow),
            "{header_row}"
        );
    }
    let wide = Mapping {
        balance: Some(3),
        ..good.clone()
    };
    assert_eq!(says(&file, &wide), Some(Misfit::Column(3)));
    let last = Mapping {
        balance: Some(2),
        ..good.clone()
    };
    assert_eq!(says(&file, &last), None);
    // Dates that can be read, but no amount beside any of them.
    let unread = "Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;5990 pesos\nTotal;;5.990\n";
    let unread = open_bytes(unread.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let mapping = Mapping {
        header_row: 1,
        ..good.clone()
    };
    assert_eq!(says(&unread, &mapping), Some(Misfit::Unread(2)));
    // A heading is not titles.
    let csv = "Banco Ficticio;000-1\n03/12/2026;Tienda Ficticia;-$ 5.990\n";
    let (file, untitled) = suggested(csv);
    let untitled = Mapping {
        header_row: 0,
        ..untitled
    };
    assert_eq!(says(&file, &untitled), None);
}

#[test]
fn a_description_is_recorded_up_to_500_characters() {
    let long = "ñ".repeat(501);
    assert_eq!(recorded_description(&long), "ñ".repeat(500));
    assert_eq!(recorded_description(&long[2..]), "ñ".repeat(500));
}

fn amounts(csv: &str) -> Vec<Option<i64>> {
    rows(csv).into_iter().map(|r| r.2).collect()
}

#[test]
fn ac14_cargo_and_abono_without_titles_lose_no_deposit() {
    for nothing in ["", "0", "-"] {
        let csv = format!(
            "03/12/2026;Tienda Ficticia;5.990;{nothing};94.010\n\
             04/12/2026;Cine Ficticio;1.000;{nothing};93.010\n\
             05/12/2026;Sueldo;{nothing};7.000;100.010\n\
             06/12/2026;Farmacia Ficticia;2.000;{nothing};98.010\n\
             07/12/2026;Kiosco Ficticio;500;{nothing};97.510\n"
        );
        let wanted = [-5_990, -1_000, 7_000, -2_000, -500].map(Some);
        assert_eq!(amounts(&csv), wanted, "{nothing:?}");
        assert_eq!(suggested(&csv).1.balance, Some(4), "{nothing:?}");
    }
}

#[test]
fn ac02_a_quote_left_open_takes_no_movement_with_it() {
    let csv = "Fecha;Detalle;Monto;Saldo\n03/12/2026;\"Tienda El Sol;-5.990;94.010\n\
               04/12/2026;Televisor 32\";-7.000;87.010\n";
    assert_eq!(
        rows(csv),
        [
            row(2, "\"Tienda El Sol", -5_990, 94_010),
            row(3, "Televisor 32\"", -7_000, 87_010),
        ]
    );
    // One that does hold a line break and the delimiter, and spaces after its quote.
    let csv = "Fecha;Detalle;Monto\n\"03/12/2026\" ;\"Tienda\nSucursal; Centro\" ;\"-5.990\" \n";
    assert_eq!(
        rows(csv),
        [row(2, "Tienda\nSucursal; Centro", -5_990, None)]
    );
}

#[test]
fn ac14_the_balance_adds_up_whatever_the_mark_of_the_currency() {
    for mark in ["$", "$ ", "CLP "] {
        let csv = format!(
            "Fecha;Descripción;Monto;Saldo\n15/12/2026;Sueldo;{mark}1.000;{mark}1.500\n\
             16/12/2026;Otro;{mark}70;{mark}1.570\n"
        );
        assert_eq!(amounts(&csv), [Some(1_000), Some(70)], "{mark}");
        let csv = format!(
            "03/12/2026;Tienda Ficticia;123456;{mark}-5.990;{mark}94.010\n\
             04/12/2026;Cine Ficticio;123457;{mark}-1.000;{mark}93.010\n"
        );
        let wanted = [
            row(1, "Tienda Ficticia", -5_990, 94_010),
            row(2, "Cine Ficticio", -1_000, 93_010),
        ];
        assert_eq!(rows(&csv), wanted, "{mark}");
    }
}

#[test]
fn ac14_a_count_beside_a_number_is_no_amount_and_balance() {
    asks(
        "03/12/2026;Tienda Ficticia;5.990;1;1001\n04/12/2026;Cine Ficticio;7.000;1;1002\n\
         05/12/2026;Kiosco Ficticio;500;1;1003\n",
    );
    asks(
        "03/12/2026;Tienda Ficticia;5.990;1\n04/12/2026;Cine Ficticio;7.000;3\n\
         05/12/2026;Pago;-100.000;1\n",
    );
}

#[test]
fn ac14_a_number_that_follows_the_amount_is_asked_about() {
    // The same numbers mean the opposite under each title.
    for title in ["Disponible", "Cupo utilizado", "Saldo deuda"] {
        asks(&format!(
            "Fecha;Descripción;Monto;{title}\n03/12/2026;Tienda Ficticia;5.990;5.990\n\
             04/12/2026;Cine Ficticio;7.000;12.990\n"
        ));
    }
}

#[test]
fn ac02_the_delimiter_is_the_one_that_leaves_a_date_alone() {
    for time in ["", " 10:15"] {
        let csv = format!(
            "03/12/2026{time};Tienda, Local 1, Santiago;-5,50;94,10\n\
             04/12/2026{time};Cine, Local 2, Santiago;-1,00;93,10\n"
        );
        let read = statement(&csv, Currency::USD);
        assert_eq!(read.rows[0].description, "Tienda, Local 1, Santiago");
        assert_eq!(read.rows[0].amount.unwrap().minor, -550);
    }
}

#[test]
fn ac01_the_closing_balance_follows_the_sums_of_its_day_below_any_heading() {
    let closing = |above: &str, lines: &[&str]| {
        let csv = format!("{above}{}\n", lines.join("\n"));
        statement(&csv, Currency::CLP)
            .closing_balance
            .map(|m| m.minor)
    };
    let titles = "Fecha;Detalle;Monto;Saldo\n";
    // Newest day first, and each day from its first movement on; then the mirror of it.
    let mixed = [
        "05/12/2026;Tienda Ficticia;-10;90",
        "05/12/2026;Cine Ficticio;-20;70",
        "04/12/2026;Kiosco Ficticio;-5;100",
    ];
    assert_eq!(closing(titles, &mixed), Some(70));
    let mirror = [mixed[2], mixed[1], mixed[0]];
    assert_eq!(closing(titles, &mirror), Some(70));
    let heading = "Cartola Ficticia\n";
    let days = [
        "05/12/2026;Sueldo;50;120",
        "04/12/2026;Cine Ficticio;-20;70",
    ];
    assert_eq!(closing(heading, &days), Some(120));
    let one_day = [
        "05/12/2026;Cine Ficticio;-20;70",
        "05/12/2026;Sueldo;40;110",
    ];
    assert_eq!(closing(heading, &one_day), Some(110));
}

#[test]
fn ac14_a_heading_is_not_suggested_as_titles() {
    let csv = "Banco Ficticio;000-1\n03/12/2026;Tienda Ficticia;-$ 5.990\n";
    let (file, mapping) = suggested(csv);
    assert_eq!(mapping.header_row, 0);
    // Recognised again below its heading, as it was accepted.
    let mut spent = Spent::default();
    assert_eq!(file.misfit(&mapping, &mut spent).unwrap(), None);
    let titles = file.titles(&mapping, &mut spent).unwrap();
    assert!(file.locate(&mapping, &titles, &mut spent).is_some());
    let titled = suggested("Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;-990\n").0;
    assert!(titled.locate(&mapping, &titles, &mut spent).is_none());
}

#[test]
fn ac30_a_movement_is_never_taken_for_titles() {
    let says =
        |file: &SourceFile, mapping: &Mapping| file.misfit(mapping, &mut Spent::default()).unwrap();
    let at = |mapping: &Mapping, header_row| Mapping {
        header_row,
        ..mapping.clone()
    };
    // Without titles, and with a first date that can't be read.
    let csv = "03-nov-2026;Tienda Ficticia;-990\n04/11/2026;Cine Ficticio;-500\n";
    let (file, mapping) = suggested(csv);
    assert_eq!(says(&file, &at(&mapping, 0)), None);
    assert_eq!(says(&file, &at(&mapping, 1)), Some(Misfit::HeaderRow));
    let csv = "Fecha;Detalle;Monto\n13/11/2026;Tienda Ficticia;-990\nTotal;;-990\n";
    let (file, good) = suggested(csv);
    assert_eq!(says(&file, &at(&good, 3)), Some(Misfit::HeaderRow));
    // With this order none of its dates is one.
    for (header_row, date_format) in [
        (0, DateFormat::MonthDayYear),
        (1, DateFormat::MonthDayYear),
        (2, DateFormat::MonthDayYear),
        (0, DateFormat::YearMonthDay),
    ] {
        let mapping = Mapping {
            date_format,
            ..at(&good, header_row)
        };
        assert!(says(&file, &mapping).is_some(), "{header_row}");
    }
}

#[test]
fn ac08_blank_lines_without_end_are_not_all_shown() {
    let csv = format!(
        "{}Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;-990\n",
        "\n".repeat(1_000_000)
    );
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let draft = file.suggest().unwrap();
    let last = draft.header_row + 20;
    let head = file
        .head(&draft, Currency::CLP, last, &mut Spent::default())
        .unwrap();
    assert!(head.lines.len() <= 1_002, "{}", head.lines.len());
    let shown: Vec<u32> = head.lines.iter().rev().take(2).map(|l| l.0).collect();
    assert_eq!(shown, [1_000_002, 1_000_001]);
}

#[test]
fn ac18_the_head_of_a_file_with_too_many_rows_is_refused_too() {
    let row = "03/12/2026;Tienda Ficticia;-990\n";
    let refusal = |rows: usize| {
        let csv = format!("Fecha;Detalle;Monto\n{}", row.repeat(rows));
        let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
        let draft = file.suggest().unwrap();
        let mapping = draft.complete().unwrap();
        let mut spent = Spent::default();
        let head = file.head(&draft, Currency::CLP, 21, &mut spent).err();
        (head, file.misfit(&mapping, &mut spent).err())
    };
    assert_eq!(refusal(20_000), (None, None));
    let too_many = Some(Refusal::TooManyRows);
    assert_eq!(refusal(20_001), (too_many, too_many));
}
