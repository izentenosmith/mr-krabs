//! Backups and restores, over a database with a key and one without.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use axum::http::StatusCode;
use mrk_store::Store;
use serde_json::{Value, json};

use super::{
    FIRST_ENTRIES, KEY, OTHER_KEY, files, has, is_plain, key, open, power_cut, serve, text,
};
use crate::backup_acceptance::{
    FORGED_COST, Fixture, MARKER, PASS, REFUSALS, SQLITE_MAGIC, age_decrypt, backup, backups_dir,
    call, descriptions, edited_copy, expense, fixture_with, forge_at, older_schema_db,
    over_an_encrypted_database, pre_restore_files, previous_schema, refused, restore_args, split,
    strays,
};
use crate::journey_support::{TempDir, post, str_of};

const LATER: &str = "Despues-del-respaldo-E1";
const GIB: u64 = 1 << 30;

fn data_of(f: &Fixture) -> &FsPath {
    f.db.parent().unwrap()
}

/// The database inside a backup, as `age` alone gives it.
fn payload(file: &FsPath) -> (Value, Vec<u8>) {
    let bytes = std::fs::read(file).unwrap();
    let (header, stream) = split(&bytes);
    (header, age_decrypt(stream, PASS))
}

fn header_at(schema: u32) -> Value {
    json!({ "format": 1, "schemaVersion": schema, "appVersion": "0.1.0" })
}

/// Criterion 5. It is read by an SQLite that was given no key.
#[tokio::test]
async fn a_backup_of_an_encrypted_database_is_format_1_with_its_day_and_restores() {
    let f = fixture_with("e1-backup", Some(KEY)).await;
    f.core
        .lock()
        .unwrap()
        .set_today(Some("2026-11-21"))
        .unwrap();
    let (file, dto) = backup(&f, &backups_dir(&f)).await;
    let (header, plain) = payload(&file);
    assert_eq!(header["format"], 1);
    assert_eq!(header["schemaVersion"], dto["schemaVersion"]);
    assert!(plain.starts_with(SQLITE_MAGIC));

    let path = f.dir.0.join("decrypted.sqlite");
    std::fs::write(&path, plain).unwrap();
    let outside = rusqlite::Connection::open(&path).unwrap();
    let read = |sql: &str| {
        outside
            .query_row(sql, [], |r| r.get::<_, String>(0))
            .unwrap()
    };
    assert_eq!(read("PRAGMA integrity_check"), "ok");
    assert_eq!(
        read("SELECT value FROM local_setting WHERE key = 'backup.last_day'"),
        "2026-11-21"
    );
    assert_eq!(
        read("SELECT description FROM journal_entry WHERE description <> ''"),
        MARKER
    );
    let version: u32 = outside
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(header["schemaVersion"], version);

    expense(&f, LATER, "1.000").await;
    post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    assert_eq!(descriptions(&f.app).await, FIRST_ENTRIES);
}

/// Criterion 6.
#[tokio::test]
async fn a_restore_into_an_encrypted_database_stays_encrypted_and_the_app_goes_on() {
    let f = fixture_with("e1-restore", Some(KEY)).await;
    let (file, _) = backup(&f, &backups_dir(&f)).await;
    expense(&f, LATER, "1.000").await;
    let live = descriptions(&f.app).await;
    let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;

    // It reads and writes with the key it had.
    assert_eq!(descriptions(&f.app).await, FIRST_ENTRIES);
    expense(&f, "Despues-de-restaurar-E1", "2.000").await;
    let restored = descriptions(&f.app).await;
    assert_eq!(restored.len(), 3);

    assert_eq!(strays(data_of(&f)), Vec::<String>::new());
    for (name, bytes) in files(data_of(&f)) {
        assert!(!is_plain(&bytes, MARKER), "{name} can be read");
    }
    let place = f.dir.0.join("cut");
    power_cut(data_of(&f), &place);
    let copy = place.join(str_of(&dto, "preRestoreFileName"));
    for (path, content) in [(place.join("mrkrabs.sqlite"), restored), (copy, live)] {
        for wrong in [None, Some(OTHER_KEY)] {
            assert!(open(&path, wrong).is_err());
        }
        assert_eq!(descriptions(&serve(&path, Some(KEY))).await, content);
    }
}

