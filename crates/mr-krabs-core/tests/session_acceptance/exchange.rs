//! What each lacks arrives, and what changes later too.

use std::thread;
use std::time::{Duration, Instant};

use mrk_net::{Frame, Limits, Stop};
use mrk_sync::MAX_BATCH_BYTES;
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::air::{ms, quick};
use crate::fake::{APPLY, NEXT, holds};
use crate::mac::{Mac, Net, name};
use crate::wire::{Bridge, Cable, batch, within};

fn have_all(a: &Mac, b: &Mac) {
    within(ms(20_000), "each with the other's rows", || {
        a.engine.received() == b.engine.own() && b.engine.received() == a.engine.own()
    });
    a.is_up_to_date();
    b.is_up_to_date();
}

#[test]
fn two_macs_end_with_what_the_other_held_and_say_when() {
    let net = Net::new("tracer");
    let (a, b) = net.two();
    a.engine.add(b"uno");
    a.engine.add(b"dos");
    b.engine.add(b"tres");
    let before = a.status();
    assert_eq!(before["state"], "unreachable");
    assert_eq!(before["lastSyncAt"], json!(null));

    let _bridge = Bridge::between(&a, &b);
    have_all(&a, &b);
    for (mac, other) in [(&a, &b), (&b, &a)] {
        within(ms(5_000), "the time of the last sync", || {
            mac.status()["lastSyncAt"].is_string()
        });
        let mut now = mac.status();
        assert!(now["lastSyncAt"].take().as_str().unwrap().ends_with('Z'));
        let expected = json!({ "pairedMac": { "computerName": name(other.own) },
            "state": "upToDate", "problem": null, "tooLarge": null, "lastSyncAt": null });
        assert_eq!(now, expected);
    }
}

#[test]
fn the_last_sync_outlives_the_app_and_does_not_count_as_a_change() {
    let net = Net::new("last-sync");
    let mut mac = net.mac(1, 2);
    let log = "SELECT count(*) || '' FROM change_log";
    let before = mac.text(log);
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    within(ms(5_000), "the time", || {
        mac.status()["lastSyncAt"].is_string()
    });
    let at = mac.status()["lastSyncAt"].clone();
    assert_eq!(mac.text(log), before);
    drop(peer);
    mac.reopen(&net);
    let now = mac.until("state", "unreachable");
    assert_eq!(now["lastSyncAt"], at);
}

#[test]
fn a_change_made_while_connected_arrives_by_itself_within_two_seconds() {
    let net = Net::new("live");
    let (a, b) = net.two();
    let _bridge = Bridge::between(&a, &b);
    have_all(&a, &b);
    for (from, to) in [(&a, &b), (&b, &a), (&a, &b)] {
        from.engine.add(b"nuevo");
        within(ms(2_000), "a live change", || {
            to.engine.received() == from.engine.own()
        });
        have_all(&a, &b);
    }
}

#[test]
fn it_says_that_it_syncs_while_a_batch_is_being_applied() {
    let net = Net::new("applying");
    let mac = net.mac(1, 2);
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    let door = mac.engine.door.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    assert_eq!(mac.status()["state"], "syncing");
    drop(door);
    peer.gets(&Frame::Receipt(holds(1)));
    peer.send(Frame::NothingMore);
    mac.is_up_to_date();
}

#[test]
fn a_private_change_puts_nothing_on_the_wire_and_neither_does_applying() {
    let net = Net::new("private");
    let mac = net.mac(1, 2);
    let cable = Cable::to(&mac);
    let mut peer = cable.peer(&mac);
    peer.catches_up();
    mac.is_up_to_date();
    let (sent, asked) = (cable.sent_by_mac(), mac.engine.count(NEXT));
    mac.engine.add_private();
    peer.hears_nothing_for(ms(2_500));
    assert!(mac.engine.count(NEXT) > asked, "it never looked");
    // Pings go out every 15 seconds: there was none yet.
    assert_eq!(cable.sent_by_mac(), sent);
    mac.is_up_to_date();

    // What it takes moves its engine too: the receipt, and nothing after it.
    // It may look before the receipt gets here.
    let asked = mac.engine.count(NEXT);
    peer.send(batch(0, b"ajeno"));
    peer.gets(&Frame::Receipt(holds(1)));
    let sent = cable.sent_by_mac();
    peer.hears_nothing_for(ms(2_500));
    assert!(mac.engine.count(NEXT) > asked, "it never looked");
    assert_eq!(cable.sent_by_mac(), sent);
}

