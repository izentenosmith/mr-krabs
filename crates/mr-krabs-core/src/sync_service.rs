//! Pairing with the household's other Mac, syncing with it and unpairing (docs/05): beside the app for as long as it
//! is open.
//!
//! Commands start something or read the state, and return; threads do all the waiting. They lock the
//! app for one short transaction, never while they wait for the network, the key store or a person.
//! **Order of the locks:** the app, then the service's state, then what is known of the peers.
//! Nobody asks for the app while holding the state.

mod exchange;
mod health;
mod link;
mod run;
mod talk;
mod window;

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mrk_net::discovery::Interface;
use mrk_net::{Discovery, JoinWord, Limits, NetError, Network, ReadableName, StaticKey, Tries};
use mrk_sync::{PeerId, SyncEngine};
use serde_json::Value;
use uuid::Uuid;

use crate::api::{
    JoinCodeInput, PairedMacDto, PairingDto, SyncProblem, SyncState, SyncStatusDto, TooLargeDto,
};
use crate::commands::{self, Input, from_args, to_value};
use crate::key_store::{KeyStore, StoredKey};
use crate::peers::{Peers, already_paired, conflict};
use crate::support::{command, lock};
use crate::{ApiError, App};
use exchange::Terms;
use health::{Health, Phase};
use link::Link;
use run::{Role, Run};
use window::{Step, Window};

/// For a computer that gives no name, this one or the other.
const FALLBACK_NAME: &str = "Mac";
/// For the goodbyes when closing. A key store that is asking a person isn't waited for.
const CLOSING: Duration = Duration::from_secs(3);
/// Before trying again to delete a key; each wait doubles the one before.
const DELETE_AGAIN: Duration = Duration::from_secs(1);
const DELETE_AT_MOST: Duration = Duration::from_secs(60);

/// A connection where something stopped is closed after this long, to try again.
const RENEW_AFTER: Duration = Duration::from_secs(15 * 60);

/// What each Mac tells the other about joining (C2). Called with no lock held.
pub trait Joining: Send + Sync {
    /// The word there is to say now. Asked until there is one, about once a second.
    fn to_say(&self, peer: &PeerId) -> Option<JoinWord>;
    /// Whether it is stored: only then does the other Mac hear so.
    fn heard(&self, peer: &PeerId, word: JoinWord) -> bool;
    /// The other Mac has stored this one's.
    fn confirmed(&self, peer: &PeerId, word: JoinWord);
}

/// What a shell knows of the Mac it runs on.
pub struct Machine {
    pub keys: Arc<dyn KeyStore>,
    /// As its person reads it in the system's settings.
    pub computer_name: String,
}

/// Where the other Mac is looked for.
pub struct SyncNetwork {
    address: Ipv4Addr,
    /// The port of a search that never leaves this machine; `None` for the home network's.
    loopback_port: Option<u16>,
    limits: Limits,
    renew_after: Duration,
}

impl SyncNetwork {
    pub fn home() -> Self {
        Self {
            address: Ipv4Addr::UNSPECIFIED,
            loopback_port: None,
            limits: Limits::default(),
            renew_after: RENEW_AFTER,
        }
    }

    /// Nothing leaves this machine: for the devserver and the tests.
    pub fn loopback(port: u16) -> Self {
        Self {
            address: Ipv4Addr::LOCALHOST,
            loopback_port: Some(port),
            limits: Limits::default(),
            renew_after: RENEW_AFTER,
        }
    }

    #[doc(hidden)] // For the tests, so as not to wait.
    pub fn with_limits(self, limits: Limits) -> Self {
        Self { limits, ..self }
    }

    #[doc(hidden)] // As above.
    pub fn renewing_after(self, renew_after: Duration) -> Self {
        Self {
            renew_after,
            ..self
        }
    }

