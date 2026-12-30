//! What goes wrong on the way: the key, the other Mac, the database.

use std::thread;

use mr_krabs_core::ErrorCode;
use mrk_net::CANCELLED;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::air::{Air, ms, soon};
use crate::mac::*;
use crate::peer::*;

/// The reason on the wire when a Mac couldn't save.
const NOT_SAVED: u8 = 1;

fn works(mac: &Mac) {
    assert_eq!(mac.ok("app_health", json!({}))["status"], "ok");
    mac.ok("account_list", json!({ "query": { "view": "combined" } }));
}

#[test]
fn ac10_without_its_key_a_paired_mac_says_why_and_the_ledger_works() {
    let air = Air::new();
    let (mut first, new) = two("ac10", &air);
    pair(&first, &new);
    new.service.close();
    let entry = first.keys.entry();
    // Whatever the store answers, the Mac stays listed: refusing deletes nothing.
    let has_problem = |mac: &Mac, problem: &str| {
        let mut status = listed(&new);
        status["problem"] = json!(problem);
        mac.has_status(status);
        works(mac);
        thread::sleep(ms(300));
        assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
    };
    let mut foreign = entry.clone().unwrap();
    foreign[0] = 2;
    for (kept, refuses, problem) in [
        (None, false, "keyMissing"),
        (Some(foreign), false, "keyMissing"),
        (
            Some(entry.clone().unwrap()[..40].to_vec()),
            false,
            "keyMissing",
        ),
        (entry.clone(), true, "keyRefused"),
    ] {
        first.keys.put(kept.clone());
        first.keys.refuse(refuses);
        first.reopen(|_| {});
        has_problem(&first, problem);
        assert_eq!(first.keys.entry(), kept);
    }

    // macOS's dialog is open and nobody has answered it.
    first.keys.refuse(false);
    first.keys.be_slow(true);
    first.reopen(|_| {});
    has_problem(&first, "readingKey");
    first.keys.be_slow(false);
    first.has_status(listed(&new));
    drop(first.door(&air).knock(&new.keys.key()).unwrap());
}

/// The other Mac's row is damaged: whoever has that key can't be told from a stranger.
#[test]
fn ac27_a_mac_whose_key_cannot_be_read_is_listed_and_trusted_by_nobody_until_it_is_unpaired() {
    let air = Air::new();
    for damaged in ["NULL", "x'00'", "zeroblob(32)"] {
        let (mut first, new) = two("ac27", &air);
        pair(&first, &new);
        new.service.close();
        thread::sleep(ms(300));
        let door = first.door(&air);
        first.reopen(|store| {
            let sql = format!("UPDATE device SET public_key = {damaged} WHERE is_local = 0");
            store.connection().execute(&sql, []).unwrap();
        });
        let mut status = listed(&new);
        status["problem"] = json!("keyMissing");
        first.has_status(status.clone());
        works(&first);
        assert!(
            door.knock(&new.keys.key()).is_err(),
            "it let the other Mac in"
        );
        thread::sleep(ms(500));
        assert_eq!(air.said_in(ms(800)), Vec::<Vec<u8>>::new());
        first.has_status(status);
        for window in ["sync_pair_start", "sync_join_start"] {
            assert_eq!(first.refused(window, json!({})), ErrorCode::Conflict);
        }

        assert_eq!(first.ok("sync_unpair", json!({})), alone());
        soon("the key's end", || first.keys.entry().is_none());
        let third = Mac::new("ac27", "Mac Tercero", &air);
        pair(&first, &third);
    }
}

/// Any other part of a row may be damaged too: a revoked Mac's name, or the paired one's.
#[test]
fn ac27_a_damaged_name_hides_no_pairing_and_stops_no_unpairing_and_no_restore() {
    let air = Air::new();
    let (mut first, new) = two("ac27-name", &air);
    let backup = first.backup();
    pair(&first, &new);
    new.service.close();
    for is_restored in [false, true] {
        first.reopen(|store| {
            let sql = "UPDATE device SET name = CAST(x'ff' AS TEXT) WHERE is_local = 0";
            store.connection().execute(sql, []).unwrap();
        });
        if is_restored {
            // Its row is revoked by now, and still damaged.
            let third = Mac::new("ac27-name", "Mac Tercero", &air);
            pair(&first, &third);
            first.restore(&backup);
            first.has_status(json!({ "pairedMac": null, "problem": "pairAgain" }));
        } else {
            let is_listed = |now: &Value| now["pairedMac"].is_object() && now["problem"].is_null();
            first.until("sync_status", "the Mac in the list", is_listed);
        }
        assert_eq!(first.ok("sync_unpair", json!({})), alone());
        let live = "SELECT count(*) || '' FROM device WHERE is_local = 0 AND revoked_at IS NULL";
        assert_eq!(first.text(live), "0");
    }
}