/// Criterion 7. The contrast is the pre-restore copy of a database with a key.
#[tokio::test]
async fn a_restore_into_a_database_without_a_key_is_as_before() {
    for bytes in [None, Some(KEY)] {
        let f = fixture_with("e1-as-before", bytes).await;
        let (file, _) = backup(&f, &backups_dir(&f)).await;
        expense(&f, LATER, "1.000").await;
        let live = descriptions(&f.app).await;
        let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
        assert_eq!(descriptions(&f.app).await, FIRST_ENTRIES);
        assert_eq!(dto["schemaVersion"], dto["backupSchemaVersion"]);
        let name = str_of(&dto, "preRestoreFileName");
        assert_eq!(pre_restore_files(data_of(&f)), [name]);
        assert_eq!(strays(data_of(&f)), Vec::<String>::new());

        let copy = data_of(&f).join(name);
        assert_eq!(open(&copy, None).is_ok(), bytes.is_none());
        assert_eq!(descriptions(&serve(&copy, bytes)).await, live);
    }
}

/// Criterion 8: every combination that the versions so far could write, at two ends of the cost.
#[tokio::test]
async fn every_backup_shape_so_far_restores_into_an_encrypted_database() {
    let f = fixture_with("e1-shapes", Some(KEY)).await;
    let latest = previous_schema() + 1;
    for (schema, mode, cost) in [
        (latest, "WAL", 13),
        (latest, "DELETE", 20),
        (previous_schema(), "WAL", FORGED_COST),
        (previous_schema(), "DELETE", 13),
        (3, "WAL", FORGED_COST),
        (3, "DELETE", FORGED_COST),
    ] {
        let what = format!("schema {schema}, {mode}, cost {cost}");
        let snapshot = f.dir.0.join(format!("{schema}-{mode}.sqlite"));
        older_schema_db(&snapshot, schema);
        let c = rusqlite::Connection::open(&snapshot).unwrap();
        let set = format!("PRAGMA journal_mode = {mode}");
        c.query_row(&set, [], |_| Ok(())).unwrap();
        c.close().unwrap();
        let bytes = std::fs::read(&snapshot).unwrap();
        assert_eq!(bytes[18] == 2, mode == "WAL", "{what}");

        let name = format!("{schema}-{mode}.mrkbackup");
        let file = forge_at(&backups_dir(&f), &name, &header_at(schema), &bytes, cost);
        let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
        assert_eq!(dto["backupSchemaVersion"], schema, "{what}");
        assert_eq!(dto["schemaVersion"], latest, "{what}");
        let boot = post(&f.app, "app_bootstrap", json!({})).await;
        assert_eq!(boot["household"]["name"], "Casa previa", "{what}");
        let live = std::fs::read(&f.db).unwrap();
        assert!(!is_plain(&live, "Casa previa"), "{what}");
    }
}

/// Keeps open every file that appears in a folder, so that one deleted a moment later can still be
/// read at the end.
struct Watched {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Vec<(String, File)>>,
}

impl Watched {
    fn new(folder: PathBuf) -> Self {
        Self::except(folder, BTreeSet::new())
    }

    /// Only the files that appear from now on.
    fn from_now(folder: PathBuf) -> Self {
        let there = std::fs::read_dir(&folder).unwrap().flatten();
        let there = there.filter_map(|e| Some(e.metadata().ok()?.ino()));
        let there = there.collect();
        Self::except(folder, there)
    }

    fn except(folder: PathBuf, mut seen: BTreeSet<u64>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut kept = Vec::new();
            loop {
                let is_last = stopped.load(Ordering::SeqCst);
                for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                    // It may be gone already.
                    let Ok(about) = entry.metadata() else {
                        continue;
                    };
                    if !about.is_file() || !seen.insert(about.ino()) {
                        continue;
                    }
                    if let Ok(file) = File::open(entry.path()) {
                        kept.push((entry.file_name().to_string_lossy().into_owned(), file));
                    }
                }
                if is_last {
                    return kept;
                }
            }
        });
        Self { stop, thread }
    }

    /// The names of the files that could be read without a key.
    fn plain(self, marker: &str) -> Vec<String> {
        self.stop.store(true, Ordering::SeqCst);
        let kept = self.thread.join().unwrap();
        let plain = kept.into_iter().filter_map(|(name, mut file)| {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            is_plain(&bytes, marker).then_some(name)
        });
        plain.collect()
    }
}

