//! Peers that are this Mac itself, that have a key anyone can use, or that don't know the code.

use std::io::Write;
use std::thread;

use mrk_net::wire::{Message, Stage, read_record};
use mrk_net::*;
use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::macs::*;
use super::raw::*;
use crate::privacy::{logged, shows};
use crate::support::*;

#[test]
fn ac13_a_mac_with_this_ones_id_or_key_is_refused_on_both() {
    let same = PairingError::SameDevice;
    let same_id = ThisMac {
        device_id: [1; 16],
        ..mac(2)
    };
    let same_key = ThisMac {
        key: key(1),
        ..mac(2)
    };
    for twin in [same_id, same_key] {
        let host = host(Limits::default());
        let mut joiner = Joiner::new(&twin, Limits::default()).unwrap();
        let told = joiner.next(host.local_address(), &typed(&host));
        assert_eq!(told.err(), Some(same));
        assert_ended(&host, same);
    }
}

/// Every encoding of a point of low order on Curve25519 or its twist: `cr.yp.to/ecdh.html`.
fn low_order() -> Vec<[u8; 32]> {
    let hex = |text: &str| -> [u8; 32] {
        std::array::from_fn(|n| u8::from_str_radix(&text[2 * n..2 * n + 2], 16).unwrap())
    };
    let mut one = [0; 32];
    one[0] = 1;
    let near_p = |last: u8| {
        let mut key = [255; 32];
        (key[0], key[31]) = (last, 127);
        key
    };
    let keys = [
        [0; 32],
        one,
        hex("e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800"),
        hex("5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157"),
        near_p(0xec),
        near_p(0xed),
        near_p(0xee),
    ];
    // The highest bit is ignored.
    let high = keys.map(|mut key| {
        key[31] |= 128;
        key
    });
    [keys, high].concat()
}

#[test]
fn ac14_a_key_that_anyone_can_use_is_refused() {
    let malformed = NetError::Malformed;
    for low in low_order() {
        assert_eq!(PublicKey::try_from(&low[..]), Err(malformed), "{low:?}");
    }
    for low in [low_order()[0], low_order()[3], low_order()[13]] {
        let host = host(Limits::default());
        let mut peer = RawMac::joiner(host.local_address(), key(2)).with_low_order(low);
        peer.join(host.code().digits(), (TRANSPORT_VERSION, [2; 16], b""));
        assert_ended(&host, malformed.into());

        let (entry, address) = raw_listener();
        thread::spawn(move || {
            let stream = entry.accept().unwrap().0;
            let mut peer = RawMac::host(stream, key(1)).with_low_order(low);
            peer.receive("123456", (TRANSPORT_VERSION, [1; 16], b""));
        });
        let told = join(address, &Code::parse("123456").unwrap(), Limits::default());
        assert_eq!(told.err(), Some(malformed.into()));

        // In a session, though whoever is asked would trust anyone.
        let trust: Trust = std::sync::Arc::new(|_| true);
        let listener = Listener::start(local(), &key(1), trust, Limits::default()).unwrap();
        let mut peer = Raw::connect(listener.local_address());
        let pattern = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
        let prologue = b"mr-krabs/lan/session";
        let mut noise = handshake(pattern, prologue, &key(2), true, None, Some(low));
        let mut out = [0; 128];
        let len = noise.write_message(b"", &mut out).unwrap();
        peer.write(&record(HANDSHAKE, &out[..len]));
        noise
            .read_message(&peer.read().unwrap().1, &mut [0; 128])
            .unwrap();
        let version = TRANSPORT_VERSION.to_be_bytes();
        let len = noise.write_message(&version, &mut out).unwrap();
        peer.write(&record(HANDSHAKE, &out[..len]));
        assert!(peer.is_cut_after(0));
        assert!(listener.next(ms(300)).unwrap().is_none());
    }
}

