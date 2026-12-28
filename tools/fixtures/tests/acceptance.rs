//! Acceptance tests for G1 (REQ-502), one per criterion of `.workflow/brief.md`, through
//! `mrk-fixtures`' public API only.

mod support;

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use calamine::Reader;
use mrk_fixtures::layouts::{STATEMENTS, WORKBOOKS};
use mrk_fixtures::*;
use pretty_assertions::assert_eq;
use support::*;

const MIB: u64 = 1024 * 1024;
/// Too large to unpack in memory here; covered by `ac15`.
const BOMBS: [&str; 2] = ["over-100mb-unpacked-xlsx", "false-size-xlsx"];

fn encoding(layout: &StatementLayout) -> Option<Encoding> {
    match layout.format {
        Format::Csv { encoding, .. } => Some(encoding),
        Format::Xlsx { .. } | Format::Xls { .. } => None,
    }
}

// AC1 — tracer bullet: a CSV account statement says exactly what is expected of it.
#[test]
fn ac01_csv_statement_holds_its_expected_rows() {
    let file = fixture("account-csv");
    let layout = statement_layout(&file);
    assert_eq!(encoding(layout), Some(Encoding::Utf8));
    let rows = expected_rows(&file);
    assert!(rows.len() >= 20, "only {} rows", rows.len());
    assert!(rows.iter().any(|r| r.amount_minor > Some(0)));
    assert!(rows.iter().any(|r| r.amount_minor < Some(0)));
    assert_reads_back(layout, &file.bytes(), rows);
}

// AC2 — repeatable from a seed, on every machine.
#[test]
fn ac02_same_seed_same_bytes() {
    let (first, second) = (catalogue(SEED), catalogue(SEED));
    let names: BTreeSet<_> = first.iter().map(|f| f.name).collect();
    assert_eq!(names.len(), first.len(), "names are unique");

    let mut listing = String::new();
    for (a, b) in first.iter().zip(&second) {
        assert_eq!((a.name, &a.expected), (b.name, &b.expected));
        let bytes = a.bytes();
        assert!(bytes == b.bytes(), "{} differs between two runs", a.name);
        assert!(!a.purpose.is_empty(), "{} has no purpose", a.name);
        listing.push_str(&format!(
            "{} | {} | {} bytes | {:08x} | {}\n",
            a.name,
            a.file_name,
            bytes.len(),
            crc32fast::hash(&bytes),
            a.purpose
        ));
    }
    assert_ne!(
        movements(SEED, 50, Currency::CLP),
        movements(SEED + 1, 50, Currency::CLP)
    );
    let other = catalogue(SEED + 1);
    let account = other.iter().find(|f| f.name == "account-csv").unwrap();
    assert!(account.bytes() != fixture("account-csv").bytes());
    insta::assert_snapshot!("catalogue", listing);
}

// AC3 — one signed amount, cargo/abono and an unsigned card column say the same.
#[test]
fn ac03_the_same_movements_in_each_amount_style() {
    let movements = movements(SEED, 40, Currency::CLP);
    let mut styles = [false; 3];
    for (name, layout) in STATEMENTS {
        if layout.currency != Currency::CLP {
            continue;
        }
        let style = match (
            column(layout, |h| h == Holds::Amount(ChargeSign::Negative)),
            column(layout, |h| h == Holds::Amount(ChargeSign::Positive)),
            column(layout, |h| h == Holds::Charge),
            column(layout, |h| h == Holds::Credit),
        ) {
            (Some(_), None, None, None) => 0,
            (None, None, Some(_), Some(_)) => 1,
            (None, Some(_), None, None) => 2,
            other => panic!("{name} mixes amount columns: {other:?}"),
        };
        styles[style] = true;
        let file = statement(layout, &movements);
        let read = read_statement(layout, &file.bytes, &file.rows);
        assert_eq!(
            read[..movements.len()],
            seen_through(layout, &movements),
            "{name}"
        );
    }
    assert_eq!(styles, [true; 3], "signed, cargo/abono, unsigned charges");
}

// AC4 — the layouts between them cover what the reader has to handle.
#[test]
fn ac04_layouts_cover_the_variations() {
    let all: Vec<&StatementLayout> = STATEMENTS.iter().map(|(_, l)| *l).collect();
    let some = |what: &str, test: &dyn Fn(&StatementLayout) -> bool| {
        assert!(all.iter().any(|l| test(l)), "no layout with {what}");
    };
    some("lines above the titles", &|l| {
        l.above.len() > 1 && l.above.iter().any(|line| line.is_empty()) && l.has_titles
    });
    some("no titles", &|l| !l.has_titles);
    some("the text before the date", &|l| {
        column(l, |h| h == Holds::Text) < column(l, |h| h == Holds::Date)
    });
    for wanted in [';', ',', '\t', '|'] {
        some(
            &format!("separator {wanted:?}"),
            &|l| matches!(l.format, Format::Csv { separator, .. } if separator == wanted),
        );
    }
    some("a decimal comma", &|l| l.decimal == ',');
    some("a decimal point", &|l| l.decimal == '.');
    some("thousands points", &|l| l.thousands == Some('.'));
    some("no thousands marks", &|l| l.thousands.is_none());
    for wanted in [
        DateStyle::DayMonthYear,
        DateStyle::MonthDayYear,
        DateStyle::YearMonthDay,
    ] {
        some(&format!("{wanted:?}"), &|l| l.date == wanted);
    }
    for wanted in [Holds::Balance, Holds::Category, Holds::Installment] {
        some(&format!("{wanted:?}"), &|l| {
            column(l, |h| h == wanted).is_some()
        });
    }
    for wanted in [InstallmentStyle::Short, InstallmentStyle::Long] {
        some(&format!("{wanted:?} cuotas"), &|l| {
            l.installments == wanted && column(l, |h| h == Holds::Installment).is_some()
        });
    }
    some("a footer text", &|l| {
        l.below.iter().any(|f| matches!(f, FooterLine::Text(_)))
    });
    some("a total line", &|l| {
        l.below.iter().any(|f| matches!(f, FooterLine::Totals(_)))
    });
    some("dollars", &|l| l.currency == Currency::USD);

    // Every layout reads back, with texts that need quoting and amounts with cents.
    for (name, layout) in STATEMENTS {
        let movements = movements(SEED, 60, layout.currency);
        for needle in ['"', '\n', ';', ',', '\t', '|', 'ñ', '€'] {
            assert!(
                movements.iter().any(|m| m.text.contains(needle)),
                "no text with {needle:?}"
            );
        }
        if layout.currency == Currency::USD {
            assert!(movements.iter().any(|m| m.amount_minor % 100 != 0));
        }
        let file = statement(layout, &movements);
        let read = read_statement(layout, &file.bytes, &file.rows);
        assert_eq!(
            read[..movements.len()],
            seen_through(layout, &movements),
            "{name}"
        );
        assert_reads_back(layout, &file.bytes, &file.rows);
        let closing = &file.rows[movements.len()..];
        assert_eq!(closing.len(), layout.below.len(), "{name}");
        assert!(closing.iter().all(|r| r.is_skipped), "{name}");
        assert_eq!(movement_rows(&file.rows).count(), movements.len(), "{name}");
        // The footer's totals are there to be mistaken for a movement.
        let lines = lines(layout, &file.bytes);
        for (line, footer) in lines[lines.len() - layout.below.len()..]
            .iter()
            .zip(layout.below)
        {
            if let FooterLine::Totals(label) = footer {
                assert!(line.iter().any(|c| c.text() == *label));
                assert!(line.iter().any(|c| minor(layout, c).is_some()));
            }
        }
    }
}