/// Whoever asks for a window while an unpairing ends doesn't lose the new key to it.
#[test]
fn ac05_a_window_opened_as_an_unpairing_ends_keeps_its_key() {
    let air = Air::new();
    let (first, new) = two("ac05-race", &air);
    pair(&first, &new);
    for _ in 0..3 {
        let service = new.service.clone();
        let unpairing = thread::spawn(move || service.dispatch("sync_unpair", json!({})));
        let start = std::time::Instant::now();
        while new.service.dispatch("sync_join_start", json!({})).is_err() {
            assert!(start.elapsed() < PATIENCE, "no window ever opens");
        }
        unpairing.join().unwrap().unwrap();
        first.ok("sync_unpair", json!({}));
        // Whatever the unpairing left for later comes once this window has ended.
        let code = first.shows_code();
        let id = new.found("Mac Primero");
        new.types(&id, &code);
        new.at("confirm");
        new.ok("sync_join_confirm", json!({}));
        new.at("paired");
        thread::sleep(ms(500));
        assert!(new.keys.entry().is_some(), "the unpairing took the new key");
        new.has_status(listed(&first));
    }
}

#[test]
fn ac11_cancelling_does_not_wait_for_the_key_store() {
    let air = Air::new();
    let (first, new) = two("ac11-slow", &air);
    first.keys.be_slow(true);
    first.ok("sync_pair_start", json!({}));
    let end = json!({ "step": "ended", "why": "cancelled" });
    assert_eq!(first.ok("sync_pair_cancel", json!({})), end);
    first.keys.be_slow(false);
    pair(&first, &new);
}

#[test]
fn ac11_with_no_place_for_the_key_there_is_no_code_and_no_packet() {
    let air = Air::new();
    let (first, new) = two("ac11", &air);
    let heard = air.heard().len();
    for (mac, start) in [(&first, "sync_pair_start"), (&new, "sync_join_start")] {
        // What was there can be deleted, and nothing new is kept.
        mac.keys.refuse_to_save(true);
        mac.ok(start, json!({}));
        assert_eq!(mac.at("ended")["why"], "keyRefused");
        mac.keys.refuse_to_save(false);
        mac.keys.refuse(true);
        mac.ok(start, json!({}));
        assert_eq!(
            mac.at("ended"),
            json!({ "step": "ended", "why": "keyRefused" })
        );
        assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
        works(mac);
        mac.keys.refuse(false);
    }
    assert_eq!(air.heard().len(), heard, "something was said meanwhile");
    // Allowed now, it goes on.
    pair(&first, &new);
}

/// `mac` ended for this reason and is as it was.
fn ended(mac: &Mac, why: &str, others: &[String]) {
    assert_eq!(mac.at("ended"), json!({ "step": "ended", "why": why }));
    assert_eq!(mac.others(), others);
    assert_eq!(mac.status(), alone());
    soon("the key's end", || mac.keys.entry().is_none());
}

#[test]
fn ac12_a_pairing_that_fails_at_any_step_leaves_both_as_they_were() {
    let air = Air::new();
    let (first, new) = two("ac12", &air);
    let other = peer(7);
    // Both have known this Mac before, and it was unpaired: its row is there, revoked.
    let joined = joins(&other, &first, &first.shows_code(), &air);
    joined.confirm().unwrap();
    first.at("paired");
    first.ok("sync_unpair", json!({}));
    let (_host, pairing) = is_joined_by(&other, &new, &air);
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    confirmed.accept().unwrap();
    new.at("paired");
    new.ok("sync_unpair", json!({}));
    let (known, known_there) = (first.others(), new.others());
    assert_eq!((known.len(), known_there.len()), (1, 1));

    // The first Mac: the new one goes, cancels, or can't save.
    let joined = joins(&other, &first, &first.shows_code(), &air);
    drop(joined);
    ended(&first, "connectionLost", &known);
    for (reason, why) in [
        (CANCELLED, "cancelledThere"),
        (NOT_SAVED, "notSavedThere"),
        (200, "refused"),
    ] {
        joins(&other, &first, &first.shows_code(), &air).refuse(reason);
        ended(&first, why, &known);
    }

    // The new Mac: the first one, before it confirms and after.
    let (host, pairing) = is_joined_by(&other, &new, &air);
    drop((pairing, host));
    ended(&new, "connectionLost", &known_there);
    for (reason, why) in [
        (CANCELLED, "cancelledThere"),
        (NOT_SAVED, "notSavedThere"),
        (200, "refused"),
    ] {
        let (_host, pairing) = is_joined_by(&other, &new, &air);
        pairing.refuse(reason);
        ended(&new, why, &known_there);

        let (_host, pairing) = is_joined_by(&other, &new, &air);
        new.ok("sync_join_confirm", json!({}));
        pairing.next(PATIENCE).unwrap().unwrap().refuse(reason);
        ended(&new, why, &known_there);
    }
    // Only this one can't tell whether the first Mac counts them as paired.
    let (_host, pairing) = is_joined_by(&other, &new, &air);
    new.ok("sync_join_confirm", json!({}));
    drop(pairing.next(PATIENCE).unwrap().unwrap());
    pairing.closer().close();
    ended(&new, "noAnswer", &known_there);

    // Neither can save: the other is told.
    for (mac, known) in [(&first, &known), (&new, &known_there)] {
        let raw = mac.raw();
        if mac.name == first.name {
            let joined = joins(&other, mac, &mac.shows_code(), &air);
            raw.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
            assert!(joined.confirm().is_err());
        } else {
            let (_host, pairing) = is_joined_by(&other, mac, &air);
            raw.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
            mac.ok("sync_join_confirm", json!({}));
            let told = pairing.next(PATIENCE);
            let told = told.expect_err("it confirmed what it didn't save");
            let expected = mrk_net::PairingError::Refused { reason: NOT_SAVED };
            assert_eq!(told, expected);
        }
        let now = mac.at("ended");
        raw.connection().execute_batch("ROLLBACK").unwrap();
        assert_eq!(now["why"], "notSavedHere");
        assert_eq!(&mac.others(), known);
    }
}

