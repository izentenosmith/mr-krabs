//! The store: opening with a key, without one and with the wrong one.

use std::path::{Path as FsPath, PathBuf};

use mr_krabs_core::App;
use mrk_store::{Store, StoreError};

use super::{FIRST_ENTRIES, KEY, OTHER_KEY, files, is_plain, key, open, power_cut, serve, text};
use crate::backup_acceptance::{SQLITE_MAGIC, descriptions, fixture_with};
use crate::journey_support::TempDir;

const SECRET: &str = "Marcador-sintetico-E1-almacen";

/// A migrated database at `path` that holds [`SECRET`], still open.
fn filled(path: &FsPath, bytes: Option<[u8; 32]>) -> Store {
    let mut store = open(path, bytes).unwrap();
    store.migrate().unwrap();
    let sql = "INSERT INTO local_setting (key, value) VALUES ('e1', ?1)";
    store.connection().execute(sql, [SECRET]).unwrap();
    store
}

fn secret_of(store: &Store) -> String {
    text(store, "SELECT value FROM local_setting WHERE key = 'e1'")
}

/// Criterion 1, the tracer bullet.
#[test]
fn a_database_made_with_a_key_reopens_with_it_and_its_files_show_nothing() {
    let dir = TempDir::new("e1-tracer");
    let path = dir.0.join("mrkrabs.sqlite");
    let store = filled(&path, Some(KEY));
    let while_open = files(&dir.0);
    assert!(!while_open["mrkrabs.sqlite-wal"].is_empty(), "no log");
    store.close().unwrap();
    let closed = files(&dir.0);
    assert_eq!(closed.keys().collect::<Vec<_>>(), ["mrkrabs.sqlite"]);
    for (name, bytes) in while_open.iter().chain(&closed) {
        assert!(!is_plain(bytes, SECRET), "{name} can be read");
    }

    let again = open(&path, Some(KEY)).unwrap();
    assert_eq!(secret_of(&again), SECRET);
    assert!(again.integrity_ok().unwrap());
}

/// The database that the version before E1 left on a disk, at schema 13; [`write_todays_version`]
/// made it.
fn todays_version() -> PathBuf {
    FsPath::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/fixtures/synthetic/before-encryption-v13.sqlite")
}

