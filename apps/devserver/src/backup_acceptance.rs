//! M9 B1 acceptance tests (REQ-903, REQ-904, REQ-905): encrypted backup and restore, end to end
//! through the HTTP shell on a real database file. Written from the brief before the code.
//!
//! The backup file format v1 is a public contract (DEC-902 Q4, read forever): a magic line,
//! one JSON header line, then an `age` (scrypt passphrase) stream of the SQLite snapshot. The
//! tests read and forge files in that format directly, as an outside tool would; everything
//! else goes through `POST /api/invoke/<command>`.

use std::cell::Cell;
use std::io::{Read, Write as _};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mr_krabs_core::{App, DatabaseKey};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::journey_support::{TempDir, clp, find_category, post, serve, str_of};
use crate::router;

const MAGIC: &[u8] = b"mrkrabs-backup\n";
pub const PASS: &str = "correct horse battery staple";
pub const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";
/// The scrypt cost (log2) of the files built here: low, and never timed on this machine (X-920).
pub const FORGED_COST: u8 = 10;
/// The highest scrypt cost (log2) read here, as the app does (DEC-964).
const MAX_COST: u8 = 22;
/// A synthetic description that must never appear in a backup's bytes or in a log line.
pub const MARKER: &str = "Marcador-sintetico-B1";

// ───────────────────────────── helpers ─────────────────────────────

/// `POST /api/invoke/<command>` returning the status and body, whatever the status.
pub async fn call(app: &Router, command: &str, args: Value) -> (StatusCode, Value) {
    let req = Request::post(format!("/api/invoke/{command}"))
        .header("content-type", "application/json")
        .body(Body::from(args.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Asserts a refusal with `code` whose message leaks neither the passphrase nor a path.
pub async fn refused(app: &Router, command: &str, args: Value, code: &str) -> Value {
    let (status, body) = call(app, command, args.clone()).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{command} → {body}"
    );
    assert_eq!(body["code"], code, "{command} → {body}");
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        !message.contains(PASS),
        "passphrase in the error: {message}"
    );
    for p in ["path", "folder", "passphrase"] {
        if let Some(v) = args["input"][p].as_str().filter(|v| v.len() > 3) {
            assert!(!message.contains(v), "{p} in the error: {message}");
        }
    }
    body
}

/// A household with a checking account and one expense, on a fresh file DB.
pub struct Fixture {
    pub dir: TempDir,
    pub db: PathBuf,
    pub core: Arc<Mutex<App>>,
    pub app: Router,
    pub checking: String,
    pub supermarket: String,
}

thread_local! {
    /// The key of the databases that [`fixture`] makes on this thread; `None` is one without.
    static KEY: Cell<Option<[u8; 32]>> = const { Cell::new(None) };
}

/// Runs `case` with every fixture's database encrypted with `key`.
pub fn over_an_encrypted_database(key: [u8; 32], case: impl FnOnce()) {
    struct Restored(Option<[u8; 32]>);
    impl Drop for Restored {
        fn drop(&mut self) {
            KEY.set(self.0);
        }
    }
    let _restored = Restored(KEY.replace(Some(key)));
    case();
}

/// The cases below whose restore or backup is refused, to run again over an encrypted database.
pub const REFUSALS: [fn(); 13] = [
    edge_wrong_passphrase_is_refused_and_the_live_file_is_untouched,
    edge_truncated_or_tampered_backup_is_refused_as_passphrase,
    edge_newer_schema_or_format_is_refused_as_too_new,
    edge_invalid_payloads_are_refused_as_invalid,
    edge_restore_refuses_a_database_with_triggers_or_views,
    edge_passphrase_needs_eight_characters_for_a_backup_only,
    b2_restore_refuses_an_extra_table,
    b2_restore_refuses_an_extra_column,
    b2_restore_refuses_a_missing_column,
    b2_restore_refuses_a_changed_type_or_a_dropped_check,
    b2_restore_refuses_a_missing_table_or_a_missing_or_extra_index,
    b2_restore_refuses_an_off_schema_previous_version_backup,
    b2_restore_refuses_planner_statistics,
];

async fn fixture(name: &str) -> Fixture {
    fixture_with(name, KEY.get()).await
}

pub async fn fixture_with(name: &str, key: Option<[u8; 32]>) -> Fixture {
    // The same case may run at the same time over a database without a key.
    let kind = if key.is_some() { "encrypted" } else { "plain" };
    let dir = TempDir::new(&format!("{name}-{kind}"));
    let db = dir.0.join("data").join("mrkrabs.sqlite");
    let key = key.map(|bytes| DatabaseKey::new(&bytes).unwrap());
    let core = App::open_with_key(&db, key.as_ref()).unwrap();
    let core = Arc::new(Mutex::new(core));
    let app = router(core.clone());
    post(
        &app,
        "household_create",
        json!({ "input": {
            "name": "Casa", "myName": "Yo", "baseCurrency": "CLP", "locale": "es-CL"
        } }),
    )
    .await;
    let checking = post(
        &app,
        "account_create",
        json!({ "input": {
            "name": "Cuenta corriente", "kind": "checking", "currency": "CLP",
            "openingBalance": { "amount": clp("1.000.000"), "date": "2026-11-01" }
        } }),
    )
    .await;
    let checking = str_of(&checking, "id").to_owned();
    let tree = post(
        &app,
        "category_tree",
        json!({ "query": { "kind": "expense" } }),
    )
    .await;
    let supermarket = str_of(find_category(&tree, "Supermercado").unwrap(), "id").to_owned();
    let f = Fixture {
        dir,
        db,
        core,
        app,
        checking,
        supermarket,
    };
    expense(&f, MARKER, "45.990").await;
    f
}

pub async fn expense(f: &Fixture, description: &str, amount: &str) -> String {
    let e = post(
        &f.app,
        "tx_create",
        json!({ "input": {
            "type": "expense", "accountId": f.checking, "categoryId": f.supermarket,
            "amount": clp(amount), "date": "2026-11-20", "description": description
        } }),
    )
    .await;
    str_of(&e, "id").to_owned()
}

pub async fn descriptions(app: &Router) -> Vec<String> {
    let page = post(app, "tx_list", json!({ "query": { "view": "combined" } })).await;
    let mut out: Vec<String> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["description"].as_str().map(str::to_owned))
        .collect();
    out.sort();
    out
}

