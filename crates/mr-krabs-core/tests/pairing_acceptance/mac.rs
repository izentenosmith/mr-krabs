//! One Mac: an app on a database file with its service, and a second connection to read what is
//! stored.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mr_krabs_core::{
    ApiError, App, AppLock, ErrorCode, KeySource, MacState, Machine, SyncNetwork, SyncService,
};
use mrk_net::{Dialer, Limits, NetError, PublicKey, Session, StaticKey, Trust};
use mrk_store::Store;
use serde_json::{Value, json};

use crate::air::{Air, ms, port_in, quick};
use crate::keys::Keys;

pub const PASSPHRASE: &str = "frase de prueba larga";

pub struct Mac {
    dir: PathBuf,
    path: PathBuf,
    port: u16,
    limits: Limits,
    /// Its computer's name.
    pub name: String,
    pub app: Arc<Mutex<App>>,
    pub service: Arc<SyncService>,
    pub keys: Arc<Keys>,
    /// Every answer it gave.
    pub answers: Mutex<Vec<String>>,
}

impl Drop for Mac {
    fn drop(&mut self) {
        self.service.close();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Mac {
    /// Just installed: no household.
    pub fn new(test: &str, name: &str, air: &Air) -> Self {
        Self::with_limits(test, name, air, quick())
    }

    pub fn with_limits(test: &str, name: &str, air: &Air, limits: Limits) -> Self {
        let (whose, process) = (name.replace(' ', "-"), std::process::id());
        let dir = std::env::temp_dir().join(format!("mrk-pairing-{test}-{whose}-{process}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mrkrabs.sqlite");
        let keys = Arc::new(Keys::default());
        let (app, service) = open(&path, name, &keys, air.port, &limits);
        Self {
            dir,
            path,
            port: air.port,
            limits,
            name: name.to_owned(),
            app,
            service,
            keys,
            answers: Mutex::default(),
        }
    }

    /// With a household of two people: only this kind of Mac can show a code.
    pub fn of_two(test: &str, name: &str, air: &Air) -> Self {
        let mac = Self::new(test, name, air);
        mac.has_two();
        mac
    }

    pub fn has_two(&self) {
        self.has_household();
        self.ok(
            "member_add",
            json!({ "input": { "displayName": "Pareja Inventada", "color": "member_b" } }),
        );
    }

    pub fn has_household(&self) {
        self.ok(
            "household_create",
            json!({ "input": { "name": "Hogar Inventado", "myName": "Persona Inventada",
                               "baseCurrency": "CLP", "locale": "es-CL" } }),
        );
    }

    /// Closes the app, lets `change` touch the closed database, and opens it again.
    pub fn reopen(&mut self, change: impl FnOnce(&Store)) {
        self.let_go();
        change(&self.raw());
        (self.app, self.service) =
            open(&self.path, &self.name, &self.keys, self.port, &self.limits);
    }

    /// Closes the app and starts it again with a sealed key beside its database. Gives the lock and
    /// whether the database was opened before anybody approved.
    pub fn restart_locked(
        &mut self,
        chip: Arc<dyn KeySource>,
        mac: Arc<dyn MacState>,
    ) -> (AppLock, bool) {
        self.let_go();
        std::fs::write(self.dir.join("database-key"), b"sealed").unwrap();
        let (lock, app) = AppLock::start(&self.path, chip, mac).unwrap();
        let was_open = app.is_some();
        if let Some(app) = app {
            self.take(app);
        }
        (lock, was_open)
    }

    /// Serves an app that has just opened.
    pub fn take(&mut self, app: App) {
        (self.app, self.service) = serve(app, &self.name, &self.keys, self.port, &self.limits);
    }

    /// Closes the app, and leaves another in its place.
    fn let_go(&mut self) {
        self.service.close();
        let spare = Arc::new(Mutex::new(App::open_in_memory().unwrap()));
        let machine = Machine {
            keys: self.keys.clone(),
            computer_name: self.name.clone(),
        };
        // The closed service lets the database go.
        self.service = Arc::new(SyncService::new(
            spare.clone(),
            machine,
            SyncNetwork::loopback(self.port),
        ));
        self.service.close();
        self.app = spare;
    }

    // ---- Commands ----

    pub fn call(&self, name: &str, args: Value) -> Result<Value, ApiError> {
        let answer = self.service.dispatch(name, args);
        self.answers.lock().unwrap().push(format!("{answer:?}"));
        answer
    }
    pub fn ok(&self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e:?}"))
    }
    pub fn refused(&self, name: &str, args: Value) -> ErrorCode {
        match self.call(name, args.clone()) {
            Ok(v) => panic!("{name} {args} succeeded: {v}"),
            Err(e) => e.code,
        }
    }

    /// The first answer to `command` for which `is_so`.
    pub fn until(&self, command: &str, what: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let answer = self.ok(command, json!({}));
            if is_so(&answer) {
                return answer;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{} never got to {what}; it is at {answer}",
                self.name
            );
            std::thread::sleep(ms(20));
        }
    }
    /// The pairing's state once it is at this step.
    pub fn at(&self, step: &str) -> Value {
        self.until("sync_pairing", step, |now| now["step"] == step)
    }
    pub fn status(&self) -> Value {
        self.ok("sync_status", json!({}))
    }
    pub fn has_status(&self, status: Value) {
        self.until("sync_status", &status.to_string(), |now| *now == status);
    }

    /// Shows a code and gives it.
    pub fn shows_code(&self) -> String {
        self.ok("sync_pair_start", json!({}));
        let code = self.at("showingCode")["code"].as_str().unwrap().to_owned();
        assert!(
            code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()),
            "not a code"
        );
        code
    }
    /// Searches, and gives the id in the list of the Mac with this name.
    pub fn finds(&self, name: &str) -> String {
        self.ok("sync_join_start", json!({}));
        self.found(name)
    }
    pub fn found(&self, name: &str) -> String {
        let is_it = |mac: &&Value| mac["name"] == name && mac["isThere"] == true;
        let list = |now: &Value| now["macs"].as_array().cloned().unwrap_or_default();
        let now = self.until("sync_pairing", "a Mac in the list", |now| {
            list(now).iter().any(|mac| is_it(&mac))
        });
        let macs = list(&now);
        macs.iter().find(is_it).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    pub fn types(&self, id: &str, code: &str) -> Value {
        self.ok(
            "sync_join_code",
            json!({ "input": { "macId": id, "code": code } }),
        )
    }
    /// What the last try said, once it has ended.
    pub fn tried(&self) -> Value {
        let is_done = |now: &Value| now["step"] == "searching" && now["isChecking"] == false;
        self.until("sync_pairing", "the end of a try", is_done)["lastTry"].clone()
    }

    pub fn backup(&self) -> PathBuf {
        let folder = self.dir.to_str().unwrap();
        let input = json!({ "folder": folder, "passphrase": PASSPHRASE });
        let made = self.ok("backup_create", json!({ "input": input }));
        self.dir.join(made["fileName"].as_str().unwrap())
    }
    pub fn restore(&self, backup: &std::path::Path) {
        let input = json!({ "path": backup, "passphrase": PASSPHRASE });
        self.ok("backup_restore", json!({ "input": input }));
    }

    // ---- What is stored ----

    pub fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    pub fn text(&self, sql: &str) -> String {
        let raw = self.raw();
        raw.connection().query_row(sql, [], |r| r.get(0)).unwrap()
    }
    pub fn device(&self) -> String {
        self.text("SELECT id FROM device WHERE is_local = 1")
    }
    /// Every row of the tables that `is_wanted`, a blob as its bytes.
    pub fn rows(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let raw = self.raw();
        let mut out = Vec::new();
        for table in raw.table_names().unwrap() {
            if !is_wanted(&table) {
                continue;
            }
            let sql = format!("SELECT * FROM {table}");
            let mut stmt = raw.connection().prepare(&sql).unwrap();
            let columns = stmt.column_count();
            let rows = stmt.query_map([], |r| {
                let cells = (0..columns).map(|i| format!("{:?}|", r.get_ref(i).unwrap()));
                Ok(format!("{table}: {}", cells.collect::<String>()))
            });
            out.extend(rows.unwrap().map(Result::unwrap));
        }
        out
    }
    /// All but the trust in other Macs, which is what a pairing may change.
    pub fn ledger(&self) -> Vec<String> {
        self.rows(|table| !["device", "local_setting"].contains(&table))
    }
    /// The other Macs, trusted or not.
    pub fn others(&self) -> Vec<String> {
        let raw = self.raw();
        let sql = "SELECT id || '|' || name || '|' || hex(public_key) || '|' || \
                   coalesce(member_id, '-') || '|' || coalesce(paired_at, '-') || '|' || \
                   coalesce(revoked_at, '-') FROM device WHERE is_local = 0 ORDER BY id";
        let mut stmt = raw.connection().prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Where a paired Mac listens, by what it announces.
    pub fn door(&self, air: &Air) -> Door {
        let port = port_in(&air.announced());
        let key = self.keys.key().public();
        Door { port, key }
    }
}

pub struct Door {
    pub port: u16,
    key: PublicKey,
}

impl Door {
    /// Dials it as the Mac with this key.
    pub fn knock(&self, key: &StaticKey) -> Result<Session, NetError> {
        let expected = self.key;
        let trust: Trust = Arc::new(move |peer: &PublicKey| *peer == expected);
        Dialer::new(key, trust, quick()).next(([127, 0, 0, 1], self.port).into())
    }
    pub fn is_open(&self) -> bool {
        TcpStream::connect(("127.0.0.1", self.port)).is_ok()
    }
}

fn open(
    path: &std::path::Path,
    name: &str,
    keys: &Arc<Keys>,
    port: u16,
    limits: &Limits,
) -> (Arc<Mutex<App>>, Arc<SyncService>) {
    serve(App::open(path).unwrap(), name, keys, port, limits)
}

fn serve(
    app: App,
    name: &str,
    keys: &Arc<Keys>,
    port: u16,
    limits: &Limits,
) -> (Arc<Mutex<App>>, Arc<SyncService>) {
    let app = Arc::new(Mutex::new(app));
    let machine = Machine {
        keys: keys.clone(),
        computer_name: name.to_owned(),
    };
    let network = SyncNetwork::loopback(port).with_limits(limits.clone());
    let service = SyncService::new(app.clone(), machine, network);
    (app, Arc::new(service))
}

pub fn wrong(code: &str) -> String {
    let right: u32 = code.parse().unwrap();
    format!("{:06}", (right + 1) % 1_000_000)
}

pub fn listed(other: &Mac) -> Value {
    json!({ "pairedMac": { "computerName": other.name }, "problem": null })
}
pub fn alone() -> Value {
    json!({ "pairedMac": null, "problem": null })
}

/// Two people who agree to everything, by commands only.
pub fn pair(first: &Mac, new: &Mac) {
    let code = first.shows_code();
    let id = new.finds(&first.name);
    new.types(&id, &code);
    assert_eq!(new.at("confirm")["computerName"], first.name);
    first.at("waitingForOther");
    new.ok("sync_join_confirm", json!({}));
    assert_eq!(new.at("paired")["computerName"], first.name);
    assert_eq!(first.at("paired")["computerName"], new.name);
    first.has_status(listed(new));
    new.has_status(listed(first));
}

/// Both Macs of a household, not paired yet.
pub fn two(test: &str, air: &Air) -> (Mac, Mac) {
    (
        Mac::of_two(test, "Mac Primero", air),
        Mac::new(test, "Mac Segundo", air),
    )
}