    fn discovery(&self) -> Result<Discovery, NetError> {
        let limits = self.limits.clone();
        let Some(port) = self.loopback_port else {
            return Discovery::new(limits);
        };
        let loopback = || {
            vec![Interface {
                name: "lo0".to_owned(),
                address: Ipv4Addr::LOCALHOST,
                mask: Ipv4Addr::new(255, 0, 0, 0),
                is_up: true,
                is_point_to_point: false,
            }]
        };
        Discovery::on(port, Arc::new(loopback), limits)
    }
}

/// Dropping it closes it.
pub struct SyncService(Arc<Shared>);

struct Shared {
    app: Arc<Mutex<App>>,
    peers: Arc<Peers>,
    machine: Machine,
    /// The computer's, as the other Mac will show it.
    name: ReadableName,
    network: SyncNetwork,
    /// `None` in the app: nothing is synced yet.
    engine: Option<Arc<dyn SyncEngine>>,
    joining: Option<Arc<dyn Joining>>,
    /// Held by the one connection that may use the engine.
    serving: Mutex<()>,
    discovery: Result<Discovery, NetError>,
    state: Mutex<State>,
    /// Of the codes typed here, in whichever window.
    tries: Tries,
}

struct State {
    is_closed: bool,
    key: KeyState,
    /// While paired, with the key at hand.
    link: Option<Link>,
    /// Unpairings that aren't saved yet: no link and no new window meanwhile.
    cuts: u32,
    window: Option<Window>,
    last_ticket: u64,
    /// The last heard of.
    network: Network,
    /// The last thread that uses the key store. Each waits for the one before, so that none deletes
    /// or replaces another's key.
    last_job: Option<JoinHandle<()>>,
}

/// What is known of this Mac's key. It is read once, when a paired app opens.
enum KeyState {
    /// Not paired, or not yet.
    None,
    Reading,
    Held(StaticKey),
    Missing,
    Refused,
    /// Another device's, or not the one it paired with.
    Foreign,
}

impl SyncService {
    /// A paired app begins to read its key, and one that isn't touches neither the key store nor the
    /// network. Don't call it while holding the app.
    pub fn new(app: Arc<Mutex<App>>, machine: Machine, network: SyncNetwork) -> Self {
        Self::start(app, machine, network, None, None)
    }

    /// As [`SyncService::new`], and it syncs with the paired Mac once their pairing counts.
    pub fn with_engine(
        app: Arc<Mutex<App>>,
        machine: Machine,
        network: SyncNetwork,
        engine: Arc<dyn SyncEngine>,
        joining: Option<Arc<dyn Joining>>,
    ) -> Self {
        Self::start(app, machine, network, Some(engine), joining)
    }

    fn start(
        app: Arc<Mutex<App>>,
        machine: Machine,
        network: SyncNetwork,
        engine: Option<Arc<dyn SyncEngine>>,
        joining: Option<Arc<dyn Joining>>,
    ) -> Self {
        let peers = lock(&app).peers();
        let name = ReadableName::new(&machine.computer_name);
        let name = name.or_else(|| ReadableName::new(FALLBACK_NAME));
        let shared = Arc::new(Shared {
            app,
            peers: peers.clone(),
            machine,
            name: name.expect("the fallback is readable"),
            discovery: network.discovery(),
            network,
            engine,
            joining,
            serving: Mutex::default(),
            state: Mutex::new(State {
                is_closed: false,
                key: KeyState::None,
                link: None,
                cuts: 0,
                window: None,
                last_ticket: 0,
                network: Network::Unknown,
                last_job: None,
            }),
            tries: Tries::default(),
        });
        // A restore changes them, with the app held.
        let weak = Arc::downgrade(&shared);
        peers.on_change(move || {
            if let Some(shared) = weak.upgrade() {
                shared.settle();
            }
        });
        if peers.known().peer.is_some() {
            let mut state = lock(&shared.state);
            state.key = KeyState::Reading;
            if shared.start_job(&mut state, Shared::read_key).is_err() {
                state.key = KeyState::Refused;
            }
        }
        Self(shared)
    }

