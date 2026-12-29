//! A lost connection comes back.

use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::*;
use pretty_assertions::assert_eq;

use crate::support::*;

#[test]
fn ac20_a_connection_cut_in_the_middle_comes_back_by_itself() {
    let listener = listen(Limits::default());
    let address = listener.local_address();
    let limits = Limits {
        first_wait: ms(50),
        ..Limits::default()
    };
    let (tell, told) = mpsc::channel();
    let mut dialer = Dialer::new(&key(2), trusts(&key(1)), limits);
    let stop = dialer.closer();
    // The caller's loop, as the sync session will write it.
    let looping = thread::spawn(move || {
        loop {
            match dialer.next(address) {
                Err(NetError::Closed) => break,
                Err(_) => {}
                Ok(session) => {
                    let (_sender, mut receiver) = session.split();
                    while let Ok(frame) = receiver.recv() {
                        tell.send(frame).unwrap();
                    }
                }
            }
        }
    });
    let first = taken(&listener);
    let closer = first.closer();
    let (mut sender, _receiver) = first.split();
    sender.send(Frame::Hello(vec![1])).unwrap();
    assert_eq!(told.recv_timeout(PATIENCE).unwrap(), Frame::Hello(vec![1]));
    // Cut while large frames are on their way: only whole ones may arrive.
    let sending = thread::spawn(
        move || {
            while sender.send(batch(pattern(4 * 1024 * 1024), 0)).is_ok() {}
        },
    );
    thread::sleep(ms(100));
    listener.close();
    closer.close();
    sending.join().unwrap();
    thread::sleep(ms(300));

    let listener = Listener::start(address, &key(1), trusts(&key(2)), Limits::default()).unwrap();
    let (mut sender, _receiver) = taken(&listener).split();
    sender.send(Frame::Hello(vec![2])).unwrap();
    let whole = batch(pattern(4 * 1024 * 1024), 0);
    loop {
        let frame = told.recv_timeout(PATIENCE).unwrap();
        if frame == Frame::Hello(vec![2]) {
            break;
        }
        assert!(frame == whole, "half a frame was delivered");
    }
    stop.close();
    drop((sender, _receiver));
    in_time(move || looping.join().unwrap());
}

/// How long each of these calls takes to fail, with nobody there.
fn waits(dialer: &mut Dialer, count: usize) -> Vec<Duration> {
    let nobody = raw_listener().1;
    let one = |_| {
        let start = Instant::now();
        assert_eq!(dialer.next(nobody).err(), Some(NetError::Unreachable));
        start.elapsed()
    };
    (0..count).map(one).collect()
}

#[test]
fn ac21_the_waits_double_up_to_the_longest() {
    let defaults = Limits::default();
    let seconds = (
        defaults.first_wait.as_secs(),
        defaults.longest_wait.as_secs(),
    );
    assert_eq!((seconds, defaults.steady_after.as_secs()), ((1, 60), 60));
    // The same rule with 20 ms for a second: 0, 1, 2, 4, 8, 16, 32, 60, 60.
    let unit = 20;
    let limits = Limits {
        first_wait: ms(unit),
        longest_wait: ms(60 * unit),
        ..Limits::default()
    };
    let mut dialer = Dialer::new(&key(2), trusts(&key(1)), limits);
    let start = Instant::now();
    let took = waits(&mut dialer, 9);
    for (wait, expected) in took.iter().zip([0, 1, 2, 4, 8, 16, 32, 60, 60]) {
        assert!(*wait >= ms(expected * unit), "{expected}: {took:?}");
    }
    assert!(start.elapsed() < PATIENCE);
}

