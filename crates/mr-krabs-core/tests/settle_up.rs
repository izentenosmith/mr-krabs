//! Acceptance tests for M3 slice K2 (settle-up): REQ-210.
//! Every test acts through `commands::dispatch` on an app opened on a temp file; what was
//! persisted (legs, shares, change log) is read back through a second connection.
//! One test per brief criterion, named after it (`.workflow/brief.md`, Acceptance tests).

use std::collections::BTreeSet;
use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use serde_json::{Value, json};

/// A posting as stored: `(account_id, category_id, amount_minor)`.
type Leg = (Option<String>, Option<String>, i64);

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-k2-{name}-{}", std::process::id()));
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

    fn me(&mut self) -> String {
        self.ok("app_bootstrap", json!({}))["me"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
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
    fn account_with(&mut self, input: Value) -> String {
        self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    /// A personal checking account owned by `owner`, in `currency`.
    fn personal(&mut self, name: &str, owner: &str, currency: &str) -> String {
        self.account_with(json!({
            "name": name, "kind": "checking", "currency": currency, "scope": "personal",
            "ownerMemberId": owner
        }))
    }
    fn household(&mut self, name: &str) -> String {
        self.account_with(json!({ "name": name, "kind": "checking", "currency": "CLP" }))
    }
    fn balance(&mut self, account: &str) -> i64 {
        minor(&self.ok("account_get", json!({ "id": account }))["balance"])
    }
    /// The "Por cobrar" account of `owner` in `currency`.
    fn receivable(&mut self, owner: &str, currency: &str) -> String {
        self.ok(
            "account_list",
            json!({ "query": { "view": "combined", "includeArchived": true } }),
        )
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["account"].clone())
        .find(|a| {
            a["systemRole"] == "receivable"
                && a["ownerMemberId"] == owner
                && a["currency"] == currency
        })
        .unwrap_or_else(|| panic!("no Por cobrar for {owner} in {currency}"))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn create(&mut self, input: Value) -> String {
        self.ok("tx_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn get(&mut self, id: &str) -> Value {
        self.ok("tx_get", json!({ "id": id }))
    }
    fn row(&mut self, id: &str) -> Value {
        self.ok(
            "tx_list",
            json!({ "query": { "view": "combined", "limit": 500 } }),
        )["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} not listed"))
    }
    fn summary(&mut self) -> Value {
        self.ok("settle_up_summary", json!({}))
    }
    fn settle(&mut self, from: &str, to: &str, amount: Value, date: &str) -> Value {
        self.ok(
            "settlement_create",
            json!({ "input": { "fromAccountId": from, "toAccountId": to, "amount": amount,
                    "date": date } }),
        )
    }
    fn reimburse<S: AsRef<str>>(&mut self, participant: &str, shares: &[S], to: &str) -> Value {
        self.ok(
            "reimbursement_create",
            reimbursement(participant, shares, to),
        )
    }
    fn participant(&mut self, name: &str) -> String {
        self.ok("participant_list", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("no participant {name}"))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    /// The share id of `who` (member or participant id) on `entry`.
    fn share(&mut self, entry: &str, who: &str) -> String {
        self.get(entry)["split"]["shares"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["memberId"] == who || s["participantId"] == who)
            .unwrap_or_else(|| panic!("no share of {who} on {entry}"))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    /// `settledEntryId` of `who`'s share on `entry`, as `tx_get` reads it back.
    fn settled(&mut self, entry: &str, who: &str) -> Value {
        self.get(entry)["split"]["shares"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["memberId"] == who || s["participantId"] == who)
            .unwrap()["settledEntryId"]
            .clone()
    }
    /// Every live posting of the entry, sorted.
    fn legs(&self, entry: &str) -> Vec<Leg> {
        let raw = self.raw();
        let mut st = raw
            .connection()
            .prepare(
                "SELECT account_id, category_id, amount_minor FROM posting \
                 WHERE entry_id = ?1 AND deleted = 0",
            )
            .unwrap();
        let mut legs: Vec<Leg> = st
            .query_map([entry], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        legs.sort();
        legs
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
fn usd(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "USD" })
}
fn food() -> String {
    seed_id("expense.food.supermarket")
}
/// A shared expense paid from `account` on `date`.
fn shared(account: &str, amount: Value, date: &str, split: Value) -> Value {
    json!({
        "type": "expense", "accountId": account, "categoryId": food(),
        "amount": amount, "date": date, "description": "Supermercado", "split": split
    })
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
fn reimbursement<S: AsRef<str>>(participant: &str, shares: &[S], to: &str) -> Value {
    let ids: Vec<&str> = shares.iter().map(AsRef::as_ref).collect();
    json!({ "input": { "participantId": participant, "shareIds": ids, "toAccountId": to,
            "date": "2026-11-25" } })
}
fn settlement(from: &str, to: &str, amount: Value) -> Value {
    json!({ "input": { "fromAccountId": from, "toAccountId": to, "amount": amount,
            "date": "2026-11-25" } })
}
fn minor(money: &Value) -> i64 {
    money["minor"].as_str().unwrap().parse().unwrap()
}
fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}
fn leg(account: &str, minor: i64) -> Leg {
    (Some(account.to_owned()), None, minor)
}
fn sorted(mut legs: Vec<Leg>) -> Vec<Leg> {
    legs.sort();
    legs
}
/// `(currency, debtor, creditor, minor)` of every balance, in Rust's order.
fn balances(s: &Value) -> Vec<(String, Value, Value, i64)> {
    s["balances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["currency"].as_str().unwrap().to_owned(),
                b["debtorMemberId"].clone(),
                b["creditorMemberId"].clone(),
                minor(&b["amount"]),
            )
        })
        .collect()
}
fn owes(currency: &str, debtor: &str, creditor: &str, amount: i64) -> (String, Value, Value, i64) {
    (currency.to_owned(), json!(debtor), json!(creditor), amount)
}
fn even(currency: &str) -> (String, Value, Value, i64) {
    (currency.to_owned(), Value::Null, Value::Null, 0)
}
/// `(entryId, kind, payerMemberId, minor)` of the open entries, in Rust's order.
fn entries(s: &Value) -> Vec<(String, String, String, i64)> {
    s["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["entryId"].as_str().unwrap().to_owned(),
                e["kind"].as_str().unwrap().to_owned(),
                e["payerMemberId"].as_str().unwrap().to_owned(),
                minor(&e["amount"]),
            )
        })
        .collect()
}
fn open(entry: &str, kind: &str, payer: &str, amount: i64) -> (String, String, String, i64) {
    (entry.to_owned(), kind.to_owned(), payer.to_owned(), amount)
}
/// The receivable group of `owner` for `participant`.
fn group(s: &Value, owner: &str, participant: &str) -> Option<Value> {
    s["receivables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["ownerMemberId"] == owner && g["participantId"] == participant)
        .cloned()
}
/// `(shareId, entryId, minor)` of a group's shares, in Rust's order.
fn group_shares(g: &Value) -> Vec<(String, String, i64)> {
    g["shares"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["shareId"].as_str().unwrap().to_owned(),
                s["entryId"].as_str().unwrap().to_owned(),
                minor(&s["amount"]),
            )
        })
        .collect()
}
fn field(e: &ApiError, code: ErrorCode, name: &str, reason: Option<&str>) {
    assert_eq!(e.code, code, "{e} {:?}", e.fields);
    let got = e.fields.as_ref().and_then(|f| f.get(name));
    assert!(
        got.is_some(),
        "expected a field error on {name}: {e} {:?}",
        e.fields
    );
    if let Some(r) = reason {
        assert_eq!(got.unwrap(), &format!("errors.field.{r}"), "{e}");
    }
}
fn unknown() -> &'static str {
    "0190f0f0-0000-7000-8000-000000000000"
}
fn is_archived(env: &mut Env, account: &str) -> bool {
    env.ok("account_get", json!({ "id": account }))["account"]["isArchived"] == json!(true)
}
/// The ids of the accounts among these change-log rows.
fn accounts_in(written: &BTreeSet<(String, String)>) -> Vec<String> {
    written
        .iter()
        .filter(|(entity, _)| entity == "account")
        .map(|(_, id)| id.clone())
        .collect()
}
fn log_set(log: &[(String, String)]) -> BTreeSet<(String, String)> {
    log.iter().cloned().collect()
}