/// The one who proved the code is still not trusted to follow the order.
#[test]
fn a_word_out_of_turn_ends_the_pairing() {
    let malformed = PairingError::from(NetError::Malformed);
    let hello = || Message::Frame(Frame::Hello(vec![1]));
    // An acceptance that nobody asked for, the other side's word, and a session's frame.
    for word in [Message::Accepted, Message::Confirmed, hello()] {
        let (entry, address) = raw_listener();
        let answering = thread::spawn(move || {
            let mut peer = RawMac::host(entry.accept().unwrap().0, key(1));
            peer.receive("123456", (TRANSPORT_VERSION, [1; 16], b""));
            peer.say_sealed(&word);
            peer
        });
        let code = Code::parse("123456").unwrap();
        let joined = join(address, &code, Limits::default()).unwrap();
        let _peer = answering.join().unwrap();
        assert_eq!(joined.check(PATIENCE), Err(malformed));
        assert_eq!(joined.confirm(), Err(malformed));
    }
    let twice = vec![Message::Confirmed, Message::Confirmed];
    for words in [vec![Message::Accepted], vec![hello()], twice] {
        let host = host(Limits::default());
        let mut peer = RawMac::joiner(host.local_address(), key(2));
        peer.join(host.code().digits(), (TRANSPORT_VERSION, [2; 16], b""));
        let pairing = proved(&host);
        words.iter().for_each(|word| peer.say_sealed(word));
        let ended = loop {
            match pairing.next(PATIENCE) {
                Ok(confirmed) => drop(confirmed),
                Err(e) => break e,
            }
        };
        assert_eq!(ended, malformed);
    }
}

#[test]
fn ac15_nothing_spoilt_on_the_way_pairs_anyone() {
    // The contrast: the same wire, spoiling nothing.
    let host = host(quick());
    let wire = Wire::to(host.local_address(), From::Joiner, 0, Spoil::Nothing);
    let (hosted, joined) = agree(&host, wire.address, quick());
    assert_eq!((hosted, joined), (Ok(seen(&mac(2))), Ok(seen(&mac(1)))));

    let cases = [
        (From::Joiner, 0),
        (From::Host, 0),
        (From::Joiner, 1),
        (From::Host, 1),
        (From::Joiner, 2),
        (From::Joiner, 3),
        (From::Host, 2),
    ];
    let running: Vec<_> = cases
        .into_iter()
        .flat_map(|(from, nth)| {
            [
                Spoil::Alter(0),
                Spoil::Alter(17),
                Spoil::Repeat,
                Spoil::Drop,
            ]
            .map(|spoil| thread::spawn(move || assert_spoilt(from, nth, spoil)))
        })
        .collect();
    for one in running {
        one.join().unwrap();
    }

    // Once the last word is said a copy comes too late: it neither parts the two nor changes who
    // each has found.
    for (from, nth, spoil) in [
        (From::Joiner, 3, Spoil::RepeatAtTheEnd),
        (From::Host, 2, Spoil::Repeat),
        (From::Host, 2, Spoil::RepeatAtTheEnd),
    ] {
        let host = self::host(quick());
        let wire = Wire::to(host.local_address(), from, nth, spoil);
        let (hosted, joined) = agree(&host, wire.address, quick());
        assert_eq!((hosted, joined), (Ok(seen(&mac(2))), Ok(seen(&mac(1)))));
    }
}

fn assert_spoilt(from: From, nth: usize, spoil: Spoil) {
    let case = format!("{from:?} {nth} {spoil:?}");
    let host = host(quick());
    let wire = Wire::to(host.local_address(), from, nth, spoil);
    let code = typed(&host);
    let address = wire.address;
    let joining = thread::spawn(move || join(address, &code, quick())?.confirm());
    // Nothing at all happens at the host when no first message reaches it.
    let hosted = match host.next(ms(3_000)).unwrap() {
        Some(HostEvent::Proved(pairing)) => confirmed(&pairing)
            .and_then(Confirmed::accept)
            .map(|()| pairing.other_mac().clone()),
        _ => Err(PairingError::NoAnswer),
    };
    let joined = joining.join().unwrap();
    match (from, nth, spoil) {
        // The first copy is good, and the second comes before or after the last word.
        (From::Joiner, 3, Spoil::Repeat) | (From::Host, 2, Spoil::Repeat) => {
            assert!(joined.is_err() || hosted.is_ok(), "{case}: only the joiner");
            assert!(hosted.is_err() || hosted == Ok(seen(&mac(2))), "{case}");
            assert!(joined.is_err() || joined == Ok(seen(&mac(1))), "{case}");
        }
        // The last word spoilt is the last word lost: the one case left on one side.
        // The joiner may hear the copy only after confirming, and then the last word is lost too.
        (From::Host, 1, Spoil::Repeat) => assert!(joined.is_err(), "{case}"),
        (From::Host, 2, _) => {
            assert_eq!(hosted, Ok(seen(&mac(2))), "{case}");
            assert_eq!(joined, Err(PairingError::NoAnswer), "{case}");
        }
        _ => assert!(
            hosted.is_err() && joined.is_err(),
            "{case}: {hosted:?} {joined:?}"
        ),
    }
}

