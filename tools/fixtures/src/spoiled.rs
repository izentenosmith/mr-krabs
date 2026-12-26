//! Files that are accepted but hard to read, and files that must be refused.

use crate::archive;
use crate::catalogue::file_name;
use crate::compound;
use crate::layout::*;
use crate::layouts::{
    ACCOUNT, ACCOUNT_CARGO_ABONO, ACCOUNT_DOLLARS_XLS, ACCOUNT_DOLLARS_XLSX, ACCOUNT_WINDOWS_1252,
    ACCOUNT_XLS, ACCOUNT_XLSX, CARD, CARD_DOLLARS, CARD_SECTIONS_XLS, CARD_XLS, CARD_XLSX,
};
use crate::sized;
use crate::statement::{Table, Value};
use crate::xlsx::{self, FIRST_SHEET, Part};
use crate::{Content, Expected, Fixture, Layout, Movement, Refusal, RowIssue, csv, movements, xls};

const MIB: u64 = 1024 * 1024;

pub(crate) fn accepted(seed: u64) -> Vec<Fixture> {
    vec![
        bad_card_rows(seed),
        bad_cargo_abono_rows(seed),
        bad_spreadsheet_rows(seed, "bad-rows-xlsx", &CARD_XLSX),
        bad_spreadsheet_rows(seed, "bad-rows-xls", &CARD_XLS),
        formulas(seed, "formulas-xlsx", &ACCOUNT_XLSX),
        formulas(seed, "formulas-xls", &ACCOUNT_XLS),
        no_results(seed, "no-results-xlsx", &CARD_XLSX),
        no_results(seed, "no-results-xls", &CARD_XLS),
        external_link(seed),
        text_like_formulas(seed, "formula-text-csv", &ACCOUNT),
        text_like_formulas(seed, "formula-text-xlsx", &ACCOUNT_XLSX),
        decimals(seed, "decimals-pesos-xlsx", &ACCOUNT_XLSX, &PESOS),
        decimals(
            seed,
            "decimals-dollars-xlsx",
            &ACCOUNT_DOLLARS_XLSX,
            &DOLLARS,
        ),
        decimals(seed, "decimals-pesos-xls", &ACCOUNT_XLS, &PESOS),
        decimals(seed, "decimals-dollars-xls", &ACCOUNT_DOLLARS_XLS, &DOLLARS),
        too_many_decimals(seed),
        last_date_unreadable(seed),
        long_text(seed),
        long_texts_xls(seed),
        mixed_encoding(seed),
        rows_500(seed, "rows-500-csv", &ACCOUNT),
        rows_500(seed, "rows-500-xlsx", &ACCOUNT_XLSX),
        rows_500(seed, "rows-500-xls", &ACCOUNT_XLS),
    ]
}

/// Eight movements, enough to spoil a few and leave good ones between them.
fn eight(seed: u64, layout: &StatementLayout) -> Vec<Movement> {
    movements(seed, 8, layout.currency)
}

