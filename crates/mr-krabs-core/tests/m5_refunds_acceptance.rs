//! Acceptance tests for M5 slice F1 (refunds): REQ-503 (DEC-501, ADR-0009).
//! Every test acts through `commands::dispatch` on an app opened on a temp file; what was
//! persisted is read back through a second connection. A refund written "as raw rows" is one
//! that was in the database before `tx_create` could write any.
//! One test per brief criterion, named after it (`.workflow/brief.md`, Acceptance tests).

use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A posting as stored: `(id, leg, account_id, category_id, amount_minor)`.
type Leg = (String, String, Option<String>, Option<String>, i64);

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
    checking: String,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-f1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let mut app = App::open(&path).unwrap();
        app.set_today(Some("2026-12-24")).unwrap();
        let mut env = Self {
            dir,
            path,
            app,
            checking: String::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.checking = env.account(json!({ "name": "Cuenta corriente" }));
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

    fn one(&self, sql: &str) -> String {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    /// Everything a transaction command could have written.
    fn state(&self) -> String {
        let raw = self.raw();
        let mut out = String::new();
        for t in [
            "account",
            "journal_entry",
            "posting",
            "entry_share",
            "recurring_rule",
            "change_log",
        ] {
            let mut st = raw
                .connection()
                .prepare(&format!("SELECT * FROM {t} ORDER BY 1"))
                .unwrap();
            let cols = st.column_count();
            let rows: Vec<String> = st
                .query_map([], |r| {
                    Ok((0..cols)
                        .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                        .collect::<Vec<_>>()
                        .join(","))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            out.push_str(&format!("{t}:{}\n", rows.join(";")));
        }
        out
    }

    /// A CLP checking account unless `input` says otherwise.
    fn account(&mut self, input: Value) -> String {
        let mut full = json!({ "kind": "checking", "currency": "CLP" });
        for (k, v) in input.as_object().unwrap() {
            full[k] = v.clone();
        }
        text(&self.ok("account_create", json!({ "input": full }))["id"])
    }
    fn balance(&mut self, account: &str) -> i64 {
        minor(&self.ok("account_get", json!({ "id": account }))["balance"])
    }
    fn create(&mut self, input: Value) -> Value {
        self.ok("tx_create", json!({ "input": input }))
    }
    fn create_id(&mut self, input: Value) -> String {
        text(&self.create(input)["id"])
    }
    fn update(&mut self, id: &str, input: Value) -> Value {
        self.ok("tx_update", json!({ "id": id, "input": input }))
    }
    fn get(&mut self, id: &str) -> Value {
        self.ok("tx_get", json!({ "id": id }))
    }
    fn list(&mut self, query: Value) -> Vec<Value> {
        self.ok("tx_list", json!({ "query": query }))["items"]
            .as_array()
            .unwrap()
            .clone()
    }
    fn row(&mut self, query: Value, id: &str) -> Value {
        self.list(query)
            .into_iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id} not listed"))
    }

    /// The entry's live legs, account leg first.
    fn legs(&self, entry: &str) -> Vec<Leg> {
        let raw = self.raw();
        let mut st = raw
            .connection()
            .prepare(
                "SELECT id, leg, account_id, category_id, amount_minor FROM posting \
                 WHERE entry_id = ?1 AND deleted = 0 ORDER BY leg",
            )
            .unwrap();
        st.query_map([entry], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    /// A refund as rows, the way one could be in a database before this change.
    fn raw_refund(&self, id: &str, account: &str, category: &str, amount: i64, date: &str) {
        self.exec(&format!(
            "INSERT INTO journal_entry (id, entry_date, kind, hlc, hlc_device) \
                 VALUES ('{id}', '{date}', 'regular', 1, 'dev-a');
             INSERT INTO posting (id, entry_id, leg, account_id, amount_minor, currency_code, \
                 status, hlc, hlc_device) \
                 VALUES ('{id}-a', '{id}', 'account', '{account}', {amount}, 'CLP', \
                 'cleared', 1, 'dev-a');
             INSERT INTO posting (id, entry_id, leg, category_id, amount_minor, currency_code, \
                 hlc, hlc_device) \
                 VALUES ('{id}-c', '{id}', 'category', '{category}', -{amount}, 'CLP', \
                 1, 'dev-a');"
        ));
    }

    /// Marks the entry's account leg reconciled against a statement of `account`.
    fn reconcile(&self, entry: &str, account: &str) {
        self.exec(&format!(
            "INSERT INTO reconciliation (id, account_id, statement_date, statement_balance_minor, \
                 status, hlc, hlc_device) \
             VALUES ('rec-{entry}', '{account}', '2026-11-30', 0, 'open', 0, ''); \
             UPDATE posting SET status = 'reconciled', reconciliation_id = 'rec-{entry}' \
             WHERE entry_id = '{entry}' AND leg = 'account' AND account_id = '{account}';"
        ));
    }

    /// The category's actual in November 2026, from the budget matrix.
    fn actual(&mut self, category: &str) -> i64 {
        let m = self.ok(
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": "combined" } }),
        );
        m["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["category"]["id"] == category)
            .map(|r| minor(&r["months"][NOV]["actual"]))
            .unwrap_or_default()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const NOV: usize = 10;
const RAW: &str = "0190b000-0000-7000-8000-0000000f1001";
const NOBODY: &str = "0190b000-0000-7000-8000-0000000f1fff";

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("not text: {v}"))
        .to_owned()
}
fn minor(v: &Value) -> i64 {
    text(&v["minor"]).parse().unwrap()
}
fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn clothes() -> String {
    seed_id("expense.food.supermarket")
}
fn fuel() -> String {
    seed_id("expense.transport.fuel")
}
fn salary() -> String {
    seed_id("income.salary")
}
fn category_tx(kind: &str, account: &str, category: &str, amount: &str, date: &str) -> Value {
    json!({
        "type": kind, "accountId": account, "categoryId": category,
        "amount": clp(amount), "date": date, "description": "Cambio de talla"
    })
}
fn refund(account: &str, amount: &str) -> Value {
    category_tx("refund", account, &clothes(), amount, "2026-11-20")
}
fn expense(account: &str, amount: &str) -> Value {
    category_tx("expense", account, &clothes(), amount, "2026-11-20")
}
fn with(input: &Value, key: &str, value: Value) -> Value {
    let mut out = input.clone();
    out[key] = value;
    out
}
fn reason(e: &ApiError, field: &str) -> Option<String> {
    e.fields.as_ref().and_then(|f| f.get(field).cloned())
}

// ───────────────────────────── Writing and reading ─────────────────────────────

/// AC1 (tracer bullet).
#[test]
fn ac1_a_refund_is_created_read_and_listed_as_a_refund() {
    let mut env = Env::new("ac1");
    let checking = env.checking.clone();
    let created = env.create(refund(&checking, "12.000"));
    assert_eq!(created["kind"], "refund");
    assert_eq!(created["amount"]["minor"], "12000");
    assert_eq!(created["accountId"], checking.as_str());
    assert_eq!(created["categoryId"], clothes());
    assert_eq!(created["description"], "Cambio de talla");
    let id = text(&created["id"]);
    assert_eq!(env.get(&id), created);

    let row = env.row(json!({ "view": "combined" }), &id);
    assert_eq!(row["kind"], "refund");
    assert_eq!(row["categoryId"], clothes());
    assert_eq!(
        row["amount"],
        json!({ "minor": "12000", "currency": "CLP", "display": "+$12.000" })
    );
    assert_eq!(env.balance(&checking), 12_000);
}

/// AC2: nothing stored says it is a refund.
#[test]
fn ac2_a_refund_is_a_regular_entry_of_two_legs_and_nothing_else() {
    let mut env = Env::new("ac2");
    let checking = env.checking.clone();
    let id = env.create_id(refund(&checking, "12.000"));
    let legs: Vec<_> = env
        .legs(&id)
        .into_iter()
        .map(|(_, leg, a, c, n)| (leg, a, c, n))
        .collect();
    assert_eq!(
        legs,
        vec![
            ("account".into(), Some(checking), None, 12_000),
            ("category".into(), None, Some(clothes()), -12_000),
        ]
    );
    assert_eq!(
        env.int(&format!(
            "SELECT count(*) FROM journal_entry WHERE id = '{id}' AND kind = 'regular' \
             AND payer_member_id IS NULL AND attributed_member_id IS NULL \
             AND recurring_rule_id IS NULL"
        )),
        1
    );
    assert_eq!(env.int("SELECT count(*) FROM entry_share"), 0);
}

/// AC3: the kind comes from the ledger, so an entry nobody recorded as a refund is one too.
#[test]
fn ac3_an_entry_written_before_this_change_reads_as_a_refund_and_an_income_stays_income() {
    let mut env = Env::new("ac3");
    let checking = env.checking.clone();
    env.raw_refund(RAW, &checking, &clothes(), 8_000, "2026-11-10");
    let pay = env.create_id(category_tx(
        "income",
        &checking,
        &salary(),
        "900.000",
        "2026-11-05",
    ));
    assert_eq!(env.get(RAW)["kind"], "refund");
    for query in [
        json!({ "view": "combined" }),
        json!({ "view": "combined", "accountId": checking }),
        json!({ "view": "combined", "categoryId": clothes() }),
        json!({ "view": "combined", "categoryId": seed_id("expense.food") }),
    ] {
        let row = env.row(query.clone(), RAW);
        assert_eq!(row["kind"], "refund", "{query}");
        assert_eq!(row["amount"]["display"], "+$8.000", "{query}");
    }
    assert_eq!(env.get(&pay)["kind"], "income");
    let row = env.row(json!({ "view": "combined" }), &pay);
    assert_eq!(row["kind"], "income");
}

/// AC4: every report answers as it does for the same refund written as rows.
#[test]
fn ac4_reports_net_a_recorded_refund_exactly_as_before() {
    let mut reports = Vec::new();
    for raw in [false, true] {
        let mut env = Env::new(if raw { "ac4-raw" } else { "ac4-cmd" });
        let checking = env.checking.clone();
        env.create(category_tx(
            "income",
            &checking,
            &salary(),
            "900.000",
            "2026-11-05",
        ));
        env.create(expense(&checking, "30.000"));
        env.create(category_tx(
            "expense",
            &checking,
            &fuel(),
            "2.000",
            "2026-11-06",
        ));
        for (n, (category, amount, typed)) in [
            (clothes(), 12_000, "12.000"),
            // Larger than what was spent: the actual goes below zero.
            (fuel(), 5_000, "5.000"),
        ]
        .into_iter()
        .enumerate()
        {
            if raw {
                let id = format!("0190b000-0000-7000-8000-0000000f200{n}");
                env.raw_refund(&id, &checking, &category, amount, "2026-11-20");
            } else {
                env.create(category_tx(
                    "refund",
                    &checking,
                    &category,
                    typed,
                    "2026-11-20",
                ));
            }
        }
        assert_eq!(env.actual(&clothes()), 18_000, "raw: {raw}");
        assert_eq!(env.actual(&fuel()), -3_000, "raw: {raw}");
        let range = json!({ "from": "2026-11", "to": "2026-11", "view": "combined" });
        reports.push(
            [
                ("budget_matrix", json!({ "year": 2026, "view": "combined" })),
                (
                    "report_month_calendar",
                    json!({ "month": "2026-11", "view": "combined" }),
                ),
                ("report_cash_flow", range.clone()),
                ("report_spending", range),
            ]
            .map(|(name, query)| env.ok(name, json!({ "query": query }))),
        );
    }
    assert_eq!(reports[0], reports[1]);
}

/// AC5.
#[test]
fn ac5_a_refund_on_a_card_lowers_what_it_owes() {
    let mut summaries = Vec::new();
    for raw in [false, true] {
        let mut env = Env::new(if raw { "ac5-raw" } else { "ac5-cmd" });
        let card = env.account(json!({
            "name": "Visa", "kind": "credit_card", "creditLimit": clp("1.000.000"),
            "statementDay": 20, "dueDay": 5
        }));
        env.create(category_tx(
            "expense",
            &card,
            &clothes(),
            "50.000",
            "2026-11-10",
        ));
        if raw {
            env.raw_refund(RAW, &card, &clothes(), 20_000, "2026-11-15");
        } else {
            env.create(category_tx(
                "refund",
                &card,
                &clothes(),
                "20.000",
                "2026-11-15",
            ));
        }
        let mut s = env.ok(
            "card_summary",
            json!({ "query": { "accountId": card, "asOf": "2026-11-18" } }),
        );
        assert_eq!(minor(&s["used"]), 30_000, "raw: {raw}");
        assert_eq!(minor(&s["open"]["billed"]), 30_000, "raw: {raw}");
        s["accountId"] = Value::Null; // each database has its own card id
        summaries.push(s);
    }
    assert_eq!(summaries[0], summaries[1]);
}

// ───────────────────────────── Editing ─────────────────────────────

/// AC6.
#[test]
fn ac6_an_edit_changes_every_field_of_a_refund_and_keeps_its_legs() {
    let mut env = Env::new("ac6");
    let checking = env.checking.clone();
    let other = env.account(json!({ "name": "Cuenta vista" }));
    let id = env.create_id(refund(&checking, "12.000"));
    let ids = |env: &Env| -> Vec<String> { env.legs(&id).into_iter().map(|l| l.0).collect() };
    let before = ids(&env);
    let edited = env.update(
        &id,
        json!({
            "type": "refund", "accountId": other, "categoryId": fuel(),
            "amount": clp("7.500"), "date": "2026-11-22",
            "description": "Otra cosa", "memo": "boleta"
        }),
    );
    assert_eq!(edited["kind"], "refund");
    assert_eq!(edited["accountId"], other.as_str());
    assert_eq!(edited["categoryId"], fuel());
    assert_eq!(edited["amount"]["minor"], "7500");
    assert_eq!(edited["date"], "2026-11-22");
    assert_eq!(edited["description"], "Otra cosa");
    assert_eq!(edited["memo"], "boleta");
    assert_eq!(ids(&env), before);
    assert_eq!((env.balance(&checking), env.balance(&other)), (0, 7_500));
}

/// AC7.
#[test]
fn ac7_an_expense_income_or_transfer_becomes_a_refund_and_a_refund_an_expense() {
    let mut env = Env::new("ac7");
    let checking = env.checking.clone();
    let savings = env.account(json!({ "name": "Ahorro", "kind": "savings" }));

    let id = env.create_id(expense(&checking, "12.000"));
    let ids: Vec<String> = env.legs(&id).into_iter().map(|l| l.0).collect();
    assert_eq!(
        (env.balance(&checking), env.actual(&clothes())),
        (-12_000, 12_000)
    );
    assert_eq!(
        env.update(&id, refund(&checking, "12.000"))["kind"],
        "refund"
    );
    assert_eq!(
        (env.balance(&checking), env.actual(&clothes())),
        (12_000, -12_000)
    );
    assert_eq!(
        env.update(&id, expense(&checking, "12.000"))["kind"],
        "expense"
    );
    assert_eq!(
        (env.balance(&checking), env.actual(&clothes())),
        (-12_000, 12_000)
    );
    assert_eq!(
        env.legs(&id).into_iter().map(|l| l.0).collect::<Vec<_>>(),
        ids
    );
    env.ok("tx_delete", json!({ "id": id }));

    let income = category_tx("income", &checking, &salary(), "4.000", "2026-11-05");
    let transfer = json!({
        "type": "transfer", "fromAccountId": savings, "toAccountId": checking,
        "amount": clp("4.000"), "date": "2026-11-05"
    });
    for from in [income, transfer] {
        let id = env.create_id(from.clone());
        let ids = |env: &Env| {
            let mut ids: Vec<String> = env.legs(&id).into_iter().map(|l| l.0).collect();
            ids.sort();
            ids
        };
        let kept = ids(&env);
        let d = env.update(&id, refund(&checking, "4.000"));
        assert_eq!(ids(&env), kept, "{from}");
        assert_eq!(d["kind"], "refund", "{from}");
        assert_eq!(d["toAccountId"], Value::Null, "{from}");
        assert_eq!(env.balance(&checking), 4_000, "{from}");
        assert_eq!(env.balance(&savings), 0, "{from}");
        assert_eq!(env.update(&id, from.clone())["kind"], from["type"]);
        assert_eq!(ids(&env), kept, "{from}");
        assert_eq!(env.balance(&checking), 4_000, "{from}");
        env.ok("tx_delete", json!({ "id": id }));
    }
}

/// AC8.
#[test]
fn ac8_an_attributed_expense_loses_its_attribution_as_a_refund() {
    let mut env = Env::new("ac8");
    let checking = env.checking.clone();
    let me = text(&env.ok("app_bootstrap", json!({}))["me"]["id"]);
    let id = env.create_id(with(
        &expense(&checking, "12.000"),
        "attributedMemberId",
        json!(me),
    ));
    let mine = json!({ "view": "combined", "memberId": me });
    assert_eq!(env.list(mine.clone()).len(), 1);
    let d = env.update(&id, refund(&checking, "12.000"));
    assert_eq!(d["attributedMemberId"], Value::Null);
    assert_eq!(env.list(mine), Vec::<Value>::new());
}

/// AC9 (DEC-523 point 1): only the date just before the item's next one comes back.
#[test]
fn ac9_a_refund_stops_paying_a_bill_and_reopens_only_its_latest_date() {
    let mut env = Env::new("ac9");
    let checking = env.checking.clone();
    let rule = text(
        &env.ok(
            "recurring_upsert",
            json!({ "input": {
                "name": "Arriendo", "kind": "bill",
                "template": { "type": "expense", "accountId": checking, "categoryId": clothes() },
                "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
                "startDate": "2026-10-05", "amount": null
            } }),
        )["id"],
    );
    let post = |env: &mut Env, occurrence: &str, date: &str| {
        text(
            &env.ok(
                "recurring_post",
                json!({ "input": {
                    "ruleId": rule, "occurrenceDate": occurrence, "date": date,
                    "amount": clp("12.000")
                } }),
            )["id"],
        )
    };
    let next = |env: &mut Env| text(&env.ok("recurring_list", json!({}))[0]["nextDate"]);
    let october = post(&mut env, "2026-10-05", "2026-10-05");
    let november = post(&mut env, "2026-11-05", "2026-11-06");
    // Paid late, after the next date had already come.
    let december = post(&mut env, "2026-12-05", "2027-01-08");
    assert_eq!(next(&mut env), "2027-01-05");

    // The detail says beforehand which of the two a refund would do.
    for (id, reopens) in [(&october, false), (&november, false), (&december, true)] {
        assert_eq!(env.get(id)["refundReopensDate"], reopens, "{id}");
    }

    let as_refund = refund(&checking, "12.000");
    // An older date: the entry stops paying, the item stays where it was.
    let older = env.update(&october, as_refund.clone());
    assert_eq!(older["kind"], "refund");
    assert_eq!(older["recurringRuleId"], Value::Null);
    assert_eq!(next(&mut env), "2027-01-05");
    // The latest one: its date is unpaid again.
    let latest = env.update(&december, as_refund.clone());
    assert_eq!(latest["recurringRuleId"], Value::Null);
    assert_eq!(latest["refundReopensDate"], false);
    assert_eq!(next(&mut env), "2026-12-05");
    // Already a refund: saving it again moves nothing.
    env.update(&december, as_refund);
    assert_eq!(next(&mut env), "2026-12-05");
    // Clearing a link still moves nothing (DEC-118).
    let cleared = with(
        &category_tx("expense", &checking, &clothes(), "12.000", "2026-11-06"),
        "recurringLink",
        json!({ "ruleId": null }),
    );
    env.update(&november, cleared);
    assert_eq!(next(&mut env), "2026-12-05");
    // A skipped date is not the one the entry paid.
    let fresh = post(&mut env, "2026-12-05", "2026-12-05");
    env.ok(
        "recurring_skip",
        json!({ "input": { "ruleId": rule, "occurrenceDate": "2027-01-05" } }),
    );
    env.update(&fresh, refund(&checking, "12.000"));
    assert_eq!(next(&mut env), "2027-02-05");
}

/// AC9: two payments dated after the same date; only the later one paid it.
#[test]
fn ac9_an_older_payment_dated_near_the_latest_date_does_not_reopen_it() {
    let mut env = Env::new("ac9-near");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    post(&mut env, &rule, "2026-10-05", "2026-10-05");
    let november = post(&mut env, &rule, "2026-11-05", "2026-12-06");
    let december = post(&mut env, &rule, "2026-12-05", "2026-12-10");
    for (id, reopens) in [(&november, false), (&december, true)] {
        assert_eq!(env.get(id)["refundReopensDate"], reopens, "{id}");
    }
    env.update(&november, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2027-01-05");
}

/// AC9 (DEC-525): the date recorded when paying counts, whatever the entries' own dates say.
#[test]
fn ac9_a_late_payment_of_an_older_date_does_not_reopen_the_latest_one() {
    let mut env = Env::new("ac9-late");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    post(&mut env, &rule, "2026-10-05", "2026-10-05");
    let november = post(&mut env, &rule, "2026-11-05", "2026-12-20");
    let december = post(&mut env, &rule, "2026-12-05", "2026-12-05");
    for (id, reopens) in [(&november, false), (&december, true)] {
        assert_eq!(env.get(id)["refundReopensDate"], reopens, "{id}");
    }
    let paid = env.ok("recurring_list", json!({}))[0]["lastPaid"].clone();
    assert_eq!(paid["entryId"], json!(december));
    assert_eq!(paid["date"], "2026-12-05");
    env.update(&november, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2027-01-05");
    env.update(&december, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2026-12-05");
}

/// AC9 (DEC-525): a weekly item paid before its day.
#[test]
fn ac9_a_payment_made_early_brings_its_own_date_back() {
    let mut env = Env::new("ac9-early");
    let checking = env.checking.clone();
    let mut weekly = item("expense", &checking, &clothes());
    weekly["recurrence"] = json!({ "freq": "weekly", "interval": 1, "monthDay": null });
    weekly["windowDays"] = json!(3);
    let rule = text(&env.ok("recurring_upsert", json!({ "input": weekly }))["id"]);
    post(&mut env, &rule, "2026-10-05", "2026-10-05");
    let early = post(&mut env, &rule, "2026-10-12", "2026-10-10");
    assert_eq!(env.get(&early)["refundReopensDate"], true);
    env.update(&early, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2026-10-12");
}

/// AC9 (DEC-525): the item never goes to a date it did not have.
#[test]
fn ac9_a_payment_made_before_the_item_changed_frequency_moves_nothing() {
    let mut env = Env::new("ac9-yearly");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    for occurrence in ["2026-10-05", "2026-11-05"] {
        post(&mut env, &rule, occurrence, occurrence);
    }
    let december = post(&mut env, &rule, "2026-12-05", "2026-12-05");
    let mut yearly = item("expense", &checking, &clothes());
    yearly["id"] = json!(rule);
    yearly["recurrence"] = json!({ "freq": "yearly", "interval": 1, "monthDay": 5 });
    yearly["startDate"] = json!("2027-01-05");
    env.ok("recurring_upsert", json!({ "input": yearly }));
    assert_eq!(next_date(&mut env), "2027-01-05");
    let paid = env.ok("recurring_list", json!({}))[0]["lastPaid"]["date"].clone();
    assert_eq!(paid, "2026-12-05");
    assert_eq!(env.get(&december)["refundReopensDate"], false);
    env.update(&december, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2027-01-05");
}

/// AC9 (DEC-525): a skipped date is not brought back by the late payment of the one before.
#[test]
fn ac9_a_skipped_date_does_not_come_back_with_a_late_payment() {
    let mut env = Env::new("ac9-skip");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    post(&mut env, &rule, "2026-10-05", "2026-10-05");
    let november = post(&mut env, &rule, "2026-11-05", "2026-12-08");
    env.ok(
        "recurring_skip",
        json!({ "input": { "ruleId": rule, "occurrenceDate": "2026-12-05" } }),
    );
    env.update(&november, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2027-01-05");
}

/// DEC-525: which commands record the date an entry paid, keep it and clear it.
#[test]
fn ac9_the_paid_date_is_stored_kept_and_cleared_with_the_link() {
    let mut env = Env::new("ac9-stored");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    let stored = |env: &Env, id: &str| {
        env.one(&format!(
            "SELECT ifnull(recurring_date, '-') FROM journal_entry WHERE id = '{id}'"
        ))
    };
    let dated =
        |date: &str, amount: &str| category_tx("expense", &checking, &clothes(), amount, date);
    let pays = |tx: &Value, rule: Value| with(tx, "recurringLink", json!({ "ruleId": rule }));

    // Posted, linked and created with a link: the item's date, not the entry's.
    let posted = post(&mut env, &rule, "2026-10-05", "2026-10-09");
    assert_eq!(stored(&env, &posted), "2026-10-05");
    let linked = env.create_id(dated("2026-11-05", "12.000"));
    assert_eq!(stored(&env, &linked), "-");
    env.ok(
        "recurring_link",
        json!({ "input": { "ruleId": rule, "occurrenceDate": "2026-11-05", "entryId": linked } }),
    );
    assert_eq!(stored(&env, &linked), "2026-11-05");
    let created = env.create_id(pays(&dated("2026-12-09", "12.000"), json!(rule)));
    assert_eq!(stored(&env, &created), "2026-12-05");

    // Another date or amount, with the link left out or repeated: kept.
    env.update(&posted, dated("2026-10-20", "9.000"));
    env.update(&posted, pays(&dated("2026-10-21", "9.000"), json!(rule)));
    assert_eq!(stored(&env, &posted), "2026-10-05");
    // Deleted and restored: kept.
    env.ok("tx_delete", json!({ "id": posted }));
    env.ok("tx_restore", json!({ "id": posted }));
    assert_eq!(stored(&env, &posted), "2026-10-05");

    // Unlinked, or a refund: cleared, and the change log says so.
    env.update(&posted, pays(&dated("2026-10-20", "9.000"), Value::Null));
    assert_eq!(stored(&env, &posted), "-");
    env.update(&created, refund(&checking, "12.000"));
    assert_eq!(stored(&env, &created), "-");
    let logged = |id: &str| {
        format!(
            "SELECT group_concat(json_extract(fields_json, '$.recurring_date'), ' ') FROM              (SELECT * FROM change_log WHERE entity_id = '{id}' ORDER BY hlc)"
        )
    };
    assert_eq!(
        env.one(&logged(&created)),
        r#"{"new":"2026-12-05","old":null} {"new":null,"old":"2026-12-05"}"#
    );

    // Linked while editing, to this item or away from another: not recorded.
    env.update(&posted, pays(&dated("2026-10-20", "9.000"), json!(rule)));
    assert_eq!(stored(&env, &posted), "-");
    let other = monthly(&mut env, "expense", &checking, &clothes());
    env.update(&linked, pays(&dated("2026-11-05", "12.000"), json!(other)));
    assert_eq!(stored(&env, &linked), "-");
}

/// DEC-525: a payment from before the date was stored still counts by its own date, except for a
/// date another entry is known to have paid.
#[test]
fn ac9_an_older_payment_is_still_worked_out_from_its_own_date() {
    let mut env = Env::new("ac9-older");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    let october = post(&mut env, &rule, "2026-10-05", "2026-10-05");
    let november = post(&mut env, &rule, "2026-11-05", "2026-11-07");
    let unrecorded = "UPDATE journal_entry SET recurring_date = NULL";
    env.exec(unrecorded);
    let last = |env: &mut Env| env.ok("recurring_list", json!({}))[0]["lastPaid"].clone();
    assert_eq!(last(&mut env)["date"], "2026-11-05");
    assert_eq!(last(&mut env)["entryId"], json!(november));
    for (id, reopens) in [(&october, false), (&november, true)] {
        assert_eq!(env.get(id)["refundReopensDate"], reopens, "{id}");
    }
    env.update(&november, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2026-11-05");

    // November paid late, by its own date nearest January; December's payment is recorded.
    let late = post(&mut env, &rule, "2026-11-05", "2026-12-22");
    env.exec(unrecorded);
    let december = post(&mut env, &rule, "2026-12-05", "2026-12-05");
    assert_eq!(last(&mut env)["entryId"], json!(december));
    assert_eq!(env.get(&late)["refundReopensDate"], false);
    env.update(&late, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2027-01-05");
}

/// DEC-525: among payments with no stored date the newest by its own date counts, and a skipped
/// date was paid by none.
#[test]
fn ac9_of_two_older_payments_the_newest_counts() {
    let mut env = Env::new("ac9-two-older");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    let october = post(&mut env, &rule, "2026-10-05", "2026-10-05");
    env.exec("UPDATE journal_entry SET recurring_date = NULL");
    env.ok(
        "recurring_skip",
        json!({ "input": { "ruleId": rule, "occurrenceDate": "2026-11-05" } }),
    );
    assert_eq!(env.get(&october)["refundReopensDate"], false);
    let december = post(&mut env, &rule, "2026-12-05", "2026-12-05");
    let newer = env.create_id(category_tx(
        "expense",
        &checking,
        &clothes(),
        "12.000",
        "2026-12-18",
    ));
    env.exec(&format!(
        "UPDATE journal_entry SET recurring_date = NULL, recurring_rule_id = '{rule}' \
         WHERE id IN ('{december}', '{newer}')"
    ));
    let paid = env.ok("recurring_list", json!({}))[0]["lastPaid"].clone();
    assert_eq!(
        (&paid["entryId"], &paid["date"]),
        (&json!(newer), &json!("2026-12-05"))
    );
    for (id, reopens) in [(&december, false), (&newer, true)] {
        assert_eq!(env.get(id)["refundReopensDate"], reopens, "{id}");
    }
}

/// DEC-525: a payment linked while editing, with no stored date, brings its date back although an
/// older date was paid later.
#[test]
fn ac9_a_later_payment_of_an_older_date_does_not_hide_the_latest() {
    let mut env = Env::new("ac9-hidden");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    post(&mut env, &rule, "2026-10-05", "2026-10-05");
    post(&mut env, &rule, "2026-11-05", "2026-12-08");
    let tx = category_tx("expense", &checking, &clothes(), "12.000", "2026-12-05");
    let december = env.create_id(tx.clone());
    env.update(
        &december,
        with(&tx, "recurringLink", json!({ "ruleId": rule })),
    );
    assert_eq!(next_date(&mut env), "2027-01-05");
    assert_eq!(env.get(&december)["refundReopensDate"], true);
    env.update(&december, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2026-12-05");
}

/// AC9: a date comes back only when nothing pays it any more, and never for a deleted entry.
#[test]
fn ac9_a_date_another_entry_still_pays_does_not_come_back() {
    let mut env = Env::new("ac9-twice");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    let first = post(&mut env, &rule, "2026-10-05", "2026-10-05");
    env.ok("tx_delete", json!({ "id": first }));
    assert_eq!(env.get(&first)["refundReopensDate"], false);
    // October pending again, paid again, and its first payment restored.
    env.exec("UPDATE recurring_rule SET next_date = '2026-10-05'");
    let second = post(&mut env, &rule, "2026-10-05", "2026-10-06");
    env.ok("tx_restore", json!({ "id": first }));
    env.update(&second, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2026-11-05");
    env.update(&first, refund(&checking, "12.000"));
    assert_eq!(next_date(&mut env), "2026-10-05");
}

/// DEC-525: a backup brings the paid date back.
#[test]
fn ac9_a_backup_keeps_the_paid_date() {
    let mut env = Env::new("ac9-backup");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "expense", &checking, &clothes());
    let late = post(&mut env, &rule, "2026-10-05", "2026-11-20");
    let folder = env.dir.join("copias");
    std::fs::create_dir_all(&folder).unwrap();
    let pass = "frase de prueba 1";
    let made = env.ok(
        "backup_create",
        json!({ "input": { "folder": folder.display().to_string(), "passphrase": pass } }),
    );
    env.update(&late, refund(&checking, "12.000"));
    let file = folder.join(text(&made["fileName"]));
    env.ok(
        "backup_restore",
        json!({ "input": { "path": file.display().to_string(), "passphrase": pass } }),
    );
    assert_eq!(
        env.one(&format!(
            "SELECT recurring_date FROM journal_entry WHERE id = '{late}'"
        )),
        "2026-10-05"
    );
}

/// AC9: the item's moved date is logged as private as the item.
#[test]
fn ac9_a_private_item_reopens_privately() {
    let mut env = Env::new("ac9-private");
    let me = text(&env.ok("app_bootstrap", json!({}))["me"]["id"]);
    let private = env.account(json!({
        "name": "Privada", "scope": "personal", "ownerMemberId": me, "visibility": "private"
    }));
    let rule = monthly(&mut env, "expense", &private, &clothes());
    let october = post(&mut env, &rule, "2026-10-05", "2026-10-05");
    env.update(&october, refund(&private, "12.000"));
    assert_eq!(next_date(&mut env), "2026-10-05");
    assert_eq!(
        env.one("SELECT group_concat(DISTINCT visibility) FROM change_log WHERE entity = 'recurring_rule'"),
        "private"
    );
}

/// A monthly item from 2026-10-05 of no fixed amount, as `recurring_upsert` takes it.
fn item(kind: &str, account: &str, category: &str) -> Value {
    json!({
        "name": "Mensual", "kind": if kind == "income" { "income" } else { "bill" },
        "template": { "type": kind, "accountId": account, "categoryId": category },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-10-05", "amount": null
    })
}
fn monthly(env: &mut Env, kind: &str, account: &str, category: &str) -> String {
    let input = item(kind, account, category);
    text(&env.ok("recurring_upsert", json!({ "input": input }))["id"])
}
fn post(env: &mut Env, rule: &str, occurrence: &str, date: &str) -> String {
    let input = json!({
        "ruleId": rule, "occurrenceDate": occurrence, "date": date, "amount": clp("12.000")
    });
    text(&env.ok("recurring_post", json!({ "input": input }))["id"])
}
fn next_date(env: &mut Env) -> String {
    text(&env.ok("recurring_list", json!({}))[0]["nextDate"])
}

/// AC10 (DEC-524 point 3): one save unshares an expense and makes it a refund, unless a friend
/// already paid their part back.
#[test]
fn ac10_a_shared_expense_becomes_a_refund_in_one_save_unless_a_friend_paid_back() {
    let mut env = Env::new("ac10");
    let (_, reimbursement) = settled(&mut env);
    let paid_back = env.one(&format!(
        "SELECT entry_id FROM entry_share WHERE deleted = 0 AND settled_entry_id = '{reimbursement}'"
    ));
    let mine = text(&env.get(&paid_back)["accountId"]);
    let friend = env.one("SELECT id FROM external_participant");
    let me = text(&env.ok("app_bootstrap", json!({}))["me"]["id"]);
    let before_sharing = env.balance(&mine);
    let split =
        json!({ "mode": "equal", "parts": [{ "memberId": me }, { "participantId": friend }] });
    let shared = env.create(with(&expense(&mine, "8.000"), "split", split));
    assert_ne!(shared["split"], Value::Null);
    let shared = text(&shared["id"]);
    let shares =
        format!("SELECT count(*) FROM entry_share WHERE deleted = 0 AND entry_id = '{shared}'");
    // Account, "Por cobrar", category: the middle one goes.
    let kept = env.legs(&shared);
    assert_eq!((kept.len(), env.int(&shares)), (3, 2));

    let d = env.update(&shared, refund(&mine, "8.000"));
    assert_eq!((&d["kind"], &d["split"]), (&json!("refund"), &Value::Null));
    assert_eq!(env.int(&shares), 0, "the friend owes nothing for it");
    let legs = env.legs(&shared);
    assert_eq!(
        legs.iter().map(|l| (&l.0, l.4)).collect::<Vec<_>>(),
        [(&kept[0].0, 8_000), (&kept[2].0, -8_000)]
    );
    assert_eq!(env.balance(&mine), before_sharing + 8_000);

    // Shared between the two members: no "Por cobrar" leg, only shares.
    let members = env.ok("app_bootstrap", json!({}))["members"].clone();
    let parts: Vec<Value> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|m| json!({ "memberId": m["id"] }))
        .collect();
    let ours = env.create_id(with(
        &expense(&mine, "6.000"),
        "split",
        json!({ "mode": "equal", "parts": parts }),
    ));
    let shares =
        format!("SELECT count(*) FROM entry_share WHERE deleted = 0 AND entry_id = '{ours}'");
    assert_eq!(env.int(&shares), 2);
    let d = env.update(&ours, refund(&mine, "6.000"));
    assert_eq!((&d["kind"], &d["split"]), (&json!("refund"), &Value::Null));
    assert_eq!(env.int(&shares), 0);

    let before = env.state();
    let e = env.err(
        "tx_update",
        json!({ "id": paid_back, "input": refund(&mine, "10.000") }),
    );
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    assert_eq!(env.state(), before);
}

/// AC11.
#[test]
fn ac11_a_deleted_refund_comes_back_as_it_was() {
    let mut env = Env::new("ac11");
    let checking = env.checking.clone();
    let made = env.create_id(refund(&checking, "12.000"));
    env.raw_refund(RAW, &checking, &clothes(), 8_000, "2026-11-10");
    for id in [made.as_str(), RAW] {
        let (detail, legs) = (env.get(id), env.legs(id));
        env.ok("tx_delete", json!({ "id": id }));
        assert_eq!(env.legs(id), Vec::new());
        env.ok("tx_restore", json!({ "id": id }));
        assert_eq!(env.get(id), detail);
        assert_eq!(detail["kind"], "refund");
        assert_eq!(env.legs(id), legs);
    }
    assert_eq!(env.balance(&checking), 20_000);
}

/// AC12: money that comes back every month is not a bill to pay.
#[test]
fn ac12_detection_ignores_refunds_and_still_finds_bills() {
    let mut env = Env::new("ac12");
    let checking = env.checking.clone();
    for month in ["2026-09", "2026-10", "2026-11"] {
        for (kind, category, description) in [
            ("refund", clothes(), "Reembolso isapre"),
            ("expense", clothes(), "Plan isapre"),
            ("income", salary(), "Sueldo prueba"),
        ] {
            let mut tx = category_tx(kind, &checking, &category, "20.000", &format!("{month}-05"));
            tx["description"] = json!(description);
            env.create(tx);
        }
    }
    let found = env.ok("recurring_detect", json!({ "query": {} }));
    let mut found: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (text(&s["description"]).to_lowercase(), s["count"].clone()))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        found,
        ["plan isapre", "sueldo prueba"].map(|d| (d.to_owned(), json!(3)))
    );
}

// ───────────────────────────── Refusals ─────────────────────────────

/// AC14: the same input without the household field is a refund.
#[test]
fn ac14_a_refund_is_never_shared_or_attributed() {
    let mut env = Env::new("ac14");
    let me = text(&env.ok("app_bootstrap", json!({}))["me"]["id"]);
    let mine = env.account(json!({ "name": "Mi cuenta", "scope": "personal" }));
    let id = env.create_id(refund(&mine, "12.000"));
    let before = env.state();
    let split = json!({ "mode": "equal", "parts": [
        { "memberId": me }, { "newParticipantName": "Amiga Prueba" }
    ] });
    for (key, value) in [("split", split), ("attributedMemberId", json!(me))] {
        let input = with(&refund(&mine, "9.000"), key, value);
        let e = env.err("tx_create", json!({ "input": input }));
        assert_eq!(e.code, ErrorCode::Validation, "create {key}: {e}");
        let e = env.err("tx_update", json!({ "id": id, "input": input }));
        assert_eq!(e.code, ErrorCode::Validation, "update {key}: {e}");
    }
    assert_eq!(env.state(), before);
}

/// AC15.
#[test]
fn ac15_a_refund_takes_a_live_expense_category() {
    let mut env = Env::new("ac15");
    let checking = env.checking.clone();
    let id = env.create_id(category_tx(
        "refund",
        &checking,
        &fuel(),
        "5.000",
        "2026-11-20",
    ));
    // Its parent is archived: fuel is archived in effect.
    env.ok(
        "category_archive",
        json!({ "input": { "id": seed_id("expense.transport"), "archived": true } }),
    );
    let before = env.state();
    for (category, code, why) in [
        (salary(), ErrorCode::Validation, "errors.field.wrongKind"),
        (fuel(), ErrorCode::Validation, "errors.field.archived"),
        (
            seed_id("expense.transport"),
            ErrorCode::Validation,
            "errors.field.archived",
        ),
        (NOBODY.into(), ErrorCode::NotFound, "errors.field.notFound"),
    ] {
        let input = category_tx("refund", &checking, &category, "5.000", "2026-11-20");
        let e = env.err("tx_create", json!({ "input": input }));
        assert_eq!(e.code, code, "{category}: {e}");
        assert_eq!(reason(&e, "categoryId").as_deref(), Some(why), "{category}");
    }
    assert_eq!(env.state(), before);
    // History in a category archived since keeps it.
    let mut text_only = category_tx("refund", &checking, &fuel(), "5.000", "2026-11-20");
    text_only["description"] = json!("Bencina devuelta");
    let d = env.update(&id, text_only);
    assert_eq!(d["description"], "Bencina devuelta");
    assert_eq!(d["kind"], "refund");
}

/// AC15 on an edit that changes nothing but the type: an income and a refund have the same legs,
/// so only the category's kind tells them apart.
#[test]
fn ac15_an_edit_of_only_the_type_still_needs_the_right_category() {
    let mut env = Env::new("ac15-type");
    let checking = env.checking.clone();
    let rule = monthly(&mut env, "income", &checking, &salary());
    let pay = post(&mut env, &rule, "2026-10-05", "2026-10-05");
    let returned = env.create_id(refund(&checking, "12.000"));
    let before = env.state();
    for (id, kind, category) in [(&pay, "refund", salary()), (&returned, "income", clothes())] {
        let date = text(&env.get(id)["date"]);
        let input = category_tx(kind, &checking, &category, "12.000", &date);
        let e = env.err("tx_update", json!({ "id": id, "input": input }));
        assert_eq!(e.code, ErrorCode::Validation, "{kind}: {e}");
        assert_eq!(
            reason(&e, "categoryId").as_deref(),
            Some("errors.field.wrongKind")
        );
    }
    assert_eq!(env.state(), before);
}

/// AC16.
#[test]
fn ac16_a_refund_needs_an_amount_above_zero_that_fits() {
    let mut env = Env::new("ac16");
    let checking = env.checking.clone();
    let id = env.create_id(refund(&checking, "1"));
    let before = env.state();
    for (amount, why) in [
        ("0", "errors.field.invalidAmount"),
        ("-1", "errors.field.invalidAmount"),
        ("doce lucas", "errors.field.invalidAmount"),
        // DEC-771.
        ("1.000.000.000.000.001", "errors.field.invalidAmount"),
    ] {
        let e = env.err("tx_create", json!({ "input": refund(&checking, amount) }));
        assert_eq!(e.code, ErrorCode::Validation, "create {amount}: {e}");
        assert_eq!(reason(&e, "amount").as_deref(), Some(why), "{amount}");
    }
    let e = env.err(
        "tx_update",
        json!({ "id": id, "input": refund(&checking, "0") }),
    );
    assert_eq!(e.code, ErrorCode::Validation, "{e}");
    assert_eq!(
        reason(&e, "amount").as_deref(),
        Some("errors.field.invalidAmount")
    );
    assert_eq!(env.state(), before);
    // One from before the limit leaves no room in the balance.
    env.exec(&format!(
        "UPDATE posting SET amount_minor = sign(amount_minor) * {} WHERE entry_id = '{id}'",
        i64::MAX
    ));
    let e = env.err("tx_create", json!({ "input": refund(&checking, "1") }));
    assert_eq!(
        reason(&e, "amount").as_deref(),
        Some("errors.field.outOfRange")
    );
}

/// AC17: account by account, a refund is refused as an expense is.
#[test]
fn ac17_a_refund_is_refused_where_an_expense_is() {
    let mut env = Env::new("ac17");
    let me = text(&env.ok("app_bootstrap", json!({}))["me"]["id"]);
    let archived = env.account(json!({ "name": "Vieja" }));
    env.ok("account_archive", json!({ "id": archived }));
    let mine = env.account(json!({ "name": "Mi cuenta", "scope": "personal" }));
    // A friend's share creates "Por cobrar".
    let mut lent = expense(&mine, "10.000");
    lent["split"] = json!({ "mode": "equal", "parts": [
        { "memberId": me }, { "newParticipantName": "Amiga Prueba" }
    ] });
    env.create(lent);
    let receivable = env
        .ok(
            "account_list",
            json!({ "query": { "view": "combined", "includeArchived": true } }),
        )
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["account"]["systemRole"] == "receivable")
        .map(|s| text(&s["account"]["id"]))
        .unwrap();
    let dollars = env.account(json!({ "name": "Dólares", "currency": "USD" }));
    let before = env.state();
    for (account, field) in [
        (archived.as_str(), "accountId"),
        (NOBODY, "accountId"),
        (receivable.as_str(), "accountId"),
        (dollars.as_str(), "amount"),
    ] {
        let as_expense = env.err("tx_create", json!({ "input": expense(account, "1.000") }));
        let e = env.err("tx_create", json!({ "input": refund(account, "1.000") }));
        assert_eq!((e.code, &e.fields), (as_expense.code, &as_expense.fields));
        assert!(reason(&e, field).is_some(), "{account}: {e} {:?}", e.fields);
    }
    assert_eq!(env.state(), before);
}

/// AC18.
#[test]
fn ac18_a_locked_deleted_or_read_only_entry_does_not_become_a_refund() {
    let mut env = Env::new("ac18");
    let checking = env.checking.clone();
    let locked_expense = env.create_id(expense(&checking, "1.000"));
    let locked_refund = env.create_id(refund(&checking, "1.000"));
    for id in [&locked_expense, &locked_refund] {
        env.reconcile(id, &checking);
    }
    let gone = env.create_id(expense(&checking, "1.000"));
    env.ok("tx_delete", json!({ "id": gone }));
    let opened = env.account(json!({
        "name": "Con saldo", "openingBalance": { "amount": clp("5.000"), "date": "2026-10-01" }
    }));
    let opening = text(&env.list(json!({ "view": "combined", "accountId": opened }))[0]["id"]);
    let card = env.account(json!({ "name": "Visa", "kind": "credit_card" }));
    let purchase = env.create_id(json!({
        "type": "installment_purchase", "accountId": card, "categoryId": clothes(),
        "price": clp("30.000"), "installments": 3, "installmentAmount": clp("10.000"),
        "firstDueMonth": "2026-12", "date": "2026-11-20"
    }));
    let dollars = env.account(json!({ "name": "Dólares", "currency": "USD" }));
    let exchange = env.create_id(json!({
        "type": "fx_exchange", "fromAccountId": checking, "fromAmount": clp("95.000"),
        "toAccountId": dollars, "toAmount": { "amount": "100,00", "currency": "USD" },
        "date": "2026-11-20"
    }));
    let (settlement, reimbursement) = settled(&mut env);

    let before = env.state();
    for (what, id, code) in [
        ("reconciled expense", &locked_expense, ErrorCode::Conflict),
        ("reconciled refund", &locked_refund, ErrorCode::Conflict),
        ("deleted", &gone, ErrorCode::NotFound),
        ("opening balance", &opening, ErrorCode::Validation),
        ("installments", &purchase, ErrorCode::Validation),
        ("exchange", &exchange, ErrorCode::Validation),
        ("settlement", &settlement, ErrorCode::Validation),
        ("reimbursement", &reimbursement, ErrorCode::Validation),
    ] {
        let e = env.err(
            "tx_update",
            json!({ "id": id, "input": refund(&checking, "2.000") }),
        );
        assert_eq!(e.code, code, "{what}: {e}");
    }
    let e = env.err("tx_delete", json!({ "id": locked_refund }));
    assert_eq!(e.code, ErrorCode::Conflict, "{e}");
    assert_eq!(env.state(), before);
}

/// A settlement between the two members and a friend's reimbursement, by entry id.
fn settled(env: &mut Env) -> (String, String) {
    let me = text(&env.ok("app_bootstrap", json!({}))["me"]["id"]);
    let partner = text(
        &env.ok(
            "member_add",
            json!({ "input": { "displayName": "Pareja", "color": "member_b" } }),
        )["id"],
    );
    let mine =
        env.account(json!({ "name": "Mía", "scope": "personal", "ownerMemberId": me.clone() }));
    let theirs =
        env.account(json!({ "name": "Suya", "scope": "personal", "ownerMemberId": partner }));
    let settlement = text(
        &env.ok(
            "settlement_create",
            json!({ "input": { "fromAccountId": theirs, "toAccountId": mine,
                "amount": clp("1.000"), "date": "2026-11-21" } }),
        )["id"],
    );
    let mut lent = expense(&mine, "10.000");
    lent["split"] = json!({ "mode": "equal", "parts": [
        { "memberId": me }, { "newParticipantName": "Amiga Prueba" }
    ] });
    env.create(lent);
    let share = env
        .raw()
        .connection()
        .query_row(
            "SELECT id FROM entry_share WHERE participant_id IS NOT NULL AND deleted = 0",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap();
    let friend: String = env
        .raw()
        .connection()
        .query_row("SELECT id FROM external_participant", [], |r| r.get(0))
        .unwrap();
    let reimbursement = text(
        &env.ok(
            "reimbursement_create",
            json!({ "input": { "participantId": friend, "shareIds": [share],
                "toAccountId": mine, "date": "2026-11-22" } }),
        )["id"],
    );
    (settlement, reimbursement)
}
