//! M9 E1 acceptance tests (REQ-909, DEC-970): a store that opens an encrypted database with a key,
//! and backups and restores that write no plain copy. Written from the brief before the code.
//!
//! Commands go through `POST /api/invoke/<command>`. No command takes a key, so a database with one
//! is opened with [`App::open_with_key`] or [`Store::open_with_key`]. What a stolen disk or a power
//! cut would leave is read from the files themselves.

mod backups;
mod steps;
mod store;

use std::collections::BTreeMap;
use std::path::Path as FsPath;
use std::sync::{Arc, Mutex};

use axum::Router;
use mr_krabs_core::{App, DatabaseKey};
use mrk_store::Store;

use crate::backup_acceptance::{MARKER, SQLITE_MAGIC};
use crate::router;

/// Made up, like everything here.
const KEY: [u8; 32] = *b"llave-sintetica-de-prueba-E1-000";
const OTHER_KEY: [u8; 32] = *b"otra-llave-sintetica-de-E1-00000";

/// What the list shows of a new fixture: the opening balance, which has no text, and an expense.
const FIRST_ENTRIES: [&str; 2] = ["", MARKER];

fn key(bytes: [u8; 32]) -> DatabaseKey {
    DatabaseKey::new(&bytes).unwrap()
}

fn open(path: &FsPath, bytes: Option<[u8; 32]>) -> mrk_store::Result<Store> {
    Store::open_with_key(path, bytes.map(key).as_ref())
}

/// The app, over HTTP, on the database at `path`.
fn serve(path: &FsPath, bytes: Option<[u8; 32]>) -> Router {
    let app = App::open_with_key(path, bytes.map(key).as_ref()).unwrap();
    router(Arc::new(Mutex::new(app)))
}

fn text(store: &Store, sql: &str) -> String {
    let read = store.connection().query_row(sql, [], |r| {
        Ok(match r.get_ref(0)? {
            rusqlite::types::ValueRef::Integer(n) => n.to_string(),
            _ => r.get(0)?,
        })
    });
    read.unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// A SQLite file that anybody can read, or any file with `marker` in it.
fn is_plain(bytes: &[u8], marker: &str) -> bool {
    bytes.starts_with(SQLITE_MAGIC) || has(bytes, marker.as_bytes())
}

/// Every file of a folder, by name, with its bytes.
fn files(folder: &FsPath) -> BTreeMap<String, Vec<u8>> {
    let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap());
    entries
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name, std::fs::read(e.path()).unwrap())
        })
        .collect()
}

/// The files of `from` in a new folder `to`, as a power cut now would leave them. SQLite makes the
/// `-shm` file again, so it stays behind.
fn power_cut(from: &FsPath, to: &FsPath) {
    std::fs::create_dir_all(to).unwrap();
    for (name, bytes) in files(from) {
        if !name.ends_with("-shm") {
            std::fs::write(to.join(name), bytes).unwrap();
        }
    }
}
