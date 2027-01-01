//! Acceptance tests for preparing and reading the review of a bank's file (REQ-511, REQ-520),
//! through `commands::dispatch`; `cNN` is the criterion of `.workflow/brief.md`. How a file is
//! read is proved in `m5_reader_acceptance`, and each matching rule in `import_matching`. Commit
//! doesn't exist yet, so an earlier import is left by SQL as Commit will. Every text, name and
//! amount is invented.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_fixtures::{Case, Expected, ExpectedRow, HouseholdMonth, RecordedKind, month, sized};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

#[path = "m5_staging_acceptance/commit.rs"]
mod commit;
#[path = "m5_staging_acceptance/commit_since.rs"]
mod commit_since;
#[path = "m5_staging_acceptance/commit_whole.rs"]
mod commit_whole;
#[path = "m5_staging_acceptance/edits.rs"]
mod edits;
#[path = "m5_staging_acceptance/kept.rs"]
mod kept;
#[path = "m5_staging_acceptance/undo.rs"]
mod undo;
#[path = "m5_staging_acceptance/undo_orders.rs"]
mod undo_orders;
#[path = "m5_staging_acceptance/workbook.rs"]
mod workbook;
#[path = "m5_staging_acceptance/workbook_commit.rs"]
mod workbook_commit;
#[path = "m5_staging_acceptance/workbook_undo.rs"]
mod workbook_undo;

const CHECKING: &str = "month-checking-csv";
const SAVINGS: &str = "month-savings-csv";
const CARD: &str = "month-card-xlsx";
const OVERLAP: &str = "month-checking-overlap-csv";
const NOBODY: &str = "00000000-0000-7000-8000-0000000000ff";

struct Env {
    dir: PathBuf,
    app: App,
    /// "checking" and "savings" are the household's; "card" too, with its days.
    accounts: BTreeMap<&'static str, String>,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-k1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
        let mut env = Self {
            dir,
            app,
            accounts: BTreeMap::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.account("checking", json!({ "kind": "checking" }));
        env.account("savings", json!({ "kind": "savings" }));
        env.account(
            "card",
            json!({ "kind": "credit_card", "statementDay": 10, "dueDay": 25 }),
        );
        env
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    /// The refusal of a call that changes nothing at all.
    fn refused(&mut self, name: &str, args: Value) -> ApiError {
        let before = self.contents();
        let error = self.call(name, args).expect_err(name);
        assert_eq!(self.contents(), before, "{name} wrote something");
        error
    }

    fn account(&mut self, name: &'static str, mut input: Value) -> String {
        input["name"] = json!(name);
        input["currency"] = json!("CLP");
        let id = text(&self.ok("account_create", json!({ "input": input }))["id"]);
        self.accounts.insert(name, id.clone());
        id
    }
    /// Records an expense and gives its id.
    fn spend(&mut self, account: &str, date: &str, text: &str, amount: i64) -> String {
        self.spend_in(&food(), account, date, text, amount)
    }
    fn spend_in(
        &mut self,
        category: &str,
        account: &str,
        date: &str,
        description: &str,
        amount: i64,
    ) -> String {
        let input = json!({ "type": "expense", "accountId": self.accounts[account],
            "categoryId": category, "amount": clp(amount), "date": date,
            "description": description });
        text(&self.ok("tx_create", json!({ "input": input }))["id"])
    }
    /// A rule for the texts that contain `word`.
    fn rule(&mut self, word: &str, actions: Value) -> String {
        let input = json!({ "name": word, "isEnabled": true, "scope": "household",
            "conditions": [{ "type": "description", "op": "contains", "text": word }],
            "actions": actions });
        text(&self.ok("rule_save", json!({ "input": input }))["rule"]["id"])
    }
    fn category_rule(&mut self, word: &str) -> String {
        self.rule(
            word,
            json!([{ "type": "category", "categoryId": pharmacy() }]),
        )
    }

    fn write(&self, name: &str, content: &[u8]) -> String {
        let path = self.dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_owned()
    }
    /// Stages a file with a new format of its own name, kept on this Mac.
    fn stage(&mut self, name: &str, account: &str, content: &[u8], mapping: Value) -> Value {
        let input = self.stage_input(name, account, content, mapping);
        self.ok("import_stage", json!({ "input": input }))
    }
    fn stage_input(&self, name: &str, account: &str, content: &[u8], mapping: Value) -> Value {
        json!({ "path": self.write(name, content), "accountId": self.accounts[account],
                "profile": { "type": "new", "name": name, "scope": "device", "mapping": mapping } })
    }
    /// [`Env::stage`] of a CSV made with [`mapping_of`]'s titles.
    fn stage_csv(&mut self, name: &str, account: &str, csv: &str) -> Value {
        self.stage(name, account, csv.as_bytes(), mapping_of(csv))
    }
    fn get(&mut self, batch: &Value) -> Value {
        self.ok("import_get", json!({ "id": batch["id"] }))
    }
    fn list(&mut self) -> Vec<Value> {
        array(&self.ok("import_list", json!({})))
    }
    /// Every row of a filter, `limit` at a time.
    fn rows_by(&mut self, batch: &Value, filter: &str, limit: usize) -> Vec<Value> {
        let mut query = json!({ "batchId": batch["id"], "filter": filter, "limit": limit });
        let mut rows = Vec::new();
        loop {
            let page = self.ok("import_rows", json!({ "query": query }));
            let items = array(&page["items"]);
            assert!(items.len() <= limit);
            rows.extend(items);
            if page["nextCursor"].is_null() {
                return rows;
            }
            assert!(rows.len() < 1_000, "the pages never end");
            query["cursor"] = page["nextCursor"].clone();
        }
    }
    fn rows(&mut self, batch: &Value) -> Vec<Value> {
        self.rows_by(batch, "all", 500)
    }

    fn raw(&self) -> Store {
        Store::open(&self.dir.join("mrkrabs.sqlite")).unwrap()
    }
    fn sql(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    fn lines(&self, sql: &str) -> Vec<String> {
        let raw = self.raw();
        let mut stmt = raw.connection().prepare(sql).unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    /// Every row of the tables that `is_wanted`.
    fn tables(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let raw = self.raw();
        let mut out = Vec::new();
        for table in raw.table_names().unwrap() {
            if !is_wanted(&table) {
                continue;
            }
            let sql = format!("SELECT * FROM {table}");
            let mut stmt = raw.connection().prepare(&sql).unwrap();
            let columns = stmt.column_count();
            let rows = stmt.query_map([], |r| {
                let cells = (0..columns).map(|i| format!("{:?}|", r.get_ref(i).unwrap()));
                Ok(format!("{table}: {}", cells.collect::<String>()))
            });
            out.extend(rows.unwrap().map(Result::unwrap));
        }
        out
    }
    fn contents(&self) -> Vec<String> {
        self.tables(|_| true)
    }
    /// Everything but the imports and the log: what only Commit may change. A saved format is
    /// logged (REQ-520), so its own clocks are left out; any other clock counts.
    fn ledger(&self) -> Vec<String> {
        let format = format!("field_clock: Text({:?})", "import_profile".as_bytes());
        let mut rows = self.tables(|t| !t.starts_with("import_") && t != "change_log");
        rows.retain(|row| !row.starts_with(&format));
        rows
    }
    /// `table|operation|visibility` of every logged change after the first `skip`.
    fn logged(&self, skip: usize) -> Vec<String> {
        let sql = "SELECT entity || '|' || op || '|' || visibility FROM change_log ORDER BY seq";
        self.lines(sql).split_off(skip)
    }

    /// 20,000 expenses of 2026 already recorded.
    fn record_many(&self) {
        let (checking, food) = (&self.accounts["checking"], food());
        self.sql(&format!(
            "BEGIN;
             CREATE TEMP TABLE n AS WITH RECURSIVE c(i) AS
                 (SELECT 0 UNION ALL SELECT i + 1 FROM c WHERE i < 19999) SELECT i FROM c;
             INSERT INTO journal_entry (id,entry_date,kind,description,hlc,hlc_device)
                 SELECT 'e' || i, date('2026-01-01', '+' || (i % 365) || ' days'), 'regular',
                     'COMERCIO FICTICIO ' || (i % 300) || ' SANTIAGO', 1, 'a' FROM n;
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,
                 hlc_device) SELECT 'a' || i, 'e' || i, 'account', '{checking}',
                     -1000 - (i * 7919) % 1000, 'CLP', 'cleared', 1, 'a' FROM n;
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,hlc_device)
                 SELECT 'c' || i, 'e' || i, 'category', '{food}', 1000 + (i * 7919) % 1000, 'CLP', 1,
                     'a' FROM n;
             COMMIT;"
        ));
    }

    /// Leaves a review as Commit will: each row with its key and what it became, and no text.
    /// Rows not in `entries` count as omitted by the user.
    fn commit(&self, batch: &Value, entries: &BTreeMap<String, String>) {
        let batch = text(&batch["id"]);
        let matches = self.app.import_match().unwrap();
        for m in matches.iter().filter(|m| m.batch_id == batch) {
            let set = match entries.get(&m.row_id) {
                Some(entry) => format!("decision = 'merge', matched_entry_id = '{entry}'"),
                None => "decision = 'skip', matched_entry_id = NULL".to_owned(),
            };
            self.sql(&format!(
                "UPDATE import_row SET pending_reason = NULL, decided_by = 'user',
                     line_key = '{}', {set} WHERE id = '{}'",
                m.line_key, m.row_id
            ));
        }
        self.sql(&format!(
            "UPDATE import_row SET description = NULL, amount_minor = NULL, source_category = NULL
                 WHERE batch_id = '{batch}';
             UPDATE import_batch SET status = 'committed', committed_at = '2026-12-02T10:00:00Z'
                 WHERE id = '{batch}';"
        ));
    }
}

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("no text: {v}"))
        .to_owned()
}
fn array(v: &Value) -> Vec<Value> {
    v.as_array()
        .unwrap_or_else(|| panic!("no list: {v}"))
        .clone()
}
fn clp(amount: i64) -> Value {
    json!({ "amount": amount.to_string(), "currency": "CLP" })
}
fn food() -> String {
    seed_id("expense.food")
}
/// The category that every rule here gives.
fn pharmacy() -> String {
    seed_id("expense.food.supermarket")
}
/// The row of a line of the file.
fn at(rows: &[Value], line: u32) -> &Value {
    rows.iter()
        .find(|r| r["line"] == line)
        .unwrap_or_else(|| panic!("no line {line}"))
}
/// The ids of rows, in order.
fn ids(rows: &[Value]) -> Vec<String> {
    rows.iter().map(|r| text(&r["id"])).collect()
}
fn decision(row: &Value) -> Value {
    json!([row["decision"], row["pendingReason"]])
}
fn field_of(error: &ApiError) -> Vec<&str> {
    let fields = error.fields.as_ref();
    fields.map_or_else(Vec::new, |f| f.keys().map(String::as_str).collect())
}