    /// Runs any command of the catalogue: the one entry of the shells that call them by name. Ask
    /// [`commands::while_running`] first: here the progress of an import waits for the import.
    pub fn dispatch(&self, name: &str, args: Value) -> Result<Value, ApiError> {
        match name {
            "sync_status" => to_value(self.status()),
            "sync_pair_start" => to_value(self.pair_start()?),
            "sync_join_start" => to_value(self.join_start()?),
            "sync_join_code" => {
                let a: Input<JoinCodeInput> = from_args(args)?;
                to_value(self.join_code(a.input)?)
            }
            "sync_join_confirm" => to_value(self.join_confirm()?),
            "sync_pairing" => to_value(self.pairing()),
            "sync_pair_cancel" => to_value(self.pair_cancel()),
            "sync_unpair" => to_value(self.unpair()?),
            _ => self.0.with_app(|app| commands::dispatch(app, name, args)),
        }
    }

    /// Doesn't wait for the app.
    pub fn status(&self) -> SyncStatusDto {
        self.0.status()
    }

    /// Doesn't wait for the app. `None` before the first window.
    pub fn pairing(&self) -> Option<PairingDto> {
        self.0.pairing(&lock(&self.0.state))
    }

    /// This Mac shows a code. Ends the window before.
    pub fn pair_start(&self) -> Result<PairingDto, ApiError> {
        command("sync_pair_start", || {
            self.0.with_app(|app| app.check_has_partner())?;
            self.0.open_window(Role::ShowsCode)
        })
    }

    /// This Mac looks for one that shows a code. Ends the window before.
    pub fn join_start(&self) -> Result<PairingDto, ApiError> {
        command("sync_join_start", || self.0.open_window(Role::TypesCode))
    }

    /// Tries the code typed for one of the Macs found; `sync_pairing` tells how it goes.
    pub fn join_code(&self, input: JoinCodeInput) -> Result<PairingDto, ApiError> {
        command("sync_join_code", || {
            self.0.change_window(|window| match &mut window.step {
                Step::Searching(search) if !window.is_cancelled => search.type_code(&input),
                _ => Err(conflict("it isn't searching")),
            })
        })
    }

    /// Pairs with the Mac whose name is shown, if the other one accepts.
    pub fn join_confirm(&self) -> Result<PairingDto, ApiError> {
        command("sync_join_confirm", || {
            self.0.change_window(|window| match window.step {
                Step::Confirm { .. } if !window.is_cancelled => {
                    window.step = Step::Confirming(None);
                    Ok(())
                }
                _ => Err(conflict("there is nothing to confirm")),
            })
        })
    }

    /// Gives up the code being tried, or else the window. Once the other Mac has accepted it is too
    /// late, and the window says that they are paired.
    pub fn pair_cancel(&self) -> Option<PairingDto> {
        let mut state = lock(&self.0.state);
        if let Some(window) = &mut state.window {
            window.cancel();
        }
        self.0.pairing(&state)
    }

    /// Cuts the paired Mac off at once, and then saves it. If that fails, it is still paired.
    pub fn unpair(&self) -> Result<SyncStatusDto, ApiError> {
        command("sync_unpair", || self.0.unpair())
    }

    /// Ends everything it has open, with its goodbyes. The commands that need it are refused then.
    pub fn close(&self) {
        self.0.close();
    }
}

impl Drop for SyncService {
    fn drop(&mut self) {
        self.close();
    }
}

impl Shared {
    fn with_app<T>(&self, f: impl FnOnce(&mut App) -> Result<T, ApiError>) -> Result<T, ApiError> {
        match self.app.lock() {
            Ok(mut app) => f(&mut app),
            Err(_) => Err(ApiError::internal("core lock poisoned")),
        }
    }

