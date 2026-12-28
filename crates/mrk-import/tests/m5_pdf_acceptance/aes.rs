//! Acceptance tests for the newest lock, V5 R6 with AES-256 (DEC-559), one per criterion of its
//! build plan.

use std::sync::LazyLock;

use mrk_fixtures::{PDF_OWNER, PdfLock, PdfObject, PdfOptions, pdf_of, pdf_statement};
use mrk_import::statement::*;
use pretty_assertions::assert_eq;
use proptest::prelude::*;

use crate::support::*;

fn aes(password: &'static str) -> PdfOptions {
    PdfOptions {
        password: Some((PdfLock::Aes256, password)),
        ..PdfOptions::default()
    }
}

/// Written once: locking takes longer than reading.
static LOCKED: LazyLock<[Vec<u8>; 4]> =
    LazyLock::new(|| LAYOUTS.map(|(written, _)| pdf_statement(written, &aes(PASSWORD)).bytes));

fn locked_file(layout: usize) -> Vec<u8> {
    LOCKED[layout].clone()
}

fn open_twin(layout: usize) -> Vec<Row> {
    seen(&assert_reads(LAYOUTS[layout], &PdfOptions::default()))
}

fn opened(bytes: &[u8], key: &str) -> Result<Vec<Row>, Refusal> {
    let read = read_with(bytes, Some(&password(key))).0;
    read.map(|(_, statement)| seen(&statement))
}

fn find(file: &[u8], word: &str) -> usize {
    let mut places = file.windows(word.len());
    places.position(|w| w == word.as_bytes()).expect("there")
}

/// Account two, locked, whose lock says `new` instead of `old`. What says it comes right before
/// the index, which moves.
fn saying(old: &str, new: &str) -> Vec<u8> {
    let mut file = locked_file(ACCOUNT_TWO);
    let at = find(&file, old);
    file.splice(at..at + old.len(), new.bytes());
    file.truncate(find(&file, "startxref"));
    let index = find(&file, "xref\n0 ");
    file.extend(format!("startxref\n{index}\n%%EOF\n").bytes());
    file
}

const ACCOUNT_TWO: usize = 3;

#[test]
fn ac01_a_file_locked_with_aes_gives_the_rows_of_its_open_twin() {
    for layout in LAYOUTS {
        let open = assert_reads(layout, &PdfOptions::default());
        let locked = assert_reads(layout, &aes(PASSWORD));
        assert!(open == locked);
    }
}

/// So that the generator's lock and the reader can't share a mistake. Of the many that program
/// wrote, it is one where the sum that checks the user's password stops being mixed right on the limit
/// (`last byte + 32 = round`).
#[test]
fn ac02_a_file_locked_by_another_program_is_read() {
    let bytes = from_hex(include_str!("locked_elsewhere_aes256.hex"));
    for key in [PASSWORD, "DUENO-AJENO"] {
        assert_eq!(opened(&bytes, key), Ok(open_twin(ACCOUNT_TWO)));
    }
    assert_eq!(opened(&bytes, "otra"), Err(Refusal::PasswordWrong));
}

/// Neither the index nor the objects inside the pack are locked on their own.
#[test]
fn ac03_objects_packed_in_a_locked_stream_are_read() {
    let packed = 1;
    let bytes = locked_file(packed);
    for word in ["/ObjStm", "/XRef", "/AESV3"] {
        find(&bytes, word);
    }
    assert!(!bytes.windows(8).any(|w| w == b"/Catalog"), "it is packed");
    assert_eq!(opened(&bytes, PASSWORD), Ok(open_twin(packed)));
}

#[test]
fn ac04_the_owners_password_opens_the_file_too() {
    for layout in 0..LAYOUTS.len() {
        assert_eq!(
            opened(&locked_file(layout), PDF_OWNER),
            Ok(open_twin(layout))
        );
    }
}

#[test]
fn ac05_a_password_with_accents_or_too_long_opens_its_file() {
    let rows = open_twin(ACCOUNT_TWO);
    // Of 254 bytes, only the first 127 count: the last one is half a letter.
    let long = "ñ".repeat(127);
    for key in ["contraseña-Ávila-€", &long] {
        let options = aes(String::from(key).leak());
        let bytes = pdf_statement(LAYOUTS[ACCOUNT_TWO].0, &options).bytes;
        assert_eq!(opened(&bytes, key), Ok(rows.clone()));
        let shorter: String = key.chars().skip(1).take(62).collect();
        assert_eq!(opened(&bytes, &shorter), Err(Refusal::PasswordWrong));
    }
}

