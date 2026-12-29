//! The household workbook's reader (REQ-514, DEC-559), with small workbooks written here: only
//! criterion 3 needs the generator.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::ControlFlow;
use std::path::Path;
use std::process::Command;

use mrk_fixtures as files;
use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::hostile::{MAIN, PACKAGE, RELATIONS, sheet};
use crate::styles::{original_styles, with_parts};
use crate::support::*;

mod headings;

const YEAR: i16 = 2026;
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
/// The column of a line's total, when its days are 1 to 31.
const TOTAL: u32 = 32;
/// Who wrote every note.
const AUTHOR: &str = "Persona Imaginaria";

// ─── a workbook, written by hand ───

#[derive(Clone, Copy)]
enum Cell<'a> {
    Number(&'a str),
    Text(&'a str),
    /// A date, in days since 1900.
    Date(u32),
    /// A formula and its saved result.
    Formula(Option<&'a str>),
    /// Another formula, with its result.
    Of(&'a str, &'a str),
}

/// A line of a month: its name, its cells by column (a day's is its number) and their notes.
#[derive(Clone, Default)]
struct Line<'a> {
    name: &'a str,
    cells: BTreeMap<u32, Cell<'a>>,
    notes: Vec<(u32, String)>,
}

/// With the sum of its days as its total.
fn line<'a>(name: &'a str, days: &[(u32, &'a str)]) -> Line<'a> {
    let sum: i64 = days.iter().filter_map(|(_, n)| n.parse::<i64>().ok()).sum();
    let sum: &'static str = Box::leak(sum.to_string().into_boxed_str());
    let cells = days
        .iter()
        .map(|(day, number)| (*day, Cell::Number(number)));
    let line = Line {
        name,
        cells: cells.collect(),
        notes: Vec::new(),
    };
    line.with(TOTAL, Cell::Formula(Some(sum)))
}

fn heading(name: &str) -> Line<'_> {
    Line {
        name,
        ..Line::default()
    }
}

impl<'a> Line<'a> {
    fn with(mut self, column: u32, cell: Cell<'a>) -> Self {
        self.cells.insert(column, cell);
        self
    }

    fn without_total(mut self) -> Self {
        self.cells.remove(&TOTAL);
        self
    }

    fn note(mut self, column: u32, text: &str) -> Self {
        self.notes.push((column, text.to_owned()));
        self
    }
}

#[derive(Clone)]
struct Sheet<'a> {
    name: &'a str,
    has_days: bool,
    /// Columns before the days, the names' included.
    before: u32,
    lines: Vec<Line<'a>>,
}

/// A year with these lines in each month.
fn year<'a>(lines: impl Fn(usize) -> Vec<Line<'a>>) -> Vec<Sheet<'a>> {
    let summary = Sheet {
        name: "RESUMEN 2026",
        has_days: false,
        before: 1,
        lines: vec![line("Secreto del resumen", &[(1, "777")])],
    };
    let months = MONTHS.iter().enumerate().map(|(index, name)| Sheet {
        name,
        has_days: true,
        before: 1,
        lines: lines(index + 1),
    });
    std::iter::once(summary).chain(months).collect()
}

/// A year with these lines in one month, and the same names with nothing in the others.
fn only<'a>(month: usize, lines: &[Line<'a>]) -> Vec<Sheet<'a>> {
    year(|at| match at == month {
        true => lines.to_vec(),
        false => {
            let empty = |l: &Line<'a>| match l.cells.contains_key(&TOTAL) {
                true => line(l.name, &[]),
                false => heading(l.name),
            };
            lines.iter().map(empty).collect()
        }
    })
}

/// `A` is 0.
fn letters(column: u32) -> String {
    let letter = |n: u32| char::from(b'A' + u8::try_from(n % 26).unwrap());
    match column / 26 {
        0 => letter(column).into(),
        more => letters(more - 1) + &letter(column).to_string(),
    }
}

fn text_cell(at: &str, text: &str) -> String {
    format!("<c r=\"{at}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{text}</t></is></c>")
}

fn rows_xml(sheet: &Sheet) -> String {
    let at = |column: u32| {
        letters(if column == 0 {
            0
        } else {
            sheet.before + column - 1
        })
    };
    let mut rows = String::new();
    if sheet.has_days {
        let day = |day: u32| format!("<c r=\"{}1\"><v>{day}</v></c>", at(day));
        let days: String = (1..=31).map(day).collect();
        let total = text_cell(&format!("{}1", at(TOTAL)), "TOTAL");
        let _ = write!(rows, "<row r=\"1\">{days}{total}</row>");
    }
    for (row, line) in (1 + usize::from(sheet.has_days)..).zip(&sheet.lines) {
        let name = match line.name {
            "" => String::new(),
            name => text_cell(&format!("A{row}"), name),
        };
        let cell = |(column, cell): (&u32, &Cell)| {
            let at = format!("{}{row}", at(*column));
            match cell {
                Cell::Number(number) => format!("<c r=\"{at}\"><v>{number}</v></c>"),
                Cell::Text(text) => text_cell(&at, text),
                // The second style of `account.xlsx` is a date.
                Cell::Date(days) => format!("<c r=\"{at}\" s=\"1\"><v>{days}</v></c>"),
                Cell::Of(formula, saved) => {
                    format!("<c r=\"{at}\"><f>{formula}</f><v>{saved}</v></c>")
                }
                Cell::Formula(None) => format!("<c r=\"{at}\"><f>SUM(B{row}:AF{row})</f></c>"),
                Cell::Formula(Some(saved)) => {
                    format!("<c r=\"{at}\"><f>SUM(B{row}:AF{row})</f><v>{saved}</v></c>")
                }
            }
        };
        let cells: String = line.cells.iter().map(cell).collect();
        let _ = write!(rows, "<row r=\"{row}\">{name}{cells}</row>");
    }
    rows
}

/// Where each note of a sheet is, and what it says.
fn notes_of(sheet: &Sheet) -> Vec<(String, String)> {
    let mut notes = Vec::new();
    for (row, line) in (1 + usize::from(sheet.has_days)..).zip(&sheet.lines) {
        for (column, text) in &line.notes {
            let column = if *column == 0 {
                0
            } else {
                sheet.before + column - 1
            };
            notes.push((format!("{}{row}", letters(column)), text.clone()));
        }
    }
    notes
}

/// As a spreadsheet saves them: the author's line in a piece of its own.
fn notes_xml(notes: &[(String, String)]) -> String {
    let comment = |(at, text): &(String, String)| {
        format!(
            "<comment ref=\"{at}\" authorId=\"0\"><text><r><rPr><b/></rPr><t>{AUTHOR}:</t></r>\
             <r><t xml:space=\"preserve\">\n{text}</t></r></text></comment>"
        )
    };
    let comments: String = notes.iter().map(comment).collect();
    format!(
        "<comments xmlns=\"{MAIN}\"><authors><author>{AUTHOR}</author></authors>\
         <commentList>{comments}</commentList></comments>"
    )
}

fn relations(kind: &str, target: &str) -> String {
    format!(
        "<Relationships xmlns=\"{PACKAGE}\"><Relationship Id=\"rId1\" \
         Type=\"{RELATIONS}/{kind}\" Target=\"{target}\"/></Relationships>"
    )
}

/// The parts of the file, each by its name.
fn parts(sheets: &[Sheet]) -> BTreeMap<String, String> {
    let (mut listed, mut related) = (String::new(), String::new());
    let mut parts = BTreeMap::new();
    for (n, one) in (1..).zip(sheets) {
        let name = one.name;
        let _ = write!(
            listed,
            "<sheet name=\"{name}\" sheetId=\"{n}\" r:id=\"r{n}\"/>"
        );
        let _ = write!(
            related,
            "<Relationship Id=\"r{n}\" Type=\"{RELATIONS}/worksheet\" \
             Target=\"worksheets/month{n}.xml\"/>"
        );
        parts.insert(format!("xl/worksheets/month{n}.xml"), sheet(&rows_xml(one)));
        let notes = notes_of(one);
        if !notes.is_empty() {
            let target = format!("../comments{n}.xml");
            parts.insert(relations_of(n), relations("comments", &target));
            parts.insert(format!("xl/comments{n}.xml"), notes_xml(&notes));
        }
    }
    parts.insert(
        "xl/workbook.xml".into(),
        format!(
            "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\"><sheets>{listed}</sheets></workbook>"
        ),
    );
    parts.insert("xl/styles.xml".into(), original_styles());
    parts.insert(
        "xl/_rels/workbook.xml.rels".into(),
        format!("<Relationships xmlns=\"{PACKAGE}\">{related}</Relationships>"),
    );
    parts
}

fn relations_of(sheet: usize) -> String {
    format!("xl/worksheets/_rels/month{sheet}.xml.rels")
}

fn zipped(parts: &BTreeMap<String, String>) -> Vec<u8> {
    let parts: Vec<(&str, &str)> = parts.iter().map(|(n, c)| (&**n, &**c)).collect();
    with_parts(&parts)
}

fn bytes(sheets: &[Sheet]) -> Vec<u8> {
    zipped(&parts(sheets))
}

// ─── reading it ───

fn sheets_found(bytes: &[u8]) -> Result<Option<MonthSheets>, Refusal> {
    open_bytes(bytes, "xlsx", &mut Spent::default())?.month_sheets()
}

/// The headings, and what these files mean by them: what is proposed, or expenses.
pub fn answered(
    file: &SourceFile,
    year: i16,
    spent: &mut Spent,
) -> Result<(WorkbookHeadings, HeadingAnswers), Refusal> {
    let list = file.workbook_headings(year, Currency::CLP, &HeadingAnswers::new(), spent)?;
    let expenses = HeadingAnswer::Part(SheetPart::Expense);
    let answers = list.headings.iter();
    let answers = answers.map(|h| (h.key.clone(), Some(h.proposed.unwrap_or(expenses))));
    let answers = answers.collect();
    Ok((list, answers))
}

fn read_bytes(bytes: &[u8], year: i16) -> Result<Workbook, ReadError> {
    let mut spent = Spent::default();
    let file = open_bytes(bytes, "xlsx", &mut spent)?;
    read_file(&file, year, &mut spent)
}

fn read_file(file: &SourceFile, year: i16, spent: &mut Spent) -> Result<Workbook, ReadError> {
    let (_, answers) = answered(file, year, spent)?;
    let go_on = &mut |_| ControlFlow::Continue(());
    file.read_workbook(year, Currency::CLP, &answers, spent, go_on)
}

fn refused(bytes: &[u8]) -> Option<Refusal> {
    match read_bytes(bytes, YEAR) {
        Ok(_) => None,
        Err(ReadError::Refused(reason)) => Some(reason),
        Err(ReadError::Stopped) => panic!("nobody stopped it"),
    }
}

/// Month, day, label and amount.
type Row = (u8, u8, String, Option<i64>);

fn rows_of(workbook: &Workbook) -> Vec<Row> {
    let row = |r: &WorkbookRow| {
        let name = workbook.labels[r.label].name.clone();
        (r.month, r.day, name, r.amount.map(|a| a.minor))
    };
    workbook.rows.iter().map(row).collect()
}

/// Every row, all of them good.
fn good_rows(sheets: &[Sheet]) -> Vec<Row> {
    let workbook = read_bytes(&bytes(sheets), YEAR).expect("a workbook");
    for row in &workbook.rows {
        assert!(row.issues.is_empty() && row.date.is_some());
    }
    rows_of(&workbook)
}

fn row(month: u8, day: u8, label: &str, amount: i64) -> Row {
    (month, day, label.to_owned(), Some(amount))
}

/// An ordinary year, with something in three of its months.
fn ordinary<'a>() -> Vec<Sheet<'a>> {
    year(|month| {
        let (food, light): (&[_], &[_]) = match month {
            1 => (&[(2, "1500"), (31, "2500")], &[]),
            3 => (&[(5, "3000")], &[(5, "9990")]),
            12 => (&[], &[(31, "100")]),
            _ => (&[], &[]),
        };
        vec![
            heading("GASTOS FIJOS"),
            line("Luz inventada", light),
            line("", &[]),
            heading("COMIDA"),
            line("Feria ficticia", food),
        ]
    })
}

fn ordinary_rows() -> Vec<Row> {
    vec![
        row(1, 2, "Feria ficticia", -1_500),
        row(1, 31, "Feria ficticia", -2_500),
        row(3, 5, "Luz inventada", -9_990),
        row(3, 5, "Feria ficticia", -3_000),
        row(12, 31, "Luz inventada", -100),
    ]
}

// ─── criteria ───

#[test]
fn workbook_ac03_a_generated_year_gives_exactly_its_amounts() {
    let file = files::household_year(SEED);
    let found = sheets_found(&file.bytes).expect("it opens");
    assert_eq!(
        found,
        Some(MonthSheets {
            year: Some(file.year)
        })
    );
    let mut spent = Spent::default();
    let source = open_bytes(&file.bytes, "xlsx", &mut spent).unwrap();
    let (_, answers) = answered(&source, file.year, &mut spent).expect("its headings");
    let mut told = Vec::new();
    let on_row = &mut |count| {
        told.push(count);
        ControlFlow::Continue(())
    };
    let read = source.read_workbook(file.year, Currency::CLP, &answers, &mut spent, on_row);
    let read = read.expect("it reads");
    assert!(file.rows.len() >= 200);
    assert_eq!(read.rows.len(), file.rows.len());
    assert_eq!(told, (1..).take(file.rows.len()).collect::<Vec<u32>>());
    for (row, wanted) in read.rows.iter().zip(&file.rows) {
        let day = wanted.day.unsigned_abs();
        assert_eq!((row.month, row.day), (wanted.month.unsigned_abs(), day));
        let date = row.date.expect("a day of the calendar");
        let written = (date.year(), date.month(), date.day());
        let month = u32::from(row.month);
        assert_eq!(written, (file.year.into(), month, u32::from(day)));
        let amount = row.amount.expect("an amount");
        let shown = (amount.minor, amount.currency.as_str());
        assert_eq!(shown, (-wanted.amount_minor, "CLP"));
        assert_eq!(row.note, wanted.note);
        assert!(row.issues.is_empty());
        // Those that change in the year are criterion 8's.
        let label = &read.labels[row.label];
        assert!(label.name.starts_with(wanted.label), "{}", wanted.label);
        if wanted.written == wanted.label {
            let names = file.rows.iter().filter(|r| r.label == wanted.label);
            if names.into_iter().all(|r| r.written == r.label) {
                assert_eq!(label.name, wanted.label);
            }
        }
    }

    // It stops when told.
    let on_row = &mut |count| match count {
        10 => ControlFlow::Break(()),
        _ => ControlFlow::Continue(()),
    };
    let stopped = source.read_workbook(file.year, Currency::CLP, &answers, &mut spent, on_row);
    assert_eq!(stopped.err(), Some(ReadError::Stopped));
}

#[test]
fn workbook_ac04_a_month_without_its_row_of_days_takes_it_from_the_others() {
    let mut sheets = ordinary();
    assert_eq!(good_rows(&sheets), ordinary_rows());
    // March, whose lines are then one higher.
    sheets[3].has_days = false;
    assert_eq!(good_rows(&sheets), ordinary_rows());
    // It is what the others say, not a fixed place.
    for sheet in &mut sheets {
        sheet.before = 3;
    }
    assert_eq!(good_rows(&sheets), ordinary_rows());
    for sheet in &mut sheets {
        sheet.has_days = false;
    }
    assert_eq!(refused(&bytes(&sheets)), Some(Refusal::DaysUnreadable));
}

#[test]
fn workbook_ac05_the_twelve_months_are_found_by_name() {
    let of_2026 = Ok(Some(MonthSheets { year: Some(2026) }));
    let sheets = ordinary();
    assert_eq!(sheets_found(&bytes(&sheets)), of_2026);

    // In any order, case and accents, among others.
    let mut mixed: Vec<Sheet> = sheets.iter().rev().cloned().collect();
    let names = [
        "DICIEMBRE",
        "noviembre",
        " Octubre ",
        "SEPTIEMBRE",
        "Agósto",
        "julio",
        "Junio",
        "MAYO",
        "abril",
        "Marzo ",
        "FEBRERO",
        "enero",
    ];
    for (sheet, name) in mixed.iter_mut().zip(names) {
        sheet.name = name;
    }
    let other = Sheet {
        name: "Notas inventadas",
        has_days: false,
        before: 1,
        lines: vec![line("Otra cosa", &[(1, "5")])],
    };
    mixed.insert(4, other.clone());
    assert_eq!(sheets_found(&bytes(&mixed)), of_2026);
    assert_eq!(good_rows(&mixed), ordinary_rows());

    // Some of them beside a summary.
    for missing in [1, 6, 12] {
        let mut some = sheets.clone();
        some.remove(missing);
        let some = bytes(&some);
        assert_eq!(
            sheets_found(&some),
            Err(Refusal::SheetsMissing),
            "{missing}"
        );
        assert_eq!(refused(&some), Some(Refusal::SheetsMissing), "{missing}");
    }
    // Two for one month: neither can be left out without a word.
    let mut twice = sheets.clone();
    twice.push(Sheet {
        name: "enero ",
        ..sheets[1].clone()
    });
    assert_eq!(sheets_found(&bytes(&twice)), Err(Refusal::SheetsMissing));

    // Without a summary it is the months that count.
    assert_eq!(
        sheets_found(&bytes(&sheets[1..])),
        Ok(Some(MonthSheets { year: None }))
    );
    for statement in [&sheets[1..12], &sheets[..1], std::slice::from_ref(&other)] {
        assert_eq!(sheets_found(&bytes(statement)), Ok(None));
    }
    for file in accepted(FileFormat::Xlsx) {
        assert_eq!(sheets_found(&file.bytes()), Ok(None), "{}", file.name);
    }
}

#[test]
fn workbook_ac06_only_the_name_of_the_summary_says_the_year() {
    let named = |name| {
        let mut sheets = ordinary();
        sheets[0].name = name;
        // Nor does what is in it.
        sheets[0].lines = vec![
            line("RESUMEN 2019", &[(1, "2018")]),
            heading("Año 2017").note(0, "2016 secreto"),
        ];
        sheets_found(&bytes(&sheets)).map(|found| found.map(|f| f.year))
    };
    assert_eq!(named("RESUMEN 2025"), Ok(Some(Some(2025))));
    assert_eq!(named("resumen  2031 "), Ok(Some(Some(2031))));
    for name in ["Resumen", "RESUMEN 25", "RESUMEN 20255", "Portada 2025"] {
        assert_eq!(named(name), Ok(Some(None)), "{name}");
    }

    let mut sheets = ordinary();
    sheets[0].lines[0] = line("Secreto del resumen", &[(1, "777")]).note(1, "Otro secreto");
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    assert_eq!(rows_of(&read), ordinary_rows());
    assert!(read.labels.iter().all(|l| !l.name.contains("ecreto")));
    // The year asked for is the one of the dates.
    let later = read_bytes(&bytes(&sheets), 2027).unwrap();
    let years = later.rows.iter().map(|r| r.date.unwrap().year());
    assert!(years.clone().count() == 5 && years.into_iter().all(|y| y == 2027));
}

/// Its name, part and how many rows it has.
fn labels_of(sheets: &[Sheet]) -> Vec<(String, SheetPart, usize)> {
    let read = read_bytes(&bytes(sheets), YEAR).expect("a workbook");
    let count = |at| read.rows.iter().filter(|r| r.label == at).count();
    let labels = read.labels.iter().enumerate();
    let labels = labels.map(|(at, l)| (l.name.clone(), l.part.expect("a part"), count(at)));
    labels.filter(|(.., count)| *count > 0).collect()
}

#[test]
fn workbook_ac07_a_heading_is_in_capitals_with_nothing_beside_it() {
    use SheetPart::{Expense, Income, Savings};
    for (name, part) in [
        ("INGRESOS", Income),
        ("OTROS INGRESOS", Income),
        ("AHORRO", Savings),
        ("AHORROS E INVERSIONES", Savings),
        ("INVERSIÓN", Savings),
        ("GASTOS FIJOS", Expense),
        ("OCIO", Expense),
        ("CUALQUIER COSA", Expense),
    ] {
        let sheets = only(4, &[heading(name), line("Algo ficticio", &[(1, "10")])]);
        let wanted = [("Algo ficticio".to_owned(), part, 1)];
        assert_eq!(labels_of(&sheets), wanted, "{name}");
    }
    // One name in capitals with a total, and another with an amount in one month only, are rows.
    let sheets = year(|month| {
        let gym = heading("GYM FICTICIO");
        vec![
            heading("INGRESOS"),
            line("SPA FICTICIO", if month == 2 { &[(1, "10")] } else { &[] }),
            if month == 5 {
                gym.with(3, Cell::Number("20"))
            } else {
                gym
            },
            line(
                "Sueldo inventado",
                if month == 6 { &[(1, "30")] } else { &[] },
            ),
        ]
    });
    assert_eq!(
        labels_of(&sheets),
        [
            ("SPA FICTICIO".to_owned(), Income, 1),
            ("GYM FICTICIO".to_owned(), Income, 1),
            ("Sueldo inventado".to_owned(), Income, 1),
        ]
    );
}

/// The names of the labels of a year with these rows in its first months, one amount in each.
fn names(months: &[&[&str]]) -> Vec<(String, usize)> {
    let sheets = year(|month| {
        let rows = months.get(month - 1).copied().unwrap_or_default();
        let rows = rows.iter().map(|name| line(name, &[(1, "10")]));
        std::iter::once(heading("DEUDAS")).chain(rows).collect()
    });
    let labels = labels_of(&sheets).into_iter();
    labels.map(|(name, _, count)| (name, count)).collect()
}

/// DEC-565.
#[test]
fn workbook_ac08_a_name_that_changes_in_the_year_is_one_label() {
    let one = |name: &str, count| vec![(name.to_owned(), count)];
    for written in [
        [
            "Luz inventada",
            "Luz inventada (1.000 - 2.000)",
            "Luz inventada ",
        ],
        [
            "Bici ficticia ($ 9.990 c/cuota x3)",
            "Bici ficticia (pagada)",
            "Bici ficticia",
        ],
        [
            "Bici ficticia ($ 9.990) (pagada)",
            "Bici ficticia $ 9.990 (pagada)",
            "bici FICTICIA",
        ],
        [
            "Mesa imaginaria $ 12.990",
            "Mesa imaginaria $9.990",
            "Mesa imaginaria  $ 1.200.000 ",
        ],
    ] {
        let months = written.each_ref().map(std::slice::from_ref);
        let name = written[0]
            .split([' '])
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(names(&months), one(&name, 3), "{written:?}");
    }
    // Neither a remark in the middle, nor a number without its sign, nor all there is of a name.
    for whole in [
        "Curso (nivel 1) ficticio",
        "Mesa ficticia 2",
        "(ficticia)",
        "$ 9.990",
    ] {
        assert_eq!(names(&[&[whole], &[whole]]), one(whole, 2), "{whole}");
    }

    // Two rows of one month that would get the same name keep theirs, in every month.
    let pair = ["Zapatos ficticios (azules)", "Zapatos ficticios $ 9.990"];
    let both = vec![(pair[0].to_owned(), 2), (pair[1].to_owned(), 1)];
    assert_eq!(names(&[&pair[..1], &pair]), both);
    assert_eq!(names(&[&pair, &pair[..1]]), both);
    let plain = ["Zapatos ficticios", "Zapatos ficticios (azules)"];
    let both = vec![(plain[0].to_owned(), 1), (plain[1].to_owned(), 1)];
    assert_eq!(names(&[&plain]), both);
    // The others still lose their remarks.
    let others = [
        &["Luz inventada (junio)", pair[0], pair[1]][..],
        &["Luz inventada"],
    ];
    let names = names(&others);
    assert_eq!(
        (names.len(), &names[0]),
        (3, &("Luz inventada".to_owned(), 2))
    );

    // In different parts they are two labels already.
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            line("Otros ficticios (uno)", &[(1, "10")]),
            heading("COMIDA"),
            line("Otros ficticios (dos)", &[(1, "20")]),
        ],
    );
    let labels = labels_of(&sheets);
    assert!(labels.iter().all(|(name, ..)| name == "Otros ficticios") && labels.len() == 2);
}