/// Criterion 9. SQLite's own temporary files have no name, so nothing here can see them.
#[tokio::test]
async fn no_step_of_a_backup_or_a_restore_leaves_a_plain_copy() {
    const SEEN: &str = "Marcador-sintetico-E1-pasos";
    for bytes in [Some(KEY), None] {
        let f = fixture_with("e1-steps", bytes).await;
        expense(&f, SEEN, "3.000").await;
        let folder = backups_dir(&f);
        let folders = [data_of(&f).to_owned(), folder.clone()];

        let watched = folders.clone().map(Watched::new);
        let temporary = Watched::from_now(std::env::temp_dir());
        let (file, _) = backup(&f, &folder).await;
        let in_backup: Vec<String> = watched.into_iter().flat_map(|w| w.plain(SEEN)).collect();

        let watched = folders.map(Watched::new);
        post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
        let in_restore: Vec<String> = watched.into_iter().flat_map(|w| w.plain(SEEN)).collect();

        // Other tests' files are there too, and none of them holds this text.
        temporary.stop.store(true, Ordering::SeqCst);
        for (name, mut file) in temporary.thread.join().unwrap() {
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            assert!(!has(&content, SEEN.as_bytes()), "temporary folder: {name}");
        }

        let is_live = |name: &str| name.starts_with("mrkrabs.sqlite");
        let is_restored = |name: &str| {
            name.starts_with("mrkrabs.pre-restore-") || name.starts_with("mrkrabs.restore-")
        };
        if bytes.is_some() {
            assert_eq!((in_backup, in_restore), (vec![], vec![]));
        } else {
            // The live file of a database without a key is plain, and so is what takes its place.
            assert!(in_backup.iter().any(|n| is_live(n)), "nothing was seen");
            assert!(in_backup.iter().all(|n| is_live(n)), "{in_backup:?}");
            let allowed = |n: &String| is_live(n) || is_restored(n);
            assert!(in_restore.iter().all(allowed), "{in_restore:?}");
        }
    }
}

/// Criterion 12: the refusals of the suite, again.
#[test]
fn every_refusal_leaves_an_encrypted_live_file_as_it_was() {
    for case in REFUSALS {
        over_an_encrypted_database(KEY, case);
    }
}

/// Criterion 15. The files are sparse: they say they are large and take no space.
#[tokio::test]
async fn a_database_or_a_backup_over_1_gib_is_refused_and_the_live_file_stays() {
    let f = fixture_with("e1-large", Some(KEY)).await;
    let folder = backups_dir(&f);
    let (small, _) = backup(&f, &folder).await;
    let live = std::fs::read(&f.db).unwrap();
    // `age` adds 16 bytes to every 64 KiB.
    let at_limit = GIB + GIB / 4096;
    let large = folder.join("large.mrkbackup");
    for (size, code) in [
        (at_limit + (1 << 20), "BACKUP_INVALID"),
        // The contrast: under the limit it is read, and it is damaged.
        (at_limit - (1 << 20), "BACKUP_PASSPHRASE"),
    ] {
        std::fs::copy(&small, &large).unwrap();
        File::options()
            .write(true)
            .open(&large)
            .unwrap()
            .set_len(size)
            .unwrap();
        refused(&f.app, "backup_restore", restore_args(&large, PASS), code).await;
        assert!(
            std::fs::read(&f.db).unwrap() == live,
            "{code}: the live file changed"
        );
        assert_eq!(strays(data_of(&f)), Vec::<String>::new());
    }

    // One page over the limit, in a database without a key: its header can be written here.
    let f = fixture_with("e1-large", None).await;
    let (dir, db) = (f.dir, f.db);
    drop((f.app, f.core));
    let pages = u32::try_from(GIB / 4096).unwrap() + 1;
    let mut header = std::fs::read(&db).unwrap();
    assert_eq!(header[16..18], [0x10, 0x00], "not in pages of 4 KiB");
    header[28..32].copy_from_slice(&pages.to_be_bytes());
    std::fs::write(&db, &header).unwrap();
    let size = u64::from(pages) * 4096;
    File::options()
        .write(true)
        .open(&db)
        .unwrap()
        .set_len(size)
        .unwrap();
    let app = serve(&db, None);
    assert_eq!(descriptions(&app).await, FIRST_ENTRIES);
    let folder = dir.0.join("none");
    std::fs::create_dir(&folder).unwrap();
    let input = json!({ "folder": folder.display().to_string(), "passphrase": PASS });
    fails(&app, "backup_create", json!({ "input": input })).await;
    assert_eq!(files(&folder).len(), 0);
    assert_eq!(std::fs::metadata(&db).unwrap().len(), size);
    assert_eq!(descriptions(&app).await, FIRST_ENTRIES);
}

