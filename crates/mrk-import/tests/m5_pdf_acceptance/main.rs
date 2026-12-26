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
    pdf_of(
        &[
            PdfObject::plain("<</Type /Catalog /Pages 2 0 R>>"),
            PdfObject::plain("<</Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792]>>"),
            PdfObject::plain(
                "<</Type /Page /Parent 2 0 R /Contents 5 0 R /Resources <</Font <</F1 4 0 R>>>>>>",
            ),
            PdfObject::plain(
                "<</Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding>>",
            ),
            PdfObject::stream("", content),
        ],
        None,
    )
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