#[test]
fn workbook_ac09_a_label_is_its_name_and_its_part() {
    use SheetPart::{Expense, Income};
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            line("Otros ficticios", &[(1, "10")]),
            heading("COMIDA"),
            line("Otros ficticios", &[(1, "20"), (2, "30")]),
            heading("OCIO"),
            line("Otros ficticios", &[(1, "40")]),
        ],
    );
    assert_eq!(
        labels_of(&sheets),
        [
            ("Otros ficticios".to_owned(), Income, 1),
            ("Otros ficticios".to_owned(), Expense, 3),
        ]
    );
}

#[test]
fn workbook_ac10_an_amount_without_a_name_takes_its_heading_s() {
    use SheetPart::{Expense, Income};
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            line("", &[(1, "10")]),
            heading("COMIDA"),
            line("Feria ficticia", &[(1, "20")]),
            line("", &[(7, "30")]),
        ],
    );
    assert_eq!(
        labels_of(&sheets),
        [
            ("INGRESOS".to_owned(), Income, 1),
            ("Feria ficticia".to_owned(), Expense, 1),
            ("COMIDA".to_owned(), Expense, 1),
        ]
    );
    assert_eq!(
        good_rows(&sheets),
        [
            row(4, 1, "INGRESOS", 10),
            row(4, 1, "Feria ficticia", -20),
            row(4, 7, "COMIDA", -30),
        ]
    );
    // There is nothing to call it by.
    let nameless = only(4, &[line("", &[(1, "10")]), heading("COMIDA")]);
    assert_eq!(refused(&bytes(&nameless)), Some(Refusal::DaysUnreadable));
}

#[test]
fn workbook_ac11_each_amount_has_its_direction_and_whole_pesos() {
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            line("Sueldo inventado", &[(1, "500"), (2, "-200")]),
            heading("COMIDA"),
            line(
                "Feria ficticia",
                &[
                    (1, "500"),
                    (2, "-200"),
                    (3, "0"),
                    (4, "1234.5"),
                    // Noise of the spreadsheet's own calculations (DEC-516).
                    (5, "1234.4999999999998"),
                    (6, "1234.49"),
                    (7, "-0.5"),
                ],
            )
            .with(8, Cell::Formula(Some("800"))),
        ],
    );
    assert_eq!(
        good_rows(&sheets),
        [
            row(4, 1, "Sueldo inventado", 500),
            row(4, 2, "Sueldo inventado", -200),
            row(4, 1, "Feria ficticia", -500),
            row(4, 2, "Feria ficticia", 200),
            row(4, 4, "Feria ficticia", -1_235),
            row(4, 5, "Feria ficticia", -1_235),
            row(4, 6, "Feria ficticia", -1_234),
            row(4, 7, "Feria ficticia", 1),
            row(4, 8, "Feria ficticia", -800),
        ]
    );
}

#[test]
fn workbook_ac12_a_bad_cell_is_a_row_that_says_why() {
    use IssueCode::{AmountUnreadable, DateUnreadable, FormulaNoResult};
    let bad = line("Feria ficticia", &[(1, "10")])
        .with(2, Cell::Text("doce mil"))
        .with(3, Cell::Formula(None))
        .with(4, Cell::Date(46_000));
    let sheets = only(4, &[heading("COMIDA"), bad]);
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    let issues = |r: &WorkbookRow| {
        let issues = r.issues.iter().map(|i| (i.code, i.field));
        issues.collect::<Vec<_>>()
    };
    let seen: Vec<_> = read.rows.iter().map(|r| (r.day, issues(r))).collect();
    let amount = |code| vec![(code, Field::Amount)];
    assert_eq!(
        seen,
        [
            (1, vec![]),
            (2, amount(AmountUnreadable)),
            (3, amount(FormulaNoResult)),
            (4, amount(AmountUnreadable)),
        ]
    );
    assert_eq!(read.rows[1].issues[0].cell.as_deref(), Some("doce mil"));
    for row in &read.rows[1..] {
        assert_eq!((row.month, row.amount), (4, None));
        assert_eq!(read.labels[row.label].name, "Feria ficticia");
        assert!(row.date.is_some());
    }

    // Days that the month doesn't have: the row keeps its month and its amount.
    let days = |month, day, year| {
        let sheets = only(
            month,
            &[heading("COMIDA"), line("Feria ficticia", &[(day, "10")])],
        );
        let read = read_bytes(&bytes(&sheets), year).unwrap();
        assert_eq!(read.rows.len(), 1);
        let row = &read.rows[0];
        assert_eq!((usize::from(row.month), u32::from(row.day)), (month, day));
        assert_eq!(row.amount.map(|a| a.minor), Some(-10));
        assert_eq!(row.date.is_some(), row.issues.is_empty());
        issues(row)
    };
    let no_such_day = vec![(DateUnreadable, Field::Date)];
    for (month, day, year, wanted) in [
        (4, 30, 2026, vec![]),
        (4, 31, 2026, no_such_day.clone()),
        (2, 28, 2026, vec![]),
        (2, 29, 2026, no_such_day.clone()),
        (2, 29, 2028, vec![]),
        (2, 30, 2028, no_such_day),
    ] {
        assert_eq!(days(month, day, year), wanted, "{day}/{month}/{year}");
    }
}

#[test]
fn workbook_ac13_each_month_has_the_total_of_its_sheet() {
    let april = |lines: &[Line]| {
        let read = read_bytes(&bytes(&only(4, lines)), YEAR).expect("a workbook");
        let sum: i64 = read
            .rows
            .iter()
            .filter_map(|r| r.amount)
            .map(|a| a.minor)
            .sum();
        (read.sheet_totals[3].map(|t| t.minor), sum)
    };
    let feria = || line("Feria ficticia", &[(1, "10"), (2, "20")]);
    let luz = || line("Luz inventada", &[(3, "5")]);
    let food = || heading("COMIDA");
    assert_eq!(april(&[food(), feria(), luz()]), (Some(-35), -35));
    // Income less the rest.
    let income = [heading("INGRESOS"), line("Sueldo inventado", &[(1, "100")])];
    let both = [&income[..], &[food(), feria()]].concat();
    assert_eq!(april(&both), (Some(70), 70));
    // One that differs.
    let wrong = || feria().with(TOTAL, Cell::Formula(Some("31")));
    assert_eq!(april(&[food(), wrong(), luz()]), (Some(-36), -35));
    // A line that says nothing counts as its own days.
    let silent = || feria().with(TOTAL, Cell::Formula(None));
    for line in [feria().without_total(), silent()] {
        assert_eq!(april(&[food(), line.clone(), luz()]), (Some(-35), -35));
        assert_eq!(april(&[food(), line]), (None, -30));
    }
    // A line without a name has its total too.
    let unnamed = line("", &[(1, "7")]).with(TOTAL, Cell::Formula(Some("8")));
    assert_eq!(april(&[food(), unnamed]), (Some(-8), -7));
    // Months with nothing add up to nothing.
    let read = read_bytes(&bytes(&only(4, &[food(), feria()])), YEAR).unwrap();
    assert_eq!(read.sheet_totals[4].map(|t| t.minor), Some(0));
}

#[test]
fn workbook_ac13_a_row_called_total_is_a_sum_of_others() {
    let with = |sum: Line| {
        let feria = line("Feria ficticia", &[(1, "10"), (2, "20")]);
        let luz = line("Luz inventada", &[(3, "5")]);
        let lines = [heading("COMIDA"), feria, sum, luz];
        read_bytes(&bytes(&only(4, &lines)), YEAR).expect("a workbook")
    };
    let told = |sum: Line| {
        let read = with(sum);
        let total = read.sheet_totals[3].map(|t| t.minor);
        (rows_of(&read).len(), read.labels.len(), total)
    };
    for name in ["Total", "TOTAL", "  totales ", "Totales"] {
        assert_eq!(
            told(line(name, &[(1, "10"), (2, "20")])),
            (3, 2, Some(-35)),
            "{name}"
        );
        // With nothing beside it, it is no heading either.
        let read = with(heading(name));
        assert_eq!(read.labels.len(), 2, "{name}");
    }
    // Any other name is a row.
    for name in ["Total feria", "Subtotal", "Total (feria)", "Total:"] {
        assert_eq!(told(line(name, &[(1, "10")])), (4, 3, Some(-45)), "{name}");
    }
}

#[test]
fn workbook_ac14_a_note_comes_with_its_amount_and_no_other() {
    let long = "ñ".repeat(MAX_NOTE + 1);
    let sheets = only(
        4,
        &[
            heading("COMIDA").note(0, "de un título"),
            line(
                "Feria ficticia",
                &[(1, "10"), (2, "20"), (3, "30"), (4, "40")],
            )
            .with(6, Cell::Text("doce mil"))
            .note(0, "del nombre")
            .note(1, "pan &amp; leche\n\nLuz: 5")
            .note(3, &long)
            .note(4, "\n  ")
            .note(5, "de una celda vacía")
            .note(6, "de una mala")
            .note(TOTAL, "del total"),
        ],
    );
    let notes = |bytes: &[u8]| {
        let read = read_bytes(bytes, YEAR).expect("a workbook");
        let notes = read.rows.iter().map(|r| (r.day, r.note.clone()));
        notes.collect::<Vec<_>>()
    };
    let wanted = [
        (1, Some("pan & leche\n\nLuz: 5".to_owned())),
        (2, None),
        (3, Some("ñ".repeat(MAX_NOTE))),
        (4, None),
        (6, Some("de una mala".to_owned())),
    ];
    assert_eq!(notes(&bytes(&sheets)), wanted);

    // Its part may be named from the root, and a note may be one text, without its author's line.
    let mut other = parts(&sheets);
    other.insert(relations_of(5), relations("comments", "/xl/comments5.xml"));
    assert_eq!(notes(&zipped(&other)), wanted);
    let plain = format!(
        "<comments xmlns=\"{MAIN}\"><authors><author>{AUTHOR}</author></authors><commentList>\
         <comment ref=\"C3\" authorId=\"0\"><text><t>Otra persona:\nsola</t></text></comment>\
         </commentList></comments>"
    );
    other.insert("xl/comments5.xml".into(), plain);
    let plain: Vec<_> = notes(&zipped(&other))
        .into_iter()
        .filter(|n| n.1.is_some())
        .collect();
    assert_eq!(plain, [(2, Some("Otra persona:\nsola".to_owned()))]);
}

/// The first `count` cells of a year whose months have the same lines, one amount in each.
fn full(count: usize) -> Vec<Sheet<'static>> {
    const DAYS: usize = 28;
    let in_month = count.div_ceil(12);
    let mut left = count;
    let mut sheets = year(|_| Vec::new());
    for sheet in &mut sheets[1..] {
        let mut here = in_month.min(left);
        left -= here;
        sheet.lines.push(heading("COMIDA"));
        while here > 0 {
            let days = here.min(DAYS);
            here -= days;
            let days: Vec<(u32, &str)> = (1..).take(days).map(|day| (day, "10")).collect();
            sheet.lines.push(line("Feria ficticia", &days));
        }
    }
    sheets
}

#[test]
fn workbook_ac15_a_hostile_workbook_is_refused_and_never_hangs() {
    let most = MAX_ROWS as usize;
    let read = read_bytes(&bytes(&full(most)), YEAR).expect("as many as fit");
    assert_eq!(read.rows.len(), most);
    let over = bytes(&full(most + 1));
    assert_eq!(refused(&over), Some(Refusal::TooManyRows));

    // Notes count wherever they are.
    let noted = |count: usize| {
        let mut sheets = ordinary();
        for at in 0..count {
            let sheet = &mut sheets[1 + at % 12];
            sheet.lines[0].notes.push((0, String::new()));
        }
        bytes(&sheets)
    };
    assert_eq!(refused(&noted(most)), None);
    assert_eq!(refused(&noted(most + 1)), Some(Refusal::TooManyRows));

    // One part of notes for every sheet counts each time.
    let shared = |notes: usize| {
        let mut parts = parts(&ordinary());
        let at = |n: usize| (format!("B{}", n + 2), "x".to_owned());
        let notes: Vec<_> = (0..notes).map(at).collect();
        parts.insert("xl/comments.xml".into(), notes_xml(&notes));
        for sheet in 2..=13 {
            parts.insert(
                relations_of(sheet),
                relations("comments", "../comments.xml"),
            );
        }
        zipped(&parts)
    };
    assert_eq!(refused(&shared(1_000)), None);
    assert_eq!(refused(&shared(2_000)), Some(Refusal::TooManyRows));

    // As long as a cell may be, and one more.
    let long = |letters: usize| {
        let mut sheets = ordinary();
        sheets[1].lines[4].notes.push((2, "x".repeat(letters)));
        bytes(&sheets)
    };
    assert_eq!(refused(&long(90_000)), None);
    assert_eq!(refused(&long(100_001)), Some(Refusal::NotATable));

    // Damaged, missing, or with what no spreadsheet writes.
    let mut sheets = ordinary();
    sheets[1].lines[4].notes.push((2, "algo".into()));
    let good = parts(&sheets);
    assert_eq!(refused(&zipped(&good)), None);
    let notes = "xl/comments2.xml";
    let with = |xml: Option<String>| {
        let mut parts = good.clone();
        match xml {
            Some(xml) => parts.insert(notes.into(), xml),
            None => parts.remove(notes),
        };
        refused(&zipped(&parts))
    };
    let xml = &good[notes];
    for bad in [
        None,
        Some(xml[..xml.len() / 2].to_owned()),
        Some(format!("<!DOCTYPE comments [<!ENTITY a \"b\">]>{xml}")),
        Some(xml.replace("algo", "&nadie;")),
        Some(xml.replace("ref=\"C6\"", "ref=\"seis\"")),
    ] {
        assert_ne!(bad.as_ref(), Some(xml));
        let what = bad.clone();
        assert_eq!(with(bad), Some(Refusal::Damaged), "{what:?}");
    }
}

/// What is small in the file must not be gone through once for each row, or as often as it says.
#[test]
fn workbook_ac15_a_long_heading_or_a_repeated_part_is_no_work() {
    let start = std::time::Instant::now();
    let long = "A".repeat(100_000);
    let spare = line("", &[(1, "10")]);
    let lines: Vec<Line> = std::iter::once(heading(&long))
        .chain(std::iter::repeat_n(spare, 19_000))
        .collect();
    let read = read_bytes(&bytes(&only(4, &lines)), YEAR).expect("a workbook");
    assert_eq!((read.rows.len(), read.labels.len()), (19_000, 1));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());

    // A sheet has one part of notes.
    let mut sheets = ordinary();
    sheets[1].lines[4].notes.push((2, "algo".into()));
    let mut parts = parts(&sheets);
    let one = parts[&relations_of(2)].clone();
    let relation = &one[one.find("<Relationship ").unwrap()..one.find("</Rel").unwrap()];
    parts.insert(relations_of(2), one.replace(relation, &relation.repeat(2)));
    assert_eq!(refused(&zipped(&parts)), Some(Refusal::Damaged));
}

#[test]
fn workbook_ac15_a_spoiled_workbook_gives_rows_or_a_reason() {
    let mut sheets = ordinary();
    sheets[1].lines[4].notes.push((2, "algo".into()));
    let good = parts(&sheets);
    let names: Vec<&String> = good.keys().collect();
    let whole = read_bytes(&zipped(&good), YEAR).unwrap();
    let (mut read, mut refused_too) = (0, 0);
    for seed in 0..600usize {
        let mut parts = good.clone();
        let name = names[seed % names.len()];
        let mut xml = good[name].clone().into_bytes();
        // Any place, in a fixed order.
        let at = seed * 7_919 % xml.len();
        match seed / names.len() % 4 {
            0 => xml.truncate(at),
            1 => xml[at] = b'9',
            2 => drop(xml.drain(at..(at + 40).min(good[name].len()))),
            _ => xml[at] = b'<',
        }
        // Every part here is ASCII but for its accents.
        let xml = String::from_utf8_lossy(&xml).into_owned();
        parts.insert(name.clone(), xml);
        match read_bytes(&zipped(&parts), YEAR) {
            Ok(found) => {
                read += 1;
                // One cut short lost something, so it must have been of no use.
                if seed / names.len() % 4 == 0 {
                    assert!(found == whole, "{name} cut at {at}");
                }
            }
            Err(ReadError::Refused(_)) => refused_too += 1,
            Err(ReadError::Stopped) => panic!("nobody stopped it: {name}"),
        }
    }
    assert!(read > 50 && refused_too > 50, "{read}, {refused_too}");
}

