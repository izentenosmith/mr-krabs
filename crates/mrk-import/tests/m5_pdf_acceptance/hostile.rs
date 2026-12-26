//! Small PDFs that would cost a reader far more than their size.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mrk_fixtures::{PdfExtra, PdfLayout as Written, PdfObject, PdfOptions, pdf_of, pdf_statement};
use mrk_import::statement::*;
use pretty_assertions::assert_eq;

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
