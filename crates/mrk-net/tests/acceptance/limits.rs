//! Slow, silent and flooding peers.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::*;
use pretty_assertions::assert_eq;
use socket2::SockRef;

use crate::sessions::Other;
use crate::support::*;

fn quick() -> Limits {
    Limits {
        handshake: ms(1_500),
        ..Limits::default()
    }
}

#[test]
fn ac15_a_silent_and_a_trickling_peer_are_cut_and_the_paired_mac_gets_in() {
    let listener = listen(quick());
    let address = listener.local_address();
    let start = Instant::now();
    let mut silent = Raw::connect(address);
    let trickling = TcpStream::connect(address).unwrap();
    let mut writing = trickling.try_clone().unwrap();
    thread::spawn(move || {
        // One byte at a time: every read is quick, the whole never ends.
        for byte in record(HANDSHAKE, &[9; 120]) {
            if std::io::Write::write_all(&mut writing, &[byte]).is_err() {
                break;
            }
            thread::sleep(ms(100));
        }
    });
    assert!(silent.is_cut_after(0));
    assert!(start.elapsed() >= ms(1_400), "it had its time");
    assert!(Raw::on(trickling).is_cut_after(0));
    assert!(start.elapsed() < ms(12_000), "bytes do not buy time");
    assert!(dial(address, Limits::default()).is_ok());
    taken(&listener);
}

#[test]
fn ac16_handshakes_in_progress_are_capped_by_address_and_in_all() {
    for (all, per_address, room) in [(8, 2, 2), (3, 8, 3)] {
        let listener = listen(Limits {
            handshakes: all,
            handshakes_per_address: per_address,
            ..Limits::default()
        });
        let address = listener.local_address();
        let start = Instant::now();
        let mut waiting: Vec<_> = (0..room).map(|_| Raw::connect(address)).collect();
        for _ in 0..3 {
            assert!(Raw::connect(address).is_cut_after(0), "one too many");
        }
        assert!(start.elapsed() < ms(9_000), "refused at once, not on time");
        // A place comes back when a handshake ends: hung up, or refused.
        drop(waiting.pop());
        eventually("its place is free", || {
            dial(address, Limits::default()).is_ok()
        });
        waiting[0].write(&[99, 0, 0]);
        assert!(waiting[0].is_cut_after(0));
        eventually("its place is free", || {
            dial(address, Limits::default()).is_ok()
        });
    }
}

#[test]
fn a_place_comes_back_even_when_the_callers_answer_panics() {
    let trust: Trust = std::sync::Arc::new(|peer| {
        assert!(*peer == key(2).public(), "as a broken caller would");
        true
    });
    let listener = Listener::start(local(), &key(1), trust, Limits::default()).unwrap();
    for _ in 0..Limits::default().handshakes {
        let (_, verdict) = Raw::connect(listener.local_address()).dial(&key(3), 1);
        assert_eq!(verdict, None);
    }
    assert!(dial(listener.local_address(), Limits::default()).is_ok());
}

#[test]
fn an_address_with_every_place_taken_leaves_room_for_another() {
    let anywhere = "[::]:0".parse().unwrap();
    // Two addresses of loopback, which isn't the home network.
    let (mine, trust) = (key(1), trusts(&key(2)));
    let listener = Listener::start_among(None, anywhere, &mine, trust, Limits::default()).unwrap();
    let port = listener.local_address().port();
    let one = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let _waiting = [Raw::connect(one), Raw::connect(one)];
    assert!(Raw::connect(one).is_cut_after(0));
    let other = format!("[::1]:{port}").parse().unwrap();
    assert!(dial(other, Limits::default()).is_ok());
}

#[test]
fn ac17_a_flood_of_strangers_neither_stops_a_session_nor_leaves_anything_behind() {
    let trust = trusts(&key(2));
    let listener = Listener::start(local(), &key(1), trust.clone(), quick()).unwrap();
    let address = listener.local_address();
    let dialled = dial(address, quick()).unwrap();
    let (mut one, mut other) = (taken(&listener).split(), dialled.split());
    for n in 0..200 {
        if let Ok(stranger) = TcpStream::connect(address)
            && n % 2 == 0
        {
            let _ = std::io::Write::write_all(&mut &stranger, &record(HANDSHAKE, &[9; 32]));
        }
        if n % 20 == 0 {
            assert_talk(&mut one, &mut other);
        }
    }
    assert_talk(&mut one, &mut other);
    eventually("the paired Mac gets in", || dial(address, quick()).is_ok());
    drop(listener);
    assert_no_thread_left(&trust);
}

/// Each of a listener's threads holds what answers about trust, until it ends.
fn assert_no_thread_left(trust: &Trust) {
    let start = Instant::now();
    while Arc::strong_count(trust) > 1 {
        assert!(start.elapsed() < ms(1_000), "a thread stays");
        thread::sleep(ms(10));
    }
}