fn set(table: &mut Table, layout: &StatementLayout, row: usize, holds: Holds, value: Value) {
    let column = layout.columns.iter().position(|c| c.holds == holds);
    let line = table.rows[row].row as usize - 1;
    table.lines[line][column.expect("the layout has the column")] = value;
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

fn spoil_date(table: &mut Table, row: usize, layout: &StatementLayout, value: Value) {
    table.rows[row].date = None;
    table.rows[row].issues.push(match value {
        Value::Empty => RowIssue::DateMissing,
        _ => RowIssue::DateUnreadable,
    });
    set(table, layout, row, Holds::Date, value);
}

fn spoil_amount(table: &mut Table, row: usize, layout: &StatementLayout, value: Value) {
    let mut holds = layout.columns.iter().map(|c| c.holds);
    let single = holds.find(|h| matches!(h, Holds::Amount(_)));
    table.rows[row].amount_minor = None;
    table.rows[row].issues.push(match value {
        Value::Empty => RowIssue::AmountMissing,
        Value::Formula { .. } => RowIssue::FormulaNoResult,
        _ => RowIssue::AmountUnreadable,
    });
    set(
        table,
        layout,
        row,
        single.expect("one amount column"),
        value,
    );
}

fn bad_card_rows(seed: u64) -> Fixture {
    let layout = &CARD;
    let mut table = Table::new(layout, &eight(seed, layout));
    spoil_date(&mut table, 1, layout, text("31/02/2026"));
    spoil_date(&mut table, 2, layout, Value::Empty);
    spoil_amount(&mut table, 4, layout, text("12.34.56"));
    spoil_amount(&mut table, 5, layout, Value::Empty);
    table.rows[6].installment = None;
    table.rows[6].issues.push(RowIssue::InstallmentUnreadable);
    set(&mut table, layout, 6, Holds::Installment, text("tres/doce"));
    Fixture::statement(
        "bad-rows-csv",
        "Card with an impossible and a missing date, a broken and a missing amount, and a cuota \
         that can't be read; the other rows are good",
        layout,
        &table,
    )
}

fn bad_cargo_abono_rows(seed: u64) -> Fixture {
    let layout = &ACCOUNT_CARGO_ABONO;
    let mut table = Table::new(layout, &eight(seed, layout));
    for (row, charge, credit, issue) in [
        (
            2,
            Value::Amount(5_990),
            Value::Amount(5_990),
            RowIssue::BothAmounts,
        ),
        (5, Value::Empty, Value::Empty, RowIssue::AmountMissing),
    ] {
        set(&mut table, layout, row, Holds::Charge, charge);
        set(&mut table, layout, row, Holds::Credit, credit);
        table.rows[row].amount_minor = None;
        table.rows[row].issues.push(issue);
    }
    Fixture::statement(
        "bad-rows-cargo-abono-csv",
        "Account with a row that has both a cargo and an abono, and one that has neither",
        layout,
        &table,
    )
}

fn bad_spreadsheet_rows(
    seed: u64,
    name: &'static str,
    layout: &'static StatementLayout,
) -> Fixture {
    let mut table = Table::new(layout, &eight(seed, layout));
    spoil_date(&mut table, 1, layout, text("ayer"));
    spoil_amount(&mut table, 3, layout, text("s/i"));
    let formula = "SUM(E1:E2)".into();
    let no_result = Value::Formula {
        formula,
        saved: None,
    };
    spoil_amount(&mut table, 5, layout, no_result);
    Fixture::statement(
        name,
        "Card with a date and an amount that are words, and a formula with no saved result",
        layout,
        &table,
    )
}

fn formulas(seed: u64, name: &'static str, layout: &'static StatementLayout) -> Fixture {
    let movements = eight(seed, layout);
    let mut table = Table::new(layout, &movements);
    for (row, movement) in movements.iter().enumerate().step_by(2) {
        let saved = movement.amount_minor;
        let formula = format!("{}+1000", saved - 1_000);
        let value = Value::Formula {
            formula,
            saved: Some(saved),
        };
        set(
            &mut table,
            layout,
            row,
            Holds::Amount(ChargeSign::Negative),
            value,
        );
    }
    Fixture::statement(
        name,
        "Account whose amounts are formulas with their saved result, every other row",
        layout,
        &table,
    )
}

/// Rows 1, 3 and 5: a date, a description and a cuota that are formulas nobody calculated.
fn no_results(seed: u64, name: &'static str, layout: &'static StatementLayout) -> Fixture {
    let mut table = Table::new(layout, &eight(seed, layout));
    for (row, holds) in [(1, Holds::Date), (3, Holds::Text), (5, Holds::Installment)] {
        let formula = "A1&A2".into();
        let value = Value::Formula {
            formula,
            saved: None,
        };
        set(&mut table, layout, row, holds, value);
        let expected = &mut table.rows[row];
        expected.issues.push(RowIssue::FormulaNoResult);
        match holds {
            Holds::Date => expected.date = None,
            Holds::Text => expected.text = String::new(),
            _ => expected.installment = None,
        }
    }
    Fixture::statement(
        name,
        "Card with a date, a description and a cuota that are formulas with no saved result",
        layout,
        &table,
    )
}

fn external_link(seed: u64) -> Fixture {
    let layout = &ACCOUNT_XLSX;
    let movements = eight(seed, layout);
    let mut table = Table::new(layout, &movements);
    let value = Value::Formula {
        formula: "[1]Hoja1!$A$1".into(),
        saved: Some(movements[3].amount_minor),
    };
    set(
        &mut table,
        layout,
        3,
        Holds::Amount(ChargeSign::Negative),
        value,
    );
    let parts = table.parts(layout, Some("file://equipo-ficticio.invalid/otro.xlsx"));
    let mut fixture = Fixture::statement(
        "external-link-xlsx",
        "Account with an amount taken from another workbook: the saved result counts, and the \
         link is never followed",
        layout,
        &table,
    );
    fixture.content = Content::Ready(xlsx::zip(&parts));
    fixture
}

fn text_like_formulas(seed: u64, name: &'static str, layout: &'static StatementLayout) -> Fixture {
    let texts = [
        "=SUMA(A1:A9) Tienda Ficticia",
        "+Kiosco Imaginario",
        "-10% Tienda Inventada",
        "@tienda_ficticia",
        "=HYPERLINK(\"http://sitio-ficticio.invalid/\";\"Banco Ficticio\")",
    ];
    let mut movements = eight(seed, layout);
    for (movement, text) in movements.iter_mut().zip(texts) {
        movement.text = text.into();
    }
    Fixture::statement(
        name,
        "Account with descriptions that begin with =, +, - and @: they are text and stay as they \
         are",
        layout,
        &Table::new(layout, &movements),
    )
}

/// Numbers as a spreadsheet can save them, and the amounts they are read as, worked out by hand:
/// 15 significant digits, then the currency's decimals, a half away from zero (DEC-516).
const PESOS: [(&str, i64); 6] = [
    ("-45990.000000000007", -45_990),
    ("1234.5", 1_235),
    ("-1234.5", -1_235),
    ("1234.4999999999998", 1_235),
    ("-2500.4", -2_500),
    ("-2500.6", -2_501),
];
const DOLLARS: [(&str, i64); 6] = [
    ("-45.990000000000002", -4_599),
    ("10.005", 1_001),
    ("-10.005", -1_001),
    ("-45.994999999999997", -4_600),
    ("-12.344", -1_234),
    ("9.9999999999999995E-3", 1),
];

fn decimals(
    seed: u64,
    name: &'static str,
    layout: &'static StatementLayout,
    numbers: &[(&'static str, i64)],
) -> Fixture {
    let mut movements = movements(seed, numbers.len(), layout.currency);
    let mut balance = 1_000_000;
    for (movement, (_, amount)) in movements.iter_mut().zip(numbers) {
        balance += amount;
        movement.amount_minor = *amount;
        movement.balance_minor = balance;
    }
    let mut table = Table::new(layout, &movements);
    for (row, (number, _)) in numbers.iter().enumerate() {
        let amount = Holds::Amount(ChargeSign::Negative);
        set(&mut table, layout, row, amount, Value::Number(number));
    }
    Fixture::statement(
        name,
        "Account whose number cells have more decimals than the currency: calculation noise, \
         exact halves and real decimals, all rounded (DEC-516)",
        layout,
        &table,
    )
}

fn too_many_decimals(seed: u64) -> Fixture {
    let layout = &CARD_DOLLARS;
    let mut table = Table::new(layout, &eight(seed, layout));
    spoil_amount(&mut table, 3, layout, text("45.995"));
    Fixture::statement(
        "too-many-decimals-csv",
        "Card in dollars with an amount of three decimals: in a CSV it is not rounded, it is bad",
        layout,
        &table,
    )
}

fn last_date_unreadable(seed: u64) -> Fixture {
    let layout = &ACCOUNT;
    let mut table = Table::new(layout, &eight(seed, layout));
    spoil_date(&mut table, 7, layout, text("30/02/2026"));
    Fixture::statement(
        "last-date-unreadable-csv",
        "Account whose last movement has an impossible date: with its amount and its own \
         balance, it is a bad row and not a closing line (DEC-545)",
        layout,
        &table,
    )
}

fn long_text(seed: u64) -> Fixture {
    let layout = &ACCOUNT;
    let mut movements = eight(seed, layout);
    let name = "TIENDA INVENTADA ";
    movements[4].text = name.to_owned() + &"x".repeat(100_000 - name.len());
    Fixture::statement(
        "long-text-csv",
        "Account with one description of 100,000 characters",
        layout,
        &Table::new(layout, &movements),
    )
}

/// The longest text an `.xls` can hold is 32,767 characters, over several records.
fn long_texts_xls(seed: u64) -> Fixture {
    let layout = &ACCOUNT_XLS;
    let mut movements = eight(seed, layout);
    let name = "TIENDA INVENTADA ";
    movements[2].text = name.to_owned() + &"ñ".repeat(32_767 - name.len());
    movements[4].text = name.to_owned() + &"€".repeat(20_000);
    Fixture::statement(
        "long-texts-xls",
        "Account with two descriptions that go on over several records, in letters of one byte \
         and of two",
        layout,
        &Table::new(layout, &movements),
    )
}

/// Half the lines are UTF-8 inside a Windows-1252 file, so their accents read wrong (N-518).
fn mixed_encoding(seed: u64) -> Fixture {
    let layout = &ACCOUNT_WINDOWS_1252;
    let mut movements = eight(seed, layout);
    for movement in &mut movements {
        // Its UTF-8 bytes are printable in Windows-1252.
        movement.text = "Compañía Ficticia".into();
    }
    let mut table = Table::new(layout, &movements);
    let Format::Csv {
        separator,
        encoding,
    } = layout.format
    else {
        panic!("a CSV layout");
    };
    let mut bytes = Vec::new();
    let records = table.records(layout);
    for (index, record) in records.iter().enumerate() {
        let line = csv::line(record, separator);
        let row = table.rows.iter_mut().find(|r| r.row as usize == index + 1);
        match row {
            Some(row) if row.row % 2 == 0 => {
                bytes.extend(line.as_bytes());
                row.text = row.text.bytes().map(char::from).collect();
            }
            _ => bytes.extend(csv::encode(&line, encoding)),
        }
    }
    let mut fixture = Fixture::statement(
        "mixed-encoding-csv",
        "Account that mixes UTF-8 and Windows-1252: read whole as Windows-1252, with wrong \
         accents to see in the preview",
        layout,
        &table,
    );
    fixture.content = Content::Ready(bytes);
    fixture
}

fn rows_500(seed: u64, name: &'static str, layout: &'static StatementLayout) -> Fixture {
    let movements = movements(seed, 500, layout.currency);
    let table = Table::new(layout, &movements);
    let purpose = "Account of 500 movements, for time budgets; `sized` makes the larger ones";
    Fixture::statement(name, purpose, layout, &table)
}

pub(crate) fn refused(seed: u64) -> Vec<Fixture> {
    use Refusal::*;

    let ready = |name, purpose, reason, bytes| Fixture {
        name,
        file_name: file_name(name),
        purpose,
        layout: Layout::None,
        expected: Expected::Refused(reason),
        content: Content::Ready(bytes),
    };
    let large = |name, purpose, reason, make| Fixture {
        content: Content::Large { seed, make },
        ..ready(name, purpose, reason, Vec::new())
    };
    let account = Layout::Statement(&ACCOUNT);

    let normal = Table::new(&ACCOUNT_XLSX, &eight(seed, &ACCOUNT_XLSX));
    let parts = || normal.parts(&ACCOUNT_XLSX, None);
    let with_sheet = |change: &dyn Fn(&str) -> String| {
        let mut parts = parts();
        let sheet = parts.iter_mut().find(|p| p.name == FIRST_SHEET);
        let sheet = sheet.expect("a sheet");
        sheet.xml = change(&sheet.xml);
        xlsx::zip(&parts)
    };
    let whole = xlsx::zip(&parts());
    let csv_text = String::from_utf8(csv_bytes(seed)).expect("UTF-8");
    let named = |fixture: Fixture, file_name: &str| Fixture {
        file_name: file_name.into(),
        ..fixture
    };

    let mut all = vec![
        Fixture {
            layout: account,
            ..ready(
                "no-movements-csv",
                "Account with its titles and no movements",
                NoRows,
                Table::new(&ACCOUNT, &[]).write(&ACCOUNT),
            )
        },
        Fixture {
            layout: Layout::Statement(&CARD),
            ..ready(
                "closing-lines-only-csv",
                "Card with its titles, a total and a note, and no movements (DEC-519)",
                NoRows,
                Table::new(&CARD, &[]).write(&CARD),
            )
        },
        Fixture {
            layout: account,
            ..large(
                "over-10mb-csv",
                "11 MB, with far fewer than 20,000 rows",
                TooLarge,
                |seed| sized::csv_of_bytes(seed, 11 * 1024 * 1024),
            )
        },
        Fixture {
            layout: account,
            ..large(
                "over-20000-rows-csv",
                "20,001 movements, well under 10 MB",
                TooManyRows,
                |seed| sized::csv_of_movements(seed, 20_001).bytes,
            )
        },
        large(
            "over-100mb-unpacked-xlsx",
            "A small file that unpacks to 101 MB, and says so",
            UnpacksTooLarge,
            |seed| sized::xlsx_unpacking_to(seed, 101 * MIB),
        ),
        large(
            "false-size-xlsx",
            "A small file that unpacks to 101 MB and declares 4 KB for its sheet",
            Damaged,
            false_size,
        ),
        ready(
            "truncated-xlsx",
            "An XLSX cut at two thirds, as a download that stopped",
            Damaged,
            whole[..whole.len() * 2 / 3].to_vec(),
        ),
        ready(
            "wrong-checksum-xlsx",
            "An XLSX whose sheet does not match its checksum",
            Damaged,
            wrong_checksum(&parts()),
        ),
        ready(
            "broken-sheet-xlsx",
            "A sound archive whose sheet stops half way through its XML",
            Damaged,
            with_sheet(&|xml| xml[..xml.len() / 2].to_owned()),
        ),
        ready(
            "missing-sheet-xlsx",
            "A workbook that lists a sheet the archive doesn't have",
            Damaged,
            xlsx::zip(
                &parts()
                    .into_iter()
                    .filter(|p| p.name != FIRST_SHEET)
                    .collect::<Vec<_>>(),
            ),
        ),
        ready(
            "doctype-xlsx",
            "A sheet with a DOCTYPE whose entities expand to a billion characters",
            Damaged,
            with_sheet(&with_entities),
        ),
        named(
            ready(
                "text-named-xlsx",
                "A CSV with the name of an XLSX",
                TypeMismatch,
                csv_text.clone().into_bytes(),
            ),
            "cartola.xlsx",
        ),
        named(
            ready(
                "xlsx-named-csv",
                "An XLSX with the name of a CSV",
                TypeMismatch,
                whole.clone(),
            ),
            "planilla.csv",
        ),
        ready(
            "utf16-csv",
            "A CSV in UTF-16, which is not one of the two encodings",
            TypeMismatch,
            [0xFEFF]
                .into_iter()
                .chain(csv_text.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
        ),
        ready(
            "old-excel-xls",
            "An old Excel container, empty inside",
            Damaged,
            compound::write(&[("Workbook", b"")]),
        ),
        ready(
            "password-xlsx",
            "The container Excel uses for a workbook with a password, empty inside",
            Password,
            compound::write(&[("EncryptionInfo", b""), ("EncryptedPackage", b"")]),
        ),
    ];
    all.extend(refused_xls(seed));
    all
}

/// The same in `.xls`, and what only an `.xls` can do. Also a small file of each kind that says
/// one long text many times over.
fn refused_xls(seed: u64) -> Vec<Fixture> {
    use Refusal::*;

    let fixture = |name, file_name: &str, purpose, reason, content| Fixture {
        name,
        file_name: file_name.into(),
        purpose,
        layout: Layout::None,
        expected: Expected::Refused(reason),
        content,
    };
    let ready = |name, purpose, reason, bytes| {
        fixture(
            name,
            &file_name(name),
            purpose,
            reason,
            Content::Ready(bytes),
        )
    };
    let large = |name, purpose, reason, make| {
        fixture(
            name,
            &file_name(name),
            purpose,
            reason,
            Content::Large { seed, make },
        )
    };
    let table = Table::new(&ACCOUNT_XLS, &eight(seed, &ACCOUNT_XLS));
    let records = table.workbook(&ACCOUNT_XLS, &[]);
    let in_container = |records: &[u8]| compound::write(&[("Workbook", records)]);
    let whole = in_container(&records);
    let spoiled = |change: &dyn Fn(&mut [u8])| {
        let mut file = whole.clone();
        change(&mut file);
        file
    };
    let sheet_outside = {
        let mut records = records.clone();
        let at = xls::find(&records, xls::SHEET);
        records[at..at + 4].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
        in_container(&records)
    };
    let with_password = {
        let mut password = Vec::new();
        // RC4 encryption, version 1.1, then a salt and its check, all zeros.
        password.extend([1, 0, 1, 0, 1, 0]);
        password.resize(54, 0);
        let mut extra = Vec::new();
        xls::push(&mut extra, xls::PASSWORD, &password);
        in_container(&table.workbook(&ACCOUNT_XLS, &extra))
    };
    let false_merge = {
        let layout = &CARD_SECTIONS_XLS;
        let mut records = Table::new(layout, &eight(seed, layout)).workbook(layout, &[]);
        let sheet = xls::find(&records, xls::SHEET);
        let start = u32::from_le_bytes(records[sheet..sheet + 4].try_into().expect("4 bytes"));
        let start = usize::try_from(start).expect("a place");
        let at = start + xls::find(&records[start..], xls::MERGED);
        records[at..at + 2].copy_from_slice(&5_000u16.to_le_bytes());
        in_container(&records)
    };
    let page = "<html><body><table><tr><td>Fecha</td><td>Monto</td></tr>\
                <tr><td>01/11/2026</td><td>-5.990</td></tr></table></body></html>";
    let normal = Table::new(&ACCOUNT_XLSX, &eight(seed, &ACCOUNT_XLSX));

    vec![
        ready(
            "password-xls",
            "An .xls that says its records are encrypted",
            Password,
            with_password,
        ),
        ready(
            "truncated-xls",
            "An .xls cut at two thirds, as a download that stopped",
            Damaged,
            whole[..whole.len() * 2 / 3].to_vec(),
        ),
        ready(
            "sector-loop-xls",
            "An .xls whose sectors lead back to the first one, without end",
            Damaged,
            spoiled(&compound::spoil::loop_sectors),
        ),
        ready(
            "false-size-xls",
            "An .xls of a few KB that says it holds 2 GB",
            Damaged,
            spoiled(&|file| compound::spoil::declare_size(file, 0x7FFF_FFFF)),
        ),
        ready(
            "sheet-outside-xls",
            "An .xls whose sheet starts after the end of the file",
            Damaged,
            sheet_outside,
        ),
        ready(
            "false-merge-xls",
            "An .xls that lists 5,000 merged areas and holds eight",
            Damaged,
            false_merge,
        ),
        fixture(
            "text-named-xls",
            "cartola.xls",
            "A CSV with the name of an .xls",
            TypeMismatch,
            Content::Ready(csv_bytes(seed)),
        ),
        fixture(
            "page-named-xls",
            "pagina.xls",
            "A web page with the name of an .xls, as some sites download their tables",
            TypeMismatch,
            Content::Ready(page.into()),
        ),
        fixture(
            "xlsx-named-xls",
            "planilla.xls",
            "An XLSX with the name of an .xls",
            TypeMismatch,
            Content::Ready(normal.write(&ACCOUNT_XLSX)),
        ),
        fixture(
            "xls-named-xlsx",
            "planilla.xlsx",
            "An .xls with the name of an XLSX",
            TypeMismatch,
            Content::Ready(whole.clone()),
        ),
        fixture(
            "xls-named-csv",
            "cartola-xls.csv",
            "An .xls with the name of a CSV",
            TypeMismatch,
            Content::Ready(whole.clone()),
        ),
        large(
            "repeated-text-xls",
            "Under 1 MB: 4,000 movements that share one text of 32,000 characters, 128 MB in all",
            UnpacksTooLarge,
            |seed| repeated_text(seed, &ACCOUNT_XLS),
        ),
        large(
            "repeated-text-xlsx",
            "Under 1 MB: 4,000 movements that share one text of 32,000 characters, 128 MB in all",
            UnpacksTooLarge,
            |seed| repeated_text(seed, &ACCOUNT_XLSX),
        ),
    ]
}

fn repeated_text(seed: u64, layout: &StatementLayout) -> Vec<u8> {
    let mut table = Table::new(layout, &movements(seed, 4_000, layout.currency));
    for row in 0..4_000 {
        // 16 characters.
        let text = "TIENDA FICTICIA ";
        set(
            &mut table,
            layout,
            row,
            Holds::Text,
            Value::Repeated { text, times: 2_000 },
        );
    }
    table.write(layout)
}

fn csv_bytes(seed: u64) -> Vec<u8> {
    Table::new(&ACCOUNT, &eight(seed, &ACCOUNT)).write(&ACCOUNT)
}

fn false_size(seed: u64) -> Vec<u8> {
    let mut entries = sized::entries_unpacking_to(seed, 101 * MIB);
    let sheet = entries.iter_mut().max_by_key(|e| e.declared_size);
    sheet.expect("a sheet").declared_size = 4 * 1024;
    archive::write(&entries)
}

fn wrong_checksum(parts: &[Part]) -> Vec<u8> {
    let mut entries = xlsx::entries(parts);
    for (part, entry) in parts.iter().zip(&mut entries) {
        if part.name == FIRST_SHEET {
            entry.checksum = !entry.checksum;
        }
    }
    archive::write(&entries)
}

/// Nine entities, each ten of the one before, used in a text after the last row.
fn with_entities(xml: &str) -> String {
    let mut doctype = String::from("<!DOCTYPE worksheet [<!ENTITY e0 \"x\">");
    for level in 1..=9 {
        let inner = format!("&e{};", level - 1).repeat(10);
        doctype += &format!("<!ENTITY e{level} \"{inner}\">");
    }
    doctype += "]>";
    let xml = xml.replacen("<worksheet", &format!("{doctype}<worksheet"), 1);
    let cell = "<row r=\"900\"><c r=\"A900\" t=\"inlineStr\"><is><t>&e9;</t></is></c></row>";
    xml.replacen("</sheetData>", &format!("{cell}</sheetData>"), 1)
}
