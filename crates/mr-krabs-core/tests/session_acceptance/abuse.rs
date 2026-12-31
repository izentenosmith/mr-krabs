//! What a stranger, a recording or a broken paired Mac could try.

use std::thread;
use std::time::Instant;

use mrk_net::{Frame, Limits};
use pretty_assertions::assert_eq;

use crate::air::{ms, quick};
use crate::fake::{APPLY, HELLO, holds};
use crate::mac::Net;
use crate::wire::{Cable, Peer, batch, knock, throw, within};

#[test]
fn a_mac_whose_pairing_does_not_count_gets_no_answer() {
    let net = Net::new("not-counting");
    let mac = net.mac_with(1, 2, |setup| setup.counts = false);
    let mut peer = mac.peer();
    peer.send(Frame::Hello(holds(0)));
    assert!(peer.end().is_empty(), "it answered");
    assert_eq!(mac.engine.calls(), 0);
    assert_eq!(mac.status()["state"], "unreachable");
}

#[test]
fn a_message_one_byte_over_its_limit_never_reaches_the_engine() {
    let net = Net::new("over");
    let real = Limits::default();
    let wide = Limits {
        batch_body: real.batch_body + 1,
        small_body: real.small_body + 1,
        ..quick()
    };
    for kind in ["hello", "receipt", "batch"] {
        let mac = net.mac(1, 2);
        mac.engine.add(b"uno");
        let mut peer = Peer::of(knock(mac.address, 2, 1, wide.clone()).unwrap());
        let small = vec![0; wide.small_body];
        if kind != "hello" {
            peer.greets(0);
            assert_eq!(peer.next(), batch(0, b"uno"));
        }
        let calls = mac.engine.calls();
        peer.try_send(match kind {
            "hello" => Frame::Hello(small),
            "receipt" => Frame::Receipt(small),
            _ => Frame::Batch {
                bytes: vec![0; wide.batch_body],
                remaining: 0,
            },
        });
        assert!(peer.end().is_empty(), "{kind}: it answered");
        mac.has_problem("unreadable");
        assert_eq!(mac.engine.calls(), calls, "{kind}");
    }
}

/// Unknown kinds and bytes are `mrk-net`'s own tests: nothing here can send one.
#[test]
fn the_first_message_out_of_turn_ends_it() {
    let net = Net::new("flood");
    for (what, frames) in [
        ("a batch without waiting", [batch(0, b"a"), batch(1, b"b")]),
        (
            "a receipt for nothing",
            [Frame::Receipt(holds(0)), Frame::Receipt(holds(0))],
        ),
        (
            "a second hello",
            [Frame::Hello(holds(0)), Frame::Hello(holds(0))],
        ),
        (
            "nothing more, twice",
            [Frame::NothingMore, Frame::NothingMore],
        ),
    ] {
        let mac = net.mac(1, 2);
        let mut peer = mac.peer();
        peer.greets(0);
        peer.gets(&Frame::NothingMore);
        mac.engine.take(ms(1_000));
        for frame in frames {
            peer.try_send(frame);
        }
        let came = peer.end();
        assert!(
            !came.iter().any(|f| matches!(f, Frame::Closing(_))),
            "{what}"
        );
        assert_eq!(mac.has_problem("unreadable")["state"], "needsYou", "{what}");
    }
}

/// Whoever breaks the rules can't keep it open for as long as the engine takes.
#[test]
fn it_ends_at_once_also_while_the_engine_is_busy() {
    let net = Net::new("busy");
    let mac = net.mac(1, 2);
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    let door = mac.engine.door.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    let since = Instant::now();
    peer.try_send(Frame::Receipt(holds(0)));
    assert!(peer.end().is_empty());
    assert!(since.elapsed() < ms(2_000), "{:?}", since.elapsed());
    drop(door);
    mac.has_problem("unreadable");
}

#[test]
fn one_that_connects_again_and_again_gets_one_exchange_a_second() {
    let net = Net::new("again");
    let mac = net.mac(1, 2);
    mac.engine.take(ms(300));
    let since = Instant::now();
    // Kept, so that only the Mac ends them.
    let mut peers = Vec::new();
    while since.elapsed() < ms(5_000) {
        if let Ok(session) = knock(mac.address, 2, 1, quick()) {
            let mut peer = Peer::of(session);
            peer.try_send(Frame::Hello(holds(0)));
            peers.push(peer);
        }
        thread::sleep(ms(50));
    }
    let hellos = mac.engine.count(HELLO);
    assert!((2..=6).contains(&hellos), "{hellos} in 5 seconds");
    assert_eq!(mac.engine.most_inside(), 1);
    // And whoever is last is served.
    mac.peer().catches_up();
}

#[test]
fn what_was_recorded_and_is_sent_again_never_reaches_the_engine() {
    let net = Net::new("replay");
    let mac = net.mac(1, 2);
    let cable = Cable::to(&mac);
    let mut peer = cable.peer(&mac);
    peer.catches_up();
    peer.send(batch(0, b"ajeno"));
    peer.gets(&Frame::Receipt(holds(1)));
    mac.until("state", "syncing");
    // Until it has looked for something to send after that batch.
    thread::sleep(ms(1_500));
    let calls = mac.engine.calls();
    let recorded = cable.to_mac.lock().unwrap().clone();

    cable.inject(recorded.last().unwrap());
    peer.end();
    mac.until("state", "unreachable");
    throw(mac.address, &recorded.concat());
    thread::sleep(ms(500));
    assert_eq!(mac.engine.calls(), calls);
    assert_eq!(mac.engine.received(), [b"ajeno"]);
}

#[test]
fn only_the_paired_macs_key_gets_in_with_an_engine_or_without() {
    let net = Net::new("keys");
    for has_engine in [true, false] {
        let mac = net.mac_with(1, 2, |setup| {
            setup.has_engine = has_engine;
            setup.revoked = Some(3);
        });
        for (who, key) in [("a stranger", 4), ("a revoked one", 3), ("itself", 1)] {
            let refused = knock(mac.address, key, 1, quick());
            assert!(refused.is_err(), "{who}, {has_engine}");
        }
        assert_eq!(mac.engine.calls(), 0);
        let mut peer = mac.peer();
        peer.send(Frame::Hello(holds(0)));
        if has_engine {
            assert!(matches!(peer.next(), Frame::Hello(_)));
        } else {
            assert!(peer.end().is_empty(), "it answered with no engine");
            assert_eq!(mac.engine.calls(), 0);
        }
    }
}

#[test]
fn a_newer_connection_takes_the_place_of_the_one_before() {
    let net = Net::new("newer");
    let mac = net.mac(1, 2);
    let mut old = mac.peer();
    old.catches_up();
    mac.is_up_to_date();
    let mut new = mac.peer();
    old.end();
    new.catches_up();
    within(ms(5_000), "the new one", || {
        mac.status()["state"] == "upToDate"
    });
}
