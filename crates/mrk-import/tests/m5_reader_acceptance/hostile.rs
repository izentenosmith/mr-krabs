//! Small files that cost the library, or the reader, far more than their size.

use std::io::{Cursor, Write};
use std::time::Instant;

use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::styles::{moved_beside, open_xlsx, with_parts};
use crate::support::*;
use crate::xls;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const SHEET: &str = "xl/worksheets/sheet1.xml";

pub fn sheet(rows: &str) -> String {
    format!("<worksheet xmlns=\"{MAIN}\"><sheetData>{rows}</sheetData></worksheet>")
}

/// `account.xlsx` with these sheets, which are all the same part.
fn sharing(target: &str, sheets: usize, part: Option<(&str, &str)>) -> Vec<u8> {
    let relations = format!(
        "<Relationships xmlns=\"{PACKAGE}\"><Relationship Id=\"r1\" \
         Type=\"{RELATIONS}/worksheet\" Target=\"{target}\"/></Relationships>"
    );
    let listed: String = (1..=sheets)
        .map(|n| format!("<sheet name=\"H{n}\" sheetId=\"{n}\" r:id=\"r1\"/>"))
        .collect();
    let workbook = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\"><sheets>{listed}</sheets></workbook>"
    );
    let mut parts = vec![
        ("xl/workbook.xml", workbook.as_str()),
        ("xl/_rels/workbook.xml.rels", relations.as_str()),
    ];
    parts.extend(part);
    with_parts(&parts)
}

/// A workbook with these sheets: the name of each, and its rows.
pub fn workbook_of(sheets: &[(&str, &str)]) -> Vec<u8> {
    let (mut listed, mut relations, mut parts) = (String::new(), String::new(), Vec::new());
    for (n, (name, rows)) in (1..).zip(sheets) {
        listed += &format!("<sheet name=\"{name}\" sheetId=\"{n}\" r:id=\"r{n}\"/>");
        relations += &format!(
            "<Relationship Id=\"r{n}\" Type=\"{RELATIONS}/worksheet\" \
             Target=\"worksheets/other{n}.xml\"/>"
        );
        parts.push((format!("xl/worksheets/other{n}.xml"), sheet(rows)));
    }
    parts.push((
        "xl/workbook.xml".into(),
        format!(
            "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\"><sheets>{listed}</sheets></workbook>"
        ),
    ));
    parts.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!("<Relationships xmlns=\"{PACKAGE}\">{relations}</Relationships>"),
    ));
    let parts: Vec<(&str, &str)> = parts.iter().map(|(n, c)| (&**n, &**c)).collect();
    with_parts(&parts)
}

#[test]
fn ac20_a_long_target_that_many_sheets_share_is_refused() {
    let long = format!("worksheets/{}.xml", "a".repeat(1_000_000));
    // Not `damaged`, which the library answers once it has copied it for each sheet.
    let refusal = open_xlsx(&sharing(&long, 400, None)).0;
    assert_eq!(refusal, Some(Refusal::NotATable));
    let shared = open_xlsx(&sharing("worksheets/sheet1.xml", 400, None)).0;
    assert_eq!(shared, None);
}

#[test]
fn ac20_a_blank_text_counts_each_time_it_is_used() {
    let texts = format!(
        "<sst xmlns=\"{MAIN}\"><si><t xml:space=\"preserve\">{}</t></si></sst>",
        " ".repeat(50_000)
    );
    let cells = "<c r=\"A1\" t=\"s\"><v>0</v></c>".repeat(10);
    let rows = sheet(&format!("<row r=\"1\">{cells}</row>"));
    let (refusal, spent) = open_xlsx(&with_parts(&[
        ("xl/sharedStrings.xml", &texts),
        (SHEET, &rows),
    ]));
    assert_eq!((refusal, spent.text_bytes), (None, 500_000));

    let blank = xls::label(0, 0, &" ".repeat(5_000)).repeat(10);
    let file = xls::container("Workbook", &xls::workbook(&[], &[("Hoja1", blank)]));
    let mut spent = Spent::default();
    open_bytes(&file, "xls", &mut spent).unwrap();
    assert_eq!(spent.text_bytes, 50_000);
}

