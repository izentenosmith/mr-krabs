//! Acceptance tests for slice F1 (FX rates, rate CSV import, FX exchange): REQ-45, REQ-46,
//! REQ-47. Every test acts through `commands::dispatch` on an app opened on a temp file; what
//! was persisted is read back through a second connection. One test per brief criterion,
//! named after it (`.workflow/brief.md`, AC1–AC19).

use std::path::{Path, PathBuf};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-f1-{name}-{}", std::process::id()));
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
    /// Rows of the tables an FX command writes: live rates, entries, postings, change log.
    fn counts(&self) -> [i64; 4] {
        [
            self.int("SELECT count(*) FROM fx_rate"),
            self.int("SELECT count(*) FROM journal_entry"),
            self.int("SELECT count(*) FROM posting"),
            self.int("SELECT count(*) FROM change_log"),
        ]
    }

    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let p = self.dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn upsert(&mut self, base: &str, quote: &str, date: &str, rate: &str) -> Value {
        self.ok(
            "fx_rate_upsert",
            json!({ "input": { "base": base, "quote": quote, "date": date, "rate": rate } }),
        )
    }
    fn list(&mut self, query: Value) -> Vec<Value> {
        self.ok("fx_rate_list", json!({ "query": query }))
            .as_array()
            .unwrap()
            .clone()
    }
    fn import(&mut self, path: &str, overwrite: bool) -> Result<Value, ApiError> {
        self.call(
            "fx_rate_import_csv",
            json!({ "input": { "path": path, "base": "USD", "quote": "CLP", "overwrite": overwrite } }),
        )
    }
    fn account(&mut self, name: &str, kind: &str, currency: &str) -> String {
        self.ok(
            "account_create",
            json!({ "input": { "name": name, "kind": kind, "currency": currency } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn balance(&mut self, id: &str) -> String {
        self.ok("account_get", json!({ "id": id }))["balance"]["minor"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn field(e: &ApiError, name: &str) -> Option<String> {
    e.fields.as_ref().and_then(|f| f.get(name).cloned())
}

fn money(amount: &str, currency: &str) -> Value {
    json!({ "amount": amount, "currency": currency })
}

/// A synthetic `fecha;valor` file: a header, then `n` USD rates from 2026-01-01 on, the even
/// days in DD-MM-YYYY and the odd ones in ISO form.
fn csv(n: u32, value: impl Fn(u32) -> String) -> String {
    let mut out = String::from("fecha;valor\n");
    for i in 0..n {
        let day = i + 1;
        let (m, d) = (1 + (day - 1) / 28, 1 + (day - 1) % 28);
        let date = if i % 2 == 0 {
            format!("{d:02}-{m:02}-2026")
        } else {
            format!("2026-{m:02}-{d:02}")
        };
        out.push_str(&format!("{date};{}\n", value(i)));
    }
    out
}

// ───────────────────────────── REQ-45: rates ─────────────────────────────

#[test]
fn ac1_upsert_then_list() {
    let mut env = Env::new("ac1");
    let r = env.upsert("USD", "CLP", "2026-12-05", "950,12");
    assert_eq!(r["rate"], "950,12");
    assert_eq!(r["source"], "manual");
    assert_eq!(
        (r["base"].clone(), r["quote"].clone(), r["date"].clone()),
        (json!("USD"), json!("CLP"), json!("2026-12-05"))
    );
    assert_eq!(env.list(json!({})), vec![r]);
}

#[test]
fn ac2_same_date_replaces() {
    let mut env = Env::new("ac2");
    let first = env.upsert("USD", "CLP", "2026-12-05", "950,12");
    let second = env.upsert("USD", "CLP", "2026-12-05", "951,5");
    assert_eq!(second["id"], first["id"]);
    assert_eq!(second["rate"], "951,5");
    assert_eq!(env.list(json!({})), vec![second]);
    assert_eq!(env.int("SELECT count(*) FROM fx_rate WHERE deleted = 0"), 1);
}

#[test]
fn ac3_clf_rate_stored_exactly_and_listed_full_precision() {
    let mut env = Env::new("ac3");
    let r = env.upsert("CLF", "CLP", "2026-12-05", "38.123,4567");
    assert_eq!(r["rate"], "38.123,4567");
    assert_eq!(
        env.texts("SELECT rate FROM fx_rate"),
        vec!["38123.4567".to_owned()]
    );
    // The scale typed is kept, and the listed text upserts back unchanged.
    assert_eq!(
        env.upsert("USD", "CLP", "2026-12-05", "950,10")["rate"],
        "950,10"
    );
    let log = env.int("SELECT count(*) FROM change_log");
    let again = env.upsert("CLF", "CLP", "2026-12-05", r["rate"].as_str().unwrap());
    assert_eq!(again, r);
    assert_eq!(
        env.texts("SELECT rate FROM fx_rate WHERE base_code = 'CLF'"),
        vec!["38123.4567".to_owned()]
    );
    assert_eq!(env.int("SELECT count(*) FROM change_log"), log);
}

#[test]
fn ac4_invalid_rates_are_refused_and_write_nothing() {
    let mut env = Env::new("ac4");
    let before = env.counts();
    for (input, path, reason) in [
        (("USD", "CLP", "2026-12-05", "0"), "rate", "invalidRate"),
        (
            ("USD", "CLP", "2026-12-05", "-950,12"),
            "rate",
            "invalidRate",
        ),
        (
            ("USD", "CLP", "2026-12-05", "950.12.1"),
            "rate",
            "invalidRate",
        ),
        (("USD", "CLP", "2026-12-05", "abc"), "rate", "invalidRate"),
        (("USD", "USD", "2026-12-05", "1"), "quote", "sameCurrency"),
        (
            ("XXX", "CLP", "2026-12-05", "1"),
            "base",
            "unsupportedCurrency",
        ),
        (
            ("USD", "ARS", "2026-12-05", "1"),
            "quote",
            "unsupportedCurrency",
        ),
        (("USD", "CLP", "2026-02-30", "1"), "date", "invalidDate"),
    ] {
        let (base, quote, date, rate) = input;
        let e = env.err(
            "fx_rate_upsert",
            json!({ "input": { "base": base, "quote": quote, "date": date, "rate": rate } }),
        );
        assert_eq!(e.code, ErrorCode::Validation, "{input:?}");
        assert_eq!(
            field(&e, path),
            Some(format!("errors.field.{reason}")),
            "{input:?}: {:?}",
            e.fields
        );
    }
    assert_eq!(env.counts(), before);
}

#[test]
fn ac5_list_filters_and_orders_newest_first() {
    let mut env = Env::new("ac5");
    env.upsert("USD", "CLP", "2026-12-01", "940");
    env.upsert("USD", "CLP", "2026-12-03", "945");
    env.upsert("EUR", "CLP", "2026-12-02", "1.010,5");
    env.upsert("USD", "CLP", "2026-12-05", "950");
    let dates = |rows: Vec<Value>| -> Vec<(String, String)> {
        rows.iter()
            .map(|r| {
                (
                    r["base"].as_str().unwrap().to_owned(),
                    r["date"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let pairs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    };
    assert_eq!(
        dates(env.list(json!({}))),
        pairs(&[
            ("USD", "2026-12-05"),
            ("USD", "2026-12-03"),
            ("EUR", "2026-12-02"),
            ("USD", "2026-12-01"),
        ])
    );
    assert_eq!(
        dates(env.list(
            json!({ "base": "USD", "quote": "CLP", "from": "2026-12-02", "to": "2026-12-03" })
        )),
        pairs(&[("USD", "2026-12-03")])
    );
    assert_eq!(
        dates(env.list(json!({ "base": "EUR" }))),
        pairs(&[("EUR", "2026-12-02")])
    );
    let e = env.err("fx_rate_list", json!({ "query": { "from": "2026-13-01" } }));
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(field(&e, "from"), Some("errors.field.invalidDate".into()));
}

#[test]
fn ac6_delete_tombstones_and_unknown_is_not_found() {
    let mut env = Env::new("ac6");
    let r = env.upsert("USD", "CLP", "2026-12-05", "950,12");
    let id = r["id"].as_str().unwrap().to_owned();
    env.ok("fx_rate_delete", json!({ "id": id }));
    assert!(env.list(json!({})).is_empty());
    assert_eq!(
        env.int(&format!("SELECT deleted FROM fx_rate WHERE id = '{id}'")),
        1
    );
    assert_eq!(
        env.int(&format!(
            "SELECT count(*) FROM change_log WHERE entity = 'fx_rate' AND entity_id = '{id}'"
        )),
        2
    );
    let e = env.err("fx_rate_delete", json!({ "id": id }));
    assert_eq!(e.code, ErrorCode::NotFound);
    let e = env.err(
        "fx_rate_delete",
        json!({ "id": "0190a0b0-0000-7000-8000-000000000000" }),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    let e = env.err("fx_rate_delete", json!({ "id": "x" }));
    assert_eq!(e.code, ErrorCode::Validation);
    // A deleted date can be upserted again.
    env.upsert("USD", "CLP", "2026-12-05", "951");
    assert_eq!(env.list(json!({})).len(), 1);
}

// ───────────────────────────── REQ-46: CSV import ─────────────────────────────

#[test]
fn ac7_thirty_rows_are_added() {
    let mut env = Env::new("ac7");
    let path = env.file(
        "dolar.csv",
        csv(30, |i| format!("9{:02},{:02}", i, i)).as_bytes(),
    );
    let r = env.import(&path, false).unwrap();
    assert_eq!(r, json!({ "added": 30, "replaced": 0, "unchanged": 0 }));
    assert_eq!(
        env.int("SELECT count(*) FROM fx_rate WHERE deleted = 0 AND source = 'import'"),
        30
    );
    let rows = env.list(json!({ "base": "USD", "quote": "CLP" }));
    assert_eq!(rows.len(), 30);
    assert_eq!(rows[29]["date"], "2026-01-01");
    assert_eq!(rows[29]["rate"], "900,00");
    assert_eq!(rows[29]["source"], "import");
    assert_eq!(rows[0]["date"], "2026-02-02");
}

#[test]
fn ac8_second_import_unchanged_and_overwrite_rules() {
    let mut env = Env::new("ac8");
    let path = env.file("dolar.csv", csv(30, |i| format!("9{i:02},5")).as_bytes());
    env.import(&path, false).unwrap();
    let log = env.int("SELECT count(*) FROM change_log");
    assert_eq!(
        env.import(&path, false).unwrap(),
        json!({ "added": 0, "replaced": 0, "unchanged": 30 })
    );
    // An equal value with overwrite is not rewritten (`9xx,50` equals `9xx,5`).
    let same = env.file("same.csv", csv(30, |i| format!("9{i:02},50")).as_bytes());
    assert_eq!(
        env.import(&same, true).unwrap(),
        json!({ "added": 0, "replaced": 0, "unchanged": 30 })
    );
    assert_eq!(env.int("SELECT count(*) FROM change_log"), log);
    // Differing values: kept without overwrite, replaced with it; new dates are added.
    let other = env.file("other.csv", csv(31, |i| format!("8{i:02}")).as_bytes());
    assert_eq!(
        env.import(&other, false).unwrap(),
        json!({ "added": 1, "replaced": 0, "unchanged": 30 })
    );
    assert_eq!(
        env.texts("SELECT rate FROM fx_rate WHERE rate_date = '2026-01-01' AND deleted = 0"),
        vec!["900.5".to_owned()]
    );
    assert_eq!(
        env.import(&other, true).unwrap(),
        json!({ "added": 0, "replaced": 30, "unchanged": 1 })
    );
    assert_eq!(
        env.texts("SELECT rate FROM fx_rate WHERE rate_date = '2026-01-01' AND deleted = 0"),
        vec!["800".to_owned()]
    );
    assert_eq!(
        env.int("SELECT count(*) FROM fx_rate WHERE deleted = 0"),
        31
    );
}

#[test]
fn ac9_bad_row_seven_names_its_line_and_writes_nothing() {
    let mut env = Env::new("ac9");
    env.upsert("USD", "CLP", "2026-01-01", "1");
    // The wire shape agreed with U3 (DEC-114 round, M1/DEC-6): fields {file, line}.
    let cases: [(&str, &str); 6] = [
        ("01-01-2026;abc", "value"),
        ("01-01-2026;-950,12", "nonPositive"),
        ("01-01-2026;0", "nonPositive"),
        ("31-02-2026;950", "date"),
        ("01-01-2026;950;x", "columns"),
        ("2026-01-01;950", "duplicateDate"),
    ];
    for (bad, reason) in cases {
        // Header on line 1, five good rows on lines 2–6, the bad row on line 7.
        let mut text = csv(5, |i| format!("95{i}"));
        text.push_str(bad);
        text.push('\n');
        let path = env.file("bad.csv", text.as_bytes());
        let before = env.counts();
        let e = env.import(&path, true).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{bad}");
        assert_eq!(field(&e, "line"), Some("7".into()), "{bad}: {:?}", e.fields);
        assert_eq!(field(&e, "file"), Some(reason.to_owned()), "{bad}");
        assert_eq!(e.fields.as_ref().map(|f| f.len()), Some(2), "{bad}");
        assert_eq!(env.counts(), before, "{bad}");
    }
}

#[test]
fn ac10_file_over_one_mib_is_refused_before_reading() {
    let mut env = Env::new("ac10");
    let mut big = csv(1, |_| "950".into()).into_bytes();
    big.resize(1_048_577, b' ');
    let path = env.file("big.csv", &big);
    let before = env.counts();
    let e = env.import(&path, false).unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(field(&e, "file"), Some("tooLarge".into()));
    assert_eq!(field(&e, "line"), None);
    assert_eq!(env.counts(), before);
    // Exactly 1 MiB is accepted (trailing spaces trim to a blank line).
    big.truncate(1_048_576);
    let path = env.file("edge.csv", &big);
    assert_eq!(
        env.import(&path, false).unwrap(),
        json!({ "added": 1, "replaced": 0, "unchanged": 0 })
    );
}

#[test]
fn ac10_more_than_ten_thousand_rows_is_file_level() {
    let mut env = Env::new("ac10rows");
    let mut text = String::from("fecha;valor\n");
    let mut day = mrk_day(2000, 1, 1);
    for _ in 0..10_001 {
        text.push_str(&format!("{};950\n", day.0));
        day = day.next();
    }
    let path = env.file("rows.csv", text.as_bytes());
    let before = env.counts();
    let e = env.import(&path, false).unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(field(&e, "file"), Some("tooManyRows".into()));
    assert_eq!(field(&e, "line"), None);
    assert_eq!(env.counts(), before);
}

/// A civil date for synthetic files, stepping one day at a time.
struct Day(String, u32, u32, u32);

fn mrk_day(y: u32, m: u32, d: u32) -> Day {
    Day(format!("{y:04}-{m:02}-{d:02}"), y, m, d)
}

impl Day {
    fn next(&self) -> Day {
        let (y, m, d) = (self.1, self.2, self.3);
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let len = match m {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        match (d < len, m < 12) {
            (true, _) => mrk_day(y, m, d + 1),
            (false, true) => mrk_day(y, m + 1, 1),
            (false, false) => mrk_day(y + 1, 1, 1),
        }
    }
}

#[test]
fn ac11_non_utf8_is_refused_naming_the_encoding() {
    let mut env = Env::new("ac11");
    // Windows-1252 "fecha;valor (dólar)": 0xF3 is not UTF-8.
    let mut bytes = b"fecha;valor (d\xf3lar)\n".to_vec();
    bytes.extend_from_slice(b"01-01-2026;950,12\n");
    let path = env.file("latin1.csv", &bytes);
    let before = env.counts();
    let e = env.import(&path, false).unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(field(&e, "file"), Some("encoding".into()));
    assert_eq!(field(&e, "line"), None);
    assert!(e.message.contains("not UTF-8"), "{}", e.message);
    assert_eq!(env.counts(), before);
}

#[test]
fn ac12_unreadable_path_and_bad_pair() {
    let mut env = Env::new("ac12");
    let missing = env.dir.join("missing.csv").to_string_lossy().into_owned();
    let dir = env.dir.to_string_lossy().into_owned();
    for path in [missing.as_str(), dir.as_str(), ""] {
        let e = env.import(path, false).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{path}");
        assert_eq!(field(&e, "file"), Some("unreadable".into()), "{path}");
    }
    // The pair is checked before the file is opened.
    let e = env.err(
        "fx_rate_import_csv",
        json!({ "input": { "path": missing, "base": "CLP", "quote": "CLP", "overwrite": false } }),
    );
    assert_eq!(field(&e, "quote"), Some("errors.field.sameCurrency".into()));
    let e = env.err(
        "fx_rate_import_csv",
        json!({ "input": { "path": missing, "base": "BTC", "quote": "CLP", "overwrite": false } }),
    );
    assert_eq!(
        field(&e, "base"),
        Some("errors.field.unsupportedCurrency".into())
    );
}

#[test]
fn ac13_import_is_one_transaction() {
    let mut env = Env::new("ac13");
    let path = env.file("ok.csv", csv(30, |i| format!("9{i:02}")).as_bytes());
    let log = env.int("SELECT count(*) FROM change_log");
    env.import(&path, false).unwrap();
    // One created row per rate, nothing else.
    assert_eq!(env.int("SELECT count(*) FROM change_log"), log + 30);
    assert!(Path::new(&path).exists());
}

// ───────────────────────────── REQ-47: FX exchange ─────────────────────────────

struct Fx {
    env: Env,
    checking: String,
    card_usd: String,
}

fn fx_env(name: &str) -> Fx {
    let mut env = Env::new(name);
    let checking = env.account("Cuenta corriente", "checking", "CLP");
    let card_usd = env.account("Visa USD", "credit_card", "USD");
    Fx {
        env,
        checking,
        card_usd,
    }
}

fn exchange(from: &str, from_amount: Value, to: &str, to_amount: Value) -> Value {
    json!({ "input": {
        "type": "fx_exchange", "fromAccountId": from, "fromAmount": from_amount,
        "toAccountId": to, "toAmount": to_amount, "date": "2026-12-05",
        "description": "Pago Visa internacional"
    } })
}

fn pay_card(fx: &mut Fx) -> Value {
    let args = exchange(
        &fx.checking,
        money("23.750", "CLP"),
        &fx.card_usd,
        money("25,00", "USD"),
    );
    fx.env.ok("tx_create", args)
}

#[test]
fn ac14_fx_exchange_is_one_four_leg_entry() {
    let mut fx = fx_env("ac14");
    let tx = pay_card(&mut fx);
    let id = tx["id"].as_str().unwrap().to_owned();
    assert_eq!(tx["kind"], "transfer");
    assert_eq!(tx["accountId"], fx.checking.as_str());
    assert_eq!(tx["toAccountId"], fx.card_usd.as_str());
    assert_eq!(tx["categoryId"], Value::Null);
    assert_eq!(tx["amount"]["minor"], "23750");
    assert_eq!(tx["amount"]["currency"], "CLP");
    assert_eq!(tx["toAmount"]["minor"], "2500");
    assert_eq!(tx["toAmount"]["currency"], "USD");
    assert_eq!(fx.env.ok("tx_get", json!({ "id": id })), tx);
    assert_eq!(
        fx.env
            .texts(&format!("SELECT kind FROM journal_entry WHERE id = '{id}'")),
        vec!["fx_exchange".to_owned()]
    );
    let legs = fx.env.texts(&format!(
        "SELECT leg || ':' || coalesce(account_id, '-') || ':' || amount_minor || ':' \
         || currency_code || ':' || coalesce(status, '-') \
         FROM posting WHERE entry_id = '{id}' ORDER BY currency_code, amount_minor"
    ));
    assert_eq!(
        legs,
        vec![
            format!("account:{}:-23750:CLP:cleared", fx.checking),
            "fx:-:23750:CLP:-".to_owned(),
            "fx:-:-2500:USD:-".to_owned(),
            format!("account:{}:2500:USD:cleared", fx.card_usd),
        ]
    );
    assert_eq!(fx.env.balance(&fx.checking), "-23750");
    assert_eq!(fx.env.balance(&fx.card_usd), "2500");
}

#[test]
fn ac15_listed_as_a_transfer_from_either_account() {
    let mut fx = fx_env("ac15");
    let tx = pay_card(&mut fx);
    let all = fx
        .env
        .ok("tx_list", json!({ "query": { "view": "combined" } }));
    let row = &all["items"][0];
    assert_eq!(row["id"], tx["id"]);
    assert_eq!(row["kind"], "transfer");
    assert_eq!(row["accountId"], fx.checking.as_str());
    assert_eq!(row["counterAccountId"], fx.card_usd.as_str());
    assert_eq!(row["amount"]["minor"], "-23750");
    // Both amounts, unsigned, whichever account the row is seen from (Q-ui-cards-dialog-2).
    let both = json!({
        "out": { "minor": "23750", "currency": "CLP", "display": "$23.750" },
        "in": { "minor": "2500", "currency": "USD", "display": "US$25,00" }
    });
    assert_eq!(row["fxAmounts"], both);
    let seen = fx.env.ok(
        "tx_list",
        json!({ "query": { "view": "combined", "accountId": fx.card_usd } }),
    );
    let row = &seen["items"][0];
    assert_eq!(row["accountId"], fx.card_usd.as_str());
    assert_eq!(row["counterAccountId"], fx.checking.as_str());
    assert_eq!(row["amount"]["minor"], "2500");
    assert_eq!(row["amount"]["currency"], "USD");
    assert_eq!(row["fxAmounts"], both);
    // Every other row carries null.
    let food = seed_id("expense.food.supermarket");
    fx.env.ok(
        "tx_create",
        json!({ "input": { "type": "expense", "accountId": fx.checking, "categoryId": food,
            "amount": money("5.000", "CLP"), "date": "2026-12-06" } }),
    );
    let all = fx
        .env
        .ok("tx_list", json!({ "query": { "view": "combined" } }));
    assert_eq!(all["items"][0]["fxAmounts"], Value::Null);
    assert_eq!(all["items"][1]["fxAmounts"], both);
}

#[test]
fn ac16_not_in_spending() {
    let mut fx = fx_env("ac16");
    pay_card(&mut fx);
    let s = fx.env.ok(
        "report_spending",
        json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "combined" } }),
    );
    assert!(
        s["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["amount"]["minor"] == "0"),
        "{}",
        s["rows"]
    );
    assert_eq!(s["total"]["minor"], "0");
    assert_eq!(s["excluded"], json!([]));
    let cf = fx.env.ok(
        "report_cash_flow",
        json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "combined" } }),
    );
    assert_eq!(cf["months"][0]["income"]["minor"], "0");
    assert_eq!(cf["months"][0]["expense"]["minor"], "0");
    assert_eq!(cf["excluded"], json!([]));
}

#[test]
fn ac17_invalid_exchanges_write_nothing() {
    let mut fx = fx_env("ac17");
    let savings = fx.env.account("Ahorro", "savings", "CLP");
    let archived = fx.env.account("Vieja USD", "savings", "USD");
    fx.env.ok("account_archive", json!({ "id": archived }));
    let (c, u) = (fx.checking.clone(), fx.card_usd.clone());
    let unknown = "0190a0b0-0000-7000-8000-000000000000";
    let before = fx.env.counts();
    let cases = [
        (
            exchange(&c, money("1.000", "CLP"), &savings, money("1.000", "CLP")),
            ErrorCode::Validation,
            "toAmount",
            "sameCurrency",
        ),
        (
            exchange(&c, money("0", "CLP"), &u, money("1", "USD")),
            ErrorCode::Validation,
            "fromAmount",
            "invalidAmount",
        ),
        (
            exchange(&c, money("1.000", "CLP"), &u, money("-1", "USD")),
            ErrorCode::Validation,
            "toAmount",
            "invalidAmount",
        ),
        (
            exchange(&c, money("1.000", "CLP"), &u, money("1,005", "USD")),
            ErrorCode::Validation,
            "toAmount",
            "invalidAmount",
        ),
        (
            exchange(unknown, money("1.000", "CLP"), &u, money("1", "USD")),
            ErrorCode::NotFound,
            "fromAccountId",
            "notFound",
        ),
        (
            exchange(&c, money("1", "USD"), &u, money("1.000", "CLP")),
            ErrorCode::CurrencyMismatch,
            "fromAmount",
            "currencyMismatch",
        ),
        (
            exchange(&c, money("1.000", "CLP"), &savings, money("1", "USD")),
            ErrorCode::CurrencyMismatch,
            "toAmount",
            "currencyMismatch",
        ),
        (
            exchange(&c, money("1.000", "CLP"), &archived, money("1", "USD")),
            ErrorCode::Validation,
            "toAccountId",
            "archived",
        ),
    ];
    for (args, code, path, reason) in cases {
        let e = fx.env.err("tx_create", args.clone());
        assert_eq!(e.code, code, "{args}: {e}");
        assert_eq!(
            field(&e, path),
            Some(format!("errors.field.{reason}")),
            "{args}: {:?}",
            e.fields
        );
    }
    assert_eq!(fx.env.counts(), before);
}

#[test]
fn ac18_read_only_but_deletable_and_restorable() {
    let mut fx = fx_env("ac18");
    let tx = pay_card(&mut fx);
    let id = tx["id"].as_str().unwrap().to_owned();
    let food = seed_id("expense.food.supermarket");
    let before = fx.env.counts();
    let edit = json!({ "type": "expense", "accountId": fx.checking, "categoryId": food,
        "amount": money("5.000", "CLP"), "date": "2026-12-05" });
    let e = fx.env.err("tx_update", json!({ "id": id, "input": edit }));
    assert_eq!(e.code, ErrorCode::Validation);
    let again = exchange(
        &fx.checking,
        money("24.000", "CLP"),
        &fx.card_usd,
        money("25", "USD"),
    );
    let e = fx
        .env
        .err("tx_update", json!({ "id": id, "input": again["input"] }));
    assert_eq!(e.code, ErrorCode::Validation);
    // An FX exchange input cannot replace an ordinary entry either.
    let plain = fx.env.ok("tx_create", json!({ "input": edit }));
    let before_plain = fx.env.counts();
    let e = fx.env.err(
        "tx_update",
        json!({ "id": plain["id"], "input": again["input"] }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(fx.env.counts(), before_plain);
    assert_eq!(before[0], before_plain[0]);

    fx.env.ok("tx_delete", json!({ "id": id }));
    assert_eq!(fx.env.balance(&fx.card_usd), "0");
    assert_eq!(fx.env.ok("tx_get", json!({ "id": id }))["deleted"], true);
    fx.env.ok("tx_restore", json!({ "id": id }));
    assert_eq!(fx.env.balance(&fx.card_usd), "2500");
    assert_eq!(fx.env.ok("tx_get", json!({ "id": id })), tx);
    // Restore re-validates: an account archived since refuses it.
    fx.env.ok("tx_delete", json!({ "id": id }));
    fx.env.ok("account_archive", json!({ "id": fx.card_usd }));
    let e = fx.env.err("tx_restore", json!({ "id": id }));
    assert_eq!(e.code, ErrorCode::Validation);
}

/// REQ-47 step 2 (DEC-114): an exchange into a USD saving account counts as saved, in CLP,
/// by its CLP side; nothing is excluded.
#[test]
fn ac16b_into_usd_savings_counts_as_saved_in_clp() {
    let mut fx = fx_env("ac16b");
    let usd_savings = fx.env.account("Ahorro USD", "savings", "USD");
    let args = exchange(
        &fx.checking,
        money("950.000", "CLP"),
        &usd_savings,
        money("1.000", "USD"),
    );
    fx.env.ok("tx_create", args);
    let cf = fx.env.ok(
        "report_cash_flow",
        json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "combined" } }),
    );
    assert_eq!(cf["months"][0]["saved"]["minor"], "950000");
    assert_eq!(cf["months"][0]["saved"]["currency"], "CLP");
    assert_eq!(cf["excluded"], json!([]));
    let m = fx.env.ok(
        "budget_matrix",
        json!({ "query": { "year": 2026, "view": "combined" } }),
    );
    assert_eq!(
        m["summary"]["saved"]["months"][11]["actual"]["minor"],
        "950000"
    );
    assert_eq!(m["excluded"], json!([]));
}

// ─────────────── Remediation round 1 (tyr-verdict iteration 1 slices) ───────────────

/// F4: a rejected file's message names the reason and the line, never text from the file.
#[test]
fn f4_a_rejected_rate_file_never_echoes_its_text() {
    let mut env = Env::new("f4");
    for (name, text) in [
        ("date.csv", "SECRET_TOKEN_9;950\n"),
        ("value.csv", "01-12-2026;SECRET_TOKEN_9\n"),
        ("nonpositive.csv", "01-12-2026;-9\n"),
        ("columns.csv", "01-12-2026;950;SECRET_TOKEN_9\n"),
        ("duplicate.csv", "01-12-2026;950\n2026-12-01;951\n"),
    ] {
        let path = env.file(name, text.as_bytes());
        let e = env.import(&path, false).unwrap_err();
        assert!(
            !e.message.contains("SECRET_TOKEN_9"),
            "{name}: {}",
            e.message
        );
        assert!(!e.message.contains("-9"), "{name}: {}", e.message);
        assert!(!e.message.contains("2026"), "{name}: {}", e.message);
        let line = field(&e, "line").unwrap();
        assert!(
            e.message.starts_with(&format!("line {line}: ")),
            "{name}: {}",
            e.message
        );
    }
}

const NOT_EDITABLE: &str = "an FX exchange cannot be edited: delete it and enter it again";

fn expense_edit(fx: &Fx) -> Value {
    json!({ "type": "expense", "accountId": fx.checking,
        "categoryId": seed_id("expense.food.supermarket"),
        "amount": money("5.000", "CLP"), "date": "2026-12-05" })
}

/// F6 (DEC-109): editing a saved FX exchange is refused as such, whatever the edit.
#[test]
fn f6_an_fx_exchange_answers_the_not_editable_refusal() {
    let mut fx = fx_env("f6");
    let id = pay_card(&mut fx)["id"].clone();
    let e = fx
        .env
        .err("tx_update", json!({ "id": id, "input": expense_edit(&fx) }));
    assert_eq!(
        (e.code, e.message.as_str()),
        (ErrorCode::Validation, NOT_EDITABLE)
    );
}

/// Marks the entry's legs on `account` reconciled against a statement (as tests/transactions.rs).
fn reconcile(env: &Env, entry: &str, account: &str) {
    env.raw()
        .connection()
        .execute_batch(&format!(
            "INSERT INTO reconciliation (id, account_id, statement_date, \
                 statement_balance_minor, status, hlc, hlc_device) \
             VALUES ('rec-{entry}', '{account}', '2026-11-30', 0, 'open', 0, ''); \
             UPDATE posting SET status = 'reconciled', reconciliation_id = 'rec-{entry}' \
             WHERE entry_id = '{entry}' AND leg = 'account' AND account_id = '{account}';"
        ))
        .unwrap();
}

/// F5: tx_update keeps its order of refusals for an FX exchange: a reconciled one answers
/// CONFLICT (X-6 F1), an unknown id NOT_FOUND, and only then DEC-109's VALIDATION.
#[test]
fn f5_fx_update_refusals_keep_the_lock_and_not_found_first() {
    let mut fx = fx_env("f5");
    let again = exchange(
        &fx.checking,
        money("24.000", "CLP"),
        &fx.card_usd,
        money("25", "USD"),
    );
    let unknown = "01890000-0000-7000-8000-000000000000";
    let e = fx.env.err(
        "tx_update",
        json!({ "id": unknown, "input": again["input"] }),
    );
    assert_eq!(e.code, ErrorCode::NotFound);

    let id = pay_card(&mut fx)["id"].as_str().unwrap().to_owned();
    let e = fx
        .env
        .err("tx_update", json!({ "id": id, "input": again["input"] }));
    assert_eq!(
        (e.code, e.message.as_str()),
        (ErrorCode::Validation, NOT_EDITABLE)
    );
    reconcile(&fx.env, &id, &fx.checking);
    for input in [expense_edit(&fx), again["input"].clone()] {
        let e = fx.env.err("tx_update", json!({ "id": id, "input": input }));
        assert_eq!(e.code, ErrorCode::Conflict, "{input}");
    }
}

/// F7: a refused edit of an FX exchange writes nothing: no entry, posting or change log row.
#[test]
fn f7_a_refused_fx_update_writes_nothing() {
    let mut fx = fx_env("f7");
    let id = pay_card(&mut fx)["id"].clone();
    let again = exchange(
        &fx.checking,
        money("24.000", "CLP"),
        &fx.card_usd,
        money("25", "USD"),
    );
    let before = fx.env.counts();
    for input in [expense_edit(&fx), again["input"].clone()] {
        fx.env.err("tx_update", json!({ "id": id, "input": input }));
        assert_eq!(fx.env.counts(), before);
    }
}

/// F8: a restore refused by re-validation (an account archived since) leaves the exchange
/// deleted, the balances and the change log as they were.
#[test]
fn f8_a_refused_fx_restore_leaves_it_deleted() {
    let mut fx = fx_env("f8");
    let id = pay_card(&mut fx)["id"].clone();
    fx.env.ok("tx_delete", json!({ "id": id }));
    fx.env.ok("account_archive", json!({ "id": fx.card_usd }));
    let before = fx.env.counts();
    let e = fx.env.err("tx_restore", json!({ "id": id }));
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(fx.env.counts(), before);
    assert_eq!(fx.env.ok("tx_get", json!({ "id": id }))["deleted"], true);
    assert_eq!(fx.env.balance(&fx.checking), "0");
}

/// F9: an exchange from an account to itself is refused as a transfer to itself is.
#[test]
fn f9_an_exchange_into_the_same_account_is_refused() {
    let mut fx = fx_env("f9");
    let before = fx.env.counts();
    let c = fx.checking.clone();
    let e = fx.env.err(
        "tx_create",
        exchange(&c, money("1.000", "CLP"), &c, money("1,00", "USD")),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        field(&e, "toAccountId"),
        Some("errors.field.sameAccount".into())
    );
    assert_eq!(fx.env.counts(), before);
}

/// F10: a refused account is named on its own side: an unknown `to`, an archived `from`.
#[test]
fn f10_unknown_to_and_archived_from_are_named_on_their_side() {
    let mut fx = fx_env("f10");
    let unknown = "01890000-0000-7000-8000-000000000000";
    let (checking, card) = (fx.checking.clone(), fx.card_usd.clone());
    let e = fx.env.err(
        "tx_create",
        exchange(&checking, money("1.000", "CLP"), unknown, money("1", "USD")),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(
        field(&e, "toAccountId"),
        Some("errors.field.notFound".into())
    );
    assert_eq!(field(&e, "fromAccountId"), None);
    fx.env.ok("account_archive", json!({ "id": checking }));
    let before = fx.env.counts();
    let e = fx.env.err(
        "tx_create",
        exchange(&checking, money("1.000", "CLP"), &card, money("1", "USD")),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        field(&e, "fromAccountId"),
        Some("errors.field.archived".into())
    );
    assert_eq!(field(&e, "toAccountId"), None);
    assert_eq!(fx.env.counts(), before);
}

/// F11: the quote filter leaves other quotes out, `from` is inclusive, and rates of one date
/// are ordered by base, then quote.
#[test]
fn f11_quote_filter_inclusive_from_and_same_date_order() {
    let mut env = Env::new("f11");
    env.upsert("USD", "EUR", "2026-12-03", "0,92");
    env.upsert("USD", "CLP", "2026-12-03", "950");
    env.upsert("EUR", "CLP", "2026-12-03", "1.010,5");
    env.upsert("CLF", "CLP", "2026-12-01", "38.123,4567");
    let keys = |rows: Vec<Value>| -> Vec<String> {
        rows.iter()
            .map(|r| {
                format!(
                    "{}/{} {}",
                    r["base"].as_str().unwrap(),
                    r["quote"].as_str().unwrap(),
                    r["date"].as_str().unwrap()
                )
            })
            .collect()
    };
    assert_eq!(
        keys(env.list(json!({ "quote": "EUR" }))),
        ["USD/EUR 2026-12-03"]
    );
    assert_eq!(
        keys(env.list(json!({ "from": "2026-12-03" }))),
        [
            "EUR/CLP 2026-12-03",
            "USD/CLP 2026-12-03",
            "USD/EUR 2026-12-03"
        ]
    );
    assert_eq!(
        keys(env.list(json!({ "to": "2026-12-01" }))),
        ["CLF/CLP 2026-12-01"]
    );
}

/// F22: saving a rate unchanged writes nothing and keeps its source, an imported one too.
#[test]
fn f22_an_unchanged_imported_rate_saved_again_keeps_its_source() {
    let mut env = Env::new("f22");
    let path = env.file("rates.csv", b"fecha;valor\n01-12-2026;950,10\n");
    env.import(&path, false).unwrap();
    let listed = env.list(json!({}))[0].clone();
    let before = env.counts();
    let saved = env.upsert("USD", "CLP", "2026-12-01", listed["rate"].as_str().unwrap());
    assert_eq!(saved, listed);
    assert_eq!(saved["source"], "import");
    assert_eq!(env.counts(), before);
}

/// F28: an exchange that would overflow a balance names the FX input's amount fields.
#[test]
fn f28_a_balance_overflow_names_the_exchange_amounts() {
    let mut fx = fx_env("f28");
    let (c, u) = (fx.checking.clone(), fx.card_usd.clone());
    let more = exchange(&c, money("23.750", "CLP"), &u, money("25,00", "USD"));
    fx.env.ok("tx_create", more.clone());
    // No command writes one this large since DEC-771.
    let largest = format!(
        "UPDATE posting SET amount_minor = sign(amount_minor) * {}",
        i64::MAX
    );
    fx.env.raw().connection().execute_batch(&largest).unwrap();
    let before = fx.env.counts();
    let e = fx.env.err("tx_create", more);
    assert_eq!(e.code, ErrorCode::Validation);
    let out_of_range = Some("errors.field.outOfRange".to_owned());
    assert_eq!(field(&e, "fromAmount"), out_of_range);
    assert_eq!(field(&e, "toAmount"), out_of_range);
    assert_eq!(field(&e, "amount"), None);
    assert_eq!(fx.env.counts(), before);
}
