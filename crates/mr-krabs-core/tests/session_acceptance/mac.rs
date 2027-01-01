//! One Mac, paired by writing in its database what C2 will: `paired_at`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{App, Machine, SyncNetwork, SyncService};
use mrk_net::{Limits, StaticKey};
use mrk_store::{DeviceRow, Store, StoreError};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::air::{Air, ms, port_in, quick};
use crate::fake::{Fake, Words};
use crate::keys::Keys;
use crate::wire::{Peer, knock};

const WHEN: &str = "2026-12-01T00:00:00.000000Z";

/// The network of one test, and the ports of the Macs that have been on it.
pub struct Net {
    test: &'static str,
    air: Air,
    known: Mutex<Vec<u16>>,
}

impl Net {
    pub fn new(test: &'static str) -> Self {
        Self {
            test,
            air: Air::new(),
            known: Mutex::default(),
        }
    }

    /// The Mac with this key, paired with the one with the other.
    pub fn mac(&self, own: u8, other: u8) -> Mac {
        self.mac_with(own, other, |_| {})
    }

    pub fn mac_with(&self, own: u8, other: u8, change: impl FnOnce(&mut Setup)) -> Mac {
        let mut setup = Setup {
            counts: true,
            has_engine: true,
            limits: quick(),
            renews_after: Duration::from_secs(15 * 60),
            joining: None,
            revoked: None,
        };
        change(&mut setup);
        Mac::new(self, own, other, setup)
    }

    /// Two paired with each other.
    pub fn two(&self) -> (Mac, Mac) {
        (self.mac(1, 2), self.mac(2, 1))
    }

    /// Where the Mac that has just been opened listens.
    fn newest(&self) -> SocketAddr {
        let mut known = self.known.lock().unwrap();
        let start = Instant::now();
        loop {
            let port = port_in(&self.air.announced());
            if !known.contains(&port) {
                known.push(port);
                return ([127, 0, 0, 1], port).into();
            }
            assert!(start.elapsed() < Duration::from_secs(20), "it is silent");
        }
    }
}

pub struct Setup {
    /// Whether the pairing counts on this Mac.
    pub counts: bool,
    pub has_engine: bool,
    pub limits: Limits,
    pub renews_after: Duration,
    pub joining: Option<Arc<Words>>,
    /// The key of one it was paired with before.
    pub revoked: Option<u8>,
}

pub struct Mac {
    pub dir: PathBuf,
    path: PathBuf,
    pub own: u8,
    pub other: u8,
    setup: Setup,
    network_port: u16,
    pub keys: Arc<Keys>,
    pub engine: Arc<Fake>,
    pub app: Arc<Mutex<App>>,
    pub service: Arc<SyncService>,
    pub address: SocketAddr,
}

