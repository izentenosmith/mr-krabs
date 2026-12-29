//! Pairing with the household's other Mac, and unpairing (docs/05): beside the app for as long as it
//! is open.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};

use mrk_net::Limits;
use serde_json::Value;

use crate::commands;
use crate::key_store::KeyStore;
use crate::{ApiError, App};

/// What a shell knows of the Mac it runs on.
pub struct Machine {
    pub keys: Arc<dyn KeyStore>,
    /// As its person reads it in the system's settings.
    pub computer_name: String,
}

/// Where the other Mac is looked for.
#[expect(dead_code, reason = "declared for the acceptance tests; not built yet")]
pub struct SyncNetwork {
    address: Ipv4Addr,
    /// The port of a search that never leaves this machine; `None` for the home network's.
    loopback_port: Option<u16>,
    limits: Limits,
}

impl SyncNetwork {
    pub fn home() -> Self {
        Self {
            address: Ipv4Addr::UNSPECIFIED,
            loopback_port: None,
            limits: Limits::default(),
        }
    }

    /// Nothing leaves this machine: for the devserver and the tests.
    pub fn loopback(port: u16) -> Self {
        Self {
            address: Ipv4Addr::LOCALHOST,
            loopback_port: Some(port),
            limits: Limits::default(),
        }
    }

    #[doc(hidden)] // For the tests, so as not to wait.
    pub fn with_limits(self, limits: Limits) -> Self {
        Self { limits, ..self }
    }
}

#[expect(dead_code, reason = "declared for the acceptance tests; not built yet")]
pub struct SyncService {
    app: Arc<Mutex<App>>,
    machine: Machine,
    network: SyncNetwork,
}

impl SyncService {
    pub fn new(app: Arc<Mutex<App>>, machine: Machine, network: SyncNetwork) -> Self {
        Self {
            app,
            machine,
            network,
        }
    }

    /// Runs any command of the catalogue: the one entry of the shells that call them by name.
    pub fn dispatch(&self, name: &str, args: Value) -> Result<Value, ApiError> {
        if name.starts_with("sync_") {
            return Err(ApiError::not_implemented(name));
        }
        match self.app.lock() {
            Ok(mut app) => commands::dispatch(&mut app, name, args),
            Err(_) => Err(ApiError::internal("core lock poisoned")),
        }
    }

    /// Ends everything it has open, with its goodbyes. The commands that need it are refused then.
    pub fn close(&self) {}
}
