//! Once the code is right: what counts, and what each side is left with when it doesn't.

use std::thread;
use std::time::Instant;

use mrk_net::wire::Message;
use mrk_net::*;
use pretty_assertions::assert_eq;

use super::macs::*;
use super::raw::*;
use crate::privacy::logged;
use crate::support::*;

#[test]
fn ac08_nothing_counts_before_the_joiner_confirms_and_the_host_accepts() {
    let (_host, pairing, joined) = undecided(Limits::default());
    assert_eq!(joined.other_mac(), &seen(&mac(1)));
    assert!(pairing.next(ms(500)).unwrap().is_none(), "nobody confirmed");

    let joining = thread::spawn(move || joined.confirm());
    let confirmed = confirmed(&pairing).unwrap();
    thread::sleep(ms(500));
    assert!(!joining.is_finished(), "nobody accepted");
    confirmed.accept().unwrap();
    assert_eq!(joining.join().unwrap(), Ok(seen(&mac(1))));
}

#[test]
fn ac09_a_refusal_reaches_the_other_with_its_reason_whoever_refuses() {
    // Pings cross everything that is said.
    let busy = Limits {
        ping_every: ms(1),
        farewell: ms(20_000),
        ..Limits::default()
    };
    for reason in [CANCELLED, 1, 77, 255].into_iter().cycle().take(24) {
        let refused = PairingError::Refused { reason };
        let (_host, pairing, joined) = undecided(busy.clone());
        let start = Instant::now();
        joined.refuse(reason);
        assert!(
            start.elapsed() < busy.farewell / 2,
            "the other did not hang up"
        );
        assert_eq!(pairing.next(PATIENCE).err(), Some(refused));

        let (_host, pairing, joined) = undecided(busy.clone());
        pairing.refuse(reason);
        assert_eq!(joined.check(PATIENCE), Err(refused));
        assert_eq!(joined.confirm(), Err(refused));

        let (_host, pairing, joined) = undecided(busy.clone());
        let joining = thread::spawn(move || joined.confirm());
        confirmed(&pairing).unwrap().refuse(reason);
        assert_eq!(joining.join().unwrap(), Err(refused));
    }
}

#[test]
fn a_joiner_may_still_cancel_while_it_waits_for_the_answer() {
    let refused = PairingError::Refused { reason: CANCELLED };
    let (_host, pairing, joined) = undecided(Limits::default());
    let refuser = joined.refuser();
    let joining = thread::spawn(move || joined.confirm());
    let word = confirmed(&pairing).unwrap();
    refuser.refuse(CANCELLED);
    assert_eq!(pairing.next(PATIENCE).err(), Some(refused));
    assert_eq!(word.accept(), Err(refused));
    assert_eq!(joining.join().unwrap(), Err(PairingError::NoAnswer));

    // Crossing the acceptance, one of the two wins, and both Macs know which.
    for _ in 0..50 {
        let (_host, pairing, joined) = undecided(Limits::default());
        let refuser = joined.refuser();
        let joining = thread::spawn(move || joined.confirm());
        let word = confirmed(&pairing).unwrap();
        let refusing = thread::spawn(move || refuser.refuse(CANCELLED));
        let accepted = word.accept();
        let joined = joining.join().unwrap();
        refusing.join().unwrap();
        match accepted {
            Ok(()) => assert_eq!(joined, Ok(seen(&mac(1)))),
            Err(e) => assert_eq!((e, joined), (refused, Err(PairingError::NoAnswer))),
        }
    }
}

/// The joiner stopped waiting, though nobody could tell the host.
#[test]
fn a_host_does_not_accept_once_the_joiner_has_stopped_waiting() {
    let host = host(quick());
    let mut joiner = RawMac::joiner(host.local_address(), key(2));
    joiner.join(host.code().digits(), (TRANSPORT_VERSION, [2; 16], b""));
    let pairing = proved(&host);
    joiner.say_sealed(&Message::Confirmed);
    let confirmed = confirmed(&pairing).unwrap();
    thread::sleep(quick().answer);
    assert_eq!(confirmed.accept(), Err(NetError::TimedOut.into()));
}

/// Just after the end, before anything has noticed it.
#[test]
fn what_could_not_be_said_is_an_error_on_either_side() {
    let closed = PairingError::from(NetError::Closed);
    for _ in 0..50 {
        let (_host, pairing, joined) = undecided(Limits::default());
        let joining = thread::spawn(move || joined.confirm());
        let confirmed = confirmed(&pairing).unwrap();
        pairing.closer().close();
        assert_eq!(confirmed.accept(), Err(closed));
        assert_eq!(joining.join().unwrap(), Err(PairingError::NoAnswer));

        let (_host, _pairing, joined) = undecided(Limits::default());
        joined.closer().close();
        assert_eq!(joined.confirm(), Err(closed), "it had confirmed nothing");
    }
}

