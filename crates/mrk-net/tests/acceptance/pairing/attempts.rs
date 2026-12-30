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
    let start = Instant::now();
    let _silent = Raw::connect(host.local_address());
    let joined = join(host.local_address(), &typed(&host), Limits::default());
    let took = start.elapsed();
    assert!(took >= ms(2_000) && took < ms(5_000), "{took:?}");
    finish(&proved(&host), joined.unwrap());
}

/// A stranger can queue silent connections; each costs its own wait and no more.
#[test]
fn silent_connections_in_a_row_are_waited_for_one_by_one() {
    let host = host(quick());
    let start = Instant::now();
    let _silent: Vec<_> = (0..3).map(|_| Raw::connect(host.local_address())).collect();
    let joined = join(host.local_address(), &typed(&host), Limits::default());
    let took = start.elapsed();
    assert!(took >= ms(2_100) && took < ms(5_000), "{took:?}");
    assert_eq!(host.tries_left(), 0, "proved");
    finish(&proved(&host), joined.unwrap());
}

/// Each proof gives a false first Mac one guess at the code (N-804), whatever it answers then, and
/// whoever cancels meanwhile.
#[test]
fn a_joiner_proves_a_code_to_three_macs_and_no_more() {
    let limits = Limits {
        join: ms(2_000),
        ..Limits::default()
    };
    let (entry, address) = raw_listener();
    let (tell, third_proof) = std::sync::mpsc::channel();
    let guessing = thread::spawn(move || {
        // It was heard only by the system, as when others are being served first.
        let _silent: Vec<_> = (0..4).map(|_| entry.accept().unwrap()).collect();
        let mut held = Vec::new();
        for n in 0..4 {
            let mut false_host = RawMac::host(entry.accept().unwrap().0, key(3));
            false_host.answer("111111");
            assert_eq!(
                false_host.hear_proof(),
                n == 3,
                "the last is what it guessed"
            );
            match n {
                0 => false_host.raw.write(&record(PAIRING, &[WRONG_CODE])),
                1 => false_host.raw.write(&record(PAIRING, &[77])),
                2 => {
                    held.push(false_host);
                    tell.send(()).unwrap();
                }
                _ => {}
            }
        }
        // Nobody else dials.
        entry.set_nonblocking(true).unwrap();
        thread::sleep(ms(300));
        assert!(entry.accept().is_err());
    });
    let code = Code::parse("222222").unwrap();
    let mut joiner = Joiner::new(&mac(2), limits).unwrap();
    let nobody = std::net::TcpListener::bind(local())
        .unwrap()
        .local_addr()
        .unwrap();
    let told = joiner.next(nobody, &code);
    assert_eq!(told.err(), Some(NetError::Unreachable.into()));
    let timed_out = Some(NetError::TimedOut.into());
    for _ in 0..4 {
        assert_eq!(joiner.next(address, &code).err(), timed_out);
    }

    let wrong = joiner.next(address, &code).err();
    assert_eq!(wrong, Some(PairingError::WrongCode));
    let junk = joiner.next(address, &code).err();
    assert_eq!(junk, Some(NetError::Malformed.into()));
    let closer = joiner.closer();
    let cancelling = thread::spawn(move || {
        third_proof.recv().unwrap();
        closer.close();
    });
    let cancelled = joiner.next(address, &code).err();
    assert_eq!(cancelled, Some(NetError::Closed.into()));
    cancelling.join().unwrap();
    joiner.reopen();

    // Typed again with a space it is the same code, and typing another between changes nothing.
    let gone = Some(PairingError::CodeGone);
    assert_eq!(joiner.next(address, &code).err(), gone);
    let other = joiner.next(address, &Code::parse("111111").unwrap());
    assert_eq!(other.err(), Some(NetError::Disconnected.into()));
    let again = Code::parse("222 222").unwrap();
    assert_eq!(joiner.next(address, &again).err(), gone);
    guessing.join().unwrap();
}

/// What a person is told after a wrong code, whichever Mac it was proved to.
#[test]
fn a_joiner_tells_how_often_a_code_can_still_be_proved() {
    let (one, other) = (host(Limits::default()), host(Limits::default()));
    let is_free = |code: &&str| [&one, &other].iter().all(|h| h.code().digits() != *code);
    let mut free = ["111111", "222222", "333333", "444444"]
        .iter()
        .copied()
        .filter(is_free);
    let (typed, untyped) = (free.next().unwrap(), free.next().unwrap());
    let (typed, untyped) = (Code::parse(typed).unwrap(), Code::parse(untyped).unwrap());
    let mut joiner = Joiner::new(&mac(2), Limits::default()).unwrap();
    assert_eq!(joiner.tries_left(&typed), 3);

    // Nobody there: nothing was proved.
    let nobody = std::net::TcpListener::bind(local())
        .unwrap()
        .local_addr()
        .unwrap();
    joiner.next(nobody, &typed).unwrap_err();
    assert_eq!(joiner.tries_left(&typed), 3);

    for (host, left) in [(&one, 2), (&other, 1), (&one, 0)] {
        let told = joiner.next(host.local_address(), &typed).err();
        assert_eq!(told, Some(PairingError::WrongCode));
        assert_eq!(joiner.tries_left(&typed), left);
    }
    assert_eq!(joiner.tries_left(&untyped), 3);
}

