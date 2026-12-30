//! M9 backup reminder acceptance tests (REQ-910, DEC-961, DEC-963): the last backup's day and
//! whether a reminder is due, end to end through the HTTP shell on a real database file. Written
//! from the brief before the code.
//!
//! "Today" and the time changes are stamped with are fixed by the test hooks `App::set_today` and
//! `App::set_now_ms`; every other step is an HTTP call. The change log, which no command exposes,
//! is counted in the file, and one test holds the file's write lock as another program could.

use std::io::{Read, Write as _};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use mr_krabs_core::App;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::journey_support::{TempDir, post, str_of};
use crate::router;

const PASS: &str = "correct horse battery staple";
const MAGIC: &[u8] = b"mrkrabs-backup\n";

// ───────────────────────────── helpers ─────────────────────────────

/// The app on a database file, with a clock the test moves.
struct Mac {
    core: Arc<Mutex<App>>,
    http: Router,
}

impl Mac {
    fn open(db: &FsPath, day: &str) -> Self {
        let core = Arc::new(Mutex::new(App::open(db).unwrap()));
        let http = router(core.clone());
        let mac = Self { core, http };
        mac.set_day(day);
        mac
    }

    /// It is noon (UTC) of `day` from now on.
    fn set_day(&self, day: &str) {
        let noon: jiff::Timestamp = format!("{day}T12:00:00Z").parse().unwrap();
        let mut app = self.core.lock().unwrap();
        app.set_today(Some(day)).unwrap();
        app.set_now_ms(Some(u64::try_from(noon.as_millisecond()).unwrap()));
    }

    /// `backup_status` as `(lastBackup, reminderDue)`.
    async fn status(&self) -> (Value, Value) {
        let s = post(&self.http, "backup_status", json!({})).await;
        (s["lastBackup"].clone(), s["reminderDue"].clone())
    }

    async fn create_household(&self) {
        post(
            &self.http,
            "household_create",
            json!({ "input": {
                "name": "Casa", "myName": "Yo", "baseCurrency": "CLP", "locale": "es-CL"
            } }),
        )
        .await;
    }

    /// Makes a backup in `folder` and returns its file.
    async fn backup(&self, folder: &FsPath) -> PathBuf {
        let dto = post(&self.http, "backup_create", backup_args(folder, PASS)).await;
        folder.join(str_of(&dto, "fileName"))
    }

    async fn restore(&self, file: &FsPath) {
        post(
            &self.http,
            "backup_restore",
            json!({ "input": { "path": file.display().to_string(), "passphrase": PASS } }),
        )
        .await;
    }

    /// `backup_create` must be refused.
    async fn backup_refused(&self, folder: &FsPath, passphrase: &str) {
        let args = backup_args(folder, passphrase);
        let req = Request::post("/api/invoke/backup_create")
            .header("content-type", "application/json")
            .body(Body::from(args.to_string()))
            .unwrap();
        let answer = self.http.clone().oneshot(req).await.unwrap();
        assert_ne!(answer.status(), StatusCode::OK);
    }
}

fn backup_args(folder: &FsPath, passphrase: &str) -> Value {
    json!({ "input": { "folder": folder.display().to_string(), "passphrase": passphrase } })
}

fn answer(day: &str, due: bool) -> (Value, Value) {
    (json!(day), json!(due))
}

fn none_recorded(due: bool) -> (Value, Value) {
    (Value::Null, json!(due))
}

/// A database file and a backups folder in a fresh directory.
struct Place {
    dir: TempDir,
    db: PathBuf,
    backups: PathBuf,
}

fn place(name: &str) -> Place {
    let dir = TempDir::new(name);
    let db = dir.0.join("data").join("mrkrabs.sqlite");
    let backups = dir.0.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    Place { dir, db, backups }
}

/// A household created on 2026-10-01, on that day.
async fn household(p: &Place) -> Mac {
    let mac = Mac::open(&p.db, "2026-10-01");
    mac.create_household().await;
    mac
}