/// A copy of `file` that asks for a scrypt cost of 2^`cost`.
fn asking_for(file: &FsPath, cost: u8) -> PathBuf {
    let mut bytes = std::fs::read(file).unwrap();
    let written = format!(" {FORGED_COST}\n");
    let at = bytes.windows(4).position(|w| w == written.as_bytes());
    let at = at.expect("the cost ends the recipient's line");
    bytes[at..at + 4].copy_from_slice(format!(" {cost}\n").as_bytes());
    let to = file.with_extension(format!("at-{cost}"));
    std::fs::write(&to, bytes).unwrap();
    to
}

/// Criterion 16 (X-922/F8), for the cost over the limit. The one at the limit takes 4 GiB of memory:
/// see [`a_backup_at_the_scrypt_limit_restores`].
#[tokio::test]
async fn a_backup_over_the_scrypt_limit_is_refused_by_the_restore() {
    let f = fixture_with("e1-cost", Some(KEY)).await;
    let folder = backups_dir(&f);
    let (genuine, _) = backup(&f, &folder).await;
    let (header, plain) = payload(&genuine);
    let cheap = forge_at(&folder, "cheap.mrkbackup", &header, &plain, FORGED_COST);
    let live = std::fs::read(&f.db).unwrap();
    let over = restore_args(&asking_for(&cheap, 23), PASS);
    refused(&f.app, "backup_restore", over, "BACKUP_PASSPHRASE").await;
    assert!(
        std::fs::read(&f.db).unwrap() == live,
        "the live file changed"
    );
    // The contrast: the same file at its own cost.
    post(&f.app, "backup_restore", restore_args(&cheap, PASS)).await;
}

#[tokio::test]
#[ignore = "takes 4 GiB of memory: run it alone, with --release"]
async fn a_backup_at_the_scrypt_limit_restores() {
    let f = fixture_with("e1-cost-limit", Some(KEY)).await;
    let folder = backups_dir(&f);
    let (genuine, _) = backup(&f, &folder).await;
    let (header, plain) = payload(&genuine);
    let costly = forge_at(&folder, "costly.mrkbackup", &header, &plain, 22);
    post(&f.app, "backup_restore", restore_args(&costly, PASS)).await;
}

/// Criterion 22, agreed with M8 (REQ-813): the restored copy ends its pairing before it goes live,
/// and that has to be in the file.
#[tokio::test]
async fn a_restore_ends_the_pairing_in_the_encrypted_file_that_goes_live() {
    let f = fixture_with("e1-pairing", Some(KEY)).await;
    let folder = backups_dir(&f);
    let (genuine, _) = backup(&f, &folder).await;
    let (header, plain) = payload(&genuine);
    let source = f.dir.0.join("genuine.sqlite");
    std::fs::write(&source, plain).unwrap();
    let paired = edited_copy(
        &source,
        &f.dir.0,
        "INSERT INTO device (id, name, is_local, paired_at) VALUES \
         ('0190d000-0000-7000-8000-0000000000bb', 'Mac inventado', 0, '2026-11-01T12:00:00Z');",
    );
    let file = forge_at(&folder, "paired.mrkbackup", &header, &paired, FORGED_COST);
    post(&f.app, "backup_restore", restore_args(&file, PASS)).await;

    let place = f.dir.0.join("cut");
    power_cut(data_of(&f), &place);
    let db = place.join("mrkrabs.sqlite");
    let others = "SELECT count(*) || '/' || count(revoked_at) FROM device WHERE is_local = 0";
    assert_eq!(text(&open(&db, Some(KEY)).unwrap(), others), "1/1");
    let status = post(&serve(&db, Some(KEY)), "sync_status", json!({})).await;
    assert_eq!(status, json!({ "pairedMac": null, "problem": "pairAgain" }));
}