// AC5 — the same statement in each encoding.
#[test]
fn ac05_the_same_statement_in_each_encoding() {
    let files = ["account-csv", "account-bom-csv", "account-windows-1252-csv"].map(fixture);
    let wanted = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Windows1252];
    for (file, wanted) in files.iter().zip(wanted) {
        let layout = statement_layout(file);
        assert_eq!(encoding(layout), Some(wanted), "{}", file.name);
        assert_eq!(expected_rows(file), expected_rows(&files[0]));
        assert_reads_back(layout, &file.bytes(), expected_rows(file));
    }
    let texts: String = expected_rows(&files[0]).iter().map(|r| &*r.text).collect();
    for needle in ['ñ', 'á', '€'] {
        assert!(texts.contains(needle), "no {needle}");
    }
    assert!(String::from_utf8(files[2].bytes()).is_err());
}

// AC6 — the same statement as XLSX, read by calamine.
#[test]
fn ac06_xlsx_reads_back_like_its_csv() {
    let csv = fixture("account-csv");
    let mut date_cells = Vec::new();
    for name in [
        "account-xlsx",
        "account-text-dates-xlsx",
        "account-1904-xlsx",
    ] {
        let file = fixture(name);
        let layout = statement_layout(&file);
        let Format::Xlsx { sheet, dates } = layout.format else {
            panic!("{name} is not an XLSX");
        };
        date_cells.push(dates);
        let bytes = file.bytes();
        assert_reads_back(layout, &bytes, expected_rows(&file));
        let said = |f: &Fixture| -> Vec<_> {
            expected_rows(f)
                .iter()
                .map(|r| (r.date, r.text.clone(), r.amount_minor))
                .collect()
        };
        assert_eq!(said(&file), said(&csv), "{name}");

        let rows = sheet_rows(&bytes, sheet);
        let date = column(layout, |h| h == Holds::Date);
        for expected in expected_rows(&file) {
            let line = &rows[expected.row as usize - 1];
            assert_eq!(
                matches!(cell_at(line, date), Cell::Date(_)),
                dates != DateCells::Text
            );
            let amounts = layout.columns.iter().zip(line).filter(|(c, cell)| {
                matches!(c.holds, Holds::Amount(_) | Holds::Charge | Holds::Credit)
                    && !cell.is_empty()
            });
            for (_, cell) in amounts {
                assert!(matches!(cell, Cell::Number(_)), "{name}: {cell:?}");
            }
        }
    }
    assert_eq!(
        date_cells,
        [DateCells::From1900, DateCells::Text, DateCells::From1904]
    );
}

// AC7 — a new layout is a value: this one exists only here.
#[test]
fn ac07_a_layout_defined_outside_the_crate_works() {
    const HERE: StatementLayout = StatementLayout {
        format: Format::Csv {
            separator: '|',
            encoding: Encoding::Windows1252,
        },
        currency: Currency::USD,
        above: &[
            &["Movimientos de prueba"],
            &[],
            &["Titular", "Persona Ficticia"],
        ],
        has_titles: true,
        columns: &[
            Column {
                title: "Saldo",
                holds: Holds::Balance,
            },
            Column {
                title: "Abono",
                holds: Holds::Credit,
            },
            Column {
                title: "Sucursal",
                holds: Holds::Other("Central"),
            },
            Column {
                title: "Glosa",
                holds: Holds::Text,
            },
            Column {
                title: "Cargo",
                holds: Holds::Charge,
            },
            Column {
                title: "Día",
                holds: Holds::Date,
            },
        ],
        decimal: ',',
        thousands: Some('.'),
        date: DateStyle::MonthDayYear,
        installments: InstallmentStyle::Short,
        below: &[FooterLine::Totals("Totales"), FooterLine::Text(&["Fin"])],
    };
    let movements = movements(SEED, 30, Currency::USD);
    let file = statement(&HERE, &movements);
    let read = read_statement(&HERE, &file.bytes, &file.rows);
    assert_eq!(read[..movements.len()], seen_through(&HERE, &movements));
    let first = &lines(&HERE, &file.bytes)[4];
    assert_eq!(first[2], Cell::Text("Central".into()));
}

/// Takes a part, a label (or `None` for the part's total row) and the row's amount cells.
type EachRow<'a> = &'a mut dyn FnMut(Part, Option<&'static str>, &[Cell]);

/// Reads a workbook by its documented layout: actual and planned amounts, and the totals of
/// actual amounts that don't match.
fn read_workbook(layout: &WorkbookLayout, bytes: &[u8]) -> WorkbookContent {
    let mut content = WorkbookContent::default();
    let amount = |cell: &Cell| -> Option<i64> {
        match cell {
            Cell::Empty => None,
            Cell::Number(text) => Some(text.parse().expect("whole pesos")),
            other => panic!("not an amount: {other:?}"),
        }
    };
    let walk = |sheet: &str, each: EachRow| {
        let rows = sheet_rows(bytes, sheet);
        let mut next = rows.iter();
        for part in layout.parts {
            assert!(
                next.any(|r| r[0].text() == part.title),
                "{sheet}: no {}",
                part.title
            );
            for label in part.labels {
                let row = next.next().expect("a label row");
                assert_eq!(row[0].text(), *label, "{sheet}");
                each(part.part, Some(label), &row[1..]);
            }
            let row = next.next().expect("a total row");
            assert_eq!(row[0].text(), part.total, "{sheet}");
            each(part.part, None, &row[1..]);
        }
    };
    let get = |cells: &[Cell], index: usize| cells.get(index).and_then(amount);
    match layout.months {
        Months::SheetEach { sheets, summary } => {
            for (month, sheet) in (1i8..).zip(sheets) {
                let mut sum = 0;
                walk(sheet, &mut |part, label, cells| match label {
                    Some(label) => {
                        let mut row_sum = 0;
                        for day in 1i8..=31 {
                            if let Some(amount_minor) = get(cells, day as usize - 1) {
                                row_sum += amount_minor;
                                content.actual.push(ActualAmount {
                                    part,
                                    label,
                                    month,
                                    day: Some(day),
                                    amount_minor,
                                });
                            }
                        }
                        assert_eq!(get(cells, 31).unwrap_or(0), row_sum, "{sheet} {label}");
                        sum += row_sum;
                    }
                    None => {
                        if get(cells, 31) != Some(sum) {
                            content.wrong_totals.push(WrongTotal { part, month });
                        }
                        sum = 0;
                    }
                });
            }
            walk(summary, &mut |part, label, cells| {
                let Some(label) = label else { return };
                for month in 1i8..=12 {
                    if let Some(amount_minor) = get(cells, month as usize - 1) {
                        content.planned.push(PlannedAmount {
                            part,
                            label,
                            month,
                            amount_minor,
                        });
                    }
                }
            });
        }
        Months::Columns { sheet } => {
            let mut sums = [0; 12];
            walk(sheet, &mut |part, label, cells| {
                for month in 1i8..=12 {
                    let index = month as usize - 1;
                    let actual = get(cells, 2 * index + 1);
                    let Some(label) = label else {
                        if actual != Some(std::mem::take(&mut sums[index])) {
                            content.wrong_totals.push(WrongTotal { part, month });
                        }
                        continue;
                    };
                    if let Some(amount_minor) = get(cells, 2 * index) {
                        content.planned.push(PlannedAmount {
                            part,
                            label,
                            month,
                            amount_minor,
                        });
                    }
                    if let Some(amount_minor) = actual {
                        sums[index] += amount_minor;
                        content.actual.push(ActualAmount {
                            part,
                            label,
                            month,
                            day: None,
                            amount_minor,
                        });
                    }
                }
            });
        }
    }
    content
}

fn check_workbook(name: &str) -> &'static WorkbookLayout {
    let file = fixture(name);
    let Layout::Workbook(layout) = file.layout else {
        panic!("{name} is not a workbook");
    };
    let Expected::Workbook(mut wanted) = file.expected.clone() else {
        panic!("{name} expects {:?}", file.expected);
    };
    let mut read = read_workbook(layout, &file.bytes());
    for content in [&mut wanted, &mut read] {
        content
            .actual
            .sort_by_key(|a| (a.part as u8, a.label, a.month, a.day));
        content
            .planned
            .sort_by_key(|p| (p.part as u8, p.label, p.month));
        content
            .wrong_totals
            .sort_by_key(|w| (w.part as u8, w.month));
    }
    assert_eq!(read, wanted);
    assert_eq!(wanted.wrong_totals.len(), 1, "one total that doesn't match");
    for part in [Part::Income, Part::Expense, Part::Savings] {
        assert!(wanted.actual.iter().any(|a| a.part == part), "{part:?}");
        assert!(wanted.planned.iter().any(|p| p.part == part), "{part:?}");
    }
    let labels = |part: Part| -> BTreeSet<&str> {
        let used = wanted.actual.iter().filter(|a| a.part == part);
        used.map(|a| a.label).collect()
    };
    assert!(
        !labels(Part::Income).is_disjoint(&labels(Part::Expense)),
        "one label under income and under expenses"
    );
    assert!(WORKBOOKS.iter().any(|(_, l)| *l == layout));
    layout
}

