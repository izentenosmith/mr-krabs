//! Acceptance tests of rules, ignored suggestions and remembered categories (REQ-509, REQ-510)
//! through `dispatch`, from `.workflow/brief.md`: `cNN` is its criterion. What was stored is
//! read back through a second connection. Every text and amount is invented.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::api::CategorySource;
use mr_krabs_core::commands::dispatch;
use mr_krabs_core::import_enrich::{EnrichLine, Enriched, FileCategory};
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_money::{Currency, Money};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const REVIEW: &str = "00000000-0000-7000-8000-0000000000b1";
const NOBODY: &str = "00000000-0000-7000-8000-0000000000ff";

struct Env {
    dir: PathBuf,
    app: App,
    /// A household account, shared in full.
    joint: String,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-l1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
        let mut env = Self {
            dir,
            app,
            joint: String::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.joint = env.account("Conjunta", "household", "shared_full");
        env
    }
    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }
    /// The refusal's code, writing nothing.
    fn refused(&mut self, name: &str, args: Value) -> ApiError {
        let before = self.log_len();
        let e = self.call(name, args).expect_err(name);
        assert_eq!(self.log_len(), before, "{name} wrote something");
        e
    }
    fn account(&mut self, name: &str, scope: &str, visibility: &str) -> String {
        let input = json!({ "name": name, "kind": "checking", "currency": "CLP",
                            "scope": scope, "visibility": visibility });
        id_of(&self.ok("account_create", json!({ "input": input })))
    }
    fn tx(
        &mut self,
        kind: &str,
        account: &str,
        category: &str,
        text: &str,
        amount: &str,
    ) -> String {
        let input = json!({ "type": kind, "accountId": account, "categoryId": category,
                            "amount": clp(amount), "date": "2026-12-10", "description": text });
        id_of(&self.ok("tx_create", json!({ "input": input })))
    }
    fn spend(&mut self, category: &str, text: &str) -> String {
        let joint = self.joint.clone();
        self.tx("expense", &joint, category, text, "5.000")
    }
    fn rule(&mut self, text: &str, actions: Value) -> String {
        self.save(rule(text, actions))
    }
    fn save(&mut self, input: Value) -> String {
        id_of(&self.ok("rule_save", json!({ "input": input }))["rule"])
    }
    fn list(&mut self) -> Vec<Value> {
        self.ok("rule_list", json!({})).as_array().unwrap().clone()
    }
    fn names(&mut self) -> Vec<String> {
        self.list().iter().map(|r| text(&r["name"])).collect()
    }
    fn preview(&mut self, rule: &str) -> Value {
        self.ok("rule_apply_preview", json!({ "input": { "ruleId": rule } }))
    }
    fn apply(&mut self, rule: &str, ids: &[&str], token: &Value) -> Value {
        self.ok(
            "rule_apply",
            json!({ "input": { "ruleId": rule, "entryIds": ids, "token": token } }),
        )
    }
    fn category_of(&mut self, entry: &str) -> String {
        text(&self.ok("tx_get", json!({ "id": entry }))["categoryId"])
    }
    fn enrich(&self, text: &str, minor: i64, file: FileCategory<'_>) -> Enriched {
        self.enrich_on(&self.joint, text, minor, file)
    }
    fn enrich_on(&self, account: &str, text: &str, minor: i64, file: FileCategory<'_>) -> Enriched {
        self.app.import_enricher().unwrap().enrich(&EnrichLine {
            description: text,
            amount: Money::new(minor, Currency::CLP.code),
            account_id: account,
            date: "2026-12-10".parse().unwrap(),
            file_category: file,
        })
    }
    /// The category learned for a charge to the household account, always marked as suggested.
    fn suggested(&self, text: &str) -> Option<String> {
        self.suggested_on(&self.joint, text, -5_000)
    }
    fn suggested_on(&self, account: &str, text: &str, minor: i64) -> Option<String> {
        let category = self
            .enrich_on(account, text, minor, FileCategory::Absent)
            .category?;
        assert!(category.source == CategorySource::Suggested && category.rule_id.is_none());
        Some(category.category_id)
    }
    fn sql(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    fn raw(&self) -> Store {
        Store::open(&self.dir.join("mrkrabs.sqlite")).unwrap()
    }
    fn lines(&self, sql: &str) -> Vec<String> {
        let raw = self.raw();
        let mut stmt = raw.connection().prepare(sql).unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    fn log_len(&self) -> usize {
        self.lines("SELECT change_id FROM change_log").len()
    }
    /// Reconciles entries of the household account.
    fn reconcile(&self, entries: &[&str]) {
        let joint = &self.joint;
        self.sql(&format!(
            "INSERT INTO reconciliation (id,account_id,statement_date,statement_balance_minor,status,hlc,hlc_device)
                 VALUES ('rec','{joint}','2026-12-31',0,'open',0,'');"
        ));
        for id in entries {
            self.sql(&format!(
                "UPDATE posting SET status = 'reconciled', reconciliation_id = 'rec'
                 WHERE leg = 'account' AND entry_id = '{id}'"
            ));
        }
    }
    /// An open review on `account`.
    fn review(&self, account: &str) {
        self.sql(&format!(
            "INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
                 VALUES ('{REVIEW}','{account}','x.csv','00','mapping','staged','2026-12-11',0,'');
             INSERT INTO import_batch_local (batch_id) VALUES ('{REVIEW}');"
        ));
    }
    /// A row of it: a charge of $5.000. `set` is more columns, as `, column = value`.
    fn row(&self, n: u32, text: &str, set: &str) -> String {
        let id = format!("00000000-0000-7000-8000-00000000a{n:03}");
        self.sql(&format!(
            "INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,currency_code)
                 VALUES ('{id}','{REVIEW}',{n},'2026-12-10','{text}',-5000,'CLP');
             UPDATE import_row SET decision = 'create' {set} WHERE id = '{id}';"
        ));
        id
    }
    /// `category|source|rule|note|status` of every row, `-` for none.
    fn rows(&self) -> Vec<String> {
        self.lines(
            "SELECT ifnull(category_id,'-') || '|' || ifnull(category_source,'-') || '|' ||
                    ifnull(rule_id,'-') || '|' || ifnull(memo,'-') || '|' || ifnull(status,'-')
             FROM import_row ORDER BY row_no",
        )
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wire_of(source: CategorySource) -> Value {
    serde_json::to_value(source).unwrap()
}
fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn id_of(v: &Value) -> String {
    text(&v["id"])
}
fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("no text: {v}"))
        .to_owned()
}
fn food() -> String {
    seed_id("expense.food.supermarket")
}
fn delivery() -> String {
    seed_id("expense.food.delivery")
}
fn to(category: &str) -> Value {
    json!([{ "type": "category", "categoryId": category }])
}
fn note(note: &str) -> Value {
    json!([{ "type": "memo", "text": note }])
}
/// "Descripción contiene «text»", named after it.
fn rule(text: &str, actions: Value) -> Value {
    json!({ "name": text, "isEnabled": true, "scope": "household", "actions": actions,
            "conditions": [{ "type": "description", "op": "contains", "text": text }] })
}
fn with(mut input: Value, key: &str, value: Value) -> Value {
    input[key] = value;
    input
}
fn listed(preview: &Value) -> Vec<String> {
    let rows = preview["rows"].as_array().unwrap();
    let mut ids: Vec<String> = rows.iter().map(|r| text(&r["entryId"])).collect();
    ids.sort();
    ids
}
fn sorted(ids: &[&str]) -> Vec<String> {
    let mut ids: Vec<String> = ids.iter().map(|s| (*s).to_owned()).collect();
    ids.sort();
    ids
}

// ───────────────────────────── which value wins ─────────────────────────────

#[test]
fn c01_a_saved_rule_gives_its_category_with_its_id() {
    let mut env = Env::new("c01");
    let id = env.rule("farmacia", to(&food()));
    let c = env
        .enrich("FARMACIA SUR 0123", -5_000, FileCategory::Absent)
        .category
        .unwrap();
    assert!(c.source == CategorySource::Rule);
    assert_eq!((c.category_id, c.rule_id), (food(), Some(id)));
}

#[test]
fn c02_the_files_category_beats_the_rule_but_not_its_note() {
    let mut env = Env::new("c02");
    let mut actions = to(&food());
    actions
        .as_array_mut()
        .unwrap()
        .push(note("receta")[0].clone());
    let id = env.rule("farmacia", actions);
    let known = delivery();
    let e = env.enrich("FARMACIA", -5_000, FileCategory::Known(&known));
    let c = e.category.unwrap();
    assert!(c.source == CategorySource::File);
    assert_eq!((c.category_id, c.rule_id), (known.clone(), None));
    assert!(
        e.memo
            .is_some_and(|m| m.value == "receta" && m.rule_id == id)
    );

    let housing = seed_id("expense.fixed.housing");
    env.spend(&housing, "FARMACIA");
    env.spend(&housing, "FARMACIA");
    let source = |env: &Env, file| {
        let c = env.enrich("FARMACIA", -5_000, file).category.unwrap();
        (c.category_id, wire_of(c.source))
    };
    assert_eq!(
        source(&env, FileCategory::Known(&known)),
        (known.clone(), json!("file"))
    );
    assert_eq!(source(&env, FileCategory::Absent), (food(), json!("rule")));
    env.ok("rule_delete", json!({ "id": id }));
    assert_eq!(
        source(&env, FileCategory::Absent),
        (housing, json!("suggested"))
    );
}

#[test]
fn c07_a_rule_that_is_off_or_names_something_archived_is_passed_over() {
    let mut env = Env::new("c07");
    let last = env.rule("farmacia", to(&delivery()));
    let old = env.account("Vieja", "household", "shared_full");
    let mut on_old = rule("farmacia", to(&food()));
    on_old["conditions"] = json!([{ "type": "account_one_of", "accountIds": [old, env.joint] }]);
    env.save(on_old);
    let archived = id_of(&env.ok(
        "category_create",
        json!({ "input": { "kind": "expense", "name": "Padre" } }),
    ));
    let child = id_of(&env.ok(
        "category_create",
        json!({ "input": { "kind": "expense", "name": "Hija", "parentId": archived } }),
    ));
    env.rule("farmacia", to(&child));
    env.save(with(
        rule("farmacia", to(&food())),
        "isEnabled",
        json!(false),
    ));
    let winner = |env: &Env| {
        env.enrich("FARMACIA", -1, FileCategory::Absent)
            .category
            .unwrap()
            .category_id
    };
    assert_eq!(winner(&env), child);
    env.ok(
        "category_archive",
        json!({ "input": { "id": archived, "archived": true } }),
    );
    assert_eq!(winner(&env), food());
    env.sql(&format!(
        "UPDATE account SET is_archived = 1 WHERE id = '{old}'"
    ));
    assert_eq!(winner(&env), delivery());
    let suspended: Vec<bool> = env
        .list()
        .iter()
        .map(|r| r["isSuspended"].as_bool().unwrap())
        .collect();
    assert_eq!(suspended, [false, true, true, false]);
    assert_eq!(id_of(&env.list()[3]), last);
}

/// The user matches the name (DEC-528): nothing guesses past it, and the rest still applies.
#[test]
fn c08_a_category_name_nobody_matched_yet_waits_for_the_user() {
    let mut env = Env::new("c08");
    env.review(&env.joint.clone());
    env.row(1, "FARMACIA 1", ", source_category = 'Varios'");
    env.row(2, "FARMACIA 2", "");
    let mut actions = to(&food());
    actions
        .as_array_mut()
        .unwrap()
        .push(note("receta")[0].clone());
    let input = with(rule("farmacia", actions), "reviewId", json!(REVIEW));
    let saved = env.ok("rule_save", json!({ "input": input }));
    let (id, food) = (id_of(&saved["rule"]), food());
    assert_eq!(saved["reviewRowsChanged"], 2);
    assert_eq!(
        env.rows(),
        [
            "-|-|-|receta|-".to_owned(),
            format!("{food}|rule|{id}|receta|-")
        ]
    );
    let unknown = env.enrich("FARMACIA", -5_000, FileCategory::Unknown);
    assert!(unknown.category.is_none());
    assert!(unknown.memo.is_some_and(|m| m.value == "receta"));
    let absent = env.enrich("FARMACIA", -5_000, FileCategory::Absent);
    assert!(absent.category.is_some());

    env.spend(&food, "PANADERIA");
    env.spend(&food, "PANADERIA");
    assert_eq!(env.suggested("PANADERIA"), Some(food));
    let unknown = env.enrich("PANADERIA", -5_000, FileCategory::Unknown);
    assert!(unknown.category.is_none());
}

#[test]
fn c05_a_saved_range_is_used_and_listed_whole() {
    let mut env = Env::new("c05");
    let applies = |env: &Env, minor: i64, date: &str| {
        let line = EnrichLine {
            description: "FARMACIA",
            amount: Money::new(minor, Currency::CLP.code),
            account_id: &env.joint,
            date: date.parse().unwrap(),
            file_category: FileCategory::Absent,
        };
        let enricher = env.app.import_enricher().unwrap();
        enricher.enrich(&line).category.is_some()
    };
    let amounts = json!([{ "type": "amount", "from": clp("5.000"), "to": clp("20.000") }]);
    let id = env.save(with(rule("x", to(&food())), "conditions", amounts));
    for (minor, holds) in [
        (-4_999, false),
        (-5_000, true),
        (-12_000, true),
        (-20_000, true),
        (-20_001, false),
    ] {
        assert_eq!(applies(&env, minor, "2026-12-10"), holds, "{minor}");
    }
    let listed = env.list()[0]["conditions"][0].clone();
    assert_eq!(
        (&listed["from"]["minor"], &listed["to"]["minor"]),
        (&json!("5000"), &json!("20000"))
    );

    let dates = json!([{ "type": "date", "from": "2026-12-05", "to": "2026-12-20" }]);
    let input = with(rule("x", to(&food())), "conditions", dates.clone());
    env.save(with(input, "id", json!(id)));
    for (date, holds) in [
        ("2026-12-04", false),
        ("2026-12-05", true),
        ("2026-12-12", true),
        ("2026-12-20", true),
        ("2026-12-21", false),
    ] {
        assert_eq!(applies(&env, -5_000, date), holds, "{date}");
    }
    assert_eq!(env.list()[0]["conditions"], dates);
}

#[test]
fn c06_a_saved_income_rule_leaves_a_charge_alone() {
    let mut env = Env::new("c06");
    let mut actions = to(&seed_id("income.salary"));
    actions.as_array_mut().unwrap().push(note("mes")[0].clone());
    env.rule("pago", actions);
    let charge = env.enrich("PAGO", -5_000, FileCategory::Absent);
    assert!(charge.category.is_none() && charge.memo.is_none());
    let income = env.enrich("PAGO", 5_000, FileCategory::Absent);
    assert!(income.category.is_some() && income.memo.is_some());
}

/// An expression means its spaces; only its name is trimmed (c12).
#[test]
fn c04_an_expression_is_kept_as_it_was_written() {
    let mut env = Env::new("c04");
    let mut input = rule("x", to(&food()));
    input["conditions"][0] = json!({ "type": "description", "op": "matches", "text": "^PAGO " });
    env.save(input);
    assert_eq!(env.list()[0]["conditions"][0]["text"], "^PAGO ");
    let applies = |text: &str| {
        let e = env.enrich(text, -5_000, FileCategory::Absent);
        e.category.is_some()
    };
    assert!(applies("PAGO LUZ") && !applies("PAGOS VARIOS"));
}

// ───────────────────────────── the list ─────────────────────────────

#[test]
fn c09_a_new_rule_goes_first_an_edited_one_stays_and_moving_reorders() {
    let mut env = Env::new("c09");
    let a = env.rule("a", to(&food()));
    env.rule("b", to(&food()));
    env.rule("c", to(&food()));
    assert_eq!(env.names(), ["c", "b", "a"]);
    let edited = with(rule("a2", to(&delivery())), "id", json!(a));
    assert_eq!(env.save(edited), a);
    assert_eq!(env.names(), ["c", "b", "a2"]);
    let moved = env.ok("rule_move", json!({ "input": { "id": a, "index": 0 } }));
    assert_eq!(id_of(&moved[0]), a);
    assert_eq!(env.names(), ["a2", "c", "b"]);
    env.ok("rule_move", json!({ "input": { "id": a, "index": 2 } }));
    assert_eq!(env.names(), ["c", "b", "a2"]);
    let e = env.refused("rule_move", json!({ "input": { "id": a, "index": 3 } }));
    assert_eq!(e.code, ErrorCode::Validation);
    let e = env.refused(
        "rule_move",
        json!({ "input": { "id": NOBODY, "index": 0 } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    env.rule("d", to(&food()));
    assert_eq!(env.names(), ["d", "c", "b", "a2"]);

    // Only the rules whose place changes are written.
    let d = id_of(&env.list()[0]);
    let mut writes = |index: u32| {
        let log = env.log_len();
        env.ok("rule_move", json!({ "input": { "id": d, "index": index } }));
        env.log_len() - log
    };
    assert_eq!((writes(0), writes(1)), (0, 2));
    assert_eq!(env.names(), ["c", "d", "b", "a2"]);
    // Rules carried over from an older version can share a priority: the order is by id.
    env.sql("UPDATE rule SET priority = 0");
    let names = env.names();
    let last = id_of(&env.list()[3]);
    env.ok("rule_move", json!({ "input": { "id": last, "index": 0 } }));
    let expected = [&names[3], &names[0], &names[1], &names[2]].map(String::as_str);
    assert_eq!(env.names(), expected);
}

#[test]
fn c09_an_action_taken_off_a_rule_is_no_longer_applied() {
    let mut env = Env::new("c09b");
    let both =
        json!([{ "type": "category", "categoryId": food() }, { "type": "memo", "text": "receta" }]);
    let id = env.rule("farmacia", both);
    let edited = with(rule("farmacia", note("receta")), "id", json!(id));
    let saved = env.ok("rule_save", json!({ "input": edited }));
    assert_eq!(saved["rule"]["actions"], note("receta"));
    let e = env.enrich("FARMACIA", -5_000, FileCategory::Absent);
    assert!(e.category.is_none() && e.memo.is_some());
}

#[test]
fn c10_a_rule_that_cannot_work_is_refused_on_its_field() {
    let mut env = Env::new("c10");
    let archived = env.account("Vieja", "household", "shared_full");
    env.sql(&format!(
        "UPDATE account SET is_archived = 1 WHERE id = '{archived}'"
    ));
    let joint = env.joint.clone();
    let conditions = |c: Value| with(rule("x", to(&food())), "conditions", c);
    let usd = json!({ "amount": "10", "currency": "USD" });
    let cases = [
        (conditions(json!([])), "conditions", "required"),
        (
            conditions(
                json!([{ "type": "description", "op": "contains", "text": "x" },
                              { "type": "account_one_of", "accountIds": [] }]),
            ),
            "conditions.1.accountIds",
            "required",
        ),
        (
            conditions(json!([{ "type": "description_one_of", "texts": [] }])),
            "conditions.0.texts",
            "required",
        ),
        (
            conditions(json!([{ "type": "account_one_of", "accountIds": [joint, archived] }])),
            "conditions.0.accountIds",
            "archived",
        ),
        (
            with(
                rule("x", json!([{ "type": "memo", "text": " " }])),
                "actions",
                json!([{ "type": "memo", "text": " " }]),
            ),
            "actions.0.text",
            "required",
        ),
        (
            with(
                rule("x", to(&food())),
                "actions",
                json!([{ "type": "category", "categoryId": food() },
                       { "type": "category", "categoryId": delivery() }]),
            ),
            "actions.1",
            "notAllowed",
        ),
        (
            with(rule("x", to(&food())), "actions", json!([])),
            "actions",
            "required",
        ),
        (
            conditions(json!([{ "type": "description", "op": "is", "text": "  " }])),
            "conditions.0.text",
            "required",
        ),
        (
            conditions(json!([{ "type": "amount", "from": clp("20"), "to": clp("10") }])),
            "conditions.0.from",
            "rangeOrder",
        ),
        (
            conditions(json!([{ "type": "amount", "from": clp("-5"), "to": clp("10") }])),
            "conditions.0.from",
            "invalidAmount",
        ),
        (
            conditions(json!([{ "type": "amount", "from": clp("5"), "to": usd }])),
            "conditions.0.to",
            "currencyMismatch",
        ),
        (
            conditions(json!([{ "type": "date", "from": "2026-12-02", "to": "2026-12-01" }])),
            "conditions.0.from",
            "invalidRange",
        ),
        (
            conditions(json!([{ "type": "date", "from": "2026-02-30", "to": "2026-12-01" }])),
            "conditions.0.from",
            "invalidDate",
        ),
        (
            conditions(json!([{ "type": "account", "accountId": archived }])),
            "conditions.0.accountId",
            "archived",
        ),
        (
            conditions(json!([{ "type": "description_one_of", "texts": ["a"] },
                              { "type": "description_one_of", "texts": ["b"] }])),
            "conditions.1",
            "notAllowed",
        ),
        (
            conditions(json!([{ "type": "account_one_of", "accountIds": [joint] },
                              { "type": "account_one_of", "accountIds": [joint] }])),
            "conditions.1",
            "notAllowed",
        ),
        // A lone accent leaves nothing to compare.
        (
            conditions(json!([{ "type": "description", "op": "contains", "text": "\u{301}" }])),
            "conditions.0.text",
            "required",
        ),
        (
            conditions(json!([{ "type": "description_one_of", "texts": ["a", "\u{301}"] }])),
            "conditions.0.texts",
            "required",
        ),
        (rule("x", to(NOBODY)), "actions.0.categoryId", "notFound"),
    ];
    for (input, field, reason) in cases {
        let e = env.refused("rule_save", json!({ "input": input }));
        let fields = e.fields.unwrap_or_default();
        let expected = format!("errors.field.{reason}");
        assert_eq!(fields.get(field), Some(&expected), "{field}: {fields:?}");
    }
    assert!(env.list().is_empty());
}

#[test]
fn c11_turning_a_rule_on_or_off_works_when_suspended_and_keeps_the_old_payee() {
    let mut env = Env::new("c11");
    let category = id_of(&env.ok(
        "category_create",
        json!({ "input": { "kind": "expense", "name": "Vieja" } }),
    ));
    let suspended = env.rule("farmacia", to(&category));
    env.ok(
        "category_archive",
        json!({ "input": { "id": category, "archived": true } }),
    );
    let same = with(rule("farmacia", to(&category)), "id", json!(suspended));
    env.save(with(same.clone(), "isEnabled", json!(false)));
    assert_eq!(env.list()[0]["isEnabled"], false);
    let e = env.refused(
        "rule_save",
        json!({ "input": with(same, "name", json!("otra")) }),
    );
    assert_eq!(
        e.fields.unwrap()["actions.0.categoryId"],
        "errors.field.archived"
    );

    // A rule carried over from an older version that only sets a payee.
    env.sql(&format!(
        "INSERT INTO payee (id,name,hlc,hlc_device) VALUES ('p','Doña Rosa',1,'a');
         INSERT INTO rule (id,name,scope,hlc,hlc_device) VALUES ('{NOBODY}','rosa','device',1,'a');
         INSERT INTO rule_condition (id,rule_id,field,op,text_value,hlc,hlc_device)
             VALUES ('{NOBODY}:description','{NOBODY}','description','contains','rosa',1,'a');
         INSERT INTO rule_action (id,rule_id,action,payee_id,hlc,hlc_device)
             VALUES ('{NOBODY}:payee','{NOBODY}','set_payee','p',1,'a');"
    ));
    let old = with(rule("rosa", json!([])), "id", json!(NOBODY));
    let old = with(old, "scope", json!("device"));
    env.save(with(old.clone(), "isEnabled", json!(false)));
    env.save(with(old, "actions", to(&food())));
    let kept = env.list().into_iter().find(|r| r["id"] == NOBODY).unwrap();
    assert_eq!(kept["payeeName"], "Doña Rosa");
    assert_eq!(kept["actions"], to(&food()));
}

/// The texts of DEC-528, in the language it is sent, else the household's.
#[test]
fn c12_a_rule_with_no_name_is_named_after_its_first_condition() {
    let mut env = Env::new("c12");
    let visa = env.account("Visa", "household", "shared_full");
    let joint = env.joint.clone();
    let said = |op: &str| json!({ "type": "description", "op": op, "text": " Súper " });
    let amount = |a: &str, b: &str| json!({ "type": "amount", "from": clp(a), "to": clp(b) });
    let date = |a: &str, b: &str| json!({ "type": "date", "from": a, "to": b });
    let cases = [
        (said("contains"), "Contiene «Súper»", "Contains “Súper”"),
        (
            said("starts_with"),
            "Empieza con «Súper»",
            "Starts with “Súper”",
        ),
        (said("is"), "Es «Súper»", "Is “Súper”"),
        (said("matches"), "Coincide con «Súper»", "Matches “Súper”"),
        (
            json!({ "type": "description_one_of", "texts": ["a", "b"] }),
            "Es una de «a», «b»",
            "Is one of “a”, “b”",
        ),
        (amount("5.000", "5.000"), "Monto $5.000", "Amount $5.000"),
        (
            amount("5.000", "20.000"),
            "Monto de $5.000 a $20.000",
            "Amount from $5.000 to $20.000",
        ),
        (
            json!({ "type": "account", "accountId": visa }),
            "Cuenta Visa",
            "Account Visa",
        ),
        (
            json!({ "type": "account_one_of", "accountIds": [visa, joint] }),
            "Cuenta es una de Visa, Conjunta",
            "Account is one of Visa, Conjunta",
        ),
        (
            date("2026-09-01", "2026-09-01"),
            "Fecha 1 sept 2026",
            "Date Sep 1, 2026",
        ),
        (
            date("2026-12-01", "2026-12-31"),
            "Fecha del 1 dic 2026 al 31 dic 2026",
            "Date from Dec 1, 2026 to Dec 31, 2026",
        ),
    ];
    let unnamed = |first: &Value| {
        let last = json!({ "type": "description", "op": "contains", "text": "otra" });
        let conditions = if first["op"] == "contains" {
            json!([first])
        } else {
            json!([first, last])
        };
        let input = with(rule("x", to(&food())), "conditions", conditions);
        with(input, "name", json!("  "))
    };
    for (first, es, _) in &cases {
        let saved = env.ok("rule_save", json!({ "input": unnamed(first) }));
        assert_eq!(saved["rule"]["name"], *es);
    }
    let in_english = with(unnamed(&cases[0].0), "language", json!("en"));
    let saved = env.ok("rule_save", json!({ "input": in_english }));
    assert_eq!(saved["rule"]["name"], cases[0].2);
    env.sql("UPDATE household SET locale = 'en'");
    let in_spanish = with(unnamed(&cases[0].0), "language", json!("es-CL"));
    let saved = env.ok("rule_save", json!({ "input": in_spanish }));
    assert_eq!(saved["rule"]["name"], cases[0].1);
    for (first, _, en) in &cases {
        let saved = env.ok("rule_save", json!({ "input": unnamed(first) }));
        assert_eq!(saved["rule"]["name"], *en);
    }
    // Left out is the same as blank, and a long one is cut to what a name can be.
    let mut long = rule(&"ñ".repeat(200), to(&food()));
    long.as_object_mut().unwrap().remove("name");
    let name = text(&env.ok("rule_save", json!({ "input": long }))["rule"]["name"]);
    assert_eq!(name.chars().count(), 80);
    assert!(name.starts_with("Contains “ñ") && name.ends_with("ñ…"));
    // One it was given stays.
    env.rule("mía", to(&food()));
    assert_eq!(env.names()[0], "mía");
}

/// DEC-538: a rule that starts with "contiene" is named after all of them.
#[test]
fn c12_a_rule_with_no_name_lists_every_text_it_contains() {
    let mut env = Env::new("c12-texts");
    let said = |op: &str, text: &str| json!({ "type": "description", "op": op, "text": text });
    let has = |text: &str| said("contains", text);
    let mut name = |conditions: Value, language: &str| {
        let input = with(rule("x", to(&food())), "conditions", conditions);
        let input = with(with(input, "name", json!("")), "language", json!(language));
        text(&env.ok("rule_save", json!({ "input": input }))["rule"]["name"])
    };
    let amount = json!({ "type": "amount", "from": clp("5.000"), "to": clp("5.000") });
    for (conditions, es, en) in [
        (
            json!([has("LIDER")]),
            "Contiene «LIDER»",
            "Contains “LIDER”",
        ),
        (
            json!([has(" COMPRA "), has("LIDER")]),
            "Contiene «COMPRA» y «LIDER»",
            "Contains “COMPRA” and “LIDER”",
        ),
        (
            json!([has("A LA"), has("B"), has("C"), has("D")]),
            "Contiene «A LA», «B», «C» y «D»",
            "Contains “A LA”, “B”, “C” and “D”",
        ),
        // Only the "contiene" ones, wherever they are.
        (
            json!([has("COMPRA"), amount, said("is", "x"), has("LIDER")]),
            "Contiene «COMPRA» y «LIDER»",
            "Contains “COMPRA” and “LIDER”",
        ),
        // Any other first condition names the rule by itself.
        (
            json!([said("starts_with", "COMPRA"), has("LIDER"), has("SUR")]),
            "Empieza con «COMPRA»",
            "Starts with “COMPRA”",
        ),
        (
            json!([amount, has("LIDER")]),
            "Monto $5.000",
            "Amount $5.000",
        ),
    ] {
        assert_eq!(name(conditions.clone(), "es-CL"), es);
        assert_eq!(name(conditions, "en"), en);
    }
    // "Contiene «" and "» y «»" are 16 characters: 64 more fill the 80.
    let full = "a".repeat(62);
    assert_eq!(
        name(json!([has(&full), has("bb")]), "es-CL"),
        format!("Contiene «{full}» y «bb»")
    );
    assert_eq!(
        name(json!([has(&full), has("bbb")]), "es-CL"),
        format!("Contiene «{full}» y «bb…")
    );
}

#[test]
fn c13_deleting_a_rule_deletes_its_parts_and_changes_nothing_else() {
    let mut env = Env::new("c13");
    let category = id_of(&env.ok(
        "category_create",
        json!({ "input": { "kind": "expense", "name": "Solo la regla" } }),
    ));
    let id = env.rule("farmacia", to(&category));
    env.review(&env.joint.clone());
    env.row(
        1,
        "FARMACIA",
        &format!(
            ", category_id = '{}', category_source = 'rule', rule_id = '{id}'",
            food()
        ),
    );
    let (tx, before) = (env.spend(&food(), "FARMACIA"), env.rows());
    env.ok("rule_delete", json!({ "id": id }));
    assert!(env.list().is_empty());
    assert_eq!((env.category_of(&tx), env.rows()), (food(), before));
    let live = "SELECT id FROM rule WHERE deleted = 0 UNION ALL SELECT id FROM rule_condition
                WHERE deleted = 0 UNION ALL SELECT id FROM rule_action WHERE deleted = 0";
    assert!(env.lines(live).is_empty());
    env.ok("category_delete", json!({ "input": { "id": category } }));
    let e = env.refused("rule_delete", json!({ "id": id }));
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[test]
fn c14_a_category_a_rule_uses_is_not_deleted_and_the_message_says_why() {
    let mut env = Env::new("c14");
    let category = id_of(&env.ok(
        "category_create",
        json!({ "input": { "kind": "expense", "name": "Usada" } }),
    ));
    env.rule("farmacia", to(&category));
    let e = env.refused("category_delete", json!({ "input": { "id": category } }));
    assert!(
        e.message.contains("rules") && e.message.contains("imports"),
        "{e}"
    );
}

#[test]
fn c15_the_change_log_keeps_a_rule_of_this_mac_private() {
    let mut env = Env::new("c15");
    for (scope, label) in [("device", "private"), ("household", "household")] {
        let id = env.save(with(rule("x", to(&food())), "scope", json!(scope)));
        env.save(with(
            with(rule("y", to(&delivery())), "scope", json!(scope)),
            "id",
            json!(id),
        ));
        env.ok("rule_delete", json!({ "id": id }));
        let logged = env.lines(&format!(
            "SELECT DISTINCT entity || '|' || visibility FROM change_log
             WHERE entity_id = '{id}'
                OR entity_id IN (SELECT id FROM rule_condition WHERE rule_id = '{id}')
                OR entity_id IN (SELECT id FROM rule_action WHERE rule_id = '{id}')
             ORDER BY 1"
        ));
        let expected = ["rule_action", "rule_condition", "rule"].map(|t| format!("{t}|{label}"));
        assert_eq!(logged, expected);
    }
}

// ───────────────────────────── crear regla ─────────────────────────────

#[test]
fn c16_a_rule_from_a_personal_account_starts_on_this_mac_only() {
    let mut env = Env::new("c16");
    let mine = env.account("Mía", "personal", "shared_full");
    let private = env.account("Privada", "personal", "private");
    let propose = |env: &mut Env, input: Value| {
        let log = env.log_len();
        let proposal = env.ok("rule_propose", json!({ "input": input }));
        assert_eq!(env.log_len(), log, "it wrote something");
        proposal
    };
    for (account, scope) in [
        (env.joint.clone(), "household"),
        (mine, "device"),
        (private, "device"),
    ] {
        let entry = env.tx("expense", &account, &food(), "FARMACIA SUR 12", "5.000");
        let p = propose(&mut env, json!({ "type": "entry", "entryId": entry }));
        assert_eq!(p["scope"], scope);
        assert_eq!(
            (&p["texts"], &p["categoryId"]),
            (&json!(["FARMACIA SUR"]), &json!(food()))
        );

        env.sql(
            "DELETE FROM import_row; DELETE FROM import_batch_local; DELETE FROM import_batch;",
        );
        env.review(&account);
        let row = env.row(1, "FARMACIA SUR 12", "");
        let p = propose(&mut env, json!({ "type": "row", "rowId": row }));
        assert_eq!(
            (&p["scope"], &p["categoryId"]),
            (&json!(scope), &Value::Null)
        );
    }
    assert!(env.list().is_empty());
}

/// The row's account, else its label's, else the review's; while none is known, the text may be
/// private.
#[test]
fn c16_a_rows_own_account_or_its_labels_comes_before_the_reviews() {
    let mut env = Env::new("c16b");
    let private = env.account("Privada", "personal", "private");
    env.review(&env.joint.clone());
    env.sql(&format!(
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,account_id)
             VALUES ('{REVIEW}','mia','expense','Mía','expense','{private}');"
    ));
    let label = |part: &str| format!(", source_category = 'MÍA', sheet_part = '{part}'");
    let own = format!(", account_id = '{}'", env.joint);
    let rows = [
        (format!(", account_id = '{private}'"), "device"),
        (label("expense"), "device"),
        (label("expense") + &own, "household"),
        (label("income"), "household"),
        (String::new(), "household"),
    ];
    let mut ids = Vec::new();
    for ((set, scope), n) in rows.iter().zip(1..) {
        let row = env.row(n, "FARMACIA", set);
        let input = json!({ "input": { "type": "row", "rowId": row } });
        assert_eq!(env.ok("rule_propose", input)["scope"], *scope, "row {n}");
        ids.push(row);
    }
    let mut on_private = rule("privada", note("mía"));
    on_private["conditions"] = json!([{ "type": "account", "accountId": private }]);
    let input = with(on_private, "reviewId", json!(REVIEW));
    let saved = env.ok("rule_save", json!({ "input": input }));
    assert_eq!(saved["reviewRowsChanged"], 2);
    let filled = env.lines("SELECT id FROM import_row WHERE memo = 'mía' ORDER BY row_no");
    assert_eq!(filled, ids[..2]);

    env.sql("UPDATE import_batch SET account_id = NULL");
    let input = json!({ "input": { "type": "row", "rowId": ids[4] } });
    assert_eq!(env.ok("rule_propose", input)["scope"], "device");
}

/// Either side of a transfer may be the one that is private.
#[test]
fn c16_a_transfer_with_a_private_side_starts_on_this_mac_only() {
    let mut env = Env::new("c16c");
    let private = env.account("Privada", "personal", "private");
    let other = env.account("Otra", "household", "shared_full");
    let joint = env.joint.clone();
    for (from, to, scope) in [
        (&joint, &private, "device"),
        (&private, &joint, "device"),
        (&joint, &other, "household"),
    ] {
        let input = json!({ "type": "transfer", "fromAccountId": from, "toAccountId": to,
                            "amount": clp("1.000"), "date": "2026-12-10", "description": "TRASPASO" });
        let entry = id_of(&env.ok("tx_create", json!({ "input": input })));
        let input = json!({ "input": { "type": "entry", "entryId": entry } });
        assert_eq!(env.ok("rule_propose", input)["scope"], scope);
    }
}

#[test]
fn c18_covered_only_when_the_rules_already_give_that_category() {
    let mut env = Env::new("c18");
    let tx = env.spend(&food(), "FARMACIA SUR 12");
    let covered = |env: &mut Env| {
        let input = json!({ "input": { "type": "entry", "entryId": tx } });
        env.ok("rule_propose", input)["isCovered"]
            .as_bool()
            .unwrap()
    };
    assert!(!covered(&mut env));
    env.rule("farmacia", to(&food()));
    assert!(covered(&mut env));
    env.rule("sur", to(&delivery()));
    assert!(!covered(&mut env));

    // A row under review answers with its own category; with none, nothing is covered.
    env.review(&env.joint.clone());
    let set = |category: String| format!(", category_id = '{category}', category_source = 'user'");
    for (n, text, set, category, is_covered) in [
        (1, "SUR", set(delivery()), json!(delivery()), true),
        (2, "SUR", set(food()), json!(food()), false),
        (3, "SUR", String::new(), Value::Null, false),
        (4, "OTRA", String::new(), Value::Null, false),
    ] {
        let row = env.row(n, text, &set);
        let input = json!({ "input": { "type": "row", "rowId": row } });
        let p = env.ok("rule_propose", input);
        assert_eq!(p["categoryId"], category, "{n}");
        assert_eq!(p["isCovered"], is_covered, "{n}");
    }
}

/// DEC-537: saved as proposed, a rule with several texts covers the row it came from.
#[test]
fn c18_a_rule_with_every_proposed_text_covers_its_own_row() {
    let mut env = Env::new("c18-texts");
    env.review(&env.joint.clone());
    let set = format!(", category_id = '{}', category_source = 'user'", food());
    let row = env.row(1, "COMPRA 1234 LIDER", &set);
    let other = env.row(2, "COMPRA 1234 KIOSKO", &set);
    let ask = |row: &str| json!({ "input": { "type": "row", "rowId": row } });
    let p = env.ok("rule_propose", ask(&row));
    assert_eq!(p["texts"], json!(["COMPRA", "LIDER"]));
    assert_eq!(p["isCovered"], false);

    let texts = p["texts"].as_array().unwrap().iter();
    let conditions: Vec<Value> = texts
        .map(|t| json!({ "type": "description", "op": "contains", "text": t }))
        .collect();
    env.save(with(
        rule("x", to(&food())),
        "conditions",
        json!(conditions),
    ));
    assert_eq!(env.ok("rule_propose", ask(&row))["isCovered"], true);
    assert_eq!(env.ok("rule_propose", ask(&other))["isCovered"], false);
}

#[test]
fn c19_a_new_rule_fills_only_what_is_empty_or_suggested_in_the_review() {
    let mut env = Env::new("c19");
    env.review(&env.joint.clone());
    let other = env.rule("otra", to(&delivery()));
    let from = |source: &str| {
        format!(
            ", category_id = '{}', category_source = '{source}'",
            delivery()
        )
    };
    env.row(1, "FARMACIA 1", "");
    env.row(2, "FARMACIA 2", &from("suggested"));
    env.row(3, "FARMACIA 3", &from("file"));
    env.row(
        4,
        "FARMACIA 4",
        &format!(
            "{}, rule_id = '{other}', memo = '', status = 'cleared'",
            from("rule")
        ),
    );
    env.row(5, "FARMACIA 5", &format!("{}, memo = 'mía'", from("user")));
    env.row(6, "PANADERIA", "");
    let actions = json!([{ "type": "category", "categoryId": food() }, { "type": "memo", "text": "receta" },
                         { "type": "status", "status": "pending" }]);
    let input = with(rule("farmacia", actions), "reviewId", json!(REVIEW));
    let saved = env.ok("rule_save", json!({ "input": input }));
    let (id, food, delivery) = (id_of(&saved["rule"]), food(), delivery());
    assert_eq!(saved["reviewRowsChanged"], 4);
    assert_eq!(
        env.rows(),
        [
            format!("{food}|rule|{id}|receta|pending"),
            format!("{food}|rule|{id}|receta|pending"),
            format!("{delivery}|file|-|receta|pending"),
            format!("{delivery}|rule|{other}||cleared"),
            format!("{delivery}|user|-|mía|pending"),
            "-|-|-|-|-".to_owned(),
        ]
    );
    let without = env.ok("rule_save", json!({ "input": rule("nada", to(&food)) }));
    assert_eq!(without["reviewRowsChanged"], Value::Null);
}

#[test]
fn c20_rows_that_take_no_category_are_left_alone() {
    let mut env = Env::new("c20");
    env.review(&env.joint.clone());
    let tx = env.spend(&food(), "FARMACIA");
    let other = env.account("Otra", "household", "shared_full");
    env.row(1, "FARMACIA", ", decision = 'skip'");
    env.row(
        2,
        "FARMACIA",
        &format!(", decision = 'merge', matched_entry_id = '{tx}'"),
    );
    env.row(
        3,
        "FARMACIA",
        &format!(", decision = 'transfer', transfer_account_id = '{other}'"),
    );
    env.row(4, "FARMACIA", ", decision = 'pending'");
    env.row(5, "FARMACIA", ", decision = 'in_opening_balance'");
    env.row(
        6,
        "FARMACIA",
        &format!(", decision = 'convert', matched_entry_id = '{tx}'"),
    );
    let card = id_of(&env.ok(
        "account_create",
        json!({ "input": { "name": "Tarjeta", "kind": "credit_card", "currency": "CLP",
                "scope": "household", "visibility": "shared_full", "statementDay": 10, "dueDay": 25 } }),
    ));
    env.ok(
        "tx_create",
        json!({ "input": { "type": "installment_purchase", "accountId": card, "categoryId": food(),
                "price": clp("30.000"), "installments": 3, "installmentAmount": clp("10.000"),
                "date": "2026-12-10", "description": "FARMACIA" } }),
    );
    let cuota = &env.lines("SELECT id FROM installment ORDER BY id")[0];
    env.row(
        7,
        "FARMACIA",
        &format!(", decision = 'installment_known', installment_id = '{cuota}'"),
    );
    // One that pays a recurring item has the item's category (N-531).
    let item = id_of(&env.ok(
        "recurring_upsert",
        json!({ "input": {
            "name": "Seguro", "kind": "bill", "startDate": "2026-12-05", "amount": null,
            "template": { "type": "expense", "accountId": env.joint, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 }
        } }),
    ));
    env.row(8, "FARMACIA", &format!(", recurring_rule_id = '{item}'"));
    env.row(9, "FARMACIA", ", decision = 'installment_purchase'");
    env.row(10, "FARMACIA", ", decision = 'installment_rest'");
    // One whose item was deleted pays none.
    let deleted = id_of(&env.ok(
        "recurring_upsert",
        json!({ "input": {
            "name": "Vieja", "kind": "bill", "startDate": "2026-12-05", "amount": null,
            "template": { "type": "expense", "accountId": env.joint, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 }
        } }),
    ));
    env.row(
        11,
        "FARMACIA",
        &format!(", recurring_rule_id = '{deleted}'"),
    );
    env.ok("recurring_delete", json!({ "id": deleted }));
    let mut actions = to(&food());
    actions
        .as_array_mut()
        .unwrap()
        .push(note("receta")[0].clone());
    let input = with(rule("farmacia", actions), "reviewId", json!(REVIEW));
    let saved = env.ok("rule_save", json!({ "input": input }));
    let id = id_of(&saved["rule"]);
    assert_eq!(saved["reviewRowsChanged"], 6);
    let filled = format!("{}|rule|{id}|receta|-", food());
    let (none, only_note) = ("-|-|-|-|-", "-|-|-|receta|-");
    assert_eq!(
        env.rows(),
        [
            none,
            none,
            only_note,
            filled.as_str(),
            none,
            none,
            none,
            only_note,
            filled.as_str(),
            filled.as_str(),
            filled.as_str()
        ]
    );
}

#[test]
fn c21_a_review_that_is_not_open_refuses_the_rule() {
    let mut env = Env::new("c21");
    let id = env.rule("a", to(&food()));
    env.review(&env.joint.clone());
    let editing = with(
        with(rule("b", to(&food())), "reviewId", json!(REVIEW)),
        "id",
        json!(id),
    );
    let e = env.refused("rule_save", json!({ "input": editing }));
    assert_eq!(e.code, ErrorCode::Validation);
    env.sql("UPDATE import_batch SET status = 'committed'");
    for review in [REVIEW, NOBODY] {
        let input = with(rule("b", to(&food())), "reviewId", json!(review));
        let e = env.refused("rule_save", json!({ "input": input }));
        assert_eq!(e.code, ErrorCode::NotFound);
    }
    assert_eq!(env.names(), ["a"]);
}

#[test]
fn c22_no_rule_is_made_unless_it_is_asked_for() {
    let mut env = Env::new("c22");
    for _ in 0..3 {
        env.spend(&food(), "FARMACIA SUR");
    }
    env.enrich("FARMACIA SUR", -5_000, FileCategory::Absent);
    env.ok(
        "suggestion_ignore",
        json!({ "input": { "description": "FARMACIA SUR", "categoryId": food() } }),
    );
    assert!(env.lines("SELECT id FROM rule").is_empty());
}

// ───────────────────────────── aplicar a movimientos ─────────────────────────────

#[test]
fn c23_the_preview_lists_only_what_this_rule_decides_and_would_change() {
    let mut env = Env::new("c23");
    let changes = env.spend(&food(), "FARMACIA NORTE");
    env.spend(&delivery(), "FARMACIA NORTE");
    let by_earlier = env.spend(&food(), "FARMACIA SUR");
    env.spend(&food(), "PANADERIA");
    let mut actions = to(&delivery());
    actions
        .as_array_mut()
        .unwrap()
        .push(note("receta")[0].clone());
    let id = env.rule("farmacia", to(&delivery()));
    env.rule("sur", to(&food()));
    let p = env.preview(&id);
    assert_eq!(listed(&p), sorted(&[&changes]));
    let row = &p["rows"][0];
    assert_eq!(
        row["category"],
        json!({ "beforeId": food(), "afterId": delivery() })
    );
    assert_eq!((&row["memo"], &row["status"]), (&Value::Null, &Value::Null));
    assert_eq!(
        (&row["amount"]["display"], &row["date"], &row["description"]),
        (
            &json!("−$5.000"),
            &json!("2026-12-10"),
            &json!("FARMACIA NORTE")
        )
    );

    // The earlier rule gives the category; the note is still this one's.
    env.save(with(rule("farmacia", actions), "id", json!(id)));
    let p = env.preview(&id);
    assert_eq!(p["rows"].as_array().unwrap().len(), 3);
    let row = p["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["entryId"] == by_earlier.as_str());
    let row = row.unwrap();
    assert_eq!(row["category"], Value::Null);
    assert_eq!(row["memo"], json!({ "before": "", "after": "receta" }));
}

#[test]
fn c23_the_preview_shows_the_note_it_would_replace_and_each_kinds_sign() {
    let mut env = Env::new("c23b");
    let joint = env.joint.clone();
    let salary = seed_id("income.salary");
    let expected = [
        (env.spend(&food(), "FARMACIA"), "−$5.000"),
        (
            env.tx("refund", &joint, &food(), "FARMACIA", "3.000"),
            "+$3.000",
        ),
        (
            env.tx("income", &joint, &salary, "FARMACIA", "9.000"),
            "+$9.000",
        ),
    ];
    let first = env.rule("farmacia", note("regalo"));
    let token = env.preview(&first)["token"].clone();
    let ids = expected.each_ref().map(|(id, _)| id.as_str());
    assert_eq!(env.apply(&first, &ids, &token)["changed"], 3);
    env.ok("rule_delete", json!({ "id": first }));

    let id = env.rule("farmacia", note("receta"));
    let p = env.preview(&id);
    let rows = p["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (entry, amount) in &expected {
        let row = rows.iter().find(|r| r["entryId"] == json!(entry)).unwrap();
        assert_eq!(
            row["memo"],
            json!({ "before": "regalo", "after": "receta" })
        );
        assert_eq!(row["amount"]["display"], *amount);
    }
    assert_eq!(env.apply(&id, &ids, &p["token"])["changed"], 3);
    let memo = env.ok("tx_get", json!({ "id": ids[0] }))["memo"].clone();
    assert_eq!(memo, "receta");
    // The only value it sets is already there.
    assert!(listed(&env.preview(&id)).is_empty());
}

#[test]
fn c24_transfers_reconciled_and_cuotas_are_left_out() {
    let mut env = Env::new("c24");
    let (joint, other) = (
        env.joint.clone(),
        env.account("Otra", "household", "shared_full"),
    );
    env.ok(
        "tx_create",
        json!({ "input": { "type": "transfer", "fromAccountId": joint, "toAccountId": other,
                "amount": clp("5.000"), "date": "2026-12-10", "description": "FARMACIA" } }),
    );
    let card = id_of(&env.ok(
        "account_create",
        json!({ "input": { "name": "Tarjeta", "kind": "credit_card", "currency": "CLP",
                "scope": "household", "visibility": "shared_full", "statementDay": 10, "dueDay": 25 } }),
    ));
    env.ok(
        "tx_create",
        json!({ "input": { "type": "installment_purchase", "accountId": card, "categoryId": food(),
                "price": clp("30.000"), "installments": 3, "installmentAmount": clp("10.000"),
                "date": "2026-12-10", "description": "FARMACIA" } }),
    );
    let reconciled = env.spend(&food(), "FARMACIA");
    // Already as the rule leaves it: not counted.
    let equal = env.spend(&delivery(), "FARMACIA");
    // Its category would stay anyway, but it is reconciled: not counted as kept.
    let income = env.tx(
        "income",
        &joint,
        &seed_id("income.salary"),
        "FARMACIA",
        "9.000",
    );
    env.reconcile(&[&reconciled, &equal, &income]);
    let changes = env.spend(&food(), "FARMACIA");
    let id = env.rule("farmacia", to(&delivery()));
    let p = env.preview(&id);
    assert_eq!(listed(&p), sorted(&[&changes]));
    assert_eq!(
        (&p["reconciledCount"], &p["installmentCount"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(p["categoryKeptCount"], 0);
}

/// Editing one by hand is refused too: any of its parts locks it.
#[test]
fn c24_a_shared_expense_reconciled_on_either_side_is_only_counted() {
    let mut env = Env::new("c24b");
    let mine = env.account("Mía", "personal", "shared_full");
    let shared = id_of(&env.ok(
        "tx_create",
        json!({ "input": {
            "type": "expense", "accountId": mine, "categoryId": food(), "amount": clp("8.000"),
            "date": "2026-12-10", "description": "FARMACIA",
            "split": { "mode": "equal", "parts": [
                { "memberId": env.lines("SELECT id FROM member")[0] },
                { "newParticipantName": "Ana" }
            ] }
        } }),
    ));
    let id = env.rule("farmacia", to(&delivery()));
    let token = env.preview(&id)["token"].clone();
    env.sql(&format!(
        "INSERT INTO reconciliation (id,account_id,statement_date,statement_balance_minor,status,hlc,hlc_device)
             SELECT 'rec',id,'2026-12-31',0,'open',0,'' FROM account WHERE system_role = 'receivable';
         UPDATE posting SET status = 'reconciled', reconciliation_id = 'rec' WHERE entry_id = '{shared}'
             AND account_id IN (SELECT id FROM account WHERE system_role = 'receivable');"
    ));
    let p = env.preview(&id);
    assert_eq!((listed(&p), &p["reconciledCount"]), (vec![], &json!(1)));
    assert_eq!(env.apply(&id, &[&shared], &token)["changed"], 0);
    assert_eq!(env.category_of(&shared), food());
}

/// DEC-528: what the category leaves alone; the note and the status reach all of them.
#[test]
fn c25_income_recurring_and_shared_transactions_keep_what_they_mean() {
    let mut env = Env::new("c25");
    env.app.set_today(Some("2026-12-11")).unwrap();
    let joint = env.joint.clone();
    let mine = env.account("Mía", "personal", "shared_full");
    let salary = seed_id("income.salary");
    let income = env.tx("income", &joint, &salary, "FARMACIA", "9.000");
    let refund = env.tx("refund", &joint, &food(), "FARMACIA", "3.000");
    let plain = env.spend(&food(), "FARMACIA");
    let shared = id_of(&env.ok(
        "tx_create",
        json!({ "input": {
            "type": "expense", "accountId": mine, "categoryId": food(), "amount": clp("8.000"),
            "date": "2026-12-10", "description": "FARMACIA",
            "split": { "mode": "equal", "parts": [
                { "memberId": env.lines("SELECT id FROM member")[0] },
                { "newParticipantName": "Ana" }
            ] }
        } }),
    ));
    let bill = |name: &str| {
        json!({
            "name": name, "kind": "bill", "startDate": "2026-12-05", "amount": null,
            "template": { "type": "expense", "accountId": joint, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 }
        })
    };
    let mut pay = |name: &str| {
        let item = id_of(&env.ok("recurring_upsert", json!({ "input": bill(name) })));
        let paid = env.ok(
            "recurring_post",
            json!({ "input": { "ruleId": item, "occurrenceDate": "2026-12-05",
                               "amount": clp("7.000"), "date": "2026-12-05" } }),
        );
        (item, id_of(&paid))
    };
    let (_, paid) = pay("FARMACIA mes");
    let (stopped, paid_before) = pay("FARMACIA vieja");
    env.ok("recurring_delete", json!({ "id": stopped }));

    let set = |category: &str| json!([{ "type": "category", "categoryId": category }, { "type": "memo", "text": "receta" }]);
    let id = env.rule("farmacia", set(&delivery()));
    let p = env.preview(&id);
    let all = [&income, &refund, &plain, &shared, &paid, &paid_before].map(String::as_str);
    assert_eq!(listed(&p), sorted(&all));
    assert_eq!(p["categoryKeptCount"], 2);
    for row in p["rows"].as_array().unwrap() {
        let keeps = [&income, &paid].contains(&&text(&row["entryId"]));
        assert_eq!(row["category"].is_null(), keeps, "{row}");
        assert_eq!(row["memo"]["after"], "receta");
    }
    let split = |env: &mut Env| env.ok("tx_get", json!({ "id": shared }))["split"].clone();
    let before = split(&mut env);
    assert_eq!(env.apply(&id, &all, &p["token"])["changed"], 6);
    assert_eq!(env.category_of(&income), salary);
    assert_eq!(env.category_of(&paid), food());
    for changed in [&refund, &plain, &shared, &paid_before] {
        assert_eq!(env.category_of(changed), delivery());
    }
    assert_eq!(split(&mut env), before);
    assert_eq!(env.ok("tx_get", json!({ "id": income }))["kind"], "income");

    // An income category doesn't make a refund an income either.
    let other = seed_id("income.other");
    let to_income = env.rule("farmacia", to(&other));
    let p = env.preview(&to_income);
    assert_eq!(listed(&p), [income]);
    // Only the refund: a rule that sets an income category never matches money going out.
    assert_eq!(p["categoryKeptCount"], 1);
}

/// Deleting the item frees its payments' category, which the preview never showed.
#[test]
fn c25_a_payment_whose_item_is_deleted_after_the_preview_is_skipped() {
    let mut env = Env::new("c25b");
    env.app.set_today(Some("2026-12-11")).unwrap();
    let item = id_of(&env.ok(
        "recurring_upsert",
        json!({ "input": {
            "name": "FARMACIA mes", "kind": "bill", "startDate": "2026-12-05", "amount": null,
            "template": { "type": "expense", "accountId": env.joint, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 }
        } }),
    ));
    let paid = id_of(&env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": item, "occurrenceDate": "2026-12-05",
                           "amount": clp("7.000"), "date": "2026-12-05" } }),
    ));
    let mut actions = to(&delivery());
    actions
        .as_array_mut()
        .unwrap()
        .push(note("receta")[0].clone());
    let id = env.rule("farmacia", actions);
    let token = env.preview(&id)["token"].clone();
    env.ok("recurring_delete", json!({ "id": item }));
    let out = env.apply(&id, &[&paid], &token);
    assert_eq!((&out["changed"], &out["skipped"]), (&json!(0), &json!(1)));
    assert_eq!(env.category_of(&paid), food());
}

#[test]
fn c26_applying_changes_exactly_the_ticked_ones() {
    let mut env = Env::new("c26");
    let ids: Vec<String> = (0..3).map(|_| env.spend(&food(), "FARMACIA")).collect();
    let before = env.ok("tx_get", json!({ "id": ids[0] }));
    let actions = json!([{ "type": "category", "categoryId": delivery() }, { "type": "memo", "text": "receta" },
                         { "type": "status", "status": "pending" }]);
    let id = env.rule("farmacia", actions);
    let p = env.preview(&id);
    assert_eq!(
        p["rows"][0]["status"],
        json!({ "before": "cleared", "after": "pending" })
    );
    let log = env.log_len();
    let out = env.apply(&id, &[&ids[0], &ids[1]], &p["token"]);
    assert_eq!(
        out,
        json!({ "type": "applied", "changed": 2, "skipped": 0 })
    );
    let mut expected = before;
    expected["categoryId"] = json!(delivery());
    expected["memo"] = json!("receta");
    expected["status"] = json!("pending");
    assert_eq!(env.ok("tx_get", json!({ "id": ids[0] })), expected);
    assert_eq!(env.category_of(&ids[2]), food());
    // Category leg, note and status of two transactions.
    assert_eq!(env.log_len() - log, 6);
    assert_eq!(listed(&env.preview(&id)), sorted(&[&ids[2]]));

    let private = env.account("Privada", "personal", "private");
    let secret = env.tx("expense", &private, &food(), "FARMACIA", "5.000");
    let token = env.preview(&id)["token"].clone();
    let log = env.log_len();
    env.apply(&id, &[&secret], &token);
    let logged = env.lines("SELECT visibility FROM change_log ORDER BY rowid");
    assert_eq!(logged[log..], ["private"; 3]);
}

#[test]
fn c27_what_changed_since_the_preview_is_skipped() {
    let mut env = Env::new("c27");
    let [fine, edited, deleted, reconciled] = [(); 4].map(|()| env.spend(&food(), "FARMACIA"));
    let unlisted = env.spend(&food(), "PANADERIA");
    let id = env.rule("farmacia", to(&delivery()));
    let p = env.preview(&id);
    let joint = env.joint.clone();
    env.ok(
        "tx_update",
        json!({ "id": edited, "input": { "type": "expense", "accountId": joint, "categoryId": food(),
                "amount": clp("7.000"), "date": "2026-12-10", "description": "FARMACIA" } }),
    );
    env.ok("tx_delete", json!({ "id": deleted }));
    env.reconcile(&[&reconciled]);
    let ticked = [&*fine, &*edited, &*deleted, &*reconciled, &*unlisted];
    let out = env.apply(&id, &ticked, &p["token"]);
    assert_eq!(
        out,
        json!({ "type": "applied", "changed": 1, "skipped": 4 })
    );
    assert_eq!(env.category_of(&fine), delivery());
    for same in [&edited, &reconciled, &unlisted] {
        assert_eq!(env.category_of(same), food());
    }
}

/// Each part of a transaction counts, whichever one the rule changes.
#[test]
fn c27_a_note_or_a_split_edited_since_the_preview_is_kept() {
    let mut env = Env::new("c27b");
    let [noted, split] = [(); 2].map(|()| env.spend(&food(), "FARMACIA"));
    let id = env.rule("farmacia", note("receta"));
    let token = env.preview(&id)["token"].clone();
    let joint = env.joint.clone();
    env.ok(
        "tx_update",
        json!({ "id": noted, "input": { "type": "expense", "accountId": joint, "categoryId": food(),
                "amount": clp("5.000"), "date": "2026-12-10", "description": "FARMACIA", "memo": "mía" } }),
    );
    let later = env.raw().logged_clock().unwrap();
    env.sql(&format!(
        "INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,hlc_device)
             SELECT 's','{split}',id,5000,'CLP',{later},'a' FROM member LIMIT 1;"
    ));
    let out = env.apply(&id, &[&noted, &split], &token);
    assert_eq!((&out["changed"], &out["skipped"]), (&json!(0), &json!(2)));
    assert_eq!(env.ok("tx_get", json!({ "id": noted }))["memo"], "mía");
}

/// A token is of one rule's preview, and of this data: a restored backup is older than it.
#[test]
fn c27_a_token_of_another_preview_applies_nothing() {
    let mut env = Env::new("c27c");
    let tx = env.spend(&food(), "FARMACIA");
    let id = env.rule("farmacia", to(&delivery()));
    let other = env.rule("farmacia", note("receta"));
    let token = env.preview(&other)["token"].clone();
    let args = json!({ "input": { "ruleId": id, "entryIds": [tx], "token": token } });
    let e = env.refused("rule_apply", args);
    assert_eq!(e.fields.unwrap()["token"], "errors.field.invalid");

    let token = text(&env.preview(&id)["token"]);
    let (_, rest) = token.split_once('.').unwrap();
    let ahead = json!(format!("{}.{rest}", i64::MAX));
    let out = env.apply(&id, &[&tx], &ahead);
    assert_eq!(out, json!({ "type": "rule_changed" }));
    assert_eq!(env.category_of(&tx), food());
}

#[test]
fn c28_any_change_in_the_rules_since_the_preview_refuses_the_whole_request() {
    let mut env = Env::new("c28");
    let tx = env.spend(&food(), "FARMACIA");
    let id = env.rule("farmacia", to(&delivery()));
    let other = env.rule("otra", to(&food()));
    let changed = json!({ "type": "rule_changed" });
    let edit = |id: &str, name: &str| with(rule(name, to(&delivery())), "id", json!(id));
    type Change<'a> = Box<dyn Fn(&mut Env) + 'a>;
    let changes: [Change<'_>; 5] = [
        Box::new(|env| drop(env.save(edit(&id, "farmaci")))),
        Box::new(|env| drop(env.save(edit(&other, "otra2")))),
        Box::new(|env| drop(env.rule("farm", to(&food())))),
        Box::new(|env| drop(env.ok("rule_move", json!({ "input": { "id": id, "index": 0 } })))),
        Box::new(|env| drop(env.ok("rule_delete", json!({ "id": other })))),
    ];
    for change in changes {
        let token = env.preview(&id)["token"].clone();
        change(&mut env);
        let log = env.log_len();
        assert_eq!(env.apply(&id, &[&tx], &token), changed);
        assert_eq!(env.log_len(), log);
    }
    let token = env.preview(&id)["token"].clone();
    env.ok(
        "category_archive",
        json!({ "input": { "id": delivery(), "archived": true } }),
    );
    assert_eq!(env.apply(&id, &[&tx], &token), changed);
    env.ok(
        "category_archive",
        json!({ "input": { "id": delivery(), "archived": false } }),
    );
    // An earlier rule that stops applying changes what this one decides.
    let earlier = env.account("Vieja", "household", "shared_full");
    let mut on_earlier = rule("farmacia", note("receta"));
    on_earlier["conditions"][0] = json!({ "type": "account", "accountId": earlier });
    env.save(on_earlier);
    let token = env.preview(&id)["token"].clone();
    env.sql(&format!(
        "UPDATE account SET is_archived = 1 WHERE id = '{earlier}'"
    ));
    assert_eq!(env.apply(&id, &[&tx], &token), changed);
    env.ok("rule_delete", json!({ "id": id }));
    let args = json!({ "input": { "ruleId": id, "entryIds": [tx], "token": token } });
    assert_eq!(env.refused("rule_apply", args).code, ErrorCode::NotFound);
    assert_eq!(env.category_of(&tx), food());
}

/// The usual edit keeps the name: only a part of the rule is written.
#[test]
fn c28_an_edit_of_only_an_action_or_a_condition_refuses_the_request() {
    let mut env = Env::new("c28b");
    let tx = env.spend(&food(), "FARMACIA SUR");
    let id = env.rule("farmacia", to(&delivery()));
    let housing = seed_id("expense.fixed.housing");
    let action = with(rule("farmacia", to(&housing)), "id", json!(id));
    let mut condition = action.clone();
    condition["conditions"][0]["text"] = json!("sur");
    for edit in [action, condition] {
        let token = env.preview(&id)["token"].clone();
        env.save(edit);
        let out = env.apply(&id, &[&tx], &token);
        assert_eq!(out, json!({ "type": "rule_changed" }));
    }
    assert_eq!(env.category_of(&tx), food());
}

/// The first change after restoring a backup is newer than the preview; the restored rule is not.
#[test]
fn c28_a_preview_from_before_restoring_a_backup_applies_nothing() {
    let mut env = Env::new("c28c");
    let tx = env.spend(&food(), "FARMACIA");
    let id = env.rule("farmacia", to(&seed_id("expense.fixed.housing")));
    let folder = env.dir.join("respaldo");
    std::fs::create_dir(&folder).unwrap();
    let passphrase = "una frase larga inventada";
    let input = json!({ "folder": folder, "passphrase": passphrase });
    let made = env.ok("backup_create", json!({ "input": input }));
    env.save(with(rule("farmacia", to(&delivery())), "id", json!(id)));
    let token = env.preview(&id)["token"].clone();
    let path = folder.join(text(&made["fileName"]));
    let input = json!({ "path": path, "passphrase": passphrase });
    env.ok("backup_restore", json!({ "input": input }));
    env.spend(&food(), "OTRA");
    let out = env.apply(&id, &[&tx], &token);
    assert_eq!(out, json!({ "type": "rule_changed" }));
    assert_eq!(env.category_of(&tx), food());
}

#[test]
fn c29_a_failure_halfway_writes_nothing() {
    let mut env = Env::new("c29");
    let ids: Vec<String> = (0..3).map(|_| env.spend(&food(), "FARMACIA")).collect();
    let id = env.rule("farmacia", to(&delivery()));
    let p = env.preview(&id);
    // Only the database can fail here: with one place for the category, the second write does.
    env.sql(&format!(
        "CREATE UNIQUE INDEX stop ON posting(category_id) WHERE category_id = '{}'",
        delivery()
    ));
    let log = env.log_len();
    let ticked: Vec<&str> = ids.iter().map(String::as_str).collect();
    let args = json!({ "input": { "ruleId": id, "entryIds": ticked, "token": p["token"] } });
    env.call("rule_apply", args).unwrap_err();
    assert_eq!(env.log_len(), log);
    for id in &ids {
        assert_eq!(env.category_of(id), food());
    }
}

// ───────────────────────────── ignored suggestions ─────────────────────────────

/// Past transactions whose texts share only `word`: "CADENA locala", "CADENA localb"…
fn spend_at(env: &mut Env, word: &str, category: &str, branches: std::ops::Range<u8>) {
    for n in branches {
        env.spend(category, &format!("{word} local{}", char::from(b'a' + n)));
    }
}

/// DEC-529: the last two with the same text decide.
#[test]
fn c30_the_last_two_with_the_same_text_decide() {
    let mut env = Env::new("c30");
    env.spend(&food(), "FARMACIA SUR 0123");
    assert_eq!(env.suggested("FARMACIA SUR"), None, "one is not enough");
    env.spend(&food(), "Súr farmacia 9");
    // Numbers, case, accents and the order of the words don't matter.
    assert_eq!(env.suggested("fármacia  sur 777"), Some(food()));
    assert_eq!(env.suggested("PANADERIA"), None, "a new shop");
    assert_eq!(env.suggested("FARMACIA NORTE"), None, "another text");
    assert_eq!(env.suggested("0123 45"), None, "no words");

    // Only the last two: an older one doesn't count, by date and not by when it was written.
    let older = env.spend(&delivery(), "FARMACIA SUR");
    env.sql(&format!(
        "UPDATE journal_entry SET entry_date = '2026-01-01' WHERE id = '{older}'"
    ));
    assert_eq!(env.suggested("FARMACIA SUR"), Some(food()));
    // They differ: nothing, though the word alone would say food.
    spend_at(&mut env, "FARMACIA", &food(), 0..18);
    env.spend(&delivery(), "FARMACIA SUR");
    assert_eq!(env.suggested("FARMACIA OTRA"), Some(food()));
    assert_eq!(env.suggested("FARMACIA SUR"), None);
}

/// DEC-529: with fewer than two of the same text, words seen in 5 or more, 90% in one category.
#[test]
fn c30_words_decide_when_the_text_is_new() {
    let mut env = Env::new("c30b");
    spend_at(&mut env, "CADENA", &food(), 0..4);
    assert_eq!(env.suggested("CADENA NUEVA"), None, "four");
    spend_at(&mut env, "CADENA", &food(), 4..5);
    assert_eq!(env.suggested("CADENA NUEVA"), Some(food()), "five");
    // One of the same text is still fewer than two.
    assert_eq!(env.suggested("CADENA locala"), Some(food()));
    // At least half of its words (DEC-532).
    assert_eq!(env.suggested("CADENA FARMACIA NUEVA"), None, "one of three");

    spend_at(&mut env, "CADENA", &delivery(), 5..6);
    assert_eq!(env.suggested("CADENA NUEVA"), None, "5 of 6");
    spend_at(&mut env, "CADENA", &food(), 6..9);
    assert_eq!(env.suggested("CADENA NUEVA"), None, "8 of 9");
    spend_at(&mut env, "CADENA", &food(), 9..10);
    assert_eq!(env.suggested("CADENA NUEVA"), Some(food()), "9 of 10");

    // Every word that counts has to agree; one that doesn't count is no obstacle.
    for n in 0..5 {
        env.spend(
            &delivery(),
            &format!("REPARTO zona{}", char::from(b'a' + n)),
        );
    }
    assert_eq!(env.suggested("REPARTO NUEVO"), Some(delivery()));
    assert_eq!(env.suggested("CADENA REPARTO"), None);
    for n in 0..6 {
        let category = if n % 2 == 0 { food() } else { delivery() };
        env.spend(&category, &format!("COMPRA tipo{}", char::from(b'a' + n)));
    }
    assert_eq!(env.suggested("COMPRA NUEVA"), None);
    assert_eq!(env.suggested("COMPRA REPARTO"), Some(delivery()));
}

#[test]
fn c31_a_correction_changes_later_suggestions() {
    let mut env = Env::new("c31");
    let first = env.spend(&food(), "FARMACIA SUR");
    let second = env.spend(&food(), "FARMACIA SUR");
    assert_eq!(env.suggested("FARMACIA SUR"), Some(food()));
    let correct = |env: &mut Env, id: &str| {
        let input = json!({ "type": "expense", "accountId": env.joint, "categoryId": delivery(),
                            "amount": clp("5.000"), "date": "2026-12-10",
                            "description": "FARMACIA SUR" });
        env.ok("tx_update", json!({ "id": id, "input": input }));
    };
    correct(&mut env, &second);
    assert_eq!(env.suggested("FARMACIA SUR"), None, "one stops it");
    correct(&mut env, &first);
    assert_eq!(
        env.suggested("FARMACIA SUR"),
        Some(delivery()),
        "two change it"
    );
    env.ok("tx_delete", json!({ "id": second }));
    assert_eq!(
        env.suggested("FARMACIA SUR"),
        None,
        "a deleted one teaches nothing"
    );
}

#[test]
fn c32_each_direction_learns_from_its_own_and_nothing_archived_is_suggested() {
    let mut env = Env::new("c32");
    let joint = env.joint.clone();
    let salary = seed_id("income.salary");
    env.spend(&food(), "TIENDA SUR");
    env.spend(&food(), "TIENDA SUR");
    assert_eq!(env.suggested_on(&joint, "TIENDA SUR", 5_000), None);
    // A refund is money in, under an expense category.
    env.tx("refund", &joint, &delivery(), "TIENDA SUR", "1.000");
    env.tx("refund", &joint, &delivery(), "TIENDA SUR", "1.000");
    assert_eq!(
        env.suggested_on(&joint, "TIENDA SUR", 5_000),
        Some(delivery())
    );
    env.tx("income", &joint, &salary, "EMPRESA", "9.000");
    env.tx("income", &joint, &salary, "EMPRESA", "9.000");
    assert_eq!(env.suggested_on(&joint, "EMPRESA", 9_000), Some(salary));
    assert_eq!(env.suggested("EMPRESA"), None);
    assert_eq!(env.suggested("TIENDA SUR"), Some(food()));

    env.ok(
        "category_archive",
        json!({ "input": { "id": food(), "archived": true } }),
    );
    assert_eq!(env.suggested("TIENDA SUR"), None);
}

/// DEC-529: what the partner can't see doesn't show up in what they can.
#[test]
fn c33_a_fully_shared_account_learns_only_from_fully_shared_ones() {
    let mut env = Env::new("c33");
    let joint = env.joint.clone();
    let private = env.account("Mía", "personal", "private");
    let summary = env.account("Resumen", "personal", "shared_summary");
    let shared = env.account("Compartida", "personal", "shared_full");
    let spend = |env: &mut Env, account: &str, category: &str, text: &str| {
        env.tx("expense", account, category, text, "5.000");
        env.tx("expense", account, category, text, "5.000");
    };
    spend(&mut env, &private, &food(), "VETERINARIA");
    spend(&mut env, &summary, &food(), "LIBRERIA");
    spend(&mut env, &shared, &food(), "FERRETERIA");
    let on = |env: &Env, account: &str, text: &str| env.suggested_on(account, text, -5_000);
    for hidden in ["VETERINARIA", "LIBRERIA"] {
        for account in [&joint, &shared] {
            assert_eq!(on(&env, account, hidden), None, "{hidden}");
        }
        for account in [&private, &summary] {
            assert_eq!(on(&env, account, hidden), Some(food()), "{hidden}");
        }
    }
    for account in [&joint, &shared, &private, &summary] {
        assert_eq!(on(&env, account, "FERRETERIA"), Some(food()));
    }
    // Nor does a hidden one take a suggestion away.
    env.tx("expense", &private, &delivery(), "FERRETERIA", "5.000");
    assert_eq!(on(&env, &joint, "FERRETERIA"), Some(food()));
    assert_eq!(on(&env, &private, "FERRETERIA"), None);
}

#[test]
fn c34_an_ignored_suggestion_is_not_made_again_for_that_text() {
    let mut env = Env::new("c34");
    env.spend(&food(), "FARMACIA SUR");
    env.spend(&food(), "FARMACIA SUR");
    // By its words it would be delivery: 18 of 20.
    spend_at(&mut env, "FARMACIA", &delivery(), 0..18);
    assert_eq!(env.suggested("FARMACIA SUR 12"), Some(food()));
    assert_eq!(env.suggested("FARMACIA NORTE"), Some(delivery()));

    env.review(&env.joint.clone());
    let from = |category: &str, source: &str| {
        format!(", category_id = '{category}', category_source = '{source}'")
    };
    env.row(1, "FARMACIA SUR 1", &from(&food(), "suggested"));
    env.row(2, "Farmacia Súr 22", &from(&food(), "suggested"));
    env.row(3, "FARMACIA SUR 3", &from(&food(), "user"));
    env.row(4, "FARMACIA SUR 4", &from(&delivery(), "suggested"));
    env.row(5, "FARMACIA NORTE", &from(&food(), "suggested"));
    // A review that is no longer open keeps what it says.
    let closed = "00000000-0000-7000-8000-0000000000b2";
    env.sql(&format!(
        "INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
             VALUES ('{closed}','{}','y.csv','01','mapping','discarded','2026-12-11',0,'');
         INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,currency_code,category_id,category_source)
             VALUES ('closed','{closed}',9,'2026-12-10','FARMACIA SUR',-5000,'CLP','{}','suggested');",
        env.joint,
        food()
    ));
    let ignore = json!({ "input": { "description": "FARMACIA SUR 1", "categoryId": food() } });
    env.ok("suggestion_ignore", ignore);
    let (food, delivery) = (food(), delivery());
    assert_eq!(
        env.rows(),
        [
            "-|-|-|-|-".to_owned(),
            "-|-|-|-|-".to_owned(),
            format!("{food}|user|-|-|-"),
            format!("{delivery}|suggested|-|-|-"),
            format!("{food}|suggested|-|-|-"),
            format!("{food}|suggested|-|-|-"),
        ]
    );

    for text in [
        "FARMACIA SUR",
        "FARMACIA SUR 999",
        "fármacia súr",
        "SUR FARMACIA",
    ] {
        assert_eq!(env.suggested(text), None, "{text}");
    }
    assert_eq!(env.suggested("FARMACIA NORTE"), Some(delivery));
    let id = id_of(&env.ok("suggestion_ignored_list", json!({}))[0]);
    env.ok("suggestion_restore", json!({ "id": id }));
    assert_eq!(env.suggested("FARMACIA SUR"), Some(food));
}

/// DEC-532: many files write N for Ñ, in what rules, suggestions and ignored texts compare.
#[test]
fn c34_enye_and_n_are_the_same_letter_in_a_description() {
    let mut env = Env::new("c34b");
    env.spend(&food(), "COMPAÑIA NUEVA");
    env.spend(&food(), "COMPANIA NUEVA");
    assert_eq!(env.suggested("Compañía nueva 3"), Some(food()));
    let ignore = json!({ "input": { "description": "COMPANIA NUEVA", "categoryId": food() } });
    env.ok("suggestion_ignore", ignore);
    assert_eq!(env.suggested("COMPAÑIA NUEVA"), None);

    let id = env.rule("compañía", to(&delivery()));
    let p = env.preview(&id);
    assert_eq!(p["rows"].as_array().unwrap().len(), 2);
}

#[test]
fn c30_a_purchase_with_interest_teaches_and_proposes_its_prices_category() {
    let mut env = Env::new("c30-interest");
    let card = id_of(&env.ok(
        "account_create",
        json!({ "input": { "name": "Tarjeta", "kind": "credit_card", "currency": "CLP",
                "scope": "household", "visibility": "shared_full", "statementDay": 10, "dueDay": 25 } }),
    ));
    let mut buy = || {
        let input = json!({ "type": "installment_purchase", "accountId": card, "categoryId": food(),
            "price": clp("30.000"), "installments": 3, "installmentAmount": clp("11.000"),
            "interestCategoryId": delivery(), "date": "2026-12-10", "description": "MUEBLERIA" });
        id_of(&env.ok("tx_create", json!({ "input": input })))
    };
    let entry = buy();
    buy();
    assert_eq!(env.suggested("MUEBLERIA"), Some(food()));
    let input = json!({ "input": { "type": "entry", "entryId": entry } });
    assert_eq!(env.ok("rule_propose", input)["categoryId"], json!(food()));
}

/// Merging moves what was ignored too (docs/03), and no open row keeps showing it.
#[test]
fn c34_after_a_merge_no_open_row_shows_an_ignored_suggestion() {
    let mut env = Env::new("c34c");
    env.review(&env.joint.clone());
    let new = |env: &mut Env, name: &str| {
        let input = json!({ "kind": "expense", "name": name });
        id_of(&env.ok("category_create", json!({ "input": input })))
    };
    let (from, into) = (new(&mut env, "Desde"), new(&mut env, "Hasta"));
    let set = |category: &str, source: &str| {
        format!(", category_id = '{category}', category_source = '{source}'")
    };
    for (text, category) in [("FARMACIA SUR", &into), ("LUZ", &from)] {
        let input = json!({ "description": text, "categoryId": category });
        env.ok("suggestion_ignore", json!({ "input": input }));
    }
    env.row(1, "FARMACIA SUR 12", &set(&from, "suggested"));
    env.row(2, "LUZ 3", &set(&into, "suggested"));
    env.row(3, "FARMACIA SUR 12", &set(&from, "user"));
    env.row(4, "PANADERIA", &set(&from, "suggested"));
    env.ok(
        "category_delete",
        json!({ "input": { "id": from, "mergeIntoId": into } }),
    );
    assert_eq!(
        env.rows(),
        [
            "-|-|-|-|-".to_owned(),
            "-|-|-|-|-".to_owned(),
            format!("{into}|user|-|-|-"),
            format!("{into}|suggested|-|-|-"),
        ]
    );
}

#[test]
fn c35_an_ignored_text_is_shown_with_every_word_compared() {
    let mut env = Env::new("c35b");
    for text in ["ARRIENDO 5 MARZO 2026", "ARRIENDO 5 ABRIL 2026"] {
        let input = json!({ "description": text, "categoryId": food() });
        env.ok("suggestion_ignore", json!({ "input": input }));
    }
    let list = env.ok("suggestion_ignored_list", json!({}));
    let mut shown: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|i| text(&i["text"]))
        .collect();
    shown.sort();
    assert_eq!(shown, ["ARRIENDO ABRIL", "ARRIENDO MARZO"]);
    // Nothing is ever suggested for a text without words.
    let input = json!({ "description": "0012345678", "categoryId": food() });
    let e = env.refused("suggestion_ignore", json!({ "input": input }));
    assert_eq!(e.fields.unwrap()["description"], "errors.field.required");
}

#[test]
fn c35_an_ignored_suggestion_is_listed_and_can_be_allowed_again() {
    let mut env = Env::new("c35");
    let ignore = json!({ "input": { "description": "FARMACIA SUR 12", "categoryId": food() } });
    env.ok("suggestion_ignore", ignore.clone());
    env.ok("suggestion_ignore", ignore);
    let listed = env.ok("suggestion_ignored_list", json!({}));
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(
        (&listed[0]["text"], &listed[0]["categoryId"]),
        (&json!("FARMACIA SUR"), &json!(food()))
    );
    env.ok("suggestion_restore", json!({ "id": listed[0]["id"] }));
    assert_eq!(env.ok("suggestion_ignored_list", json!({})), json!([]));
}

#[test]
fn c36_suggestions_leave_nothing_to_sync() {
    let mut env = Env::new("c36");
    env.spend(&food(), "FARMACIA SUR");
    let log = env.log_len();
    env.enrich("FARMACIA SUR", -5_000, FileCategory::Absent);
    let ignore = json!({ "input": { "description": "FARMACIA SUR", "categoryId": food() } });
    env.ok("suggestion_ignore", ignore);
    let id = id_of(&env.ok("suggestion_ignored_list", json!({}))[0]);
    env.ok("suggestion_restore", json!({ "id": id }));
    assert_eq!(env.log_len(), log);
}

// ───────────────────────────── remembered categories ─────────────────────────────

/// A "Hogar" and a "Solo en este Mac" format with remembered names; answers the ids' prefix.
fn mappings(env: &Env, savings: &str) -> impl Fn(u32) -> String + use<> {
    let id = |n: u32| format!("00000000-0000-7000-8000-00000000c{n:03}");
    let salary = seed_id("income.salary");
    env.sql(&format!(
        "INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device) VALUES
             ('ph','Banco','csv','mapping','{{}}','household',1,'a'), ('pw','Planilla','xlsx','workbook',NULL,'household',1,'a'),
             ('pd','Mac','xlsx','workbook',NULL,'device',1,'a');
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,sheet_part,category_id,account_id,hlc,hlc_device) VALUES
             ('{}','ph','varios','Varios','charges',NULL,'{food}',NULL,1,'a'),
             ('{}','ph','varios','Varios','credits',NULL,'{food}',NULL,1,'a'),
             ('{}','ph','super','Súper','both',NULL,'{food}',NULL,1,'a'),
             ('{}','pw','sueldo','Sueldo','both','income','{salary}',NULL,1,'a'),
             ('{}','pw','ahorro','Ahorro','both','savings',NULL,'{savings}',1,'a'),
             ('{}','pd','ahorro','Ahorro','both','savings',NULL,'{savings}',1,'a');",
        id(1), id(2), id(3), id(4), id(5), id(6), food = food(),
    ));
    id
}

fn savings(env: &mut Env, name: &str, scope: &str, visibility: &str) -> String {
    let input = json!({ "name": name, "kind": "savings", "currency": "CLP",
                        "scope": scope, "visibility": visibility });
    id_of(&env.ok("account_create", json!({ "input": input })))
}

#[test]
fn c37_remembered_names_are_listed_with_side_part_and_target() {
    let mut env = Env::new("c37");
    let account = savings(&mut env, "Ahorro", "household", "shared_full");
    let id = mappings(&env, &account);
    env.sql(&format!(
        "UPDATE import_category_mapping SET deleted = 1 WHERE id = '{}';
         UPDATE import_profile SET deleted = 1 WHERE id = 'pd';",
        id(3)
    ));
    let list = env.ok("import_mapping_list", json!({}));
    let rows = list.as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let find = |n| rows.iter().find(|r| r["id"] == id(n)).unwrap();
    assert_eq!(
        *find(1),
        json!({ "id": id(1), "profileId": "ph", "name": "Varios", "appliesTo": "charges", "part": null,
                "target": { "type": "category", "categoryId": food() } })
    );
    assert_eq!(find(5)["part"], "savings");
    assert_eq!(
        find(5)["target"],
        json!({ "type": "account", "accountId": account })
    );
}

#[test]
fn c38_a_remembered_name_takes_only_what_fits_it() {
    let mut env = Env::new("c38");
    let shared = savings(&mut env, "Ahorro", "household", "shared_full");
    let another = savings(&mut env, "Otro ahorro", "household", "shared_full");
    let private = savings(&mut env, "Secreto", "personal", "private");
    let archived = savings(&mut env, "Vieja", "household", "shared_full");
    let summary = savings(&mut env, "Resumen", "personal", "shared_summary");
    let fund = savings(&mut env, "Fondo", "household", "shared_full");
    env.sql(&format!(
        "UPDATE account SET is_archived = 1 WHERE id = '{archived}';
         UPDATE account SET kind = 'investment' WHERE id = '{fund}';"
    ));
    let id = mappings(&env, &shared);
    let (salary, checking) = (seed_id("income.salary"), env.joint.clone());
    let category = |id: &str| json!({ "type": "category", "categoryId": id });
    let account = |id: &str| json!({ "type": "account", "accountId": id });
    for (n, target, fits) in [
        (1, category(&delivery()), true),
        (1, category(&salary), false),
        (1, account(&shared), false),
        (2, category(&salary), true),
        (2, category(&delivery()), true),
        (3, category(&salary), false),
        (4, category(&food()), false),
        (4, category(&salary), true),
        (5, account(&another), true),
        (5, account(&fund), true),
        (5, account(&archived), false),
        (5, account(&checking), false),
        (5, account(&private), false),
        (5, account(&summary), false),
        (5, category(&food()), false),
        (6, account(&private), true),
    ] {
        let args = json!({ "input": { "id": id(n), "target": target } });
        if fits {
            assert_eq!(
                env.ok("import_mapping_update", args)["target"],
                target,
                "{n}"
            );
            let stored = env.ok("import_mapping_list", json!({}));
            let mut stored = stored.as_array().unwrap().iter();
            let stored = stored.find(|m| m["id"] == id(n)).unwrap();
            assert_eq!(stored["target"], target, "{n}");
        } else {
            let e = env.refused("import_mapping_update", args);
            assert_eq!(e.code, ErrorCode::Validation, "{n} {target}");
        }
    }
    env.ok(
        "category_archive",
        json!({ "input": { "id": food(), "archived": true } }),
    );
    let args = json!({ "input": { "id": id(1), "target": category(&food()) } });
    env.refused("import_mapping_update", args);

    // What is remembered for a format of this Mac stays private.
    env.ok("import_mapping_delete", json!({ "id": id(6) }));
    for (n, label) in [(1, "household"), (6, "private")] {
        let logged = env.lines(&format!(
            "SELECT DISTINCT visibility FROM change_log WHERE entity_id = '{}'",
            id(n)
        ));
        assert_eq!(logged, [label], "{n}");
    }
}

#[test]
fn c39_forgetting_a_name_changes_no_transaction_or_row() {
    let mut env = Env::new("c39");
    let account = savings(&mut env, "Ahorro", "household", "shared_full");
    let id = mappings(&env, &account);
    env.review(&account);
    env.row(
        1,
        "SUPER",
        &format!(", category_id = '{}', category_source = 'file'", food()),
    );
    let (tx, rows) = (env.spend(&food(), "SUPER"), env.rows());
    env.ok("import_mapping_delete", json!({ "id": id(3) }));
    assert_eq!(
        env.ok("import_mapping_list", json!({}))
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert_eq!((env.category_of(&tx), env.rows()), (food(), rows));
    let e = env.refused("import_mapping_delete", json!({ "id": id(3) }));
    assert_eq!(e.code, ErrorCode::NotFound);
}

// ───────────────────────────── abuse and limits ─────────────────────────────

#[test]
fn c40_a_bad_expression_is_refused_and_not_repeated() {
    let mut env = Env::new("c40");
    let long = "a".repeat(201);
    for (pattern, reason) in [
        ("(secreto", "invalid"),
        (long.as_str(), "tooLong"),
        (r"((\w{50}){50}){50}", "invalid"),
    ] {
        let mut input = rule("x", to(&food()));
        input["conditions"][0] = json!({ "type": "description", "op": "matches", "text": pattern });
        let e = env.refused("rule_save", json!({ "input": input }));
        let shown = format!("{e:?} {e}");
        assert!(!shown.contains(pattern), "{reason}");
        let fields = e.fields.unwrap();
        assert_eq!(
            fields["conditions.0.text"],
            format!("errors.field.{reason}")
        );
    }
}

#[test]
fn c41_texts_and_amounts_reach_no_log() {
    let mut env = Env::new("c41");
    env.review(&env.joint.clone());
    let row = env.row(1, "SECRETO", "");
    env.sql("UPDATE import_row SET amount_minor = -654321");
    let joint = env.joint.clone();
    let tx = env.tx("expense", &joint, &food(), "SECRETO", "654.321");
    let account = savings(&mut env, "SECRETO", "household", "shared_full");
    let id_of_name = mappings(&env, &account);
    env.sql("UPDATE import_category_mapping SET source_name = 'SECRETO'");
    let shown = Mutex::new(String::new());
    let log = whole_log(|| {
        let env = &mut env;
        let see = |r: Result<Value, ApiError>| {
            if let Err(e) = r {
                shown.lock().unwrap().push_str(&format!("{e:?} {e}\n"));
            }
        };
        let mut input = with(rule("SECRETO", note("SECRETO")), "reviewId", json!(REVIEW));
        input["conditions"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "type": "amount", "from": clp("0"), "to": clp("987.654") }));
        let saved = env.call("rule_save", json!({ "input": input })).unwrap();
        let id = id_of(&saved["rule"]);
        let mut bad = rule("SECRETO", to("SECRETO"));
        bad["conditions"][0] =
            json!({ "type": "description", "op": "matches", "text": "(SECRETO" });
        see(env.call("rule_save", json!({ "input": bad })));
        see(env.call("rule_list", json!({})));
        see(env.call(
            "rule_propose",
            json!({ "input": { "type": "row", "rowId": row } }),
        ));
        see(env.call(
            "rule_propose",
            json!({ "input": { "type": "entry", "entryId": tx } }),
        ));
        let p = env.preview(&id);
        assert_eq!(env.apply(&id, &[&tx], &p["token"])["changed"], 1);
        see(env.call("import_mapping_list", json!({})));
        for target in [delivery(), "SECRETO".to_owned()] {
            let target = json!({ "type": "category", "categoryId": target });
            let input = json!({ "id": id_of_name(1), "target": target });
            see(env.call("import_mapping_update", json!({ "input": input })));
        }
        see(env.call("import_mapping_delete", json!({ "id": id_of_name(1) })));
        see(env.call("import_mapping_delete", json!({ "id": "SECRETO" })));
        let ignore = json!({ "input": { "description": "SECRETO", "categoryId": food() } });
        see(env.call("suggestion_ignore", ignore));
        see(env.call(
            "suggestion_ignore",
            json!({ "input": { "description": "SECRETO", "categoryId": NOBODY } }),
        ));
        let ignored = env.call("suggestion_ignored_list", json!({})).unwrap();
        see(env.call("suggestion_restore", json!({ "id": ignored[0]["id"] })));
        see(env.call("suggestion_restore", json!({ "id": "SECRETO" })));
        see(env.call("rule_move", json!({ "input": { "id": id, "index": 9 } })));
        see(env.call("rule_delete", json!({ "id": id })));
    });
    let shown = shown.into_inner().unwrap();
    assert!(log.contains("rule_save") && !shown.is_empty());
    for private in [
        "SECRETO", "secreto", "987654", "987.654", "654321", "654.321",
    ] {
        assert!(!log.contains(private), "logged {private}");
        assert!(!shown.contains(private), "in an error: {private}");
    }
}

