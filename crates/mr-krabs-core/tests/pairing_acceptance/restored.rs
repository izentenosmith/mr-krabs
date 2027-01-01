//! REQ-813: a restored Mac connects to nobody until it is paired again.

use std::thread;

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::air::{Air, ms, quick, soon};
use crate::mac::*;
use crate::peer::*;

fn pair_again() -> Value {
    json!({ "pairedMac": null, "problem": "pairAgain" })
}

/// Says that it must be paired again, and nobody gets in or hears of it.
fn is_shut(mac: &Mac, door: &Door, key: &mrk_net::StaticKey, air: &Air) {
    mac.has_status(pair_again());
    assert!(door.knock(key).is_err(), "it let the other Mac in");
    thread::sleep(ms(500));
    assert_eq!(air.said_in(ms(800)), Vec::<Vec<u8>>::new());
}

/// M7's slice 11, criterion 2. The id that a restore retires stays in the list of Macs, and isn't one
/// this Mac was paired with. The second restore finds it in the replaced database.
#[test]
fn restore_join_ac02_only_a_mac_that_was_paired_is_asked_to_pair_again() {
    let air = Air::new();
    for is_paired in [false, true] {
        let (first, new) = two(&format!("rj-ac02-{is_paired}"), &air);
        if is_paired {
            pair(&first, &new);
        }
        let backup = first.backup();
        new.service.close();
        for time in ["first", "second"] {
            let old = first.device();
            first.restore(&backup);
            assert!(first.device() != old, "{is_paired}, {time}: the same id");
            assert_eq!(
                first.raw().must_pair_again().unwrap(),
                is_paired,
                "{time} restore"
            );
            first.has_status(if is_paired { pair_again() } else { alone() });
        }
    }
}

#[test]
fn ac07_a_restored_mac_says_pair_again_and_keeps_its_ledger() {
    let air = Air::new();
    for is_from_before in [true, false] {
        let (first, new) = two(&format!("ac07-{is_from_before}"), &air);
        let before = is_from_before.then(|| first.backup());
        pair(&first, &new);
        let backup = before.unwrap_or_else(|| first.backup());
        let ledger = first.ledger();
        new.service.close();
        thread::sleep(ms(300));
        let door = first.door(&air);
        let session = door.knock(&new.keys.key()).unwrap();

        // The backup carries its own day (REQ-910), and ending the pairing must leave it there.
        let last_day = "SELECT value FROM local_setting WHERE key = 'backup.last_day'";
        let day = first.text(last_day);
        let other_day =
            "UPDATE local_setting SET value = '2020-01-01' WHERE key = 'backup.last_day'";
        first.raw().connection().execute(other_day, []).unwrap();
        first.restore(&backup);
        let (_sender, mut receiver) = session.split();
        assert!(receiver.recv().is_err(), "the session goes on");
        is_shut(&first, &door, &new.keys.key(), &air);
        assert_eq!(first.ledger(), ledger);
        soon("the key's end", || first.keys.entry().is_none());

        // The notice ends with an unpairing, or with a new pairing.
        if is_from_before {
            assert_eq!(first.ok("sync_unpair", json!({})), alone());
        } else {
            let third = Mac::new("ac07", "Mac Tercero", &air);
            pair(&first, &third);
        }
        assert_eq!(first.text(last_day), day);
    }
}

#[test]
fn ac08_a_database_that_is_not_this_macs_says_pair_again() {
    let air = Air::new();
    let (mut first, new) = two("ac08", &air);
    pair(&first, &new);
    new.service.close();
    thread::sleep(ms(300));
    let door = first.door(&air);
    let ledger = first.ledger();
    // As if the file had been brought from another Mac: its id isn't the key's.
    first.reopen(|store| {
        let sql = "UPDATE device SET id = '0190d000-0000-7000-8000-0000000000aa' \
                   WHERE is_local = 1";
        store.connection().execute(sql, []).unwrap();
    });
    is_shut(&first, &door, &new.keys.key(), &air);
    assert_eq!(first.ledger(), ledger);
    soon("the key's end", || first.keys.entry().is_none());
    // The way out, without unpairing first.
    let third = Mac::new("ac08", "Mac Tercero", &air);
    pair(&first, &third);
}

/// The entry is a good one of this device, and isn't the one it paired with.
#[test]
fn ac08_another_key_of_this_mac_says_pair_again() {
    let air = Air::new();
    let (mut first, new) = two("ac08-key", &air);
    pair(&first, &new);
    new.service.close();
    thread::sleep(ms(300));
    let door = first.door(&air);
    let mut entry = first.keys.entry().unwrap();
    entry[1..33].copy_from_slice(&mrk_net::StaticKey::generate().unwrap().to_bytes()[..]);
    first.keys.put(Some(entry));
    first.reopen(|_| {});
    is_shut(&first, &door, &new.keys.key(), &air);
}

/// The first Mac may accept after that: here nobody is paired, and the window says so.
#[test]
fn ac15_a_restore_while_it_confirms_does_not_end_as_paired() {
    let air = Air::new();
    // The new Mac waits for the answer while it restores, which on a busy Mac takes seconds.
    let limits = mrk_net::Limits {
        answer: ms(60_000),
        ..quick()
    };
    let new = Mac::with_limits("ac15-late", "Mac Segundo", &air, limits.clone());
    new.has_household();
    let backup = new.backup();
    let host = mrk_net::PairingHost::start(([127, 0, 0, 1], 0).into(), &peer(7), limits).unwrap();
    let id = finds(&new, &host, &air);
    new.types(&id, host.code().digits());
    let pairing = proved(&host);
    new.at("confirm");
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    new.restore(&backup);
    confirmed.accept().unwrap();
    assert_eq!(new.at("ended")["why"], "failed");
    new.has_status(pair_again());
    soon("the key's end", || new.keys.entry().is_none());
}

#[test]
fn ac15_a_restore_while_a_code_is_shown_saves_no_mac() {
    let air = Air::new();
    let (first, new) = two("ac15", &air);
    // Another Mac's backup, so that this one's device id changes.
    let source = Mac::of_two("ac15", "Mac Origen", &air);
    let backup = source.backup();
    let code = first.shows_code();
    let id = new.finds("Mac Primero");
    new.types(&id, &code);
    new.at("confirm");
    let old = first.device();
    first.restore(&backup);
    assert!(first.device() != old);

    // It may have been told already.
    let _ = new.call("sync_join_confirm", json!({}));
    assert_eq!(first.at("ended")["why"], "failed");
    new.at("ended");
    assert_eq!(new.others(), Vec::<String>::new());
    // Only the id that the backup had, revoked, with its member, and no key or day of a pairing.
    let others = first.others();
    let [only] = &others[..] else {
        panic!("not one Mac: {others:?}");
    };
    let cells: Vec<&str> = only.split('|').collect();
    let member = source.text("SELECT member_id FROM device WHERE is_local = 1");
    assert_eq!((cells[0], cells[3]), (&*source.device(), &*member));
    assert_eq!((cells[2], cells[4]), ("", "-"), "a key or a pairing");
    assert!(cells[5] != "-", "it is trusted");
    // The Mac being paired isn't there.
    assert!(!others.iter().any(|o| o.contains(&new.device())));
    // The contrast: with a new window, they pair.
    pair(&first, &new);
}