// AC8 — a sheet per month, with planned amounts in a summary.
#[test]
fn ac08_workbook_with_a_sheet_per_month() {
    let layout = check_workbook("workbook-sheet-per-month-xlsx");
    assert!(matches!(layout.months, Months::SheetEach { .. }));
}

// AC9 — months in columns, described by the same type.
#[test]
fn ac09_workbook_with_months_in_columns() {
    let layout = check_workbook("workbook-months-in-columns-xlsx");
    assert!(matches!(layout.months, Months::Columns { .. }));
}

// AC10 — a month whose files agree, with a row for each matching rule.
#[test]
fn ac10_the_month_holds_every_matching_case() {
    let month = month(SEED);
    let month_card = month.card;
    let days = |a: Date, b: Date| (a - b).get_days().abs();
    let recorded = |id: &str| {
        let found = month.recorded.iter().find(|r| r.id == id);
        found.unwrap_or_else(|| panic!("no recorded {id}"))
    };
    let file = |name: &str| {
        let found = month.files.iter().position(|f| f.fixture.name == name);
        found.unwrap_or_else(|| panic!("no file {name}"))
    };
    let row_of = |name: &str, row: u32| {
        let rows = expected_rows(&month.files[file(name)].fixture).iter();
        rows.clone().find(|r| r.row == row).expect("the other line")
    };
    let mut seen = BTreeSet::new();

    for (index, MonthFile { account, fixture }) in month.files.iter().enumerate() {
        let listed = support::fixture(fixture.name);
        assert_eq!(listed.expected, fixture.expected);
        let rows = expected_rows(fixture);
        assert_reads_back(statement_layout(fixture), &fixture.bytes(), rows);

        for row in movement_rows(rows) {
            let date = row.date.unwrap();
            let amount = row.amount_minor.unwrap();
            // DEC-501: same account, currency and signed amount, within 2 days.
            let duplicates: Vec<&str> = month
                .recorded
                .iter()
                .filter(|r| {
                    matches!(
                        r.kind,
                        RecordedKind::Movement | RecordedKind::Transfer { .. }
                    ) && r.account == *account
                        && r.currency == row.currency
                        && r.amount_minor == amount
                        && days(r.date, date) <= 2
                })
                .map(|r| r.id)
                .collect();
            // DEC-504: another account, same currency, opposite amount, at most 1 day apart.
            let other_sides: Vec<(&str, u32)> = month
                .files
                .iter()
                .filter(|f| f.account != *account)
                .flat_map(|f| {
                    let rows = movement_rows(expected_rows(&f.fixture));
                    rows.map(|r| (f.fixture.name, r))
                })
                .filter(|(_, r)| {
                    r.currency == row.currency
                        && r.amount_minor == Some(-amount)
                        && days(r.date.unwrap(), date) <= 1
                })
                .map(|(name, r)| (name, r.row))
                .collect();
            let label = format!("{} row {}: {:?}", fixture.name, row.row, row.case);

            match &row.case {
                None => {
                    assert!(duplicates.is_empty(), "{label} matches {duplicates:?}");
                    assert!(other_sides.is_empty(), "{label} matches {other_sides:?}");
                }
                Some(Case::Duplicate { recorded }) => {
                    assert_eq!(duplicates, [*recorded], "{label}");
                    seen.insert("duplicate");
                }
                Some(Case::Ambiguous { recorded }) => {
                    let wanted: BTreeSet<_> = recorded.iter().copied().collect();
                    assert_eq!(wanted.len(), 2);
                    assert_eq!(duplicates.into_iter().collect::<BTreeSet<_>>(), wanted);
                    seen.insert("ambiguous");
                }
                Some(Case::Transfer { file, row: other }) => {
                    assert_eq!(other_sides, [(*file, *other)], "{label}");
                    let back = Case::Transfer {
                        file: fixture.name,
                        row: row.row,
                    };
                    assert_eq!(row_of(file, *other).case, Some(back), "{label}");
                    assert!(duplicates.is_empty(), "{label}");
                    seen.insert("transfer");
                }
                Some(Case::CardPayment { recorded: None }) => {
                    assert!(amount > 0 && other_sides.is_empty(), "{label}");
                    assert_eq!(row.category, None, "{label}");
                    seen.insert("card payment, not recorded");
                }
                Some(Case::CardPayment { recorded: Some(id) }) => {
                    let transfer = recorded(id);
                    assert_eq!(transfer.kind, RecordedKind::Transfer { to: account });
                    assert_eq!(transfer.amount_minor, -amount, "{label}");
                    assert_eq!(transfer.currency, row.currency, "{label}");
                    assert!(days(transfer.date, date) <= 2, "{label}");
                    assert_eq!(row.category, None, "{label}");
                    seen.insert("card payment, recorded");
                }
                Some(Case::Refund) => {
                    assert!(amount > 0, "{label}");
                    // DEC-501: money in on an expense category; here, the one of its charge.
                    assert_eq!(row.category.as_deref(), Some("Educación"), "{label}");
                    let charge = rows.iter().any(|r| {
                        r.amount_minor == Some(-amount)
                            && r.date < row.date
                            && r.category == row.category
                    });
                    assert!(charge, "{label}: no earlier charge");
                    seen.insert("refund");
                }
                Some(Case::FirstInstallment) => {
                    assert_eq!(row.installment.unwrap().number, 1, "{label}");
                    assert!(amount < 0 && row.installment.unwrap().of > 1, "{label}");
                    seen.insert("cuota 1");
                }
                Some(Case::LaterInstallment) => {
                    let Installment { number, of } = row.installment.unwrap();
                    assert!(amount < 0 && number > 1 && number <= of, "{label}");
                    seen.insert("later cuota");
                }
                Some(Case::RecordedInstallment { recorded: id }) => {
                    let purchase = recorded(id);
                    let Installment { number, of } = row.installment.unwrap();
                    let RecordedKind::Purchase {
                        installments,
                        first_due,
                    } = purchase.kind
                    else {
                        panic!("{label}: {:?}", purchase.kind);
                    };
                    assert_eq!(installments, of, "{label}");
                    // The app refuses a cuota due before the purchase, and one is due each month.
                    assert!(purchase.date <= first_due, "{label}");
                    let month = |d: Date| i32::from(d.year()) * 12 + i32::from(d.month());
                    // The card's statement that holds a date is due in this month.
                    assert!(month_card.statement_day < month_card.due_day);
                    let billed = |d: Date| month(d) + i32::from(d.day() > month_card.statement_day);
                    assert_eq!(first_due.day(), month_card.due_day, "{label}");
                    assert_eq!(billed(purchase.date), month(first_due), "{label}");
                    let due = month(first_due) + i32::from(number) - 1;
                    assert_eq!(month(date), due, "{label}: not the month it is due");
                    assert_eq!(billed(date), due, "{label}: not the statement it is in");
                    assert_eq!(purchase.account, *account, "{label}");
                    assert_eq!(purchase.amount_minor, amount * i64::from(of), "{label}");
                    assert!(number <= of, "{label}");
                    seen.insert("recorded cuota");
                }
                Some(Case::Recurring { recorded: id }) => {
                    let item = recorded(id);
                    assert_eq!(item.kind, RecordedKind::UnpaidRecurring);
                    assert_eq!((item.account, item.amount_minor), (*account, amount));
                    assert!(days(item.date, date) <= 2, "{label}");
                    seen.insert("recurring");
                }
                Some(Case::AlreadyImported { file: name, row: n }) => {
                    let earlier = file(name);
                    assert!(earlier < index && month.files[earlier].account == *account);
                    let line = row_of(name, *n);
                    let said = |r: &ExpectedRow| {
                        let balance = r.balance_minor;
                        (r.date, r.text.clone(), r.amount_minor, balance)
                    };
                    assert_eq!(said(line), said(row), "{label}");
                    // Every line from the overlap's first day on is in both files.
                    let first = expected_rows(&month.files[earlier].fixture).iter();
                    let shared = first.filter(|r| r.date >= rows[0].date).count();
                    let again =
                        |r: &&ExpectedRow| matches!(r.case, Some(Case::AlreadyImported { .. }));
                    assert_eq!(rows.iter().filter(again).count(), shared, "{label}");
                    seen.insert("already imported");
                }
            }
        }
    }
    let wanted = [
        "duplicate",
        "ambiguous",
        "transfer",
        "card payment, recorded",
        "card payment, not recorded",
        "refund",
        "cuota 1",
        "later cuota",
        "recorded cuota",
        "recurring",
        "already imported",
    ];
    assert_eq!(seen, BTreeSet::from(wanted));
}