#[test]
fn ac16_a_recorded_pairing_can_not_be_replayed() {
    /// Sends the joiner's side of a recording; it may be cut before the end.
    fn replay(host: &PairingHost, said: &[u8]) {
        let mut peer = Raw::connect(host.local_address());
        let _ = peer.stream.write_all(said);
        let mut rest = Vec::new();
        let _ = std::io::Read::read_to_end(&mut peer.stream, &mut rest);
    }

    // The right code, whose proof never arrived, so that it is still valid.
    let host = host(quick());
    let wire = Wire::to(host.local_address(), From::Joiner, 1, Spoil::Drop);
    assert!(join(wire.address, &typed(&host), quick()).is_err());
    assert!(matches!(
        event(&host),
        HostEvent::AttemptFailed { tries_left: 2, .. }
    ));
    let (said, _) = wire.recorded();
    assert_eq!(records(&said).len(), 2, "its proof is recorded");
    replay(&host, &said);
    assert_failed(&host, PairingError::WrongCode, 1);

    let wire = Wire::to(host.local_address(), From::Joiner, 0, Spoil::Nothing);
    let (hosted, joined) = agree(&host, wire.address, quick());
    assert!(hosted.is_ok() && joined.is_ok());
    let (said, _) = wire.recorded();
    assert!(records(&said).len() >= 4);
    replay(&host, &said);
    assert!(host.next(ms(300)).unwrap().is_none());
}

#[test]
fn ac17_who_does_not_know_the_code_sees_nothing_of_either_mac() {
    // A false first Mac, with a guess.
    let (entry, address) = raw_listener();
    let guessing = thread::spawn(move || {
        let mut false_host = RawMac::host(entry.accept().unwrap().0, key(3));
        false_host.answer("111111");
        assert!(!false_host.hear_proof());
        false_host.raw.write(&record(PAIRING, &[WRONG_CODE]));
        false_host.raw.is_cut_after(0)
    });
    let told = join(address, &Code::parse("222222").unwrap(), Limits::default());
    assert_eq!(told.err(), Some(PairingError::WrongCode));
    assert!(guessing.join().unwrap(), "after 33 and 48 bytes, nothing");

    // A false new Mac.
    let host = host(Limits::default());
    let mut false_joiner = RawMac::joiner(host.local_address(), key(3));
    false_joiner.begin(wrong(&host).digits());
    assert_eq!(false_joiner.hear_key(), GOES_ON);
    false_joiner.prove();
    assert_eq!(false_joiner.hear_host(), Err(WRONG_CODE));
    assert!(false_joiner.raw.is_cut_after(0));

    // Someone who only listens to a whole one.
    let wire = Wire::to(host.local_address(), From::Joiner, 0, Spoil::Nothing);
    let code = host.code().digits().to_owned();
    assert_failed(&host, PairingError::WrongCode, 2);
    let (hosted, joined) = agree(&host, wire.address, Limits::default());
    assert!(hosted.is_ok() && joined.is_ok());
    let (said, heard) = wire.recorded();
    assert!(records(&said).iter().all(|(kind, _)| *kind == PAIRING));
    for one in [mac(1), mac(2)] {
        let key = one.key.public();
        for secret in [
            &key.as_bytes()[..],
            &one.device_id,
            &one.card,
            code.as_bytes(),
        ] {
            assert!(!find(&said, secret) && !find(&heard, secret));
        }
    }
}