/// The save can't be taken back either, as with a full disk: this Mac lists the other, and connects
/// to nobody, now or later.
#[test]
fn ac12_what_cannot_be_undone_is_listed_without_a_key_until_it_is_unpaired() {
    let air = Air::new();
    let mut new = Mac::new("ac12-undo", "Mac Segundo", &air);
    let (_host, pairing) = is_joined_by(&peer(7), &new, &air);
    new.ok("sync_join_confirm", json!({}));
    // It saves before it confirms.
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    assert_eq!(new.others().len(), 1);
    let raw = new.raw();
    raw.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
    confirmed.refuse(CANCELLED);
    let end = new.at("ended");
    raw.connection().execute_batch("ROLLBACK").unwrap();
    drop(raw);
    assert_eq!(end["why"], "cancelledThere");
    soon("the key's end", || new.keys.entry().is_none());

    let expected = json!({ "pairedMac": { "computerName": "Mac Ajeno" }, "problem": "keyMissing" });
    for is_open_again in [false, true] {
        if is_open_again {
            new.reopen(|_| {});
        }
        new.has_status(expected.clone());
        assert!(new.keys.entry().is_none());
        thread::sleep(ms(300));
        assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
    }
    assert_eq!(new.ok("sync_unpair", json!({})), alone());
    let (_host, _pairing) = is_joined_by(&peer(7), &new, &air);
}

/// Neither can be taken back at first, as with a full disk: the Mac that was refused must not be
/// trusted when the app opens again.
#[test]
fn ac12_a_key_that_cannot_be_deleted_is_tried_again() {
    let air = Air::new();
    let mut new = Mac::new("ac12-delete", "Mac Segundo", &air);
    let (_host, pairing) = is_joined_by(&peer(7), &new, &air);
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    let raw = new.raw();
    raw.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
    new.keys.refuse(true);
    confirmed.refuse(CANCELLED);
    assert_eq!(new.at("ended")["why"], "cancelledThere");
    raw.connection().execute_batch("ROLLBACK").unwrap();
    drop(raw);
    thread::sleep(ms(300));
    assert!(new.keys.entry().is_some(), "it was not refused");
    new.keys.refuse(false);
    soon("the key's end", || new.keys.entry().is_none());

    let expected = json!({ "pairedMac": { "computerName": "Mac Ajeno" }, "problem": "keyMissing" });
    new.reopen(|_| {});
    new.has_status(expected);
    assert_eq!(new.ok("sync_unpair", json!({})), alone());
    // Whoever tries again doesn't stand in the way of a new window.
    new.keys.refuse(true);
    new.ok("sync_join_start", json!({}));
    assert_eq!(new.at("ended")["why"], "keyRefused");
    new.keys.refuse(false);
    let (_host, _pairing) = is_joined_by(&peer(7), &new, &air);
}