#[test]
fn ac20_no_more_cells_than_a_full_sheet_has() {
    // Always the same place, so that nothing else limits them.
    let row = format!(
        "<row r=\"1\">{}</row>",
        "<c r=\"A1\"><f/></c>".repeat(1_000)
    );
    let with_cells = |thousands: usize| {
        let rows = sheet(&row.repeat(thousands));
        open_xlsx(&with_parts(&[(SHEET, &rows)]))
    };
    let (refusal, spent) = with_cells(5_120);
    assert_eq!((refusal, spent.cells), (None, MAX_CELLS));
    let (refusal, spent) = with_cells(5_121);
    assert_eq!(
        (refusal, spent.cells),
        (Some(Refusal::NotATable), MAX_CELLS + 1)
    );
}

#[test]
fn ac18_what_is_beside_a_workbook_counts_whatever_the_marks_of_its_folder() {
    let too_many = usize::try_from(MAX_OTHER_BYTES).unwrap();
    assert_eq!(open_xlsx(&moved_beside(0)).0, None);
    let refusal = open_xlsx(&moved_beside(too_many)).0;
    assert_eq!(refusal, Some(Refusal::NotATable));
}

#[test]
fn ac16_a_doctype_is_refused_in_a_part_of_any_name() {
    let rows = sheet("<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>");
    let with_doctype = format!("<?xml version=\"1.0\"?><!DOCTYPE worksheet>{rows}");
    for name in ["sheet9.xml", "sheet9.dat"] {
        let (target, part) = (
            format!("worksheets/{name}"),
            format!("xl/worksheets/{name}"),
        );
        let good = sharing(&target, 1, Some((&part, &rows)));
        assert_eq!(open_xlsx(&good).0, None, "{name}");
        let bad = sharing(&target, 1, Some((&part, &with_doctype)));
        assert_eq!(open_xlsx(&bad).0, Some(Refusal::Damaged), "{name}");
    }
}

#[test]
fn ac20_a_long_shared_formula_costs_nothing_in_an_xlsx_either() {
    let with_formula = |length: usize| {
        let formula = format!("1{}", "+1".repeat(length));
        let rows: String = (1..=2_000)
            .map(|n| {
                let formula = match n {
                    1 => format!("<f t=\"shared\" ref=\"A1:A2000\" si=\"0\">{formula}</f>"),
                    _ => "<f t=\"shared\" si=\"0\"/>".to_owned(),
                };
                format!("<row r=\"{n}\"><c r=\"A{n}\">{formula}<v>7</v></c></row>")
            })
            .collect();
        let (refusal, spent) = open_xlsx(&with_parts(&[(SHEET, &sheet(&rows))]));
        (refusal, spent.text_bytes, spent.cells)
    };
    assert_eq!(with_formula(1), (None, 2_000, 2_000));
    // Written out for each cell it would be 20 GB: the clock only tells that it wasn't.
    let start = Instant::now();
    assert_eq!(with_formula(5_000_000), (None, 2_000, 2_000));
    let took = start.elapsed();
    assert!(took.as_secs() < 20, "{took:?}");
}

#[test]
fn ac20_a_record_in_too_many_pieces_is_refused() {
    let with_pieces = |pieces: usize| {
        let texts = [
            xls::record(0x00FC, &[0; 8]),
            xls::record(0x003C, &[]).repeat(pieces),
        ];
        let sheets = [("Hoja1", xls::statement())];
        let file = xls::container("Workbook", &xls::workbook(&texts.concat(), &sheets));
        refusal(&file, "xls", None)
    };
    assert_eq!(with_pieces(10_000), None);
    assert_eq!(with_pieces(10_001), Some(Refusal::NotATable));
}

#[test]
fn ac04_a_code_page_nobody_uses_does_not_matter() {
    let page = xls::record(0x0042, &850u16.to_le_bytes());
    let records = xls::workbook(&page, &[("Hoja1", xls::statement())]);
    xls::assert_two_movements(&xls::container("Workbook", &records));
}