/// Criterion 2. The contrast is the same file with a key, which is refused.
#[tokio::test]
async fn a_database_of_the_version_before_opens_without_a_key_as_before() {
    let dir = TempDir::new("e1-before");
    let path = dir.0.join("mrkrabs.sqlite");
    let before = std::fs::read(todays_version()).unwrap();
    assert!(before.starts_with(SQLITE_MAGIC));
    assert_eq!(before[18..20], [2, 2], "not in WAL mode");
    std::fs::write(&path, &before).unwrap();

    let refused = open(&path, Some(KEY)).err();
    assert!(
        matches!(refused, Some(StoreError::DoesNotOpen)),
        "{refused:?}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);

    assert_eq!(descriptions(&serve(&path, None)).await, FIRST_ENTRIES);
    let store = open(&path, None).unwrap();
    assert_eq!(text(&store, "SELECT name FROM household"), "Casa");
    assert_eq!(store.schema_version().unwrap(), Store::latest_version());
    assert!(store.integrity_ok().unwrap());
    assert!(store.schema_matches_migrations().unwrap());
}

/// Writes the file of criterion 2. Run it on the commit before E1's engine, and never again.
#[tokio::test]
#[ignore = "writes a fixture: run once, on the engine before E1"]
async fn write_todays_version() {
    let f = fixture_with("e1-fixture", None).await;
    let (dir, db) = (f.dir, f.db);
    // The last connection to close empties the log and leaves the file in WAL mode.
    drop((f.app, f.core));
    let side = dir.0.join("data/mrkrabs.sqlite-wal");
    assert!(!side.exists(), "a connection is still open");
    let to = todays_version();
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(&db, &to).unwrap();
}

/// Criterion 3.
#[test]
fn the_migrations_build_the_same_database_with_a_key() {
    let dir = TempDir::new("e1-schema");
    let shape = |name: &str, bytes| {
        let mut store = open(&dir.0.join(name), bytes).unwrap();
        assert_eq!(store.schema_version().unwrap(), 0);
        store.migrate().unwrap();
        assert!(store.schema_matches_migrations().unwrap());
        let sql = "SELECT concat_ws('|', type, name, tbl_name, sql) FROM sqlite_master ORDER BY 1";
        let mut objects = store.connection().prepare(sql).unwrap();
        let objects = objects.query_map([], |r| r.get::<_, String>(0)).unwrap();
        let objects: Vec<String> = objects.map(Result::unwrap).collect();
        (store.schema_version().unwrap(), objects)
    };
    let encrypted = shape("encrypted.sqlite", Some(KEY));
    assert_eq!(encrypted, shape("plain.sqlite", None));
    assert_eq!(encrypted.0, Store::latest_version());
}

/// Criterion 4. 3.51.3 fixed the WAL-reset bug (X-925); 3.55.0 is what the app had before E1.
#[test]
fn the_engine_that_encrypts_is_not_older_than_the_one_before() {
    let dir = TempDir::new("e1-engine");
    let store = open(&dir.0.join("mrkrabs.sqlite"), Some(KEY)).unwrap();
    assert!(!text(&store, "PRAGMA cipher_version").is_empty());
    let version = text(&store, "SELECT sqlite_version()");
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
    assert!(parts.as_slice() >= [3, 55, 0].as_slice(), "{version}");
}

/// Criterion 19. An engine that writes with other settings can't open the files made so far.
#[test]
fn the_encryption_settings_of_a_file_are_fixed() {
    let dir = TempDir::new("e1-settings");
    let path = dir.0.join("mrkrabs.sqlite");
    let store = filled(&path, Some(KEY));
    for (setting, value) in [
        ("cipher_page_size", "4096"),
        ("cipher_use_hmac", "1"),
        ("cipher_hmac_algorithm", "HMAC_SHA512"),
        ("cipher_kdf_algorithm", "PBKDF2_HMAC_SHA512"),
        ("kdf_iter", "256000"),
        ("cipher_plaintext_header_size", "0"),
    ] {
        assert_eq!(
            text(&store, &format!("PRAGMA {setting}")),
            value,
            "{setting}"
        );
    }
}

/// Criterion 21, agreed with M7: sync tells the other Mac what this one has on its disk
/// (M7/DEC-772), so a key must not change when the engine waits for it.
#[test]
fn a_database_with_a_key_keeps_the_disk_settings() {
    let dir = TempDir::new("e1-disk");
    let settings = |name: &str, bytes| {
        let store = filled(&dir.0.join(name), bytes);
        let read = |pragma: &str| text(&store, &format!("PRAGMA {pragma}"));
        let as_opened = [
            "journal_mode",
            "synchronous",
            "fullfsync",
            "checkpoint_fullfsync",
            "secure_delete",
            "foreign_keys",
        ]
        .map(|p| (p, read(p)));
        let switched = ["fullfsync", "checkpoint_fullfsync"].map(|p| {
            store.connection().pragma_update(None, p, true).unwrap();
            let on = read(p);
            store.connection().pragma_update(None, p, false).unwrap();
            (p, on, read(p))
        });
        (as_opened, switched)
    };
    let (as_opened, switched) = settings("encrypted.sqlite", Some(KEY));
    for (setting, value) in [
        ("journal_mode", "wal"),
        ("synchronous", "2"),
        ("checkpoint_fullfsync", "1"),
        ("secure_delete", "1"),
        ("foreign_keys", "1"),
    ] {
        assert!(
            as_opened.contains(&(setting, value.to_owned())),
            "{as_opened:?}"
        );
    }
    for (setting, on, off) in &switched {
        assert_eq!((on.as_str(), off.as_str()), ("1", "0"), "{setting}");
    }
    assert_eq!((as_opened, switched), settings("plain.sqlite", None));
}

/// Criterion 10. A file closed well, and one that a power cut left with its log.
#[test]
fn a_key_that_does_not_fit_is_refused_and_changes_no_file() {
    let dir = TempDir::new("e1-refused");
    let mut places = Vec::new();
    for (kind, bytes) in [("encrypted", Some(KEY)), ("plain", None)] {
        let made = dir.0.join(kind);
        let store = filled(&made.join("mrkrabs.sqlite"), bytes);
        let cut = dir.0.join(format!("{kind}-cut"));
        power_cut(&made, &cut);
        assert!(!files(&cut)["mrkrabs.sqlite-wal"].is_empty(), "no log");
        store.close().unwrap();
        let wrong: &[_] = match bytes {
            Some(_) => &[Some(OTHER_KEY), None],
            None => &[Some(KEY)],
        };
        places.extend([(made, wrong), (cut, wrong)]);
    }
    let garbage = dir.0.join("garbage");
    std::fs::create_dir_all(&garbage).unwrap();
    std::fs::write(
        garbage.join("mrkrabs.sqlite"),
        b"no es una base ".repeat(600),
    )
    .unwrap();
    places.push((garbage, &[Some(KEY), None]));

    let mut said = Vec::new();
    for (place, wrong) in places {
        let before = files(&place);
        for bytes in wrong {
            let what = format!("{place:?}, with a key: {}", bytes.is_some());
            let error = open(&place.join("mrkrabs.sqlite"), *bytes).err();
            assert!(
                matches!(error, Some(StoreError::DoesNotOpen)),
                "{what}: {error:?}"
            );
            said.push(error.unwrap().to_string());
            let after = files(&place);
            assert!(after.keys().eq(before.keys()), "{what}: {:?}", after.keys());
            assert!(after == before, "{what}: a file changed");
        }
    }
    // They can't be told apart.
    said.dedup();
    assert_eq!(said.len(), 1, "{said:?}");

    // The contrast: the right key, or none, opens what the power cut left.
    for (kind, bytes) in [("encrypted-cut", Some(KEY)), ("plain-cut", None)] {
        let store = open(&dir.0.join(kind).join("mrkrabs.sqlite"), bytes).unwrap();
        assert_eq!(secret_of(&store), SECRET);
    }
}

/// Criterion 11.
#[test]
fn a_refused_file_is_never_replaced_and_a_missing_one_is_made() {
    let dir = TempDir::new("e1-missing");
    for (name, bytes, wrong) in [
        ("encrypted", Some(KEY), [Some(OTHER_KEY), None]),
        ("plain", None, [Some(KEY), Some(OTHER_KEY)]),
    ] {
        let path = dir.0.join(name).join("mrkrabs.sqlite");
        assert!(!path.exists());
        drop(App::open_with_key(&path, bytes.map(key).as_ref()).unwrap());
        let is_encrypted = !std::fs::read(&path).unwrap().starts_with(SQLITE_MAGIC);
        assert_eq!(is_encrypted, bytes.is_some());
        filled(&path, bytes).close().unwrap();
        for bytes in wrong {
            assert!(App::open_with_key(&path, bytes.map(key).as_ref()).is_err());
        }
        assert_eq!(secret_of(&open(&path, bytes).unwrap()), SECRET);
    }
}

/// Criterion 18. The first statements of the version before E1, on an engine that was given no key.
#[test]
fn an_older_version_cannot_open_an_encrypted_file_and_leaves_it_whole() {
    let dir = TempDir::new("e1-older");
    let made = dir.0.join("made");
    let store = filled(&made.join("mrkrabs.sqlite"), Some(KEY));
    let cut = dir.0.join("cut");
    power_cut(&made, &cut);
    store.close().unwrap();

    let older_opens = |place: &FsPath| {
        let old = rusqlite::Connection::open(place.join("mrkrabs.sqlite")).unwrap();
        let mode = old.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0));
        let code = mode.unwrap_err().sqlite_error_code();
        assert_eq!(code, Some(rusqlite::ErrorCode::NotADatabase));
    };
    let before = files(&made);
    older_opens(&made);
    assert!(files(&made) == before, "a file changed");
    // After a power cut it may move the log into the file: SQLite does so without reading it.
    older_opens(&cut);
    for place in [made, cut] {
        let store = open(&place.join("mrkrabs.sqlite"), Some(KEY)).unwrap();
        assert_eq!(secret_of(&store), SECRET);
        assert!(store.integrity_ok().unwrap());
    }
}
