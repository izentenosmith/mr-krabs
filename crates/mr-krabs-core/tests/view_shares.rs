//! Acceptance tests for M3 slice V1 (report views with entry shares, REQ-204; DEC-200 Q2,
//! DEC-201 Q5, DEC-202 Q7, DEC-203 Q11). One test per criterion of the V1 build plan
//! (`.workflow/brief.md`), named after it. Every test acts through `commands::dispatch` on an
//! app opened on a temp file. The partner member, the partner's accounts, multi-leg entries,
//! external participants and `entry_share` rows go in through a second connection: no command
//! writes them before K1 (`tests/report_commands.rs` does the same for rows no command writes).
//! "Becoming" the partner re-links the local device to the partner member, so `me` is them.
//! Amounts are synthetic.

use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use serde_json::{Value, json};

/// The partner member (synthetic, UUID-shaped).
const PARTNER: &str = "0190b000-0000-7000-8000-00000000b001";
/// An external participant (a friend outside the household).
const FRIEND: &str = "0190b000-0000-7000-8000-00000000f001";
const NOV: usize = 10;
/// The months the property sweep's calendars cover.
const MONTHS: [&str; 7] = [
    "2026-03", "2026-04", "2026-05", "2026-06", "2026-07", "2026-08", "2026-09",
];

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
    hlc: i64,
    me: String,
}