/// Two members, me (A) and the partner (B), each with a personal CLP checking account.
struct Two {
    env: Env,
    a: String,
    b: String,
    acc_a: String,
    acc_b: String,
}

fn two(name: &str) -> Two {
    let mut env = Env::new(name);
    let a = env.me();
    let b = env.add_partner();
    let acc_a = env.personal("Cuenta A", &a, "CLP");
    let acc_b = env.personal("Cuenta B", &b, "CLP");
    Two {
        env,
        a,
        b,
        acc_a,
        acc_b,
    }
}

// ───────────────────────────── criteria ─────────────────────────────

/// AC1 (tracer): A pays 10 000 shared equal with B → B owes A 5 000, one open entry.
#[test]
fn ac01_a_shared_equal_expense_means_the_partner_owes_half() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("ac01");
    let e = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b)]),
    ));
    let s = env.summary();
    assert_eq!(balances(&s), vec![owes("CLP", &b, &a, 5_000)], "{s}");
    assert_eq!(entries(&s), vec![open(&e, "shared", &a, 5_000)], "{s}");
    assert_eq!(s["entries"][0]["currency"], "CLP");
    assert_eq!(s["entries"][0]["date"], "2026-11-21");
    assert_eq!(s["receivables"], json!([]));
}

/// AC2: settlement_create B→A writes one settlement entry and zeroes the balance.
#[test]
fn ac02_a_settlement_from_the_debtor_zeroes_the_balance() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac02");
    env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b)]),
    ));
    let t = env.settle(&acc_b, &acc_a, clp("5.000"), "2026-11-22");
    let sid = id(&t);
    assert_eq!(t["kind"], "transfer", "{t}");
    assert_eq!(t["isSettlement"], true);
    assert_eq!(t["payerMemberId"], json!(b));
    assert_eq!(minor(&t["amount"]), 5_000);
    assert_eq!(t["accountId"], json!(acc_b));
    assert_eq!(t["toAccountId"], json!(acc_a));
    assert_eq!(
        env.legs(&sid),
        sorted(vec![leg(&acc_b, -5_000), leg(&acc_a, 5_000)])
    );
    assert_eq!(
        env.texts(&format!(
            "SELECT kind FROM journal_entry WHERE id = '{sid}'"
        )),
        vec!["settlement".to_owned()]
    );
    let s = env.summary();
    assert_eq!(balances(&s), vec![even("CLP")], "{s}");
    assert_eq!(s["balances"][0]["amount"]["currency"], "CLP");
    assert_eq!(s["entries"], json!([]));
}

