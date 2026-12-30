//! The thread of one window: it waits for the network, the key store and the two people, and
//! saves the other Mac before saying that they are paired.

use std::net::SocketAddr;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use mrk_net::{
    Announcement, CANCELLED, Code, Discovery, Gone, HostEvent, HostPairing, Joiner, JoinerPairing,
    MAX_CARD, NetError, OtherMac, PairingError, PairingHost, PublicKey, ReadableName, StaticKey,
    ThisMac,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::window::{Press, Search, Step, Window};
use super::{FALLBACK_NAME, KeyState, Shared, lock};
use crate::ErrorCode;
use crate::api::{CodeGoneWhy, LastTry, PairingEnd};
use crate::key_store::{KeyStoreError, StoredKey};
use crate::peers::Before;

/// Between looks at what its person did.
const LOOK: Duration = Duration::from_millis(100);
/// For all the addresses of one press.
const PRESS: Duration = Duration::from_secs(10);
/// The reason on the wire when this Mac couldn't save. [`CANCELLED`] is 0; C2's start at 2.
const NOT_SAVED: u8 = 1;

/// Which of the two Macs this one is.
#[derive(Debug, Clone, Copy)]
pub(super) enum Role {
    ShowsCode,
    TypesCode,
}

/// What each Mac tells the other: its computer's name alone.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Card {
    computer_name: String,
}

pub(super) struct Run<'a> {
    pub shared: &'a Arc<Shared>,
    pub ticket: u64,
}

