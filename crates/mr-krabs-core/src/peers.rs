//! Whom this Mac trusts (docs/05): the rows a pairing saves, and what is known of them without
//! waiting for the app, which an import may hold for long.

use std::sync::{Arc, Mutex};

use mrk_net::{OtherMac, PublicKey};
use mrk_store::{DeviceRow, Store, Write};
use uuid::Uuid;

use crate::api::{AccountChangeDto, TooLargeDto, WhatStays};
use crate::shares::RECEIVABLE;
use crate::support::{command, lock};
use crate::{ApiError, App, ErrorCode};

/// What the database says of this Mac and the other one.
#[derive(Clone, Default)]
pub(crate) struct Known {
    /// This Mac's id, empty when it can't be read.
    pub device: String,
    /// The public half of the key it paired with.
    pub key: Option<PublicKey>,
    pub peer: Option<Peer>,
    /// A restored backup ended the pairing.
    pub must_pair_again: bool,
    /// With `peer`, when neither had anything left to send.
    pub last_sync: Option<String>,
}

/// The other Mac: saved and not revoked.
#[derive(Clone)]
pub(crate) struct Peer {
    pub device: String,
    pub name: String,
    /// `None` when it can't be read, as in a damaged database: then nobody is trusted.
    pub key: Option<PublicKey>,
    /// Whether joining has begun. Until then nothing is sent to it nor taken from it.
    pub has_joined: bool,
}

/// The app's copy of [`Known`], which changes with the database.
#[derive(Default)]
pub(crate) struct Peers {
    known: Mutex<Known>,
    listener: Mutex<Option<Listener>>,
}

type Listener = Arc<dyn Fn() + Send + Sync>;

impl Peers {
    pub fn known(&self) -> Known {
        lock(&self.known).clone()
    }

    pub fn trusts(&self, key: &PublicKey) -> bool {
        let known = lock(&self.known);
        known
            .peer
            .as_ref()
            .is_some_and(|peer| peer.key == Some(*key))
    }

    /// Calls `f` after each change, on the thread that holds the app: it must not ask for it.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *lock(&self.listener) = Some(Arc::new(f));
    }

    fn set(&self, known: Known) {
        *lock(&self.known) = known;
        let listener = lock(&self.listener).clone();
        if let Some(f) = listener {
            f();
        }
    }
}

/// How things were before a pairing was saved.
pub(crate) struct Before {
    saved: DeviceRow,
    /// The same Mac, if it was known already.
    row: Option<DeviceRow>,
    key: Option<Vec<u8>>,
    must_pair_again: bool,
}

impl App {
    /// What changes with the database, for whoever can't wait for the app.
    pub(crate) fn peers(&self) -> Arc<Peers> {
        self.peers.clone()
    }

    /// Reads again whom to trust. Nobody, if the database doesn't tell.
    pub(crate) fn reload_peers(&self) {
        let known = read_known(&self.store).unwrap_or_else(|e| {
            tracing::error!(code = ?e.code, "the paired Mac could not be read");
            Known::default()
        });
        self.peers.set(known);
    }

    /// Saves the other Mac and this one's public key, in the place of a pairing that a restore
    /// ended. Refused when another Mac is paired already, and when this Mac is no longer `device`,
    /// as after a restore. It doesn't sync yet: `paired_at` stays empty.
    pub(crate) fn save_peer(
        &mut self,
        device: &str,
        key: &PublicKey,
        other: &OtherMac,
        name: &str,
    ) -> Result<Before, ApiError> {
        let saved = DeviceRow {
            id: Uuid::from_bytes(other.device_id).to_string(),
            name: name.to_owned(),
            public_key: Some(other.key.as_bytes().to_vec()),
            member_id: None,
            paired_at: None,
            revoked_at: None,
        };
        let before = self.store.write(|w| {
            let me = local(&self.store)?;
            if me.id != device {
                return Err(conflict("this Mac's device changed meanwhile"));
            }
            let others = self.store.other_devices()?;
            if others.iter().any(|d| d.revoked_at.is_none()) {
                return Err(already_paired());
            }
            let before = Before {
                row: others.into_iter().find(|d| d.id == saved.id),
                key: me.public_key,
                must_pair_again: self.store.must_pair_again()?,
                saved,
            };
            w.set_local_key(Some(key.as_bytes()))?;
            w.put_other_device(&before.saved)?;
            w.set_must_pair_again(false)?;
            w.set_last_sync(None)?;
            Ok(before)
        })?;
        self.reload_peers();
        Ok(before)
    }

