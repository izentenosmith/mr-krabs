//! A network of one machine, and a witness that hears all that is said on it.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::discovery::{Interface, Interfaces};
use mrk_net::*;
use socket2::{Domain, Socket, Type};

pub use crate::pairing::macs::host;
use crate::support::*;

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);

/// The free ports: each test has one for itself, so that none hears another.
static FREE: LazyLock<Mutex<Vec<u16>>> = LazyLock::new(|| Mutex::new((8220..=8229).collect()));
static ONE_IS_FREE: Condvar = Condvar::new();

/// Everything heard, with who said it.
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
        FREE.lock().unwrap().push(self.port);
        ONE_IS_FREE.notify_one();
    }
}

pub fn interface(name: &str, address: [u8; 4]) -> Interface {
    Interface {
        name: name.to_owned(),
        address: address.into(),
        mask: Ipv4Addr::new(255, 0, 0, 0),
        is_up: true,
        is_point_to_point: false,
    }
}

pub fn loopback() -> Interface {
    interface("en-prueba", [127, 0, 0, 1])
}

/// Interfaces that the test can change.
pub fn changing(first: Vec<Interface>) -> (Arc<Mutex<Vec<Interface>>>, Interfaces) {
    let list = Arc::new(Mutex::new(first));
    let read = list.clone();
    (list, Arc::new(move || read.lock().unwrap().clone()))
}

/// Times short enough to wait for.
pub fn quick() -> Limits {
    Limits {
        first_ask: ms(100),
        longest_ask: ms(400),
        announce_again: ms(100),
        announce_every: ms(400),
        announced_life: ms(2_000),
        answer_every: ms(300),
        send_retry: ms(100),
        proved_after: ms(100),
        blocked_after: ms(500),
        look_every: ms(100),
        ..Limits::default()
    }
}

/// Announces once and answers; nothing else is said by itself for a long time.
pub fn calm() -> Limits {
    Limits {
        announce_again: PATIENCE,
        announce_every: PATIENCE,
        proved_after: PATIENCE,
        ..Limits::default()
    }
}

impl Air {
    pub fn new() -> Self {
        let mut free = ONE_IS_FREE
            .wait_while(FREE.lock().unwrap(), |free| free.is_empty())
            .unwrap();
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
        raw.bind(&local().into()).unwrap();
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

    pub fn mac(&self, limits: Limits) -> Discovery {
        Discovery::on(self.port, Arc::new(|| vec![loopback()]), limits).unwrap()
    }

    /// Starts a search and waits for its first question: from then on the Mac hears.
    pub fn search(&self, mac: &Discovery) -> Searching {
        let before = self.count(&question());
        let searching = mac.search().unwrap();
        soon("a question", || self.count(&question()) > before);
        searching
    }

    /// Says these bytes as a device that isn't ours would.
    pub fn say(&self, bytes: &[u8]) {
        self.raw.send_to(bytes, (GROUP, self.port)).unwrap();
    }

    /// The same, but the system may refuse it when it is told too much at once.
    pub fn try_say(&self, bytes: &[u8]) {
        let _ = self.raw.send_to(bytes, (GROUP, self.port));
    }

    /// What was said by others than [`Air::say`].
    pub fn heard(&self) -> Vec<Vec<u8>> {
        let raw = self.raw.local_addr().unwrap();
        let heard = self.heard.lock().unwrap();
        let others = heard.iter().filter(|(from, _)| *from != raw);
        others.map(|(_, bytes)| bytes.clone()).collect()
    }

    pub fn count(&self, packet: &[u8]) -> usize {
        self.heard().iter().filter(|p| *p == packet).count()
    }

    pub fn announced(&self) -> Vec<Vec<u8>> {
        self.heard().into_iter().filter(|p| is_answer(p)).collect()
    }

    /// The first announcement that comes.
    pub fn first_announced(&self) -> Vec<u8> {
        soon("an announcement", || !self.announced().is_empty());
        self.announced().swap_remove(0)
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

    /// Waits this long and gives what was said meanwhile.
    pub fn said_in(&self, time: Duration) -> Vec<Vec<u8>> {
        self.catch_up();
        let before = self.heard().len();
        thread::sleep(time);
        self.heard().split_off(before)
    }
}

/// Only catches a hang. All here takes under three seconds.
const LONGEST: Duration = Duration::from_secs(15);

pub fn soon(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < LONGEST, "never happened: {what}");
        thread::sleep(ms(10));
    }
}