impl Run<'_> {
    pub fn pair(&self, role: Role) {
        if self.is_cancelled() {
            return self.end_before_it_begins(PairingEnd::Cancelled);
        }
        // The window before may have left one that it couldn't take back.
        if self.shared.peers.known().peer.is_some() {
            return self.end_before_it_begins(PairingEnd::Failed);
        }
        tracing::info!(?role, "pairing begun");
        lock(&self.shared.state).key = KeyState::None;
        let this = match self.new_identity() {
            Ok(this) => this,
            Err(why) => return self.end_before_it_begins(why),
        };
        let paired = self.discovery().and_then(|discovery| match role {
            Role::ShowsCode => self.show_code(discovery, &this),
            Role::TypesCode => self.type_code(discovery, &this),
        });
        match paired {
            Ok(name) if self.is_still_saved(&this) => {
                tracing::info!("paired");
                self.shared.hold_key(this.key);
                self.step(Step::Paired { name });
            }
            // A restore or an unpairing has ended it since it was saved.
            Ok(_) => {
                self.end(PairingEnd::Failed);
                self.shared.delete_key();
            }
            Err(why) => {
                self.end(why);
                self.shared.delete_key();
            }
        }
    }

    /// The window before may have left a key that it couldn't delete, and stopped trying because
    /// this one was waiting. If it paired, the key is in use.
    fn end_before_it_begins(&self, why: PairingEnd) {
        self.end(why);
        let is_in_use = matches!(lock(&self.shared.state).key, KeyState::Held(_));
        if !is_in_use {
            self.shared.delete_key();
        }
    }

    fn is_still_saved(&self, this: &ThisMac) -> bool {
        let known = self.shared.peers.known();
        known.peer.is_some() && known.key == Some(this.key.public())
    }

    fn end(&self, why: PairingEnd) {
        tracing::info!(?why, "pairing ended");
        self.step(Step::Ended(why));
    }

    /// Changes the window, unless another has taken its place.
    fn with<T>(&self, change: impl FnOnce(&mut Window) -> T) -> Option<T> {
        let mut state = lock(&self.shared.state);
        let window = state.window.as_mut();
        window.filter(|w| w.ticket == self.ticket).map(change)
    }

    fn step(&self, step: Step) {
        // What it replaces is dropped without the lock.
        drop(self.with(|window| std::mem::replace(&mut window.step, step)));
    }

    fn is_cancelled(&self) -> bool {
        self.with(|window| window.is_cancelled).unwrap_or(true)
    }

    fn check(&self) -> Result<(), PairingEnd> {
        if self.is_cancelled() {
            return Err(PairingEnd::Cancelled);
        }
        Ok(())
    }

    fn discovery(&self) -> Result<&Discovery, PairingEnd> {
        self.shared.discovery.as_ref().map_err(|e| net_end(*e))
    }

    /// A new key for each window, kept before anybody can see or type a code. The old entry is
    /// deleted, not replaced: macOS may let this build delete what an earlier one left, and not
    /// change it (X-803).
    fn new_identity(&self) -> Result<ThisMac, PairingEnd> {
        let device = Uuid::parse_str(&self.shared.peers.known().device);
        let device = *device.map_err(|_| PairingEnd::Failed)?.as_bytes();
        let key = StaticKey::generate().map_err(net_end)?;
        let keys = &self.shared.machine.keys;
        let entry = StoredKey::new(&key, device);
        let kept = keys.delete().and_then(|()| keys.save(&entry));
        kept.map_err(|e| {
            tracing::warn!(reason = %e, "the new key was not kept");
            match e {
                KeyStoreError::NoChip => PairingEnd::NoChip,
                KeyStoreError::Refused | KeyStoreError::Unavailable => PairingEnd::KeyRefused,
            }
        })?;
        let card = Card {
            computer_name: self.shared.name.as_str().to_owned(),
        };
        let mut card = serde_json::to_vec(&card).map_err(|_| PairingEnd::Failed)?;
        // All the same length, so that it says nothing of what is in them.
        card.resize(MAX_CARD, b' ');
        Ok(ThisMac {
            key,
            device_id: device,
            card,
        })
    }

    // ---- The first Mac ----

    fn show_code(&self, discovery: &Discovery, this: &ThisMac) -> Result<String, PairingEnd> {
        let pairing = self.wait_for_code(discovery, this)?;
        let confirmed = loop {
            if self.is_cancelled() {
                pairing.refuse(CANCELLED);
                return Err(PairingEnd::Cancelled);
            }
            if let Some(confirmed) = pairing.next(LOOK).map_err(end_of)? {
                break confirmed;
            }
        };
        let name = name_in(pairing.other_mac());
        let before = match self.save(this, pairing.other_mac(), &name) {
            Ok(before) => before,
            Err(why) => {
                confirmed.refuse(NOT_SAVED);
                return Err(why);
            }
        };
        // Saving may have waited for the app.
        if self.is_cancelled() {
            confirmed.refuse(CANCELLED);
            return Err(self.undo(&before, PairingEnd::Cancelled));
        }
        let accepted = confirmed.accept();
        accepted.map_err(|e| self.undo(&before, end_of(e)))?;
        Ok(name)
    }

    /// Shows a code until a Mac proves it.
    fn wait_for_code(
        &self,
        discovery: &Discovery,
        this: &ThisMac,
    ) -> Result<HostPairing, PairingEnd> {
        self.check()?;
        let network = &self.shared.network;
        let address = SocketAddr::from((network.address, 0));
        let host = PairingHost::start(address, this, network.limits.clone());
        let host = Arc::new(host.map_err(end_of)?);
        let announcement = Announcement::showing_code(&host, self.shared.name.clone());
        let announcing = discovery.announce(announcement).map_err(net_end)?;
        self.step(Step::Showing {
            host: host.clone(),
            has_failed_try: false,
        });
        let pairing = loop {
            self.check()?;
            if let Some(nearby) = discovery.next(Duration::ZERO).map_err(net_end)? {
                lock(&self.shared.state).network = nearby.network;
            }
            match host.next(LOOK).map_err(end_of)? {
                None => {}
                Some(HostEvent::AttemptFailed { .. }) => {
                    self.with(|window| {
                        if let Step::Showing { has_failed_try, .. } = &mut window.step {
                            *has_failed_try = true;
                        }
                    });
                }
                Some(HostEvent::CodeGone(gone)) => {
                    drop(announcing);
                    self.step(Step::CodeGone(match gone {
                        Gone::Expired => CodeGoneWhy::Expired,
                        Gone::UsedUp => CodeGoneWhy::UsedUp,
                    }));
                    return Err(self.say_code_is_gone(&host));
                }
                Some(HostEvent::Ended(why)) => return Err(end_of(why)),
                Some(HostEvent::Proved(pairing)) => break pairing,
            }
        };
        drop(announcing);
        self.step(Step::WaitingForOther);
        drop(host);
        Ok(pairing)
    }

    /// Until the window is closed: whoever types the code meanwhile is told that it is gone.
    fn say_code_is_gone(&self, host: &PairingHost) -> PairingEnd {
        while !self.is_cancelled() {
            if let Err(e) = host.next(LOOK) {
                return end_of(e);
            }
        }
        PairingEnd::Cancelled
    }

    // ---- The new Mac ----

    fn type_code(&self, discovery: &Discovery, this: &ThisMac) -> Result<String, PairingEnd> {
        self.check()?;
        let limits = self.shared.network.limits.clone();
        let joiner = Joiner::counting_in(&self.shared.tries, this, limits);
        let mut joiner = joiner.map_err(end_of)?;
        let pairing = self.search_and_try(discovery, &mut joiner)?;
        while self.with(|w| matches!(w.step, Step::Confirm { .. })) == Some(true) {
            if self.is_cancelled() {
                break;
            }
            pairing.check(LOOK).map_err(end_of)?;
        }
        if self.is_cancelled() {
            pairing.refuse(CANCELLED);
            return Err(PairingEnd::Cancelled);
        }
        let name = name_in(pairing.other_mac());
        let before = match self.save(this, pairing.other_mac(), &name) {
            Ok(before) => before,
            Err(why) => {
                pairing.refuse(NOT_SAVED);
                return Err(why);
            }
        };
        self.confirm(pairing)
            .map_err(|why| self.undo(&before, why))?;
        Ok(name)
    }

    /// Tells the other Mac, and waits for what it decides.
    fn confirm(&self, pairing: JoinerPairing) -> Result<(), PairingEnd> {
        // From here on, cancelling refuses it; what was cancelled before is seen now.
        let refuser = pairing.refuser();
        let is_cancelled = self.with(|window| {
            window.step = Step::Confirming(Some(refuser));
            window.is_cancelled
        });
        if is_cancelled != Some(false) {
            pairing.refuse(CANCELLED);
            return Err(PairingEnd::Cancelled);
        }
        match pairing.confirm() {
            Ok(_) => Ok(()),
            Err(_) if self.is_cancelled() => Err(PairingEnd::Cancelled),
            Err(e) => Err(end_of(e)),
        }
    }

    /// Lists the Macs that show a code, and tries what is typed until one proves it.
    fn search_and_try(
        &self,
        discovery: &Discovery,
        joiner: &mut Joiner,
    ) -> Result<JoinerPairing, PairingEnd> {
        let _searching = discovery.search().map_err(net_end)?;
        self.step(Step::Searching(Search::new(joiner.closer())));
        loop {
            self.check()?;
            if let Some(nearby) = discovery.next(LOOK).map_err(net_end)? {
                lock(&self.shared.state).network = nearby.network;
                self.search(|search| search.hear(&nearby));
            }
            let Some(press) = self.search(Search::take_press).flatten() else {
                continue;
            };
            match try_code(joiner, &press) {
                Ok(pairing) if self.is_proved(&pairing) => return Ok(pairing),
                Ok(pairing) => {
                    pairing.refuse(CANCELLED);
                    self.failed(joiner, &press, LastTry::ConnectionLost, None);
                }
                Err(NoPairing::Failed { why, spent_at }) => {
                    self.failed(joiner, &press, why, spent_at);
                }
                Err(NoPairing::Ended(why)) => return Err(why),
            }
        }
    }

    fn search<T>(&self, change: impl FnOnce(&mut Search) -> T) -> Option<T> {
        self.with(|window| match &mut window.step {
            Step::Searching(search) => Some(change(search)),
            _ => None,
        })
        .flatten()
    }

    /// Goes on to the confirmation, unless its person has just given the code up.
    fn is_proved(&self, pairing: &JoinerPairing) -> bool {
        let name = name_in(pairing.other_mac());
        let is_proved = self.with(|window| {
            if window.is_cancelled
                || matches!(&window.step, Step::Searching(search) if search.is_given_up())
            {
                return false;
            }
            window.step = Step::Confirm { name };
            true
        });
        is_proved == Some(true)
    }

    fn failed(
        &self,
        joiner: &mut Joiner,
        press: &Press,
        why: LastTry,
        spent_at: Option<SocketAddr>,
    ) {
        self.search(|search| {
            joiner.reopen();
            search.failed(press.mac, why, spent_at, joiner.closer());
        });
    }

    // ---- What is saved ----

    fn save(&self, this: &ThisMac, other: &OtherMac, name: &str) -> Result<Before, PairingEnd> {
        let device = Uuid::from_bytes(this.device_id).to_string();
        let key: PublicKey = this.key.public();
        let saved = self
            .shared
            .with_app(|app| app.save_peer(&device, &key, other, name));
        saved.map_err(|e| {
            tracing::warn!(code = ?e.code, "the other Mac was not saved");
            match e.code {
                // More space on the disk wouldn't help: see [`crate::App::save_peer`].
                ErrorCode::Conflict => PairingEnd::Failed,
                _ => PairingEnd::NotSavedHere,
            }
        })
    }

    /// Takes back what was saved, and gives `why` it ended. If it can't, the other Mac stays listed,
    /// and nothing connects to it: this Mac's key is deleted all the same (N-805).
    fn undo(&self, before: &Before, why: PairingEnd) -> PairingEnd {
        if let Err(e) = self.shared.with_app(|app| app.undo_peer(before)) {
            tracing::error!(code = ?e.code, "the other Mac could not be taken back");
            lock(&self.shared.state).key = KeyState::Missing;
        }
        why
    }
}