    /// Puts back what [`App::save_peer`] changed, unless the pairing has ended in another way.
    pub(crate) fn undo_peer(&mut self, before: &Before) -> Result<(), ApiError> {
        self.store.write(|w| {
            if !self.store.other_devices()?.contains(&before.saved) {
                return Ok(());
            }
            match &before.row {
                Some(row) => w.put_other_device(row)?,
                None => w.delete_other_device(&before.saved.id)?,
            }
            w.set_local_key(before.key.as_deref())?;
            w.set_must_pair_again(before.must_pair_again)?;
            Ok::<_, ApiError>(())
        })?;
        self.reload_peers();
        Ok(())
    }

    /// Trusts nobody, and forgets that it had to be paired again.
    pub(crate) fn revoke_peers(&mut self) -> Result<(), ApiError> {
        self.store.write(|w| {
            w.revoke_other_devices(&now())?;
            w.set_must_pair_again(false)
        })?;
        self.reload_peers();
        Ok(())
    }

    /// Neither Mac had anything left to send just now. Nothing to do if it has been unpaired
    /// meanwhile.
    pub(crate) fn note_sync(&mut self) -> Result<(), ApiError> {
        if self.peers.known().peer.is_none() {
            return Ok(());
        }
        self.store.write(|w| w.set_last_sync(Some(&now())))?;
        self.reload_peers();
        Ok(())
    }

    /// The transaction with this id as its person knows it, if it is one.
    pub(crate) fn too_large(&self, id: &str) -> Result<Option<TooLargeDto>, ApiError> {
        let Some(entry) = self.store.entry(id)? else {
            return Ok(None);
        };
        let mut description = entry.description;
        if description.trim().is_empty() {
            let mut legs = self.store.postings_of(&[entry.id])?.into_iter();
            if let Some(id) = legs.find_map(|leg| leg.category_id.filter(|_| !leg.deleted)) {
                let category = self.store.category(&id)?;
                description = category.map(|c| c.name).unwrap_or_default();
            }
        }
        Ok(Some(TooLargeDto {
            description,
            date: entry.entry_date,
        }))
    }

    /// Trusts nobody until it is paired again: this database isn't the one that was paired.
    /// Nothing to do if it has been unpaired meanwhile.
    pub(crate) fn end_pairing_of_another_mac(&mut self) -> Result<(), ApiError> {
        if self.peers.known().peer.is_none() {
            return Ok(());
        }
        self.store.write(end_pairings)?;
        self.reload_peers();
        Ok(())
    }

    /// Whether this Mac may show a code: it needs somebody to pair with.
    pub(crate) fn check_has_partner(&self) -> Result<(), ApiError> {
        self.household_row()?;
        if self.store.members()?.len() < 2 {
            return Err(conflict("the household has one member"));
        }
        Ok(())
    }

    /// The partner's accounts of which something will no longer be seen here once the two Macs
    /// share the household, and what stays of each.
    pub fn sync_pair_changes(&self) -> Result<Vec<AccountChangeDto>, ApiError> {
        command("sync_pair_changes", || {
            let me = self.me()?;
            let legs = self.store.account_legs()?;
            let has_something = |id: &str| legs.iter().any(|leg| leg.live && leg.account_id == id);
            let accounts = self.store.accounts()?.into_iter();
            let changes = accounts.filter_map(|a| {
                let is_the_partners =
                    a.scope == "personal" && a.owner_member_id.as_ref().is_some_and(|m| *m != me);
                let stays = match a.visibility.as_str() {
                    "private" => WhatStays::Nothing,
                    "shared_summary" if has_something(&a.id) => WhatStays::Balance,
                    _ => return None,
                };
                is_the_partners.then(|| AccountChangeDto {
                    can_change: a.system_role.as_deref() != Some(RECEIVABLE),
                    id: a.id,
                    name: a.name,
                    stays,
                })
            });
            Ok(changes.collect())
        })
    }
}

