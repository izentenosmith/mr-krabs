//! This Mac and the household's other one, as pairing leaves them (docs/05). `device` is each
//! Mac's own list of whom it trusts: nothing here is replicated or logged.

use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, Write};

/// Set when a restored backup ended a pairing, until the next pairing or unpairing.
const PAIR_AGAIN: &str = "sync.pair_again";
/// The file name of the copy a joining Mac can go back to. It stays once the join has ended.
const JOINING: &str = "sync.joining";

const DEVICE_COLS: &str = "id, name, public_key, member_id, paired_at, revoked_at";

#[derive(Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub public_key: Option<Vec<u8>>,
    /// Both empty until the two Macs have settled whose data stays.
    pub member_id: Option<String>,
    pub paired_at: Option<String>,
    pub revoked_at: Option<String>,
}

/// A damaged text is read as it can be: one that failed would hide every other row, and with them
/// whom this Mac trusts.
fn device_row(r: &Row<'_>) -> rusqlite::Result<DeviceRow> {
    let text = |at: usize| -> rusqlite::Result<Option<String>> {
        let bytes = r.get_ref(at)?.as_bytes_or_null()?;
        Ok(bytes.map(|b| String::from_utf8_lossy(b).into_owned()))
    };
    Ok(DeviceRow {
        id: text(0)?.unwrap_or_default(),
        name: text(1)?.unwrap_or_default(),
        public_key: r.get(2)?,
        member_id: text(3)?,
        paired_at: text(4)?,
        revoked_at: text(5)?,
    })
}

impl Store {
    pub fn local_device(&self) -> Result<Option<DeviceRow>> {
        let sql = format!("SELECT {DEVICE_COLS} FROM device WHERE is_local = 1");
        Ok(self.conn.query_row(&sql, [], device_row).optional()?)
    }

    /// Every other Mac this one has known, the revoked ones too.
    pub fn other_devices(&self) -> Result<Vec<DeviceRow>> {
        let sql = format!("SELECT {DEVICE_COLS} FROM device WHERE is_local = 0 ORDER BY id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], device_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Whether this database names the device `id` anywhere.
    pub fn knows_device(&self, id: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM device WHERE id = ?1) \
                   OR EXISTS (SELECT 1 FROM peer_state WHERE origin_device_id = ?1) \
                   OR EXISTS (SELECT 1 FROM change_log WHERE device_id = ?1)";
        Ok(self.conn.query_row(sql, [id], |r| r.get(0))?)
    }

    pub fn must_pair_again(&self) -> Result<bool> {
        Ok(self.local_setting(PAIR_AGAIN)?.is_some())
    }

    /// The copy that this database, made to join a household, took the place of.
    pub fn joined_from(&self) -> Result<Option<String>> {
        self.local_setting(JOINING)
    }
}

impl Write<'_> {
    pub fn set_local_key(&self, public_key: Option<&[u8]>) -> Result<()> {
        let sql = "UPDATE device SET public_key = ?1 WHERE is_local = 1";
        self.tx().execute(sql, [public_key])?;
        Ok(())
    }

    /// Another Mac, in the place of what was known of it.
    pub fn put_other_device(&self, d: &DeviceRow) -> Result<()> {
        self.tx().execute(
            "INSERT INTO device (id, name, public_key, member_id, paired_at, revoked_at, is_local) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0) \
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, \
             public_key = excluded.public_key, member_id = excluded.member_id, \
             paired_at = excluded.paired_at, revoked_at = excluded.revoked_at \
             WHERE is_local = 0",
            params![
                d.id,
                d.name,
                d.public_key,
                d.member_id,
                d.paired_at,
                d.revoked_at
            ],
        )?;
        Ok(())
    }

    pub fn delete_other_device(&self, id: &str) -> Result<()> {
        let sql = "DELETE FROM device WHERE id = ?1 AND is_local = 0";
        self.tx().execute(sql, [id])?;
        self.forget_came(id)
    }

    /// The device id of a database just made. The open store goes on with the one it had until
    /// [`Store::ensure_local_device`].
    pub fn set_local_device_id(&self, id: &str) -> Result<()> {
        let sql = "UPDATE device SET id = ?1, public_key = NULL WHERE is_local = 1";
        self.tx().execute(sql, [id])?;
        Ok(())
    }