#[test]
fn ac18_silence_is_answered_with_pings_and_ends_the_session_without_them() {
    let limits = Limits {
        ping_every: ms(200),
        idle: ms(2_000),
        ..Limits::default()
    };
    let (_listener, accepted, dialled) = pair(limits.clone());
    let (mut one, mut other) = (accepted.split(), dialled.split());
    // Both wait far past the idle limit, and only pings pass.
    let waiting = thread::spawn(move || (other.1.recv(), other));
    let far = thread::spawn(move || (one.1.recv(), one.1));
    thread::sleep(ms(5_000));
    assert!(!waiting.is_finished() && !far.is_finished());
    one.0.send(Frame::Hello(vec![1])).unwrap();
    let (got, mut other) = waiting.join().unwrap();
    assert_eq!(got, Ok(Frame::Hello(vec![1])));
    other.0.send(Frame::Receipt(vec![2])).unwrap();
    assert_eq!(far.join().unwrap().0, Ok(Frame::Receipt(vec![2])));

    // A peer that says nothing.
    let listener = listen(limits);
    let mut mute = Raw::connect(listener.local_address());
    mute.dial(&key(2), TRANSPORT_VERSION);
    let mut receiver = taken(&listener).split().1;
    let start = Instant::now();
    assert_eq!(in_time(move || receiver.recv()), Err(NetError::TimedOut));
    assert!(start.elapsed() >= ms(1_900));
}

#[test]
fn ac18_a_frame_never_finished_or_never_taken_times_out() {
    let limits = Limits {
        receive_frame: ms(1_500),
        send_frame: ms(1_500),
        ..Limits::default()
    };
    let listener = listen(limits);
    let mut peer = Raw::connect(listener.local_address());
    peer.dial(&key(2), TRANSPORT_VERSION);
    let (_sender, mut receiver) = taken(&listener).split();
    peer.send(&plain(2, 4 * 1024 * 1024, 0, &pattern(65_506)));
    assert_eq!(in_time(move || receiver.recv()), Err(NetError::TimedOut));

    let mut deaf = Raw::connect(listener.local_address());
    deaf.dial(&key(2), TRANSPORT_VERSION);
    let (mut sender, _receiver) = taken(&listener).split();
    let ended = in_time(move || {
        loop {
            if let Err(e) = sender.send(batch(pattern(4 * 1024 * 1024), 0)) {
                return e;
            }
        }
    });
    assert_eq!(ended, NetError::TimedOut);
}

#[test]
fn a_frame_that_trickles_in_gets_no_more_time_than_one_that_does_not() {
    let listener = listen(Limits {
        receive_frame: ms(1_500),
        ..Limits::default()
    });
    let mut peer = Raw::connect(listener.local_address());
    peer.dial(&key(2), TRANSPORT_VERSION);
    let (_sender, mut receiver) = taken(&listener).split();
    let sealed = peer.seal(&plain(1, 200, 0, &pattern(200)));
    thread::spawn(move || {
        for byte in record(DATA, &sealed) {
            if peer.stream.write_all(&[byte]).is_err() {
                break;
            }
            thread::sleep(ms(200));
        }
    });
    let start = Instant::now();
    assert_eq!(in_time(move || receiver.recv()), Err(NetError::TimedOut));
    let took = start.elapsed();
    assert!(took >= ms(1_400) && took < ms(10_000), "{took:?}");
}

#[test]
fn a_frame_taken_little_by_little_gets_no_more_time_than_one_that_is_not() {
    let listener = listen(Limits {
        send_frame: ms(1_500),
        ..Limits::default()
    });
    let mut peer = Raw::connect(listener.local_address());
    peer.dial(&key(2), TRANSPORT_VERSION);
    let (mut sender, _receiver) = taken(&listener).split();
    thread::spawn(move || {
        let mut some = vec![0; 20_000];
        while peer.stream.read(&mut some).is_ok_and(|n| n > 0) {
            thread::sleep(ms(100));
        }
    });
    // The system may take the first ones whole.
    let took = in_time(move || {
        loop {
            let full = batch(pattern(4 * 1024 * 1024), 0);
            let start = Instant::now();
            if let Err(e) = sender.send(full) {
                assert_eq!(e, NetError::TimedOut);
                return start.elapsed();
            }
        }
    });
    assert!(took >= ms(1_400) && took < ms(7_000), "{took:?}");
}

#[test]
fn connections_reset_before_they_are_accepted_do_not_hold_up_the_paired_mac() {
    let listener = listen(Limits::default());
    let address = listener.local_address();
    for _ in 0..100 {
        let stream = TcpStream::connect(address).unwrap();
        // Closing it now resets it.
        let linger = Some(Duration::ZERO);
        SockRef::from(&stream).set_linger(linger).unwrap();
    }
    let start = Instant::now();
    eventually("the paired Mac gets in", || {
        dial(address, Limits::default()).is_ok()
    });
    assert!(start.elapsed() < ms(7_000), "{:?}", start.elapsed());
}

