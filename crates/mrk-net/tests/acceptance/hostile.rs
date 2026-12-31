//! Bytes nobody honest would send.

use std::io::{Cursor, Read};

use mrk_net::wire::{FrameDecoder, Message, Stage, encode, read_record};
use mrk_net::*;
use pretty_assertions::assert_eq;
use proptest::prelude::*;

use crate::support::*;
use crate::words::words;

const FULL: usize = 65_519;
const MIB_4: u32 = 4 * 1024 * 1024;

/// A session of ours, facing a raw peer that has passed the handshake.
fn facing_raw() -> (Listener, (Sender, Receiver), Raw) {
    let listener = listen(Limits::default());
    let mut peer = Raw::connect(listener.local_address());
    assert_eq!(peer.dial(&key(2), TRANSPORT_VERSION).1, Some(1));
    let session = taken(&listener).split();
    (listener, session, peer)
}

/// What our side says of these plaintext records, sent by an authenticated peer.
fn told(plaintexts: &[Vec<u8>]) -> Result<Frame, NetError> {
    let (_listener, (_sender, mut receiver), mut peer) = facing_raw();
    for plaintext in plaintexts {
        peer.send(plaintext);
    }
    in_time(move || {
        let first = receiver.recv();
        if let Err(e) = first {
            assert_eq!(receiver.recv(), Err(e), "the session is over");
        }
        first
    })
}

#[test]
fn ac11_a_length_over_its_cap_is_refused_before_its_body() {
    // Only headers are ever sent, so an answer means the body was not waited for.
    for (kind, cap) in [(1, 65_536), (2, MIB_4), (3, 65_536)] {
        let over = plain(kind, cap + 1, 0, &[]);
        assert_eq!(told(&[over]), Err(NetError::TooLarge), "kind {kind}");
        let most = plain(kind, u32::MAX, 0, &[]);
        assert_eq!(told(&[most]), Err(NetError::TooLarge), "kind {kind}");
    }
    let small = batch(pattern(10), 3);
    assert_eq!(told(&[plain(2, 10, 3, &pattern(10))]), Ok(small));

    // A stranger is held to 128 bytes.
    let listener = listen(Limits::default());
    let mut stranger = Raw::connect(listener.local_address());
    stranger.write(&[HANDSHAKE, 0, 129]);
    assert!(stranger.is_cut_after(0));
}

/// Panics if anything past the header is read.
struct HeaderOnly(Cursor<Vec<u8>>);

impl Read for HeaderOnly {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let got = self.0.read(into)?;
        assert!(got > 0 || into.is_empty(), "it asked for the body");
        Ok(got)
    }
}

#[test]
fn ac11_a_record_over_its_cap_is_refused_before_its_body() {
    let mut into = Vec::new();
    let mut from = HeaderOnly(Cursor::new(vec![HANDSHAKE, 0, 129]));
    let refused = read_record(&mut from, Stage::Handshake, &mut into);
    assert_eq!((refused, into.capacity()), (Err(NetError::TooLarge), 0));
    let mut from = Cursor::new(record(HANDSHAKE, &[7; 128]));
    read_record(&mut from, Stage::Handshake, &mut into).unwrap();
    assert_eq!(into, [7; 128]);
}

#[test]
fn ac13_every_other_departure_from_the_format_is_malformed() {
    let hello = |len: usize| plain(1, len as u32, 0, &pattern(len));
    let two_records = |first: usize| {
        let whole = plain(2, 70_000, 0, &pattern(70_000));
        vec![whole[..first].to_vec(), whole[first..].to_vec()]
    };
    // The contrast: filled before the last, it is a frame.
    assert_eq!(told(&two_records(FULL)), Ok(batch(pattern(70_000), 0)));
    let wrong: [(&str, Vec<Vec<u8>>); 12] = [
        ("kind 0", vec![plain(0, 0, 0, &[])]),
        ("kind 5", vec![plain(5, 0, 0, &[])]),
        ("remaining on a hello", vec![plain(1, 0, 1, &[])]),
        ("remaining on a receipt", vec![plain(3, 0, 1, &[])]),
        ("remaining on a ping", vec![plain(4, 0, 1, &[])]),
        ("a ping with a body", vec![plain(4, 1, 0, &[0])]),
        ("an empty record", vec![vec![]]),
        ("a cut header", vec![hello(0)[..12].to_vec()]),
        ("one byte too many", vec![[hello(9), vec![0]].concat()]),
        ("one byte too few", vec![hello(9)[..21].to_vec()]),
        ("not filled", two_records(FULL - 1)),
        (
            "empty before the last",
            vec![two_records(FULL)[0].clone(), vec![]],
        ),
    ];
    for (what, plaintexts) in wrong {
        assert_eq!(told(&plaintexts), Err(NetError::Malformed), "{what}");
    }
    for kind in [0, HANDSHAKE, 2, 4, 255] {
        let (_listener, (_sender, mut receiver), mut peer) = facing_raw();
        let sealed = peer.seal(&hello(0));
        peer.write(&record(kind, &sealed));
        let got = in_time(move || receiver.recv());
        assert_eq!(got, Err(NetError::Malformed), "record kind {kind}");
    }
    // Too short for what authenticates it.
    for len in [0, 15] {
        let (_listener, (_sender, mut receiver), mut peer) = facing_raw();
        peer.write(&record(DATA, &pattern(len)));
        let got = in_time(move || receiver.recv());
        assert_eq!(got, Err(NetError::Malformed), "a record of {len}");
    }
    // Kind 2 is the pairing's, and refused before the handshake too.
    let listener = listen(Limits::default());
    let mut stranger = Raw::connect(listener.local_address());
    stranger.write(&record(2, &[0; 32]));
    assert!(stranger.is_cut_after(0));
}