#[test]
fn c42_long_lists_and_texts_are_refused() {
    let mut env = Env::new("c42");
    let condition = |text: &str| json!({ "type": "description", "op": "contains", "text": text });
    let conditions = |c: Value| with(rule("x", to(&food())), "conditions", c);
    let one_of = |n: usize| {
        let texts: Vec<String> = (0..n).map(|i| format!("t{i}")).collect();
        conditions(json!([{ "type": "description_one_of", "texts": texts }]))
    };
    let joint = env.joint.clone();
    let accounts = |n: usize| {
        conditions(json!([{ "type": "account_one_of", "accountIds": vec![joint.clone(); n] }]))
    };
    for (field, reason, fits, too_much) in [
        (
            "conditions",
            "tooMany",
            conditions(json!(vec![condition("a"); 20])),
            conditions(json!(vec![condition("a"); 21])),
        ),
        ("conditions.0.texts", "tooMany", one_of(50), one_of(51)),
        (
            "conditions.0.accountIds",
            "tooMany",
            accounts(50),
            accounts(51),
        ),
        (
            "conditions.0.text",
            "tooLong",
            conditions(json!([condition(&"a".repeat(500))])),
            conditions(json!([condition(&"a".repeat(501))])),
        ),
        (
            "actions.0.text",
            "tooLong",
            rule("x", note(&"a".repeat(2_000))),
            rule("x", note(&"a".repeat(2_001))),
        ),
        (
            "name",
            "tooLong",
            with(rule("x", to(&food())), "name", json!("a".repeat(80))),
            with(rule("x", to(&food())), "name", json!("a".repeat(81))),
        ),
    ] {
        env.save(fits);
        let e = env.refused("rule_save", json!({ "input": too_much }));
        assert_eq!(e.fields.unwrap()[field], format!("errors.field.{reason}"));
    }
}

