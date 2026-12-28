//! Acceptance tests for W1's generator (REQ-514), through `mrk-fixtures`' public API and readers
//! that share nothing with it.

#[allow(dead_code)]
mod support;

use std::collections::{BTreeMap, BTreeSet};

use calamine::Reader;
use mrk_fixtures::*;
use pretty_assertions::assert_eq;
use support::*;

const MONTHS: [&str; 12] = [
    "Enero",
    "Febrero",
    "Marzo",
    "Abril",
    "Mayo",
    "Junio",
    "Julio",
    "Agosto",
    "Septiembre",
    "Octubre",
    "Noviembre",
    "Diciembre",
];

fn is_day_row(line: &[Cell]) -> bool {
    (1..=31).all(|day: usize| line.get(day) == Some(&Cell::Number(day.to_string())))
}

fn is_heading(name: &str) -> bool {
    !name.is_empty() && name == name.to_uppercase()
}

/// A month as anyone would read it: day, heading, name and amount of each cell.
fn amounts(sheet: &[Vec<Cell>]) -> Vec<(i8, String, String, i64)> {
    let mut heading = String::new();
    let mut found = Vec::new();
    for line in sheet.iter().filter(|line| !is_day_row(line)) {
        let name = line[0].text();
        let days = (1i8..=31).zip(line.iter().skip(1));
        let days = days.filter(|(_, cell)| !cell.is_empty());
        let days: Vec<(i8, i64)> = days
            .map(|(day, cell)| (day, cell.text().parse().expect("whole pesos")))
            .collect();
        if is_heading(&name) {
            assert!(days.is_empty(), "{name} has amounts");
            assert!(
                line.get(32).is_none_or(Cell::is_empty),
                "{name} has a total"
            );
            heading = name;
            continue;
        }
        for (day, amount) in days {
            found.push((day, heading.clone(), name.clone(), amount));
        }
    }
    found
}

/// The parts of the file that are a month's sheet, January first.
fn month_parts(bytes: &[u8]) -> Vec<String> {
    let parts: BTreeMap<String, String> = parts(bytes).into_iter().collect();
    (2..=13)
        .map(|n| parts[&format!("xl/worksheets/sheet{n}.xml")].clone())
        .collect()
}

fn check_sheets(file: &HouseholdYear) {
    let mut names = vec![format!("RESUMEN {}", file.year)];
    names.extend(MONTHS.map(String::from));
    assert_eq!(open(&file.bytes).sheet_names(), names);
}

fn headings(sheet: &[Vec<Cell>]) -> Vec<String> {
    let names = sheet.iter().map(|line| line[0].text());
    names.filter(|name| is_heading(name)).collect()
}

#[test]
fn workbook_ac01_the_generator_writes_a_workbook_like_the_real_one() {
    let file = household_year(SEED);
    assert!(file.rows.len() >= 200, "only {} rows", file.rows.len());
    assert_eq!(file, household_year(SEED), "the same seed");
    assert_ne!(file.bytes, household_year(SEED + 1).bytes, "another seed");
    check_sheets(&file);

    let (mut read, mut without_days, mut spare, mut no_total) = (Vec::new(), 0, 0, BTreeSet::new());
    for (month, name) in (1i8..).zip(MONTHS) {
        let sheet = sheet_rows(&file.bytes, name);
        without_days += usize::from(!sheet.iter().any(|line| is_day_row(line)));
        assert_eq!(headings(&sheet).len(), 8, "{name}");
        for line in sheet.iter().filter(|line| !is_day_row(line)) {
            let written = line[0].text();
            let total = line.get(32).filter(|cell| !cell.is_empty());
            match (written.is_empty(), total) {
                // Kept for later, with their sum.
                (true, Some(_)) => spare += 1,
                (false, None) if !is_heading(&written) => {
                    no_total.insert(written);
                }
                (_, Some(total)) => {
                    let days = line[1..32].iter().filter(|cell| !cell.is_empty());
                    let sum: i64 = days.map(|c| c.text().parse::<i64>().unwrap()).sum();
                    assert_eq!(total.text(), sum.to_string(), "{name} {written}");
                }
                _ => {}
            }
        }
        for (day, heading, written, amount) in amounts(&sheet) {
            read.push((month, day, heading, written, amount));
        }
    }
    let expected = file.rows.iter().map(|r| {
        assert!(r.amount_minor > 0);
        (
            r.month,
            r.day,
            r.heading.to_owned(),
            r.written.clone(),
            r.amount_minor,
        )
    });
    assert_eq!(read, expected.collect::<Vec<_>>());
    assert_eq!((without_days, no_total.len()), (1, 1));
    assert!(spare >= 12, "{spare} spare rows");

    // Names that change in the year, always beginning with the label.
    let mut written = BTreeMap::<&str, BTreeSet<&str>>::new();
    for row in &file.rows {
        assert!(row.written.starts_with(row.label), "{row:?}");
        written.entry(row.label).or_default().insert(&row.written);
    }
    let changing: Vec<_> = written.values().filter(|names| names.len() > 1).collect();
    let any = |is: &dyn Fn(&str) -> bool| changing.iter().any(|n| n.iter().any(|name| is(name)));
    assert!(any(&|name| name.ends_with(')')), "a remark in brackets");
    assert!(
        any(&|name| name.contains('$') && !name.contains('(')),
        "an amount without them"
    );
    assert!(any(&|name| name.ends_with(' ')), "a space at the end");

    // Styled cells with nothing, as many as the real one has.
    for (part, name) in month_parts(&file.bytes).iter().zip(MONTHS) {
        assert!(
            (600_000..=800_000).contains(&part.len()),
            "{name}: {} bytes",
            part.len()
        );
    }
    assert!(file.bytes.len() < 1024 * 1024, "{} bytes", file.bytes.len());

    // Notes, one of them with several lines, each with its author's line.
    let notes: Vec<&String> = file.rows.iter().filter_map(|r| r.note.as_ref()).collect();
    assert_eq!(notes.len(), 12);
    assert!(notes.iter().any(|note| note.contains('\n')));
    let parts = parts(&file.bytes);
    let comments = parts
        .iter()
        .filter(|(name, _)| name.starts_with("xl/comments"));
    let comments: String = comments.map(|(_, xml)| xml.as_str()).collect();
    assert_eq!(comments.matches("<comment ").count(), 12);
    for line in notes.iter().flat_map(|note| note.lines()) {
        assert!(comments.contains(line), "{line}");
    }

    let marks = ["fictici", "inventad", "imaginari"];
    let said = file.rows.iter().map(|r| r.label.to_owned());
    for text in said
        .chain(notes.iter().map(|note| (*note).clone()))
        .chain(no_total)
    {
        let small = text.to_lowercase();
        assert!(marks.iter().any(|mark| small.contains(mark)), "{text}");
    }
    let listed = fixture("household-xlsx");
    assert_eq!(
        (listed.file_name.as_str(), listed.bytes()),
        ("household.xlsx", file.bytes)
    );
}