/// How a CSV of these tests is read, from its first line's titles.
fn mapping_of(csv: &str) -> Value {
    let titles: Vec<&str> = csv.lines().next().unwrap().split(';').collect();
    let column = |title: &str| titles.iter().position(|t| *t == title);
    json!({
        "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
        "dateColumn": column("Fecha"), "dateFormat": "dd/mm/yyyy",
        "descriptionColumn": column("Detalle"),
        "amount": { "type": "single", "column": column("Monto"), "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": column("Categoría"),
        "installmentColumn": column("Cuota"), "balanceColumn": column("Saldo")
    })
}

/// How each file of the month is read.
fn month_mapping(file: &str) -> Value {
    let (format, encoding, delimiter) = match file {
        CARD => ("xlsx", Value::Null, Value::Null),
        SAVINGS => ("csv", json!("utf8"), json!(",")),
        _ => ("csv", json!("utf8"), json!(";")),
    };
    let mut mapping = json!({
        "format": format, "sheet": null, "encoding": encoding, "delimiter": delimiter,
        "headerRow": 4, "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": 3
    });
    let changes = match file {
        CARD => json!({ "sheet": "Movimientos", "headerRow": 3, "categoryColumn": 2,
            "installmentColumn": 3, "balanceColumn": null,
            "amount": { "type": "single", "column": 4, "charges": "positive" } }),
        SAVINGS => json!({ "headerRow": 1, "dateColumn": 1, "dateFormat": "yyyy-mm-dd",
            "descriptionColumn": 0, "balanceColumn": 5,
            "amount": { "type": "debit_credit", "debitColumn": 3, "creditColumn": 4 } }),
        _ => json!({}),
    };
    for (key, value) in changes.as_object().unwrap() {
        mapping[key] = value.clone();
    }
    mapping
}

/// The invented month, with what it says was recorded before.
struct Month {
    month: HouseholdMonth,
    /// Entry ids, or the rule's for the rent, by the fixture's name.
    recorded: BTreeMap<&'static str, String>,
}

impl Month {
    fn new(env: &mut Env) -> Self {
        let month = month(7);
        let mut recorded = BTreeMap::new();
        for r in &month.recorded {
            let account = env.accounts[r.account].clone();
            let amount = -r.amount_minor;
            let mut input = match r.kind {
                RecordedKind::Movement => json!({ "type": "expense", "accountId": account,
                    "categoryId": food(), "amount": clp(amount) }),
                RecordedKind::Transfer { to } => json!({ "type": "transfer",
                    "fromAccountId": account, "toAccountId": env.accounts[to],
                    "amount": clp(amount) }),
                RecordedKind::Purchase {
                    installments,
                    first_due,
                } => json!({ "type": "installment_purchase", "accountId": account,
                    "categoryId": food(), "price": clp(amount), "installments": installments,
                    "installmentAmount": clp(amount / i64::from(installments)),
                    "firstDueMonth": first_due.to_string()[..7] }),
                RecordedKind::UnpaidRecurring => {
                    let item = json!({ "name": r.text, "kind": "bill",
                        "template": { "type": "expense", "accountId": account,
                            "categoryId": housing() },
                        "recurrence": { "freq": "monthly", "interval": 1,
                            "monthDay": r.date.day() },
                        "startDate": r.date.to_string(),
                        "amount": { "mode": "exact", "amount": clp(amount) } });
                    let item = env.ok("recurring_upsert", json!({ "input": item }));
                    recorded.insert(r.id, text(&item["id"]));
                    continue;
                }
            };
            input["date"] = json!(r.date.to_string());
            input["description"] = json!(r.text);
            env.ok("tx_create", json!({ "input": input }));
            let entry = env.lines(&format!(
                "SELECT id FROM journal_entry WHERE entry_date = '{}' AND description = '{}'",
                r.date, r.text
            ));
            recorded.insert(r.id, entry[0].clone());
        }
        Self { month, recorded }
    }
    fn stage(&self, env: &mut Env, file: &str) -> Value {
        let found = self.month.files.iter().find(|f| f.fixture.name == file);
        let found = found.expect("a file of the month");
        let bytes = found.fixture.bytes();
        let name = found.fixture.file_name.clone();
        env.stage(&name, found.account, &bytes, month_mapping(file))
    }
    fn expected(&self, file: &str) -> Vec<ExpectedRow> {
        let found = self.month.files.iter().find(|f| f.fixture.name == file);
        match &found.expect("a file of the month").fixture.expected {
            Expected::Rows(rows) => rows.clone(),
            _ => panic!("{file} has rows"),
        }
    }
    /// The line of the file that is there for a case.
    fn line(&self, file: &str, is_wanted: impl Fn(&Case) -> bool) -> u32 {
        let rows = self.expected(file);
        let row = rows
            .iter()
            .find(|r| r.case.as_ref().is_some_and(&is_wanted));
        row.expect("a line for the case").row
    }
}

fn housing() -> String {
    seed_id("expense.fixed.housing")
}

const SMALL: &str = "Fecha;Detalle;Monto\n\
                     01/11/2026;Farmacia Ficticia;-990\n\
                     03/11/2026;Tienda Inventada;-1.500\n\
                     02/11/2026;Abono Imaginario;20.000\n";

// ───────────────────────────── preparing ─────────────────────────────

#[test]
fn c01_a_staged_statement_is_a_review_with_every_line_and_the_ledger_as_it_was() {
    let mut env = Env::new("c01");
    env.spend("checking", "2026-10-20", "Panaderia", 4_000);
    env.category_rule("farmacia");
    let ledger = env.ledger();

    let batch = env.stage_csv("nov.csv", "checking", SMALL);

    let shown = json!([
        batch["status"],
        batch["kind"],
        batch["fileName"],
        batch["accountId"],
        batch["periodStart"],
        batch["periodEnd"],
        batch["hasChoices"],
        batch["counts"]["all"],
    ]);
    let checking = env.accounts["checking"].clone();
    assert_eq!(
        shown,
        json!([
            "staged",
            "statement",
            "nov.csv",
            checking,
            "2026-11-01",
            "2026-11-03",
            false,
            3
        ])
    );
    assert_eq!(env.get(&batch), batch);
    let rows = env.rows(&batch);
    let read: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!([
                r["line"],
                r["date"],
                r["description"],
                r["amount"]["minor"],
                r["amount"]["currency"],
                r["categorySource"]
            ])
        })
        .collect();
    assert_eq!(
        json!(read),
        json!([
            [2, "2026-11-01", "Farmacia Ficticia", "-990", "CLP", "rule"],
            [3, "2026-11-03", "Tienda Inventada", "-1500", "CLP", null],
            [4, "2026-11-02", "Abono Imaginario", "20000", "CLP", null],
        ])
    );
    assert_eq!(env.ledger(), ledger);
    // The format is kept with the review.
    let formats = env.ok("import_profile_list", json!({}));
    assert_eq!(formats[0]["id"], batch["profileId"]);
}

#[test]
fn c02_every_line_of_the_month_arrives_as_its_case_says() {
    let mut env = Env::new("c02");
    let month = Month::new(&mut env);
    env.category_rule("farmacia");
    let mut batches = BTreeMap::new();
    for file in [CHECKING, SAVINGS, CARD] {
        batches.insert(file, month.stage(&mut env, file));
    }
    let mut seen = 0;
    for (file, batch) in &batches {
        let rows = env.rows(batch);
        for e in month.expected(file) {
            let row = at(&rows, e.row);
            if e.is_skipped {
                assert_eq!(decision(row), json!(["skip", null]), "{file} {}", e.row);
                continue;
            }
            let recorded = |id: &str| json!(month.recorded[id]);
            let (expected, link, id) = match &e.case {
                None if e.text.starts_with("FARMACIA") => {
                    (json!(["create", null]), "categoryId", json!(pharmacy()))
                }
                None | Some(Case::Refund) => (
                    json!(["pending", "category_missing"]),
                    "categoryId",
                    Value::Null,
                ),
                Some(Case::Duplicate { recorded: r } | Case::CardPayment { recorded: Some(r) }) => {
                    (json!(["merge", null]), "matchedEntryId", recorded(r))
                }
                Some(Case::Ambiguous { .. }) => (
                    json!(["pending", "choose_match"]),
                    "matchedEntryId",
                    Value::Null,
                ),
                Some(Case::Transfer { file, .. }) => {
                    let other = if *file == SAVINGS {
                        "savings"
                    } else {
                        "checking"
                    };
                    let other = json!(env.accounts[other]);
                    (json!(["transfer", null]), "transferAccountId", other)
                }
                Some(Case::CardPayment { recorded: None }) => (
                    json!(["pending", "account_missing"]),
                    "transferAccountId",
                    Value::Null,
                ),
                Some(Case::RecordedInstallment { recorded }) => {
                    let sofa = &month.recorded[recorded];
                    let cuota = env.lines(&format!(
                        "SELECT i.id FROM installment i JOIN journal_entry e
                             ON e.installment_plan_id = i.plan_id
                         WHERE i.number = 2 AND e.id = '{sofa}'"
                    ));
                    (
                        json!(["installment_known", null]),
                        "installmentId",
                        json!(cuota[0]),
                    )
                }
                Some(Case::Recurring { recorded: r }) => {
                    (json!(["create", null]), "recurringRuleId", recorded(r))
                }
                // It would create the purchase, once it has a category.
                Some(Case::FirstInstallment) => (
                    json!(["pending", "category_missing"]),
                    "installmentId",
                    Value::Null,
                ),
                Some(Case::LaterInstallment) => (
                    json!(["pending", "choose_installment"]),
                    "installmentId",
                    Value::Null,
                ),
                Some(Case::AlreadyImported { .. }) => panic!("only in the overlapping file"),
            };
            assert_eq!(decision(row), expected, "{file} {}: {:?}", e.row, e.case);
            assert_eq!(row[link], id, "{file} {}: {link}", e.row);
            seen += 1;
        }
    }
    assert_eq!(seen, 20);

    let rows = env.rows(&batches[CHECKING]);
    let groceries = month.line(CHECKING, |c| {
        *c == Case::Duplicate {
            recorded: "groceries",
        }
    });
    let candidates = &at(&rows, groceries)["candidates"];
    let shown = json!([
        candidates[0]["kind"],
        candidates[0]["entryId"],
        candidates[0]["score"],
        candidates[0]["description"]
    ]);
    // A day apart, and both recorded words are in the line.
    let entry = &month.recorded["groceries"];
    assert_eq!(shown, json!(["duplicate", entry, 90, "Almacén inventado"]));
    let coffee = month.line(CHECKING, |c| matches!(c, Case::Ambiguous { .. }));
    assert_eq!(array(&at(&rows, coffee)["candidates"]).len(), 2);
}

#[test]
fn c02_a_line_of_an_earlier_import_arrives_skipped() {
    let mut env = Env::new("c02-seen");
    let month = Month::new(&mut env);
    let first = month.stage(&mut env, CHECKING);
    let rows = env.rows(&first);
    // Each row became some transaction, but one that was omitted.
    let entry = month.recorded["groceries"].clone();
    let omitted = month.line(OVERLAP, |c| matches!(c, Case::AlreadyImported { .. }));
    let omitted = month
        .expected(OVERLAP)
        .iter()
        .find_map(|r| match r.case {
            Some(Case::AlreadyImported { row, .. }) if r.row == omitted => Some(row),
            _ => None,
        })
        .unwrap();
    let kept = rows.iter().filter(|r| r["line"] != omitted);
    let entries = kept.map(|r| (text(&r["id"]), entry.clone())).collect();
    env.commit(&first, &entries);

    let second = month.stage(&mut env, OVERLAP);
    let rows = env.rows(&second);
    let shown: Vec<Value> = month
        .expected(OVERLAP)
        .iter()
        .map(|e| {
            let row = at(&rows, e.row);
            json!([row["decision"], row["seenBefore"]])
        })
        .collect();
    assert_eq!(
        json!(shown),
        json!([
            ["pending", "skipped"],
            ["skip", "imported"],
            ["skip", "imported"],
            ["pending", null],
            ["pending", null],
        ])
    );
}

