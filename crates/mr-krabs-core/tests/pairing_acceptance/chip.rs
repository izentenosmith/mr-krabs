//! REQ-804: the key sealed by the Mac's chip, seen from the commands.

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::thread;
use std::time::Duration;

use mr_krabs_core::{ChipError, FakeChip, SealedFile};
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::air::{Air, ms, soon};
use crate::mac::*;
use crate::peer::*;
use crate::privacy::{logged, shows};

fn two_with_chips(test: &str, air: &Air) -> (Mac, Mac) {
    let first = Mac::with_chip(test, "Mac Primero", air);
    first.has_two();
    (first, Mac::with_chip(test, "Mac Segundo", air))
}

/// Pairs both, and leaves the first one alone on the network.
fn paired(test: &str, air: &Air) -> (Mac, Mac) {
    let (first, new) = two_with_chips(test, air);
    pair(&first, &new);
    new.service.close();
    thread::sleep(ms(300));
    (first, new)
}

fn is_silent(air: &Air) {
    thread::sleep(ms(300));
    assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new(), "it spoke");
}

/// It lists the other Mac with this problem, connects to nobody, and its ledger works.
fn has_problem(mac: &Mac, other: &Mac, problem: &str, air: &Air) {
    let mut status = listed(other);
    status["problem"] = json!(problem);
    mac.has_status(status);
    mac.ok("account_list", json!({ "query": { "view": "combined" } }));
    assert_eq!(mac.ok("app_health", json!({}))["status"], "ok");
    is_silent(air);
}

#[test]
fn key01_two_macs_pair_and_go_on_with_the_same_key_after_reopening() {
    let air = Air::new();
    let (mut first, mut new) = two_with_chips("key01", &air);
    pair(&first, &new);
    first.reopen(|_| {});
    new.reopen(|_| {});
    first.has_status(listed(&new));
    new.has_status(listed(&first));
    new.service.close();
    thread::sleep(ms(300));
    // The door expects the key that was saved, and lets in only the other one's.
    let door = first.door(&air);
    drop(door.knock(&new.keys.key()).unwrap());
    assert!(door.knock(&peer(7).key).is_err());
    for mac in [&first, &new] {
        assert!(mac.key_file().is_file());
        // One seal and one opening, each with ten seconds.
        assert_eq!(mac.chip.limits(), [Duration::from_secs(10); 2]);
    }
}

#[test]
fn key02_the_private_key_is_readable_in_no_file_answer_error_or_log() {
    logged();
    let air = Air::new();
    let (mut first, new) = paired("key02", &air);
    let entry = first.keys.saved()[0].clone();
    let (private, sealed) = (&entry[1..33], fs::read(first.key_file()).unwrap());
    // Each failure says something of itself.
    for failure in [ChipError::NotNow, ChipError::CannotOpen, ChipError::NoChip] {
        first.chip.fail(Some(failure));
        first.reopen(|_| {});
        let is_read = |now: &serde_json::Value| now["problem"] != "readingKey";
        first.until("sync_status", "an answer of the chip", is_read);
    }
    first.ok("sync_unpair", json!({}));
    first.ok("sync_pair_start", json!({}));
    first.at("ended");

    // The contrast: it would be seen in each.
    let has = |all: &[u8]| {
        let is_there = |part: &[u8]| all.windows(8).any(|window| window == part);
        private.windows(8).any(is_there) || shows(&String::from_utf8_lossy(all), private)
    };
    assert!(has(&entry) && has(format!("{entry:?}").as_bytes()));
    assert!(!has(&sealed), "in its own file");
    for file in fs::read_dir(&first.dir).unwrap() {
        let path = file.unwrap().path();
        if path.is_file() {
            assert!(!has(&fs::read(path).unwrap()), "in the database");
        }
    }
    let answers = first.answers.lock().unwrap().join("\n");
    assert!(!has(answers.as_bytes()), "in an answer");
    let log = logged();
    assert!(log.contains("key read") && log.contains("holds no key"));
    assert!(!has(log.as_bytes()), "in the log");
    drop(new);
}

