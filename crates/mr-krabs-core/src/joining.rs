//! A new identity for this Mac, and the way in and out of joining a household (docs/05, ADR-0026).

use std::fs;
use std::path::{Path, PathBuf};

use mrk_store::{Store, StoreError, Write};

use crate::backup::{TempFile, open_copy, snapshot_into};
use crate::peers::{conflict, end_pairing_in_copy};
use crate::{ApiError, App};

impl App {
    /// Keeps the data and gives this Mac a new device id: `id`, or one made here. Ends the pairing.
    /// Answers the new id.
    pub fn take_new_identity(&mut self, id: Option<&str>) -> Result<String, ApiError> {
        let id = match id {
            Some(id) => self.unknown_id(id)?,
            None => uuid::Uuid::now_v7().to_string(),
        };
        let given = give_new_id(&mut self.store, &id);
        self.reload_peers();
        given?;
        tracing::info!("a new identity");
        Ok(id)
    }

    /// `id`, if it is a device id as the app writes them and this database doesn't know it.
    fn unknown_id(&self, id: &str) -> Result<String, ApiError> {
        let parsed = uuid::Uuid::parse_str(id).map(|u| u.to_string());
        if parsed.is_ok_and(|u| u == id) {
            if self.store.knows_device(id)? {
                return Err(conflict("a known device id"));
            }
            return Ok(id.to_owned());
        }
        Err(ApiError::validation("not a device id"))
    }

    /// Puts an empty database with the device id `id` in the place of this one, after an automatic
    /// copy. Answers the copy's file name.
    ///
    /// Making the copy removes no older one: tries that are cancelled would use up the person's own.
    /// Refused while this Mac is joining: it would copy the half-joined data over the way back.
    pub fn replace_with_empty(&mut self, id: &str) -> Result<String, ApiError> {
        let id = self.unknown_id(id)?;
        if self.joining()?.is_some() {
            return Err(conflict("this Mac is joining already"));
        }
        let (live, data_dir) = self.live_file()?;
        let copy = self.pre_restore_copy(&data_dir)?;
        let kept = data_dir.join(&copy);
        let empty = TempFile::new(temp_file(&data_dir));
        if make_empty(empty.path(), &id, &copy).is_err() {
            // The live database is as it was: nobody needs this copy. SQLite's error text can name the
            // file, so it does not leave here.
            let _ = fs::remove_file(&kept);
            return Err(ApiError::internal("an empty database could not be made"));
        }
        let swapped = self.swap_in(&live, &empty.keep(), &kept);
        self.reload_peers();
        swapped?;
        tracing::info!("replaced with an empty database");
        Ok(copy)
    }

    /// The file name of the copy to go back to while this Mac is joining. Its join ends when it has
    /// a member (N-806).
    pub fn joining(&self) -> Result<Option<String>, ApiError> {
        if self.store.local_member_id()?.is_some() {
            return Ok(None);
        }
        Ok(self.store.joined_from()?)
    }

    /// Cancels the join: the copy it started from comes back whole, and is used up. Nothing to do
    /// when no join was started, so it can be repeated. Refused once the join has ended: the other
    /// Mac may have removed what it thinks is here.
    pub fn put_back(&mut self) -> Result<(), ApiError> {
        let Some(copy) = self.store.joined_from()? else {
            return Ok(());
        };
        if self.joining()?.is_none() {
            return Err(conflict("the join has ended"));
        }
        let (live, data_dir) = self.live_file()?;
        let copy = data_dir.join(copy);
        // The copy itself stays as it is until its data is live.
        let candidate = TempFile::new(temp_file(&data_dir));
        fs::copy(&copy, candidate.path())
            .map_err(|_| ApiError::internal("the copy can't be read"))?;
        check_whole(candidate.path())?;
        let half_joined = TempFile::new(temp_file(&data_dir));
        snapshot_into(&self.store, half_joined.path())?;
        let swapped = self.swap_in(&live, &candidate.keep(), half_joined.path());
        self.reload_peers();
        swapped?;
        if fs::remove_file(&copy).is_err() {
            tracing::warn!("the copy of a cancelled join could not be removed");
        }
        tracing::info!("put back as it was before joining");
        Ok(())
    }

    /// Forgets a Mac that cancelled its join. What this Mac holds of its changes stays. Nothing to do
    /// for one it doesn't know. Refused once the join was final, and for an id this Mac had before:
    /// it says whose its changes are.
    pub fn forget_peer(&mut self, id: &str) -> Result<(), ApiError> {
        self.store.write(|w| {
            let others = self.store.other_devices()?;
            let Some(other) = others.into_iter().find(|d| d.id == id) else {
                return Ok(());
            };
            let me = self.store.local_member_id()?;
            if me.is_some() && other.member_id == me {
                return Err(conflict("an earlier id of this Mac"));
            }
            if self.store.is_join_final(id)? {
                return Err(conflict("that Mac has joined"));
            }
            w.forget_came(id)?;
            Ok::<_, ApiError>(w.delete_other_device(id)?)
        })?;
        self.reload_peers();
        tracing::info!("a Mac that cancelled was forgotten");
        Ok(())
    }
}

