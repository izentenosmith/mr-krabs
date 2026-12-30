//! The library builds a whole style for each `<xf>` of an XLSX, with a copy of its font's name and
//! of its number format, so a file of 2 KB could take all the memory (N-535).

use std::io::{Cursor, Read, Write};

use mrk_import::statement::*;
use pretty_assertions::assert_eq;

use crate::support::*;

const STYLES: &str = "xl/styles.xml";
/// As long as [`STYLES`]: put in its place once the archive is made.
const STAND_IN: &str = "xl/st-in-.xml";

/// `account.xlsx` with other parts, each under its name, in place of its styles.
pub fn with_parts(parts: &[(&str, &str)]) -> Vec<u8> {
    let original = fixture("account-xlsx").bytes();
    let mut archive = zip::ZipArchive::new(Cursor::new(original)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let name = part.name().unwrap().into_owned();
        if parts.iter().all(|(replaced, _)| *replaced != name) && name != STYLES {
            let mut content = Vec::new();
            part.read_to_end(&mut content).unwrap();
            out.start_file(name, options).unwrap();
            out.write_all(&content).unwrap();
        }
    }
    for (name, content) in parts {
        out.start_file(*name, options).unwrap();
        out.write_all(content.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// `account.xlsx` with another part in place of one of its own.
pub fn with_part(name: &str, content: &str) -> Vec<u8> {
    with_parts(&[(STYLES, &original_styles()), (name, content)])
}

/// Names a part as an ordinary writer refuses to.
fn renamed(mut file: Vec<u8>, name: &str) -> Vec<u8> {
    assert_eq!(name.len(), STAND_IN.len());
    let mut found = 0;
    for at in 0..=file.len() - name.len() {
        if file[at..].starts_with(STAND_IN.as_bytes()) {
            file[at..at + name.len()].copy_from_slice(name.as_bytes());
            found += 1;
        }
    }
    assert_eq!(found, 2, "once in the file and once in its directory");
    file
}

pub fn original_styles() -> String {
    let original = fixture("account-xlsx").bytes();
    let mut archive = zip::ZipArchive::new(Cursor::new(original)).unwrap();
    let mut styles = String::new();
    let mut part = archive.by_name(STYLES).unwrap();
    part.read_to_string(&mut styles).unwrap();
    styles
}

fn style_sheet(fonts: &str, styles: &str) -> String {
    format!(
        "<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <fonts>{fonts}</fonts><cellXfs>{styles}</cellXfs></styleSheet>"
    )
}

fn many_styles() -> String {
    style_sheet("", &"<xf/>".repeat(1_000_000))
}

/// The marks inside the name would end the tag for a reader that doesn't know of quotes.
fn long_font_name() -> String {
    let font = format!(
        "<!-- ' --><font><name val=\"{}\"/></font>",
        "n>".repeat(25_000)
    );
    style_sheet(&font, &"<xf fontId=\"0\"/>".repeat(10_000))
}

pub fn open_xlsx(bytes: &[u8]) -> (Option<Refusal>, Spent) {
    let mut spent = Spent::default();
    let refusal = open_bytes(bytes, "xlsx", &mut spent).err();
    (refusal, spent)
}

fn assert_stopped(file: &[u8], what: &str) {
    let (refusal, spent) = open_xlsx(file);
    assert_eq!(refusal, Some(Refusal::NotATable), "{what}");
    // One style more at the most.
    let most = MAX_STYLE_BYTES + 200_000;
    assert!(
        (MAX_STYLE_BYTES..most).contains(&spent.style_bytes),
        "{what}: {spent:?}"
    );
    assert_eq!(spent.cells, 0, "{what}: no sheet was read");
}

#[test]
fn ac20_a_million_empty_styles_are_not_kept() {
    let file = with_parts(&[(STYLES, &many_styles())]);
    assert!(file.len() < 100_000, "{} bytes", file.len());
    assert_stopped(&file, "a million styles");
}

#[test]
fn ac20_a_long_font_name_is_not_copied_into_every_style() {
    let file = with_parts(&[(STYLES, &long_font_name())]);
    assert!(file.len() < 100_000, "{} bytes", file.len());
    assert_stopped(&file, "a long font name");
}

#[test]
fn ac20_the_styles_counted_are_the_ones_the_library_opens() {
    let (hostile, good) = (long_font_name(), original_styles());
    for name in ["xl/Styles.XML", "XL/STYLES.xml"] {
        assert_stopped(&with_parts(&[(name, &hostile)]), name);
        assert_stopped(&with_parts(&[(name, &hostile), (STYLES, &good)]), name);
        assert_stopped(&with_parts(&[(STYLES, &good), (name, &hostile)]), name);
    }
    let backslash = with_parts(&[(STAND_IN, &hostile)]);
    assert_stopped(&renamed(backslash, "xl\\styles.xml"), "a backslash");

    // Twice the very same name is refused whichever comes first: if the count passes, the library
    // doesn't open it.
    for parts in [
        [(STYLES, &good), (STAND_IN, &hostile)],
        [(STAND_IN, &hostile), (STYLES, &good)],
        [(STAND_IN, &good), (STYLES, &good)],
    ] {
        let parts = parts.map(|(name, content)| (name, content.as_str()));
        let (refusal, spent) = open_xlsx(&renamed(with_parts(&parts), STYLES));
        let is_refused = matches!(refusal, Some(Refusal::Damaged | Refusal::NotATable));
        assert!(is_refused && spent.cells == 0, "{refusal:?} {spent:?}");
    }
}

#[test]
fn ac20_a_file_with_65_000_ordinary_styles_is_read() {
    let account = fixture("account-xlsx");
    let style = "<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" \
                 applyAlignment=\"1\"><alignment horizontal=\"center\" vertical=\"center\"/></xf>";
    let end = "</cellXfs>";
    let styles = original_styles();
    assert_eq!(styles.matches(end).count(), 1);
    let styles = styles.replace(end, &(style.repeat(65_000) + end));
    let layout = layout(&account);
    let file = with_parts(&[(STYLES, &styles)]);
    let statement = read(&file, "xlsx", &mapping(layout), layout.currency).unwrap();
    assert_eq!(seen(&statement), expected(&account));
}

#[test]
fn ac20_no_more_shared_texts_than_a_full_sheet_uses() {
    assert_eq!(MAX_SHARED_TEXTS, 5_120_000);
    let name = "xl/sharedStrings.xml";
    let part = |count: usize| {
        let texts = "<si/>".repeat(count);
        format!(
            "<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">{texts}</sst>"
        )
    };
    let limit = usize::try_from(MAX_SHARED_TEXTS).unwrap();
    let styles = original_styles();
    let with_texts = |count| with_parts(&[(STYLES, &styles), (name, &part(count))]);

    let (_, spent) = open_xlsx(&with_texts(limit));
    assert_eq!(spent.shared_texts, MAX_SHARED_TEXTS);
    assert!(spent.cells > 0, "its sheet was read");

    let (refusal, spent) = open_xlsx(&with_texts(2 * limit));
    assert_eq!(refusal, Some(Refusal::NotATable));
    assert_eq!((spent.shared_texts, spent.cells), (MAX_SHARED_TEXTS + 1, 0));
    assert_eq!(
        open_xlsx(&with_texts(limit + 1)).0,
        Some(Refusal::NotATable)
    );
}

#[test]
fn ac18_what_is_neither_sheets_nor_shared_texts_has_its_own_limit() {
    let styles = original_styles();
    let with_spaces = |spaces: usize| {
        let padding = " ".repeat(spaces);
        with_parts(&[(STYLES, &styles), ("docProps/more.xml", &padding)])
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(with_spaces(0))).unwrap();
    let others: u64 = (0..archive.len())
        .map(|index| {
            let part = archive.by_index(index).unwrap();
            let name = part.name().unwrap().into_owned();
            let is_sheet = name.contains("worksheets/") || name.ends_with("sharedStrings.xml");
            if is_sheet { 0 } else { part.size() }
        })
        .sum();
    let room = usize::try_from(MAX_OTHER_BYTES - others).unwrap();
    assert_eq!(open_xlsx(&with_spaces(room)).0, None);
    assert_eq!(
        open_xlsx(&with_spaces(room + 1)).0,
        Some(Refusal::NotATable)
    );
}

/// `account.xlsx` with everything of `xl/` in `xl/worksheets/`, as its first relationship says in
/// the words of `target`, and with some spaces in one of its parts.
fn moved(target: &str, padded: &str, spaces: usize) -> Vec<u8> {
    moved_to(target, padded, spaces, |name| {
        name.replacen("xl/", "xl/worksheets/", 1)
    })
}

/// The same with a target of two marks: the library takes the folder up to the last `/`, and then
/// reads `\\` as one too. Its styles have the spaces.
pub fn moved_beside(spaces: usize) -> Vec<u8> {
    let target = "xl/worksheets/a\\workbook.xml";
    moved_to(target, STYLES, spaces, |name| match name {
        "xl/workbook.xml" => "xl/worksheets/a/workbook.xml".into(),
        "xl/_rels/workbook.xml.rels" => "xl/worksheets/_rels/a/workbook.xml.rels".into(),
        other => other.replacen("xl/", "xl/worksheets/", 1),
    })
}

fn moved_to(target: &str, padded: &str, spaces: usize, to: fn(&str) -> String) -> Vec<u8> {
    let original = fixture("account-xlsx").bytes();
    let mut archive = zip::ZipArchive::new(Cursor::new(original)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut is_padded = false;
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut content = String::new();
        part.read_to_string(&mut content).unwrap();
        if name == "_rels/.rels" {
            assert!(content.contains("\"xl/workbook.xml\""));
            content = content.replace("\"xl/workbook.xml\"", &format!("\"{target}\""));
        }
        if name == padded {
            is_padded = true;
            content += &" ".repeat(spaces);
        }
        out.start_file(to(&name), zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(content.as_bytes()).unwrap();
    }
    assert!(is_padded, "{padded}");
    out.finish().unwrap().into_inner()
}

#[test]
fn ac18_a_workbook_kept_among_the_sheets_counts_as_what_it_is() {
    let too_many = usize::try_from(MAX_OTHER_BYTES).unwrap();
    for target in [
        "xl/worksheets/workbook.xml",
        "/XL/Worksheets/workbook.xml",
        "xl/&#119;orksheets/workbook.xml",
        // Without a name, the library looks for `workbook.xml`.
        "xl/worksheets/",
    ] {
        for part in [
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/styles.xml",
        ] {
            assert_eq!(open_xlsx(&moved(target, part, 0)).0, None, "{target}");
            let refusal = open_xlsx(&moved(target, part, too_many)).0;
            assert_eq!(refusal, Some(Refusal::NotATable), "{target}, {part}");
        }
        let sheet = "xl/worksheets/sheet1.xml";
        assert_eq!(open_xlsx(&moved(target, sheet, too_many)).0, None);
    }
}
