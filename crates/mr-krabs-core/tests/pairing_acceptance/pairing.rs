//! Pairing, what is said meanwhile, and unpairing.

use std::sync::mpsc;
use std::thread;

use mr_krabs_core::commands::COMMANDS;
use mr_krabs_core::sync::SyncHandle;
use mrk_net::{Frame, Limits, NetError};
use mrk_sync::{PeerId, SyncEngine, SyncError};
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::{Value, json};

use crate::air::{Air, ms, quick, soon};
use crate::keys::key_in;
use crate::mac::*;

#[test]
fn ac01_two_macs_find_each_other_pair_and_list_each_other_by_commands() {
    let air = Air::new();
    let (first, new) = two("ac01", &air);
    assert_eq!(first.status(), alone());
    assert_eq!(first.ok("sync_pairing", json!({})), Value::Null);
    pair(&first, &new);
}

#[test]
fn ac02_the_key_is_stored_before_a_code_is_seen_or_typed_and_is_new_each_time() {
    let air = Air::new();
    let (first, new) = two("ac02", &air);
    let mut keys = Vec::new();
    for _ in 0..2 {
        // Nothing is shown while the store has not answered.
        first.keys.be_slow(true);
        first.ok("sync_pair_start", json!({}));
        thread::sleep(ms(300));
        assert_eq!(first.ok("sync_pairing", json!({}))["step"], "preparing");
        first.keys.be_slow(false);
        first.at("showingCode");

        let entry = first.keys.entry().expect("a code with no key stored");
        let id: String = entry[33..].iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(id, first.device().replace('-', ""));
        keys.push(key_in(&entry).public());

        // A window that ends without a pairing leaves none.
        first.ok("sync_pair_cancel", json!({}));
        soon("the key's end", || first.keys.entry().is_none());
    }
    assert!(keys[0] != keys[1], "the same key twice");

    // The same on the Mac that types.
    new.keys.be_slow(true);
    new.ok("sync_join_start", json!({}));
    thread::sleep(ms(300));
    assert_eq!(new.ok("sync_pairing", json!({}))["step"], "preparing");
    new.keys.be_slow(false);
    new.at("searching");
    assert!(new.keys.entry().is_some());
    new.ok("sync_pair_cancel", json!({}));
    soon("the key's end", || new.keys.entry().is_none());
}

#[test]
fn ac03_the_partners_accounts_that_lose_something_are_listed_before_the_code() {
    let air = Air::new();
    let mac = Mac::new("ac03", "Mac Primero", &air);
    let code = mac.refused("sync_pair_changes", json!({}));
    assert_eq!(json!(code), "NOT_FOUND");
    mac.has_two();
    let members = mac.ok("app_bootstrap", json!({}))["members"].clone();
    let whose = |mine: bool| {
        let me = mac.text("SELECT member_id FROM device WHERE is_local = 1");
        let all = members.as_array().unwrap().iter();
        let ids: Vec<&str> = all.map(|m| m["id"].as_str().unwrap()).collect();
        let found = ids.into_iter().find(|id| (*id == me) == mine);
        found.unwrap().to_owned()
    };
    let (me, partner) = (whose(true), whose(false));
    let account = |name: &str, owner: Option<&str>, visibility: &str, has_money: bool| {
        let mut input = json!({ "name": name, "kind": "checking", "currency": "CLP" });
        if let Some(owner) = owner {
            input["scope"] = json!("personal");
            input["ownerMemberId"] = json!(owner);
            input["visibility"] = json!(visibility);
        }
        if has_money {
            let amount = json!({ "amount": "10.000", "currency": "CLP" });
            input["openingBalance"] = json!({ "amount": amount, "date": "2026-11-01" });
        }
        let made = mac.ok("account_create", json!({ "input": input }));
        made["id"].as_str().unwrap().to_owned()
    };
    let partner = Some(partner.as_str());
    let full = account("Completa", partner, "shared_full", true);
    account("Del hogar", None, "", true);
    account("Mía privada", Some(&me), "private", true);
    account("Resumen sin nada", partner, "shared_summary", false);
    let private = account("Privada", partner, "private", false);
    let summary = account("Resumen", partner, "shared_summary", true);
    let archived = account("Resumen archivado", partner, "shared_summary", true);
    mac.ok("account_archive", json!({ "id": archived }));

    // The partner pays something with a friend, who owes them half: that makes "Por cobrar".
    let category = mac
        .text("SELECT id FROM category WHERE kind = 'expense' AND parent_id IS NOT NULL LIMIT 1");
    let split = json!({ "mode": "equal", "parts": [
        { "memberId": partner }, { "newParticipantName": "Amistad Inventada" }] });
    mac.ok(
        "tx_create",
        json!({ "input": { "type": "expense", "accountId": full, "categoryId": category,
            "amount": { "amount": "8.000", "currency": "CLP" }, "date": "2026-11-05",
            "description": "Compra inventada", "split": split } }),
    );
    let receivable = mac.text("SELECT id FROM account WHERE system_role = 'receivable'");
    let name = mac.text("SELECT name FROM account WHERE system_role = 'receivable'");

    let changes = mac.ok("sync_pair_changes", json!({}));
    let mut changes = changes.as_array().unwrap().clone();
    changes.sort_by_key(|c| c["name"].as_str().unwrap().to_owned());
    let row = |id: &str, name: &str, stays: &str, can_change: bool| json!({ "id": id, "name": name, "stays": stays, "canChange": can_change });
    assert_eq!(
        changes,
        [
            row(&receivable, &name, "balance", false),
            row(&private, "Privada", "nothing", true),
            row(&summary, "Resumen", "balance", true),
            row(&archived, "Resumen archivado", "balance", true),
        ]
    );
}

