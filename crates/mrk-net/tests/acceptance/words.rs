//! What two Macs say of the exchange itself: nothing more, stopped, a word about joining, and the
//! last message of a session.

use std::thread;
use std::time::{Duration, Instant};

use mrk_net::*;
use pretty_assertions::assert_eq;

use crate::support::*;

/// Every one, with the kind and the body it has on the wire.
const ALL: [(u8, &[u8], Frame); 12] = [
    (8, &[], Frame::NothingMore),
    (9, &[1], Frame::Stopped(Stop::Taking)),
    (9, &[2], Frame::Stopped(Stop::Sending)),
    (10, &[1], Frame::Closing(Farewell::Unpaired)),
    (10, &[2], Frame::Closing(Farewell::UpdateYours)),
    (10, &[3], Frame::Closing(Farewell::UpdateMine)),
    (10, &[4], Frame::Closing(Farewell::OtherHousehold)),
    (10, &[5], Frame::Closing(Farewell::PairAgain)),
    (11, &[1], Frame::Word(JoinWord::Staying)),
    (11, &[2], Frame::Word(JoinWord::Leaving)),
    (12, &[1], Frame::Heard(JoinWord::Staying)),
    (12, &[2], Frame::Heard(JoinWord::Leaving)),
];

pub fn words() -> Vec<Frame> {
    ALL.into_iter().map(|(_, _, frame)| frame).collect()
}

/// Our side of a session with a peer that isn't our code.
fn facing_raw() -> (Listener, Sender, Receiver, Raw) {
    let listener = listen(Limits::default());
    let mut peer = Raw::connect(listener.local_address());
    assert_eq!(peer.dial(&key(2), TRANSPORT_VERSION).1, Some(1));
    let (sender, receiver) = taken(&listener).split();
    (listener, sender, receiver, peer)
}

#[test]
fn each_word_has_its_own_bytes_both_ways() {
    for (kind, body, frame) in ALL {
        let bytes = plain(kind, body.len() as u32, 0, body);
        let (_listener, mut sender, mut receiver, mut peer) = facing_raw();
        peer.send(&bytes);
        let got = in_time(move || receiver.recv());
        assert_eq!(got, Ok(frame.clone()), "{frame:?} read");
        let sending = thread::spawn(move || sender.send(frame));
        let (_, sealed) = peer.read().unwrap();
        assert_eq!(peer.open(&sealed), bytes, "kind {kind} written");
        drop(peer);
        sending.join().unwrap().unwrap();
    }
}

/// So that nobody who watches the network, nor the other Mac, tells one refusal from another.
#[test]
fn every_word_with_a_byte_is_as_long_as_the_others() {
    let (_listener, accepted, dialled, cable) = pair_through(Limits::default(), as_is);
    let (_kept, mut receiver) = accepted.split();
    let (mut sender, _) = dialled.split();
    let mut seen = cable.recorded().0.len();
    for (_, body, frame) in ALL {
        if body.is_empty() || matches!(frame, Frame::Closing(_)) {
            continue;
        }
        sender.send(frame.clone()).unwrap();
        assert_eq!(receiver.recv(), Ok(frame));
        let now = cable.recorded().0.len();
        assert_eq!(now - seen, 33);
        seen = now;
    }
}

#[test]
fn a_word_with_anything_else_in_it_is_malformed() {
    // What each may hold is the test above. These are next to it.
    let mut wrong = vec![plain(8, 1, 0, &[1]), plain(8, 0, 1, &[])];
    for (kind, last) in [(9, 2), (10, 5), (11, 2), (12, 2)] {
        wrong.extend([
            plain(kind, 0, 0, &[]),
            plain(kind, 1, 0, &[0]),
            plain(kind, 1, 0, &[last + 1]),
            plain(kind, 1, 0, &[255]),
            plain(kind, 2, 0, &[1, 1]),
            plain(kind, 1, 1, &[1]),
        ]);
    }
    // The pairing's, whole, and the first kind that there isn't.
    wrong.extend([
        plain(5, 1, 0, &[0]),
        plain(6, 0, 0, &[]),
        plain(7, 0, 0, &[]),
        plain(13, 0, 0, &[]),
    ]);
    for bytes in wrong {
        let (_listener, _sender, mut receiver, mut peer) = facing_raw();
        peer.send(&bytes);
        let got = in_time(move || receiver.recv());
        assert_eq!(got, Err(NetError::Malformed), "{bytes:?}");
    }
}

/// Closed at once, what crossed it unread would destroy it: TCP answers with a reset.
#[test]
fn the_last_message_arrives_after_all_that_was_sent_before_it_whatever_crosses_it() {
    for _ in 0..20 {
        let (_listener, accepted, dialled) = pair(Limits::default());
        let (mut sender, mut receiver) = accepted.split();
        let (mut far_sender, mut far_receiver) = dialled.split();
        let full = || batch(pattern(4 * 1024 * 1024), 7);
        let reading = thread::spawn(move || while receiver.recv().is_ok() {});
        // It sends without end, until it is told.
        let crossing = thread::spawn(move || while far_sender.send(full()).is_ok() {});
        let closing = thread::spawn(move || {
            sender.send(full()).unwrap();
            sender
                .send(Frame::Closing(Farewell::OtherHousehold))
                .unwrap();
            sender.send(Frame::NothingMore)
        });
        assert!(far_receiver.recv() == Ok(full()));
        let last = far_receiver.recv();
        assert_eq!(last, Ok(Frame::Closing(Farewell::OtherHousehold)));
        assert!(far_receiver.recv().is_err());
        let after = in_time(move || closing.join().unwrap());
        // By either of the two.
        assert!(after.is_err(), "the session goes on");
        crossing.join().unwrap();
        reading.join().unwrap();
    }
}

#[test]
fn the_last_message_waits_a_second_at_most_for_the_other_to_close() {
    let (_listener, mut sender, mut receiver, peer) = facing_raw();
    let reading = thread::spawn(move || receiver.recv());
    let start = Instant::now();
    sender.send(Frame::Closing(Farewell::Unpaired)).unwrap();
    let took = start.elapsed();
    assert!(
        took >= ms(900) && took < Duration::from_secs(5),
        "it took {took:?}"
    );
    assert_eq!(sender.send(Frame::NothingMore), Err(NetError::Closed));
    assert_eq!(reading.join().unwrap(), Err(NetError::Closed));
    drop(peer);
}