#[test]
fn c03_the_category_comes_from_the_file_then_the_rules_then_what_was_learned() {
    let mut env = Env::new("c03");
    for (date, amount) in [("2026-08-03", 3_100), ("2026-09-03", 3_200)] {
        env.spend("checking", date, "PANADERIA IMAGINARIA", amount);
    }
    let rule = env.rule(
        "tienda",
        json!([
            { "type": "category", "categoryId": pharmacy() },
            { "type": "memo", "text": "nota inventada" },
            { "type": "status", "status": "pending" }
        ]),
    );
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               05/11/2026;TIENDA UNO;-1.000;Súper\n\
               06/11/2026;TIENDA DOS;-2.000;Rarezas\n\
               07/11/2026;TIENDA TRES;-3.000;\n\
               08/11/2026;PANADERIA IMAGINARIA;-4.000;\n\
               09/11/2026;KIOSCO;-5.000;\n";
    let path = env.write("nov.csv", csv.as_bytes());
    let input = json!({ "name": "Banco", "scope": "household", "mapping": mapping_of(csv),
                        "path": path });
    let format = env.ok("import_profile_save", json!({ "input": input }));
    // What Commit will have remembered.
    env.sql(&format!(
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,\
             category_id,hlc,hlc_device)
         VALUES ('{NOBODY}',{},'super','Súper','both','{}',1,'a')",
        format["id"].to_string().replace('"', "'"),
        housing()
    ));
    let input = json!({ "path": path, "accountId": env.accounts["checking"],
                        "profile": { "type": "saved", "id": format["id"] } });
    let batch = env.ok("import_stage", json!({ "input": input }));

    let rows = env.rows(&batch);
    let shown: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!([
                r["categoryId"],
                r["categorySource"],
                r["ruleId"],
                r["memo"],
                r["status"],
                r["decision"],
                r["pendingReason"]
            ])
        })
        .collect();
    let (note, missing) = ("nota inventada", "category_missing");
    assert_eq!(
        json!(shown),
        json!([
            [housing(), "file", null, note, "pending", "create", null],
            [null, null, null, note, "pending", "pending", missing],
            [pharmacy(), "rule", rule, note, "pending", "create", null],
            [food(), "suggested", null, "", "cleared", "create", null],
            [null, null, null, "", "cleared", "pending", missing],
        ])
    );
    // Not set is told from emptied, which a later rule doesn't fill (X-527).
    let unset = env.lines(
        "SELECT CAST(row_no AS TEXT) FROM import_row
         WHERE memo IS NULL AND status IS NULL ORDER BY row_no",
    );
    assert_eq!(unset, ["5", "6"]);
}

#[test]
fn c03_a_remembered_name_counts_only_on_its_side_and_while_its_category_is_in_use() {
    let mut env = Env::new("c03-side");
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               05/11/2026;UNO;-1.000;Súper\n\
               06/11/2026;DOS;2.000;Súper\n";
    let first = env.stage_csv("nov.csv", "checking", csv);
    env.sql(&format!(
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,\
             category_id,hlc,hlc_device)
         VALUES ('{NOBODY}',{},'super','Súper','charges','{}',1,'a')",
        first["profileId"].to_string().replace('"', "'"),
        pharmacy()
    ));
    let stage = |env: &mut Env| {
        let path = env.write("nov.csv", csv.as_bytes());
        let input = json!({ "path": path, "accountId": env.accounts["savings"],
                            "profile": { "type": "saved", "id": first["profileId"] } });
        let batch = env.ok("import_stage", json!({ "input": input }));
        let rows = env.rows(&batch);
        json!([rows[0]["categoryId"], rows[1]["categoryId"]])
    };
    assert_eq!(stage(&mut env), json!([pharmacy(), null]));
    // One side's meaning wins over the one for both (F27).
    env.sql(&format!(
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,\
             category_id,hlc,hlc_device)
         SELECT '00000000-0000-7000-8000-000000000001', profile_id, source_name_key, source_name,
             'both', '{}', 1, 'a' FROM import_category_mapping",
        food()
    ));
    assert_eq!(stage(&mut env), json!([pharmacy(), food()]));
    env.sql("DELETE FROM import_category_mapping WHERE applies_to = 'both'");
    // Another format doesn't know the name.
    let other = env.stage_csv("otro.csv", "savings", csv);
    assert_eq!(env.rows(&other)[0]["categoryId"], Value::Null);
    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    assert_eq!(stage(&mut env), json!([null, null]));
}

#[test]
fn c04_a_row_that_pays_a_recurring_item_takes_its_category_and_its_split() {
    let mut env = Env::new("c04");
    let partner = json!({ "input": { "displayName": "Pareja", "color": "member_b" } });
    let partner = env.ok("member_add", partner)["id"].clone();
    let me = env.ok("app_bootstrap", json!({}))["me"]["id"].clone();
    let mine = env.account(
        "mine",
        json!({ "kind": "checking", "scope": "personal", "ownerMemberId": me,
                "visibility": "shared_full" }),
    );
    let split = json!({ "mode": "equal", "parts": [{ "memberId": me }, { "memberId": partner }] });
    let item = json!({ "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": mine, "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "split": split,
        "amount": { "mode": "exact", "amount": clp(400_000) } });
    let item = env.ok("recurring_upsert", json!({ "input": item }));
    // The item's category wins over a rule's.
    env.category_rule("arriendo");
    env.category_rule("farmacia");
    let csv = "Fecha;Detalle;Monto\n\
               05/11/2026;ARRIENDO;-400.000\n\
               06/11/2026;FARMACIA;-3.000\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);

    let rows = env.rows(&batch);
    let (paid, other) = (at(&rows, 2), at(&rows, 3));
    assert_eq!(decision(paid), json!(["create", null]));
    assert_eq!(paid["recurringRuleId"], item["id"]);
    assert_eq!(paid["categoryId"], json!(housing()));
    assert_eq!(paid["split"]["mode"], "equal");
    let people = |split: &Value| -> BTreeSet<String> {
        let parts = array(&split["parts"]);
        parts.iter().map(|p| text(&p["memberId"])).collect()
    };
    assert_eq!(people(&paid["split"]), people(&split));
    assert_eq!(
        json!([
            other["categoryId"],
            other["split"],
            other["recurringRuleId"]
        ]),
        json!([pharmacy(), null, null])
    );
}

#[test]
fn c05_what_cannot_be_converted_is_listed_with_its_reason() {
    let mut env = Env::new("c05");
    let names = ["shared", "refund", "reconciled", "pays_recurring"];
    let mut entries = BTreeMap::new();
    for (i, name) in (0..).zip(names) {
        // The refund is money coming in, and so its line goes out.
        let amount = 700_001 + i;
        let id = env.spend("checking", "2026-11-12", "Traspaso", amount);
        entries.insert(name, id);
    }
    let member = env.ok("app_bootstrap", json!({}))["me"]["id"].clone();
    let item = json!({ "name": "Luz", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 20 },
        "startDate": "2027-01-20" });
    let item = env.ok("recurring_upsert", json!({ "input": item }));
    env.sql(&format!(
        "INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,hlc_device)
             VALUES ('s','{shared}',{member},1,'CLP',1,'a');
         UPDATE posting SET amount_minor = -amount_minor WHERE entry_id = '{refund}';
         INSERT INTO reconciliation (id,account_id,statement_date,statement_balance_minor,status,
             hlc,hlc_device) VALUES ('r','{checking}','2026-11-30',0,'open',1,'a');
         UPDATE posting SET status = 'reconciled', reconciliation_id = 'r'
             WHERE leg = 'account' AND entry_id = '{reconciled}';
         UPDATE journal_entry SET recurring_rule_id = {item} WHERE id = '{pays}';",
        shared = entries["shared"],
        refund = entries["refund"],
        reconciled = entries["reconciled"],
        pays = entries["pays_recurring"],
        checking = env.accounts["checking"],
        member = member.to_string().replace('"', "'"),
        item = item["id"].to_string().replace('"', "'"),
    ));
    let phone = json!({ "type": "installment_purchase", "accountId": env.accounts["card"],
        "categoryId": food(), "price": clp(900_000), "installments": 3,
        "installmentAmount": clp(300_000), "firstDueMonth": "2026-11", "date": "2026-11-12",
        "description": "Telefono" });
    env.ok("tx_create", json!({ "input": phone }));
    let phone = "SELECT id FROM journal_entry WHERE description = 'Telefono'";
    entries.insert("installment_purchase", env.lines(phone)[0].clone());

    let csv = "Fecha;Detalle;Monto\n\
               12/11/2026;TRASPASO;700.001\n\
               12/11/2026;TRASPASO;-700.002\n\
               12/11/2026;TRASPASO;700.003\n\
               12/11/2026;TRASPASO;700.004\n\
               12/11/2026;TELEFONO;900.000\n";
    let batch = env.stage_csv("nov.csv", "savings", csv);
    let rows = env.rows(&batch);
    for (line, reason) in [
        (2, "shared"),
        (3, "refund"),
        (4, "reconciled"),
        (5, "pays_recurring"),
        (6, "installment_purchase"),
    ] {
        let row = at(&rows, line);
        assert_eq!(
            decision(row),
            json!(["pending", "choose_match"]),
            "{reason}"
        );
        let candidate = &row["candidates"][0];
        assert_eq!(
            json!([
                candidate["kind"],
                candidate["notConvertibleReason"],
                candidate["entryId"]
            ]),
            json!(["not_convertible", reason, entries[reason]])
        );
    }
}

#[test]
fn c05_a_purchase_recorded_by_hand_is_listed_for_its_first_cuota() {
    let mut env = Env::new("c05-whole");
    let shoes = env.spend("card", "2026-11-05", "Zapatillas", 90_000);
    let csv = "Fecha;Detalle;Monto;Cuota\n07/11/2026;TIENDA FICTICIA;-30.000;1/3\n";
    let batch = env.stage_csv("nov.csv", "card", csv);
    let rows = env.rows(&batch);
    assert_eq!(decision(&rows[0]), json!(["pending", "choose_match"]));
    let candidates = array(&rows[0]["candidates"]);
    assert_eq!(candidates.len(), 1);
    let shown = json!([candidates[0]["kind"], candidates[0]["entryId"]]);
    assert_eq!(shown, json!(["whole_purchase", shoes]));
}

#[test]
fn c05_a_candidate_says_which_line_or_import_already_uses_it() {
    let mut env = Env::new("c05-taken");
    let coffee = env.spend("checking", "2026-11-10", "Cafe imaginario", 5_000);
    let csv = "Fecha;Detalle;Monto\n\
               10/11/2026;CAFE IMAGINARIO;-5.000\n\
               12/11/2026;CAFE IMAGINARIO;-5.000\n";
    let first = env.stage_csv("nov.csv", "checking", csv);
    let rows = env.rows(&first);
    let used = |row: &Value| {
        let c = &row["candidates"][0];
        json!([c["entryId"], c["takenByDate"], c["isUsedByEarlierImport"]])
    };
    assert_eq!(decision(at(&rows, 2)), json!(["merge", null]));
    assert_eq!(used(at(&rows, 2)), json!([coffee, null, false]));
    assert_eq!(decision(at(&rows, 3)), json!(["pending", "choose_match"]));
    assert_eq!(used(at(&rows, 3)), json!([coffee, "2026-11-10", false]));

    let joined = BTreeMap::from([(text(&at(&rows, 2)["id"]), coffee.clone())]);
    env.commit(&first, &joined);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;CAFE IMAGINARIO CENTRO;-5.000\n";
    let later = env.stage_csv("dic.csv", "checking", csv);
    let rows = env.rows(&later);
    assert_eq!(decision(&rows[0]), json!(["pending", "choose_match"]));
    assert_eq!(used(&rows[0]), json!([coffee, null, true]));
}

#[test]
fn c06_a_transfer_between_two_reviews_is_on_both_rows_whichever_came_first() {
    for files in [[CHECKING, SAVINGS], [SAVINGS, CHECKING]] {
        let mut env = Env::new(&format!("c06-{}", files[0]));
        let month = Month::new(&mut env);
        let batches = files.map(|file| month.stage(&mut env, file));
        let sides = [0, 1].map(|i| {
            let line = month.line(files[i], |c| matches!(c, Case::Transfer { .. }));
            at(&env.rows(&batches[i]), line).clone()
        });
        for (side, other) in [(0, 1), (1, 0)] {
            let row = &sides[side];
            assert_eq!(decision(row), json!(["transfer", null]), "{}", files[side]);
            assert_eq!(row["pairedRowId"], sides[other]["id"]);
            assert_eq!(row["transferAccountId"], batches[other]["accountId"]);
            // The first review's counts followed the second.
            assert_eq!(env.get(&batches[side])["counts"]["transfers"], 1);
        }
    }
}

// ───────────────────────────── reading the review ─────────────────────────────