/// AC3: a partial settlement leaves the rest; paying more than owed flips the balance.
#[test]
fn ac03_partial_and_over_payment() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac03");
    let e = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b)]),
    ));
    let s1 = id(&env.settle(&acc_b, &acc_a, clp("2.000"), "2026-11-22"));
    let s = env.summary();
    assert_eq!(balances(&s), vec![owes("CLP", &b, &a, 3_000)], "{s}");
    assert_eq!(
        entries(&s),
        vec![
            open(&s1, "settlement", &b, 2_000),
            open(&e, "shared", &a, 5_000)
        ]
    );
    let s2 = id(&env.settle(&acc_b, &acc_a, clp("7.000"), "2026-11-23"));
    let s = env.summary();
    assert_eq!(balances(&s), vec![owes("CLP", &a, &b, 4_000)], "{s}");
    assert_eq!(
        entries(&s),
        vec![
            open(&s2, "settlement", &b, 7_000),
            open(&s1, "settlement", &b, 2_000),
            open(&e, "shared", &a, 5_000),
        ]
    );
}

/// AC4: balances per currency, never converted; a USD settlement changes only USD.
#[test]
fn ac04_balances_are_per_currency_and_never_converted() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("ac04");
    let usd_a = env.personal("Dólares A", &a, "USD");
    let usd_b = env.personal("Dólares B", &b, "USD");
    let clp_e = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b)]),
    ));
    let usd_e = env.create(shared(
        &usd_b,
        usd("20,00"),
        "2026-11-21",
        equal(vec![m(&a), m(&b)]),
    ));
    let s = env.summary();
    assert_eq!(
        balances(&s),
        vec![owes("CLP", &b, &a, 5_000), owes("USD", &a, &b, 1_000)],
        "{s}"
    );
    assert_eq!(
        entries(&s),
        vec![
            open(&usd_e, "shared", &b, 1_000),
            open(&clp_e, "shared", &a, 5_000)
        ]
    );
    env.settle(&usd_a, &usd_b, usd("10,00"), "2026-11-22");
    let s = env.summary();
    assert_eq!(
        balances(&s),
        vec![owes("CLP", &b, &a, 5_000), even("USD")],
        "{s}"
    );
    assert_eq!(entries(&s), vec![open(&clp_e, "shared", &a, 5_000)]);
}

/// AC5: percent and fixed splits through K1's write path net as S1 says.
#[test]
fn ac05_percent_fixed_and_partner_paid_entries_net_out() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac05");
    let e1 = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-20",
        json!({ "mode": "percent", "parts": [valued(m(&a), "70"), valued(m(&b), "30")] }),
    ));
    let e2 = env.create(shared(
        &acc_b,
        clp("4.000"),
        "2026-11-21",
        json!({ "mode": "fixed", "parts": [valued(m(&a), "1.000"), valued(m(&b), "3.000")] }),
    ));
    let s = env.summary();
    assert_eq!(balances(&s), vec![owes("CLP", &b, &a, 2_000)], "{s}");
    assert_eq!(
        entries(&s),
        vec![
            open(&e2, "shared", &b, 1_000),
            open(&e1, "shared", &a, 3_000)
        ]
    );
}

