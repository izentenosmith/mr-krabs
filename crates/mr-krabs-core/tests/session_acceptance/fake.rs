//! An engine whose rows are bytes. Like the real one it locks the app for each call, asks there
//! whether the other Mac is paired, and remembers nothing of a call but the rows.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use mr_krabs_core::{App, Joining};
use mrk_net::JoinWord;
use mrk_store::Store;
use mrk_sync::{
    Applied, Batch, MAX_BATCH_BYTES, MAX_HELLO_BYTES, MAX_RECEIPT_BYTES, PeerId, SyncEngine,
    SyncError,
};

/// The calls by name, and where each is made to fail.
pub const HELLO: &str = "hello";
pub const NEXT: &str = "next_batch";
pub const APPLY: &str = "apply";

#[derive(Default)]
pub struct Fake {
    rows: Mutex<Rows>,
    position: AtomicU64,
    calls: Mutex<Vec<&'static str>>,
    inside: AtomicUsize,
    most_inside: AtomicUsize,
    refused: AtomicUsize,
    home: Mutex<Option<(Arc<Mutex<App>>, PathBuf)>>,
    /// Held by a test, a call that has begun doesn't get to the app.
    pub door: Mutex<()>,
}

#[derive(Default)]
struct Rows {
    own: Vec<Vec<u8>>,
    received: Vec<Vec<u8>>,
    fails: HashMap<&'static str, SyncError>,
    takes: Duration,
    /// A row added once the next batch has been read, before that call returns.
    late: Option<Vec<u8>>,
    /// This call answers with more bytes than it may.
    huge: Option<&'static str>,
    /// Each batch has other bytes, though it is the same row.
    varies: Option<u8>,
}

impl Fake {
    pub fn lives_in(&self, app: &Arc<Mutex<App>>, path: PathBuf) {
        *self.home.lock().unwrap() = Some((app.clone(), path));
    }
    pub fn add(&self, row: &[u8]) {
        self.rows.lock().unwrap().own.push(row.to_vec());
        self.position.fetch_add(1, Ordering::SeqCst);
    }
    /// A change that the other Mac may not see.
    pub fn add_private(&self) {
        self.position.fetch_add(1, Ordering::SeqCst);
    }
    pub fn own(&self) -> Vec<Vec<u8>> {
        self.rows.lock().unwrap().own.clone()
    }
    pub fn received(&self) -> Vec<Vec<u8>> {
        self.rows.lock().unwrap().received.clone()
    }
    pub fn fail(&self, call: &'static str, error: SyncError) {
        self.rows.lock().unwrap().fails.insert(call, error);
    }
    pub fn work(&self) {
        self.rows.lock().unwrap().fails.clear();
    }
    pub fn take(&self, time: Duration) {
        self.rows.lock().unwrap().takes = time;
    }
    pub fn add_meanwhile(&self, row: &[u8]) {
        self.rows.lock().unwrap().late = Some(row.to_vec());
    }
    pub fn answer_too_much(&self, call: &'static str) {
        self.rows.lock().unwrap().huge = Some(call);
    }
    pub fn vary(&self) {
        self.rows.lock().unwrap().varies = Some(0);
    }
    /// How often it was asked this.
    pub fn count(&self, call: &str) -> usize {
        let calls = self.calls.lock().unwrap();
        calls.iter().filter(|one| **one == call).count()
    }
    pub fn calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
    /// How many calls were refused because the other Mac isn't paired.
    pub fn refused(&self) -> usize {
        self.refused.load(Ordering::SeqCst)
    }
    /// The most calls there were at once.
    pub fn most_inside(&self) -> usize {
        self.most_inside.load(Ordering::SeqCst)
    }