#[test]
fn c08_each_filter_agrees_with_its_count_and_its_pages_join() {
    let mut env = Env::new("c08");
    let month = Month::new(&mut env);
    let checking = month.stage(&mut env, CHECKING);
    let savings = month.stage(&mut env, SAVINGS);
    // Other titles: what comes below them isn't of this table.
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;UNO;-990\n\
               fecha perdida;DOS;-1.500\n\
               02/11/2026;TRES;-700\n\
               Fecha;Glosa;Valor\n\
               03/11/2026;CUATRO;-800\n";
    let tables = env.stage_csv("tablas.csv", "checking", csv);
    for batch in [&checking, &savings, &tables] {
        let all = env.rows(batch);
        let counts = env.get(batch)["counts"].clone();
        for filter in ["unresolved", "duplicates", "transfers", "errors", "all"] {
            let whole = ids(&env.rows_by(batch, filter, 500));
            assert_eq!(counts[filter], whole.len(), "{filter}");
            assert_eq!(ids(&env.rows_by(batch, filter, 2)), whole, "{filter}");
            // In the file's order.
            let ordered: Vec<String> = ids(&all)
                .into_iter()
                .filter(|id| whole.contains(id))
                .collect();
            assert_eq!(ordered, whole, "{filter}");
        }
        let pending: Vec<Value> = all
            .iter()
            .filter(|r| r["decision"] == "pending")
            .cloned()
            .collect();
        assert_eq!(ids(&env.rows_by(batch, "unresolved", 500)), ids(&pending));
    }
    let lines = |env: &mut Env, batch: &Value, filter: &str| -> Vec<u64> {
        let rows = env.rows_by(batch, filter, 500);
        rows.iter().map(|r| r["line"].as_u64().unwrap()).collect()
    };
    let groceries = month.line(CHECKING, |c| {
        *c == Case::Duplicate {
            recorded: "groceries",
        }
    });
    assert!(lines(&mut env, &checking, "duplicates").contains(&u64::from(groceries)));
    let saved = month.line(CHECKING, |c| matches!(c, Case::Transfer { .. }));
    assert_eq!(lines(&mut env, &checking, "transfers"), [u64::from(saved)]);
    // The savings file closes with its totals and a text: neither is an error nor waits.
    let closing: Vec<u32> = month
        .expected(SAVINGS)
        .iter()
        .filter(|r| r.is_skipped)
        .map(|r| r.row)
        .collect();
    assert_eq!(closing.len(), 2);
    let rows = env.rows(&savings);
    for line in &closing {
        assert_eq!(decision(at(&rows, *line)), json!(["skip", null]));
    }
    assert_eq!(lines(&mut env, &savings, "errors"), [0; 0]);
    // A bad date and another table's row are errors, and wait.
    assert_eq!(lines(&mut env, &tables, "errors"), [3, 6]);
    let rows = env.rows(&tables);
    assert_eq!(at(&rows, 6)["issues"][0]["code"], "other_table");
    assert_eq!(at(&rows, 6)["decision"], "pending");
}

/// The bank puts the balance it brings above the titles, with a date and an amount (DEC-543).
#[test]
fn c08_a_line_set_aside_is_not_matched_even_with_a_date_and_an_amount() {
    let mut env = Env::new("c08-aside");
    env.spend("checking", "2026-10-31", "Saldo anterior", 5_000);
    let csv = "31/10/2026;SALDO ANTERIOR;-5.000\n\
               Fecha;Detalle;Monto\n\
               01/11/2026;SALDO ANTERIOR;-5.000\n";
    let mut mapping = mapping_of("Fecha;Detalle;Monto\n");
    mapping["headerRow"] = json!(2);
    let batch = env.stage("nov.csv", "checking", csv.as_bytes(), mapping);
    let rows = env.rows(&batch);
    let shown: Vec<Value> = rows
        .iter()
        .map(|r| json!([r["line"], r["date"], r["decision"], r["seenBefore"]]))
        .collect();
    // It takes no match from the movement below.
    assert_eq!(
        json!(shown),
        json!([
            [1, "2026-10-31", "skip", null],
            [3, "2026-11-01", "merge", null],
        ])
    );
}

#[test]
fn c09_what_commit_would_do_follows_the_rows() {
    let mut env = Env::new("c09");
    for (date, amount) in [("2026-08-03", 3_100), ("2026-09-03", 3_200)] {
        env.spend("checking", date, "PANADERIA IMAGINARIA", amount);
    }
    env.spend("checking", "2026-11-10", "Cafe imaginario", 5_000);
    env.category_rule("farmacia");
    let resolved = "Fecha;Detalle;Monto\n\
                    08/11/2026;PANADERIA IMAGINARIA;-4.000\n\
                    09/11/2026;FARMACIA;-6.000\n\
                    10/11/2026;CAFE IMAGINARIO;-5.000\n\
                    Total;;-15.000\n";
    let figures = |b: &Value| {
        json!([
            b["canCommit"],
            b["transactionCount"],
            b["suggestedCount"],
            b["counts"]["unresolved"],
            b["counts"]["all"]
        ])
    };
    // A suggestion counts as resolved, and the closing line doesn't hold it up.
    let batch = env.stage_csv("nov.csv", "checking", resolved);
    assert_eq!(figures(&batch), json!([true, 3, 1, 0, 4]));
    let more = resolved.replace("Total;;", "11/11/2026;KIOSCO;-7.000\nTotal;;");
    let batch = env.stage_csv("mas.csv", "savings", &more);
    // On another account the coffee is new, and it has no category either.
    assert_eq!(figures(&batch), json!([false, 2, 1, 2, 5]));
}

#[test]
fn c09_a_purchase_on_a_card_without_days_waits_for_its_first_month() {
    let mut env = Env::new("c09-month");
    env.account("plain", json!({ "kind": "credit_card" }));
    env.category_rule("tienda");
    let csv = "Fecha;Detalle;Monto;Cuota\n07/11/2026;TIENDA FICTICIA;-30.000;1/3\n";
    let mut shown = |account: &str| {
        let batch = env.stage_csv(&format!("{account}.csv"), account, csv);
        let row = env.rows(&batch)[0].clone();
        let waits = row["needsFirstDueMonth"].clone();
        json!([decision(&row), waits, batch["canCommit"]])
    };
    let expected = json!([["pending", "first_due_missing"], true, false]);
    assert_eq!(shown("plain"), expected);
    let expected = json!([["installment_purchase", null], false, true]);
    assert_eq!(shown("card"), expected);
}

#[test]
fn c10_the_closing_balance_is_compared_with_this_import_counted() {
    let mut env = Env::new("c10");
    let opening = json!({ "amount": clp(100_000), "date": "2026-10-01" });
    env.account(
        "main",
        json!({ "kind": "checking", "openingBalance": opening }),
    );
    env.category_rule("farmacia");
    // After the period: it doesn't count.
    env.spend("main", "2026-11-09", "Panaderia", 40);
    let csv = "Fecha;Detalle;Monto;Saldo\n\
               01/11/2026;FARMACIA UNO;-990;99.010\n\
               03/11/2026;FARMACIA DOS;-1.500;97.510\n";
    let batch = env.stage_csv("nov.csv", "main", csv);
    let closing = |batch: &Value| {
        let c = &batch["closing"];
        json!([
            c["date"],
            c["file"]["minor"],
            c["app"]["minor"],
            c["agrees"]
        ])
    };
    assert_eq!(
        closing(&batch),
        json!(["2026-11-03", "97510", "97510", true])
    );
    // Something recorded that the bank doesn't have.
    env.spend("main", "2026-11-02", "Panaderia", 300);
    let batch = env.get(&batch);
    assert_eq!(
        closing(&batch),
        json!(["2026-11-03", "97510", "97210", false])
    );
    assert_eq!(batch["canCommit"], true);
    // A file with no balance.
    let without = env.stage_csv("sin.csv", "main", SMALL);
    assert_eq!(without["closing"], Value::Null);
}

/// The card owes the whole purchase from the first day.
#[test]
fn c10_a_purchase_in_cuotas_counts_whole_in_the_closing_balance() {
    let mut env = Env::new("c10-cuotas");
    env.category_rule("tienda");
    let csv = "Fecha;Detalle;Monto;Cuota;Saldo\n\
               07/11/2026;TIENDA FICTICIA;-30.000;1/3;-90.000\n";
    let batch = env.stage_csv("nov.csv", "card", csv);
    assert_eq!(env.rows(&batch)[0]["decision"], "installment_purchase");
    let closing = &batch["closing"];
    let shown = json!([closing["app"]["minor"], closing["agrees"]]);
    assert_eq!(shown, json!(["-90000", true]));
}

#[test]
fn c11_the_review_warns_of_a_month_that_came_from_a_workbook() {
    let mut env = Env::new("c11-workbook");
    let first = env.stage_csv("nov.csv", "checking", SMALL);
    assert_eq!(first["warnings"], json!([]));
    env.sql(
        "INSERT INTO import_profile (id,name,format,parser_kind,scope,hlc,hlc_device)
             VALUES ('planilla','Planilla','xlsx','workbook','device',1,'a');
         INSERT INTO import_batch (id,profile_id,file_name,file_sha256,extractor,status,created_at,
             committed_at,hlc,hlc_device)
             VALUES ('casa','planilla','casa.xlsx','00','builtin','committed',
                 '2026-11-20T10:00:00Z','2026-11-20T10:00:00Z',0,'');
         INSERT INTO import_batch_local (batch_id, workbook_year) VALUES ('casa', 2026);
         INSERT INTO import_month (batch_id,period,is_included)
             VALUES ('casa','2026-10',1), ('casa','2026-11',1), ('casa','2026-12',0);",
    );
    let warnings = array(&env.get(&first)["warnings"]);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["code"], "workbook_months");
    assert_eq!(warnings[0]["months"], json!(["2026-11"]));
    env.sql("UPDATE import_batch SET status = 'reverted' WHERE id = 'casa'");
    assert_eq!(env.get(&first)["warnings"], json!([]));
    env.sql("UPDATE import_batch SET status = 'committed' WHERE id = 'casa'");
    // The user left December out of the workbook.
    let december = "Fecha;Detalle;Monto\n01/12/2026;KIOSCO;-990\n";
    let batch = env.stage_csv("dic.csv", "checking", december);
    assert_eq!(batch["warnings"], json!([]));
}

#[test]
fn c11_the_review_warns_of_new_rows_from_before_the_opening_balance() {
    let mut env = Env::new("c11-opening");
    let opening = json!({ "amount": clp(100_000), "date": "2026-11-05" });
    let main = env.account(
        "main",
        json!({ "kind": "checking", "openingBalance": opening }),
    );
    env.category_rule("farmacia");
    let joined = env.spend("main", "2026-11-02", "Cafe imaginario", 5_000);
    let csv = "Fecha;Detalle;Monto\n\
               02/11/2026;CAFE IMAGINARIO;-5.000\n\
               03/11/2026;FARMACIA UNO;-990\n\
               05/11/2026;FARMACIA DOS;-1.500\n";
    let batch = env.stage_csv("nov.csv", "main", csv);
    let rows = env.rows(&batch);
    assert_eq!(at(&rows, 2)["matchedEntryId"], json!(joined));
    // The one that joins a recorded transaction creates none.
    assert_eq!(
        batch["warnings"],
        json!([{ "code": "before_opening_balance", "rowCount": 1, "rowIds": [at(&rows, 3)["id"]],
                 "accountIds": [main], "months": [], "date": "2026-11-05" }])
    );
    assert_eq!(batch["canCommit"], true);
}

#[test]
fn c11_an_account_archived_meanwhile_holds_up_commit_until_it_is_back() {
    let mut env = Env::new("c11-archived");
    env.category_rule("farmacia");
    let csv = "Fecha;Detalle;Monto\n01/11/2026;FARMACIA;-990\n";
    let batch = env.stage_csv("nov.csv", "savings", csv);
    assert_eq!(batch["canCommit"], true);
    let account = json!({ "id": env.accounts["savings"] });
    env.ok("account_archive", account.clone());
    let archived = env.get(&batch);
    assert_eq!(archived["canCommit"], false);
    let warnings = array(&archived["warnings"]);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["code"], "account_archived");
    assert_eq!(warnings[0]["accountIds"], json!([account["id"]]));
    env.ok("account_unarchive", account);
    assert_eq!(env.get(&batch), batch);
}