/// A person who closes the window and types the same code again gives a false Mac no more guesses,
/// for as long as the code can be good (T1).
#[test]
fn the_tries_of_a_code_outlast_the_joiner_until_the_code_has_ended() {
    let host = host(Limits::default());
    let (typed, tries) = (wrong(&host), Tries::default());
    let limits = Limits {
        code_life: ms(3_000),
        ..Limits::default()
    };
    let joiner = || Joiner::counting_in(&tries, &mac(2), limits.clone()).unwrap();
    let start = Instant::now();
    for left in [2, 1, 0] {
        let mut joiner = joiner();
        let told = joiner.next(host.local_address(), &typed).err();
        assert_eq!(told, Some(PairingError::WrongCode));
        assert_eq!(joiner.tries_left(&typed), left);
    }
    let other = crate::pairing::macs::host(Limits::default());
    let mut last = joiner();
    let told = last.next(other.local_address(), &typed).err();
    assert_eq!(told, Some(PairingError::CodeGone));
    assert_eq!(other.tries_left(), 3, "it was dialled");
    assert!(start.elapsed() < ms(3_000), "too slow to tell");

    // The code was made before it was first typed, so by now it is dead.
    std::thread::sleep(ms(3_100).saturating_sub(start.elapsed()) + ms(500));
    assert_eq!(last.tries_left(&typed), 3);
    assert!(join(other.local_address(), other.code(), Limits::default()).is_ok());
}

/// Whoever speaks now and then can't make it longer either.
#[test]
fn an_attempt_has_one_limit_for_all_of_it_on_each_side() {
    let limits = Limits {
        attempt: ms(5_000),
        join: ms(5_000),
        ..Limits::default()
    };
    let in_all = |start: Instant| {
        let took = start.elapsed();
        assert!(took >= ms(5_000) && took < ms(7_900), "{took:?}");
    };
    let timed_out = PairingError::from(NetError::TimedOut);

    let host = host(limits.clone());
    let mut slow = RawMac::joiner(host.local_address(), key(2));
    let start = Instant::now();
    let joining = thread::spawn(move || {
        let (entry, address) = raw_listener();
        let answering = thread::spawn(move || {
            let mut slow = RawMac::host(entry.accept().unwrap().0, key(1));
            thread::sleep(ms(3_000));
            slow.answer("123456");
            slow
        });
        let start = Instant::now();
        let told = join(address, &Code::parse("123456").unwrap(), limits);
        in_all(start);
        assert_eq!(told.err(), Some(timed_out));
        drop(answering.join().unwrap());
    });
    slow.begin(host.code().digits());
    assert_eq!(slow.hear_key(), GOES_ON);
    thread::sleep(ms(3_000));
    slow.prove();
    assert!(slow.hear_host().is_ok());
    assert_ended(&host, timed_out);
    in_all(start);
    joining.join().unwrap();
}

/// Its length is enough: nothing of it is waited for, nor held.
#[test]
fn a_record_over_the_limit_of_its_step_is_refused_by_its_length() {
    let too_large = PairingError::from(NetError::TooLarge);
    let announce = |mac: &mut RawMac, len: u16| {
        let [high, low] = len.to_be_bytes();
        mac.raw.write(&[PAIRING, high, low]);
    };
    let patient = Limits {
        first_message: PATIENCE,
        ..Limits::default()
    };
    let host = host(patient);
    let mut first = RawMac::joiner(host.local_address(), key(2));
    let start = Instant::now();
    announce(&mut first, 129);
    assert!(first.raw.is_cut_after(0));
    assert!(start.elapsed() < PATIENCE / 2);
    let mut second = RawMac::joiner(host.local_address(), key(2));
    second.begin(host.code().digits());
    second.hear_key();
    announce(&mut second, 129);
    assert_failed(&host, too_large, 2);
    let mut third = RawMac::joiner(host.local_address(), key(2));
    third.begin(host.code().digits());
    third.hear_key();
    third.prove();
    assert!(third.hear_host().is_ok());
    announce(&mut third, 4_212);
    assert_ended(&host, too_large);

    for (has_answered, len) in [(false, 129), (true, 4_212)] {
        let (entry, address) = raw_listener();
        let answering = thread::spawn(move || {
            let mut mac = RawMac::host(entry.accept().unwrap().0, key(1));
            if has_answered {
                mac.answer("123456");
                assert!(mac.hear_proof());
            }
            announce(&mut mac, len);
            mac
        });
        let told = join(address, &Code::parse("123456").unwrap(), Limits::default());
        assert_eq!(told.err(), Some(too_large));
        drop(answering.join().unwrap());
    }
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

    // From a Mac that doesn't check its own.
    let host = PairingHost::start(local(), &mac(1), Limits::default()).unwrap();
    let mut other = RawMac::joiner(host.local_address(), key(2));
    let card = pattern(4_097);
    other.join(host.code().digits(), (TRANSPORT_VERSION, [2; 16], &card));
    assert_ended(&host, NetError::TooLarge.into());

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
    assert_eq!((host.tries_left(), host.time_left()), (0, Duration::ZERO));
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
