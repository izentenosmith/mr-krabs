//! What stops a sync: what this Mac says of it, and what the other one can learn.

use std::thread;

use mrk_net::{Farewell, Frame, Stop};
use mrk_sync::SyncError;
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::air::{ms, quick};
use crate::fake::{APPLY, HELLO, NEXT, holds};
use crate::mac::Net;
use crate::wire::{Bridge, Cable, batch, knock, within};

fn too_large(id: &str) -> SyncError {
    SyncError::TooLarge {
        id: id.to_owned(),
        bytes: 5_000_000,
    }
}

#[test]
fn each_mac_says_which_one_to_update_and_nothing_is_written() {
    let net = Net::new("update");
    for (this_mac, here, there) in [
        (true, "updateThisMac", "updateOtherMac"),
        (false, "updateOtherMac", "updateThisMac"),
    ] {
        for call in [HELLO, NEXT, APPLY] {
            let (a, b) = net.two();
            a.engine.add(b"uno");
            b.engine.add(b"dos");
            let before = (a.database(), b.database());
            b.engine.fail(call, SyncError::UpdateNeeded { this_mac });
            let _bridge = Bridge::between(&a, &b);
            assert_eq!(b.has_problem(here)["state"], "needsYou");
            a.has_problem(there);
            assert!(b.engine.received().is_empty());
            // Before it knew, the other one may have taken what was sent to it.
            assert!(call == APPLY || a.engine.received().is_empty());
            for mac in [&a, &b] {
                assert_eq!(mac.status()["lastSyncAt"], json!(null));
            }
            assert_eq!((a.database(), b.database()), before);
        }
    }
}

#[test]
fn a_mac_that_went_back_says_so_and_nothing_changes_by_itself() {
    let net = Net::new("reset");
    let (a, b) = net.two();
    let before = (a.database(), b.database());
    let keys = (a.keys.entry(), b.keys.entry());
    a.engine.fail(NEXT, SyncError::IdentityReset);
    let _bridge = Bridge::between(&a, &b);
    let now = a.has_problem("pairAgain");
    assert!(now["pairedMac"].is_object(), "it unpaired by itself");
    b.has_problem("otherMustPairAgain");
    assert_eq!((a.database(), b.database()), before);
    assert_eq!((a.keys.entry(), b.keys.entry()), keys);
}

#[test]
fn another_household_shows_on_both() {
    let net = Net::new("household");
    for call in [NEXT, APPLY] {
        let (a, b) = net.two();
        b.engine.add(b"uno");
        a.engine.fail(call, SyncError::OtherHousehold);
        let _bridge = Bridge::between(&a, &b);
        a.has_problem("otherHousehold");
        b.has_problem("otherHousehold");
        assert!(a.engine.received().is_empty());
    }
}

/// The engine is the first to know that it isn't paired any more.
#[test]
fn one_that_the_engine_no_longer_knows_is_told_and_here_it_is_no_problem() {
    let net = Net::new("unknown");
    for call in [HELLO, NEXT, APPLY] {
        let mac = net.mac(1, 2);
        mac.engine.fail(call, SyncError::UnknownPeer);
        let mut peer = mac.peer();
        peer.send(Frame::Hello(holds(0)));
        if call == APPLY {
            assert!(matches!(peer.next(), Frame::Hello(_)));
            peer.gets(&Frame::NothingMore);
            peer.send(batch(0, b"ajeno"));
        }
        let last = peer.end().pop();
        assert_eq!(last, Some(Frame::Closing(Farewell::Unpaired)), "{call}");
        assert_eq!(mac.until("state", "unreachable")["problem"], json!(null));
    }
}

/// Its own data is at fault, and the other Mac must not see it as broken.
#[test]
fn more_bytes_than_a_message_takes_are_not_sent() {
    let net = Net::new("too-much");
    for call in [HELLO, NEXT, APPLY] {
        let mac = net.mac(1, 2);
        mac.engine.answer_too_much(call);
        let mut peer = mac.peer();
        peer.send(Frame::Hello(holds(0)));
        if call == APPLY {
            assert!(matches!(peer.next(), Frame::Hello(_)));
            peer.gets(&Frame::NothingMore);
            peer.send(batch(0, b"ajeno"));
        }
        while !matches!(peer.next(), Frame::Stopped(_)) {}
        mac.has_problem("thisMacsData");
    }
}

/// Or the person would go on solving what the other one has solved.
#[test]
fn what_stops_it_now_shows_in_the_place_of_what_ended_an_earlier_connection() {
    let net = Net::new("solved");
    let mac = net.mac(1, 2);
    let id = mac.spends("Compra Gigante", "12.000");
    let mut peer = mac.peer();
    peer.greets(0);
    peer.send(Frame::Closing(Farewell::UpdateMine));
    mac.has_problem("updateOtherMac");
    drop(peer);
    mac.engine.fail(NEXT, too_large(&id));
    let mut peer = mac.peer();
    peer.greets(0);
    let expected = json!({ "description": "Compra Gigante", "date": "2026-11-21" });
    assert_eq!(mac.until("tooLarge", expected)["problem"], "tooLarge");
}

