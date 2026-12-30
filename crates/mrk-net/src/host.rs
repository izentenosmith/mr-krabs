//! The first Mac: it shows a code and waits for the new one.

use std::collections::VecDeque;
use std::fmt;
use std::io::ErrorKind;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tracing::{debug, info, warn};

use crate::code::{Moment, Validity};
use crate::decision::Decision;
use crate::discovery::{Interfaces, home_interfaces};
use crate::door::Door;
use crate::{Closer, Code, Limits, NetError, OtherMac, PairingError, ThisMac};
use crate::{lock, proof, wait_while};

/// Between looks at an empty queue of connections, and after a failure to accept one.
const PAUSE: Duration = Duration::from_millis(100);

/// Why a code stopped being valid without having been proved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    Expired,
    UsedUp,
}

/// What happens at the host, in order.
#[derive(Debug)]
pub enum HostEvent {
    AttemptFailed {
        why: PairingError,
        tries_left: u8,
    },
    /// Told once. The way on is another host, with another code.
    CodeGone(Gone),
    /// The code was right and is spent, but the two Macs can't be paired.
    Ended(PairingError),
    /// The code was right and is spent.
    Proved(HostPairing),
}

/// Makes a code and listens for the Mac that knows it, one connection at a time. Once the code is
/// no longer valid it goes on listening, only to say so. Dropping it closes it; a pairing already
/// taken goes on.
pub struct PairingHost {
    shared: Arc<Shared>,
    address: SocketAddr,
    serving: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    door: Door,
    this_mac: ThisMac,
    code: Code,
    limits: Limits,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    is_closed: bool,
    validity: Validity,
    /// Whoever is being served.
    guest: Option<Arc<TcpStream>>,
    events: VecDeque<HostEvent>,
}

impl PairingHost {
    /// Listens on exactly this address, and the caller chooses the interface; or on every one,
    /// and then only the home network is served.
    pub fn start(
        address: SocketAddr,
        this_mac: &ThisMac,
        limits: Limits,
    ) -> Result<Self, PairingError> {
        Self::start_among(home_interfaces(), address, this_mac, limits)
    }

    /// For the tests: with these interfaces as this Mac's.
    #[doc(hidden)]
    pub fn start_among(
        interfaces: Interfaces,
        address: SocketAddr,
        this_mac: &ThisMac,
        limits: Limits,
    ) -> Result<Self, PairingError> {
        this_mac.check()?;
        let door = Door::of(address, interfaces);
        Self::with_code(door, address, this_mac, limits, Code::random()?)
    }

    fn with_code(
        door: Door,
        address: SocketAddr,
        this_mac: &ThisMac,
        limits: Limits,
        code: Code,
    ) -> Result<Self, PairingError> {
        let socket = TcpListener::bind(address).map_err(NetError::from)?;
        // Waiting for a connection can't be interrupted, and closing must be prompt.
        socket.set_nonblocking(true).map_err(NetError::from)?;
        let address = socket.local_addr().map_err(NetError::from)?;
        let shared = Arc::new(Shared {
            door,
            this_mac: this_mac.clone(),
            code,
            state: Mutex::new(State {
                is_closed: false,
                validity: Validity::new(Moment::now(), limits.code_life),
                guest: None,
                events: VecDeque::new(),
            }),
            limits,
            changed: Condvar::new(),
        });
        let serving = shared.clone();
        let serving = thread::Builder::new()
            .spawn(move || serving.serve(&socket))
            .map_err(NetError::no_thread)?;
        info!("pairing code made");
        Ok(Self {
            shared,
            address,
            serving: Mutex::new(Some(serving)),
        })
    }

    pub fn code(&self) -> &Code {
        &self.shared.code
    }

    pub fn local_address(&self) -> SocketAddr {
        self.address
    }

    pub(crate) fn made(&self) -> Moment {
        lock(&self.shared.state).validity.made()
    }

    /// For how long the code can still start an attempt: none once it has no tries left, is proved,
    /// or this is closed.
    pub fn time_left(&self) -> Duration {
        lock(&self.shared.state).validity.time_left(Moment::now())
    }

    pub fn tries_left(&self) -> u8 {
        lock(&self.shared.state).validity.tries_left()
    }

    /// The next event, or `None` after `wait`. The error is [`NetError::Closed`].
    pub fn next(&self, wait: Duration) -> Result<Option<HostEvent>, PairingError> {
        let Shared { state, changed, .. } = &*self.shared;
        let mut state = wait_while(changed, state, wait, |state| {
            state.events.is_empty() && !state.is_closed
        });
        if state.is_closed {
            return Err(NetError::Closed.into());
        }
        Ok(state.events.pop_front())
    }

