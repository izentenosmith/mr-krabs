//! Acceptance tests for X0 (`.workflow/brief.md`): the `fecha;valor` rate CSV parser, through
//! `mrk-import`'s public API only. Every file here is synthetic.

use mrk_import::{
    MAX_RATE_CSV_BYTES, MAX_RATE_CSV_ROWS, RateCsvError, RateCsvProblem, RateRow, parse_rate_csv,
};
use mrk_money::{Decimal, parse_rate_stored};
use proptest::prelude::*;

fn dec(s: &str) -> Decimal {
    parse_rate_stored(s).unwrap()
}

/// 30 synthetic rows for 1–30 November 2026: 900,01 … 900,30.
fn thirty_rows() -> Vec<(String, String, String)> {
    (1..=30)
        .map(|d| {
            let ddmm = format!("{d:02}-11-2026");
            let iso = format!("2026-11-{d:02}");
            let rate = format!("900,{d:02}");
            (ddmm, iso, rate)
        })
        .collect()
}

fn line_error(input: &str) -> (usize, RateCsvProblem) {
    match parse_rate_csv(input) {
        Err(RateCsvError::Line { line, problem }) => (line, problem),
        other => panic!("expected a line error for {input:?}, got {other:?}"),
    }
}

// AC8 — happy path: header, mixed date forms, CRLF, blank lines.
#[test]
fn ac8_thirty_rows_with_header_mixed_dates_crlf_and_blanks() {
    let mut text = String::from("Fecha;Valor\r\n\r\n");
    for (i, (ddmm, iso, rate)) in thirty_rows().iter().enumerate() {
        let date = if i % 2 == 0 { ddmm } else { iso };
        text.push_str(&format!("{date};{rate}\r\n"));
        if i == 10 {
            text.push_str("   \r\n");
        }
    }
    let rows = parse_rate_csv(&text).unwrap();
    assert_eq!(rows.len(), 30);
    for (row, (_, iso, rate)) in rows.iter().zip(thirty_rows()) {
        let stored = rate.replace(',', ".");
        assert_eq!(
            row,
            &RateRow {
                date: iso,
                rate: dec(&stored)
            }
        );
    }
}

// AC9 — header optional; BOM accepted.
#[test]
fn ac9_header_is_optional_and_bom_is_accepted() {
    let body: String = thirty_rows()
        .iter()
        .map(|(ddmm, _, rate)| format!("{ddmm};{rate}\n"))
        .collect();
    let with_header = parse_rate_csv(&format!("fecha;valor\n{body}")).unwrap();
    let without = parse_rate_csv(&body).unwrap();
    let with_bom = parse_rate_csv(&format!("\u{feff}fecha;valor\n{body}")).unwrap();
    let bom_no_header = parse_rate_csv(&format!("\u{feff}{body}")).unwrap();
    assert_eq!(without.len(), 30);
    assert_eq!(with_header, without);
    assert_eq!(with_bom, without);
    assert_eq!(bom_no_header, without);
}

// AC10 — nothing to import is zero rows.
#[test]
fn ac10_empty_inputs_are_zero_rows() {
    for text in [
        "",
        "\n\n",
        "fecha;valor",
        "fecha;valor\r\n\r\n",
        "\u{feff}",
        "  \n",
    ] {
        assert_eq!(parse_rate_csv(text), Ok(vec![]), "{text:?}");
    }
}

// AC11 — physical 1-based line numbers, header and blanks counted.
#[test]
fn ac11_bad_row_on_physical_line_seven() {
    let text = "fecha;valor\n01-11-2026;900,01\n\n02-11-2026;900,02\n03-11-2026;900,03\n\n\
                04-11-2026;novecientos\n05-11-2026;900,05\n";
    let (line, problem) = line_error(text);
    assert_eq!(line, 7);
    assert!(matches!(problem, RateCsvProblem::InvalidRate(_)));
}

proptest! {
    #[test]
    fn ac11_a_bad_line_anywhere_is_reported_at_its_line(
        good in 0usize..40,
        bad_at in 0usize..40,
        header in any::<bool>(),
        crlf in any::<bool>(),
    ) {
        let bad_at = bad_at.min(good);
        let eol = if crlf { "\r\n" } else { "\n" };
        let mut lines: Vec<String> = Vec::new();
        if header {
            lines.push("fecha;valor".into());
        }
        for i in 0..good {
            if i == bad_at {
                lines.push("2026-02-30;900,00".into());
            }
            // Unique dates: 1–31 January, then March.
            let day = i + 1;
            let date = if day <= 31 {
                format!("2026-01-{day:02}")
            } else {
                format!("2026-03-{:02}", day - 31)
            };
            lines.push(format!("{date};900,{i:02}"));
        }
        if bad_at == good {
            lines.push("2026-02-30;900,00".into());
        }
        let expected = lines.iter().position(|l| l.starts_with("2026-02-30")).unwrap() + 1;
        let text = lines.join(eol);
        let (line, problem) = line_error(&text);
        prop_assert_eq!(line, expected);
        prop_assert!(matches!(problem, RateCsvProblem::InvalidDate(_)), "{:?}", problem);
    }
}

