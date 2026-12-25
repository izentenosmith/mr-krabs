//! Which sheet of a workbook is taken for the statement.

use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::support::*;
use crate::xls;

/// Two texts side by side.
fn note(texts: [&str; 2]) -> Vec<u8> {
    [xls::label(0, 0, texts[0]), xls::label(0, 1, texts[1])].concat()
}

fn xls_of(sheets: &[(&str, Vec<u8>)]) -> Vec<u8> {
    xls::container("Workbook", &xls::workbook(&[], sheets))
}

/// The same in XLSX, which the library reads by another way.
fn xlsx_of(sheets: &[(&str, &str)]) -> Vec<u8> {
    crate::hostile::workbook_of(sheets)
}

fn suggested(bytes: &[u8], extension: &str) -> (Option<String>, SourceFile, MappingDraft) {
    let file = open_bytes(bytes, extension, &mut Spent::default()).unwrap();
    let draft = file.suggest().unwrap();
    (draft.sheet.clone(), file, draft)
}

pub const MOVEMENTS: &str = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>01/11/2026</t></is></c>\
    <c r=\"B1\" t=\"inlineStr\"><is><t>Tienda Ficticia</t></is></c><c r=\"C1\"><v>-990</v></c></row>";
const COVER: &str = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Resumen</t></is></c>\
    <c r=\"B1\" t=\"inlineStr\"><is><t>al 30/11/2026</t></is></c></row>";
const DATED: &str = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>30/11/2026</t></is></c></row>";
const BLANK: &str = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t> </t></is></c></row>";

#[test]
fn ac14_the_first_sheet_with_movements_is_suggested() {
    for above in [
        note(["Resumen", "Cuenta"]),
        note([" ", " "]),
        note(["30/11/2026", "Corte"]),
    ] {
        let sheets = [
            ("Portada", above),
            ("Movimientos", xls::statement()),
            ("Otra", xls::statement()),
        ];
        let (sheet, file, draft) = suggested(&xls_of(&sheets), "xls");
        assert_eq!(sheet.as_deref(), Some("Movimientos"));
        assert_eq!(file.sheets(), ["Portada", "Movimientos", "Otra"]);
        let mapping = draft.complete().unwrap();
        let statement = read(&xls_of(&sheets), "xls", &mapping, Currency::CLP).unwrap();
        assert_eq!(statement.rows.len(), 2);

        // Recognised by its titles there too, and with nothing to say when only the cover is left.
        let mut spent = Spent::default();
        let titles = file.titles(&mapping, &mut spent).unwrap();
        let found = file.locate(&mapping, &titles, &mut spent).unwrap();
        assert_eq!(found.sheet.as_deref(), Some("Movimientos"));
    }
    for above in [COVER, DATED, BLANK] {
        let file = xlsx_of(&[("Portada", above), ("Movimientos", MOVEMENTS)]);
        assert_eq!(suggested(&file, "xlsx").0.as_deref(), Some("Movimientos"));
    }
}

#[test]
fn ac14_without_movements_the_first_sheet_with_something_is_suggested() {
    let sheets = [("Vacia", Vec::new()), ("Nota", note(["Resumen", "Cuenta"]))];
    assert_eq!(
        suggested(&xls_of(&sheets), "xls").0.as_deref(),
        Some("Nota")
    );
    let file = xlsx_of(&[("Vacia", BLANK), ("Nota", COVER), ("Otra", COVER)]);
    assert_eq!(suggested(&file, "xlsx").0.as_deref(), Some("Nota"));
}

#[test]
fn ac27_a_statement_on_another_sheet_is_read_where_its_name_says() {
    let sheets = [
        ("Antes", xls::statement()),
        ("Ahora", {
            let movement = [
                xls::number(1, 0, 1, &xls::FIRST_OF_NOVEMBER),
                xls::label(1, 1, "Tienda Imaginaria"),
                xls::shorts(1, 2, &[-70, 5]),
            ];
            [xls::titles(), movement.concat()].concat()
        }),
    ];
    let bytes = xls_of(&sheets);
    let (sheet, file, draft) = suggested(&bytes, "xls");
    assert_eq!(sheet.as_deref(), Some("Antes"));
    let now = Mapping {
        sheet: Some("Ahora".into()),
        ..draft.complete().unwrap()
    };
    let statement = read(&bytes, "xls", &now, Currency::CLP).unwrap();
    let minor: Vec<_> = statement
        .rows
        .iter()
        .map(|r| r.amount.unwrap().minor)
        .collect();
    assert_eq!(minor, [-70]);
    let mut spent = Spent::default();
    let titles = file.titles(&now, &mut spent).unwrap();
    let found = file.locate(&now, &titles, &mut spent).unwrap();
    assert_eq!(found.sheet.as_deref(), Some("Ahora"));
}

#[test]
fn ac14_a_sheet_that_is_no_table_hides_no_statement() {
    let wide = "<row r=\"1\"><c r=\"IW1\"><v>1</v></c></row>";
    let dated = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>30/11/2026</t></is></c>\
                 <c r=\"B1\" t=\"inlineStr\"><is><t>Tienda Ficticia</t></is></c></row>";
    let file = xlsx_of(&[("Datos", wide), ("Movimientos", MOVEMENTS)]);
    assert_eq!(suggested(&file, "xlsx").0.as_deref(), Some("Movimientos"));
    // Without movements anywhere else, the reason stands: they may be in the one refused.
    for other in [COVER, dated] {
        let file = xlsx_of(&[("Datos", wide), ("Cuenta", other)]);
        assert_eq!(refusal(&file, "xlsx", None), Some(Refusal::NotATable));
    }
}

#[test]
fn ac14_a_sheet_whose_amount_is_asked_for_is_still_the_first_one() {
    // A minus and no sign, and nothing that says which is a charge.
    let asked = format!(
        "{MOVEMENTS}{}",
        MOVEMENTS.replace("-990", "500").replace("1\"", "2\"")
    );
    let file = xlsx_of(&[("Portada", DATED), ("Cuenta", &asked), ("Otra", MOVEMENTS)]);
    let (sheet, _, draft) = suggested(&file, "xlsx");
    assert_eq!((sheet.as_deref(), draft.amount), (Some("Cuenta"), None));
}