#[test]
fn ac21_only_a_session_that_lasted_starts_the_waits_over() {
    let listener = listen(Limits::default());
    let limits = |steady_after| Limits {
        first_wait: ms(400),
        steady_after,
        ..Limits::default()
    };
    let mut dialer = Dialer::new(&key(2), trusts(&key(1)), limits(PATIENCE * 60));
    waits(&mut dialer, 2);
    dialer.next(listener.local_address()).unwrap();
    let young = waits(&mut dialer, 1)[0];
    assert!(young >= ms(1_600), "the waits went on: {young:?}");

    let mut dialer = Dialer::new(&key(2), trusts(&key(1)), limits(ms(1)));
    waits(&mut dialer, 3);
    dialer.next(listener.local_address()).unwrap();
    thread::sleep(ms(10));
    let old = waits(&mut dialer, 1)[0];
    assert!(old < ms(1_600), "the waits started over: {old:?}");
}

#[test]
fn ac21_closing_the_dialler_ends_a_wait_and_an_attempt() {
    let limits = Limits {
        first_wait: PATIENCE * 10,
        longest_wait: PATIENCE * 10,
        ..Limits::default()
    };
    // One waits its turn; the other faces a Mac that never answers.
    let mut waiting = Dialer::new(&key(2), trusts(&key(1)), limits.clone());
    let nobody = raw_listener().1;
    assert_eq!(waiting.next(nobody).err(), Some(NetError::Unreachable));
    let limits = Limits {
        handshake: PATIENCE * 10,
        ..limits
    };
    let mut trying = Dialer::new(&key(2), trusts(&key(1)), limits);
    let (_silent, mute) = raw_listener();
    for (dialer, address) in [(&mut waiting, nobody), (&mut trying, mute)] {
        let closer = dialer.closer();
        thread::spawn(move || {
            thread::sleep(ms(300));
            closer.close();
        });
        let start = Instant::now();
        assert_eq!(dialer.next(address).err(), Some(NetError::Closed));
        assert!(start.elapsed() < PATIENCE);
        assert_eq!(dialer.next(address).err(), Some(NetError::Closed));
    }
}

#[test]
fn a_dial_that_nobody_answers_ends_at_its_limits() {
    // The system connects it, and then nothing is said.
    let (_mute, address) = raw_listener();
    let limits = Limits {
        connect: ms(1_000),
        handshake: ms(1_000),
        ..Limits::default()
    };
    let (_full, never) = full_listener();
    for to in [address, never] {
        let limits = limits.clone();
        let start = Instant::now();
        let told = in_time(move || dial(to, limits).err());
        let took = start.elapsed();
        assert_eq!(told, Some(NetError::TimedOut));
        assert!(took >= ms(900) && took < ms(6_000), "{took:?}");
    }
}

/// Whatever keeps a queue full.
type Full = (TcpListener, Vec<TcpStream>, MutexGuard<'static, ()>);

/// A full queue of connections nobody accepts, which leaves the next one waiting. One at a time,
/// since each takes over a hundred of the process's descriptors.
fn full_listener() -> (Full, SocketAddr) {
    static ONE: Mutex<()> = Mutex::new(());
    let one_at_a_time = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let (full, address) = raw_listener();
    let mut queued = Vec::new();
    let full_up = loop {
        match TcpStream::connect_timeout(&address, ms(300)) {
            Ok(one) => queued.push(one),
            Err(e) => break e,
        }
        assert!(queued.len() < 5_000, "its queue never fills");
    };
    assert_eq!(full_up.kind(), ErrorKind::TimedOut);
    ((full, queued, one_at_a_time), address)
}

#[test]
fn closing_the_dialler_ends_an_attempt_to_connect() {
    let (_full, address) = full_listener();
    let limits = Limits {
        connect: PATIENCE,
        ..Limits::default()
    };
    let mut dialer = Dialer::new(&key(2), trusts(&key(1)), limits);
    let closer = dialer.closer();
    thread::spawn(move || {
        thread::sleep(ms(300));
        closer.close();
    });
    let start = Instant::now();
    assert_eq!(dialer.next(address).err(), Some(NetError::Closed));
    // macOS itself gives up after some 8 seconds.
    assert!(start.elapsed() < ms(5_000));
}
