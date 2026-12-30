//! What a stranger, or a person in a hurry, can't get.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use mr_krabs_core::ErrorCode;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::air::{Air, contains, ms, port_in, showing, soon};
use crate::mac::*;
use crate::peer::*;

/// A port where nobody listens.
fn nobody() -> u16 {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().port()
}

/// The place of the Mac with [`ID`] is now this port, and `mac` has heard it.
fn moves_to(port: u16, air: &Air) {
    is_said(port, air);
    // What was heard is told four times a second at most.
    std::thread::sleep(ms(600));
}

/// On loopback a Mac has one address at a time, so its places come one after the other; that one
/// press goes through several is for a unit test.
#[test]
fn ac16_a_stranger_in_the_place_of_a_mac_costs_one_try_and_the_next_press_pairs() {
    let air = Air::new();
    let new = Mac::new("ac16", "Mac Segundo", &air);
    let (stranger, right) = (shows_a_code(&peer(9)), shows_a_code(&peer(7)));
    let code = right.code().digits().to_owned();
    // One in a million: the stranger's is the same.
    assert!(stranger.code().digits() != code);
    let id = finds(&new, &stranger, &air);
    new.types(&id, &code);
    let stranger_was_there = json!({ "type": "wrongCode", "triesLeft": 2 });
    assert_eq!(new.tried(), stranger_was_there);

    // Nobody there: no try, and it doesn't wait forever.
    moves_to(nobody(), &air);
    let since = Instant::now();
    new.types(&id, &code);
    assert_eq!(new.tried(), json!({ "type": "connectionLost" }));
    assert!(since.elapsed() < Duration::from_secs(11));
    // A code that is no longer good there: no try either.
    let used = shows_a_code(&peer(8));
    for guess in 0..3 {
        let mut joiner = mrk_net::Joiner::new(&peer(20 + guess), crate::air::quick()).unwrap();
        let wrong = mrk_net::Code::parse(&wrong(used.code().digits())).unwrap();
        assert!(joiner.next(used.local_address(), &wrong).is_err());
    }
    moves_to(used.local_address().port(), &air);
    new.types(&id, &code);
    assert_eq!(new.tried(), json!({ "type": "codeGone" }));

    // Two were left for the right one, and one of them does.
    moves_to(right.local_address().port(), &air);
    new.types(&id, &wrong(&code));
    assert_eq!(new.tried(), json!({ "type": "wrongCode", "triesLeft": 2 }));
    new.types(&id, &code);
    let pairing = proved(&right);
    new.at("confirm");
    new.ok("sync_join_confirm", json!({}));
    let confirmed = pairing.next(PATIENCE).unwrap().unwrap();
    confirmed.accept().unwrap();
    new.at("paired");
}

#[test]
fn ac17_what_is_no_code_or_no_mac_is_a_field_error_and_costs_nothing() {
    let air = Air::new();
    let new = Mac::new("ac17", "Mac Segundo", &air);
    let host = shows_a_code(&peer(7));
    let id = finds(&new, &host, &air);
    let refused = |id: &str, code: &str| {
        let input = json!({ "input": { "macId": id, "code": code } });
        let error = new.call("sync_join_code", input).unwrap_err();
        json!([error.code, error.fields])
    };
    let is =
        |field: &str, why: &str| json!(["VALIDATION", { field: format!("errors.field.{why}") }]);
    for args in [json!({}), json!({ "input": 7 }), json!({ "input": {} })] {
        assert_eq!(new.refused("sync_join_code", args), ErrorCode::Validation);
    }
    for text in ["", "12345", "1234567", "12345a", "１２３４５６"] {
        assert_eq!(refused(&id, text), is("code", "invalid"), "{text:?}");
    }
    let code = host.code().digits().to_owned();
    assert_eq!(refused("0123", &code), is("macId", "notFound"));
    // One that has gone is still in the list, and can't be chosen.
    air.say(&showing(ID, host.local_address().port(), "Mac Ajeno", 0));
    let is_gone = |now: &Value| now["macs"][0]["isThere"] == false;
    new.until("sync_pairing", "a Mac that is gone", is_gone);
    assert_eq!(refused(&id, &code), is("macId", "notFound"));

    assert_eq!(host.tries_left(), 3);
    assert_eq!(new.at("searching")["lastTry"], Value::Null);
    // Back again, the right code with a space is good.
    is_said(host.local_address().port(), &air);
    new.found("Mac Ajeno");
    new.types(&id, &format!("{} {}", &code[..3], &code[3..]));
    new.at("confirm");
}