/// The command answers the generic error.
async fn fails(app: &axum::Router, command: &str, args: Value) {
    let (status, answer) = call(app, command, args).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
    assert_eq!(answer["code"], "INTERNAL");
}

/// Adds a text that takes several pages, and gives it back.
fn add_long_text(store: &Store) -> String {
    let long = "texto-largo-sintetico ".repeat(500);
    let sql = "INSERT INTO local_setting (key, value) VALUES ('e1-largo', ?1)";
    store.connection().execute(sql, [&long]).unwrap();
    long
}

fn last_page(store: &Store, table: &str, kind: &str) -> usize {
    let sql = format!(
        "SELECT pageno FROM dbstat WHERE name = '{table}' AND pagetype = '{kind}'
         ORDER BY path DESC LIMIT 1"
    );
    text(store, &sql).parse().unwrap()
}

/// Changes one bit of a page of a database's file.
fn damage(file: &mut [u8], page: usize) {
    file[(page - 1) * 4096 + 100] ^= 1;
}

/// Criterion 23 (X-932). The engine can give a page that fails its check as zeros, with no error.
/// Where that is a page of a table, SQLite sees that it is damaged. The last page of a long text
/// has nothing that SQLite checks, so there the zeros would go into the backup as if they were data.
#[tokio::test]
async fn a_damaged_page_makes_the_backup_fail_and_leaves_no_file() {
    let f = fixture_with("e1-damaged", Some(KEY)).await;
    let (dir, db) = (f.dir, f.db);
    drop((f.app, f.core));
    let store = open(&db, Some(KEY)).unwrap();
    let long = add_long_text(&store);
    let of_a_table = last_page(&store, "journal_entry", "leaf");
    let of_a_text = last_page(&store, "local_setting", "overflow");
    store.close().unwrap();
    let whole = std::fs::read(&db).unwrap();

    for (what, page) in [
        ("whole", None),
        ("table", Some(of_a_table)),
        ("text", Some(of_a_text)),
    ] {
        let mut bytes = whole.clone();
        if let Some(page) = page {
            damage(&mut bytes, page);
        }
        let place = dir.0.join(what);
        let folder = place.join("copies");
        std::fs::create_dir_all(&folder).unwrap();
        let data = place.join("data");
        std::fs::create_dir(&data).unwrap();
        let live = data.join("mrkrabs.sqlite");
        std::fs::write(&live, bytes).unwrap();

        let app = serve(&live, Some(KEY));
        let input = json!({ "folder": folder.display().to_string(), "passphrase": PASS });
        let (status, answer) = call(&app, "backup_create", json!({ "input": input })).await;
        let last = post(&app, "backup_status", json!({})).await["lastBackup"].clone();
        assert_eq!(strays(&data), Vec::<String>::new(), "{what}");
        if page.is_some() {
            assert_eq!(
                status,
                StatusCode::INTERNAL_SERVER_ERROR,
                "{what}: {answer}"
            );
            assert_eq!(answer["code"], "INTERNAL", "{what}");
            assert_eq!(files(&folder).len(), 0, "{what}: a file was left");
            assert_eq!(last, Value::Null, "{what}: it counts as a backup");
            continue;
        }
        // The contrast: undamaged, it has the whole text.
        assert_eq!(status, StatusCode::OK, "{what}: {answer}");
        let (_, plain) = payload(&folder.join(str_of(&answer, "fileName")));
        let path = place.join("decrypted.sqlite");
        std::fs::write(&path, plain).unwrap();
        let sql = "SELECT value FROM local_setting WHERE key = 'e1-largo'";
        assert!(text(&open(&path, None).unwrap(), sql) == long, "{what}");
    }
}