#[test]
fn ac14_a_frame_over_its_cap_is_not_sent_and_the_session_goes_on() {
    let (_listener, accepted, dialled, cable) = pair_through(Limits::default(), as_is);
    let (mut one, mut other) = (accepted.split(), dialled.split());
    assert_talk(&mut one, &mut other);
    let before = cable.recorded().0.len();
    for over in [
        Frame::Hello(vec![0; 65_537]),
        Frame::Receipt(vec![0; 65_537]),
        batch(vec![0; MIB_4 as usize + 1], 0),
    ] {
        assert_eq!(other.0.send(over), Err(NetError::TooLarge));
    }
    assert_eq!(cable.recorded().0.len(), before);
    assert_talk(&mut one, &mut other);
}

// ---- Fuzzing, on the stable toolchain ----

/// Hands out its bytes in the given pieces.
struct Pieces {
    bytes: Cursor<Vec<u8>>,
    sizes: Vec<usize>,
    turn: usize,
}

impl Read for Pieces {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.turn += 1;
        let most = self.sizes[self.turn % self.sizes.len()].min(into.len());
        self.bytes.read(&mut into[..most])
    }
}

fn message(limits: &Limits) -> impl Strategy<Value = Message> + use<> {
    let bytes = |cap: usize| {
        let around = |at: usize| (at.saturating_sub(1)..=at + 1).prop_map(move |n| n.min(cap));
        prop_oneof![
            4 => 0..60_usize,
            1 => around(0),
            1 => around(FULL - 13),
            1 => around(2 * FULL - 13),
            1 => around(cap),
        ]
        .prop_map(move |len| pattern(len.min(cap)))
    };
    prop_oneof![
        bytes(limits.small_body).prop_map(|b| Message::Frame(Frame::Hello(b))),
        bytes(limits.small_body).prop_map(|b| Message::Frame(Frame::Receipt(b))),
        (bytes(limits.batch_body), any::<u64>()).prop_map(|(b, n)| Message::Frame(batch(b, n))),
        Just(Message::Ping),
        prop::sample::select(words()).prop_map(Message::Frame),
    ]
}

/// Lower caps than the product's, so that small inputs reach them.
fn small() -> Limits {
    Limits {
        batch_body: 140_000,
        small_body: 100,
        ..Limits::default()
    }
}

/// How to spoil a list of records.
#[derive(Debug, Clone)]
enum Spoil {
    Flip(prop::sample::Index, prop::sample::Index, u8),
    Cut(prop::sample::Index, prop::sample::Index),
    Repeat(prop::sample::Index),
    Swap(prop::sample::Index, prop::sample::Index),
    Drop(prop::sample::Index),
    Length(prop::sample::Index, u32),
}

fn spoil() -> impl Strategy<Value = Spoil> {
    let at = any::<prop::sample::Index>;
    let lengths = [0, 1, 100, 101, 140_000, 140_001, u32::MAX];
    prop_oneof![
        (at(), at(), 1..=255_u8).prop_map(|(r, b, x)| Spoil::Flip(r, b, x)),
        (at(), at()).prop_map(|(r, b)| Spoil::Cut(r, b)),
        at().prop_map(Spoil::Repeat),
        (at(), at()).prop_map(|(a, b)| Spoil::Swap(a, b)),
        at().prop_map(Spoil::Drop),
        (at(), prop::sample::select(lengths.to_vec())).prop_map(|(r, n)| Spoil::Length(r, n)),
    ]
}

fn spoilt(mut records: Vec<Vec<u8>>, how: &[Spoil]) -> Vec<Vec<u8>> {
    for one in how {
        if records.is_empty() {
            break;
        }
        let count = records.len();
        match one {
            Spoil::Flip(r, b, x) => {
                let record = &mut records[r.index(count)];
                if !record.is_empty() {
                    let at = b.index(record.len().min(13));
                    record[at] ^= x;
                }
            }
            Spoil::Cut(r, b) => {
                let record = &mut records[r.index(count)];
                let at = b.index(record.len() + 1);
                record.truncate(at);
            }
            Spoil::Repeat(r) => {
                let record = records[r.index(count)].clone();
                records.insert(r.index(count), record);
            }
            Spoil::Swap(a, b) => records.swap(a.index(count), b.index(count)),
            Spoil::Drop(r) => {
                records.remove(r.index(count));
            }
            Spoil::Length(r, n) => {
                let record = &mut records[r.index(count)];
                if record.len() >= 5 {
                    record[1..5].copy_from_slice(&n.to_be_bytes());
                }
            }
        }
    }
    records
}

