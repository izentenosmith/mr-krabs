//! Acceptance tests for M3 slice K1 (household commands): REQ-205–REQ-209.
//! Every test acts through `commands::dispatch` on an app opened on a temp file; what was
//! persisted (legs, shares, change log) is read back through a second connection.
//! One test per brief criterion, named after it (`.workflow/brief.md`, Acceptance tests).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use serde_json::{Value, json};

/// A posting as stored: `(leg, account_id, category_id, amount_minor)`.
type Leg = (String, Option<String>, Option<String>, i64);

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-k1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let app = App::open(&path).unwrap();
        let mut env = Self { dir, path, app };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e} {:?}", e.fields))
    }
    fn err(&mut self, name: &str, args: Value) -> ApiError {
        match self.call(name, args.clone()) {
            Ok(v) => panic!("{name} {args} succeeded: {v}"),
            Err(e) => e,
        }
    }

    fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    fn exec(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    fn int(&self, sql: &str) -> i64 {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    fn texts(&self, sql: &str) -> Vec<String> {
        let raw = self.raw();
        let mut st = raw.connection().prepare(sql).unwrap();
        st.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// `(entity, entity_id)` of every change-log row, in log order.
    fn log(&self) -> Vec<(String, String)> {
        let raw = self.raw();
        let mut st = raw
            .connection()
            .prepare("SELECT entity, entity_id FROM change_log ORDER BY seq")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Everything a command could have written, to prove a refused one wrote nothing.
    fn state(&self) -> String {
        let mut out = Vec::new();
        for t in [
            "member",
            "account",
            "external_participant",
            "journal_entry",
            "posting",
            "entry_share",
            "change_log",
            "field_clock",
        ] {
            let raw = self.raw();
            let mut st = raw
                .connection()
                .prepare(&format!("SELECT * FROM {t}"))
                .unwrap();
            let cols = st.column_count();
            let mut rows: Vec<String> = st
                .query_map([], |r| {
                    Ok((0..cols)
                        .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                        .collect::<Vec<_>>()
                        .join(","))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows.sort();
            out.push(format!("{t}:{}", rows.join(";")));
        }
        out.join("|")
    }

    fn bootstrap(&mut self) -> Value {
        self.ok("app_bootstrap", json!({}))
    }
    fn me(&mut self) -> String {
        self.bootstrap()["me"]["id"].as_str().unwrap().to_owned()
    }
    fn add_partner(&mut self) -> String {
        self.ok(
            "member_add",
            json!({ "input": { "displayName": "Pareja", "color": "member_b" } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn member(&mut self, id: &str) -> Value {
        self.bootstrap()["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("member {id} not listed"))
    }
    fn account_with(&mut self, input: Value) -> String {
        self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    /// A personal checking account, owned by `owner` (omitted = me), in `currency`.
    fn personal(&mut self, name: &str, owner: Option<&str>, currency: &str) -> String {
        let mut input = json!({
            "name": name, "kind": "checking", "currency": currency, "scope": "personal"
        });
        if let Some(o) = owner {
            input["ownerMemberId"] = json!(o);
        }
        self.account_with(input)
    }
    fn household(&mut self, name: &str) -> String {
        self.account_with(json!({ "name": name, "kind": "checking", "currency": "CLP" }))
    }
    fn account(&mut self, id: &str) -> Value {
        self.ok("account_get", json!({ "id": id }))["account"].clone()
    }
    /// Every account (archived too) whose `systemRole` is `receivable`.
    fn receivables(&mut self) -> Vec<Value> {
        self.ok(
            "account_list",
            json!({ "query": { "view": "combined", "includeArchived": true } }),
        )
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["account"].clone())
        .filter(|a| a["systemRole"] == "receivable")
        .collect()
    }
    fn create(&mut self, input: Value) -> String {
        self.ok("tx_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn update(&mut self, id: &str, input: Value) -> Value {
        self.ok("tx_update", json!({ "id": id, "input": input }))
    }
    fn get(&mut self, id: &str) -> Value {
        self.ok("tx_get", json!({ "id": id }))
    }
    fn rows(&mut self, query: Value) -> Vec<Value> {
        self.ok("tx_list", json!({ "query": query }))["items"]
            .as_array()
            .unwrap()
            .clone()
    }
    fn row(&mut self, query: Value, id: &str) -> Value {
        self.rows(query)
            .into_iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id} not listed"))
    }
    /// Every live posting of the entry, sorted.
    fn legs(&self, entry: &str) -> Vec<Leg> {
        let raw = self.raw();
        let mut st = raw
            .connection()
            .prepare(
                "SELECT leg, account_id, category_id, amount_minor FROM posting \
                 WHERE entry_id = ?1 AND deleted = 0",
            )
            .unwrap();
        let mut legs: Vec<Leg> = st
            .query_map([entry], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        legs.sort();
        legs
    }
    fn live_shares(&self, entry: &str) -> i64 {
        self.int(&format!(
            "SELECT count(*) FROM entry_share WHERE entry_id = '{entry}' AND deleted = 0"
        ))
    }
    fn participants(&mut self) -> Vec<Value> {
        self.ok("participant_list", json!({}))
            .as_array()
            .unwrap()
            .clone()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn food() -> String {
    seed_id("expense.food.supermarket")
}
fn salary() -> String {
    seed_id("income.salary")
}
fn expense(account: &str, amount: &str) -> Value {
    json!({
        "type": "expense", "accountId": account, "categoryId": food(),
        "amount": clp(amount), "date": "2026-11-21", "description": "Supermercado"
    })
}
fn income(account: &str, amount: &str) -> Value {
    json!({
        "type": "income", "accountId": account, "categoryId": salary(),
        "amount": clp(amount), "date": "2026-11-21", "description": "Sueldo"
    })
}
fn with(mut v: Value, key: &str, value: Value) -> Value {
    v[key] = value;
    v
}
fn shared(account: &str, amount: &str, split: Value) -> Value {
    with(expense(account, amount), "split", split)
}
fn m(id: &str) -> Value {
    json!({ "memberId": id })
}
fn p(id: &str) -> Value {
    json!({ "participantId": id })
}
fn friend(name: &str) -> Value {
    json!({ "newParticipantName": name })
}
fn valued(mut part: Value, value: &str) -> Value {
    part["value"] = json!(value);
    part
}
fn equal(parts: Vec<Value>) -> Value {
    json!({ "mode": "equal", "parts": parts })
}
fn percent(parts: Vec<Value>) -> Value {
    json!({ "mode": "percent", "parts": parts })
}
fn fixed(parts: Vec<Value>) -> Value {
    json!({ "mode": "fixed", "parts": parts })
}
fn leg(kind: &str, account: Option<&str>, category: Option<&str>, minor: i64) -> Leg {
    (
        kind.into(),
        account.map(str::to_owned),
        category.map(str::to_owned),
        minor,
    )
}
fn sorted(mut legs: Vec<Leg>) -> Vec<Leg> {
    legs.sort();
    legs
}
/// `(memberId | participantId, minor)` of a read-back split, sorted.
fn shares(detail: &Value) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = detail["split"]["shares"]
        .as_array()
        .unwrap_or_else(|| panic!("no split in {detail}"))
        .iter()
        .map(|s| {
            let who = s["memberId"]
                .as_str()
                .or(s["participantId"].as_str())
                .unwrap()
                .to_owned();
            (who, s["amount"]["minor"].as_str().unwrap().parse().unwrap())
        })
        .collect();
    out.sort();
    out
}
fn pairs(list: &[(&str, i64)]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = list.iter().map(|(w, a)| ((*w).to_owned(), *a)).collect();
    out.sort();
    out
}
fn minor(money: &Value) -> i64 {
    money["minor"].as_str().unwrap().parse().unwrap()
}
fn field(e: &ApiError, code: ErrorCode, name: &str) {
    assert_eq!(e.code, code, "{e}");
    assert!(
        e.fields.as_ref().is_some_and(|f| f.contains_key(name)),
        "expected a field error on {name}: {e} {:?}",
        e.fields
    );
}
fn unknown() -> &'static str {
    "0190f0f0-0000-7000-8000-000000000000"
}

// ───────────────────────────── criteria ─────────────────────────────

/// AC 1 (tracer): a 50/50 expense with the partner round-trips through `tx_get`.
#[test]
fn ac01_a_shared_equal_expense_round_trips_through_tx_get() {
    let mut env = Env::new("ac01");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi cuenta", None, "CLP");
    let id = env.create(shared(&card, "30.000", equal(vec![m(&me), m(&partner)])));
    let detail = env.get(&id);
    assert_eq!(detail["split"]["mode"], "equal", "{detail}");
    assert_eq!(shares(&detail), pairs(&[(&me, 15_000), (&partner, 15_000)]));
    assert_eq!(detail["payerMemberId"], json!(me));
    assert_eq!(
        env.legs(&id),
        sorted(vec![
            leg("account", Some(&card), None, -30_000),
            leg("category", None, Some(&food()), 30_000),
        ])
    );
}

/// AC 2: `member_add` adds the partner with the free colour; my null colour becomes `member_a`.
#[test]
fn ac02_member_add_adds_the_partner_with_the_free_colour() {
    let mut env = Env::new("ac02");
    let me = env.me();
    // A household created before C0b stored no colour for me (Q-m3-contract-2 Q-2 A).
    env.exec(&format!("UPDATE member SET color = NULL WHERE id = '{me}'"));
    assert_eq!(env.bootstrap()["members"].as_array().unwrap().len(), 1);
    let added = env.ok(
        "member_add",
        json!({ "input": { "displayName": "Pareja", "color": "member_b" } }),
    );
    assert_eq!(added["displayName"], "Pareja");
    assert_eq!(added["color"], "member_b");
    let partner = added["id"].as_str().unwrap().to_owned();
    let boot = env.bootstrap();
    assert_eq!(boot["members"].as_array().unwrap().len(), 2, "{boot}");
    assert_eq!(env.member(&partner)["color"], "member_b");
    assert_eq!(env.member(&me)["color"], "member_a");
    assert_eq!(boot["me"]["id"], json!(me));
}

/// AC 3: `member_update` changes name and colour; the held colour swaps both in one write.
#[test]
fn ac03_member_update_changes_name_and_colour_and_swaps_a_held_colour() {
    let mut env = Env::new("ac03");
    let me = env.me();
    let partner = env.add_partner();
    let out = env.ok(
        "member_update",
        json!({ "input": { "id": partner, "displayName": "Ana María" } }),
    );
    assert_eq!(out["displayName"], "Ana María");
    assert_eq!(out["color"], "member_b", "omitted colour unchanged");
    let log_before = env.log().len();
    let out = env.ok(
        "member_update",
        json!({ "input": { "id": partner, "color": "member_a" } }),
    );
    assert_eq!(out["color"], "member_a");
    assert_eq!(out["displayName"], "Ana María", "omitted name unchanged");
    assert_eq!(env.member(&partner)["color"], "member_a");
    assert_eq!(
        env.member(&me)["color"],
        "member_b",
        "swapped in the same write"
    );
    let members_logged = env.log()[log_before..]
        .iter()
        .filter(|(e, _)| e == "member")
        .count();
    assert_eq!(members_logged, 2, "both members change in the swap");
}

/// AC 4: an account can be owned by the partner; omitted owner = me on create, unchanged on update.
#[test]
fn ac04_account_owner_on_create_and_update() {
    let mut env = Env::new("ac04");
    let me = env.me();
    let partner = env.add_partner();
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    let a = env.account(&theirs);
    assert_eq!(a["scope"], "personal");
    assert_eq!(a["ownerMemberId"], json!(partner));
    let mine = env.personal("Mi cuenta", None, "CLP");
    assert_eq!(env.account(&mine)["ownerMemberId"], json!(me));
    let base = json!({
        "name": "Cuenta pareja 2", "kind": "checking", "currency": "CLP", "scope": "personal"
    });
    let out = env.ok(
        "account_update",
        json!({ "id": theirs, "input": base.clone() }),
    );
    assert_eq!(out["ownerMemberId"], json!(partner), "omitted = unchanged");
    let out = env.ok(
        "account_update",
        json!({ "id": theirs, "input": with(base, "ownerMemberId", json!(me)) }),
    );
    assert_eq!(out["ownerMemberId"], json!(me));
    assert_eq!(env.account(&theirs)["ownerMemberId"], json!(me));
}

/// AC 5: percent and fixed splits store the computed shares; a non-equal split reads as fixed.
#[test]
fn ac05_percent_and_fixed_splits_store_exact_shares() {
    let mut env = Env::new("ac05");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi cuenta", None, "CLP");
    let pct = env.create(shared(
        &card,
        "30.000",
        percent(vec![valued(m(&me), "60"), valued(m(&partner), "40")]),
    ));
    let d = env.get(&pct);
    assert_eq!(shares(&d), pairs(&[(&me, 18_000), (&partner, 12_000)]));
    assert_eq!(d["split"]["mode"], "fixed");
    let fx = env.create(shared(
        &card,
        "30.000",
        fixed(vec![
            valued(m(&me), "10.000"),
            valued(m(&partner), "20.000"),
        ]),
    ));
    let d = env.get(&fx);
    assert_eq!(shares(&d), pairs(&[(&me, 10_000), (&partner, 20_000)]));
    assert_eq!(d["split"]["mode"], "fixed");
    // Fifty-fifty typed as percent reads back as equal (DEC-200 Q3).
    let half = env.create(shared(
        &card,
        "30.000",
        percent(vec![valued(m(&me), "50"), valued(m(&partner), "50")]),
    ));
    assert_eq!(env.get(&half)["split"]["mode"], "equal");
}

/// AC 6: a split with a friend posts the receivable leg and creates "Por cobrar".
#[test]
fn ac06_a_friend_split_posts_por_cobrar_and_creates_it() {
    let mut env = Env::new("ac06");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    assert!(env.receivables().is_empty());
    let id = env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&me), m(&partner), friend("Ana")]),
    ));
    let rec = env.receivables();
    assert_eq!(rec.len(), 1, "{rec:?}");
    let r = &rec[0];
    assert_eq!(r["name"], "Por cobrar");
    assert_eq!(r["kind"], "other_asset");
    assert_eq!(r["scope"], "personal");
    assert_eq!(r["ownerMemberId"], json!(me));
    assert_eq!(r["currency"], "CLP");
    let rid = r["id"].as_str().unwrap().to_owned();
    assert_eq!(
        env.legs(&id),
        sorted(vec![
            leg("account", Some(&card), None, -15_000),
            leg("category", None, Some(&food()), 10_000),
            leg("account", Some(&rid), None, 5_000),
        ])
    );
    let ps = env.participants();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0]["name"], "Ana");
    let ana = ps[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        shares(&env.get(&id)),
        pairs(&[(&me, 5_000), (&partner, 5_000), (&ana, 5_000)])
    );
}

/// AC 7: "Por cobrar" is reused per owner and currency; a friend is matched ignoring case/accents.
#[test]
fn ac07_por_cobrar_reused_per_owner_and_currency_and_friend_matched_by_name() {
    let mut env = Env::new("ac07");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let other_card = env.personal("Mi otra cuenta", None, "CLP");
    env.create(shared(&card, "15.000", equal(vec![m(&me), friend("Ana")])));
    env.create(shared(
        &other_card,
        "9.000",
        equal(vec![m(&me), friend("ána")]),
    ));
    assert_eq!(
        env.receivables().len(),
        1,
        "same owner and currency reuse it"
    );
    assert_eq!(env.participants().len(), 1, "'ána' is 'Ana'");
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    env.create(shared(
        &theirs,
        "8.000",
        equal(vec![m(&partner), friend("Ana")]),
    ));
    let usd = env.personal("Mi cuenta USD", None, "USD");
    env.create(json!({
        "type": "expense", "accountId": usd, "categoryId": food(),
        "amount": { "amount": "20,00", "currency": "USD" }, "date": "2026-11-21",
        "description": "Cena", "split": equal(vec![m(&me), friend("Ana")])
    }));
    let mut keys: Vec<(String, String)> = env
        .receivables()
        .iter()
        .map(|r| {
            (
                r["ownerMemberId"].as_str().unwrap().to_owned(),
                r["currency"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    keys.sort();
    let mut expected = vec![
        (me.clone(), "CLP".to_owned()),
        (me.clone(), "USD".to_owned()),
        (partner.clone(), "CLP".to_owned()),
    ];
    expected.sort();
    assert_eq!(keys, expected);
    assert_eq!(env.participants().len(), 1);
}

/// AC 8: `participant_list` reports `inUse`; `participant_rename` shows in `tx_get`.
#[test]
fn ac08_participant_list_and_rename() {
    let mut env = Env::new("ac08");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    let ps = env.participants();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0]["inUse"], true);
    let ana = ps[0]["id"].as_str().unwrap().to_owned();
    let out = env.ok(
        "participant_rename",
        json!({ "input": { "id": ana, "name": "Ana Pérez" } }),
    );
    assert_eq!(out["name"], "Ana Pérez");
    let detail = env.get(&id);
    let name = detail["split"]["shares"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["participantId"] == json!(ana))
        .unwrap()["participantName"]
        .clone();
    assert_eq!(name, "Ana Pérez");
    // Once its only entry is unshared, the participant is no longer in use.
    env.update(&id, expense(&card, "10.000"));
    assert_eq!(env.participants()[0]["inUse"], false);
}

/// AC 9: `split_preview` computes parts, remainder and validity, and writes nothing.
#[test]
fn ac09_split_preview_computes_and_writes_nothing() {
    let mut env = Env::new("ac09");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let before = env.state();
    let full = env.ok(
        "split_preview",
        json!({ "input": { "accountId": card, "amount": clp("30.000"),
                "split": equal(vec![m(&me), m(&partner), friend("Ana")]) } }),
    );
    assert_eq!(minor(&full["total"]), 30_000);
    let amounts: Vec<i64> = full["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| minor(&p["amount"]))
        .collect();
    assert_eq!(amounts, vec![10_000, 10_000, 10_000]);
    assert_eq!(full["parts"][2]["newParticipantName"], "Ana");
    assert_eq!(full["isValid"], true);
    assert_eq!(minor(&full["remainder"]), 0);
    assert_eq!(full["remainderKind"], Value::Null);
    let partial = env.ok(
        "split_preview",
        json!({ "input": { "accountId": card, "amount": clp("30.000"),
                "split": fixed(vec![valued(m(&me), "10.000"), valued(m(&partner), "15.000")]) } }),
    );
    assert_eq!(partial["isValid"], false);
    assert_eq!(minor(&partial["remainder"]), 5_000);
    assert_eq!(partial["remainderKind"], "missing");
    let over = env.ok(
        "split_preview",
        json!({ "input": { "accountId": card, "amount": clp("30.000"),
                "split": fixed(vec![valued(m(&me), "20.000"), valued(m(&partner), "15.000")]) } }),
    );
    assert_eq!(over["isValid"], false);
    assert_eq!(minor(&over["remainder"]), 5_000);
    assert_eq!(over["remainderKind"], "over");
    assert_eq!(env.state(), before, "a preview writes nothing");
}

/// AC 10: `tx_update` replaces the split.
#[test]
fn ac10_tx_update_replaces_the_split() {
    let mut env = Env::new("ac10");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "30.000", equal(vec![m(&me), m(&partner)])));
    env.update(
        &id,
        shared(&card, "31.000", equal(vec![m(&me), m(&partner)])),
    );
    assert_eq!(
        shares(&env.get(&id)),
        pairs(&[(&me, 15_500), (&partner, 15_500)])
    );
    // A friend joins: the receivable leg appears.
    env.update(
        &id,
        shared(
            &card,
            "30.000",
            equal(vec![m(&me), m(&partner), friend("Ana")]),
        ),
    );
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        env.legs(&id),
        sorted(vec![
            leg("account", Some(&card), None, -30_000),
            leg("category", None, Some(&food()), 20_000),
            leg("account", Some(&rid), None, 10_000),
        ])
    );
    // The friend leaves: the receivable leg goes.
    env.update(
        &id,
        shared(&card, "30.000", equal(vec![m(&me), m(&partner)])),
    );
    assert_eq!(
        env.legs(&id),
        sorted(vec![
            leg("account", Some(&card), None, -30_000),
            leg("category", None, Some(&food()), 30_000),
        ])
    );
    // Omitting `split` unshares the entry.
    let out = env.update(&id, expense(&card, "30.000"));
    assert_eq!(out["split"], Value::Null);
    assert_eq!(env.live_shares(&id), 0);
    assert_eq!(
        env.row(json!({ "view": "combined" }), &id)["isShared"],
        false
    );
    assert_eq!(env.get(&id)["payerMemberId"], Value::Null);
}

/// AC 11: list rows carry `payerMemberId`, `isShared` and `myShare` (DEC-207).
#[test]
fn ac11_tx_list_rows_carry_payer_shared_and_my_share() {
    let mut env = Env::new("ac11");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let s = env.create(shared(
        &card,
        "30.000",
        percent(vec![valued(m(&me), "60"), valued(m(&partner), "40")]),
    ));
    let plain = env.create(expense(&card, "5.000"));
    let row = env.row(json!({ "view": "combined" }), &s);
    assert_eq!(row["isShared"], true);
    assert_eq!(row["payerMemberId"], json!(me));
    assert_eq!(minor(&row["myShare"]), 18_000);
    let row = env.row(json!({ "view": "combined" }), &plain);
    assert_eq!(row["isShared"], false);
    assert_eq!(row["payerMemberId"], Value::Null);
    assert_eq!(row["myShare"], Value::Null);
}

/// AC 12: attribution round-trips; an update without it clears it.
#[test]
fn ac12_attribution_round_trips_and_clears() {
    let mut env = Env::new("ac12");
    let partner = env.add_partner();
    let acc = env.household("Cuenta común");
    let id = env.create(with(
        expense(&acc, "12.000"),
        "attributedMemberId",
        json!(partner),
    ));
    assert_eq!(env.get(&id)["attributedMemberId"], json!(partner));
    assert_eq!(
        env.row(json!({ "view": "combined" }), &id)["attributedMemberId"],
        json!(partner)
    );
    env.update(&id, expense(&acc, "12.000"));
    assert_eq!(env.get(&id)["attributedMemberId"], Value::Null);
}

/// AC 13: `memberId` filters `tx_list` and `report_spending`; without it, unchanged.
#[test]
fn ac13_member_filters_on_tx_list_and_spending() {
    let mut env = Env::new("ac13");
    let me = env.me();
    let partner = env.add_partner();
    let acc = env.household("Cuenta común");
    let theirs = env.create(with(
        expense(&acc, "12.000"),
        "attributedMemberId",
        json!(partner),
    ));
    let mine = env.create(with(
        expense(&acc, "3.000"),
        "attributedMemberId",
        json!(me),
    ));
    let none = env.create(expense(&acc, "1.000"));
    let ids: Vec<String> = env
        .rows(json!({ "view": "combined", "memberId": partner }))
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, vec![theirs.clone()]);
    let all = env.rows(json!({ "view": "combined" }));
    assert_eq!(all.len(), 3, "{all:?}");
    let _ = (mine, none);
    let spend = |env: &mut Env, member: Option<&str>| {
        let mut q = json!({ "from": "2026-11", "to": "2026-11", "view": "combined" });
        if let Some(id) = member {
            q["memberId"] = json!(id);
        }
        minor(&env.ok("report_spending", json!({ "query": q }))["total"])
    };
    assert_eq!(spend(&mut env, Some(&partner)), 12_000);
    assert_eq!(spend(&mut env, Some(&me)), 3_000);
    assert_eq!(spend(&mut env, None), 16_000);
}

/// AC 14: `account.system_role` exists; null for user accounts, `receivable` for "Por cobrar".
#[test]
fn ac14_migration_adds_system_role() {
    let mut env = Env::new("ac14");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let common = env.household("Cuenta común");
    assert_eq!(
        env.int("SELECT count(*) FROM account WHERE system_role IS NOT NULL"),
        0
    );
    assert_eq!(env.account(&card)["systemRole"], Value::Null);
    assert_eq!(env.account(&common)["systemRole"], Value::Null);
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    assert_eq!(
        env.texts("SELECT system_role FROM account WHERE system_role IS NOT NULL"),
        vec!["receivable".to_owned()]
    );
}

/// AC 15: an installment purchase can be shared (DEC-202 Q7, C0b's `split`).
#[test]
fn ac15_an_installment_purchase_can_be_shared() {
    let mut env = Env::new("ac15");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.account_with(json!({
        "name": "Visa", "kind": "credit_card", "currency": "CLP", "scope": "personal",
        "statementDay": 25, "dueDay": 5
    }));
    let created = env.ok(
        "tx_create",
        json!({ "input": {
            "type": "installment_purchase", "accountId": card, "categoryId": food(),
            "price": clp("600.000"), "installments": 6, "installmentAmount": clp("100.000"),
            "date": "2026-11-21", "description": "Refrigerador",
            "split": equal(vec![m(&me), m(&partner)])
        } }),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(
        shares(&env.get(&id)),
        pairs(&[(&me, 300_000), (&partner, 300_000)])
    );
}

/// AC 16: member edges.
#[test]
fn ac16_member_edges() {
    let mut env = Env::new("ac16");
    let me = env.me();
    let before = env.state();
    let e = env.err(
        "member_add",
        json!({ "input": { "displayName": "Pareja", "color": "member_a" } }),
    );
    field(&e, ErrorCode::Validation, "color");
    let e = env.err(
        "member_add",
        json!({ "input": { "displayName": "  ", "color": "member_b" } }),
    );
    field(&e, ErrorCode::Validation, "displayName");
    assert_eq!(env.state(), before);
    let partner = env.add_partner();
    let before = env.state();
    let e = env.err(
        "member_add",
        json!({ "input": { "displayName": "Tercero", "color": "member_b" } }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    let e = env.err(
        "member_update",
        json!({ "input": { "id": partner, "displayName": "" } }),
    );
    field(&e, ErrorCode::Validation, "displayName");
    let e = env.err(
        "member_update",
        json!({ "input": { "id": unknown(), "displayName": "X" } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound, "{e}");
    assert_eq!(env.state(), before);
    let _ = me;
}

/// AC 17: account owner edges; scope/owner change with shared entries; the receivable.
#[test]
fn ac17_account_owner_edges() {
    let mut env = Env::new("ac17");
    let me = env.me();
    let partner = env.add_partner();
    let before = env.state();
    let e = env.err(
        "account_create",
        json!({ "input": { "name": "X", "kind": "checking", "currency": "CLP",
                "scope": "household", "ownerMemberId": me } }),
    );
    field(&e, ErrorCode::Validation, "ownerMemberId");
    let e = env.err(
        "account_create",
        json!({ "input": { "name": "X", "kind": "checking", "currency": "CLP",
                "scope": "personal", "ownerMemberId": unknown() } }),
    );
    field(&e, ErrorCode::Validation, "ownerMemberId");
    assert_eq!(env.state(), before);
    let card = env.personal("Mi tarjeta", None, "CLP");
    env.create(shared(
        &card,
        "10.000",
        equal(vec![m(&me), m(&partner), friend("Ana")]),
    ));
    let base = json!({
        "name": "Mi tarjeta", "kind": "checking", "currency": "CLP", "scope": "personal"
    });
    let before = env.state();
    let e = env.err(
        "account_update",
        json!({ "id": card, "input": with(base.clone(), "ownerMemberId", json!(partner)) }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "owner change: {e}");
    let e = env.err(
        "account_update",
        json!({ "id": card, "input": with(base.clone(), "scope", json!("household")) }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "scope change: {e}");
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    let e = env.err(
        "account_update",
        json!({ "id": rid, "input": {
            "name": "Mis deudores", "kind": "other_asset", "currency": "CLP", "scope": "personal"
        } }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "receivable edit: {e}");
    assert_eq!(env.state(), before);
    // Archiving stays allowed, and an unchanged owner/scope still edits.
    env.ok(
        "account_update",
        json!({ "id": card, "input": with(base, "name", json!("Tarjeta")) }),
    );
    env.ok("account_archive", json!({ "id": card }));
    assert_eq!(env.account(&card)["isArchived"], true);
}

/// AC 18: what cannot be shared or attributed.
#[test]
fn ac18_split_and_attribution_refusals() {
    let mut env = Env::new("ac18");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let common = env.household("Cuenta común");
    let split = equal(vec![m(&me), m(&partner)]);
    let before = env.state();
    let e = env.err(
        "tx_create",
        json!({ "input": with(income(&card, "10.000"), "split", split.clone()) }),
    );
    field(&e, ErrorCode::Validation, "split");
    let e = env.err(
        "tx_create",
        json!({ "input": shared(&common, "10.000", split.clone()) }),
    );
    field(&e, ErrorCode::Validation, "split");
    let e = env.err(
        "tx_create",
        json!({ "input": with(shared(&card, "10.000", split), "attributedMemberId", json!(me)) }),
    );
    field(&e, ErrorCode::Validation, "attributedMemberId");
    let e = env.err(
        "tx_create",
        json!({ "input": with(income(&card, "10.000"), "attributedMemberId", json!(me)) }),
    );
    field(&e, ErrorCode::Validation, "attributedMemberId");
    let e = env.err(
        "tx_create",
        json!({ "input": with(expense(&card, "10.000"), "attributedMemberId", json!(unknown())) }),
    );
    field(&e, ErrorCode::Validation, "attributedMemberId");
    assert_eq!(env.state(), before);
}

/// AC 19: malformed splits are `VALIDATION` on `split`.
#[test]
fn ac19_malformed_splits_are_validation() {
    let mut env = Env::new("ac19");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let existing = env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    let ana = env.participants()[0]["id"].as_str().unwrap().to_owned();
    // The field each refusal is keyed on: a per-part error on its part (X-206).
    let bad = vec![
        ("no person", "split.parts.1", equal(vec![m(&me), json!({})])),
        (
            "two people in one part",
            "split.parts.1",
            equal(vec![
                m(&me),
                json!({ "memberId": partner, "newParticipantName": "X" }),
            ]),
        ),
        (
            "unknown member",
            "split.parts.1",
            equal(vec![m(&me), m(unknown())]),
        ),
        (
            "unknown participant",
            "split.parts.1",
            equal(vec![m(&me), p(unknown())]),
        ),
        ("duplicate", "split", equal(vec![m(&me), m(&me)])),
        (
            "friend at zero",
            "split.parts.1",
            fixed(vec![valued(m(&me), "10.000"), valued(p(&ana), "0")]),
        ),
        (
            "percent not 100",
            "split",
            percent(vec![valued(m(&me), "60"), valued(m(&partner), "30")]),
        ),
        (
            "fixed does not sum",
            "split",
            fixed(vec![valued(m(&me), "4.000"), valued(m(&partner), "5.000")]),
        ),
        (
            "not a number",
            "split.parts.0",
            percent(vec![valued(m(&me), "abc"), valued(m(&partner), "50")]),
        ),
        ("empty", "split", equal(vec![])),
    ];
    let before = env.state();
    // On create and on update alike (F35).
    for (why, key, split) in bad {
        let input = shared(&card, "10.000", split);
        for (name, args) in [
            ("tx_create", json!({ "input": input.clone() })),
            ("tx_update", json!({ "id": existing, "input": input })),
        ] {
            let e = env.err(name, args);
            assert_eq!(e.code, ErrorCode::Validation, "{name} {why}: {e}");
            assert!(
                e.fields.as_ref().is_some_and(|f| f.contains_key(key)),
                "{name} {why}: expected a field error on {key}: {e} {:?}",
                e.fields
            );
        }
    }
    assert_eq!(env.state(), before);
}

/// AC 20: an entry whose friend's share is reimbursed cannot be edited away or deleted.
#[test]
fn ac20_a_reimbursed_share_blocks_update_and_delete() {
    let mut env = Env::new("ac20");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&me), m(&partner), friend("Ana")]),
    ));
    let other = env.create(expense(&card, "5.000"));
    // K2 writes reimbursements; here the closing entry is linked by hand.
    env.exec(&format!(
        "UPDATE entry_share SET settled_entry_id = '{other}' \
         WHERE entry_id = '{id}' AND participant_id IS NOT NULL"
    ));
    let before = env.state();
    let e = env.err(
        "tx_update",
        json!({ "id": id, "input": shared(&card, "15.000", equal(vec![m(&me), m(&partner)])) }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "remove: {e}");
    let e = env.err(
        "tx_update",
        json!({ "id": id, "input": shared(&card, "18.000",
                equal(vec![m(&me), m(&partner), friend("Ana")])) }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "change: {e}");
    let e = env.err("tx_delete", json!({ "id": id }));
    assert_eq!(e.code, ErrorCode::Conflict, "delete: {e}");
    assert_eq!(env.state(), before);
}

/// AC 21: no refusal writes anything (covered per refusal in AC 16–20; here on `tx_update`).
#[test]
fn ac21_refused_updates_write_nothing() {
    let mut env = Env::new("ac21");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let common = env.household("Cuenta común");
    let id = env.create(shared(&card, "10.000", equal(vec![m(&me), m(&partner)])));
    let before = env.state();
    for input in [
        shared(&common, "10.000", equal(vec![m(&me), m(&partner)])),
        shared(
            &card,
            "10.000",
            equal(vec![m(&me), friend("Nuevo"), m(unknown())]),
        ),
        shared(
            &card,
            "10.000",
            fixed(vec![valued(m(&me), "1.000"), valued(m(&partner), "1.000")]),
        ),
    ] {
        let e = env.err("tx_update", json!({ "id": id, "input": input }));
        assert_eq!(e.code, ErrorCode::Validation, "{e}");
    }
    assert_eq!(env.state(), before, "no participant, share or leg written");
    // The split is unchanged.
    assert_eq!(
        shares(&env.get(&id)),
        pairs(&[(&me, 5_000), (&partner, 5_000)])
    );
}

/// AC 22: rename edges.
#[test]
fn ac22_participant_rename_edges() {
    let mut env = Env::new("ac22");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    env.create(shared(
        &card,
        "9.000",
        equal(vec![m(&me), friend("Ana"), friend("Beto")]),
    ));
    let ps = env.participants();
    let beto = ps.iter().find(|p| p["name"] == "Beto").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = env.state();
    let e = env.err(
        "participant_rename",
        json!({ "input": { "id": beto, "name": " " } }),
    );
    field(&e, ErrorCode::Validation, "name");
    let e = env.err(
        "participant_rename",
        json!({ "input": { "id": unknown(), "name": "X" } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound, "{e}");
    let e = env.err(
        "participant_rename",
        json!({ "input": { "id": beto, "name": "ÁNA" } }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    assert_eq!(env.state(), before);
}

/// AC 23: every row K1 writes is stamped and logged.
#[test]
fn ac23_k1_writes_are_stamped_and_logged() {
    let mut env = Env::new("ac23");
    let me = env.me();
    let start = env.log().len();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&me), m(&partner), friend("Ana")]),
    ));
    let logged = env.log()[start..].to_vec();
    let has =
        |entity: &str, entity_id: &str| logged.iter().any(|(e, i)| e == entity && i == entity_id);
    assert!(has("member", &partner), "{logged:?}");
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    assert!(has("account", &rid), "{logged:?}");
    let ana = env.participants()[0]["id"].as_str().unwrap().to_owned();
    assert!(has("external_participant", &ana), "{logged:?}");
    for share in env.texts(&format!(
        "SELECT id FROM entry_share WHERE entry_id = '{id}'"
    )) {
        assert!(
            has("entry_share", &share),
            "share {share} not logged: {logged:?}"
        );
    }
    assert!(has("journal_entry", &id));
    // Every row of these tables carries HLC stamps, not only the ones named above (stage-3
    // strength, F33); seeded rows are written unstamped by design (ADR-0008) and are the only
    // ones left out (their ids are UUIDv5, ADR-0008).
    for (t, seeded) in [
        ("member", ""),
        ("account", " AND substr(id, 15, 1) <> '5'"),
        ("external_participant", ""),
        ("entry_share", ""),
        ("journal_entry", ""),
        ("posting", ""),
    ] {
        assert_eq!(
            env.int(&format!(
                "SELECT count(*) FROM {t} WHERE (hlc <= 0 OR hlc_device = ''){seeded}"
            )),
            0,
            "{t} rows carry HLC stamps"
        );
    }
    // A member update is logged too.
    let before = env.log().len();
    env.ok(
        "member_update",
        json!({ "input": { "id": partner, "displayName": "Otra" } }),
    );
    assert!(
        env.log()[before..]
            .iter()
            .any(|(e, i)| e == "member" && i == &partner)
    );
}

/// Captures every event at `info` and above that `f` emits (as in `tests/transactions.rs`).
fn info_log(f: impl FnOnce() + Send) -> String {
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
            // A time's digits can look like an amount.
            .without_time()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_thread_names(true)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buf
    });
    const THREAD: &str = "k1-info-capture";
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap();
    });
    let bytes = buf.0.lock().unwrap().clone();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .filter(|l| l.contains(THREAD))
        .collect::<Vec<_>>()
        .join("\n")
}

/// AC 24: names and amounts reach no `info` line and no error message.
#[test]
fn ac24_names_and_amounts_are_never_logged_at_info_or_in_errors() {
    let mut env = Env::new("ac24");
    let me = env.me();
    let mut errors = Vec::new();
    let out = info_log(|| {
        let partner = env.ok(
            "member_add",
            json!({ "input": { "displayName": "NOMBRE-PAREJA", "color": "member_b" } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let card = env.personal("Mi tarjeta", None, "CLP");
        let mut input = shared(
            &card,
            "45.991",
            equal(vec![m(&me), m(&partner), friend("NOMBRE-AMIGA")]),
        );
        input["description"] = json!("DESCRIPCION-SECRETA");
        let id = env.create(input);
        env.get(&id);
        env.ok("participant_list", json!({}));
        let ana = env.participants()[0]["id"].as_str().unwrap().to_owned();
        env.ok(
            "participant_rename",
            json!({ "input": { "id": ana, "name": "NOMBRE-NUEVO" } }),
        );
        errors.push(env.err(
            "tx_create",
            json!({ "input": shared(&card, "77.777",
                    fixed(vec![valued(m(&me), "11.111"), valued(friend("NOMBRE-MAL"), "0")])) }),
        ));
        errors.push(env.err(
            "member_add",
            json!({ "input": { "displayName": "NOMBRE-TERCERO", "color": "member_b" } }),
        ));
        errors.push(env.err(
            "participant_rename",
            json!({ "input": { "id": ana, "name": "  " } }),
        ));
    });
    for secret in [
        "NOMBRE-PAREJA",
        "NOMBRE-AMIGA",
        "NOMBRE-NUEVO",
        "NOMBRE-MAL",
        "NOMBRE-TERCERO",
        "DESCRIPCION-SECRETA",
        "45.991",
        "45991",
        "77.777",
        "77777",
        "11.111",
        "11111",
    ] {
        assert!(!out.contains(secret), "{secret} logged at info:\n{out}");
        for e in &errors {
            assert!(
                !e.message.contains(secret),
                "{secret} in error message: {e}"
            );
        }
    }
    assert!(!errors.is_empty());
}

/// AC 25: K1's commands and fields are implemented, and so are K2's three (REQ-210).
#[test]
fn ac25_k1_and_k2_are_implemented() {
    let mut env = Env::new("ac25");
    let me = env.me();
    let partner = env.add_partner();
    for (name, args) in [
        ("participant_list", json!({})),
        (
            "member_update",
            json!({ "input": { "id": partner, "displayName": "P" } }),
        ),
        (
            "tx_list",
            json!({ "query": { "view": "combined", "memberId": me } }),
        ),
        (
            "report_spending",
            json!({ "query": { "from": "2026-11", "to": "2026-11", "view": "combined",
                    "memberId": me } }),
        ),
    ] {
        let r = env.call(name, args.clone());
        assert!(
            !matches!(&r, Err(e) if e.code == ErrorCode::NotImplemented),
            "{name} {args}: {r:?}"
        );
    }
    for (name, args) in [
        ("settle_up_summary", json!({})),
        (
            "settlement_create",
            json!({ "input": { "fromAccountId": unknown(), "toAccountId": unknown(),
                    "amount": clp("1.000"), "date": "2026-11-21" } }),
        ),
        (
            "reimbursement_create",
            json!({ "input": { "participantId": unknown(), "shareIds": [unknown()],
                    "toAccountId": unknown(), "date": "2026-11-21" } }),
        ),
    ] {
        let r = env.call(name, args.clone());
        assert!(
            !matches!(&r, Err(e) if e.code == ErrorCode::NotImplemented),
            "{name} {args}: {r:?}"
        );
    }
}

/// AC 26 (X-202): in Mío, the list shows shared expenses the partner paid, with my share.
#[test]
fn ac26_mio_list_includes_partner_paid_shared_expenses() {
    let mut env = Env::new("ac26");
    let me = env.me();
    let partner = env.add_partner();
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    let s = env.create(shared(&theirs, "20.000", equal(vec![m(&partner), m(&me)])));
    let unshared = env.create(expense(&theirs, "7.000"));
    let rows = env.rows(json!({ "view": "personal" }));
    let row = rows
        .iter()
        .find(|r| r["id"] == json!(s))
        .unwrap_or_else(|| panic!("partner-paid shared expense missing in Mío: {rows:?}"));
    assert_eq!(minor(&row["myShare"]), 10_000);
    assert!(
        rows.iter().all(|r| r["id"] != json!(unshared)),
        "the partner's unshared expense stays out of Mío"
    );
}

/// AC 27 (DEC-210): a shared expense moved to the partner's personal account recomputes the
/// payer and re-homes the friend's share onto the partner's "Por cobrar"; with a reimbursed
/// friend share the same move is `CONFLICT` and writes nothing.
#[test]
fn ac27_moving_a_shared_expense_to_the_partner_rehomes_payer_and_receivable() {
    let mut env = Env::new("ac27");
    let me = env.me();
    let partner = env.add_partner();
    let mine = env.personal("Mi tarjeta", None, "CLP");
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    let split = || equal(vec![m(&me), m(&partner), friend("Ana")]);
    let id = env.create(shared(&mine, "15.000", split()));
    let before_shares = shares(&env.get(&id));
    let moved = env.update(&id, shared(&theirs, "15.000", split()));
    assert_eq!(moved["payerMemberId"], json!(partner));
    let rec = env.receivables();
    let partners: Vec<&Value> = rec
        .iter()
        .filter(|r| r["ownerMemberId"] == json!(partner))
        .collect();
    assert_eq!(partners.len(), 1, "{rec:?}");
    let rid = partners[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        env.legs(&id),
        sorted(vec![
            leg("account", Some(&theirs), None, -15_000),
            leg("category", None, Some(&food()), 10_000),
            leg("account", Some(&rid), None, 5_000),
        ])
    );
    assert_eq!(shares(&env.get(&id)), before_shares);

    // Contrast: once Ana's share is reimbursed, moving it back is refused.
    let other = env.create(expense(&theirs, "5.000"));
    env.exec(&format!(
        "UPDATE entry_share SET settled_entry_id = '{other}' \
         WHERE entry_id = '{id}' AND participant_id IS NOT NULL"
    ));
    let before = env.state();
    let e = env.err(
        "tx_update",
        json!({ "id": id, "input": shared(&mine, "15.000", split()) }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    assert_eq!(env.state(), before);
}

/// AC 28 (DEC-211): "Por cobrar" is created `shared_summary`, even from a private account.
#[test]
fn ac28_por_cobrar_is_created_shared_summary() {
    let mut env = Env::new("ac28");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.account_with(json!({
        "name": "Mi tarjeta", "kind": "checking", "currency": "CLP", "scope": "personal",
        "visibility": "private"
    }));
    assert_eq!(env.account(&card)["visibility"], "private");
    env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&me), m(&partner), friend("Ana")]),
    ));
    let rec = env.receivables();
    assert_eq!(rec.len(), 1, "{rec:?}");
    assert_eq!(rec[0]["visibility"], "shared_summary");
}

/// AC 29 (D0 Q-10, F181): a split needs a second person and a member — on create, on update
/// and in the preview; a two-member split stays accepted.
#[test]
fn ac29_a_split_needs_a_second_person_and_a_member() {
    let mut env = Env::new("ac29");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let reason = |e: &ApiError| {
        field(e, ErrorCode::Validation, "split");
        e.fields.as_ref().unwrap()["split"].clone()
    };
    // Contrast: two people, one of them a member, is a split.
    let id = env.create(shared(&card, "15.000", equal(vec![m(&me), m(&partner)])));
    let before = env.state();
    let refused = [
        (equal(vec![m(&me)]), "noSecondPerson"),
        (equal(vec![friend("Ana"), friend("Luis")]), "noMember"),
    ];
    for (split, why) in refused {
        let e = env.err(
            "tx_create",
            json!({ "input": shared(&card, "15.000", split.clone()) }),
        );
        assert!(reason(&e).ends_with(why), "create {why}: {e}");
        let e = env.err(
            "tx_update",
            json!({ "id": id, "input": shared(&card, "15.000", split.clone()) }),
        );
        assert!(reason(&e).ends_with(why), "update {why}: {e}");
        let p = env.ok(
            "split_preview",
            json!({ "input": { "accountId": card, "amount": clp("15.000"), "split": split } }),
        );
        assert_eq!(p["isValid"], false, "preview {why}: {p}");
    }
    assert_eq!(env.state(), before);
}

/// AC 30 (X-206): an error about one part is keyed `split.parts.<i>` (its index in the parts
/// sent) on create, update and preview; a whole-split rule stays on `split`.
#[test]
fn ac30_a_part_error_is_keyed_by_its_index() {
    let mut env = Env::new("ac30");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "15.000", equal(vec![m(&me), m(&partner)])));
    let unknown = "01a29ae8-0000-7000-8000-000000000000";
    let per_part = [
        (
            equal(vec![m(&me), json!({})]),
            "split.parts.1",
            "invalidPart",
        ),
        (
            equal(vec![
                m(&me),
                json!({ "memberId": partner, "newParticipantName": "X" }),
            ]),
            "split.parts.1",
            "invalidPart",
        ),
        (
            equal(vec![m(&me), m(unknown)]),
            "split.parts.1",
            "unknownMember",
        ),
        (
            equal(vec![m(&me), p(unknown)]),
            "split.parts.1",
            "unknownParticipant",
        ),
        (
            equal(vec![m(&me), m(&partner), friend("  ")]),
            "split.parts.2",
            "invalidName",
        ),
        (
            percent(vec![valued(m(&me), "50"), valued(m(&partner), "abc")]),
            "split.parts.1",
            "invalidPercent",
        ),
        (
            fixed(vec![valued(m(&me), "15.000"), valued(m(&partner), "abc")]),
            "split.parts.1",
            "invalidAmount",
        ),
        (
            percent(vec![valued(m(&me), "50"), m(&partner)]),
            "split.parts.1",
            "valueRequired",
        ),
        (
            fixed(vec![
                valued(m(&me), "20.000"),
                valued(m(&partner), "-5.000"),
            ]),
            "split.parts.1",
            "negative",
        ),
        (
            fixed(vec![
                valued(m(&me), "10.000"),
                valued(m(&partner), "5.000"),
                valued(friend("Ana"), "0"),
            ]),
            "split.parts.2",
            "externalZero",
        ),
    ];
    let before = env.state();
    let key_of = |e: &ApiError| e.fields.clone().unwrap_or_default();
    for (split, path, why) in per_part {
        let want = format!("errors.field.{why}");
        let e = env.err(
            "tx_create",
            json!({ "input": shared(&card, "15.000", split.clone()) }),
        );
        assert_eq!(e.code, ErrorCode::Validation, "create {why}: {e}");
        assert_eq!(key_of(&e).get(path), Some(&want), "create {why}: {e:?}");
        let e = env.err(
            "tx_update",
            json!({ "id": id, "input": shared(&card, "15.000", split.clone()) }),
        );
        assert_eq!(key_of(&e).get(path), Some(&want), "update {why}: {e:?}");
        let preview = json!({ "input": { "accountId": card, "amount": clp("15.000"),
                                         "split": split } });
        match env.call("split_preview", preview) {
            // A rule the dialog shows while typing: not saveable, not an error.
            Ok(p) => assert_eq!(p["isValid"], false, "preview {why}: {p}"),
            Err(e) => assert_eq!(key_of(&e).get(path), Some(&want), "preview {why}: {e:?}"),
        }
    }
    // Contrast: a whole-split rule stays on `split`.
    let e = env.err(
        "tx_create",
        json!({ "input": shared(&card, "15.000",
                percent(vec![valued(m(&me), "50"), valued(m(&partner), "40")])) }),
    );
    let keys = key_of(&e);
    assert!(keys.contains_key("split"), "{e:?}");
    assert!(keys.keys().all(|k| !k.starts_with("split.parts")), "{e:?}");
    assert_eq!(env.state(), before);
}

// ───────────────────────── remediation (ledger iteration 2) ─────────────────────────

/// F2: Por cobrar is app-owned, so no transaction a user enters posts to it: as the paying
/// account (split or not), as either side of a transfer, or by editing an entry onto it. Each
/// refusal is VALIDATION on the field that names it and writes nothing; an ordinary personal
/// account still pays a split.
#[test]
fn f02_por_cobrar_cannot_be_a_leg_of_a_user_transaction() {
    let mut env = Env::new("f02");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = || equal(vec![m(&me), m(&partner), friend("Ana")]);
    env.create(shared(&card, "15.000", split()));
    let pc = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    let plain = env.create(expense(&card, "1.000"));
    let before = env.state();

    let e = env.err(
        "tx_create",
        json!({ "input": shared(&pc, "15.000", split()) }),
    );
    assert_eq!(e.code, ErrorCode::Validation, "split from Por cobrar: {e}");
    field(&e, ErrorCode::Validation, "accountId");
    let e = env.err("tx_create", json!({ "input": expense(&pc, "1.000") }));
    field(&e, ErrorCode::Validation, "accountId");
    for (from, to, path) in [(&card, &pc, "toAccountId"), (&pc, &card, "fromAccountId")] {
        let t = json!({ "type": "transfer", "fromAccountId": from, "toAccountId": to,
            "amount": clp("1.000"), "date": "2026-11-21" });
        let e = env.err("tx_create", json!({ "input": t }));
        field(&e, ErrorCode::Validation, path);
    }
    let e = env.err(
        "tx_update",
        json!({ "id": plain, "input": expense(&pc, "1.000") }),
    );
    field(&e, ErrorCode::Validation, "accountId");
    assert_eq!(env.state(), before, "a refusal writes nothing");

    // Contrast: the same split from an ordinary personal account still succeeds and reads back.
    let ok = env.create(shared(&card, "15.000", split()));
    env.get(&ok);
    env.rows(json!({ "view": "combined" }));
}

/// F1: a restore brings back the entry as it stood when it was deleted. An entry shared with a
/// friend, then unshared, then deleted, comes back as a plain two-leg expense; one unshared,
/// reshared and deleted comes back with its friend's share and one receivable leg.
#[test]
fn f01_restore_after_an_unshare_brings_back_the_entry_as_it_was_deleted() {
    let mut env = Env::new("f01");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = || equal(vec![m(&me), m(&partner), friend("Ana")]);

    let unshared = env.create(shared(&card, "15.000", split()));
    env.update(&unshared, expense(&card, "15.000"));
    let before = env.get(&unshared);
    env.ok("tx_delete", json!({ "id": unshared }));
    env.ok("tx_restore", json!({ "id": unshared }));
    assert_eq!(
        env.get(&unshared),
        before,
        "comes back unshared, as deleted"
    );
    assert_eq!(
        sorted(env.legs(&unshared)),
        sorted(vec![
            leg("account", Some(&card), None, -15_000),
            leg("category", None, Some(&food()), 15_000),
        ])
    );

    let reshared = env.create(shared(&card, "15.000", split()));
    env.update(&reshared, expense(&card, "15.000"));
    env.update(&reshared, shared(&card, "15.000", split()));
    let before = env.get(&reshared);
    env.ok("tx_delete", json!({ "id": reshared }));
    env.ok("tx_restore", json!({ "id": reshared }));
    assert_eq!(env.get(&reshared), before, "comes back shared, as deleted");
    let pc = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        sorted(env.legs(&reshared)),
        sorted(vec![
            leg("account", Some(&card), None, -15_000),
            leg("category", None, Some(&food()), 10_000),
            leg("account", Some(&pc), None, 5_000),
        ])
    );
    env.rows(json!({ "view": "combined" }));
}