/// Criterion 24 (N-917). The copy that a restore keeps of the live file would hold the zeros too.
#[tokio::test]
async fn a_restore_over_a_damaged_page_is_refused_and_the_live_file_stays() {
    let f = fixture_with("e1-over-damaged", Some(KEY)).await;
    let (file, _) = backup(&f, &backups_dir(&f)).await;
    expense(&f, LATER, "1.000").await;
    let live = descriptions(&f.app).await;
    let (_dir, db) = (f.dir, f.db);
    drop((f.app, f.core));
    let store = open(&db, Some(KEY)).unwrap();
    add_long_text(&store);
    let page = last_page(&store, "local_setting", "overflow");
    store.close().unwrap();
    let whole = std::fs::read(&db).unwrap();
    let mut damaged = whole.clone();
    damage(&mut damaged, page);
    std::fs::write(&db, damaged).unwrap();

    let data = db.parent().unwrap();
    let app = serve(&db, Some(KEY));
    let args = restore_args(&file, PASS);
    fails(&app, "backup_restore", args.clone()).await;
    assert_eq!(descriptions(&app).await, live);
    assert_eq!(pre_restore_files(data), Vec::<String>::new());
    assert_eq!(strays(data), Vec::<String>::new());

    // The contrast: undamaged, the same restore works.
    drop(app);
    std::fs::write(&db, whole).unwrap();
    let app = serve(&db, Some(KEY));
    post(&app, "backup_restore", args).await;
    assert_eq!(descriptions(&app).await, FIRST_ENTRIES);
}

/// Criterion 25 (N-917). The check reads the file and not its log, so while a reader keeps the log
/// from being emptied, part of the database can't be checked.
#[tokio::test]
async fn while_the_log_cannot_be_emptied_an_encrypted_database_is_not_copied() {
    for bytes in [Some(KEY), None] {
        let f = fixture_with("e1-log", bytes).await;
        let folder = backups_dir(&f);
        let (file, _) = backup(&f, &folder).await;
        let reader = open(&f.db, bytes).unwrap();
        let read = "BEGIN; SELECT count(*) FROM journal_entry;";
        reader.connection().execute_batch(read).unwrap();
        expense(&f, LATER, "1.000").await;
        let live = descriptions(&f.app).await;

        if bytes.is_some() {
            let before = files(&folder);
            let input = json!({ "folder": folder.display().to_string(), "passphrase": PASS });
            let input = json!({ "input": input });
            fails(&f.app, "backup_create", input).await;
            assert!(files(&folder) == before, "a file was left");
            let args = restore_args(&file, PASS);
            fails(&f.app, "backup_restore", args).await;
            assert_eq!(descriptions(&f.app).await, live);
            assert_eq!(pre_restore_files(data_of(&f)), Vec::<String>::new());
            assert_eq!(strays(data_of(&f)), Vec::<String>::new());
            reader.connection().execute_batch("COMMIT").unwrap();
        }
        // Once the reader is done; and without a key, where nothing is checked, at any time.
        let (file, _) = backup(&f, &folder).await;
        drop(reader);
        expense(&f, "Despues-del-lector-E1", "2.000").await;
        post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
        assert_eq!(descriptions(&f.app).await, live);
    }
}

/// Set in the child process that [`no_log_error_or_panic_holds_the_key`] starts.
const LOG_CHILD: &str = "MRK_E1_LOG_CAPTURE";

/// Criterion 17. In a process of its own, so that one subscriber sees every line at every level, and
/// so that what the engine itself writes to the standard error is read too.
#[tokio::test]
async fn no_log_error_or_panic_holds_the_key() {
    if std::env::var_os(LOG_CHILD).is_some() {
        return log_scenario().await;
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "encrypted_engine_acceptance::backups::no_log_error_or_panic_holds_the_key",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LOG_CHILD, "1")
        .output()
        .unwrap();
    let mut said = String::from_utf8_lossy(&child.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&child.stderr));
    // Its output may hold the key, so a failure doesn't show it.
    assert!(
        child.status.success(),
        "the scenario failed: run it alone with {LOG_CHILD}=1"
    );
    for line in [
        "backup created",
        "backup restored",
        "refused: ",
        "panicked at",
    ] {
        assert!(said.contains(line), "nothing says {line:?}");
    }
    for (whose, key) in [("the key", KEY), ("the wrong key", OTHER_KEY)] {
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let listed = format!("{key:?}");
        let forms = [
            ("text", String::from_utf8(key.to_vec()).unwrap()),
            // Half of it is a leak too.
            ("hex", hex[..32].to_owned()),
            ("upper hex", hex[..32].to_uppercase()),
            ("numbers", listed[1..40].to_owned()),
        ];
        for (form, secret) in forms {
            assert!(!said.contains(&secret), "{whose} was written, as {form}");
        }
    }
}

