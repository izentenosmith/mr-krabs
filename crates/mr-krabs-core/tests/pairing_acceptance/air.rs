//! A network of one machine, and a witness that hears all that is said on it. The packets are
//! written here byte by byte, as docs/05 describes them.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::Limits;
use socket2::{Domain, Socket, Type};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const SERVICE: &str = "_mrkrabs._tcp.local";

/// Each test has a port for itself, so that none hears another.
static FREE: LazyLock<Mutex<Vec<u16>>> = LazyLock::new(|| Mutex::new((8230..=8236).collect()));
static ONE_IS_FREE: Condvar = Condvar::new();

type Heard = Arc<Mutex<Vec<(SocketAddr, Vec<u8>)>>>;

pub struct Air {
    pub port: u16,
    heard: Heard,
    raw: UdpSocket,
    is_over: Arc<AtomicBool>,
}

impl Drop for Air {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        // A test that failed has left it poisoned; the ports are still good.
        let mut free = FREE.lock().unwrap_or_else(|e| e.into_inner());
        free.push(self.port);
        ONE_IS_FREE.notify_one();
    }
}

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Times short enough to wait for, long enough for a busy Mac.
pub fn quick() -> Limits {
    Limits {
        first_ask: ms(100),
        longest_ask: ms(400),
        announce_again: ms(100),
        announce_every: ms(400),
        answer_every: ms(200),
        send_retry: ms(100),
        proved_after: ms(100),
        blocked_after: ms(500),
        look_every: ms(100),
        answer: ms(4_000),
        ..Limits::default()
    }
}

impl Air {
    pub fn new() -> Self {
        let free = FREE.lock().unwrap_or_else(|e| e.into_inner());
        let mut free = ONE_IS_FREE
            .wait_while(free, |free| free.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        let port = free.pop().unwrap();
        drop(free);

        let ear = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
        ear.set_reuse_address(true).unwrap();
        ear.set_reuse_port(true).unwrap();
        ear.bind(&SocketAddrV4::new(GROUP, port).into()).unwrap();
        ear.join_multicast_v4(&GROUP, &Ipv4Addr::LOCALHOST).unwrap();
        let ear = UdpSocket::from(ear);
        ear.set_read_timeout(Some(ms(50))).unwrap();

        let raw = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
        raw.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into())
            .unwrap();
        raw.set_multicast_if_v4(&Ipv4Addr::LOCALHOST).unwrap();
        let air = Self {
            port,
            heard: Heard::default(),
            raw: raw.into(),
            is_over: Arc::default(),
        };
        let (heard, is_over) = (air.heard.clone(), air.is_over.clone());
        thread::spawn(move || {
            let mut buffer = [0; 9_000];
            while !is_over.load(Ordering::Relaxed) {
                if let Ok((len, from)) = ear.recv_from(&mut buffer) {
                    heard.lock().unwrap().push((from, buffer[..len].to_vec()));
                }
            }
        });
        air
    }

    /// Says these bytes as a device that isn't ours would.
    pub fn say(&self, bytes: &[u8]) {
        self.raw.send_to(bytes, (GROUP, self.port)).unwrap();
    }

    /// Asks who is there, as any device can.
    pub fn ask(&self) {
        let head = [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0].to_vec();
        self.say(&[head, labels(SERVICE), vec![0, 12, 0, 1]].concat());
    }

    /// What was said by others than [`Air::say`].
    pub fn heard(&self) -> Vec<Vec<u8>> {
        let raw = self.raw.local_addr().unwrap();
        let heard = self.heard.lock().unwrap();
        let others = heard.iter().filter(|(from, _)| *from != raw);
        others.map(|(_, bytes)| bytes.clone()).collect()
    }

    /// Waits until the witness has written down all that was said before: it hears in order, so a
    /// mark of our own comes after.
    fn catch_up(&self) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let mark = LAST.fetch_add(1, Ordering::Relaxed).to_be_bytes();
        self.say(&mark);
        soon("our own mark", || {
            let heard = self.heard.lock().unwrap();
            heard.iter().any(|(_, bytes)| *bytes == mark)
        });
    }

    /// Asks, waits this long and gives what was said meanwhile.
    pub fn said_in(&self, time: Duration) -> Vec<Vec<u8>> {
        self.catch_up();
        let before = self.heard().len();
        self.ask();
        thread::sleep(time);
        self.heard().split_off(before)
    }

    /// The next announcement that is not a goodbye.
    pub fn announced(&self) -> Vec<u8> {
        let before = self.heard().len();
        let mut found = None;
        soon("an announcement", || {
            self.ask();
            let said = self.heard().split_off(before);
            found = said.into_iter().find(|p| is_announcement(p));
            found.is_some()
        });
        found.unwrap()
    }
}

/// Only catches a hang.
const LONGEST: Duration = Duration::from_secs(20);

pub fn soon(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < LONGEST, "never happened: {what}");
        thread::sleep(ms(20));
    }
}

pub fn contains(all: &[u8], part: &[u8]) -> bool {
    all.windows(part.len()).any(|window| window == part)
}

// ---- The packets ----

fn labels(dotted: &str) -> Vec<u8> {
    let mut all = Vec::new();
    for label in dotted.split('.') {
        all.push(label.len() as u8);
        all.extend(label.as_bytes());
    }
    all.push(0);
    all
}

fn record(owner: Vec<u8>, kind: u8, class: [u8; 2], ttl: u32, data: Vec<u8>) -> Vec<u8> {
    let mut all = owner;
    all.extend([0, kind]);
    all.extend(class);
    all.extend(ttl.to_be_bytes());
    all.extend((data.len() as u16).to_be_bytes());
    all.extend(data);
    all
}

/// The announcement of a Mac that shows a code: its random name of 32 digits, where it listens and
/// its computer's name. With no life left, its goodbye.
pub fn showing(id: &str, port: u16, name: &str, ttl: u32) -> Vec<u8> {
    let (shared, own) = ([0, 1], [128, 1]);
    let instance = labels(&format!("{id}.{SERVICE}"));
    let host = labels(&format!("{id}.local"));
    let place = [&[0; 4][..], &port.to_be_bytes(), &host].concat();
    let mut txt = Vec::new();
    for one in ["code=0badc0de".to_owned(), format!("name={name}")] {
        txt.push(one.len() as u8);
        txt.extend(one.as_bytes());
    }
    [
        vec![0, 0, 132, 0, 0, 0, 0, 4, 0, 0, 0, 0],
        record(labels(SERVICE), 12, shared, ttl, instance.clone()),
        record(instance.clone(), 33, own, ttl, place),
        record(instance, 16, own, ttl, txt),
        record(host, 1, own, ttl, vec![127, 0, 0, 1]),
    ]
    .concat()
}

/// An answer whose first record still has some life.
fn is_announcement(packet: &[u8]) -> bool {
    let ttl = 12 + labels(SERVICE).len() + 4;
    packet[2] & 128 != 0 && packet[ttl..ttl + 4] != [0; 4]
}

/// Where the Mac in an announcement listens: right before the first time its host is named.
pub fn port_in(packet: &[u8]) -> u16 {
    let end = labels("local");
    let at = (14..packet.len() - 33)
        .find(|&at| packet[at] == 32 && packet[at + 33..].starts_with(&end))
        .expect("no host in the announcement");
    u16::from_be_bytes([packet[at - 2], packet[at - 1]])
}