/// F3: the AC 17 lock holds through a delete. A shared expense deleted while its paying
/// account moved to household scope, or to the partner as owner, answers CONFLICT on restore
/// and stays deleted; restoring onto an unchanged account still succeeds.
#[test]
fn f03_restore_refuses_a_shared_entry_whose_account_changed_scope_or_owner() {
    let mut env = Env::new("f03");
    let me = env.me();
    let partner = env.add_partner();
    let base = |name: &str| json!({ "name": name, "kind": "checking", "currency": "CLP", "scope": "personal" });
    let changes = [
        (
            "Tarjeta A",
            with(base("Tarjeta A"), "scope", json!("household")),
        ),
        (
            "Tarjeta B",
            with(base("Tarjeta B"), "ownerMemberId", json!(partner)),
        ),
    ];
    for (name, change) in changes {
        let card = env.personal(name, None, "CLP");
        let id = env.create(shared(&card, "30.000", equal(vec![m(&me), m(&partner)])));
        env.ok("tx_delete", json!({ "id": id }));
        env.ok("account_update", json!({ "id": card, "input": change }));
        let before = env.state();
        let e = env.err("tx_restore", json!({ "id": id }));
        assert_eq!(e.code, ErrorCode::Conflict, "{name}: {e}");
        assert_eq!(env.state(), before, "{name}: stays deleted");
    }
    // Contrast: an unchanged account restores.
    let card = env.personal("Tarjeta C", None, "CLP");
    let id = env.create(shared(&card, "30.000", equal(vec![m(&me), m(&partner)])));
    env.ok("tx_delete", json!({ "id": id }));
    env.ok("tx_restore", json!({ "id": id }));
    assert_eq!(shares(&env.get(&id)).len(), 2);
}