#[test]
fn ac06_what_the_lock_says_beside_its_key_changes_nothing() {
    let zeros = "00".repeat(79);
    let long = |name: &str| {
        let file = locked_file(ACCOUNT_TWO);
        let entry = entry_of(&file, name);
        let filled = entry.replace('>', &format!("{zeros}>"));
        saying(&entry, &filled)
    };
    for bytes in [
        saying("/ID [", "/Id ["),
        saying("/EncryptMetadata true", "/EncryptMetadata false"),
        saying("/Perms <", "/Otros <"),
        saying("/StrF /StdCF", "/StrF /Identity"),
        long("O"),
        long("U"),
    ] {
        for key in [PASSWORD, PDF_OWNER] {
            assert_eq!(opened(&bytes, key), Ok(open_twin(ACCOUNT_TWO)));
        }
    }
}

/// `/name <...>`, as the lock says it.
fn entry_of(file: &[u8], name: &str) -> String {
    let at = find(file, &format!("/{name} <"));
    let entry = file[at..].iter().map(|b| char::from(*b));
    entry.take_while(|c| *c != '>').chain(['>']).collect()
}

#[test]
fn ac07_the_oldest_lock_and_no_lock_answer_as_before() {
    for (layout, options) in [
        (0, aes(PASSWORD)),
        (0, locked(PdfOptions::default())),
        (0, PdfOptions::default()),
    ] {
        let bytes = pdf_statement(LAYOUTS[layout].0, &options).bytes;
        assert_eq!(opened(&bytes, PASSWORD), Ok(open_twin(layout)));
    }
    // The oldest lock's owner still opens nothing.
    let oldest = pdf_statement(LAYOUTS[0].0, &locked(PdfOptions::default())).bytes;
    assert_eq!(opened(&oldest, PDF_OWNER), Err(Refusal::PasswordWrong));
}

#[test]
fn ac08_a_missing_password_is_not_a_wrong_one() {
    for layout in 0..LAYOUTS.len() {
        let bytes = locked_file(layout);
        assert_eq!(refusal(&bytes, None), Some(Refusal::PasswordNeeded));
        let upper = PASSWORD.to_uppercase();
        for wrong in ["", "otra", &upper, &PASSWORD[1..]] {
            assert_eq!(
                opened(&bytes, wrong),
                Err(Refusal::PasswordWrong),
                "{wrong}"
            );
        }
    }
    // Locked only against changes: it asks for nothing.
    let bytes = pdf_statement(LAYOUTS[ACCOUNT_TWO].0, &aes("")).bytes;
    let read = read_with(&bytes, None).0;
    let rows = read.map(|(_, statement)| seen(&statement));
    assert_eq!(rows, Ok(open_twin(ACCOUNT_TWO)));
}

#[test]
fn ac09_any_other_lock_is_not_supported() {
    // The contrast: with nothing else changed, it opens.
    assert!(opened(&saying("/V 5 /R 6", "/V 5  /R 6"), PASSWORD).is_ok());
    for (old, new) in [
        ("/V 5 /R 6", "/V 4 /R 4"),
        ("/V 5 /R 6", "/V 5 /R 5"),
        ("/V 5 /R 6", "/V 6 /R 7"),
        ("/V 5 /R 6", ""),
        ("/Filter /Standard", "/Filter /Otro"),
        ("/StmF /StdCF", "/StmF /Identity"),
        // The name is the format's, whatever the file says it is.
        (
            "/CF <</StdCF <</CFM /AESV3 /AuthEvent /DocOpen /Length 32>>>> /StmF /StdCF",
            "/CF <</Identity <</CFM /AESV3>>>> /StmF /Identity",
        ),
        ("/StmF /StdCF", "/StmF /Otro"),
        ("/StmF /StdCF", ""),
        ("/CFM /AESV3", "/CFM /AESV2"),
        ("/CFM /AESV3", "/CFM /None"),
        ("/CF <<", "/Cf <<"),
    ] {
        let bytes = saying(old, new);
        for key in [None, Some(&password(PASSWORD))] {
            assert_eq!(
                refusal(&bytes, key),
                Some(Refusal::LockUnsupported),
                "{new}"
            );
        }
    }
}

#[test]
fn ac10_a_lock_without_its_parts_is_damaged() {
    let file = locked_file(ACCOUNT_TWO);
    for name in ["O", "U", "OE", "UE"] {
        let entry = entry_of(&file, name);
        let short = format!("{}>", &entry[..entry.len() - 3]);
        for new in ["", &short, &format!("/{name} <>"), &format!("/{name} 7")] {
            let bytes = saying(&entry, new);
            for key in [PASSWORD, PDF_OWNER, "otra"] {
                assert_eq!(opened(&bytes, key), Err(Refusal::Damaged), "{new}");
            }
        }
    }
}

/// One page that draws the last object, as many times as said.
fn drawn_by(times: usize, content: PdfObject) -> Vec<u8> {
    let page = format!("<</Contents [{}]>>", "4 0 R ".repeat(times));
    let mut objects = ["<</Pages 2 0 R>>", "<</Kids [3 0 R]>>", &page]
        .map(PdfObject::plain)
        .to_vec();
    objects.push(content);
    pdf_of(&objects, Some((PdfLock::Aes256, PASSWORD)))
}