#[test]
fn ac25_an_xls_says_true_and_says_when_a_result_is_an_error() {
    // Its value, and whether it is an error.
    let cells = [
        xls::number(0, 0, 1, &xls::FIRST_OF_NOVEMBER),
        xls::cell(0x0205, 0, 1, 0, &[1, 0]),
        xls::cell(0x0205, 0, 2, 0, &[0x2A, 1]),
    ];
    let file = xls::container(
        "Workbook",
        &xls::workbook(&[], &[("Hoja1", cells.concat())]),
    );
    let mapping = Mapping {
        sheet: None,
        encoding: None,
        delimiter: None,
        header_row: 0,
        date: 0,
        date_format: DateFormat::DayMonthYear,
        description: 1,
        amount: AmountColumns::Single {
            column: 2,
            charges: ChargeSign::Negative,
        },
        decimal: ',',
        category: None,
        installment: None,
        balance: None,
    };
    let statement = read(&file, "xls", &mapping, Currency::CLP).unwrap();
    let row = &statement.rows[0];
    let issues: Vec<_> = row.issues.iter().map(|i| (i.code, i.field)).collect();
    assert_eq!(row.description, "true");
    assert_eq!(issues, [(IssueCode::FormulaNoResult, Field::Amount)]);
}

#[test]
fn ac22_a_record_cut_at_any_length_is_read_or_refused() {
    // Each kind of record with a cell, whole but shorter than it should be.
    let kinds = [
        0x0006, 0x0203, 0x0204, 0x0205, 0x00BD, 0x00FD, 0x027E, 0x0207,
    ];
    for kind in kinds {
        for length in 0..16 {
            let cut = xls::record(kind, &vec![0; length]);
            let records = xls::workbook(&[], &[("Hoja1", [xls::statement(), cut].concat())]);
            let file = xls::container("Workbook", &records);
            // A panic of ours would end the test here.
            let _ = open_bytes(&file, "xls", &mut Spent::default());
        }
    }
}

#[test]
fn ac20_a_part_is_unpacked_only_up_to_the_limit() {
    let mut file = fixture("over-100mb-unpacked-xlsx").bytes().to_vec();
    // A wrong checksum in each entry of the list at the end: seen only by who reads a part whole.
    let entries: Vec<usize> = (0..file.len() - 4)
        .filter(|at| file[*at..].starts_with(b"PK\x01\x02"))
        .collect();
    let largest = entries
        .into_iter()
        .max_by_key(|at| u32::from_le_bytes(file[at + 24..at + 28].try_into().unwrap()))
        .unwrap();
    file[largest + 16] ^= 1;
    let refusal = open_bytes(&file, "xlsx", &mut Spent::default()).unwrap_err();
    assert_eq!(refusal, Refusal::TooLargeUnpacked);
}

#[test]
fn ac21_a_file_without_dates_says_whether_it_may_have_them() {
    for (csv, wanted) in [
        ("03-nov-2026;Tienda Ficticia;-990\n", Refusal::NoDates),
        ("Detalle;Monto\n", Refusal::NoRows),
    ] {
        let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
        assert!(file.suggest().unwrap().date.is_none(), "{csv}");
        assert_eq!(file.without_dates(), wanted, "{csv}");
    }
}

