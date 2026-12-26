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

/// A file with `pad` before its index, which has `heads` too: objects from 1000, each where it
/// says inside `pad`.
fn padded(pad: &str, heads: &[usize]) -> Vec<u8> {
    let mut file = drawing("", "", "");
    let find = |file: &[u8], word: &[u8]| {
        let mut places = file.windows(word.len());
        places.position(|w| w == word).unwrap()
    };
    let index = find(&file, b"xref\n0 ");
    let place = |head: &usize| format!("{:010} 00000 n\r\n", index + head);
    let places: String = heads.iter().map(place).collect();
    let places = format!("1000 {}\n{places}", heads.len());
    let trailer = find(&file, b"trailer");
    file.splice(trailer..trailer, places.bytes());
    file.truncate(find(&file, b"startxref"));
    file.splice(index..index, pad.bytes());
    file.extend(format!("startxref\n{}\n%%EOF", index + pad.len()).bytes());
    file
}

/// A file whose index is a stream, with `count` objects packed in one: each is a text that holds
/// all the ones after it.
fn packed_inside_each_other(count: usize, letters: usize) -> Vec<u8> {
    let heads: String = (0..count).map(|i| format!("{} {i} ", 10 + i)).collect();
    let texts = "(".repeat(count) + &"x".repeat(letters) + &")".repeat(count);
    let mut file = format!(
        "%PDF-1.5\n1 0 obj\n<</N {count} /First {} /Length {}>>\nstream\n{heads}{texts}\n\
         endstream\nendobj\n",
        heads.len(),
        heads.len() + texts.len(),
    )
    .into_bytes();
    let index = file.len();
    let entry = |kind: u8, at: u32| [&[kind][..], &at.to_be_bytes()].concat();
    let mut entries = entry(1, 9);
    entries.extend((0..count).flat_map(|_| entry(2, 1)));
    let keys = format!(
        "/W [1 4 0] /Index [1 1 10 {count}] /Length {}",
        entries.len()
    );
    file.extend(format!("2 0 obj\n<<{keys}>>\nstream\n").bytes());
    file.extend(entries);
    file.extend(format!("\nendstream\nendobj\nstartxref\n{index}\n%%EOF").bytes());
    file
}

/// Rows of more than a byte to a column would be cut in the wrong places.
#[test]
fn differences_of_another_kind_are_refused() {
    for (kind, wanted) in [
        ("/Colors 2", Refusal::NotATable),
        ("/BitsPerComponent 16", Refusal::NotATable),
        // The usual ones, named.
        ("/Colors 5 0 R /BitsPerComponent 6 0 R", Refusal::NoText),
    ] {
        let how = format!("/DecodeParms <</Predictor 12 /Columns 4 {kind}>>");
        let mut objects = [
            "<</Pages 2 0 R>>",
            "<</Kids [3 0 R]>>",
            "<</Contents 4 0 R>>",
        ]
        .map(PdfObject::plain)
        .to_vec();
        objects.push(PdfObject::stream(how, [0; 10]));
        objects.extend(["1", "8"].map(PdfObject::plain));
        let reason = refusal(&pdf_of(&objects, None), None);
        assert_eq!(reason, Some(wanted), "{kind}");
    }
}

/// After every number a `0 R` may come. Looked for past all the spaces, this would take minutes.
#[test]
fn what_follows_a_number_is_looked_for_only_nearby() {
    let far = format!("7 0 obj 1 2 {}x\n", " ".repeat(1_000_000));
    let far = padded(&far, &[0; 50_000]);
    assert_eq!(refusal(&far, None), Some(Refusal::NoText));

    let objects = ["<</Pages 2     0     R>>", "<</Kids [3 0 R]>>", "<<>>"];
    let near = pdf_of(&objects.map(PdfObject::plain), None);
    assert_eq!(refusal(&near, None), Some(Refusal::NoText));
}

/// Each letter far from the last is a text of its own, and each text is looked at in turn.
#[test]
fn a_line_of_too_many_texts_is_refused() {
    let line = |texts: usize| {
        let text = "x".repeat(texts);
        let content = format!("/F1 1 Tf 9 Tc BT 1 0 0 1 0 700 Tm ({text}) Tj ET");
        refusal(&drawing(&content, "", ""), None)
    };
    assert_eq!(line(1_000), Some(Refusal::UnknownLayout));
    assert_eq!(line(1_001), Some(Refusal::NotATable));
}

