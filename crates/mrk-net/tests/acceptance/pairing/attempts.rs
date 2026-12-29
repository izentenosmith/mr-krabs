//! The code: what uses up a try, and when it is no longer valid.

use std::io::{BufRead, BufReader, Lines};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::*;
use pretty_assertions::assert_eq;

use super::macs::*;
use super::raw::*;
use crate::support::*;

/// The first Mac as a process, ended with the test.
struct FirstMac {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
}

impl FirstMac {
    fn start() -> Self {
        let test = std::env::current_exe().unwrap();
        let mut places = test
            .ancestors()
            .map(|dir| dir.join("examples/pairing_peer"));
        let built = places.find(|p| p.is_file());
        let built = built.expect("build it first: cargo build -p mrk-net --example pairing_peer");
        let mut child = Command::new(built)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Self { child, lines }
    }

    fn line(&mut self) -> String {
        self.lines.next().expect("it ended").unwrap()
    }
}

impl Drop for FirstMac {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn ac01_two_processes_pair_with_the_right_code_and_then_open_a_session() {
    let mut first = FirstMac::start();
    let address = first.line().parse().unwrap();
    let code = Code::parse(&first.line()).unwrap();
    let joined = join(address, &code, Limits::default()).unwrap();
    let paired = joined.confirm().unwrap();
    let expected = OtherMac {
        key: key(1).public(),
        device_id: [1; 16],
        card: b"Mac de la entrada".to_vec(),
    };
    assert_eq!(paired, expected);

    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let me = mac(2);
    let keeps = [me.key.public().as_bytes(), &me.device_id[..], &me.card].map(hex);
    assert_eq!(first.line(), keeps.join(" "));