/// A file of one empty page whose trailer says `new` instead of `old`. Its object 5 names itself.
fn trailer_saying(lock: PdfLock, old: &str, new: &str) -> Vec<u8> {
    let objects = [
        PdfObject::plain("<</Pages 2 0 R>>"),
        PdfObject::plain("<</Kids [3 0 R]>>"),
        PdfObject::plain("<</Contents 4 0 R>>"),
        PdfObject::uncompressed("", " "),
        PdfObject::plain("5 0 R"),
    ];
    let mut file = pdf_of(&objects, Some((lock, PASSWORD)));
    let at = find(&file, old);
    file.splice(at..at + old.len(), new.bytes());
    file
}

#[test]
fn a_bad_id_matters_only_to_the_lock_that_uses_it() {
    let reason = |lock| {
        let file = trailer_saying(lock, "/ID [", "/ID 5 0 R /Id [");
        refusal(&file, Some(&password(PASSWORD)))
    };
    assert_eq!(reason(PdfLock::Aes256), Some(Refusal::NoText));
    assert_eq!(reason(PdfLock::SaysV4), Some(Refusal::LockUnsupported));
    assert_eq!(reason(PdfLock::Rc4With40Bits), Some(Refusal::Damaged));
}

#[test]
fn a_lock_that_is_not_in_the_file_is_damaged() {
    let reason = |new| {
        let file = trailer_saying(PdfLock::Aes256, "/Encrypt 6 0 R", new);
        refusal(&file, None)
    };
    assert_eq!(reason("/Encrypt 6 0 R"), Some(Refusal::PasswordNeeded));
    assert_eq!(reason("/Encrypt 99 0 R"), Some(Refusal::Damaged));
}

#[test]
fn ac11_a_stream_that_was_not_locked_whole_is_damaged() {
    let key = Some(&password(PASSWORD));
    let whole = PdfObject::uncompressed("", " ".repeat(16));
    assert_eq!(refusal(&drawn_by(1, whole), key), Some(Refusal::NoText));
    // Without a starting block, without content, cut, and with an end that isn't one.
    for length in [0, 1, 15, 16, 17, 31, 33, 47, 32, 48, 160] {
        let letters = "x".repeat(length);
        let bare = format!("<</Length {length}>>\nstream\n{letters}\nendstream");
        let reason = refusal(&drawn_by(1, PdfObject::plain(bare)), key);
        assert_eq!(reason, Some(Refusal::Damaged), "{length}");
    }
}

#[test]
fn ac14_what_is_unlocked_counts_in_the_limits() {
    const MIB: usize = 1024 * 1024;
    let key = password(PASSWORD);
    let spaces = |times| {
        let file = drawn_by(times, PdfObject::uncompressed("", " ".repeat(MIB)));
        let (read, spent) = read_with(&file, Some(&key));
        (read.err(), spent.unpacked_bytes)
    };
    let most = MAX_PDF_UNPACKED_BYTES;
    assert_eq!(spaces(20), (Some(Refusal::NoText), most));
    assert_eq!(spaces(21), (Some(Refusal::NotATable), most + 1));

    // It unpacks to nothing, and has a long tail that is unlocked each time.
    let tail = |times| {
        let mut content = b"\x78\x9C\x03\x00\x00\x00\x00\x01".to_vec();
        content.resize(MIB, 0);
        let stream = PdfObject::uncompressed("/Filter /FlateDecode", content);
        let (read, spent) = read_with(&drawn_by(times, stream), Some(&key));
        (read.err(), spent.unpacked_bytes)
    };
    // 50 MB, less what the file itself takes.
    assert_eq!(tail(45), (Some(Refusal::NoText), 0));
    assert_eq!(tail(50), (Some(Refusal::NotATable), 0));
}

/// The file with some other bytes, from a place on, for so long.
fn no_panic(layout: usize, from: usize, length: usize, changes: &[(prop::sample::Index, u8)]) {
    let mut file = locked_file(layout);
    let length = length.min(file.len() - from);
    for (at, byte) in changes {
        file[from + at.index(length)] = *byte;
    }
    let read = opened(&file, PASSWORD);
    assert!(!changes.is_empty() || read.is_ok());
}

fn any_changes() -> impl Strategy<Value = Vec<(prop::sample::Index, u8)>> {
    prop::collection::vec(any::<(prop::sample::Index, u8)>(), 0..6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn ac12_a_locked_file_with_some_other_bytes_is_no_panic(
        layout in 0..4_usize,
        changes in any_changes(),
    ) {
        no_panic(layout, 0, usize::MAX, &changes);
    }

    #[test]
    fn ac12_a_lock_with_some_other_bytes_is_no_panic(
        layout in 0..4_usize,
        changes in any_changes(),
    ) {
        let lock = find(&locked_file(layout), "/Standard");
        no_panic(layout, lock, 900, &changes);
    }
}