#[test]
fn c12_every_import_is_listed_newest_first() {
    let mut env = Env::new("c12");
    assert_eq!(env.list(), [json!(null); 0]);
    let csv = "Fecha;Detalle;Monto;Saldo\n01/11/2026;KIOSCO;-990;99.010\n";
    let old = env.stage_csv("vieja.csv", "checking", csv);
    env.commit(&old, &BTreeMap::new());
    let new = env.stage_csv("nueva.csv", "savings", csv);
    let undone = env.stage_csv("deshecha.csv", "savings", csv);
    let day = |batch: &Value, day: &str, status: &str| {
        env.sql(&format!(
            "UPDATE import_batch SET created_at = '{day}T10:00:00Z', status = '{status}'
             WHERE id = {}",
            batch["id"].to_string().replace('"', "'")
        ));
    };
    day(&old, "2026-11-01", "committed");
    day(&undone, "2026-11-02", "reverted");
    day(&new, "2026-11-03", "staged");
    assert_eq!(new["closing"]["file"]["minor"], "99010");
    let shown: Vec<Value> = env
        .list()
        .iter()
        .map(|b| json!([b["fileName"], b["status"], b["closing"], b["warnings"]]))
        .collect();
    assert_eq!(
        json!(shown),
        json!([
            ["nueva.csv", "staged", null, []],
            ["deshecha.csv", "reverted", null, []],
            ["vieja.csv", "committed", null, []],
        ])
    );
}

// ───────────────────────────── preparing again ─────────────────────────────

#[test]
fn c13_another_account_prepares_the_stored_rows_again_without_the_choices() {
    let mut env = Env::new("c13");
    env.category_rule("cafe");
    let coffee = env.spend("checking", "2026-11-10", "Cafe imaginario", 5_000);
    let csv = "Fecha;Detalle;Monto\n\
               10/11/2026;CAFE IMAGINARIO;-5.000\n\
               11/11/2026;KIOSCO;-700\n\
               Total;;-5.700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(at(&env.rows(&batch), 2)["matchedEntryId"], json!(coffee));
    // What PR 2's commands will leave: the user omitted a row and wrote a note.
    let id = text(&batch["id"]);
    env.sql(&format!(
        "UPDATE import_row SET decision = 'skip', pending_reason = NULL, decided_by = 'user',
             memo = 'nota' WHERE batch_id = '{id}' AND row_no = 3;
         UPDATE import_batch_local SET has_choices = 1 WHERE batch_id = '{id}';"
    ));
    assert_eq!(env.get(&batch)["hasChoices"], true);
    // From the stored rows: the file is gone.
    std::fs::remove_file(env.dir.join("nov.csv")).unwrap();

    let savings = env.accounts["savings"].clone();
    let input = json!({ "batchId": id, "accountId": savings });
    let moved = env.ok("import_account_set", json!({ "input": input }));
    assert_eq!(
        json!([moved["id"], moved["accountId"], moved["hasChoices"]]),
        json!([id, savings, false])
    );
    assert_eq!(env.get(&batch), moved);
    let rows = env.rows(&batch);
    let shown: Vec<Value> = rows
        .iter()
        .map(|r| json!([r["line"], r["decision"], r["matchedEntryId"], r["memo"]]))
        .collect();
    assert_eq!(
        json!(shown),
        json!([
            [2, "create", null, ""],
            [3, "pending", null, ""],
            [4, "skip", null, ""],
        ])
    );
    // The coffee is on the other account, so nothing is left to join.
    assert_eq!(at(&rows, 2)["candidates"], json!([]));
}

/// N-544: the stored amounts are in the first account's currency.
#[test]
fn c13_an_account_in_another_currency_is_refused_and_the_review_stays() {
    let mut env = Env::new("c13-currency");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    let dollars = json!({ "name": "Dólares", "kind": "checking", "currency": "USD" });
    let dollars = env.ok("account_create", json!({ "input": dollars }))["id"].clone();
    let input = json!({ "batchId": batch["id"], "accountId": dollars });
    let error = env.refused("import_account_set", json!({ "input": input }));
    assert_eq!(field_of(&error), ["accountId"]);
    assert_eq!(env.get(&batch), batch);
}

#[test]
fn c14_the_same_file_read_again_takes_the_place_of_its_review() {
    let mut env = Env::new("c14");
    let old = env.stage_csv("nov.csv", "checking", SMALL);
    let mut mapping = mapping_of(SMALL);
    mapping["amount"]["charges"] = json!("positive");
    let again = |env: &Env, content: &str, name: &str| {
        let path = env.write(name, content.as_bytes());
        json!({ "input": { "path": path, "accountId": env.accounts["savings"],
            "profile": { "type": "saved", "id": old["profileId"], "mapping": mapping },
            "replacesBatchId": old["id"] } })
    };
    // Another file: the review stays.
    let other = again(&env, &SMALL.replace("990", "991"), "otro.csv");
    let error = env.refused("import_stage", other);
    assert_eq!(error.code, ErrorCode::Validation);
    assert_eq!(field_of(&error), ["replacesBatchId"]);
    assert_eq!(env.get(&old), old);

    let same = again(&env, SMALL, "nov.csv");
    // Cancelled: the old one is still there.
    let control = env.app.import_control();
    let stop = control.clone();
    control.on_progress(move |p| {
        if p.is_some_and(|p| json!(p.step) == "preparing") {
            stop.cancel();
        }
    });
    let error = env.refused("import_stage", same.clone());
    assert_eq!(error.code, ErrorCode::ImportCancelled);
    control.on_progress(|_| ());
    let new = env.ok("import_stage", same);
    assert_ne!(new["id"], old["id"]);
    let listed: Vec<Value> = env.list().iter().map(|b| b["id"].clone()).collect();
    assert_eq!(listed, [new["id"].clone()]);
    let gone = env.refused("import_get", json!({ "id": old["id"] }));
    assert_eq!(gone.code, ErrorCode::NotFound);
    // Read with the changed columns, and the same format.
    assert_eq!(new["profileId"], old["profileId"]);
    assert_eq!(env.rows(&new)[0]["amount"]["minor"], "990");
}

/// The part of criterion 15 that doesn't wait for Q-m5-staging-4.
#[test]
fn c15_discarding_a_review_frees_the_rows_that_pointed_at_it() {
    let mut env = Env::new("c15");
    let month = Month::new(&mut env);
    let savings = month.stage(&mut env, SAVINGS);
    let alone = env.rows(&savings);
    let ledger = env.ledger();
    let checking = month.stage(&mut env, CHECKING);
    let line = month.line(SAVINGS, |c| matches!(c, Case::Transfer { .. }));
    let row = at(&env.rows(&savings), line).clone();
    assert_eq!(decision(&row), json!(["transfer", null]));

    env.ok("import_discard", json!({ "id": checking["id"] }));
    assert_eq!(env.rows(&savings), alone);
    let gone = env.refused("import_get", json!({ "id": checking["id"] }));
    assert_eq!(gone.code, ErrorCode::NotFound);
    let again = env.refused("import_discard", json!({ "id": checking["id"] }));
    assert_eq!(again.code, ErrorCode::NotFound);
    assert_eq!(env.ledger(), ledger);
    // Both formats stay.
    let formats = env.ok("import_profile_list", json!({}));
    assert_eq!(array(&formats).len(), 2);
}

// ───────────────────────────── edges ─────────────────────────────

#[test]
fn c16_a_cancelled_or_failed_preparation_leaves_nothing() {
    let mut env = Env::new("c16");
    let control = env.app.import_control();
    let args = json!({ "input": env.stage_input("nov.csv", "checking", SMALL.as_bytes(),
                                                mapping_of(SMALL)) });
    for step in ["reading", "matching", "preparing"] {
        let reached = Arc::new(Mutex::new(false));
        let (stop, seen) = (control.clone(), Arc::clone(&reached));
        control.on_progress(move |p| {
            if p.is_some_and(|p| json!(p.step) == step && p.cancellable) {
                *seen.lock().unwrap() = stop.cancel();
            }
        });
        let error = env.refused("import_stage", args.clone());
        assert_eq!(error.code, ErrorCode::ImportCancelled, "{step}");
        assert!(*reached.lock().unwrap(), "{step} was never reached");
        assert!(control.progress().is_none());
    }
    // Accepted at the last row, when everything is already written.
    let stop = control.clone();
    control.on_progress(move |p| {
        if p.is_some_and(|p| json!(p.step) == "preparing" && p.done == 2) {
            assert!(stop.cancel());
        }
    });
    let error = env.refused("import_stage", args.clone());
    assert_eq!(error.code, ErrorCode::ImportCancelled);
    control.on_progress(|_| ());

    // Only the database can fail while writing: with room for one row, the second doesn't fit.
    env.sql("CREATE UNIQUE INDEX stop ON import_row(currency_code)");
    let error = env.refused("import_stage", args.clone());
    assert_eq!(error.code, ErrorCode::Internal);
    env.sql("DROP INDEX stop");

    // Once it is being saved, a cancel answers no and the review stays.
    let answers = Arc::new(Mutex::new(Vec::new()));
    let (stop, heard) = (control.clone(), Arc::clone(&answers));
    control.on_progress(move |p| {
        if p.is_some_and(|p| !p.cancellable) {
            heard.lock().unwrap().push(stop.cancel());
        }
    });
    let batch = env.ok("import_stage", args);
    let answers = answers.lock().unwrap().clone();
    assert!(!answers.is_empty() && !answers.contains(&true));
    assert_eq!(env.rows(&batch).len(), 3);
}

#[test]
fn c17_a_row_that_cannot_be_read_waits_with_its_cell_and_matches_nothing() {
    let mut env = Env::new("c17");
    env.category_rule("cafe");
    let coffee = env.spend("checking", "2026-11-10", "Cafe imaginario", 5_000);
    let csv = "Fecha;Detalle;Monto\n\
               10-nov-2026;CAFE IMAGINARIO;-5.000\n\
               10/11/2026;CAFE IMAGINARIO;cinco mil\n\
               10/11/2026;CAFE IMAGINARIO;-5.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let rows = env.rows(&batch);
    let shown: Vec<Value> = [2, 3]
        .map(|line| {
            let r = at(&rows, line);
            let issue = &r["issues"][0];
            json!([
                r["decision"],
                r["date"],
                r["amount"]["minor"],
                r["candidates"],
                issue["code"],
                issue["field"],
                issue["cell"],
                issue["isCorrected"]
            ])
        })
        .into();
    assert_eq!(
        json!(shown),
        json!([
            [
                "pending",
                null,
                "-5000",
                [],
                "date_unreadable",
                "date",
                "10-nov-2026",
                false
            ],
            [
                "pending",
                "2026-11-10",
                null,
                [],
                "amount_unreadable",
                "amount",
                "cinco mil",
                false
            ],
        ])
    );
    // They took nothing from the one that can be read.
    assert_eq!(at(&rows, 4)["matchedEntryId"], json!(coffee));
    assert_eq!(batch["canCommit"], false);
    assert_eq!(batch["counts"]["errors"], 2);
}

#[test]
fn c18_a_long_text_is_cut_to_what_a_transaction_holds() {
    let mut env = Env::new("c18");
    let (fits, long) = ("ñ".repeat(500), "ñ".repeat(501));
    let csv = format!("Fecha;Detalle;Monto\n01/11/2026;{fits};-990\n02/11/2026;{long};-991\n");
    let batch = env.stage_csv("nov.csv", "checking", &csv);
    for row in env.rows(&batch) {
        assert_eq!(row["description"], json!(fits));
        assert_eq!(row["fileDescription"], json!(fits));
    }
    // No other column keeps the whole of it.
    let stored = |text: &str| {
        let bytes = format!("{:?}", text.as_bytes());
        let bytes = bytes.trim_matches(['[', ']']).to_owned();
        env.contents().iter().any(|row| row.contains(&bytes))
    };
    assert!(stored(&fits));
    assert!(!stored(&long));
}