/// A folder whose path leaves no room for a file name, so every write into it fails for any user
/// (permissions would not stop root, which Docker runs the tests as).
fn folder_that_takes_no_file(under: &FsPath) -> PathBuf {
    let path_max = if cfg!(target_os = "linux") {
        4096
    } else {
        1024
    };
    let mut folder = under.canonicalize().unwrap();
    loop {
        let left = path_max - 10 - folder.as_os_str().len();
        if left < 2 {
            break;
        }
        folder.push("d".repeat((left - 1).min(200)));
    }
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

// ───────────────────────────── the day and the 30 days ─────────────────────────────

/// Tracer bullet: after a backup its day is known and no reminder is due; 31 days later the day
/// is the same and the reminder is due.
#[tokio::test]
async fn req910_a_backup_is_dated_and_a_reminder_is_due_31_days_later() {
    let p = place("r1-tracer");
    let mac = household(&p).await;
    mac.set_day("2026-11-10");
    mac.backup(&p.backups).await;
    assert_eq!(mac.status().await, answer("2026-11-10", false));
    mac.set_day("2026-12-11");
    assert_eq!(mac.status().await, answer("2026-11-10", true));
}

/// 30 days after the last backup the reminder is not due yet.
#[tokio::test]
async fn req910_no_reminder_on_day_30() {
    let p = place("r1-day30");
    let mac = household(&p).await;
    mac.set_day("2026-11-10");
    mac.backup(&p.backups).await;
    mac.set_day("2026-12-10");
    assert_eq!(mac.status().await, answer("2026-11-10", false));
}

/// A second backup replaces the day, and the reminder is no longer due.
#[tokio::test]
async fn req910_a_second_backup_replaces_the_day() {
    let p = place("r1-second");
    let mac = household(&p).await;
    mac.set_day("2026-10-05");
    mac.backup(&p.backups).await;
    mac.set_day("2026-12-20");
    assert_eq!(mac.status().await, answer("2026-10-05", true));
    mac.backup(&p.backups).await;
    assert_eq!(mac.status().await, answer("2026-12-20", false));
}

/// The day is still there after the database is closed and opened again right after the backup.
#[tokio::test]
async fn req910_the_day_survives_closing_the_app() {
    let p = place("r1-reopen");
    let mac = household(&p).await;
    mac.set_day("2026-11-10");
    mac.backup(&p.backups).await;
    drop(mac);
    let again = Mac::open(&p.db, "2026-11-11");
    assert_eq!(again.status().await, answer("2026-11-10", false));
}

/// With no recorded backup the 30 days count from this Mac's first change, here the household's
/// creation. Later changes don't move it, and before a household nothing is ever due.
#[tokio::test]
async fn req910_without_a_backup_the_days_count_from_the_first_change() {
    let p = place("r1-never");
    let mac = Mac::open(&p.db, "2026-08-01");
    assert_eq!(mac.status().await, none_recorded(false));
    mac.set_day("2026-10-01");
    assert_eq!(mac.status().await, none_recorded(false));
    mac.create_household().await;
    mac.set_day("2026-10-20");
    post(
        &mac.http,
        "account_create",
        json!({ "input": { "name": "Cuenta corriente", "kind": "checking", "currency": "CLP" } }),
    )
    .await;
    mac.set_day("2026-10-31");
    assert_eq!(mac.status().await, none_recorded(false));
    mac.set_day("2026-11-01");
    assert_eq!(mac.status().await, none_recorded(true));
}

/// After a restore the day is the one the restored backup was made on: not the restore's, nor
/// the replaced database's.
#[tokio::test]
async fn req910_after_a_restore_the_day_is_the_restored_backups_own() {
    let p = place("r1-restore");
    let mac = household(&p).await;
    mac.set_day("2026-10-25");
    let old = mac.backup(&p.backups).await;
    mac.set_day("2026-11-10");
    mac.backup(&p.backups).await;
    mac.set_day("2026-11-12");
    assert_eq!(mac.status().await, answer("2026-11-10", false));
    mac.restore(&old).await;
    assert_eq!(mac.status().await, answer("2026-10-25", false));
    mac.set_day("2026-11-25");
    assert_eq!(mac.status().await, answer("2026-10-25", true));
}

// ───────────────────────────── edge cases ─────────────────────────────

/// A backup that fails (no folder, a short passphrase, a write error) leaves the day as it was.
#[tokio::test]
async fn edge_a_failed_backup_leaves_the_day_as_it_was() {
    let p = place("r1-failed");
    let mac = household(&p).await;
    let missing = p.dir.0.join("no-such-folder");
    let full = folder_that_takes_no_file(&p.dir.0);
    mac.backup_refused(&missing, PASS).await;
    mac.backup_refused(&p.backups, "corta").await;
    mac.backup_refused(&full, PASS).await;
    assert_eq!(mac.status().await, none_recorded(false));

    mac.set_day("2026-10-05");
    mac.backup(&p.backups).await;
    mac.set_day("2026-11-20");
    mac.backup_refused(&missing, PASS).await;
    mac.backup_refused(&p.backups, "corta").await;
    mac.backup_refused(&full, PASS).await;
    assert_eq!(mac.status().await, answer("2026-10-05", true));
}

/// Set in the child process of the test below: the file its subscriber writes every log line to.
const LOG_CHILD: &str = "MRK_R1_LOG_CAPTURE";

/// The backup file is written but its day can't be saved (another program holds the database's
/// write lock): the backup still succeeds, and a warning says so without a path, a file name or
/// the passphrase. It reruns itself in a child process, where a global subscriber sees every line
/// (`backup_acceptance`'s logging test says why).
#[tokio::test]
async fn edge_a_day_that_cannot_be_saved_does_not_fail_the_backup() {
    if let Some(out) = std::env::var_os(LOG_CHILD) {
        return unsaved_day_scenario(PathBuf::from(out)).await;
    }
    let dir = TempDir::new("r1-logs-parent");
    let out = dir.0.join("logs.txt");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "backup_reminder_acceptance::edge_a_day_that_cannot_be_saved_does_not_fail_the_backup",
            "--exact",
            "--test-threads=1",
        ])
        .env(LOG_CHILD, &out)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "the scenario failed: {}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    let logs = std::fs::read_to_string(&out).unwrap();
    assert!(
        logs.lines()
            .any(|l| l.contains("WARN") && l.contains("backup")),
        "no warning that the day was not saved: {logs}"
    );
    let private = std::fs::read_to_string(out.with_extension("private")).unwrap();
    for secret in private.lines() {
        let leak = logs.lines().find(|l| l.contains(secret));
        assert!(leak.is_none(), "{secret:?} logged in: {leak:?}");
    }
}