#[test]
fn what_is_read_many_times_counts_each_time() {
    const ONE_PAGE: &str = "<</Type /Pages /Count 1 /Kids [3 0 R]>>";
    const LONG: usize = 1_000_000;
    let long = "a".repeat(LONG);
    let texts: String = (0..100).map(|i| format!("{} 0 obj (", 1000 + i)).collect();
    let inside = format!("{texts}{long}{}\n", ")".repeat(100));
    let starts: Vec<usize> = texts.match_indices("1").map(|(at, _)| at).collect();
    let starts: Vec<usize> = starts.into_iter().filter(|at| at % 12 == 0).collect();
    assert_eq!(starts.len(), 100);

    let drawn_by = |parts: usize, stream: PdfObject| {
        let parts = PdfObject::plain(format!("[{}]", "6 0 R ".repeat(parts)));
        let page = "<</Type /Page /Parent 2 0 R /Contents 4 0 R>>";
        let first = ["<</Type /Catalog /Pages 2 0 R>>", ONE_PAGE, page].map(PdfObject::plain);
        let mut objects = Vec::from(first);
        objects.extend([parts, PdfObject::plain("null"), stream]);
        pdf_of(&objects, None)
    };
    let far_end = format!("<</Length 0>>\nstream\n{}endstream", " ".repeat(LONG));
    let in_itself = [
        "<</Type /Catalog /Pages 2 0 R>>",
        "<</Type /Pages /Kids 3 0 R>>",
        "[<</Kids 3 0 R>>]",
    ];
    let codes = "A".repeat(usize::try_from(MAX_LETTERS).unwrap() + 1);
    let silent = drawing(
        &format!("BT /F2 1 Tf ({codes}{codes}) Tj ET"),
        "1 beginbfchar <4141> <> endbfchar",
        "",
    );

    // Each index is read from the one before to the end of the last.
    let head = "%PDF-1.4\n";
    let index = |i: usize| format!("xref trailer<</Prev {:07}%", head.len() + 28 * (i + 1));
    let chain: String = (0..10_000).map(index).collect();
    let chain = format!("{head}{chain}\n>>\nstartxref\n{}\n%%EOF", head.len());
    // Every font has the widths of one list, with a range for each code.
    let widths: String = (0..1_000).map(|i| format!("{i} {i} 1 ")).collect();
    let fonts = |object: fn(usize) -> String| (0..400).map(object).collect::<String>();
    let kids = fonts(|i| format!("/F{i} {} 0 R ", 8 + i));
    let mut shared = vec![
        PdfObject::plain("<</Type /Catalog /Pages 2 0 R>>"),
        PdfObject::plain(ONE_PAGE),
        PdfObject::plain(format!(
            "<</Type /Page /Contents 4 0 R /Resources <</Font <<{kids}>>>>>>"
        )),
        PdfObject::stream("", fonts(|i| format!("/F{i} 1 Tf "))),
        PdfObject::plain("<</Subtype /Type0 /Encoding /Identity-H /DescendantFonts [6 0 R]>>"),
        PdfObject::plain("<</W 7 0 R>>"),
        PdfObject::plain(format!("[{widths}]")),
    ];
    shared.extend(vec![PdfObject::plain("5 0 R"); 400]);

    let files = [
        ("indexes inside each other", chain.into_bytes()),
        ("fonts that share their widths", pdf_of(&shared, None)),
        ("one long word", padded(&format!("{long}\n"), &[0; 100])),
        ("texts inside each other", padded(&inside, &starts)),
        (
            "packed texts inside each other",
            packed_inside_each_other(100, LONG),
        ),
        (
            "a stream that ends far away",
            drawn_by(100, PdfObject::plain(far_end)),
        ),
        (
            "an empty stream",
            drawn_by(100_001, PdfObject::stream("", "")),
        ),
        (
            "a list of pages in itself, by no reference",
            pdf_of(&in_itself.map(PdfObject::plain), None),
        ),
        ("letters that say nothing", silent),
    ];
    let mut read = Vec::new();
    for (name, file) in files {
        let (tell, told) = mpsc::channel();
        thread::spawn(move || tell.send(refusal(&file, None)));
        let reason = told.recv_timeout(Duration::from_secs(30));
        if reason != Ok(Some(Refusal::NotATable)) {
            read.push((name, reason));
        }
    }
    assert_eq!(read, []);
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
    let far = "BT /F1 9 Tf 1 0 0 1 0 2000000 Tm (A) Tj 1 0 0 1 0 -2000000 Tm (A) Tj ET";
    assert!(refusal(&drawing(far, "", ""), None).is_some());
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
        // To the ends of what a place on a page is kept in.
        (-2_200_000_i32..2_200_000).prop_map(|n| n.to_string()),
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
