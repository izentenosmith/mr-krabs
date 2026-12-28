//! Acceptance tests for reading PDF statements (REQ-521), one per criterion of the build plan,
//! through `mrk_import::statement` and the generator's files. The commands are proved in
//! `mr-krabs-core`.

mod hostile;
mod privacy;
mod probe;
mod support;

use std::ops::ControlFlow;

use mrk_fixtures::{PdfLock, PdfObject, PdfOptions, Spoiled, pdf_of, pdf_statement};
use mrk_import::statement::*;
use pretty_assertions::assert_eq;
use support::*;

const CARD_ONE: usize = 0;
const CARD_TWO: usize = 1;
const ACCOUNT_ONE: usize = 2;
const ACCOUNT_TWO: usize = 3;

fn plain(layout: usize) -> Vec<Row> {
    seen(&assert_reads(LAYOUTS[layout], &PdfOptions::default()))
}

fn row<'a>(rows: &'a [Row], text: &str) -> &'a Row {
    let found: Vec<&Row> = rows.iter().filter(|r| r.text == text).collect();
    assert_eq!(found.len(), 1, "{text}");
    found[0]
}

// --- The accounts --------------------------------------------------------------------------

#[test]
fn ac01_an_open_account_gives_its_movements_by_column() {
    let rows = plain(ACCOUNT_TWO);
    assert_eq!(rows.len(), 11);
    // Both start with "PAGO".
    assert_eq!(
        row(&rows, "PAGO SUELDO EMPRESA FICTICIA").amount,
        Some(1_450_000)
    );
    assert_eq!(
        row(&rows, "PAGO CUENTA LUZ INVENTADA").amount,
        Some(-38_450)
    );

    let file = pdf_statement(LAYOUTS[ACCOUNT_TWO].0, &PdfOptions::default());
    let mut spent = Spent::default();
    let source = open_pdf(&file.bytes, None, &mut spent).unwrap();
    assert_eq!(source.sheets(), [""; 0]);
    let mut told = Vec::new();
    let stopped = source.read_pdf(&mut spent, &mut |count| {
        told.push(count);
        if count == 3 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert!(matches!(stopped, Err(ReadError::Stopped)));
    assert_eq!(told, [1, 2, 3]);
}

#[test]
fn ac03_a_date_without_a_year_takes_it_from_the_period() {
    let crossing = PdfOptions {
        crosses_year: true,
        ..PdfOptions::default()
    };
    for layout in [ACCOUNT_ONE, ACCOUNT_TWO] {
        assert!(
            plain(layout)
                .iter()
                .all(|r| r.date.as_ref().unwrap().starts_with("2026"))
        );
        let rows = seen(&assert_reads(LAYOUTS[layout], &crossing));
        let first = rows.first().unwrap().date.clone();
        let last = rows.last().unwrap().date.clone();
        assert_eq!(
            (first, last),
            (Some("2026-12-10".into()), Some("2027-01-08".into()))
        );
    }
}

#[test]
fn ac05_an_account_is_read_over_its_two_pages() {
    // Its last page has titles and totals only.
    assert_eq!(plain(ACCOUNT_ONE).len(), 11);
    let spread = PdfOptions {
        is_spread: true,
        ..PdfOptions::default()
    };
    assert_reads(LAYOUTS[ACCOUNT_ONE], &spread);
}

#[test]
fn ac06_a_fee_repeated_in_the_summary_counts_once() {
    let rows = plain(ACCOUNT_ONE);
    assert_eq!(
        row(&rows, "COMISION MANTENCION FICTICIA").amount,
        Some(-5_990)
    );
}

#[test]
fn ac07_a_balance_is_only_where_the_file_prints_one() {
    for layout in [ACCOUNT_ONE, ACCOUNT_TWO] {
        let statement = assert_reads(LAYOUTS[layout], &PdfOptions::default());
        let rows = seen(&statement);
        // Two movements on this day: the last one has the balance.
        assert_eq!(
            row(&rows, "TRANSFERENCIA A PERSONA IMAGINARIA").balance,
            None
        );
        assert_eq!(
            row(&rows, "TRANSFERENCIA DE PERSONA IMAGINARIA").balance,
            Some(1_524_560)
        );
        assert!(!rows.iter().any(|r| r.text.contains("SALDO")));
        assert_eq!(statement.closing_balance.map(|b| b.minor), Some(1_386_386));
    }
}

// --- The cards -----------------------------------------------------------------------------

#[test]
fn ac08_a_card_gives_the_cuota_of_the_month() {
    let rows = plain(CARD_ONE);
    // The first two are in no file; it was bought before the period.
    let later = row(&rows, "MUEBLERÍA INVENTADA");
    assert_eq!(
        (later.amount, later.installment, later.date.as_deref()),
        (Some(-9_990), Some((3, 12)), Some("2026-08-24"))
    );
    assert_eq!(row(&rows, "ALMACÉN INVENTADO").installment, None);
}

#[test]
fn ac09_a_purchase_from_abroad_counts_in_pesos() {
    let rows = plain(CARD_ONE);
    assert_eq!(row(&rows, "SERVICIO IMAGINARIO").amount, Some(-43_215));
    assert_eq!(row(&rows, "TIENDA FICTICIA").amount, Some(-12_990));
}

#[test]
fn ac10_a_card_payment_is_money_in_and_the_coupons_are_no_movements() {
    let rows = plain(CARD_ONE);
    assert_eq!(row(&rows, "MONTO CANCELADO").amount, Some(210_000));
    // A purchase, whatever its first word says.
    assert_eq!(
        row(&rows, "PAGO EN LINEA TIENDA INVENTADA").amount,
        Some(-7_500)
    );
}

#[test]
fn ac11_columns_that_touch_are_told_apart_by_their_place() {
    let rows = plain(CARD_TWO);
    let payment = row(&rows, "MONTO CANCELADO");
    assert_eq!(
        (payment.date.as_deref(), payment.amount),
        (Some("2026-11-06"), Some(210_000))
    );
}

#[test]
fn ac12_a_refund_is_money_in_and_the_line_with_the_cards_number_is_no_movement() {
    let rows = plain(CARD_TWO);
    assert_eq!(
        row(&rows, "DEVOLUCIÓN ALMACÉN INVENTADO").amount,
        Some(15_990)
    );
    // As the file says it: one of one is an ordinary purchase (DEC-525).
    assert_eq!(row(&rows, "ALMACÉN INVENTADO").installment, Some((1, 1)));
    assert!(!rows.iter().any(|r| r.text.contains("TITULAR")));
}

#[test]
fn ac13_the_cuotas_of_the_period_and_the_previous_period_only_inform() {
    for layout in [CARD_ONE, CARD_TWO] {
        let rows = plain(layout);
        assert_eq!(rows.len(), 8);
        assert_eq!(row(&rows, "ZAPATERÍA IMAGINARIA").amount, Some(-20_450));
    }
}

// --- The sums ------------------------------------------------------------------------------

#[test]
fn ac14_the_files_sums_tell_a_missing_movement() {
    for layout in LAYOUTS {
        let whole = assert_reads(layout, &PdfOptions::default());
        assert!(seen_sums(&whole).iter().all(|(_, file, read)| file == read));

        let missing = PdfOptions {
            without: Some(1),
            ..PdfOptions::default()
        };
        // With the amounts of each, and only on the sums it is in.
        let sums = seen_sums(&assert_reads(layout, &missing));
        let wrong = sums.iter().filter(|(_, file, read)| file != read);
        let wrong: Vec<&str> = wrong.map(|(kind, ..)| kind.as_str()).collect();
        let is_card = whole.closing_balance.is_none();
        assert_eq!(
            wrong,
            if is_card {
                vec!["Billed"]
            } else {
                vec!["Charges", "Closing", "DayBalance 2026-11-03"]
            }
        );
    }
}

#[test]
fn ac15_a_card_adds_up_whatever_was_left_owing() {
    let owing = PdfOptions {
        owing: 35_000,
        ..PdfOptions::default()
    };
    for layout in [CARD_ONE, CARD_TWO] {
        // The first prints a balance that is not in its total; the second one's equals a refund.
        for options in [&PdfOptions::default(), &owing] {
            let sums = seen_sums(&assert_reads(LAYOUTS[layout], options));
            assert!(sums.iter().all(|(_, file, read)| file == read), "{sums:?}");
        }
    }
}

#[test]
fn ac23_a_file_without_its_sums_gives_its_rows_and_says_so() {
    let without = PdfOptions {
        has_no_totals: true,
        ..PdfOptions::default()
    };
    for layout in LAYOUTS {
        let statement = assert_reads(layout, &without);
        assert!(statement.totals == Totals::NotFound);
    }
}

/// One of them is a refund that equals the card's previous balance, which is negative then.
#[test]
fn whichever_movement_is_lost_a_sum_tells_unless_it_is_a_cards_payment() {
    for (layout, (written, _)) in LAYOUTS.into_iter().enumerate() {
        for (at, row) in plain(layout).iter().enumerate() {
            let missing = PdfOptions {
                without: Some(at),
                ..PdfOptions::default()
            };
            let sums = seen_sums(&assert_reads(LAYOUTS[layout], &missing));
            let is_told = sums.iter().any(|(_, file, read)| file != read);
            let is_payment = row.text == "MONTO CANCELADO";
            assert_eq!(is_told, !is_payment, "{written:?} {}", row.text);
        }
    }
}

/// No sum tells that a payment is missing, so each is a row wherever it is.
#[test]
fn a_cards_payment_is_never_lost() {
    let payment =
        |y: i64, date, text, amount| drawn(&[(111, y, date), (149, y, text), (408, y, amount)]);
    let first = drawn(&[
        (
            40,
            750,
            "ESTADO DE CUENTA EN MONEDA NACIONAL DE TARJETA DE CREDITO",
        ),
        (40, 740, "MONTO TOTAL FACTURADO A PAGAR"),
        (300, 740, "$ 1.000"),
        (40, 720, "LUGAR DE"),
        (103, 720, "FECHA DE"),
        (111, 710, "03/11/2026"),
        (149, 710, "COMPRA FICTICIA"),
        (575, 710, "$1.000"),
    ]) + &payment(700, "04/11/2026", "MONTO CANCELADO ****0000", "$ -100")
        + &payment(640, "05/11/2026", "MONTO CANCELADO", "$ -200");
    let second = payment(750, "06/11/2026", "MONTO CANCELADO", "$ -300");
    let third = payment(750, "0Z/11/2026", "MONTO CANCELADO", "$ -400");
    let file = pages(&[&first, &second, &third], FONT);
    let (_, statement) = read_with(&file, None).0.unwrap();
    let rows = seen(&statement);
    let said: Vec<_> = rows.iter().map(|r| (r.date.is_some(), r.amount)).collect();
    let paid = [(true, 100), (true, 200), (true, 300), (false, 400)];
    let paid = paid.map(|(is_dated, amount)| (is_dated, Some(amount)));
    assert_eq!(said, [&[(true, Some(-1_000))][..], &paid].concat());
}

const FONT: &str = "/Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding";

/// Each text at its place, in 6 points.
fn small(texts: &[(&str, &str, &str)]) -> String {
    let text = |(x, y, text): &(&str, &str, &str)| {
        format!("/F1 6 Tf BT 1 0 0 1 {x} {y} Tm ({text}) Tj ET\n")
    };
    texts.iter().map(text).collect()
}

/// The titles of a card's page.
fn card(layout: usize) -> String {
    let (name, x) = match layout {
        CARD_ONE => (
            "ESTADO DE CUENTA EN MONEDA NACIONAL DE TARJETA DE CREDITO",
            "103",
        ),
        _ => ("ESTADO DE CUENTA", "99"),
    };
    small(&[
        ("40", "750", name),
        ("40", "720", "LUGAR DE"),
        (x, "720", "FECHA DE"),
        ("40", "710", "1.TOTAL OPERACIONES NACIONALES"),
    ])
}

/// What was read of each row.
type Said = (Option<String>, String, Option<i64>);

fn said(contents: &[&str]) -> Vec<Said> {
    let (_, statement) = read_with(&pages(contents, FONT), None).0.unwrap();
    let rows = seen(&statement).into_iter();
    rows.map(|r| (r.date, r.text, r.amount)).collect()
}

fn good(date: &str, text: &str, amount: i64) -> Said {
    (Some(date.into()), text.into(), Some(amount))
}

/// A place filled up to the date with spaces, and a cuota that ends where the amount starts.
#[test]
fn columns_in_one_text_are_cut_where_each_starts() {
    let content = card(CARD_TWO)
        + &small(&[
            ("55.5", "700", "SANTIAGO       03/11/2026COMPRA FICTICIA"),
            ("507.2", "700", "12/12"),
            ("522.3", "700", "1.000"),
        ]);
    let (_, statement) = read_with(&pages(&[&content], FONT), None).0.unwrap();
    let row = &seen(&statement)[0];
    assert_eq!(row.issues, [] as [String; 0]);
    let wanted = (Some("2026-11-03"), "COMPRA FICTICIA", Some(-1_000));
    assert_eq!((row.date.as_deref(), row.text.as_str(), row.amount), wanted);
    assert_eq!(row.installment, Some((12, 12)));
}

/// Drawn apart, two texts are two columns, however near they are.
#[test]
fn a_text_does_not_take_in_the_next_column() {
    let content = card(CARD_ONE)
        + &small(&[
            ("111", "700", "03/11/2026"),
            ("149", "700", "SUPERMERCADO IMAGINARIO SANTIAGO"),
            ("272", "700", "CUOTA COMERCIO"),
            ("580", "700", "$1.000"),
        ]);
    let wanted = good("2026-11-03", "SUPERMERCADO IMAGINARIO SANTIAGO", -1_000);
    assert_eq!(said(&[&content]), [wanted]);

    // Drawn word by word, nothing tells its end from the next column: no word is lost.
    let content = card(CARD_ONE)
        + &small(&[
            ("60", "700", "PUERTO IMAGINARIO"),
            ("111", "700", "03/11/2026"),
            ("149", "700", "SUPERMERCADO"),
            ("202", "700", "IMAGINARIO"),
            ("239.7", "700", "SANTIAGO"),
            ("272.35", "700", "CENTRO"),
            ("580", "700", "$1.000"),
        ]);
    let text = "SUPERMERCADO IMAGINARIO SANTIAGO CENTRO";
    assert_eq!(said(&[&content]), [good("2026-11-03", text, -1_000)]);

    // The place goes past the start of the date, in two pieces: they aren't the date's.
    let content = card(CARD_ONE)
        + &small(&[
            ("40", "700", "WWW.TIENDA-FICTICIA"),
            ("107.7", "700", ".CL"),
            ("111", "700", "03/11/2026"),
            ("149", "700", "COMPRA FICTICIA"),
            ("580", "700", "$1.000"),
        ]);
    let wanted = good("2026-11-03", "COMPRA FICTICIA", -1_000);
    assert_eq!(said(&[&content]), [wanted]);

    for (branch, x, text) in [
        ("PROVIDENCIA", "112", "PAGO CUENTA LUZ"),
        // Its first letter is where the column starts, not the spaces before it.
        ("VALPARAISO", "106.9", "   PAGO CUENTA LUZ"),
    ] {
        let content = small(&[
            ("34", "780", "DETALLE DE MOVIMIENTOS SALDOS DIARIOS"),
            ("34", "770", "DESDE 02/11/2026 HASTA 01/12/2026"),
            ("34", "750", "FECHA"),
            ("70", "750", "SUCURSAL"),
            ("34", "740", "03/11"),
            ("70", "740", branch),
            (x, "740", text),
            ("425", "740", "1.000"),
        ]);
        let wanted = good("2026-11-03", "PAGO CUENTA LUZ", -1_000);
        assert_eq!(said(&[&content]), [wanted], "{branch}");
    }
}

/// No sum has the payments, so one is kept even when its amount has no digit left.
#[test]
fn a_payment_without_a_digit_in_its_amount_is_never_lost() {
    for (layout, date, amount) in [(CARD_ONE, "111", "408"), (CARD_TWO, "99", "545")] {
        let first = card(layout)
            + &small(&[
                (date, "700", "03/11/2026"),
                ("149", "700", "COMPRA FICTICIA"),
                ("545", "700", "1.000"),
            ]);
        for text in ["MONTO CANCELADO", "MONTO CANCELADO ****0000"] {
            for spoiled in ["$ -Z", "-", "Z"] {
                let second = small(&[
                    (date, "780", "04/11/2026"),
                    ("149", "780", text),
                    (amount, "780", spoiled),
                ]);
                assert_eq!(
                    said(&[&first, &second]),
                    [
                        good("2026-11-03", "COMPRA FICTICIA", -1_000),
                        (Some("2026-11-04".to_owned()), text.to_owned(), None),
                    ],
                    "{layout} {text} {spoiled}"
                );
            }
        }
    }
}

/// First on a page without titles, with an amount that can't be read and a date without a slash.
#[test]
fn a_payment_without_a_good_date_or_amount_is_never_lost() {
    for (layout, date, amount) in [(CARD_ONE, "111", "408"), (CARD_TWO, "99", "545")] {
        let first = card(layout)
            + &small(&[
                (date, "700", "03/11/2026"),
                ("149", "700", "COMPRA FICTICIA"),
                ("545", "700", "1.000"),
            ]);
        let purchase = good("2026-11-03", "COMPRA FICTICIA", -1_000);
        for text in ["MONTO CANCELADO", "MONTO CANCELADO ****0000"] {
            for (day, spoiled) in [
                ("", "$ -Z00"),
                ("05-11-2026", "$ -Z00"),
                ("05-11-2026", "$ Z00"),
                ("Z", "Z"),
            ] {
                let second = small(&[
                    (date, "780", day),
                    ("149", "780", text),
                    (amount, "780", spoiled),
                ]);
                let rows = said(&[&first, &second]);
                let case = format!("{layout} {text} {day} {spoiled}");
                assert_eq!(rows.len(), 2, "{case}");
                assert_eq!(rows[0], purchase, "{case}");
                assert_eq!((rows[1].1.as_str(), rows[1].2), (text, None), "{case}");
            }
        }
        // As a coupon has it, to be filled in by hand: neither a date nor a minus.
        let coupon = small(&[
            ("149", "780", "MONTO CANCELADO"),
            (amount, "780", "$ 1.000"),
        ]);
        assert_eq!(said(&[&first, &coupon]), [purchase], "{layout}");
    }
}

/// On top of a page without titles: a date, and words where the amounts are.
#[test]
fn a_page_header_with_a_date_is_no_movement() {
    // Only the second card's columns touch, so only there is a word cut where one starts.
    for (layout, date, across) in [(CARD_ONE, "111", "391"), (CARD_TWO, "99", "365")] {
        let row = |y, day: &str| {
            small(&[
                (date, y, day),
                ("149", y, "COMPRA FICTICIA"),
                ("545", y, "1.000"),
            ])
        };
        let first = card(layout) + &row("700", "03/11/2026");
        for (x, word) in [
            (across, "IMAGINARIA FICTICIA"),
            ("396", "FICTICIA"),
            ("545", "FICTICIA"),
        ] {
            let header = small(&[
                (date, "780", "28/11/2026"),
                ("149", "780", "PERIODO"),
                (x, "780", word),
            ]);
            let second =
                header + &small(&[("501", "755", "CARGO DEL MES")]) + &row("740", "04/11/2026");
            let wanted =
                ["2026-11-03", "2026-11-04"].map(|day| good(day, "COMPRA FICTICIA", -1_000));
            assert_eq!(said(&[&first, &second]), wanted, "{layout} {x}");
        }
    }
}

/// What a card's other lines hold is no movement, a subtotal beside the card's number included.
#[test]
fn a_line_with_the_number_of_a_card_is_no_movement() {
    let content = card(CARD_TWO)
        + &small(&[
            ("99", "700", "03/11/2026COMPRA FICTICIA"),
            ("550", "700", "1.000"),
            ("50", "690", "TARJETA NACIONAL ****0000 TITULAR"),
            ("550", "690", "1.000"),
        ]);
    let wanted = good("2026-11-03", "COMPRA FICTICIA", -1_000);
    assert_eq!(said(&[&content]), [wanted]);
}

/// Its date or its amount can't be read, in the places where a line may be no movement.
#[test]
fn a_cards_movement_with_an_issue_is_never_lost() {
    let line =
        |y, date, text, x, amount| small(&[("111", y, date), ("149", y, text), (x, y, amount)]);
    let masked = "MONTO CANCELADO ****0000";
    let first = card(CARD_ONE)
        + &line("700", "03/11/2026", "COMPRA FICTICIA", "580", "$1.000")
        + &line("690", "0Z/11/2026", masked, "408", "$ -100")
        + &line("680", "04/11/2026", masked, "408", "$ -Z00")
        + &line("670", "0Z/11/2026", "COMPRA ****0000", "580", "$2.000");
    let second = line("750", "05/11/2026", "MONTO CANCELADO", "408", "$ -Z00");
    let third = line("750", "0Z/11/2026", "COMPRA FICTICIA", "580", "$3.000")
        // Neither its date nor its amount can be read, so far below.
        + &line("640", "0Z/11/2026", "MONTO CANCELADO", "408", "$ 100")
        // Its minus is another sign, or missing.
        + &line("690", "06/11/2026", "MONTO CANCELADO", "408", "$ 100");
    let dated = |day: &str, text: &str| (Some(day.to_owned()), text.to_owned(), None);
    let undated = |text: &str, amount| (None, text.to_owned(), Some(amount));
    assert_eq!(
        said(&[&first, &second, &third]),
        [
            good("2026-11-03", "COMPRA FICTICIA", -1_000),
            undated(masked, 100),
            dated("2026-11-04", masked),
            undated("COMPRA ****0000", -2_000),
            dated("2026-11-05", "MONTO CANCELADO"),
            undated("COMPRA FICTICIA", -3_000),
            dated("2026-11-06", "MONTO CANCELADO"),
            (None, "MONTO CANCELADO".to_owned(), None),
        ]
    );
}

#[test]
fn a_cards_refund_and_what_is_far_below_or_a_little_aside() {
    let content = card(CARD_ONE)
        + &small(&[
            // On one line, though not at one height.
            ("111", "700", "03/11/2026"),
            ("149", "701", "DEVOLUCION FICTICIA"),
            ("580", "699.6", "$-1.000"),
            // A minus in the origin is of no payment when the month has an amount.
            ("111", "690", "04/11/2026"),
            ("149", "690", "OTRA DEVOLUCION"),
            ("396", "690", "US"),
            ("414", "690", "-10,00"),
            ("580", "690", "$-9.000"),
            ("149", "620", "TEXTO FICTICIO QUE NO ES DE LA TABLA"),
        ]);
    let wanted = [
        good("2026-11-03", "DEVOLUCION FICTICIA", 1_000),
        good("2026-11-04", "OTRA DEVOLUCION", 9_000),
    ];
    assert_eq!(said(&[&content]), wanted);
}

/// What a viewer shows is what is read.
#[test]
fn text_is_read_where_it_is_seen() {
    let account = |movement: &str| {
        let period = "DESDE 02/11/2026 HASTA 01/12/2026";
        account(period, "03/11", "COMPRA FICTICIA", "300") + movement
    };
    let one = good("2026-11-03", "COMPRA FICTICIA", -300);
    let two = good("2026-11-04", "OTRA FICTICIA", -500);
    let line = |before: &str, matrix: &str, y: i64| {
        let text =
            |x, text: &str| format!("/F1 7 Tf BT {before} {matrix} {x} {y} Tm ({text}) Tj ET\n");
        text(21, "04/11") + &text(58, "OTRA FICTICIA") + &text(410, "500")
    };
    for (name, line, is_seen) in [
        ("plain", line("", "1 0 0 1", 690), true),
        ("not drawn", line("3 Tr", "1 0 0 1", 690), false),
        ("only to cut with", line("7 Tr", "1 0 0 1", 690), false),
        ("drawn again", line("3 Tr 0 Tr", "1 0 0 1", 690), true),
        (
            "tilted by a rounding",
            line("", "1 0.000001 0 1", 690),
            true,
        ),
        ("rising a little", line("", "1 0.0001 0 1", 690), true),
        ("on its side", line("", "0 1 -1 0", 690), false),
    ] {
        let wanted = if is_seen {
            vec![one.clone(), two.clone()]
        } else {
            vec![one.clone()]
        };
        assert_eq!(said(&[&account(&line)]), wanted, "{name}");
    }
    // A mark a little above its line is in it.
    let marked = line("", "1 0 0 1", 690) + "/F1 4 Tf BT 3 Ts 1 0 0 1 120 690 Tm (*) Tj ET\n";
    let mut with_mark = two.clone();
    with_mark.1 += " *";
    assert_eq!(said(&[&account(&marked)]), [one.clone(), with_mark]);
    // Raised to the line above, it is that line's.
    let raised = small(&[("21", "690", "04/11"), ("58", "690", "OTRA FICTICIA")])
        + "/F1 6 Tf BT 10 Ts 1 0 0 1 410 680 Tm (500) Tj ET";
    assert_eq!(said(&[&account(&raised)]), [one, two]);
}

/// An account with one movement, whose period, date and text are given.
fn account(period: &str, day: &str, text: &str, amount: &str) -> String {
    drawn(&[
        (21, 750, period),
        (21, 710, "FECHA"),
        (88, 710, "DETALLE DE TRANSACCION"),
        (242, 710, "SUCURSAL"),
        (539, 710, "SALDO"),
        (21, 700, day),
        (58, 700, text),
        (410, 700, amount),
    ])
}

/// A bank can post a movement a day before the period, or after it.
#[test]
fn a_date_outside_the_period_is_of_the_nearest_year() {
    for (period, day, wanted) in [
        ("DESDE 02/11/2026 HASTA 01/12/2026", "01/11", "2026-11-01"),
        ("DESDE 02/11/2026 HASTA 01/12/2026", "02/12", "2026-12-02"),
        ("DESDE 01/01/2027 HASTA 31/01/2027", "31/12", "2026-12-31"),
        ("DESDE 10/12/2026 HASTA 08/01/2027", "09/12", "2026-12-09"),
        ("DESDE 10/12/2026 HASTA 08/01/2027", "09/01", "2027-01-09"),
        ("DESDE 01/12/2026 HASTA 31/12/2026", "01/01", "2027-01-01"),
    ] {
        let file = page(&account(period, day, "COMPRA FICTICIA", "300"));
        let (_, statement) = read_with(&file, None).0.unwrap();
        assert_eq!(
            seen(&statement)[0].date.as_deref(),
            Some(wanted),
            "{period}"
        );
    }
}

/// Letters are never guessed: a font of one byte that the file explains is not known yet.
#[test]
fn a_font_that_no_layout_has_says_nothing() {
    let period = "DESDE 02/11/2026 HASTA 01/12/2026";
    let content = account(period, "03/11", "COMPRA FICTICIA", "300");
    assert_eq!(refusal(&pages(&[&content], FONT), None), None);
    for other in [
        "/Subtype /Type1 /BaseFont /Helvetica /Encoding <</Differences [66 /cinco]>>",
        "/Subtype /Type1 /BaseFont /Helvetica",
        "/Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding",
        "/Subtype /TrueType /BaseFont /Helvetica /Encoding /WinAnsiEncoding",
        &format!("{FONT} /ToUnicode 4 0 R"),
        &format!("{FONT} /FirstChar 32 /Widths [500]"),
    ] {
        let reason = refusal(&pages(&[&content], other), None);
        assert_eq!(reason, Some(Refusal::UnknownLayout), "{other}");
    }
}

// --- What varies ---------------------------------------------------------------------------

#[test]
fn ac16_columns_a_little_aside_give_the_same_rows() {
    for layout in LAYOUTS {
        for shift in [-6, 6] {
            let moved = PdfOptions {
                shift,
                ..PdfOptions::default()
            };
            assert_reads(layout, &moved);
        }
    }
}

#[test]
fn ac20_a_movement_that_cannot_be_read_is_a_bad_row() {
    for layout in LAYOUTS {
        for spoiled in [
            Spoiled::Date,
            Spoiled::Amount,
            Spoiled::NoDate,
            Spoiled::OnlyText,
        ] {
            // A purchase, or money out.
            let options = PdfOptions {
                spoiled: Some((1, spoiled)),
                ..PdfOptions::default()
            };
            let rows = seen(&assert_reads(layout, &options));
            assert!(!rows[1].issues.is_empty(), "{layout:?} {spoiled:?}");
        }
    }
}

/// Each text at its place, in points, in a standard font.
fn drawn(texts: &[(i64, i64, &str)]) -> String {
    let text = |(x, y, text): &(i64, i64, &str)| {
        format!("/F1 7 Tf BT 1 0 0 1 {x} {y} Tm ({text}) Tj ET\n")
    };
    texts.iter().map(text).collect()
}

#[test]
fn blank_texts_and_spaces_around_one_move_nothing() {
    let file = page(&drawn(&[
        (21, 750, "DESDE 02/11/2026 HASTA 01/12/2026"),
        // The title of the balances is on the line above.
        (539, 720, "SALDO"),
        (21, 710, "FECHA"),
        (88, 710, "DETALLE DE TRANSACCION"),
        (242, 710, "SUCURSAL"),
        (304, 710, "DOCTO"),
        (21, 700, "02/11"),
        (58, 700, "SALDO INICIAL"),
        (570, 700, "1.000"),
        (21, 690, "03/11"),
        (58, 690, " COMPRA  FICTICIA "),
        // The spaces reach back into the document's column.
        (320, 690, "                                        300 "),
        (570, 690, "700"),
        (595, 690, "  "),
        (21, 680, "04/11"),
        (58, 680, "ABONO FICTICIO"),
        (480, 680, "50"),
        (570, 680, "750"),
        (21, 670, "01/12"),
        (58, 670, "SALDO FINAL"),
        (570, 670, "750"),
        (
            43,
            126,
            "DEPOSITOS CHEQUES OTROS ABONOS OTROS CARGOS IMPUESTOS",
        ),
        (102, 109, "50"),
        (199, 109, "0"),
        (257, 109, "0"),
        (350, 109, "300"),
        (586, 109, "0"),
        (595, 109, " "),
    ]));
    let (layout, statement) = read_with(&file, None).0.unwrap();
    assert_eq!(layout, PdfLayout::AccountTwo);
    let rows = seen(&statement);
    let said: Vec<_> = rows
        .iter()
        .map(|r| (r.text.as_str(), r.amount, r.balance))
        .collect();
    assert_eq!(
        said,
        [
            ("COMPRA FICTICIA", Some(-300), Some(700)),
            ("ABONO FICTICIO", Some(50), Some(750))
        ]
    );
    assert!(
        seen_sums(&statement)
            .iter()
            .all(|(_, file, read)| file == read)
    );
}

// --- The lock ------------------------------------------------------------------------------

#[test]
fn ac04_a_locked_file_gives_the_rows_of_its_open_twin() {
    for layout in LAYOUTS {
        let open = assert_reads(layout, &PdfOptions::default());
        let locked = assert_reads(layout, &locked(PdfOptions::default()));
        assert!(open == locked);
    }
    // Locked by another program, so that the generator's lock and the reader can't share a mistake.
    let hex = include_str!("locked_elsewhere.hex").replace('\n', "");
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect();
    let (layout, statement) = read_with(&bytes, Some(&password(PASSWORD))).0.unwrap();
    assert_eq!(layout, PdfLayout::AccountTwo);
    assert_eq!(seen(&statement), plain(ACCOUNT_TWO));
}

#[test]
fn ac21_a_missing_password_is_not_a_wrong_one() {
    for (written, _) in LAYOUTS {
        let bytes = pdf_statement(written, &locked(PdfOptions::default())).bytes;
        assert_eq!(refusal(&bytes, None), Some(Refusal::PasswordNeeded));
        let upper = PASSWORD.to_uppercase();
        for wrong in ["", "otra", &upper, &PASSWORD[1..]] {
            let reason = refusal(&bytes, Some(&password(wrong)));
            assert_eq!(reason, Some(Refusal::PasswordWrong), "{wrong}");
        }
        // One it doesn't need changes nothing.
        let open = pdf_statement(written, &PdfOptions::default()).bytes;
        assert_eq!(refusal(&open, Some(&password("otra"))), None);
    }
}

// --- What is refused -----------------------------------------------------------------------

/// A page that shows `content`, in a standard font.
fn page(content: &str) -> Vec<u8> {
    pages(&[content], FONT)
}

/// A page for each of `contents`, all with one font. `4 0 R` is an empty map.
fn pages(contents: &[&str], font: &str) -> Vec<u8> {
    let kids = (0..contents.len()).map(|i| format!("{} 0 R", 5 + 2 * i));
    let kids = kids.collect::<Vec<_>>().join(" ");
    let mut objects = vec![
        PdfObject::plain("<</Type /Catalog /Pages 2 0 R>>"),
        PdfObject::plain(format!(
            "<</Type /Pages /Count {} /Kids [{kids}] /MediaBox [0 0 612 792]>>",
            contents.len()
        )),
        PdfObject::plain(format!("<</Type /Font {font}>>")),
        PdfObject::stream("", ""),
    ];
    for (i, content) in contents.iter().enumerate() {
        objects.push(PdfObject::plain(format!(
            "<</Type /Page /Parent 2 0 R /Contents {} 0 R /Resources <</Font <</F1 3 0 R>>>>>>",
            6 + 2 * i
        )));
        objects.push(PdfObject::stream("", *content));
    }
    pdf_of(&objects, None)
}

#[test]
fn ac22_each_file_that_cannot_be_read_says_why() {
    let drawing = page("0 0 100 100 re f");
    assert_eq!(refusal(&drawing, None), Some(Refusal::NoText));
    let letter = page("BT /F1 9 Tf 50 700 Td (Estimado cliente ficticio) Tj ET");
    assert_eq!(refusal(&letter, None), Some(Refusal::UnknownLayout));
    let said = refusal(b"Fecha;Detalle;Monto\n", None);
    assert_eq!(said, Some(Refusal::TypeMismatch));

    for (written, _) in LAYOUTS {
        let of = |options: PdfOptions| pdf_statement(written, &options).bytes;
        let other_lock = of(PdfOptions {
            password: Some((PdfLock::SaysV4, PASSWORD)),
            ..PdfOptions::default()
        });
        for key in [None, Some(&password(PASSWORD))] {
            let reason = refusal(&other_lock, key);
            assert_eq!(reason, Some(Refusal::LockUnsupported), "{written:?}");
        }

        let whole = of(PdfOptions::default());
        assert_eq!(refusal(&whole, None), None);
        for part in [100, whole.len() / 2, whole.len() - 40] {
            let reason = refusal(&whole[..part], None);
            assert_eq!(reason, Some(Refusal::Damaged), "{written:?} {part}");
        }
        let mut spoiled = whole.clone();
        let streams = whole.windows(10).enumerate();
        // After the line that ends each stream's dictionary.
        let starts = streams.filter(|(_, w)| w == b">>\nstream\n");
        for (start, _) in starts {
            spoiled[start + 10..start + 20].fill(0xFF);
        }
        assert_eq!(refusal(&spoiled, None), Some(Refusal::Damaged));
    }
    let empty = PdfOptions {
        many: Some(0),
        ..PdfOptions::default()
    };
    for layout in [ACCOUNT_ONE, ACCOUNT_TWO] {
        let bytes = pdf_statement(LAYOUTS[layout].0, &empty).bytes;
        assert_eq!(refusal(&bytes, None), Some(Refusal::NoRows));
    }
}
