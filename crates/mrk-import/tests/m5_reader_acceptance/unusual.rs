//! Files that a bank may well write and the generator doesn't: each is suggested and read, and
//! nothing in it is taken for something else without a word.

use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::support::*;

/// Line, description, amount and balance of each row, read with the usual answers.
type Seen = (u32, String, Option<i64>, Option<i64>);

/// As it is suggested, with the usual answers: the third column with its sign, the day first.
fn chosen(csv: &str) -> (SourceFile, Mapping) {
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let mapping = usual(file.suggest().unwrap()).expect(csv);
    (file, mapping)
}

fn statement(csv: &str, currency: Currency) -> Statement {
    read(csv.as_bytes(), "csv", &chosen(csv).1, currency).expect(csv)
}

fn rows(csv: &str) -> Vec<Seen> {
    seen_rows(csv, &chosen(csv).1)
}

fn seen_rows(csv: &str, mapping: &Mapping) -> Vec<Seen> {
    let read = read(csv.as_bytes(), "csv", mapping, Currency::CLP).expect(csv);
    let rows = read.rows.into_iter();
    let minor = |money: Option<mrk_money::Money>| money.map(|m| m.minor);
    rows.map(|r| (r.line, r.description, minor(r.amount), minor(r.balance)))
        .collect()
}

fn row(line: u32, text: &str, amount: i64, balance: impl Into<Option<i64>>) -> Seen {
    (line, text.into(), Some(amount), balance.into())
}

#[test]
fn ac14_a_date_above_the_titles_does_not_hide_them() {
    let csv = "Cuenta;000-1\n30/12/2026;Banco Ficticio\n\
               Fecha;Descripción;N° documento;Monto;Saldo\n\
               03/12/2026;Tienda Ficticia;123456;-5.990;94.010\n\
               04/12/2026;Cine Ficticio;123457;-1.000;93.010\n";
    let charges = ChargeSign::Negative;
    let mapping = Mapping {
        amount: AmountColumns::Single { column: 3, charges },
        ..chosen(csv).1
    };
    assert_eq!(mapping.header_row, 3);
    assert_eq!(
        seen_rows(csv, &mapping),
        [
            row(4, "Tienda Ficticia", -5_990, 94_010),
            row(5, "Cine Ficticio", -1_000, 93_010)
        ]
    );
}

