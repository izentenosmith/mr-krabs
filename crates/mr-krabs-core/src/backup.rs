//! Encrypted whole-file backup and restore (M9 B1; DEC-901 Q1, DEC-902 Q4, DEC-903 Q7,
//! ADR-0017 "backup file format v1").
//!
//! **Format v1** (read forever): the magic line `mrkrabs-backup\n`, one JSON header line
//! `{"format":1,"schemaVersion":N,"appVersion":"x.y.z"}\n`, then an `age` stream (scrypt
//! passphrase recipient) of a SQLite snapshot. The header lets a too-new file be refused before
//! any scrypt work; the decrypted database's `user_version` is authoritative.
//!
//! Only a restore and a join (`joining.rs`, by the same steps) replace the live database. A restored
//! Mac trusts no other until it is paired again (REQ-813). Everything that can
//! fail runs on a temp copy first, so a refusal leaves the live file byte-identical.
//!
//! Never logged or returned in an error: the passphrase, any path, any row content.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use age::secrecy::SecretString;
use mrk_domain::backup_reminder_due;
use mrk_domain::recurring::Date;
use mrk_store::{Store, StoreError};
use serde::{Deserialize, Serialize};

use crate::FieldReason;
use crate::api::{BackupCreateInput, BackupDto, BackupRestoreInput, BackupStatusDto, RestoreDto};
use crate::peers::{end_pairing_in_copy, give_new_id};
use crate::support::command;
use crate::{ApiError, App, ErrorCode, VERSION};

const MAGIC: &[u8] = b"mrkrabs-backup\n";
const FORMAT: u32 = 1;
/// The longest header line read before giving up on a file as not a backup.
const HEADER_MAX: usize = 1024;
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";
const PRE_RESTORE_PREFIX: &str = "mrkrabs.pre-restore-";
const PRE_RESTORE_KEEP: usize = 3;
/// DEC-907: at least 8 Unicode scalar values, no other rule.
const PASSPHRASE_MIN: usize = 8;
/// DEC-964: a new backup's scrypt cost, 2^18. Fixed, because `age` would otherwise pick it from
/// one timing of about 1 ms, which a busy Mac gets wrong (X-920).
const SCRYPT_COST: u8 = 18;
/// DEC-964: the highest scrypt cost a restore accepts, 2^22 (4 GiB). The highest measured in what
/// `age` picked by itself was 2^20.
const SCRYPT_COST_MAX: u8 = 22;

/// `local_setting` key of the last backup's day (`YYYY-MM-DD`), which is never synced (REQ-910).
const LAST_BACKUP: &str = "backup.last_day";

/// A backup passphrase (DEC-907). Never printable: `Debug` is redacted and there is no
/// `Display`.
pub(crate) struct Passphrase(SecretString);

impl Passphrase {
    /// For a new backup: at least [`PASSPHRASE_MIN`] Unicode scalar values.
    fn for_backup(raw: String) -> Result<Self, ApiError> {
        if raw.chars().count() < PASSPHRASE_MIN {
            return Err(ApiError::new(
                ErrorCode::Validation,
                "the passphrase is shorter than 8 characters",
            )
            .with_field("passphrase", FieldReason::PassphraseTooShort));
        }
        Ok(Self(SecretString::from(raw)))
    }

    /// For a restore: any text; a wrong one is `BACKUP_PASSPHRASE` (DEC-907: no length check).
    fn for_restore(raw: String) -> Self {
        Self(SecretString::from(raw))
    }
}

impl std::fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Passphrase(..)")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    format: u32,
    schema_version: u32,
    app_version: String,
}

fn passphrase_error() -> ApiError {
    ApiError::new(
        ErrorCode::BackupPassphrase,
        "the passphrase is wrong or the backup is damaged",
    )
}

fn invalid(message: &str) -> ApiError {
    ApiError::new(ErrorCode::BackupInvalid, message)
}

fn too_new() -> ApiError {
    ApiError::new(
        ErrorCode::BackupTooNew,
        "the backup is from a newer version of the app",
    )
}

/// An io error as an `INTERNAL` error: its text carries no path (std io errors never do).
fn io_internal(e: io::Error) -> ApiError {
    ApiError::internal(format!("io: {}", e.kind()))
}