    /// See [`Store::joined_from`].
    pub fn set_joined_from(&self, copy: Option<&str>) -> Result<()> {
        match copy {
            Some(copy) => self.set_local_setting(JOINING, copy),
            None => self.remove_local_setting(JOINING),
        }
    }

    /// Gives this Mac the device id `id`. The old one stays in the list, revoked at `now` and with its
    /// member: it says whose its changes are. What this Mac holds of it is what it is known to have
    /// sent: the log may lack a later change that did go, or have a private one.
    pub fn retire_local_device(&self, id: &str, now: &str) -> Result<()> {
        let Some(old) = self.store().local_device()? else {
            return Ok(());
        };
        self.set_local_device_id(id)?;
        self.hold_as_sent(&old.id)?;
        self.put_other_device(&DeviceRow {
            public_key: None,
            paired_at: None,
            revoked_at: Some(now.to_owned()),
            ..old
        })
    }

    /// Trusts no other Mac from `now` on.
    pub fn revoke_other_devices(&self, now: &str) -> Result<()> {
        self.tx().execute(
            "UPDATE device SET revoked_at = ?1 WHERE is_local = 0 AND revoked_at IS NULL",
            [now],
        )?;
        Ok(())
    }

    pub fn set_must_pair_again(&self, must: bool) -> Result<()> {
        if must {
            return self.set_local_setting(PAIR_AGAIN, "1");
        }
        self.remove_local_setting(PAIR_AGAIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StoreError;

    fn store() -> Store {
        let mut store = Store::open_in_memory().unwrap();
        store.migrate().unwrap();
        store.ensure_local_device().unwrap();
        store
    }

    fn other(id: &str, key: u8) -> DeviceRow {
        DeviceRow {
            id: id.into(),
            name: "Mac Inventado".into(),
            public_key: Some(vec![key; 32]),
            member_id: None,
            paired_at: None,
            revoked_at: None,
        }
    }

    #[test]
    fn a_device_is_put_replaced_revoked_once_and_deleted_and_never_logged() {
        let s = store();
        let run = |f: &dyn Fn(&Write<'_>) -> Result<()>| s.write::<_, StoreError>(|w| f(w));
        run(&|w| w.put_other_device(&other("a", 1))).unwrap();
        run(&|w| w.revoke_other_devices("ayer")).unwrap();
        run(&|w| w.put_other_device(&other("b", 2))).unwrap();
        run(&|w| w.revoke_other_devices("hoy")).unwrap();
        let revoked = |s: &Store| -> Vec<_> {
            let all = s.other_devices().unwrap().into_iter();
            all.map(|d| d.revoked_at.unwrap_or_default()).collect()
        };
        assert_eq!(revoked(&s), ["ayer", "hoy"]);
        // The same Mac again, with another key.
        run(&|w| w.put_other_device(&other("a", 3))).unwrap();
        assert!(s.other_devices().unwrap()[0] == other("a", 3));
        run(&|w| w.delete_other_device("a")).unwrap();
        assert_eq!(revoked(&s), ["hoy"]);
        let sql = "SELECT count(*) FROM change_log";
        let logged: i64 = s.conn.query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(logged, 0);
    }

    #[test]
    fn this_mac_is_never_put_or_deleted_as_another() {
        let s = store();
        let me = s.local_device().unwrap().unwrap();
        s.write::<_, StoreError>(|w| {
            w.put_other_device(&other(&me.id, 1))?;
            w.delete_other_device(&me.id)?;
            w.revoke_other_devices("hoy")
        })
        .unwrap();
        assert!(s.local_device().unwrap().unwrap() == me);
        assert!(s.other_devices().unwrap().is_empty());
        s.write::<_, StoreError>(|w| w.set_local_key(Some(&[7; 32])))
            .unwrap();
        let key = s.local_device().unwrap().unwrap().public_key;
        assert_eq!(key, Some(vec![7; 32]));
    }

    #[test]
    fn the_notice_to_pair_again_stays_until_it_is_taken_away() {
        let s = store();
        for must in [false, true, true, false, false] {
            s.write::<_, StoreError>(|w| w.set_must_pair_again(must))
                .unwrap();
            assert_eq!(s.must_pair_again().unwrap(), must);
        }
    }
}