/// Makes a restored `copy` ready to take the place of `live`, as another device: `id`. The other Mac
/// may hold changes that the copy lacks: under a new id they come back.
///
/// A live database that can't be read stops nothing. It may have been paired, so the copy asks to
/// pair again.
pub(crate) fn take_place_of(copy: &mut Store, live: &Store, id: &str) -> Result<(), ApiError> {
    copy.stamp_after(live)?;
    if end_pairing_in_copy(copy, live).is_err() {
        copy.write(end_pairings)?;
    }
    copy.write(|w| {
        w.keep_final_marks(live)?;
        // It may have been made while this Mac was joining.
        w.set_joined_from(None)
    })?;
    give_new_id(copy, id)
}

/// Ends the pairings of `store`, if it has any, and gives it the device id `id`. All or nothing.
fn give_new_id(store: &mut Store, id: &str) -> Result<(), ApiError> {
    // As `end_pairing_in_copy` tells it, which is M8's: a restore looks at two databases, this at one.
    let mut others = store.other_devices()?.into_iter();
    let was_paired = store.must_pair_again()? || others.any(|d| d.revoked_at.is_none());
    store.write(|w| {
        if was_paired {
            end_pairings(w)?;
        }
        w.retire_local_device(id, &now())
    })?;
    store.ensure_local_device()?;
    Ok(())
}

/// Trusts nobody until it is paired again, as `end_pairing_in_copy` leaves a copy.
fn end_pairings(w: &Write<'_>) -> Result<(), StoreError> {
    w.revoke_other_devices(&now())?;
    w.set_must_pair_again(true)
}

fn now() -> String {
    format!("{:.6}", jiff::Timestamp::now())
}

/// A new name beside the live database, for a file that will take its place.
fn temp_file(data_dir: &Path) -> PathBuf {
    data_dir.join(format!("mrkrabs.joining-{}.tmp", uuid::Uuid::now_v7()))
}

/// Makes the database of a Mac with no household, whose device id is `id` and which can go back to
/// `copy`.
fn make_empty(path: &Path, id: &str, copy: &str) -> Result<(), StoreError> {
    let mut store = Store::open(path)?;
    store.migrate()?;
    store.ensure_local_device()?;
    store.write(|w| {
        w.set_local_device_id(id)?;
        w.set_joined_from(Some(copy))
    })?;
    store.close()
}