#[test]
fn workbook_ac02_the_template_has_income_and_no_amounts() {
    let file = household_template(SEED);
    assert_eq!(file, household_template(SEED), "the same seed");
    check_sheets(&file);
    assert_eq!(file.rows, []);
    let used = household_year(SEED);
    for name in MONTHS {
        let sheet = sheet_rows(&file.bytes, name);
        let found = headings(&sheet);
        assert_eq!((found.len(), found[0].as_str()), (9, "INGRESOS"), "{name}");
        assert_eq!(
            found[1..],
            headings(&sheet_rows(&used.bytes, name)),
            "{name}"
        );
        assert_eq!(amounts(&sheet), [], "{name}");
        assert!(
            sheet
                .iter()
                .any(|line| !line[0].is_empty() && !is_heading(&line[0].text()))
        );
    }
    assert_eq!(fixture("household-template-xlsx").bytes(), file.bytes);
}

/// What the two layouts of before had, but for the planned amounts (DEC-559).
#[test]
fn workbook_ac01_a_generated_year_has_every_part_and_one_wrong_total() {
    let file = household_mixed(SEED);
    assert_eq!(file, household_mixed(SEED), "the same seed");
    check_sheets(&file);
    let (mut read, mut wrong) = (Vec::new(), 0);
    for (month, name) in (1i8..).zip(MONTHS) {
        let sheet = sheet_rows(&file.bytes, name);
        for (day, heading, written, amount) in amounts(&sheet) {
            read.push((month, day, heading, written, amount));
        }
        for line in sheet.iter().filter(|line| !is_day_row(line)) {
            let days = line.iter().skip(1).take(31).filter(|cell| !cell.is_empty());
            let sum: i64 = days.map(|c| c.text().parse::<i64>().unwrap()).sum();
            let total = line.get(32).filter(|cell| !cell.is_empty());
            wrong += usize::from(total.is_some_and(|total| total.text() != sum.to_string()));
        }
    }
    let wanted = file.rows.iter().map(|r| {
        (
            r.month,
            r.day,
            r.heading.to_owned(),
            r.written.clone(),
            r.amount_minor,
        )
    });
    assert_eq!(read, wanted.collect::<Vec<_>>());
    assert_eq!(wrong, 1, "one total that doesn't match");
    let labels = |part: Part| -> BTreeSet<&str> {
        let used = file.rows.iter().filter(|r| r.part == part);
        used.map(|r| r.label).collect()
    };
    for part in [Part::Income, Part::Expense, Part::Savings] {
        assert!(!labels(part).is_empty(), "{part:?}");
    }
    assert!(!labels(Part::Income).is_disjoint(&labels(Part::Expense)));
    assert_eq!(fixture("household-mixed-xlsx").bytes(), file.bytes);
}
