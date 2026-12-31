//! The SQLite that the app builds in: its version, and the disk settings of a database file (X-925).
//! The app asks for WAL, `secure_delete` and `checkpoint_fullfsync`; the other settings are SQLite's
//! defaults, so an update of `rusqlite` that changes one of them fails here.

use mrk_store::Store;

/// The first version of its line with the fix of the WAL-reset bug, a race between a checkpoint
/// and a write that can corrupt a database file.
const WAL_RESET_FIX: [u32; 3] = [3, 51, 3];

#[test]
fn the_engine_has_the_wal_reset_fix() {
    let store = Store::open_in_memory().unwrap();
    let version: String = store
        .connection()
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .unwrap();
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
    assert!(parts.as_slice() >= WAL_RESET_FIX.as_slice(), "{version}");
}

#[test]
fn a_database_file_keeps_the_disk_settings_the_app_relies_on() {
    let dir = std::env::temp_dir().join(format!("mrk-sqlite-engine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(&dir.join("live.sqlite")).unwrap();
    let mode: String = store
        .connection()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    // FULL: every commit is synced. `fullfsync` is off until `Store::write_to_disk` asks for it; the
    // app keeps `checkpoint_fullfsync` on, so that a checkpoint doesn't undo what that one waited for.
    for (pragma, expected) in [
        ("synchronous", 2),
        ("fullfsync", 0),
        ("checkpoint_fullfsync", 1),
        ("secure_delete", 1),
    ] {
        let value: i64 = store
            .connection()
            .query_row(&format!("PRAGMA {pragma}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(value, expected, "{pragma}");
    }
    store.close().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
