use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::*;
use snow::{HandshakeState, TransportState};

/// Only catches a hang: a busy Mac may take long over anything.
pub const PATIENCE: Duration = Duration::from_secs(60);
pub const HANDSHAKE: u8 = 1;
pub const DATA: u8 = 3;

pub fn local() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A key that is the same in every run.
pub fn key(seed: u8) -> StaticKey {
    StaticKey::from_bytes([seed; 32]).unwrap()
}

pub fn trusts(key: &StaticKey) -> Trust {
    let trusted = key.public();
    Arc::new(move |peer| *peer == trusted)
}

pub fn trusts_nobody() -> Trust {
    Arc::new(|_| false)
}

pub fn listen(limits: Limits) -> Listener {
    Listener::start(local(), &key(1), trusts(&key(2)), limits).unwrap()
}

pub fn dial(address: SocketAddr, limits: Limits) -> Result<Session, NetError> {
    Dialer::new(&key(2), trusts(&key(1)), limits).next(address)
}

pub fn taken(listener: &Listener) -> Session {
    listener.next(PATIENCE).unwrap().expect("no session came")
}

/// The listener's session and the dialler's.
pub fn pair(limits: Limits) -> (Listener, Session, Session) {
    let listener = listen(limits.clone());
    let dialled = dial(listener.local_address(), limits).unwrap();
    let accepted = taken(&listener);
    (listener, accepted, dialled)
}

/// The same, with a recording cable between them.
pub fn pair_through(limits: Limits, change: Change) -> (Listener, Session, Session, Cable) {
    let listener = listen(limits.clone());
    let cable = Cable::to(listener.local_address(), change);
    let dialled = dial(cable.address, limits).unwrap();
    let accepted = taken(&listener);
    (listener, accepted, dialled, cable)
}

pub fn batch(bytes: Vec<u8>, remaining: u64) -> Frame {
    Frame::Batch { bytes, remaining }
}

/// Bytes that differ along the way, so that a piece lost or moved shows.
pub fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|n| (n % 251) as u8).collect()
}

/// Asserts that both can still talk, each way.
pub fn assert_talk(one: &mut (Sender, Receiver), other: &mut (Sender, Receiver)) {
    one.0.send(Frame::Hello(b"ida".to_vec())).unwrap();
    assert_eq!(other.1.recv().unwrap(), Frame::Hello(b"ida".to_vec()));
    other.0.send(Frame::Receipt(b"vuelta".to_vec())).unwrap();
    assert_eq!(one.1.recv().unwrap(), Frame::Receipt(b"vuelta".to_vec()));
}

pub fn find(all: &[u8], part: &[u8]) -> bool {
    all.windows(part.len()).any(|window| window == part)
}

/// What `work` gives, if it ends in time.
pub fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || tell.send(work()));
    told.recv_timeout(PATIENCE).expect("it hangs, or panicked")
}

pub fn eventually(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < PATIENCE, "never happened: {what}");
        thread::sleep(ms(10));
    }
}

// ---- A peer that is not our code ----

pub fn record(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut all = vec![kind];
    all.extend((body.len() as u16).to_be_bytes());
    all.extend(body);
    all
}

/// The records in `bytes`, as (kind, body); the last may be cut.
pub fn records(mut bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut all = Vec::new();
    while bytes.len() >= 3 {
        let len = usize::from(u16::from_be_bytes([bytes[1], bytes[2]]));
        let end = (3 + len).min(bytes.len());
        all.push((bytes[0], bytes[3..end].to_vec()));
        bytes = &bytes[end..];
    }
    all
}

pub struct Raw {
    pub stream: TcpStream,
    noise: Option<TransportState>,
}

fn noise(key: &StaticKey, is_dialer: bool) -> HandshakeState {
    let private = key.to_bytes();
    let builder = snow::Builder::new("Noise_XX_25519_ChaChaPoly_BLAKE2s".parse().unwrap())
        .prologue(b"mr-krabs/lan/session")
        .unwrap()
        .local_private_key(&private[..])
        .unwrap();
    if is_dialer {
        builder.build_initiator().unwrap()
    } else {
        builder.build_responder().unwrap()
    }
}

impl Raw {
    pub fn connect(address: SocketAddr) -> Self {
        Self::on(TcpStream::connect(address).unwrap())
    }

