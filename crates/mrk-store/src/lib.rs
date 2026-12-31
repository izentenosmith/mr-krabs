//! SQLite storage for Mr Krabs.
//!
//! SQLite is used **only** for storage and querying (ADR-0002): migrations contain tables,
//! indexes and integrity constraints — never triggers, views, procedures or UDFs.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use rusqlite::Connection;

mod accounts;
mod budgets;
mod categories;
mod change_log;
mod devices;
mod entries;
mod fx_rates;
mod households;
mod import_commit;
mod import_match;
mod import_profiles;
mod import_review;
mod import_undo;
mod import_workbook;
mod installments;
mod recurring;
mod reports;
mod rules;
mod shares;
mod sync;
mod write;

pub use accounts::{AccountLegRow, AccountRow};
pub use devices::DeviceRow;
pub use entries::{EntryFilter, EntryRow, PostingRow, ScopeFilter};
pub use fx_rates::{FxRateFilter, FxRateRow};
pub use households::{HouseholdRow, MemberRow};
pub use import_commit::ImportChangeRow;
pub use import_match::{EarlierLineRow, LabelRow, StagedLineRow, UsedSideRow};
pub use import_profiles::{ImportProfileRow, ProfileUseRow};
pub use import_review::{
    ImportBatchRow, ImportCandidateRow, ImportNameRow, ImportOutcome, ImportRowRow,
    ImportRowShareRow,
};
pub use import_undo::{EntryStampRow, ImportPayment, LaterJoinRow, OpeningChangeRow};
pub use import_workbook::{ImportLabelRow, ImportMonthRow};
pub use installments::{CardLegRow, InstallmentPlanRow, InstallmentRow};
pub use recurring::{RecurringRuleRow, RuleShareRow, TemplateLegRow};
pub use reports::{DatedPosting, EntryShareRow};
pub use rules::{
    IgnoredSuggestionRow, ImportMappingRow, LabelAccountRow, ReviewRow, RuleActionRow,
    RuleConditionRow, RuleRow,
};
pub use shares::ParticipantRow;
pub use sync::{Merged, broken, stopped};
pub use write::Write;

pub use categories::{
    BudgetLineAmount, CategoryMergeWrite, CategoryRow, SeedAccount, SeedCategory, SeedReport, Stamp,
};
pub use change_log::{Row, Visibility};

/// Ordered, embedded, forward-only migrations. The index + 1 is the schema version.
pub const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init", include_str!("../migrations/0001_init.sql")),
    (
        "0002_ledger_legs_and_category_keys",
        include_str!("../migrations/0002_ledger_legs_and_category_keys.sql"),
    ),
    (
        "0003_device_key_nullable",
        include_str!("../migrations/0003_device_key_nullable.sql"),
    ),
    (
        "0004_account_system_role",
        include_str!("../migrations/0004_account_system_role.sql"),
    ),
    ("0005_import", include_str!("../migrations/0005_import.sql")),
    (
        "0006_entry_recurring_date",
        include_str!("../migrations/0006_entry_recurring_date.sql"),
    ),
    (
        "0007_import_review",
        include_str!("../migrations/0007_import_review.sql"),
    ),
    (
        "0008_usual_split",
        include_str!("../migrations/0008_usual_split.sql"),
    ),
    (
        "0009_import_checks",
        include_str!("../migrations/0009_import_checks.sql"),
    ),
    (
        "0010_import_row_item",
        include_str!("../migrations/0010_import_row_item.sql"),
    ),
    (
        "0011_hidden_leg",
        include_str!("../migrations/0011_hidden_leg.sql"),
    ),
    (
        "0012_import_label_asks",
        include_str!("../migrations/0012_import_label_asks.sql"),
    ),
    (
        "0013_account_creator",
        include_str!("../migrations/0013_account_creator.sql"),
    ),
    // Gets its number when it lands.
    (
        "pending_sync-visibility__sync_sent",
        include_str!("../migrations/pending_sync-visibility__sync_sent.sql"),
    ),
];

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    SchemaTooNew {
        found: u32,
        supported: u32,
    },
    /// A migration left rows whose foreign keys point nowhere; it was rolled back.
    ForeignKeyViolation {
        migration: &'static str,
        table: String,
        violations: usize,
    },
    /// A change was recorded before [`Store::ensure_local_device`] ran.
    NoLocalDevice,
    Clock(mrk_sync::HlcError),
    /// A tracked write named a table that is not an identifier, or a row that is not there.
    NotTracked {
        entity: String,
        id: String,
    },
    /// A changed column holds a value the change log does not carry (REAL or BLOB).
    UnloggableValue {
        entity: String,
        field: String,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(e) => write!(f, "sqlite: {e}"),
            Self::Io(e) => write!(f, "io: {e}"),
            Self::SchemaTooNew { found, supported } => write!(
                f,
                "database schema v{found} is newer than this app supports (v{supported})"
            ),
            Self::ForeignKeyViolation {
                migration,
                table,
                violations,
            } => write!(
                f,
                "migration {migration} rolled back: {violations} foreign-key violation(s), first in {table}"
            ),
            Self::NoLocalDevice => write!(f, "no local device: open the store through the app"),
            Self::Clock(e) => write!(f, "clock: {e}"),
            Self::NotTracked { entity, id } => write!(f, "no tracked row {entity}/{id}"),
            Self::UnloggableValue { entity, field } => {
                write!(
                    f,
                    "{entity}.{field} holds a value the change log cannot carry"
                )
            }
        }
    }
}