// AC11 — files of the exact size asked for.
#[test]
fn ac11_sized_files_are_exact() {
    for count in [500, 20_000] {
        for file in [
            sized::csv_of_movements(SEED, count),
            sized::xlsx_of_movements(SEED, count),
            sized::xls_of_movements(SEED, count),
        ] {
            assert_eq!(file.rows.len(), count);
            assert!(file.rows.iter().all(|r| r.issues.is_empty()));
            assert!((file.bytes.len() as u64) < 10_000_000);
        }
    }
    // Read back in full at the smaller size, with the layouts the catalogue lists for them.
    for (name, file) in [
        ("rows-500-csv", sized::csv_of_movements(SEED, 500)),
        ("rows-500-xlsx", sized::xlsx_of_movements(SEED, 500)),
        ("rows-500-xls", sized::xls_of_movements(SEED, 500)),
    ] {
        assert_reads_back(statement_layout(&fixture(name)), &file.bytes, &file.rows);
    }
    for size in [10_000, 10_001, 1_000_000, 10_000_000, 10_485_761] {
        let bytes = sized::csv_of_bytes(SEED, size);
        assert_eq!(bytes.len(), size);
        let text = String::from_utf8(bytes).expect("UTF-8");
        assert!(text.lines().count() < 20_000);
    }
    for size in [10_000, 10_001, 1_000_000, 100_000_000, 104_857_601] {
        let bytes = sized::xlsx_unpacking_to(SEED, size);
        assert_eq!(unpacked_sizes(&bytes), (size, size));
        assert!((bytes.len() as u64) < 10_000_000);
    }
    let small = sized::xlsx_unpacking_to(SEED, 1_000_000);
    let sheet = open(&small).sheet_names()[0].clone();
    assert!(!sheet_rows(&small, &sheet).is_empty());
    // The padding is among the rows, so a reader can't stop before it.
    let parts = parts(&small);
    let (_, xml) = parts
        .iter()
        .find(|(part, _)| part.starts_with("xl/worksheets/"))
        .unwrap();
    assert!(xml.find("</sheetData>").unwrap() > 900_000);
}

// AC12 — bad rows are named with their issue, and the good ones are still there.
#[test]
fn ac12_bad_rows_are_named() {
    let mut seen = Vec::new();
    for name in [
        "bad-rows-csv",
        "bad-rows-cargo-abono-csv",
        "bad-rows-xlsx",
        "bad-rows-xls",
    ] {
        let file = fixture(name);
        assert!(matches!(file.expected, Expected::RowsWithIssues(_)));
        let layout = statement_layout(&file);
        let rows = expected_rows(&file);
        let bytes = file.bytes();
        assert_reads_back(layout, &bytes, rows);
        assert!(rows.iter().filter(|r| r.issues.is_empty()).count() >= 3);

        let lines = lines(layout, &bytes);
        for row in rows {
            let line = &lines[row.row as usize - 1];
            let amounts: Vec<&Cell> = layout
                .columns
                .iter()
                .zip(line)
                .filter(|(c, _)| {
                    matches!(c.holds, Holds::Amount(_) | Holds::Charge | Holds::Credit)
                })
                .map(|(_, cell)| cell)
                .collect();
            let filled = amounts.iter().filter(|c| !c.is_empty()).count();
            let date = cell_at(line, column(layout, |h| h == Holds::Date));
            let cuota = cell_at(line, column(layout, |h| h == Holds::Installment));
            for issue in &row.issues {
                let really = match issue {
                    RowIssue::DateUnreadable => !date.is_empty() && row.date.is_none(),
                    RowIssue::DateMissing => date.is_empty() && row.date.is_none(),
                    RowIssue::AmountUnreadable => filled == 1 && row.amount_minor.is_none(),
                    RowIssue::AmountMissing => filled == 0 && row.amount_minor.is_none(),
                    RowIssue::BothAmounts => filled == 2 && row.amount_minor.is_none(),
                    RowIssue::InstallmentUnreadable => {
                        !cuota.is_empty() && row.installment.is_none()
                    }
                    RowIssue::FormulaNoResult => {
                        let has_formula = match layout.format {
                            Format::Csv { .. } => panic!("{name}: a formula in a CSV"),
                            Format::Xlsx { sheet, .. } => {
                                let formulas = open(&bytes).worksheet_formula(sheet).unwrap();
                                let at = |c: usize| formulas.get_value((row.row - 1, c as u32));
                                (0..line.len()).any(|c| at(c).is_some_and(|f| !f.is_empty()))
                            }
                            Format::Xls { .. } => {
                                let formulas = read_xls(&bytes).formulas;
                                formulas.iter().any(|(r, _)| u32::from(*r) == row.row - 1)
                            }
                        };
                        has_formula && filled == 0 && row.amount_minor.is_none()
                    }
                };
                assert!(really, "{name} row {}: {issue:?} in {line:?}", row.row);
                if !seen.contains(issue) {
                    seen.push(*issue);
                }
            }
        }
    }
    assert_eq!(seen.len(), 7, "every issue appears: {seen:?}");
}