/// The child's half. What no log line may hold goes to `out.private`.
async fn unsaved_day_scenario(out: PathBuf) {
    let p = place("r1-unsaved");
    let mac = household(&p).await;
    mac.set_day("2026-10-05");
    mac.backup(&p.backups).await;
    mac.set_day("2026-10-20");
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .without_time()
        .with_writer(Mutex::new(std::fs::File::create(&out).unwrap()))
        .init();
    let other = rusqlite::Connection::open(&p.db).unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let file = mac.backup(&p.backups).await;
    other.execute_batch("ROLLBACK;").unwrap();
    drop(other);

    assert!(std::fs::read(&file).unwrap().starts_with(MAGIC));
    assert_eq!(mac.status().await, answer("2026-10-05", false));
    // The file knows its own day all the same.
    mac.restore(&file).await;
    assert_eq!(mac.status().await, answer("2026-10-20", false));

    let private = [
        PASS.to_owned(),
        p.dir.0.display().to_string(),
        file.file_name().unwrap().to_string_lossy().into_owned(),
    ];
    std::fs::write(out.with_extension("private"), private.join("\n")).unwrap();
}

/// A last backup dated after today (the clock was moved back) is not overdue.
#[tokio::test]
async fn edge_a_backup_dated_after_today_is_not_due() {
    let p = place("r1-future");
    let mac = household(&p).await;
    mac.set_day("2027-06-01");
    mac.backup(&p.backups).await;
    mac.set_day("2026-12-01");
    assert_eq!(mac.status().await, answer("2027-06-01", false));
}

/// A file made before this feature carries no day. Restoring it leaves "no recorded backup",
/// counted from this Mac's first change in that database, whatever the replaced one had.
#[tokio::test]
async fn edge_restoring_a_file_without_a_day_leaves_no_recorded_backup() {
    let p = place("r1-old-file");
    let mac = household(&p).await;
    mac.set_day("2026-10-05");
    let file = mac.backup(&p.backups).await;
    let undated = without_local_settings(&p, &file);
    assert_eq!(mac.status().await, answer("2026-10-05", false));

    mac.set_day("2026-10-31");
    mac.restore(&undated).await;
    assert_eq!(mac.status().await, none_recorded(false));
    mac.set_day("2026-11-01");
    assert_eq!(mac.status().await, none_recorded(true));
}