impl std::error::Error for StoreError {}

impl StoreError {
    /// What failed, for the log of a sync. The whole text may have an id, a value, a statement or a
    /// path; what SQLite says of a constraint has only names of the schema.
    fn cause(&self) -> String {
        match self {
            Self::Sqlite(rusqlite::Error::SqliteFailure(..)) => self.to_string(),
            Self::Sqlite(_) => "sqlite: a value or a statement it can't use".to_owned(),
            Self::Io(e) => format!("io: {}", e.kind()),
            Self::NotTracked { entity, .. } => format!("no tracked row of {entity}"),
            Self::Clock(_) => "clock".to_owned(),
            Self::SchemaTooNew { .. }
            | Self::ForeignKeyViolation { .. }
            | Self::NoLocalDevice
            | Self::UnloggableValue { .. } => self.to_string(),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    conn: Connection,
    path: Option<PathBuf>,
    /// The local device and its clock, once [`Store::ensure_local_device`] ran.
    local: Option<change_log::LocalClock>,
    /// See [`Store::position_counter`].
    position: Arc<AtomicU64>,
    /// See [`Store::set_now_ms`].
    fixed_now_ms: Option<u64>,
}

impl Store {
    /// Opens (creating if needed) a database file in WAL mode with foreign keys on.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        debug_assert!(mode.eq_ignore_ascii_case("wal"));
        Self::configure(conn, Some(path.to_path_buf()))
    }

    /// In-memory database (tests).
    pub fn open_in_memory() -> Result<Self> {
        Self::configure(Connection::open_in_memory()?, None)
    }

    fn configure(conn: Connection, path: Option<PathBuf>) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        // Deleted text is written over with zeros (DEC-549). What `write_to_disk` left on the disk
        // is still there after a checkpoint moves it and starts the log again (DEC-772).
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON; PRAGMA checkpoint_fullfsync = ON;",
        )?;
        Ok(Self {
            conn,
            path,
            local: None,
            position: Arc::default(),
            fixed_now_ms: None,
        })
    }

    /// Moves everything in the write-ahead log to the database and leaves the log empty. While
    /// somebody else reads the database it can't, and the log is emptied another time.
    pub fn empty_log(&self) -> Result<()> {
        let sql = "PRAGMA wal_checkpoint(TRUNCATE)";
        let is_busy: bool = self.conn.query_row(sql, [], |r| r.get(0))?;
        if is_busy {
            tracing::warn!("the write-ahead log is in use and was not emptied");
        }
        Ok(())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Latest schema version known to this build.
    pub fn latest_version() -> u32 {
        MIGRATIONS.len() as u32
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    /// Applies pending migrations, each in its own transaction. Returns the new version.
    ///
    /// Each migration runs with foreign keys off, which SQLite's table-rebuild procedure
    /// (create `<t>_new`, copy, drop, rename) requires, and `PRAGMA foreign_key_check` must
    /// come back empty before the commit. Foreign keys are switched back on afterwards, also
    /// when a migration fails.
    pub fn migrate(&mut self) -> Result<u32> {
        let current = self.schema_version()?;
        let latest = Self::latest_version();
        if current > latest {
            return Err(StoreError::SchemaTooNew {
                found: current,
                supported: latest,
            });
        }
        self.migrate_to(latest)
    }

    /// Applies the migrations after the current version up to `target` (≤ latest).
    fn migrate_to(&mut self, target: u32) -> Result<u32> {
        let current = self.schema_version()?;
        let pending = MIGRATIONS
            .iter()
            .enumerate()
            .take(target as usize)
            .skip(current as usize);
        for (i, (name, sql)) in pending {
            // Must be set outside a transaction: SQLite ignores it inside one.
            tracing::info!(migration = name, "migration start");
            self.conn.pragma_update(None, "foreign_keys", false)?;
            let applied = Self::apply(&mut self.conn, name, sql, (i + 1) as u32);
            self.conn.pragma_update(None, "foreign_keys", true)?;
            applied?;
            tracing::info!(migration = name, "migration done");
        }
        self.schema_version()
    }

    fn apply(conn: &mut Connection, name: &'static str, sql: &str, version: u32) -> Result<()> {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        let violations: Vec<String> = {
            let mut stmt = tx.prepare("PRAGMA foreign_key_check")?;
            stmt.query_map([], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<_, _>>()?
        };
        if let Some(table) = violations.first() {
            // Dropping `tx` rolls the migration back.
            return Err(StoreError::ForeignKeyViolation {
                migration: name,
                table: table.clone(),
                violations: violations.len(),
            });
        }
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        Ok(())
    }

    /// Names of user tables, sorted.
    pub fn table_names(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let names = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(names)
    }

    /// Number of triggers and views in the database — must always be zero (ADR-0002).
    pub fn sql_logic_object_count(&self) -> Result<u32> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type IN ('trigger', 'view')",
            [],
            |r| r.get(0),
        )?)
    }

    /// Whether this database's tables and indexes are exactly what the first N migrations
    /// build on an empty database, N being its own `user_version` (DEC-925). Compared by type,
    /// name, table and normalized definition, so columns, types, defaults and every constraint
    /// count, and so do SQLite's own tables (N-904).
    pub fn schema_matches_migrations(&self) -> Result<bool> {
        let version = self.schema_version()?;
        if version > Self::latest_version() {
            return Ok(false);
        }
        let mut expected = Self::open_in_memory()?;
        expected.migrate_to(version)?;
        Ok(schema_objects(&self.conn)? == schema_objects(&expected.conn)?)
    }

    /// Raw connection for repositories inside this crate's future modules.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Writes a consistent copy of this database, WAL frames included, to a new single file at
    /// `dest` (`VACUUM INTO`; `dest` must not exist). The database itself is not modified.
    pub fn snapshot_to(&self, dest: &Path) -> Result<()> {
        let dest = dest
            .to_str()
            .ok_or_else(|| std::io::Error::other("snapshot path is not UTF-8"))?;
        self.conn.execute("VACUUM INTO ?1", [dest])?;
        Ok(())
    }

    /// `PRAGMA integrity_check` came back `ok`.
    pub fn integrity_ok(&self) -> Result<bool> {
        let first: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(first == "ok")
    }

    /// Number of rows `PRAGMA foreign_key_check` reports.
    pub fn foreign_key_violations(&self) -> Result<usize> {
        let mut stmt = self.conn.prepare("PRAGMA foreign_key_check")?;
        let mut rows = stmt.query([])?;
        let mut n = 0;
        while rows.next()?.is_some() {
            n += 1;
        }
        Ok(n)
    }

    /// Closes the connection, leaving the file self-contained: WAL frames are folded back into
    /// it and no `-wal`/`-shm` side file remains (journal mode DELETE). For a file about to be
    /// renamed or replaced.
    pub fn close(self) -> Result<()> {
        if self.path.is_some() {
            let _mode: String = self
                .conn
                .query_row("PRAGMA journal_mode = DELETE", [], |r| r.get(0))?;
        }
        self.conn.close().map_err(|(_, e)| StoreError::Sqlite(e))
    }
}

