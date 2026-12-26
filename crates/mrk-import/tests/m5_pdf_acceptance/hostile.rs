//! Small PDFs that would cost a reader far more than their size.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mrk_fixtures::{PdfExtra, PdfLayout as Written, PdfObject, PdfOptions, pdf_of, pdf_statement};
use mrk_import::statement::*;
use pretty_assertions::assert_eq;
use proptest::prelude::*;

use crate::support::*;

fn with(extra: PdfExtra) -> Vec<u8> {
    let options = PdfOptions {
        extra: vec![extra],
        ..PdfOptions::default()
    };
    pdf_statement(Written::AccountTwo, &options).bytes
}

/// A file with `count` of something reaches `limit` and is read; with one more it is refused.
fn assert_limit(limit: u64, extra: fn(usize) -> PdfExtra, count: fn(&Spent) -> u64) {
    // What the file has without them, but for the list, page or stream that holds them.
    let (read, spent) = read_with(&with(extra(1)), None);
    assert!(read.is_ok(), "{:?} is read", extra(1));
    let most = usize::try_from(limit - (count(&spent) - 1)).unwrap();

    let (read, spent) = read_with(&with(extra(most)), None);
    assert_eq!((read.err(), count(&spent)), (None, limit));
    let (read, spent) = read_with(&with(extra(most + 1)), None);
    // It stops there: nothing beyond the limit is read.
    assert_eq!(
        (read.err(), count(&spent)),
        (Some(Refusal::NotATable), limit + 1)
    );
}

#[test]
fn ac24_a_file_over_10_mb_is_refused() {
    let padded = |bytes: u64| {
        let mut file = pdf_statement(Written::AccountTwo, &PdfOptions::default()).bytes;
        let end = file.split_off(file.len() - 6);
        file.resize(usize::try_from(bytes).unwrap() - end.len(), b'\n');
        file.extend(end);
        file
    };
    assert_eq!(refusal(&padded(MAX_BYTES), None), None);
    let over = refusal(&padded(MAX_BYTES + 1), None);
    assert_eq!(over, Some(Refusal::TooLarge));
}

#[test]
fn ac24_a_file_over_its_pages_is_refused() {
    assert_limit(MAX_PAGES, PdfExtra::Pages, |s| s.pages);
}

#[test]
fn ac24_a_file_over_its_objects_is_refused() {
    assert_limit(MAX_OBJECTS, PdfExtra::Objects, |s| s.objects);
}

#[test]
fn ac24_a_file_over_its_values_is_refused() {
    assert_limit(MAX_VALUES, PdfExtra::Values, |s| s.values);
}

#[test]
fn ac24_a_file_that_unpacks_to_too_much_is_refused() {
    assert_limit(MAX_PDF_UNPACKED_BYTES, PdfExtra::Unpacked, |s| {
        s.unpacked_bytes
    });
}

#[test]
fn ac24_a_file_with_lists_too_deep_is_refused() {
    let deep = |depth: u32| {
        refusal(
            &with(PdfExtra::Depth(usize::try_from(depth).unwrap())),
            None,
        )
    };
    assert_eq!(deep(MAX_DEPTH), None);
    assert_eq!(deep(MAX_DEPTH + 1), Some(Refusal::NotATable));
    assert_eq!(deep(1_000_000), Some(Refusal::NotATable));
}

#[test]
fn ac24_a_file_over_its_rows_is_refused() {
    let of = |rows: u32| {
        let options = PdfOptions {
            many: Some(usize::try_from(rows).unwrap()),
            ..PdfOptions::default()
        };
        read_with(&pdf_statement(Written::AccountTwo, &options).bytes, None).0
    };
    let most = of(MAX_ROWS).map(|(_, statement)| statement.rows.len());
    assert_eq!(most, Ok(20_000));
    assert_eq!(of(MAX_ROWS + 1).err(), Some(Refusal::TooManyRows));
}

/// One page whose parts are given: its list of pages, and its content.
fn looping(pages: &str, content: PdfObject) -> Vec<u8> {
    pdf_of(
        &[
            PdfObject::plain("<</Type /Catalog /Pages 2 0 R>>"),
            PdfObject::plain(pages),
            PdfObject::plain("<</Type /Page /Parent 2 0 R /Contents 4 0 R /Resources 5 0 R>>"),
            content,
            PdfObject::plain("5 0 R"),
        ],
        None,
    )
}

/// The file's index says that the one before it is itself, or another that says the same.
fn index_before_itself() -> Vec<u8> {
    let file = pdf_statement(Written::AccountTwo, &PdfOptions::default()).bytes;
    let text: String = file.iter().map(|b| char::from(*b)).collect();
    let start = text.rfind("startxref\n").unwrap() + 10;
    let offset: String = text[start..].lines().next().unwrap().into();
    let text = text.replace("trailer\n<<", &format!("trailer\n<</Prev {offset} "));
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect()
}