/// A word without numbers for each `i`.
fn shop(mut i: usize) -> String {
    let mut word = String::from("local");
    for _ in 0..4 {
        word.push(char::from(b'a' + u8::try_from(i % 26).unwrap()));
        i /= 26;
    }
    word
}

/// Criterion 43, measured and not asserted: no budget exists for the preview or the apply, and
/// the 1 s and 10 s of DEC-505 are the whole preparation's.
/// `cargo test --release -p mr-krabs-core --test rules_commands -- --ignored --nocapture timing`
#[test]
#[ignore = "a measurement, in release"]
fn timing_of_100_rules_on_20_000_transactions() {
    const N: usize = 20_000;
    let mut env = Env::new("timing");
    let (joint, food) = (env.joint.clone(), food());
    let mut sql = String::from("BEGIN;");
    for i in 0..N {
        let day = i % 28 + 1;
        let shop = shop(i % 5_000);
        sql.push_str(&format!(
            "INSERT INTO journal_entry (id,entry_date,kind,description,memo,hlc,hlc_device)
                 VALUES ('e{i}','2026-11-{day:02}','regular','COMERCIO {shop} SUR','',0,'');
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device)
                 VALUES ('a{i}','e{i}','account','{joint}',-5000,'CLP','cleared',0,'');
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,hlc_device)
                 VALUES ('c{i}','e{i}','category','{food}',5000,'CLP',0,'');"
        ));
    }
    env.sql(&(sql + "COMMIT;"));
    for i in 0..100 {
        env.rule(&format!("tienda {i}"), to(&food));
    }
    let timed = |what: &str, started: std::time::Instant| {
        println!("{what}: {} ms", started.elapsed().as_millis());
    };
    // No rule matches, so every line goes through all of them and the suggestions.
    for n in [500, N] {
        let started = std::time::Instant::now();
        let enricher = env.app.import_enricher().unwrap();
        timed("read the rules and 20,000 transactions", started);
        for i in 0..n {
            let description = format!("COMERCIO {} SUR {i}", shop(i));
            let enriched = enricher.enrich(&EnrichLine {
                description: &description,
                amount: Money::new(-5_000, Currency::CLP.code),
                account_id: &joint,
                date: "2026-12-10".parse().unwrap(),
                file_category: FileCategory::Absent,
            });
            assert!(enriched.category.unwrap().source == CategorySource::Suggested);
        }
        timed(&format!("with {n} lines enriched"), started);
    }
    // The dearest for a preview and an apply: expressions, and a rule that sets all it can.
    for i in 0..100 {
        let mut input = rule(&format!("expresión {i}"), to(&food));
        let pattern = format!(r"^(?:\w+ ){{1,4}}tienda ?{i}$");
        input["conditions"][0] = json!({ "type": "description", "op": "matches", "text": pattern });
        env.save(input);
    }
    let started = std::time::Instant::now();
    let enricher = env.app.import_enricher().unwrap();
    for i in 0..N {
        let description = format!("COMERCIO {} SUR {i}", shop(i));
        enricher.enrich(&EnrichLine {
            description: &description,
            amount: Money::new(-5_000, Currency::CLP.code),
            account_id: &joint,
            date: "2026-12-10".parse().unwrap(),
            file_category: FileCategory::Absent,
        });
    }
    timed("with 100 expressions more, 20,000 lines enriched", started);
    let everything = json!([{ "type": "category", "categoryId": delivery() },
                            { "type": "memo", "text": "nota" },
                            { "type": "status", "status": "pending" }]);
    let last = env.rule("comercio", everything);
    let started = std::time::Instant::now();
    let p = env.preview(&last);
    timed("preview 20,000", started);
    let ids = listed(&p);
    assert_eq!(ids.len(), N);
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let started = std::time::Instant::now();
    let out = env.apply(&last, &ids, &p["token"]);
    timed("apply 20,000", started);
    assert_eq!(out["changed"], N);
}

/// Everything `f` logs, at every level. `f` runs on its own named thread, and only that
/// thread's lines are answered.
fn whole_log(f: impl FnOnce() + Send) -> String {
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    static LOG: OnceLock<Buf> = OnceLock::new();
    let buf = LOG.get_or_init(|| {
        let buf = Buf::default();
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_thread_names(true)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buf
    });
    const THREAD: &str = "l1-log-capture";
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap();
    });
    let bytes = buf.0.lock().unwrap().clone();
    let lines = String::from_utf8(bytes).unwrap();
    lines
        .lines()
        .filter(|l| l.contains(THREAD))
        .collect::<Vec<_>>()
        .join("\n")
}
