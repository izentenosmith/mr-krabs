//! This Mac's device id when it changes, and where a joining Mac goes back to (docs/05, ADR-0026).
//! What pairing writes of `device` is in `devices.rs`.

use crate::{DeviceRow, Result, Store, Write};

/// The file name of the copy a joining Mac can go back to. It stays once the join has ended.
const JOINING: &str = "sync.joining";

impl Store {
    /// Whether this database names the device `id` anywhere.
    pub fn knows_device(&self, id: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM device WHERE id = ?1) \
                   OR EXISTS (SELECT 1 FROM peer_state WHERE origin_device_id = ?1) \
                   OR EXISTS (SELECT 1 FROM change_log WHERE device_id = ?1)";
        Ok(self.conn.query_row(sql, [id], |r| r.get(0))?)
    }

    /// The copy that this database, made to join a household, took the place of.
    pub fn joined_from(&self) -> Result<Option<String>> {
        self.local_setting(JOINING)
    }
}

impl Write<'_> {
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
}