/// Ends the pairing in a restored `copy` that will take the place of `live`: the keys and the device
/// it names may no longer be this Mac's (REQ-813).
pub(crate) fn end_pairing_in_copy(copy: &Store, live: &Store) -> Result<(), ApiError> {
    // A damaged one may have been, and a restore is how its person gets out of that (X-850).
    let live_was_paired = was_paired(live).unwrap_or_else(|e| {
        tracing::warn!(code = ?e.code, "whether this Mac was paired could not be read");
        true
    });
    if live_was_paired || was_paired(copy)? {
        copy.write(end_pairings)?;
    }
    Ok(())
}

/// Whether `store` trusts another Mac, or did until a restore. Inside a change of the same store it
/// sees what that change has done.
pub(crate) fn was_paired(store: &Store) -> Result<bool, ApiError> {
    let mut others = store.other_devices()?.into_iter();
    Ok(store.must_pair_again()? || others.any(|d| d.revoked_at.is_none()))
}

/// Trusts nobody until it is paired again, as part of the change `w`. Once that is saved, an open app
/// needs [`App::reload_peers`].
pub(crate) fn end_pairings(w: &Write<'_>) -> Result<(), ApiError> {
    w.revoke_other_devices(&now())?;
    w.set_must_pair_again(true)?;
    Ok(())
}

fn read_known(store: &Store) -> Result<Known, ApiError> {
    let me = local(store)?;
    let mut others = store.other_devices()?.into_iter();
    let key = |bytes: Option<Vec<u8>>| bytes.and_then(|b| PublicKey::try_from(&b[..]).ok());
    let peer = others.find(|d| d.revoked_at.is_none()).map(|d| Peer {
        device: d.id,
        name: d.name,
        key: key(d.public_key),
        has_joined: d.paired_at.is_some(),
    });
    Ok(Known {
        device: me.id,
        key: key(me.public_key),
        peer,
        must_pair_again: store.must_pair_again()?,
        last_sync: store.last_sync()?,
    })
}

fn local(store: &Store) -> Result<DeviceRow, ApiError> {
    let me = store.local_device()?;
    me.ok_or_else(|| ApiError::internal("no local device"))
}

fn now() -> String {
    format!("{:.6}", jiff::Timestamp::now())
}

pub(crate) fn already_paired() -> ApiError {
    conflict("a Mac is paired already")
}

pub(crate) fn conflict(message: &str) -> ApiError {
    ApiError::new(ErrorCode::Conflict, message)
}

#[cfg(test)]
mod tests {
    use mrk_net::StaticKey;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::api::{BackupCreateInput, BackupRestoreInput};

    fn key(n: u8) -> PublicKey {
        StaticKey::from_bytes([n; 32]).unwrap().public()
    }

    fn other(n: u8, key_of: u8) -> OtherMac {
        OtherMac {
            key: key(key_of),
            device_id: [n; 16],
            card: Vec::new(),
        }
    }

    fn rows(app: &App) -> Vec<(String, bool)> {
        let all = app.store.other_devices().unwrap().into_iter();
        all.map(|d| (d.name, d.revoked_at.is_some())).collect()
    }

    #[test]
    fn a_pairing_is_saved_undone_and_ended_and_memory_follows() {
        let mut app = App::open_in_memory().unwrap();
        let peers = app.peers();
        let me = peers.known().device;
        let before = app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        assert!(peers.trusts(&key(2)) && !peers.trusts(&key(1)));
        assert!(peers.known().key == Some(key(1)));
        let second = app.save_peer(&me, &key(1), &other(3, 3), "Dos").err();
        assert_eq!(second.unwrap().code, ErrorCode::Conflict);

        app.undo_peer(&before).unwrap();
        assert!(rows(&app).is_empty());
        assert!(peers.known().key.is_none() && !peers.trusts(&key(2)));

        // A Mac known from before goes back to being revoked.
        app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        app.revoke_peers().unwrap();
        let before = app
            .save_peer(&me, &key(4), &other(2, 5), "Otro nombre")
            .unwrap();
        assert_eq!(rows(&app), [("Otro nombre".to_owned(), false)]);
        app.undo_peer(&before).unwrap();
        assert_eq!(rows(&app), [("Uno".to_owned(), true)]);
        assert!(peers.known().key == Some(key(1)));
    }