#[test]
fn c19_what_cannot_be_staged_is_refused_on_its_field() {
    let mut env = Env::new("c19");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let old = json!({ "input": { "name": "Banco", "scope": "device", "path": path,
                                 "mapping": mapping_of(SMALL) } });
    let format = env.ok("import_profile_save", old)["id"].clone();
    let archived = env.account("old", json!({ "kind": "checking" }));
    env.ok("account_archive", json!({ "id": archived }));
    // What friends owe is no account of a bank's.
    let owed = env.account("owed", json!({ "kind": "checking" }));
    env.sql(&format!(
        "UPDATE account SET system_role = 'receivable' WHERE id = '{owed}'"
    ));
    let good = json!({ "path": path, "accountId": env.accounts["checking"],
                       "profile": { "type": "saved", "id": format } });
    let with = |pointer: &str, value: Value| {
        let mut input = good.clone();
        *input.pointer_mut(pointer).unwrap() = value;
        input
    };
    let missing = env.dir.join("no-hay.csv").to_str().unwrap().to_owned();
    let other = env.write("otro.csv", b"Dia;Glosa;Valor\n01/11/2026;KIOSCO;-990\n");
    let mut new = json!({ "type": "new", "name": "banco", "scope": "device",
                          "mapping": mapping_of(SMALL) });
    let taken = with("/profile", new.clone());
    new["name"] = json!("Otro");
    new["mapping"]["descriptionColumn"] = json!(0);
    let unknown = json!({ "type": "saved", "id": NOBODY });
    let mut gone = good.clone();
    gone["replacesBatchId"] = json!(NOBODY);
    for (input, field, reason) in [
        (
            with("/accountId", json!(NOBODY)),
            "accountId",
            "field.notFound",
        ),
        (
            with("/accountId", json!(archived)),
            "accountId",
            "field.archived",
        ),
        (
            with("/accountId", json!(owed)),
            "accountId",
            "field.notAllowed",
        ),
        (with("/path", json!(missing)), "file", "import.cannotOpen"),
        (with("/path", json!(other)), "profile", "field.invalid"),
        (with("/profile", unknown), "profile", "field.notFound"),
        (gone, "replacesBatchId", "field.notFound"),
        (taken, "name", "field.duplicate"),
        (
            with("/profile", new),
            "mapping.descriptionColumn",
            "field.duplicate",
        ),
    ] {
        let error = env.refused("import_stage", json!({ "input": input }));
        let fields = BTreeMap::from([(field.to_owned(), format!("errors.{reason}"))]);
        assert_eq!(json!(error.fields), json!(fields), "{error:?}");
    }
    // The same call with nothing wrong.
    env.ok("import_stage", json!({ "input": good }));
}