/// The position is read before the batch, or this would wait for the next change.
#[test]
fn a_change_made_while_a_batch_is_being_read_is_not_missed() {
    let net = Net::new("meanwhile");
    let mac = net.mac(1, 2);
    mac.engine.add_meanwhile(b"tarde");
    let mut peer = mac.peer();
    peer.greets(0);
    peer.gets(&Frame::NothingMore);
    assert_eq!(peer.next_in(ms(5_000)), batch(0, b"tarde"));
}

#[test]
fn it_says_how_many_batches_are_left() {
    let net = Net::new("left");
    let mac = net.mac(1, 2);
    for row in [b"uno", b"dos"] {
        mac.engine.add(row);
    }
    let mut peer = mac.peer();
    peer.greets(0);
    let Frame::Batch { remaining, .. } = peer.next() else {
        panic!("not a batch");
    };
    assert_eq!(remaining, 1);
}

/// On one connection, with nothing between them that holds what the other doesn't read yet: this
/// Mac takes the other's batch while its own is halfway.
#[test]
fn two_full_batches_cross_on_one_connection_when_neither_reads_first() {
    let net = Net::new("full-crossed");
    let mac = net.mac(1, 2);
    mac.engine.add(&vec![1; MAX_BATCH_BYTES - 8]);
    let session = crate::wire::knock(mac.address, 2, 1, quick()).unwrap();
    let (mut sender, mut receiver) = session.split();
    sender.send(Frame::Hello(holds(0))).unwrap();
    assert!(matches!(receiver.recv(), Ok(Frame::Hello(_))));
    thread::sleep(ms(500));
    sender
        .send(batch(0, &vec![2; MAX_BATCH_BYTES - 8]))
        .unwrap();
    assert!(matches!(receiver.recv(), Ok(Frame::Batch { .. })));
    assert_eq!(receiver.recv(), Ok(Frame::Receipt(holds(1))));
}

#[test]
fn cut_with_a_batch_halfway_the_next_connection_sends_it_whole() {
    let net = Net::new("cut-halfway");
    let mac = net.mac(1, 2);
    let row = vec![7; 4_000_000];
    mac.engine.add(&row);
    let session = crate::wire::knock(mac.address, 2, 1, quick()).unwrap();
    let closer = session.closer();
    let (mut sender, mut receiver) = session.split();
    sender.send(Frame::Hello(holds(0))).unwrap();
    assert!(matches!(receiver.recv(), Ok(Frame::Hello(_))));
    within(ms(5_000), "the batch", || mac.engine.count(NEXT) == 1);
    thread::sleep(ms(300));
    closer.close();

    let mut peer = mac.peer();
    peer.greets(0);
    assert!(peer.next() == batch(0, &row), "not the same batch");
    peer.send(Frame::Receipt(holds(1)));
    peer.gets(&Frame::NothingMore);
}

/// The other Mac answers pings and nothing else, as when its own app is stuck.
#[test]
fn a_mac_that_never_answers_is_not_waited_for_for_ever() {
    let net = Net::new("quiet");
    for has_greeted in [false, true] {
        let mac = net.mac_with(1, 2, |setup| setup.renews_after = ms(2_000));
        mac.engine.add(b"uno");
        let mut peer = mac.peer();
        if has_greeted {
            peer.greets(0);
        }
        mac.until("state", "syncing");
        peer.end();
        let now = mac.until("state", "unreachable");
        assert_eq!(now["problem"], json!(null));
    }
}

#[test]
fn up_to_date_it_stays_connected_however_long_it_is() {
    let net = Net::new("settled");
    let mac = net.mac_with(1, 2, |setup| setup.renews_after = ms(1_500));
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    peer.hears_nothing_for(ms(4_000));
}

/// Two in a row stop it, and one that moves begins the count again.
#[test]
fn a_receipt_that_moves_gives_the_next_batch_its_second_try() {
    let net = Net::new("moves");
    let mac = net.mac(1, 2);
    mac.engine.vary();
    for row in [b"uno", b"dos"] {
        mac.engine.add(row);
    }
    let mut peer = mac.peer();
    peer.greets(0);
    for held in [0, 1, 1] {
        assert!(matches!(peer.next(), Frame::Batch { .. }));
        peer.send(Frame::Receipt(holds(held)));
    }
    assert!(matches!(peer.next(), Frame::Batch { .. }));
}