    /// Frees the port, and ends the attempt in progress and a pairing not taken yet. The code is
    /// of no more use.
    pub fn close(&self) {
        let mut state = lock(&self.shared.state);
        state.is_closed = true;
        state.validity.spend();
        state.events.clear();
        if let Some(guest) = &state.guest {
            // It fails only when the guest has left already.
            let _ = guest.shutdown(Shutdown::Both);
        }
        drop(state);
        self.shared.changed.notify_all();
        if let Some(serving) = lock(&self.serving).take() {
            let _ = serving.join();
        }
    }
}

impl Drop for PairingHost {
    fn drop(&mut self) {
        self.close();
    }
}

impl Shared {
    /// Until the host closes.
    fn serve(&self, socket: &TcpListener) {
        while !lock(&self.state).is_closed {
            self.watch_code();
            match socket.accept() {
                Ok((stream, _)) if self.door.admits(&stream) => self.receive(Arc::new(stream)),
                Ok(_) => debug!("a connection from outside the home network"),
                Err(e) => {
                    if e.kind() != ErrorKind::WouldBlock {
                        warn!(reason = %e.kind(), "accept failed");
                    }
                    let is_waiting = |state: &mut State| !state.is_closed;
                    drop(wait_while(&self.changed, &self.state, PAUSE, is_waiting));
                }
            }
        }
    }

    /// Tells when the code is no longer valid.
    fn watch_code(&self) {
        let gone = lock(&self.state).validity.gone(Moment::now());
        if let Some(gone) = gone {
            info!(?gone, "pairing code no longer valid");
            self.tell(HostEvent::CodeGone(gone));
        }
    }

    fn receive(&self, stream: Arc<TcpStream>) {
        let mut state = lock(&self.state);
        if state.is_closed {
            return;
        }
        state.guest = Some(stream.clone());
        drop(state);
        if let Err(e) = self.attend(&stream) {
            debug!(code = e.code(), "a connection started no attempt");
        }
        lock(&self.state).guest = None;
    }

    /// The error is that of a connection that started no attempt.
    fn attend(&self, stream: &Arc<TcpStream>) -> Result<(), NetError> {
        // macOS gives it the listener's non-blocking mode.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        let limits = &self.limits;
        let start = proof::hear_start(stream, limits.first_message)?;
        // Counted before anything is answered, so that no attempt is free.
        if !lock(&self.state).validity.start(Moment::now()) {
            return proof::decline(stream, limits.farewell);
        }
        let proven = proof::check(stream, &self.this_mac, &self.code, &start, limits.attempt);
        let proven = match proven {
            Ok(proven) => proven,
            Err(why) => {
                let tries_left = self.tries_left();
                info!(code = why.code(), tries_left, "pairing attempt failed");
                self.tell(HostEvent::AttemptFailed { why, tries_left });
                return Ok(());
            }
        };
        lock(&self.state).validity.spend();
        info!("pairing code proved");
        let pairing = proven.meet(&self.this_mac).and_then(|(other_mac, noise)| {
            let decision = Decision::of_host(stream.clone(), noise, limits)?;
            Ok(HostPairing {
                other_mac,
                decision: Arc::new(decision),
            })
        });
        self.tell(match pairing {
            Ok(pairing) => HostEvent::Proved(pairing),
            Err(why) => {
                info!(code = why.code(), "pairing ended");
                HostEvent::Ended(why)
            }
        });
        Ok(())
    }

    fn tries_left(&self) -> u8 {
        lock(&self.state).validity.tries_left()
    }

    /// Whoever was being served is done with: closing the host no longer touches a pairing that its
    /// caller may take at once.
    fn tell(&self, event: HostEvent) {
        let mut state = lock(&self.state);
        state.guest = None;
        if !state.is_closed {
            state.events.push_back(event);
            self.changed.notify_all();
        }
    }
}

/// The Mac that proved the code, waiting for its person and this one's. Nothing counts yet.
/// Dropping it, and what [`next`](Self::next) gave, ends it.
pub struct HostPairing {
    other_mac: OtherMac,
    decision: Arc<Decision>,
}

impl HostPairing {
    pub fn other_mac(&self) -> &OtherMac {
        &self.other_mac
    }

    /// Whether the joiner has confirmed, or `None` after `wait`. It is given once; the error is
    /// the end, at any moment. Once accepted, the connection ends too, and that is no failure: only
    /// what [`accept`](Confirmed::accept) gave counts.
    pub fn next(&self, wait: Duration) -> Result<Option<Confirmed>, PairingError> {
        let has_confirmed = self.decision.confirmation(wait)?;
        Ok(has_confirmed.then(|| Confirmed(self.decision.clone())))
    }