/// F4: a friend-split expense that pays a recurring rule leaves the rule readable: its last
/// paid occurrence is the card leg's 15 000, and report_upcoming still answers.
#[test]
fn f04_a_friend_split_paying_a_rule_leaves_the_rule_readable() {
    let mut env = Env::new("f04");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let rule = env.ok(
        "recurring_upsert",
        json!({ "input": {
            "name": "Super", "kind": "bill",
            "template": { "type": "expense", "accountId": card, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 21 },
            "startDate": "2026-11-21",
            "amount": { "mode": "exact", "amount": clp("15.000") }
        } }),
    );
    let mut input = shared(
        &card,
        "15.000",
        equal(vec![m(&me), m(&partner), friend("Ana")]),
    );
    input["recurringLink"] = json!({ "ruleId": rule["id"] });
    let id = env.create(input);
    let listed = env.ok("recurring_list", json!({}));
    assert_eq!(listed[0]["lastPaid"]["entryId"], json!(id));
    assert_eq!(minor(&listed[0]["lastPaid"]["amount"]), 15_000);
    env.ok("report_upcoming", json!({ "query": { "days": 30 } }));
}

/// The preview input for `split` of `amount` paid from `account`.
fn preview(account: &str, amount: &str, split: Value) -> Value {
    json!({ "input": { "accountId": account, "amount": clp(amount), "split": split } })
}