#[test]
fn ac25_a_file_that_points_to_itself_ends() {
    const ONE_PAGE: &str = "<</Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792]>>";
    let nothing = || PdfObject::stream("", "");
    let many_times = format!("[{}]", "6 0 R ".repeat(10_000));
    let mut repeated = vec![
        PdfObject::plain("<</Type /Catalog /Pages 2 0 R>>"),
        PdfObject::plain(ONE_PAGE),
        PdfObject::plain(format!(
            "<</Type /Page /Parent 2 0 R /Contents {many_times}>>"
        )),
    ];
    repeated.extend([PdfObject::plain("null"), PdfObject::plain("null")]);
    repeated.push(PdfObject::stream("", " ".repeat(10_000)));

    let files = [
        (
            "pages inside themselves",
            looping("<</Type /Pages /Count 1 /Kids [2 0 R]>>", nothing()),
            Some(Refusal::Damaged),
        ),
        (
            "content that is itself",
            looping(ONE_PAGE, PdfObject::plain("4 0 R")),
            Some(Refusal::Damaged),
        ),
        (
            "one stream many times",
            pdf_of(&repeated, None),
            Some(Refusal::NotATable),
        ),
        // Every object is where it says.
        ("an index before itself", index_before_itself(), None),
    ];
    for (name, file, wanted) in files {
        let (tell, told) = mpsc::channel();
        thread::spawn(move || tell.send(refusal(&file, None)));
        // Far more than it takes: only a reader that never ends gets here.
        let reason = told.recv_timeout(Duration::from_secs(60));
        assert_eq!(reason, Ok(wanted), "{name}");
    }
}

#[test]
fn ac26_scripts_links_and_other_files_change_nothing() {
    let options = PdfOptions {
        extra: vec![PdfExtra::Actions],
        ..PdfOptions::default()
    };
    for layout in LAYOUTS {
        let plain = assert_reads(layout, &PdfOptions::default());
        assert!(assert_reads(layout, &options) == plain);
    }
}

/// One page that draws `content`, with a font of one byte and one of two.
fn drawing(content: &str, map: &str, widths: &str) -> Vec<u8> {
    pdf_of(
        &[
            PdfObject::plain("<</Type /Catalog /Pages 2 0 R>>"),
            PdfObject::plain("<</Type /Pages /Count 1 /Kids [3 0 R]>>"),
            PdfObject::plain(
                "<</Type /Page /Parent 2 0 R /Contents 4 0 R \
                 /Resources <</Font <</F1 5 0 R /F2 6 0 R>>>>>>",
            ),
            PdfObject::stream("", content),
            PdfObject::plain(
                "<</Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding>>",
            ),
            PdfObject::plain(
                "<</Type /Font /Subtype /Type0 /Encoding /Identity-H /DescendantFonts [7 0 R] \
                 /ToUnicode 8 0 R>>",
            ),
            PdfObject::plain(format!("<</Type /Font /W [{widths}]>>")),
            PdfObject::stream("", map),
        ],
        None,
    )
}

#[test]
fn a_page_with_too_many_letters_is_refused() {
    let of = |count: u64| {
        let letters = "A".repeat(usize::try_from(count).unwrap());
        let page = drawing(&format!("BT /F1 1 Tf ({letters}) Tj ET"), "", "");
        let (read, spent) = read_with(&page, None);
        (read.err(), spent.letters)
    };
    assert_eq!(of(MAX_LETTERS), (Some(Refusal::UnknownLayout), MAX_LETTERS));
    let over = (Some(Refusal::NotATable), MAX_LETTERS + 1);
    assert_eq!(of(MAX_LETTERS + 1), over);
}

#[test]
fn a_number_at_the_end_of_its_range_is_no_panic() {
    let largest = [u64::MAX.to_string(), u32::MAX.to_string()];
    for number in &largest {
        for widths in [format!("{number} [1 2 3]"), format!("0 {number} 500")] {
            let map = "1 beginbfrange <00000000> <FFFFFFFF> <FFFF> endbfrange";
            let page = drawing("BT /F2 9 Tf <0001FFFF> Tj ET", map, &widths);
            assert!(refusal(&page, None).is_some());
        }
        let text = String::from_utf8_lossy(&drawing("", "", "")).into_owned();
        let index = text.find("xref\n0 9").unwrap();
        let mut file = drawing("", "", "");
        file.splice(index + 5..index + 6, number.bytes());
        assert!(refusal(&file, None).is_some());
    }
}

fn any_drawing() -> impl Strategy<Value = String> {
    let number = prop_oneof![
        Just("0".to_owned()),
        Just("-9223372036854".to_owned()),
        Just("9223372036854.7".to_owned()),
        (-900_i32..900).prop_map(|n| n.to_string()),
    ];
    let word = prop::sample::select(vec![
        "q",
        "Q",
        "cm",
        "BT",
        "ET",
        "Tm",
        "Td",
        "TD",
        "T*",
        "Tc",
        "Tw",
        "Tz",
        "TL",
        "Tj",
        "TJ",
        "'",
        "\"",
        "/F1",
        "/F2",
        "Tf",
        "(FECHA)",
        "<00010002>",
        "[",
        "]",
        "ID",
        " EI ",
        "<<",
        ">>",
    ]);
    let part = prop_oneof![3 => number, 2 => word.prop_map(str::to_owned)];
    prop::collection::vec(part, 0..60).prop_map(|parts| parts.join(" "))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn whatever_a_page_draws_is_no_panic(content in any_drawing(), map in any_drawing()) {
        let _ = refusal(&drawing(&content, &map, "1 [500 500]"), None);
    }

    #[test]
    fn a_file_with_some_other_bytes_is_no_panic(
        layout in 0..4_usize,
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6),
        is_locked in any::<bool>(),
    ) {
        let options = if is_locked { locked(PdfOptions::default()) } else { PdfOptions::default() };
        let mut file = pdf_statement(LAYOUTS[layout].0, &options).bytes;
        for (at, byte) in changes {
            let at = at.index(file.len());
            file[at] = byte;
        }
        let _ = refusal(&file, Some(&password(PASSWORD)));
    }
}