// AC13 — formulas give their saved result; text that looks like one stays text.
#[test]
fn ac13_formula_cells_and_text_that_looks_like_one() {
    for name in ["formulas-xlsx", "external-link-xlsx"] {
        let file = fixture(name);
        let layout = statement_layout(&file);
        let bytes = file.bytes();
        assert_reads_back(layout, &bytes, expected_rows(&file));
        let Format::Xlsx { sheet, .. } = layout.format else {
            panic!("{name} is not an XLSX");
        };
        let formulas = open(&bytes).worksheet_formula(sheet).unwrap();
        let formulas: Vec<&String> = formulas
            .used_cells()
            .map(|(_, _, f)| f)
            .filter(|f| !f.is_empty())
            .collect();
        assert!(!formulas.is_empty(), "{name} has no formula");
        if name == "external-link-xlsx" {
            assert!(formulas.iter().any(|f| f.contains("[1]")));
            let parts = parts(&bytes);
            let links: Vec<_> = parts
                .iter()
                .filter(|(part, _)| part.starts_with("xl/externalLinks/"))
                .collect();
            assert!(
                links
                    .iter()
                    .any(|(_, xml)| xml.contains("TargetMode=\"External\""))
            );
        }
    }
    for name in ["formula-text-csv", "formula-text-xlsx"] {
        let file = fixture(name);
        let bytes = file.bytes();
        let rows = expected_rows(&file);
        assert_reads_back(statement_layout(&file), &bytes, rows);
        for first in ['=', '+', '-', '@'] {
            assert!(rows.iter().any(|r| r.text.starts_with(first)), "{first}");
        }
        assert!(rows.iter().all(|r| r.issues.is_empty()));
    }
}

// AC14 — a very long description, and a statement with nothing in it.
#[test]
fn ac14_long_text_and_no_movements() {
    let long = fixture("long-text-csv");
    let rows = expected_rows(&long);
    assert_reads_back(statement_layout(&long), &long.bytes(), rows);
    assert!(rows.iter().any(|r| r.text.chars().count() == 100_000));

    let empty = fixture("no-movements-csv");
    assert_eq!(empty.expected, Expected::Refused(Refusal::NoRows));
    let layout = statement_layout(&empty);
    assert!(layout.has_titles);
    assert!(read_statement(layout, &empty.bytes(), &[]).is_empty());
}

// AC15 — files over each limit, one limit at a time.
#[test]
fn ac15_files_over_one_limit_each() {
    let large = fixture("over-10mb-csv");
    assert_eq!(large.expected, Expected::Refused(Refusal::TooLarge));
    let bytes = large.bytes();
    assert!(bytes.len() as u64 > 10 * MIB);
    assert!(bytes.iter().filter(|b| **b == b'\n').count() < 20_000);

    let many = fixture("over-20000-rows-csv");
    assert_eq!(many.expected, Expected::Refused(Refusal::TooManyRows));
    let bytes = many.bytes();
    assert!(bytes.len() < 10_000_000);
    let layout = statement_layout(&many);
    let around = layout.above.len() + usize::from(layout.has_titles) + layout.below.len();
    assert_eq!(lines(layout, &bytes).len() - around, 20_001);

    for name in BOMBS {
        let bomb = fixture(name);
        // One that contradicts its own size is damaged (N-520).
        let reason = match name {
            "false-size-xlsx" => Refusal::Damaged,
            _ => Refusal::UnpacksTooLarge,
        };
        assert_eq!(bomb.expected, Expected::Refused(reason), "{name}");
        let bytes = bomb.bytes();
        assert!(bytes.len() < 10_000_000, "{name}");
        let (declared, real) = unpacked_sizes(&bytes);
        assert!(real > 100 * MIB, "{name} unpacks to {real}");
        if name == "false-size-xlsx" {
            assert!(declared < 1_000_000, "{name} declares {declared}");
        } else {
            assert_eq!(declared, real, "{name}");
        }
    }
}

// AC16 — damaged and mistyped files, each really damaged in the way it says.
#[test]
fn ac16_damaged_and_mistyped_files() {
    const OLD_OFFICE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    let refused = |name: &str, extension: &str, reason: Refusal| {
        let file = fixture(name);
        assert_eq!(file.expected, Expected::Refused(reason), "{name}");
        assert!(file.file_name.ends_with(extension), "{}", file.file_name);
        file.bytes()
    };
    let sheet_part = |bytes: &[u8]| {
        let parts = parts(bytes);
        let found = parts
            .into_iter()
            .find(|(name, _)| name.starts_with("xl/worksheets/"));
        found.expect("a sheet").1
    };

    let cut = refused("truncated-xlsx", ".xlsx", Refusal::Damaged);
    assert!(cut.starts_with(b"PK"));
    assert!(::zip::ZipArchive::new(std::io::Cursor::new(&cut)).is_err());

    let checksum = refused("wrong-checksum-xlsx", ".xlsx", Refusal::Damaged);
    let mut archive = zip(&checksum);
    let failed = (0..archive.len()).any(|index| {
        let mut part = archive.by_index(index).unwrap();
        part.read_to_end(&mut Vec::new()).is_err()
    });
    assert!(failed, "every checksum is right");

    let broken = refused("broken-sheet-xlsx", ".xlsx", Refusal::Damaged);
    assert!(!sheet_part(&broken).trim_end().ends_with("</worksheet>"));

    let missing = refused("missing-sheet-xlsx", ".xlsx", Refusal::Damaged);
    let names: Vec<String> = parts(&missing).into_iter().map(|(name, _)| name).collect();
    assert!(names.iter().any(|n| n == "xl/workbook.xml"));
    assert!(!names.iter().any(|n| n.starts_with("xl/worksheets/")));
    assert!(!open(&missing).sheet_names().is_empty());

    let doctype = refused("doctype-xlsx", ".xlsx", Refusal::Damaged);
    let sheet = sheet_part(&doctype);
    assert!(sheet.contains("<!DOCTYPE") && sheet.matches("<!ENTITY").count() >= 5);

    let text = refused("text-named-xlsx", ".xlsx", Refusal::TypeMismatch);
    assert!(String::from_utf8(text).is_ok_and(|t| t.contains(';')));

    let workbook = refused("xlsx-named-csv", ".csv", Refusal::TypeMismatch);
    assert!(!open(&workbook).sheet_names().is_empty());

    let utf16 = refused("utf16-csv", ".csv", Refusal::TypeMismatch);
    assert!(utf16.starts_with(&[0xFF, 0xFE]) && utf16.len() % 2 == 0);

    let old = refused("old-excel-xls", ".xls", Refusal::Damaged);
    assert!(old.starts_with(OLD_OFFICE));

    let password = refused("password-xlsx", ".xlsx", Refusal::Password);
    assert!(password.starts_with(OLD_OFFICE));
    for stream in ["EncryptionInfo", "EncryptedPackage"] {
        let name: Vec<u8> = stream.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(password.windows(name.len()).any(|w| w == name), "{stream}");
    }
    // Both containers open for a reader that follows their sectors and directory.
    let reader = std::io::Cursor::new(password);
    let read = calamine::Xlsx::new(reader).map(|_| ());
    assert!(
        matches!(read, Err(calamine::XlsxError::Password)),
        "{read:?}"
    );
    assert!(xls_stream(&old).is_empty());

    // Two encodings in one file: read whole as Windows-1252, wrong accents and all (N-518).
    let mixed = fixture("mixed-encoding-csv");
    let layout = statement_layout(&mixed);
    assert_eq!(encoding(layout), Some(Encoding::Windows1252));
    let bytes = mixed.bytes();
    assert!(std::str::from_utf8(&bytes).is_err());
    let rows = expected_rows(&mixed);
    assert_reads_back(layout, &bytes, rows);
    assert!(rows.iter().any(|r| r.text.contains("Ã±")));
    assert!(rows.iter().any(|r| r.text.contains('ñ')));
}