#[test]
fn this_macs_own_cause_stays_whatever_the_other_one_says_later() {
    let net = Net::new("own-cause");
    let mac = net.mac(1, 2);
    mac.engine.fail(APPLY, SyncError::ClockAhead);
    let mut peer = mac.peer();
    peer.catches_up();
    peer.send(batch(0, b"ajeno"));
    peer.gets(&Frame::Stopped(Stop::Taking));
    peer.send(Frame::Stopped(Stop::Sending));
    // Answered after that was seen to.
    mac.engine.add(b"propio");
    assert_eq!(peer.next(), batch(0, b"propio"));
    mac.has_problem("clocksApart");
}

/// The other Mac stopped one way: this one goes on with the other, and it is tried again later.
#[test]
fn what_the_other_mac_stopped_leaves_the_other_way_and_goes_with_the_next_connection() {
    let net = Net::new("stopped-there");
    let mac = net.mac_with(1, 2, |setup| setup.renews_after = ms(3_000));
    let mut peer = mac.peer();
    peer.catches_up();
    peer.send(Frame::Stopped(Stop::Sending));
    mac.has_problem("stoppedThere");
    mac.engine.add(b"propio");
    assert_eq!(peer.next(), batch(0, b"propio"));
    peer.send(Frame::Receipt(holds(1)));
    assert_eq!(peer.end(), [Frame::NothingMore]);

    let mut peer = mac.peer();
    peer.greets(1);
    peer.gets(&Frame::NothingMore);
    peer.send(Frame::NothingMore);
    mac.is_up_to_date();
}

#[test]
fn what_is_too_large_is_named_only_on_the_mac_that_has_it() {
    let net = Net::new("too-large");
    for description in ["Compra Gigante", ""] {
        let (a, b) = net.two();
        let id = a.spends(description, "12.000");
        let category = "SELECT c.name FROM category c JOIN posting p ON p.category_id = c.id";
        let shown = match description {
            "" => a.text(category),
            _ => description.to_owned(),
        };
        a.engine.fail(NEXT, too_large(&id));
        let _bridge = Bridge::between(&a, &b);
        a.has_problem("tooLarge");
        let expected = json!({ "description": shown, "date": "2026-11-21" });
        a.until("tooLarge", expected);
        assert_eq!(b.has_problem("stoppedThere")["tooLarge"], json!(null));
    }
}

/// The hello or the receipt itself (M7/N-744): there is no transaction to show.
#[test]
fn a_hello_or_a_receipt_that_is_too_large_names_nothing() {
    let net = Net::new("too-large-own");
    for call in [HELLO, APPLY] {
        let mac = net.mac(1, 2);
        mac.engine.fail(call, too_large("hello"));
        let mut peer = mac.peer();
        if call == HELLO {
            peer.send(Frame::Hello(holds(0)));
            peer.gets(&Frame::Stopped(Stop::Taking));
            peer.gets(&Frame::Stopped(Stop::Sending));
        } else {
            peer.catches_up();
            peer.send(batch(0, b"ajeno"));
            peer.gets(&Frame::Stopped(Stop::Taking));
        }
        assert_eq!(mac.has_problem("tooLarge")["tooLarge"], json!(null));
    }
}

#[test]
fn the_other_mac_cannot_tell_why_a_batch_was_refused() {
    let net = Net::new("alike");
    let mut lengths = Vec::new();
    for (error, problem) in [
        (SyncError::ClockAhead, "clocksApart"),
        (SyncError::Malformed, "unreadable"),
        (SyncError::Storage, "thisMacsData"),
        (too_large("receipt"), "tooLarge"),
    ] {
        let mac = net.mac(1, 2);
        let cable = Cable::to(&mac);
        let mut peer = cable.peer(&mac);
        peer.catches_up();
        mac.is_up_to_date();
        mac.engine.fail(APPLY, error);
        let before = cable.sent_by_mac();
        peer.send(batch(0, b"ajeno"));
        peer.gets(&Frame::Stopped(Stop::Taking));
        mac.has_problem(problem);
        peer.hears_nothing_for(ms(2_500));
        lengths.push(cable.sent_by_mac() - before);

        // Only that way is stopped.
        mac.engine.add(b"propio");
        assert_eq!(peer.next(), batch(0, b"propio"));
        peer.send(Frame::Receipt(holds(1)));
        peer.gets(&Frame::NothingMore);
        mac.has_problem(problem);
        assert_eq!(mac.engine.count(APPLY), 1);
    }
    assert!(lengths.iter().all(|len| *len == lengths[0]), "{lengths:?}");
}