/// AC6: friend shares are receivables per owner, friend and currency, never in the balance.
#[test]
fn ac06_friend_shares_are_receivables_never_balance() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac06");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let s = env.summary();
    assert_eq!(balances(&s), vec![owes("CLP", &b, &a, 5_000)], "{s}");
    assert_eq!(
        s["receivables"],
        json!([{
            "ownerMemberId": a, "participantId": ana, "participantName": "Ana",
            "currency": "CLP", "amount": s["receivables"][0]["amount"],
            "isAccountHidden": false,
            "shares": [{ "shareId": s1, "entryId": e1, "date": "2026-11-20",
                         "description": "Supermercado",
                         "amount": s["receivables"][0]["shares"][0]["amount"] }]
        }]),
        "{s}"
    );
    assert_eq!(minor(&s["receivables"][0]["amount"]), 5_000);

    let e2 = env.create(shared(
        &acc_a,
        clp("9.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let s2 = env.share(&e2, &ana);
    let s = env.summary();
    let g = group(&s, &a, &ana).unwrap();
    assert_eq!(minor(&g["amount"]), 8_000);
    assert_eq!(
        group_shares(&g),
        vec![(s2, e2, 3_000), (s1, e1.clone(), 5_000)]
    );

    env.create(shared(
        &acc_b,
        clp("6.000"),
        "2026-11-22",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let s = env.summary();
    assert_eq!(s["receivables"].as_array().unwrap().len(), 2, "{s}");
    assert_eq!(minor(&group(&s, &b, &ana).unwrap()["amount"]), 2_000);
    assert_eq!(minor(&group(&s, &a, &ana).unwrap()["amount"]), 8_000);
}

/// AC7: a reimbursement closes whole shares and moves the money out of Por cobrar.
#[test]
fn ac07_a_reimbursement_closes_the_shares_it_names() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("ac07");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let e2 = env.create(shared(
        &acc_a,
        clp("9.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let (s1, s2) = (env.share(&e1, &ana), env.share(&e2, &ana));
    let pc = env.receivable(&a, "CLP");
    assert_eq!(env.balance(&pc), 8_000);
    let before = balances(&env.summary());

    let r = env.reimburse(&ana, &[&s1, &s2], &acc_a);
    let rid = id(&r);
    assert_eq!(r["isSettlement"], false, "{r}");
    assert_eq!(r["kind"], "transfer");
    assert_eq!(minor(&r["amount"]), 8_000);
    assert_eq!(
        env.legs(&rid),
        sorted(vec![leg(&acc_a, 8_000), leg(&pc, -8_000)])
    );
    assert_eq!(env.settled(&e1, &ana), json!(rid));
    assert_eq!(env.settled(&e2, &ana), json!(rid));
    assert_eq!(env.balance(&pc), 0);
    let s = env.summary();
    assert_eq!(s["receivables"], json!([]), "{s}");
    assert_eq!(balances(&s), before);
}

/// AC8: reimbursing a subset leaves the group with the rest.
#[test]
fn ac08_a_partial_set_of_shares_leaves_the_rest_open() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("ac08");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let e2 = env.create(shared(
        &acc_a,
        clp("9.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let (s1, s2) = (env.share(&e1, &ana), env.share(&e2, &ana));
    env.reimburse(&ana, &[&s1], &acc_a);
    let s = env.summary();
    let g = group(&s, &a, &ana).unwrap();
    assert_eq!(minor(&g["amount"]), 3_000, "{s}");
    assert_eq!(group_shares(&g), vec![(s2, e2.clone(), 3_000)]);
    assert_eq!(env.settled(&e2, &ana), Value::Null);
}

/// AC9: deleting a reimbursement reopens its shares; the shared entry can then be deleted.
#[test]
fn ac09_deleting_a_reimbursement_reopens_its_shares() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("ac09");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let pc = env.receivable(&a, "CLP");
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    let e = env.err("tx_delete", json!({ "id": e1 }));
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");

    env.ok("tx_delete", json!({ "id": rid }));
    assert_eq!(env.settled(&e1, &ana), Value::Null);
    assert_eq!(
        env.int(&format!(
            "SELECT count(*) FROM entry_share WHERE settled_entry_id = '{rid}'"
        )),
        0
    );
    assert_eq!(env.balance(&pc), 5_000);
    let s = env.summary();
    assert_eq!(minor(&group(&s, &a, &ana).unwrap()["amount"]), 5_000, "{s}");
    env.ok("tx_delete", json!({ "id": e1 }));
}

/// AC10: rows mark settlements and reimbursements; neither is spending or income.
#[test]
fn ac10_rows_mark_settlements_and_reimbursements_and_reports_ignore_them() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac10");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let reports = |env: &mut Env| -> Vec<Value> {
        let mut out = Vec::new();
        for view in ["personal", "household", "combined"] {
            let q = json!({ "from": "2026-11", "to": "2026-11", "view": view });
            out.push(env.ok("report_spending", json!({ "query": q.clone() }))["total"].clone());
            let months = env.ok("report_cash_flow", json!({ "query": q }))["months"].clone();
            for mo in months.as_array().unwrap() {
                out.push(mo["income"].clone());
                out.push(mo["expense"].clone());
            }
        }
        out
    };
    let before = reports(&mut env);
    let sid = id(&env.settle(&acc_b, &acc_a, clp("5.000"), "2026-11-22"));
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    assert_eq!(reports(&mut env), before);

    for (entry, settlement, participant) in [
        (&sid, true, Value::Null),
        (&rid, false, json!(ana)),
        (&e1, false, Value::Null),
    ] {
        let d = env.get(entry);
        assert_eq!(d["isSettlement"], settlement, "{d}");
        assert_eq!(d["reimbursedParticipantId"], participant, "{d}");
        let r = env.row(entry);
        assert_eq!(r["isSettlement"], settlement, "{r}");
        assert_eq!(r["reimbursedParticipantId"], participant, "{r}");
    }
    // Deleting it reopens its shares, so it names no friend any more (DEC-244).
    env.ok("tx_delete", json!({ "id": rid }));
    assert_eq!(env.get(&rid)["reimbursedParticipantId"], Value::Null);
}

/// AC11: every row the three writes touch is in the change log, and nothing else.
#[test]
fn ac11_every_write_is_in_the_change_log() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac11");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let postings = |env: &Env, entry: &str| -> Vec<(String, String)> {
        env.texts(&format!(
            "SELECT id FROM posting WHERE entry_id = '{entry}'"
        ))
        .into_iter()
        .map(|p| ("posting".to_owned(), p))
        .collect()
    };

    let n = env.log().len();
    let sid = id(&env.settle(&acc_b, &acc_a, clp("5.000"), "2026-11-22"));
    let mut expected: BTreeSet<_> = postings(&env, &sid).into_iter().collect();
    expected.insert(("journal_entry".to_owned(), sid.clone()));
    assert_eq!(log_set(&env.log()[n..]), expected);

    let n = env.log().len();
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    let mut expected: BTreeSet<_> = postings(&env, &rid).into_iter().collect();
    expected.insert(("journal_entry".to_owned(), rid.clone()));
    expected.insert(("entry_share".to_owned(), s1.clone()));
    assert_eq!(log_set(&env.log()[n..]), expected);

    let n = env.log().len();
    env.ok("tx_delete", json!({ "id": rid }));
    assert_eq!(log_set(&env.log()[n..]), expected);
}

/// AC12: one member lists receivables only; two members with nothing shared, nothing.
#[test]
fn ac12_one_member_and_nothing_shared() {
    let mut env = Env::new("ac12");
    let a = env.me();
    let acc_a = env.personal("Cuenta A", &a, "CLP");
    env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-20",
        equal(vec![m(&a), friend("Ana")]),
    ));
    let s = env.summary();
    assert_eq!(s["balances"], json!([]), "{s}");
    assert_eq!(s["entries"], json!([]));
    assert_eq!(s["receivables"].as_array().unwrap().len(), 1);

    let Two { mut env, .. } = two("ac12b");
    assert_eq!(
        env.summary(),
        json!({ "balances": [], "entries": [], "receivables": [] })
    );
}

/// AC13: settlement_create refusals, each on its field, writing nothing.
#[test]
fn ac13_settlement_refusals() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac13");
    let acc_a2 = env.personal("Ahorro A", &a, "CLP");
    let house = env.household("Casa");
    let usd_b = env.personal("Dólares B", &b, "USD");
    let gone = env.personal("Vieja B", &b, "CLP");
    env.ok("account_archive", json!({ "id": gone }));
    env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let pc = env.receivable(&a, "CLP");
    let before = env.state();

    // The transfer path's own refusals: the same code and field tx_create gives.
    for (from, to, path) in [
        (acc_a.as_str(), acc_a.as_str(), "toAccountId"),
        (pc.as_str(), acc_b.as_str(), "fromAccountId"),
        (acc_a.as_str(), gone.as_str(), "toAccountId"),
        (acc_a.as_str(), unknown(), "toAccountId"),
    ] {
        let transfer = json!({ "input": { "type": "transfer", "fromAccountId": from,
            "toAccountId": to, "amount": clp("1.000"), "date": "2026-11-25" } });
        let want = env.err("tx_create", transfer);
        let got = env.err("settlement_create", settlement(from, to, clp("1.000")));
        assert_eq!(got.code, want.code, "{from}→{to}: {got}");
        assert_eq!(
            got.fields.as_ref().and_then(|f| f.get(path)),
            want.fields.as_ref().and_then(|f| f.get(path)),
            "{from}→{to}: {got:?} vs {want:?}"
        );
        assert!(got.fields.as_ref().is_some_and(|f| f.contains_key(path)));
    }
    let cases: Vec<(Value, &str, &str)> = vec![
        (
            settlement(&acc_a, &acc_a2, clp("1.000")),
            "toAccountId",
            "sameMember",
        ),
        (
            settlement(&house, &acc_b, clp("1.000")),
            "fromAccountId",
            "notPersonal",
        ),
        (
            settlement(&acc_a, &house, clp("1.000")),
            "toAccountId",
            "notPersonal",
        ),
        (
            settlement(&acc_a, &usd_b, clp("1.000")),
            "toAccountId",
            "currencyMismatch",
        ),
        (
            settlement(&acc_a, &acc_b, usd("1,00")),
            "amount",
            "currencyMismatch",
        ),
        (
            settlement(&acc_a, &acc_b, clp("0")),
            "amount",
            "invalidAmount",
        ),
        (
            settlement(&acc_a, &acc_b, clp("-5")),
            "amount",
            "invalidAmount",
        ),
        (
            settlement(&acc_a, &acc_b, clp("abc")),
            "amount",
            "invalidAmount",
        ),
    ];
    for (args, path, reason) in cases {
        let e = env.err("settlement_create", args);
        field(&e, ErrorCode::Validation, path, Some(reason));
    }
    let mut bad_date = settlement(&acc_a, &acc_b, clp("1.000"));
    bad_date["input"]["date"] = json!("2026-02-30");
    field(
        &env.err("settlement_create", bad_date),
        ErrorCode::Validation,
        "date",
        None,
    );
    let mut long = settlement(&acc_a, &acc_b, clp("1.000"));
    long["input"]["description"] = json!("x".repeat(501));
    field(
        &env.err("settlement_create", long),
        ErrorCode::Validation,
        "description",
        None,
    );
    assert_eq!(env.state(), before);
}

