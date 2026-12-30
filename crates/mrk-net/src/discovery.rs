//! How the two Macs of a household find each other on the home network: Bonjour, or multicast DNS,
//! reduced to what they need (docs/05). Whatever is heard is a hint: anyone on the network can say
//! anything, so only the pairing code or the paired key decides who a Mac is.
//!
//! A [`Discovery`] says nothing by itself. While [`Announcing`] it can be found; while
//! [`Searching`] it asks, and [`Discovery::next`] tells what it finds.

mod found;
mod interfaces;
mod link;
mod name;
mod packet;
mod worker;

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

pub(crate) use interfaces::home_interfaces;
pub use interfaces::{Interface, Interfaces, choose};
pub use name::ReadableName;

use crate::code::Moment;
use crate::{Limits, NetError, PairingHost, lock, wait_while};
use packet::Said;
use worker::Worker;

/// Of multicast DNS.
const PORT: u16 = 5_353;
/// The goodbyes and the thread's last turn fit in it.
const CLOSING: Duration = Duration::from_secs(1);

/// A Mac's name for the others: random, and new each time the app opens.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacId([u8; 16]);

impl MacId {
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// Changes with each code shown. Random: it says nothing of the code.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CodeMark([u8; 4]);

#[derive(Clone, PartialEq, Eq)]
pub struct ShownCode {
    pub name: ReadableName,
    pub mark: CodeMark,
}

#[derive(Clone, PartialEq, Eq)]
pub struct FoundMac {
    pub id: MacId,
    /// Where to dial, the first heard first; there is always one. Any of them, the first too, may
    /// be a stranger's that copied `id`. Each one tried with a code spends one of its proofs.
    pub addresses: Vec<SocketAddr>,
    /// What the first address said: a stranger's name and mark, if it was one. `None` for a Mac
    /// that is paired already, with whomever.
    pub code: Option<ShownCode>,
}

/// Whether this Mac can use the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Not known yet.
    Unknown,
    Working,
    /// There is one, but it takes nothing: macOS hasn't allowed it, or a VPN prevents it.
    Blocked,
    /// No Wi-Fi or cable of a private network.
    NoNetwork,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Nearby {
    /// In the order found. Always empty unless searching.
    pub macs: Vec<FoundMac>,
    pub network: Network,
}

impl Nearby {
    const NOTHING: Self = Self {
        macs: Vec::new(),
        network: Network::Unknown,
    };
}

/// What to say of this Mac.
#[derive(Clone)]
pub struct Announcement {
    port: u16,
    /// With the moment its code was made.
    name: Option<(ReadableName, Moment)>,
}

impl Announcement {
    /// `port` is where its [`Listener`](crate::Listener) listens.
    pub fn paired(port: u16) -> Self {
        Self { port, name: None }
    }

    /// While `host` shows its code. Everybody on the network can read the name, so it ends by
    /// itself [`Limits::code_life`] after the code was made, however late or often it is announced:
    /// give the host and the [`Discovery`] the same one. The time asleep counts, except that a
    /// clock set back may add as much as it was set back. Stop once the code is used: nothing here
    /// knows it. Announce again for each new code, so that the others can tell.
    pub fn showing_code(host: &PairingHost, name: ReadableName) -> Self {
        Self {
            port: host.local_address().port(),
            name: Some((name, host.made())),
        }
    }
}

/// Announces this Mac and searches for others, on every home network it is in. Follows the network
/// as it changes, and goes on trying when it fails. It has a thread while it does either.
pub struct Discovery {
    id: MacId,
    shared: Arc<Shared>,
}

struct Shared {
    port: u16,
    interfaces: Interfaces,
    limits: Limits,
    state: Mutex<State>,
    /// What to do changed.
    ordered: Condvar,
    /// What is known changed, or the thread ended.
    told: Condvar,
}

struct State {
    announcing: Option<Order>,
    searching: Option<Ticket>,
    last_ticket: Ticket,
    is_closed: bool,
    has_thread: bool,
    nearby: Nearby,
    /// What the caller knows.
    given: Option<Nearby>,
}

/// To announce.
#[derive(Clone)]
struct Order {
    ticket: Ticket,
    said: Said,
    made: Moment,
}

/// Which call of `announce` or `search` it is: a guard ends its own and no later one.
type Ticket = u64;

impl State {
    fn is_idle(&self) -> bool {
        self.announcing.is_none() && self.searching.is_none()
    }

    fn ticket(&mut self) -> Ticket {
        self.last_ticket += 1;
        self.last_ticket
    }
}

impl Discovery {
    /// Keep one while the app is open: the others know this Mac by a name that is new in each.
    pub fn new(limits: Limits) -> Result<Self, NetError> {
        Self::on(PORT, home_interfaces(), limits)
    }

    /// For the tests: another port, and the interfaces that `interfaces` gives, unchecked.
    #[doc(hidden)]
    pub fn on(port: u16, interfaces: Interfaces, limits: Limits) -> Result<Self, NetError> {
        let state = State {
            announcing: None,
            searching: None,
            last_ticket: 0,
            is_closed: false,
            has_thread: false,
            nearby: Nearby::NOTHING,
            given: Some(Nearby::NOTHING),
        };
        let shared = Shared {
            port,
            interfaces,
            limits,
            state: Mutex::new(state),
            ordered: Condvar::new(),
            told: Condvar::new(),
        };
        Ok(Self {
            id: MacId(random()?),
            shared: Arc::new(shared),
        })
    }