/// Workbooks, some of them refused, and what each says that nobody may repeat.
pub fn with_secrets() -> (Vec<Vec<u8>>, [&'static str; 7]) {
    let mut sheets = ordinary();
    let april = &mut sheets[4].lines;
    april[4] = line("Etiquetasecreta", &[(1, "48151623"), (31, "5")])
        .with(2, Cell::Text("celdasecreta"))
        .note(1, "notasecreta");
    april.push(line("Etiquetasecreta (cambiosecreto)", &[(3, "48151623")]));
    sheets[0].name = "RESUMEN resumensecreto 2026";
    let good = parts(&sheets);
    let mut damaged = good.clone();
    let notes = &good["xl/comments5.xml"];
    damaged.insert(
        "xl/comments5.xml".into(),
        notes.replace("</comment>", "</otro>"),
    );
    let mut missing = good.clone();
    missing.remove("xl/comments5.xml");
    let files = vec![
        zipped(&good),
        zipped(&damaged),
        zipped(&missing),
        bytes(&sheets[..5]),
    ];
    let words = [
        "etiquetasecreta",
        "cambiosecreto",
        "celdasecreta",
        "notasecreta",
        "resumensecreto",
        "48151623",
        "imaginaria",
    ];
    (files, words)
}

/// What the probe says on both outputs, and whether it went well.
fn probe(name: &str, bytes: &[u8], arguments: &[&str]) -> (String, bool) {
    let test = std::env::current_exe().unwrap();
    let places = test
        .ancestors()
        .map(|dir| dir.join("examples/workbook_probe"));
    let built = places.into_iter().find(|p| p.is_file());
    let built = built.expect("build it first: --example workbook_probe");
    let changed = |file: &Path| file.metadata().unwrap().modified().unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = vec![here.join("src"), here.join("examples")];
    while let Some(source) = sources.pop() {
        if source.is_dir() {
            let inside = std::fs::read_dir(source).unwrap();
            sources.extend(inside.map(|entry| entry.unwrap().path()));
        } else {
            let is_old = changed(&source) > changed(&built);
            assert!(!is_old, "build it again: --example workbook_probe");
        }
    }
    let dir = std::env::temp_dir().join(format!("mrk-workbook-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("planilla-inventada.xlsx");
    std::fs::write(&path, bytes).unwrap();
    let output = Command::new(built)
        .arg(&path)
        .args(arguments)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let said = [output.stdout, output.stderr].concat();
    (String::from_utf8(said).unwrap(), output.status.success())
}

#[test]
fn workbook_ac17_the_probe_counts_and_says_nothing() {
    let mut sheets = year(|month| {
        let mut lines = vec![
            heading("INGRESOS"),
            line("Sueldo inventado", &[]),
            heading("COMIDA"),
            line("Feria ficticia", &[]),
            line("Luz inventada", &[]).without_total(),
            line("", &[]),
        ];
        if month == 7 {
            lines.push(line("Viaje imaginario", &[(3, "40")]));
        }
        lines
    });
    sheets[2].has_days = false;
    let april = &mut sheets[4].lines;
    april[3] = line("Feria ficticia", &[(1, "10"), (31, "20")])
        .with(2, Cell::Text("doce mil"))
        .with(TOTAL, Cell::Formula(Some("31")))
        .with(40, Cell::Number("99"))
        .note(1, "secreto")
        .note(0, "secreto");
    april[5] = line("", &[(5, "7")]);
    april.push(line("Total", &[(1, "10"), (5, "7")]).note(1, "secreto"));
    let wanted = "\
        months: 12, without their row of days: 1\n\
        labels: 5, not in every month: 2\n\
        rows: 5, bad: 2, without a name: 1\n\
        notes on amounts: 1, elsewhere: 2\n\
        numbers outside the table: 1\n\
        rows without a total: 12\n\
        sums, not read: 1\n\
        labels to ask about: 0\n\
        totals: 11 of 12 match\n";
    let file = bytes(&sheets);
    assert_eq!(probe("counts", &file, &["2026"]), (wanted.to_owned(), true));

    // Nothing else can be asked of it.
    for arguments in [&[][..], &["este"], &["2026", "--show"]] {
        let (said, is_ok) = probe("usage", &file, arguments);
        assert!(
            !is_ok && said.contains("usage: workbook_probe FILE YEAR"),
            "{said}"
        );
    }
    let (said, is_ok) = probe("refused", &bytes(&sheets[..6]), &["2026"]);
    assert_eq!((said.as_str(), is_ok), ("refused: SheetsMissing\n", false));
}

// ─── what the first teardown found (tyr-verdict, iteration 1) ───

/// Its notes, each with its day.
fn notes_read(parts: &BTreeMap<String, String>) -> Result<Vec<(u8, String)>, Option<Refusal>> {
    let read = read_bytes(&zipped(parts), YEAR).map_err(|e| match e {
        ReadError::Refused(reason) => Some(reason),
        ReadError::Stopped => None,
    })?;
    let notes = read.rows.into_iter().filter_map(|r| Some((r.day, r.note?)));
    Ok(notes.collect())
}

const JANUARY: &str = "xl/worksheets/month2.xml";
const ITS_NOTES: &str = "xl/comments2.xml";
const BOOK: &str = "xl/workbook.xml";
const ITS_SHEETS: &str = "xl/_rels/workbook.xml.rels";

/// An ordinary year with "algo" on the 2nd of January.
fn noted() -> BTreeMap<String, String> {
    let mut sheets = ordinary();
    sheets[1].lines[4].notes.push((2, "algo".into()));
    parts(&sheets)
}

fn replace(parts: &mut BTreeMap<String, String>, part: &str, from: &str, to: &str) {
    let changed = parts[part].replace(from, to);
    assert_ne!(changed, parts[part], "{part} has no {from}");
    parts.insert(part.into(), changed);
}

/// F7: each target was kept with a copy of its folder's name.
#[test]
fn workbook_ac15_many_targets_from_a_long_folder_take_no_memory() {
    let folder = "f".repeat(60_000);
    let named = |more: usize| {
        let mut parts = noted();
        let sheet = parts.remove(JANUARY).unwrap();
        parts.insert(format!("xl/{folder}/worksheets/s.xml"), sheet);
        let target = format!("{folder}/worksheets/s.xml");
        replace(&mut parts, ITS_SHEETS, "worksheets/month2.xml", &target);
        let one = "<Relationship Type=\"/comments\" Target=\"/xl/comments2.xml\"/>";
        let others = "<Relationship Type=\"/comments\" Target=\"n.xml\"/>".repeat(more);
        parts.insert(
            format!("xl/{folder}/worksheets/_rels/s.xml.rels"),
            format!("<Relationships>{one}{others}</Relationships>"),
        );
        zipped(&parts)
    };
    assert_eq!(refused(&named(0)), None);
    let copied = |more| {
        let mut spent = Spent::default();
        let file = open_bytes(&named(more), "xlsx", &mut spent).unwrap();
        let read = read_file(&file, YEAR, &mut spent);
        assert_eq!(read.err(), Some(Refusal::Damaged.into()));
        spent.text_bytes
    };
    assert_eq!(copied(40_000), copied(1));

    // The same from the workbook's own folder, with targets that no sheet has.
    let mut parts = noted();
    for part in [BOOK, ITS_SHEETS] {
        let content = parts.remove(part).unwrap();
        parts.insert(part.replace("xl/", &format!("xl/{folder}/")), content);
    }
    let sheets = format!("xl/{folder}/_rels/workbook.xml.rels");
    replace(
        &mut parts,
        &sheets,
        "worksheets/month",
        "/xl/worksheets/month",
    );
    let others = |count: usize| -> String {
        let other = |n| format!("<Relationship Id=\"n{n}\" Type=\"/other\" Target=\"n.xml\"/>");
        (0..count).map(other).collect::<String>() + "</Relationships>"
    };
    let mut few = parts.clone();
    replace(&mut parts, &sheets, "</Relationships>", &others(3_000));
    replace(&mut few, &sheets, "</Relationships>", &others(1));
    let named = relations("officeDocument", &format!("xl/{folder}/workbook.xml"));
    for parts in [&mut parts, &mut few] {
        parts.insert("_rels/.rels".into(), named.clone());
    }
    assert_eq!(notes_read(&few), Ok(vec![(2, "algo".into())]));
    assert_eq!(refused(&zipped(&parts)), Some(Refusal::TooLargeUnpacked));
}

/// F8: every piece of text looked through all that was open around it.
#[test]
fn workbook_ac15_notes_nested_deep_are_read_in_one_pass() {
    let deep = |depth: usize, pieces: usize| {
        let mut parts = noted();
        let text = "&lt;".repeat(pieces);
        let note = format!("<comment ref=\"C6\"><text><t>{text}</t></text></comment>");
        let xml = "<a>".repeat(depth) + &note + &"</a>".repeat(depth);
        parts.insert(ITS_NOTES.into(), xml);
        parts
    };
    assert_eq!(notes_read(&deep(1, 3)), Ok(vec![(2, "<<<".into())]));
    let start = std::time::Instant::now();
    let read = notes_read(&deep(200_000, 90_000));
    assert_eq!(read, Ok(vec![(2, "<".repeat(MAX_NOTE))]));
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// F17: twelve months can be the same large part.
#[test]
fn workbook_ac15_each_month_gone_through_counts() {
    let mut parts = noted();
    let nothing = " ".repeat(20_000_000);
    let rows = format!("{}<row r=\"9\">{nothing}</row>", rows_xml(&ordinary()[1]));
    parts.insert(JANUARY.into(), sheet(&rows));
    assert_eq!(notes_read(&parts), Ok(vec![(2, "algo".into())]));
    for month in 3..=13 {
        replace(
            &mut parts,
            ITS_SHEETS,
            &format!("month{month}.xml"),
            "month2.xml",
        );
    }
    let start = std::time::Instant::now();
    assert_eq!(refused(&zipped(&parts)), Some(Refusal::NotATable));
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

/// F15 and F29: what this reader and the library would take for two different sheets.
#[test]
fn workbook_ac14_a_file_that_can_be_read_in_two_ways_is_damaged() {
    let damaged = Err(Some(Refusal::Damaged));
    // Two workbooks.
    let mut two = noted();
    two.insert("xl/a.xml".into(), two[BOOK].clone());
    two.insert("xl/_rels/a.xml.rels".into(), two[ITS_SHEETS].clone());
    let one = relations("officeDocument", "xl/workbook.xml");
    two.insert("_rels/.rels".into(), one.clone());
    assert_eq!(notes_read(&two), Ok(vec![(2, "algo".into())]));
    let other = format!(
        "<Relationship Id=\"a\" Type=\"{RELATIONS}/officeDocument\" Target=\"xl/a.xml\"/></Rel"
    );
    two.insert("_rels/.rels".into(), one.replace("</Rel", &other));
    assert_eq!(notes_read(&two), damaged);

    // Two sheets of one name, one of them a chart.
    let mut chart = noted();
    replace(
        &mut chart,
        BOOK,
        "</sheets>",
        "<sheet name=\"Enero\" sheetId=\"99\" r:id=\"r99\"/></sheets>",
    );
    let relation = format!(
        "<Relationship Id=\"r99\" Type=\"{RELATIONS}/chartsheet\" Target=\"chartsheets/c.xml\"/></Rel"
    );
    replace(&mut chart, ITS_SHEETS, "</Rel", &relation);
    chart.insert("xl/chartsheets/c.xml".into(), "<chartsheet/>".into());
    assert_eq!(notes_read(&chart), damaged);

    // The library takes a target as it is written, with its codes.
    for (part, from, to) in [
        (ITS_SHEETS.to_owned(), "month2.xml", "month&#50;.xml"),
        (relations_of(2), "comments2.xml", "comments&#50;.xml"),
    ] {
        let mut coded = noted();
        replace(&mut coded, &part, from, to);
        // A part really called so is not the one that a spreadsheet opens.
        for (folder, real) in [("xl/worksheets/", JANUARY), ("xl/", ITS_NOTES)] {
            let content = coded[real].clone();
            coded.insert(format!("{folder}{to}"), content);
        }
        assert_eq!(notes_read(&coded), damaged, "{to}");
    }

    // Two targets for one sheet, whether by its id or by its attribute.
    for (from, to) in [
        ("Id=\"r3\"", "Id=\"r&#50;\""),
        ("Id=\"r3\"", "Id=\"r2\""),
        (
            "Target=\"worksheets/month2.xml\"",
            "x:Target=\"worksheets/month3.xml\" Target=\"worksheets/month2.xml\"",
        ),
    ] {
        let mut ids = noted();
        replace(&mut ids, ITS_SHEETS, from, to);
        assert_eq!(notes_read(&ids), damaged, "{to}");
    }
}

/// F16: a month's notes were lost without a word.
#[test]
fn workbook_ac15_relationships_cut_short_are_damaged() {
    let damaged = Err(Some(Refusal::Damaged));
    let its_relations = relations_of(2);
    let mut cut = noted();
    cut.insert(
        its_relations.clone(),
        format!("<Relationships xmlns=\"{PACKAGE}\">"),
    );
    assert_eq!(notes_read(&cut), damaged);

    // A sheet names the drawing of its notes, by the id of a relationship.
    let mut drawn = noted();
    let drawing = "</sheetData><legacyDrawing r:id=\"rId2\"/>";
    replace(&mut drawn, JANUARY, "</sheetData>", drawing);
    let relation = "<Relationship Id=\"rId2\" Type=\"/vmlDrawing\" Target=\"d.vml\"/></Rel";
    replace(&mut drawn, &its_relations, "</Rel", relation);
    assert_eq!(notes_read(&drawn), Ok(vec![(2, "algo".into())]));
    // One of buttons has no notes.
    let buttons = format!("<Relationships xmlns=\"{PACKAGE}\">{relation}ationships>");
    drawn.insert(its_relations.clone(), buttons);
    assert_eq!(notes_read(&drawn), Ok(vec![]));
    drawn.remove(&its_relations);
    assert_eq!(notes_read(&drawn), damaged);
    // Nor what its end would have named.
    let mut cut = noted();
    cut.remove(&its_relations);
    replace(&mut cut, JANUARY, "</worksheet>", "");
    assert_eq!(notes_read(&cut), damaged);
    // And one without any drawing has none either.
    let mut plain = noted();
    plain.remove(&its_relations);
    assert_eq!(notes_read(&plain), Ok(vec![]));
}

/// Links to other sites have what no part's name has.
#[test]
fn workbook_ac14_a_month_with_a_link_keeps_its_notes() {
    let mut linked = noted();
    let link = "<Relationship Id=\"rId7\" Type=\"/hyperlink\" TargetMode=\"External\" \
                Target=\"https://example.invalid/?a=1&amp;b=2\"/></Rel";
    replace(&mut linked, &relations_of(2), "</Rel", link);
    assert_eq!(notes_read(&linked), Ok(vec![(2, "algo".into())]));
}

/// F13 and F30.
#[test]
fn workbook_ac14_a_modern_comment_says_what_its_author_wrote() {
    let mut threaded = noted();
    let notice = "[Threaded comment]\n\nYour version of Excel allows you to read this threaded \
                  comment.\n\nComment:\n    pan";
    let legacy = |text: &str| {
        format!(
            "<comments xmlns=\"{MAIN}\"><authors><author>tc={{0}}</author></authors><commentList>\
             {text}</commentList></comments>"
        )
    };
    let on = |text: &str| {
        format!("<comment ref=\"C6\" authorId=\"0\"><text><t>{text}</t></text></comment>")
    };
    threaded.insert(ITS_NOTES.into(), legacy(&on(notice)));
    let relation = "<Relationship Id=\"rId9\" \
                    Type=\"http://schemas.microsoft.com/office/2017/10/relationships/threadedComment\" \
                    Target=\"../threadedComments/threadedComment1.xml\"/></Rel";
    replace(&mut threaded, &relations_of(2), "</Rel", relation);
    threaded.insert(
        "xl/threadedComments/threadedComment1.xml".into(),
        "<ThreadedComments><threadedComment ref=\"C6\" personId=\"{1}\" id=\"{2}\"><text>pan</text>\
         </threadedComment><threadedComment ref=\"C6\" personId=\"{1}\" id=\"{3}\" parentId=\"{2}\">\
         <text>y leche</text></threadedComment></ThreadedComments>"
            .into(),
    );
    assert_eq!(notes_read(&threaded), Ok(vec![(2, "pan\ny leche".into())]));

    // A character that XML can't have is written as a code.
    let mut coded = noted();
    for (written, said) in [
        ("a_x000D_\nb", "a\nb"),
        ("a_x000D_b", "a\nb"),
        ("caf_x00E9_ _x005F_x0041_", "café _x0041_"),
        ("_x00_ _xZZZZ_ _xD800_", "_x00_ _xZZZZ_ _xD800_"),
    ] {
        coded.insert(ITS_NOTES.into(), legacy(&on(written)));
        assert_eq!(notes_read(&coded), Ok(vec![(2, said.into())]), "{written}");
    }

    // Two on one cell.
    for (first, second, said) in [
        ("uno", "dos", "uno\ndos"),
        ("uno", " ", "uno"),
        ("", "dos", "dos"),
    ] {
        coded.insert(ITS_NOTES.into(), legacy(&(on(first) + &on(second))));
        assert_eq!(
            notes_read(&coded),
            Ok(vec![(2, said.into())]),
            "{first}, {second}"
        );
    }
}

/// F12: the months have their limits, and the others are not read.
#[test]
fn workbook_ac05_other_sheets_can_have_anything() {
    let other = |name, before, lines| Sheet {
        name,
        has_days: false,
        before,
        lines,
    };
    let one = || line("Otra cosa", &[(1, "1")]);
    for other in [
        other("Ancha", 300, vec![one()]),
        other("Larga", 1, vec![one(); 21_500]),
    ] {
        for place in [0, 13] {
            let mut sheets = ordinary();
            sheets.insert(place, other.clone());
            assert_eq!(
                good_rows(&sheets),
                ordinary_rows(),
                "{} {place}",
                other.name
            );
        }
    }
    let mut wide = ordinary();
    wide[2].before = 300;
    assert_eq!(refused(&bytes(&wide)), Some(Refusal::NotATable));
}

/// F24 and F25.
#[test]
fn workbook_ac05_a_month_s_sheet_may_have_the_year_after_its_name() {
    let names = MONTHS.map(|name| format!("{name} 2026"));
    let mut sheets = ordinary();
    for (sheet, name) in sheets[1..].iter_mut().zip(&names) {
        sheet.name = name;
    }
    assert_eq!(
        sheets_found(&bytes(&sheets)),
        Ok(Some(MonthSheets { year: Some(2026) }))
    );
    assert_eq!(good_rows(&sheets), ordinary_rows());
    // Of another year, it is a second sheet of that month.
    sheets.push(Sheet {
        name: "Enero 2025",
        ..sheets[1].clone()
    });
    assert_eq!(sheets_found(&bytes(&sheets)), Err(Refusal::SheetsMissing));

    // A bank's file for one month is still a statement.
    let mut statement = ordinary()[..2].to_vec();
    statement[1].name = "Marzo 2026";
    assert_eq!(sheets_found(&bytes(&statement)), Ok(None));
}

#[test]
fn workbook_ac06_summaries_that_do_not_agree_say_no_year() {
    for (others, year) in [
        (&["Resumen deudas 2019"][..], None),
        (&["Resumen"], Some(2026)),
        (&["Resumen deudas 2026"], Some(2026)),
    ] {
        let mut sheets = ordinary();
        for name in others {
            let summary = Sheet {
                name,
                ..sheets[0].clone()
            };
            sheets.insert(0, summary);
        }
        assert_eq!(
            sheets_found(&bytes(&sheets)),
            Ok(Some(MonthSheets { year })),
            "{others:?}"
        );
    }
}

/// F27.
#[test]
fn workbook_ac17_amounts_too_large_to_add_do_not_stop_the_probe() {
    // Each says a small total, so that there is one to compare with.
    let large = |name| line(name, &[(1, "9000000000000000000")]).with(TOTAL, Cell::Number("1"));
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            large("Uno ficticio"),
            large("Dos ficticio"),
        ],
    );
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    assert_eq!(
        (read.rows.len(), read.sheet_totals[3].map(|t| t.minor)),
        (2, Some(2))
    );
    let (said, is_ok) = probe("large", &bytes(&sheets), &["2026"]);
    assert!(
        is_ok && said.ends_with("totals: 11 of 12 match\n"),
        "{said}"
    );
}

// ─── rules that no test held ───

/// F18.
#[test]
fn workbook_ac07_a_name_in_capitals_with_a_total_of_zero_is_a_row() {
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            line("SPA FICTICIO", &[]),
            line("Sueldo inventado", &[(1, "30")]),
        ],
    );
    let wanted = [("Sueldo inventado".to_owned(), SheetPart::Income, 1)];
    assert_eq!(labels_of(&sheets), wanted);
}

/// F19.
#[test]
fn workbook_ac04_each_month_has_its_own_columns() {
    let mut sheets = ordinary();
    for sheet in sheets.iter_mut().skip(2).step_by(2) {
        sheet.before = 3;
    }
    assert_eq!(good_rows(&sheets), ordinary_rows());
    // March could have the columns of either.
    sheets[3].has_days = false;
    assert_eq!(refused(&bytes(&sheets)), Some(Refusal::DaysUnreadable));

    // The total is where its title is.
    let wrong = line("Feria ficticia", &[(1, "10")]).with(TOTAL, Cell::Number("11"));
    let mut parts = parts(&only(4, &[heading("COMIDA"), wrong]));
    for sheet in 2..=13 {
        let part = format!("xl/worksheets/month{sheet}.xml");
        replace(&mut parts, &part, "r=\"AG", "r=\"AK");
    }
    let read = read_bytes(&zipped(&parts), YEAR).unwrap();
    assert_eq!(read.sheet_totals[3].map(|t| t.minor), Some(-11));
    assert_eq!(read.counts.numbers_outside, 0);
}

/// F20.
#[test]
fn workbook_ac10_a_heading_without_spare_amounts_is_no_label() {
    let read = read_bytes(&bytes(&ordinary()), YEAR).unwrap();
    let names: Vec<&str> = read.labels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Luz inventada", "Feria ficticia"]);
}

/// F21.
#[test]
fn workbook_ac11_savings_go_out_and_a_dash_is_nothing() {
    let sheets = only(
        4,
        &[
            heading("AHORRO"),
            line("Fondo ficticio", &[(1, "10")]).with(2, Cell::Text("-")),
            heading("INGRESOS"),
            line("Sueldo inventado", &[(1, "100")]),
            heading("COMIDA"),
            line("Feria ficticia", &[])
                .with(3, Cell::Text("$ 12.500"))
                .without_total(),
        ],
    );
    assert_eq!(
        good_rows(&sheets),
        [
            row(4, 1, "Fondo ficticio", -10),
            row(4, 1, "Sueldo inventado", 100),
            row(4, 3, "Feria ficticia", -12_500),
        ]
    );
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    assert_eq!(read.sheet_totals[3].map(|t| t.minor), Some(-12_410));
}

#[test]
fn workbook_ac12_a_bad_cell_says_its_side_and_what_it_had() {
    let bad = |name| line(name, &[(31, "5")]).with(2, Cell::Text("doce mil"));
    let sheets = only(
        4,
        &[
            heading("INGRESOS"),
            bad("Sueldo inventado"),
            heading("AHORRO"),
            bad("Fondo ficticio"),
        ],
    );
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    let issues = read.rows.iter().flat_map(|r| &r.issues);
    let issues: Vec<_> = issues.map(|i| (i.cell.as_deref(), i.is_charge)).collect();
    let (amount, day) = (Some("doce mil"), (Some("31"), None));
    assert_eq!(
        issues,
        [(amount, Some(false)), day, (amount, Some(true)), day]
    );
}

/// F22: with the generator's own mixed year.
#[test]
fn workbook_ac03_a_generated_year_with_every_part_keeps_each_direction() {
    let file = files::household_mixed(SEED);
    let read = read_bytes(&file.bytes, file.year).expect("a workbook");
    let wanted = file.rows.iter().map(|r| {
        let (part, amount) = match r.part {
            files::Part::Income => (SheetPart::Income, r.amount_minor),
            files::Part::Savings => (SheetPart::Savings, -r.amount_minor),
            files::Part::Expense => (SheetPart::Expense, -r.amount_minor),
        };
        let day = (r.month.unsigned_abs(), r.day.unsigned_abs());
        (day, r.label, part, Some(amount), r.note.clone())
    });
    let found = read.rows.iter().map(|r| {
        let label = &read.labels[r.label];
        let amount = r.amount.map(|a| a.minor);
        (
            (r.month, r.day),
            &*label.name,
            label.part.unwrap(),
            amount,
            r.note.clone(),
        )
    });
    assert_eq!(found.collect::<Vec<_>>(), wanted.collect::<Vec<_>>());
    assert_eq!(read.labels.len(), 5);
    let differ = (1..).zip(read.sheet_totals).filter(|(month, total)| {
        let rows = read.rows.iter().filter(|r| r.month == *month);
        let sum: i64 = rows.filter_map(|r| r.amount).map(|a| a.minor).sum();
        total.map(|t| t.minor) != Some(sum)
    });
    assert_eq!(differ.map(|(month, _)| month).collect::<Vec<u8>>(), [5]);
}

/// F39.
#[test]
fn workbook_ac03_the_template_is_a_workbook_with_no_rows() {
    let file = files::household_template(SEED);
    let year = Some(file.year);
    assert_eq!(sheets_found(&file.bytes), Ok(Some(MonthSheets { year })));
    let read = read_bytes(&file.bytes, file.year).expect("a workbook");
    assert!(read.rows.is_empty() && read.labels.len() == 20);
    assert!(
        read.sheet_totals
            .iter()
            .all(|t| t.is_some_and(|t| t.minor == 0))
    );
}

/// F33.
#[test]
fn workbook_ac17_each_count_counts_its_own() {
    let mut sheets = year(|month| {
        let mut lines = vec![
            heading("COMIDA"),
            line("Feria ficticia", &[]),
            line("", &[]).without_total(),
        ];
        if month > 6 {
            lines.push(line("Luz inventada", &[]));
        }
        lines
    });
    sheets[4].lines[2] = line("", &[(1, "10"), (2, "20")]).without_total();
    let mut parts = parts(&sheets);
    // A number above the row of days of June.
    let june = "xl/worksheets/month7.xml".to_owned();
    let mut shifted = parts[&june].clone();
    for row in (1..=4).rev() {
        let (from, to) = (
            format!("<row r=\"{row}\">"),
            format!("<row r=\"{}\">", row + 1),
        );
        shifted = shifted.replace(&from, &to);
        let sum = |row| format!("SUM(B{row}:AF{row})");
        shifted = shifted.replace(&sum(row), &sum(row + 1));
        for column in 0..=TOTAL {
            let at = |row| format!("r=\"{}{row}\"", letters(column));
            shifted = shifted.replace(&at(row), &at(row + 1));
        }
    }
    let above = "<sheetData><row r=\"1\"><c r=\"C1\"><v>2026</v></c></row>";
    parts.insert(june, shifted.replace("<sheetData>", above));
    let counts = read_bytes(&zipped(&parts), YEAR).unwrap().counts;
    let wanted = WorkbookCounts {
        without_days: 0,
        // "Luz inventada", in six months, and what has no name, in one.
        not_in_every_month: 2,
        notes_elsewhere: 0,
        numbers_outside: 1,
        without_name: 2,
        without_total: 0,
        only_total: 0,
        sums: 0,
        // What has no name has no total either, and the others do.
        unsure: 1,
    };
    assert_eq!(counts, wanted);
}

/// F37.
#[test]
fn workbook_ac08_a_remark_repeated_in_a_month_is_the_same_name() {
    let twice = ["Luz inventada (a)", "Luz inventada (a)"];
    let one = vec![("Luz inventada".to_owned(), 3)];
    assert_eq!(names(&[&twice, &["Luz inventada"]]), one);
}

/// F38.
#[test]
fn workbook_ac05_two_sheets_of_a_month_are_refused_without_a_summary() {
    let mut sheets = ordinary();
    sheets[0].name = "enero ";
    assert_eq!(sheets_found(&bytes(&sheets)), Err(Refusal::SheetsMissing));
}

/// F40.
#[test]
fn workbook_ac14_a_note_s_text_and_its_limit() {
    let with = |text: &str| {
        let mut parts = noted();
        let note = format!(
            "<comments xmlns=\"{MAIN}\"><commentList><comment ref=\"C6\"><text>{text}</text></comment>\
             </commentList></comments>"
        );
        parts.insert(ITS_NOTES.into(), note);
        notes_read(&parts)
    };
    let said = with("<r><t>uno&#10;d&#xF3;s</t></r><rPh sb=\"0\" eb=\"1\"><t>no</t></rPh>");
    assert_eq!(said, Ok(vec![(2, "uno\ndós".into())]));
    let written = with("<t>uno <![CDATA[& <dos>]]></t>");
    assert_eq!(written, Ok(vec![(2, "uno & <dos>".into())]));
    let long = |letters| with(&format!("<t>{}</t>", "ñ".repeat(letters)));
    assert_eq!(long(100_000), Ok(vec![(2, "ñ".repeat(2_000))]));
    assert_eq!(long(100_001), Err(Some(Refusal::NotATable)));
    // Two on one cell are cut together.
    let one = |letter: &str| format!("<t>{}</t>", letter.repeat(1_500));
    let two = with(&(one("a") + "</text></comment><comment ref=\"C6\"><text>" + &one("b")));
    let cut = format!("{}\n{}", "a".repeat(1_500), "b".repeat(499));
    assert_eq!(two, Ok(vec![(2, cut)]));
}

// ─── what a sheet doesn't make clear (DEC-571) ───

/// The labels that have rows: name, part and whether the user must say what they are.
fn told(sheets: &[Sheet]) -> Vec<(String, SheetPart, bool)> {
    told_of(&bytes(sheets))
}

fn told_of(bytes: &[u8]) -> Vec<(String, SheetPart, bool)> {
    let read = read_bytes(bytes, YEAR).expect("a workbook");
    let has_rows = |at: &usize| read.rows.iter().any(|r| r.label == *at);
    let labels = (0..read.labels.len()).filter(has_rows);
    let labels: Vec<_> = labels
        .map(|at| &read.labels[at])
        .map(|l| (l.name.clone(), l.part.expect("a part"), l.is_unsure))
        .collect();
    let unsure = labels.iter().filter(|l| l.2).count();
    assert_eq!(read.counts.unsure as usize, unsure);
    labels
}

fn sure(name: &str, part: SheetPart) -> (String, SheetPart, bool) {
    (name.to_owned(), part, false)
}

fn unsure(name: &str, part: SheetPart) -> (String, SheetPart, bool) {
    (name.to_owned(), part, true)
}

/// A row of days up to `last`, with its total right after or where the others have it.
fn days_line(name: &'static str, last: u32, is_total_after: bool) -> Line<'static> {
    let day = |day: u32| -> &'static str { Box::leak(day.to_string().into_boxed_str()) };
    let mut line = heading(name);
    for n in 1..=last {
        line = line.with(n, Cell::Number(day(n)));
    }
    let total = if is_total_after { last + 1 } else { TOTAL };
    line.with(total, Cell::Text("TOTAL"))
}

/// F1.
#[test]
fn workbook_ac04_a_row_of_days_ends_with_its_month() {
    for (month, last) in [(2, 28), (2, 29), (4, 30)] {
        for name in ["", "Concepto", "FEBRERO"] {
            for is_total_after in [false, true] {
                let mut sheets = only(
                    month,
                    &[
                        heading("COMIDA"),
                        line("Feria ficticia", &[(1, "10"), (28, "20")]),
                    ],
                );
                let short = &mut sheets[month];
                short.has_days = false;
                if is_total_after {
                    let total = short.lines[1].cells.remove(&TOTAL).unwrap();
                    short.lines[1].cells.insert(last + 1, total);
                }
                short.lines.insert(0, days_line(name, last, is_total_after));
                let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
                let at = u8::try_from(month).unwrap();
                let wanted = [
                    row(at, 1, "Feria ficticia", -10),
                    row(at, 28, "Feria ficticia", -20),
                ];
                assert_eq!(rows_of(&read), wanted, "{last} {name}");
                assert_eq!(read.sheet_totals[month - 1].map(|t| t.minor), Some(-30));
                assert_eq!((read.counts.without_days, read.counts.unsure), (0, 0));
            }
        }
    }
    // A month without it takes the longest one of the others.
    let mut sheets = ordinary();
    sheets[2].has_days = false;
    sheets[2].lines.insert(0, days_line("", 28, false));
    sheets[1].has_days = false;
    assert_eq!(good_rows(&sheets), ordinary_rows());
}

/// F14: as numbers, as 01 or as dates of the month; nothing else can be taken for amounts.
#[test]
fn workbook_ac04_a_row_of_days_is_understood_or_refused() {
    use SheetPart::Expense;
    let with = |days: &dyn Fn(u32) -> Cell<'static>| {
        let feria = line("Feria ficticia", &[(1, "10"), (31, "20")]);
        let mut sheets = only(1, &[heading("COMIDA"), feria]);
        let mut line = heading("Concepto").with(TOTAL, Cell::Text("TOTAL"));
        for day in 1..=31 {
            line = line.with(day, days(day));
        }
        sheets[1].has_days = false;
        sheets[1].lines.insert(0, line);
        bytes(&sheets)
    };
    let text = |text: String| Cell::Text(Box::leak(text.into_boxed_str()));
    // The 1st of January of 2026 is 46,023.
    for days in [
        &(|day| text(format!("{day:02}"))) as &dyn Fn(u32) -> Cell<'static>,
        &|day| Cell::Date(46_022 + day),
    ] {
        assert_eq!(told_of(&with(days)), [sure("Feria ficticia", Expense)]);
    }
    for days in [
        &(|day| text(format!("Lun {day}"))) as &dyn Fn(u32) -> Cell<'static>,
        // Of March.
        &|day| Cell::Date(46_081 + day),
        // One of them is not a day.
        &|day| {
            text(if day == 29 {
                "2 9".into()
            } else {
                day.to_string()
            })
        },
        &|day| {
            text(if day == 15 {
                "x".into()
            } else {
                day.to_string()
            })
        },
    ] {
        assert_eq!(refused(&with(days)), Some(Refusal::DaysUnreadable));
    }
}

/// F2.
#[test]
fn workbook_ac07_a_heading_can_be_on_the_row_of_days_or_above() {
    use SheetPart::{Expense, Income};
    let file = |lines: &[Line<'static>]| {
        let mut sheets = year(|month| {
            let amounts: &[_] = if month == 4 { &[(1, "100")] } else { &[] };
            let mut all = lines.to_vec();
            all.push(line("Sueldo inventado", amounts));
            all.push(heading("GASTOS"));
            all.push(line("Luz inventada", amounts));
            all
        });
        for sheet in &mut sheets[1..] {
            sheet.has_days = false;
        }
        told(&sheets)
    };
    let days = |name| days_line(name, 31, false);
    let luz = || sure("Luz inventada", Expense);
    let income = [sure("Sueldo inventado", Income), luz()];
    assert_eq!(file(&[days("INGRESOS")]), income);
    assert_eq!(file(&[days("Ingresos")]), income);
    assert_eq!(file(&[heading("INGRESOS"), days("")]), income);
    assert_eq!(file(&[heading("Ingresos"), days("Concepto")]), income);
    // A title is no heading, so nothing says what is under it.
    for title in [
        "CONCEPTO",
        "GASTOS ENERO",
        "PLANILLA DE GASTOS",
        "INGRESOS Y GASTOS 2026",
    ] {
        let wanted = [unsure("Sueldo inventado", Expense), luz()];
        assert_eq!(file(&[heading(title), days("")]), wanted, "{title}");
        assert_eq!(file(&[days(title)]), wanted, "{title}");
    }
}

/// F3.
#[test]
fn workbook_ac07_a_second_row_of_days_is_a_heading() {
    use SheetPart::{Expense, Income};
    let with = |second: Line<'static>| {
        let lines = [
            heading("INGRESOS"),
            line("Sueldo inventado", &[(1, "100")]),
            second,
            line("Luz inventada", &[(2, "20")]),
        ];
        let mut sheets = only(4, &lines);
        for sheet in &mut sheets[1..] {
            sheet.lines[2] = lines[2].clone();
        }
        bytes(&sheets)
    };
    for name in ["GASTOS", "Gastos", "Gastos de comida"] {
        let file = with(days_line(name, 31, false));
        let wanted = [
            sure("Sueldo inventado", Income),
            sure("Luz inventada", Expense),
        ];
        assert_eq!(told_of(&file), wanted, "{name}");
        assert_eq!(read_bytes(&file, YEAR).unwrap().rows.len(), 2);
    }
    let mut elsewhere = heading("GASTOS");
    for (column, cell) in days_line("", 28, false).cells {
        elsewhere = elsewhere.with(column + 2, cell);
    }
    assert_eq!(refused(&with(elsewhere)), Some(Refusal::DaysUnreadable));
}

