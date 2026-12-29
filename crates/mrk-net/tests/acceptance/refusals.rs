//! Who is refused, and what each side learns from it.

use std::thread;

use mrk_net::*;
use pretty_assertions::assert_eq;

use crate::support::*;

const ACCEPTED: u8 = 1;
const VERSION_DIFFERS: u8 = 3;

fn only_handshake(bytes: &[u8]) -> bool {
    records(bytes).iter().all(|(kind, _)| *kind == HANDSHAKE)
}

/// What the dialler gets, what the listener gets, and the recording of each direction.
type Attempt = (
    Result<Session, NetError>,
    Option<Session>,
    (Vec<u8>, Vec<u8>),
);

/// Dials as `dialer` a listener that trusts key 2.
fn attempt(dialer: &StaticKey, trust: Trust) -> Attempt {
    let listener = listen(Limits::default());
    let cable = Cable::to(listener.local_address(), as_is);
    let dialled = Dialer::new(dialer, trust, Limits::default()).next(cable.address);
    let wait = if dialled.is_ok() { PATIENCE } else { ms(300) };
    let accepted = listener.next(wait).unwrap();
    (dialled, accepted, cable.recorded())
}

#[test]
fn ac03_a_session_opens_only_when_the_listener_trusts_the_key() {
    let (dialled, accepted, _) = attempt(&key(2), trusts(&key(1)));
    assert!(dialled.is_ok() && accepted.is_some());

    let (dialled, accepted, (said, heard)) = attempt(&key(3), trusts(&key(1)));
    assert_eq!(dialled.err(), Some(NetError::RefusedByPeer));
    assert!(accepted.is_none());
    assert_eq!((records(&said).len(), records(&heard).len()), (2, 2));
    assert!(only_handshake(&said) && only_handshake(&heard));
}

#[test]
fn ac03_a_key_revoked_after_a_session_is_refused_the_next_time() {
    let is_paired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let asked = is_paired.clone();
    let trust: Trust = std::sync::Arc::new(move |peer| {
        *peer == key(2).public() && asked.load(std::sync::atomic::Ordering::SeqCst)
    });
    let listener = Listener::start(local(), &key(1), trust, Limits::default()).unwrap();
    let first = dial(listener.local_address(), Limits::default());
    assert!(first.is_ok() && listener.next(PATIENCE).unwrap().is_some());
    is_paired.store(false, std::sync::atomic::Ordering::SeqCst);
    let cable = Cable::to(listener.local_address(), as_is);
    let second = dial(cable.address, Limits::default());
    assert_eq!(second.err(), Some(NetError::RefusedByPeer));
    assert!(listener.next(ms(300)).unwrap().is_none());
    let (said, heard) = cable.recorded();
    assert!(only_handshake(&said) && only_handshake(&heard));
}

#[test]
fn ac04_a_dialler_hangs_up_on_a_stranger_without_saying_who_it_is() {
    let (dialled, accepted, (said, _)) = attempt(&key(2), trusts_nobody());
    assert_eq!(dialled.err(), Some(NetError::UnknownPeer));
    assert!(accepted.is_none());
    // Its first message is a fresh key and nothing else.
    let said = records(&said);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].1.len(), 32);
}

#[test]
fn ac06_a_session_replayed_to_the_listener_is_refused() {
    let (listener, accepted, dialled, cable) = pair_through(Limits::default(), as_is);
    let (mut one, mut other) = (accepted.split(), dialled.split());
    other.0.send(batch(pattern(1_000), 0)).unwrap();
    assert_eq!(one.1.recv().unwrap(), batch(pattern(1_000), 0));
    let (said, _) = cable.recorded();
    assert!(records(&said).iter().any(|(kind, _)| *kind == DATA));

    let mut replay = Raw::connect(listener.local_address());
    // It may hang up before taking it all.
    let _ = std::io::Write::write_all(&mut replay.stream, &said);
    let mut heard = Vec::new();
    let _ = std::io::Read::read_to_end(&mut replay.stream, &mut heard);
    assert!(records(&heard).len() <= 1 && only_handshake(&heard));
    assert!(listener.next(ms(300)).unwrap().is_none());
    assert_talk(&mut one, &mut other);
}

/// Sends three frames through `change`, whose 0 and 1 are the handshake; gives what arrived.
fn through(change: Change) -> (Vec<Frame>, NetError) {
    let (_listener, accepted, dialled, _cable) = pair_through(Limits::default(), change);
    let (_sender, mut receiver) = accepted.split();
    let (mut sender, _receiver) = dialled.split();
    for n in 1..=3 {
        // It may be cut before the last.
        let _ = sender.send(Frame::Hello(vec![n; 50]));
    }
    in_time(move || {
        let mut arrived = Vec::new();
        loop {
            match receiver.recv() {
                Ok(frame) => arrived.push(frame),
                Err(e) => {
                    assert_eq!(receiver.recv(), Err(e), "the session is over");
                    return (arrived, e);
                }
            }
        }
    })
}

#[test]
fn ac07_a_record_altered_repeated_dropped_or_reordered_ends_the_session() {
    let first = vec![Frame::Hello(vec![1; 50])];
    let altered: Change = |n, mut record| {
        if n == 3 {
            record[20] ^= 1;
        }
        vec![record]
    };
    assert_eq!(through(altered), (first.clone(), NetError::BadCrypto));
    let repeated: Change = |n, record| match n {
        2 => vec![record.clone(), record],
        _ => vec![record],
    };
    assert_eq!(through(repeated), (first.clone(), NetError::BadCrypto));
    let dropped: Change = |n, record| if n == 3 { vec![] } else { vec![record] };
    assert_eq!(through(dropped), (first.clone(), NetError::BadCrypto));
    static HELD: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
    let reordered: Change = |n, record| match n {
        3 => {
            *HELD.lock().unwrap() = record;
            vec![]
        }
        4 => vec![record, HELD.lock().unwrap().clone()],
        _ => vec![record],
    };
    assert_eq!(through(reordered), (first, NetError::BadCrypto));
}

