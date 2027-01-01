//! The change-log writer (docs/05, ADR-0010): the only code that writes `change_log` and
//! `field_clock`, called inside the mutation's transaction.
//!
//! `fields_json` holds the changed fields and those that go with one ([`TOGETHER`]),
//! `{"<field>": {"old": v|null, "new": v}}`, with each value as the column's SQLite value (design
//! Q5). The local device's HLC stamps every change; the clock is restored at open from the log, and
//! from what a restore kept, so stamps keep increasing across restarts and restores. Seeded rows
//! (ADR-0008) and the local-only `device` table are never logged.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mrk_sync::{Hlc, HlcClock, MAX_DRIFT_MS};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Map, Value as Json, json};

use crate::{Result, Stamp, Store, StoreError};

/// A row as column → SQLite value.
pub type Row = BTreeMap<String, Value>;

/// Who a change may be sent to at sync (docs/05 "Visibility filtering").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Household,
    Private,
}

impl Visibility {
    fn as_str(self) -> &'static str {
        match self {
            Self::Household => "household",
            Self::Private => "private",
        }
    }
}

/// Columns that identify or stamp a row; never logged as fields.
pub(crate) const NOT_FIELDS: [&str; 3] = ["id", "hlc", "hlc_device"];

/// Columns that mean nothing apart (docs/05): a change of one is a change of both, so that no merge
/// takes one from each Mac.
const TOGETHER: [(&str, [&str; 2]); 3] = [
    ("account", ["scope", "owner_member_id"]),
    ("category", ["name", "name_key"]),
    ("fx_rate", ["rate", "source"]),
];

/// The local setting that keeps the last stamp this Mac gave, for a log that lacks it.
const LAST_STAMP: &str = "sync.last_stamp";

/// One row's change, as [`Store::log`] writes it.
pub(crate) struct LoggedChange<'a> {
    pub entity: &'a str,
    pub id: &'a str,
    pub is_delete: bool,
    /// `{"<field>": {"old": …, "new": …}}`
    pub fields: Map<String, Json>,
    pub visibility: Visibility,
}

/// The local device and the last HLC it issued.
#[derive(Debug)]
pub(crate) struct LocalClock {
    device: String,
    last: Cell<Hlc>,
}

impl LocalClock {
    /// Issues the next stamp inside `tx`. The log is re-read first, so a change another
    /// connection committed is never out-stamped by a stale in-memory clock.
    fn tick(&self, tx: &Transaction<'_>, now_ms: u64) -> Result<Stamp> {
        let logged = max_logged_hlc(tx)?;
        if logged > self.last.get() {
            self.last.set(logged);
        }
        let mut clock = HlcClock::new(self.last.get());
        let hlc = clock.tick(now_ms).map_err(StoreError::Clock)?;
        self.last.set(hlc);
        Ok(Stamp {
            hlc: i64::try_from(hlc.as_u64())
                .map_err(|_| StoreError::Clock(mrk_sync::HlcError::CounterOverflow))?,
            device: self.device.clone(),
        })
    }
}

impl Store {
    pub(crate) fn last_tick(&self) -> Option<Hlc> {
        self.local.as_ref().map(|l| l.last.get())
    }

    /// Takes the clock back to what [`Self::last_tick`] said. Only for stamps that nothing kept.
    pub(crate) fn set_last_tick(&self, last: Option<Hlc>) {
        if let (Some(local), Some(last)) = (&self.local, last) {
            local.last.set(last);
        }
    }

    /// Creates the local device (UUIDv7, no key, no member yet) unless one exists, and
    /// restores the clock from the log. Returns the local device id.
    ///
    /// `device` is a local-only trust store, so this write is not logged.
    pub fn ensure_local_device(&mut self) -> Result<String> {
        // INSERT OR IGNORE: a device another connection created first is adopted.
        self.conn.execute(
            "INSERT OR IGNORE INTO device (id, member_id, name, public_key, is_local) \
             VALUES (?1, NULL, 'local', NULL, 1)",
            [uuid::Uuid::now_v7().to_string()],
        )?;
        let device: String =
            self.conn
                .query_row("SELECT id FROM device WHERE is_local = 1", [], |r| r.get(0))?;
        let last = max_logged_hlc(&self.conn)?.max(self.kept_stamp()?);
        self.local = Some(LocalClock {
            device: device.clone(),
            last: Cell::new(last),
        });
        Ok(device)
    }