/// F4.
#[test]
fn workbook_ac07_something_beside_a_heading_never_turns_its_rows_around() {
    use SheetPart::{Expense, Income};
    let with = |beside: &dyn Fn(usize) -> Line<'static>| {
        let sheets = year(|month| {
            let (light, water): (&[_], &[_]) = match month {
                4 => (&[(1, "10"), (2, "20")], &[(1, "30")]),
                _ => (&[], &[]),
            };
            vec![
                heading("INGRESOS"),
                line("Sueldo inventado", &[(1, "100")]),
                beside(month),
                line("Luz inventada", light),
                line("Agua imaginaria", water),
            ]
        });
        let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
        let april = read.sheet_totals[3].map(|t| t.minor);
        (told(&sheets), read.rows.len(), april, read.counts.sums)
    };
    let labels = [
        sure("Sueldo inventado", Income),
        sure("Luz inventada", Expense),
        sure("Agua imaginaria", Expense),
    ];
    let good = |sums| (labels.to_vec(), 15, Some(40), sums);
    // A stray 0 or dash in one month.
    for stray in ["0", "-"] {
        let one = |month| match month {
            7 => heading("GASTOS").with(3, Cell::Text(stray)),
            _ => heading("GASTOS"),
        };
        assert_eq!(with(&one), good(0), "{stray}");
    }
    // Its own subtotal, by its amount and by its formulas, with a sum for each day too.
    let amount = |month| match month {
        4 => heading("GASTOS").with(TOTAL, Cell::Number("60")),
        _ => heading("GASTOS"),
    };
    assert_eq!(with(&amount), good(1));
    let formulas = |_| {
        heading("GASTOS")
            .with(1, Cell::Of("SUM(B5:B6)", "40"))
            .with(2, Cell::Of("SUM(C5:C6)", "20"))
            .with(TOTAL, Cell::Of("SUM(AG5:AG6)", "60"))
    };
    assert_eq!(with(&formulas), good(12));

    // An amount of its own: is it a row or a heading?
    let own = |month| match month {
        7 => line("COMIDA", &[(3, "500")]),
        _ => heading("COMIDA"),
    };
    let (told, rows, ..) = with(&own);
    let wanted = [
        sure("Sueldo inventado", Income),
        unsure("Luz inventada", Income),
        unsure("Agua imaginaria", Income),
        unsure("COMIDA", Income),
    ];
    let sorted = |mut labels: Vec<(String, SheetPart, bool)>| {
        labels.sort_by(|a, b| a.0.cmp(&b.0));
        labels
    };
    assert_eq!((sorted(told), rows), (sorted(wanted.to_vec()), 16));
    // One that says its part, with amounts all year, could be either too.
    let (told, ..) = with(&|_| line("GASTOS", &[(3, "500")]));
    let asked = told.iter().filter(|l| l.2).count();
    assert_eq!((asked, &told[0]), (3, &labels[0]));
}

/// F5.
#[test]
fn workbook_ac13_a_row_without_a_total_among_others_is_unsure() {
    use SheetPart::Expense;
    let food = [heading("COMIDA"), line("Feria ficticia", &[(1, "10")])];
    let below = line("Pan inventado", &[(1, "7000")]).without_total();
    let sheets = only(4, &[&food[..], std::slice::from_ref(&below)].concat());
    let wanted = [
        sure("Feria ficticia", Expense),
        unsure("Pan inventado", Expense),
    ];
    assert_eq!(told(&sheets), wanted);
    // Without any total, there is nothing to miss.
    let none = [food[0].clone(), food[1].clone().without_total(), below];
    let wanted = [
        sure("Feria ficticia", Expense),
        sure("Pan inventado", Expense),
    ];
    assert_eq!(told(&only(4, &none)), wanted);

    let file = files::household_year(SEED);
    let labels = told_of(&file.bytes);
    let asked = labels.iter().filter(|l| l.2).map(|l| &*l.0);
    assert_eq!(asked.collect::<Vec<_>>(), ["Peajes imaginarios"]);
}

/// F6.
#[test]
fn workbook_ac13_a_line_that_adds_others_up_is_not_read_twice() {
    use SheetPart::Expense;
    let with = |last: Line<'static>| {
        let feria = line("Feria ficticia", &[(1, "10"), (2, "20")]);
        let luz = line("Luz inventada", &[(1, "5")]);
        let is_formula = last.cells.values().all(|cell| matches!(cell, Cell::Of(..)));
        let mut sheets = only(4, &[heading("COMIDA"), feria, luz, last.clone()]);
        // A sheet has the same formulas all year.
        for sheet in sheets.iter_mut().skip(1).filter(|_| is_formula) {
            sheet.lines[3] = last.clone();
        }
        let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
        let total = read.sheet_totals[3].map(|t| t.minor);
        (told(&sheets), read.rows.len(), total, read.counts.sums)
    };
    let labels = [
        sure("Feria ficticia", Expense),
        sure("Luz inventada", Expense),
    ];
    for name in ["", "Total comida", "SUBTOTAL", "Suma del mes"] {
        let by_formula = heading(name)
            .with(1, Cell::Of("SUM(B3:B4)", "15"))
            .with(2, Cell::Of("C3+C4", "20"))
            .with(TOTAL, Cell::Of("SUM(B5:AF5)", "35"));
        assert_eq!(
            with(by_formula),
            (labels.to_vec(), 3, Some(-35), 12),
            "{name}"
        );
    }
    // The same amounts alone don't prove it, nor do formulas in some of its cells or that subtract.
    let by_amount = line("Gasto diario", &[(1, "15"), (2, "20")]);
    let some = line("Gasto diario", &[(2, "7")]).with(1, Cell::Of("SUM(B3:B4)", "15"));
    let less = line("Gasto diario", &[]).with(1, Cell::Of("B3-B4", "5"));
    for (line, rows) in [(by_amount, 5), (some, 5), (less, 4)] {
        let (told, count, ..) = with(line);
        let wanted = [&labels[..], &[unsure("Gasto diario", Expense)]].concat();
        assert_eq!((told, count), (wanted, rows));
    }
    // Of the whole sheet, whatever its headings.
    let sheets = only(
        4,
        &[
            heading("COMIDA"),
            line("Feria ficticia", &[(1, "10"), (2, "20")]),
            heading("OCIO"),
            line("Cine imaginario", &[(1, "5")]),
            line("Todo lo gastado", &[(1, "15"), (2, "20")]),
        ],
    );
    let asked = told(&sheets).into_iter().filter(|l| l.2);
    assert_eq!(asked.map(|l| l.0).collect::<Vec<_>>(), ["Todo lo gastado"]);
    // Two days the same as the only row above are marked too.
    let twice = line("Gasto diario", &[(1, "10"), (2, "20")]);
    let feria = line("Feria ficticia", &[(1, "10"), (2, "20")]);
    let wanted = [
        sure("Feria ficticia", Expense),
        unsure("Gasto diario", Expense),
    ];
    assert_eq!(told(&only(4, &[heading("COMIDA"), feria, twice])), wanted);
    // One amount like the one above is no sum, and neither is another price.
    for other in [
        line("Gasto diario", &[(2, "20")]),
        line("Gasto diario", &[(1, "14"), (2, "20")]),
    ] {
        let (told, ..) = with(other);
        assert!(told.iter().all(|label| !label.2), "{told:?}");
    }
    // The same amounts below a name in capitals.
    let names = ["GASTOS", "FERIAS", "Feria ficticia", "Luz inventada"];
    let amounts: [&[_]; 4] = [
        &[],
        &[(1, "15"), (2, "20")],
        &[(1, "10"), (2, "20")],
        &[(1, "5")],
    ];
    let mut lines = vec![heading(names[0])];
    lines.extend((1..4).map(|n| line(names[n], amounts[n])));
    let asked = told(&only(4, &lines)).into_iter().filter(|l| l.2);
    assert_eq!(asked.map(|l| l.0).collect::<Vec<_>>(), ["FERIAS"]);
}

/// F9: a row in capitals that nobody used looks like a heading.
#[test]
fn workbook_ac07_a_name_in_capitals_that_may_be_a_row_leaves_the_next_unsure() {
    use SheetPart::{Expense, Income, Savings};
    let with = |first: &'static str, last: &'static str| {
        told(&only(
            4,
            &[
                heading(first),
                line("SUELDO", &[(1, "100")]),
                heading("BONO"),
                line("ARRIENDO", &[(1, "300")]),
                heading(last),
                line("LUZ", &[(1, "20")]),
            ],
        ))
    };
    let luz = || sure("LUZ", Expense);
    let wanted = [sure("SUELDO", Income), unsure("ARRIENDO", Expense), luz()];
    assert_eq!(with("INGRESOS", "GASTOS"), wanted);
    // Out of income, one in capitals begins expenses (DEC-574, F101).
    let wanted = [sure("SUELDO", Savings), sure("ARRIENDO", Expense), luz()];
    assert_eq!(with("AHORRO", "GASTOS"), wanted);
    let wanted = [sure("SUELDO", Expense), sure("ARRIENDO", Expense), luz()];
    assert_eq!(with("GASTOS", "COMIDA"), wanted);
}

/// F10.
#[test]
fn workbook_ac08_two_texts_before_the_days_are_one_unsure_name() {
    use SheetPart::Expense;
    let with = |first: Cell<'static>| {
        let sheets = only(
            4,
            &[
                heading("COMIDA"),
                line("", &[(1, "10")]).with(1, Cell::Number("10")),
                line("Feria ficticia", &[(1, "20")]),
            ],
        );
        let mut parts = parts(&sheets);
        // The names go to the second column, beside `first`.
        for sheet in 2..=13 {
            let part = format!("xl/worksheets/month{sheet}.xml");
            let mut xml = parts[&part].clone();
            for column in (0..=TOTAL).rev() {
                let (from, to) = (letters(column), letters(column + 1));
                for row in 1..=4 {
                    xml = xml.replace(&format!("r=\"{from}{row}\""), &format!("r=\"{to}{row}\""));
                }
            }
            let cell = match first {
                Cell::Text(text) => text_cell("A3", text),
                Cell::Number(number) => format!("<c r=\"A3\"><v>{number}</v></c>"),
                _ => unreachable!(),
            };
            let row = "<row r=\"3\">";
            parts.insert(part, xml.replace(row, &format!("{row}{cell}")));
        }
        zipped(&parts)
    };
    // Beside a line without a name, one text is its name and a number is none.
    let wanted = [sure("Fijo", Expense), sure("Feria ficticia", Expense)];
    assert_eq!(told_of(&with(Cell::Text("Fijo"))), wanted);
    let numbered = with(Cell::Number("50000"));
    let wanted = [sure("COMIDA", Expense), sure("Feria ficticia", Expense)];
    assert_eq!(told_of(&numbered), wanted);
    let counts = read_bytes(&numbered, YEAR).unwrap().counts;
    assert_eq!((counts.numbers_outside, counts.without_name), (12, 1));

    // Two texts, the first of which may be the heading of a block.
    let file = |first: &str| {
        let sheets = only(
            4,
            &[
                heading("GASTOS"),
                line("Sueldo inventado", &[(1, "100")]),
                line("Bono imaginario", &[(1, "50")]),
            ],
        );
        let mut parts = parts(&sheets);
        for sheet in 2..=13 {
            let part = format!("xl/worksheets/month{sheet}.xml");
            let mut xml = parts[&part].clone();
            for column in (0..=TOTAL).rev() {
                let (from, to) = (letters(column), letters(column + 1));
                for row in 1..=4 {
                    xml = xml.replace(&format!("r=\"{from}{row}\""), &format!("r=\"{to}{row}\""));
                }
            }
            let row = "<row r=\"3\">";
            let cell = text_cell("A3", first);
            parts.insert(part, xml.replace(row, &format!("{row}{cell}")));
        }
        told_of(&zipped(&parts))
    };
    let both = |first| unsure(&format!("{first} Sueldo inventado"), Expense);
    let wanted = [both("Fijo"), sure("Bono imaginario", Expense)];
    assert_eq!(file("Fijo"), wanted);
    let wanted = [both("INGRESOS"), unsure("Bono imaginario", Expense)];
    assert_eq!(file("INGRESOS"), wanted);
}

/// F11.
#[test]
fn workbook_ac07_a_known_heading_needs_no_capitals() {
    use SheetPart::{Expense, Income};
    let rows = |income, expenses| {
        [
            heading(income),
            line("Sueldo inventado", &[(1, "100")]),
            heading(expenses),
            line("Luz inventada", &[(1, "20")]),
        ]
    };
    let wanted = [
        sure("Sueldo inventado", Income),
        sure("Luz inventada", Expense),
    ];
    for (income, expenses) in [
        ("Ingresos", "Gastos"),
        ("Ingresos (líquidos)", "Gastos (todos)"),
        ("INGRESOS (líquidos)", "GASTOS FIJOS"),
    ] {
        assert_eq!(told(&only(4, &rows(income, expenses))), wanted, "{income}");
    }
    // One that says more could be a row that nobody used (DEC-573).
    for expenses in ["Egresos del mes", "Gastos fijos"] {
        let asked = [
            sure("Sueldo inventado", Income),
            unsure("Luz inventada", Expense),
        ];
        assert_eq!(told(&only(4, &rows("Ingresos", expenses))), asked);
    }
    // Among headings in capitals it could be a row that nobody used.
    let mixed = told(&only(4, &rows("INGRESOS", "Gastos comunes")));
    let asked = [
        sure("Sueldo inventado", Income),
        unsure("Luz inventada", Expense),
    ];
    assert_eq!(mixed, asked);
    // One with a total is a row.
    let mut lines = rows("INGRESOS", "Otros ingresos");
    lines[2] = line("Otros ingresos", &[]);
    let wanted = [
        sure("Sueldo inventado", Income),
        sure("Luz inventada", Income),
    ];
    assert_eq!(told(&only(4, &lines)), wanted);
    // Without headings, nothing says what a row is.
    let none = [
        line("Sueldo inventado", &[(1, "100")]),
        line("Luz inventada", &[(1, "20")]),
    ];
    let asked = [
        unsure("Sueldo inventado", Expense),
        unsure("Luz inventada", Expense),
    ];
    assert_eq!(told(&only(4, &none)), asked);
}

/// F26.
#[test]
fn workbook_ac07_a_tax_on_income_is_an_expense() {
    for name in [
        "IMPUESTO A LOS INGRESOS",
        "IMPUESTOS A LOS INGRESOS",
        "GASTOS DE INVERSIÓN",
    ] {
        let sheets = only(4, &[heading(name), line("Algo ficticio", &[(1, "10")])]);
        assert_eq!(
            told(&sheets),
            [sure("Algo ficticio", SheetPart::Expense)],
            "{name}"
        );
    }
}

/// F49: one part can be the notes of every month, and of both kinds.
#[test]
fn workbook_ac15_a_part_of_notes_counts_each_time_it_is_gone_through() {
    let mut parts = noted();
    let (both, part) = ("/xl/worksheets/c.xml", "xl/worksheets/c.xml");
    for month in 2..=13 {
        let one = |kind: &str| format!("<Relationship Type=\"/{kind}\" Target=\"{both}\"/>");
        let named = one("comments") + &one("threadedComment");
        parts.insert(
            relations_of(month),
            format!("<Relationships>{named}</Relationships>"),
        );
    }
    let mut searched = |tags: usize| {
        let notes = format!("<comments>{}</comments>", "<a/>".repeat(tags));
        parts.insert(part.into(), notes);
        let mut spent = Spent::default();
        let file = open_bytes(&zipped(&parts), "xlsx", &mut spent).unwrap();
        let read = read_file(&file, YEAR, &mut spent);
        assert!(read.is_ok());
        spent.searched_bytes
    };
    // Four bytes more for each tag: twice for each month, and once when it is opened as the largest.
    let more = searched(20_000) - searched(10_000);
    assert!(more >= 24 * 40_000, "{more}");
}