    fn status(&self) -> SyncStatusDto {
        let state = lock(&self.state);
        let known = self.peers.known();
        let alone = |problem: Option<SyncProblem>| SyncStatusDto {
            paired_mac: None,
            state: problem.map(|_| SyncState::NeedsYou),
            problem,
            too_large: None,
            last_sync_at: None,
        };
        if known.must_pair_again {
            return alone(Some(SyncProblem::PairAgain));
        }
        let problem = match state.key {
            // A pairing that is being saved doesn't count yet.
            KeyState::None => return alone(None),
            KeyState::Foreign => return alone(Some(SyncProblem::PairAgain)),
            KeyState::Held(_) => None,
            KeyState::Reading => Some(SyncProblem::ReadingKey),
            KeyState::Missing => Some(SyncProblem::KeyMissing),
            KeyState::Refused => Some(SyncProblem::KeyRefused),
        };
        let Some(peer) = known.peer else {
            return alone(None);
        };
        let terms = state.link.as_ref().and_then(|link| link.terms.as_ref());
        let health = terms.map(|terms| lock(&terms.health));
        let problem = match peer.key {
            None => Some(SyncProblem::KeyMissing),
            // The key's are the last ones, and there is no link with them.
            Some(_) => problem.or(health.as_ref().and_then(|health| health.problem())),
        };
        let phase = health.as_ref().map(|health| health.phase);
        SyncStatusDto {
            paired_mac: Some(PairedMacDto {
                computer_name: peer.name,
            }),
            state: Some(match (problem, phase) {
                (Some(SyncProblem::ReadingKey), _) => SyncState::Unreachable,
                (Some(_), _) => SyncState::NeedsYou,
                (None, Some(Phase::Busy)) => SyncState::Syncing,
                (None, Some(Phase::UpToDate)) => SyncState::UpToDate,
                (None, Some(Phase::Apart) | None) => SyncState::Unreachable,
            }),
            too_large: health
                .filter(|_| problem == Some(SyncProblem::TooLarge))
                .and_then(|health| health.too_large.clone()),
            problem,
            last_sync_at: known.last_sync,
        }
    }

    /// Neither Mac has anything left to send.
    fn synced(&self) {
        if let Err(e) = self.with_app(App::note_sync) {
            tracing::warn!(code = ?e.code, "the time of the last sync was not saved");
        }
    }

    fn too_large(&self, id: &str) -> Option<TooLargeDto> {
        let found = self.with_app(|app| app.too_large(id));
        found.unwrap_or_else(|e| {
            tracing::warn!(code = ?e.code, "what is too large could not be read");
            None
        })
    }

    // ---- The window ----

    fn pairing(&self, state: &State) -> Option<PairingDto> {
        let window = state.window.as_ref()?;
        Some(window.dto(self.name.as_str(), state.network))
    }

    fn open_window(self: &Arc<Self>, role: Role) -> Result<PairingDto, ApiError> {
        let mut state = lock(&self.state);
        if state.is_closed {
            return Err(closed());
        }
        // The key that an unpairing deletes when it ends would be this window's.
        if self.peers.known().peer.is_some() || state.cuts > 0 {
            return Err(already_paired());
        }
        state.last_ticket += 1;
        let ticket = state.last_ticket;
        self.start_job(&mut state, move |shared| Run { shared, ticket }.pair(role))?;
        if let Some(window) = &mut state.window {
            window.end();
        }
        state.window = Some(Window::new(ticket));
        self.pairing(&state)
            .ok_or_else(|| ApiError::internal("the window was just opened"))
    }

    fn change_window(
        &self,
        change: impl FnOnce(&mut Window) -> Result<(), ApiError>,
    ) -> Result<PairingDto, ApiError> {
        let mut state = lock(&self.state);
        let no_window = || conflict("no pairing is in progress");
        change(state.window.as_mut().ok_or_else(no_window)?)?;
        self.pairing(&state).ok_or_else(no_window)
    }