// AC12 — every bad-line kind, with its line.
#[test]
fn ac12_wrong_field_count() {
    for row in ["01-02-2026", "01-02-2026;950,12;x", "01-02-2026,950.12"] {
        let (line, problem) = line_error(&format!("fecha;valor\n{row}\n"));
        assert_eq!(line, 2, "{row:?}");
        assert!(
            matches!(problem, RateCsvProblem::FieldCount { .. }),
            "{row:?}: {problem:?}"
        );
    }
}

#[test]
fn ac12_invalid_date() {
    for date in [
        "31-02-2026",
        "2026-13-01",
        "1-2-2026",
        "01/02/2026",
        "2026/02/01",
        "29-02-2025",
        "",
        "ayer",
    ] {
        let (line, problem) = line_error(&format!("01-01-2026;1\n{date};950,12\n"));
        assert_eq!(line, 2, "{date:?}");
        assert!(
            matches!(problem, RateCsvProblem::InvalidDate(_)),
            "{date:?}: {problem:?}"
        );
    }
    assert_eq!(
        parse_rate_csv("29-02-2028;1\n").unwrap()[0].date,
        "2028-02-29"
    );
}

#[test]
fn ac12_invalid_rate() {
    for value in ["abc", "950.12", "", "-", "-abc", "0,", "00,5x"] {
        let (line, problem) = line_error(&format!("01-01-2026;1\n02-01-2026;{value}\n"));
        assert_eq!(line, 2, "{value:?}");
        assert!(
            matches!(problem, RateCsvProblem::InvalidRate(_)),
            "{value:?}: {problem:?}"
        );
    }
    // F1 (DEC-114 wire shape): a well-formed number ≤ 0 is its own reason.
    for value in ["0", "0,00", "-950,12", "-1", "-0"] {
        let (line, problem) = line_error(&format!("01-01-2026;1\n02-01-2026;{value}\n"));
        assert_eq!(line, 2, "{value:?}");
        assert!(
            matches!(problem, RateCsvProblem::NonPositiveRate(_)),
            "{value:?}: {problem:?}"
        );
    }
}

#[test]
fn ac12_duplicate_date_names_the_later_line_in_either_form() {
    let text = "fecha;valor\n01-11-2026;900\n02-11-2026;901\n2026-11-01;902\n";
    let (line, problem) = line_error(text);
    assert_eq!(line, 4);
    assert_eq!(
        problem,
        RateCsvProblem::DuplicateDate {
            date: "2026-11-01".into(),
            first_line: 2
        }
    );
}

// AC13 (CSV side) — a non-positive rate is refused like anywhere else.
#[test]
fn ac13_csv_refuses_non_positive_rates() {
    let (_, problem) = line_error("01-01-2026;-1\n");
    assert!(matches!(problem, RateCsvProblem::NonPositiveRate(_)));
}

// AC17 — size and row caps.
#[test]
fn ac17_over_one_mib_is_refused_before_parsing() {
    assert_eq!(MAX_RATE_CSV_BYTES, 1_048_576);
    let text = "x".repeat(MAX_RATE_CSV_BYTES + 1); // not even a valid row: size comes first
    assert_eq!(
        parse_rate_csv(&text),
        Err(RateCsvError::TooLarge {
            max_bytes: MAX_RATE_CSV_BYTES
        })
    );
}

fn rows_text(n: usize) -> String {
    // n unique ISO dates from 2000-01-01, all rate 1.
    let mut out = String::from("fecha;valor\n");
    let (mut y, mut m, mut d) = (2000u32, 1u32, 1u32);
    for _ in 0..n {
        out.push_str(&format!("{y:04}-{m:02}-{d:02};1\n"));
        d += 1;
        if d > 28 {
            d = 1;
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
    }
    out
}

#[test]
fn ac17_row_cap() {
    assert_eq!(MAX_RATE_CSV_ROWS, 10_000);
    assert_eq!(parse_rate_csv(&rows_text(10_000)).unwrap().len(), 10_000);
    // header is line 1, so data row 10 001 is physical line 10 002.
    assert_eq!(
        parse_rate_csv(&rows_text(10_001)),
        Err(RateCsvError::TooManyRows {
            max_rows: MAX_RATE_CSV_ROWS,
            line: 10_002
        })
    );
}