/// F5: a friend's fixed part at 0 is an error about one part, so split_preview answers it as
/// tx_create does, VALIDATION with `split.parts.<i>` = `externalZero`; a split that only falls
/// short stays `isValid: false`.
#[test]
fn f05_split_preview_keys_a_friend_at_zero_as_tx_create_does() {
    let mut env = Env::new("f05");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let at_zero = fixed(vec![
        valued(m(&me), "10.000"),
        valued(m(&partner), "5.000"),
        valued(friend("Ana"), "0"),
    ]);
    let want = Some("errors.field.externalZero".to_owned());
    let e = env.err(
        "tx_create",
        json!({ "input": shared(&card, "15.000", at_zero.clone()) }),
    );
    assert_eq!(
        e.fields.unwrap_or_default().get("split.parts.2").cloned(),
        want,
        "create"
    );
    let before = env.state();
    let e = env.err("split_preview", preview(&card, "15.000", at_zero));
    assert_eq!(e.code, ErrorCode::Validation, "{e}");
    assert_eq!(
        e.fields.unwrap_or_default().get("split.parts.2").cloned(),
        want,
        "preview"
    );
    assert_eq!(env.state(), before);
    // Contrast: a split that falls short is incomplete, not an error.
    let short = fixed(vec![valued(m(&me), "10.000"), valued(m(&partner), "4.000")]);
    let p = env.ok("split_preview", preview(&card, "15.000", short));
    assert_eq!(p["isValid"], false);
    assert_eq!(p["remainderKind"], "missing");
}

