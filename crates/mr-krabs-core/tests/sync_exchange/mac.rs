//! One Mac of the sync tests: an app on a database file, its engine, and a second connection to
//! read what is stored. Everything the app writes goes through its commands; what the network
//! (M8) will write, the rows of `device`, goes in directly.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::sync::SyncHandle;
use mr_krabs_core::{ApiError, App};
use mrk_store::{Store, Visibility};
use mrk_sync::{Applied, Batch, PeerId, SyncEngine, SyncError};
use serde_json::{Value, json};

/// The time every test starts at, on every Mac.
pub const T0: u64 = 1_800_000_000_000;

const PASSPHRASE: &str = "frase de prueba larga";

/// The tables that are sent, the columns that never are or that depend on who gets them, and the
/// rows that both members may see.
const SHARED: [(&str, &[&str], &str); 13] = [
    ("household", &[], "1"),
    ("member", &[], "1"),
    ("category", &[], "1"),
    (
        "account",
        &["linked_account_id"],
        "visibility = 'shared_full' AND system_role IS NULL",
    ),
    (
        "external_participant",
        &[],
        "id IN (SELECT participant_id FROM entry_share WHERE deleted = 0 \
         AND entry_id NOT IN (SELECT id FROM hidden_entry))",
    ),
    (
        "journal_entry",
        &[
            "payee_id",
            "recurring_rule_id",
            "recurring_date",
            "import_batch_id",
            "fingerprint",
        ],
        "id NOT IN (SELECT id FROM hidden_entry)",
    ),
    (
        "posting",
        &["reconciliation_id"],
        "entry_id NOT IN (SELECT id FROM hidden_entry) \
         AND NOT (deleted = 1 AND id IN (SELECT id FROM hidden_posting))",
    ),
    (
        "entry_share",
        &[],
        "entry_id NOT IN (SELECT id FROM hidden_entry)",
    ),
    (
        "installment_plan",
        &["account_id"],
        "id IN (SELECT installment_plan_id FROM journal_entry \
         WHERE id NOT IN (SELECT id FROM hidden_entry))",
    ),
    (
        "installment",
        &["paid_entry_id"],
        "plan_id IN (SELECT installment_plan_id FROM journal_entry \
         WHERE id NOT IN (SELECT id FROM hidden_entry))",
    ),
    ("budget_line", &[], "scope = 'household'"),
    ("fx_rate", &[], "1"),
    // The version it keeps says less to who doesn't see its accounts.
    (
        "sync_conflict",
        &["lost_json"],
        "entry_id NOT IN (SELECT id FROM hidden_entry) \
         AND id NOT IN (SELECT id FROM untold_conflict)",
    ),
];

/// What a hidden part doesn't say.
const NOT_TOLD: [&str; 5] = ["leg", "account_id", "status", "hlc", "hlc_device"];

/// Postings on an account that only its owner sees, or that is not here; and the entries that
/// can't be compared: those that stay home, and a deleted one that ever had a hidden part or a
/// friend, which a Mac that never had it alive ignores.
const HIDDEN: &str = "
    CREATE TEMP TABLE hidden_posting AS SELECT p.id, p.entry_id FROM posting p
        LEFT JOIN account a ON a.id = p.account_id
        WHERE p.leg = 'hidden' OR a.visibility <> 'shared_full' OR a.system_role IS NOT NULL;
    CREATE TEMP TABLE untold_conflict AS SELECT c.id FROM sync_conflict c
        JOIN journal_entry e ON e.id = c.entry_id AND e.kind <> 'settlement'
        WHERE instr(c.lost_json, '\"shares\":[]') > 0 AND instr(c.lost_json, '\"account\"') > 0
        AND NOT EXISTS (SELECT 1 FROM entry_share s WHERE s.entry_id = e.id AND s.deleted = 0)
        AND NOT EXISTS (SELECT 1 FROM account a WHERE instr(c.lost_json, a.id) > 0
            AND a.visibility = 'shared_full' AND a.system_role IS NULL);
    CREATE TEMP TABLE hidden_entry AS SELECT e.id FROM journal_entry e
        WHERE (e.kind <> 'settlement'
            AND NOT EXISTS (SELECT 1 FROM entry_share s WHERE s.entry_id = e.id AND s.deleted = 0)
            AND NOT EXISTS (SELECT 1 FROM posting p WHERE p.entry_id = e.id AND p.leg = 'account'
                AND (p.deleted = 0 OR e.deleted = 1)
                AND p.id NOT IN (SELECT id FROM hidden_posting)))
        OR (e.deleted = 1 AND (
            EXISTS (SELECT 1 FROM hidden_posting h WHERE h.entry_id = e.id)
            OR EXISTS (SELECT 1 FROM entry_share s WHERE s.entry_id = e.id
                AND s.participant_id IS NOT NULL)));";