    let address = first.line().parse().unwrap();
    let trust: Trust = std::sync::Arc::new(move |peer| *peer == paired.key);
    let session = Dialer::new(&me.key, trust, Limits::default()).next(address);
    let (mut sender, mut receiver) = session.unwrap().split();
    sender.send(Frame::Hello(b"hola".to_vec())).unwrap();
    assert_eq!(receiver.recv(), Ok(Frame::Hello(b"hola".to_vec())));
}

#[test]
fn ac02_a_wrong_code_uses_a_try_and_the_right_one_still_pairs() {
    let host = host(Limits::default());
    assert_eq!(host.tries_left(), 3);
    let told = join(host.local_address(), &wrong(&host), Limits::default());
    assert_eq!(told.err(), Some(PairingError::WrongCode));
    assert_failed(&host, PairingError::WrongCode, 2);
    assert_eq!(host.tries_left(), 2);

    let joined = join(host.local_address(), &typed(&host), Limits::default()).unwrap();
    finish(&proved(&host), joined);
}

#[test]
fn ac03_an_attempt_counts_once_started_and_only_then() {
    let host = host(quick());
    let address = host.local_address();
    let code = host.code().digits().to_owned();

    // None of these is a whole first message.
    drop(Raw::connect(address));
    assert!(Raw::connect(address).is_cut_after(0), "silence is cut");
    let first = record(PAIRING, &[0x41; 33]);
    for other in [
        &record(HANDSHAKE, &[0x41; 33])[..],
        &record(PAIRING, &[0x41; 32]),
        &record(PAIRING, &[0x41; 34]),
        &record(PAIRING, &[]),
        &first[..35],
    ] {
        let mut peer = Raw::connect(address);
        peer.write(other);
        assert!(peer.is_cut_after(0));
    }
    assert!(host.next(ms(300)).unwrap().is_none());
    assert_eq!(host.tries_left(), 3);

    // Hanging up at once.
    RawMac::joiner(address, key(2)).begin(&code);
    match event(&host) {
        HostEvent::AttemptFailed { tries_left: 2, .. } => {}
        other => panic!("{other:?}"),
    }
    // Stalling, though its first message was right.
    let mut stalled = RawMac::joiner(address, key(2));
    stalled.begin(&code);
    assert_eq!(stalled.hear_key(), GOES_ON);
    assert_failed(&host, NetError::TimedOut.into(), 1);
    // The right size, and not a point of the curve.
    let mut nonsense = [0; 33];
    nonsense[..2].copy_from_slice(&[0x41, 2]);
    let mut peer = Raw::connect(address);
    peer.write(&record(PAIRING, &nonsense));
    assert!(peer.is_cut_after(0));
    assert_failed(&host, NetError::Malformed.into(), 0);
}

#[test]
fn ac04_after_three_failed_attempts_the_right_code_is_no_longer_valid() {
    let host = host(Limits::default());
    for tries_left in [2, 1, 0] {
        let told = join(host.local_address(), &wrong(&host), Limits::default());
        assert_eq!(told.err(), Some(PairingError::WrongCode));
        assert_failed(&host, PairingError::WrongCode, tries_left);
    }
    assert!(matches!(event(&host), HostEvent::CodeGone(Gone::UsedUp)));
    for _ in 0..2 {
        let told = join(host.local_address(), &typed(&host), Limits::default());
        assert_eq!(told.err(), Some(PairingError::CodeGone));
    }
    assert!(host.next(ms(300)).unwrap().is_none(), "told once");
    assert_eq!((host.tries_left(), host.time_left()), (0, Duration::ZERO));
}

/// The two minutes, the time asleep and a clock set back are `code.rs`'s: no socket can show them.
#[test]
fn ac05_a_code_past_its_time_is_no_longer_valid_and_an_attempt_begun_before_finishes() {
    let life = ms(1_500);
    let short = Limits {
        code_life: life,
        ..Limits::default()
    };
    let start = Instant::now();
    let host = host(short.clone());
    assert!(host.time_left() <= life && host.time_left() > ms(0));
    let mut begun = RawMac::joiner(host.local_address(), key(2));
    begun.begin(host.code().digits());
    assert_eq!(begun.hear_key(), GOES_ON);
    thread::sleep((life + ms(300)).saturating_sub(start.elapsed()));
    assert_eq!(host.time_left(), Duration::ZERO);
    begun.prove();
    assert!(begun.hear_host().is_ok());
    begun.introduce((TRANSPORT_VERSION, [2; 16], b""));
    proved(&host);

    let start = Instant::now();
    let host = self::host(short);
    assert!(matches!(event(&host), HostEvent::CodeGone(Gone::Expired)));
    assert!(start.elapsed() >= life, "not before its time");
    let told = join(host.local_address(), &typed(&host), Limits::default());
    assert_eq!(told.err(), Some(PairingError::CodeGone));
    assert!(host.next(ms(300)).unwrap().is_none(), "told once");
}

#[test]
fn ac06_a_right_code_works_once() {
    /// Another Mac with the right code gets one byte, and no attempt starts.
    fn assert_spent(host: &PairingHost) {
        let mut another = RawMac::joiner(host.local_address(), key(3));
        another.begin(host.code().digits());
        assert_eq!(another.hear_key(), CODE_GONE);
        assert!(another.raw.is_cut_after(0));
        let told = join(host.local_address(), &typed(host), Limits::default());
        assert_eq!(told.err(), Some(PairingError::CodeGone));
        assert!(host.next(ms(200)).unwrap().is_none(), "no attempt started");
    }

    // While the person decides, which goes on undisturbed.
    let (host, pairing, joined) = undecided(Limits::default());
    assert_spent(&host);
    assert_eq!(joined.check(ms(0)), Ok(()));
    finish(&pairing, joined);
    assert_spent(&host);

    let (host, pairing, joined) = undecided(Limits::default());
    joined.refuse(CANCELLED);
    assert!(pairing.next(PATIENCE).is_err());
    assert_spent(&host);

    let (host, pairing, joined) = undecided(Limits::default());
    drop(joined);
    assert!(pairing.next(PATIENCE).is_err());
    assert_spent(&host);

    // Lost before either side knew the other.
    let host = self::host(Limits::default());
    let mut lost = RawMac::joiner(host.local_address(), key(2));
    lost.begin(host.code().digits());
    lost.hear_key();
    lost.prove();
    assert!(lost.hear_host().is_ok());
    drop(lost);
    assert_ended(&host, NetError::Disconnected.into());
    assert_spent(&host);
}

#[test]
fn ac07_one_peer_is_served_at_a_time_and_a_silent_one_holds_it_only_shortly() {
    let host = host(Limits::default());
    let mut first = RawMac::joiner(host.local_address(), key(3));
    first.begin("000000");
    assert_eq!(first.hear_key(), GOES_ON);
    let (address, code) = (host.local_address(), typed(&host));
    let second = thread::spawn(move || join(address, &code, Limits::default()));
    thread::sleep(ms(700));
    assert!(!second.is_finished(), "served beside the first");
    assert_eq!(host.tries_left(), 2, "the second has not started");
    drop(first);
    assert_failed(&host, NetError::Disconnected.into(), 2);
    finish(&proved(&host), second.join().unwrap().unwrap());

    let host = self::host(Limits::default());
    let _silent = Raw::connect(host.local_address());
    thread::sleep(ms(200));
    let start = Instant::now();
    let joined = join(host.local_address(), &typed(&host), Limits::default());
    let took = start.elapsed();
    assert!(took >= ms(1_500) && took < ms(5_000), "{took:?}");
    finish(&proved(&host), joined.unwrap());
}

/// A stranger can queue silent connections; each costs its own wait and no more.
#[test]
fn silent_connections_in_a_row_are_waited_for_one_by_one() {
    let host = host(quick());
    let _silent: Vec<_> = (0..3).map(|_| Raw::connect(host.local_address())).collect();
    thread::sleep(ms(100));
    let start = Instant::now();
    let joined = join(host.local_address(), &typed(&host), Limits::default());
    let took = start.elapsed();
    assert!(took >= ms(1_800) && took < ms(5_000), "{took:?}");
    assert_eq!(host.tries_left(), 0, "proved");
    finish(&proved(&host), joined.unwrap());
}

/// Each attempt gives a false first Mac one guess at the code (N-804).
#[test]
fn a_joiner_starts_three_attempts_with_a_code_and_no_more() {
    let (entry, address) = raw_listener();
    let guessing = thread::spawn(move || {
        let mut guesses = 0;
        for _ in 0..4 {
            let mut false_host = RawMac::host(entry.accept().unwrap().0, key(3));
            false_host.answer("111111");
            guesses += 1;
            if false_host.hear_proof() {
                break; // The last one, with the code it guessed.
            }
            false_host.raw.write(&record(PAIRING, &[WRONG_CODE]));
        }
        guesses
    });
    let code = Code::parse("222222").unwrap();
    let mut joiner = Joiner::new(&mac(2), quick()).unwrap();
    // Nobody there: no attempt starts, so none is counted.
    let nobody = std::net::TcpListener::bind(local())
        .unwrap()
        .local_addr()
        .unwrap();
    let told = joiner.next(nobody, &code);
    assert_eq!(told.err(), Some(NetError::Unreachable.into()));
    for _ in 0..3 {
        assert_eq!(
            joiner.next(address, &code).err(),
            Some(PairingError::WrongCode)
        );
    }
    // Typed again with a space it is the same code, and typing another between changes nothing.
    assert_eq!(
        joiner.next(address, &code).err(),
        Some(PairingError::CodeGone)
    );
    let _ = joiner.next(address, &Code::parse("111111").unwrap());
    assert_eq!(
        guessing.join().unwrap(),
        4,
        "three with the code, one with the other"
    );
    let again = Code::parse("222 222").unwrap();
    assert_eq!(
        joiner.next(address, &again).err(),
        Some(PairingError::CodeGone)
    );
}

#[test]
fn closing_a_host_ends_it_whatever_it_was_waiting_for() {
    // Nobody, a first message, the proof, and the joiner's introduction.
    for step in 0..4 {
        let host = host(Limits::default());
        let mut peer = (step > 0).then(|| RawMac::joiner(host.local_address(), key(2)));
        if let Some(peer) = peer.as_mut().filter(|_| step > 1) {
            peer.begin(host.code().digits());
            assert_eq!(peer.hear_key(), GOES_ON);
            if step > 2 {
                peer.prove();
                assert!(peer.hear_host().is_ok());
            }
        }
        thread::sleep(ms(200));
        let start = Instant::now();
        host.close();
        assert!(start.elapsed() < ms(1_000), "{step}: {:?}", start.elapsed());
        if let Some(mut peer) = peer {
            assert!(peer.raw.is_cut_after(0), "{step}");
        }
        assert_eq!(host.next(ms(0)).err(), Some(NetError::Closed.into()));
    }
}

#[test]
fn a_pairing_already_taken_goes_on_without_its_host() {
    for _ in 0..20 {
        let host = host(Limits::default());
        let joined = join(host.local_address(), &typed(&host), Limits::default()).unwrap();
        let pairing = proved(&host);
        drop(host);
        finish(&pairing, joined);
    }
}

#[test]
fn ac19_a_code_is_six_digits_with_or_without_spaces() {
    for text in ["482913", "482 913", " 4 8 2 9 1 3 "] {
        assert_eq!(Code::parse(text).unwrap().digits(), "482913");
    }
    assert_eq!(Code::parse("000 007").unwrap().digits(), "000007");
    for text in [
        "",
        "48291",
        "4829133",
        "48291a",
        "482-913",
        "+48291",
        "٤٨٢٩١٣",
        "４８２９１３",
    ] {
        assert_eq!(
            Code::parse(text).err(),
            Some(PairingError::NotACode),
            "{text}"
        );
    }
    // What a host shows can be typed.
    let host = host(Limits::default());
    assert_eq!(typed(&host).digits(), host.code().digits());
}

#[test]
fn ac20_a_card_at_its_cap_arrives_whole_and_one_over_it_is_refused_first() {
    let with = |seed, len| ThisMac {
        card: pattern(len),
        ..mac(seed)
    };
    let host = PairingHost::start(local(), &with(1, 4_096), Limits::default()).unwrap();
    let mut joiner = Joiner::new(&with(2, 4_096), Limits::default()).unwrap();
    let joined = joiner.next(host.local_address(), &typed(&host)).unwrap();
    assert_eq!(joined.other_mac().card, pattern(4_096));
    assert_eq!(proved(&host).other_mac().card, pattern(4_096));

    let refused = Some(PairingError::CardTooLarge);
    let host = PairingHost::start(local(), &with(1, 4_097), Limits::default());
    assert_eq!(host.err(), refused);
    let joiner = Joiner::new(&with(2, 4_097), Limits::default());
    assert_eq!(joiner.err(), refused);
}

#[test]
fn ac21_closing_either_side_ends_it_at_once_and_the_code_with_it() {
    let host = host(Limits::default());
    let (address, code) = (host.local_address(), typed(&host));
    let mut begun = RawMac::joiner(address, key(2));
    begun.begin(host.code().digits());
    begun.hear_key();
    let start = Instant::now();
    host.close();
    assert!(start.elapsed() < ms(1_000), "{:?}", start.elapsed());
    assert!(begun.raw.is_cut_after(0));
    assert_eq!(host.next(ms(0)).err(), Some(NetError::Closed.into()));
    let told = join(address, &code, Limits::default());
    assert_eq!(told.err(), Some(NetError::Unreachable.into()));
    let again = PairingHost::start(address, &mac(1), Limits::default());
    assert!(again.is_ok(), "{:?}", again.err());

    // A host that never answers.
    let (_mute, address) = raw_listener();
    let mut joiner = Joiner::new(&mac(2), Limits::default()).unwrap();
    let closer = joiner.closer();
    let joining = thread::spawn(move || (joiner.next(address, &code).err(), joiner, code));
    thread::sleep(ms(300));
    let start = Instant::now();
    closer.close();
    let (told, mut joiner, code) = joining.join().unwrap();
    assert_eq!(told, Some(NetError::Closed.into()));
    assert!(start.elapsed() < ms(1_000), "{:?}", start.elapsed());
    let told = joiner.next(address, &code);
    assert_eq!(told.err(), Some(NetError::Closed.into()));
}