/// `with_parts` and one more part, put before the others or after them.
fn with_bytes(parts: &[(&str, &str)], extra: &[(&str, &[u8])]) -> Vec<u8> {
    let original = with_parts(parts);
    let mut archive = zip::ZipArchive::new(Cursor::new(original)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        out.raw_copy_file(archive.by_index(index).unwrap()).unwrap();
    }
    for (name, content) in extra {
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(*name, options).unwrap();
        out.write_all(content).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn roots(relations: &[(&str, &str)]) -> String {
    let relations: String = (1..)
        .zip(relations)
        .map(|(n, (kind, target))| {
            format!("<Relationship Id=\"r{n}\" Type=\"{kind}\" Target=\"{target}\"/>")
        })
        .collect();
    format!("<Relationships xmlns=\"{PACKAGE}\">{relations}</Relationships>")
}

#[test]
fn ac20_a_second_list_of_parts_hides_no_workbook() {
    let document = format!("{RELATIONS}/officeDocument");
    let long = format!("worksheets/{}.xml", "a".repeat(1_000_000));
    let listed: String = (1..=400)
        .map(|n| format!("<sheet name=\"H{n}\" sheetId=\"{n}\" r:id=\"r1\"/>"))
        .collect();
    let book = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\"><sheets>{listed}</sheets></workbook>"
    );
    let relations = roots(&[(&format!("{RELATIONS}/worksheet"), &long)]);
    let hidden = roots(&[(&document, "xl/book.xml")]);
    for name in ["_RELS/.rels", "_rels\\.rels"] {
        let file = with_bytes(
            &[],
            &[
                (name, hidden.as_bytes()),
                ("xl/book.xml", book.as_bytes()),
                ("xl/_rels/book.xml.rels", relations.as_bytes()),
            ],
        );
        assert_eq!(open_xlsx(&file).0, Some(Refusal::NotATable), "{name}");
    }
}

#[test]
fn ac03_a_saved_preview_picture_does_not_matter() {
    let package = "http://schemas.openxmlformats.org/package/2006/relationships/metadata";
    let relations = roots(&[
        (&format!("{package}/thumbnail"), "docProps/thumbnail.jpeg"),
        (&format!("{RELATIONS}/officeDocument"), "xl/workbook.xml"),
    ]);
    let file = with_bytes(
        &[("_rels/.rels", &relations)],
        &[("docProps/thumbnail.jpeg", b"\xFF\xD8\xFF\xE0 <\x00\x10")],
    );
    assert_eq!(open_xlsx(&file).0, None);
}

#[test]
fn ac18_the_links_of_a_sheet_are_not_copied_for_each_sheet() {
    let links = " ".repeat(3_600_000);
    let relations = format!("{}{links}", roots(&[]));
    let file = with_bytes(
        &[],
        &[("xl/worksheets/_rels/sheet1.xml.rels", relations.as_bytes())],
    );
    assert_eq!(open_xlsx(&file).0, None);
    let sheets = sharing("worksheets/sheet1.xml", 60, None);
    let mut archive = zip::ZipArchive::new(Cursor::new(sheets)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        out.raw_copy_file(archive.by_index(index).unwrap()).unwrap();
    }
    let options = zip::write::SimpleFileOptions::default();
    let name = "xl/worksheets/_rels/sheet1.xml.rels";
    out.start_file(name, options).unwrap();
    out.write_all(relations.as_bytes()).unwrap();
    let file = out.finish().unwrap().into_inner();
    assert_eq!(open_xlsx(&file).0, None);
}

#[test]
fn ac20_many_pieces_are_not_joined_once_for_each_sheet() {
    let texts = [
        xls::record(0x00FC, &[0; 8]),
        xls::record(0x003C, &[]).repeat(10_000),
    ]
    .concat();
    let names: Vec<String> = (0..300).map(|n| format!("H{n}")).collect();
    let one = xls::shorts(0, 0, &[7, 8]);
    let sheets: Vec<(&str, Vec<u8>)> = names.iter().map(|n| (&**n, one.clone())).collect();
    let file = xls::container("Workbook", &xls::workbook(&texts, &sheets));
    let mut spent = Spent::default();
    let opened = open_bytes(&file, "xls", &mut spent);
    assert!(opened.is_ok());
    assert!(
        spent.moved_bytes <= MAX_MOVED_BYTES,
        "{}",
        spent.moved_bytes
    );
    // Many such records are too much for one opening.
    let file = xls::container("Workbook", &xls::workbook(&texts.repeat(40), &sheets[..1]));
    let refusal = open_bytes(&file, "xls", &mut Spent::default()).err();
    assert_eq!(refusal, Some(Refusal::NotATable));
}

#[test]
fn ac22_a_column_past_the_last_one_is_refused() {
    // Two numbers from the last column a record can say.
    let last = u16::MAX.to_le_bytes();
    let content = [&[0, 0][..], &last, &[0; 12], &last].concat();
    let numbers = xls::record(0x00BD, &content);
    let file = xls::container("Workbook", &xls::workbook(&[], &[("Hoja1", numbers)]));
    let refusal = open_bytes(&file, "xls", &mut Spent::default()).err();
    assert_eq!(refusal, Some(Refusal::NotATable));
}