    /// Runs `job` on a thread, once the one before has ended.
    fn start_job(
        self: &Arc<Self>,
        state: &mut State,
        job: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) -> Result<(), ApiError> {
        let shared = self.clone();
        // Given once it has started: with no thread for it, the one before is still the last.
        let (give, given) = mpsc::channel::<Option<JoinHandle<()>>>();
        let started = thread::Builder::new().spawn(move || {
            if let Ok(Some(before)) = given.recv() {
                let _ = before.join();
            }
            job(&shared);
        });
        let started = started.map_err(|e| ApiError::internal(e.kind()))?;
        let _ = give.send(state.last_job.replace(started));
        Ok(())
    }

    // ---- The key ----

    /// Its answer may take as long as a person does.
    fn read_key(self: &Arc<Self>) {
        let since = Instant::now();
        let key = match self.machine.keys.load() {
            Ok(None) => KeyState::Missing,
            Ok(Some(entry)) => self.check(&entry),
            Err(e) => {
                tracing::warn!(reason = %e, "the key was not read");
                KeyState::Refused
            }
        };
        let is_foreign = matches!(key, KeyState::Foreign);
        let is_held = matches!(key, KeyState::Held(_));
        let elapsed_ms = u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(is_held, elapsed_ms, "key read");
        let mut state = lock(&self.state);
        // Unpaired meanwhile, it is of no more use.
        if !matches!(state.key, KeyState::Reading) {
            return;
        }
        state.key = key;
        drop(state);
        if is_foreign {
            let ended = self.with_app(App::end_pairing_of_another_mac);
            if let Err(e) = ended {
                tracing::warn!(code = ?e.code, "the notice to pair again was not saved");
            }
        }
        self.settle();
    }

    fn check(&self, entry: &StoredKey) -> KeyState {
        let known = self.peers.known();
        let device = Uuid::parse_str(&known.device);
        match entry.key() {
            None => KeyState::Missing,
            Some(key)
                if device.is_ok_and(|id| id.as_bytes() == entry.device())
                    && known.key == Some(key.public()) =>
            {
                KeyState::Held(key)
            }
            Some(_) => KeyState::Foreign,
        }
    }

    fn hold_key(self: &Arc<Self>, key: StaticKey) {
        lock(&self.state).key = KeyState::Held(key);
        self.settle();
    }