#[test]
fn ac19_a_newer_session_closes_the_older_one() {
    let (listener, older, _dialled) = pair(Limits::default());
    let (_sender, mut receiver) = older.split();
    let reading = thread::spawn(move || receiver.recv());
    let newer = dial(listener.local_address(), Limits::default()).unwrap();
    assert_eq!(
        in_time(move || reading.join().unwrap()),
        Err(NetError::Closed)
    );
    let mut here = taken(&listener).split();
    assert_talk(&mut here, &mut newer.split());
}

#[test]
fn what_the_caller_leaves_untaken_is_the_live_session_or_a_few_errors() {
    let listener = listen(Limits::default());
    let address = listener.local_address();
    for _ in 0..6 {
        let (_, verdict) = Raw::connect(address).dial(&key(2), TRANSPORT_VERSION + 1);
        assert_eq!(verdict, Some(3));
    }
    thread::sleep(ms(300));
    let mut kept = 0;
    while listener.next(ms(0)).is_err() {
        kept += 1;
    }
    assert_eq!(kept, 4);

    let first = dial(address, Limits::default()).unwrap();
    let second = dial(address, Limits::default()).unwrap();
    // It arrives once the first is closed.
    let mut first = first.split().1;
    assert_eq!(in_time(move || first.recv()), Err(NetError::Disconnected));
    assert_talk(&mut taken(&listener).split(), &mut second.split());
}

#[test]
fn ac22_a_failing_accept_neither_ends_the_listener_nor_spins() {
    // Room for the three standard files, the listener and one connection.
    let other = Other::start("ulimit -n 5;");
    let first = TcpStream::connect(other.address).unwrap();
    thread::sleep(ms(500));
    let _second = TcpStream::connect(other.address).unwrap();
    thread::sleep(ms(2_000));
    drop(first);
    drop(_second);
    eventually("it accepts again", || {
        dial(other.address, Limits::default()).is_ok()
    });
    let log = other.logged();
    let failures = log.matches("accept failed").count();
    assert!(
        (1..=40).contains(&failures),
        "{failures} in two seconds:\n{log}"
    );
}

#[test]
fn closing_the_listener_does_not_wait_for_an_answer_about_trust() {
    // As when whoever closes it holds the lock that the answer needs.
    let pairing = Arc::new(Mutex::new(()));
    let (tell, asked) = mpsc::channel();
    let needed = pairing.clone();
    let trust: Trust = Arc::new(move |_| {
        tell.send(()).unwrap();
        drop(needed.lock().unwrap());
        true
    });
    let listener = Listener::start(local(), &key(1), trust, Limits::default()).unwrap();
    let address = listener.local_address();
    // The contrast: answered, it lets the guest in.
    assert!(dial(address, Limits::default()).is_ok());
    taken(&listener);
    asked.recv().unwrap();

    let held = pairing.lock().unwrap();
    let guest = thread::spawn(move || dial(address, Limits::default()).err());
    asked.recv_timeout(PATIENCE).unwrap();
    let start = Instant::now();
    let listener = in_time(move || {
        listener.close();
        listener
    });
    assert!(start.elapsed() < ms(1_000), "{:?}", start.elapsed());
    drop(held);
    assert_eq!(guest.join().unwrap(), Some(NetError::Disconnected));
    assert_eq!(listener.next(ms(300)).err(), Some(NetError::Closed));
}

#[test]
fn the_defaults_are_the_approved_limits() {
    let expected = "Limits { batch_body: 4194304, small_body: 65536, connect: 5s, handshake: 10s, \
        ping_every: 15s, idle: 45s, receive_frame: 60s, send_frame: 60s, handshakes: 8, \
        handshakes_per_address: 2, first_wait: 1s, longest_wait: 60s, steady_after: 60s, code_life: 120s, \
        first_message: 2s, attempt: 5s, join: 10s, answer: 10s, farewell: 1s, first_ask: 1s, \
        longest_ask: 60s, announce_again: 1s, announce_every: 40s, announced_life: 120s, \
        answer_every: 1s, send_retry: 2s, proved_after: 3s, \
        blocked_after: 3s, look_every: 5s }";
    assert_eq!(format!("{:?}", Limits::default()), expected);
}

#[test]
fn ac22_closing_the_listener_frees_its_port_and_ends_its_threads() {
    let trust = trusts(&key(2));
    let listener = Listener::start(local(), &key(1), trust.clone(), Limits::default()).unwrap();
    let address = listener.local_address();
    let mut waiting = Raw::connect(address);
    thread::sleep(ms(300));
    let start = Instant::now();
    listener.close();
    assert!(start.elapsed() < ms(1_000), "{:?}", start.elapsed());
    let again = Listener::start(address, &key(1), trusts(&key(2)), Limits::default());
    assert!(again.is_ok(), "{:?}", again.err());
    assert!(waiting.is_cut_after(0));
    assert_eq!(listener.next(ms(0)).err(), Some(NetError::Closed));
    drop(listener);
    assert_no_thread_left(&trust);
}