/// Over a real network it may still be on its way, and closing would destroy it if a ping crosses.
#[test]
fn a_refusal_is_given_time_to_arrive_but_not_for_ever() {
    let limits = Limits::default();
    let host = host(limits.clone());
    let mut slow = RawMac::joiner(host.local_address(), key(2));
    slow.join(host.code().digits(), (TRANSPORT_VERSION, [2; 16], b""));
    let pairing = proved(&host);
    let start = Instant::now();
    let refusing = thread::spawn(move || pairing.refuse(9));
    thread::sleep(ms(300));
    slow.say_sealed(&Message::Ping);
    assert_eq!(slow.hear_sealed(), Some(Message::Refused(9)));
    refusing.join().unwrap();
    let took = start.elapsed();
    assert!(took >= limits.farewell && took < ms(5_000), "{took:?}");
}

#[test]
fn only_a_refusal_that_was_said_is_logged_as_one() {
    logged();
    let (_host, pairing, joined) = undecided(Limits::default());
    pairing.refuse(201);
    assert!(joined.check(PATIENCE).is_err());
    assert!(logged().contains("reason=201"));

    let (_host, pairing, joined) = undecided(Limits::default());
    finish(&pairing, joined);
    pairing.refuse(202);
    assert!(!logged().contains("reason=202"), "they are paired");
}

#[test]
fn ac10_a_connection_cut_at_each_step_leaves_what_the_brief_says() {
    let lost = || PairingError::from(NetError::Disconnected);
    // The first two records of each side are the exchange; then the joiner's third.
    for (from, nth) in [
        (From::Joiner, 0),
        (From::Host, 0),
        (From::Joiner, 1),
        (From::Host, 1),
    ] {
        let host = host(quick());
        let wire = Wire::to(host.local_address(), from, nth, Spoil::Cut);
        let told = join(wire.address, &typed(&host), quick());
        assert_eq!(told.err(), Some(lost()), "{from:?} {nth}");
        match (from, nth) {
            (From::Joiner, 0) => {
                assert!(host.next(ms(300)).unwrap().is_none());
                assert_eq!(host.tries_left(), 3);
            }
            (From::Host, 1) => assert_ended(&host, lost()),
            _ => assert_failed(&host, lost(), 2),
        }
    }

    let host = host(quick());
    let wire = Wire::to(host.local_address(), From::Joiner, 2, Spoil::Cut);
    let joined = join(wire.address, &typed(&host), quick()).unwrap();
    assert_ended(&host, lost());
    assert_eq!(joined.check(PATIENCE), Err(lost()));

    // The confirmation lost, then the answer.
    let host = self::host(quick());
    let wire = Wire::to(host.local_address(), From::Joiner, 3, Spoil::Cut);
    let (hosted, joined) = agree(&host, wire.address, quick());
    assert_eq!((hosted, joined), (Err(lost()), Err(PairingError::NoAnswer)));
    let host = self::host(quick());
    let wire = Wire::to(host.local_address(), From::Host, 2, Spoil::Cut);
    let (hosted, joined) = agree(&host, wire.address, quick());
    assert_eq!(hosted, Ok(seen(&mac(2))), "the one case left on one side");
    assert_eq!(joined, Err(PairingError::NoAnswer));

    // The host could not say it: the joiner had gone.
    let (_host, pairing, joined) = undecided(quick());
    let closer = joined.closer();
    let joining = thread::spawn(move || joined.confirm());
    let confirmed = confirmed(&pairing).unwrap();
    closer.close();
    assert_eq!(joining.join().unwrap(), Err(PairingError::NoAnswer));
    eventually("the host knows", || pairing.next(ms(0)).is_err());
    assert_eq!(confirmed.accept(), Err(lost()));

    // Nobody answers the confirmation.
    let (_host, pairing, joined) = undecided(quick());
    let start = Instant::now();
    assert_eq!(joined.confirm(), Err(PairingError::NoAnswer));
    let took = start.elapsed();
    assert!(took >= quick().answer && took < ms(5_000), "{took:?}");
    eventually("the host knows", || pairing.next(ms(0)).is_err());
}

#[test]
fn ac11_a_person_may_take_long_and_a_mac_that_vanished_is_noticed() {
    let limits = Limits {
        ping_every: ms(200),
        idle: ms(1_500),
        ..Limits::default()
    };
    let (_host, pairing, joined) = undecided(limits.clone());
    assert!(pairing.next(ms(4_000)).unwrap().is_none());
    assert_eq!(joined.check(ms(0)), Ok(()));
    finish(&pairing, joined);

    let host = host(limits.clone());
    let mut mute = RawMac::joiner(host.local_address(), key(2));
    mute.join(host.code().digits(), (TRANSPORT_VERSION, [2; 16], b""));
    let pairing = proved(&host);
    let start = Instant::now();
    assert_eq!(
        pairing.next(PATIENCE).err(),
        Some(NetError::TimedOut.into())
    );
    assert!(start.elapsed() >= ms(1_000));

    let (entry, address) = raw_listener();
    let answering = thread::spawn(move || {
        let mut mute = RawMac::host(entry.accept().unwrap().0, key(1));
        mute.receive("123456", (TRANSPORT_VERSION, [1; 16], b""));
        mute
    });
    let joined = join(address, &Code::parse("123456").unwrap(), limits).unwrap();
    let _mute = answering.join().unwrap();
    assert_eq!(joined.check(PATIENCE), Err(NetError::TimedOut.into()));
}