#[test]
fn ac14_the_decimal_mark_is_told_from_the_numbers() {
    // Four decimals: 0,1230 UF.
    let csv = "Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;0.123\n";
    let read = statement(csv, Currency::CLF);
    assert_eq!(read.rows[0].amount.unwrap().minor, 1_230);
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

/// With cargo in the third column and abono in the fourth.
fn two_columns(csv: &str) -> Mapping {
    Mapping {
        amount: AmountColumns::DebitCredit {
            debit: 2,
            credit: 3,
        },
        ..chosen(csv).1
    }
}

#[test]
fn ac11_a_dash_beside_an_amount_is_an_empty_cell() {
    let csv = "Fecha;Detalle;Cargo;Abono\n03/12/2026;Tienda Ficticia;5.990;-\n\
               04/12/2026;Sueldo;–;1.000\n";
    assert_eq!(
        seen_rows(csv, &two_columns(csv)),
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
            ..chosen("Fecha;Detalle;Monto;Saldo\n03/12/2026;Tienda Ficticia;-10;90\n").1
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
        let mapping = usual(source.suggest().unwrap()).unwrap();
        let read = read(&file, "xlsx", &mapping, Currency::CLP).unwrap();
        let last = &read.rows[1];
        assert_eq!(
            (last.date.is_some(), last.is_skipped),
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
        let (file, mapping) = chosen(line);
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
        chosen(&format!(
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
    let (file, good) = chosen(csv);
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
    let (file, untitled) = chosen(csv);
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

#[test]
fn ac11_cargo_and_abono_lose_no_deposit() {
    for nothing in ["", "0", "-"] {
        let csv = format!(
            "03/12/2026;Tienda Ficticia;5.990;{nothing};94.010\n\
             04/12/2026;Cine Ficticio;1.000;{nothing};93.010\n\
             05/12/2026;Sueldo;{nothing};7.000;100.010\n\
             06/12/2026;Farmacia Ficticia;2.000;{nothing};98.010\n\
             07/12/2026;Kiosco Ficticio;500;{nothing};97.510\n"
        );
        let wanted = [-5_990, -1_000, 7_000, -2_000, -500].map(Some);
        let amounts: Vec<_> = seen_rows(&csv, &two_columns(&csv))
            .into_iter()
            .map(|r| r.2)
            .collect();
        assert_eq!(amounts, wanted, "{nothing:?}");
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
        let mapping = Mapping {
            balance: Some(3),
            ..chosen(&csv).1
        };
        let read = read(csv.as_bytes(), "csv", &mapping, Currency::CLP).unwrap();
        read.closing_balance.map(|m| m.minor)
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
    let (file, mapping) = chosen(csv);
    assert_eq!(mapping.header_row, 0);
    // Recognised again below its heading, as it was accepted.
    let mut spent = Spent::default();
    assert_eq!(file.misfit(&mapping, &mut spent).unwrap(), None);
    let titles = file.titles(&mapping, &mut spent).unwrap();
    assert!(file.locate(&mapping, &titles, &mut spent).is_some());
    let titled = chosen("Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;-990\n").0;
    assert!(titled.locate(&mapping, &titles, &mut spent).is_none());
}

const ONE_MONTH: &str = "13/12/2026;Tienda Ficticia;-10;90\n14/12/2026;Cine Ficticio;-20;70\n";
const NEXT_MONTH: &str = "13/01/2027;Tienda Ficticia;-30;40\n14/01/2027;Sueldo;60;100\n";

fn file_of(titles: &str, movements: &str) -> SourceFile {
    let csv = format!("{titles}\n{movements}");
    open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap()
}

/// The suggestion for `file`, with its description and amount in these columns.
fn with_columns(file: &SourceFile, description: u32, amount: u32) -> Mapping {
    let charges = ChargeSign::Negative;
    let draft = MappingDraft {
        description: Some(description),
        ..file.suggest().unwrap()
    };
    let amount = AmountColumns::Single {
        column: amount,
        charges,
    };
    answered(draft, amount, DateFormat::DayMonthYear).unwrap()
}

fn misfit_of(file: &SourceFile, mapping: &Mapping) -> Option<Misfit> {
    file.misfit(mapping, &mut Spent::default()).unwrap()
}

/// Whether a file in `mapping`, with the titles of `first`, is recognised in `next`.
fn is_recognised(first: &SourceFile, mapping: &Mapping, next: &SourceFile) -> bool {
    let spent = &mut Spent::default();
    let titles = first.titles(mapping, spent).unwrap();
    next.locate(mapping, &titles, spent).is_some()
}

#[test]
fn ac30_what_is_suggested_can_be_saved_and_is_recognised() {
    for (titles, amount) in [
        ("Fecha;Descripción;Monto;Saldo", 2),
        ("Fecha;;Monto;Saldo", 2),
        ("Fecha;Descripción;;Saldo", 2),
        ("Fecha;Descripción;Saldo", 3),
        ("Día;Lugar;Plata", 2),
        ("Fecha operación;Lugar;Saldo", 3),
    ] {
        let file = file_of(titles, ONE_MONTH);
        let mapping = with_columns(&file, 1, amount);
        assert_eq!(mapping.header_row, 1, "{titles}");
        assert_eq!(misfit_of(&file, &mapping), None, "{titles} {amount}");
        let next = file_of(titles, NEXT_MONTH);
        assert!(is_recognised(&file, &mapping, &next), "{titles} {amount}");
    }
}

#[test]
fn ac30_a_heading_or_a_movement_is_not_saved_as_titles() {
    // Fewer than three titles may be a heading, with an account's number.
    for heading in ["Banco Ficticio;000-1", "Fecha;;Monto"] {
        let file = file_of(heading, ONE_MONTH);
        let mapping = Mapping {
            header_row: 1,
            ..with_columns(&file, 1, 2)
        };
        assert_eq!(
            misfit_of(&file, &mapping),
            Some(Misfit::HeaderRow),
            "{heading}"
        );
    }
    // Three texts that no title says: a holder's account, or movements that can't be read. And
    // nothing over the dates.
    for (line, amount) in [
        ("Ana Ficticia;Cuenta Corriente;000-1", 3),
        ("Pendiente;Tienda Ficticia;;Santiago", 2),
        ("03-nov-2026;Tienda Ficticia;;90", 2),
        (";Descripción;Monto;Saldo", 2),
    ] {
        let file = file_of(line, ONE_MONTH);
        let mapping = Mapping {
            header_row: 1,
            ..with_columns(&file, 1, amount)
        };
        assert_eq!(
            misfit_of(&file, &mapping),
            Some(Misfit::HeaderRow),
            "{line}"
        );
    }
    // Three texts above movements without titles are still a heading when the user says so.
    let file = file_of("Banco Ficticio;Cuenta;;Pesos", ONE_MONTH);
    let untitled = Mapping {
        header_row: 0,
        ..with_columns(&file, 1, 2)
    };
    assert_eq!(misfit_of(&file, &untitled), None);
}

#[test]
fn ac27_a_file_without_a_column_of_the_format_is_not_recognised() {
    let titles = "Fecha;Descripción;Saldo";
    let file = file_of(titles, ONE_MONTH);
    let mapping = with_columns(&file, 1, 3);
    let narrower = file_of(titles, "13/01/2027;Tienda Ficticia;90\n");
    assert!(!is_recognised(&file, &mapping, &narrower));
    // A wider heading above the titles is no column of theirs.
    let below = format!("{titles}\n13/01/2027;Tienda Ficticia;90\n");
    let headed = file_of("Banco Ficticio;Cuenta;Pesos;000-1", &below);
    assert!(!is_recognised(&file, &mapping, &headed));
    // With cargo and abono, a month may have only one of them.
    let only_one = file_of(titles, "13/01/2027;Tienda Ficticia;90;10\n");
    for (debit, credit) in [(3, 4), (4, 3)] {
        let two = Mapping {
            amount: AmountColumns::DebitCredit { debit, credit },
            ..mapping.clone()
        };
        assert!(is_recognised(&file, &two, &only_one));
        assert!(!is_recognised(&file, &two, &narrower));
    }
    // Nor without its description, when that is the last one.
    let file = file_of("Fecha;Monto;Saldo", "13/12/2026;-10;90;Tienda Ficticia\n");
    let last = with_columns(&file, 3, 1);
    let undescribed = file_of("Fecha;Monto;Saldo", "13/01/2027;-10;90\n");
    assert!(!is_recognised(&file, &last, &undescribed));
    let file = file_of(titles, ONE_MONTH);
    // A title over it makes it another format: it may hold something else now.
    let titled = file_of("Fecha;Descripción;Saldo;Monto", NEXT_MONTH);
    assert!(!is_recognised(&file, &mapping, &titled));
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
    let (file, mapping) = chosen(csv);
    assert_eq!(says(&file, &at(&mapping, 0)), None);
    assert_eq!(says(&file, &at(&mapping, 1)), Some(Misfit::HeaderRow));
    let csv = "Fecha;Detalle;Monto\n13/11/2026;Tienda Ficticia;-990\nTotal;;-990\n";
    let (file, good) = chosen(csv);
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
        let mapping = chosen(&csv).1;
        let draft = MappingDraft {
            amount: Some(mapping.amount),
            date_format: Some(mapping.date_format),
            ..file.suggest().unwrap()
        };
        let mut spent = Spent::default();
        let head = file.head(&draft, Currency::CLP, 21, &mut spent).err();
        (head, file.misfit(&mapping, &mut spent).err())
    };
    assert_eq!(refusal(20_000), (None, None));
    let too_many = Some(Refusal::TooManyRows);
    assert_eq!(refusal(20_001), (too_many, too_many));
}