    fn call<T>(
        &self,
        name: &'static str,
        peer: &PeerId,
        answer: impl FnOnce(&mut Rows) -> Result<T, SyncError>,
    ) -> Result<T, SyncError> {
        self.calls.lock().unwrap().push(name);
        let inside = self.inside.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_inside.fetch_max(inside, Ordering::SeqCst);
        drop(self.door.lock().unwrap());
        let (app, path) = self.home.lock().unwrap().clone().unwrap();
        let guard = app.lock().unwrap();
        thread::sleep(self.rows.lock().unwrap().takes);
        let is_paired = Store::open(&path).unwrap().is_paired(peer.as_str());
        let mut rows = self.rows.lock().unwrap();
        let out = if !is_paired.unwrap() {
            self.refused.fetch_add(1, Ordering::SeqCst);
            Err(SyncError::UnknownPeer)
        } else if let Some(error) = rows.fails.get(name) {
            Err(error.clone())
        } else {
            answer(&mut rows)
        };
        drop((rows, guard));
        self.inside.fetch_sub(1, Ordering::SeqCst);
        out
    }
}

/// How a Mac says that it holds this many rows of the other's.
pub fn holds(rows: usize) -> Vec<u8> {
    (rows as u64).to_be_bytes().to_vec()
}

/// The batch with this row of its sender's.
pub fn row(index: usize, bytes: &[u8]) -> Vec<u8> {
    [&holds(index), bytes].concat()
}

fn index(bytes: &[u8]) -> Result<usize, SyncError> {
    let bytes = bytes.try_into().map_err(|_| SyncError::Malformed)?;
    Ok(u64::from_be_bytes(bytes) as usize)
}

impl SyncEngine for Fake {
    fn hello(&self, peer: &PeerId) -> Result<Vec<u8>, SyncError> {
        self.call(HELLO, peer, |rows| {
            Ok(match rows.huge {
                Some(HELLO) => vec![0; MAX_HELLO_BYTES + 1],
                _ => holds(rows.received.len()),
            })
        })
    }

    fn next_batch(&self, peer: &PeerId, peer_state: &[u8]) -> Result<Option<Batch>, SyncError> {
        self.call(NEXT, peer, |rows| {
            let held = index(peer_state)?;
            if rows.huge == Some(NEXT) {
                let bytes = vec![0; MAX_BATCH_BYTES + 1];
                return Ok(Some(Batch {
                    bytes,
                    remaining: 0,
                }));
            }
            let next = rows.own.get(held).cloned();
            let count = rows.own.len();
            if let Some(late) = rows.late.take() {
                rows.own.push(late);
                self.position.fetch_add(1, Ordering::SeqCst);
            }
            let Some(next) = next else {
                return Ok(None);
            };
            let mut bytes = row(held, &next);
            if let Some(n) = &mut rows.varies {
                *n += 1;
                bytes.push(*n);
            }
            let remaining = (count - held - 1) as u64;
            Ok(Some(Batch { bytes, remaining }))
        })
    }

    fn apply(&self, peer: &PeerId, batch: &[u8]) -> Result<Applied, SyncError> {
        self.call(APPLY, peer, |rows| {
            let (at, bytes) = batch.split_at_checked(8).ok_or(SyncError::Malformed)?;
            let is_next = index(at)? == rows.received.len();
            if is_next {
                rows.received.push(bytes.to_vec());
                self.position.fetch_add(1, Ordering::SeqCst);
            }
            let receipt = match rows.huge {
                Some(APPLY) => vec![0; MAX_RECEIPT_BYTES + 1],
                _ => holds(rows.received.len()),
            };
            Ok(Applied {
                receipt,
                changed: u64::from(is_next),
                conflicts: 0,
            })
        })
    }

    fn position(&self) -> u64 {
        self.position.load(Ordering::SeqCst)
    }
}

/// Stands for C2, with its disk: what it keeps outlives the app.
#[derive(Default)]
pub struct Words {
    pub to_say: Mutex<Option<JoinWord>>,
    pub refuses: Mutex<bool>,
    pub heard: Mutex<Vec<JoinWord>>,
    pub confirmed: Mutex<Vec<JoinWord>>,
}

impl Joining for Words {
    fn to_say(&self, _: &PeerId) -> Option<JoinWord> {
        *self.to_say.lock().unwrap()
    }
    fn heard(&self, _: &PeerId, word: JoinWord) -> bool {
        if *self.refuses.lock().unwrap() {
            return false;
        }
        self.heard.lock().unwrap().push(word);
        true
    }
    fn confirmed(&self, _: &PeerId, word: JoinWord) {
        *self.to_say.lock().unwrap() = None;
        self.confirmed.lock().unwrap().push(word);
    }
}
