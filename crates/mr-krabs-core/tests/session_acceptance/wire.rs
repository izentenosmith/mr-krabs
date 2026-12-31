//! What is between two Macs, and the other one when it isn't ours.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::{
    Closer, Dialer, Frame, Limits, NetError, PublicKey, Receiver, Sender, Session, Trust,
};
use pretty_assertions::assert_eq;

use crate::air::{ms, quick};
use crate::fake::{holds, row};
use crate::mac::{Mac, key};

/// Only catches a hang.
const PATIENCE: Duration = Duration::from_secs(20);

/// Dials as the Mac with one key, looking for the one with the other.
pub fn knock(at: SocketAddr, own: u8, wanted: u8, limits: Limits) -> Result<Session, NetError> {
    let wanted = key(wanted).public();
    let trust: Trust = Arc::new(move |peer: &PublicKey| *peer == wanted);
    Dialer::new(&key(own), trust, limits).next(at)
}

/// The other Mac, step by step.
pub struct Peer {
    sender: Sender,
    closer: Closer,
    inbox: mpsc::Receiver<Result<Frame, NetError>>,
}

pub fn batch(index: usize, bytes: &[u8]) -> Frame {
    Frame::Batch {
        bytes: row(index, bytes),
        remaining: 0,
    }
}

/// The half that reads would keep it open.
impl Drop for Peer {
    fn drop(&mut self) {
        self.closer.close();
    }
}

impl Peer {
    pub fn of(session: Session) -> Self {
        let closer = session.closer();
        let (sender, mut receiver) = session.split();
        let (tell, inbox) = mpsc::channel();
        thread::spawn(move || {
            loop {
                let frame = receiver.recv();
                let is_over = frame.is_err();
                if tell.send(frame).is_err() || is_over {
                    return;
                }
            }
        });
        Self {
            sender,
            closer,
            inbox,
        }
    }

    pub fn send(&mut self, frame: Frame) {
        self.sender.send(frame).unwrap();
    }
    /// One that the Mac may refuse before it is all there.
    pub fn try_send(&mut self, frame: Frame) {
        let _ = self.sender.send(frame);
    }

    pub fn next(&self) -> Frame {
        self.next_in(PATIENCE)
    }
    pub fn next_in(&self, time: Duration) -> Frame {
        let frame = self.inbox.recv_timeout(time).expect("nothing came");
        frame.expect("the connection ended")
    }
    pub fn gets(&self, frame: &Frame) {
        assert_eq!(self.next(), *frame);
    }
    /// Nothing comes, and the connection goes on.
    pub fn hears_nothing_for(&self, time: Duration) {
        let came = self.inbox.recv_timeout(time);
        assert_eq!(came, Err(mpsc::RecvTimeoutError::Timeout));
    }
    /// Waits for the end. What came before it.
    pub fn end(&self) -> Vec<Frame> {
        let mut came = Vec::new();
        while let Ok(frame) = self.inbox.recv_timeout(PATIENCE).expect("it goes on") {
            came.push(frame);
        }
        came
    }

    /// Both hellos. It says that it holds this many rows of the Mac's.
    pub fn greets(&mut self, held: usize) {
        self.send(Frame::Hello(holds(held)));
        let Frame::Hello(_) = self.next() else {
            panic!("not a hello");
        };
    }
    /// To a Mac that has nothing for it, until neither has anything left.
    pub fn catches_up(&mut self) {
        self.greets(0);
        self.gets(&Frame::NothingMore);
        self.send(Frame::NothingMore);
    }
}

/// Joins two Macs that both wait to be dialled. The first one gets the other's hello from here, and
/// so the other's own answer is dropped. Like a Mac that dials, the first one says nothing after its
/// hello until the other has answered.
pub struct Bridge {
    closers: [Closer; 2],
    has_ended: Arc<AtomicBool>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        for closer in &self.closers {
            closer.close();
        }
    }
}

impl Bridge {
    pub fn between(a: &Mac, b: &Mac) -> Self {
        Self::cut_after(usize::MAX, a, b, quick())
    }