#[test]
fn ac18_a_second_mac_is_refused_however_it_comes() {
    let air = Air::new();
    // Nobody to pair with, first.
    let mac = Mac::new("ac18", "Mac Primero", &air);
    let start = |mac: &Mac, name: &str| json!(mac.refused(name, json!({})));
    assert_eq!(start(&mac, "sync_pair_start"), "NOT_FOUND");
    mac.has_household();
    assert_eq!(start(&mac, "sync_pair_start"), "CONFLICT");
    mac.ok(
        "member_add",
        json!({ "input": { "displayName": "Pareja Inventada", "color": "member_b" } }),
    );

    // Another is saved while a pairing goes on: that pairing is refused.
    let joined = joins(&peer(7), &mac, &mac.shows_code(), &air);
    let sql = "INSERT INTO device (id, name, public_key, is_local) \
               VALUES ('0190d000-0000-7000-8000-0000000000bb', 'Mac Tercero', zeroblob(32), 0)";
    mac.raw().connection().execute(sql, []).unwrap();
    assert!(joined.confirm().is_err());
    assert_eq!(mac.at("ended")["why"], "failed");
    assert_eq!(mac.others().len(), 1);
    mac.raw()
        .connection()
        .execute("DELETE FROM device WHERE is_local = 0", [])
        .unwrap();

    // With one paired, neither window opens.
    let new = Mac::of_two("ac18", "Mac Segundo", &air);
    pair(&mac, &new);
    for (mac, other) in [(&mac, &new), (&new, &mac)] {
        for name in ["sync_pair_start", "sync_join_start"] {
            assert_eq!(start(mac, name), "CONFLICT", "{name}");
        }
        assert_eq!(mac.status(), listed(other));
        assert_eq!(mac.others().len(), 1);
    }
}

#[test]
fn ac19_one_code_is_proved_three_times_at_most_in_a_window() {
    let air = Air::new();
    let new = Mac::new("ac19", "Mac Segundo", &air);
    // A false Mac makes a new host each time, to get one more guess at what the person types.
    let hosts: Vec<_> = (0..4).map(|_| shows_a_code(&peer(9))).collect();
    let typed = (0..)
        .map(|n| format!("{n:06}"))
        .find(|code| hosts.iter().all(|host| host.code().digits() != code))
        .unwrap();
    let id = finds(&new, &hosts[0], &air);
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    for (n, host) in hosts[..3].iter().enumerate() {
        moves_to(host.local_address().port(), &air);
        new.types(&id, &typed);
        let expected = match n {
            2 => json!({ "type": "codeGone" }),
            _ => json!({ "type": "wrongCode", "triesLeft": 2 - n }),
        };
        assert_eq!(new.tried(), expected);
        assert_eq!(host.tries_left(), 2);
        if n < 2 {
            // Cancelled halfway, the check ends and the window goes on with what it has counted.
            moves_to(silent.local_addr().unwrap().port(), &air);
            assert_eq!(new.types(&id, &typed)["isChecking"], true);
            new.ok("sync_pair_cancel", json!({}));
            new.tried();
        }
    }
    moves_to(hosts[3].local_address().port(), &air);
    new.types(&id, &typed);
    assert_eq!(new.tried(), json!({ "type": "codeGone" }));
    assert_eq!(hosts[3].tries_left(), 3, "it was dialled");
    // Nor in the next window, while the code can be good.
    new.ok("sync_pair_cancel", json!({}));
    new.at("ended");
    let id = finds(&new, &hosts[3], &air);
    new.types(&id, &typed);
    assert_eq!(new.tried(), json!({ "type": "codeGone" }));
    assert_eq!(hosts[3].tries_left(), 3, "another window dialled it");
    // The contrast: another code can be tried.
    new.types(&id, &wrong(&typed));
    assert!(new.tried()["type"] != "codeGone");
}

#[test]
fn ac21_a_mac_says_nothing_unless_a_window_is_open_or_it_is_paired() {
    let air = Air::new();
    let (first, new) = two("ac21", &air);
    let silence = Vec::<Vec<u8>>::new();
    let name = b"Mac Primero";
    first.status();
    assert_eq!(air.said_in(ms(800)), silence);
    for mac in [&first, &new] {
        assert_eq!(mac.keys.loads(), 0, "it asked the key store for nothing");
    }

    // The name, only while the code can be used.
    let code = first.shows_code();
    let said = air.announced();
    assert!(contains(&said, name));
    let port = port_in(&said);
    let is_open = |port: u16| std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
    assert!(is_open(port));
    first.ok("sync_pair_cancel", json!({}));
    soon("the port's end", || !is_open(port));
    std::thread::sleep(ms(500));
    assert_eq!(air.said_in(ms(800)), silence);

    // Used, it stops at once, before anybody confirms.
    assert!(code.len() == 6);
    let joined = joins(&peer(7), &first, &first.shows_code(), &air);
    std::thread::sleep(ms(500));
    assert_eq!(air.said_in(ms(800)), silence);
    drop(joined);
    first.at("ended");

    // Searching, it asks and says nothing of itself.
    new.ok("sync_join_start", json!({}));
    new.at("searching");
    let said = air.said_in(ms(800));
    assert!(!said.is_empty());
    assert!(said.iter().all(|packet| packet[2] & 128 == 0));
    new.ok("sync_pair_cancel", json!({}));

    // Paired, it says so without a name; unpaired, no more.
    pair(&first, &new);
    std::thread::sleep(ms(500));
    let said = air.said_in(ms(800));
    assert!(!said.is_empty());
    for secret in [&name[..], b"Mac Segundo", b"code="] {
        assert!(!said.iter().any(|packet| contains(packet, secret)));
    }
    new.service.close();
    std::thread::sleep(ms(300));
    let door = first.door(&air);
    assert!(door.is_open());
    first.ok("sync_unpair", json!({}));
    soon("the port's end", || !door.is_open());
    std::thread::sleep(ms(500));
    assert_eq!(air.said_in(ms(800)), silence);
}