/// `file` with its database's device-local settings emptied, as a file made before this feature.
fn without_local_settings(p: &Place, file: &FsPath) -> PathBuf {
    let bytes = std::fs::read(file).unwrap();
    let header_end = MAGIC.len()
        + bytes[MAGIC.len()..]
            .iter()
            .position(|b| *b == b'\n')
            .unwrap()
        + 1;
    let secret = || age::secrecy::SecretString::from(PASS.to_owned());

    let identity = age::scrypt::Identity::new(secret());
    let mut plain = Vec::new();
    age::Decryptor::new(&bytes[header_end..])
        .unwrap()
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .unwrap()
        .read_to_end(&mut plain)
        .unwrap();
    let work = p.dir.0.join("work.sqlite");
    std::fs::write(&work, plain).unwrap();
    let db = rusqlite::Connection::open(&work).unwrap();
    db.execute("DELETE FROM local_setting", []).unwrap();
    let clean = p.dir.0.join("clean.sqlite");
    db.execute("VACUUM INTO ?1", [clean.display().to_string()])
        .unwrap();

    let mut out = bytes[..header_end].to_vec();
    let mut writer = age::Encryptor::with_user_passphrase(secret())
        .wrap_output(&mut out)
        .unwrap();
    writer.write_all(&std::fs::read(&clean).unwrap()).unwrap();
    writer.finish().unwrap();
    let undated = p.backups.join("undated.mrkbackup");
    std::fs::write(&undated, out).unwrap();
    undated
}

/// Recording a backup adds nothing to the change log, so nothing about it is ever synced.
#[tokio::test]
async fn edge_recording_a_backup_logs_no_change() {
    let p = place("r1-no-change");
    let mac = household(&p).await;
    let changes = || -> i64 {
        rusqlite::Connection::open(&p.db)
            .unwrap()
            .query_row("SELECT count(*) FROM change_log", [], |r| r.get(0))
            .unwrap()
    };
    let before = changes();
    mac.set_day("2026-10-05");
    mac.backup(&p.backups).await;
    assert_eq!(mac.status().await, answer("2026-10-05", false));
    assert_eq!(changes(), before);
}

/// A stored day that is no date (a damaged row) counts as none recorded: the reminder still comes.
#[tokio::test]
async fn edge_a_damaged_day_counts_as_none_recorded() {
    let p = place("r1-damaged");
    let mac = household(&p).await;
    mac.set_day("2026-10-05");
    mac.backup(&p.backups).await;
    let damaged = rusqlite::Connection::open(&p.db)
        .unwrap()
        .execute(
            "UPDATE local_setting SET value = 'x' WHERE key = 'backup.last_day'",
            [],
        )
        .unwrap();
    assert_eq!(damaged, 1);
    assert_eq!(mac.status().await, none_recorded(false));
    mac.set_day("2026-11-01");
    assert_eq!(mac.status().await, none_recorded(true));
}

/// Set in the child process of the test below.
const ZONE_CHILD: &str = "MRK_R1_TIME_ZONE";

/// The first change counts on its civil date here, not in UTC: 22:00 in Chile is already the next
/// day in UTC. It reruns itself in a child process, whose time zone it can fix.
#[tokio::test]
async fn edge_the_first_change_counts_on_this_macs_own_date() {
    if std::env::var_os(ZONE_CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "backup_reminder_acceptance::edge_the_first_change_counts_on_this_macs_own_date",
                "--exact",
                "--test-threads=1",
            ])
            .env(ZONE_CHILD, "1")
            // Three hours behind UTC, written as a rule: it needs no time zone files.
            .env("TZ", "<-03>3")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{out}");
        assert!(out.contains("1 passed"), "the child ran no test: {out}");
        return;
    }
    let p = place("r1-zone");
    let mac = Mac::open(&p.db, "2026-10-01");
    let ten_at_night: jiff::Timestamp = "2026-10-01T22:00:00-03:00".parse().unwrap();
    let ms = u64::try_from(ten_at_night.as_millisecond()).unwrap();
    mac.core.lock().unwrap().set_now_ms(Some(ms));
    mac.create_household().await;
    mac.set_day("2026-10-31");
    assert_eq!(mac.status().await, none_recorded(false));
    mac.set_day("2026-11-01");
    assert_eq!(mac.status().await, none_recorded(true));
}