#[test]
fn ac08_both_macs_learn_which_one_to_update() {
    let ours = TRANSPORT_VERSION;
    for (theirs, this_mac) in [(ours - 1, false), (ours + 1, true)] {
        // They dial us.
        let listener = listen(Limits::default());
        let mut peer = Raw::connect(listener.local_address());
        assert_eq!(peer.dial(&key(2), theirs), (ours, Some(VERSION_DIFFERS)));
        let told = listener.next(PATIENCE);
        assert_eq!(told.err(), Some(NetError::UpdateNeeded { this_mac }));
        assert!(peer.is_cut_after(0), "nothing follows the verdict");

        // We dial them.
        let (entry, address) = raw_listener();
        let answering = thread::spawn(move || {
            let mut peer = Raw::on(entry.accept().unwrap().0);
            let heard = peer.answer(&key(1), theirs, VERSION_DIFFERS);
            (heard, peer.is_cut_after(0))
        });
        let told = dial(address, Limits::default());
        assert_eq!(told.err(), Some(NetError::UpdateNeeded { this_mac }));
        assert_eq!(answering.join().unwrap(), (ours, true));
    }
}

#[test]
fn ac09_neither_a_stranger_nor_a_man_in_the_middle_can_ask_for_an_update() {
    // The contrast: from the paired Mac, the same version does.
    let listener = listen(Limits::default());
    let mut paired = Raw::connect(listener.local_address());
    paired.dial(&key(2), 9);
    let told = listener.next(PATIENCE).err();
    assert_eq!(told, Some(NetError::UpdateNeeded { this_mac: true }));

    let mut stranger = Raw::connect(listener.local_address());
    let (_, verdict) = stranger.dial(&key(3), 9);
    assert_eq!(verdict, Some(2), "not paired");
    assert!(listener.next(ms(300)).unwrap().is_none());

    // The version is the last 18 bytes of the dialler's second message.
    let altered: Change = |n, mut record| {
        if n == 1 {
            let at = record.len() - 18;
            record[at] ^= 1;
        }
        vec![record]
    };
    let cable = Cable::to(listener.local_address(), altered);
    let told = dial(cable.address, Limits::default()).err();
    assert_eq!(told, Some(NetError::Disconnected));
    assert!(listener.next(ms(300)).unwrap().is_none());

    // A paired Mac that accepts while its version differs is not believed.
    let (entry, address) = raw_listener();
    thread::spawn(move || {
        Raw::on(entry.accept().unwrap().0).answer(&key(1), 9, ACCEPTED);
    });
    let told = dial(address, Limits::default()).err();
    assert_eq!(told, Some(NetError::Malformed));
}

#[test]
fn nothing_altered_on_the_way_back_can_ask_for_an_update() {
    let listener = listen(Limits::default());
    // The version is the last 18 bytes of the listener's message, and the verdict its second.
    let version: Change = |n, mut record| {
        let at = record.len() - 18;
        record[at] ^= u8::from(n == 0);
        vec![record]
    };
    let verdict: Change = |n, mut record| {
        record[3] ^= u8::from(n == 1);
        vec![record]
    };
    for change in [version, verdict] {
        let cable = Cable::changing(listener.local_address(), as_is, change);
        let told = dial(cable.address, Limits::default()).err();
        assert_eq!(told, Some(NetError::BadCrypto));
    }
    let cable = Cable::changing(listener.local_address(), as_is, as_is);
    assert!(dial(cable.address, Limits::default()).is_ok());
}

/// What our dialler says of a listener with this key, version and verdict.
fn told_by(key_seed: u8, version: u16, verdict: u8) -> Option<NetError> {
    let (entry, address) = raw_listener();
    thread::spawn(move || {
        let mut peer = Raw::on(entry.accept().unwrap().0);
        // It panics when the dialler hangs up first, as it should on a stranger.
        peer.answer(&key(key_seed), version, verdict);
        peer.is_cut_after(0)
    });
    dial(address, Limits::default()).err()
}

#[test]
fn a_listener_we_do_not_trust_is_a_stranger_whatever_its_version() {
    for version in [
        TRANSPORT_VERSION - 1,
        TRANSPORT_VERSION,
        TRANSPORT_VERSION + 1,
    ] {
        let told = told_by(3, version, VERSION_DIFFERS);
        assert_eq!(told, Some(NetError::UnknownPeer), "version {version}");
    }
}

#[test]
fn a_verdict_that_contradicts_the_versions_is_malformed() {
    let ours = TRANSPORT_VERSION;
    let malformed = Some(NetError::Malformed);
    assert_eq!(told_by(1, ours, VERSION_DIFFERS), malformed);
    assert_eq!(told_by(1, ours + 1, ACCEPTED), malformed);
    assert_eq!(told_by(1, ours, 0), malformed);
    // The contrast: one that agrees is believed.
    let this_mac = true;
    let told = told_by(1, ours + 1, VERSION_DIFFERS);
    assert_eq!(told, Some(NetError::UpdateNeeded { this_mac }));
}