/// Check digit of a Chilean RUT: weights 2 to 7 from the right, modulo 11.
fn check_digit(body: &str) -> char {
    let digits = body.bytes().rev().filter(u8::is_ascii_digit);
    let sum: u32 = digits
        .zip((2..=7).cycle())
        .map(|(digit, weight)| u32::from(digit - b'0') * weight)
        .sum();
    match 11 - sum % 11 {
        11 => '0',
        10 => 'K',
        n => char::from_digit(n, 10).unwrap(),
    }
}

/// (RUT-shaped texts, how many of them have a valid check digit).
fn ruts(text: &str) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (mut shaped, mut valid) = (0, 0);
    for (dash, _) in chars.iter().enumerate().filter(|(_, c)| **c == '-') {
        let Some(digit) = chars.get(dash + 1).map(char::to_ascii_uppercase) else {
            continue;
        };
        let ends = !chars.get(dash + 2).is_some_and(|c| c.is_alphanumeric());
        let body: String = chars[..dash]
            .iter()
            .rev()
            .take_while(|c| c.is_ascii_digit() || **c == '.')
            .collect();
        let body: String = body.chars().rev().filter(char::is_ascii_digit).collect();
        if (7..=8).contains(&body.len()) && ends && (digit.is_ascii_digit() || digit == 'K') {
            shaped += 1;
            valid += usize::from(check_digit(&body) == digit);
        }
    }
    (shaped, valid)
}