impl Env {
    /// A household with me and a partner; the device is mine.
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-v1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let app = App::open(&path).unwrap();
        let mut env = Self {
            dir,
            path,
            app,
            hlc: 1,
            me: String::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.me = env.scalar("SELECT member_id FROM device WHERE is_local = 1");
        let household = env.scalar("SELECT id FROM household");
        let hlc = env.next_hlc();
        env.exec(&format!(
            "INSERT INTO member (id, household_id, display_name, hlc, hlc_device) \
             VALUES ('{PARTNER}', '{household}', 'Pareja', {hlc}, 'dev-a');
             INSERT INTO external_participant (id, name, hlc, hlc_device) \
             VALUES ('{FRIEND}', 'Amigo', {hlc}, 'dev-a');"
        ));
        env
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e} {:?}", e.fields))
    }

    fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    fn exec(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    fn scalar(&self, sql: &str) -> String {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    fn next_hlc(&mut self) -> i64 {
        self.hlc += 1;
        self.hlc
    }

    /// Reports are computed for `member` from here on (`me` = `member`).
    fn become_member(&self, member: &str) {
        self.exec(&format!(
            "UPDATE device SET member_id = '{member}' WHERE is_local = 1"
        ));
    }

    /// An account; `owner` `None` = household, else a personal account of that member.
    fn account(&mut self, name: &str, kind: &str, currency: &str, owner: Option<&str>) -> String {
        self.account_with(name, kind, currency, owner, None)
    }
    fn account_with(
        &mut self,
        name: &str,
        kind: &str,
        currency: &str,
        owner: Option<&str>,
        opening: Option<(&str, &str)>,
    ) -> String {
        let mut input = json!({ "name": name, "kind": kind, "currency": currency });
        if owner.is_some() {
            input["scope"] = json!("personal");
        }
        if kind == "credit_card" {
            input["statementDay"] = json!(20);
            input["dueDay"] = json!(5);
        }
        if let Some((amount, date)) = opening {
            input["openingBalance"] =
                json!({ "amount": { "amount": amount, "currency": currency }, "date": date });
        }
        let id = self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned();
        if let Some(owner) = owner {
            self.exec(&format!(
                "UPDATE account SET owner_member_id = '{owner}' WHERE id = '{id}'"
            ));
        }
        id
    }

    /// A one-category expense through `tx_create`.
    fn spend(
        &mut self,
        account: &str,
        category: &str,
        amount: &str,
        currency: &str,
        date: &str,
    ) -> String {
        self.ok(
            "tx_create",
            json!({ "input": {
                "type": "expense", "accountId": account, "categoryId": category,
                "amount": { "amount": amount, "currency": currency }, "date": date
            } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// An entry of `kind` with the given legs (`Leg`, minor), all in `currency`, written raw.
    fn entry(&mut self, kind: &str, date: &str, legs: &[(Leg, i64)], currency: &str) -> String {
        let legs: Vec<(&Leg, i64, &str)> = legs.iter().map(|(l, a)| (l, *a, currency)).collect();
        self.entry_in(kind, date, &legs)
    }
    /// An entry of `kind` with the given legs (`Leg`, minor, currency), written raw.
    fn entry_in(&mut self, kind: &str, date: &str, legs: &[(&Leg, i64, &str)]) -> String {
        let hlc = self.next_hlc();
        let id = format!("0190b000-0000-7000-8000-{hlc:012}");
        let mut sql = format!(
            "INSERT INTO journal_entry (id, entry_date, kind, hlc, hlc_device) \
             VALUES ('{id}', '{date}', '{kind}', {hlc}, 'dev-a');"
        );
        for (i, (leg, amount, currency)) in legs.iter().enumerate() {
            let (leg, account, category, status) = match leg {
                Leg::Account(a) => ("account", format!("'{a}'"), "NULL".to_owned(), "'cleared'"),
                Leg::Category(c) => ("category", "NULL".to_owned(), format!("'{c}'"), "NULL"),
            };
            sql.push_str(&format!(
                "INSERT INTO posting (id, entry_id, leg, account_id, category_id, amount_minor, \
                     currency_code, status, hlc, hlc_device) \
                 VALUES ('{id}-{i}', '{id}', '{leg}', {account}, {category}, {amount}, \
                     '{currency}', {status}, {hlc}, 'dev-a');"
            ));
        }
        self.exec(&sql);
        id
    }

    /// A live share of `entry` held by a member or by the friend.
    fn share(&mut self, entry: &str, holder: Holder, amount: i64, currency: &str) {
        let hlc = self.next_hlc();
        let (member, participant) = match holder {
            Holder::Member(m) => (format!("'{m}'"), "NULL".to_owned()),
            Holder::Friend => ("NULL".to_owned(), format!("'{FRIEND}'")),
        };
        self.exec(&format!(
            "INSERT INTO entry_share (id, entry_id, member_id, participant_id, amount_minor, \
                 currency_code, hlc, hlc_device) \
             VALUES ('sh-{hlc}', '{entry}', {member}, {participant}, {amount}, '{currency}', \
                 {hlc}, 'dev-a');"
        ));
    }
    /// Shares `me` / partner of `entry` (CLP).
    fn split(&mut self, entry: &str, mine: i64, partners: i64) {
        let me = self.me.clone();
        self.share(entry, Holder::Member(&me), mine, "CLP");
        self.share(entry, Holder::Member(PARTNER), partners, "CLP");
    }

    fn rate(&mut self, quote: &str, date: &str, rate: &str) {
        self.ok(
            "fx_rate_upsert",
            json!({ "input": { "base": quote, "quote": "CLP", "date": date, "rate": rate } }),
        );
    }

    fn matrix(&mut self, view: &str) -> Value {
        self.ok(
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": view } }),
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
    fn net_worth(&mut self, month: &str, view: &str) -> Value {
        self.ok(
            "report_net_worth",
            json!({ "query": { "from": month, "to": month, "view": view } }),
        )
    }
    fn budget(&mut self, category: &str, amount: i64, personal: bool) {
        let scope = if personal { "personal" } else { "household" };
        self.ok(
            "budget_set",
            json!({ "input": {
                "period": "2026-11", "categoryId": category, "scope": scope,
                "amount": amount.to_string()
            } }),
        );
    }

    /// Spending total (minor) over November 2026 in `view`.
    fn nov_total(&mut self, view: &str) -> i64 {
        minor(&self.spending("2026-11", "2026-11", view)["total"])
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

enum Leg {
    Account(String),
    Category(String),
}
fn acct(id: &str) -> Leg {
    Leg::Account(id.to_owned())
}
fn cat(id: &str) -> Leg {
    Leg::Category(id.to_owned())
}

#[derive(Clone, Copy)]
enum Holder<'a> {
    Member(&'a str),
    Friend,
}

fn food() -> String {
    seed_id("expense.food.supermarket")
}
fn fuel() -> String {
    seed_id("expense.transport.fuel")
}
fn household() -> String {
    seed_id("expense.variable.household")
}
fn minor(v: &Value) -> i64 {
    v["minor"]
        .as_str()
        .unwrap_or_else(|| panic!("not money: {v}"))
        .parse()
        .unwrap()
}
fn row<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}
fn counts(list: &Value) -> Vec<(String, u64)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["currency"].as_str().unwrap().to_owned(),
                c["count"].as_u64().unwrap(),
            )
        })
        .collect()
}
fn usd1() -> Vec<(String, u64)> {
    vec![("USD".to_owned(), 1)]
}
/// The matrix actual of `category` in month `m` (0-based).
fn actual(matrix: &Value, category: &str, m: usize) -> i64 {
    minor(&row(matrix, category)["months"][m]["actual"])
}
fn planned(matrix: &Value, category: &str, m: usize) -> i64 {
    minor(&row(matrix, category)["months"][m]["planned"])
}

/// A 600 000 rent on my personal checking, shared 300 000 / 300 000.
fn shared_rent(env: &mut Env) -> String {
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let rent = env.spend(&mine, &household(), "600.000", "CLP", "2026-11-03");
    env.split(&rent, 300_000, 300_000);
    mine
}

// ───────────────────────────── happy path ─────────────────────────────

/// Tracer bullet: a shared 600 000 rent counts 300 000 in my Personal view, 600 000 in
/// Household and Combined, and 300 000 in the partner's Personal view although the paying
/// account is not theirs.
#[test]
fn v1_ac1_shared_rent_is_my_share_in_personal_full_in_household_and_combined() {
    let mut env = Env::new("ac1");
    shared_rent(&mut env);
    assert_eq!(env.nov_total("personal"), 300_000, "my Personal");
    assert_eq!(env.nov_total("household"), 600_000, "Household");
    assert_eq!(env.nov_total("combined"), 600_000, "Combined");
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 300_000, "the partner's Personal");
}

/// A deterministic pseudo-random sweep (xorshift; no seed from the clock).
struct Gen(u64);
impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn up_to(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Property: for generated shared entries (1–3 legs, random non-negative member shares with a
/// positive total, payer either member, CLP or USD, plain or per-installment purchase), my
/// Personal part + the partner's Personal part = the Household total — per category and
/// month (matrix), per day (calendar) and in total (spending).
#[test]
fn v1_ac2_personal_parts_of_both_members_add_up_to_household() {
    let categories = [food(), fuel(), household()];
    let mut g = Gen(0x9E37_79B9_7F4A_7C15);
    for case in 0..12 {
        let mut env = Env::new(&format!("ac2-{case}"));
        let me = env.me.clone();
        env.rate("USD", "2026-01-01", "937,5");
        let accounts = [
            env.account("Mía", "checking", "CLP", Some(&me)),
            env.account("Suya", "checking", "CLP", Some(PARTNER)),
        ];
        let usd = [
            env.account("Mía USD", "checking", "USD", Some(&me)),
            env.account("Suya USD", "checking", "USD", Some(PARTNER)),
        ];
        let cards = [
            env.account("Visa mía", "credit_card", "CLP", Some(&me)),
            env.account("Visa suya", "credit_card", "CLP", Some(PARTNER)),
        ];
        for _ in 0..1 + g.up_to(4) {
            let payer = usize::from(g.up_to(2) == 1);
            let day = 1 + g.up_to(28);
            // March–May: every installment (at most three, first due within two months) falls
            // inside 2026, so each report sees every part.
            let month = 3 + g.up_to(3);
            let date = format!("2026-{month:02}-{day:02}");
            let kind = g.up_to(3);
            let (entry, total, currency) = match kind {
                0 => {
                    let n = 1 + g.up_to(3) as usize;
                    let amounts: Vec<i64> = (0..n).map(|_| 1 + g.up_to(1_000_000) as i64).collect();
                    let total: i64 = amounts.iter().sum();
                    let mut legs = vec![(acct(&accounts[payer]), -total)];
                    for (i, a) in amounts.iter().enumerate() {
                        legs.push((cat(&categories[i]), *a));
                    }
                    (env.entry("regular", &date, &legs, "CLP"), total, "CLP")
                }
                1 => {
                    let cents = 1 + g.up_to(100_000) as i64;
                    let text = format!("{},{:02}", cents / 100, cents % 100);
                    let e = env.spend(&usd[payer], &food(), &text, "USD", &date);
                    (e, cents, "USD")
                }
                _ => {
                    let cuota = 1 + g.up_to(200_000) as i64;
                    let e = env.ok(
                        "tx_create",
                        json!({ "input": {
                            "type": "installment_purchase", "accountId": cards[payer],
                            "categoryId": household(),
                            "price": { "amount": (3 * cuota).to_string(), "currency": "CLP" },
                            "installments": 3,
                            "installmentAmount": { "amount": cuota.to_string(), "currency": "CLP" },
                            "budgetMode": "per_installment", "date": date
                        } }),
                    )["id"]
                        .as_str()
                        .unwrap()
                        .to_owned();
                    (e, 3 * cuota, "CLP")
                }
            };
            let mine = g.up_to(total as u64 + 1) as i64;
            let (a, b) = if mine == 0 && total > 0 {
                (0, total)
            } else {
                (mine, total - mine)
            };
            env.share(&entry, Holder::Member(&me), a, currency);
            env.share(&entry, Holder::Member(PARTNER), b, currency);
        }

        let household_m = env.matrix("household");
        let household_s = minor(&env.spending("2026-01", "2026-12", "household")["total"]);
        let mut household_days = Vec::new();
        for m in MONTHS {
            household_days.push(env.calendar(m, "household")["dayTotals"]["expense"].clone());
        }
        let mut sums_m = vec![vec![0i64; 12]; categories.len()];
        let mut sums_days = vec![vec![0i64; 31]; MONTHS.len()];
        let mut sum_s = 0;
        for member in [me.as_str(), PARTNER] {
            env.become_member(member);
            let m = env.matrix("personal");
            for (c, id) in categories.iter().enumerate() {
                for (month, s) in sums_m[c].iter_mut().enumerate() {
                    *s += actual(&m, id, month);
                }
            }
            for (i, month) in MONTHS.iter().enumerate() {
                let days = env.calendar(month, "personal")["dayTotals"]["expense"].clone();
                for (d, v) in days.as_array().unwrap().iter().enumerate() {
                    sums_days[i][d] += minor(v);
                }
            }
            sum_s += minor(&env.spending("2026-01", "2026-12", "personal")["total"]);
        }
        for (c, id) in categories.iter().enumerate() {
            for (month, s) in sums_m[c].iter().enumerate() {
                assert_eq!(
                    *s,
                    actual(&household_m, id, month),
                    "case {case} cat {c} month {month}"
                );
            }
        }
        for (i, days) in household_days.iter().enumerate() {
            for (d, v) in days.as_array().unwrap().iter().enumerate() {
                assert_eq!(sums_days[i][d], minor(v), "case {case} month {i} day {d}");
            }
        }
        assert_eq!(sum_s, household_s, "case {case} spending total");
        assert!(
            household_s > 0,
            "case {case}: the shared entries count in Household"
        );
    }
}

/// Two legs 5 / 5 shared 5 / 5: I get exactly 5 (not 6 or 4), each leg's pieces add up to
/// the leg.
#[test]
fn v1_ac3_my_pieces_add_up_exactly_to_my_share() {
    let mut env = Env::new("ac3");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let e = env.entry(
        "regular",
        "2026-11-03",
        &[(acct(&mine), -10), (cat(&food()), 5), (cat(&fuel()), 5)],
        "CLP",
    );
    env.split(&e, 5, 5);
    let a = env.spending("2026-11", "2026-11", "personal");
    env.become_member(PARTNER);
    let b = env.spending("2026-11", "2026-11", "personal");
    assert_eq!(minor(&a["total"]), 5, "mine");
    assert_eq!(minor(&b["total"]), 5, "the partner's");
    for leg in [food(), fuel()] {
        assert_eq!(
            minor(&row(&a, &leg)["amount"]) + minor(&row(&b, &leg)["amount"]),
            5,
            "leg {leg}"
        );
    }
}

/// Matrix: actuals follow the view rules; planned cells and ownPlanned are unchanged by
/// shares (budget lines keep M2/DEC-30).
#[test]
fn v1_ac4_matrix_actuals_follow_views_and_planned_is_unchanged() {
    let mut env = Env::new("ac4");
    shared_rent(&mut env);
    let house = env.account("Casa", "checking", "CLP", None);
    let theirs = env.account("Suya", "checking", "CLP", Some(PARTNER));
    env.spend(&house, &household(), "40.000", "CLP", "2026-11-05");
    env.spend(&theirs, &household(), "7.000", "CLP", "2026-11-06");
    env.budget(&household(), 100_000, false);
    env.budget(&household(), 200_000, true);

    let cell = |env: &mut Env, view: &str| {
        let m = env.matrix(view);
        (
            planned(&m, &household(), NOV),
            actual(&m, &household(), NOV),
            minor(&row(&m, &household())["ownPlanned"][NOV]),
        )
    };
    assert_eq!(cell(&mut env, "personal"), (200_000, 300_000, 200_000));
    assert_eq!(cell(&mut env, "household"), (100_000, 640_000, 100_000));
    assert_eq!(cell(&mut env, "combined"), (300_000, 647_000, 300_000));
    env.become_member(PARTNER);
    // The partner has no personal line; their own unshared 7 000 plus their share.
    assert_eq!(cell(&mut env, "personal"), (0, 307_000, 0));
}

/// Cash flow: income/expense follow the views; a settlement between the members' personal
/// accounts adds no income, expense or saved in any view.
#[test]
fn v1_ac5_cash_flow_follows_views_and_a_settlement_is_neither_income_nor_expense() {
    let mut env = Env::new("ac5");
    let mine = shared_rent(&mut env);
    let theirs = env.account("Suya", "checking", "CLP", Some(PARTNER));
    env.entry(
        "settlement",
        "2026-11-20",
        &[(acct(&theirs), -300_000), (acct(&mine), 300_000)],
        "CLP",
    );
    let line = |env: &mut Env, view: &str| {
        let cf = env.cash_flow("2026-11", "2026-11", view);
        let m = &cf["months"][0];
        (
            minor(&m["income"]),
            minor(&m["expense"]),
            minor(&m["saved"]),
        )
    };
    assert_eq!(line(&mut env, "personal"), (0, 300_000, 0));
    assert_eq!(line(&mut env, "household"), (0, 600_000, 0));
    assert_eq!(line(&mut env, "combined"), (0, 600_000, 0));
    env.become_member(PARTNER);
    assert_eq!(line(&mut env, "personal"), (0, 300_000, 0));
}

/// Calendar: each day's cells and day totals follow the views (my share on the entry's day).
#[test]
fn v1_ac6_calendar_days_follow_views() {
    let mut env = Env::new("ac6");
    shared_rent(&mut env);
    let day = |env: &mut Env, view: &str| {
        let c = env.calendar("2026-11", view);
        (
            minor(&row(&c, &household())["days"][2]),
            minor(&c["dayTotals"]["expense"][2]),
        )
    };
    assert_eq!(day(&mut env, "personal"), (300_000, 300_000));
    assert_eq!(day(&mut env, "household"), (600_000, 600_000));
    assert_eq!(day(&mut env, "combined"), (600_000, 600_000));
}

/// Spending: rows, total and shares (bp) follow the views and still sum exactly.
#[test]
fn v1_ac7_spending_rows_total_and_shares_follow_views() {
    let mut env = Env::new("ac7");
    let mine = shared_rent(&mut env);
    env.spend(&mine, &food(), "100.000", "CLP", "2026-11-04");
    let s = env.spending("2026-11", "2026-11", "personal");
    assert_eq!(minor(&s["total"]), 400_000);
    assert_eq!(minor(&row(&s, &household())["amount"]), 300_000);
    assert_eq!(minor(&row(&s, &food())["amount"]), 100_000);
    let roots: i64 = s["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["category"]["depth"] == 0)
        .filter_map(|r| r["share"]["bp"].as_i64())
        .sum();
    assert_eq!(roots, 10_000, "root shares sum exactly: {s}");
    let h = env.spending("2026-11", "2026-11", "household");
    assert_eq!(
        minor(&h["total"]),
        600_000,
        "my unshared food is not Household"
    );
    assert_eq!(
        minor(&env.spending("2026-11", "2026-11", "combined")["total"]),
        700_000
    );
}

/// A shared USD expense is converted once at its date, then scaled; `converted` counts it once
/// in every view that sees it; with no rate it is `excluded` there and counts nothing.
#[test]
fn v1_ac8_other_currency_is_converted_then_scaled() {
    let mut env = Env::new("ac8");
    let me = env.me.clone();
    let usd = env.account("Mía USD", "checking", "USD", Some(&me));
    env.rate("USD", "2026-11-01", "900");
    let e = env.spend(&usd, &food(), "100,00", "USD", "2026-11-03");
    env.share(&e, Holder::Member(&me), 5_000, "USD");
    env.share(&e, Holder::Member(PARTNER), 5_000, "USD");
    // Before the first rate: left out wherever it is seen.
    let early = env.spend(&usd, &food(), "10,00", "USD", "2026-10-03");
    env.share(&early, Holder::Member(&me), 500, "USD");
    env.share(&early, Holder::Member(PARTNER), 500, "USD");

    for (view, total) in [
        ("personal", 45_000),
        ("household", 90_000),
        ("combined", 90_000),
    ] {
        let s = env.spending("2026-11", "2026-11", view);
        assert_eq!(minor(&s["total"]), total, "{view}");
        assert_eq!(counts(&s["converted"]), usd1(), "{view} converted");
        let oct = env.spending("2026-10", "2026-10", view);
        assert_eq!(minor(&oct["total"]), 0, "{view} October");
        assert_eq!(counts(&oct["excluded"]), usd1(), "{view} excluded");
    }
    env.become_member(PARTNER);
    let s = env.spending("2026-11", "2026-11", "personal");
    assert_eq!(minor(&s["total"]), 45_000, "the partner's Personal");
    assert_eq!(counts(&s["converted"]), usd1());
    let oct = env.spending("2026-10", "2026-10", "personal");
    assert_eq!(
        counts(&oct["excluded"]),
        usd1(),
        "the partner's Personal excluded"
    );
}

/// A shared per-installment purchase counts my share of each installment's part in each due
/// month; an at-purchase one counts my share on the purchase date.
#[test]
fn v1_ac9_installments_are_spread_then_scaled() {
    let mut env = Env::new("ac9");
    let me = env.me.clone();
    let card = env.account("Visa", "credit_card", "CLP", Some(&me));
    let purchase = |env: &mut Env, mode: &str, date: &str| -> String {
        env.ok(
            "tx_create",
            json!({ "input": {
                "type": "installment_purchase", "accountId": card, "categoryId": household(),
                "price": { "amount": "300.000", "currency": "CLP" }, "installments": 3,
                "installmentAmount": { "amount": "100.000", "currency": "CLP" },
                "budgetMode": mode, "date": date
            } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let spread = purchase(&mut env, "per_installment", "2026-06-02");
    env.split(&spread, 150_000, 150_000);
    let whole = purchase(&mut env, "at_purchase", "2026-11-02");
    env.split(&whole, 150_000, 150_000);

    let m = env.matrix("personal");
    let months: Vec<i64> = (0..12).map(|i| actual(&m, &household(), i)).collect();
    assert_eq!(
        months,
        [0, 0, 0, 0, 0, 0, 50_000, 50_000, 50_000, 0, 150_000, 0],
        "my Personal: a third of my share in each due month; my whole share in November"
    );
    let h = env.matrix("household");
    assert_eq!(actual(&h, &household(), 6), 100_000);
    assert_eq!(actual(&h, &household(), NOV), 300_000);
}

/// A 15 000 card expense, category +10 000, Por cobrar +5 000, shares A 5 000 / B 5 000 /
/// friend 5 000: 5 000 in each member's Personal, 10 000 in Household and Combined.
#[test]
fn v1_ac10_an_external_participants_share_is_never_expense() {
    let mut env = Env::new("ac10");
    let me = env.me.clone();
    let card = env.account("Visa", "credit_card", "CLP", Some(&me));
    let receivable = env.account("Por cobrar", "other_asset", "CLP", Some(&me));
    let e = env.entry(
        "regular",
        "2026-11-08",
        &[
            (acct(&card), -15_000),
            (cat(&food()), 10_000),
            (acct(&receivable), 5_000),
        ],
        "CLP",
    );
    env.split(&e, 5_000, 5_000);
    env.share(&e, Holder::Friend, 5_000, "CLP");
    assert_eq!(env.nov_total("personal"), 5_000);
    assert_eq!(env.nov_total("household"), 10_000);
    assert_eq!(env.nov_total("combined"), 10_000);
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 5_000);
}

/// Net worth: accounts in view at full balance (never scaled), my Por cobrar included; a
/// shared expense I paid lowers my Personal net worth by its full amount and the partner's
/// not at all — while Personal spending is scaled (the contrast).
#[test]
fn v1_ac11_net_worth_counts_accounts_in_view_at_full_balance() {
    let mut env = Env::new("ac11");
    let me = env.me.clone();
    let mine = env.account_with(
        "Mía",
        "checking",
        "CLP",
        Some(&me),
        Some(("1.000.000", "2026-10-01")),
    );
    env.account_with(
        "Suya",
        "checking",
        "CLP",
        Some(PARTNER),
        Some(("500.000", "2026-10-01")),
    );
    env.account_with(
        "Casa",
        "checking",
        "CLP",
        None,
        Some(("200.000", "2026-10-01")),
    );
    let receivable = env.account("Por cobrar", "other_asset", "CLP", Some(&me));
    let rent = env.spend(&mine, &household(), "600.000", "CLP", "2026-11-03");
    env.split(&rent, 300_000, 300_000);
    let lunch = env.entry(
        "regular",
        "2026-11-08",
        &[
            (acct(&mine), -15_000),
            (cat(&food()), 10_000),
            (acct(&receivable), 5_000),
        ],
        "CLP",
    );
    env.split(&lunch, 5_000, 5_000);
    env.share(&lunch, Holder::Friend, 5_000, "CLP");

    assert_eq!(
        env.nov_total("personal"),
        305_000,
        "the rule in force: Personal is scaled"
    );
    let nw =
        |env: &mut Env, view: &str| minor(&env.net_worth("2026-11", view)["points"][0]["netWorth"]);
    assert_eq!(
        nw(&mut env, "personal"),
        1_000_000 - 600_000 - 15_000 + 5_000
    );
    assert_eq!(nw(&mut env, "household"), 200_000);
    assert_eq!(
        nw(&mut env, "combined"),
        1_700_000 - 600_000 - 15_000 + 5_000
    );
    env.become_member(PARTNER);
    assert_eq!(
        nw(&mut env, "personal"),
        500_000,
        "no inter-member debt in net worth"
    );
}

/// With no share rows every view reads as before; adding the shares changes them (contrast).
#[test]
fn v1_ac12_without_shares_reports_read_as_before() {
    let mut env = Env::new("ac12");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let rent = env.spend(&mine, &household(), "600.000", "CLP", "2026-11-03");
    assert_eq!(env.nov_total("personal"), 600_000);
    assert_eq!(env.nov_total("household"), 0);
    assert_eq!(env.nov_total("combined"), 600_000);
    env.split(&rent, 300_000, 300_000);
    assert_eq!(env.nov_total("personal"), 300_000, "shares change Personal");
    assert_eq!(
        env.nov_total("household"),
        600_000,
        "shares change Household"
    );
}

// ───────────────────────────── edge cases ─────────────────────────────

/// A shared entry whose member shares total 0 (only a participant share) counts 0 in both
/// members' Personal views and full in Household and Combined.
#[test]
fn v1_ac14_member_shares_totalling_zero_count_nothing_in_personal() {
    let mut env = Env::new("ac14");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let e = env.spend(&mine, &food(), "10.000", "CLP", "2026-11-03");
    env.share(&e, Holder::Friend, 10_000, "CLP");
    assert_eq!(env.nov_total("personal"), 0);
    assert_eq!(env.nov_total("household"), 10_000);
    assert_eq!(env.nov_total("combined"), 10_000);
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 0);
}

/// Deleted share rows and shares of a deleted entry are ignored; a shared entry with a
/// negative (refund) leg is scaled with signs kept.
#[test]
fn v1_ac15_deleted_shares_are_ignored_and_negative_legs_keep_their_sign() {
    let mut env = Env::new("ac15");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    // A deleted share: the entry is unshared (full in my Personal, not Household).
    let plain = env.spend(&mine, &food(), "50.000", "CLP", "2026-11-02");
    env.split(&plain, 25_000, 25_000);
    env.exec(&format!(
        "UPDATE entry_share SET deleted = 1 WHERE entry_id = '{plain}'"
    ));
    // A deleted entry with live shares: nowhere.
    let gone = env.spend(&mine, &food(), "70.000", "CLP", "2026-11-02");
    env.split(&gone, 35_000, 35_000);
    env.exec(&format!(
        "UPDATE journal_entry SET deleted = 1 WHERE id = '{gone}';
         UPDATE posting SET deleted = 1 WHERE entry_id = '{gone}';"
    ));
    // A shared entry with a refund leg: food +10 000, fuel −2 000, shares 4 000 / 4 000.
    let mixed = env.entry(
        "regular",
        "2026-11-04",
        &[
            (acct(&mine), -8_000),
            (cat(&food()), 10_000),
            (cat(&fuel()), -2_000),
        ],
        "CLP",
    );
    env.split(&mixed, 4_000, 4_000);

    let a = env.spending("2026-11", "2026-11", "personal");
    let h = env.spending("2026-11", "2026-11", "household");
    env.become_member(PARTNER);
    let b = env.spending("2026-11", "2026-11", "personal");
    assert_eq!(
        minor(&a["total"]),
        50_000 + 4_000,
        "mine: the unshared 50 000 + my 4 000"
    );
    assert_eq!(minor(&b["total"]), 4_000);
    assert_eq!(
        minor(&h["total"]),
        8_000,
        "only the live shared entry is Household"
    );
    assert_eq!(
        minor(&row(&a, &fuel())["amount"]) + minor(&row(&b, &fuel())["amount"]),
        -2_000
    );
    assert!(
        minor(&row(&a, &fuel())["amount"]) <= 0,
        "the refund keeps its sign"
    );
    assert_eq!(
        minor(&row(&a, &food())["amount"]) + minor(&row(&b, &food())["amount"]) - 50_000,
        10_000
    );
}

/// A shared entry I hold no share in (partner + friend) counts 0 in my Personal view.
#[test]
fn v1_ac16_an_entry_i_have_no_share_in_counts_nothing_for_me() {
    let mut env = Env::new("ac16");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let receivable = env.account("Por cobrar", "other_asset", "CLP", Some(&me));
    let e = env.entry(
        "regular",
        "2026-11-03",
        &[
            (acct(&mine), -20_000),
            (cat(&food()), 10_000),
            (acct(&receivable), 10_000),
        ],
        "CLP",
    );
    env.share(&e, Holder::Member(PARTNER), 10_000, "CLP");
    env.share(&e, Holder::Friend, 10_000, "CLP");
    assert_eq!(env.nov_total("personal"), 0);
    assert_eq!(env.nov_total("household"), 10_000);
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 10_000);
}

// ──────────────── remediation (tyr-verdict iteration 1, `.workflow/ledger.md`) ────────────────

/// Spending total (minor) over `from`..=`to` in `view`.
fn total(env: &mut Env, from: &str, to: &str, view: &str) -> i64 {
    minor(&env.spending(from, to, view)["total"])
}
/// The spending amount of `category` over November 2026 in `view`.
fn nov_row(env: &mut Env, category: &str, view: &str) -> i64 {
    minor(&row(&env.spending("2026-11", "2026-11", view), category)["amount"])
}
fn interest() -> String {
    seed_id("expense.debt.interest_fees")
}
/// A per-installment purchase on `card` of `price` in `n` installments of `each`.
fn installments(env: &mut Env, card: &str, price: &str, n: u8, each: &str, date: &str) -> String {
    let mut input = json!({
        "type": "installment_purchase", "accountId": card, "categoryId": household(),
        "price": { "amount": price, "currency": "CLP" }, "installments": n,
        "installmentAmount": { "amount": each, "currency": "CLP" },
        "budgetMode": "per_installment", "date": date
    });
    if price.replace('.', "").parse::<i64>().unwrap()
        != i64::from(n) * each.replace('.', "").parse::<i64>().unwrap()
    {
        input["interestCategoryId"] = json!(interest());
    }
    env.ok("tx_create", json!({ "input": input }))["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// F1: unequal shares weigh each member's piece (my 400 000 of 600 000, the partner's 200 000).
#[test]
fn v1_f1_unequal_shares_count_each_members_own_share() {
    let mut env = Env::new("f1");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let rent = env.spend(&mine, &household(), "600.000", "CLP", "2026-11-03");
    env.split(&rent, 400_000, 200_000);
    assert_eq!(env.nov_total("personal"), 400_000, "my Personal");
    assert_eq!(env.nov_total("household"), 600_000, "Household");
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 200_000, "the partner's Personal");
}

/// F2: the payer comes first (DEC-200 Q3), so a unit the split cannot divide evenly goes to
/// whoever paid: food 5 + fuel 5 shared 5 / 5 gives the payer 3 of the food and 2 of the fuel.
#[test]
fn v1_f2_the_payer_takes_the_unit_a_tie_leaves() {
    let mut env = Env::new("f2");
    let me = env.me.clone();
    for (owner, payer_is_me) in [(me.clone(), true), (PARTNER.to_owned(), false)] {
        env.become_member(&me);
        let paying = env.account("Cuenta", "checking", "CLP", Some(&owner));
        let e = env.entry(
            "regular",
            "2026-11-03",
            &[(acct(&paying), -10), (cat(&food()), 5), (cat(&fuel()), 5)],
            "CLP",
        );
        env.split(&e, 5, 5);
        let mine = (
            nov_row(&mut env, &food(), "personal"),
            nov_row(&mut env, &fuel(), "personal"),
        );
        env.become_member(PARTNER);
        let theirs = (
            nov_row(&mut env, &food(), "personal"),
            nov_row(&mut env, &fuel(), "personal"),
        );
        let (payer, other) = if payer_is_me {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        assert_eq!(payer, (3, 2), "the payer, payer is me: {payer_is_me}");
        assert_eq!(
            other,
            (2, 3),
            "the other member, payer is me: {payer_is_me}"
        );
        env.exec(&format!(
            "UPDATE journal_entry SET deleted = 1 WHERE id = '{e}';
             UPDATE posting SET deleted = 1 WHERE entry_id = '{e}';"
        ));
    }
}

/// F3: a shared entry with a CLP and a USD category leg and no USD rate: my piece of the CLP
/// leg counts in Personal (both members' add up to Household) and the USD leg is excluded in
/// every view that sees the entry.
#[test]
fn v1_f3_a_mixed_currency_shared_entry_without_a_rate_still_adds_up() {
    let mut env = Env::new("f3");
    let me = env.me.clone();
    let clp = env.account("Mía", "checking", "CLP", Some(&me));
    let usd = env.account("Mía USD", "checking", "USD", Some(&me));
    let id = env.entry_in(
        "regular",
        "2026-11-03",
        &[
            (&acct(&clp), -100, "CLP"),
            (&cat(&food()), 100, "CLP"),
            (&acct(&usd), -1_000, "USD"),
            (&cat(&food()), 1_000, "USD"),
        ],
    );
    env.split(&id, 50, 50);

    let a = env.spending("2026-11", "2026-11", "personal");
    let h = env.spending("2026-11", "2026-11", "household");
    env.become_member(PARTNER);
    let b = env.spending("2026-11", "2026-11", "personal");
    assert_eq!(
        (minor(&a["total"]), minor(&b["total"]), minor(&h["total"])),
        (50, 50, 100),
        "my piece, the partner's piece, Household"
    );
    for (view, report) in [("mine", &a), ("the partner's", &b), ("Household", &h)] {
        assert_eq!(counts(&report["excluded"]), usd1(), "{view} excluded");
    }
}

/// F6: member shares of 0 / 0 (a participant bears it all) count 0 in both members' Personal
/// views without an error, and in full in Household and Combined.
#[test]
fn v1_f6_member_shares_of_zero_count_nothing_and_do_not_fail() {
    let mut env = Env::new("f6");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let e = env.spend(&mine, &food(), "10.000", "CLP", "2026-11-03");
    env.split(&e, 0, 0);
    env.share(&e, Holder::Friend, 10_000, "CLP");
    assert_eq!(env.nov_total("personal"), 0, "my Personal");
    assert_eq!(env.nov_total("household"), 10_000, "Household");
    assert_eq!(env.nov_total("combined"), 10_000, "Combined");
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 0, "the partner's Personal");
}

/// F8: a shared 100,00 USD at 950 split 49,99 / 50,01 is converted first (95 000), then
/// scaled: 47 491 is mine (scaling first would give 47 490), 47 509 the partner's.
#[test]
fn v1_f8_a_shared_usd_expense_is_scaled_after_conversion() {
    let mut env = Env::new("f8");
    let me = env.me.clone();
    let usd = env.account("Mía USD", "checking", "USD", Some(&me));
    env.rate("USD", "2026-11-01", "950");
    let e = env.spend(&usd, &food(), "100,00", "USD", "2026-11-03");
    env.share(&e, Holder::Member(&me), 4_999, "USD");
    env.share(&e, Holder::Member(PARTNER), 5_001, "USD");
    assert_eq!(env.nov_total("personal"), 47_491, "my Personal");
    assert_eq!(env.nov_total("household"), 95_000, "Household");
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 47_509, "the partner's Personal");
}

/// F9: a per-installment purchase with interest (100 000 + 2 000 in 3 × 34 000), shared
/// 34 000 / 68 000: in each due month I count my piece of that month's parts, which add up
/// to exactly my 34 000 — not a third of my share each month, nor each part scaled alone.
#[test]
fn v1_f9_installments_with_interest_are_spread_then_scaled_per_due_month() {
    let mut env = Env::new("f9");
    let me = env.me.clone();
    let card = env.account("Visa", "credit_card", "CLP", Some(&me));
    let e = installments(&mut env, &card, "100.000", 3, "34.000", "2026-06-02");
    env.split(&e, 34_000, 68_000);
    let due = |env: &mut Env, view: &str| {
        let m = env.matrix(view);
        let months = |c: &str| (6..9).map(|i| actual(&m, c, i)).collect::<Vec<i64>>();
        (months(&household()), months(&interest()))
    };
    assert_eq!(
        due(&mut env, "personal"),
        (vec![11_111, 11_111, 11_111], vec![222, 222, 223]),
        "my Personal"
    );
    assert_eq!(
        due(&mut env, "household"),
        (vec![33_334, 33_333, 33_333], vec![666, 667, 667]),
        "Household"
    );
    env.become_member(PARTNER);
    assert_eq!(
        due(&mut env, "personal"),
        (vec![22_223, 22_222, 22_222], vec![444, 445, 444]),
        "the partner's Personal"
    );
}

/// F10: 4 × 25 001 due December 2026 to March 2027, shared 50 002 / 50 002: my pieces in 2026
/// and in 2027 add up to exactly my 50 002 (scaling each year alone would give me 50 003).
#[test]
fn v1_f10_installments_across_a_year_end_add_up_to_my_share() {
    let mut env = Env::new("f10");
    let me = env.me.clone();
    let card = env.account("Visa", "credit_card", "CLP", Some(&me));
    let e = installments(&mut env, &card, "100.004", 4, "25.001", "2026-11-02");
    env.split(&e, 50_002, 50_002);
    let years = |env: &mut Env, view: &str| {
        (
            total(env, "2026-01", "2026-12", view),
            total(env, "2027-01", "2027-12", view),
        )
    };
    assert_eq!(years(&mut env, "household"), (25_001, 75_003), "Household");
    assert_eq!(years(&mut env, "personal"), (12_501, 37_501), "my Personal");
    env.become_member(PARTNER);
    assert_eq!(
        years(&mut env, "personal"),
        (12_500, 37_502),
        "the partner's Personal"
    );
}

/// F12: an unshared entry paid from a household account and a personal account of mine
/// counts in full in Household, in my Personal and in Combined; not in the partner's.
#[test]
fn v1_f12_an_unshared_entry_on_household_and_personal_accounts_counts_in_both() {
    let mut env = Env::new("f12");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let house = env.account("Casa", "checking", "CLP", None);
    env.entry(
        "regular",
        "2026-11-03",
        &[
            (acct(&house), -6_000),
            (acct(&mine), -4_000),
            (cat(&food()), 10_000),
        ],
        "CLP",
    );
    assert_eq!(env.nov_total("household"), 10_000, "Household");
    assert_eq!(env.nov_total("personal"), 10_000, "my Personal");
    assert_eq!(env.nov_total("combined"), 10_000, "Combined");
    env.become_member(PARTNER);
    assert_eq!(env.nov_total("personal"), 0, "the partner's Personal");
}

// ──────────────── remediation (tyr-verdict iteration 2, `.workflow/ledger.md`) ────────────────

/// A shared entry of mine with CLP and USD category legs (no USD rate), each balanced by an
/// account leg of mine in its currency, posted in the order given; shared `a` / `b` (CLP).
fn mixed_shared(env: &mut Env, legs: &[(Leg, i64, &str)], a: i64, b: i64) -> String {
    let me = env.me.clone();
    let clp = env.account("Mía", "checking", "CLP", Some(&me));
    let usd = env.account("Mía USD", "checking", "USD", Some(&me));
    let mut all: Vec<(Leg, i64, &str)> = Vec::new();
    for (leg, amount, currency) in legs {
        let account = if *currency == "USD" { &usd } else { &clp };
        all.push((acct(account), -amount, currency));
        let Leg::Category(c) = leg else {
            panic!("category legs only")
        };
        all.push((cat(c), *amount, currency));
    }
    let refs: Vec<(&Leg, i64, &str)> = all.iter().map(|(l, a, c)| (l, *a, *c)).collect();
    let id = env.entry_in("regular", "2026-11-03", &refs);
    env.split(&id, a, b);
    id
}
/// My Personal, the partner's Personal and the Household spending over November 2026.
fn three_views(env: &mut Env) -> [Value; 3] {
    let me = env.me.clone();
    let a = env.spending("2026-11", "2026-11", "personal");
    let h = env.spending("2026-11", "2026-11", "household");
    env.become_member(PARTNER);
    let b = env.spending("2026-11", "2026-11", "personal");
    env.become_member(&me);
    [a, b, h]
}

/// F22: the no-rate USD leg posted before the CLP leg: my piece of the CLP leg counts, the
/// USD leg is excluded (never converted) in every view that sees the entry.
#[test]
fn v1_f22_a_no_rate_leg_posted_first_stays_excluded_and_the_clp_leg_is_scaled() {
    let mut env = Env::new("f22");
    mixed_shared(
        &mut env,
        &[(cat(&food()), 1_000, "USD"), (cat(&food()), 100, "CLP")],
        50,
        50,
    );
    let [a, b, h] = three_views(&mut env);
    assert_eq!(
        (minor(&a["total"]), minor(&b["total"]), minor(&h["total"])),
        (50, 50, 100),
        "my piece, the partner's piece, Household"
    );
    for (view, report) in [("mine", &a), ("the partner's", &b), ("Household", &h)] {
        assert_eq!(counts(&report["excluded"]), usd1(), "{view} excluded");
        assert_eq!(counts(&report["converted"]), vec![], "{view} converted");
    }
}

/// F23: food +100 and a fuel refund −20 in CLP beside a no-rate USD leg, shared 40 / 40: each
/// leg's pieces add up to its Household amount, the refund keeping its sign.
#[test]
fn v1_f23_a_refund_beside_a_no_rate_leg_is_scaled_per_leg_with_its_sign() {
    let mut env = Env::new("f23");
    mixed_shared(
        &mut env,
        &[
            (cat(&food()), 100, "CLP"),
            (cat(&fuel()), -20, "CLP"),
            (cat(&household()), 1_000, "USD"),
        ],
        40,
        40,
    );
    let [a, b, h] = three_views(&mut env);
    for (leg, full) in [(food(), 100), (fuel(), -20)] {
        let (mine, theirs) = (
            minor(&row(&a, &leg)["amount"]),
            minor(&row(&b, &leg)["amount"]),
        );
        assert_eq!(minor(&row(&h, &leg)["amount"]), full, "Household {leg}");
        assert_eq!(mine + theirs, full, "pieces of {leg}");
        assert_eq!((mine, theirs), (full / 2, full / 2), "halves of {leg}");
    }
    for (view, report) in [("mine", &a), ("the partner's", &b), ("Household", &h)] {
        assert_eq!(counts(&report["excluded"]), usd1(), "{view} excluded");
    }
}

/// F24: a CLP leg and a no-rate USD leg, in either posting order and with either leg's sign:
/// both members' Personal totals add up to Household, and the USD leg is excluded everywhere.
#[test]
fn v1_f24_partly_converted_entries_add_up_in_any_order_and_sign() {
    for (case, clp, usd) in [("pp", 100, 1_000), ("np", -100, 1_000), ("pn", 100, -1_000)] {
        for usd_first in [false, true] {
            let mut env = Env::new(&format!("f24-{case}-{usd_first}"));
            let (c, u) = ((cat(&food()), clp, "CLP"), (cat(&fuel()), usd, "USD"));
            let legs = if usd_first { [u, c] } else { [c, u] };
            mixed_shared(&mut env, &legs, 50, 50);
            let [a, b, h] = three_views(&mut env);
            let label = format!("CLP {clp}, USD {usd}, USD first: {usd_first}");
            assert_eq!(minor(&h["total"]), clp, "Household, {label}");
            assert_eq!(
                minor(&a["total"]) + minor(&b["total"]),
                clp,
                "A + B, {label}"
            );
            for report in [&a, &b, &h] {
                assert_eq!(counts(&report["excluded"]), usd1(), "excluded, {label}");
            }
        }
    }
}

// ─────────────── Próximos per view (`feat/view-shares-upcoming`, DEC-202 Q7, DEC-208) ───────────────
// `report_upcoming {view}` keeps an item when its account is in the view: a card payment due and
// an installment by their card, an occurrence by its rule's accounts (either one, Q-view-shares-3
// A). Today is 2026-12-10 and the horizon 30 days (to 2027-01-09); cards are 20/5, so a card
// expense on 1 Dec is due 5 Jan and the 2nd cuota of a 2 Nov purchase too.

const TODAY: &str = "2026-12-10";

/// The Próximos items in `view` (`None`: no view sent).
fn upcoming(env: &mut Env, view: Option<&str>) -> Value {
    env.app.set_today(Some(TODAY)).unwrap();
    let mut query = json!({ "days": 30 });
    if let Some(view) = view {
        query["view"] = json!(view);
    }
    env.ok("report_upcoming", json!({ "query": query }))
}
/// The names of the items of `kind` (`occurrence` | `card_due` | `installment`) in `view`,
/// sorted and without repeats: an occurrence by its rule, a card due by its card, an
/// installment by its description.
fn listed(env: &mut Env, kind: &str, view: &str) -> Vec<String> {
    let report = upcoming(env, Some(view));
    let mut names: Vec<String> = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["type"] == kind)
        .map(|i| {
            let key = match kind {
                "occurrence" => "ruleName",
                "card_due" => "accountName",
                _ => "description",
            };
            i[key].as_str().unwrap().to_owned()
        })
        .collect();
    names.sort();
    names.dedup();
    names
}
fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}
/// My card, a household card and the partner's card (20/5, CLP).
fn three_cards(env: &mut Env) -> [String; 3] {
    let me = env.me.clone();
    [
        env.account("Visa mía", "credit_card", "CLP", Some(&me)),
        env.account("Visa casa", "credit_card", "CLP", None),
        env.account("Visa suya", "credit_card", "CLP", Some(PARTNER)),
    ]
}
/// A monthly expense rule on `account` (from 15 Dec), in the account's currency.
fn bill(env: &mut Env, name: &str, account: &str, amount: Value) -> String {
    env.ok(
        "recurring_upsert",
        json!({ "input": {
            "name": name, "kind": "bill",
            "template": { "type": "expense", "accountId": account, "categoryId": household() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 15 },
            "startDate": "2026-12-15", "amount": { "mode": "exact", "amount": amount }
        } }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned()
}
/// A 6-cuota purchase on `card` dated 2 Nov (its 2nd cuota due 5 Jan).
fn cuotas(env: &mut Env, card: &str, description: &str) -> String {
    env.ok(
        "tx_create",
        json!({ "input": {
            "type": "installment_purchase", "accountId": card, "categoryId": household(),
            "price": { "amount": "600.000", "currency": "CLP" }, "installments": 6,
            "installmentAmount": { "amount": "100.000", "currency": "CLP" },
            "date": "2026-11-02", "description": description
        } }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Tracer: a payment due on my card, on a household card and on the partner's card lists in
/// Personal (mine), Household (the household's) and Combined (all three); the partner's
/// Personal lists theirs.
#[test]
fn v1u_ac1_a_card_payment_due_follows_its_cards_scope() {
    let mut env = Env::new("u-ac1");
    for card in three_cards(&mut env) {
        env.spend(&card, &household(), "50.000", "CLP", "2026-12-01");
    }
    let all = names(&["Visa casa", "Visa mía", "Visa suya"]);
    assert_eq!(listed(&mut env, "card_due", "combined"), all);
    assert_eq!(
        listed(&mut env, "card_due", "personal"),
        names(&["Visa mía"])
    );
    assert_eq!(
        listed(&mut env, "card_due", "household"),
        names(&["Visa casa"])
    );
    env.become_member(PARTNER);
    assert_eq!(
        listed(&mut env, "card_due", "personal"),
        names(&["Visa suya"])
    );
}

/// An installment due on each of the three cards follows the same rule.
#[test]
fn v1u_ac2_an_installment_due_follows_its_cards_scope() {
    let mut env = Env::new("u-ac2");
    let [mine, house, theirs] = three_cards(&mut env);
    cuotas(&mut env, &mine, "Cuota mía");
    cuotas(&mut env, &house, "Cuota casa");
    cuotas(&mut env, &theirs, "Cuota suya");
    let all = names(&["Cuota casa", "Cuota mía", "Cuota suya"]);
    assert_eq!(listed(&mut env, "installment", "combined"), all);
    assert_eq!(
        listed(&mut env, "installment", "personal"),
        names(&["Cuota mía"])
    );
    assert_eq!(
        listed(&mut env, "installment", "household"),
        names(&["Cuota casa"])
    );
    env.become_member(PARTNER);
    assert_eq!(
        listed(&mut env, "installment", "personal"),
        names(&["Cuota suya"])
    );
}

/// An occurrence of an expense rule on my account, a household account and the partner's
/// account follows the same rule.
#[test]
fn v1u_ac3_a_recurring_occurrence_follows_its_accounts_scope() {
    let mut env = Env::new("u-ac3");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let house = env.account("Casa", "checking", "CLP", None);
    let theirs = env.account("Suya", "checking", "CLP", Some(PARTNER));
    let amount = json!({ "amount": "20.000", "currency": "CLP" });
    bill(&mut env, "Gas mío", &mine, amount.clone());
    bill(&mut env, "Luz casa", &house, amount.clone());
    bill(&mut env, "Agua suya", &theirs, amount);
    let all = names(&["Agua suya", "Gas mío", "Luz casa"]);
    assert_eq!(listed(&mut env, "occurrence", "combined"), all);
    assert_eq!(
        listed(&mut env, "occurrence", "personal"),
        names(&["Gas mío"])
    );
    assert_eq!(
        listed(&mut env, "occurrence", "household"),
        names(&["Luz casa"])
    );
    env.become_member(PARTNER);
    assert_eq!(
        listed(&mut env, "occurrence", "personal"),
        names(&["Agua suya"])
    );
}

/// A transfer rule from a household account to my account lists in Personal, Household and
/// Combined (either account in view, Q-view-shares-3 A); one between two of the partner's
/// accounts only in Combined (and the partner's Personal).
#[test]
fn v1u_ac4_a_transfer_rule_shows_when_either_account_is_in_view() {
    let mut env = Env::new("u-ac4");
    let me = env.me.clone();
    let mine = env.account("Mía", "checking", "CLP", Some(&me));
    let house = env.account("Casa", "checking", "CLP", None);
    let theirs = env.account("Suya", "checking", "CLP", Some(PARTNER));
    let savings = env.account("Ahorro", "savings", "CLP", Some(PARTNER));
    for (name, from, to) in [
        ("Mesada", &house, &mine),
        ("Ahorro suyo", &theirs, &savings),
    ] {
        env.ok(
            "recurring_upsert",
            json!({ "input": {
                "name": name, "kind": "transfer",
                "template": { "type": "transfer", "fromAccountId": from, "toAccountId": to },
                "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 15 },
                "startDate": "2026-12-15",
                "amount": { "mode": "exact", "amount": { "amount": "10.000", "currency": "CLP" } }
            } }),
        );
    }
    assert_eq!(
        listed(&mut env, "occurrence", "combined"),
        names(&["Ahorro suyo", "Mesada"])
    );
    assert_eq!(
        listed(&mut env, "occurrence", "personal"),
        names(&["Mesada"])
    );
    assert_eq!(
        listed(&mut env, "occurrence", "household"),
        names(&["Mesada"])
    );
    env.become_member(PARTNER);
    assert_eq!(
        listed(&mut env, "occurrence", "personal"),
        names(&["Ahorro suyo"])
    );
}

/// `excluded` counts only the items listed in the view: a USD bill on the partner's account is
/// counted in Combined, not in my Personal; one on my account in Personal and Combined, not
/// Household.
#[test]
fn v1u_ac5_excluded_counts_only_the_items_in_the_view() {
    let mut env = Env::new("u-ac5");
    let me = env.me.clone();
    let mine = env.account("Mía USD", "checking", "USD", Some(&me));
    let theirs = env.account("Suya USD", "checking", "USD", Some(PARTNER));
    let amount = json!({ "amount": "12,00", "currency": "USD" });
    bill(&mut env, "Hosting mío", &mine, amount.clone());
    bill(&mut env, "Hosting suyo", &theirs, amount);
    let excluded = |env: &mut Env, view: &str| counts(&upcoming(env, Some(view))["excluded"]);
    assert_eq!(excluded(&mut env, "combined"), vec![("USD".to_owned(), 2)]);
    assert_eq!(excluded(&mut env, "personal"), usd1());
    assert_eq!(excluded(&mut env, "household"), vec![]);
}

/// An omitted view answers as `combined`, listing every item; Personal and Household list
/// fewer (the contrast).
#[test]
fn v1u_ac6_no_view_answers_as_combined() {
    let mut env = Env::new("u-ac6");
    let [mine, house, theirs] = three_cards(&mut env);
    for card in [&mine, &house, &theirs] {
        env.spend(card, &household(), "50.000", "CLP", "2026-12-01");
    }
    cuotas(&mut env, &theirs, "Cuota suya");
    let none = upcoming(&mut env, None);
    let combined = upcoming(&mut env, Some("combined"));
    assert_eq!(none, combined, "no view = combined");
    let size = |r: &Value| r["items"].as_array().unwrap().len();
    assert_eq!(
        size(&combined),
        5,
        "three next payments, the past cuota overdue (X-116) and a cuota"
    );
    for view in ["personal", "household"] {
        let filtered = upcoming(&mut env, Some(view));
        assert_eq!(size(&filtered), 1, "{view} lists its own card only");
    }
}

/// Shares play no part: a shared purchase on the partner's card, with a member share of mine,
/// is not in my Personal Próximos nor in Household; one on a household card is in Household
/// and not in my Personal.
#[test]
fn v1u_ac7_shares_play_no_part_in_proximos() {
    let mut env = Env::new("u-ac7");
    let [_, house, theirs] = three_cards(&mut env);
    let on_theirs = cuotas(&mut env, &theirs, "Compartida suya");
    env.split(&on_theirs, 300_000, 300_000);
    let on_house = cuotas(&mut env, &house, "Compartida casa");
    env.split(&on_house, 300_000, 300_000);
    assert_eq!(
        listed(&mut env, "installment", "combined"),
        names(&["Compartida casa", "Compartida suya"])
    );
    assert_eq!(listed(&mut env, "installment", "personal"), names(&[]));
    assert_eq!(
        listed(&mut env, "installment", "household"),
        names(&["Compartida casa"])
    );
}

/// Personal and Household answer (no `NOT_IMPLEMENTED`), with nothing to list on an empty
/// household; 0 days is still refused on `days` under either view.
#[test]
fn v1u_ac8_personal_and_household_answer() {
    let mut env = Env::new("u-ac8");
    for view in ["personal", "household"] {
        env.app.set_today(Some(TODAY)).unwrap();
        let answer = env
            .call(
                "report_upcoming",
                json!({ "query": { "days": 30, "view": view } }),
            )
            .unwrap_or_else(|e| panic!("{view}: {:?} {e}", e.code));
        assert_eq!(answer["items"], json!([]), "{view}");
        // The horizon is still checked under a view: 0 days is refused on `days`.
        let e = env
            .call(
                "report_upcoming",
                json!({ "query": { "days": 0, "view": view } }),
            )
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{view} days 0: {e}");
        assert!(
            e.fields.as_ref().is_some_and(|f| f.contains_key("days")),
            "{view} days 0: {e}"
        );
    }
}