    pub fn on(stream: TcpStream) -> Self {
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream.set_write_timeout(Some(PATIENCE)).unwrap();
        let noise = None;
        Self { stream, noise }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    pub fn read(&mut self) -> std::io::Result<(u8, Vec<u8>)> {
        let mut header = [0; 3];
        self.stream.read_exact(&mut header)?;
        let mut body = vec![0; usize::from(u16::from_be_bytes([header[1], header[2]]))];
        self.stream.read_exact(&mut body)?;
        Ok((header[0], body))
    }

    fn say(&mut self, noise: &mut HandshakeState, payload: &[u8]) {
        let mut out = [0; 256];
        let len = noise.write_message(payload, &mut out).unwrap();
        self.write(&record(HANDSHAKE, &out[..len]));
    }

    fn hear(&mut self, noise: &mut HandshakeState) -> Vec<u8> {
        let (kind, body) = self.read().unwrap();
        assert_eq!(kind, HANDSHAKE);
        let mut out = [0; 256];
        let len = noise.read_message(&body, &mut out).unwrap();
        out[..len].to_vec()
    }

    /// Dials with this version; gives the listener's version and its verdict, if any came.
    pub fn dial(&mut self, key: &StaticKey, version: u16) -> (u16, Option<u8>) {
        let mut noise = noise(key, true);
        self.say(&mut noise, b"");
        let theirs = self.hear(&mut noise);
        self.say(&mut noise, &version.to_be_bytes());
        self.noise = Some(noise.into_transport_mode().unwrap());
        let verdict = self.read().ok().map(|(kind, body)| {
            assert_eq!(kind, HANDSHAKE);
            self.open(&body)[0]
        });
        (u16::from_be_bytes([theirs[0], theirs[1]]), verdict)
    }

    /// Answers a dialler with this version and verdict; gives the dialler's version.
    pub fn answer(&mut self, key: &StaticKey, version: u16, verdict: u8) -> u16 {
        let mut noise = noise(key, false);
        self.hear(&mut noise);
        self.say(&mut noise, &version.to_be_bytes());
        let theirs = self.hear(&mut noise);
        self.noise = Some(noise.into_transport_mode().unwrap());
        let sealed = self.seal(&[verdict]);
        self.write(&record(HANDSHAKE, &sealed));
        u16::from_be_bytes([theirs[0], theirs[1]])
    }

    pub fn seal(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let mut out = vec![0; plaintext.len() + 16];
        let noise = self.noise.as_mut().unwrap();
        let len = noise.write_message(plaintext, &mut out).unwrap();
        out.truncate(len);
        out
    }

    pub fn open(&mut self, sealed: &[u8]) -> Vec<u8> {
        let mut out = vec![0; sealed.len()];
        let noise = self.noise.as_mut().unwrap();
        let len = noise.read_message(sealed, &mut out).unwrap();
        out.truncate(len);
        out
    }

    pub fn send(&mut self, plaintext: &[u8]) {
        let sealed = self.seal(plaintext);
        self.write(&record(DATA, &sealed));
    }

    /// Whether the other side hangs up, having sent `sent` bytes first.
    pub fn is_cut_after(&mut self, sent: usize) -> bool {
        let mut rest = Vec::new();
        match self.stream.read_to_end(&mut rest) {
            Ok(_) => rest.len() == sent,
            Err(e) => e.kind() == std::io::ErrorKind::ConnectionReset && rest.len() == sent,
        }
    }
}

/// A connected dialler of ours for a raw peer that listens.
pub fn raw_listener() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind(local()).unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

/// The header of a frame, then its body.
pub fn plain(kind: u8, len: u32, remaining: u64, body: &[u8]) -> Vec<u8> {
    let mut all = vec![kind];
    all.extend(len.to_be_bytes());
    all.extend(remaining.to_be_bytes());
    all.extend(body);
    all
}

// ---- The cable ----

/// What to do with the nth record from the dialler: the records to pass on instead.
pub type Change = fn(usize, Vec<u8>) -> Vec<Vec<u8>>;

pub fn as_is(_: usize, record: Vec<u8>) -> Vec<Vec<u8>> {
    vec![record]
}

/// Sits between two Macs, records both directions and can change what the dialler sends.
pub struct Cable {
    pub address: SocketAddr,
    pub from_dialer: Arc<Mutex<Vec<u8>>>,
    pub from_listener: Arc<Mutex<Vec<u8>>>,
}

impl Cable {
    pub fn to(listener: SocketAddr, change: Change) -> Self {
        Self::changing(listener, change, as_is)
    }

    /// The same, with a change for what the listener sends too.
    pub fn changing(listener: SocketAddr, change: Change, back_change: Change) -> Self {
        let (entry, address) = raw_listener();
        let cable = Self {
            address,
            from_dialer: Arc::default(),
            from_listener: Arc::default(),
        };
        let (said, heard) = (cable.from_dialer.clone(), cable.from_listener.clone());
        thread::spawn(move || {
            let (dialer, _) = entry.accept().unwrap();
            let listener = TcpStream::connect(listener).unwrap();
            let back = (listener.try_clone().unwrap(), dialer.try_clone().unwrap());
            thread::spawn(move || carry(back.0, back.1, &heard, back_change));
            carry(dialer, listener, &said, change);
        });
        cable
    }

    pub fn recorded(&self) -> (Vec<u8>, Vec<u8>) {
        let said = self.from_dialer.lock().unwrap().clone();
        (said, self.from_listener.lock().unwrap().clone())
    }
}

/// Record by record, until either end hangs up.
fn carry(mut from: TcpStream, mut to: TcpStream, seen: &Mutex<Vec<u8>>, change: Change) {
    for n in 0.. {
        let mut one = vec![0; 3];
        if from.read_exact(&mut one).is_err() {
            break;
        }
        let len = usize::from(u16::from_be_bytes([one[1], one[2]]));
        one.resize(3 + len, 0);
        if from.read_exact(&mut one[3..]).is_err() {
            break;
        }
        seen.lock().unwrap().extend(&one);
        let passed = change(n, one).concat();
        if to.write_all(&passed).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Both);
    let _ = from.shutdown(Shutdown::Both);
}