// ───────────────────────────── abuse ─────────────────────────────

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn c32_neither_a_log_nor_an_error_says_what_the_file_holds() {
    let mut env = Env::new("c32");
    let log = Sink::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               01/11/2026;Secreto Uno;-7.654.321;Rubro Oculto\n\
               99/99/2026;Secreto Dos;-8.765.432;\n";
    let mut errors = Vec::new();
    tracing::subscriber::with_default(subscriber, || {
        let batch = env.stage_csv("reservado.csv", "checking", csv);
        env.get(&batch);
        env.list();
        let row = env.rows(&batch)[1]["id"].clone();
        let selection = json!({ "type": "ids", "ids": [row] });
        let good = json!({ "date": "2026-11-01", "memo": "Nota Oculta", "direction": "credit" });
        let bad = [
            json!({ "date": "99/99/2026" }),
            json!({ "amount": "7.654.321x" }),
            json!({ "installment": "Oculto" }),
            json!({ "memo": "Oculto".repeat(400) }),
            json!({ "firstDueMonth": "Oculto" }),
            json!({ "cashPrice": "7.654.321x" }),
            json!({ "categoryId": "Oculto" }),
            json!({ "choice": { "type": "merge", "entryId": "Oculto" } }),
        ];
        let update = |patch: &Value| json!({ "input": { "batchId": batch["id"], "rows": selection, "patch": patch } });
        for patch in &bad {
            errors.push(env.refused("import_rows_update", update(patch)));
        }
        env.ok("import_rows_update", update(&good));
        let split = json!({ "mode": "percent", "parts": [
            { "newParticipantName": "Persona Oculta", "value": "7654321" }] });
        let share = json!({ "batchId": batch["id"], "rows": selection, "split": split });
        errors.push(env.refused("import_rows_share", json!({ "input": share })));
        env.ok("import_unknown_categories", json!({ "id": batch["id"] }));
        for name in ["Rubro Oculto", "Otro Oculto"] {
            let target = json!({ "type": "category", "categoryId": food() });
            let input = json!({ "batchId": batch["id"], "name": name, "appliesTo": "both",
                                "target": target });
            let answer = env.call("import_category_resolve", json!({ "input": input }));
            errors.extend(answer.err());
        }
        let input = json!({ "batchId": batch["id"], "accountId": env.accounts["savings"] });
        env.ok("import_account_set", json!({ "input": input }));
        // Refused, failed and cancelled.
        let input = env.stage_input("reservado.csv", "savings", csv.as_bytes(), mapping_of(csv));
        let stage = |env: &mut Env, input: &Value| {
            env.call("import_stage", json!({ "input": input }))
                .unwrap_err()
        };
        errors.push(stage(&mut env, &input)); // the format's name is taken
        let mut other = input.clone();
        other["profile"]["name"] = json!("Otro Secreto");
        // Room for one row more, and the file has several.
        env.sql(&format!(
            "CREATE UNIQUE INDEX stop ON import_row(currency_code) WHERE batch_id <> '{}'",
            text(&batch["id"])
        ));
        errors.push(stage(&mut env, &other));
        env.sql("DROP INDEX stop");
        let control = env.app.import_control();
        let stop = control.clone();
        control.on_progress(move |p| {
            if p.is_some() {
                stop.cancel();
            }
        });
        errors.push(stage(&mut env, &other));
        control.on_progress(|_| ());
        env.ok("import_discard", json!({ "id": batch["id"] }));
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    for command in [
        "import_stage",
        "import_get",
        "import_list",
        "import_rows",
        "import_account_set",
        "import_discard",
        "import_rows_update",
        "import_rows_share",
        "import_unknown_categories",
        "import_category_resolve",
    ] {
        assert!(log.contains(command), "{command} logged nothing");
    }
    let said = format!("{log}{errors:?}{}", json!(errors)).to_lowercase();
    let folder = env.dir.to_str().unwrap().to_lowercase();
    for word in [
        folder.as_str(),
        "reservado",
        ".csv",
        "secreto",
        "rubro",
        "oculto",
        "oculta",
        "7.654.321",
        "7654321",
        "8.765.432",
        "8765432",
        "99/99/2026",
        "01/11/2026",
        "2026-11-01",
    ] {
        assert!(!said.contains(word), "{word}");
    }
}

#[test]
fn c33_only_the_format_enters_the_change_log() {
    let mut env = Env::new("c33");
    let month = Month::new(&mut env);
    let before = env.logged(0).len();
    let checking = month.stage(&mut env, CHECKING);
    // The other side of its transfer changes the first review's row too.
    month.stage(&mut env, SAVINGS);
    let private = "import_profile|upsert|private";
    assert_eq!(env.logged(before), [private, private]);

    let mut input = env.stage_input("hogar.csv", "savings", SMALL.as_bytes(), mapping_of(SMALL));
    input["profile"]["scope"] = json!("household");
    env.ok("import_stage", json!({ "input": input }));
    let shared = "import_profile|upsert|household";
    assert_eq!(env.logged(before), [private, private, shared]);
    let ledger = env.ledger();
    let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
    for patch in [
        json!({ "categoryId": food(), "memo": "x" }),
        json!({ "direction": "credit" }),
        json!({ "choice": { "type": "skip" } }),
    ] {
        let input = json!({ "batchId": checking["id"], "rows": every, "patch": patch });
        env.ok("import_rows_update", json!({ "input": input }));
    }
    assert_eq!(env.logged(before).len(), 3);
    assert_eq!(env.ledger(), ledger);

    let input = json!({ "batchId": checking["id"], "accountId": env.accounts["savings"] });
    env.ok("import_account_set", json!({ "input": input }));
    env.ok("import_discard", json!({ "id": checking["id"] }));
    assert_eq!(env.logged(before).len(), 3);
}

// ───────────────────────────── what the teardown found ─────────────────────────────

/// F1: it never blocks (DEC-503), and staging leaves a review that opens.
#[test]
fn c10_a_balance_too_large_to_work_out_is_left_out() {
    let mut env = Env::new("c10-huge");
    env.category_rule("farmacia");
    let csv = "Fecha;Detalle;Monto;Saldo\n\
               01/11/2026;FARMACIA UNO;-9.000.000.000.000.000.000;0\n\
               03/11/2026;FARMACIA DOS;-9.000.000.000.000.000.000;0\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(batch["closing"], Value::Null);
    assert_eq!(env.get(&batch), batch);
}

/// F3, F12: what was recorded counts once, also when it was recorded after the period's last day.
#[test]
fn c10_each_line_counts_once_whatever_it_becomes() {
    let mut env = Env::new("c10-each");
    let opening = json!({ "amount": clp(100_000), "date": "2026-10-01" });
    let main = json!({ "kind": "checking", "openingBalance": opening });
    env.account("main", main);
    env.spend("main", "2026-11-01", "Farmacia uno", 990);
    env.spend("main", "2026-11-03", "Farmacia dos", 300);
    env.spend("main", "2026-11-04", "Farmacia tres", 1_500);
    // One that was deleted counts nowhere.
    let deleted = env.spend("main", "2026-11-02", "Borrada", 5_000);
    env.ok("tx_delete", json!({ "id": deleted }));
    let savings = "Fecha;Detalle;Monto\n02/11/2026;TRASPASO DESDE CUENTA;2.000\n";
    env.stage_csv("ahorro.csv", "savings", savings);
    let csv = "Fecha;Detalle;Monto;Saldo\n\
               01/11/2026;FARMACIA UNO;-990;99.010\n\
               02/11/2026;TRASPASO A AHORRO;-2.000;97.010\n\
               03/11/2026;FARMACIA DOS;-300;96.710\n\
               03/11/2026;FARMACIA TRES;-1.500;95.210\n\
               03/11/2026;KIOSCO;-700;94.510\n";
    let batch = env.stage_csv("nov.csv", "main", csv);
    let rows = env.rows(&batch);
    let decided: Vec<&Value> = rows.iter().map(|r| &r["decision"]).collect();
    let expected = ["merge", "transfer", "merge", "merge", "pending"];
    assert_eq!(json!(decided), json!(expected));
    // A line that waits isn't counted yet.
    assert_eq!(batch["closing"]["app"]["minor"], "95210");
    env.sql(&format!(
        "UPDATE import_row SET category_id = '{}', category_source = 'user' WHERE row_no = 6",
        food()
    ));
    let closing = env.get(&batch)["closing"].clone();
    let shown = json!([closing["app"]["minor"], closing["agrees"]]);
    assert_eq!(shown, json!(["94510", true]));
}

/// F4: a file that writes charges without a sign writes what is owed the same way.
#[test]
fn c10_a_debt_written_without_a_sign_is_a_debt() {
    let mut env = Env::new("c10-owed");
    env.category_rule("farmacia");
    let csv = "Fecha;Detalle;Monto;Saldo\n\
               01/11/2026;FARMACIA UNO;990;990\n\
               03/11/2026;FARMACIA DOS;1.500;2.490\n";
    let mut mapping = mapping_of(csv);
    mapping["amount"]["charges"] = json!("positive");
    let batch = env.stage("nov.csv", "card", csv.as_bytes(), mapping);
    let closing = &batch["closing"];
    let shown = json!([
        closing["file"]["minor"],
        closing["app"]["minor"],
        closing["agrees"]
    ]);
    assert_eq!(shown, json!(["-2490", "-2490", true]));
}

/// F38, F39, F48: the file's own sums say whether its balance is money held or owed.
#[test]
fn c10_the_files_sums_say_what_its_balance_is() {
    let mut env = Env::new("c10-sums");
    env.category_rule("farmacia");
    for (name, account, lines, total, closing) in [
        (
            "held",
            "savings",
            "01/11/2026;FARMACIA UNO;990;99.010\n03/11/2026;FARMACIA DOS;1.500;97.510",
            "97.510",
            "97510",
        ),
        (
            "held, same amounts",
            "savings",
            "01/11/2026;FARMACIA UNO;1.000;99.000\n02/11/2026;FARMACIA DOS;1.000;98.000",
            "98.000",
            "98000",
        ),
        (
            "held, one day",
            "savings",
            "02/11/2026;FARMACIA UNO;990;99.010\n02/11/2026;FARMACIA DOS;1.500;97.510",
            "97.510",
            "97510",
        ),
        (
            "held, newest first",
            "savings",
            "03/11/2026;FARMACIA DOS;1.500;97.510\n01/11/2026;FARMACIA UNO;990;99.010",
            "97.510",
            "97510",
        ),
        (
            "owed, one day",
            "card",
            "02/11/2026;FARMACIA UNO;990;990\n02/11/2026;FARMACIA DOS;1.500;2.490",
            "2.490",
            "-2490",
        ),
        (
            "owed, newest first",
            "card",
            "02/11/2026;FARMACIA DOS;1.500;2.490\n02/11/2026;FARMACIA UNO;990;990",
            "2.490",
            "-2490",
        ),
        (
            "owed, one line",
            "card",
            "02/11/2026;FARMACIA UNO;990;990",
            "990",
            "-990",
        ),
    ] {
        let csv = format!("Fecha;Detalle;Monto;Saldo\n{lines}\n;TOTAL;1;{total}\n");
        let mut mapping = mapping_of(&csv);
        mapping["amount"]["charges"] = json!("positive");
        let file = format!("{name}.csv");
        let preview = json!({ "path": env.write(&file, csv.as_bytes()), "mapping": mapping });
        let preview = env.ok("import_preview", json!({ "input": preview }));
        // The total is no movement, before and after.
        assert_eq!(
            array(&preview["rows"]).last().unwrap()["isSkipped"],
            true,
            "{name}"
        );
        let batch = env.stage(&file, account, csv.as_bytes(), mapping);
        assert_eq!(batch["counts"]["unresolved"], 0, "{name}");
        assert_eq!(batch["closing"]["file"]["minor"], closing, "{name}");
        env.ok("import_discard", json!({ "id": batch["id"] }));
    }
}

/// F40: nor does another account's balance, or one that is too large only on the way.
#[test]
fn c10_a_ledger_too_large_to_add_up_does_not_break_a_review() {
    let mut env = Env::new("c10-ledger");
    env.category_rule("farmacia");
    env.account("back", json!({ "kind": "checking" }));
    for (account, date, name) in [
        ("back", "2026-11-01", "abajo"),
        ("back", "2026-11-02", "seis"),
        ("back", "2026-11-03", "arriba"),
        ("card", "2026-11-10", "uno"),
        ("card", "2026-11-01", "dos"),
        ("card", "2026-11-02", "tres"),
        ("savings", "2026-11-01", "cuatro"),
        ("savings", "2026-11-02", "cinco"),
    ] {
        env.spend(account, date, name, 2);
    }
    env.sql(
        "UPDATE posting SET amount_minor = CASE WHEN amount_minor < 0 THEN -9223372036854775807
             ELSE 9223372036854775807 END
         WHERE entry_id IN (SELECT id FROM journal_entry WHERE description IN ('dos', 'cuatro', 'abajo'));
         UPDATE posting SET amount_minor = CASE WHEN amount_minor < 0 THEN 9223372036854775807
             ELSE -9223372036854775807 END
         WHERE entry_id IN (SELECT id FROM journal_entry WHERE description = 'arriba')",
    );
    let csv = "Fecha;Detalle;Monto;Saldo\n05/11/2026;FARMACIA;-990;-990\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(batch["closing"]["agrees"], true);
    let batch = env.stage_csv("dic.csv", "savings", csv);
    assert_eq!(batch["closing"], Value::Null);
    let batch = env.stage_csv("ene.csv", "back", csv);
    assert_eq!(batch["closing"]["app"]["minor"], "-992");
}

/// F2: the rows are in the currency the account had.
#[test]
fn c13_an_account_keeps_its_currency_while_it_has_a_review() {
    let mut env = Env::new("c13-locked");
    let batch = env.stage_csv("nov.csv", "savings", SMALL);
    let savings = env.accounts["savings"].clone();
    let dollars = json!({ "id": savings,
        "input": { "name": "savings", "kind": "savings", "currency": "USD" } });
    let error = env.refused("account_update", dollars.clone());
    assert_eq!(error.code, ErrorCode::CurrencyMismatch);
    // One without a review is free.
    let mut other = dollars.clone();
    other["id"] = json!(env.accounts["checking"]);
    other["input"]["name"] = json!("checking");
    env.ok("account_update", other);
    assert_eq!(field_of(&error), ["currency"]);
    env.ok("import_discard", json!({ "id": batch["id"] }));
    env.ok("account_update", dollars);
}

/// Criterion 37 of the review page: the account has no transactions, so the reason is the review.
#[test]
fn an_account_under_review_says_so() {
    let mut env = Env::new("under-review");
    let batch = env.stage_csv("nov.csv", "savings", SMALL);
    let update = |field: &str, value: &str| {
        let mut input = json!({ "name": "savings", "kind": "savings", "currency": "CLP" });
        input[field] = json!(value);
        json!({ "id": env.accounts["savings"], "input": input })
    };
    let changes = [
        ("currency", update("currency", "USD")),
        ("kind", update("kind", "checking")),
    ];
    for (field, change) in &changes {
        let error = env.refused("account_update", change.clone());
        assert_eq!(field_of(&error), [*field]);
        assert_eq!(error.fields.unwrap()[*field], "errors.field.underReview");
    }
    env.ok("import_discard", json!({ "id": batch["id"] }));
    for (_, change) in changes {
        env.ok("account_update", change);
    }
}

/// F13: names apply again, and nothing the user entered stays.
#[test]
fn c13_another_account_keeps_what_the_format_knows_and_nothing_of_the_users() {
    let mut env = Env::new("c13-names");
    let csv = "Fecha;Detalle;Monto;Categoría\n05/11/2026;UNO;-1.000;Súper\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let me = env.ok("app_bootstrap", json!({}))["me"]["id"].clone();
    env.sql(&format!(
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,\
             category_id,hlc,hlc_device)
         SELECT '{NOBODY}',profile_id,'super','Súper','charges','{0}',1,'a' FROM import_batch;
         INSERT INTO import_name SELECT id,'super','charges','{0}' FROM import_batch;
         INSERT INTO import_row_share (row_id,position,member_id) SELECT id,0,{1} FROM import_row;
         UPDATE import_row SET edited_description = 'x', first_due_month = '2026-12',
             cash_price_minor = 1, interest_category_id = '{0}', share_mode = 'equal',
             is_share_edited = 1;",
        pharmacy(),
        me.to_string().replace('"', "'")
    ));
    let archived = env.account("old", json!({ "kind": "checking" }));
    env.ok("account_archive", json!({ "id": archived }));
    let mut to = json!({ "batchId": batch["id"], "accountId": archived });
    let error = env.refused("import_account_set", json!({ "input": to }));
    assert_eq!(field_of(&error), ["accountId"]);

    to["accountId"] = json!(env.accounts["savings"]);
    env.ok("import_account_set", json!({ "input": to }));
    assert_eq!(env.rows(&batch)[0]["categoryId"], json!(pharmacy()));
    let left = env.lines(
        "SELECT (SELECT count(*) FROM import_name) || '|' || (SELECT count(*) FROM import_row_share)
             || '|' || is_share_edited || '|' || (coalesce(edited_description, first_due_month,
             cash_price_minor, interest_category_id, share_mode) IS NULL) FROM import_row",
    );
    assert_eq!(left, ["0|0|0|1"]);
}

/// F5: what is wrong in the ledger can't keep a review that the user throws away.
#[test]
fn c15_a_review_can_be_discarded_when_the_others_cannot_be_matched() {
    let mut env = Env::new("c15-bad");
    let entry = env.spend("checking", "2026-11-02", "Panaderia", 300);
    let savings = "Fecha;Detalle;Monto\n28/11/2026;TRASPASO DESDE CUENTA;2.000\n";
    let gone = env.stage_csv("ahorro.csv", "savings", savings);
    let csv = "Fecha;Detalle;Monto\n28/11/2026;TRASPASO A AHORRO;-2.000\n\
               02/12/2026;DOS;-991\n";
    let stays = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.rows(&stays)[0]["decision"], "transfer");
    env.sql(&format!(
        "UPDATE journal_entry SET entry_date = '2026-11-31' WHERE id = '{entry}'"
    ));
    env.ok("import_discard", json!({ "id": gone["id"] }));
    let listed: Vec<Value> = env.list().iter().map(|b| b["id"].clone()).collect();
    assert_eq!(listed, [stays["id"].clone()]);
    // Its other side is gone, so it waits.
    let freed = env.lines("SELECT decision FROM import_row WHERE row_no = 2");
    assert_eq!(freed, ["pending"]);
}

/// F8
#[test]
fn c15_only_an_open_review_is_moved_replaced_or_discarded() {
    let mut env = Env::new("c15-open");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    env.commit(&batch, &BTreeMap::new());
    let path = env.write("nov.csv", SMALL.as_bytes());
    let savings = env.accounts["savings"].clone();
    let again = json!({ "path": path, "accountId": savings, "replacesBatchId": batch["id"],
                        "profile": { "type": "saved", "id": batch["profileId"] } });
    let to = json!({ "batchId": batch["id"], "accountId": savings });
    for (command, args) in [
        ("import_discard", json!({ "id": batch["id"] })),
        ("import_account_set", json!({ "input": to })),
        ("import_stage", json!({ "input": again })),
    ] {
        let error = env.refused(command, args);
        assert_eq!(error.code, ErrorCode::NotFound, "{command}");
    }
}

/// F6, F7: what was archived after preparing the review.
#[test]
fn c09_a_category_archived_meanwhile_is_missing_and_the_list_agrees() {
    let mut env = Env::new("c09-archived");
    env.category_rule("farmacia");
    let csv = "Fecha;Detalle;Monto\n01/11/2026;FARMACIA;-990\n";
    let batch = env.stage_csv("nov.csv", "savings", csv);
    let shown = |env: &mut Env| {
        let row = env.rows(&batch)[0].clone();
        let (got, listed) = (env.get(&batch), env.list()[0].clone());
        json!([
            decision(&row),
            row["categoryId"],
            got["canCommit"],
            listed["canCommit"]
        ])
    };
    let ready = json!([["create", null], pharmacy(), true, true]);
    assert_eq!(shown(&mut env), ready);
    let archive = |is: bool| json!({ "input": { "id": pharmacy(), "archived": is } });
    env.ok("category_archive", archive(true));
    let waits = json!([["pending", "category_missing"], null, false, false]);
    assert_eq!(shown(&mut env), waits);
    env.ok("category_archive", archive(false));
    assert_eq!(shown(&mut env), ready);

    env.ok("account_archive", json!({ "id": env.accounts["savings"] }));
    let held = json!([["create", null], pharmacy(), false, false]);
    assert_eq!(shown(&mut env), held);
}