fn arbitrary(peer: &mut RawMac, noise: Vec<u8>, has_header: bool) {
    let sent = if has_header {
        record(PAIRING, &noise)
    } else {
        noise
    };
    // It fails when the other side has seen enough.
    let _ = peer.raw.stream.write_all(&sent);
}

fn noise() -> impl Strategy<Value = Vec<u8>> {
    // Only the exact length gets as far as being read.
    prop_oneof![Just(1_usize), Just(33), Just(34), Just(48), 0..5_000_usize]
        .prop_flat_map(|len| prop::collection::vec(any::<u8>(), len))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ac18_fuzz_a_host_at_each_step(
        step in 0..4_usize,
        noise in noise(),
        flip in prop::option::of((any::<usize>(), any::<u8>())),
        has_header in any::<bool>(),
    ) {
        let host = host(Limits::default());
        let mut peer = RawMac::joiner(host.local_address(), key(2));
        if step > 0 {
            peer.begin(host.code().digits());
            prop_assert_eq!(peer.hear_key(), GOES_ON);
        }
        if step > 1 {
            peer.prove();
            prop_assert!(peer.hear_host().is_ok());
        }
        if step > 2 {
            peer.introduce((TRANSPORT_VERSION, [2; 16], b"tarjeta"));
        }
        // The message that was due with one bit changed, or arbitrary bytes.
        peer.flip = flip;
        match (flip, step) {
            (None, _) => arbitrary(&mut peer, noise, has_header),
            (_, 0) => peer.begin(host.code().digits()),
            (_, 1) => peer.prove(),
            (_, 2) => peer.introduce((TRANSPORT_VERSION, [2; 16], b"tarjeta")),
            _ => peer.say_sealed(&Message::Confirmed),
        }
        drop(peer);
        if step > 2 {
            prop_assert!(proved(&host).next(PATIENCE).is_err());
        } else if step == 2 {
            prop_assert!(matches!(event(&host), HostEvent::Ended(_)));
        } else {
            // And the right Mac still pairs, once it is its turn.
            let joined = join(host.local_address(), &typed(&host), Limits::default());
            prop_assert!(joined.is_ok(), "{:?}", joined.err());
        }
    }

    #[test]
    fn ac18_fuzz_a_joiner_at_each_step(
        step in 0..3_usize,
        noise in noise(),
        flip in prop::option::of((any::<usize>(), any::<u8>())),
        has_header in any::<bool>(),
    ) {
        let (entry, address) = raw_listener();
        let answering = thread::spawn(move || {
            let mut peer = RawMac::host(entry.accept().unwrap().0, key(1));
            if step > 0 {
                peer.answer("123456");
                assert!(peer.hear_proof());
            }
            if step > 1 {
                peer.introduce((TRANSPORT_VERSION, [1; 16], b"tarjeta"));
                peer.hear_joiner();
            }
            peer.flip = flip;
            match (flip, step) {
                (None, _) => arbitrary(&mut peer, noise, has_header),
                (_, 0) => peer.answer("123456"),
                (_, 1) => peer.introduce((TRANSPORT_VERSION, [1; 16], b"tarjeta")),
                _ => peer.say_sealed(&Message::Accepted),
            }
        });
        let joined = join(address, &Code::parse("123456").unwrap(), Limits::default());
        answering.join().unwrap();
        match joined {
            Ok(joined) => {
                prop_assert_eq!(step, 2);
                prop_assert!(joined.check(PATIENCE).is_err());
            }
            Err(_) => prop_assert!(step < 2),
        }
    }
}

/// 10,000, or as many as `MRK_NET_FUZZ_CASES` says.
fn cases() -> ProptestConfig {
    let asked = std::env::var("MRK_NET_FUZZ_CASES").ok();
    ProptestConfig::with_cases(asked.map_or(10_000, |n| n.parse().unwrap()))
}

