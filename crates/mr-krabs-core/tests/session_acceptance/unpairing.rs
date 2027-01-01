//! Unpaired while connected (REQ-813).

use std::sync::Arc;
use std::thread;

use mrk_net::{Farewell, Frame, JoinWord};
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::air::ms;
use crate::fake::{APPLY, Words};
use crate::mac::Net;
use crate::wire::{Bridge, batch, knock, within};

#[test]
fn the_other_mac_is_told_and_the_next_connection_is_refused() {
    let net = Net::new("told-unpaired");
    let (a, b) = net.two();
    let _bridge = Bridge::between(&a, &b);
    a.is_up_to_date();
    b.is_up_to_date();
    let now = a.ok("sync_unpair", json!({}));
    let alone = json!({ "pairedMac": null, "state": null, "problem": null,
                        "tooLarge": null, "lastSyncAt": null });
    assert_eq!(now, alone);
    a.engine.add(b"tarde");
    assert_eq!(b.has_problem("unpairedByOther")["state"], "needsYou");
    assert!(b.engine.received().is_empty());
    assert!(knock(a.address, a.other, a.own, crate::air::quick()).is_err());
}

#[test]
fn a_batch_that_waits_for_the_app_is_not_applied_after_the_answer() {
    let net = Net::new("waiting-batch");
    let mac = net.mac(1, 2);
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    let guard = mac.app.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    let service = mac.service.clone();
    let unpairing = thread::spawn(move || service.dispatch("sync_unpair", json!({})));
    // The engine is busy, and it is told all the same.
    let told = peer.next_in(ms(1_500));
    assert_eq!(told, Frame::Closing(Farewell::Unpaired));
    assert!(!unpairing.is_finished(), "it answered before it was saved");
    drop(guard);
    unpairing.join().unwrap().unwrap();
    // Either came first; from here on nothing is.
    let received = mac.engine.received();
    assert!(peer.end().is_empty());
    thread::sleep(ms(1_000));
    assert_eq!(mac.engine.received(), received);
    assert_eq!(mac.engine.count(APPLY), 1);
}

/// The engine asks whether they are paired, in its own transaction. Nothing before it could: the
/// batch was taken while they were.
#[test]
fn what_was_already_taken_does_nothing_once_it_is_unpaired() {
    let net = Net::new("already-taken");
    let words = Arc::new(Words::default());
    let given = words.clone();
    let mac = net.mac_with(1, 2, |setup| setup.joining = Some(given));
    let mut peer = mac.peer();
    peer.catches_up();
    mac.is_up_to_date();
    let door = mac.engine.door.lock().unwrap();
    peer.send(batch(0, b"ajeno"));
    within(ms(5_000), "the call", || mac.engine.count(APPLY) == 1);
    peer.send(Frame::Word(JoinWord::Staying));
    thread::sleep(ms(300));
    mac.ok("sync_unpair", json!({}));
    drop(door);
    assert_eq!(peer.end(), [Frame::Closing(Farewell::Unpaired)]);
    within(ms(5_000), "the engine's answer", || {
        mac.engine.refused() == 1
    });
    thread::sleep(ms(300));
    assert!(mac.engine.received().is_empty());
    assert!(words.heard.lock().unwrap().is_empty());
}

/// One that takes no more bytes can't be told: it is cut, and unpairing doesn't wait for it.
#[test]
fn with_a_batch_halfway_it_is_cut_at_once() {
    let net = Net::new("halfway");
    // Now and then the system takes the whole batch, and none is halfway.
    let was_halfway = (0..5).any(|_| {
        let mac = net.mac(1, 2);
        mac.engine.add(&vec![7; 4_000_000]);
        let (mut sender, mut receiver) = knock(mac.address, 2, 1, crate::air::quick())
            .unwrap()
            .split();
        sender.send(Frame::Hello(crate::fake::holds(0))).unwrap();
        assert!(matches!(receiver.recv(), Ok(Frame::Hello(_))));
        // Nobody reads, so the system's buffers fill up.
        thread::sleep(ms(1_500));
        let since = std::time::Instant::now();
        mac.ok("sync_unpair", json!({}));
        assert!(since.elapsed() < ms(1_000), "{:?}", since.elapsed());
        let Ok(batch) = receiver.recv() else {
            return true;
        };
        assert!(matches!(batch, Frame::Batch { .. }));
        // It had all left, so there was time to tell it.
        assert_eq!(receiver.recv(), Ok(Frame::Closing(Farewell::Unpaired)));
        eprintln!("the system took it whole");
        false
    });
    assert!(was_halfway, "the batch was always finished");
}
