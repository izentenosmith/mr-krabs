//! A chip whose person answers when the test says, a Mac with a clock the test moves, and the shell
//! on a database file between them.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use mr_krabs_core::{DatabaseKey, KeyRefusal, KeySource, MacReading, MacState, OpenAloneError};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tower::ServiceExt;

use crate::journey_support::TempDir;
use crate::{Started, start_on};

pub const KEY: [u8; 32] = [0x4b; 32];
/// Nobody else looks for another Mac here.
const SEARCH_PORT: u16 = 8_240;
/// Only catches a hang.
const LONGEST: Duration = Duration::from_secs(20);

pub fn minutes(n: u64) -> Duration {
    Duration::from_secs(60 * n)
}
pub fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

// ---- The chip ----

pub struct Chip {
    state: Mutex<Dialog>,
    changed: Condvar,
}

struct Dialog {
    answer: Result<[u8; 32], KeyRefusal>,
    is_held: bool,
    asked: usize,
}

impl Chip {
    /// What the person answers from now on.
    pub fn answers(&self, answer: Result<[u8; 32], KeyRefusal>) {
        self.state.lock().unwrap().answer = answer;
    }
    /// While held, macOS's dialog stays open.
    pub fn hold(&self, is_held: bool) {
        self.state.lock().unwrap().is_held = is_held;
        self.changed.notify_all();
    }
    pub fn asked(&self) -> usize {
        self.state.lock().unwrap().asked
    }
}

impl KeySource for Chip {
    fn key(&self) -> Result<DatabaseKey, KeyRefusal> {
        let mut state = self.state.lock().unwrap();
        state.asked += 1;
        let (state, _) = self
            .changed
            .wait_timeout_while(state, LONGEST, |state| state.is_held)
            .unwrap();
        state.answer.map(DatabaseKey::new)
    }
}

// ---- The Mac ----

pub struct FakeMac(Mutex<MacReading>);

impl MacState for FakeMac {
    fn read(&self) -> MacReading {
        *self.0.lock().unwrap()
    }
}

impl FakeMac {
    /// Time goes by with the Mac awake and nobody touching it.
    pub fn pass(&self, time: Duration) {
        let mut now = self.0.lock().unwrap();
        now.awake += time;
        now.elapsed += time;
        now.since_input += time;
    }
    /// The Mac sleeps this long.
    pub fn sleep(&self, time: Duration) {
        let mut now = self.0.lock().unwrap();
        now.elapsed += time;
        now.since_input += time;
    }
    /// Somebody touches the Mac.
    pub fn touch(&self) {
        self.0.lock().unwrap().since_input = Duration::ZERO;
    }
    pub fn bring_to_front(&self, is_in_front: bool) {
        self.0.lock().unwrap().is_in_front = is_in_front;
    }
    pub fn lock(&self, is_locked: bool) {
        self.0.lock().unwrap().is_locked = is_locked;
    }
}

// ---- A folder ----

pub struct Folder(TempDir);

impl Folder {
    /// Empty: no key and no database.
    pub fn new(test: &str) -> Self {
        Self(TempDir::new(&format!("lock-{test}")))
    }
    /// With a sealed key, as V1 will leave it, and no database yet.
    pub fn sealed(test: &str) -> Self {
        let folder = Self::new(test);
        folder.seal();
        folder
    }
    pub fn seal(&self) {
        fs::write(self.file("database-key"), b"sealed by a fake chip").unwrap();
    }
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.0.join(name)
    }
    pub fn database(&self) -> PathBuf {
        self.file("mrkrabs.sqlite")
    }
    /// Every file but the one-copy lock, with its bytes.
    pub fn contents(&self) -> BTreeMap<String, Vec<u8>> {
        let entries = fs::read_dir(&self.0.0).unwrap().map(Result::unwrap);
        let files = entries.map(|e| (e.file_name().into_string().unwrap(), e.path()));
        files
            .filter(|(name, _)| name != "mrkrabs.lock")
            .map(|(name, path)| (name, fs::read(path).unwrap()))
            .collect()
    }
}

// ---- The shell ----

pub struct Shell {
    pub started: Started,
    pub chip: Arc<Chip>,
    pub mac: Arc<FakeMac>,
}

pub type Answer = (u16, Value);

/// Somebody has just touched the Mac, with Mr Krabs in front, and approves whatever is asked.
pub fn try_start(folder: &Folder) -> Result<Shell, OpenAloneError> {
    let chip = Arc::new(Chip {
        state: Mutex::new(Dialog {
            answer: Ok(KEY),
            is_held: false,
            asked: 0,
        }),
        changed: Condvar::new(),
    });
    let mac = Arc::new(FakeMac(Mutex::new(MacReading {
        is_in_front: true,
        since_input: Duration::ZERO,
        is_locked: false,
        awake: Duration::from_secs(1_000),
        elapsed: Duration::from_secs(5_000),
    })));
    let started = start_on(&folder.database(), chip.clone(), mac.clone(), SEARCH_PORT)?;
    Ok(Shell { started, chip, mac })
}

