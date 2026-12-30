//! Two trusted Macs talk, and only they can read it.

use std::io::{BufRead, BufReader, Read};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use mrk_net::*;
use pretty_assertions::assert_eq;

use crate::support::*;

/// An example of this crate, built.
pub fn example(name: &str) -> PathBuf {
    let test = std::env::current_exe().unwrap();
    let mut places = test.ancestors().map(|dir| dir.join("examples").join(name));
    let built = places.find(|p| p.is_file());
    built.unwrap_or_else(|| panic!("build it first: cargo build -p mrk-net --example {name}"))
}

/// The other Mac as a process, ended with the test.
pub struct Other {
    pub child: Child,
    pub address: SocketAddr,
}

impl Other {
    /// `before` runs in its shell first.
    pub fn start(before: &str) -> Self {
        let built = example("loopback_peer");
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut child = Command::new("sh")
            .args(["-c", &format!("{before} exec \"$0\" \"$@\"")])
            .arg(built)
            .args([hex(&key(1).to_bytes()[..]), hex(key(2).public().as_bytes())])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let mut said = BufReader::new(child.stdout.take().unwrap());
        said.read_line(&mut line).unwrap();
        let address = line.trim().parse().unwrap_or_else(|_| {
            let mut why = String::new();
            let _ = child.kill();
            let _ = child.stderr.take().unwrap().read_to_string(&mut why);
            panic!("it did not start: {why}")
        });
        Self { child, address }
    }

    /// Ends it and gives what it logged.
    pub fn logged(mut self) -> String {
        let _ = self.child.kill();
        let mut log = String::new();
        let mut stderr = self.child.stderr.take().unwrap();
        stderr.read_to_string(&mut log).unwrap();
        log
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn ac01_two_processes_exchange_hello_batch_and_receipt_each_way() {
    let other = Other::start("");
    let session = dial(other.address, Limits::default()).unwrap();
    assert_eq!(*session.peer(), key(1).public());
    assert!(session.is_dialer());
    let (mut sender, mut receiver) = session.split();
    for frame in [
        Frame::Hello(pattern(300)),
        batch(pattern(200_000), 4_321),
        Frame::Receipt(pattern(40)),
    ] {
        sender.send(frame.clone()).unwrap();
        assert_eq!(receiver.recv().unwrap(), frame);
    }
}

#[test]
fn ac02_every_size_arrives_whole_also_both_ways_at_once() {
    let (_listener, accepted, dialled) = pair(Limits::default());
    assert!(!accepted.is_dialer());
    assert_eq!(*accepted.peer(), key(2).public());
    let (mut one, mut other) = (accepted.split(), dialled.split());
    for size in [0, 1, 65_506, 65_507, 65_536, 4 * 1024 * 1024] {
        let sent = batch(pattern(size), u64::MAX);
        let same = sent.clone();
        let sending = thread::spawn(move || {
            other.0.send(same).unwrap();
            other
        });
        assert!(one.1.recv().unwrap() == sent, "{size} bytes");
        other = sending.join().unwrap();
    }
    // Neither reads until it has sent it all, so each needs the other to read meanwhile.
    let full = || batch(pattern(4 * 1024 * 1024), 7);
    let mut halves = Vec::new();
    for (mut sender, mut receiver) in [one, other] {
        halves.push(thread::spawn(move || {
            let receiving = thread::spawn(move || receiver.recv());
            sender.send(full()).unwrap();
            (receiving.join().unwrap(), sender)
        }));
    }
    let done: Vec<_> = halves.into_iter().map(|h| h.join().unwrap()).collect();
    for (received, _open) in &done {
        assert!(received.as_ref().unwrap() == &full());
    }
}

#[test]
fn ac05_a_recording_shows_neither_what_was_said_nor_who_said_it() {
    const MARK: &[u8] = b"sueldo de marzo";
    let (_listener, accepted, dialled, cable) = pair_through(Limits::default(), as_is);
    let (mut one, mut other) = (accepted.split(), dialled.split());
    one.0.send(batch(MARK.repeat(9_000), 1)).unwrap();
    other.0.send(batch(MARK.repeat(9_000), 2)).unwrap();
    assert_eq!(other.1.recv().unwrap(), batch(MARK.repeat(9_000), 1));
    assert_eq!(one.1.recv().unwrap(), batch(MARK.repeat(9_000), 2));
    let (said, heard) = cable.recorded();
    for all in [said, heard] {
        assert!(all.len() > 9_000 * MARK.len(), "it recorded the session");
        for secret in [MARK, key(1).public().as_bytes(), key(2).public().as_bytes()] {
            assert!(!find(&all, secret));
        }
    }
}

#[test]
fn ac10_closing_ends_a_blocked_read_and_a_blocked_write_at_once() {
    let (_listener, accepted, dialled) = pair(Limits::default());
    let closer = accepted.closer();
    let (mut sender, mut receiver) = accepted.split();
    let (mut far_sender, mut far_receiver) = dialled.split();
    let reading = thread::spawn(move || (receiver.recv(), receiver));
    // Nobody reads the other end, so this fills the system's buffers and waits.
    let sent = Arc::new(AtomicUsize::new(0));
    let count = sent.clone();
    let writing = thread::spawn(move || {
        loop {
            if let Err(e) = sender.send(batch(pattern(4 * 1024 * 1024), 0)) {
                return (e, sender);
            }
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    eventually("the write waits", || {
        let before = sent.load(Ordering::Relaxed);
        thread::sleep(ms(1_000));
        sent.load(Ordering::Relaxed) == before
    });
    assert!(!reading.is_finished() && !writing.is_finished());
    let start = Instant::now();
    closer.close();
    let (read, mut receiver) = in_time(move || reading.join().unwrap());
    let (wrote, mut sender) = in_time(move || writing.join().unwrap());
    assert_eq!((read, wrote), (Err(NetError::Closed), NetError::Closed));
    // The next ping, 15 seconds after the last, would end the read too.
    assert!(start.elapsed() < ms(5_000), "{:?}", start.elapsed());
    let _ = far_sender.send(Frame::Hello(vec![1]));
    assert_eq!(receiver.recv(), Err(NetError::Closed));
    assert_eq!(sender.send(Frame::Hello(vec![1])), Err(NetError::Closed));
    let ended = in_time(move || {
        loop {
            if let Err(e) = far_receiver.recv() {
                return e;
            }
        }
    });
    assert_eq!(ended, NetError::Disconnected);
}

#[test]
fn a_ping_that_is_due_waits_for_the_frame_being_sent() {
    let limits = Limits {
        ping_every: ms(100),
        ..Limits::default()
    };
    let (_listener, accepted, dialled) = pair(limits);
    let (mut sender, _receiver) = accepted.split();
    let (_far_sender, mut far_receiver) = dialled.split();
    let sending = thread::spawn(move || {
        for n in 0..3 {
            sender.send(batch(pattern(4 * 1024 * 1024), n)).unwrap();
        }
        sender
    });
    // Nobody reads, so a frame is left half sent while many pings become due.
    thread::sleep(ms(1_500));
    assert!(!sending.is_finished());
    for n in 0..3 {
        let whole = Ok(batch(pattern(4 * 1024 * 1024), n));
        assert!(far_receiver.recv() == whole, "batch {n} came broken");
    }
    sending.join().unwrap();
}