// AC17 — nothing in the files could be a real person, shop, bank, RUT or address.
#[test]
fn ac17_everything_is_visibly_invented() {
    let real = format!("RUT 12.345.678-{}", check_digit("12345678"));
    assert_eq!(ruts(&real), (1, 1), "the check sees a valid RUT");

    let marks = ["fictici", "inventad", "imaginari"];
    let mut shaped = 0;
    for file in catalogue(SEED) {
        if BOMBS.contains(&file.name) {
            continue;
        }
        let bytes = file.bytes();
        // An archive that opens is searched part by part; anything else as it is.
        let whole = ::zip::ZipArchive::new(std::io::Cursor::new(&bytes)).is_ok()
            && file.name != "wrong-checksum-xlsx";
        let texts: Vec<String> = if whole {
            parts(&bytes).into_iter().map(|(_, text)| text).collect()
        } else {
            vec![bytes.iter().copied().map(char::from).collect()]
        };
        for text in &texts {
            let (some, valid) = ruts(text);
            shaped += some;
            assert_eq!(valid, 0, "{} holds a valid RUT", file.name);
            for scheme in ["http://", "https://", "file://"] {
                for (at, _) in text.match_indices(scheme) {
                    let rest = &text[at + scheme.len()..];
                    let host = rest.split(['/', '"', '<', ' ', '\'']).next().unwrap();
                    let format = [
                        "schemas.openxmlformats.org",
                        "schemas.microsoft.com",
                        "www.w3.org",
                    ];
                    assert!(
                        host.ends_with(".invalid") || format.contains(&host),
                        "{}: {host}",
                        file.name
                    );
                }
            }
        }
        if let Expected::Rows(rows) | Expected::RowsWithIssues(rows) = &file.expected {
            for row in movement_rows(rows) {
                let text = row.text.to_lowercase();
                assert!(
                    text.is_empty() || marks.iter().any(|m| text.contains(m)),
                    "{} row {}: {}",
                    file.name,
                    row.row,
                    row.text
                );
            }
        }
    }
    assert!(shaped > 0, "no RUT-shaped text to check");

    // Each cell around the movements too: it says it is invented or is one of these.
    let plain = [
        "Totales",
        "Total a pagar",
        "Titular",
        "Cuenta corriente 000-000-1",
        "RUT 12.345.678-0",
        "XXXX-0000",
        // Of `card-sections-xls`.
        "Cupo total",
        "Cupo utilizado",
        "Cupo disponible",
        "Pagar hasta",
        "15/12/2026",
        "1.000.000",
        "250.000",
        "750.000",
        "Total de Compras, Cuotas y Avances",
    ];
    for (name, layout) in STATEMENTS {
        let below = layout.below.iter().flat_map(|line| match line {
            FooterLine::Text(words) => words.to_vec(),
            FooterLine::Totals(label) => vec![*label],
        });
        let others = layout.columns.iter().filter_map(|c| match c.holds {
            Holds::Other(text) => Some(text),
            _ => None,
        });
        let above = layout.above.iter().flat_map(|words| words.to_vec());
        for line in above.chain(below).chain(others) {
            let text = line.to_lowercase();
            let is_marked = marks.iter().any(|m| text.contains(m));
            assert!(
                line.is_empty() || is_marked || plain.contains(&line),
                "{name}: {line}"
            );
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// AC18 — X-507: a real statement can't be committed by accident, whatever its extension.
#[test]
fn ac18_git_ignores_statements_outside_the_synthetic_folder() {
    // A scratch repository, so that it works where the checkout belongs to another user.
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gitignore");
    std::fs::create_dir_all(&scratch).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(&scratch)
            .output()
            .expect("git runs");
        output.status.code()
    };
    assert_eq!(git(&["init", "--quiet"]), Some(0));
    std::fs::copy(repo_root().join(".gitignore"), scratch.join(".gitignore")).unwrap();
    let ignored = |path: &str| match git(&["check-ignore", "--quiet", "--no-index", path]) {
        Some(0) => true,
        Some(1) => false,
        other => panic!("git check-ignore {path}: {other:?}"),
    };
    for extension in ["txt", "csv", "xlsx", "xls", "pdf"] {
        for folder in ["", "docs/", "crates/mrk-import/tests/"] {
            let path = format!("{folder}cartola.{extension}");
            assert!(ignored(&path), "{path} could be committed");
        }
        let synthetic = format!("tools/fixtures/synthetic/cartola.{extension}");
        assert!(!ignored(&synthetic), "{synthetic} is ignored");
    }
}

// AC20 — DEC-516: a spreadsheet's amount is rounded as the spreadsheet shows it: to 15 significant
// digits, then to the currency's decimals, a half away from zero. A CSV's is not rounded.
#[test]
fn ac20_amounts_with_more_decimals_than_their_currency() {
    // The number as the file has it, and the amount worked out by hand.
    let pesos = [
        ("-45990.000000000007", -45_990),
        ("1234.5", 1_235),
        ("-1234.5", -1_235),
        ("1234.4999999999998", 1_235),
        ("-2500.4", -2_500),
        ("-2500.6", -2_501),
    ];
    let dollars = [
        ("-45.990000000000002", -4_599),
        ("10.005", 1_001),
        ("-10.005", -1_001),
        ("-45.994999999999997", -4_600),
        ("-12.344", -1_234),
        ("9.9999999999999995E-3", 1),
    ];
    for (name, currency, wanted) in [
        ("decimals-pesos-xlsx", Currency::CLP, pesos),
        ("decimals-dollars-xlsx", Currency::USD, dollars),
    ] {
        let file = fixture(name);
        let layout = statement_layout(&file);
        assert_eq!(layout.currency, currency);
        assert!(matches!(file.expected, Expected::Rows(_)), "{name}");
        let amounts: Vec<Option<i64>> = expected_rows(&file)
            .iter()
            .map(|r| r.amount_minor)
            .collect();
        assert_eq!(amounts, wanted.map(|(_, minor)| Some(minor)), "{name}");

        let bytes = file.bytes();
        let parts = parts(&bytes);
        let (_, sheet) = parts
            .iter()
            .find(|(part, _)| part.starts_with("xl/worksheets/"))
            .unwrap();
        let amount = column(layout, |h| matches!(h, Holds::Amount(_))).unwrap();
        let letter = char::from(b'A' + u8::try_from(amount).unwrap());
        for (row, (number, _)) in expected_rows(&file).iter().zip(wanted) {
            let cell = format!("<c r=\"{letter}{}\"><v>{number}</v></c>", row.row);
            assert!(sheet.contains(&cell), "{name}: no {cell}");
        }
        let Format::Xlsx { sheet, .. } = layout.format else {
            panic!("{name} is not an XLSX");
        };
        for row in expected_rows(&file) {
            let line = &sheet_rows(&bytes, sheet)[row.row as usize - 1];
            assert!(matches!(line[amount], Cell::Number(_)), "{name}: {line:?}");
        }
    }

    let csv = fixture("too-many-decimals-csv");
    let layout = statement_layout(&csv);
    let rows = expected_rows(&csv);
    let bytes = csv.bytes();
    assert_reads_back(layout, &bytes, rows);
    let bad: Vec<&ExpectedRow> = movement_rows(rows)
        .filter(|r| !r.issues.is_empty())
        .collect();
    assert_eq!(bad.len(), 1);
    assert_eq!(bad[0].issues, [RowIssue::AmountUnreadable]);
    let line = &lines(layout, &bytes)[bad[0].row as usize - 1];
    assert!(line.contains(&Cell::Text("45.995".into())), "{line:?}");
}

// AC21 — DEC-519: the lines after the last readable date are rows that arrive skipped, and with
// nothing else there are no rows.
#[test]
fn ac21_closing_lines_arrive_skipped() {
    let mut with_closing_lines = BTreeSet::new();
    for file in catalogue(SEED) {
        let (Expected::Rows(rows) | Expected::RowsWithIssues(rows)) = &file.expected else {
            continue;
        };
        let layout = statement_layout(&file);
        let read = read_statement(layout, &file.bytes(), rows);
        let last = read.iter().rposition(|r| r.date.is_some()).unwrap();
        for (index, row) in rows.iter().enumerate() {
            let label = format!("{} row {}", file.name, row.row);
            // Its last movement has its own balance (DEC-545).
            let is_movement = file.name == "last-date-unreadable-csv" && row.amount_minor.is_some();
            assert_eq!(row.is_skipped, index > last && !is_movement, "{label}");
            if row.is_skipped {
                let is_date =
                    |i: &RowIssue| matches!(i, RowIssue::DateMissing | RowIssue::DateUnreadable);
                assert_eq!(
                    row.issues.iter().filter(|i| is_date(i)).count(),
                    1,
                    "{label}"
                );
                with_closing_lines.insert(file.name);
            }
        }
        // Closing lines alone don't make a file one with bad rows.
        let is_good = movement_rows(rows).all(|r| r.issues.is_empty());
        assert_eq!(
            is_good,
            matches!(file.expected, Expected::Rows(_)),
            "{}",
            file.name
        );
    }
    for name in [
        "card-csv",
        "card-xlsx",
        "account-cargo-abono-csv",
        "month-card-xlsx",
    ] {
        assert!(
            with_closing_lines.contains(name),
            "{name} has no closing lines"
        );
    }

    // What each closing line says, and all that is wrong with it.
    let closing = |name: &str| -> Vec<_> {
        let file = fixture(name);
        let rows = expected_rows(&file).iter().filter(|r| r.is_skipped);
        rows.map(|r| (r.text.clone(), r.amount_minor.is_some(), r.issues.clone()))
            .collect()
    };
    use RowIssue::*;
    assert_eq!(
        closing("card-csv"),
        [
            ("Total a pagar".into(), true, vec![DateMissing]),
            (String::new(), false, vec![DateUnreadable, AmountMissing]),
        ]
    );
    let note = "Documento ficticio, sin valor";
    assert_eq!(
        closing("account-cargo-abono-csv"),
        [
            ("Totales".into(), false, vec![DateMissing, BothAmounts]),
            (note.into(), false, vec![DateMissing, AmountMissing]),
        ]
    );

    // A column with nothing to add up is left empty, so its total is one readable amount.
    let sum = |file: &Fixture| -> i64 {
        let amounts = movement_rows(expected_rows(file)).filter_map(|r| r.amount_minor);
        amounts.sum()
    };
    let savings = fixture("month-savings-csv");
    let total = expected_rows(&savings).iter().find(|r| r.is_skipped);
    let total = total.unwrap();
    assert_eq!(total.amount_minor, Some(sum(&savings)));
    assert_eq!(total.issues, [DateMissing]);

    // An empty word is an empty cell, and a blank line is not a row.
    let layout = StatementLayout {
        below: &[
            FooterLine::Text(&["", "Saldo ficticio", "", "x"]),
            FooterLine::Text(&[""]),
        ],
        ..*statement_layout(&fixture("card-csv"))
    };
    let file = statement(&layout, &movements(SEED, 5, layout.currency));
    let closing: Vec<_> = file.rows[5..].iter().collect();
    assert_eq!(closing.len(), 1);
    assert_eq!(closing[0].text, "Saldo ficticio");
    assert_eq!(
        closing[0].issues,
        [DateMissing, AmountMissing, InstallmentUnreadable]
    );

    // A real last movement whose date can't be read is a bad row, by its own balance (DEC-545).
    let file = fixture("last-date-unreadable-csv");
    let last = expected_rows(&file)
        .iter()
        .rfind(|r| r.amount_minor.is_some());
    let last = last.unwrap();
    assert_eq!(last.issues, [DateUnreadable]);
    assert!(!last.is_skipped);
    assert!(matches!(file.expected, Expected::RowsWithIssues(_)));

    let empty = fixture("closing-lines-only-csv");
    assert_eq!(empty.expected, Expected::Refused(Refusal::NoRows));
    let layout = statement_layout(&empty);
    assert!(!layout.below.is_empty());
    let first = layout.above.len() + usize::from(layout.has_titles);
    let lines = lines(layout, &empty.bytes());
    assert_eq!(lines.len(), first + layout.below.len());
    let dated = |line: &Vec<Cell>| read_row(layout, line).date.is_some();
    assert!(!lines[first..].iter().any(dated));
}

// AC22 — DEC-531: the same statement as `.xls`, read record by record.
#[test]
fn ac22_xls_reads_back_like_its_csv_and_its_xlsx() {
    for (xls, twin) in [
        ("account-xls", "account-csv"),
        ("account-text-dates-xls", "account-csv"),
        ("account-1904-xls", "account-csv"),
        ("account-cargo-abono-xls", "account-cargo-abono-csv"),
        ("card-xls", "card-csv"),
        ("card-dollars-xls", "card-dollars-csv"),
        ("bad-rows-xls", "bad-rows-xlsx"),
        ("formulas-xls", "formulas-xlsx"),
        ("no-results-xls", "no-results-xlsx"),
    ] {
        let file = fixture(xls);
        assert!(file.file_name.ends_with(".xls"));
        let layout = statement_layout(&file);
        assert!(matches!(layout.format, Format::Xls { .. }), "{xls}");
        assert_reads_back(layout, &file.bytes(), expected_rows(&file));
        assert_eq!(file.expected, fixture(twin).expected, "{xls}");
    }
    assert!(
        !read_xls(&fixture("formulas-xls").bytes())
            .formulas
            .is_empty()
    );

    // Longer than one record, in letters of one byte and of two.
    let long = fixture("long-texts-xls");
    let rows = expected_rows(&long);
    assert_reads_back(statement_layout(&long), &long.bytes(), rows);
    let longest = rows.iter().map(|r| r.text.chars().count()).max();
    assert_eq!(longest, Some(32_767));
    let bytes = long.bytes();
    let stream = xls_stream(&bytes);
    let more = |(kind, _): &(u16, &[u8])| *kind == 0x003C;
    assert!(xls_records(&stream, 0).iter().filter(|r| more(r)).count() >= 8);
}

// AC23 — a card made to be printed, as some banks have it.
#[test]
fn ac23_a_card_with_everything_out_of_place() {
    let file = fixture("card-sections-xls");
    let layout = statement_layout(&file);
    let bytes = file.bytes();
    let rows = expected_rows(&file);
    assert_reads_back(layout, &bytes, rows);
    assert_eq!((rows.len(), rows[0].row), (21, 19));
    assert!(rows.iter().all(|r| r.amount_minor < Some(0)));
    assert!(
        rows.iter()
            .all(|r| r.installment.is_some() && r.category.is_none())
    );
    let whole = Some(Installment { number: 1, of: 1 });
    assert!(rows.iter().any(|r| r.installment == whole));
    let ordered = |up: bool| rows.windows(2).all(|w| (w[0].date <= w[1].date) == up);
    assert!(!ordered(true) && !ordered(false), "dates in no order");

    let book = read_xls(&bytes);
    let filled: Vec<bool> = book
        .sheets
        .iter()
        .map(|(_, rows)| !rows.is_empty())
        .collect();
    assert_eq!(filled, [true, false, false]);
    let sheet = &book.sheets[0].1;
    assert!(
        sheet
            .iter()
            .all(|line| line.first().is_none_or(Cell::is_empty))
    );
    assert!(
        sheet[18..]
            .iter()
            .all(|line| { matches!(line[2], Cell::Text(_)) && matches!(line[7], Cell::Number(_)) })
    );
    assert!(book.merged.contains(&[18, 18, 3, 5]));
}

// AC24 — `.xls` files to refuse, each really wrong in the way it says.
#[test]
fn ac24_xls_files_to_refuse() {
    let refused = |name: &str, extension: &str, reason: Refusal| {
        let file = fixture(name);
        assert_eq!(file.expected, Expected::Refused(reason), "{name}");
        assert!(file.file_name.ends_with(extension), "{}", file.file_name);
        file.bytes()
    };
    let opens = |bytes: &[u8]| -> std::io::Result<usize> {
        let mut container = cfb::CompoundFile::open_strict(std::io::Cursor::new(bytes))?;
        container
            .open_stream("Workbook")?
            .read_to_end(&mut Vec::new())
    };

    let password = refused("password-xls", ".xls", Refusal::Password);
    let stream = xls_stream(&password);
    assert!(
        xls_records(&stream, 0)
            .iter()
            .any(|(kind, _)| *kind == 0x002F)
    );

    for name in ["truncated-xls", "sector-loop-xls", "false-size-xls"] {
        assert!(
            opens(&refused(name, ".xls", Refusal::Damaged)).is_err(),
            "{name}"
        );
    }
    let outside = xls_stream(&refused("sheet-outside-xls", ".xls", Refusal::Damaged));
    let start = xls_records(&outside, 0);
    let (_, sheet) = start.iter().find(|(kind, _)| *kind == 0x0085).unwrap();
    let place = u32::from_le_bytes(sheet[..4].try_into().unwrap()) as usize;
    assert!(place > outside.len());
    let merge = refused("false-merge-xls", ".xls", Refusal::Damaged);
    assert!(opens(&merge).is_ok());
    assert!(std::panic::catch_unwind(|| read_xls(&merge)).is_err());

    for name in ["text-named-xls", "page-named-xls"] {
        let bytes = refused(name, ".xls", Refusal::TypeMismatch);
        assert!(String::from_utf8(bytes).is_ok(), "{name}");
    }
    let xlsx = refused("xlsx-named-xls", ".xls", Refusal::TypeMismatch);
    assert!(!open(&xlsx).sheet_names().is_empty());
    for (name, extension) in [("xls-named-xlsx", ".xlsx"), ("xls-named-csv", ".csv")] {
        let bytes = refused(name, extension, Refusal::TypeMismatch);
        assert!(!read_xls(&bytes).sheets.is_empty(), "{name}");
    }

    // One text of 32,000 letters, told 4,000 times over.
    for (name, extension) in [
        ("repeated-text-xls", ".xls"),
        ("repeated-text-xlsx", ".xlsx"),
    ] {
        let bytes = refused(name, extension, Refusal::UnpacksTooLarge);
        assert!((bytes.len() as u64) < MIB, "{name}: {}", bytes.len());
    }
    let repeated = fixture("repeated-text-xls").bytes();
    let stream = xls_stream(&repeated);
    let start = xls_records(&stream, 0);
    let texts: usize = start
        .iter()
        .filter(|(kind, _)| matches!(kind, 0x00FC | 0x003C))
        .map(|(_, data)| data.len())
        .sum();
    assert!((32_000..40_000).contains(&texts), "{texts}");
    let (_, sheet) = start.iter().find(|(kind, _)| *kind == 0x0085).unwrap();
    let place = u32::from_le_bytes(sheet[..4].try_into().unwrap()) as usize;
    let mut told = std::collections::HashMap::new();
    for (_, cell) in xls_records(&stream, place)
        .iter()
        .filter(|(kind, _)| *kind == 0x00FD)
    {
        *told.entry(cell[6..].to_vec()).or_insert(0) += 1;
    }
    assert_eq!(told.values().max(), Some(&4_000));
}
