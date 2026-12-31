//! The connection between the two Macs of a household (ADR-0004): one listens, the other dials,
//! and once each trusts the other's key they exchange frames of opaque bytes, encrypted. Two that
//! don't know each other are paired first, by a code that a person types.
//!
//! Ordinary threads and blocking calls. Everything that comes from the network is untrusted: a
//! length is checked before its bytes are read, everything has a deadline ([`Limits`]), and a
//! violation ends the connection, never the process. Logs and `Debug` texts hold no key, no
//! code, no payload and no address.
//!
//! # Pairing
//! The first Mac starts a [`PairingHost`] and shows its [`Code`]; on the new one, a [`Joiner`]
//! dials it with what the person typed. With the right code each gets the other's key, device id
//! and card, and nothing counts yet: the joiner confirms, then the host accepts. Each saves the
//! other first, and undoes it if its last call fails. If the host's last word is lost, the host
//! alone counts them as paired and the joiner gets [`PairingError::NoAnswer`]: nothing can rule
//! that out, since whoever speaks last never knows whether it was heard. A crash between saving and
//! the last call also leaves a Mac saved on one side only, and unpairing it there is the way out.
//! Undoing a save doesn't cut a session that the other Mac opened meanwhile: see Unpairing.
//!
//! The attempts are counted by the [`PairingHost`] and by the [`Joiner`], so making new ones gives
//! more of them: a new host has a new code, but a new joiner may be given the old one. Keep a single
//! joiner while its person is trying, and [`reopen`](Joiner::reopen) it if they cancel.
//!
//! The card's content is encrypted and its length is not. If that says something, fill the card up
//! to a fixed size.
//!
//! # Finding
//! A [`Discovery`] announces a Mac, only while told to, and finds the others. All it gives is a hint
//! that anyone on the network could have made up: dial it, and let the code or the key decide.
//! macOS may keep an unsigned app, or one not allowed on the local network, from sending or
//! hearing: [`Network::Blocked`] tells only that nothing goes out.
//!
//! # Frozen
//! Two versions can only tell each other apart while both speak the same handshake. So these
//! never change, whatever [`TRANSPORT_VERSION`] says: the prologue, the 3-byte record header, the
//! three Noise XX messages with the version as payload of the second and third, and the verdict.
//! In pairing: the names given to SPAKE2 and Noise, the first four messages, the fifth's encryption
//! and size limit, and the version at the start of what each Mac says in those two. The rest may
//! change with the version. In finding: the service's name, the four records, and the keys `code`
//! and `name`; a later version may add keys, which this one ignores.
//!
//! # Unpairing
//! Trust is asked once, in the handshake. To cut a session already open, keep its [`Closer`]. A
//! key revoked between the handshake and keeping the closer would be missed: keep it first, then
//! ask again before the first frame.

mod calls;
mod closer;
mod code;
mod decision;
mod dialer;
#[doc(hidden)] // Its interfaces and port are for the tests; the rest is re-exported here.
pub mod discovery;
mod door;
mod error;
mod handshake;
mod host;
mod joiner;
mod key;
mod limits;
mod listener;
mod pairing;
mod proof;
mod session;
mod talk;
mod timed;
#[doc(hidden)] // For the tests that fuzz it, not for callers.
pub mod wire;
mod words;

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub use closer::Closer;
pub use code::Code;
pub use dialer::Dialer;
pub use discovery::{
    Announcement, Announcing, CodeMark, Discovery, FoundMac, MacId, Nearby, Network, ReadableName,
    Searching, ShownCode,
};
pub use error::NetError;
pub use host::{Confirmed, Gone, HostEvent, HostPairing, PairingHost};
pub use joiner::{Joiner, JoinerPairing, Refuser, Tries};
pub use key::{PublicKey, StaticKey};
pub use limits::Limits;
pub use listener::Listener;
pub use pairing::{CANCELLED, MAX_CARD, OtherMac, PairingError, ThisMac};
pub use session::{Receiver, Sender, Session};
pub use talk::{End, Talk};
pub use wire::Frame;
pub use words::{Farewell, JoinWord, Stop};

/// Two Macs talk only when theirs are equal; there is nothing to negotiate.
pub const TRANSPORT_VERSION: u16 = 1;

/// Whether this key is paired and not revoked: one key at most, and never this Mac's own. Unknown
/// and revoked get the same refusal.
///
/// Its time counts as the handshake's, so it must answer promptly. Closing doesn't interrupt it:
/// a closed listener may still be asking, and [`Dialer::next`] returns only once it has answered.
/// So don't wait for that call to return while holding a lock that the answer needs.
pub type Trust = Arc<dyn Fn(&PublicKey) -> bool + Send + Sync>;

/// Nothing here leaves a lock's contents half changed, so a panic elsewhere doesn't spoil them.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits on `changed` while `is_waiting` holds, but no longer than `most`.
fn wait_while<'a, T>(
    changed: &Condvar,
    shared: &'a Mutex<T>,
    most: Duration,
    is_waiting: impl FnMut(&mut T) -> bool,
) -> MutexGuard<'a, T> {
    let waited = changed.wait_timeout_while(lock(shared), most, is_waiting);
    waited.unwrap_or_else(PoisonError::into_inner).0
}