enum NoPairing {
    Failed {
        why: LastTry,
        /// Whose proof it cost, if any.
        spent_at: Option<SocketAddr>,
    },
    /// The code was right, and these two can't be paired.
    Ended(PairingEnd),
}

/// Tries each address until one has cost a proof of the code: a stranger's costs one, not all.
fn try_code(joiner: &mut Joiner, press: &Press) -> Result<JoinerPairing, NoPairing> {
    let closer = joiner.closer();
    let (done, waiting) = mpsc::channel::<()>();
    let watching = thread::Builder::new().spawn(move || {
        if waiting.recv_timeout(PRESS) == Err(mpsc::RecvTimeoutError::Timeout) {
            closer.close();
        }
    });
    if watching.is_err() {
        return Err(NoPairing::Ended(PairingEnd::Failed));
    }
    let tried = try_addresses(joiner, &press.code, &press.addresses);
    drop(done);
    tried
}

fn try_addresses(
    joiner: &mut Joiner,
    code: &Code,
    addresses: &[SocketAddr],
) -> Result<JoinerPairing, NoPairing> {
    let mut why = LastTry::ConnectionLost;
    for address in addresses {
        let before = joiner.tries_left(code);
        let error = match joiner.next(*address, code) {
            Ok(pairing) => return Ok(pairing),
            Err(e) => e,
        };
        if matches!(
            error,
            PairingError::SameDevice | PairingError::Net(NetError::UpdateNeeded { .. })
        ) {
            return Err(NoPairing::Ended(end_of(error)));
        }
        let tries_left = joiner.tries_left(code);
        if tries_left < before {
            let why = match error {
                _ if tries_left == 0 => LastTry::CodeGone,
                PairingError::WrongCode => LastTry::WrongCode { tries_left },
                _ => LastTry::ConnectionLost,
            };
            let spent_at = Some(*address);
            return Err(NoPairing::Failed { why, spent_at });
        }
        match error {
            PairingError::CodeGone => why = LastTry::CodeGone,
            PairingError::Net(NetError::Closed) => break,
            _ => {}
        }
    }
    let spent_at = None;
    Err(NoPairing::Failed { why, spent_at })
}