/// F58: the library takes a part's name as it is written, and this reader makes it plain.
#[test]
fn workbook_ac15_a_part_that_has_two_names_is_damaged() {
    let to = |target: &str| {
        let mut parts = noted();
        let real = parts[JANUARY].clone();
        parts.insert(format!("xl/{target}"), real);
        let target = format!("\"{target}\"");
        replace(&mut parts, ITS_SHEETS, "\"worksheets/month2.xml\"", &target);
        notes_read(&parts)
    };
    let good = Ok(vec![(2, "algo".into())]);
    assert_eq!(notes_read(&noted()), good);
    for target in [
        "./worksheets/month2.xml",
        "worksheets//month2.xml",
        "worksheets/./month2.xml",
        "../xl/worksheets/month2.xml",
        "worksheets\\.\\month2.xml",
    ] {
        assert_eq!(to(target), Err(Some(Refusal::Damaged)), "{target}");
    }
    // One that no sheet has can be anywhere.
    let mut other = noted();
    let link = "<Relationship Id=\"x\" Type=\"/customXml\" Target=\"../customXml/i.xml\"/></Rel";
    replace(&mut other, ITS_SHEETS, "</Rel", link);
    replace(
        &mut other,
        ITS_SHEETS,
        "\"worksheets/month2.xml\"",
        "\"/xl/worksheets/month2.xml\"",
    );
    assert_eq!(notes_read(&other), good);

    // The workbook's own name: the library looks for its relationships somewhere else.
    let mut root = noted();
    replace(
        &mut root,
        ITS_SHEETS,
        "\"worksheets/month",
        "\"/xl/worksheets/month",
    );
    root.insert(
        "_rels/xl/workbook.xml.rels".into(),
        root[ITS_SHEETS].clone(),
    );
    root.insert(
        "_rels/.rels".into(),
        relations("officeDocument", "xl/workbook.xml"),
    );
    assert_eq!(notes_read(&root), good);
    root.insert(
        "_rels/.rels".into(),
        relations("officeDocument", "xl\\workbook.xml"),
    );
    assert_eq!(notes_read(&root), Err(Some(Refusal::Damaged)));
}

/// F50: a folder of slashes is no folder, but each relationship went through all of it.
#[test]
fn workbook_ac15_a_folder_of_slashes_is_damaged() {
    let slashes = "/".repeat(60_000);
    let mut parts = noted();
    let sheets = parts[ITS_SHEETS].replace("\"worksheets/", "\"/xl/worksheets/");
    let book = parts[BOOK].clone();
    parts.insert(
        "_rels/.rels".into(),
        relations("officeDocument", &format!("/{slashes}w.xml")),
    );
    for folder in ["", &slashes] {
        parts.insert(format!("{folder}w.xml"), book.clone());
        parts.insert(format!("{folder}_rels/w.xml.rels"), sheets.clone());
    }
    assert_eq!(notes_read(&parts), Err(Some(Refusal::Damaged)));
}

/// F59.
#[test]
fn workbook_ac15_a_formula_counts_as_text() {
    let with = |length: usize| {
        let formula = "B1+".repeat(length / 3 - 1) + "B1 ";
        let sum = heading("Suma del mes").with(1, Cell::Of(&formula, "10"));
        let mut sheets = only(
            4,
            &[heading("COMIDA"), line("Feria ficticia", &[(1, "10")])],
        );
        sheets[4].lines.push(sum);
        let mut spent = Spent::default();
        let file = open_bytes(&bytes(&sheets), "xlsx", &mut spent).unwrap();
        let before = spent.text_bytes;
        let read = read_file(&file, YEAR, &mut spent);
        (read.map(|read| rows_of(&read)), spent.text_bytes - before)
    };
    let (short, long) = (with(300), with(90_000));
    let wanted = [row(4, 1, "Feria ficticia", -10)];
    assert_eq!(short.0.as_deref(), Ok(&wanted[..]));
    assert_eq!(long.0.as_deref(), Ok(&wanted[..]));
    assert_eq!(long.1 - short.1, 89_700);
    assert_eq!(with(100_002).0, Err(Refusal::NotATable.into()));
}

/// F60: a name is made a key many times.
#[test]
fn workbook_ac15_the_names_have_a_limit() {
    let long = |letters: usize, names: usize| {
        let name = |n| &*Box::leak(format!("{}{n}", "a".repeat(letters)).into_boxed_str());
        let names: Vec<&'static str> = (0..names).map(name).collect();
        let lines = names
            .iter()
            .map(|name| line(name, &[(1, "10")]).without_total());
        bytes(&year(|_| lines.clone().collect()))
    };
    // As many letters as may be, in long names and in ordinary ones.
    assert_eq!(refused(&long(80_000, 2)), None);
    assert_eq!(refused(&long(100, 1_600)), None);
    assert_eq!(refused(&long(99_990, 2)), Some(Refusal::NotATable));
    assert_eq!(refused(&long(99_990, 70)), Some(Refusal::NotATable));
}

/// F91 and F79.
#[test]
fn workbook_ac13_a_cell_written_twice_keeps_its_last_formula() {
    let amounts = [(1, "10"), (2, "20")];
    let sheets = only(
        4,
        &[
            heading("COMIDA"),
            line("Feria ficticia", &amounts),
            line("Otra", &[(1, "99")]),
        ],
    );
    let april = "xl/worksheets/month5.xml";
    let typed = "<c r=\"B4\"><v>99</v></c>";
    let formula = "<c r=\"B4\"><f>SUM(B3:B3)</f><v>10</v></c>";
    let with = |cells: &str| {
        let mut parts = parts(&sheets);
        replace(&mut parts, april, typed, cells);
        told_of(&zipped(&parts))
    };
    let (feria, otra) = (
        sure("Feria ficticia", SheetPart::Expense),
        sure("Otra", SheetPart::Expense),
    );
    assert_eq!(
        with(&(formula.to_owned() + typed)),
        [feria.clone(), otra.clone()]
    );
    assert_eq!(
        with(&(typed.to_owned() + formula)),
        std::slice::from_ref(&feria)
    );
    // A blank result is no cell, so it changes nothing.
    let blank = "<c r=\"B4\" t=\"str\"><f>SUM(B3:B3)</f><v> </v></c>";
    assert_eq!(with(&(typed.to_owned() + blank)), [feria, otra]);
}

/// F78: the library copies the workbook's folder for each sheet.
#[test]
fn workbook_ac15_many_sheets_in_a_long_folder_are_too_many() {
    let folder = "f".repeat(60_000);
    let with = |more: usize| {
        let mut parts = noted();
        let another = |n| format!("<sheet name=\"Hoja {n}\" sheetId=\"{n}\" r:id=\"r1\"/>");
        let others: String = (100..100 + more).map(another).collect();
        replace(&mut parts, BOOK, "</sheets>", &(others + "</sheets>"));
        replace(&mut parts, ITS_SHEETS, "worksheets/", "/xl/worksheets/");
        for part in [BOOK, ITS_SHEETS] {
            let content = parts.remove(part).unwrap();
            parts.insert(part.replace("xl/", &format!("xl/{folder}/")), content);
        }
        let named = relations("officeDocument", &format!("xl/{folder}/workbook.xml"));
        parts.insert("_rels/.rels".into(), named);
        notes_read(&parts)
    };
    assert_eq!(with(10), Ok(vec![(2, "algo".into())]));
    assert_eq!(with(3_600), Err(Some(Refusal::NotATable)));
}

/// The names of the unsure labels.
fn asked(sheets: &[Sheet]) -> Vec<String> {
    let unsure = told(sheets).into_iter().filter(|label| label.2);
    unsure.map(|label| label.0).collect()
}

/// F63.
#[test]
fn workbook_ac13_a_typed_sum_of_one_section_is_unsure() {
    let sheets = only(
        4,
        &[
            heading("COMIDA"),
            line("Feria ficticia", &[(1, "10"), (2, "20")]),
            heading("OCIO"),
            line("Cine imaginario", &[(1, "5"), (3, "7")]),
            line("Libros inventados", &[(4, "9")]),
            line("Todo el ocio", &[(1, "5"), (3, "7"), (4, "9")]),
        ],
    );
    assert_eq!(asked(&sheets), ["Todo el ocio"]);
}

/// F64.
#[test]
fn workbook_ac13_a_formula_of_totals_alone_is_a_sum() {
    let mut sheets = only(
        4,
        &[
            heading("COMIDA"),
            line("Feria ficticia", &[(1, "10")]),
            line("Luz inventada", &[(2, "5")]),
            heading("Todo junto"),
        ],
    );
    sheets[4].lines[3] = heading("Todo junto").with(TOTAL, Cell::Of("SUM(AG3:AG4)", "15"));
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    assert_eq!(read.sheet_totals[3].map(|t| t.minor), Some(-15));
    assert_eq!((read.counts.sums, read.counts.unsure), (1, 0));
}

/// F65: the same name is a row in July.
#[test]
fn workbook_ac07_a_heading_with_its_subtotal_or_an_amount_loses_nothing() {
    let file = |other: &'static str| {
        let sheets = year(|month| {
            let subtotal = |total| heading("COMIDA").with(TOTAL, Cell::Number(total));
            let (food, amount) = match month {
                4 => (subtotal("30"), "30"),
                7 => (line("COMIDA", &[(3, "500")]), "10"),
                _ if other.is_empty() => (heading("COMIDA"), "10"),
                _ => (subtotal(other), "10"),
            };
            vec![
                heading("INGRESOS"),
                line("Sueldo inventado", &[(1, "100")]),
                food,
                line("Luz inventada", &[(1, amount)]),
            ]
        });
        let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
        let of = |month: u8| {
            let rows = rows_of(&read).into_iter().filter(move |r| r.0 == month);
            rows.map(|r| (r.2, r.3.unwrap().abs())).collect::<Vec<_>>()
        };
        let named = |name: &str, amount| (name.to_owned(), amount);
        let (pay, light) = (named("Sueldo inventado", 100), "Luz inventada");
        assert_eq!(of(4), [pay.clone(), named(light, 30)]);
        assert_eq!(of(7), [pay, named("COMIDA", 500), named(light, 10)]);
        let mut unsure = asked(&sheets);
        unsure.sort();
        assert_eq!(unsure, ["COMIDA", light]);
        // What is marked stays with the part above, and the subtotal is not added.
        assert_eq!(read.sheet_totals[3].map(|t| t.minor), Some(130));
        read.counts.sums
    };
    assert_eq!((file("10"), file("")), (11, 1));
}

/// F66.
#[test]
fn workbook_ac07_a_subtotal_ends_at_the_next_heading() {
    let lines = [
        heading("COMIDA").with(TOTAL, Cell::Number("30")),
        line("Feria ficticia", &[(1, "30")]),
        heading("OCIO"),
        line("Cine imaginario", &[(1, "5")]),
    ];
    let mut sheets = only(4, &lines);
    for month in (1..=12).filter(|month| *month != 4) {
        sheets[month].lines[0] = heading("COMIDA");
    }
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    assert_eq!(read.sheet_totals[3].map(|t| t.minor), Some(-35));
    assert_eq!((read.counts.sums, read.counts.unsure), (1, 0));
}

/// F67.
#[test]
fn workbook_ac04_months_that_differ_in_their_total_say_nothing_of_another() {
    let mut sheets = ordinary();
    sheets[1].has_days = false;
    assert_eq!(good_rows(&sheets), ordinary_rows());
    sheets[2].has_days = false;
    sheets[2].lines.insert(0, days_line("", 28, true));
    assert_eq!(refused(&bytes(&sheets)), Some(Refusal::DaysUnreadable));
}

/// F68.
#[test]
fn workbook_ac13_a_second_sum_is_unsure_too() {
    let sums = [(1, "15"), (2, "20")];
    let sheets = only(
        4,
        &[
            heading("COMIDA"),
            line("Feria ficticia", &[(1, "10"), (2, "20")]),
            line("Luz inventada", &[(1, "5")]),
            line("Gasto diario", &sums),
            line("Lo mismo", &sums),
        ],
    );
    assert_eq!(asked(&sheets), ["Gasto diario", "Lo mismo"]);
}

/// F69.
#[test]
fn workbook_ac13_a_formula_on_a_later_day_makes_a_line_unsure() {
    let mixed = line("Gasto diario", &[(1, "8")]).with(2, Cell::Of("SUM(C3:C4)", "7"));
    let sheets = only(
        4,
        &[
            heading("COMIDA"),
            line("Feria ficticia", &[(1, "10"), (2, "2")]),
            line("Luz inventada", &[(1, "5"), (2, "5")]),
            mixed,
        ],
    );
    assert_eq!(asked(&sheets), ["Gasto diario"]);
}

/// F70.
#[test]
fn workbook_ac07_each_known_word_says_its_part_and_each_title_none() {
    use SheetPart::{Expense, Income, Savings};
    let algo = || line("Algo ficticio", &[(1, "10")]);
    for (word, part) in [
        ("Gasto", Expense),
        ("Gastos", Expense),
        ("Egreso", Expense),
        ("Egresos", Expense),
        ("Impuesto", Expense),
        ("Impuestos", Expense),
        ("Ingreso", Income),
        ("Ingresos", Income),
        ("Ahorro", Savings),
        ("Ahorros", Savings),
        ("Inversión", Savings),
        ("Inversiones", Savings),
    ] {
        let read = told(&only(4, &[heading(word), algo()]));
        assert_eq!(read, [sure("Algo ficticio", part)], "{word}");
    }
    let on_the_days = |name: &'static str| {
        let mut sheets = only(4, &[algo()]);
        for sheet in &mut sheets[1..] {
            sheet.has_days = false;
            sheet.lines.insert(0, days_line(name, 31, false));
        }
        told(&sheets)
    };
    assert_eq!(on_the_days("GASTOS"), [sure("Algo ficticio", Expense)]);
    let titles = [
        "CATEGORÍA",
        "CATEGORÍAS",
        "CONCEPTO",
        "CONCEPTOS",
        "DESCRIPCIÓN",
        "DETALLE",
        "DÍA",
        "DÍAS",
        "ÍTEM",
        "NOMBRE",
        "PLANILLA",
        "PRESUPUESTO",
        "RESUMEN",
        "2026",
    ];
    let months = MONTHS.map(|month| &*Box::leak(month.to_uppercase().into_boxed_str()));
    for title in titles.into_iter().chain(months) {
        let wanted = [unsure("Algo ficticio", Expense)];
        let title = Box::leak(format!("GASTOS {title}").into_boxed_str());
        assert_eq!(on_the_days(title), wanted, "{title}");
    }
}

/// F71, F76 and F82.
#[test]
fn workbook_ac04_what_is_around_the_days_does_not_hide_them() {
    let with = |days: Line<'static>| {
        let mut sheets = only(
            4,
            &[
                heading("COMIDA"),
                line("Feria ficticia", &[(1, "10"), (31, "20")]).with(TOTAL + 1, Cell::Number("7")),
            ],
        );
        for sheet in &mut sheets[1..] {
            sheet.has_days = false;
            sheet.lines.insert(0, days.clone());
        }
        let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
        assert_eq!((read.rows.len(), read.counts.unsure), (2, 0));
        read.sheet_totals[3].map(|t| t.minor)
    };
    let days = |name| days_line(name, 31, false);
    // A number just before the 1st, a title with a number after the 31st, and a name that says
    // "total".
    assert_eq!(with(days("Semana 1")), Some(-30));
    let of_the_year = days("").with(TOTAL, Cell::Text("TOTAL 2026"));
    assert_eq!(with(of_the_year), Some(-30));
    let named = days("Total por día").with(TOTAL, Cell::Text("TOTAL 2026"));
    assert_eq!(with(named), Some(-30));
    // One that is only "total" goes before another that starts so.
    for only_total in ["TOTAL", "Totales"] {
        let two = days("")
            .with(TOTAL, Cell::Text("TOTAL ACUMULADO"))
            .with(TOTAL + 1, Cell::Text(only_total));
        assert_eq!(with(two), Some(-7), "{only_total}");
    }
}

/// F82.
#[test]
fn workbook_ac04_texts_with_two_numbers_are_no_days() {
    let mut paid = line("Cuota ficticia", &[]);
    for (day, text) in (1..).zip([
        "1 de 9", "2 de 9", "3 de 9", "4 de 9", "5 de 9", "6 de 9", "7 de 9",
    ]) {
        paid = paid.with(day, Cell::Text(text));
    }
    let read = read_bytes(&bytes(&only(4, &[heading("COMIDA"), paid])), YEAR).unwrap();
    assert_eq!(read.rows.len(), 7);
    assert!(read.rows.iter().all(|row| row.amount.is_none()));
}

/// F82.
#[test]
fn workbook_ac07_the_nearest_heading_above_the_days_counts() {
    let mut sheets = only(
        4,
        &[
            heading("INGRESOS"),
            heading("AHORRO"),
            days_line("", 31, false),
            line("Algo ficticio", &[(1, "10")]),
        ],
    );
    for sheet in &mut sheets[1..] {
        sheet.has_days = false;
        sheet.lines[2] = days_line("", 31, false);
    }
    assert_eq!(told(&sheets), [sure("Algo ficticio", SheetPart::Savings)]);
}

/// F83.
#[test]
fn workbook_ac10_a_total_too_big_to_add_is_none() {
    let huge = "9000000000000000000";
    let lines = |days: &[(u32, &'static str)]| {
        let with =
            |line: Line<'static>, day: &(u32, &'static str)| line.with(day.0, Cell::Number(day.1));
        let big = days.iter().fold(heading("Compra ficticia"), with);
        only(4, &[heading("COMIDA"), line("Feria ficticia", &[]), big])
    };
    let april = |sheets: &[Sheet]| {
        let read = read_bytes(&bytes(sheets), YEAR).unwrap();
        read.sheet_totals[3].map(|t| t.minor)
    };
    assert_eq!(
        april(&lines(&[(1, huge)])),
        Some(-9_000_000_000_000_000_000)
    );
    assert_eq!(april(&lines(&[(1, huge), (2, huge)])), None);
}

/// F83.
#[test]
fn workbook_ac01_a_month_with_two_digits_after_it_is_no_month() {
    let mut sheets = ordinary();
    for sheet in &mut sheets[1..] {
        sheet.name = Box::leak(format!("{} 26", sheet.name).into_boxed_str());
    }
    assert_eq!(sheets_found(&bytes(&sheets)), Ok(None));
}

/// F82: spaces inside a name, and amounts beside a name above the days.
#[test]
fn workbook_ac07_a_name_above_the_days_with_amounts_is_no_heading() {
    let with = |above: Line<'static>| {
        let algo = line("Algo   ficticio", &[(1, "10")]);
        let mut sheets = only(4, &[heading("INGRESOS"), days_line("", 31, false), algo]);
        for sheet in &mut sheets[1..] {
            sheet.has_days = false;
            sheet.lines[0] = above.clone();
            sheet.lines[1] = days_line("", 31, false);
        }
        let labels = told(&sheets).into_iter();
        labels
            .filter(|l| l.0 == "Algo ficticio")
            .map(|l| l.2)
            .collect::<Vec<_>>()
    };
    assert_eq!(with(heading("INGRESOS")), [false]);
    assert_eq!(with(line("INGRESOS", &[(1, "10")])), [true]);
}

/// F93.
#[test]
fn workbook_ac08_a_generated_year_has_each_label_whole() {
    use SheetPart::{Expense, Savings};
    let mut wanted = vec![
        sure("Fondo ficticio", Savings),
        sure("Acciones imaginarias", Savings),
    ];
    let expenses = [
        "Arriendo ficticio",
        "Luz inventada",
        "Agua imaginaria",
        "Farmacia inventada",
        "Regalos imaginarios",
        "Supermercado ficticio",
        "Feria inventada",
        "Delivery imaginario",
        "Bencina ficticia",
        "Peajes imaginarios",
        "Música inventada",
        "Películas ficticias",
        "Cine imaginario",
        "Viajes inventados",
        "Bicicleta ficticia",
        "Computador imaginario",
    ];
    wanted.extend(expenses.map(|name| (name.to_owned(), Expense, name == "Peajes imaginarios")));
    let read = read_bytes(&files::household_year(SEED).bytes, YEAR).unwrap();
    let labels = read.labels.into_iter();
    let labels: Vec<_> = labels
        .map(|l| (l.name, l.part.unwrap(), l.is_unsure))
        .collect();
    assert_eq!(labels, wanted);
}

/// F65: what adds up the rows below it is no row, though others are in capitals.
#[test]
fn workbook_ac07_a_name_with_only_its_subtotal_is_a_heading() {
    let lines = |food: Line<'static>| {
        let rent = line("ARRIENDO", &[(1, "300")]);
        let mut sheets = only(
            4,
            &[
                heading("INGRESOS"),
                line("SUELDO", &[(1, "100")]),
                food,
                rent,
            ],
        );
        for month in (1..=12).filter(|month| *month != 4) {
            sheets[month].lines[2] = heading("COMIDA");
        }
        asked(&sheets)
    };
    // One row in capitals says nothing of it (DEC-574, F101).
    assert!(lines(heading("COMIDA")).is_empty());
    let zero = heading("COMIDA").with(TOTAL, Cell::Number("0"));
    assert_eq!(lines(zero), ["ARRIENDO"]);
    let below = heading("COMIDA").with(TOTAL, Cell::Of("SUM(AG5:AG5)", "300"));
    assert!(lines(below).is_empty());
}

// ─── a row is sure only when the sheet says what it is (DEC-573) ───

/// The same lines all year.
fn all_year(lines: &[Line<'static>]) -> Vec<Sheet<'static>> {
    year(|_| lines.to_vec())
}

fn pay() -> Line<'static> {
    line("Sueldo inventado", &[(1, "1000")])
}

fn light() -> Line<'static> {
    line("Luz inventada", &[(2, "20")])
}

/// Rule 1, F44, F45 and F56.
#[test]
fn workbook_ac07_an_unused_name_may_be_a_heading_however_it_is_written() {
    let zero = |name, total| heading(name).with(TOTAL, total);
    for income in ["INGRESOS", "Ingresos"] {
        for unused in [
            heading("Comida"),
            zero("Comida", Cell::Number("0")),
            zero("COMIDA", Cell::Number("0")),
            zero("COMIDA", Cell::Text("-")),
            zero("COMIDA", Cell::Formula(None)),
            zero("GASTOS", Cell::Number("0")),
            heading("Reembolso de gastos"),
            heading("Gastos fijos"),
        ] {
            let name = unused.name;
            let sheets = all_year(&[heading(income), pay(), unused, light()]);
            let mut wanted = vec!["Luz inventada"];
            // Beside one in capitals, "Ingresos" may be a row too.
            if income == "Ingresos" && name.to_uppercase() == name {
                wanted.insert(0, "Sueldo inventado");
            }
            assert_eq!(asked(&sheets), wanted, "{income}, {name}");
        }
    }
    // One that says only its part is likelier a heading, and its rows show that part.
    for name in ["GASTOS", "Gastos"] {
        let unused = zero(name, Cell::Number("0"));
        let told = told(&all_year(&[heading("INGRESOS"), pay(), unused, light()]));
        assert!(told.contains(&unsure("Luz inventada", SheetPart::Expense)));
    }
    // Two words of one part say only a part.
    let savings = [
        heading("Ingresos"),
        pay(),
        heading("Ahorro e inversiones"),
        light(),
    ];
    assert!(asked(&all_year(&savings)).is_empty());
    // Where it changes nothing, nobody is asked.
    for expenses in ["GASTOS", "COMIDA"] {
        for unused in [heading("Comida"), zero("Bencina", Cell::Number("0"))] {
            let sheets = all_year(&[heading(expenses), pay(), unused, light()]);
            assert!(asked(&sheets).is_empty(), "{expenses}");
        }
    }
    let known = all_year(&[
        heading("INGRESOS"),
        pay(),
        zero("Bono", Cell::Number("0")),
        heading("COMIDA"),
        light(),
    ]);
    assert!(asked(&known).is_empty());
}