/// AC14: reimbursement_create refusals, writing nothing.
#[test]
fn ac14_reimbursement_refusals() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac14");
    let house = env.household("Casa");
    let gone_a = env.personal("Vieja A", &a, "CLP");
    env.ok("account_archive", json!({ "id": gone_a }));
    let usd_a = env.personal("Dólares A", &a, "USD");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let member_share = env.share(&e1, &a);
    let eb = env.create(shared(
        &acc_b,
        clp("6.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let s_b = env.share(&eb, &ana);
    let eu = env.create(shared(
        &usd_a,
        usd("30,00"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let s_usd = env.share(&eu, &ana);
    let eg = env.create(shared(
        &acc_a,
        clp("12.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), friend("Gabi")]),
    ));
    let gabi = env.participant("Gabi");
    let s_g = env.share(&eg, &gabi);
    let ed = env.create(shared(
        &acc_a,
        clp("6.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let s_del = env.share(&ed, &ana);
    env.ok("tx_delete", json!({ "id": ed }));
    let er = env.create(shared(
        &acc_a,
        clp("3.000"),
        "2026-11-21",
        equal(vec![m(&a), m(&b), p(&ana)]),
    ));
    let s_done = env.share(&er, &ana);
    env.reimburse(&ana, &[&s_done], &acc_a);
    let pc = env.receivable(&a, "CLP");
    let before = env.state();

    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec![], "required"),
        (vec![s1.as_str(), s1.as_str()], "duplicate"),
        (vec![member_share.as_str()], "invalid"),
        (vec![s_g.as_str()], "invalid"),
        (vec![unknown()], "invalid"),
        (vec![s_del.as_str()], "invalid"),
        (vec![s1.as_str(), s_b.as_str()], "mixed"),
        (vec![s1.as_str(), s_usd.as_str()], "mixed"),
    ];
    for (ids, reason) in cases {
        let e = env.err("reimbursement_create", reimbursement(&ana, &ids, &acc_a));
        field(&e, ErrorCode::Validation, "shareIds", Some(reason));
    }
    let e = env.err(
        "reimbursement_create",
        reimbursement(&ana, &[&s_done], &acc_a),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    let e = env.err(
        "reimbursement_create",
        reimbursement(unknown(), &[&s1], &acc_a),
    );
    field(&e, ErrorCode::NotFound, "participantId", None);
    for to in [&acc_b, &house, &gone_a, &usd_a, &pc] {
        let e = env.err("reimbursement_create", reimbursement(&ana, &[&s1], to));
        field(&e, ErrorCode::Validation, "toAccountId", None);
    }
    assert_eq!(env.state(), before);
}

/// DEC-771: what a friend pays back at once is held to the limit too, though nobody typed it.
#[test]
fn a_reimbursement_over_the_limit_of_an_amount_is_refused() {
    let Two {
        mut env, a, acc_a, ..
    } = two("reimburse-limit");
    let largest = clp("1.000.000.000.000.000");
    let spend = |with: Value| {
        let split = equal(vec![m(&a), with]);
        shared(&acc_a, largest.clone(), "2026-11-20", split)
    };
    let first = env.create(spend(friend("Ana")));
    let ana = env.participant("Ana");
    let mut shares = vec![env.share(&first, &ana)];
    for _ in 0..2 {
        let entry = env.create(spend(p(&ana)));
        shares.push(env.share(&entry, &ana));
    }
    let before = env.state();
    let e = env.err("reimbursement_create", reimbursement(&ana, &shares, &acc_a));
    field(&e, ErrorCode::Validation, "shareIds", Some("outOfRange"));
    assert_eq!(env.state(), before);
    // Two halves are the limit itself.
    env.reimburse(&ana, &shares[..2], &acc_a);
}

/// AC15 (X-210): no reimbursement for an entry with no friend share; a deleted reimbursement
/// reads back as its two legs.
#[test]
fn ac15_no_friend_share_no_reimbursement_and_a_deleted_one_reads_back() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("ac15");
    let plain = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-19",
        equal(vec![m(&a), m(&b)]),
    ));
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let (ma, mb) = (env.share(&plain, &a), env.share(&plain, &b));
    let before = env.state();
    let e = env.err(
        "reimbursement_create",
        reimbursement(&ana, &[&ma, &mb], &acc_a),
    );
    field(&e, ErrorCode::Validation, "shareIds", Some("invalid"));
    assert_eq!(env.state(), before);

    let s1 = env.share(&e1, &ana);
    let pc = env.receivable(&a, "CLP");
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    env.ok("tx_delete", json!({ "id": rid }));
    let d = env.get(&rid);
    assert_eq!(d["deleted"], true, "{d}");
    assert_eq!(d["kind"], "transfer");
    assert_eq!(d["accountId"], json!(pc));
    assert_eq!(d["toAccountId"], json!(acc_a));
    assert_eq!(minor(&d["amount"]), 5_000);
}

/// AC16: settlements and reimbursements are not edited; a deleted settlement leaves the
/// balance.
#[test]
fn ac16_settlements_and_reimbursements_are_not_edited() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac16");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let sid = id(&env.settle(&acc_b, &acc_a, clp("2.000"), "2026-11-22"));
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    let before = env.state();
    for entry in [&sid, &rid] {
        let input = json!({ "type": "transfer", "fromAccountId": acc_b, "toAccountId": acc_a,
            "amount": clp("1.000"), "date": "2026-11-22" });
        let e = env.err("tx_update", json!({ "id": entry, "input": input }));
        assert_eq!(e.code, ErrorCode::Validation, "{entry}: {e}");
    }
    assert_eq!(env.state(), before);
    assert_eq!(balances(&env.summary()), vec![owes("CLP", &b, &a, 3_000)]);
    env.ok("tx_delete", json!({ "id": sid }));
    assert_eq!(balances(&env.summary()), vec![owes("CLP", &b, &a, 5_000)]);
}

/// AC17: a settlement is restored only while its accounts still qualify; a reimbursement is
/// never restored (DEC-244).
#[test]
fn ac17_restore_rules() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac17");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let sid = id(&env.settle(&acc_b, &acc_a, clp("2.000"), "2026-11-22"));
    env.ok("tx_delete", json!({ "id": sid }));
    env.ok("tx_restore", json!({ "id": sid }));
    assert_eq!(balances(&env.summary()), vec![owes("CLP", &b, &a, 3_000)]);

    let to = env.personal("Otra A", &a, "CLP");
    let s2 = id(&env.settle(&acc_b, &to, clp("1.000"), "2026-11-23"));
    env.ok("tx_delete", json!({ "id": s2 }));
    env.ok("account_archive", json!({ "id": to }));
    let e = env.err("tx_restore", json!({ "id": s2 }));
    assert_eq!(e.code, ErrorCode::Validation, "{e}");
    assert_eq!(env.get(&s2)["deleted"], true);

    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    env.ok("tx_delete", json!({ "id": rid }));
    let before = env.state();
    let e = env.err("tx_restore", json!({ "id": rid }));
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    assert_eq!(env.state(), before);
}

/// AC18 (DEC-243): an account with a live settlement leg keeps its scope and owner.
#[test]
fn ac18_an_account_with_a_settlement_keeps_scope_and_owner() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("ac18");
    let spare = env.personal("Libre A", &a, "CLP");
    env.settle(&acc_b, &acc_a, clp("2.000"), "2026-11-22");
    let input = |name: &str, scope: &str, owner: Option<&str>| {
        let mut i = json!({ "name": name, "kind": "checking", "currency": "CLP", "scope": scope });
        if let Some(o) = owner {
            i["ownerMemberId"] = json!(o);
        }
        i
    };
    // Contrast: the rule is about settlement legs; an account without one may change owner.
    env.ok(
        "account_update",
        json!({ "id": spare, "input": input("Libre A", "personal", Some(b.as_str())) }),
    );
    let before = env.state();
    for change in [
        input("Cuenta A", "personal", Some(b.as_str())),
        input("Cuenta A", "household", None),
    ] {
        let e = env.err("account_update", json!({ "id": acc_a, "input": change }));
        assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    }
    assert_eq!(env.state(), before);
    env.ok(
        "account_update",
        json!({ "id": acc_a, "input": input("Cuenta A2", "personal", Some(a.as_str())) }),
    );
    env.ok("account_archive", json!({ "id": acc_a }));
}

/// AC19: no M3 command answers NOT_IMPLEMENTED any more.
#[test]
fn ac19_no_m3_command_answers_not_implemented() {
    let Two { mut env, acc_a, .. } = two("ac19");
    for (name, args) in [
        ("settle_up_summary", json!({})),
        (
            "settlement_create",
            json!({ "input": { "fromAccountId": acc_a, "toAccountId": unknown(),
                    "amount": clp("1.000"), "date": "2026-11-21" } }),
        ),
        (
            "reimbursement_create",
            json!({ "input": { "participantId": unknown(), "shareIds": [unknown()],
                    "toAccountId": acc_a, "date": "2026-11-21" } }),
        ),
    ] {
        let r = env.call(name, args.clone());
        assert!(
            !matches!(&r, Err(e) if e.code == ErrorCode::NotImplemented),
            "{name} {args}: {r:?}"
        );
    }
}

// ─────────────────── remediation (tyr-verdict iteration 1) ───────────────────

/// F2: a reimbursement on an archived "Por cobrar" unarchives it in the same write, as K1 does
/// when a new split reuses it, so no live leg sits on an archived account.
#[test]
fn f2_a_reimbursement_unarchives_its_por_cobrar() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("f2");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let pc = env.receivable(&a, "CLP");
    env.ok("account_archive", json!({ "id": pc }));
    let archived =
        |env: &mut Env| env.ok("account_get", json!({ "id": pc }))["account"]["isArchived"].clone();
    assert_eq!(archived(&mut env), json!(true));
    let before = env.log().len();
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    assert_eq!(archived(&mut env), json!(false));
    let written = log_set(&env.log()[before..]);
    assert!(
        written.contains(&("account".to_owned(), pc.clone())),
        "{written:?}"
    );
    assert!(
        written.contains(&("journal_entry".to_owned(), rid)),
        "{written:?}"
    );
}

/// X-1005: deleting a reimbursement reopens the friend's debt, so its archived "Por cobrar"
/// comes back in the same write, while the archived account it was paid into stays archived.
#[test]
fn x1005_deleting_a_reimbursement_unarchives_its_por_cobrar() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        ..
    } = two("x1005");
    let e1 = env.create(shared(
        &acc_a,
        clp("15.000"),
        "2026-11-20",
        equal(vec![m(&a), m(&b), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let pc = env.receivable(&a, "CLP");
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    env.ok("account_archive", json!({ "id": pc }));
    env.ok("account_archive", json!({ "id": acc_a }));
    let before = env.log().len();
    env.ok("tx_delete", json!({ "id": rid }));
    assert_eq!(env.balance(&pc), 5_000);
    assert!(
        !is_archived(&mut env, &pc),
        "a live debt on an archived account"
    );
    let written = log_set(&env.log()[before..]);
    assert_eq!(accounts_in(&written), vec![pc]);
    assert!(
        written.contains(&("journal_entry".to_owned(), rid)),
        "{written:?}"
    );
}

/// X-1005: deleting a shared expense nobody paid back leaves nothing owed on its archived
/// "Por cobrar", which stays archived.
#[test]
fn x1005_deleting_an_unpaid_shared_expense_leaves_its_por_cobrar_archived() {
    let Two {
        mut env, a, acc_a, ..
    } = two("x1005-expense");
    let e1 = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-20",
        equal(vec![m(&a), friend("Ana")]),
    ));
    let pc = env.receivable(&a, "CLP");
    env.ok("account_archive", json!({ "id": pc }));
    let before = env.log().len();
    env.ok("tx_delete", json!({ "id": e1 }));
    assert_eq!(env.balance(&pc), 0);
    assert!(is_archived(&mut env, &pc));
    let written = log_set(&env.log()[before..]);
    assert_eq!(accounts_in(&written), Vec::<String>::new());
}

/// X-1005: deleting a reimbursement whose "Por cobrar" is not archived writes no account row.
#[test]
fn x1005_deleting_a_reimbursement_on_an_active_por_cobrar_writes_no_account() {
    let Two {
        mut env, a, acc_a, ..
    } = two("x1005-active");
    let e1 = env.create(shared(
        &acc_a,
        clp("10.000"),
        "2026-11-20",
        equal(vec![m(&a), friend("Ana")]),
    ));
    let ana = env.participant("Ana");
    let s1 = env.share(&e1, &ana);
    let pc = env.receivable(&a, "CLP");
    let rid = id(&env.reimburse(&ana, &[&s1], &acc_a));
    let before = env.log().len();
    env.ok("tx_delete", json!({ "id": rid }));
    assert!(!is_archived(&mut env, &pc));
    let written = log_set(&env.log()[before..]);
    assert_eq!(accounts_in(&written), Vec::<String>::new());
}

/// F1 + F9: restoring a deleted settlement re-checks its accounts as `settlement_create`
/// does, with the same field and reason, and writes nothing when they no longer qualify.
#[test]
fn f1_f9_a_settlement_restore_re_checks_its_accounts_with_fields() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("f1");
    let account = |name: &str, scope: &str, owner: Option<&str>| {
        let mut i = json!({ "name": name, "kind": "checking", "currency": "CLP", "scope": scope });
        if let Some(o) = owner {
            i["ownerMemberId"] = json!(o);
        }
        i
    };
    // From account turned household while the settlement was deleted.
    let s1 = id(&env.settle(&acc_b, &acc_a, clp("2.000"), "2026-11-22"));
    env.ok("tx_delete", json!({ "id": s1 }));
    env.ok("tx_restore", json!({ "id": s1 }));
    env.ok("tx_delete", json!({ "id": s1 }));
    env.ok(
        "account_update",
        json!({ "id": acc_b, "input": account("Cuenta B", "household", None) }),
    );
    let want = env.err(
        "settlement_create",
        settlement(&acc_b, &acc_a, clp("2.000")),
    );
    field(
        &want,
        ErrorCode::Validation,
        "fromAccountId",
        Some("notPersonal"),
    );
    let before = env.state();
    let e = env.err("tx_restore", json!({ "id": s1 }));
    field(
        &e,
        ErrorCode::Validation,
        "fromAccountId",
        Some("notPersonal"),
    );
    assert_eq!(env.state(), before);
    assert_eq!(env.get(&s1)["deleted"], true);

    // From account now owned by the to account's member.
    let acc_c = env.personal("Cuenta C", &a, "CLP");
    let b2 = env.personal("Cuenta B2", &b, "CLP");
    let s2 = id(&env.settle(&b2, &acc_c, clp("1.000"), "2026-11-23"));
    env.ok("tx_delete", json!({ "id": s2 }));
    env.ok(
        "account_update",
        json!({ "id": b2, "input": account("Cuenta B2", "personal", Some(a.as_str())) }),
    );
    let want = env.err("settlement_create", settlement(&b2, &acc_c, clp("1.000")));
    let before = env.state();
    let e = env.err("tx_restore", json!({ "id": s2 }));
    assert_eq!(e.code, want.code, "{e}");
    assert_eq!(e.fields, want.fields, "{e:?} vs {want:?}");
    assert_eq!(env.state(), before);
}