/// A consistent copy of `store` at `dest` (VACUUM INTO). SQLite's error text names the target
/// file, so it does not leave here (no path in an error).
pub(crate) fn snapshot_into(store: &Store, dest: &Path) -> Result<(), ApiError> {
    store
        .snapshot_to(dest)
        .map_err(|_| ApiError::internal("the database copy failed"))
}

/// Opens a copy that will take the place of the live database, to change it first.
pub(crate) fn open_copy(path: &Path) -> Result<Store, StoreError> {
    Store::open(path)
}

/// Removes the file (and its SQLite side files) when dropped, unless kept.
pub(crate) struct TempFile(Option<PathBuf>);

impl TempFile {
    pub fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }
    pub fn path(&self) -> &Path {
        self.0.as_deref().expect("temp file already kept")
    }
    /// The file is now someone else's: it is not removed.
    pub fn keep(mut self) -> PathBuf {
        self.0.take().expect("temp file already kept")
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            for side in ["", "-wal", "-shm", "-journal"] {
                let _ = fs::remove_file(with_suffix(&p, side));
            }
        }
    }
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl App {
    /// Writes an encrypted backup of the whole database into `folder` (REQ-903) and returns
    /// its file name. Never overwrites, and never leaves a partial file under a final name.
    pub fn backup_create(&mut self, input: BackupCreateInput) -> Result<BackupDto, ApiError> {
        command("backup_create", || {
            let started = Instant::now();
            let out = self.write_backup(input);
            match &out {
                Ok(dto) => tracing::info!(
                    schema_version = dto.schema_version,
                    elapsed_ms = elapsed_ms(started),
                    "backup created"
                ),
                Err(e) => tracing::info!(code = ?e.code, "backup failed"),
            }
            out
        })
    }

    fn write_backup(&mut self, input: BackupCreateInput) -> Result<BackupDto, ApiError> {
        let BackupCreateInput { folder, passphrase } = input;
        let passphrase = Passphrase::for_backup(passphrase)?;
        let folder = PathBuf::from(folder);
        if !folder.is_dir() {
            return Err(ApiError::validation("the backup folder does not exist")
                .with_field("folder", FieldReason::NotFound));
        }
        let schema_version = self.store.schema_version()?;
        let day = self.today()?;
        // The plaintext snapshot stays next to the live file (never in the user's folder).
        let scratch = self
            .data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("mrkrabs.backup-{}.tmp", uuid::Uuid::now_v7()));
        let snapshot = TempFile::new(scratch);
        snapshot_into(&self.store, snapshot.path())?;
        date_snapshot(snapshot.path(), day)?;

        let header = Header {
            format: FORMAT,
            schema_version,
            app_version: VERSION.to_owned(),
        };
        let partial =
            TempFile::new(folder.join(format!(".mrkrabs-{}.partial", uuid::Uuid::now_v7())));
        encrypt_into(&header, snapshot.path(), partial.path(), &passphrase)?;
        let file_name = publish_without_overwrite(partial.path(), &folder)?;
        // The file is written and good: a day that can't be saved must not report it as failed.
        if let Err(e) = record_backup_day(&self.store, day) {
            tracing::warn!(code = ?e.code, "the backup's day was not saved");
        }
        Ok(BackupDto {
            file_name,
            schema_version,
            app_version: VERSION.to_owned(),
        })
    }

    /// The last recorded backup's day, and whether a reminder is due (REQ-910). With none
    /// recorded, the days count from this Mac's first change.
    pub fn backup_status(&self) -> Result<BackupStatusDto, ApiError> {
        command("backup_status", || {
            let last = self.last_backup_day()?;
            let since = match last {
                Some(day) => Some(day),
                None => self.first_change_day()?,
            };
            Ok(BackupStatusDto {
                last_backup: last.map(|day| day.to_string()),
                reminder_due: backup_reminder_due(since, self.today()?),
            })
        })
    }

    /// A stored value that is no date counts as none recorded, so the reminder still comes.
    fn last_backup_day(&self) -> Result<Option<Date>, ApiError> {
        let day = self.store.local_setting(LAST_BACKUP)?;
        Ok(day.and_then(|day| day.parse().ok()))
    }

    fn first_change_day(&self) -> Result<Option<Date>, ApiError> {
        self.store.first_own_change_ms()?.map(local_day).transpose()
    }

    /// Replaces the live database with the backup at `path` (REQ-904, REQ-905; DEC-903 Q7).
    /// Any refusal leaves the live file byte-identical.
    pub fn backup_restore(&mut self, input: BackupRestoreInput) -> Result<RestoreDto, ApiError> {
        command("backup_restore", || {
            let started = Instant::now();
            let id = uuid::Uuid::now_v7().to_string();
            let out = self.restore(input, &id);
            self.reload_peers();
            match &out {
                Ok(dto) => tracing::info!(
                    backup_schema_version = dto.backup_schema_version,
                    schema_version = dto.schema_version,
                    elapsed_ms = elapsed_ms(started),
                    "backup restored"
                ),
                Err(e) => tracing::info!(code = ?e.code, "backup restore failed"),
            }
            out
        })
    }

    /// `id`: the device id this Mac will have.
    fn restore(&mut self, input: BackupRestoreInput, id: &str) -> Result<RestoreDto, ApiError> {
        let BackupRestoreInput { path, passphrase } = input;
        let passphrase = Passphrase::for_restore(passphrase);
        let (live, data_dir) = self.live_file()?;

        // 1. Header, then decrypt into a temp file beside the live one.
        let file = File::open(&path).map_err(|_| {
            ApiError::validation("the backup file cannot be read")
                .with_field("path", FieldReason::NotFound)
        })?;
        if !file.metadata().map_err(io_internal)?.is_file() {
            return Err(invalid("not a backup file"));
        }
        let mut reader = BufReader::new(file);
        let header = read_header(&mut reader)?;
        let candidate =
            TempFile::new(data_dir.join(format!("mrkrabs.restore-{}.tmp", uuid::Uuid::now_v7())));
        decrypt_into(reader, candidate.path(), &passphrase)?;

        // 2. Check and migrate the copy; the live database is not touched.
        let backup_schema_version = check_and_migrate(candidate.path(), &header, &self.store, id)?;

        // 3. Swap: pre-restore copy, close, atomic rename, reopen.
        let pre_restore = self.pre_restore_copy(&data_dir)?;
        let candidate = candidate.keep();
        self.swap_in(&live, &candidate, &data_dir.join(&pre_restore))?;
        prune_pre_restore(&data_dir);
        Ok(RestoreDto {
            backup_schema_version,
            schema_version: self.store.schema_version()?,
            pre_restore_file_name: pre_restore,
        })
    }

    /// The live database file and its folder.
    pub(crate) fn live_file(&self) -> Result<(PathBuf, PathBuf), ApiError> {
        let live = self.store.path().map(Path::to_path_buf);
        let live = live.ok_or_else(|| ApiError::validation("this needs a file-backed database"))?;
        let data_dir = self
            .data_dir()
            .ok_or_else(|| ApiError::internal("the database file has no folder"))?;
        Ok((live, data_dir))
    }

    fn data_dir(&self) -> Option<PathBuf> {
        self.store
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    /// A consistent copy of the live database as `mrkrabs.pre-restore-<UTC ms>.sqlite`.
    pub(crate) fn pre_restore_copy(&self, data_dir: &Path) -> Result<String, ApiError> {
        loop {
            let now = jiff::Timestamp::now();
            let name = format!(
                "{PRE_RESTORE_PREFIX}{}{:03}Z.sqlite",
                now.strftime("%Y%m%dT%H%M%S"),
                now.subsec_millisecond()
            );
            let dest = data_dir.join(&name);
            if !dest.exists() {
                snapshot_into(&self.store, &dest)?;
                return Ok(name);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Closes the live store, renames `candidate` over `live` and reopens. Should the reopen
    /// fail, the pre-restore copy is put back and reopened.
    ///
    /// Both files are on the disk before the live one is replaced: a power cut leaves one of them.
    pub(crate) fn swap_in(
        &mut self,
        live: &Path,
        candidate: &Path,
        pre_restore: &Path,
    ) -> Result<(), ApiError> {
        let candidate = TempFile::new(candidate.to_path_buf());
        for file in [candidate.path(), pre_restore] {
            let file = File::open(file).map_err(io_internal)?;
            file.sync_all().map_err(io_internal)?;
        }
        let old = self.replace_store(Store::open_in_memory()?);
        let renamed = old
            .close()
            .map_err(|_| ApiError::internal("the database could not be closed"))
            .and_then(|()| {
                for side in ["-wal", "-shm"] {
                    match fs::remove_file(with_suffix(live, side)) {
                        Ok(()) => {}
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => return Err(io_internal(e)),
                    }
                }
                fs::rename(candidate.path(), live).map_err(io_internal)
            });
        if let Err(e) = renamed {
            // Nothing was replaced: the live file is reopened as it is.
            self.replace_store(App::open(live)?.store);
            return Err(e);
        }
        candidate.keep();
        match App::open(live) {
            Ok(app) => {
                self.replace_store(app.store);
                Ok(())
            }
            Err(e) => {
                tracing::error!(code = ?e.code, "reopen after restore failed; putting the pre-restore copy back");
                fs::copy(pre_restore, live).map_err(io_internal)?;
                self.replace_store(App::open(live)?.store);
                Err(ApiError::internal(
                    "the restored database could not be opened",
                ))
            }
        }
    }
}

/// The civil date, in this Mac's time zone, of a moment in milliseconds since 1970.
fn local_day(ms: u64) -> Result<Date, ApiError> {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
        .map(|at| at.to_zoned(jiff::tz::TimeZone::system()).date())
        .and_then(|day| day.to_string().parse().ok())
        .ok_or_else(|| ApiError::internal("the first change has no civil date"))
}

/// Writes the backup's own day into the copy it is made from, so a restore brings it back.
fn date_snapshot(snapshot: &Path, day: Date) -> Result<(), ApiError> {
    // SQLite's error text can name the file, so it does not leave here.
    let failed = |_| ApiError::internal("the database copy could not be dated");
    let copy = Store::open(snapshot).map_err(failed)?;
    record_backup_day(&copy, day)?;
    copy.close().map_err(failed)
}

fn record_backup_day(store: &Store, day: Date) -> Result<(), ApiError> {
    Ok(store.write(|w| w.set_local_setting(LAST_BACKUP, &day.to_string()))?)
}

/// Encrypts `snapshot` with `passphrase` into `dest`, header first.
fn encrypt_into(
    header: &Header,
    snapshot: &Path,
    dest: &Path,
    passphrase: &Passphrase,
) -> Result<(), ApiError> {
    let out = File::options()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(io_internal)?;
    let mut out = BufWriter::new(out);
    out.write_all(MAGIC).map_err(io_internal)?;
    serde_json::to_writer(&mut out, header).map_err(ApiError::internal)?;
    out.write_all(b"\n").map_err(io_internal)?;
    let mut recipient = age::scrypt::Recipient::new(passphrase.0.clone());
    recipient.set_work_factor(SCRYPT_COST);
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
            .map_err(|_| ApiError::internal("the backup could not be encrypted"))?;
    let mut writer = encryptor.wrap_output(out).map_err(io_internal)?;
    io::copy(&mut File::open(snapshot).map_err(io_internal)?, &mut writer).map_err(io_internal)?;
    let out = writer.finish().map_err(io_internal)?;
    let file = out.into_inner().map_err(|e| io_internal(e.into_error()))?;
    file.sync_all().map_err(io_internal)
}

/// Puts the finished `partial` file under the first free `mrkrabs-<local time>[-n].mrkbackup`
/// name in `folder`: `create_new` claims the name (it fails rather than replace someone's file),
/// then the rename replaces only that empty claim. No hard links, which exFAT/FAT drives lack.
fn publish_without_overwrite(partial: &Path, folder: &Path) -> Result<String, ApiError> {
    let stamp = jiff::Zoned::now().strftime("%Y%m%d-%H%M%S").to_string();
    for n in 1..1000u32 {
        let name = if n == 1 {
            format!("mrkrabs-{stamp}.mrkbackup")
        } else {
            format!("mrkrabs-{stamp}-{n}.mrkbackup")
        };
        let dest = folder.join(&name);
        match File::options().write(true).create_new(true).open(&dest) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_internal(e)),
        }
        return match fs::rename(partial, &dest) {
            Ok(()) => Ok(name),
            Err(e) => {
                let _ = fs::remove_file(&dest);
                Err(io_internal(e))
            }
        };
    }
    Err(ApiError::new(
        ErrorCode::Conflict,
        "no free backup file name in the folder",
    ))
}

/// Reads the magic line and the JSON header (format v1 only).
fn read_header(reader: &mut impl Read) -> Result<Header, ApiError> {
    let mut magic = [0u8; MAGIC.len()];
    reader
        .read_exact(&mut magic)
        .map_err(|_| invalid("not a backup file"))?;
    if magic != MAGIC {
        return Err(invalid("not a backup file"));
    }
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        reader
            .read_exact(&mut byte)
            .map_err(|_| invalid("the backup header is cut off"))?;
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
        if line.len() > HEADER_MAX {
            return Err(invalid("the backup header is too long"));
        }
    }
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    let Format { format } =
        serde_json::from_slice(&line).map_err(|_| invalid("unreadable backup header"))?;
    if format > FORMAT {
        return Err(too_new());
    }
    if format != FORMAT {
        return Err(invalid("unknown backup format"));
    }
    let header: Header =
        serde_json::from_slice(&line).map_err(|_| invalid("unreadable backup header"))?;
    if header.schema_version > Store::latest_version() {
        return Err(too_new());
    }
    Ok(header)
}

