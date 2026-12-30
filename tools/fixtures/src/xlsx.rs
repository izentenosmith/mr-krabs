//! Tables to XLSX, written as XML so that an amount is only ever text.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::archive::{self, Entry};
use crate::statement::Value;
use crate::{Date, text};

#[derive(Default)]
pub(crate) struct Sheet<'a> {
    pub(crate) name: &'a str,
    pub(crate) lines: &'a [Vec<Value>],
    pub(crate) notes: &'a [Note],
    /// Rows and columns, from A1, where even an empty cell has its style.
    pub(crate) styled: (usize, usize),
}

/// A cell's note. Counted from 0.
pub(crate) struct Note {
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) text: String,
}

/// Who wrote every note.
const AUTHOR: &str = "Persona Imaginaria";

/// What does not come from the cells.
#[derive(Clone, Copy, Default)]
pub(crate) struct Options {
    /// Decimals of the currency.
    pub(crate) decimals: u8,
    pub(crate) dates_from_1904: bool,
    /// The workbook that formulas call `[1]`.
    pub(crate) external_link: Option<&'static str>,
}

/// One file inside the XLSX.
pub(crate) struct Part {
    pub(crate) name: String,
    pub(crate) xml: String,
}

pub(crate) const FIRST_SHEET: &str = "xl/worksheets/sheet1.xml";

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const CONTENT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

pub(crate) fn write(sheets: &[Sheet], options: Options) -> Vec<u8> {
    zip(&parts(sheets, options))
}

pub(crate) fn zip(parts: &[Part]) -> Vec<u8> {
    archive::write(&entries(parts))
}

pub(crate) fn entries(parts: &[Part]) -> Vec<Entry> {
    let entry = |part: &Part| Entry::new(&part.name, part.xml.as_bytes());
    parts.iter().map(entry).collect()
}

pub(crate) fn parts(sheets: &[Sheet], options: Options) -> Vec<Part> {
    let mut strings = Strings::default();
    let mut parts = Vec::new();
    let mut add = |name: &str, xml: String| {
        parts.push(Part {
            name: name.into(),
            xml: format!("{HEADER}{xml}"),
        });
    };

    let sheet_names: Vec<String> = (1..=sheets.len())
        .map(|n| format!("sheet{n}.xml"))
        .collect();
    let mut types = String::new();
    let mut listed = String::new();
    let mut relations = String::new();
    for (index, (sheet, file)) in sheets.iter().zip(&sheet_names).enumerate() {
        let id = index + 1;
        let name = escape(sheet.name);
        let _ = write!(
            types,
            "<Override PartName=\"/xl/worksheets/{file}\" ContentType=\"{CONTENT}.worksheet+xml\"/>"
        );
        let _ = write!(
            listed,
            "<sheet name=\"{name}\" sheetId=\"{id}\" r:id=\"rId{id}\"/>"
        );
        relations += &relation(
            &format!("rId{id}"),
            "worksheet",
            &format!("worksheets/{file}"),
        );
        if !sheet.notes.is_empty() {
            let _ = write!(
                types,
                "<Override PartName=\"/xl/comments{id}.xml\" ContentType=\"{CONTENT}.comments+xml\"/>"
            );
        }
    }
    for (id, kind) in [("rIdStyles", "styles"), ("rIdStrings", "sharedStrings")] {
        relations += &relation(id, kind, &format!("{kind}.xml"));
        let _ = write!(
            types,
            "<Override PartName=\"/xl/{kind}.xml\" ContentType=\"{CONTENT}.{kind}+xml\"/>"
        );
    }
    let mut links = "";
    if options.external_link.is_some() {
        links = "<externalReferences><externalReference r:id=\"rIdLink\"/></externalReferences>";
        relations += &relation("rIdLink", "externalLink", "externalLinks/externalLink1.xml");
        let _ = write!(
            types,
            "<Override PartName=\"/xl/externalLinks/externalLink1.xml\" \
             ContentType=\"{CONTENT}.externalLink+xml\"/>"
        );
    }

    add(
        "[Content_Types].xml",
        format!(
            "<Types xmlns=\"{PACKAGE}/content-types\">\
             <Default Extension=\"rels\" \
             ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Override PartName=\"/xl/workbook.xml\" ContentType=\"{CONTENT}.sheet.main+xml\"/>\
             {types}</Types>"
        ),
    );
    add(
        "_rels/.rels",
        relationships(&relation("rId1", "officeDocument", "xl/workbook.xml")),
    );
    let calendar = if options.dates_from_1904 {
        "<workbookPr date1904=\"1\"/>"
    } else {
        "<workbookPr/>"
    };
    add(
        "xl/workbook.xml",
        format!(
            "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\">{calendar}\
             <sheets>{listed}</sheets>{links}</workbook>"
        ),
    );
    add("xl/_rels/workbook.xml.rels", relationships(&relations));
    for (index, (sheet, file)) in sheets.iter().zip(&sheet_names).enumerate() {
        let xml = sheet_xml(sheet, options, &mut strings);
        add(&format!("xl/worksheets/{file}"), xml);
        if !sheet.notes.is_empty() {
            let notes = format!("comments{}.xml", index + 1);
            let relation = relation("rId1", "comments", &format!("../{notes}"));
            let relations = format!("xl/worksheets/_rels/{file}.rels");
            add(&relations, relationships(&relation));
            add(&format!("xl/{notes}"), notes_xml(sheet.notes));
        }
    }
    add("xl/styles.xml", styles());
    add("xl/sharedStrings.xml", strings.xml());
    if let Some(target) = options.external_link {
        add("xl/externalLinks/externalLink1.xml", external_link());
        let target = escape(target);
        add(
            "xl/externalLinks/_rels/externalLink1.xml.rels",
            relationships(&format!(
                "<Relationship Id=\"rId1\" Type=\"{RELATIONS}/externalLinkPath\" \
                 Target=\"{target}\" TargetMode=\"External\"/>"
            )),
        );
    }
    parts
}