/// As the Mac whose batch was refused: it never sends it again on that connection.
#[test]
fn a_batch_that_was_refused_is_not_sent_again() {
    let net = Net::new("refused");
    let mac = net.mac(1, 2);
    mac.engine.add(b"uno");
    let mut peer = mac.peer();
    peer.greets(0);
    assert_eq!(peer.next(), batch(0, b"uno"));
    peer.send(Frame::Stopped(Stop::Taking));
    mac.has_problem("stoppedThere");
    mac.engine.add(b"dos");
    peer.hears_nothing_for(ms(2_500));
}

#[test]
fn a_stopped_connection_is_renewed_after_the_same_time_and_the_problem_goes() {
    let net = Net::new("renewed");
    for (call, error, problem) in [
        (HELLO, SyncError::Storage, "thisMacsData"),
        (NEXT, SyncError::Malformed, "unreadable"),
        (NEXT, too_large("algo"), "tooLarge"),
        (APPLY, SyncError::ClockAhead, "clocksApart"),
        (APPLY, SyncError::Storage, "thisMacsData"),
    ] {
        let mac = net.mac_with(1, 2, |setup| setup.renews_after = ms(3_000));
        mac.engine.fail(call, error);
        let mut peer = mac.peer();
        peer.send(Frame::Hello(holds(0)));
        if call == APPLY {
            assert!(matches!(peer.next(), Frame::Hello(_)));
            peer.gets(&Frame::NothingMore);
            peer.send(batch(0, b"ajeno"));
        }
        while !matches!(peer.next(), Frame::Stopped(_)) {}
        let since = std::time::Instant::now();
        let after = peer.end();
        assert!(!after.iter().any(|frame| matches!(frame, Frame::Closing(_))));
        let took = since.elapsed();
        assert!(took > ms(2_500) && took < ms(5_000), "{call}: {took:?}");
        // It stays while they are apart.
        assert_eq!(mac.has_problem(problem)["state"], "needsYou");

        mac.engine.work();
        let mut peer = mac.peer();
        peer.catches_up();
        if call == APPLY {
            peer.send(batch(0, b"ajeno"));
            peer.gets(&Frame::Receipt(holds(1)));
            peer.send(Frame::NothingMore);
        }
        mac.until("problem", json!(null));
        mac.is_up_to_date();
    }
}

/// It comes while this Mac is busy, whose own answer then has nowhere to go.
#[test]
fn why_the_other_mac_closed_shows_also_when_an_answer_was_due() {
    let net = Net::new("told-busy");
    let mac = net.mac(1, 2);
    let mut peer = mac.peer();
    peer.catches_up();
    let door = mac.engine.door.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    peer.send(Frame::Closing(Farewell::UpdateYours));
    drop(door);
    mac.has_problem("updateThisMac");
    // What it had taken is kept all the same.
    assert_eq!(mac.engine.received(), [b"ajeno"]);
}

/// Its batch was halfway, and who writes it only knows that it couldn't.
#[test]
fn why_the_other_mac_closed_shows_also_when_a_batch_was_cut_by_it() {
    let net = Net::new("told-halfway");
    // Now and then the system takes the whole batch, and none is halfway.
    let was_halfway = (0..5).any(|_| {
        let mac = net.mac(1, 2);
        mac.engine.add(&vec![7; 4_000_000]);
        let (mut sender, mut receiver) = knock(mac.address, 2, 1, quick()).unwrap().split();
        sender.send(Frame::Hello(holds(0))).unwrap();
        assert!(matches!(receiver.recv(), Ok(Frame::Hello(_))));
        // Nobody reads, so the system's buffers fill up.
        thread::sleep(ms(1_500));
        sender.send(Frame::Closing(Farewell::UpdateYours)).unwrap();
        mac.has_problem("updateThisMac");
        receiver.recv().is_err()
    });
    assert!(was_halfway, "the batch was always finished");
}

/// The hellos alone don't settle it: it would come and go with each connection.
#[test]
fn the_other_macs_last_message_is_remembered_until_something_gets_through() {
    let net = Net::new("told");
    for (why, problem) in [
        (Farewell::Unpaired, "unpairedByOther"),
        (Farewell::UpdateYours, "updateThisMac"),
        (Farewell::UpdateMine, "updateOtherMac"),
        (Farewell::OtherHousehold, "otherHousehold"),
        (Farewell::PairAgain, "otherMustPairAgain"),
    ] {
        let mac = net.mac(1, 2);
        let mut peer = mac.peer();
        peer.greets(0);
        peer.send(Frame::Closing(why));
        mac.has_problem(problem);
        let mut peer = mac.peer();
        peer.greets(0);
        peer.gets(&Frame::NothingMore);
        mac.has_problem(problem);
        peer.send(Frame::NothingMore);
        mac.is_up_to_date();
    }
}