    #[test]
    fn the_time_of_the_last_sync_moves_with_each_and_goes_with_a_new_pairing() {
        let mut app = App::open_in_memory().unwrap();
        let me = app.peers().known().device;
        let last = |app: &App| app.peers().known().last_sync;
        app.note_sync().unwrap();
        assert_eq!(last(&app), None, "with nobody");
        app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        let start = now();
        app.note_sync().unwrap();
        let first = last(&app).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        app.note_sync().unwrap();
        let second = last(&app).unwrap();
        assert!(start <= first && first < second && second <= now());

        app.revoke_peers().unwrap();
        app.save_peer(&me, &key(1), &other(3, 3), "Dos").unwrap();
        assert_eq!(last(&app), None, "it is the other Mac's");
    }

    /// Undoing it later would take away the notice, or bring back what was revoked.
    #[test]
    fn a_pairing_that_ended_in_another_way_is_not_undone() {
        let mut app = App::open_in_memory().unwrap();
        let me = app.peers().known().device;
        let before = app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        app.end_pairing_of_another_mac().unwrap();
        app.undo_peer(&before).unwrap();
        assert_eq!(rows(&app), [("Uno".to_owned(), true)]);
        assert!(app.peers().known().must_pair_again);
    }

    #[test]
    fn the_notice_to_pair_again_outlasts_an_undo_and_another_restore() {
        let mut app = App::open_in_memory().unwrap();
        let me = app.peers().known().device;
        app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        app.end_pairing_of_another_mac().unwrap();
        let before = app.save_peer(&me, &key(4), &other(3, 3), "Dos").unwrap();
        assert!(!app.peers().known().must_pair_again);
        app.undo_peer(&before).unwrap();
        assert!(app.peers().known().must_pair_again);

        let copy = App::open_in_memory().unwrap();
        end_pairing_in_copy(&copy.store, &app.store).unwrap();
        assert!(copy.store.must_pair_again().unwrap());
    }

    #[test]
    fn a_window_of_another_device_saves_nothing() {
        let mut app = App::open_in_memory().unwrap();
        let old = Uuid::now_v7().to_string();
        let refused = app.save_peer(&old, &key(1), &other(2, 2), "Uno").err();
        assert_eq!(refused.unwrap().code, ErrorCode::Conflict);
        assert!(rows(&app).is_empty());
    }