/// Decodes until the first error. Whatever was accepted must encode back to the same records.
fn check_frames(records: &[Vec<u8>], limits: &Limits) -> Vec<Message> {
    let mut decoder = FrameDecoder::new(limits);
    let (mut messages, mut consumed) = (Vec::new(), 0);
    for (n, record) in records.iter().enumerate() {
        let pushed = decoder.push(record);
        assert!(decoder.held() <= limits.batch_body, "{}", decoder.held());
        match pushed {
            Ok(None) => {}
            Ok(Some(message)) => {
                assert!(
                    encode(&message) == records[consumed..=n],
                    "another encoding"
                );
                consumed = n + 1;
                messages.push(message);
            }
            Err(e) => {
                assert!(
                    matches!(e, NetError::TooLarge | NetError::Malformed),
                    "{e:?}"
                );
                break;
            }
        }
    }
    messages
}

/// 10,000, or as many as `MRK_NET_FUZZ_CASES` says.
fn cases() -> ProptestConfig {
    let asked = std::env::var("MRK_NET_FUZZ_CASES").ok();
    ProptestConfig::with_cases(asked.map_or(10_000, |n| n.parse().unwrap()))
}

proptest! {
    #![proptest_config(cases())]

    #[test]
    fn ac12_fuzz_any_bytes_as_records(
        kinds in prop::collection::vec((0..5_u8, 0..200_usize, any::<bool>()), 0..6),
        noise in prop::collection::vec(any::<u8>(), 0..300),
        sizes in prop::collection::vec(1..90_usize, 1..5),
        is_session in any::<bool>(),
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
        let stage = if is_session { Stage::Session } else { Stage::Handshake };
        let kind = if is_session { DATA } else { HANDSHAKE };
        let mut from = Pieces { bytes: Cursor::new(bytes.clone()), sizes, turn: 0 };
        let (mut into, mut read) = (Vec::new(), Vec::new());
        while read_record(&mut from, stage, &mut into).is_ok() {
            let most = if is_session { 65_535 } else { 128 };
            prop_assert!(into.len() <= most);
            read.extend(record(kind, &into));
        }
        prop_assert!(bytes.starts_with(&read), "it gave other bytes than it got");
    }

    #[test]
    fn ac12_fuzz_any_plaintext_and_spoilt_frames(
        messages in prop::collection::vec(message(&small()), 1..4),
        how in prop::collection::vec(spoil(), 0..4),
        noise in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..40), 0..4),
    ) {
        check_frames(&noise, &small());
        let sent: Vec<_> = messages.iter().flat_map(encode).collect();
        let got = check_frames(&spoilt(sent, &how), &small());
        if how.is_empty() {
            prop_assert!(got == messages, "a frame did not come back as it went");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ac12_fuzz_a_live_listener_at_each_step(
        step in 0..3_usize,
        // Only a message of the exact length gets as far as its authentication.
        noise in prop_oneof![Just(32_usize), Just(66), 0..400_usize]
            .prop_flat_map(|len| prop::collection::vec(any::<u8>(), len)),
        has_header in any::<bool>(),
    ) {
        use std::sync::LazyLock;
        static LISTENER: LazyLock<Listener> = LazyLock::new(|| listen(Limits {
            handshakes_per_address: 8,
            ..Limits::default()
        }));
        let address = LISTENER.local_address();
        let mut peer = Raw::connect(address);
        let kind = if step == 2 { DATA } else { HANDSHAKE };
        let sent = if has_header { record(kind, &noise) } else { noise };
        match step {
            0 => {}
            // A key is any 32 bytes, so the listener answers and waits for the second message.
            1 => {
                peer.write(&record(HANDSHAKE, &[9; 32]));
                prop_assert_eq!(peer.read().unwrap().1.len(), 98);
            }
            _ => {
                prop_assert_eq!(peer.dial(&key(2), TRANSPORT_VERSION).1, Some(1));
            }
        }
        let _ = std::io::Write::write_all(&mut peer.stream, &sent);
        drop(peer);
        if step == 2 {
            let mut receiver = taken(&LISTENER).split().1;
            prop_assert!(in_time(move || receiver.recv()).is_err());
        }
        // And the paired Mac still gets through.
        let honest = dial(address, Limits::default());
        prop_assert!(honest.is_ok(), "{:?}", honest.err());
        taken(&LISTENER);
    }
}