#[test]
fn two_full_batches_cross_with_a_slow_engine_and_nothing_drops() {
    let net = Net::new("full");
    // Silence would end it well before the engine answers.
    let limits = Limits {
        ping_every: ms(300),
        idle: ms(1_500),
        ..quick()
    };
    let slow = |setup: &mut crate::mac::Setup| setup.limits = limits.clone();
    let (a, b) = (net.mac_with(1, 2, slow), net.mac_with(2, 1, slow));
    for (mac, byte) in [(&a, 1), (&b, 2)] {
        mac.engine.add(&vec![byte; MAX_BATCH_BYTES - 8]);
        mac.engine.take(ms(2_000));
    }
    let bridge = Bridge::cut_after(usize::MAX, &a, &b, limits.clone());
    within(ms(40_000), "both batches", || {
        a.engine.received() == b.engine.own() && b.engine.received() == a.engine.own()
    });
    a.is_up_to_date();
    b.is_up_to_date();
    assert!(!bridge.has_ended(), "it dropped");
}

#[test]
fn a_receipt_that_does_not_move_stops_that_way_alone() {
    let net = Net::new("no-progress");
    for varies in [false, true] {
        let mac = net.mac(1, 2);
        mac.engine.add(b"uno");
        if varies {
            mac.engine.vary();
        }
        let mut peer = mac.peer();
        peer.greets(0);
        // Other bytes are no progress either, and get one more try.
        for _ in 0..if varies { 2 } else { 1 } {
            assert!(matches!(peer.next(), Frame::Batch { .. }));
            peer.send(Frame::Receipt(holds(0)));
        }
        peer.gets(&Frame::Stopped(Stop::Sending));
        let now = mac.has_problem("unreadable");
        assert_eq!(now["state"], "needsYou");

        peer.send(batch(0, b"ajeno"));
        peer.gets(&Frame::Receipt(holds(1)));
        mac.engine.add(b"dos");
        peer.hears_nothing_for(ms(2_000));
        mac.has_problem("unreadable");
    }
}

#[test]
fn cut_at_any_step_the_next_connection_completes_it_and_nothing_twice() {
    let net = Net::new("cut");
    let (a, b) = net.two();
    // Hello, a batch and its receipt each way, and "nothing more" twice.
    for step in 0..=7 {
        a.engine.add(&[1, step]);
        b.engine.add(&[2, step]);
        let bridge = Bridge::cut_after(step.into(), &a, &b, quick());
        within(ms(10_000), "the cut", || bridge.has_ended() || step == 7);
        drop(bridge);
        a.until("state", "unreachable");
        b.until("state", "unreachable");
        let _bridge = Bridge::between(&a, &b);
        have_all(&a, &b);
    }
    for mac in [&a, &b] {
        assert_eq!(mac.engine.count(APPLY), 8, "one was applied twice");
    }
}

#[test]
fn closing_the_app_does_not_wait_for_the_engine_over_three_seconds() {
    let net = Net::new("closing");
    let mac = net.mac(1, 2);
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    let app = mac.app.clone();
    let guard = app.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    let since = Instant::now();
    mac.service.close();
    assert!(since.elapsed() < ms(3_500), "{:?}", since.elapsed());
    peer.end();
    drop(guard);
}

#[test]
fn an_import_that_holds_the_app_for_long_does_not_end_the_connection() {
    let net = Net::new("import");
    // Scaled down: 45 seconds of silence are the real limit.
    let limits = Limits {
        ping_every: ms(300),
        idle: ms(1_500),
        ..quick()
    };
    let mac = net.mac_with(1, 2, |setup| setup.limits = limits.clone());
    let session = crate::wire::knock(mac.address, 2, 1, limits).unwrap();
    let mut peer = crate::wire::Peer::of(session);
    peer.catches_up();
    mac.is_up_to_date();
    let guard = mac.app.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    thread::sleep(Duration::from_secs(4));
    drop(guard);
    peer.gets(&Frame::Receipt(holds(1)));
}