    #[test]
    fn a_copy_must_be_paired_again_if_either_database_was_paired() {
        for (live_is_paired, copy_is_paired) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let app_that = |is_paired: bool| {
                let mut app = App::open_in_memory().unwrap();
                let me = app.peers().known().device;
                if is_paired {
                    app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
                }
                app
            };
            let (live, copy) = (app_that(live_is_paired), app_that(copy_is_paired));
            end_pairing_in_copy(&copy.store, &live.store).unwrap();
            copy.reload_peers();
            let known = copy.peers().known();
            assert_eq!(known.must_pair_again, live_is_paired || copy_is_paired);
            assert!(known.peer.is_none());
        }
    }

    #[test]
    fn a_pairing_is_read_and_ended_inside_a_change_that_is_open() {
        let mut app = App::open_in_memory().unwrap();
        let me = app.peers().known().device;
        let is_paired = |app: &App| was_paired(&app.store).unwrap();
        assert!(!is_paired(&app));
        app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();

        // What fails later in the same change takes it back.
        let failed = app.store.write(|w| {
            assert!(was_paired(&app.store)?);
            end_pairings(w)?;
            assert!(app.store.must_pair_again()?);
            Err::<(), _>(conflict("later"))
        });
        assert_eq!(failed.unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(rows(&app), [("Uno".to_owned(), false)]);
        assert!(!app.store.must_pair_again().unwrap());

        app.store.write(end_pairings).unwrap();
        assert_eq!(rows(&app), [("Uno".to_owned(), true)]);
        // It asks to be paired again, so it was.
        assert!(app.store.must_pair_again().unwrap() && is_paired(&app));
        app.revoke_peers().unwrap();
        assert!(!is_paired(&app), "unpaired by its person");
    }

    /// Makes "pair again" a text that isn't text: what is read of a Mac itself never fails for that.
    fn garble(app: &App) {
        let sql = "INSERT INTO local_setting VALUES ('sync.pair_again', CAST(x'FF' AS TEXT))";
        assert_eq!(app.store.connection().execute(sql, []).unwrap(), 1);
        assert!(app.store.must_pair_again().is_err());
    }

    fn unpaired(mut app: App) -> App {
        let me = app.peers().known().device;
        app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        app.revoke_peers().unwrap();
        app
    }

    #[test]
    fn a_live_database_that_cannot_be_read_counts_as_paired_and_a_copy_does_not() {
        let app = || unpaired(App::open_in_memory().unwrap());
        let (live, copy) = (app(), app());
        end_pairing_in_copy(&copy.store, &live.store).unwrap();
        assert!(!copy.store.must_pair_again().unwrap());

        garble(&live);
        end_pairing_in_copy(&copy.store, &live.store).unwrap();
        assert!(copy.store.must_pair_again().unwrap());

        let (live, copy) = (app(), app());
        garble(&copy);
        assert!(end_pairing_in_copy(&copy.store, &live.store).is_err());
    }

    /// Overwrites in the file the page where `what`, a small table or index, begins.
    fn damage_page(app: &App, what: &str) {
        use std::io::{Seek, SeekFrom, Write};
        let db = app.store.connection();
        let number = |sql: &str| db.query_row(sql, [], |r| r.get::<_, u32>(0)).unwrap();
        let sql = format!("SELECT rootpage FROM sqlite_schema WHERE name = '{what}'");
        let (page, size) = (number(&sql), number("PRAGMA page_size"));
        // All of it in the one file, and none of it left in memory.
        assert_eq!(number("PRAGMA wal_checkpoint(TRUNCATE)"), 0);
        let path = app.store.path().unwrap();
        let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        let start = u64::from(page - 1) * u64::from(size);
        file.seek(SeekFrom::Start(start)).unwrap();
        file.write_all(&vec![0xFF; size.try_into().unwrap()])
            .unwrap();
        db.execute_batch("PRAGMA shrink_memory").unwrap();
    }

    /// The index alone answers for a setting that isn't there, so the table's own page counts only
    /// when "pair again" is in it.
    #[test]
    fn a_damaged_page_of_what_says_whom_it_trusted_counts_as_paired() {
        for (i, (what, must_pair)) in [
            ("device", false),
            ("local_setting", true),
            ("sqlite_autoindex_local_setting_1", false),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("mrk-damaged-page-{i}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&dir);
            let live = unpaired(App::open(&dir.join("mrkrabs.sqlite")).unwrap());
            if must_pair {
                live.store.write(end_pairings).unwrap();
            }
            assert_eq!(was_paired(&live.store).unwrap(), must_pair, "{what}");
            damage_page(&live, what);
            assert!(was_paired(&live.store).is_err(), "{what} can still be read");

            let copy = unpaired(App::open_in_memory().unwrap());
            end_pairing_in_copy(&copy.store, &live.store).unwrap();
            assert!(copy.store.must_pair_again().unwrap(), "{what}");
            drop(live);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// When a restore is needed most. A damaged page would also stop the copy that is kept of the
    /// live database, so here only one value can't be read, and the restore gets to its end.
    #[test]
    fn a_restore_over_a_database_whose_pairing_cannot_be_read_asks_to_pair_again() {
        let name = format!("mrk-unread-pairing-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = unpaired(App::open(&dir.join("mrkrabs.sqlite")).unwrap());
        let folder = dir.join("respaldos");
        std::fs::create_dir_all(&folder).unwrap();
        let passphrase = "correct horse battery".to_owned();
        let input = BackupCreateInput {
            folder: folder.display().to_string(),
            passphrase: passphrase.clone(),
        };
        let made = app.backup_create(input).unwrap();
        garble(&app);

        let input = BackupRestoreInput {
            path: folder.join(made.file_name).display().to_string(),
            passphrase,
        };
        app.backup_restore(input).unwrap();
        let known = app.peers().known();
        assert!(known.must_pair_again && known.peer.is_none());
        assert_eq!(rows(&app), [("Uno".to_owned(), true)]);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn whoever_listens_hears_each_change_once_it_can_be_read() {
        let mut app = App::open_in_memory().unwrap();
        let (peers, heard) = (app.peers(), Arc::new(Mutex::new(Vec::new())));
        let (weak, sink) = (Arc::downgrade(&peers), heard.clone());
        peers.on_change(move || {
            let is_paired = weak.upgrade().unwrap().known().peer.is_some();
            sink.lock().unwrap().push(is_paired);
        });
        let me = peers.known().device;
        app.save_peer(&me, &key(1), &other(2, 2), "Uno").unwrap();
        app.revoke_peers().unwrap();
        assert_eq!(*heard.lock().unwrap(), [true, false]);
    }
}