#[test]
fn key03_a_key_that_cannot_be_read_says_why_and_its_file_stays_as_it_was() {
    let air = Air::new();
    let (mut first, new) = paired("key03", &air);
    let good = fs::read(first.key_file()).unwrap();
    let entry = first.keys.saved()[0].clone();
    let mut damaged = good.clone();
    damaged[30] ^= 1;
    let mut newer = good.clone();
    newer[0] = 9;
    let other_purpose = first.chip.seal_for("database-key", &entry);
    let mut of_format_2 = entry.clone();
    of_format_2[0] = 2;
    let other_entry = first.chip.seal_for("device-key", &of_format_2);
    for (what, file) in [
        ("damaged", damaged),
        ("cut short", good[..good.len() - 1].to_vec()),
        ("one byte", good[..1].to_vec()),
        ("emptied", Vec::new()),
        ("of a newer app", newer),
        ("for another purpose", other_purpose.as_bytes().to_vec()),
        ("of another format inside", other_entry.as_bytes().to_vec()),
    ] {
        fs::write(first.key_file(), &file).unwrap();
        first.reopen(|_| {});
        has_problem(&first, &new, "keyMissing", &air);
        assert_eq!(fs::read(first.key_file()).unwrap(), file, "{what}");
    }

    fs::write(first.key_file(), &good).unwrap();
    for failure in [ChipError::NotNow, ChipError::NoChip] {
        first.chip.fail(Some(failure));
        first.reopen(|_| {});
        has_problem(&first, &new, "keyRefused", &air);
        assert_eq!(fs::read(first.key_file()).unwrap(), good, "{failure:?}");
    }
    // The next time it answers.
    first.chip.fail(None);
    first.reopen(|_| {});
    first.has_status(listed(&new));
    drop(first.door(&air).knock(&new.keys.key()).unwrap());
}

#[test]
fn key04_an_app_that_is_not_paired_uses_no_chip_and_reads_no_file() {
    let air = Air::new();
    let mut mac = Mac::with_chip("key04", "Mac Primero", &air);
    mac.has_two();
    for has_file in [false, true] {
        if has_file {
            let folder = mac.key_file().parent().unwrap().to_owned();
            fs::create_dir_all(folder).unwrap();
            fs::write(mac.key_file(), "a file of before").unwrap();
        }
        mac.reopen(|_| {});
        assert_eq!(mac.status(), alone());
        assert_eq!(mac.ok("sync_unpair", json!({})), alone());
        mac.service.close();
        assert!(mac.chip.limits().is_empty(), "it used the chip");
        assert_eq!((mac.keys.loads(), mac.keys.deletes()), (0, 0));
        assert_eq!(mac.key_file().exists(), has_file);
    }
}

/// The file can't be deleted at first: a folder has taken its place.
#[test]
fn key06_a_file_that_cannot_be_deleted_is_tried_again_until_it_is_gone() {
    let air = Air::new();
    let (mut first, new) = paired("key06", &air);
    let file = first.key_file();
    fs::remove_file(&file).unwrap();
    fs::create_dir_all(file.join("full")).unwrap();
    assert_eq!(first.ok("sync_unpair", json!({})), alone());
    // One before the pairing, and two now.
    soon("two tries", || first.keys.deletes() >= 3);
    assert!(first.keys.entry().is_some(), "it said that it was deleted");
    fs::remove_dir_all(&file).unwrap();
    soon("the key's end", || first.keys.entry().is_none());
    first.reopen(|_| {});
    assert_eq!(first.status(), alone());
    drop(new);
}

#[test]
fn key08_a_key_that_cannot_be_kept_out_of_backups_is_not_saved() {
    logged();
    let air = Air::new();
    let dir = folder("key08", "Mac Primero");
    let refuses = |_: &std::path::Path| Err(io::ErrorKind::StorageFull.into());
    let file = SealedFile::of_device_key(&dir).excluding_with(refuses);
    let mac = Mac::with_chip_and(file, dir, "Mac Primero", &air);
    mac.has_two();
    for start in ["sync_pair_start", "sync_join_start"] {
        mac.ok(start, json!({}));
        assert_eq!(mac.at("ended")["why"], "keyRefused");
        assert!(!mac.key_file().exists());
        is_silent(&air);
    }
    assert!(logged().contains("keeping it out of the backups: "));
}