    /// The time changes are stamped with: the fixed one, else the device's clock.
    pub(crate) fn now_ms(&self) -> u64 {
        self.fixed_now_ms.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64)
        })
    }

    /// Fixes the time changes are stamped with, or with `None` returns to the device's clock. For
    /// tests.
    pub fn set_now_ms(&mut self, now_ms: Option<u64>) {
        self.fixed_now_ms = now_ms;
    }

    /// A counter that moves whenever a change is logged, just before its commit. Reading it needs
    /// no access to the store.
    pub fn position_counter(&self) -> Arc<AtomicU64> {
        self.position.clone()
    }

    /// Takes the place of `old`: whoever holds its position counter sees it move.
    pub fn continue_from(&mut self, old: &Store) {
        self.position = old.position.clone();
        self.fixed_now_ms = old.fixed_now_ms;
        self.position.fetch_add(1, Ordering::SeqCst);
    }

    /// Keeps the last stamp `old` gave in this store, which will take its place with an older log, so
    /// that what is changed next is later than what was lost. Not one over a day ahead: the other
    /// Mac would refuse every change until then. An old log that can't be read gives none.
    pub fn stamp_after(&self, old: &Store) -> Result<()> {
        let given = old.local.as_ref().map_or(Hlc::default(), |l| l.last.get());
        let logged = max_logged_hlc(&old.conn).unwrap_or_default();
        let limit = old.now_ms().saturating_add(MAX_DRIFT_MS);
        let stamps = [given, logged, self.kept_stamp()?].into_iter();
        let last = stamps.filter(|s| s.millis() <= limit).max();
        let last = last.unwrap_or_default();
        self.write(|w| w.set_local_setting(LAST_STAMP, &last.as_u64().to_string()))
    }

    fn kept_stamp(&self) -> Result<Hlc> {
        let kept = self.local_setting(LAST_STAMP)?;
        Ok(kept
            .and_then(|s| s.parse().ok())
            .map_or(Hlc::default(), Hlc::from_u64))
    }

    /// The local device id, once [`Store::ensure_local_device`] ran.
    pub fn local_device_id(&self) -> Option<&str> {
        self.local.as_ref().map(|l| l.device.as_str())
    }

    /// When this Mac logged its first change, under this id or an earlier one, in milliseconds since 1970; `None` before one.
    pub fn first_own_change_ms(&self) -> Result<Option<u64>> {
        let first: Option<i64> = self.conn.query_row(
            "SELECT min(hlc) FROM change_log WHERE device_id IN (SELECT id FROM device \
             WHERE member_id IS (SELECT member_id FROM device WHERE is_local = 1))",
            [],
            |r| r.get(0),
        )?;
        Ok(first
            .and_then(|hlc| u64::try_from(hlc).ok())
            .map(|hlc| Hlc::from_u64(hlc).millis()))
    }

    /// Reads one row of a replicated table by id.
    pub fn row(tx: &Transaction<'_>, entity: &str, id: &str) -> Result<Option<Row>> {
        check_entity(entity, id)?;
        let mut stmt = tx.prepare(&format!("SELECT * FROM {entity} WHERE id = ?1"))?;
        let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        Ok(stmt
            .query_row([id], |r| {
                names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Ok((n.clone(), r.get::<_, Value>(i)?)))
                    .collect()
            })
            .optional()?)
    }

    /// Logs the change from `before` to `after` of one row: one `change_log` row with the
    /// changed fields and those that go with one ([`TOGETHER`]), one `field_clock` upsert per
    /// field logged, and the row stamped. Returns the stamp, or `None` when nothing changed.
    pub fn record_change(
        &self,
        tx: &Transaction<'_>,
        entity: &str,
        visibility: Visibility,
        before: Option<&Row>,
        after: &Row,
    ) -> Result<Option<Stamp>> {
        let local = self.local.as_ref().ok_or(StoreError::NoLocalDevice)?;
        let id = match after.get("id") {
            Some(Value::Text(id)) => id.as_str(),
            _ => {
                return Err(StoreError::NotTracked {
                    entity: entity.into(),
                    id: String::new(),
                });
            }
        };
        check_entity(entity, id)?;
        let old = |field: &str| before.and_then(|b| b.get(field)).unwrap_or(&Value::Null);
        let has_changed = |field: &str| after.get(field).is_some_and(|new| new != old(field));
        let goes_with_a_change = |field: &str| {
            before.is_some()
                && TOGETHER.iter().any(|(table, columns)| {
                    *table == entity
                        && columns.contains(&field)
                        && columns.iter().any(|c| has_changed(c))
                })
        };
        let mut fields = Map::new();
        for (field, new) in after {
            if NOT_FIELDS.contains(&field.as_str()) {
                continue;
            }
            if has_changed(field) || goes_with_a_change(field) {
                let value = |v| to_json(v, entity, field);
                fields.insert(
                    field.clone(),
                    json!({"old": value(old(field))?, "new": value(new)?}),
                );
            }
        }
        if fields.is_empty() {
            return Ok(None);
        }
        let deleted =
            |r: Option<&Row>| r.and_then(|r| r.get("deleted")) == Some(&Value::Integer(1));
        let stamp = local.tick(tx, self.now_ms())?;
        tx.execute(
            &format!("UPDATE {entity} SET hlc = ?1, hlc_device = ?2 WHERE id = ?3"),
            params![stamp.hlc, stamp.device, id],
        )?;
        let change = LoggedChange {
            entity,
            id,
            is_delete: deleted(Some(after)) && !deleted(before),
            fields,
            visibility,
        };
        self.log(tx, &stamp, change)?;
        Ok(Some(stamp))
    }

    /// Logs these fields of a row as changed now to the values they have, so that they win over a
    /// change that another Mac made of them at `after` or before.
    pub(crate) fn restamp(
        &self,
        tx: &Transaction<'_>,
        entity: &str,
        id: &str,
        fields: &[&str],
        after: Hlc,
    ) -> Result<()> {
        let local = self.local.as_ref().ok_or(StoreError::NoLocalDevice)?;
        local.last.set(local.last.get().max(after));
        let row = Self::row(tx, entity, id)?.unwrap_or_default();
        let mut kept = Map::new();
        for (field, value) in row.iter().filter(|(f, _)| fields.contains(&f.as_str())) {
            let value = to_json(value, entity, field)?;
            kept.insert(field.clone(), json!({ "old": value.clone(), "new": value }));
        }
        let stamp = local.tick(tx, self.now_ms())?;
        tx.execute(
            &format!("UPDATE {entity} SET hlc = ?1, hlc_device = ?2 WHERE id = ?3"),
            params![stamp.hlc, stamp.device, id],
        )?;
        let change = LoggedChange {
            entity,
            id,
            is_delete: false,
            fields: kept,
            visibility: Visibility::Household,
        };
        self.log(tx, &stamp, change)
    }

    /// Writes one `change_log` row, and moves the clock of each of its fields to `stamp` unless it
    /// is past it.
    pub(crate) fn log(&self, tx: &Transaction<'_>, stamp: &Stamp, c: LoggedChange) -> Result<()> {
        let fields: Vec<String> = c.fields.keys().cloned().collect();
        tx.execute(
            "INSERT INTO change_log \
             (change_id, hlc, device_id, entity, entity_id, op, fields_json, visibility, applied_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![
                uuid::Uuid::now_v7().to_string(),
                stamp.hlc,
                stamp.device,
                c.entity,
                c.id,
                if c.is_delete { "delete" } else { "upsert" },
                Json::Object(c.fields).to_string(),
                c.visibility.as_str(),
            ],
        )?;
        let mut clock = tx.prepare_cached(
            "INSERT INTO field_clock (entity, entity_id, field, hlc, device_id) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (entity, entity_id, field) \
             DO UPDATE SET hlc = excluded.hlc, device_id = excluded.device_id \
             WHERE (excluded.hlc, excluded.device_id) > (field_clock.hlc, field_clock.device_id)",
        )?;
        for field in fields {
            clock.execute(params![c.entity, c.id, field, stamp.hlc, stamp.device])?;
        }
        self.position.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    /// Runs `mutate` on one row and logs what it changed (see [`Store::record_change`]).
    pub fn track<T>(
        &self,
        tx: &Transaction<'_>,
        entity: &str,
        id: &str,
        visibility: Visibility,
        mutate: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let before = Self::row(tx, entity, id)?;
        let out = mutate(tx)?;
        let after = Self::row(tx, entity, id)?.ok_or_else(|| StoreError::NotTracked {
            entity: entity.into(),
            id: id.into(),
        })?;
        self.record_change(tx, entity, visibility, before.as_ref(), &after)?;
        Ok(out)
    }
}

/// The highest stamp in the log, from any device (`ix_change_log_hlc`).
pub(crate) fn max_logged_hlc(conn: &rusqlite::Connection) -> Result<Hlc> {
    let max: Option<i64> = conn.query_row("SELECT max(hlc) FROM change_log", [], |r| r.get(0))?;
    Ok(Hlc::from_u64(
        max.and_then(|m| u64::try_from(m).ok()).unwrap_or(0),
    ))
}

/// Table names are spliced into SQL, so only plain identifiers pass; `device` is local-only.
fn check_entity(entity: &str, id: &str) -> Result<()> {
    let ident = !entity.is_empty() && entity.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    if ident && entity != "device" {
        Ok(())
    } else {
        Err(StoreError::NotTracked {
            entity: entity.into(),
            id: id.into(),
        })
    }
}

fn to_json(v: &Value, entity: &str, field: &str) -> Result<Json> {
    match v {
        Value::Null => Ok(Json::Null),
        Value::Integer(i) => Ok(json!(i)),
        Value::Text(t) => Ok(json!(t)),
        _ => Err(StoreError::UnloggableValue {
            entity: entity.into(),
            field: field.into(),
        }),
    }
}