/// F15: split_preview's `isValid` agrees with the commit: a split where the household keeps no
/// part (me 0, Ana everything) is `isValid: false` and tx_create refuses it; me 5 000 / Ana
/// 10 000 is valid and commits.
#[test]
fn f15_split_preview_is_valid_only_when_tx_create_accepts() {
    let mut env = Env::new("f15");
    let me = env.me();
    let _partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let none_kept = fixed(vec![valued(m(&me), "0"), valued(friend("Ana"), "15.000")]);
    let p = env.ok("split_preview", preview(&card, "15.000", none_kept.clone()));
    assert_eq!(p["isValid"], false, "{p}");
    let e = env.err(
        "tx_create",
        json!({ "input": shared(&card, "15.000", none_kept) }),
    );
    assert_eq!(e.code, ErrorCode::Validation, "{e}");
    let kept = fixed(vec![
        valued(m(&me), "5.000"),
        valued(friend("Ana"), "10.000"),
    ]);
    let p = env.ok("split_preview", preview(&card, "15.000", kept.clone()));
    assert_eq!(p["isValid"], true, "{p}");
    env.create(shared(&card, "15.000", kept));
}

/// `report_spending` total for November in `view`.
fn spent(env: &mut Env, view: &str) -> i64 {
    let q = json!({ "from": "2026-11", "to": "2026-11", "view": view });
    minor(&env.ok("report_spending", json!({ "query": q }))["total"])
}