    /// The reason is the caller's, or [`CANCELLED`](crate::CANCELLED). Returns once the other Mac
    /// has it, or shortly after.
    pub fn refuse(self, reason: u8) {
        self.decision.refuse(reason);
    }

    /// Used while [`accept`](Confirmed::accept) sends its word, it may leave this Mac paired
    /// alone: `accept` gives no error, and the joiner gets [`PairingError::NoAnswer`].
    pub fn closer(&self) -> Closer {
        self.decision.closer()
    }
}

/// The joiner has confirmed, and waits for the answer for [`Limits::answer`] at most.
pub struct Confirmed(Arc<Decision>);

impl Confirmed {
    /// Pairs the two Macs. Save the other one first, and undo it if this fails, as it does with
    /// [`NetError::TimedOut`] once [`Limits::answer`] has passed since the confirmation came. When it works, the
    /// joiner may still have missed the answer: then only this Mac counts them as paired, which
    /// nothing can rule out.
    pub fn accept(self) -> Result<(), PairingError> {
        self.0.accept()
    }

    pub fn refuse(self, reason: u8) {
        self.0.refuse(reason);
    }
}

impl fmt::Debug for PairingHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingHost { .. }")
    }
}

impl fmt::Debug for HostPairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HostPairing { .. }")
    }
}

impl fmt::Debug for Confirmed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Confirmed { .. }")
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read, Write};

    use super::*;
    use crate::{Joiner, StaticKey};

    const SOON: Duration = Duration::from_secs(60);

    fn mac(id: u8) -> ThisMac {
        ThisMac {
            key: StaticKey::generate().unwrap(),
            device_id: [id; 16],
            card: vec![],
        }
    }

    fn with_code(code: &Code) -> PairingHost {
        let anywhere = "127.0.0.1:0".parse().unwrap();
        let (door, limits) = (Door::Open, Limits::default());
        PairingHost::with_code(door, anywhere, &mac(1), limits, code.clone()).unwrap()
    }

    /// Only here can two hosts have the same code.
    #[test]
    fn a_whole_pairing_replayed_to_another_host_with_its_code_pairs_nobody() {
        let code = Code::parse("123456").unwrap();
        let host = with_code(&code);
        let entry = TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, inside) = (entry.local_addr().unwrap(), host.local_address());
        let recording = thread::spawn(move || {
            let mut joiner = entry.accept().unwrap().0;
            let mut to_host = TcpStream::connect(inside).unwrap();
            let mut back = (to_host.try_clone().unwrap(), joiner.try_clone().unwrap());
            thread::spawn(move || {
                let _ = io::copy(&mut back.0, &mut back.1);
                let _ = back.1.shutdown(Shutdown::Write);
            });
            let (mut said, mut some) = (Vec::new(), [0; 256]);
            while let Ok(len @ 1..) = joiner.read(&mut some) {
                said.extend(&some[..len]);
                if to_host.write_all(&some[..len]).is_err() {
                    break;
                }
            }
            let _ = to_host.shutdown(Shutdown::Write);
            said
        });
        let joining = thread::spawn(move || {
            let mut joiner = Joiner::new(&mac(2), Limits::default()).unwrap();
            joiner.next(address, &code).unwrap().confirm().unwrap();
            code
        });
        let Ok(Some(HostEvent::Proved(pairing))) = host.next(SOON) else {
            panic!("not proved");
        };
        pairing.next(SOON).unwrap().unwrap().accept().unwrap();
        let code = joining.join().unwrap();
        let said = recording.join().unwrap();
        assert!(said.len() > 36 + 51 + 60, "{} bytes", said.len());

        let twin = with_code(&code);
        let mut again = TcpStream::connect(twin.local_address()).unwrap();
        again.write_all(&said).unwrap();
        match twin.next(SOON).unwrap() {
            Some(HostEvent::AttemptFailed { why, tries_left }) => {
                assert_eq!((why, tries_left), (PairingError::WrongCode, 2));
            }
            other => panic!("{other:?}"),
        }
    }

    /// Otherwise closing the host just then would cut the pairing its caller has just taken.
    #[test]
    fn whoever_is_told_of_has_already_left_the_host() {
        let host = with_code(&Code::random().unwrap());
        // Connected elsewhere, or the host would really serve it meanwhile.
        let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
        let guest = TcpStream::connect(elsewhere.local_addr().unwrap()).unwrap();
        lock(&host.shared.state).guest = Some(Arc::new(guest));
        host.shared.tell(HostEvent::Ended(PairingError::SameDevice));
        assert!(lock(&host.shared.state).guest.is_none());
    }
}