    /// Tries again until it works, or another job comes: each of those begins or ends by deleting
    /// it. Left there, it could make this Mac trust again one that was taken back.
    fn delete_key(&self) {
        let mut wait = DELETE_AGAIN;
        while let Err(e) = self.machine.keys.delete() {
            tracing::warn!(reason = %e, "the key was not deleted");
            let since = Instant::now();
            while since.elapsed() < wait {
                if !self.is_last_job() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            wait = (wait * 2).min(DELETE_AT_MOST);
        }
    }

    /// Whether nothing waits for this thread to end: neither another job nor the closing.
    fn is_last_job(&self) -> bool {
        let state = lock(&self.state);
        let last = state.last_job.as_ref().map(|job| job.thread().id());
        last == Some(thread::current().id())
    }

    // ---- The paired Mac ----

    /// Opens or cuts the link, as what is saved and the key say. A pairing that a restore ended
    /// leaves no key.
    fn settle(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        let known = self.peers.known();
        if known.must_pair_again && !matches!(state.key, KeyState::None) {
            state.key = KeyState::None;
            if self
                .start_job(&mut state, |shared| shared.delete_key())
                .is_err()
            {
                tracing::warn!("the key was not deleted: no thread for it");
            }
        }
        let peer = known.peer.and_then(|peer| peer.key.map(|key| (key, peer)));
        let wanted = match (&state.key, peer) {
            (KeyState::Held(key), Some(peer))
                if !state.is_closed && state.cuts == 0 && known.key == Some(key.public()) =>
            {
                Some((key.clone(), peer))
            }
            _ => None,
        };
        let Some((key, (peer_key, peer))) = wanted else {
            state.link = None;
            return;
        };
        let engine = self.engine.clone().filter(|_| peer.has_joined);
        let link = state.link.as_ref();
        if link.is_some_and(|link| link.is_of(&key, &peer_key, engine.is_some())) {
            return;
        }
        let terms = engine.map(|engine| Terms {
            engine,
            joining: self.joining.clone(),
            peer: PeerId::from_device_id(peer.device),
            renew_after: self.network.renew_after,
            health: Mutex::new(Health::default()),
        });
        // The old one first: it announces too.
        state.link = None;
        let discovery = self.discovery.as_ref().map_err(|e| *e);
        match discovery.and_then(|discovery| Link::open(self, discovery, &key, peer_key, terms)) {
            Ok(link) => state.link = Some(link),
            Err(e) => tracing::warn!(code = e.code(), "it can't listen for the paired Mac"),
        }
    }

    fn unpair(self: &Arc<Self>) -> Result<SyncStatusDto, ApiError> {
        let known = self.peers.known();
        if known.peer.is_none() && !known.must_pair_again {
            return Ok(self.status());
        }
        let mut state = lock(&self.state);
        if state.is_closed {
            return Err(closed());
        }
        if let Some(window) = &mut state.window {
            window.end();
        }
        state.window = state.window.take().filter(|window| !window.has_ended());
        state.cuts += 1;
        if let Some(link) = state.link.take() {
            link.unpair();
        }
        drop(state);

        // It may wait for an import to end; the other Mac is cut off already.
        let saved = self.with_app(App::revoke_peers);
        let mut state = lock(&self.state);
        state.cuts -= 1;
        if let Err(e) = saved {
            drop(state);
            self.settle();
            return Err(e);
        }
        state.key = KeyState::None;
        let forget = |shared: &Arc<Self>| {
            lock(&shared.state).key = KeyState::None;
            shared.settle();
            shared.delete_key();
        };
        if self.start_job(&mut state, forget).is_err() {
            tracing::warn!("the key was not deleted: no thread for it");
        }
        drop(state);
        tracing::info!("unpaired");
        Ok(self.status())
    }

    fn close(&self) {
        let mut state = lock(&self.state);
        state.is_closed = true;
        if let Some(window) = &mut state.window {
            window.end();
        }
        let serving = state.link.take().and_then(Link::close);
        let last_job = state.last_job.take();
        drop(state);
        let since = Instant::now();
        for job in [last_job, serving].into_iter().flatten() {
            while !job.is_finished() && since.elapsed() < CLOSING {
                thread::sleep(Duration::from_millis(10));
            }
        }
        if let Ok(discovery) = &self.discovery {
            discovery.close();
        }
    }
}

fn closed() -> ApiError {
    ApiError::internal("the sync service is closed")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use mrk_net::OtherMac;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::KeyStoreError;
    use crate::api::PairingEnd;

    /// Has a key from before, and refuses for as long as it is told to.
    #[derive(Default)]
    struct Stubborn {
        has_key: AtomicBool,
        refuses: AtomicBool,
    }

    impl Stubborn {
        fn answer(&self, has_key: bool) -> Result<(), KeyStoreError> {
            if self.refuses.load(Ordering::SeqCst) {
                return Err(KeyStoreError::Refused);
            }
            self.has_key.store(has_key, Ordering::SeqCst);
            Ok(())
        }
        fn has_key(&self) -> bool {
            self.has_key.load(Ordering::SeqCst)
        }
    }

    impl KeyStore for Stubborn {
        fn load(&self) -> Result<Option<StoredKey>, KeyStoreError> {
            Ok(None)
        }
        fn save(&self, _: &StoredKey) -> Result<(), KeyStoreError> {
            self.answer(true)
        }
        fn delete(&self) -> Result<(), KeyStoreError> {
            self.answer(false)
        }
    }

    fn soon(what: &str, mut is_so: impl FnMut() -> bool) {
        let since = Instant::now();
        while !is_so() {
            assert!(since.elapsed() < Duration::from_secs(5), "never: {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// A service whose store has a key left by a window that couldn't delete it.
    fn with_a_key_left(port: u16) -> (Arc<Mutex<App>>, Arc<Stubborn>, SyncService) {
        let app = Arc::new(Mutex::new(App::open_in_memory().unwrap()));
        let keys = Arc::new(Stubborn::default());
        keys.has_key.store(true, Ordering::SeqCst);
        let machine = Machine {
            keys: keys.clone(),
            computer_name: "Mac de prueba".into(),
        };
        let sync = SyncService::new(app.clone(), machine, SyncNetwork::loopback(port));
        lock(&sync.0.state).key = KeyState::Missing;
        (app, keys, sync)
    }

    fn save_a_mac(app: &Mutex<App>) {
        let other = OtherMac {
            key: StaticKey::from_bytes([2; 32]).unwrap().public(),
            device_id: [2; 16],
            card: Vec::new(),
        };
        let mine = StaticKey::from_bytes([1; 32]).unwrap().public();
        let me = lock(app).peers().known().device;
        lock(app).save_peer(&me, &mine, &other, "Uno").unwrap();
    }

    /// Runs a window whose turn has come after the one before.
    fn run_window(sync: &SyncService, is_cancelled: bool) {
        let mut state = lock(&sync.0.state);
        state.window = Some(Window {
            is_cancelled,
            ..Window::new(7)
        });
        let run = |shared: &Arc<Shared>| Run { shared, ticket: 7 }.pair(Role::ShowsCode);
        sync.0.start_job(&mut state, run).unwrap();
    }

    /// The window before stops trying when another waits, so that one must take it over: the Mac
    /// that was refused would be trusted when the app opens again.
    #[test]
    fn a_window_that_ends_before_it_begins_deletes_the_key_that_was_left() {
        for (why, is_cancelled, is_listed) in [
            (PairingEnd::Cancelled, true, false),
            (PairingEnd::Failed, false, true),
            (PairingEnd::KeyRefused, false, false),
        ] {
            let (app, keys, sync) = with_a_key_left(8_237);
            keys.refuses.store(true, Ordering::SeqCst);
            if is_listed {
                save_a_mac(&app);
            }
            run_window(&sync, is_cancelled);
            let end = Some(PairingDto::Ended { why });
            soon("its end", || sync.pairing() == end);
            assert!(keys.has_key(), "{why:?}: it was not refused");
            keys.refuses.store(false, Ordering::SeqCst);
            soon(&format!("{why:?}: the key's end"), || !keys.has_key());
        }
    }

    /// The one before may have paired just before it was cancelled.
    #[test]
    fn a_window_that_ends_before_it_begins_leaves_the_key_in_use() {
        for is_cancelled in [true, false] {
            let (app, keys, sync) = with_a_key_left(8_237);
            save_a_mac(&app);
            let mine = StaticKey::from_bytes([1; 32]).unwrap();
            lock(&sync.0.state).key = KeyState::Held(mine);
            run_window(&sync, is_cancelled);
            soon("its end", || {
                let state = lock(&sync.0.state);
                state.last_job.as_ref().is_some_and(JoinHandle::is_finished)
            });
            assert!(keys.has_key(), "{is_cancelled}");
        }
    }

    /// The window before saved its Mac, couldn't take it back, and left it listed with no key.
    #[test]
    fn a_window_that_waited_does_not_hide_the_mac_that_the_one_before_left() {
        let (app, _keys, sync) = with_a_key_left(8_237);
        save_a_mac(&app);
        lock(&sync.0.state).key = KeyState::Missing;
        run_window(&sync, false);
        let has_ended = || matches!(sync.pairing(), Some(PairingDto::Ended { .. }));
        soon("its end", has_ended);
        let why = PairingEnd::Failed;
        assert!(
            sync.pairing() == Some(PairingDto::Ended { why }),
            "it opened"
        );
        assert_eq!(sync.status().problem, Some(SyncProblem::KeyMissing));
    }
}