/// Rule 2 and F43.
#[test]
fn workbook_ac07_a_name_that_says_a_part_and_has_amounts_may_be_either() {
    use SheetPart::{Expense, Income};
    for name in ["Gastos", "GASTOS", "Gastos comunes"] {
        for own in [
            heading(name).with(9, Cell::Number("5")),
            line(name, &[(9, "5")]),
        ] {
            let sheets = year(|month| {
                let gastos = if month == 7 {
                    own.clone()
                } else {
                    heading(name)
                };
                vec![heading("Ingresos"), pay(), gastos, light()]
            });
            let told = told(&sheets);
            assert_eq!(told[0], sure("Sueldo inventado", Income), "{name}");
            assert!(told.contains(&unsure("Luz inventada", Income)), "{name}");
        }
    }
    // One of the same part as its heading changes nothing.
    let lines = [heading("GASTOS"), line("Gasto común", &[(9, "5")]), light()];
    let wanted = [sure("Gasto común", Expense), sure("Luz inventada", Expense)];
    assert_eq!(told(&all_year(&lines)), wanted);
    // In capitals among rows that aren't, its amount doesn't say which it is.
    let lines = [
        heading("INGRESOS"),
        pay(),
        line("COMIDA", &[(9, "5")]),
        light(),
    ];
    assert_eq!(asked(&all_year(&lines)), ["COMIDA", "Luz inventada"]);
}

/// Rule 3, F46, F52 and F77.
#[test]
fn workbook_ac13_a_row_that_refers_to_others_is_a_sum_or_unsure() {
    let with = |formula: &str| {
        let formula: &'static str = Box::leak(formula.to_owned().into_boxed_str());
        // In line 5 of column C.
        let row = line("Algo calculado", &[(2, "7")]).with(2, Cell::Of(formula, "7"));
        let lines = [
            heading("GASTOS"),
            line("Feria ficticia", &[(1, "10")]),
            light(),
            row,
        ];
        let read = read_bytes(&bytes(&all_year(&lines)), YEAR).unwrap();
        (read.counts.unsure, read.counts.sums, read.rows.len())
    };
    for sum in ["SUM(C3:C4)", "C3+C4", "SUM(C3,C4)"] {
        assert_eq!(with(sum), (0, 12, 24), "{sum}");
    }
    for unclear in [
        "C4",
        "$C$4",
        "C4-(C2+C3)",
        "ROUND(SUM(C3:C4),0)",
        "C4/C3",
        "C4*2",
        "SUM(B3:C4)",
        "SUM(C3:C4)*2",
        "SUM(C5:C6)",
        "Enero!C4",
        "'Otra hoja'!C5",
        "SUM(C:C)",
        "SUM(3:4)",
        "UF*2",
        "OFFSET(C5,-1,0)",
        "INDIRECT(\"C4\")",
        "SUM(C6:C7)",
        "C4+500",
        "IF(C4>0,C4,0)",
    ] {
        assert_eq!(with(unclear), (1, 0, 36), "{unclear}");
    }
    for typed in [
        "1200+300",
        "ROUND(1200*1.19,0)",
        "SUM(3,4)",
        "D5*2",
        "-7",
        "(3+4)*1",
        "10%*70",
    ] {
        assert_eq!(with(typed), (0, 0, 36), "{typed}");
    }
}

/// Rule 3: a formula that others copy, with a line that doesn't move.
#[test]
fn workbook_ac13_a_copy_of_a_formula_may_refer_to_another_row() {
    let lines = [
        heading("GASTOS"),
        line("Feria ficticia", &[(1, "10")]),
        line("Pan ficticio", &[(1, "20")]),
    ];
    let with = |formula: &str| {
        let mut parts = parts(&all_year(&lines));
        for month in 2..=13 {
            let part = format!("xl/worksheets/month{month}.xml");
            let first = format!("<c r=\"B3\"><f t=\"shared\" ref=\"B3:B4\" si=\"0\">{formula}</f>");
            replace(&mut parts, &part, "<c r=\"B3\">", &first);
            replace(
                &mut parts,
                &part,
                "<c r=\"B4\">",
                "<c r=\"B4\"><f t=\"shared\" si=\"0\"/>",
            );
        }
        let unsure = told_of(&zipped(&parts)).into_iter().filter(|l| l.2);
        unsure.map(|l| l.0).collect::<Vec<_>>()
    };
    assert!(with("C3*2").is_empty());
    assert_eq!(with("C$3*2"), ["Pan ficticio"]);
}

/// Rule 4 and F47.
#[test]
fn workbook_ac13_a_name_of_a_sum_or_any_sum_of_rows_is_unsure() {
    let fair = || line("Feria ficticia", &[(3, "30")]);
    for name in [
        "Total ingresos",
        "SUBTOTAL",
        "Saldo",
        "BALANCE DEL MES",
        "Total: gastos",
    ] {
        let lines = [
            heading("INGRESOS"),
            pay(),
            line(name, &[(1, "1000")]),
            heading("GASTOS"),
            light(),
        ];
        assert_eq!(asked(&all_year(&lines)), [name]);
    }
    // "Totalmente" is no total.
    let lines = [
        heading("GASTOS"),
        light(),
        line("Totalmente ficticio", &[(1, "1")]),
    ];
    assert!(asked(&all_year(&lines)).is_empty());
    // Of all the expenses, though the sheet has income too, and of a section before the last.
    let blocks = |last: Line<'static>| {
        let two = line("Agua imaginaria", &[(4, "7")]);
        let lines = [
            heading("INGRESOS"),
            pay(),
            heading("FIJOS"),
            light(),
            two,
            heading("VARIABLES"),
            fair(),
            heading("OCIO"),
            last,
        ];
        asked(&all_year(&lines))
    };
    let all = line("Todo lo gastado", &[(2, "20"), (3, "30"), (4, "7")]);
    assert_eq!(blocks(all), ["Todo lo gastado"]);
    let first = line("Lo de siempre", &[(2, "20"), (4, "7")]);
    assert_eq!(blocks(first), ["Lo de siempre"]);
    // The same price as another purchase, or some of them, are no sum.
    assert!(blocks(line("Otra compra", &[(3, "30")])).is_empty());
}

/// F57.
#[test]
fn workbook_ac13_a_sum_without_days_is_not_added() {
    let with = |last: Line<'static>| {
        let fair = line("Feria ficticia", &[(3, "30")]);
        let read = read_bytes(
            &bytes(&all_year(&[heading("GASTOS"), light(), fair, last])),
            YEAR,
        );
        let read = read.unwrap();
        (
            read.sheet_totals[3].map(|t| -t.minor),
            read.counts.sums,
            read.counts.unsure,
        )
    };
    let of = |name, total| heading(name).with(TOTAL, Cell::Number(total));
    assert_eq!(with(of("Total gastos", "50")), (Some(50), 12, 0));
    assert_eq!(with(of("TOTAL GASTOS", "50")), (Some(50), 12, 0));
    assert_eq!(with(of("Saldo", "7")), (Some(50), 12, 0));
    assert_eq!(with(of("Todo junto", "50")), (Some(50), 12, 0));
    let copied = heading("Todo junto").with(TOTAL, Cell::Of("AG4", "30"));
    assert_eq!(with(copied), (Some(50), 12, 0));
    // The same total as one row's is no sum.
    let alone = [heading("GASTOS"), light(), of("Arriendo ficticio", "20")];
    let read = read_bytes(&bytes(&all_year(&alone)), YEAR).unwrap();
    assert_eq!(read.sheet_totals[3].map(|t| -t.minor), Some(40));
    let earlier = [
        heading("FIJOS"),
        light(),
        line("Feria ficticia", &[(3, "30")]),
        heading("VARIABLES"),
        line("Pan ficticio", &[(4, "7")]),
        of("Lo de siempre", "50"),
    ];
    let read = read_bytes(&bytes(&all_year(&earlier)), YEAR).unwrap();
    assert_eq!(read.sheet_totals[3].map(|t| -t.minor), Some(57));
    // One that adds nothing up is money without its day: the month's total shows it.
    assert_eq!(with(of("Arriendo ficticio", "7")), (Some(57), 0, 0));
    let elsewhere = heading("Arriendo ficticio").with(TOTAL, Cell::Of("Detalle!B3", "7"));
    assert_eq!(with(elsewhere), (Some(57), 0, 0));
}

/// Rule 5, F53 and F55.
#[test]
fn workbook_ac07_a_row_of_days_without_one_part_makes_it_uncertain() {
    let titled = |title: &'static str, on_the_days: bool| {
        let lines = match on_the_days {
            true => vec![days_line(title, 31, false), pay(), light()],
            false => vec![heading(title), days_line("", 31, false), pay(), light()],
        };
        let mut sheets = all_year(&lines);
        sheets[1..]
            .iter_mut()
            .for_each(|sheet| sheet.has_days = false);
        asked(&sheets).len()
    };
    for on_the_days in [false, true] {
        for title in [
            "Ingresos y gastos",
            "GASTOS E INGRESOS",
            "Ingresos / Gastos",
            "MI CASA",
            "Gastos de casa e ingresos",
            "Mi planilla de gastos",
        ] {
            assert_eq!(titled(title, on_the_days), 2, "{title}");
        }
        for title in ["GASTOS", "Gastos de inversión", "Ahorro e inversiones"] {
            assert_eq!(titled(title, on_the_days), 0, "{title}");
        }
    }
    let mut both = only(4, &[]);
    both[4].has_days = false;
    both[4].lines = vec![days_line("Ingresos y gastos", 31, false), pay()];
    let wanted = [unsure("Sueldo inventado", SheetPart::Expense)];
    assert_eq!(told(&both), wanted);
    // Lower down, a row of days that says nothing.
    let below = |days: &'static str, first: Option<Line<'static>>| {
        let mut lines = vec![heading("INGRESOS"), pay()];
        lines.extend(first);
        lines.extend([days_line(days, 31, false), light()]);
        asked(&all_year(&lines))
    };
    for days in ["", "Concepto", "COMIDA"] {
        assert_eq!(below(days, None), ["Luz inventada"], "{days}");
        // Its heading may be on the line before it.
        assert!(below("", Some(heading("GASTOS"))).is_empty());
    }
    // A heading of two parts.
    let lines = [
        heading("INGRESOS Y GASTOS"),
        pay(),
        light(),
        heading("COMIDA"),
        line("Pan ficticio", &[(1, "3")]),
    ];
    assert_eq!(
        asked(&all_year(&lines)),
        ["Sueldo inventado", "Luz inventada"]
    );
}

/// Rule 6 and F48.
#[test]
fn workbook_ac04_amounts_above_the_days_are_read_and_unsure() {
    use SheetPart::{Expense, Income};
    let june = |lines: Vec<Line<'static>>| {
        let mut sheets = only(6, &[]);
        sheets[6].has_days = false;
        sheets[6].lines = lines;
        sheets
    };
    let days = |name| days_line(name, 31, false);
    let lost = june(vec![heading("INGRESOS"), pay(), days("GASTOS"), light()]);
    let wanted = [
        unsure("Sueldo inventado", Income),
        sure("Luz inventada", Expense),
    ];
    assert_eq!(told(&lost), wanted);
    let read = read_bytes(&bytes(&lost), YEAR).unwrap();
    assert_eq!(read.sheet_totals[5].map(|t| t.minor), Some(980));
    let lost = june(vec![heading("INGRESOS"), pay(), days(""), light()]);
    let wanted = [
        unsure("Sueldo inventado", Income),
        unsure("Luz inventada", Income),
    ];
    assert_eq!(told(&lost), wanted);
    // What a title says there is no amount.
    let titled = |line: Line<'static>| june(vec![line, days("GASTOS"), light()]);
    let gastos = [sure("Luz inventada", Expense)];
    for title in ["Planilla", ""] {
        assert_eq!(
            told(&titled(heading(title).with(3, Cell::Number("2026")))),
            gastos
        );
    }
    assert_eq!(
        told(&titled(heading("Planilla").with(3, Cell::Text("Junio")))),
        gastos
    );
    // With neither name nor heading nobody can say what it is.
    let nameless = titled(heading("").with(3, Cell::Number("500")));
    assert_eq!(refused(&bytes(&nameless)), Some(Refusal::DaysUnreadable));
}

/// Rule 7 and F51.
#[test]
fn workbook_ac04_an_amount_after_the_last_day_said_is_refused() {
    let with = |month: usize, last: u32, day: u32, total: bool| {
        let mut sheets = only(
            month,
            &[
                heading("GASTOS"),
                line("Luz inventada", &[(2, "20"), (day, "77")]),
            ],
        );
        let mut days = days_line("", last, false);
        if !total {
            days.cells.remove(&TOTAL);
        }
        sheets[month].has_days = false;
        sheets[month].lines.insert(0, days);
        refused(&bytes(&sheets))
    };
    let unreadable = Some(Refusal::DaysUnreadable);
    assert_eq!(with(1, 30, 31, true), unreadable);
    assert_eq!(with(3, 28, 30, true), unreadable);
    assert_eq!(with(4, 28, 30, false), unreadable);
    // Those that the month doesn't have hold nothing of it.
    assert_eq!(with(4, 30, 31, true), None);
    assert_eq!(with(2, 28, 29, true), None);
    assert_eq!(with(1, 31, 30, true), None);
    // Its total can be right after them.
    let mut short = only(1, &[heading("GASTOS"), light()]);
    short[1].has_days = false;
    short[1].lines[1].cells.remove(&TOTAL);
    short[1].lines[1].cells.insert(31, Cell::Number("20"));
    short[1].lines.insert(0, days_line("", 30, true));
    assert_eq!(good_rows(&short), [row(1, 2, "Luz inventada", -20)]);
}

/// Rule 7 and F54.
#[test]
fn workbook_ac04_a_month_without_days_must_fit_the_others() {
    let june = |before: u32, lines: &[Line<'static>]| {
        let mut sheets = all_year(lines);
        sheets[6].has_days = false;
        sheets[6].before = before;
        refused(&bytes(&sheets))
    };
    let unreadable = Some(Refusal::DaysUnreadable);
    let light = |days: &[(u32, &'static str)]| line("Luz inventada", days);
    let last = light(&[(2, "20"), (31, "77")]);
    assert_eq!(june(1, &[heading("GASTOS"), last.clone()]), None);
    for line in [last, light(&[(2, "20")]), light(&[(31, "77")])] {
        assert_eq!(june(2, &[heading("GASTOS"), line]), unreadable);
    }
    // A 0 where the total would be proves nothing.
    let zero = line("Pan ficticio", &[(31, "0")]);
    let lines = [heading("GASTOS"), light(&[(2, "20")]), zero];
    assert_eq!(june(2, &lines), unreadable);
    // One wrong total among others is not another place.
    let wrong = heading("Agua imaginaria")
        .with(3, Cell::Number("5"))
        .with(TOTAL, Cell::Number("6"));
    let lines = [heading("GASTOS"), light(&[(2, "20")]), wrong.clone()];
    assert_eq!(june(1, &lines), None);
    // Without any total that fits, nothing says where the days are.
    assert_eq!(june(1, &[heading("GASTOS"), wrong]), unreadable);
    assert_eq!(
        june(1, &[heading("GASTOS"), light(&[(2, "20")]).without_total()]),
        unreadable
    );
    assert_eq!(june(1, &[heading("GASTOS"), light(&[])]), None);
}

/// F75.
#[test]
fn workbook_ac07_a_calculated_row_says_nothing_of_how_rows_are_written() {
    for name in ["SALDO", "NETO"] {
        let calculated = line(name, &[])
            .with(1, Cell::Of("B3-B5", "7"))
            .with(2, Cell::Of("C3-C5", "8"));
        let lines = [
            heading("INGRESOS"),
            pay(),
            heading("SERVICIOS"),
            light(),
            calculated,
        ];
        assert_eq!(asked(&all_year(&lines)), [name]);
    }
}

// ─── only what is known leaves the rows below it sure (DEC-574) ───

fn water() -> Line<'static> {
    line("Agua imaginaria", &[(3, "30")])
}

/// Only its name and a total by formula.
fn total(name: &'static str, formula: &'static str, saved: &'static str) -> Line<'static> {
    heading(name).with(TOTAL, Cell::Of(formula, saved))
}

/// Only its name and a typed total.
fn typed(name: &'static str, amount: &'static str) -> Line<'static> {
    heading(name).with(TOTAL, Cell::Number(amount))
}

/// April's total, the sums of the year and the names of the unsure labels.
fn seen(lines: &[Line<'static>]) -> (Option<i64>, u32, Vec<String>) {
    let sheets = all_year(lines);
    let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
    let april = read.sheet_totals[3].map(|t| t.minor);
    (april, read.counts.sums, asked(&sheets))
}

/// F95: its total is the sum of the rows below, whatever its formula.
#[test]
fn workbook_ac07_a_heading_with_any_formula_for_its_total_keeps_its_part() {
    use SheetPart::{Expense, Income};
    // The heading is line 4 and its rows are 5 and 6.
    for formula in ["SUM(B5:AF6)", "AG20", "ROUND(SUM(AG5:AG6),0)", "AG5+AG6+0"] {
        let with = |saved| {
            [
                heading("INGRESOS"),
                pay(),
                total("GASTOS", formula, saved),
                light(),
                water(),
            ]
        };
        let sheets = all_year(&with("50"));
        let wanted = [
            sure("Sueldo inventado", Income),
            sure("Luz inventada", Expense),
            sure("Agua imaginaria", Expense),
        ];
        assert_eq!(told(&sheets), wanted, "{formula}");
        assert_eq!(seen(&with("50")).0, Some(950));
        // One that isn't may be anything.
        let wanted = [
            sure("Sueldo inventado", Income),
            unsure("Luz inventada", Expense),
            unsure("Agua imaginaria", Expense),
        ];
        assert_eq!(told(&all_year(&with("51"))), wanted, "{formula}");
        assert_eq!(seen(&with("51")).0, Some(950));
    }
    // Among expenses it changes nothing.
    let lines = [
        heading("GASTOS"),
        total("COMIDA", "AG20", "51"),
        light(),
        water(),
    ];
    assert!(seen(&lines).2.is_empty());
}

/// F96: a copy with fixed columns that only names its own row.
#[test]
fn workbook_ac13_a_copied_total_of_its_own_row_refers_to_no_other() {
    let pay = line("Sueldo inventado", &[(1, "1000")]).with(TOTAL, Cell::Of("x", "1000"));
    let lines = [
        heading("INGRESOS"),
        pay,
        heading("GASTOS").with(TOTAL, Cell::Of("y", "0")),
        light().with(TOTAL, Cell::Of("z", "20")),
    ];
    let mut parts = parts(&all_year(&lines));
    for month in 2..=13 {
        let part = format!("xl/worksheets/month{month}.xml");
        let first = "<f t=\"shared\" ref=\"AG3:AG5\" si=\"0\">SUM($B3:$AF3)</f>";
        replace(&mut parts, &part, "<f>x</f>", first);
        for copy in ["<f>y</f>", "<f>z</f>"] {
            replace(&mut parts, &part, copy, "<f t=\"shared\" si=\"0\"/>");
        }
    }
    let wanted = [
        sure("Sueldo inventado", SheetPart::Income),
        unsure("Luz inventada", SheetPart::Expense),
    ];
    assert_eq!(told_of(&zipped(&parts)), wanted);
}

/// F97 and F105: what comes after a sum, or below one that stands above its rows.
#[test]
fn workbook_ac13_after_a_closing_sum_the_rows_ask_until_the_next_heading() {
    let below = ["Luz inventada", "Agua imaginaria"];
    let after = |first: &'static str, sum: Line<'static>| {
        seen(&[heading(first), pay(), sum.clone(), light(), water()])
    };
    for name in ["Total ingresos", "TOTAL INGRESOS", "Totales", "Saldo"] {
        for sum in [total(name, "SUM(AG3:AG3)", "1000"), typed(name, "1000")] {
            assert_eq!(after("INGRESOS", sum).2, below, "{name}");
        }
    }
    let by_day = total("", "SUM(AG3:AG3)", "1000").with(1, Cell::Of("SUM(B3:B3)", "1000"));
    for sum in [
        by_day,
        total("Suma del mes", "SUM(AG3:AG3)", "1000"),
        total("TOTAL GASTOS", "SUM(AG5:AG6)", "50"),
        typed("TOTAL GASTOS", "50"),
        typed("TOTAL GASTOS", "7"),
        heading("TOTAL GASTOS"),
        total("Neto", "AG3-AG9", "7"),
    ] {
        let name = sum.name;
        assert_eq!(after("INGRESOS", sum.clone()).2, below, "{name}");
        assert_eq!(after("GASTOS", sum).2, below, "{name}");
    }
    // A row that may be a sum asks too, and so does one that others are calculated from.
    let lines = |sum| {
        [
            heading("GASTOS"),
            pay(),
            light(),
            sum,
            water(),
            heading("COMIDA"),
            line("Pan ficticio", &[(5, "3")]),
        ]
    };
    for sum in [
        line("Gasto diario", &[(1, "1000"), (2, "20")]),
        line("Total: gastos", &[(1, "9")]),
        line("Propina", &[]).with(6, Cell::Of("C4*2", "40")),
    ] {
        let name = sum.name;
        assert_eq!(seen(&lines(sum)).2, [name, "Agua imaginaria"]);
    }
    // Without days, by its name or by its amount.
    for sum in [
        total("Subtotal", "SUM(AG4:AG4)", "20"),
        typed("Todo junto", "1020"),
    ] {
        let wanted = vec!["Agua imaginaria".to_owned()];
        assert_eq!(seen(&lines(sum)), (Some(-1053), 12, wanted));
    }
    // A sum of some of the rows above closes nothing.
    let some = total("Servicios", "SUM(AG4:AG4)", "20");
    assert_eq!(seen(&lines(some)), (Some(-1053), 12, vec![]));
    let some = total("Servicios", "SUM(AG4:AG4)", "20").with(2, Cell::Of("SUM(C4:C4)", "20"));
    assert_eq!(seen(&lines(some)), (Some(-1053), 12, vec![]));
}

/// F98: inside income, a heading that says no part.
#[test]
fn workbook_ac07_an_unknown_heading_inside_income_may_be_of_income() {
    use SheetPart::{Expense, Income};
    let bonus = || line("Aguinaldo ficticio", &[(5, "200")]);
    // Right after the heading of income.
    let first = [heading("INGRESOS"), heading("PLANTA"), pay(), light()];
    let wanted = [
        unsure("Sueldo inventado", Expense),
        unsure("Luz inventada", Expense),
    ];
    assert_eq!(told(&all_year(&first)), wanted);
    let spare = [heading("INGRESOS"), line("", &[]), heading("PLANTA"), pay()];
    assert_eq!(asked(&all_year(&spare)), ["Sueldo inventado"]);
    // With one that says expenses further down, whatever is between.
    let later = |last: Line<'static>| {
        let lines = [
            heading("INGRESOS"),
            pay(),
            heading("BONO"),
            bonus(),
            heading("OTRO"),
            water(),
            last,
            light(),
        ];
        asked(&all_year(&lines))
    };
    let two = ["Aguinaldo ficticio", "Agua imaginaria"];
    for last in [
        heading("GASTOS"),
        total("GASTOS", "SUM(AG9:AG9)", "20"),
        days_line("GASTOS", 31, false),
    ] {
        assert_eq!(later(last), two);
    }
    // In small letters among capitals, it may be a row itself.
    assert_eq!(later(heading("Gastos")), [two[0], two[1], "Luz inventada"]);
    // Without one, it begins expenses (N-554).
    let wanted = [
        sure("Sueldo inventado", Income),
        sure("Aguinaldo ficticio", Expense),
    ];
    let lines = [heading("INGRESOS"), pay(), heading("BONO"), bonus()];
    assert_eq!(told(&all_year(&lines)), wanted);
    assert!(later(heading("COMIDA")).is_empty());
    // Of the same month only, and not a row that says so.
    let mut sheets = all_year(&lines);
    sheets[4].lines.extend([heading("GASTOS"), light()]);
    assert_eq!(asked(&sheets), ["Aguinaldo ficticio"]);
    let common = line("Gastos comunes", &[(4, "7")]);
    assert!(!later(common).contains(&"Aguinaldo ficticio".to_owned()));
    // Out of income nothing depends on it.
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("AHORRO"),
        heading("FONDOS"),
        bonus(),
        heading("GASTOS"),
        light(),
    ];
    assert!(asked(&all_year(&lines)).is_empty());
    for name in ["HABERES", "Sueldos", "ENTRADAS", "Remuneraciones"] {
        let lines = [heading(name), pay(), heading("Gastos"), light()];
        let labels = told(&all_year(&lines));
        let is_income = labels[0].1 == Income;
        assert!(is_income, "{name}");
        let alone = [heading(name), pay()];
        assert_eq!(told(&all_year(&alone)), [sure("Sueldo inventado", Income)]);
    }
}