/// A backup gives back the database and not the key's file, which it never had.
#[test]
fn key09_a_database_put_back_to_before_an_unpairing_trusts_nobody() {
    let air = Air::new();
    let (mut first, new) = paired("key09", &air);
    let door = first.door(&air);
    drop(door.knock(&new.keys.key()).unwrap());
    let copy = first.dir.join("copy");
    first.reopen(|store| {
        let into = format!("VACUUM INTO '{}'", copy.display());
        store.connection().execute(&into, []).unwrap();
    });
    first.has_status(listed(&new));
    first.ok("sync_unpair", json!({}));
    soon("the file's end", || !first.key_file().exists());

    first.reopen_after(|path| {
        for end in ["-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{end}", path.display()));
        }
        fs::copy(&copy, path).unwrap();
    });
    has_problem(&first, &new, "keyMissing", &air);
    // Paired again it works, once it is unpaired.
    first.ok("sync_unpair", json!({}));
    let third = Mac::with_chip("key09", "Mac Tercero", &air);
    pair(&first, &third);
}

#[test]
fn key11_a_mac_with_no_chip_says_so_before_any_code_or_packet() {
    let air = Air::new();
    let (first, new) = two_with_chips("key11", &air);
    let ledger = first.ledger();
    let heard = air.heard().len();
    for (mac, start) in [(&first, "sync_pair_start"), (&new, "sync_join_start")] {
        mac.chip.fail(Some(ChipError::NoChip));
        mac.ok(start, json!({}));
        let end = json!({ "step": "ended", "why": "noChip" });
        assert_eq!(mac.at("ended"), end);
        is_silent(&air);
        assert_eq!(mac.status(), alone());
        assert!(!mac.key_file().exists());
        let answers = mac.answers.lock().unwrap().join("\n");
        assert!(!answers.contains("showingCode") && !answers.contains("searching"));
    }
    assert_eq!(air.heard().len(), heard, "something was said meanwhile");
    assert_eq!(first.ledger(), ledger);
    assert_eq!(first.others(), Vec::<String>::new());
    // The contrast: with a chip, they pair.
    first.chip.fail(None);
    new.chip.fail(None);
    pair(&first, &new);
}

/// Another program of the same user can write there; it can't make the chip open it.
#[test]
fn key12_a_file_of_another_mac_or_put_by_hand_is_never_a_key() {
    let air = Air::new();
    let (mut first, new) = paired("key12", &air);
    let door = first.door(&air);
    drop(door.knock(&new.keys.key()).unwrap());
    let entry = first.keys.saved()[0].clone();
    // The same key, sealed by a chip that isn't this Mac's; and a chip may not say why.
    let foreign = FakeChip::default().seal_for("device-key", &entry);
    for (failure, problem) in [
        (None, "keyMissing"),
        (Some(ChipError::NotNow), "keyRefused"),
    ] {
        fs::write(first.key_file(), foreign.as_bytes()).unwrap();
        first.chip.fail(failure);
        first.reopen(|_| {});
        has_problem(&first, &new, problem, &air);
        assert!(!door.is_open());
    }
    first.chip.fail(None);

    // The key itself, unsealed, and far more than a key.
    for by_hand in [entry.clone(), vec![1; 1_000_000]] {
        fs::write(first.key_file(), by_hand).unwrap();
        first.reopen(|_| {});
        has_problem(&first, &new, "keyMissing", &air);
        assert!(!door.is_open());
    }
    // A link, even to a good one.
    let elsewhere = first.dir.join("elsewhere");
    let good = first.chip.seal_for("device-key", &entry);
    fs::write(&elsewhere, good.as_bytes()).unwrap();
    fs::remove_file(first.key_file()).unwrap();
    symlink(&elsewhere, first.key_file()).unwrap();
    first.reopen(|_| {});
    has_problem(&first, &new, "keyRefused", &air);

    // Unpairing takes away the link and leaves what it pointed to.
    first.ok("sync_unpair", json!({}));
    soon("the link's end", || {
        first.key_file().symlink_metadata().is_err()
    });
    assert_eq!(fs::read(&elsewhere).unwrap(), good.as_bytes());
}