pub fn backups_dir(f: &Fixture) -> PathBuf {
    let d = f.dir.0.join("backups");
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub async fn backup(f: &Fixture, folder: &FsPath) -> (PathBuf, Value) {
    let dto = post(
        &f.app,
        "backup_create",
        json!({ "input": { "folder": folder.display().to_string(), "passphrase": PASS } }),
    )
    .await;
    (folder.join(str_of(&dto, "fileName")), dto)
}

pub fn restore_args(path: &FsPath, passphrase: &str) -> Value {
    json!({ "input": { "path": path.display().to_string(), "passphrase": passphrase } })
}

/// The header JSON and the age payload of a backup file.
pub fn split(bytes: &[u8]) -> (Value, &[u8]) {
    assert!(bytes.starts_with(MAGIC), "no magic line");
    let rest = &bytes[MAGIC.len()..];
    let nl = rest.iter().position(|b| *b == b'\n').expect("header line");
    (
        serde_json::from_slice(&rest[..nl]).unwrap(),
        &rest[nl + 1..],
    )
}

fn age_encrypt(plain: &[u8], passphrase: &str, cost: u8) -> Vec<u8> {
    let mut to =
        age::scrypt::Recipient::new(age::secrecy::SecretString::from(passphrase.to_owned()));
    to.set_work_factor(cost);
    let enc = age::Encryptor::with_recipients(std::iter::once(&to as &dyn age::Recipient)).unwrap();
    let mut out = Vec::new();
    let mut w = enc.wrap_output(&mut out).unwrap();
    w.write_all(plain).unwrap();
    w.finish().unwrap();
    out
}

pub fn age_decrypt(payload: &[u8], passphrase: &str) -> Vec<u8> {
    let dec = age::Decryptor::new(payload).unwrap();
    let mut id =
        age::scrypt::Identity::new(age::secrecy::SecretString::from(passphrase.to_owned()));
    id.set_max_work_factor(MAX_COST);
    let mut r = dec
        .decrypt(std::iter::once(&id as &dyn age::Identity))
        .unwrap();
    let mut out = Vec::new();
    r.read_to_end(&mut out).unwrap();
    out
}

/// A backup file in format v1 built by hand: `header` verbatim, then `plain` encrypted.
fn forge(dir: &FsPath, name: &str, header: &Value, plain: &[u8]) -> PathBuf {
    forge_at(dir, name, header, plain, FORGED_COST)
}

/// [`forge`] with a scrypt cost of 2^`cost`.
pub fn forge_at(dir: &FsPath, name: &str, header: &Value, plain: &[u8], cost: u8) -> PathBuf {
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(header.to_string().as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(&age_encrypt(plain, PASS, cost));
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn latest_schema(app_health: &Value) -> u64 {
    app_health["latestSchemaVersion"].as_u64().unwrap()
}

/// A SQLite file's bytes after `edit` ran on a copy of `src` (foreign keys off).
pub fn edited_copy(src: &FsPath, work: &FsPath, edit: &str) -> Vec<u8> {
    let copy = work.join("edited.sqlite");
    let _ = std::fs::remove_file(&copy);
    {
        let c = rusqlite::Connection::open(src).unwrap();
        c.execute("VACUUM INTO ?1", [copy.display().to_string()])
            .unwrap();
    }
    {
        let c = rusqlite::Connection::open(&copy).unwrap();
        c.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
        c.execute_batch(edit).unwrap();
    }
    std::fs::read(&copy).unwrap()
}

/// Names in the data dir other than the live file, its WAL side files and pre-restore copies.
pub fn strays(data_dir: &FsPath) -> Vec<String> {
    std::fs::read_dir(data_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| {
            !matches!(
                n.as_str(),
                "mrkrabs.sqlite" | "mrkrabs.sqlite-wal" | "mrkrabs.sqlite-shm"
            ) && !(n.starts_with("mrkrabs.pre-restore-") && n.ends_with(".sqlite"))
        })
        .collect()
}

pub fn pre_restore_files(data_dir: &FsPath) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(data_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("mrkrabs.pre-restore-") && n.ends_with(".sqlite"))
        .collect();
    v.sort();
    v
}

/// A restore that must be refused with `code`, leaving the live file byte-identical, the data
/// as it was and no temp file behind.
async fn refused_restore(f: &Fixture, file: &FsPath, passphrase: &str, code: &str) {
    let live_before = std::fs::read(&f.db).unwrap();
    let data_before = descriptions(&f.app).await;
    refused(
        &f.app,
        "backup_restore",
        restore_args(file, passphrase),
        code,
    )
    .await;
    assert!(
        std::fs::read(&f.db).unwrap() == live_before,
        "{code}: the live file changed"
    );
    assert_eq!(
        descriptions(&f.app).await,
        data_before,
        "{code}: data changed"
    );
    let data_dir = f.db.parent().unwrap();
    assert_eq!(strays(data_dir), Vec::<String>::new(), "{code}: temp left");
    assert_eq!(pre_restore_files(data_dir), Vec::<String>::new(), "{code}");
}

// ───────────────────────────── REQ-903 ─────────────────────────────

/// Tracer bullet (REQ-903): a backup over HTTP writes a v1 file that is not readable SQLite.
#[tokio::test]
async fn req903_backup_writes_an_encrypted_v1_file_into_the_folder() {
    let f = fixture("b1-tracer").await;
    let folder = backups_dir(&f);
    let health = post(&f.app, "app_health", json!({})).await;
    let (file, dto) = backup(&f, &folder).await;

    assert!(file.is_file(), "backup file missing");
    let name = str_of(&dto, "fileName");
    assert!(
        name.starts_with("mrkrabs-") && name.ends_with(".mrkbackup"),
        "{name}"
    );
    assert_eq!(dto["schemaVersion"], health["schemaVersion"]);
    assert_eq!(dto["appVersion"], health["version"]);

    let bytes = std::fs::read(&file).unwrap();
    assert!(!bytes.starts_with(SQLITE_MAGIC));
    let (header, payload) = split(&bytes);
    assert_eq!(header["format"], 1);
    assert_eq!(header["schemaVersion"], health["schemaVersion"]);
    assert_eq!(header["appVersion"], health["version"]);
    assert!(!payload.is_empty());
}

/// REQ-903: the payload decrypts with the passphrase to SQLite at the current user_version
/// holding the same household and data.
#[tokio::test]
async fn req903_payload_decrypts_to_sqlite_at_current_schema() {
    let f = fixture("b1-decrypt").await;
    let folder = backups_dir(&f);
    let health = post(&f.app, "app_health", json!({})).await;
    let (file, _) = backup(&f, &folder).await;

    let bytes = std::fs::read(&file).unwrap();
    let plain = age_decrypt(split(&bytes).1, PASS);
    assert!(plain.starts_with(SQLITE_MAGIC));
    let out = f.dir.0.join("decrypted.sqlite");
    std::fs::write(&out, &plain).unwrap();
    let c = rusqlite::Connection::open(&out).unwrap();
    let v: u32 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(u64::from(v), health["schemaVersion"].as_u64().unwrap());
    let name: String = c
        .query_row("SELECT name FROM household", [], |r| r.get(0))
        .unwrap();
    assert_eq!(name, "Casa");
    let n: i64 = c
        .query_row(
            "SELECT count(*) FROM journal_entry WHERE description = ?1",
            [MARKER],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

/// DEC-964 (X-920): a new backup's scrypt cost is 2^18, whatever this machine is doing. The
/// cost is the last word of the `age` header's recipient line.
#[tokio::test]
async fn x920_a_new_backup_is_written_with_scrypt_cost_18() {
    let f = fixture("x920-cost").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;

    let bytes = std::fs::read(&file).unwrap();
    let mut lines = split(&bytes).1.split(|b| *b == b'\n');
    assert_eq!(lines.next().unwrap(), b"age-encryption.org/v1");
    let recipient = std::str::from_utf8(lines.next().unwrap()).unwrap();
    let words: Vec<&str> = recipient.split(' ').collect();
    assert_eq!(words[..2], ["->", "scrypt"], "{recipient}");
    assert_eq!(words.last(), Some(&"18"), "{recipient}");
}

// ───────────────────────────── REQ-904 ─────────────────────────────

/// REQ-904: backup, change data, restore → the data is back; the pre-restore copy holds the
/// data as it was just before the restore.
#[tokio::test]
async fn req904_restore_brings_the_data_back_and_keeps_a_pre_restore_copy() {
    let f = fixture("b1-roundtrip").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    let before = descriptions(&f.app).await;
    expense(&f, "Despues-del-respaldo", "1.000").await;
    assert_ne!(descriptions(&f.app).await, before);

    let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    assert_eq!(descriptions(&f.app).await, before, "restored data at once");
    let health = post(&f.app, "app_health", json!({})).await;
    assert_eq!(dto["schemaVersion"], health["schemaVersion"]);
    assert_eq!(dto["backupSchemaVersion"], health["schemaVersion"]);

    let data_dir = f.db.parent().unwrap();
    let pre = str_of(&dto, "preRestoreFileName");
    assert_eq!(pre_restore_files(data_dir), vec![pre.to_owned()]);
    assert_eq!(strays(data_dir), Vec::<String>::new());

    // The pre-restore copy, opened as the app would, has the post-backup expense.
    let copy_dir = TempDir::new("b1-roundtrip-pre");
    let copy = copy_dir.0.join("mrkrabs.sqlite");
    std::fs::copy(data_dir.join(pre), &copy).unwrap();
    let old = serve(&copy);
    assert!(
        descriptions(&old)
            .await
            .contains(&"Despues-del-respaldo".to_owned())
    );
}

/// REQ-904: after four restores only the newest three pre-restore copies remain.
#[tokio::test]
async fn req904_keeps_only_the_newest_three_pre_restore_copies() {
    let f = fixture("b1-last3").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    let data_dir = f.db.parent().unwrap().to_path_buf();
    let mut names = Vec::new();
    for _ in 0..4 {
        let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
        names.push(str_of(&dto, "preRestoreFileName").to_owned());
    }
    let mut distinct = names.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        4,
        "each restore names a new copy: {names:?}"
    );
    assert_eq!(pre_restore_files(&data_dir), names[1..].to_vec());
}

// ───────────────────────────── REQ-905 ─────────────────────────────

/// The schema a backup one version behind the app was taken at (N-1).
pub fn previous_schema() -> u32 {
    mrk_store::MIGRATIONS.len() as u32 - 1
}

/// A synthetic database at `schema`, built from the first entries of the real migration list (as `Store::migrate` applies them: foreign keys off, each one in a transaction), with a
/// household and its member. No device row: schema 2 cannot hold a key-less local device.
pub fn older_schema_db(path: &FsPath, schema: u32) {
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
    for (_, sql) in mrk_store::MIGRATIONS.iter().take(schema as usize) {
        c.execute_batch(&format!("BEGIN;\n{sql}\nCOMMIT;")).unwrap();
    }
    c.execute_batch(
        "INSERT INTO household (id, name, base_currency_code, budget_mode, locale, hlc, hlc_device) \
         VALUES ('0190f000-0000-7000-8000-000000000001', 'Casa previa', 'CLP', 'per_installment', 'es-CL', 1, 'fixture'); \
         INSERT INTO member (id, household_id, display_name, hlc, hlc_device) \
         VALUES ('0190f000-0000-7000-8000-000000000002', '0190f000-0000-7000-8000-000000000001', 'Miembro previo', 1, 'fixture');",
    )
    .unwrap();
    c.pragma_update(None, "user_version", schema).unwrap();
}

/// REQ-905: a backup taken at schema N-1 restores at the latest schema with its rows intact.
#[tokio::test]
async fn req905_restoring_a_previous_schema_backup_migrates_it_forward() {
    let f = fixture("b1-prev").await;
    let folder = backups_dir(&f);
    let prev = f.dir.0.join("prev.sqlite");
    older_schema_db(&prev, previous_schema());
    let file = forge(
        &folder,
        "prev.mrkbackup",
        &json!({ "format": 1, "schemaVersion": previous_schema(), "appVersion": "0.1.0" }),
        &std::fs::read(&prev).unwrap(),
    );

    let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    let health = post(&f.app, "app_health", json!({})).await;
    assert_eq!(dto["backupSchemaVersion"], previous_schema());
    assert_eq!(
        health["schemaVersion"].as_u64(),
        Some(latest_schema(&health))
    );
    assert_eq!(health["schemaVersion"], previous_schema() + 1);
    assert_eq!(dto["schemaVersion"], health["schemaVersion"]);

    let boot = post(&f.app, "app_bootstrap", json!({})).await;
    assert_eq!(boot["household"]["name"], "Casa previa");
    assert_eq!(boot["members"][0]["displayName"], "Miembro previo");
    assert_eq!(descriptions(&f.app).await, Vec::<String>::new());
}

/// DEC-550: a backup made before accounts had a usual split restores with its account, unshared.
#[tokio::test]
async fn req511_a_backup_older_than_the_usual_split_restores_its_accounts() {
    let f = fixture("k1-split").await;
    let folder = backups_dir(&f);
    let old = f.dir.0.join("old.sqlite");
    let before = mrk_store::MIGRATIONS
        .iter()
        .position(|(name, _)| name.ends_with("usual_split"))
        .expect("the migration is registered") as u32;
    older_schema_db(&old, before);
    rusqlite::Connection::open(&old)
        .unwrap()
        .execute_batch(
            "INSERT INTO account (id, name, kind, currency_code, scope, visibility, owner_member_id, hlc, hlc_device) \
             VALUES ('0190f000-0000-7000-8000-000000000003', 'Cuenta previa', 'checking', 'CLP', 'personal', 'private', \
                     '0190f000-0000-7000-8000-000000000002', 1, 'fixture');",
        )
        .unwrap();
    let file = forge(
        &folder,
        "old.mrkbackup",
        &json!({ "format": 1, "schemaVersion": before, "appVersion": "0.1.0" }),
        &std::fs::read(&old).unwrap(),
    );

    let dto = post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    assert_eq!(dto["backupSchemaVersion"], before);
    let account: String = rusqlite::Connection::open(&f.db)
        .unwrap()
        .query_row(
            "SELECT concat_ws('|', name, visibility, hlc, ifnull(usual_split_json, 'none')) FROM account \
             WHERE id = '0190f000-0000-7000-8000-000000000003'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(account, "Cuenta previa|private|1|none");
}

// ───────────────────────────── edge cases ─────────────────────────────

/// Wrong passphrase → BACKUP_PASSPHRASE; live file byte-identical, no temp file left.
#[tokio::test]
async fn edge_wrong_passphrase_is_refused_and_the_live_file_is_untouched() {
    let f = fixture("b1-wrongpass").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    expense(&f, "Despues", "1.000").await;
    refused_restore(&f, &file, "not the passphrase", "BACKUP_PASSPHRASE").await;
}

/// A truncated backup and one with a payload byte flipped → BACKUP_PASSPHRASE.
#[tokio::test]
async fn edge_truncated_or_tampered_backup_is_refused_as_passphrase() {
    let f = fixture("b1-tamper").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    let bytes = std::fs::read(&file).unwrap();

    let truncated = folder.join("truncated.mrkbackup");
    std::fs::write(&truncated, &bytes[..bytes.len() - 100]).unwrap();
    refused_restore(&f, &truncated, PASS, "BACKUP_PASSPHRASE").await;

    let mut flipped = bytes.clone();
    let at = bytes.len() - 200;
    flipped[at] ^= 0x01;
    let tampered = folder.join("tampered.mrkbackup");
    std::fs::write(&tampered, flipped).unwrap();
    refused_restore(&f, &tampered, PASS, "BACKUP_PASSPHRASE").await;
}

/// A newer schema in the header, a newer user_version in the payload, and a newer format →
/// BACKUP_TOO_NEW, live file untouched each time.
#[tokio::test]
async fn edge_newer_schema_or_format_is_refused_as_too_new() {
    let f = fixture("b1-toonew").await;
    let folder = backups_dir(&f);
    let health = post(&f.app, "app_health", json!({})).await;
    let latest = latest_schema(&health);
    let (file, _) = backup(&f, &folder).await;
    let plain = age_decrypt(split(&std::fs::read(&file).unwrap()).1, PASS);
    let app_version = health["version"].clone();

    let header_newer = forge(
        &folder,
        "header-newer.mrkbackup",
        &json!({ "format": 1, "schemaVersion": latest + 1, "appVersion": app_version }),
        &plain,
    );
    refused_restore(&f, &header_newer, PASS, "BACKUP_TOO_NEW").await;

    let src = f.dir.0.join("plain.sqlite");
    std::fs::write(&src, &plain).unwrap();
    let newer_db = edited_copy(
        &src,
        &f.dir.0,
        &format!("PRAGMA user_version = {};", latest + 1),
    );
    let payload_newer = forge(
        &folder,
        "payload-newer.mrkbackup",
        &json!({ "format": 1, "schemaVersion": latest, "appVersion": app_version }),
        &newer_db,
    );
    refused_restore(&f, &payload_newer, PASS, "BACKUP_TOO_NEW").await;

    let format2 = forge(
        &folder,
        "format2.mrkbackup",
        &json!({ "format": 2, "schemaVersion": latest, "appVersion": app_version }),
        &plain,
    );
    refused_restore(&f, &format2, PASS, "BACKUP_TOO_NEW").await;
}

/// Not SQLite, a failing foreign-key check, a header that disagrees with the payload, and a
/// file with no magic → BACKUP_INVALID, live file untouched each time.
#[tokio::test]
async fn edge_invalid_payloads_are_refused_as_invalid() {
    let f = fixture("b1-invalid").await;
    let folder = backups_dir(&f);
    let health = post(&f.app, "app_health", json!({})).await;
    let latest = latest_schema(&health);
    let app_version = health["version"].clone();
    let (file, _) = backup(&f, &folder).await;
    let plain = age_decrypt(split(&std::fs::read(&file).unwrap()).1, PASS);
    let header = json!({ "format": 1, "schemaVersion": latest, "appVersion": app_version });

    let not_sqlite = forge(&folder, "not-sqlite.mrkbackup", &header, b"just some bytes");
    refused_restore(&f, &not_sqlite, PASS, "BACKUP_INVALID").await;

    let src = f.dir.0.join("plain.sqlite");
    std::fs::write(&src, &plain).unwrap();
    let orphan = edited_copy(
        &src,
        &f.dir.0,
        "INSERT INTO member (id, household_id, display_name, hlc, hlc_device) \
         VALUES ('0190f000-0000-7000-8000-0000000000ff', 'no-such-household', 'Huerfano', 1, 'x');",
    );
    let fk = forge(&folder, "fk.mrkbackup", &header, &orphan);
    refused_restore(&f, &fk, PASS, "BACKUP_INVALID").await;

    let mismatch = forge(
        &folder,
        "mismatch.mrkbackup",
        &json!({ "format": 1, "schemaVersion": latest - 1, "appVersion": app_version }),
        &plain,
    );
    refused_restore(&f, &mismatch, PASS, "BACKUP_INVALID").await;

    let no_magic = folder.join("not-a-backup.mrkbackup");
    std::fs::write(&no_magic, b"%PDF-1.7 definitely not a backup").unwrap();
    refused_restore(&f, &no_magic, PASS, "BACKUP_INVALID").await;
}

/// F1 (ADR-0002): a backup whose database holds a trigger or a view is not a Mr Krabs database
/// → BACKUP_INVALID, and SQL logic never reaches the live file.
#[tokio::test]
async fn edge_restore_refuses_a_database_with_triggers_or_views() {
    let f = fixture("b1-sqllogic").await;
    let folder = backups_dir(&f);
    let health = post(&f.app, "app_health", json!({})).await;
    let header = json!({
        "format": 1,
        "schemaVersion": latest_schema(&health),
        "appVersion": health["version"].clone(),
    });
    let (file, _) = backup(&f, &folder).await;
    let src = f.dir.0.join("plain.sqlite");
    std::fs::write(
        &src,
        age_decrypt(split(&std::fs::read(&file).unwrap()).1, PASS),
    )
    .unwrap();

    for (name, edit) in [
        (
            "trigger.mrkbackup",
            "CREATE TRIGGER zero_members AFTER INSERT ON member \
             BEGIN UPDATE member SET display_name = ''; END;",
        ),
        (
            "view.mrkbackup",
            "CREATE VIEW member_names AS SELECT display_name FROM member;",
        ),
    ] {
        let logic = forge(&folder, name, &header, &edited_copy(&src, &f.dir.0, edit));
        refused_restore(&f, &logic, PASS, "BACKUP_INVALID").await;
    }
}

/// DEC-907: a backup passphrase needs at least 8 Unicode scalar values. 7 (here 14 bytes) →
/// VALIDATION with nothing written; exactly 8 is accepted; restore does not check the length.
#[tokio::test]
async fn edge_passphrase_needs_eight_characters_for_a_backup_only() {
    let f = fixture("b1-passlen").await;
    let folder = backups_dir(&f);
    let seven = "ñ".repeat(7);
    let eight = "ñ".repeat(8);
    for short in ["", seven.as_str()] {
        refused(
            &f.app,
            "backup_create",
            json!({ "input": { "folder": folder.display().to_string(), "passphrase": short } }),
            "VALIDATION",
        )
        .await;
    }
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let dto = post(
        &f.app,
        "backup_create",
        json!({ "input": { "folder": folder.display().to_string(), "passphrase": eight } }),
    )
    .await;
    let file = folder.join(str_of(&dto, "fileName"));
    assert!(file.is_file());
    // Restore with a short (wrong) passphrase is a passphrase failure, not a length refusal.
    refused_restore(&f, &file, "short", "BACKUP_PASSPHRASE").await;
}

/// A folder that does not exist → VALIDATION, nothing written anywhere.
#[tokio::test]
async fn edge_backup_to_a_missing_folder_is_refused() {
    let f = fixture("b1-nofolder").await;
    let missing = f.dir.0.join("no-such-folder");
    refused(
        &f.app,
        "backup_create",
        json!({ "input": { "folder": missing.display().to_string(), "passphrase": PASS } }),
        "VALIDATION",
    )
    .await;
    assert!(!missing.exists());
    assert_eq!(strays(f.db.parent().unwrap()), Vec::<String>::new());
}

/// A backup never overwrites: with every name the next seconds could take already present,
/// the backup gets a new name and the existing files are unchanged.
#[tokio::test]
async fn edge_backup_never_overwrites_an_existing_file() {
    let f = fixture("b1-nooverwrite").await;
    let folder = backups_dir(&f);
    // Occupy the names of the next 120 seconds, in local time as the file name uses it.
    let now = jiff::Zoned::now();
    let mut taken = Vec::new();
    for s in 0..120 {
        let t = now.checked_add(jiff::SignedDuration::from_secs(s)).unwrap();
        let name = format!("mrkrabs-{}.mrkbackup", t.strftime("%Y%m%d-%H%M%S"));
        std::fs::write(folder.join(&name), b"occupied").unwrap();
        taken.push(name);
    }
    let (file, dto) = backup(&f, &folder).await;
    let name = str_of(&dto, "fileName");
    assert!(!taken.contains(&name.to_owned()), "{name} overwrote a file");
    assert!(std::fs::read(&file).unwrap().starts_with(MAGIC));
    for t in &taken {
        assert_eq!(std::fs::read(folder.join(t)).unwrap(), b"occupied");
    }
    // A second backup right after the first gets yet another name.
    let (second, _) = backup(&f, &folder).await;
    assert_ne!(second, file);
}

/// Restore on an in-memory app → VALIDATION, nothing written.
#[tokio::test]
async fn edge_restore_needs_a_file_database() {
    let f = fixture("b1-inmem").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    let mem = crate::router(Arc::new(Mutex::new(App::open_in_memory().unwrap())));
    refused(
        &mem,
        "backup_restore",
        restore_args(&file, PASS),
        "VALIDATION",
    )
    .await;
}

// ───────────────────────────── abuse & secrecy ─────────────────────────────

/// A stolen backup is unreadable without the passphrase: no SQLite magic, no known content,
/// no passphrase in its bytes, and the passphrase is not stored in the live database.
#[tokio::test]
async fn abuse_a_stolen_backup_reveals_nothing_without_the_passphrase() {
    let f = fixture("b1-stolen").await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    let bytes = std::fs::read(&file).unwrap();
    let has = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    assert!(!has(&bytes, SQLITE_MAGIC));
    assert!(!has(&bytes, MARKER.as_bytes()));
    assert!(!has(&bytes, b"Cuenta corriente"));
    assert!(!has(&bytes, PASS.as_bytes()));
    for side in ["", "-wal"] {
        let p = PathBuf::from(format!("{}{side}", f.db.display()));
        if let Ok(live) = std::fs::read(&p) {
            assert!(!has(&live, PASS.as_bytes()), "passphrase stored in {side}");
        }
    }
}

/// The synthetic expense the logging scenario adds. Nine digits (X-905): no UUID, HLC or id in a
/// log line holds them by chance (a 5-digit amount could, about once in 1,000 runs).
const LOG_AMOUNT: &str = "987.654.321";
const LOG_DESCRIPTION: &str = "Gasto-registro-B2";

/// Set in the child process [`never_logged_passphrase_paths_or_content`] starts: the file its
/// global subscriber writes every log line to.
const LOG_CHILD: &str = "MRK_B1_LOG_CAPTURE";

/// Never logged: across a backup, a restore and each refusal, no log line at any level holds
/// the passphrase, a folder or file path, or a synthetic description/amount.
///
/// `tracing` caches each callsite's interest process-wide, so a thread-local subscriber in a
/// test binary that runs tests in parallel misses lines at random. The test therefore reruns
/// itself in a child process, where a global subscriber at TRACE sees every line, and checks
/// what the child wrote.
#[tokio::test]
async fn never_logged_passphrase_paths_or_content() {
    if let Some(out) = std::env::var_os(LOG_CHILD) {
        return log_scenario(PathBuf::from(out)).await;
    }
    let dir = TempDir::new("b1-logs-parent");
    let out = dir.0.join("logs.txt");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "backup_acceptance::never_logged_passphrase_paths_or_content",
            "--exact",
            "--test-threads=1",
        ])
        .env(LOG_CHILD, &out)
        .output()
        .unwrap();
    // Its output is kept out of this run's (its own `test result` line would be counted).
    assert!(
        child.status.success(),
        "the logging scenario failed: {}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    let logs = std::fs::read_to_string(&out).unwrap();
    let paths = std::fs::read_to_string(out.with_extension("paths")).unwrap();
    assert!(
        logs.contains("backup created"),
        "no backup log line: {logs}"
    );
    assert!(
        logs.contains("backup restored"),
        "no restore log line: {logs}"
    );
    assert!(logs.contains("BackupPassphrase"), "no refusal code: {logs}");
    let mut secrets = vec![
        PASS.to_owned(),
        "wrong passphrase".to_owned(),
        MARKER.to_owned(),
        LOG_DESCRIPTION.to_owned(),
        LOG_AMOUNT.to_owned(),
        LOG_AMOUNT.replace('.', ""),
    ];
    secrets.extend(paths.lines().map(str::to_owned));
    for secret in &secrets {
        let leak = logs.lines().find(|l| l.contains(secret.as_str()));
        assert!(leak.is_none(), "{secret:?} logged in: {leak:?}");
    }
}

/// The child's half: a global subscriber at TRACE into `out`, then a backup, a restore and two
/// refusals. The paths it used go to `out.paths` for the parent to look for.
async fn log_scenario(out: PathBuf) {
    let file = std::fs::File::create(&out).unwrap();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        // X-905: no timestamps. Their microseconds held a 5-digit amount by chance about once
        // in 1,000 runs; a line must be able to hold a secret only by leaking it.
        .without_time()
        .with_writer(Mutex::new(file))
        .init();

    let f = fixture("b1-logs").await;
    expense(&f, LOG_DESCRIPTION, LOG_AMOUNT).await;
    let folder = backups_dir(&f);
    let (file, _) = backup(&f, &folder).await;
    post(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    let _ = call(
        &f.app,
        "backup_restore",
        restore_args(&file, "wrong passphrase"),
    )
    .await;
    let bad = folder.join("bad.mrkbackup");
    std::fs::write(&bad, b"nope").unwrap();
    let _ = call(&f.app, "backup_restore", restore_args(&bad, PASS)).await;

    let paths = [
        folder.display().to_string(),
        f.db.parent().unwrap().display().to_string(),
        file.file_name().unwrap().to_string_lossy().into_owned(),
    ];
    std::fs::write(out.with_extension("paths"), paths.join("\n")).unwrap();
}

/// The capability stays `core:default` + `dialog:allow-open`: no save, fs, shell or http.
#[test]
fn capability_is_unchanged_by_backup() {
    let caps: Value = serde_json::from_str(include_str!(
        "../../desktop/src-tauri/capabilities/default.json"
    ))
    .unwrap();
    assert_eq!(
        caps["permissions"],
        // M9 E1 adds the save dialog for the CSV export (DEC-902 Q5); backup adds nothing.
        json!(["core:default", "dialog:allow-open", "dialog:allow-save"])
    );
}

// ──────────────── M9 B2: the schema must be the app's (DEC-925, X-904) ────────────────

/// A table name and a row value a forged backup carries, which no refusal may echo.
const FORGED_TABLE: &str = "zz_forged_secret";
const FORGED_VALUE: &str = "Valor-forjado-B2";

/// A fixture, its backups folder, a header at the latest schema, and the decrypted SQLite
/// file of a genuine backup at `<dir>/genuine.sqlite`, for schema edits to start from.
async fn genuine_copy(name: &str) -> (Fixture, PathBuf, Value, PathBuf) {
    let f = fixture(name).await;
    let folder = backups_dir(&f);
    let health = post(&f.app, "app_health", json!({})).await;
    let header = json!({
        "format": 1,
        "schemaVersion": latest_schema(&health),
        "appVersion": health["version"].clone(),
    });
    let (file, _) = backup(&f, &folder).await;
    let src = f.dir.0.join("genuine.sqlite");
    std::fs::write(
        &src,
        age_decrypt(split(&std::fs::read(&file).unwrap()).1, PASS),
    )
    .unwrap();
    (f, folder, header, src)
}

/// Each `(name, edit)` applied to a copy of `src`, forged as a backup with `header`, must be
/// refused as BACKUP_INVALID with the live file untouched.
async fn refused_shapes(
    f: &Fixture,
    folder: &FsPath,
    header: &Value,
    src: &FsPath,
    edits: &[(&str, &str)],
) {
    for (name, edit) in edits {
        let forged = forge(folder, name, header, &edited_copy(src, &f.dir.0, edit));
        refused_restore(f, &forged, PASS, "BACKUP_INVALID").await;
    }
}

/// Tracer bullet (X-904): a backup whose database has one extra table, with a row, is not the
/// app's database → BACKUP_INVALID, live file untouched.
#[tokio::test]
async fn b2_restore_refuses_an_extra_table() {
    let (f, folder, header, src) = genuine_copy("b2-extra-table").await;
    let edit = format!(
        "CREATE TABLE {FORGED_TABLE} (id TEXT PRIMARY KEY, v TEXT) STRICT; \
         INSERT INTO {FORGED_TABLE} VALUES ('1', '{FORGED_VALUE}');"
    );
    refused_shapes(
        &f,
        &folder,
        &header,
        &src,
        &[("extra-table.mrkbackup", &edit)],
    )
    .await;
}

/// An extra column on an app table → BACKUP_INVALID.
#[tokio::test]
async fn b2_restore_refuses_an_extra_column() {
    let (f, folder, header, src) = genuine_copy("b2-extra-column").await;
    refused_shapes(
        &f,
        &folder,
        &header,
        &src,
        &[(
            "extra-column.mrkbackup",
            "ALTER TABLE member ADD COLUMN nickname TEXT;",
        )],
    )
    .await;
}

/// An app table missing a column the migrations create → BACKUP_INVALID.
#[tokio::test]
async fn b2_restore_refuses_a_missing_column() {
    let (f, folder, header, src) = genuine_copy("b2-missing-column").await;
    refused_shapes(
        &f,
        &folder,
        &header,
        &src,
        &[(
            "missing-column.mrkbackup",
            "ALTER TABLE member DROP COLUMN color;",
        )],
    )
    .await;
}

/// A column with another type, and a table whose CHECK was dropped holding a row the app's
/// CHECK forbids (`integrity_check` only sees the copy's own constraints) → BACKUP_INVALID.
#[tokio::test]
async fn b2_restore_refuses_a_changed_type_or_a_dropped_check() {
    let (f, folder, header, src) = genuine_copy("b2-changed").await;
    let rewrite = |from: &str, to: &str, table: &str| {
        format!(
            "PRAGMA writable_schema = ON; \
             UPDATE sqlite_master SET sql = replace(sql, '{from}', '{to}') WHERE name = '{table}'; \
             PRAGMA writable_schema = OFF;"
        )
    };
    refused_shapes(
        &f,
        &folder,
        &header,
        &src,
        &[(
            "changed-type.mrkbackup",
            &rewrite("color        TEXT", "color        ANY", "member"),
        )],
    )
    .await;

    // The CHECK goes first, then (on a fresh connection, under the rewritten schema) the row.
    let unchecked = f.dir.0.join("unchecked.sqlite");
    std::fs::write(
        &unchecked,
        edited_copy(
            &src,
            &f.dir.0,
            &rewrite("CHECK (length(trim(name)) > 0)", "", "tag"),
        ),
    )
    .unwrap();
    refused_shapes(
        &f,
        &folder,
        &header,
        &unchecked,
        &[(
            "dropped-check.mrkbackup",
            "INSERT INTO tag (id, name, hlc, hlc_device) VALUES ('0190f000-0000-7000-8000-0000000000aa', '   ', 1, 'x');",
        )],
    )
    .await;
}

/// A missing app table, a missing app index and an extra index → BACKUP_INVALID.
#[tokio::test]
async fn b2_restore_refuses_a_missing_table_or_a_missing_or_extra_index() {
    let (f, folder, header, src) = genuine_copy("b2-missing").await;
    refused_shapes(
        &f,
        &folder,
        &header,
        &src,
        &[
            ("missing-table.mrkbackup", "DROP TABLE sync_conflict;"),
            ("missing-index.mrkbackup", "DROP INDEX ix_member_household;"),
            (
                "extra-index.mrkbackup",
                "CREATE INDEX zz_ix_member_color ON member(color);",
            ),
        ],
    )
    .await;
}

/// An N-1 backup whose shape is not what migrations 1..N-1 build (an extra table) is checked
/// at its own version → BACKUP_INVALID, live untouched.
#[tokio::test]
async fn b2_restore_refuses_an_off_schema_previous_version_backup() {
    let f = fixture("b2-prev").await;
    let folder = backups_dir(&f);
    let prev = f.dir.0.join("prev.sqlite");
    older_schema_db(&prev, previous_schema());
    rusqlite::Connection::open(&prev)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE {FORGED_TABLE} (id TEXT PRIMARY KEY, v TEXT) STRICT;"
        ))
        .unwrap();
    let file = forge(
        &folder,
        "prev-extra.mrkbackup",
        &json!({ "format": 1, "schemaVersion": previous_schema(), "appVersion": "0.1.0" }),
        &std::fs::read(&prev).unwrap(),
    );
    refused_restore(&f, &file, PASS, "BACKUP_INVALID").await;
}

/// Abuse case: the schema refusal names no path, no table, column or index, and no row content.
#[tokio::test]
async fn b2_abuse_a_schema_refusal_names_nothing_from_the_file() {
    let (f, folder, header, src) = genuine_copy("b2-abuse").await;
    let edit = format!(
        "CREATE TABLE {FORGED_TABLE} (id TEXT PRIMARY KEY, v TEXT) STRICT; \
         INSERT INTO {FORGED_TABLE} VALUES ('1', '{FORGED_VALUE}'); \
         ALTER TABLE member ADD COLUMN nickname TEXT;"
    );
    let forged = forge(
        &folder,
        "abuse.mrkbackup",
        &header,
        &edited_copy(&src, &f.dir.0, &edit),
    );
    let body = refused(
        &f.app,
        "backup_restore",
        restore_args(&forged, PASS),
        "BACKUP_INVALID",
    )
    .await;
    let text = body.to_string();
    for leaked in [
        FORGED_TABLE,
        FORGED_VALUE,
        "member",
        "nickname",
        "abuse.mrkbackup",
    ] {
        assert!(!text.contains(leaked), "{leaked:?} in the refusal: {text}");
    }
}

/// N-904: planner statistics (`sqlite_stat1`) in a backup are a table the app never writes:
/// it never runs ANALYZE → BACKUP_INVALID, live untouched.
#[tokio::test]
async fn b2_restore_refuses_planner_statistics() {
    let (f, folder, header, src) = genuine_copy("b2-stat").await;
    refused_shapes(
        &f,
        &folder,
        &header,
        &src,
        &[("stat.mrkbackup", "ANALYZE;")],
    )
    .await;
}