/// The state in which `is_so`, once it comes; every one before is given to `is_so` too.
pub fn until(what: &str, mac: &Discovery, mut is_so: impl FnMut(&Nearby) -> bool) -> Nearby {
    let start = Instant::now();
    while start.elapsed() < LONGEST {
        if let Some(nearby) = mac.next(ms(100)).unwrap()
            && is_so(&nearby)
        {
            return nearby;
        }
    }
    panic!("never happened: {what}");
}

/// The names shown with a code, in order; a paired Mac is "-".
pub fn names(nearby: &Nearby) -> Vec<&str> {
    let codes = nearby.macs.iter().map(|mac| mac.code.as_ref());
    codes
        .map(|code| code.map_or("-", |c| c.name.as_str()))
        .collect()
}

pub fn named(text: &str) -> ReadableName {
    ReadableName::new(text).expect("a name")
}

// ---- The packets, as the brief describes them ----

const SERVICE: &str = "_mrkrabs._tcp.local";

pub fn name(dotted: &str) -> Vec<u8> {
    let mut all = Vec::new();
    for label in dotted.split('.') {
        all.push(label.len() as u8);
        all.extend(label.as_bytes());
    }
    all.push(0);
    all
}

pub fn question() -> Vec<u8> {
    let head = [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0].to_vec();
    [head, name(SERVICE), vec![0, 12, 0, 1]].concat()
}

pub fn a_record(owner: Vec<u8>, kind: u8, class: [u8; 2], ttl: u32, data: Vec<u8>) -> Vec<u8> {
    let mut all = owner;
    all.extend([0, kind]);
    all.extend(class);
    all.extend(ttl.to_be_bytes());
    all.extend((data.len() as u16).to_be_bytes());
    all.extend(data);
    all
}

/// All that an announcement says. The defaults are those of a paired Mac.
#[derive(Clone)]
pub struct Said {
    pub id: String,
    pub port: u16,
    pub ttl: u32,
    pub txt: Vec<Vec<u8>>,
    pub address: [u8; 4],
}

impl Said {
    pub fn paired(id: &str, port: u16) -> Self {
        Self {
            id: id.to_owned(),
            port,
            ttl: 120,
            txt: Vec::new(),
            address: [127, 0, 0, 1],
        }
    }

    pub fn showing(id: &str, port: u16, mark: &str, name: &[u8]) -> Self {
        let txt = vec![
            format!("code={mark}").into_bytes(),
            [b"name=", name].concat(),
        ];
        Self {
            txt,
            ..Self::paired(id, port)
        }
    }

    pub fn packet(&self) -> Vec<u8> {
        let (shared, own) = ([0, 1], [128, 1]);
        let instance = name(&format!("{}.{SERVICE}", self.id));
        let host = name(&format!("{}.local", self.id));
        let place = [&[0; 4][..], &self.port.to_be_bytes(), &host].concat();
        let mut txt: Vec<u8> = Vec::new();
        for one in &self.txt {
            txt.push(one.len() as u8);
            txt.extend(one);
        }
        if txt.is_empty() {
            txt.push(0);
        }
        [
            vec![0, 0, 132, 0, 0, 0, 0, 4, 0, 0, 0, 0],
            a_record(name(SERVICE), 12, shared, self.ttl, instance.clone()),
            a_record(instance.clone(), 33, own, self.ttl, place),
            a_record(instance, 16, own, self.ttl, txt),
            a_record(host, 1, own, self.ttl, self.address.to_vec()),
        ]
        .concat()
    }
}

pub fn is_answer(packet: &[u8]) -> bool {
    packet[2] & 128 != 0
}

/// The random name in an announcement of ours: 32 digits after the length of their label.
pub fn id_in(packet: &[u8]) -> String {
    let at = 12 + name(SERVICE).len() + 10;
    assert_eq!(packet[at], 32);
    let id = String::from_utf8(packet[at + 1..at + 33].to_vec()).unwrap();
    assert!(id.bytes().all(|b| b"0123456789abcdef".contains(&b)), "{id}");
    id
}

/// The code's mark in an announcement of ours.
pub fn mark_in(packet: &[u8]) -> String {
    let at = packet.windows(5).position(|w| w == b"code=");
    let at = at.expect("no mark") + 5;
    String::from_utf8(packet[at..at + 8].to_vec()).unwrap()
}

/// Made-up random names.
pub fn id(n: usize) -> String {
    format!("{n:032x}")
}