fn relation(id: &str, kind: &str, target: &str) -> String {
    format!("<Relationship Id=\"{id}\" Type=\"{RELATIONS}/{kind}\" Target=\"{target}\"/>")
}

fn relationships(relations: &str) -> String {
    format!("<Relationships xmlns=\"{PACKAGE}/relationships\">{relations}</Relationships>")
}

fn external_link() -> String {
    format!(
        "<externalLink xmlns=\"{MAIN}\"><externalBook xmlns:r=\"{RELATIONS}\" r:id=\"rId1\">\
         <sheetNames><sheetName val=\"Hoja1\"/></sheetNames></externalBook></externalLink>"
    )
}

/// Style 0 is general, style 1 is a date.
fn styles() -> String {
    format!(
        "<styleSheet xmlns=\"{MAIN}\">\
         <fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill>\
         <fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/>\
         </cellStyleXfs>\
         <cellXfs count=\"2\">\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
         <xf numFmtId=\"14\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" \
         applyNumberFormat=\"1\"/></cellXfs></styleSheet>"
    )
}

/// Each with its author's line first, as a spreadsheet saves it.
fn notes_xml(notes: &[Note]) -> String {
    let mut comments = String::new();
    for Note { line, column, text } in notes {
        let at = format!("{}{}", column_name(*column), line + 1);
        let text = escape(text);
        let _ = write!(
            comments,
            "<comment ref=\"{at}\" authorId=\"0\"><text><r><rPr><b/></rPr><t>{AUTHOR}:</t></r>\
             <r><t xml:space=\"preserve\">\n{text}</t></r></text></comment>"
        );
    }
    format!(
        "<comments xmlns=\"{MAIN}\"><authors><author>{AUTHOR}</author></authors>\
         <commentList>{comments}</commentList></comments>"
    )
}