pub fn start(folder: &Folder) -> Shell {
    try_start(folder).unwrap()
}

/// An unlocked app, with a household.
pub async fn unlocked(folder: &Folder) -> Shell {
    let shell = start(folder);
    shell.unlock().await;
    shell.is("unlocked").await;
    shell.create_household().await;
    shell
}

async fn send(router: Router, path: String, body: Option<Value>) -> Answer {
    let request = match body {
        None => Request::get(path).body(Body::empty()),
        Some(body) => Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
    };
    let answer = router.oneshot(request.unwrap()).await.unwrap();
    let status = answer.status().as_u16();
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

impl Shell {
    pub async fn call(&self, command: &str, args: Value) -> Answer {
        self.begin(command, args).await.unwrap()
    }
    /// Sends it and goes on.
    pub fn begin(&self, command: &str, args: Value) -> JoinHandle<Answer> {
        let path = format!("/api/invoke/{command}");
        tokio::spawn(send(self.started.router.clone(), path, Some(args)))
    }
    pub async fn get(&self, path: &str) -> Answer {
        send(self.started.router.clone(), path.to_owned(), None).await
    }
    pub async fn ok(&self, command: &str, args: Value) -> Value {
        let (status, body) = self.call(command, args).await;
        assert_eq!(status, 200, "{command}: {body}");
        body
    }

    /// `APP_LOCKED`, and nothing else in the answer.
    pub async fn refuses(&self, command: &str, args: Value) {
        assert_refused(command, &self.call(command, args).await);
    }
    pub async fn is_locked(&self) {
        self.is("locked").await;
        self.refuses("tx_list", list()).await;
    }
    pub async fn is_open(&self) {
        self.is("unlocked").await;
        self.ok("tx_list", list()).await;
    }

    pub async fn status(&self) -> Value {
        self.ok("lock_status", json!({})).await
    }
    pub async fn is(&self, state: &str) {
        let now = self.status().await;
        assert_eq!(now["state"], state, "{now}");
    }
    pub async fn until(&self, what: &str, is_so: impl AsyncFn() -> bool) {
        let start = std::time::Instant::now();
        while !is_so().await {
            assert!(start.elapsed() < LONGEST, "never happened: {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Asks and waits for the end, whether the command waits for it or not. Gives the status.
    pub async fn unlock(&self) -> Value {
        self.call("lock_unlock", json!({})).await;
        self.settled().await
    }
    /// Presses "Desbloquear" and leaves macOS's dialog open.
    pub async fn ask(&self) -> JoinHandle<Answer> {
        let before = self.chip.asked();
        self.chip.hold(true);
        let asking = self.begin("lock_unlock", json!({}));
        self.until("the dialog", async || self.chip.asked() > before)
            .await;
        asking
    }
    /// The status once nothing is being asked or opened.
    pub async fn settled(&self) -> Value {
        let is_over = async || {
            let now = self.status().await;
            now["state"] == "locked" || now["state"] == "unlocked"
        };
        self.until("the end of the unlocking", is_over).await;
        self.status().await
    }
    /// The person answers the dialog of [`Shell::ask`], and the app has heard it.
    pub async fn answer(&self, asking: JoinHandle<Answer>) {
        self.chip.hold(false);
        asking.await.unwrap();
        // An answer that comes late has nobody waiting for it.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    /// The Mac locks and somebody comes back to it.
    pub async fn lock(&self) {
        self.mac.lock(true);
        self.is_locked().await;
        self.mac.lock(false);
        self.is_locked().await;
    }

    pub async fn create_household(&self) {
        let input = json!({ "name": "Hogar Inventado", "myName": "Persona Inventada",
                            "baseCurrency": "CLP", "locale": "es-CL" });
        self.ok("household_create", json!({ "input": input })).await;
    }
}

pub fn list() -> Value {
    json!({ "query": { "view": "combined" } })
}

pub fn account(name: &str) -> Value {
    json!({ "input": { "name": name, "kind": "checking", "currency": "CLP" } })
}

pub fn assert_refused(command: &str, (status, body): &Answer) {
    assert_eq!(
        (*status, &body["code"]),
        (423, &json!("APP_LOCKED")),
        "{command}: {body}"
    );
    let said = body["message"].as_str().unwrap();
    assert!(!said.contains(command), "it repeats what was asked: {said}");
    assert!(body.get("fields").is_none_or(Value::is_null), "{body}");
}