/// F6: nor does the archived category of the recurring item that a row pays count.
#[test]
fn c09_the_archived_category_of_a_recurring_item_is_missing_too() {
    let mut env = Env::new("c09-item");
    let item = json!({ "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": pharmacy() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05",
        "amount": { "mode": "exact", "amount": clp(400_000) } });
    env.ok("recurring_upsert", json!({ "input": item }));
    let csv = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.rows(&batch)[0]["categoryId"], json!(pharmacy()));
    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    let row = env.rows(&batch)[0].clone();
    assert_eq!(decision(&row), json!(["pending", "category_missing"]));
    assert_eq!(row["categoryId"], Value::Null);
}

/// F21: what is worked out while reviewing doesn't touch the history.
#[test]
fn c12_a_committed_import_never_waits() {
    let mut env = Env::new("c12-done");
    env.category_rule("farmacia");
    let csv = "Fecha;Detalle;Monto\n01/11/2026;FARMACIA;-990\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.sql("UPDATE import_batch SET status = 'committed', committed_at = '2026-12-02T10:00:00Z'");
    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    assert_eq!(decision(&env.rows(&batch)[0]), json!(["create", null]));
    let counts = env.list()[0]["counts"].clone();
    assert_eq!(json!([counts["unresolved"], counts["all"]]), json!([0, 1]));
}

/// F22: a line already recorded keeps its own category.
#[test]
fn c09_a_suggestion_counts_only_where_it_would_be_used() {
    let mut env = Env::new("c09-suggested");
    for (date, amount) in [("2026-09-03", 3_100), ("2026-11-05", 4_000)] {
        env.spend("checking", date, "PANADERIA IMAGINARIA", amount);
    }
    let csv = "Fecha;Detalle;Monto\n\
               05/11/2026;PANADERIA IMAGINARIA;-4.000\n\
               20/11/2026;PANADERIA IMAGINARIA;-3.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let rows = env.rows(&batch);
    let decided = json!([rows[0]["decision"], rows[1]["decision"]]);
    assert_eq!(decided, json!(["merge", "create"]));
    assert_eq!(batch["suggestedCount"], 1);
}

/// F41
#[test]
fn c09_a_suggestion_is_not_counted_on_a_transfer() {
    let mut env = Env::new("c09-transfer");
    for date in ["2026-08-03", "2026-09-03"] {
        env.spend("checking", date, "TRASPASO A AHORRO", 3_100);
    }
    let savings = "Fecha;Detalle;Monto\n02/11/2026;TRASPASO DESDE CUENTA;2.000\n";
    env.stage_csv("ahorro.csv", "savings", savings);
    let csv = "Fecha;Detalle;Monto\n02/11/2026;TRASPASO A AHORRO;-2.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.rows(&batch)[0]["decision"], "transfer");
    assert_eq!(batch["suggestedCount"], 0);
}

/// F44: matching doesn't count an archived category either.
#[test]
fn c09_a_payment_whose_category_was_archived_asks_for_the_other_account() {
    let mut env = Env::new("c09-payment");
    env.category_rule("abono");
    let csv = "Fecha;Detalle;Monto\n02/11/2026;ABONO;2.000\n";
    let batch = env.stage_csv("nov.csv", "card", csv);
    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    // Any change matches every open review again.
    env.stage_csv("otro.csv", "savings", SMALL);
    let row = env.rows(&batch)[0].clone();
    assert_eq!(decision(&row), json!(["pending", "account_missing"]));
}

/// F17: with the rules unreadable, only a cancel seen at once is answered as one.
#[test]
fn c16_a_cancel_at_the_end_of_reading_is_seen_before_anything_else() {
    let mut env = Env::new("c16-read");
    let lines: String = (0..100)
        .map(|i| format!("01/11/2026;KIOSCO {i};-990\n"))
        .collect();
    let csv = format!("Fecha;Detalle;Monto\n{lines}");
    let input = env.stage_input("nov.csv", "checking", csv.as_bytes(), mapping_of(&csv));
    env.sql("ALTER TABLE ignored_suggestion RENAME TO away");
    let control = env.app.import_control();
    let (stop, heard) = (control.clone(), Arc::new(Mutex::new(Vec::new())));
    let steps = Arc::clone(&heard);
    control.on_progress(move |p| {
        if let Some(p) = p {
            steps.lock().unwrap().push(json!([p.step, p.done]));
            if p.done == 100 {
                stop.cancel();
            }
        }
    });
    let error = env.refused("import_stage", json!({ "input": input }));
    assert_eq!(error.code, ErrorCode::ImportCancelled);
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard, [json!(["reading", 0]), json!(["reading", 100])]);
}

/// X-1502: an edit reads again, at once, all the rows that scrolling had read.
#[test]
fn every_row_of_a_review_fits_in_one_answer() {
    let mut env = Env::new("one-answer");
    let file = sized::csv_of_movements(7, 700);
    let batch = env.stage("700.csv", "checking", &file.bytes, month_mapping(CHECKING));
    let ask = |limit: u32| json!({ "query": { "batchId": batch["id"], "filter": "all", "limit": limit } });
    let whole = env.ok("import_rows", ask(20_000));
    assert_eq!(array(&whole["items"]).len(), 700);
    assert_eq!(whole["nextCursor"], Value::Null);
    assert_eq!(array(&whole["items"]), env.rows_by(&batch, "all", 500));
    for limit in [0, 20_001] {
        let error = env.refused("import_rows", ask(limit));
        assert_eq!(error.code, ErrorCode::Validation, "{limit}");
        assert_eq!(field_of(&error), ["limit"], "{limit}");
    }
}

/// F31
#[test]
fn c18_a_long_category_name_or_failed_cell_is_cut_too() {
    let mut env = Env::new("c18-cells");
    let long = "1".repeat(600);
    let csv = format!(
        "Fecha;Detalle;Monto;Categoría\n01/11/2026;UNO;-990;{long}\n{long};DOS;-991;\n\
         02/11/2026;TRES;-992;\n"
    );
    let batch = env.stage_csv("nov.csv", "checking", &csv);
    let rows = env.rows(&batch);
    let cell = &at(&rows, 3)["issues"][0]["cell"];
    assert_eq!(cell, &json!("1".repeat(500)));
    let name = env.lines("SELECT source_category FROM import_row WHERE row_no = 2");
    assert_eq!(name, ["1".repeat(500)]);
}

/// Runs a command over a review of `rows` rows and notes it as slow when it takes over `most` ms.
fn timed(
    env: &mut Env,
    slow: &mut Vec<String>,
    rows: usize,
    (command, args): (&str, Value),
    most: u128,
) -> Value {
    let start = Instant::now();
    let answer = env.ok(command, args);
    let took = start.elapsed().as_millis();
    println!("{command}, {rows} rows: {took} ms");
    if took > most {
        slow.push(format!("{command}, {rows} rows: {took} ms, over {most}"));
    }
    answer
}

/// What the user waits for with every row of a review on screen: an edit, and the rows read again
/// (X-1502). Notes it as late when both take over the second an edit may (DEC-505).
fn edited_and_read(
    time: &mut impl FnMut(&str, Value, u128) -> Value,
    late: &mut Vec<String>,
    batch: &Value,
    (command, args): (&str, Value),
) -> Value {
    let query = json!({ "batchId": batch["id"], "filter": "all", "limit": 20_000 });
    let what = args.to_string();
    let start = Instant::now();
    let answer = time(command, args, 1_000);
    let read = time("import_rows", json!({ "query": query }), 1_000);
    let took = start.elapsed().as_millis();
    assert_eq!(
        read["items"].as_array().map(Vec::len),
        batch["counts"]["all"].as_u64().map(|n| n as usize)
    );
    let said = format!("edited and read: {took} ms, {what}");
    println!("{said}");
    if took > 1_000 {
        late.push(said);
    }
    answer
}

/// Criterion 35, for what PR 1 adds. A debug time says nothing.
#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn c35_a_review_is_prepared_and_read_within_its_budget() {
    let mut env = Env::new("c35");
    let food = food();
    let mut split = env.household();
    let shares = array(&split["parts"]);
    split["parts"] = json!([shares[0], shares[1], { "newParticipantName": "Amistad Inventada" }]);
    let mine = env.accounts["mine"].clone();
    let mut slow = Vec::new();
    let mut late = Vec::new();
    env.record_many();
    for (rows, most) in [(500, 1_000), (20_000, 10_000)] {
        let file = sized::csv_of_movements(7, rows);
        let name = format!("{rows}.csv");
        let mapping = month_mapping(CHECKING);
        let input = env.stage_input(&name, "checking", &file.bytes, mapping);
        let mut time = |command: &str, args: Value, most: u128| {
            timed(&mut env, &mut slow, rows, (command, args), most)
        };
        let batch = time("import_stage", json!({ "input": input }), most);
        assert_eq!(batch["counts"]["all"], rows);
        time("import_get", json!({ "id": batch["id"] }), 1_000);
        time("import_list", json!({}), 1_000);
        for filter in ["all", "unresolved", "duplicates"] {
            let query = json!({ "batchId": batch["id"], "filter": filter, "limit": 500 });
            time("import_rows", json!({ "query": query }), 1_000);
        }
        let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let edit = |rows: &Value, patch: Value| json!({ "input": { "batchId": batch["id"], "rows": rows, "patch": patch } });
        let query = json!({ "batchId": batch["id"], "filter": "all", "limit": 1 });
        let one = time("import_rows", json!({ "query": query }), 1_000);
        let one = json!({ "type": "ids", "ids": [one["items"][0]["id"]] });
        let edits = [
            (&one, json!({ "memo": "x" })),
            (&every, json!({ "choice": { "type": "skip" } })),
            (
                &every,
                json!({ "choice": { "type": "create" }, "categoryId": food }),
            ),
            (&every, json!({ "categoryId": pharmacy() })),
            (&every, json!({ "direction": "credit" })),
        ];
        for (which, patch) in edits {
            let call = ("import_rows_update", edit(which, patch));
            edited_and_read(&mut time, &mut late, &batch, call);
        }
        time(
            "import_unknown_categories",
            json!({ "id": batch["id"] }),
            1_000,
        );
        // Every row is prepared again.
        let input = json!({ "batchId": batch["id"], "accountId": mine });
        time("import_account_set", json!({ "input": input }), most);
        let input = json!({ "batchId": batch["id"], "rows": every, "split": split });
        let call = ("import_rows_share", json!({ "input": input }));
        let shared = edited_and_read(&mut time, &mut late, &batch, call);
        assert!(
            shared["changed"].as_u64() > Some(rows as u64 / 2),
            "{shared}"
        );
        time("import_discard", json!({ "id": batch["id"] }), 1_000);
        // A review that arrives shared.
        let mut usual = split.clone();
        usual["parts"].as_array_mut().unwrap().truncate(2);
        env.sql(&format!(
            "UPDATE account SET usual_split_json = '{usual}' WHERE id = '{mine}'"
        ));
        let name = format!("{rows}-shared.csv");
        let input = env.stage_input(&name, "mine", &file.bytes, month_mapping(CHECKING));
        let stage = ("import_stage", json!({ "input": input }));
        let batch = timed(&mut env, &mut slow, rows, stage, most);
        assert_eq!(batch["arrivedSplit"]["mode"], usual["mode"]);
        // One name for every row.
        env.sql("UPDATE import_row SET source_category = 'Varios'");
        let input = json!({ "batchId": batch["id"], "name": "Varios", "appliesTo": "both",
            "target": { "type": "category", "categoryId": food } });
        let resolve = ("import_category_resolve", json!({ "input": input }));
        let mut time = |command: &str, args: Value, most: u128| {
            timed(&mut env, &mut slow, rows, (command, args), most)
        };
        let resolved = edited_and_read(&mut time, &mut late, &batch, resolve);
        assert_eq!(resolved["changed"], rows);
        env.ok("import_discard", json!({ "id": batch["id"] }));
        env.sql("UPDATE account SET usual_split_json = NULL");
    }
    assert!(slow.is_empty(), "{slow:#?}");
    assert!(late.is_empty(), "{late:#?}");
}