fn sheet_xml(sheet: &Sheet, options: Options, strings: &mut Strings) -> String {
    let (styled_rows, styled_columns) = sheet.styled;
    let mut rows = String::new();
    for index in 0..sheet.lines.len().max(styled_rows) {
        let row = index + 1;
        let line = sheet.lines.get(index).map_or(&[][..], Vec::as_slice);
        let styled = if index < styled_rows {
            styled_columns
        } else {
            0
        };
        let mut cells = String::new();
        for column in 0..line.len().max(styled) {
            let at = format!("{}{row}", column_name(column));
            match line.get(column) {
                None | Some(Value::Empty) if column < styled => {
                    let _ = write!(cells, "<c r=\"{at}\" s=\"0\"/>");
                }
                Some(value) => cells += &cell(&at, value, options, strings),
                None => {}
            }
        }
        if !cells.is_empty() {
            let _ = write!(rows, "<row r=\"{row}\">{cells}</row>");
        }
    }
    format!("<worksheet xmlns=\"{MAIN}\"><sheetData>{rows}</sheetData></worksheet>")
}

fn cell(at: &str, value: &Value, options: Options, strings: &mut Strings) -> String {
    match value {
        Value::LongFormula { .. } => panic!("only an .xls has these"),
        Value::Empty => String::new(),
        Value::Text(text) => {
            let index = strings.index(text);
            format!("<c r=\"{at}\" t=\"s\"><v>{index}</v></c>")
        }
        Value::Repeated { text, times } => {
            let index = strings.index(&text.repeat(*times));
            format!("<c r=\"{at}\" t=\"s\"><v>{index}</v></c>")
        }
        Value::Amount(minor) => {
            let number = number(*minor, options.decimals);
            format!("<c r=\"{at}\"><v>{number}</v></c>")
        }
        Value::Date(date) => {
            let serial = serial(*date, options.dates_from_1904);
            format!("<c r=\"{at}\" s=\"1\"><v>{serial}</v></c>")
        }
        Value::Number(number) => format!("<c r=\"{at}\"><v>{number}</v></c>"),
        Value::Formula { formula, saved } => {
            let formula = escape(formula);
            let saved = saved.map_or(String::new(), |minor| {
                format!("<v>{}</v>", number(minor, options.decimals))
            });
            format!("<c r=\"{at}\"><f>{formula}</f>{saved}</c>")
        }
    }
}

/// As a spreadsheet saves it: a decimal point and no zeros at the end.
pub(crate) fn number(minor: i64, decimals: u8) -> String {
    let text = text::amount(minor, decimals, '.', None);
    if decimals == 0 {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Days since the calendar's start. Good from March 1900.
pub(crate) fn serial(date: Date, from_1904: bool) -> i32 {
    let start = if from_1904 {
        Date::constant(1904, 1, 1)
    } else {
        Date::constant(1899, 12, 30)
    };
    (date - start).get_days()
}

/// 0 is `A`, 26 is `AA`.
fn column_name(index: usize) -> String {
    let letter = |n: usize| char::from(b'A' + u8::try_from(n % 26).expect("a letter"));
    if index < 26 {
        letter(index).into()
    } else {
        column_name(index / 26 - 1) + &letter(index).to_string()
    }
}

/// Every different text once, as spreadsheets save them.
#[derive(Default)]
struct Strings {
    indexes: HashMap<String, usize>,
    items: String,
}

impl Strings {
    fn index(&mut self, text: &str) -> usize {
        if let Some(index) = self.indexes.get(text) {
            return *index;
        }
        let index = self.indexes.len();
        self.indexes.insert(text.into(), index);
        let _ = write!(
            self.items,
            "<si><t xml:space=\"preserve\">{}</t></si>",
            escape(text)
        );
        index
    }

    fn xml(&self) -> String {
        let count = self.indexes.len();
        let items = &self.items;
        format!("<sst xmlns=\"{MAIN}\" uniqueCount=\"{count}\">{items}</sst>")
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_columns_like_a_spreadsheet() {
        let names = [0, 25, 26, 51, 52, 701, 702].map(column_name);
        assert_eq!(names, ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    }

    #[test]
    fn numbers_drop_the_zeros_a_spreadsheet_would_not_save() {
        assert_eq!(number(-4_590, 2), "-45.9");
        assert_eq!(number(100_000, 2), "1000");
        assert_eq!(number(100_000, 0), "100000");
        assert_eq!(number(0, 2), "0");
    }
}