/// Opens an age stream written with a scrypt cost of 2^`cost_max` at most. A higher one is
/// refused before any scrypt work.
fn open_stream(
    reader: impl Read,
    passphrase: &Passphrase,
    cost_max: u8,
) -> Result<impl Read, age::DecryptError> {
    let mut identity = age::scrypt::Identity::new(passphrase.0.clone());
    identity.set_max_work_factor(cost_max);
    age::Decryptor::new(reader)?.decrypt(std::iter::once(&identity as &dyn age::Identity))
}

/// Decrypts the age stream into a new file at `dest`. Any failure — wrong passphrase, a
/// truncated or tampered stream — is `BACKUP_PASSPHRASE` (DEC-903: indistinguishable).
fn decrypt_into(reader: impl Read, dest: &Path, passphrase: &Passphrase) -> Result<(), ApiError> {
    let mut stream =
        open_stream(reader, passphrase, SCRYPT_COST_MAX).map_err(|_| passphrase_error())?;
    let out = File::options()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(io_internal)?;
    let mut out = BufWriter::new(out);
    io::copy(&mut stream, &mut out).map_err(|_| passphrase_error())?;
    let file = out.into_inner().map_err(|e| io_internal(e.into_error()))?;
    file.sync_all().map_err(io_internal)
}