#[test]
fn ac04_both_macs_tell_every_step() {
    let air = Air::new();
    let (first, new) = two("ac04", &air);
    let code = first.shows_code();
    let shown = first.at("showingCode");
    let left = shown["secondsLeft"].as_u64().unwrap();
    assert!((100..=120).contains(&left), "{left} seconds left");
    assert_eq!(
        (&shown["triesLeft"], &shown["hasFailedTry"]),
        (&json!(3), &json!(false))
    );
    assert_eq!(shown["computerName"], "Mac Primero");
    first.until("sync_pairing", "a working network", |now| {
        now["network"] == "working"
    });

    let id = new.finds("Mac Primero");
    let now = new.at("searching");
    assert_eq!(
        (&now["isChecking"], &now["lastTry"]),
        (&json!(false), &Value::Null)
    );
    // A wrong code, told on both.
    new.types(&id, &wrong(&code));
    assert_eq!(new.tried(), json!({ "type": "wrongCode", "triesLeft": 2 }));
    let shown = first.at("showingCode");
    assert_eq!(
        (&shown["triesLeft"], &shown["hasFailedTry"]),
        (&json!(2), &json!(true))
    );
    // Three wrong ones use it up.
    for guess in [wrong(&code), wrong(&wrong(&code))] {
        new.types(&id, &guess);
        new.tried();
    }
    assert_eq!(first.at("codeGone")["why"], "usedUp");

    // The one that no longer shows its code stays in its place, marked.
    first.ok("sync_pair_cancel", json!({}));
    let is_gone = |now: &Value| now["macs"][0]["isThere"] == false;
    let now = new.until("sync_pairing", "a Mac that is gone", is_gone);
    assert_eq!(now["macs"][0]["name"], "Mac Primero");

    // The right one: confirm here, wait there.
    let code = first.shows_code();
    let id = new.found("Mac Primero");
    new.types(&id, &code);
    assert_eq!(new.at("confirm")["computerName"], "Mac Primero");
    first.at("waitingForOther");
    new.ok("sync_join_confirm", json!({}));
    new.at("paired");
    first.at("paired");

    // And one that nobody types.
    let limits = Limits {
        code_life: ms(1_200),
        ..quick()
    };
    let hurried = Mac::with_limits("ac04", "Mac Tercero", &air, limits);
    hurried.has_two();
    hurried.shows_code();
    assert_eq!(hurried.at("codeGone")["why"], "expired");
}

#[test]
fn ac05_unpairing_cuts_an_open_session_at_once_and_refuses_the_next() {
    let air = Air::new();
    let (first, new) = two("ac05", &air);
    pair(&first, &new);
    // What the new Mac will do once it dials: only one of the two is unpaired.
    let its_key = new.keys.key();
    let door = {
        // Only the first one announces, so that the door is its own.
        new.service.close();
        thread::sleep(ms(300));
        first.door(&air)
    };
    let (_sender, mut receiver) = door.knock(&its_key).unwrap().split();
    let (tell, told) = mpsc::channel();
    thread::spawn(move || tell.send(receiver.recv()));
    assert!(told.recv_timeout(ms(500)).is_err(), "it ended by itself");

    // Something long holds the app, as an import does.
    let guard = first.app.lock().unwrap();
    let service = first.service.clone();
    let unpairing = thread::spawn(move || service.dispatch("sync_unpair", json!({})));
    let ended = told.recv_timeout(ms(3_000)).expect("the session goes on");
    assert!(ended.is_err());
    assert!(!unpairing.is_finished(), "it said so before it was saved");
    assert!(door.knock(&its_key).is_err());
    drop(guard);
    assert_eq!(unpairing.join().unwrap().unwrap(), alone());
    assert!(door.knock(&its_key).is_err());
    soon("the key's end", || first.keys.entry().is_none());
    // Nothing paired is no error.
    assert_eq!(first.ok("sync_unpair", json!({})), alone());

    // Together again, with a new code only.
    let mut new = new;
    new.reopen(|_| {});
    new.ok("sync_unpair", json!({}));
    pair(&first, &new);
    assert_eq!(first.others().len(), 1, "the same Mac twice");
}