pub struct Mac {
    pub dir: PathBuf,
    pub path: PathBuf,
    pub app: Arc<Mutex<App>>,
    pub engine: SyncHandle,
    pub device: String,
    now: u64,
    batch_rows: Option<usize>,
}

impl Mac {
    /// A Mac just installed: no household. `n` gives its device id.
    pub fn new(test: &str, n: u8) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-sync-{test}-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let device = format!("0190d000-0000-7000-8000-00000000000{n}");
        drop(App::open(&path).unwrap());
        Store::open(&path)
            .unwrap()
            .connection()
            .execute("UPDATE device SET id = ?1 WHERE is_local = 1", [&device])
            .unwrap();
        Self::open(dir, path, device, T0, None)
    }

    fn open(
        dir: PathBuf,
        path: PathBuf,
        device: String,
        now: u64,
        batch_rows: Option<usize>,
    ) -> Self {
        let mut app = App::open(&path).unwrap();
        app.set_now_ms(Some(now));
        let app = Arc::new(Mutex::new(app));
        let engine = match batch_rows {
            Some(rows) => SyncHandle::with_batch_rows(app.clone(), rows),
            None => SyncHandle::new(app.clone()),
        };
        Self {
            dir,
            path,
            app,
            engine,
            device,
            now,
            batch_rows,
        }
    }

    /// Closes the app, lets `change` touch the closed files, and opens it again.
    pub fn reopened(self, change: impl FnOnce(&PathBuf)) -> Self {
        let (dir, path, device) = (self.dir.clone(), self.path.clone(), self.device.clone());
        let (now, rows) = (self.now, self.batch_rows);
        self.raw().empty_log().unwrap();
        // Dropping `self` would delete the folder.
        let mut old = std::mem::ManuallyDrop::new(self);
        let spare = Arc::new(Mutex::new(App::open_in_memory().unwrap()));
        old.engine = SyncHandle::new(spare.clone());
        old.app = spare;
        change(&path);
        Self::open(dir, path, device, now, rows)
    }

    /// The same data and the same device in another folder.
    pub fn twin(&self, test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-sync-{test}-twin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mrkrabs.sqlite");
        self.raw().snapshot_to(&path).unwrap();
        Self::open(dir, path, self.device.clone(), self.now, self.batch_rows)
    }

    pub fn with_batch_rows(mut self, rows: usize) -> Self {
        self.batch_rows = Some(rows);
        self.engine = SyncHandle::with_batch_rows(self.app.clone(), rows);
        self
    }

    pub fn peer(&self) -> PeerId {
        PeerId::from_device_id(&self.device)
    }

    pub fn now(&self) -> u64 {
        self.now
    }
    pub fn set_now(&mut self, ms: u64) {
        self.now = ms;
        self.app.lock().unwrap().set_now_ms(Some(ms));
    }
    /// One second later.
    pub fn tick(&mut self) {
        self.set_now(self.now + 1_000);
    }

    // ── Commands ──

    pub fn call(&self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app.lock().unwrap(), name, args)
    }
    pub fn ok(&self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e} {:?}", e.fields))
    }
    fn id_of(&self, name: &str, input: Value) -> String {
        let made = self.ok(name, json!({ "input": input }));
        made["id"].as_str().unwrap().to_owned()
    }

    pub fn me(&self) -> String {
        self.text("SELECT member_id FROM device WHERE is_local = 1")
    }
    /// A personal account of this Mac's member.
    pub fn account(&self, name: &str, visibility: &str) -> String {
        self.id_of(
            "account_create",
            json!({ "name": name, "kind": "checking", "currency": "CLP",
                    "scope": "personal", "visibility": visibility }),
        )
    }
    pub fn category(&self, name: &str) -> String {
        self.id_of(
            "category_create",
            json!({ "kind": "expense", "name": name }),
        )
    }
    pub fn rename_category(&self, id: &str, name: &str) {
        self.ok(
            "category_update",
            json!({ "input": { "id": id, "name": name } }),
        );
    }
    pub fn spend(&self, account: &str, category: &str, amount: &str, description: &str) -> String {
        self.id_of(
            "tx_create",
            json!({ "type": "expense", "accountId": account, "categoryId": category,
                    "amount": { "amount": amount, "currency": "CLP" }, "date": "2026-11-05",
                    "description": description }),
        )
    }
    /// Saves an expense again with these fields changed, as the dialog does.
    pub fn edit(&self, id: &str, changes: Value) {
        let mut input = self.stored_input(id);
        for (key, value) in changes.as_object().unwrap() {
            input[key] = value.clone();
        }
        self.ok("tx_update", json!({ "id": id, "input": input }));
    }
    /// What `tx_update` takes to save an expense as it is, with the people it is shared with. Every
    /// split here is equal.
    fn stored_input(&self, id: &str) -> Value {
        let tx = self.ok("tx_get", json!({ "id": id }));
        let mut input = json!({
            "type": tx["kind"], "accountId": tx["accountId"], "categoryId": tx["categoryId"],
            "amount": { "amount": tx["amount"]["minor"], "currency": tx["amount"]["currency"] },
            "date": tx["date"], "description": tx["description"], "memo": tx["memo"],
        });
        if let Some(shares) = tx["split"]["shares"].as_array() {
            let person = |s: &Value| match &s["memberId"] {
                Value::Null => json!({ "participantId": s["participantId"] }),
                member => json!({ "memberId": member }),
            };
            let parts: Vec<Value> = shares.iter().map(person).collect();
            input["split"] = json!({ "mode": "equal", "parts": parts });
        }
        input
    }
    /// An equal split between the two members.
    pub fn halves(&self) -> Value {
        let members = self.ok("app_bootstrap", json!({}))["members"].clone();
        let parts: Vec<Value> = members
            .as_array()
            .unwrap()
            .iter()
            .map(|m| json!({ "memberId": m["id"] }))
            .collect();
        json!({ "mode": "equal", "parts": parts })
    }
    /// An equal split between this Mac's member and a friend, who is not in the household.
    pub fn with_a_friend(&self) -> Value {
        json!({ "mode": "equal",
                "parts": [{ "memberId": self.me() }, { "newParticipantName": "Amiga Prueba" }] })
    }
    pub fn delete(&self, id: &str) {
        self.ok("tx_delete", json!({ "id": id }));
    }
    pub fn budget(&self, period: &str, category: &str, scope: &str, amount: &str) {
        self.ok(
            "budget_set",
            json!({ "input": { "period": period, "categoryId": category, "scope": scope,
                               "amount": amount } }),
        );
    }
    /// Writes a backup file, which [`Mac::restore`] takes.
    pub fn backup(&self) -> PathBuf {
        let folder = self.dir.join("respaldos");
        std::fs::create_dir_all(&folder).unwrap();
        let made = self.ok(
            "backup_create",
            json!({ "input": { "folder": folder, "passphrase": PASSPHRASE } }),
        );
        folder.join(made["fileName"].as_str().unwrap())
    }
    pub fn restore(&self, file: &std::path::Path) {
        self.ok(
            "backup_restore",
            json!({ "input": { "path": file, "passphrase": PASSPHRASE } }),
        );
    }
    /// A restore ends the pairing (REQ-813). This makes it again, until C2 pairs for real.
    pub fn pair_again(&self, other: &Mac) {
        assert_eq!(
            self.engine.hello(&other.peer()).err(),
            Some(SyncError::UnknownPeer)
        );
        let sql = "UPDATE device SET revoked_at = NULL WHERE id";
        self.exec(&format!("{sql} = '{}'", other.device));
    }
    pub fn rate(&self, date: &str, rate: &str) -> String {
        self.id_of(
            "fx_rate_upsert",
            json!({ "base": "USD", "quote": "CLP", "date": date, "rate": rate }),
        )
    }

    // ── The database, through a second connection ──

    pub fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    pub fn exec(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    pub fn text(&self, sql: &str) -> String {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    pub fn int(&self, sql: &str) -> i64 {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    /// Writes the row `id` of `entity` with `sql` and logs it as a change of this Mac one second
    /// from now, without the app's rules.
    pub fn forge(&self, entity: &str, id: &str, sql: &str) {
        let mut raw = self.raw();
        raw.ensure_local_device().unwrap();
        raw.set_now_ms(Some(self.now + 1_000));
        let tx = raw.connection().unchecked_transaction().unwrap();
        raw.track(&tx, entity, id, Visibility::Household, |tx| {
            tx.execute_batch(sql)?;
            Ok(())
        })
        .unwrap();
        tx.commit().unwrap();
    }
    /// What `sql` selects, a line per row.
    pub fn lines(&self, sql: &str) -> Vec<String> {
        lines_of(&self.raw(), sql)
    }

    /// Every table, whole: to prove that nothing was written.
    pub fn everything(&self) -> Vec<String> {
        let raw = self.raw();
        let mut out = Vec::new();
        for table in raw.table_names().unwrap() {
            for line in lines_of(&raw, &format!("SELECT * FROM {table}")) {
                out.push(format!("{table}: {line}"));
            }
        }
        out.sort();
        out
    }

    /// The rows both members may see, their stamps, and the clock of each of their fields.
    pub fn shared(&self) -> Vec<String> {
        self.shared_but(&[])
    }

    /// The same, with this Mac's old copy of `hidden_later` read as private, which its owner made
    /// each of these accounts after sending it. TAKE OUT WITH 2A: part 2 of slice 5 removes the copy
    /// (docs/05).
    pub fn shared_but(&self, hidden_later: &[&str]) -> Vec<String> {
        let raw = self.raw();
        // It goes before the real table by its name.
        let ids: Vec<String> = hidden_later.iter().map(|id| format!("'{id}'")).collect();
        let as_private = format!(
            "CREATE TEMP TABLE account AS SELECT * FROM main.account; \
             UPDATE temp.account SET visibility = 'private' WHERE id IN ({});",
            ids.join(", ")
        );
        raw.connection().execute_batch(&as_private).unwrap();
        raw.connection().execute_batch(HIDDEN).unwrap();
        let tables = SHARED.iter();
        let mut out: Vec<String> = tables
            .flat_map(|(table, _, visible)| told(&raw, table, visible))
            .collect();
        out.sort();
        out
    }

    /// The deleted entries that [`HIDDEN`] leaves out here, with their parts and plans. Another Mac
    /// may still have one on the account it was on: a deleted part doesn't say that it moved.
    pub fn deleted_out_of_sight(&self) -> Vec<String> {
        let raw = self.raw();
        raw.connection().execute_batch(HIDDEN).unwrap();
        lines_of(
            &raw,
            "WITH gone AS (SELECT id, installment_plan_id AS plan FROM journal_entry \
                 WHERE deleted = 1 AND id IN (SELECT id FROM hidden_entry)) \
             SELECT id FROM gone UNION SELECT plan FROM gone WHERE plan IS NOT NULL \
             UNION SELECT id FROM posting WHERE entry_id IN (SELECT id FROM gone) \
             UNION SELECT id FROM entry_share WHERE entry_id IN (SELECT id FROM gone) \
             UNION SELECT id FROM sync_conflict WHERE entry_id IN (SELECT id FROM gone) \
             UNION SELECT id FROM installment WHERE plan_id IN (SELECT plan FROM gone)",
        )
    }

    /// The postings on an account of this Mac that the other member doesn't see.
    pub fn hidden_postings(&self) -> Vec<String> {
        let raw = self.raw();
        raw.connection().execute_batch(HIDDEN).unwrap();
        lines_of(
            &raw,
            "SELECT h.id FROM hidden_posting h JOIN posting p ON p.id = h.id \
             WHERE p.leg <> 'hidden'",
        )
    }

    /// All of a deleted entry but its `hidden` parts: see [`Mac::hidden_part`].
    pub fn deleted_entry(&self, id: &str, hidden: &BTreeSet<String>) -> Vec<String> {
        let raw = self.raw();
        raw.connection().execute_batch(HIDDEN).unwrap();
        let hidden: Vec<String> = hidden.iter().map(|id| format!("'{id}'")).collect();
        let hidden = hidden.join(", ");
        let plan = format!("(SELECT installment_plan_id FROM journal_entry WHERE id = '{id}')");
        let friends = format!("(SELECT participant_id FROM entry_share WHERE entry_id = '{id}')");
        let mut out = Vec::new();
        for (table, which) in [
            ("journal_entry", format!("id = '{id}'")),
            (
                "posting",
                format!("entry_id = '{id}' AND id NOT IN ({hidden})"),
            ),
            ("entry_share", format!("entry_id = '{id}'")),
            ("sync_conflict", format!("entry_id = '{id}'")),
            ("installment_plan", format!("id = {plan}")),
            ("installment", format!("plan_id = {plan}")),
            ("external_participant", format!("id IN {friends}")),
        ] {
            out.extend(told(&raw, table, &which));
        }
        out.sort();
        out
    }

    /// What a part that is `hidden` on some Mac says to each: whether it is deleted, and since
    /// when. `None` on one that never had it.
    pub fn hidden_part(&self, id: &str) -> Option<String> {
        let sql = format!(
            "SELECT p.deleted, c.hlc, c.device_id FROM posting p LEFT JOIN field_clock c \
             ON c.entity = 'posting' AND c.entity_id = p.id AND c.field = 'deleted' \
             WHERE p.id = '{id}'"
        );
        self.lines(&sql).pop()
    }

    /// The deleted entry that a posting went with; `None` when its entry lives, or when it was gone
    /// before that.
    pub fn died_with(&self, posting: &str) -> Option<String> {
        let sql = format!(
            "SELECT p.entry_id FROM posting p \
             JOIN field_clock c ON c.entity = 'posting' AND c.entity_id = p.id \
                 AND c.field = 'deleted' \
             JOIN field_clock e ON e.entity = 'journal_entry' AND e.entity_id = p.entry_id \
                 AND e.field = 'deleted' \
             JOIN journal_entry j ON j.id = p.entry_id AND j.deleted = 1 \
             WHERE p.id = '{posting}' AND p.deleted = 1 \
                 AND c.device_id = e.device_id AND c.hlc > e.hlc"
        );
        self.lines(&sql).pop()
    }

    /// Live entries whose live postings don't add up to zero in each currency, or whose shares
    /// between members don't add up to what was spent, and foreign keys that point nowhere.
    pub fn broken(&self) -> Vec<String> {
        let mut out = self.lines(
            "SELECT p.entry_id, p.currency_code, sum(p.amount_minor) FROM posting p \
             JOIN journal_entry e ON e.id = p.entry_id WHERE p.deleted = 0 AND e.deleted = 0 \
             GROUP BY p.entry_id, p.currency_code HAVING sum(p.amount_minor) <> 0",
        );
        out.extend(self.lines(
            "SELECT s.entry_id, sum(s.amount_minor) AS shared, \
                 (SELECT sum(c.amount_minor) FROM posting c WHERE c.entry_id = s.entry_id \
                  AND c.leg = 'category' AND c.deleted = 0) AS spent \
             FROM entry_share s JOIN journal_entry e ON e.id = s.entry_id \
             WHERE s.deleted = 0 AND e.deleted = 0 AND NOT EXISTS (SELECT 1 FROM entry_share f \
                 WHERE f.entry_id = s.entry_id AND f.deleted = 0 AND f.participant_id IS NOT NULL) \
             GROUP BY s.entry_id HAVING shared <> spent",
        ));
        out.extend(self.lines("SELECT \"table\", rowid FROM pragma_foreign_key_check"));
        out
    }

    // ── Sync ──

    pub fn hello_for(&self, other: &Mac) -> Vec<u8> {
        self.engine.hello(&other.peer()).unwrap()
    }
    pub fn batch_for(&self, other: &Mac, state: &[u8]) -> Option<Batch> {
        self.engine.next_batch(&other.peer(), state).unwrap()
    }
    pub fn take(&self, from: &Mac, batch: &Batch) -> Result<Applied, SyncError> {
        self.engine.apply(&from.peer(), &batch.bytes)
    }
}

/// The rows of `table` that are `visible`, and the clock of each field, without what is never told.
fn told(raw: &Store, table: &str, visible: &str) -> Vec<String> {
    let (_, withheld, _) = SHARED.iter().find(|(t, _, _)| *t == table).unwrap();
    let names = format!("SELECT name FROM pragma_table_info('{table}') ORDER BY name");
    let columns: Vec<String> = lines_of(raw, &names)
        .into_iter()
        .filter(|c| !withheld.contains(&c.as_str()))
        .map(|c| {
            if table == "posting" && NOT_TOLD.contains(&c.as_str()) {
                format!("iif(id IN (SELECT id FROM hidden_posting), 'hidden', {c})")
            } else {
                c
            }
        })
        .collect();
    let columns = columns.join(", ");
    let rows = format!("SELECT {columns} FROM {table} WHERE {visible}");
    let withheld: Vec<String> = withheld.iter().map(|c| format!("'{c}'")).collect();
    let withheld = withheld.join(", ");
    let clocks = format!(
        "SELECT entity_id, field, hlc, device_id FROM field_clock \
         WHERE entity = '{table}' AND field NOT IN ({withheld}) \
           AND entity_id IN (SELECT id FROM {table} WHERE {visible}) \
           AND NOT (field IN ('leg', 'account_id', 'status') \
               AND entity_id IN (SELECT id FROM hidden_posting))"
    );
    let rows = lines_of(raw, &rows);
    let mut out: Vec<String> = rows.iter().map(|l| format!("{table}: {l}")).collect();
    let clocks = lines_of(raw, &clocks);
    out.extend(clocks.iter().map(|l| format!("clock of {table}: {l}")));
    out
}

fn lines_of(store: &Store, sql: &str) -> Vec<String> {
    let mut stmt = store.connection().prepare(sql).unwrap();
    let columns = stmt.column_count();
    let rows = stmt
        .query_map([], |r| {
            (0..columns)
                .map(|i| {
                    let value: Value = match r.get_ref(i)?.data_type().to_string().as_str() {
                        "Null" => Value::Null,
                        "Integer" => json!(r.get::<_, i64>(i)?),
                        "Text" => json!(r.get::<_, String>(i)?),
                        _ => json!(r.get::<_, Vec<u8>>(i)?),
                    };
                    Ok(value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_owned))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(|cells| cells.join("|"))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

impl Drop for Mac {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What M8 leaves behind when two Macs pair.
pub fn pair(a: &Mac, b: &Mac) {
    for (mac, other) in [(a, b), (b, a)] {
        mac.exec(&format!(
            "INSERT INTO device (id, member_id, name, public_key, is_local, paired_at) \
             VALUES ('{}', NULL, 'otro Mac', NULL, 0, '2026-11-01T00:00:00Z')",
            other.device
        ));
    }
}

/// Sends everything `from` has for `to`, from its hello on. Answers how many batches it took.
pub fn push(from: &Mac, to: &Mac) -> usize {
    let mut state = to.hello_for(from);
    let mut batches = 0;
    while let Some(batch) = from.batch_for(to, &state) {
        let applied = to.take(from, &batch).unwrap();
        assert_ne!(applied.receipt, state, "a new batch must move the receipt");
        assert_eq!(to.broken(), Vec::<String>::new());
        state = applied.receipt;
        batches += 1;
        assert!(batches < 10_000, "the exchange doesn't end");
    }
    batches
}

/// Both directions until neither has anything left.
pub fn sync(a: &Mac, b: &Mac) {
    push(a, b);
    push(b, a);
    assert_eq!(push(a, b), 0);
}

/// The first batch `from` has for `to`, and what `to` answers to it.
pub fn offer(from: &Mac, to: &Mac) -> Result<Applied, SyncError> {
    let state = to.engine.hello(&from.peer())?;
    let batch = from.engine.next_batch(&to.peer(), &state)?;
    to.take(from, &batch.expect("there is something to send"))
}

/// Two paired Macs of one household, in sync. The first made it; the second joined it empty and is
/// the partner's. Neither knows whose the other is, which no pairing leaves so: see `home`.
pub fn couple(test: &str) -> (Mac, Mac) {
    joined(test, false)
}

/// The same, each knowing whose the other is, the first since before it sent anything (docs/05).
pub fn known_couple(test: &str) -> (Mac, Mac) {
    joined(test, true)
}

fn joined(test: &str, is_known: bool) -> (Mac, Mac) {
    let mut a = Mac::new(test, 1);
    let mut b = Mac::new(test, 2);
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    a.ok(
        "member_add",
        json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
    );
    pair(&a, &b);
    let knows = |mac: &Mac, name: &str| {
        mac.exec(&format!(
            "UPDATE device SET member_id = (SELECT id FROM member WHERE display_name = '{name}') \
             WHERE is_local = 0"
        ));
    };
    if is_known {
        knows(&a, "Beto");
    }
    push(&a, &b);
    link_partner(&a, &b);
    if is_known {
        knows(&b, "Ana");
    }
    a.tick();
    b.tick();
    (a, b)
}

/// M8 links a Mac that joined to the member its user chose: here, the partner.
pub fn link_partner(a: &Mac, joined: &Mac) {
    joined.exec(&format!(
        "UPDATE device SET member_id = (SELECT id FROM member WHERE id <> '{}') WHERE is_local = 1",
        a.me()
    ));
}

/// Stages a bank's file with these lines on an account.
pub fn stage(mac: &Mac, account: &str, lines: &str) -> Value {
    let file = mac.dir.join("cartola.csv");
    std::fs::write(&file, format!("Fecha;Detalle;Monto\n{lines}\n")).unwrap();
    let mapping = json!({
        "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": null
    });
    mac.ok(
        "import_stage",
        json!({ "input": { "path": file.to_str().unwrap(), "accountId": account,
            "profile": { "type": "new", "name": "Banco", "scope": "device",
                         "mapping": mapping } } }),
    )
}
/// Gives every line of a review the same answer, and commits it.
pub fn commit(mac: &Mac, batch: &Value, patch: Value) -> Value {
    let rows = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
    mac.ok(
        "import_rows_update",
        json!({ "input": { "batchId": batch["id"], "rows": rows, "patch": patch } }),
    );
    mac.ok("import_commit", json!({ "id": batch["id"] }))
}

pub fn food() -> String {
    seed_id("expense.food.supermarket")
}
pub fn delivery() -> String {
    seed_id("expense.food.delivery")
}