    /// Lets this many messages through, and then cuts it.
    pub fn cut_after(most: usize, a: &Mac, b: &Mac, limits: Limits) -> Self {
        let near = knock(a.address, a.other, a.own, limits.clone()).unwrap();
        let far = knock(b.address, b.other, b.own, limits).unwrap();
        let bridge = Self {
            closers: [near.closer(), far.closer()],
            has_ended: Arc::default(),
        };
        let left = Arc::new(Mutex::new(most));
        let (mut to_a, from_a) = near.split();
        let (to_b, from_b) = far.split();
        to_a.send(Frame::Hello(holds(b.engine.received().len())))
            .unwrap();
        let (answered, answer) = mpsc::channel();
        for (from, to, opening) in [
            (from_a, to_b, Opening::Waits(answer)),
            (from_b, to_a, Opening::Answers(answered)),
        ] {
            let (left, closers) = (left.clone(), bridge.closers.clone());
            let has_ended = bridge.has_ended.clone();
            thread::spawn(move || {
                carry_frames(from, to, &opening, &left);
                has_ended.store(true, Ordering::SeqCst);
                for closer in closers {
                    closer.close();
                }
            });
        }
        bridge
    }

    pub fn has_ended(&self) -> bool {
        self.has_ended.load(Ordering::SeqCst)
    }
}

/// What each way of a [`Bridge`] does with the hello.
enum Opening {
    Waits(mpsc::Receiver<()>),
    Answers(mpsc::Sender<()>),
}

fn carry_frames(mut from: Receiver, mut to: Sender, opening: &Opening, left: &Mutex<usize>) {
    while let Ok(frame) = from.recv() {
        let is_hello = matches!(frame, Frame::Hello(_));
        if let Opening::Answers(answered) = opening {
            // Whatever it is: it may refuse instead.
            let _ = answered.send(());
            if is_hello {
                continue;
            }
        }
        {
            let mut left = left.lock().unwrap();
            let Some(fewer) = left.checked_sub(1) else {
                return;
            };
            *left = fewer;
        }
        if to.send(frame).is_err() {
            return;
        }
        if let (Opening::Waits(answer), true) = (opening, is_hello) {
            // Or the other way has ended.
            let _ = answer.recv();
        }
    }
}

/// Bytes on their way to a Mac and from it, as anybody on the network sees them.
pub struct Cable {
    pub address: SocketAddr,
    /// Piece by piece, as they were sent.
    pub to_mac: Arc<Mutex<Vec<Vec<u8>>>>,
    from_mac: Arc<Mutex<Vec<Vec<u8>>>>,
    mac: Arc<Mutex<Option<TcpStream>>>,
}

impl Cable {
    pub fn to(mac: &Mac) -> Self {
        let entry = TcpListener::bind("127.0.0.1:0").unwrap();
        let cable = Self {
            address: entry.local_addr().unwrap(),
            to_mac: Arc::default(),
            from_mac: Arc::default(),
            mac: Arc::default(),
        };
        let (to_mac, from_mac) = (cable.to_mac.clone(), cable.from_mac.clone());
        let (address, keep) = (mac.address, cable.mac.clone());
        thread::spawn(move || {
            let (near, _) = entry.accept().unwrap();
            let far = TcpStream::connect(address).unwrap();
            *keep.lock().unwrap() = Some(far.try_clone().unwrap());
            let back = (far.try_clone().unwrap(), near.try_clone().unwrap());
            thread::spawn(move || carry_bytes(back.0, back.1, &from_mac));
            carry_bytes(near, far, &to_mac);
        });
        cable
    }

    pub fn peer(&self, mac: &Mac) -> Peer {
        Peer::of(knock(self.address, mac.other, mac.own, quick()).unwrap())
    }
    /// How many bytes the Mac has sent.
    pub fn sent_by_mac(&self) -> usize {
        self.from_mac.lock().unwrap().iter().map(Vec::len).sum()
    }
    /// Puts these bytes on the way to the Mac.
    pub fn inject(&self, bytes: &[u8]) {
        let mut mac = self.mac.lock().unwrap();
        mac.as_mut().unwrap().write_all(bytes).unwrap();
    }
}

fn carry_bytes(mut from: TcpStream, mut to: TcpStream, record: &Mutex<Vec<Vec<u8>>>) {
    let mut buffer = vec![0; 1 << 20];
    while let Ok(len @ 1..) = from.read(&mut buffer) {
        record.lock().unwrap().push(buffer[..len].to_vec());
        if to.write_all(&buffer[..len]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}

/// Sends bytes to the Mac's door as they are, and waits until it hangs up.
pub fn throw(at: SocketAddr, bytes: &[u8]) {
    let mut stream = TcpStream::connect(at).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let _ = stream.write_all(bytes);
    let mut answer = Vec::new();
    // Reset or closed: both are hanging up.
    if let Err(e) = stream.read_to_end(&mut answer) {
        assert!(e.kind() != std::io::ErrorKind::WouldBlock, "it goes on");
    }
}

pub fn within(time: Duration, what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < time, "not in time: {what}");
        thread::sleep(ms(10));
    }
}