/// Checks the decrypted copy and migrates it to the latest schema; returns its schema version
/// as it was in the backup.
///
/// Then it makes the copy this Mac's again, with the device id `id`.
fn check_and_migrate(
    candidate: &Path,
    header: &Header,
    live: &Store,
    id: &str,
) -> Result<u32, ApiError> {
    let mut magic = [0u8; SQLITE_MAGIC.len()];
    let is_sqlite = File::open(candidate)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == SQLITE_MAGIC;
    if !is_sqlite {
        return Err(invalid("the backup does not hold a database"));
    }
    let mut store =
        open_copy(candidate).map_err(|_| invalid("the backup database cannot be opened"))?;
    let version = store
        .schema_version()
        .map_err(|_| invalid("the backup database cannot be read"))?;
    if version > Store::latest_version() {
        return Err(too_new());
    }
    if version != header.schema_version {
        return Err(invalid("the backup header does not match its database"));
    }
    if !store.integrity_ok().unwrap_or(false) {
        return Err(invalid("the backup database is damaged"));
    }
    if store
        .foreign_key_violations()
        .map_err(|_| invalid("the backup database cannot be read"))?
        > 0
    {
        return Err(invalid("the backup database has broken references"));
    }
    // ADR-0002: a Mr Krabs database never holds triggers or views.
    if store
        .sql_logic_object_count()
        .map_err(|_| invalid("the backup database cannot be read"))?
        > 0
    {
        return Err(invalid("the backup database holds triggers or views"));
    }
    // DEC-925: the shape is the one the migrations build at its version, so the migrations
    // below only ever run on a schema they were written for (X-904).
    if !store
        .schema_matches_migrations()
        .map_err(|_| invalid("the backup database cannot be read"))?
    {
        return Err(invalid(
            "the backup database does not match this app's schema",
        ));
    }
    store
        .migrate()
        .map_err(|_| invalid("the backup database cannot be brought up to date"))?;
    store.stamp_after(live)?;
    end_pairing_in_copy(&store, live)?;
    store.write(|w| {
        w.keep_final_marks(live)?;
        // It may have been made while this Mac was joining.
        w.set_joined_from(None)
    })?;
    // The other Mac may hold changes that this copy lacks: under a new id they come back.
    give_new_id(&mut store, id)?;
    store
        .close()
        .map_err(|_| invalid("the backup database cannot be closed"))?;
    Ok(version)
}