/// F6 (DEC-233): Mío lists every entry with a posting on one of my accounts, so an expense I
/// paid from my card and split between the partner and a friend is listed, at full amount
/// with myShare 0, also filtered by that card; the reports still count only my share (0). The
/// partner's unshared expense stays out.
#[test]
fn f06_mio_lists_an_expense_i_paid_without_holding_a_share() {
    let mut env = Env::new("f06");
    let _me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    let id = env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&partner), friend("Ana")]),
    ));
    let other = env.create(expense(&theirs, "7.000"));
    for query in [
        json!({ "view": "personal" }),
        json!({ "view": "personal", "accountId": card }),
    ] {
        let rows = env.rows(query.clone());
        let row = rows
            .iter()
            .find(|r| r["id"] == json!(id))
            .unwrap_or_else(|| panic!("{query}: my payment missing in Mío: {rows:?}"));
        assert_eq!(minor(&row["amount"]), -15_000, "{query}");
        assert_eq!(minor(&row["myShare"]), 0, "{query}");
        assert!(rows.iter().all(|r| r["id"] != json!(other)), "{query}");
    }
    assert_eq!(
        spent(&mut env, "personal"),
        0,
        "reports count only my share"
    );
}

/// F7: the Household list, drilled down to a category, shows every shared expense the
/// Household report counts there, including one paid from a personal account; an unshared
/// expense on a personal account stays out of both.
#[test]
fn f07_household_list_drill_down_matches_the_household_report() {
    let mut env = Env::new("f07");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "30.000", equal(vec![m(&me), m(&partner)])));
    let solo = env.create(expense(&card, "4.000"));
    assert_eq!(spent(&mut env, "household"), 30_000);
    let rows = env.rows(json!({ "view": "household", "categoryId": food() }));
    let ids: Vec<&Value> = rows.iter().map(|r| &r["id"]).collect();
    assert_eq!(ids, vec![&json!(id)], "{rows:?}");
    assert!(rows.iter().all(|r| r["id"] != json!(solo)));
}

/// Every row of `view`, paged `limit` at a time: the ids, and each page's length.
fn paged(env: &mut Env, view: &str, limit: u32) -> (Vec<String>, Vec<usize>) {
    let (mut ids, mut sizes, mut cursor) = (Vec::new(), Vec::new(), Value::Null);
    loop {
        let mut q = json!({ "view": view, "limit": limit });
        if !cursor.is_null() {
            q["cursor"] = cursor;
        }
        let page = env.ok("tx_list", json!({ "query": q }));
        let items = page["items"].as_array().unwrap();
        sizes.push(items.len());
        ids.extend(items.iter().map(|r| r["id"].as_str().unwrap().to_owned()));
        cursor = page["nextCursor"].clone();
        if cursor.is_null() {
            return (ids, sizes);
        }
    }
}