/// The other computer's name, cleaned; whatever its card says, there is one.
fn name_in(other: &OtherMac) -> String {
    let card: Option<Card> = serde_json::from_slice(&other.card).ok();
    let name = card.and_then(|card| ReadableName::new(&card.computer_name));
    name.map_or_else(|| FALLBACK_NAME.to_owned(), |n| n.as_str().to_owned())
}

fn net_end(error: NetError) -> PairingEnd {
    end_of(error.into())
}

fn end_of(error: PairingError) -> PairingEnd {
    match error {
        PairingError::SameDevice => PairingEnd::SameMac,
        PairingError::NoAnswer => PairingEnd::NoAnswer,
        PairingError::Refused { reason: CANCELLED } => PairingEnd::CancelledThere,
        PairingError::Refused { reason: NOT_SAVED } => PairingEnd::NotSavedThere,
        PairingError::Refused { .. } => PairingEnd::Refused,
        PairingError::Net(NetError::UpdateNeeded { this_mac: true }) => PairingEnd::UpdateHere,
        PairingError::Net(NetError::UpdateNeeded { this_mac: false }) => PairingEnd::UpdateThere,
        PairingError::Net(
            NetError::Unreachable | NetError::TimedOut | NetError::Closed | NetError::Disconnected,
        ) => PairingEnd::ConnectionLost,
        PairingError::NotACode
        | PairingError::WrongCode
        | PairingError::CodeGone
        | PairingError::CardTooLarge
        | PairingError::Net(_) => PairingEnd::Failed,
    }
}