/// Every schema object with a definition, as (type, name, table, normalized definition),
/// sorted. SQLite's own tables count too: `sqlite_sequence` comes with the migrations'
/// AUTOINCREMENT tables, and `sqlite_stat*` never comes from the app (N-904: no ANALYZE).
fn schema_objects(conn: &Connection) -> Result<Vec<[String; 4]>> {
    let mut stmt = conn.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_master WHERE sql IS NOT NULL \
         ORDER BY type, name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok([
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            normalized_sql(&r.get::<_, String>(3)?),
        ])
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Schema SQL without comments, quotes or layout, so a rebuilt-and-renamed table compares
/// equal to the same `CREATE TABLE` run fresh.
fn normalized_sql(sql: &str) -> String {
    let text: Vec<&str> = sql
        .lines()
        .map(|l| l.find("--").map_or(l, |i| &l[..i]))
        .collect();
    let flat = text.join(" ").replace('"', "");
    flat.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn migrated() -> Store {
        let mut s = Store::open_in_memory().unwrap();
        assert_eq!(s.migrate().unwrap(), Store::latest_version());
        s
    }

    /// X-772: SQLite's own text has the statement, and that of a row that is missing its id.
    #[test]
    fn the_cause_of_an_error_has_no_id_value_or_statement() {
        let s = migrated();
        let run = |sql: &str| StoreError::from(s.conn.execute_batch(sql).unwrap_err());
        let missing = StoreError::NotTracked {
            entity: "posting".into(),
            id: "RESERVADO".into(),
        };
        let unread = s
            .conn
            .query_row("SELECT 'RESERVADO'", [], |r| r.get::<_, i64>(0));
        let path = std::io::Error::new(std::io::ErrorKind::NotFound, "/RESERVADO");
        let causes = [
            missing,
            unread.unwrap_err().into(),
            path.into(),
            run("SELECT nada FROM member WHERE id = 'RESERVADO'"),
            run(
                "INSERT INTO member (id, household_id, display_name, hlc, hlc_device) \
                 VALUES ('RESERVADO', 'RESERVADO', NULL, 0, '')",
            ),
        ]
        .map(|e| e.cause());
        assert!(
            causes.iter().all(|c| !c.contains("RESERVADO")),
            "{causes:?}"
        );
        assert!(causes[4].contains("member.display_name"), "{causes:?}");
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mrk-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn snapshot_copies_wal_writes_into_a_single_file_and_close_leaves_no_side_files() {
        let d = scratch("snapshot");
        let live = d.join("live.sqlite");
        let mut s = Store::open(&live).unwrap();
        s.migrate().unwrap();
        s.connection()
            .execute_batch("CREATE TEMP TABLE t(x); INSERT INTO local_setting VALUES ('k','v');")
            .unwrap();
        let snap = d.join("snap.sqlite");
        s.snapshot_to(&snap).unwrap();
        assert!(s.snapshot_to(&snap).is_err(), "never overwrites");

        let copy = Store::open(&snap).unwrap();
        assert_eq!(copy.schema_version().unwrap(), Store::latest_version());
        assert!(copy.integrity_ok().unwrap());
        assert_eq!(copy.foreign_key_violations().unwrap(), 0);
        let v: String = copy
            .connection()
            .query_row("SELECT value FROM local_setting WHERE key = 'k'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(v, "v");
        copy.close().unwrap();
        s.close().unwrap();
        for side in [
            "live.sqlite-wal",
            "live.sqlite-shm",
            "snap.sqlite-wal",
            "snap.sqlite-shm",
        ] {
            assert!(!d.join(side).exists(), "{side} left behind");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn foreign_key_violations_counts_orphans() {
        let s = migrated();
        s.connection()
            .execute_batch(
                "PRAGMA foreign_keys = OFF; \
                 INSERT INTO member (id, household_id, display_name, hlc, hlc_device) \
                 VALUES ('m', 'nowhere', 'X', 1, 'd');",
            )
            .unwrap();
        assert_eq!(s.foreign_key_violations().unwrap(), 1);
    }

    /// DEC-925: a database matches when its tables and indexes are exactly what the first N
    /// migrations build, N being its own `user_version`; anything extra, missing or redefined
    /// does not.
    #[test]
    fn schema_matches_migrations_only_for_the_migrations_own_shape() {
        for v in 0..=Store::latest_version() {
            assert!(
                at_version(v).schema_matches_migrations().unwrap(),
                "version {v}"
            );
        }
        for edit in [
            "CREATE TABLE zz_extra (id TEXT PRIMARY KEY) STRICT;",
            "ALTER TABLE member ADD COLUMN nickname TEXT;",
            "ALTER TABLE member DROP COLUMN color;",
            "DROP INDEX ix_member_household;",
            "CREATE INDEX zz_ix ON member(color);",
        ] {
            let s = migrated();
            s.connection().execute_batch(edit).unwrap();
            assert!(!s.schema_matches_migrations().unwrap(), "{edit}");
        }
        // N-904: the app never runs ANALYZE, so planner statistics are an extra table too.
        let s = migrated();
        s.connection().execute_batch("ANALYZE;").unwrap();
        assert!(!s.schema_matches_migrations().unwrap(), "ANALYZE");
    }

    /// A store at an older schema version, built with the same runner as `migrate()`.
    fn at_version(version: u32) -> Store {
        let mut s = Store::open_in_memory().unwrap();
        s.migrate_to(version).unwrap();
        s
    }

    fn count(s: &Store, sql: &str) -> i64 {
        s.connection().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn foreign_keys_on(s: &Store) -> bool {
        count(s, "PRAGMA foreign_keys") == 1
    }

    /// Every object's name and normalized definition (SQLite's own included).
    fn normalized_schema(conn: &Connection) -> Vec<(String, String)> {
        let mut stmt = conn
            .prepare("SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .map(|row| {
                let (name, sql) = row.unwrap();
                (name, normalized_sql(&sql))
            })
            .collect()
    }

    #[test]
    fn migrates_from_empty_and_is_idempotent() {
        let mut s = migrated();
        assert_eq!(s.schema_version().unwrap(), Store::latest_version());
        assert_eq!(s.migrate().unwrap(), Store::latest_version());
    }

    #[test]
    fn core_tables_exist() {
        let tables = migrated().table_names().unwrap();
        for t in [
            "account",
            "account_kind",
            "category",
            "entry_kind",
            "journal_entry",
            "posting",
            "entry_share",
            "installment_plan",
            "recurring_rule",
            "recurring_rule_posting",
            "recurring_rule_share",
            "budget_line",
            "import_batch",
            "change_log",
            "field_clock",
        ] {
            assert!(tables.iter().any(|n| n == t), "missing table {t}");
        }
        assert!(!tables.iter().any(|n| n == "household_setting"));
    }

    #[test]
    fn schema_has_no_triggers_or_views() {
        assert_eq!(migrated().sql_logic_object_count().unwrap(), 0);
    }

    #[test]
    fn foreign_keys_stay_on_after_migrate() {
        assert!(foreign_keys_on(&migrated()));
    }

    /// The accepted design (docs/db-review/design/schema.sql, proposal rev 3) is the target:
    /// The migrations must build exactly that schema.
    #[test]
    fn migrated_schema_matches_accepted_design() {
        let design = Connection::open_in_memory().unwrap();
        design
            .execute_batch(include_str!("../../../docs/db-review/design/schema.sql"))
            .unwrap();
        let migrated = migrated();
        let got = normalized_schema(migrated.connection());
        let want = normalized_schema(&design);
        let names = |v: &[(String, String)]| v.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        pretty_assertions_free_eq(&names(&got), &names(&want));
        for ((name, a), (_, b)) in got.iter().zip(want.iter()) {
            assert_eq!(a, b, "{name} differs from the accepted design");
        }
    }

    fn pretty_assertions_free_eq(got: &[String], want: &[String]) {
        let missing: Vec<_> = want.iter().filter(|n| !got.contains(n)).collect();
        let extra: Vec<_> = got.iter().filter(|n| !want.contains(n)).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "missing {missing:?}, extra {extra:?}"
        );
    }

    /// Synthetic v1 rows in every table 0002 copies (category and recurring_rule stay empty:
    /// guards G1/G2 require it).
    const V1_ROWS: &str = "
        INSERT INTO currency VALUES ('CLP','Peso','$',0,'fiat',5,'a',0),('USD','Dollar','US$',2,'fiat',5,'a',0);
        INSERT INTO household_setting VALUES ('base_currency','USD',1,'a',0),('budget_mode','at_purchase',1,'a',0);
        INSERT INTO household VALUES ('h','Casa',1,'a',0);
        INSERT INTO member VALUES ('m','h','A',NULL,1,'a',0);
        INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,hlc,hlc_device)
            VALUES ('chk','Cuenta','checking','CLP','personal','m','private',1,'a');
        INSERT INTO account (id,name,kind,currency_code,scope,visibility,credit_limit_minor,statement_day,due_day,hlc,hlc_device)
            VALUES ('card','Tarjeta','credit_card','CLP','household','shared_full',100000,5,20,1,'a');
        INSERT INTO payee VALUES ('py','Super',NULL,1,'a',0);
        INSERT INTO tag VALUES ('tg','viaje',1,'a',0);
        INSERT INTO fx_rate VALUES ('fx','USD','CLP','2026-11-01','950.5','manual',1,'a',0);
        INSERT INTO installment_plan VALUES ('ip','card','2026-11-01',60000,'CLP',3,'0','2026-12','per_installment',1,'a',0);
        INSERT INTO import_profile VALUES
            ('pr1','Banco','banco_x','pdf','builtin:banco_x:card_statement',NULL,1,'a',0),
            ('pr2','CSV','x','csv','mapping','{}',1,'a',0);
        INSERT INTO import_batch (id,account_id,profile_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
            VALUES ('ib','chk','pr2','a.csv','00','mapping','committed','2026-11-02',1,'a');
        INSERT INTO journal_entry (id,entry_date,kind,status,payee_id,is_shared,payer_member_id,import_batch_id,hlc,hlc_device)
            VALUES ('e1','2026-11-02','expense','reconciled','py',1,'m','ib',1,'a');
        INSERT INTO journal_entry (id,entry_date,kind,status,installment_plan_id,hlc,hlc_device)
            VALUES ('e2','2026-11-01','installment_purchase','pending','ip',1,'a');
        INSERT INTO journal_entry (id,entry_date,kind,status,hlc,hlc_device) VALUES ('e3','2026-11-03','transfer','cleared',1,'a');
        INSERT INTO posting (id,entry_id,account_id,amount_minor,currency_code,hlc,hlc_device) VALUES
            ('p1','e1','chk',-1000,'CLP',1,'a'),('p3','e2','card',-60000,'CLP',1,'a'),
            ('p5','e3','chk',-5,'CLP',1,'a'),('p6','e3','card',5,'CLP',1,'a');
        INSERT INTO installment VALUES ('in1','ip',1,'2026-12',20000,NULL,1,'a',0);
        INSERT INTO reconciliation VALUES ('r','chk','2026-11-30',0,'open',1,'a',0);
        INSERT INTO entry_share (id,entry_id,member_id,amount_minor,hlc,hlc_device) VALUES ('s1','e1','m',500,1,'a');
        INSERT INTO entry_tag VALUES ('e1','tg',1,'a',0);
        INSERT INTO payee_rule (id,match_kind,pattern,set_payee_id,hlc,hlc_device) VALUES ('pr','contains','SUPER','py',1,'a');
        INSERT INTO sync_conflict VALUES ('c1','posting','p1','edit_vs_delete','{}',0,'2026-11-03');
    ";

    fn v1_with(extra: &str) -> Store {
        let s = at_version(1);
        s.connection().execute_batch(V1_ROWS).unwrap();
        s.connection().execute_batch(extra).unwrap();
        s
    }

    fn strings(s: &Store, sql: &str) -> Vec<String> {
        let mut stmt = s.connection().prepare(sql).unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    #[test]
    fn migration_0002_carries_v1_rows() {
        let mut s = v1_with("");
        assert_eq!(s.migrate().unwrap(), Store::latest_version());
        assert_eq!(
            strings(
                &s,
                "SELECT id || ':' || kind FROM journal_entry ORDER BY id"
            ),
            ["e1:regular", "e2:installment_purchase", "e3:regular"]
        );
        assert_eq!(
            strings(
                &s,
                "SELECT id || ':' || leg || ':' || status FROM posting ORDER BY id"
            ),
            [
                "p1:account:cleared",
                "p3:account:pending",
                "p5:account:cleared",
                "p6:account:cleared"
            ]
        );
        assert_eq!(
            strings(
                &s,
                "SELECT base_currency_code || ':' || budget_mode || ':' || locale FROM household"
            ),
            ["USD:at_purchase:es-CL"]
        );
        assert_eq!(
            strings(
                &s,
                "SELECT id || ':' || parser_kind || ':' || ifnull(bank,'') || ':' || ifnull(doc_type,'') \
                 FROM import_profile ORDER BY id"
            ),
            ["pr1:builtin:banco_x:card_statement", "pr2:mapping:x:"]
        );
        assert_eq!(
            strings(&s, "SELECT currency_code FROM entry_share"),
            ["CLP"]
        );
        assert_eq!(
            strings(&s, "SELECT code FROM currency ORDER BY code"),
            ["CLF", "CLP", "EUR", "USD"]
        );
        // The household's own currency row is kept, not overwritten by the seed.
        assert_eq!(count(&s, "SELECT hlc FROM currency WHERE code = 'CLP'"), 5);
        assert_eq!(count(&s, "SELECT count(*) FROM temp.sqlite_master"), 0);
        assert_eq!(
            count(&s, "SELECT count(*) FROM pragma_foreign_key_check"),
            0
        );
        assert!(foreign_keys_on(&s));
    }

    #[test]
    fn migration_0002_guards_roll_back_to_v1() {
        let cases = [
            (
                "INSERT INTO category (id,kind,name,hlc,hlc_device) VALUES ('c','expense','X',1,'a');",
                "G1:",
            ),
            (
                "INSERT INTO recurring_rule (id,name,kind,rrule,template_json,next_date,hlc,hlc_device) \
                 VALUES ('r','R','bill','R','{}','2026-12-01',1,'a');",
                "G2:",
            ),
            (
                "INSERT INTO posting (id,entry_id,account_id,amount_minor,currency_code,hlc,hlc_device) \
                 VALUES ('p9','e1','chk',3,'USD',1,'a');",
                "G3:",
            ),
            (
                "UPDATE journal_entry SET is_shared = 1 WHERE id = 'e3';",
                "G4:",
            ),
            (
                "INSERT INTO tag VALUES ('tg2','VIAJE',1,'a',0);",
                "tag.name",
            ),
            (
                "UPDATE posting SET currency_code = 'USD' WHERE entry_id = 'e3';",
                "foreign-key violation",
            ),
        ];
        for (extra, expected) in cases {
            let mut s = v1_with(extra);
            let err = s.migrate().unwrap_err().to_string();
            assert!(err.contains(expected), "{extra} → {err}");
            assert_eq!(s.schema_version().unwrap(), 1, "{extra} left a partial v2");
            assert!(
                s.table_names()
                    .unwrap()
                    .iter()
                    .any(|t| t == "household_setting")
            );
            assert!(foreign_keys_on(&s));
        }
    }

    /// Every value of every row of `table`, in id order.
    fn rows(s: &Store, table: &str) -> Vec<Vec<rusqlite::types::Value>> {
        let sql = format!("SELECT * FROM {table} ORDER BY id");
        let mut stmt = s.connection().prepare(&sql).unwrap();
        let columns = stmt.column_count();
        stmt.query_map([], |r| (0..columns).map(|i| r.get(i)).collect())
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    /// REQ-704: the migration that lets a leg hide its account rebuilds `posting` and
    /// `installment_plan`, so everything they hold, deleted rows included, must survive.
    #[test]
    fn hidden_leg_migration_carries_every_posting_and_plan() {
        let at = MIGRATIONS
            .iter()
            .position(|(name, _)| name.ends_with("hidden_leg"))
            .expect("no migration adds the hidden leg");
        let mut s = at_version(at as u32);
        s.connection()
            .execute_batch(
                "
            INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
            INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m','h','A',1,'a');
            INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,hlc,hlc_device)
                VALUES ('chk','Cuenta','checking','CLP','personal','m','private',1,'a'),
                       ('card','Tarjeta','credit_card','CLP','personal','m','private',1,'a');
            INSERT INTO category (id,kind,name,name_key,hlc,hlc_device) VALUES ('food','expense','Comida','comida',1,'a');
            INSERT INTO reconciliation (id,account_id,statement_date,statement_balance_minor,status,hlc,hlc_device)
                VALUES ('r','chk','2026-11-30',0,'open',1,'a');
            INSERT INTO installment_plan (id,account_id,purchase_date,total_minor,currency_code,installments,interest_rate,first_due_month,budget_mode,hlc,hlc_device,deleted)
                VALUES ('ip1','card','2026-11-01',600,'CLP',3,'1.5','2026-12','at_purchase',7,'a',0),
                       ('ip2','card','2026-11-02',900,'CLP',2,'0','2027-01','per_installment',8,'b',1);
            INSERT INTO installment (id,plan_id,number,due_month,amount_minor,hlc,hlc_device) VALUES ('in1','ip1',1,'2026-12',200,1,'a');
            INSERT INTO journal_entry (id,entry_date,hlc,hlc_device,deleted)
                VALUES ('e1','2026-11-01',1,'a',0),('e2','2026-11-02',1,'a',1);
            INSERT INTO journal_entry (id,entry_date,kind,installment_plan_id,hlc,hlc_device)
                VALUES ('e3','2026-11-01','installment_purchase','ip1',1,'a');
            INSERT INTO posting (id,entry_id,leg,account_id,category_id,amount_minor,currency_code,memo,status,reconciliation_id,hlc,hlc_device,deleted)
                VALUES ('p1','e1','account','chk',NULL,-100,'CLP','nota','reconciled','r',3,'a',0),
                       ('p2','e1','category',NULL,'food',100,'CLP','',NULL,NULL,4,'b',0),
                       ('p3','e2','account','chk',NULL,-5,'CLP','','pending',NULL,5,'a',1),
                       ('p4','e2','category',NULL,'food',5,'CLP','',NULL,NULL,5,'a',1),
                       ('p5','e1','fx',NULL,NULL,5,'USD','',NULL,NULL,6,'a',0),
                       ('p6','e2','fx',NULL,NULL,-5,'USD','',NULL,NULL,6,'a',1),
                       ('p7','e3','account','card',NULL,-600,'CLP','','cleared',NULL,7,'a',0),
                       ('p8','e3','category',NULL,'food',600,'CLP','',NULL,NULL,7,'a',0);
            ",
            )
            .unwrap();
        let tables = [
            "posting",
            "installment_plan",
            "installment",
            "journal_entry",
        ];
        let before = tables.map(|t| rows(&s, t));
        assert_eq!(before.each_ref().map(Vec::len), [8, 2, 1, 3]);

        assert_eq!(s.migrate_to(at as u32 + 1).unwrap(), at as u32 + 1);
        for (table, before) in tables.iter().zip(before) {
            assert_eq!(rows(&s, table), before, "{table}");
        }
        assert_eq!(s.foreign_key_violations().unwrap(), 0);
        assert!(foreign_keys_on(&s));

        // What it is for: a leg and a plan that don't say which account they use.
        let plan = |id: &str, currency: &str| {
            format!(
                "INSERT INTO installment_plan (id,account_id,purchase_date,total_minor,currency_code,installments,first_due_month,hlc,hlc_device) \
                 VALUES ('{id}',NULL,'2026-11-03',600,'{currency}',3,'2026-12',1,'a')"
            )
        };
        s.connection().execute(&plan("ip3", "CLP"), []).unwrap();
        s.connection()
            .execute(
                "INSERT INTO posting (id,entry_id,leg,amount_minor,currency_code,hlc,hlc_device) \
                 VALUES ('p9','e1','hidden',-100,'CLP',1,'a')",
                [],
            )
            .unwrap();
        // Without an account, the plan's currency still has to be one the app knows.
        assert!(s.connection().execute(&plan("ip4", "XXX"), []).is_err());
    }

    /// One rejected write per constraint 0002 adds (design: negative-tests.sql, schema.sql part).
    #[test]
    fn schema_v2_rejects_invalid_rows() {
        let s = migrated();
        s.connection()
            .execute_batch(
                "
            INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
            INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m','h','A',1,'a');
            INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,hlc,hlc_device)
                VALUES ('chk','Cuenta','checking','CLP','personal','m','shared_summary',1,'a');
            INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
                VALUES ('sav','Ahorro','savings','CLP','household','shared_full',1,'a');
            INSERT INTO category (id,parent_id,kind,name,name_key,seed_key,hlc,hlc_device)
                VALUES ('food',NULL,'expense','Comida','comida','expense.food',0,'seed');
            INSERT INTO category (id,parent_id,kind,name,name_key,hlc,hlc_device)
                VALUES ('super','food','expense','Supermercado','supermercado',0,'seed'),
                       ('deep','super','expense','Orgánico','organico',1,'a');
            INSERT INTO journal_entry (id,entry_date,hlc,hlc_device) VALUES ('e','2026-11-01',1,'a');
            INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device)
                VALUES ('p1','e','account','chk',-100,'CLP','cleared',1,'a');
            INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,hlc_device)
                VALUES ('p2','e','category','food',100,'CLP',1,'a');
            INSERT INTO posting (id,entry_id,leg,amount_minor,currency_code,hlc,hlc_device)
                VALUES ('p3','e','fx',5,'USD',1,'a');
            INSERT INTO reconciliation (id,account_id,statement_date,statement_balance_minor,status,hlc,hlc_device)
                VALUES ('r','chk','2026-11-30',0,'open',1,'a');
            INSERT INTO recurring_rule (id,name,kind,rrule,amount_mode,expected_minor,tolerance_pct,currency_code,next_date,hlc,hlc_device)
                VALUES ('rr','Luz','bill','FREQ=MONTHLY','approximate',30000,'10','CLP','2026-12-05',1,'a');
            ",
            )
            .unwrap();
        let rejected = [
            "INSERT INTO category (id,parent_id,kind,name,name_key,hlc,hlc_device) VALUES ('x','food','expense','SUPERMERCADO','supermercado',1,'a')",
            "INSERT INTO category (id,parent_id,kind,name,name_key,seed_key,hlc,hlc_device) VALUES ('x',NULL,'expense','X','x','expense.food',1,'a')",
            "INSERT INTO category (id,parent_id,kind,name,name_key,hlc,hlc_device) VALUES ('x','food','income','Y','y',1,'a')",
            "INSERT INTO category (id,parent_id,kind,name,name_key,hlc,hlc_device) VALUES ('x','x','expense','Z','z',1,'a')",
            "INSERT INTO category (id,kind,name,name_key,merged_into_id,hlc,hlc_device) VALUES ('x','expense','W','w','food',1,'a')",
            "INSERT INTO category (id,kind,name,name_key,merged_into_id,deleted,hlc,hlc_device) VALUES ('x','income','V','v','food',1,1,'a')",
            "INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device) VALUES ('x','e','account','chk',1,'USD','cleared',1,'a')",
            "INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,hlc,hlc_device) VALUES ('x','e','account','chk',1,'CLP',1,'a')",
            "INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,status,hlc,hlc_device) VALUES ('x','e','category','food',1,'CLP','cleared',1,'a')",
            "INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device) VALUES ('x','e','fx','chk',1,'CLP','cleared',1,'a')",
            "INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device) VALUES ('x','e','account','chk',1,'CLP','reconciled',1,'a')",
            "INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,reconciliation_id,hlc,hlc_device) VALUES ('x','e','account','sav',1,'CLP','reconciled','r',1,'a')",
            "INSERT INTO account (id,name,kind,currency_code,scope,visibility,credit_limit_minor,hlc,hlc_device) VALUES ('x','A','checking','CLP','household','shared_full',100,1,'a')",
            "INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,hlc,hlc_device) VALUES ('x','P','prepaid','CLP','personal','m','private',1,'a')",
            "INSERT INTO account (id,name,kind,currency_code,scope,hlc,hlc_device) VALUES ('x','H','checking','CLP','household',1,'a')",
            "INSERT INTO journal_entry (id,entry_date,hlc,hlc_device) VALUES ('x','2026-13-1',1,'a')",
            "INSERT INTO journal_entry (id,entry_date,kind,hlc,hlc_device) VALUES ('x','2026-11-02','expense',1,'a')",
            "INSERT INTO import_profile (id,name,format,parser_kind,hlc,hlc_device) VALUES ('x','B','pdf','builtin',1,'a')",
            "INSERT INTO import_profile (id,name,format,parser_kind,hlc,hlc_device) VALUES ('x','M','csv','mapping',1,'a')",
            "INSERT INTO import_profile (id,name,format,parser_kind,hlc,hlc_device) VALUES ('x','W','csv','workbook',1,'a')",
            "INSERT INTO recurring_rule (id,name,kind,rrule,amount_mode,expected_minor,currency_code,next_date,hlc,hlc_device) VALUES ('x','A','bill','R','approximate',1,'CLP','2026-12-01',1,'a')",
            "INSERT INTO recurring_rule (id,name,kind,rrule,amount_mode,expected_min_minor,expected_max_minor,currency_code,next_date,hlc,hlc_device) VALUES ('x','B','bill','R','range',9,1,'CLP','2026-12-01',1,'a')",
            "INSERT INTO recurring_rule (id,name,kind,rrule,amount_mode,expected_minor,next_date,hlc,hlc_device) VALUES ('x','C','bill','R','exact',1,'2026-12-01',1,'a')",
            "INSERT INTO recurring_rule_posting (id,rule_id,leg,account_id,amount_minor,currency_code,hlc,hlc_device) VALUES ('x','rr','account','chk',1,'USD',1,'a')",
            "INSERT INTO recurring_rule_share (id,rule_id,amount_minor,currency_code,hlc,hlc_device) VALUES ('x','rr',1,'CLP',1,'a')",
            "INSERT INTO sync_conflict (id,entity,entity_id,kind,details_json,created_at) VALUES ('x','e','1','other','{}','2026-11-22')",
        ];
        for sql in rejected {
            assert!(s.connection().execute(sql, []).is_err(), "accepted: {sql}");
        }
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let s = migrated();
        let err = s.connection().execute(
            "INSERT INTO posting (id, entry_id, leg, account_id, amount_minor, currency_code, status, hlc, hlc_device) \
             VALUES ('p1', 'missing-entry', 'account', 'missing-account', 100, 'CLP', 'cleared', 1, 'dev-a')",
            [],
        );
        assert!(err.is_err(), "posting with unknown entry must be rejected");
    }

    #[test]
    fn rejects_newer_schema() {
        let mut s = Store::open_in_memory().unwrap();
        s.connection()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        assert!(matches!(
            s.migrate(),
            Err(StoreError::SchemaTooNew { found: 99, .. })
        ));
    }

    #[test]
    fn opens_file_in_wal_mode() {
        let dir = std::env::temp_dir().join(format!("mrk-store-test-{}", std::process::id()));
        let path = dir.join("nested").join("mrkrabs.sqlite");
        let mut s = Store::open(&path).unwrap();
        s.migrate().unwrap();
        let mode: String = s
            .connection()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        assert_eq!(s.path(), Some(path.as_path()));
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