/// F8: the widened lists page like any other: two rows a page, a cursor while rows remain,
/// and every row once, in Mío (three rows) and in Household (five rows) alike.
#[test]
fn f08_widened_lists_page_through_every_row() {
    let mut env = Env::new("f08");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let house = env.household("Cuenta casa");
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    let split = || equal(vec![m(&me), m(&partner)]);
    let mine = env.create(expense(&card, "1.000"));
    let theirs_shared = env.create(shared(&theirs, "2.000", split()));
    let mine_for_them = env.create(shared(
        &card,
        "3.000",
        equal(vec![m(&partner), friend("Ana")]),
    ));
    let household = env.create(expense(&house, "4.000"));
    // Out of both: the partner's own unshared expense.
    env.create(expense(&theirs, "7.000"));
    for (view, want) in [
        ("personal", vec![&mine, &theirs_shared, &mine_for_them]),
        (
            "household",
            vec![&theirs_shared, &mine_for_them, &household],
        ),
    ] {
        let (mut got, sizes) = paged(&mut env, view, 2);
        let mut want: Vec<String> = want.into_iter().cloned().collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "{view}");
        assert_eq!(sizes, vec![2, 1], "{view}");
    }
}

/// F9 (AC 20, DEC-203 Q11 (3)): an edit that keeps a reimbursed friend share unchanged is
/// allowed, and the share keeps its row and its reimbursement link.
#[test]
fn f09_an_edit_keeping_a_reimbursed_share_keeps_its_link() {
    let mut env = Env::new("f09");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = || equal(vec![m(&me), m(&partner), friend("Ana")]);
    let id = env.create(shared(&card, "15.000", split()));
    let paid = env.create(expense(&card, "5.000"));
    env.exec(&format!(
        "UPDATE entry_share SET settled_entry_id = '{paid}' \
         WHERE entry_id = '{id}' AND participant_id IS NOT NULL"
    ));
    let linked = |env: &Env| {
        env.texts(&format!(
            "SELECT id || ':' || settled_entry_id FROM entry_share \
             WHERE entry_id = '{id}' AND deleted = 0 AND settled_entry_id IS NOT NULL"
        ))
    };
    let before = linked(&env);
    assert_eq!(before.len(), 1);
    let edit = with(
        shared(&card, "15.000", split()),
        "description",
        json!("Otro"),
    );
    let out = env.update(&id, edit);
    assert_eq!(out["description"], "Otro");
    assert_eq!(linked(&env), before, "same row, same link");
}

/// F10 (AC 11, AC 26): myShare is my member share, not the payer's: the partner pays 30 000
/// split 60/40 partner/me, and my row shows 12 000 in Combined and in Mío.
#[test]
fn f10_my_share_is_mine_when_the_partner_pays_unequally() {
    let mut env = Env::new("f10");
    let me = env.me();
    let partner = env.add_partner();
    let theirs = env.personal("Cuenta pareja", Some(&partner), "CLP");
    let id = env.create(shared(
        &theirs,
        "30.000",
        percent(vec![valued(m(&partner), "60"), valued(m(&me), "40")]),
    ));
    for view in ["combined", "personal"] {
        let row = env.row(json!({ "view": view }), &id);
        assert_eq!(row["payerMemberId"], json!(partner), "{view}");
        assert_eq!(minor(&row["myShare"]), 12_000, "{view}");
    }
}

/// F11 (AC 9, DEC-234): split_preview answers each part's percent of the total, summing to
/// exactly 100 %: 30 000 split equally three ways is 10 000 each, 33,3 % (bp 3 334, 3 333,
/// 3 333 — the extra point to the first part, largest remainder).
#[test]
fn f11_split_preview_answers_each_parts_percent_of_the_total() {
    let mut env = Env::new("f11");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = equal(vec![m(&me), m(&partner), friend("Ana")]);
    let p = env.ok("split_preview", preview(&card, "30.000", split));
    let parts = p["parts"].as_array().unwrap();
    let bp: Vec<i64> = parts
        .iter()
        .map(|x| x["percent"]["bp"].as_i64().unwrap())
        .collect();
    assert_eq!(bp, vec![3_334, 3_333, 3_333], "{p}");
    assert_eq!(bp.iter().sum::<i64>(), 10_000, "{p}");
    let shown = |x: &Value| {
        x["percent"]["display"]["es-CL"]
            .as_str()
            .unwrap()
            .starts_with("33,3")
    };
    assert!(parts.iter().all(shown), "{p}");
    assert!(parts.iter().all(|x| minor(&x["amount"]) == 10_000), "{p}");
}

/// F12 (AC 15, D0 Q-4): a shared installment purchase with interest is split on what the card
/// owes, price plus interest: 6 x 110 000 on a price of 600 000 is 330 000 each, and the
/// shares sum to the card leg.
#[test]
fn f12_a_shared_installment_purchase_splits_price_plus_interest() {
    let mut env = Env::new("f12");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.account_with(json!({
        "name": "Visa", "kind": "credit_card", "currency": "CLP", "scope": "personal",
        "statementDay": 25, "dueDay": 5
    }));
    let created = env.ok(
        "tx_create",
        json!({ "input": {
            "type": "installment_purchase", "accountId": card, "categoryId": food(),
            "price": clp("600.000"), "installments": 6, "installmentAmount": clp("110.000"),
            "interestCategoryId": seed_id("expense.variable.repairs"),
            "date": "2026-11-21", "description": "Refrigerador",
            "split": equal(vec![m(&me), m(&partner)])
        } }),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(
        shares(&env.get(&id)),
        pairs(&[(&me, 330_000), (&partner, 330_000)])
    );
    let card_leg: i64 = env
        .legs(&id)
        .iter()
        .filter(|l| l.1.as_deref() == Some(card.as_str()))
        .map(|l| l.3)
        .sum();
    assert_eq!(card_leg, -660_000);
}

/// Whether the account `id` is archived, read from storage.
fn archived(env: &Env, id: &str) -> bool {
    env.texts(&format!(
        "SELECT CAST(is_archived AS TEXT) FROM account WHERE id = '{id}'"
    )) == vec!["1"]
}

/// F13: restoring a friend split whose "Por cobrar" was archived meanwhile brings the
/// receivable back with it, as a new split does (unarchived): no live leg is left on an
/// archived account.
#[test]
fn f13_restore_onto_an_archived_por_cobrar_leaves_no_live_leg_on_it() {
    let mut env = Env::new("f13");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "15.000", equal(vec![m(&me), friend("Ana")])));
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    env.ok("tx_delete", json!({ "id": id }));
    env.ok("account_archive", json!({ "id": rid }));
    env.ok("tx_restore", json!({ "id": id }));
    let on_archived = env.texts(&format!(
        "SELECT p.id FROM posting p JOIN account a ON a.id = p.account_id \
         WHERE p.entry_id = '{id}' AND p.deleted = 0 AND a.is_archived = 1"
    ));
    assert!(on_archived.is_empty(), "{on_archived:?}");
    assert!(!archived(&env, &rid));
}

/// F14: a memo-only edit of a friend split leaves its archived "Por cobrar" archived.
#[test]
fn f14_a_memo_only_edit_leaves_an_archived_por_cobrar_archived() {
    let mut env = Env::new("f14");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = || equal(vec![m(&me), friend("Ana")]);
    let id = env.create(shared(&card, "15.000", split()));
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    env.ok("account_archive", json!({ "id": rid }));
    env.update(
        &id,
        with(shared(&card, "15.000", split()), "memo", json!("nota")),
    );
    assert!(archived(&env, &rid), "a memo edit unarchived Por cobrar");
}

/// F17 (X-6 F1): a friend split whose "Por cobrar" leg is reconciled answers CONFLICT on
/// any edit, a description-only one included, and writes nothing.
#[test]
fn f17_a_reconciled_por_cobrar_leg_locks_the_entry() {
    let mut env = Env::new("f17");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = || equal(vec![m(&me), friend("Ana")]);
    let id = env.create(shared(&card, "15.000", split()));
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    env.exec(&format!(
        "INSERT INTO reconciliation (id, account_id, statement_date, \
             statement_balance_minor, status, hlc, hlc_device) \
         VALUES ('rec-f17', '{rid}', '2026-11-30', 0, 'open', 0, ''); \
         UPDATE posting SET status = 'reconciled', reconciliation_id = 'rec-f17' \
         WHERE entry_id = '{id}' AND account_id = '{rid}'"
    ));
    let before = env.state();
    let edit = with(
        shared(&card, "15.000", split()),
        "description",
        json!("Otro"),
    );
    let e = env.err("tx_update", json!({ "id": id, "input": edit }));
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(env.state(), before);
}

/// F18 (DEC-202 Q9): an unparsable split total answers VALIDATION on `amount` whose message
/// does not echo the typed text, in split_preview and tx_create alike.
#[test]
fn f18_an_unparsable_total_is_not_echoed_in_the_error() {
    let mut env = Env::new("f18");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let split = || equal(vec![m(&me), friend("Ana")]);
    let p = env.err("split_preview", preview(&card, "45.991x", split()));
    let c = env.err(
        "tx_create",
        json!({ "input": shared(&card, "45.991x", split()) }),
    );
    for e in [p, c] {
        field(&e, ErrorCode::Validation, "amount");
        assert!(!e.message.contains("45.991x"), "{}", e.message);
        assert!(!e.message.contains("45.991"), "{}", e.message);
    }
}

/// F28 (AC 9): a fixed split below the total names the remainder missing, above it over.
#[test]
fn f28_a_fixed_split_names_missing_and_over_correctly() {
    let mut env = Env::new("f28");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.personal("Mi tarjeta", None, "CLP");
    for (parts, kind, rest) in [
        (("4.000", "5.000"), "missing", 1_000),
        (("6.000", "5.000"), "over", 1_000),
    ] {
        let split = fixed(vec![valued(m(&me), parts.0), valued(m(&partner), parts.1)]);
        let p = env.ok("split_preview", preview(&card, "10.000", split));
        assert_eq!(p["remainderKind"], kind, "{p}");
        assert_eq!(minor(&p["remainder"]), rest, "{p}");
        assert_eq!(p["isValid"], false, "{p}");
    }
}