/// The file at `path` is a whole database of this app's.
fn check_whole(path: &Path) -> Result<(), ApiError> {
    let is_whole = || -> Result<bool, StoreError> {
        let store = open_copy(path)?;
        let is_whole = store.integrity_ok()? && store.local_device()?.is_some();
        store.close()?;
        Ok(is_whole)
    };
    if is_whole().unwrap_or(false) {
        Ok(())
    } else {
        Err(ApiError::internal("the copy is damaged"))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write as _};

    use pretty_assertions::assert_eq;

    use super::*;
    use crate::ErrorCode;
    use crate::api::{
        BackupCreateInput, BackupRestoreInput, HouseholdInput, MemberColor, MemberInput,
    };

    const ID: &str = "0190d000-0000-7000-8000-0000000000c1";

    /// An app with a household, in a folder of its own.
    fn app_in(name: &str) -> (PathBuf, App) {
        let dir = std::env::temp_dir().join(format!("mrk-joining-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut app = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
        create_household(&mut app);
        (dir, app)
    }
    fn create_household(app: &mut App) {
        app.household_create(HouseholdInput {
            name: "Casa".into(),
            my_name: "Ana".into(),
            base_currency: "CLP".into(),
            locale: None,
        })
        .unwrap();
    }
    fn device(app: &App) -> String {
        app.store.local_device().unwrap().unwrap().id
    }

    /// Each step is made as the calls make it, and the app closes there.
    #[test]
    fn a_crash_between_two_steps_leaves_the_data_live_or_a_way_back() {
        let (dir, app) = app_in("crash");
        let live = dir.join("mrkrabs.sqlite");
        let own = device(&app);
        let reopen = |app: App| {
            drop(app);
            App::open(&live).unwrap()
        };

        // Replacing: the copy and the empty database are made, and the live one is still the old.
        let copy = app.pre_restore_copy(&dir).unwrap();
        make_empty(&temp_file(&dir), ID, &copy).unwrap();
        let mut app = reopen(app);
        assert_eq!((device(&app), app.joining().unwrap()), (own.clone(), None));
        assert!(app.household_row().is_ok());

        // Putting back: the two files are made, and the live one is still the empty one.
        let copy = app.replace_with_empty(ID).unwrap();
        let (candidate, half_joined) = (temp_file(&dir), temp_file(&dir));
        fs::copy(dir.join(&copy), &candidate).unwrap();
        snapshot_into(&app.store, &half_joined).unwrap();
        let mut app = reopen(app);
        assert_eq!(device(&app), ID);
        assert_eq!(app.joining().unwrap(), Some(copy.clone()));

        // The data is live again, and its copy wasn't removed yet.
        app.swap_in(&live, &candidate, &half_joined).unwrap();
        let mut app = reopen(app);
        app.put_back().unwrap();
        assert_eq!((device(&app), app.joining().unwrap()), (own, None));
        assert!(app.household_row().is_ok());
        assert!(dir.join(&copy).exists());
        drop(app);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_made_while_joining_isnt_joining_once_restored() {
        let (dir, mut app) = app_in("backup");
        app.replace_with_empty(ID).unwrap();
        let folder = dir.join("respaldos");
        fs::create_dir_all(&folder).unwrap();
        let passphrase = "correct horse battery".to_owned();
        let made = app
            .backup_create(BackupCreateInput {
                folder: folder.display().to_string(),
                passphrase: passphrase.clone(),
            })
            .unwrap();
        app.backup_restore(BackupRestoreInput {
            path: folder.join(made.file_name).display().to_string(),
            passphrase,
        })
        .unwrap();
        assert_eq!(app.joining().unwrap(), None);
        app.put_back().unwrap();
        assert!(app.store.local_member_id().unwrap().is_none());
        drop(app);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Writes over the first page of each part of `table` in the open database of `app`.
    fn damage(app: &App, live: &Path, table: &str) {
        // `PRAGMA wal_checkpoint(TRUNCATE)`: a page that is still in the log would be read from there.
        app.store.empty_log().unwrap();
        let log = fs::metadata(live.with_extension("sqlite-wal")).unwrap();
        assert_eq!(log.len(), 0);
        let connection = app.store.connection();
        let size: i64 = connection
            .query_row("PRAGMA page_size", [], |r| r.get(0))
            .unwrap();
        let sql = "SELECT rootpage FROM sqlite_master WHERE tbl_name = ?1 AND rootpage > 0";
        let mut parts = connection.prepare(sql).unwrap();
        let pages: Vec<i64> = parts
            .query_map([table], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(!pages.is_empty());
        let mut file = fs::File::options().write(true).open(live).unwrap();
        for page in pages {
            let at = u64::try_from((page - 1) * size).unwrap();
            file.seek(SeekFrom::Start(at)).unwrap();
            file.write_all(&vec![0xa5; usize::try_from(size).unwrap()])
                .unwrap();
        }
        // The open connection would answer from the pages it has in memory.
        connection.execute_batch("PRAGMA shrink_memory").unwrap();
    }

    /// X-741. What the open app knows still counts: what is changed next is later than what was lost.
    /// A whole restore over such a file stops later, at the copy it makes of it first.
    #[test]
    fn a_copy_takes_the_place_of_a_database_with_a_damaged_log() {
        const NOW: u64 = 1_800_000_000_000;
        let max = "SELECT max(hlc) FROM change_log";
        let last = |app: &App| -> i64 {
            let connection = app.store.connection();
            connection.query_row(max, [], |r| r.get(0)).unwrap()
        };
        let (dir, mut live) = app_in("damaged-log");
        live.set_now_ms(Some(NOW + 3_600_000));
        live.member_add(MemberInput {
            display_name: "Beto".into(),
            color: MemberColor::MemberB,
        })
        .unwrap();
        let lost = last(&live);
        damage(&live, &dir.join("mrkrabs.sqlite"), "change_log");
        let connection = live.store.connection();
        let read = connection.query_row(max, [], |r| r.get::<_, i64>(0));
        let error = read.expect_err("the log can still be read").to_string();
        assert!(error.contains("malformed"), "{error}");

        let mut copy = App::open_in_memory().unwrap();
        copy.set_now_ms(Some(NOW));
        take_place_of(&mut copy.store, &live.store, ID).unwrap();
        assert_eq!(device(&copy), ID);
        create_household(&mut copy);
        assert!(last(&copy) > lost);
        drop(live);
        let _ = fs::remove_dir_all(&dir);
    }

    /// X-741: which Macs it trusted can't be read.
    #[test]
    fn a_copy_that_replaces_an_unreadable_database_asks_to_pair_again() {
        for is_readable in [true, false] {
            let live = App::open_in_memory().unwrap().store;
            if !is_readable {
                let sql = "ALTER TABLE device RENAME TO device_lost";
                live.connection().execute_batch(sql).unwrap();
            }
            let mut copy = App::open_in_memory().unwrap().store;
            take_place_of(&mut copy, &live, ID).unwrap();
            assert_eq!(copy.must_pair_again().unwrap(), !is_readable);
            assert_eq!(copy.local_device().unwrap().unwrap().id, ID);
        }
    }

    #[test]
    fn an_earlier_id_of_this_mac_isnt_forgotten() {
        let (dir, mut app) = app_in("own");
        let own = device(&app);
        app.take_new_identity(Some(ID)).unwrap();
        let code = app.forget_peer(&own).unwrap_err().code;
        assert_eq!(code, ErrorCode::Conflict);
        assert!(app.store.knows_device(&own).unwrap());
        let others = app.store.other_devices().unwrap();
        assert!(others.iter().any(|d| d.id == own));
        drop(app);
        let _ = fs::remove_dir_all(&dir);
    }
}