    /// Says it until what this gives is dropped, or the name has had its time, and then says
    /// goodbye, with no name. Another call replaces it.
    pub fn announce(&self, announcement: Announcement) -> Result<Announcing, NetError> {
        let mark = CodeMark(random()?);
        let (name, made) = announcement.name.unzip();
        let code = name.map(|name| ShownCode { name, mark });
        let made = made.unwrap_or_else(Moment::now);
        let (id, port) = (self.id, announcement.port);
        let ticket = self.order(|state, ticket| {
            let said = Said { id, port, code };
            state.announcing = Some(Order { ticket, said, made });
        })?;
        let shared = self.shared.clone();
        Ok(Announcing { ticket, shared })
    }

    /// Searches until what this gives is dropped, and then forgets what it found. Another call
    /// replaces it and begins again. [`next`](Self::next) then gives at once what is known.
    pub fn search(&self) -> Result<Searching, NetError> {
        let ticket = self.order(|state, ticket| {
            state.searching = Some(ticket);
            state.nearby.macs.clear();
            state.given = None;
        })?;
        self.shared.told.notify_all();
        let shared = self.shared.clone();
        Ok(Searching { ticket, shared })
    }

    fn order(&self, order: impl FnOnce(&mut State, Ticket)) -> Result<Ticket, NetError> {
        let mut state = lock(&self.shared.state);
        if state.is_closed {
            return Err(NetError::Closed);
        }
        if !state.has_thread {
            // It waits for this lock before it looks at anything.
            let mut worker = Worker::new(self.id, self.shared.clone());
            let started = thread::Builder::new().spawn(move || worker.run());
            started.map_err(NetError::no_thread)?;
            state.has_thread = true;
        }
        let ticket = state.ticket();
        order(&mut state, ticket);
        self.shared.ordered.notify_all();
        Ok(ticket)
    }

    /// What is known now, once it isn't what the last call gave, or `None` if `wait` ends first.
    /// Changes come four times a second at most; what changed meanwhile comes together. After
    /// closing, [`NetError::Closed`]. For one caller: two would share the changes out.
    pub fn next(&self, wait: Duration) -> Result<Option<Nearby>, NetError> {
        let shared = &self.shared;
        let is_same =
            |state: &mut State| !state.is_closed && state.given.as_ref() == Some(&state.nearby);
        let mut state = wait_while(&shared.told, &shared.state, wait, is_same);
        if state.is_closed {
            return Err(NetError::Closed);
        }
        if state.given.as_ref() == Some(&state.nearby) {
            return Ok(None);
        }
        let nearby = state.nearby.clone();
        state.given = Some(nearby.clone());
        Ok(Some(nearby))
    }

    /// Says goodbye and ends everything, for good. Waits for that, a second at most.
    pub fn close(&self) {
        let shared = &self.shared;
        let mut state = lock(&shared.state);
        state.is_closed = true;
        state.announcing = None;
        state.searching = None;
        drop(state);
        shared.ordered.notify_all();
        shared.told.notify_all();
        drop(wait_while(&shared.told, &shared.state, CLOSING, |state| {
            state.has_thread
        }));
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.close();
    }
}

/// This Mac can be found. Ends when dropped, or by itself if it shows a code.
#[must_use = "dropping it ends the announcement"]
pub struct Announcing {
    ticket: Ticket,
    shared: Arc<Shared>,
}

impl Drop for Announcing {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        if state
            .announcing
            .as_ref()
            .is_some_and(|order| order.ticket == self.ticket)
        {
            state.announcing = None;
            self.shared.ordered.notify_all();
        }
    }
}

/// This Mac looks for others. Ends when dropped.
#[must_use = "dropping it ends the search"]
pub struct Searching {
    ticket: Ticket,
    shared: Arc<Shared>,
}

impl Drop for Searching {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        if state.searching == Some(self.ticket) {
            state.searching = None;
            state.nearby.macs.clear();
            self.shared.ordered.notify_all();
            self.shared.told.notify_all();
        }
    }
}

fn random<const N: usize>() -> Result<[u8; N], NetError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| NetError::Io(std::io::ErrorKind::Other))?;
    Ok(bytes)
}

/// Names, addresses and random names say who is at home.
macro_rules! hides {
    ($($name:ident),*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), " { .. }"))
            }
        }
    )*};
}
hides!(
    MacId,
    CodeMark,
    ReadableName,
    ShownCode,
    FoundMac,
    Nearby,
    Announcement,
    Announcing
);
hides!(Searching, Discovery, Interface);

/// On loopback only, on the port 8228.
#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn soon(is_so: impl Fn() -> bool) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(15), "never happened");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn there_is_a_thread_only_while_it_does_something() {
        let there = || vec![link::tests::link(std::net::Ipv4Addr::LOCALHOST).interface];
        let mac = Discovery::on(8_228, Arc::new(there), Limits::default()).unwrap();
        let shared = Arc::downgrade(&mac.shared);
        // This Mac, and the thread, when there is one.
        let holders = || shared.strong_count();
        assert_eq!(holders(), 1);
        for _ in 0..2 {
            let announcing = mac.announce(Announcement::paired(40_000)).unwrap();
            let searching = mac.search().unwrap();
            assert_eq!(holders(), 4);
            drop(announcing);
            thread::sleep(Duration::from_millis(500));
            assert_eq!(holders(), 3, "it still searches");
            drop(searching);
            soon(|| holders() == 1);
        }
        // Dropped with a guard alive.
        let searching = mac.search().unwrap();
        drop(mac);
        soon(|| holders() == 1);
        drop(searching);
        assert_eq!(holders(), 0);
    }
}