/// The first Mac's person cancels, or its save comes too late: nobody is left paired.
#[test]
fn ac12_the_first_mac_takes_back_what_it_saved_and_can_cancel_until_it_accepts() {
    let air = Air::new();
    let first = Mac::of_two("ac12-first", "Mac Primero", &air);
    let joined = joins(&peer(7), &first, &first.shows_code(), &air);
    first.ok("sync_pair_cancel", json!({}));
    ended(&first, "cancelled", &[]);
    assert!(joined.confirm().is_err());

    for (is_cancelled, why) in [(true, "cancelled"), (false, "connectionLost")] {
        let joined = joins(&peer(7), &first, &first.shows_code(), &air);
        // An import holds the app, so the save waits.
        let import = first.app.lock().unwrap();
        let confirming = thread::spawn(move || joined.confirm().map(drop));
        thread::sleep(ms(500));
        assert_eq!(first.status(), alone());
        assert_eq!(first.at("waitingForOther")["step"], "waitingForOther");
        if is_cancelled {
            first.ok("sync_pair_cancel", json!({}));
        } else {
            // The new Mac has given up by then.
            assert!(confirming.join().unwrap().is_err());
        }
        drop(import);
        ended(&first, why, &[]);
    }
    // The contrast: in time, they pair.
    let joined = joins(&peer(7), &first, &first.shows_code(), &air);
    joined.confirm().unwrap();
    first.at("paired");
}

/// Saved, and not yet accepted: it doesn't count.
#[test]
fn ac12_a_mac_is_not_listed_before_it_accepts() {
    let air = Air::new();
    let new = Mac::new("ac12-early", "Mac Segundo", &air);
    let (_host, pairing) = is_joined_by(&peer(7), &new, &air);
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    assert_eq!((new.others().len(), new.status()), (1, alone()));
    confirmed.accept().unwrap();
    new.at("paired");
    assert!(new.status()["pairedMac"].is_object());
}

/// Or the one before, late, would delete the key of the one after.
#[test]
fn ac02_a_window_waits_until_the_one_before_is_done_with_the_key_store() {
    let air = Air::new();
    let (first, new) = two("ac02-order", &air);
    first.shows_code();
    let before = first.keys.deletes();
    first.keys.be_slow(true);
    first.ok("sync_pair_cancel", json!({}));
    soon("the first window's last call", || {
        first.keys.deletes() == before + 1
    });
    first.ok("sync_pair_start", json!({}));
    thread::sleep(ms(300));
    assert_eq!(first.keys.deletes(), before + 1, "both at once");
    first.keys.be_slow(false);
    pair(&first, &new);
    assert!(first.keys.entry().is_some());
}

/// Closed, it opens nothing, leaves no key of a window, and waits for no person.
#[test]
fn ac21_a_closed_service_refuses_and_does_not_wait_for_the_key_store() {
    let air = Air::new();
    let first = Mac::of_two("ac21-closed", "Mac Primero", &air);
    first.shows_code();
    first.service.close();
    soon("the key's end", || first.keys.entry().is_none());
    for command in ["sync_pair_start", "sync_join_start"] {
        assert_eq!(first.refused(command, json!({})), ErrorCode::Internal);
    }
    assert!(first.keys.entry().is_none());
    assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());

    let slow = Mac::of_two("ac21-slow", "Mac Tercero", &air);
    slow.keys.be_slow(true);
    slow.ok("sync_pair_start", json!({}));
    let start = std::time::Instant::now();
    slow.service.close();
    assert!(start.elapsed() < ms(6_000), "it waits for the person");
    slow.keys.be_slow(false);
}

#[test]
fn ac13_cancelling_while_it_confirms_ends_as_the_first_mac_decided() {
    let air = Air::new();
    let new = Mac::new("ac13", "Mac Segundo", &air);
    // The first Mac has not answered: it can still be cancelled.
    let (_host, pairing) = is_joined_by(&peer(7), &new, &air);
    new.ok("sync_join_confirm", json!({}));
    new.at("confirming");
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    new.ok("sync_pair_cancel", json!({}));
    ended(&new, "cancelled", &[]);
    assert!(pairing.next(PATIENCE).is_err());
    assert!(confirmed.accept().is_err());

    // It had accepted: paired, whatever is pressed after.
    let (_host, pairing) = is_joined_by(&peer(7), &new, &air);
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    confirmed.accept().unwrap();
    new.at("paired");
    new.ok("sync_pair_cancel", json!({}));
    assert_eq!(new.others().len(), 1);
    assert_eq!(new.status()["pairedMac"]["computerName"], "Mac Ajeno");
}

#[test]
fn ac14_an_unpairing_that_cannot_be_saved_leaves_the_mac_paired() {
    let air = Air::new();
    let (first, new) = two("ac14", &air);
    pair(&first, &new);
    new.service.close();
    thread::sleep(ms(300));
    let others = first.others();
    let raw = first.raw();
    raw.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(json!(first.refused("sync_unpair", json!({}))), "INTERNAL");
    raw.connection().execute_batch("ROLLBACK").unwrap();
    assert_eq!(first.others(), others);
    first.has_status(listed(&new));
    drop(first.door(&air).knock(&new.keys.key()).unwrap());
    // Once it can be saved, it is.
    assert_eq!(first.ok("sync_unpair", json!({})), alone());
    assert_eq!(first.status()["pairedMac"], Value::Null);
}