#[test]
fn ac06_a_paired_app_opened_again_lists_the_same_mac_and_accepts_it() {
    let air = Air::new();
    let (mut first, new) = two("ac06", &air);
    pair(&first, &new);
    new.service.close();
    let (key, loads) = (first.keys.key().public(), first.keys.loads());
    first.reopen(|_| {});
    first.has_status(listed(&new));
    assert!(first.keys.key().public() == key, "another key");
    let door = first.door(&air);
    for _ in 0..2 {
        door.knock(&new.keys.key()).unwrap();
        first.status();
    }
    assert_eq!(first.keys.loads(), loads + 1);
}

#[test]
fn ac09_paired_macs_still_sync_nothing() {
    let air = Air::new();
    let (first, new) = two("ac09", &air);
    new.has_household();
    let before = (first.ledger(), new.ledger());
    pair(&first, &new);
    for (mac, other) in [(&first, &new), (&new, &first)] {
        assert_eq!(mac.others().len(), 1);
        let engine = SyncHandle::new(mac.app.clone());
        let peer = PeerId::from_device_id(other.device());
        assert_eq!(engine.hello(&peer), Err(SyncError::UnknownPeer));
    }
    new.service.close();
    thread::sleep(ms(300));
    let door = first.door(&air);
    let (mut sender, mut receiver) = door.knock(&new.keys.key()).unwrap().split();
    sender
        .send(Frame::Hello(b"cualquier cosa".to_vec()))
        .unwrap();
    assert!(receiver.recv().is_err(), "it answered a frame");
    assert_eq!((first.ledger(), new.ledger()), before);
}

#[test]
fn ac25_every_command_is_in_the_catalogue_both_shells_and_the_client() {
    const SYNC: [&str; 9] = [
        "sync_status",
        "sync_pair_changes",
        "sync_pair_start",
        "sync_join_start",
        "sync_join_code",
        "sync_join_confirm",
        "sync_pairing",
        "sync_pair_cancel",
        "sync_unpair",
    ];
    let source = |path: &str| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        std::fs::read_to_string(format!("{root}/{path}")).unwrap()
    };
    let shell = source("apps/desktop/src-tauri/src/lib.rs");
    let client = source("packages/api-client/src/index.ts");
    for name in SYNC {
        // The devserver serves the catalogue, whatever is in it.
        assert!(COMMANDS.contains(&name), "{name} is not in the catalogue");
        assert!(shell.contains(&format!("fn {name}(")), "{name} in Tauri");
        assert!(
            client.contains(&format!("\"{name}\"")),
            "{name} in the client"
        );
    }
    let bindings = source("packages/api-client/src/bindings.ts");
    for name in ["SyncStatusDto", "AccountChangeDto", "PairingDto"] {
        assert!(bindings.contains(&format!("export type {name} ")), "{name}");
    }
}

#[test]
fn ac20_only_the_paired_macs_present_key_gets_a_session() {
    let air = Air::new();
    let (first, new) = two("ac20", &air);
    pair(&first, &new);
    let old_key = new.keys.key();
    // Unpaired on both, and paired again: the same Mac with another key.
    first.ok("sync_unpair", json!({}));
    new.ok("sync_unpair", json!({}));
    pair(&first, &new);
    let key = new.keys.key();
    assert_ne!(old_key.to_bytes(), key.to_bytes());
    new.service.close();
    thread::sleep(ms(300));
    let door = first.door(&air);
    let stranger = mrk_net::StaticKey::generate().unwrap();
    for refused in [&old_key, &stranger] {
        assert_eq!(door.knock(refused).err(), Some(NetError::RefusedByPeer));
    }
    drop(door.knock(&key).unwrap());

    // A third Mac takes its place: the one before is revoked.
    first.ok("sync_unpair", json!({}));
    let third = Mac::new("ac20", "Mac Tercero", &air);
    pair(&first, &third);
    third.service.close();
    thread::sleep(ms(300));
    let door = first.door(&air);
    assert_eq!(door.knock(&key).err(), Some(NetError::RefusedByPeer));
    drop(door.knock(&third.keys.key()).unwrap());
}