/// F99: a subtotal above its rows is not added, however it is written.
#[test]
fn workbook_ac13_a_total_of_the_rows_below_is_not_added() {
    let with = |first: &'static str, sum: Line<'static>| {
        let lines = [heading(first), sum, light(), water()];
        seen(&lines)
    };
    for name in ["Comida", "COMIDA", ""] {
        for sum in [
            total(name, "SUM(AG4:AG5)", "50"),
            total(name, "ROUND(SUM(AG4:AG5),0)", "50"),
            typed(name, "50"),
        ] {
            assert_eq!(with("GASTOS", sum), (Some(-50), 12, vec![]), "{name}");
        }
    }
    let sum = total("Comida", "SUM(AG4:AG5)", "50");
    let below = ["Luz inventada", "Agua imaginaria"];
    assert_eq!(with("INGRESOS", sum).2, below);
    // The same as one row below is no sum: it is money that says no day.
    let alone = [heading("GASTOS"), typed("Arriendo ficticio", "20"), light()];
    assert_eq!(seen(&alone), (Some(-40), 0, vec![]));
}

/// F101.
#[test]
fn workbook_ac07_a_row_in_capitals_says_nothing_of_the_headings() {
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("VIVIENDA"),
        light(),
        line("TV", &[(4, "20")]),
        heading("COMIDA"),
        water(),
        heading("TRANSPORTE"),
        line("Bus ficticio", &[(5, "3")]),
    ];
    assert!(asked(&all_year(&lines)).is_empty());
}

/// F102: a summary above the days, with the names of the headings.
#[test]
fn workbook_ac07_a_calculated_line_with_a_heading_s_name_is_not_one() {
    use SheetPart::{Expense, Income};
    let boxed = |name, formula, saved| heading(name).with(1, Cell::Of(formula, saved));
    let mut june = only(6, &[]);
    june[6].has_days = false;
    june[6].lines = vec![
        boxed("Ingresos", "AG12", "1000"),
        boxed("Gastos", "AG20", "50"),
        days_line("", 31, false),
        heading("INGRESOS"),
        pay(),
        heading("GASTOS"),
        light(),
        water(),
    ];
    let wanted = [
        unsure("Ingresos", Expense),
        unsure("Gastos", Expense),
        sure("Sueldo inventado", Income),
        sure("Luz inventada", Expense),
        sure("Agua imaginaria", Expense),
    ];
    assert_eq!(told(&june), wanted);
}

/// F104.
#[test]
fn workbook_ac07_a_title_is_no_heading_wherever_it_is() {
    use SheetPart::Expense;
    let wanted = [
        unsure("Sueldo inventado", Expense),
        sure("Luz inventada", Expense),
    ];
    for title in ["ENERO", "Enero", "PLANILLA ENERO", "GASTOS 2026", "RESUMEN"] {
        let lines = [heading(title), pay(), heading("GASTOS"), light()];
        assert_eq!(told(&all_year(&lines)), wanted, "{title}");
        // Neither do the rows after it keep the part of those before.
        let lines = [heading("GASTOS"), water(), heading(title), light()];
        assert_eq!(asked(&all_year(&lines)), ["Luz inventada"], "{title}");
    }
    let mut june = only(6, &[]);
    june[6].has_days = false;
    june[6].lines = vec![
        heading("Saldo inicial").with(1, Cell::Number("500000")),
        heading("PLANILLA ENERO"),
        days_line("", 31, false),
        pay(),
        heading("GASTOS"),
        light(),
    ];
    assert_eq!(asked(&june), ["Saldo inicial", "Sueldo inventado"]);
    // One with a title's word and its own amounts is a row.
    let lines = [
        heading("GASTOS"),
        line("Cuota 12", &[(1, "5")]),
        light(),
        line("DETALLE", &[(4, "5")]),
    ];
    let asks = asked(&all_year(&lines));
    assert!(!asks.contains(&"Luz inventada".to_owned()), "{asks:?}");
}

/// Shapes that nobody listed: only an ordinary row leaves the next ones as they were.
#[test]
fn workbook_ac07_what_is_no_ordinary_row_leaves_those_below_unsure() {
    let below = |line: Line<'static>| {
        let mut lines = vec![heading("INGRESOS"), pay()];
        lines.extend([line, light()]);
        asked(&all_year(&lines))
    };
    let luz = ["Luz inventada"];
    // A total that adds nothing up, and cells that nobody can read.
    assert_eq!(below(typed("Comida", "7")), luz);
    let unread = heading("Comida").with(4, Cell::Text("ver abajo"));
    assert_eq!(below(unread), ["Comida", "Luz inventada"]);
    // No total, among rows that have one.
    let stray = heading("Comida").with(4, Cell::Number("5"));
    assert_eq!(below(stray.clone()), ["Comida", "Luz inventada"]);
    // In some months it has something and in this one nothing.
    let sheets = year(|month| {
        let food = match month {
            7 => line("Comida", &[(4, "5")]),
            _ => heading("Comida"),
        };
        vec![heading("INGRESOS"), pay(), food, light()]
    });
    assert_eq!(asked(&sheets), luz);
    // The sum of the days of the rows below, typed.
    let sum = line("Comida", &[(2, "20"), (3, "30")]);
    let lines = [heading("INGRESOS"), pay(), sum, light(), water()];
    let all = ["Comida", "Luz inventada", "Agua imaginaria"];
    assert_eq!(asked(&all_year(&lines)), all);
    // It isn't counted with them, so another sum of the same rows asks too.
    let lines = [
        heading("GASTOS"),
        line("Comida", &[(2, "20"), (3, "30")]),
        light(),
        water(),
        heading("OCIO"),
        line("Todo", &[(2, "20"), (3, "30")]),
    ];
    assert_eq!(asked(&all_year(&lines)), ["Comida", "Todo"]);
    // An ordinary one, an unused one and an empty line.
    for line in [
        line("Bono ficticio", &[(4, "5")]),
        line("Bono ficticio", &[]).with(4, Cell::Text("-")),
        line("", &[]),
    ] {
        let mut sheets = all_year(&[heading("INGRESOS"), pay(), line.clone(), light()]);
        sheets[1].lines[2] = Line {
            name: line.name,
            ..self::line("", &[(4, "5")])
        };
        assert!(asked(&sheets).is_empty(), "{}", line.name);
    }
    // On the row of days, or above it, a name that says something else.
    for days in ["COMIDA", "Ingresos y gastos", "Gastos enero"] {
        let lines = [
            heading("INGRESOS"),
            days_line(days, 31, false),
            pay(),
            heading("GASTOS"),
            light(),
        ];
        assert_eq!(asked(&all_year(&lines)), ["Sueldo inventado"], "{days}");
        let mut sheets = all_year(&lines);
        sheets[1..].iter_mut().for_each(|s| {
            s.has_days = false;
            s.lines[1] = heading(days);
            s.lines.insert(2, days_line("Concepto", 31, false));
        });
        assert_eq!(asked(&sheets), ["Sueldo inventado"], "{days}");
    }
}

/// Only June with these lines, and without a row of days of its own but theirs.
fn june(lines: Vec<Line<'static>>) -> Vec<Sheet<'static>> {
    let mut sheets = only(6, &[]);
    sheets[6].has_days = false;
    sheets[6].lines = lines;
    sheets
}

/// F100: a line of weekdays is one of days, above the row of days or below it.
#[test]
fn workbook_ac04_a_line_of_weekdays_is_no_row() {
    let week = |name, words: [&'static str; 7]| {
        let days = (1..=31).zip(words.into_iter().cycle());
        days.fold(heading(name), |line, (day, word)| {
            line.with(day, Cell::Text(word))
        })
    };
    let letters = ["L", "M", "M", "J", "V", "S", "D"];
    let short = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
    let long = [
        "Lunes",
        "Martes",
        "Miércoles",
        "Jueves",
        "Viernes",
        "Sábado",
        "Domingo",
    ];
    let two = ["Lu.", "Ma.", "Mi.", "Ju.", "Vi.", "Sa.", "Do."];
    let x = ["L", "M", "X", "J", "V", "S", "D"];
    for words in [letters, short, long, two, x] {
        let week = || week("", words);
        let lines = vec![days_line("", 31, false), week(), heading("GASTOS"), light()];
        assert_eq!(rows(&june(lines)), 1, "{words:?}");
        let lines = vec![week(), days_line("GASTOS", 31, false), light()];
        let read = june(lines);
        assert_eq!((rows(&read), asked(&read).len()), (1, 0));
        // Below other rows it says as little as a row of days.
        let lines = [heading("INGRESOS"), pay(), week(), light()];
        assert_eq!(asked(&all_year(&lines)), ["Luz inventada"]);
    }
    // Its name can be the heading.
    let lines = [heading("INGRESOS"), pay(), week("GASTOS", letters), light()];
    assert!(asked(&all_year(&lines)).is_empty());
    // With an amount or a remark it is a row, and so is one with a few letters.
    let marked = |day, cell| week("Turnos", letters).with(day, cell);
    for (line, count) in [
        (marked(4, Cell::Number("5")), 31),
        (marked(4, Cell::Text("pagado")), 31),
        (heading("Turnos").with(1, Cell::Text("L")), 1),
    ] {
        let lines = vec![days_line("GASTOS", 31, false), line];
        assert_eq!(rows(&june(lines)), count);
    }
}

fn rows(sheets: &[Sheet]) -> usize {
    read_bytes(&bytes(sheets), YEAR).unwrap().rows.len()
}

/// F103: the year of a title, in any currency, and nothing else.
#[test]
fn workbook_ac04_only_the_year_of_a_title_is_no_amount() {
    let with = |currency, name, number| {
        let above = heading(name).with(3, Cell::Number(number));
        let sheets = june(vec![above, days_line("GASTOS", 31, false), light()]);
        let mut spent = Spent::default();
        let file = open_bytes(&bytes(&sheets), "xlsx", &mut spent).unwrap();
        let (_, answers) = answered(&file, YEAR, &mut spent).ok()?;
        let go_on = &mut |_| ControlFlow::Continue(());
        let read = file.read_workbook(YEAR, currency, &answers, &mut spent, go_on);
        read.ok().map(|read| read.rows.len())
    };
    for currency in [Currency::CLP, Currency::USD] {
        for title in ["", "Planilla", "PLANILLA ENERO", "Junio"] {
            assert_eq!(with(currency, title, "2026"), Some(1), "{title}");
        }
        // Another number, or beside a name that is no title, is money.
        assert_eq!(with(currency, "Propina", "2026"), Some(2));
        assert_eq!(with(currency, "Planilla", "2000"), Some(2));
        assert_eq!(with(currency, "", "2025"), None);
        assert_eq!(with(currency, "Planilla", "20.26"), Some(2));
    }
    // So is the year itself beside another amount, or with a total.
    let year = || heading("Planilla").with(3, Cell::Number("2026"));
    for above in [
        year().with(5, Cell::Number("0")),
        year().with(TOTAL, Cell::Number("2026")),
    ] {
        let lines = vec![above, days_line("GASTOS", 31, false), light()];
        assert_eq!(rows(&june(lines)), 2);
    }
}

/// F109 and F108: what looks like a year, and one row that fits by chance.
#[test]
fn workbook_ac04_a_month_that_fits_by_chance_is_refused() {
    let july = |before: u32, lines: &[Line<'static>]| {
        let mut sheets = all_year(lines);
        sheets[7].has_days = false;
        sheets[7].before = before;
        refused(&bytes(&sheets))
    };
    let unreadable = Some(Refusal::DaysUnreadable);
    let two = |name, amount| line(name, &[(3, amount), (31, amount)]);
    let year = line("Luz inventada", &[(2, "2026")]);
    assert_eq!(july(2, &[heading("GASTOS"), year.clone()]), unreadable);
    assert_eq!(july(1, &[heading("GASTOS"), year]), None);
    // One column aside, its 31st stands where the total would, and its total after it.
    let parking = two("Estacionamiento", "500");
    assert_eq!(july(2, &[heading("GASTOS"), parking.clone()]), unreadable);
    assert_eq!(
        july(2, &[heading("GASTOS"), parking.clone(), light()]),
        unreadable
    );
    assert_eq!(july(1, &[heading("GASTOS"), parking.clone()]), None);
    // A number after the total is not another place by itself.
    let noted = light().with(TOTAL + 1, Cell::Number("7"));
    assert_eq!(july(1, &[heading("GASTOS"), noted]), None);
    // Zeros say nothing.
    let zeros = |name| line(name, &[(3, "0")]).with(TOTAL + 1, Cell::Number("0"));
    let lines = [heading("GASTOS"), light(), zeros("Pan"), zeros("Té")];
    assert_eq!(july(1, &lines), None);
    // More rows that say no than rows that say yes.
    let wrong = |name| line(name, &[(3, "5")]).with(TOTAL, Cell::Number("6"));
    let lines = [heading("GASTOS"), light(), wrong("Pan"), wrong("Té")];
    assert_eq!(july(1, &lines), unreadable);
}

/// F106: nothing that stands for an amount is left out without a word.
#[test]
fn workbook_ac04_a_cell_that_cannot_be_read_around_the_days_is_not_lost() {
    let above = |cell| {
        let sheets = june(vec![
            heading("Sueldo inventado").with(5, cell),
            days_line("GASTOS", 31, false),
            light(),
        ]);
        let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
        read.rows.iter().filter(|r| !r.issues.is_empty()).count()
    };
    let after = |cell| {
        let last = light().with(31, cell);
        let mut sheets = only(1, &[]);
        sheets[1].has_days = false;
        sheets[1].lines = vec![days_line("GASTOS", 30, false), last];
        refused(&bytes(&sheets))
    };
    for cell in [
        Cell::Formula(None),
        Cell::Text("1.2.3"),
        Cell::Text("12/13"),
    ] {
        assert_eq!(above(cell), 1);
        assert_eq!(after(cell), Some(Refusal::DaysUnreadable));
    }
    // A date in the place of an amount, too; above the days it says when.
    assert_eq!(after(Cell::Date(46_000)), Some(Refusal::DaysUnreadable));
    assert_eq!(above(Cell::Date(46_000)), 0);
    // Words, a dash and a 0 are none.
    for cell in [Cell::Text("Junio 2026"), Cell::Text("-"), Cell::Number("0")] {
        assert_eq!((above(cell), after(cell)), (0, None));
    }
}

/// F107.
#[test]
fn workbook_ac08_a_date_before_the_days_is_no_name() {
    let mut sheets = all_year(&[heading("GASTOS"), light()]);
    sheets.iter_mut().skip(1).for_each(|sheet| sheet.before = 2);
    let mut parts = parts(&sheets);
    for month in 2..=13 {
        let part = format!("xl/worksheets/month{month}.xml");
        let due = 46_000 + 30 * month;
        let date = format!("<c r=\"B3\" s=\"1\"><v>{due}</v></c><c r=\"D3\"");
        replace(&mut parts, &part, "<c r=\"D3\"", &date);
    }
    let wanted = [sure("Luz inventada", SheetPart::Expense)];
    assert_eq!(told_of(&zipped(&parts)), wanted);
}

/// F110, F111 and F112.
#[test]
fn workbook_ac13_each_kind_of_typed_sum_asks() {
    let fair = || line("Feria ficticia", &[(1, "10")]);
    // Two rows of one day.
    let lines = [
        heading("COMIDA"),
        fair(),
        line("Luz inventada", &[(1, "5")]),
        line("Gasto diario", &[(1, "15")]),
    ];
    assert_eq!(asked(&all_year(&lines)), ["Gasto diario"]);
    // Income and expenses together.
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("GASTOS"),
        light(),
        line("Todo", &[(1, "1000"), (2, "20")]),
    ];
    assert_eq!(asked(&all_year(&lines)), ["Todo"]);
    // A subtotal ends at a row of days and counts no sum below it.
    let ends = |last: Line<'static>| {
        let lines = [typed("COMIDA", "10"), fair(), last];
        let (total, sums, asks) = seen(&lines);
        (total, sums, asks.len())
    };
    assert_eq!(ends(typed("Total", "10")), (Some(-10), 24, 0));
    assert_eq!(ends(heading("OCIO")), (Some(-10), 12, 0));
    let lines = [
        typed("COMIDA", "10"),
        fair(),
        days_line("", 31, false),
        heading("GASTOS"),
        light(),
    ];
    assert_eq!(seen(&lines), (Some(-30), 12, vec![]));
    let lines = [
        typed("COMIDA", "10"),
        fair(),
        days_line("", 31, false),
        light(),
    ];
    let luz = vec!["Luz inventada".to_owned()];
    assert_eq!(seen(&lines), (Some(-30), 12, luz));
    let lines = [
        typed("COMIDA", "10"),
        fair(),
        days_line("GASTOS", 31, false),
        light(),
    ];
    assert_eq!(seen(&lines), (Some(-30), 12, vec![]));
}

/// F112: a formula with a line that doesn't move, copied to the next day.
#[test]
fn workbook_ac13_a_copy_beside_the_first_one_does_the_same() {
    let sum = heading("Suma")
        .with(1, Cell::Of("x", "10"))
        .with(2, Cell::Of("y", "5"));
    let fair = line("Feria ficticia", &[(1, "10"), (2, "5")]);
    let mut parts = parts(&all_year(&[heading("GASTOS"), fair, sum]));
    for month in 2..=13 {
        let part = format!("xl/worksheets/month{month}.xml");
        let first = "<f t=\"shared\" ref=\"B4:C4\" si=\"0\">SUM(B$3:B$3)</f>";
        replace(&mut parts, &part, "<f>x</f>", first);
        replace(&mut parts, &part, "<f>y</f>", "<f t=\"shared\" si=\"0\"/>");
    }
    let read = read_bytes(&zipped(&parts), YEAR).unwrap();
    let counts = (read.counts.sums, read.counts.unsure, read.rows.len());
    assert_eq!(counts, (12, 0, 24));
}

/// A line without a name is ordinary only with amounts and a total as the others, or with nothing.
#[test]
fn workbook_ac07_a_line_without_a_name_may_be_a_sum_that_does_not_match() {
    let below = |line: Line<'static>| {
        let lines = [heading("INGRESOS"), pay(), line, light()];
        asked(&all_year(&lines))
    };
    assert_eq!(below(typed("", "1010")), ["Luz inventada"]);
    let remark = heading("").with(TOTAL + 2, Cell::Text("ojo"));
    for ordinary in [line("", &[(4, "5")]), line("", &[]), remark] {
        assert!(below(ordinary).is_empty());
    }
}

/// What each month says of a name counts for the others too.
#[test]
fn workbook_ac07_a_name_that_is_unclear_in_one_month_leaves_the_rest_unsure() {
    let with = |other: Line<'static>, seventh: Line<'static>| {
        let sheets = year(|month| {
            let food = if month == 7 { &seventh } else { &other };
            vec![heading("INGRESOS"), pay(), food.clone(), light()]
        });
        asked(&sheets)
    };
    let row = line("Comida", &[(4, "5")]);
    assert_eq!(with(typed("Comida", "7"), row), ["Luz inventada"]);
    let sheets = year(|month| {
        let mut lines = vec![heading("INGRESOS"), pay(), heading("COMIDA")];
        match month {
            7 => lines[2] = typed("COMIDA", "99"),
            _ => lines.push(light()),
        }
        lines
    });
    assert_eq!(asked(&sheets), ["Luz inventada"]);
}

/// A title with a total, and what is in capitals and is no heading.
#[test]
fn workbook_ac07_a_title_or_a_calculated_row_says_nothing_of_the_headings() {
    let lines = [total("ENERO", "SUM(AG3:AG4)", "50"), light(), water()];
    let both = vec!["Luz inventada".to_owned(), "Agua imaginaria".to_owned()];
    assert_eq!(seen(&lines), (Some(-50), 12, both));
    let small = [heading("Ingresos"), pay(), heading("Gastos"), light()];
    let mut titled = vec![heading("PLANILLA ENERO")];
    titled.extend(small.clone());
    assert!(asked(&all_year(&titled)).is_empty());
    let mut calculated = small.to_vec();
    calculated.push(line("NETO", &[]).with(1, Cell::Of("B3-B5", "980")));
    assert_eq!(asked(&all_year(&calculated)), ["NETO"]);
}

#[test]
fn workbook_ac07_a_text_beside_a_name_may_be_a_heading() {
    let mut sheets = all_year(&[heading("INGRESOS"), pay(), light()]);
    sheets.iter_mut().skip(1).for_each(|sheet| sheet.before = 2);
    let mut parts = parts(&sheets);
    for month in 2..=13 {
        let part = format!("xl/worksheets/month{month}.xml");
        let beside = text_cell("B3", "Fijo") + "<c r=\"C3\"";
        replace(&mut parts, &part, "<c r=\"C3\"", &beside);
    }
    let labels = told_of(&zipped(&parts)).into_iter();
    let asks: Vec<_> = labels.filter(|l| l.2).map(|l| l.0).collect();
    assert_eq!(asks, ["Sueldo inventado Fijo", "Luz inventada"]);
}