impl Drop for Mac {
    fn drop(&mut self) {
        self.service.close();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn key(n: u8) -> StaticKey {
    StaticKey::from_bytes([n; 32]).unwrap()
}

pub fn device(n: u8) -> String {
    Uuid::from_bytes([n; 16]).to_string()
}

pub fn name(n: u8) -> String {
    format!("Mac Inventado {n}")
}

impl Mac {
    fn new(net: &Net, own: u8, other: u8, setup: Setup) -> Self {
        let process = std::process::id();
        let dir = std::env::temp_dir().join(format!("mrk-session-{}-{own}-{process}", net.test));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mrkrabs.sqlite");
        drop(App::open(&path).unwrap());

        let store = Store::open(&path).unwrap();
        let me = store.local_device().unwrap().unwrap().id;
        let row = |n: u8, revoked_at: Option<&str>| DeviceRow {
            id: device(n),
            name: name(n),
            public_key: Some(key(n).public().as_bytes().to_vec()),
            member_id: None,
            paired_at: setup.counts.then(|| WHEN.to_owned()),
            revoked_at: revoked_at.map(str::to_owned),
        };
        let written = store.write(|w| {
            w.set_local_key(Some(key(own).public().as_bytes()))?;
            if let Some(n) = setup.revoked {
                w.put_other_device(&row(n, Some(WHEN)))?;
            }
            w.put_other_device(&row(other, None))
        });
        let written: Result<(), StoreError> = written;
        written.unwrap();
        let keys = Arc::new(Keys::default());
        let me = Uuid::parse_str(&me).unwrap();
        keys.put(Some([&[1][..], &[own; 32], me.as_bytes()].concat()));

        let engine = Arc::new(Fake::default());
        let port = net.air.port;
        let (app, service) = open(&path, own, &setup, port, &keys, &engine);
        Self {
            dir,
            path,
            own,
            other,
            setup,
            network_port: port,
            keys,
            engine,
            app,
            service,
            address: net.newest(),
        }
    }

    /// Closes the app and opens it again.
    pub fn reopen(&mut self, net: &Net) {
        self.service.close();
        let (path, port) = (&self.path, self.network_port);
        let opened = open(path, self.own, &self.setup, port, &self.keys, &self.engine);
        (self.app, self.service) = opened;
        self.address = net.newest();
    }

    pub fn ok(&self, command: &str, args: Value) -> Value {
        let answer = self.service.dispatch(command, args);
        answer.unwrap_or_else(|e| panic!("{command} failed: {e:?}"))
    }
    pub fn status(&self) -> Value {
        self.ok("sync_status", json!({}))
    }
    /// The first status whose `field` is `value`.
    pub fn until(&self, field: &str, value: impl Into<Value>) -> Value {
        let (value, start) = (value.into(), Instant::now());
        loop {
            let now = self.status();
            if now[field] == value {
                return now;
            }
            let is_late = start.elapsed() > Duration::from_secs(20);
            assert!(!is_late, "{field} never was {value}: {now}");
            std::thread::sleep(ms(20));
        }
    }
    pub fn is_up_to_date(&self) {
        self.until("state", "upToDate");
    }
    pub fn has_problem(&self, problem: &str) -> Value {
        self.until("problem", problem)
    }

    /// The paired Mac connects, as `mrk-net` alone.
    pub fn peer(&self) -> Peer {
        Peer::of(knock(self.address, self.other, self.own, quick()).unwrap())
    }

    /// A transaction of this Mac: its id.
    pub fn spends(&self, description: &str, amount: &str) -> String {
        let id = |made: Value| made["id"].as_str().unwrap().to_owned();
        let household = json!({ "name": "Hogar Inventado", "myName": "Persona Inventada",
                                "baseCurrency": "CLP", "locale": "es-CL" });
        self.ok("household_create", json!({ "input": household }));
        let account = json!({ "name": "Cuenta Inventada", "kind": "checking",
                              "currency": "CLP", "scope": "personal" });
        let account = id(self.ok("account_create", json!({ "input": account })));
        let spent = json!({ "type": "expense", "accountId": account,
                            "categoryId": seed_id("expense.food.supermarket"),
                            "amount": { "amount": amount, "currency": "CLP" },
                            "date": "2026-11-21", "description": description });
        id(self.ok("tx_create", json!({ "input": spent })))
    }

    pub fn text(&self, sql: &str) -> String {
        let store = Store::open(&self.path).unwrap();
        store.connection().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// Every row of every table but this Mac's own settings.
    pub fn database(&self) -> Vec<String> {
        let store = Store::open(&self.path).unwrap();
        let mut out = Vec::new();
        for table in store.table_names().unwrap() {
            if table == "local_setting" {
                continue;
            }
            let sql = format!("SELECT * FROM {table}");
            let mut stmt = store.connection().prepare(&sql).unwrap();
            let columns = stmt.column_count();
            let rows = stmt.query_map([], |r| {
                let cells = (0..columns).map(|i| format!("{:?}|", r.get_ref(i).unwrap()));
                Ok(format!("{table}: {}", cells.collect::<String>()))
            });
            out.extend(rows.unwrap().map(Result::unwrap));
        }
        out
    }
}

fn open(
    path: &std::path::Path,
    own: u8,
    setup: &Setup,
    port: u16,
    keys: &Arc<Keys>,
    engine: &Arc<Fake>,
) -> (Arc<Mutex<App>>, Arc<SyncService>) {
    let app = Arc::new(Mutex::new(App::open(path).unwrap()));
    engine.lives_in(&app, path.to_owned());
    let machine = Machine {
        keys: keys.clone(),
        computer_name: name(own),
    };
    let network = SyncNetwork::loopback(port)
        .with_limits(setup.limits.clone())
        .renewing_after(setup.renews_after);
    let service = if setup.has_engine {
        let joining = setup.joining.clone().map(|words| words as _);
        SyncService::with_engine(app.clone(), machine, network, Some(engine.clone()), joining)
    } else {
        SyncService::new(app.clone(), machine, network)
    };
    (app, Arc::new(service))
}
