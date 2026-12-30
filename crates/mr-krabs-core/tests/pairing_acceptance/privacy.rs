//! What is never told: to the other Mac, in the log, in an answer or in the database.

use std::io::Write;
use std::sync::{Arc, LazyLock, Mutex};

use mr_krabs_core::StoredKey;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::air::{Air, ms, port_in};
use crate::mac::*;
use crate::peer::*;

#[test]
fn ac22_a_card_tells_the_computers_name_alone_and_a_bad_one_breaks_nothing() {
    let air = Air::new();
    let (first, new) = two("ac22", &air);
    new.has_household();
    // What each of ours says, the new Mac's before its person confirms.
    let joined = joins(&peer(7), &first, &first.shows_code(), &air);
    let of_first = joined.other_mac().card.clone();
    drop(joined);
    first.at("ended");
    let (_host, pairing) = is_joined_by(&peer(7), &new, &air);
    let of_new = pairing.other_mac().card.clone();
    drop(pairing);
    new.at("ended");
    for (card, name) in [(of_first, "Mac Primero"), (of_new, "Mac Segundo")] {
        assert_eq!(card.len(), 4_096);
        let told: Value = serde_json::from_slice(&card).unwrap();
        assert_eq!(told, json!({ "computerName": name }));
    }

    // What a hostile one may say.
    let long = "x".repeat(3_000);
    for (said, shown) in [
        (b"\xff{no es JSON".to_vec(), None),
        (Vec::new(), None),
        (br#"{"computerName":7}"#.to_vec(), None),
        (card("Mac\u{202e} de\n\u{7} Ana"), Some("Mac de Ana")),
        (card(&long), Some(&long[..40])),
    ] {
        let mut other = peer(7);
        other.card = said;
        let joined = joins(&other, &first, &first.shows_code(), &air);
        joined.confirm().unwrap();
        let now = first.at("paired");
        let name = now["computerName"].as_str().unwrap();
        match shown {
            Some(shown) => assert_eq!(name, shown),
            None => assert!(!name.trim().is_empty()),
        }
        first.ok("sync_unpair", json!({}));
    }
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// All that this process logged since the first call, by whichever test.
pub fn logged() -> String {
    static SINK: LazyLock<Sink> = LazyLock::new(|| {
        let sink = Sink::default();
        let writer = sink.clone();
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .init();
        sink
    });
    String::from_utf8_lossy(&SINK.0.lock().unwrap()).into_owned()
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.as_chunks::<3>().0 {
        let all = u32::from_be_bytes([0, three[0], three[1], three[2]]);
        for shift in [18, 12, 6, 0] {
            out.push(char::from(LETTERS[(all >> shift & 63) as usize]));
        }
    }
    out
}

/// The ways these bytes could be written.
fn forms(bytes: &[u8]) -> Vec<String> {
    let list = format!("{bytes:?}");
    let mut all = vec![
        bytes.iter().map(|b| format!("{b:02x}")).collect(),
        bytes.iter().map(|b| format!("{b:02X}")).collect(),
        list.trim_matches(['[', ']']).to_owned(),
        list.trim_matches(['[', ']']).replace(' ', ""),
    ];
    // Wherever it starts inside a longer text.
    all.extend((0..3).map(|skip| base64(&bytes[skip..])));
    all
}

/// Whether any eight bytes of it in a row are written in `text`.
pub fn shows(text: &str, secret: &[u8]) -> bool {
    let mut parts = secret.windows(8).flat_map(forms);
    parts.any(|form| text.contains(&form))
}

fn id_bytes(id: &str) -> Vec<u8> {
    let hex = id.replace('-', "");
    let pairs = (0..16).map(|n| u8::from_str_radix(&hex[2 * n..2 * n + 2], 16).unwrap());
    pairs.collect()
}

#[test]
fn ac23_no_code_key_id_name_or_address_is_logged_or_printed() {
    logged();
    let air = Air::new();
    // Names that no other test uses: the log is the whole process's.
    let first = Mac::of_two("ac23", "Compu Inconfundible", &air);
    let new = Mac::new("ac23", "Notebook Irrepetible", &air);
    let code = first.shows_code();
    let port = port_in(&air.announced());
    let id = new.finds(&first.name);
    let wrong = wrong(&code);
    new.types(&id, &wrong);
    new.tried();
    new.types(&id, &code);
    new.at("confirm");
    new.ok("sync_pair_cancel", json!({}));
    first.at("ended");
    pair(&first, &new);
    let entries = [first.keys.saved(), new.keys.saved()].concat();
    first.ok("sync_unpair", json!({}));
    new.ok("sync_unpair", json!({}));

    // Something was logged of each: the search below isn't of an empty text.
    let all = logged();
    for said in ["paired", "unpaired", "pairing code made"] {
        assert!(all.contains(said), "{said:?} was not logged");
    }
    let entry = StoredKey::from_bytes(&entries[0]).unwrap();
    let all = all + &format!("{entry:?}");
    assert!(entries.len() >= 4);
    for entry in &entries {
        assert!(!shows(&all, &entry[1..33]), "a private key");
        let public = crate::keys::key_in(entry).public();
        assert!(!shows(&all, public.as_bytes()), "a public key");
    }
    for mac in [&first, &new] {
        let id = mac.device();
        assert!(!all.contains(&id) && !shows(&all, &id_bytes(&id)), "an id");
        assert!(!all.contains(&mac.name), "a computer's name");
    }
    // As a word: a longer number may hold the same six digits.
    let mut words = all.split(|c: char| !c.is_ascii_alphanumeric());
    assert!(!words.any(|word| word == code || word == wrong), "a code");
    assert!(!all.contains(&format!("127.0.0.1:{port}")), "an address");
}

#[test]
fn ac24_the_private_key_is_in_no_answer_and_in_no_table() {
    let air = Air::new();
    let (mut first, new) = two("ac24", &air);
    let code = first.shows_code();
    let id = new.finds("Mac Primero");
    new.types(&id, &wrong(&code));
    new.tried();
    first.ok("sync_pair_cancel", json!({}));
    first.at("ended");
    new.ok("sync_pair_cancel", json!({}));
    pair(&first, &new);
    first.reopen(|_| {});
    first.has_status(listed(&new));
    first.keys.refuse(true);
    let _ = first.call("sync_unpair", json!({}));
    std::thread::sleep(ms(300));

    // The contrast: a key that was there would be seen.
    let entry = &first.keys.saved()[0];
    assert!(shows(&format!("{:?}", &entry[1..33]), &entry[1..33]));
    for mac in [&first, &new] {
        let answers = mac.answers.lock().unwrap().join("\n");
        // Blobs as lists of bytes, texts too.
        let stored = mac.rows(|_| true).join("\n");
        for entry in &mac.keys.saved() {
            assert!(!shows(&answers, &entry[1..33]), "in an answer");
            assert!(!shows(&stored, &entry[1..33]), "in the database");
            let public = crate::keys::key_in(entry).public();
            assert!(!shows(&answers, public.as_bytes()), "the public one");
            for form in forms(&entry[1..33]) {
                let bytes = format!("{:?}", form.as_bytes());
                assert!(!stored.contains(bytes.trim_matches(['[', ']'])));
            }
        }
    }
    // The code is only on the Mac that shows it.
    let answers = new.answers.lock().unwrap().join("\n");
    assert!(
        !answers.contains(&code),
        "the code, on the Mac that types it"
    );
    let answers = first.answers.lock().unwrap().join("\n");
    for one in answers.lines().filter(|one| one.contains(&code)) {
        assert!(one.contains("showingCode"));
    }
}