#[test]
fn ac12_both_learn_which_mac_to_update_only_with_the_right_code() {
    let ours = TRANSPORT_VERSION;
    for (theirs, this_mac) in [(ours - 1, false), (ours + 1, true)] {
        let update = PairingError::from(NetError::UpdateNeeded { this_mac });
        // Whatever another version says after its number is not read.
        let host = host(Limits::default());
        let mut other = RawMac::joiner(host.local_address(), key(2));
        let (version, ..) = other.join(host.code().digits(), (theirs, [1; 16], b"otra"));
        assert_eq!(version, ours);
        assert_ended(&host, update);
        let told = join(host.local_address(), &typed(&host), Limits::default());
        assert_eq!(told.err(), Some(PairingError::CodeGone));

        let (entry, address) = raw_listener();
        let answering = thread::spawn(move || {
            let mut other = RawMac::host(entry.accept().unwrap().0, key(1));
            other.receive("123456", (theirs, [2; 16], b"")).0
        });
        let told = join(address, &Code::parse("123456").unwrap(), Limits::default());
        assert_eq!(told.err(), Some(update));
        assert_eq!(answering.join().unwrap(), ours);
    }

    // Nothing else is looked at: neither what is missing nor what is wrong.
    let next = (ours + 1).to_be_bytes();
    let update = PairingError::from(NetError::UpdateNeeded { this_mac: true });
    for (said, public) in [
        (next.to_vec(), None),
        ([&next[..], &[2; 16]].concat(), Some([0; 32])),
    ] {
        let host = host(Limits::default());
        let mut other = RawMac::joiner(host.local_address(), key(2));
        if let Some(public) = public {
            other = other.with_low_order(public);
        }
        other.begin(host.code().digits());
        other.hear_key();
        other.prove();
        assert!(other.hear_host().is_ok());
        other.introduce_as(&said);
        assert_ended(&host, update);
    }

    // With a wrong code there is nothing to say about versions.
    let host = host(Limits::default());
    let mut other = RawMac::joiner(host.local_address(), key(2));
    other.begin(wrong(&host).digits());
    other.hear_key();
    other.prove();
    assert_eq!(other.hear_host(), Err(WRONG_CODE));
    assert_failed(&host, PairingError::WrongCode, 2);

    // The version comes first in what each says: 16 bytes of tag, the card, the id, itself.
    let bad = || PairingError::from(NetError::BadCrypto);
    let at = 16 + mac(1).card.len() + 16;
    let host = self::host(quick());
    let wire = Wire::to(host.local_address(), From::Joiner, 2, Spoil::Alter(at));
    let _joined = join(wire.address, &typed(&host), quick());
    assert_ended(&host, bad());
    let host = self::host(quick());
    let wire = Wire::to(host.local_address(), From::Host, 1, Spoil::Alter(at));
    let told = join(wire.address, &typed(&host), quick());
    assert_eq!(told.err(), Some(bad()));
}

#[test]
fn ac23_one_closer_ends_a_session_a_dialler_a_joiner_and_a_pairing() {
    let closed = PairingError::from(NetError::Closed);
    let limits = Limits::default();
    let (_host, pairing, joined) = undecided(limits.clone());
    let (_host, other_pairing, other_joined) = undecided(limits.clone());
    let mut joiner = Joiner::new(&mac(2), limits.clone()).unwrap();
    let trust: Trust = std::sync::Arc::new(|_| true);
    let listener = Listener::start(local(), &key(1), trust.clone(), limits.clone()).unwrap();
    let mut dialer = Dialer::new(&key(2), trust, limits);
    let session = dialer.next(listener.local_address()).unwrap();

    let closers: Vec<Closer> = vec![
        pairing.closer(),
        other_joined.closer(),
        joiner.closer(),
        dialer.closer(),
        session.closer(),
    ];
    closers.iter().for_each(Closer::close);

    assert_eq!(pairing.next(PATIENCE).err(), Some(closed));
    assert_eq!(joined.check(PATIENCE), Err(NetError::Disconnected.into()));
    assert_eq!(other_joined.check(PATIENCE), Err(closed));
    assert_eq!(other_joined.confirm(), Err(closed));
    let ended = other_pairing.next(PATIENCE);
    assert_eq!(ended.err(), Some(NetError::Disconnected.into()));
    let told = joiner.next(local(), &Code::parse("123456").unwrap());
    assert_eq!(told.err(), Some(closed));
    let told = dialer.next(listener.local_address());
    assert_eq!(told.err(), Some(NetError::Closed));
    assert_eq!(session.split().1.recv(), Err(NetError::Closed));
}