/// F30 (AC 11): tx_list combined shows a friend split as one expense row at the full amount,
/// with my share; the "Por cobrar" leg is no row of its own.
#[test]
fn f30_combined_lists_a_friend_split_as_one_expense_row() {
    let mut env = Env::new("f30");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&me), friend("Ana"), friend("Bea")]),
    ));
    let rows = env.rows(json!({ "view": "combined" }));
    let mine: Vec<&Value> = rows.iter().filter(|r| r["id"] == json!(id)).collect();
    assert_eq!(mine.len(), 1, "{rows:?}");
    assert_eq!(mine[0]["kind"], "expense", "{rows:?}");
    assert_eq!(minor(&mine[0]["amount"]), -15_000);
    assert_eq!(minor(&mine[0]["myShare"]), 5_000);
    assert_eq!(mine[0]["accountId"], json!(card));
}

/// F27 (DEC-203 Q11 (3)): a reimbursed friend share cannot move to another friend, even
/// when another part of the same amount is left: Ana's reimbursed 5 000 given to Cata is
/// CONFLICT and writes nothing.
#[test]
fn f27_a_reimbursed_share_cannot_move_to_another_friend() {
    let mut env = Env::new("f27");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(
        &card,
        "15.000",
        equal(vec![m(&me), friend("Ana"), friend("Bea")]),
    ));
    let paid = env.create(expense(&card, "5.000"));
    let ana = env.texts("SELECT id FROM external_participant WHERE name = 'Ana'");
    env.exec(&format!(
        "UPDATE entry_share SET settled_entry_id = '{paid}' \
         WHERE entry_id = '{id}' AND participant_id = '{}'",
        ana[0]
    ));
    let before = env.state();
    let moved = shared(
        &card,
        "15.000",
        equal(vec![m(&me), friend("Bea"), friend("Cata")]),
    );
    let e = env.err("tx_update", json!({ "id": id, "input": moved }));
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(env.state(), before);
}

/// F20 (DEC-202 Q10): a typed friend's name that differs from a stored one only by a
/// zero-width or combining character is that friend, not a new one; a name with no visible
/// character answers VALIDATION on its part and writes nothing.
#[test]
fn f20_invisible_characters_do_not_make_a_new_friend() {
    let mut env = Env::new("f20");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    for look_alike in ["An\u{200B}a", "Ana\u{FEFF}", "A\u{301}na"] {
        env.create(shared(
            &card,
            "10.000",
            equal(vec![m(&me), friend(look_alike)]),
        ));
    }
    let friends = env.participants();
    assert_eq!(friends.len(), 1, "{friends:?}");
    let before = env.state();
    for blank in ["\u{200B}", "\u{200B}\u{FEFF} ", "\u{301}"] {
        let e = env.err(
            "tx_create",
            json!({ "input": shared(&card, "10.000", equal(vec![m(&me), friend(blank)])) }),
        );
        field(&e, ErrorCode::Validation, "split.parts.1");
    }
    assert_eq!(env.state(), before);
}

/// F23: split_preview of 10 000 named friends answers, with every part. Its one-second bound is
/// a performance budget, judged in a release build (DEC-236, N-203), not timed in this suite.
#[test]
fn f23_a_ten_thousand_part_preview_answers() {
    let mut env = Env::new("f23");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let mut parts = vec![m(&me)];
    parts.extend((0..10_000).map(|i| friend(&format!("Amigo {i}"))));
    let args = preview(&card, "100.010.000", equal(parts));
    let p = env.ok("split_preview", args);
    assert_eq!(p["parts"].as_array().unwrap().len(), 10_001);
}

/// F37 (AC 15, F3): a shared installment purchase whose card moved to household scope while
/// deleted is not restored: CONFLICT, and it stays deleted.
#[test]
fn f37_a_shared_installment_purchase_is_not_restored_after_its_card_left_its_payer() {
    let mut env = Env::new("f37");
    let me = env.me();
    let partner = env.add_partner();
    let card = env.account_with(json!({
        "name": "Visa", "kind": "credit_card", "currency": "CLP", "scope": "personal",
        "statementDay": 25, "dueDay": 5
    }));
    let created = env.ok(
        "tx_create",
        json!({ "input": {
        "type": "installment_purchase", "accountId": card, "categoryId": food(),
        "price": clp("600.000"), "installments": 6, "installmentAmount": clp("100.000"),
        "date": "2026-11-21", "description": "Refrigerador",
        "split": equal(vec![m(&me), m(&partner)])
    } }),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    env.ok("tx_delete", json!({ "id": id }));
    env.ok(
        "account_update",
        json!({ "id": card, "input": {
        "name": "Visa", "kind": "credit_card", "currency": "CLP", "scope": "household",
        "statementDay": 25, "dueDay": 5 } }),
    );
    let before = env.state();
    let e = env.err("tx_restore", json!({ "id": id }));
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    assert_eq!(env.state(), before, "a refused restore writes nothing");
}

/// F39 (F20): participant_rename matches names by the same key a typed friend resolves by:
/// a name differing from another friend's only by invisible characters is CONFLICT, and a
/// name with nothing visible is VALIDATION; neither writes.
#[test]
fn f39_participant_rename_refuses_invisible_look_alikes_and_invisible_names() {
    let mut env = Env::new("f39");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Bea")])));
    let bea = env.texts("SELECT id FROM external_participant WHERE name = 'Bea'")[0].clone();
    let before = env.state();
    let e = env.err(
        "participant_rename",
        json!({ "input": { "id": bea, "name": "An\u{200B}a" } }),
    );
    field(&e, ErrorCode::Conflict, "name");
    let e = env.err(
        "participant_rename",
        json!({ "input": { "id": bea, "name": "\u{200B}" } }),
    );
    field(&e, ErrorCode::Validation, "name");
    // The same key a typed name with nothing visible answers (F53).
    assert_eq!(
        e.fields.clone().unwrap_or_default().get("name"),
        Some(&"errors.field.invalidName".to_owned()),
        "{e:?}"
    );
    assert_eq!(env.state(), before, "a refused rename writes nothing");
    let ok = env.ok(
        "participant_rename",
        json!({ "input": { "id": bea, "name": "Beatriz" } }),
    );
    assert_eq!(ok["name"], json!("Beatriz"));
}

/// F40 (F20): a typed friend name made only of bidi isolates or Hangul fillers is VALIDATION
/// on its part, and one differing from a friend only by them is that friend.
#[test]
fn f40_bidi_controls_and_fillers_are_invisible_in_friend_names() {
    let mut env = Env::new("f40");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    for blank in ["\u{2066}", "\u{202E}\u{3164}", "\u{FFA0}\u{180E}\u{61C}"] {
        let before = env.state();
        let e = env.err(
            "tx_create",
            json!({ "input": shared(&card, "10.000",
            equal(vec![m(&me), friend(blank)])) }),
        );
        field(&e, ErrorCode::Validation, "split.parts.1");
        assert_eq!(env.state(), before, "{blank:?}");
    }
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    env.create(shared(
        &card,
        "10.000",
        equal(vec![m(&me), friend("Ana\u{2068}")]),
    ));
    let friends = env.texts("SELECT name FROM external_participant");
    assert_eq!(friends, vec!["Ana"], "one friend");
}

/// F42 (F13/F14): an edit that changes what friends owe on an archived "Por cobrar" unarchives
/// it, as tx_create would; no live leg that changed sits on an archived account.
#[test]
fn f42_an_edit_adding_friend_debt_unarchives_por_cobrar() {
    let mut env = Env::new("f42");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    env.ok("account_archive", json!({ "id": rid }));
    env.update(
        &id,
        shared(
            &card,
            "15.000",
            equal(vec![m(&me), friend("Ana"), friend("Bea")]),
        ),
    );
    assert!(
        !archived(&env, &rid),
        "Por cobrar holding new friend debt stayed archived"
    );
}

/// F46 (F42): an edit that moves a friend's debt to another friend at the same total unarchives
/// the archived "Por cobrar", as tx_create would.
#[test]
fn f46_moving_a_debt_to_another_friend_unarchives_por_cobrar() {
    let mut env = Env::new("f46");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    let id = env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Ana")])));
    let rid = env.receivables()[0]["id"].as_str().unwrap().to_owned();
    env.ok("account_archive", json!({ "id": rid }));
    env.update(
        &id,
        shared(&card, "10.000", equal(vec![m(&me), friend("Bea")])),
    );
    assert!(
        !archived(&env, &rid),
        "Bea's new debt sits on an archived Por cobrar"
    );
}

/// F48 (F40): every default-ignorable character is invisible in a friend's name.
#[test]
fn f48_default_ignorable_characters_are_invisible_in_friend_names() {
    let mut env = Env::new("f48");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    for blank in [
        "\u{FE0F}",
        "\u{206A}",
        "\u{E0020}",
        "\u{180B}",
        "\u{FFF9}",
        "\u{34F}",
    ] {
        let before = env.state();
        let e = env.err(
            "tx_create",
            json!({ "input": shared(&card, "10.000", equal(vec![m(&me), friend(blank)])) }),
        );
        field(&e, ErrorCode::Validation, "split.parts.1");
        assert_eq!(env.state(), before, "{blank:?}");
    }
}

/// F52 (F39/F40): a friend stored with invisible characters in its name is matched by its
/// visible name, both by a rename and by a typed name.
#[test]
fn f52_a_stored_look_alike_is_matched_by_its_visible_name() {
    let mut env = Env::new("f52");
    let me = env.me();
    let card = env.personal("Mi tarjeta", None, "CLP");
    env.create(shared(
        &card,
        "10.000",
        equal(vec![m(&me), friend("Ana\u{2068}")]),
    ));
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("Bea")])));
    let bea = env.texts("SELECT id FROM external_participant WHERE name = 'Bea'")[0].clone();
    let e = env.err(
        "participant_rename",
        json!({ "input": { "id": bea, "name": "Ana" } }),
    );
    field(&e, ErrorCode::Conflict, "name");
    env.create(shared(&card, "10.000", equal(vec![m(&me), friend("ana")])));
    assert_eq!(
        env.int("SELECT COUNT(*) FROM external_participant"),
        2,
        "no third friend"
    );
}