proptest! {
    #![proptest_config(cases())]

    #[test]
    fn ac18_fuzz_any_bytes_as_pairing_records(
        kinds in prop::collection::vec((0..5_u8, 0..200_usize, any::<bool>()), 0..6),
        noise in prop::collection::vec(any::<u8>(), 0..300),
        has_card in any::<bool>(),
    ) {
        let mut bytes = Vec::new();
        for (kind, len, is_huge) in kinds {
            let mut one = record(kind, &pattern(len));
            if is_huge {
                one[1] = 255;
            }
            bytes.extend(one);
        }
        bytes.extend(noise);
        let (stage, most) = if has_card { (Stage::PairingCard, 4_211) } else { (Stage::Pairing, 128) };
        let (mut from, mut into, mut read) = (&bytes[..], Vec::new(), Vec::new());
        while read_record(&mut from, stage, &mut into).is_ok() {
            prop_assert!(into.len() <= most);
            read.extend(record(PAIRING, &into));
        }
        prop_assert!(into.capacity() <= most, "it held {}", into.capacity());
        prop_assert!(bytes.starts_with(&read), "it gave other bytes than it got");
    }
}

#[test]
fn ac22_no_code_key_id_card_or_address_is_logged_or_printed() {
    logged();
    let marked = |seed: u8, card: &str| ThisMac {
        key: key(seed),
        device_id: std::array::from_fn(|n| seed.wrapping_mul(7).wrapping_add(n as u8 * 11)),
        card: card.as_bytes().to_vec(),
    };
    let (first, new) = (marked(21, "Pieza-Ñuble-7"), marked(22, "Living-Ñuñoa-9"));
    let host = PairingHost::start(local(), &first, Limits::default()).unwrap();
    let address = host.local_address();
    let mut joiner = Joiner::new(&new, Limits::default()).unwrap();
    let mut debugged = String::new();
    assert!(joiner.next(address, &wrong(&host)).is_err());
    debugged += &format!("{:?}", event(&host));
    let joined = joiner.next(address, &typed(&host)).unwrap();
    let pairing = proved(&host);
    debugged += &format!(
        "{host:?} {joiner:?} {:?} {:?}",
        joiner.closer(),
        pairing.closer()
    );
    debugged += &format!(
        "{joined:?} {pairing:?} {:?}",
        HostEvent::CodeGone(Gone::Expired)
    );
    let joining = thread::spawn(move || joined.confirm());
    let confirmed = confirmed(&pairing).unwrap();
    debugged += &format!("{confirmed:?}");
    confirmed.accept().unwrap();
    debugged += &format!("{:?} {first:?} {:?}", joining.join().unwrap(), host.code());

    let host_code = host.code().digits().to_owned();
    let (gone, pairing, joined) = undecided(Limits::default());
    joined.refuse(9);
    assert!(pairing.next(PATIENCE).is_err());
    let other_code = gone.code().digits().to_owned();

    for event in ["WRONG_CODE", "REFUSED", " paired"] {
        let is_there = |line: &str| line.contains(event) && !line.contains("not paired");
        eventually(event, || logged().lines().any(is_there));
    }
    // Without the times, whose fractions are six digits.
    let log = logged();
    let lines = log
        .lines()
        .map(|line| line.split_once(' ').map_or(line, |(_, rest)| rest));
    let all = lines.collect::<Vec<_>>().join("\n") + &debugged;
    for one in [&first, &new] {
        let public = one.key.public();
        for secret in [
            &one.key.to_bytes()[..],
            public.as_bytes(),
            &one.device_id,
            &one.card,
        ] {
            assert!(!shows(&all, secret), "something of a Mac is printed");
        }
    }
    for code in [host_code, other_code] {
        let list = format!("{:?}", code.as_bytes());
        for form in [&code, list.trim_matches(['[', ']'])] {
            // The line is safe to show: both are gone, and it says what leaked.
            let shown = all.lines().find(|line| line.contains(form));
            assert_eq!(shown, None, "a code is printed");
        }
    }
    for form in ["127.0.0.1".to_owned(), format!(":{}", address.port())] {
        assert!(!all.contains(&form), "an address is printed: {form}");
    }
}
