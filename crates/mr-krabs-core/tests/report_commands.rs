//! Acceptance tests for slice R1 (report commands): REQ-22–REQ-26, X-16, X-19 and C0's routed
//! minors (F1, F28, F31–F33). Every test acts through `commands::dispatch` on an app opened on
//! a temp file. Budget lines and rows no command can write yet (a third category level, a
//! refund, an orphaned category) go in through a second connection, as `tests/transactions.rs`.
//! One test per brief criterion (`.workflow/brief.md`, Acceptance criteria).

use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use serde_json::{Value, json};

/// A third-level expense category under the supermarket (synthetic, UUID-shaped).
const ORGANIC: &str = "0190a000-0000-7000-8000-00000000a001";
const NOV: usize = 10;

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
    hlc: i64,
}

impl Env {
    fn bare(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-r1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let app = App::open(&path).unwrap();
        Self {
            dir,
            path,
            app,
            hlc: 1,
        }
    }

    fn new(name: &str) -> Self {
        let mut env = Self::bare(name);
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
    fn me(&self) -> String {
        self.raw()
            .connection()
            .query_row("SELECT member_id FROM device WHERE is_local = 1", [], |r| {
                r.get(0)
            })
            .unwrap()
    }
    fn next_hlc(&mut self) -> i64 {
        self.hlc += 1;
        self.hlc
    }

    /// The organic category: expense.food → supermarket → organic.
    fn organic(&mut self) -> String {
        let hlc = self.next_hlc();
        self.exec(&format!(
            "INSERT INTO category (id, parent_id, kind, name, name_key, hlc, hlc_device) \
             VALUES ('{ORGANIC}', '{}', 'expense', 'Orgánico', 'organico', {hlc}, 'dev-a');",
            food()
        ));
        ORGANIC.to_owned()
    }

    /// A live budget line (B1's `budget_set` is not merged yet).
    fn budget(&mut self, period: &str, category: &str, amount: i64, personal: bool) {
        let hlc = self.next_hlc();
        let (scope, member) = if personal {
            ("personal", format!("'{}'", self.me()))
        } else {
            ("household", "NULL".to_owned())
        };
        self.exec(&format!(
            "INSERT INTO budget_line (id, period, category_id, scope, member_id, amount_minor, \
                 currency_code, hlc, hlc_device) \
             VALUES ('bl-{hlc}', '{period}', '{category}', '{scope}', {member}, {amount}, 'CLP', \
                 {hlc}, 'dev-a');"
        ));
    }

    /// A refund: money back into `account` from `category` (no command writes one in M2).
    fn refund(&mut self, account: &str, category: &str, amount: i64, date: &str) {
        let hlc = self.next_hlc();
        self.exec(&format!(
            "INSERT INTO journal_entry (id, entry_date, kind, hlc, hlc_device) \
                 VALUES ('rf-{hlc}', '{date}', 'regular', {hlc}, 'dev-a');
             INSERT INTO posting (id, entry_id, leg, account_id, amount_minor, currency_code, \
                 status, hlc, hlc_device) \
                 VALUES ('rfa-{hlc}', 'rf-{hlc}', 'account', '{account}', {amount}, 'CLP', \
                 'cleared', {hlc}, 'dev-a');
             INSERT INTO posting (id, entry_id, leg, category_id, amount_minor, currency_code, \
                 hlc, hlc_device) \
                 VALUES ('rfc-{hlc}', 'rf-{hlc}', 'category', '{category}', -{amount}, 'CLP', \
                 {hlc}, 'dev-a');"
        ));
    }

    fn account(&mut self, name: &str, kind: &str, currency: &str, personal: bool) -> String {
        let mut input = json!({ "name": name, "kind": kind, "currency": currency });
        if personal {
            input["scope"] = json!("personal");
        }
        self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn tx(&mut self, input: Value) -> String {
        self.ok("tx_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn spend(&mut self, account: &str, category: &str, amount: &str, date: &str) -> String {
        self.tx(json!({
            "type": "expense", "accountId": account, "categoryId": category,
            "amount": { "amount": amount, "currency": currency_of(amount) }, "date": date
        }))
    }
    fn earn(&mut self, account: &str, amount: &str, date: &str) -> String {
        self.tx(json!({
            "type": "income", "accountId": account, "categoryId": salary(),
            "amount": clp(amount), "date": date
        }))
    }
    fn move_money(&mut self, from: &str, to: &str, amount: &str, date: &str) -> String {
        self.tx(json!({
            "type": "transfer", "fromAccountId": from, "toAccountId": to,
            "amount": clp(amount), "date": date
        }))
    }

    fn matrix(&mut self, year: u16, view: &str) -> Value {
        self.ok(
            "budget_matrix",
            json!({ "query": { "year": year, "view": view } }),
        )
    }
    fn calendar(&mut self, month: &str, view: &str) -> Value {
        self.ok(
            "report_month_calendar",
            json!({ "query": { "month": month, "view": view } }),
        )
    }
    fn cash_flow(&mut self, from: &str, to: &str, view: &str) -> Value {
        self.ok(
            "report_cash_flow",
            json!({ "query": { "from": from, "to": to, "view": view } }),
        )
    }
    fn spending(&mut self, from: &str, to: &str, view: &str) -> Value {
        self.ok(
            "report_spending",
            json!({ "query": { "from": from, "to": to, "view": view } }),
        )
    }
    fn list(&mut self, query: Value) -> Value {
        self.ok("tx_list", json!({ "query": query }))
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
/// Test amounts are CLP unless written `"<n> USD"`.
fn currency_of(amount: &str) -> &'static str {
    if amount.contains('.') || !amount.contains(',') {
        "CLP"
    } else {
        "USD"
    }
}
fn food() -> String {
    seed_id("expense.food.supermarket")
}
fn food_group() -> String {
    seed_id("expense.food")
}
fn salary() -> String {
    seed_id("income.salary")
}
fn fuel() -> String {
    seed_id("expense.transport.fuel")
}

fn minor(v: &Value) -> i64 {
    v["minor"]
        .as_str()
        .unwrap_or_else(|| panic!("not money: {v}"))
        .parse()
        .unwrap()
}
fn money(minor: i64, display: &str) -> Value {
    json!({ "minor": minor.to_string(), "currency": "CLP", "display": display })
}
fn row<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}
fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}
fn field(e: &ApiError, code: ErrorCode, name: &str) {
    assert_eq!(e.code, code, "{e}");
    assert!(
        e.fields.as_ref().is_some_and(|f| f.contains_key(name)),
        "expected a field error on {name}: {e} {:?}",
        e.fields
    );
}

// ───────────────────────────── REQ-22 budget_matrix ─────────────────────────────

/// Tracer bullet: a 3-level branch rolls planned and actual up additively at every depth.
#[test]
fn matrix_rolls_planned_and_actual_up_a_three_level_branch() {
    let mut env = Env::new("matrix");
    let organic = env.organic();
    let acct = env.account("Cuenta", "checking", "CLP", false);
    env.budget("2026-11", &food_group(), 10_000, false);
    env.budget("2026-11", &food(), 20_000, false);
    env.budget("2026-11", &organic, 30_000, false);
    env.spend(&acct, &food_group(), "1.000", "2026-11-02");
    env.spend(&acct, &food(), "2.000", "2026-11-05");
    env.spend(&acct, &organic, "4.000", "2026-11-09");

    let m = env.matrix(2026, "combined");
    assert_eq!(m["year"], 2026);
    assert_eq!(m["view"], "combined");
    assert_eq!(m["baseCurrency"], "CLP");
    let cell = |id: &str| row(&m, id)["months"][NOV].clone();
    assert_eq!(
        cell(&organic),
        json!({ "planned": money(30_000, "$30.000"), "actual": money(4_000, "$4.000"),
                "diff": money(26_000, "$26.000") })
    );
    assert_eq!(
        cell(&food()),
        json!({ "planned": money(50_000, "$50.000"), "actual": money(6_000, "$6.000"),
                "diff": money(44_000, "$44.000") })
    );
    assert_eq!(
        cell(&food_group()),
        json!({ "planned": money(60_000, "$60.000"), "actual": money(7_000, "$7.000"),
                "diff": money(53_000, "$53.000") })
    );
    let group = row(&m, &food_group());
    assert_eq!(group["year"], cell(&food_group()));
    assert_eq!(group["months"].as_array().unwrap().len(), 12);
    assert_eq!(group["ownPlanned"][NOV], money(10_000, "$10.000"));
    assert_eq!(group["ownPlanned"][NOV - 1], money(0, "$0"));
    assert_eq!(
        row(&m, &food())["ownPlanned"][NOV],
        money(20_000, "$20.000")
    );
    assert_eq!(group["category"]["isGroup"], true);
    assert_eq!(group["category"]["depth"], 0);
    assert_eq!(row(&m, &organic)["category"]["depth"], 2);
    assert_eq!(row(&m, &organic)["category"]["parentId"], food());
    assert_eq!(
        m["summary"]["expense"]["months"][NOV]["actual"],
        money(7_000, "$7.000")
    );
    assert_eq!(
        m["summary"]["expense"]["months"][NOV]["planned"],
        money(60_000, "$60.000")
    );
    assert_eq!(m["excluded"], json!([]));
}

/// A transfer into savings is saved, never an expense; free cash flow = income − expense − saved.
#[test]
fn matrix_counts_a_transfer_to_savings_as_saved_never_expense() {
    let mut env = Env::new("saved");
    let checking = env.account("Cuenta", "checking", "CLP", false);
    let savings = env.account("Ahorro", "savings", "CLP", false);
    env.earn(&checking, "1.000.000", "2026-11-01");
    env.spend(&checking, &food(), "300.000", "2026-11-03");
    env.move_money(&checking, &savings, "100.000", "2026-11-04");

    let m = env.matrix(2026, "combined");
    let s = &m["summary"];
    assert_eq!(
        s["expense"]["months"][NOV]["actual"],
        money(300_000, "$300.000")
    );
    assert_eq!(
        s["income"]["months"][NOV]["actual"],
        money(1_000_000, "$1.000.000")
    );
    assert_eq!(
        s["saved"]["months"][NOV],
        json!({ "planned": money(0, "$0"), "actual": money(100_000, "$100.000"),
                "diff": money(-100_000, "-$100.000") })
    );
    assert_eq!(
        s["freeCashFlow"]["months"][NOV]["actual"],
        money(600_000, "$600.000")
    );
    assert_eq!(s["saved"]["year"]["actual"], money(100_000, "$100.000"));
    for r in m["rows"].as_array().unwrap() {
        if r["category"]["kind"] == "expense" {
            let a = minor(&r["months"][NOV]["actual"]);
            assert!(a == 0 || a == 300_000, "{r}");
        }
    }
    let expense_roots: i64 = m["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["category"]["kind"] == "expense" && r["category"]["depth"] == 0)
        .map(|r| minor(&r["months"][NOV]["actual"]))
        .sum();
    assert_eq!(expense_roots, 300_000);
}

/// A USD expense is left out of every total and counted.
#[test]
fn matrix_excludes_and_counts_a_usd_expense() {
    let mut env = Env::new("usd");
    let clp_acct = env.account("Cuenta", "checking", "CLP", false);
    let usd_acct = env.account("Dólares", "checking", "USD", false);
    env.spend(&clp_acct, &food(), "5.000", "2026-11-03");
    env.spend(&usd_acct, &food(), "10,50", "2026-11-03");

    let m = env.matrix(2026, "combined");
    assert_eq!(m["excluded"], json!([{ "currency": "USD", "count": 1 }]));
    assert_eq!(
        row(&m, &food())["months"][NOV]["actual"],
        money(5_000, "$5.000")
    );
    assert_eq!(
        m["summary"]["expense"]["year"]["actual"],
        money(5_000, "$5.000")
    );
    assert_eq!(
        env.calendar("2026-11", "combined")["excluded"],
        json!([{ "currency": "USD", "count": 1 }])
    );
    assert_eq!(
        env.cash_flow("2026-11", "2026-11", "combined")["excluded"],
        json!([{ "currency": "USD", "count": 1 }])
    );
    assert_eq!(
        env.spending("2026-11", "2026-11", "combined")["excluded"],
        json!([{ "currency": "USD", "count": 1 }])
    );
}

// ───────────────────────────── REQ-23 calendar ─────────────────────────────

/// Two expenses on day 3 and one on day 17: cells, totals and day totals carry those values.
#[test]
fn calendar_places_expenses_on_their_days_with_row_and_day_totals() {
    let mut env = Env::new("calendar");
    let organic = env.organic();
    let acct = env.account("Cuenta", "checking", "CLP", false);
    env.spend(&acct, &food(), "1.000", "2026-11-03");
    env.spend(&acct, &food(), "2.500", "2026-11-03");
    env.spend(&acct, &organic, "4.000", "2026-11-17");

    let c = env.calendar("2026-11", "combined");
    assert_eq!(c["month"], "2026-11");
    assert_eq!(c["view"], "combined");
    assert_eq!(c["baseCurrency"], "CLP");
    assert_eq!(c["daysInMonth"], 30);
    let days = |pairs: &[(usize, i64, &str)]| -> Value {
        let mut v = vec![money(0, "$0"); 30];
        for (day, m, d) in pairs {
            v[day - 1] = money(*m, d);
        }
        Value::Array(v)
    };
    let both = days(&[(3, 3_500, "$3.500"), (17, 4_000, "$4.000")]);
    assert_eq!(row(&c, &organic)["days"], days(&[(17, 4_000, "$4.000")]));
    assert_eq!(row(&c, &organic)["total"], money(4_000, "$4.000"));
    assert_eq!(row(&c, &food())["days"], both);
    assert_eq!(row(&c, &food())["total"], money(7_500, "$7.500"));
    assert_eq!(row(&c, &food_group())["days"], both);
    assert_eq!(c["dayTotals"]["expense"], both);
    assert_eq!(c["dayTotals"]["income"], days(&[]));
    assert_eq!(c["excluded"], json!([]));
    assert_eq!(env.calendar("2028-02", "combined")["daysInMonth"], 29);
}

// ───────────────────────────── REQ-24 cash flow ─────────────────────────────

/// Salary 1.000.000, expenses 300.000, 100.000 to savings → free 600.000, rate 1000 bp.
#[test]
fn cash_flow_gives_free_cash_flow_and_savings_rate() {
    let mut env = Env::new("cashflow");
    let checking = env.account("Cuenta", "checking", "CLP", false);
    let savings = env.account("Ahorro", "savings", "CLP", false);
    env.earn(&checking, "1.000.000", "2026-11-01");
    env.spend(&checking, &food(), "320.000", "2026-11-03");
    env.refund(&checking, &food(), 20_000, "2026-11-10");
    env.move_money(&checking, &savings, "100.000", "2026-11-04");

    let cf = env.cash_flow("2026-10", "2026-11", "combined");
    assert_eq!(cf["view"], "combined");
    assert_eq!(cf["baseCurrency"], "CLP");
    assert_eq!(cf["months"].as_array().unwrap().len(), 2);
    assert_eq!(cf["months"][0]["month"], "2026-10");
    assert_eq!(cf["months"][0]["savingsRate"], Value::Null);
    assert_eq!(
        cf["months"][1],
        json!({
            "month": "2026-11",
            "income": money(1_000_000, "$1.000.000"),
            "expense": money(300_000, "$300.000"),
            "saved": money(100_000, "$100.000"),
            "freeCashFlow": money(600_000, "$600.000"),
            "plot": {
                "income": money(1_000_000, "$1.000.000"),
                "expense": money(-300_000, "-$300.000"),
                "saved": money(-100_000, "-$100.000"),
                "freeCashFlow": money(600_000, "$600.000"),
            },
            "savingsRate": { "bp": 1000, "display": "10,0\u{a0}%" },
        })
    );
}

// ───────────────────────────── REQ-25 spending ─────────────────────────────

/// Top-level groups' shares sum to exactly 10000 bp; siblings largest first; plot = −amount.
#[test]
fn spending_shares_sum_to_ten_thousand_across_top_level_groups() {
    let mut env = Env::new("spending");
    let acct = env.account("Cuenta", "checking", "CLP", false);
    env.spend(&acct, &food(), "1.000", "2026-11-03");
    env.spend(&acct, &fuel(), "2.000", "2026-11-03");
    env.spend(
        &acct,
        &seed_id("expense.leisure.cinema"),
        "333",
        "2026-11-03",
    );

    let s = env.spending("2026-11", "2026-11", "combined");
    assert_eq!(s["total"], money(3_333, "$3.333"));
    let rows = s["rows"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["category"]["kind"] == "expense"));
    let roots: Vec<&Value> = rows
        .iter()
        .filter(|r| r["category"]["depth"] == 0)
        .collect();
    let bp: i64 = roots.iter().filter_map(|r| r["share"]["bp"].as_i64()).sum();
    assert_eq!(bp, 10_000);
    let amounts: Vec<i64> = roots.iter().map(|r| minor(&r["amount"])).collect();
    assert!(amounts.windows(2).all(|w| w[0] >= w[1]), "{amounts:?}");
    assert_eq!(roots[0]["category"]["id"], seed_id("expense.transport"));
    assert_eq!(
        roots[0]["share"],
        json!({ "bp": 6001, "display": "60,0\u{a0}%" })
    );
    for r in rows {
        assert_eq!(minor(&r["plot"]), -minor(&r["amount"]), "{r}");
    }
    // Depth-first: the transport group's children follow it before the next root.
    let pos = |id: &str| rows.iter().position(|r| r["category"]["id"] == id).unwrap();
    assert_eq!(pos(&fuel()), pos(&seed_id("expense.transport")) + 1);
}

// ───────────────────────────── REQ-26 tx_list categoryId ─────────────────────────────

/// A group's drill-down lists its children's and grandchildren's entries, paged.
#[test]
fn tx_list_by_group_returns_entries_of_its_descendants() {
    let mut env = Env::new("drill");
    let organic = env.organic();
    let acct = env.account("Cuenta", "checking", "CLP", false);
    let a = env.spend(&acct, &food(), "1.000", "2026-11-01");
    let b = env.spend(&acct, &organic, "2.000", "2026-11-02");
    let c = env.spend(
        &acct,
        &seed_id("expense.food.delivery"),
        "3.000",
        "2026-11-03",
    );
    env.spend(&acct, &fuel(), "4.000", "2026-11-04");
    env.earn(&acct, "5.000", "2026-11-05");

    let all = env.list(json!({ "view": "combined", "categoryId": food_group() }));
    assert_eq!(ids(&all), vec![c.clone(), b.clone(), a.clone()]);
    assert_eq!(all["nextCursor"], Value::Null);
    let sub = env.list(json!({ "view": "combined", "categoryId": food() }));
    assert_eq!(ids(&sub), vec![b.clone(), a.clone()]);

    let p1 = env.list(json!({ "view": "combined", "categoryId": food_group(), "limit": 2 }));
    assert_eq!(ids(&p1), vec![c, b]);
    let p2 = env.list(json!({
        "view": "combined", "categoryId": food_group(), "limit": 2, "cursor": p1["nextCursor"]
    }));
    assert_eq!(ids(&p2), vec![a]);
    assert_eq!(p2["nextCursor"], Value::Null);

    let none = env.list(json!({
        "view": "combined", "categoryId": food_group(), "from": "2026-12-01"
    }));
    assert_eq!(ids(&none), Vec::<String>::new());
}

// ───────────────────────────── X-16 / X-19 ─────────────────────────────

/// Every report's root totals equal the sum of all base-currency category legs in view,
/// including those on a category whose parent is no longer live (it becomes a root).
#[test]
fn report_root_totals_equal_all_category_legs_in_view() {
    let mut env = Env::new("x16");
    let orphan_parent = "0190a000-0000-7000-8000-00000000b001";
    let orphan = "0190a000-0000-7000-8000-00000000b002";
    env.exec(&format!(
        "INSERT INTO category (id, parent_id, kind, name, name_key, hlc, hlc_device) VALUES \
           ('{orphan_parent}', NULL, 'expense', 'Viejo', 'viejo', 2, 'dev-a'), \
           ('{orphan}', '{orphan_parent}', 'expense', 'Huérfano', 'huerfano', 3, 'dev-a');"
    ));
    let acct = env.account("Cuenta", "checking", "CLP", false);
    env.spend(&acct, &food(), "1.000", "2026-11-03");
    env.spend(&acct, orphan, "2.000", "2026-11-04");
    env.earn(&acct, "9.000", "2026-11-05");
    env.refund(&acct, &fuel(), 500, "2026-11-06");
    env.exec(&format!(
        "UPDATE category SET deleted = 1 WHERE id = '{orphan_parent}';"
    ));
    // Oracle: every live base-currency category leg of a live entry, signed per kind.
    let (expense, income) = {
        let raw = env.raw();
        let mut st = raw
            .connection()
            .prepare(
                "SELECT p.amount_minor, c.kind FROM posting p \
                 JOIN journal_entry e ON e.id = p.entry_id \
                 JOIN category c ON c.id = p.category_id \
                 WHERE p.leg = 'category' AND p.deleted = 0 AND e.deleted = 0 \
                   AND p.currency_code = 'CLP' AND e.entry_date LIKE '2026-11-%'",
            )
            .unwrap();
        let legs: Vec<(i64, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let sum = |k: &str| legs.iter().filter(|l| l.1 == k).map(|l| l.0).sum::<i64>();
        (sum("expense"), -sum("income"))
    };
    assert_eq!((expense, income), (2_500, 9_000));

    let m = env.matrix(2026, "combined");
    let o = row(&m, orphan);
    assert_eq!(o["category"]["depth"], 0);
    assert_eq!(o["category"]["parentId"], Value::Null);
    let roots = |r: &Value, kind: &str, f: &dyn Fn(&Value) -> i64| -> i64 {
        r["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["category"]["kind"] == kind && x["category"]["depth"] == 0)
            .map(f)
            .sum()
    };
    let nov = |x: &Value| minor(&x["months"][NOV]["actual"]);
    assert_eq!(roots(&m, "expense", &nov), expense);
    assert_eq!(roots(&m, "income", &nov), income);
    assert_eq!(
        minor(&m["summary"]["expense"]["months"][NOV]["actual"]),
        expense
    );

    let c = env.calendar("2026-11", "combined");
    let total = |x: &Value| minor(&x["total"]);
    assert_eq!(roots(&c, "expense", &total), expense);
    assert_eq!(roots(&c, "income", &total), income);

    let cf = env.cash_flow("2026-11", "2026-11", "combined");
    assert_eq!(minor(&cf["months"][0]["expense"]), expense);
    assert_eq!(minor(&cf["months"][0]["income"]), income);

    let s = env.spending("2026-11", "2026-11", "combined");
    let amount = |x: &Value| minor(&x["amount"]);
    assert_eq!(roots(&s, "expense", &amount), expense);
    assert_eq!(minor(&s["total"]), expense);
}

/// `isArchived` is effective: a child of an archived category is archived; its money counts.
#[test]
fn report_rows_are_archived_when_an_ancestor_is() {
    let mut env = Env::new("x19");
    let organic = env.organic();
    let acct = env.account("Cuenta", "checking", "CLP", false);
    env.spend(&acct, &organic, "4.000", "2026-11-09");
    env.exec(&format!(
        "UPDATE category SET is_archived = 1 WHERE id = '{}';",
        food_group()
    ));
    let m = env.matrix(2026, "combined");
    for id in [food_group(), food(), organic.clone()] {
        assert_eq!(row(&m, &id)["category"]["isArchived"], true, "{id}");
    }
    assert_eq!(row(&m, &fuel())["category"]["isArchived"], false);
    assert_eq!(
        row(&m, &food_group())["months"][NOV]["actual"],
        money(4_000, "$4.000")
    );
    let c = env.calendar("2026-11", "combined");
    assert_eq!(row(&c, &organic)["category"]["isArchived"], true);
    let s = env.spending("2026-11", "2026-11", "combined");
    assert_eq!(row(&s, &organic)["category"]["isArchived"], true);
}

// ───────────────────────────── views ─────────────────────────────

/// Household excludes personal accounts and lines; personal shows only mine; combined both.
#[test]
fn reports_follow_the_view_filter() {
    let mut env = Env::new("views");
    let house = env.account("Casa", "checking", "CLP", false);
    let mine = env.account("Mía", "checking", "CLP", true);
    let house_tx = env.spend(&house, &food(), "1.000", "2026-11-03");
    let mine_tx = env.spend(&mine, &food(), "2.000", "2026-11-03");
    env.budget("2026-11", &food(), 10_000, false);
    env.budget("2026-11", &food(), 20_000, true);

    let cell = |env: &mut Env, view: &str| {
        let m = env.matrix(2026, view);
        let c = &row(&m, &food())["months"][NOV];
        (minor(&c["planned"]), minor(&c["actual"]))
    };
    assert_eq!(cell(&mut env, "household"), (10_000, 1_000));
    assert_eq!(cell(&mut env, "personal"), (20_000, 2_000));
    assert_eq!(cell(&mut env, "combined"), (30_000, 3_000));
    let m = env.matrix(2026, "combined");
    assert_eq!(
        row(&m, &food())["ownPlanned"][NOV],
        money(30_000, "$30.000")
    );

    let cal = env.calendar("2026-11", "personal");
    assert_eq!(row(&cal, &food())["total"], money(2_000, "$2.000"));
    let cf = env.cash_flow("2026-11", "2026-11", "household");
    assert_eq!(cf["months"][0]["expense"], money(1_000, "$1.000"));
    let s = env.spending("2026-11", "2026-11", "personal");
    assert_eq!(s["total"], money(2_000, "$2.000"));
    let page = env.list(json!({ "view": "household", "categoryId": food_group() }));
    assert_eq!(ids(&page), vec![house_tx]);
    let page = env.list(json!({ "view": "personal", "categoryId": food_group() }));
    assert_eq!(ids(&page), vec![mine_tx]);
}

// ───────────────────────────── edge cases ─────────────────────────────

/// A month with no data: every live category, all zeros, nothing excluded, no rates or shares.
#[test]
fn an_empty_period_reports_zeros_for_every_live_category() {
    let mut env = Env::new("empty");
    let live: i64 = env
        .raw()
        .connection()
        .query_row("SELECT count(*) FROM category WHERE deleted = 0", [], |r| {
            r.get(0)
        })
        .unwrap();
    let m = env.matrix(2027, "combined");
    let rows = m["rows"].as_array().unwrap();
    assert_eq!(rows.len() as i64, live);
    for r in rows {
        for c in r["months"].as_array().unwrap() {
            assert_eq!(c["actual"], money(0, "$0"));
            assert_eq!(c["planned"], money(0, "$0"));
        }
    }
    assert_eq!(m["excluded"], json!([]));
    let c = env.calendar("2027-03", "combined");
    assert_eq!(c["rows"].as_array().unwrap().len() as i64, live);
    assert_eq!(c["daysInMonth"], 31);
    let cf = env.cash_flow("2027-03", "2027-03", "combined");
    assert_eq!(cf["months"][0]["savingsRate"], Value::Null);
    assert_eq!(cf["months"][0]["freeCashFlow"], money(0, "$0"));
    let s = env.spending("2027-03", "2027-03", "combined");
    assert_eq!(s["total"], money(0, "$0"));
    assert!(
        s["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["share"].is_null())
    );
}

/// F28/F32: an extreme savings rate clamps at the i32 bound; a withdrawal from savings is
/// negative saved, plotted above zero, with a negative rate.
#[test]
fn savings_rate_clamps_and_withdrawals_read_negative() {
    let mut env = Env::new("clamp");
    let checking = env.account("Cuenta", "checking", "CLP", false);
    let savings = env.account("Ahorro", "savings", "CLP", false);
    env.earn(&checking, "1", "2026-10-01");
    env.move_money(&checking, &savings, "1.000.000.000", "2026-10-02");
    env.earn(&checking, "1.000.000", "2026-11-01");
    env.move_money(&savings, &checking, "300.000", "2026-11-02");

    let cf = env.cash_flow("2026-10", "2026-11", "combined");
    assert_eq!(cf["months"][0]["savingsRate"]["bp"], i64::from(i32::MAX));
    let nov = &cf["months"][1];
    assert_eq!(nov["saved"], money(-300_000, "-$300.000"));
    assert_eq!(nov["plot"]["saved"], money(300_000, "$300.000"));
    assert_eq!(nov["freeCashFlow"], money(1_300_000, "$1.300.000"));
    assert_eq!(
        nov["savingsRate"],
        json!({ "bp": -3000, "display": "-30,0\u{a0}%" })
    );
}

/// F31: a net-refunded category reads negative, plots above zero and takes no share.
#[test]
fn a_net_refunded_category_is_negative_with_a_zero_share() {
    let mut env = Env::new("refund");
    let acct = env.account("Cuenta", "checking", "CLP", false);
    env.spend(&acct, &food(), "10.000", "2026-11-03");
    env.spend(&acct, &fuel(), "1.000", "2026-11-03");
    env.refund(&acct, &fuel(), 3_000, "2026-11-04");

    let s = env.spending("2026-11", "2026-11", "combined");
    let f = row(&s, &fuel());
    assert_eq!(f["amount"], money(-2_000, "-$2.000"));
    assert_eq!(f["plot"], money(2_000, "$2.000"));
    assert_eq!(f["share"]["bp"], 0);
    assert_eq!(s["total"], money(8_000, "$8.000"));
    assert_eq!(row(&s, &food_group())["share"]["bp"], 10_000);
}

// ───────────────────────────── refusals ─────────────────────────────

/// Malformed years, months, ranges and category ids are `VALIDATION`; unknown ids `NOT_FOUND`.
#[test]
fn malformed_report_inputs_are_refused() {
    let mut env = Env::new("refuse");
    for year in [0, 1969, 10_000] {
        let e = env.err(
            "budget_matrix",
            json!({ "query": { "year": year, "view": "combined" } }),
        );
        field(&e, ErrorCode::Validation, "year");
    }
    for month in ["2026-13", "abc", "2026-1", "1969-12", ""] {
        let e = env.err(
            "report_month_calendar",
            json!({ "query": { "month": month, "view": "combined" } }),
        );
        field(&e, ErrorCode::Validation, "month");
    }
    for cmd in ["report_cash_flow", "report_spending"] {
        let e = env.err(
            cmd,
            json!({ "query": { "from": "2026-x", "to": "2026-11", "view": "combined" } }),
        );
        field(&e, ErrorCode::Validation, "from");
        let e = env.err(
            cmd,
            json!({ "query": { "from": "2026-11", "to": "2026-13", "view": "combined" } }),
        );
        field(&e, ErrorCode::Validation, "to");
        let e = env.err(
            cmd,
            json!({ "query": { "from": "2026-12", "to": "2026-11", "view": "combined" } }),
        );
        field(&e, ErrorCode::Validation, "to");
    }
    let e = env.err(
        "tx_list",
        json!({ "query": { "view": "combined", "categoryId": "not-an-id" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation, "{e}");
    let e = env.err(
        "tx_list",
        json!({ "query": { "view": "combined", "categoryId": "0190a000-0000-7000-8000-0000000000ff" } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound, "{e}");
}

/// F1: a misspelled filter key is refused, never answered with an unfiltered page.
#[test]
fn tx_list_refuses_unknown_query_keys() {
    let mut env = Env::new("f1");
    let e = env.err(
        "tx_list",
        json!({ "query": { "view": "combined", "category_id": food() } }),
    );
    assert_eq!(e.code, ErrorCode::Validation, "{e}");
}

/// Before onboarding there is no base currency: every report answers `NOT_FOUND`.
#[test]
fn reports_need_a_household() {
    let mut env = Env::bare("nohouse");
    let calls = [
        (
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": "combined" } }),
        ),
        (
            "report_month_calendar",
            json!({ "query": { "month": "2026-11", "view": "combined" } }),
        ),
        (
            "report_cash_flow",
            json!({ "query": { "from": "2026-11", "to": "2026-11", "view": "combined" } }),
        ),
        (
            "report_spending",
            json!({ "query": { "from": "2026-11", "to": "2026-11", "view": "combined" } }),
        ),
    ];
    for (name, args) in calls {
        assert_eq!(env.err(name, args).code, ErrorCode::NotFound, "{name}");
    }
}