#[cfg(test)]
mod tests {
    use mrk_net::{Limits, PairingHost};
    use pretty_assertions::assert_eq;

    use super::*;

    fn mac(n: u8) -> ThisMac {
        ThisMac {
            key: StaticKey::from_bytes([n; 32]).unwrap(),
            device_id: [n; 16],
            card: Vec::new(),
        }
    }

    fn host(n: u8) -> PairingHost {
        let anywhere = SocketAddr::from(([127, 0, 0, 1], 0));
        PairingHost::start(anywhere, &mac(n), Limits::default()).unwrap()
    }

    fn failure(tried: Result<JoinerPairing, NoPairing>) -> (LastTry, Option<SocketAddr>) {
        match tried {
            Err(NoPairing::Failed { why, spent_at }) => (why, spent_at),
            _ => panic!("it didn't fail"),
        }
    }

    /// X-818. Several addresses for one Mac can't be had on loopback through the commands.
    #[test]
    fn a_press_goes_past_addresses_that_cost_nothing_and_stops_at_the_first_that_does() {
        let (stranger, right) = (host(1), host(2));
        let code = right.code().clone();
        assert!(stranger.code().digits() != code.digits()); // One in a million.
        let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let nobody = nobody.local_addr().unwrap();
        let mut joiner = Joiner::new(&mac(3), Limits::default()).unwrap();

        let (false_one, true_one) = (stranger.local_address(), right.local_address());
        let first = try_addresses(&mut joiner, &code, &[nobody, false_one, true_one]);
        let wrong = LastTry::WrongCode { tries_left: 2 };
        assert_eq!(failure(first), (wrong, Some(false_one)));
        let second = try_addresses(&mut joiner, &code, &[nobody, true_one, false_one]);
        assert!(second.is_ok());
        assert_eq!(stranger.tries_left(), 2);
    }

    /// Each may take 10 s by itself.
    #[test]
    fn a_press_ends_within_ten_seconds_whoever_is_silent() {
        let silent = [(); 2].map(|()| std::net::TcpListener::bind("127.0.0.1:0").unwrap());
        let addresses = silent.iter().map(|one| one.local_addr().unwrap()).collect();
        let nearby_id = super::super::window::tests::found().id;
        let press = Press {
            mac: nearby_id,
            code: Code::parse("123456").unwrap(),
            addresses,
        };
        let mut joiner = Joiner::new(&mac(3), Limits::default()).unwrap();
        let since = std::time::Instant::now();
        let (why, _) = failure(try_code(&mut joiner, &press));
        assert_eq!(why, LastTry::ConnectionLost);
        assert!(since.elapsed() < Duration::from_secs(14));
    }

    #[test]
    fn with_nobody_there_a_press_costs_nothing_and_says_so() {
        let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let nobody = nobody.local_addr().unwrap();
        let code = Code::parse("123456").unwrap();
        let mut joiner = Joiner::new(&mac(3), Limits::default()).unwrap();
        let tried = try_addresses(&mut joiner, &code, &[nobody, nobody]);
        assert_eq!(failure(tried), (LastTry::ConnectionLost, None));
        assert_eq!(joiner.tries_left(&code), 3);
    }
}