/// F14 (DEC-243): only a live settlement leg fixes an account's scope and owner; once the
/// settlement is deleted, both its accounts may change again.
#[test]
fn f14_a_deleted_settlement_frees_its_accounts() {
    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("f14");
    let account = |name: &str, owner: &str| {
        json!({ "name": name, "kind": "checking", "currency": "CLP", "scope": "personal",
                "ownerMemberId": owner })
    };
    let sid = id(&env.settle(&acc_b, &acc_a, clp("2.000"), "2026-11-22"));
    // Contrast: while it is live, neither side may change owner.
    for (acc, name, owner) in [(&acc_a, "Cuenta A", &b), (&acc_b, "Cuenta B", &a)] {
        let e = env.err(
            "account_update",
            json!({ "id": acc, "input": account(name, owner) }),
        );
        assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    }
    env.ok("tx_delete", json!({ "id": sid }));
    env.ok(
        "account_update",
        json!({ "id": acc_a, "input": account("Cuenta A", &b) }),
    );
    env.ok(
        "account_update",
        json!({ "id": acc_b, "input": account("Cuenta B", &a) }),
    );
}

/// F15: the summary and settlement clauses of the contract no other test pins.
#[test]
fn f15_order_description_cleared_legs_and_before_onboarding() {
    // Before household_create: the household-read error.
    let dir = std::env::temp_dir().join(format!("mrk-k2-f15-fresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut fresh = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
    let e = dispatch(&mut fresh, "settle_up_summary", json!({})).unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound, "{e}");
    assert_eq!(e.message, "create the household first");
    drop(fresh);
    let _ = std::fs::remove_dir_all(&dir);

    let Two {
        mut env,
        a,
        b,
        acc_a,
        acc_b,
    } = two("f15");
    // Description as typed, empty when omitted; legs cleared.
    let typed = env.ok(
        "settlement_create",
        json!({ "input": { "fromAccountId": acc_b, "toAccountId": acc_a, "amount": clp("100"),
                "date": "2026-11-22", "description": "Pago de noviembre" } }),
    );
    assert_eq!(typed["description"], "Pago de noviembre");
    assert_eq!(typed["status"], "cleared");
    let bare = env.settle(&acc_b, &acc_a, clp("100"), "2026-11-22");
    assert_eq!(bare["description"], "");
    assert_eq!(env.get(&id(&bare))["status"], "cleared");

    // Groups: by participant name, then owner, then currency.
    let usd_a = env.personal("Dólares A", &a, "USD");
    for (acc, amount, who) in [
        (acc_a.as_str(), clp("3.000"), "Beto"),
        (usd_a.as_str(), usd("3,00"), "Ana"),
        (acc_b.as_str(), clp("3.000"), "Ana"),
        (acc_a.as_str(), clp("3.000"), "Ana"),
    ] {
        let payer = if acc == acc_b { &b } else { &a };
        env.create(shared(
            acc,
            amount,
            "2026-11-20",
            equal(vec![m(payer), friend(who)]),
        ));
    }
    let groups: Vec<(String, String, String)> = env.summary()["receivables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let s = |k: &str| g[k].as_str().unwrap().to_owned();
            (s("participantName"), s("ownerMemberId"), s("currency"))
        })
        .collect();
    let mut want = vec![
        ("Ana".to_owned(), a.clone(), "CLP".to_owned()),
        ("Ana".to_owned(), a.clone(), "USD".to_owned()),
        ("Ana".to_owned(), b.clone(), "CLP".to_owned()),
        ("Beto".to_owned(), a.clone(), "CLP".to_owned()),
    ];
    want.sort();
    assert_eq!(groups, want);
}
