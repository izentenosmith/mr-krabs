//! A key store in memory that can refuse, or be slow. It can also stand before a real one, and then
//! it only writes down what goes by.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use mr_krabs_core::{KeyStore, KeyStoreError, StoredKey};
use mrk_net::StaticKey;

#[derive(Default)]
pub struct Keys {
    state: Mutex<State>,
    changed: Condvar,
    real: Option<Arc<dyn KeyStore>>,
}

#[derive(Default)]
struct State {
    entry: Option<Vec<u8>>,
    /// Every entry ever saved.
    saved: Vec<Vec<u8>>,
    loads: usize,
    deletes: usize,
    refuses: bool,
    refuses_to_save: bool,
    is_slow: bool,
}

impl Keys {
    pub fn before(real: Arc<dyn KeyStore>) -> Self {
        Self {
            real: Some(real),
            ..Self::default()
        }
    }
    /// The last one saved and not deleted.
    pub fn entry(&self) -> Option<Vec<u8>> {
        self.state.lock().unwrap().entry.clone()
    }
    /// Puts anything there, as something else on this Mac could.
    pub fn put(&self, entry: Option<Vec<u8>>) {
        self.state.lock().unwrap().entry = entry;
    }
    pub fn saved(&self) -> Vec<Vec<u8>> {
        self.state.lock().unwrap().saved.clone()
    }
    pub fn loads(&self) -> usize {
        self.state.lock().unwrap().loads
    }
    /// How often it was asked to delete, answered or not.
    pub fn deletes(&self) -> usize {
        self.state.lock().unwrap().deletes
    }
    pub fn refuse(&self, refuses: bool) {
        self.state.lock().unwrap().refuses = refuses;
    }
    pub fn refuse_to_save(&self, refuses: bool) {
        self.state.lock().unwrap().refuses_to_save = refuses;
    }
    /// While slow, nothing is answered.
    pub fn be_slow(&self, is_slow: bool) {
        self.state.lock().unwrap().is_slow = is_slow;
        self.changed.notify_all();
    }

    /// The private key in the entry, read as the brief describes it.
    pub fn key(&self) -> StaticKey {
        key_in(&self.entry().expect("no entry"))
    }

    fn answer<T>(
        &self,
        answer: impl FnOnce(&mut State) -> Result<T, KeyStoreError>,
    ) -> Result<T, KeyStoreError> {
        let state = self.state.lock().unwrap();
        // The limit only keeps a test that fails from hanging.
        let most = Duration::from_secs(30);
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, most, |state| state.is_slow)
            .unwrap();
        if state.refuses {
            return Err(KeyStoreError::Refused);
        }
        answer(&mut state)
    }
}

/// A 1, the key's 32 bytes and the device id's 16.
pub fn key_in(entry: &[u8]) -> StaticKey {
    assert_eq!((entry.len(), entry[0]), (49, 1));
    StaticKey::from_bytes(entry[1..33].try_into().unwrap()).unwrap()
}

impl KeyStore for Keys {
    fn load(&self) -> Result<Option<StoredKey>, KeyStoreError> {
        self.state.lock().unwrap().loads += 1;
        self.answer(|state| {
            if let Some(real) = &self.real {
                return real.load();
            }
            let entry = state.entry.as_deref();
            Ok(entry.and_then(StoredKey::from_bytes))
        })
    }
    fn save(&self, key: &StoredKey) -> Result<(), KeyStoreError> {
        self.answer(|state| {
            if state.refuses_to_save {
                return Err(KeyStoreError::Refused);
            }
            if let Some(real) = &self.real {
                real.save(key)?;
            }
            state.entry = Some(key.as_bytes().to_vec());
            state.saved.push(key.as_bytes().to_vec());
            Ok(())
        })
    }
    fn delete(&self) -> Result<(), KeyStoreError> {
        self.state.lock().unwrap().deletes += 1;
        self.answer(|state| {
            if let Some(real) = &self.real {
                real.delete()?;
            }
            state.entry = None;
            Ok(())
        })
    }
}