/// Keeps the newest [`PRE_RESTORE_KEEP`] pre-restore copies; best effort.
fn prune_pre_restore(data_dir: &Path) {
    let Ok(entries) = fs::read_dir(data_dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(PRE_RESTORE_PREFIX) && n.ends_with(".sqlite"))
        .collect();
    names.sort_unstable();
    let excess = names.len().saturating_sub(PRE_RESTORE_KEEP);
    for name in &names[..excess] {
        if fs::remove_file(data_dir.join(name)).is_err() {
            tracing::warn!("an old pre-restore copy could not be removed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F4: SQLite's VACUUM INTO error names its target file; the error that leaves must not.
    #[test]
    fn a_failed_snapshot_names_no_path() {
        let store = Store::open_in_memory().unwrap();
        let dest = Path::new("/nonexistent-b1-folder/inner/copy.sqlite");
        let e = snapshot_into(&store, dest).unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal);
        assert!(
            !e.message.contains("nonexistent-b1-folder"),
            "path leaked: {}",
            e.message
        );
    }

    /// Slice 11 of M7, N-739: on the copy, the pairing ends before the new id is given. That id is
    /// taken here by the other Mac, so giving it fails in between.
    #[test]
    fn a_restore_that_stops_before_the_new_id_leaves_the_live_database_as_it_was() {
        const TAKEN: &str = "0190d000-0000-7000-8000-0000000000d1";
        let dir = std::env::temp_dir().join(format!("mrk-restore-stops-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let live = dir.join("mrkrabs.sqlite");
        let mut app = App::open(&live).unwrap();
        app.store
            .write(|w| {
                w.put_other_device(&mrk_store::DeviceRow {
                    id: TAKEN.into(),
                    name: "otro Mac".into(),
                    public_key: None,
                    member_id: None,
                    paired_at: Some("2027-01-15T12:00:00Z".into()),
                    revoked_at: None,
                })
            })
            .unwrap();
        app.reload_peers();
        let folder = dir.join("respaldos");
        fs::create_dir_all(&folder).unwrap();
        let passphrase = "correct horse battery".to_owned();
        let input = BackupCreateInput {
            folder: folder.display().to_string(),
            passphrase: passphrase.clone(),
        };
        let made = app.backup_create(input).unwrap();
        app.store.empty_log().unwrap();
        let (before, device) = (fs::read(&live).unwrap(), app.peers().known().device);

        let input = BackupRestoreInput {
            path: folder.join(made.file_name).display().to_string(),
            passphrase,
        };
        assert!(app.restore(input, TAKEN).is_err());
        assert!(fs::read(&live).unwrap() == before, "the live file changed");
        // The app is still open on it, and still trusts the other Mac.
        app.reload_peers();
        let known = app.peers().known();
        assert_eq!(known.device, device);
        assert!(known.peer.is_some() && !known.must_pair_again);
        app.store.write(|w| w.set_local_setting("k", "1")).unwrap();
        for file in fs::read_dir(&dir).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            assert!(
                !name.ends_with(".tmp") && !name.starts_with(PRE_RESTORE_PREFIX),
                "{name}"
            );
        }
        drop(app);
        let _ = fs::remove_dir_all(&dir);
    }

    /// An age stream of `plain`, written with scrypt cost 2^`cost`.
    fn age_stream(plain: &[u8], passphrase: &Passphrase, cost: u8) -> Vec<u8> {
        let mut to = age::scrypt::Recipient::new(passphrase.0.clone());
        to.set_work_factor(cost);
        let mut out = Vec::new();
        let mut w = age::Encryptor::with_recipients(std::iter::once(&to as &dyn age::Recipient))
            .unwrap()
            .wrap_output(&mut out)
            .unwrap();
        w.write_all(plain).unwrap();
        w.finish().unwrap();
        out
    }

    fn temp_dest() -> TempFile {
        TempFile::new(std::env::temp_dir().join(format!("mrk-x920-{}", uuid::Uuid::now_v7())))
    }

    /// DEC-964 (X-920): 2^20 is the highest cost measured in files made before the cost was
    /// fixed. They open.
    #[test]
    fn x920_a_file_written_at_cost_20_opens() {
        let passphrase = Passphrase::for_restore("correct horse battery".into());
        let file = age_stream(b"synthetic bytes", &passphrase, 20);
        assert!(file.windows(4).any(|w| w == b" 20\n"), "not at cost 20");
        let dest = temp_dest();
        decrypt_into(&file[..], dest.path(), &passphrase).unwrap();
        assert_eq!(fs::read(dest.path()).unwrap(), b"synthetic bytes");
    }

    /// DEC-964: a file asking for 2^23 is refused before any scrypt work. `age` compares the
    /// cost with the limit first and says `ExcessiveWork`; a key it had computed and found wrong
    /// is another error. The file is a cheap one with its cost rewritten.
    #[test]
    fn x920_a_file_over_the_cost_limit_is_refused_without_scrypt_work() {
        let passphrase = Passphrase::for_restore("correct horse battery".into());
        let mut file = age_stream(b"synthetic bytes", &passphrase, 10);
        let at = file.windows(4).position(|w| w == b" 10\n").unwrap();
        file[at..at + 4].copy_from_slice(b" 23\n");

        // The code alone would not tell a refusal from a wrong key: read the cause.
        let cause = open_stream(&file[..], &passphrase, SCRYPT_COST_MAX).err();
        assert!(
            matches!(
                cause,
                Some(age::DecryptError::ExcessiveWork { required: 23, .. })
            ),
            "{cause:?}"
        );

        let dest = temp_dest();
        let e = decrypt_into(&file[..], dest.path(), &passphrase).unwrap_err();
        assert_eq!(e.code, ErrorCode::BackupPassphrase);
        assert!(!dest.path().exists());
    }

    /// DEC-964: the limit is the one given, never one timed on this machine. A timed one is 2^14
    /// or more, so it would accept this file both times.
    #[test]
    fn x920_the_cost_limit_is_the_one_given() {
        let passphrase = Passphrase::for_restore("correct horse battery".into());
        let file = age_stream(b"synthetic bytes", &passphrase, 10);
        let cause = open_stream(&file[..], &passphrase, 9).err();
        assert!(
            matches!(
                cause,
                Some(age::DecryptError::ExcessiveWork { required: 10, .. })
            ),
            "{cause:?}"
        );
        assert!(open_stream(&file[..], &passphrase, 10).is_ok());
    }

    #[test]
    fn passphrase_needs_eight_unicode_scalar_values() {
        assert!(Passphrase::for_backup("ñ".repeat(7)).is_err());
        assert!(Passphrase::for_backup("ñ".repeat(8)).is_ok());
        let e = Passphrase::for_backup("short".into()).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
        assert_eq!(
            e.fields.unwrap()["passphrase"],
            "errors.field.passphraseTooShort"
        );
    }

    #[test]
    fn passphrase_is_never_printed() {
        let p = Passphrase::for_backup("correct horse battery".into()).unwrap();
        assert_eq!(format!("{p:?}"), "Passphrase(..)");
        let input = BackupCreateInput {
            folder: "/secret/folder".into(),
            passphrase: "correct horse battery".into(),
        };
        let shown = format!("{input:?}");
        assert!(!shown.contains("correct horse") && !shown.contains("/secret/folder"));
    }

    #[test]
    fn header_refuses_other_files_and_newer_formats() {
        let read = |bytes: &[u8]| read_header(&mut &bytes[..]).map(|h| h.schema_version);
        assert_eq!(
            read(b"%PDF-1.7").unwrap_err().code,
            ErrorCode::BackupInvalid
        );
        assert_eq!(
            read(b"mrkrabs-backup\nnot json\n").unwrap_err().code,
            ErrorCode::BackupInvalid
        );
        assert_eq!(
            read(b"mrkrabs-backup\n{\"format\":2}\n").unwrap_err().code,
            ErrorCode::BackupTooNew
        );
        let latest = Store::latest_version();
        let newer = format!(
            "mrkrabs-backup\n{{\"format\":1,\"schemaVersion\":{},\"appVersion\":\"9\"}}\n",
            latest + 1
        );
        assert_eq!(
            read(newer.as_bytes()).unwrap_err().code,
            ErrorCode::BackupTooNew
        );
        let ok = format!(
            "mrkrabs-backup\n{{\"format\":1,\"schemaVersion\":{latest},\"appVersion\":\"9\"}}\n"
        );
        assert_eq!(read(ok.as_bytes()).unwrap(), latest);
    }
}