/// Typed sums that hide each other, or that add up only some rows next to them.
#[test]
fn workbook_ac13_typed_sums_of_neighbouring_rows_ask() {
    let both = |name| line(name, &[(2, "20"), (3, "30")]);
    let pan = || line("Pan ficticio", &[(5, "7")]);
    let bus = || line("Bus ficticio", &[(6, "3")]);
    let of = |lines: &[Line<'static>]| {
        let mut all = vec![heading("GASTOS")];
        all.extend_from_slice(lines);
        asked(&all_year(&all))
    };
    // One above its rows and one below them.
    let around = [both("Comida"), light(), water(), both("Todo")];
    assert_eq!(of(&around), ["Comida", "Todo"]);
    let all = line("Todo", &[(1, "1000"), (2, "20"), (3, "30")]);
    let lines = [pay(), both("Comida"), light(), water(), all];
    assert_eq!(of(&lines), ["Comida", "Todo"]);
    // Of some rows, with others around them.
    let above = [bus(), both("Comida"), light(), water(), pan()];
    assert_eq!(of(&above), ["Comida"]);
    let below = [bus(), light(), water(), both("Comida"), pan()];
    assert_eq!(of(&below), ["Comida"]);
    // Two of each, and one of them all, at the top and at the end.
    let snacks = |name| line(name, &[(5, "7"), (6, "3")]);
    let every = |name| line(name, &[(2, "20"), (3, "30"), (5, "7"), (6, "3")]);
    let after = [light(), water(), both("Uno"), pan(), bus(), snacks("Dos")];
    let before = [both("Uno"), light(), water(), snacks("Dos"), pan(), bus()];
    let first = [vec![every("Mes")], after.to_vec()].concat();
    let last = [before.to_vec(), vec![every("Mes")]].concat();
    // The first of them closes the section, so what follows asks too.
    let wanted = ["Mes", "Uno", "Pan ficticio", "Bus ficticio", "Dos"];
    assert_eq!(of(&first), wanted);
    assert_eq!(of(&last), ["Uno", "Dos", "Mes"]);
    // Above other headings.
    let lines = [
        every("Mes"),
        light(),
        heading("COMIDA"),
        water(),
        pan(),
        bus(),
    ];
    assert_eq!(of(&lines), ["Mes"]);
    // A formula's subtotal is no row of them.
    let sum = both("COMIDA").with(2, Cell::Of("SUM(C5:C6)", "20"));
    let sum = sum.with(3, Cell::Of("SUM(D5:D6)", "30"));
    let lines = [every("Mes"), sum, light(), water(), pan(), bus()];
    assert_eq!(of(&lines), ["Mes"]);
    // Nor is one of a single row, above it or below it.
    let two = |name| line(name, &[(2, "20"), (5, "7")]);
    let subtotal = |formula| heading("COMIDA").with(2, Cell::Of(formula, "20"));
    let lines = [bus(), two("Mes"), subtotal("SUM(C6:C6)"), light(), pan()];
    assert_eq!(of(&lines), ["Mes"]);
    let all = line("Mes", &[(2, "20"), (3, "30"), (5, "7")]);
    let sum = subtotal("SUM(C5:C5)");
    let lines = [bus(), water(), light(), sum, pan(), all];
    assert_eq!(of(&lines), ["Mes"]);
    // One of them all that only shows once those above their rows are known.
    let trip = line("Viaje ficticio", &[(9, "4")]);
    let last = [vec![trip], last].concat();
    assert_eq!(of(&last), ["Uno", "Dos", "Mes"]);
    // A purchase and its refund don't make a sum of the same price.
    let refund = line("Devolución", &[(5, "-7")]);
    let same = line("Otra compra", &[(2, "20")]);
    assert!(of(&[bus(), pan(), refund, light(), same]).is_empty());
    // Ordinary rows: twice the same journeys, a price like another, and rows that don't touch.
    let there = |name| line(name, &[(1, "8"), (2, "8"), (3, "8")]);
    let lines = [pan(), there("Ida"), there("Vuelta"), bus()];
    assert!(of(&lines).is_empty());
    let one = line("Otra compra", &[(2, "20")]);
    assert!(of(&[pan(), light(), one, bus()]).is_empty());
    let apart = [light(), pan(), water(), bus(), both("Comida")];
    assert!(of(&apart).is_empty());
    // In income, what follows may be of the sum's part.
    let lines = [
        heading("INGRESOS"),
        pay(),
        both("Comida"),
        light(),
        water(),
        pan(),
    ];
    let asks = asked(&all_year(&lines));
    assert_eq!(asks.len(), 4, "{asks:?}");
}

/// F121: one slip, wherever it is, doesn't make amounts of the days.
#[test]
fn workbook_ac04_a_row_of_days_with_any_slip_is_refused() {
    for slip in 1..=31 {
        for wrong in [None, Some("x"), Some("44")] {
            for name in ["Detalle", ""] {
                let mut days = days_line(name, 31, false);
                days.cells.remove(&slip);
                if let Some(wrong) = wrong {
                    days = days.with(slip, Cell::Text(wrong));
                }
                let first = refused(&bytes(&june(vec![
                    days.clone(),
                    heading("GASTOS"),
                    light(),
                ])));
                // Without its last days, it is one of a shorter month.
                if slip < 29 || wrong == Some("44") {
                    assert_eq!(first, Some(Refusal::DaysUnreadable), "{slip} {wrong:?}");
                }
                if slip < 29 {
                    let mut sheets = all_year(&[heading("GASTOS"), light()]);
                    sheets[4].lines.insert(1, days);
                    let second = refused(&bytes(&sheets));
                    assert_eq!(second, Some(Refusal::DaysUnreadable), "{slip} {wrong:?}");
                }
            }
        }
    }
    // More than the days of a month are amounts, however many there are in a row.
    let many = (1..=31).fold(heading("Pan"), |line, day| {
        let amount: &'static str = Box::leak((day + 99).to_string().into_boxed_str());
        line.with(day, Cell::Number(amount))
    });
    assert_eq!(rows(&only(1, &[heading("GASTOS"), many])), 31);
    // Six in a row are, too.
    let few = (1..=6).fold(heading("Pan"), |line, day| {
        let day_s: &'static str = Box::leak((day + 10).to_string().into_boxed_str());
        line.with(day, Cell::Number(day_s))
    });
    assert_eq!(rows(&only(4, &[heading("GASTOS"), few])), 6);
}

/// F130: what follows the last day of a short month.
#[test]
fn workbook_ac04_a_short_month_may_have_a_number_after_its_last_day() {
    let april = |title| {
        let mut sheets = only(4, &[]);
        sheets[4].has_days = false;
        let mut days = days_line("", 30, true);
        days.cells.insert(31, Cell::Text(title));
        let light = light().without_total().with(31, Cell::Number("20"));
        sheets[4].lines = vec![days, heading("GASTOS"), light];
        read_bytes(&bytes(&sheets), YEAR).map(|r| r.sheet_totals[3].map(|t| t.minor))
    };
    assert_eq!(april("TOTAL 2026"), Ok(Some(-20)));
    let unreadable = ReadError::Refused(Refusal::DaysUnreadable);
    assert_eq!(april("3l"), Err(unreadable));
    // February's dates go on into March, where the others have 29, 30 and 31.
    let february = |lines: Vec<Line<'static>>| {
        let days = (1..=31).fold(heading(""), |line, day| {
            line.with(day, Cell::Date(46_053 + day))
        });
        let mut sheets = only(2, &[]);
        sheets[2].has_days = false;
        sheets[2].lines = vec![days.with(TOTAL, Cell::Text("TOTAL")), heading("GASTOS")];
        sheets[2].lines.extend(lines);
        bytes(&sheets)
    };
    let read = read_bytes(&february(vec![light()]), YEAR).unwrap();
    assert_eq!(rows_of(&read), [row(2, 2, "Luz inventada", -20)]);
    assert_eq!(read.sheet_totals[1].map(|t| t.minor), Some(-20));
    // Its own dates after a slip are not the next month's.
    let january = (1..=30).fold(heading(""), |line, day| {
        let day_s = if day > 28 { day + 1 } else { day };
        line.with(day, Cell::Date(46_022 + day_s))
    });
    let mut sheets = only(1, &[]);
    sheets[1].has_days = false;
    sheets[1].lines = vec![january, heading("GASTOS"), light()];
    let slipped = refused(&bytes(&sheets));
    assert_eq!(slipped, Some(Refusal::DaysUnreadable));
    // An amount there is of no day of the month.
    for day in 29..=31 {
        let light = line("Luz inventada", &[(day, "20")]);
        assert_eq!(
            refused(&february(vec![light])),
            Some(Refusal::DaysUnreadable)
        );
    }
}

/// F129.
#[test]
fn workbook_ac04_the_year_of_a_title_is_no_amount_without_a_row_of_days() {
    let title = |name| heading(name).with(3, Cell::Number("2026"));
    for name in ["Planilla", "", "PLANILLA JUNIO"] {
        let sheets = june(vec![title(name), heading("GASTOS"), light()]);
        let read = read_bytes(&bytes(&sheets), YEAR).unwrap();
        assert_eq!(rows_of(&read), [row(6, 2, "Luz inventada", -20)], "{name}");
        assert_eq!(asked(&sheets).len(), 0);
        assert_eq!(read.counts.numbers_outside, 1);
    }
    // Beside another name, or below the first lines, it is money.
    for lines in [
        vec![title("Propina"), heading("GASTOS"), light(), water()],
        vec![heading("GASTOS"), light(), water(), title("")],
    ] {
        assert_eq!(rows(&june(lines)), 3);
    }
}

/// F131: long texts are counted before anything is made of them, wherever they are.
#[test]
fn workbook_ac15_long_texts_anywhere_are_refused_at_once() {
    let long: &'static str = Box::leak("a".repeat(99_000).into_boxed_str());
    // On the days, and after the total.
    for column in [1, TOTAL + 1] {
        let line = light().with(column, Cell::Text(long));
        let few = only(4, &[heading("GASTOS"), line.clone()]);
        assert_eq!(refused(&bytes(&few)), None);
        let many = only(4, &vec![line; 30]);
        assert_eq!(refused(&bytes(&many)), Some(Refusal::NotATable));
    }
    // Before looking for the days, which no sheet has.
    let mut sheets = year(|_| vec![heading(long); 2]);
    sheets.iter_mut().for_each(|sheet| sheet.has_days = false);
    assert_eq!(refused(&bytes(&sheets)), Some(Refusal::NotATable));
}

/// F132: a coincidence says little when most rows state no total.
#[test]
fn workbook_ac04_a_month_that_mostly_states_no_total_is_refused() {
    let july = |before: u32, lines: &[Line<'static>]| {
        let mut sheets = all_year(&[heading("GASTOS"), light()]);
        sheets[7].has_days = false;
        sheets[7].before = before;
        sheets[7].lines = lines.to_vec();
        refused(&bytes(&sheets))
    };
    let unreadable = Some(Refusal::DaysUnreadable);
    let parking = || line("Estacionamiento", &[(3, "500"), (31, "500")]).without_total();
    let lines = [heading("GASTOS"), parking(), light().without_total()];
    assert_eq!(july(2, &lines), unreadable);
    // Where it should be, most rows say so and one says nothing.
    let lines = [heading("GASTOS"), light(), water(), pay().without_total()];
    assert_eq!(july(1, &lines), None);
    // A formula without a result says nothing either.
    let silent = |line: Line<'static>| line.with(TOTAL, Cell::Formula(None));
    let lines = [heading("GASTOS"), light(), silent(water()), silent(pay())];
    assert_eq!(july(1, &lines), unreadable);
}

/// F137: marks are no weekdays, and neither is a line with a total.
#[test]
fn workbook_ac04_marks_on_the_days_are_no_weekdays() {
    let marks = |name, words: &[&'static str], count| {
        let days = (1..=count).zip(words.iter().cycle());
        days.fold(heading(name), |line, (day, word)| {
            line.with(day, Cell::Text(word))
        })
    };
    let bad = |lines: &[Line<'static>]| {
        let read = read_bytes(&bytes(&only(4, lines)), YEAR).unwrap();
        let bad = read.rows.iter().filter(|r| !r.issues.is_empty());
        bad.count()
    };
    let cost = Cell::Number("40000");
    let gym = |words: &[&'static str]| marks("Gimnasio", words, 8).with(TOTAL, cost);
    for words in [&["x"] as &[_], &["L", "M", "X", "J", "V", "S", "D"], &["d"]] {
        assert_eq!(
            bad(&[heading("GASTOS"), gym(words), light()]),
            8,
            "{words:?}"
        );
    }
    for words in [
        &["x"] as &[_],
        &["M"],
        &["L", "J"],
        &["D", "S", "V", "J", "X", "M", "L"],
    ] {
        let health = marks("Gastos medicos", words, 14);
        let lines = [heading("INGRESOS"), pay(), health, water()];
        assert_eq!(bad(&lines), 14, "{words:?}");
    }
    // A week without its weekend, or that starts on any day, still is one; so is one whose
    // total is a formula's 0 or has no result.
    let words = ["V", "S", "D", "L", "M", "M", "J"];
    for total in [Cell::Number("0"), Cell::Formula(None), Cell::Text("TOTAL")] {
        let mut week = marks("", &words, 31).with(TOTAL, total);
        assert_eq!(bad(&[week.clone(), heading("GASTOS"), light()]), 0);
        for day in 1..=31 {
            if [2, 3].contains(&(day % 7)) {
                week.cells.remove(&day);
            }
        }
        assert_eq!(bad(&[week, heading("GASTOS"), light()]), 0);
    }
}

/// F122: a row that matches others by chance is still one of the rows of a sum.
#[test]
fn workbook_ac13_a_typed_sum_asks_though_one_of_its_rows_matches_by_chance() {
    let first = |name, amount| line(name, &[(1, amount)]);
    let bills = || {
        vec![
            heading("GASTOS"),
            first("Colegio", "50000"),
            first("Luz", "10000"),
            first("Agua", "20000"),
            first("Internet", "30000"),
            first("Arriendo", "400000"),
        ]
    };
    let mut lines = bills();
    lines.push(first("Gastado", "510000"));
    assert_eq!(asked(&all_year(&lines)), ["Internet", "Gastado"]);
    // Above them, too.
    let mut lines = bills();
    lines.insert(1, first("Gastado", "510000"));
    assert_eq!(asked(&all_year(&lines)), ["Gastado", "Internet"]);
    // With a sum that is one, besides the one by chance.
    let mut lines = bills();
    lines.push(first("Cuentas", "510000"));
    lines.push(first("Feria", "7000"));
    lines.push(first("Pan", "800"));
    lines.push(first("Gastado", "517800"));
    let asks = asked(&all_year(&lines));
    let wanted = ["Internet", "Cuentas", "Gastado"];
    assert!(
        wanted.iter().all(|name| asks.iter().any(|a| a == name)),
        "{asks:?}"
    );
    // Of an earlier section, with others between.
    let mut lines = bills();
    lines.extend([heading("COMIDA"), line("Pan", &[(3, "800")]), light()]);
    lines.push(first("Las cuentas", "510000"));
    assert_eq!(asked(&all_year(&lines)), ["Internet", "Las cuentas"]);
    // Of all the expenses, with income between.
    let mut lines = bills();
    lines.extend([heading("INGRESOS"), pay(), heading("OTROS GASTOS"), light()]);
    lines.push(line("Lo gastado", &[(1, "510000"), (2, "20")]));
    assert_eq!(asked(&all_year(&lines)), ["Internet", "Lo gastado"]);
}

/// F123: a section of one row has a subtotal that is like any other price.
#[test]
fn workbook_ac13_a_typed_sum_asks_over_the_subtotal_of_one_row() {
    let on = |name, day, amount| line(name, &[(day, amount)]);
    let all = |name| line(name, &[(1, "3000"), (5, "300000"), (7, "30000")]);
    let rows = [
        heading("COMIDA"),
        on("Pan", 1, "1000"),
        on("Feria", 1, "2000"),
        on("Suma comida", 1, "3000"),
        heading("CUENTAS"),
        on("Luz", 7, "10000"),
        on("Agua", 7, "20000"),
        on("Suma cuentas", 7, "30000"),
        heading("CASA"),
        on("Arriendo", 5, "300000"),
        on("Suma casa", 5, "300000"),
    ];
    let last = [rows.to_vec(), vec![all("Gastado")]].concat();
    let wanted = ["Suma comida", "Suma cuentas", "Gastado"];
    assert_eq!(asked(&all_year(&last)), wanted);
    let first = [vec![heading("GASTOS"), all("Gastado")], rows.to_vec()].concat();
    let asks = asked(&all_year(&first));
    assert!(asks.iter().any(|name| name == "Gastado"), "{asks:?}");
    // Two purchases of one price are still two purchases.
    let lines = [
        heading("CASA"),
        on("Pan", 5, "700"),
        on("Té", 5, "700"),
        light(),
    ];
    assert!(asked(&all_year(&lines)).is_empty());
}

/// F124: a sum is one though a cell of its rows can't be read, or their parts of a peso are lost.
#[test]
fn workbook_ac13_a_typed_sum_asks_though_a_cell_is_unread_or_rounded() {
    let on = |name, day, amount| line(name, &[(day, amount)]);
    let of = |lines: &[Line<'static>]| {
        let lines = [vec![heading("GASTOS")], lines.to_vec()].concat();
        asked(&all_year(&lines))
    };
    for cell in [Cell::Text("5OO"), Cell::Formula(None)] {
        let spoiled = || heading("Agua").with(2, cell).with(TOTAL, Cell::Number("0"));
        let rows = [on("Pan", 1, "1000"), on("Luz", 1, "2000"), spoiled()];
        let spent = line("Gastado", &[(1, "3000"), (2, "500")]);
        let asks = of(&[rows.to_vec(), vec![spent.clone()]].concat());
        assert!(asks.iter().any(|name| name == "Gastado"), "{asks:?}");
        let asks = of(&[vec![spent.clone()], rows.to_vec()].concat());
        assert!(asks.iter().any(|name| name == "Gastado"), "{asks:?}");
        // Of an earlier section.
        let later = [heading("OTROS"), on("Tag", 9, "7"), on("Té", 9, "5"), spent];
        let asks = of(&[rows.to_vec(), later.to_vec()].concat());
        assert!(asks.iter().any(|name| name == "Gastado"), "{asks:?}");
        // A row on the same day as the unread cell is no sum for that.
        let rent = on("Arriendo", 2, "90000");
        let asks = of(&[rows.to_vec(), vec![rent]].concat());
        assert!(asks.iter().all(|name| name != "Arriendo"), "{asks:?}");
    }
    let half = |name, amount| {
        let number = Cell::Number(amount);
        heading(name).with(1, number).with(TOTAL, number)
    };
    let halves = [half("Pan", "1000.5"), half("Luz", "1000.5")];
    let with = |amount| of(&[halves.to_vec(), vec![on("Gastado", 1, amount)]].concat());
    // As the cells have it, or as they show it.
    assert_eq!(with("2001"), ["Gastado"]);
    assert_eq!(with("2002"), ["Gastado"]);
    assert!(with("2004").is_empty());
    assert!(with("2000").is_empty());
    // Whole pesos are never near enough.
    let whole = [
        on("Pan", 1, "1000"),
        on("Luz", 1, "2000"),
        on("Té", 1, "3001"),
    ];
    assert!(of(&whole).is_empty());
}

/// However many ways there are of adding up some rows, few are tried.
#[test]
fn workbook_ac15_rows_that_add_up_in_many_ways_take_no_time() {
    let text = |n: usize| &*Box::leak(n.to_string().into_boxed_str());
    // Pairs of one price, and something negative that lets any sum go on.
    let pair = |n: usize| line("Pan", &[(1, text(1_000 + n / 2)), (2, "-1")]);
    let pairs: Vec<Line<'static>> = (0..9_999).map(pair).collect();
    let equal = vec![line("Pan", &[(1, "1")]); 19_999];
    for lines in [pairs, equal] {
        let bytes = bytes(&only(4, &lines));
        let started = std::time::Instant::now();
        assert_eq!(refused(&bytes), None);
        let took = started.elapsed().as_secs();
        assert!(took < 60, "{took} s");
    }
    // More amounts than rows are allowed aren't even compared.
    let many = vec![line("Pan", &[(1, "1"), (2, "-1")]); 10_001];
    assert_eq!(refused(&bytes(&only(4, &many))), Some(Refusal::TooManyRows));
}

/// What tells a sum from a price, each by itself.
#[test]
fn workbook_ac13_each_thing_that_proves_a_typed_sum_counts() {
    let on = |name, day, amount| line(name, &[(day, amount)]);
    let of = |lines: &[Line<'static>]| {
        let lines = [vec![heading("GASTOS")], lines.to_vec()].concat();
        asked(&all_year(&lines))
    };
    let bus = || on("Bus", 6, "3");
    // Its own cell can't be read on one day.
    let spent = on("Gastado", 1, "3000").with(2, Cell::Text("5OO"));
    let pan = line("Pan", &[(1, "1000"), (2, "5")]);
    let rows = [bus(), pan, on("Feria", 1, "2000"), spent, light()];
    assert_eq!(of(&rows), ["Gastado"]);
    // It was rounded itself.
    let part = |name, amount| {
        let number = Cell::Number(amount);
        heading(name).with(1, number).with(TOTAL, number)
    };
    let feria = || on("Feria", 1, "2000");
    let rows = [
        bus(),
        part("Pan", "1000.4"),
        feria(),
        part("Gastado", "3000.5"),
        light(),
    ];
    assert_eq!(of(&rows), ["Gastado"]);
    // A refund takes back what another row had over it.
    let rows = [
        bus(),
        on("Reembolso", 1, "-300"),
        on("Pan", 1, "1000"),
        on("Gastado", 1, "700"),
        light(),
    ];
    assert_eq!(of(&rows), ["Gastado"]);
    // One of its two rows only has a cell that can't be read.
    let pan = line("Pan", &[(1, "1000"), (3, "500")]);
    let water = heading("Agua")
        .with(2, Cell::Text("5OO"))
        .with(TOTAL, Cell::Number("0"));
    let spent = line("Gastado", &[(1, "1000"), (2, "500"), (3, "500")]);
    // Either of the two that match could be the sum.
    let rows = [bus(), pan, water, spent, light()];
    assert_eq!(of(&rows), ["Pan", "Gastado"]);
    // Of an earlier section, whose amounts were rounded.
    let later = || [heading("OTROS"), bus(), light()];
    let halves = [part("Pan", "1000.5"), part("Feria", "1000.5")];
    let rows = [
        halves.to_vec(),
        later().to_vec(),
        vec![on("Gastado", 1, "2001")],
    ]
    .concat();
    assert_eq!(of(&rows), ["Gastado"]);
    // Or that has two rows, though one before it has the same days in one.
    let trip = [heading("VIAJE"), on("Tren", 8, "4"), heading("COMIDA")];
    let food = [&trip[..], &[on("Pan", 1, "1000"), feria()]].concat();
    let rows = [
        vec![on("Arriendo", 1, "3000")],
        food.to_vec(),
        later().to_vec(),
    ]
    .concat();
    let rows = [rows, vec![on("Gastado", 1, "3000")]].concat();
    assert_eq!(of(&rows), ["Gastado"]);
}