async fn log_scenario() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .init();
    let f = fixture_with("e1-logs", Some(KEY)).await;
    let (file, _) = backup(&f, &backups_dir(&f)).await;
    post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    call(
        &f.app,
        "backup_restore",
        restore_args(&file, "wrong passphrase"),
    )
    .await;

    let garbage = f.dir.0.join("garbage.sqlite");
    std::fs::write(&garbage, b"no es una base ".repeat(600)).unwrap();
    // A folder can't be opened as a database.
    for path in [&f.db, &garbage, &f.dir.0] {
        let error = open(path, Some(OTHER_KEY)).err().unwrap();
        println!("refused: {error} {error:?}");
        let app = mr_krabs_core::App::open_with_key(path, Some(&key(OTHER_KEY)));
        let error = app.err().unwrap();
        println!("refused: {error} {error:?}");
        let panicked = std::panic::catch_unwind(|| {
            open(path, Some(OTHER_KEY)).map(|_| ()).unwrap();
        });
        assert!(panicked.is_err());
    }
}

/// Criterion 20, for the list; the import's budgets are measured by the import's own tests.
#[tokio::test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
async fn a_page_of_500_takes_a_second_at_most_on_an_encrypted_database() {
    let mut slowest = Vec::new();
    for bytes in [None, Some(KEY)] {
        let f = fixture_with("e1-page", bytes).await;
        let partner = json!({ "displayName": "Pareja Inventada", "color": "member_b" });
        post(&f.app, "member_add", json!({ "input": partner })).await;
        let (checking, category) = (&f.checking, &f.supermarket);
        let seed = format!(
            "BEGIN;
             CREATE TEMP TABLE n AS WITH RECURSIVE c(i) AS
                 (SELECT 0 UNION ALL SELECT i + 1 FROM c WHERE i < 19999) SELECT i FROM c;
             INSERT INTO journal_entry (id,entry_date,kind,description,hlc,hlc_device)
                 SELECT 'e' || i, date('2026-01-01', '+' || (i % 300) || ' days'), 'regular',
                     'COMERCIO FICTICIO ' || (i % 300), 1, 'a' FROM n;
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,
                 hlc_device) SELECT 'a' || i, 'e' || i, 'account', '{checking}', -1000, 'CLP',
                     'cleared', 1, 'a' FROM n;
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,
                 hlc_device) SELECT 'c' || i, 'e' || i, 'category', '{category}', 1000, 'CLP', 1,
                     'a' FROM n;
             INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,
                 hlc_device) SELECT 's' || i || m.id, 'e' || i, m.id, 500, 'CLP', 1, 'a'
                     FROM n JOIN member m WHERE i < 5000;
             COMMIT;"
        );
        let raw = open(&f.db, bytes).unwrap();
        raw.connection().execute_batch(&seed).unwrap();
        drop(raw);
        // As after a start: nothing is in the engine's memory yet.
        let db = f.db.clone();
        let _dir: TempDir = f.dir;
        drop((f.app, f.core));
        let app = serve(&db, bytes);
        let mut query = json!({ "view": "personal", "limit": 500 });
        let mut times = Vec::new();
        for _ in 0..20 {
            let started = Instant::now();
            let page = post(&app, "tx_list", json!({ "query": query })).await;
            times.push(started.elapsed());
            assert_eq!(page["items"].as_array().unwrap().len(), 500);
            query["cursor"] = page["nextCursor"].clone();
        }
        let most = *times.iter().max().unwrap();
        println!(
            "with a key: {}: slowest {most:?}, all {times:?}",
            bytes.is_some()
        );
        slowest.push(most);
    }
    assert!(slowest[1].as_millis() <= 1_000, "{slowest:?}");
}
