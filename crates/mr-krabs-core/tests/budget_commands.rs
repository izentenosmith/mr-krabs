//! Acceptance tests for slice B1 (budget commands): REQ-20 (`budget_set`) and REQ-21
//! (`budget_copy_month`), DEC-30 Q9. Every command goes through `commands::dispatch`; the app
//! is opened on a temp file so what was persisted (lines, change log) can be read back
//! through a second connection.

use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use serde_json::{Value, json};

/// A live budget line as stored: `(period, category_id, scope, member_id, amount_minor)`.
type Line = (String, String, String, Option<String>, i64);

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
    me: String,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-b1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let mut app = App::open(&path).unwrap();
        dispatch(
            &mut app,
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        )
        .unwrap();
        let boot = dispatch(&mut app, "app_bootstrap", json!({})).unwrap();
        let me = boot["me"]["id"].as_str().unwrap().to_owned();
        Self { dir, path, app, me }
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

    fn set(&mut self, period: &str, category: &str, scope: &str, amount: &str) -> Value {
        self.ok("budget_set", set_args(period, category, scope, amount))
    }
    fn set_err(&mut self, period: &str, category: &str, scope: &str, amount: &str) -> ApiError {
        self.err("budget_set", set_args(period, category, scope, amount))
    }
    fn copy(&mut self, from: &str, to: &str) -> Value {
        self.ok(
            "budget_copy_month",
            json!({ "input": { "from": from, "to": to } }),
        )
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

    /// Live budget lines, sorted.
    fn lines(&self) -> Vec<Line> {
        let raw = self.raw();
        let mut st = raw
            .connection()
            .prepare(
                "SELECT period, category_id, scope, member_id, amount_minor FROM budget_line
                 WHERE deleted = 0 ORDER BY period, category_id, scope, member_id",
            )
            .unwrap();
        st.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    /// `(entity, entity_id, op)` of every budget-line change, in log order.
    fn budget_log(&self) -> Vec<(String, String, String)> {
        let raw = self.raw();
        let mut st = raw
            .connection()
            .prepare(
                "SELECT entity, entity_id, op FROM change_log WHERE entity = 'budget_line'
                 ORDER BY seq",
            )
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Everything a budget command could write, to prove a refused one wrote nothing.
    fn state(&self) -> (i64, i64, i64) {
        (
            self.int("SELECT count(*) FROM budget_line"),
            self.int("SELECT count(*) FROM change_log"),
            self.int("SELECT count(*) FROM field_clock"),
        )
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn set_args(period: &str, category: &str, scope: &str, amount: &str) -> Value {
    json!({ "input": {
        "period": period, "categoryId": category, "scope": scope, "amount": amount
    } })
}

fn food() -> String {
    seed_id("expense.variable.household")
}
fn gas() -> String {
    seed_id("expense.fixed.gas")
}
fn salary() -> String {
    seed_id("income.salary")
}

fn field(e: &ApiError, name: &str) -> Option<String> {
    e.fields.as_ref().and_then(|f| f.get(name).cloned())
}

#[test]
fn req20_set_twice_keeps_one_live_line_with_the_last_amount() {
    let mut env = Env::new("set-twice");
    let first = env.set("2026-11", &food(), "household", "150.000");
    assert_eq!(first["period"], "2026-11");
    assert_eq!(first["categoryId"], food());
    assert_eq!(first["scope"], "household");
    assert_eq!(first["memberId"], Value::Null);
    assert_eq!(first["amount"]["minor"], "150000");
    assert_eq!(first["amount"]["currency"], "CLP");

    let second = env.set("2026-11", &food(), "household", "$ 180.000");
    assert_eq!(
        second["id"], first["id"],
        "the same line is updated in place"
    );
    assert_eq!(second["amount"]["minor"], "180000");
    assert_eq!(
        env.lines(),
        vec![("2026-11".into(), food(), "household".into(), None, 180_000)]
    );
    let id = first["id"].as_str().unwrap().to_owned();
    assert_eq!(
        env.budget_log(),
        vec![
            ("budget_line".into(), id.clone(), "upsert".into()),
            ("budget_line".into(), id, "upsert".into()),
        ]
    );

    // The same amount again, however typed, changes nothing and logs nothing.
    let log_before = env.state().1;
    let again = env.set("2026-11", &food(), "household", "180000");
    assert_eq!(again["amount"]["minor"], "180000");
    assert_eq!(env.state().1, log_before);
}

#[test]
fn req20_personal_lines_are_mine_and_separate_from_household_ones() {
    let mut env = Env::new("personal");
    let me = env.me.clone();
    env.set("2026-11", &food(), "household", "100.000");
    let mine = env.set("2026-11", &food(), "personal", "20.000");
    assert_eq!(mine["scope"], "personal");
    assert_eq!(mine["memberId"], me.as_str());
    // Income categories and any depth are budgetable too.
    env.set("2026-11", &salary(), "household", "2.000.000");
    env.set("2026-11", &seed_id("expense.fixed"), "household", "50.000");
    assert_eq!(env.lines().len(), 4);
    assert!(env.lines().contains(&(
        "2026-11".into(),
        food(),
        "personal".into(),
        Some(me),
        20_000
    )));
}

#[test]
fn req20_zero_or_empty_deletes_the_live_line() {
    let mut env = Env::new("delete");
    let line = env.set("2026-11", &food(), "household", "150.000");
    let id = line["id"].as_str().unwrap().to_owned();
    assert_eq!(env.set("2026-11", &food(), "household", "0"), Value::Null);
    assert!(env.lines().is_empty());
    assert_eq!(
        env.int(&format!(
            "SELECT deleted FROM budget_line WHERE id = '{id}'"
        )),
        1,
        "deleted lines are tombstoned, not removed (sync)"
    );
    assert_eq!(
        env.budget_log().last().unwrap(),
        &("budget_line".into(), id, "delete".into())
    );

    // Empty text deletes too; on an empty slot it answers null and writes nothing.
    let before = env.state();
    assert_eq!(env.set("2026-11", &food(), "household", ""), Value::Null);
    assert_eq!(env.set("2026-11", &food(), "household", "  "), Value::Null);
    assert_eq!(env.state(), before);

    // A deleted slot can be set again: a new live line.
    let again = env.set("2026-11", &food(), "household", "10");
    assert_ne!(again["id"], line["id"]);
    assert_eq!(env.lines().len(), 1);
}

#[test]
fn req20_bad_amounts_are_validation_on_amount_and_write_nothing() {
    let mut env = Env::new("bad-amount");
    env.set("2026-11", &food(), "household", "1.000");
    let before = env.state();
    for (amount, reason) in [
        ("abc", "errors.field.invalidAmount"),
        ("12,5", "errors.field.invalidAmount"), // CLP has no decimals
        ("US$ 10", "errors.field.invalidAmount"), // not the base currency
        ("99.999.999.999.999.999.999", "errors.field.invalidAmount"), // overflow
        ("-5.000", "errors.field.outOfRange"),
    ] {
        let e = env.set_err("2026-11", &food(), "household", amount);
        assert_eq!(e.code, ErrorCode::Validation, "{amount}");
        assert_eq!(field(&e, "amount").as_deref(), Some(reason), "{amount}");
    }
    assert_eq!(env.state(), before);
}

#[test]
fn b1_set_checks_period_category_and_archive() {
    let mut env = Env::new("checks");
    for period in ["2026-13", "2026-1", "26-11", "2026/11", "", "0999-01"] {
        let e = env.set_err(period, &food(), "household", "1.000");
        assert_eq!(e.code, ErrorCode::Validation, "{period:?}");
        assert_eq!(
            field(&e, "period").as_deref(),
            Some("errors.field.invalid"),
            "{period:?}"
        );
    }
    let e = env.set_err("2026-11", "not-a-uuid", "household", "1.000");
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        field(&e, "categoryId").as_deref(),
        Some("errors.field.invalid")
    );

    let unknown = "0190a5f4-0000-7000-8000-000000000000";
    let e = env.set_err("2026-11", unknown, "household", "1.000");
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(
        field(&e, "categoryId").as_deref(),
        Some("errors.field.notFound")
    );

    env.exec(&format!(
        "UPDATE category SET deleted = 1 WHERE id = '{}'",
        gas()
    ));
    let e = env.set_err("2026-11", &gas(), "household", "1.000");
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(
        field(&e, "categoryId").as_deref(),
        Some("errors.field.notFound")
    );

    // Archived in effect: the category itself or any ancestor (X-19).
    env.exec(&format!(
        "UPDATE category SET is_archived = 1 WHERE id = '{}'",
        seed_id("expense.variable")
    ));
    let e = env.set_err("2026-11", &food(), "household", "1.000");
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        field(&e, "categoryId").as_deref(),
        Some("errors.field.archived")
    );

    let e = env.err(
        "budget_set",
        json!({ "input": { "period": "2026-11", "categoryId": food(), "scope": "shared", "amount": "1" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(env.state().0, 0);
}

#[test]
fn req21_copy_fills_empty_slots_only() {
    let mut env = Env::new("copy");
    env.set("2026-10", &food(), "household", "150.000");
    env.set("2026-10", &gas(), "household", "30.000");
    env.set("2026-10", &food(), "personal", "20.000");
    env.set("2026-10", &salary(), "household", "2.000.000");
    // November already has its own food plan.
    env.set("2026-11", &food(), "household", "170.000");
    // And a line elsewhere that must not be touched.
    env.set("2026-12", &gas(), "household", "1");

    assert_eq!(env.copy("2026-10", "2026-11"), json!(3));
    let me = env.me.clone();
    let nov: Vec<Line> = env
        .lines()
        .into_iter()
        .filter(|l| l.0 == "2026-11")
        .collect();
    let mut expected: Vec<Line> = vec![
        ("2026-11".into(), food(), "household".into(), None, 170_000),
        ("2026-11".into(), gas(), "household".into(), None, 30_000),
        (
            "2026-11".into(),
            food(),
            "personal".into(),
            Some(me),
            20_000,
        ),
        (
            "2026-11".into(),
            salary(),
            "household".into(),
            None,
            2_000_000,
        ),
    ];
    expected.sort();
    assert_eq!(nov, expected);
    assert_eq!(
        env.lines().len(),
        4 + 4 + 1,
        "October and December unchanged"
    );

    // Every copied line is logged (one upsert each); copying again writes nothing.
    let inserts = env
        .budget_log()
        .iter()
        .filter(|(_, _, op)| op == "upsert")
        .count();
    assert_eq!(inserts, 6 + 3);
    let before = env.state();
    assert_eq!(env.copy("2026-10", "2026-11"), json!(0));
    assert_eq!(env.state(), before);
    // An empty source month copies nothing.
    assert_eq!(env.copy("2025-01", "2026-11"), json!(0));
}

#[test]
fn b1_copy_skips_categories_archived_or_gone_and_checks_its_input() {
    let mut env = Env::new("copy-checks");
    env.set("2026-10", &food(), "household", "150.000");
    env.set("2026-10", &gas(), "household", "30.000");
    env.set("2026-10", &salary(), "household", "2.000.000");
    env.set("2026-10", &seed_id("income"), "household", "10.000");
    env.exec(&format!(
        "UPDATE category SET is_archived = 1 WHERE id = '{}'",
        seed_id("expense.fixed")
    ));
    // A deleted category's line (reachable only through sync) is not copied either.
    env.exec(&format!(
        "UPDATE category SET deleted = 1 WHERE id = '{}'",
        salary()
    ));
    assert_eq!(env.copy("2026-10", "2026-11"), json!(2));
    let nov: Vec<String> = env
        .lines()
        .into_iter()
        .filter(|l| l.0 == "2026-11")
        .map(|l| l.1)
        .collect();
    let mut expected = vec![food(), seed_id("income")];
    expected.sort();
    assert_eq!(nov, expected);

    let before = env.state();
    for (from, to, bad) in [("2026-13", "2026-11", "from"), ("2026-10", "nope", "to")] {
        let e = env.err(
            "budget_copy_month",
            json!({ "input": { "from": from, "to": to } }),
        );
        assert_eq!(e.code, ErrorCode::Validation);
        assert_eq!(field(&e, bad).as_deref(), Some("errors.field.invalid"));
    }
    // DEC-30 Q9 copies into empty slots only (Q-budget-commands-1).
    let e = env.err(
        "budget_copy_month",
        json!({ "input": { "from": "2026-10", "to": "2026-12", "overwrite": true } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        field(&e, "overwrite").as_deref(),
        Some("errors.field.notAllowed")
    );
    assert_eq!(env.state(), before);
    // `overwrite: false` is the default, spelled out.
    assert_eq!(
        env.ok(
            "budget_copy_month",
            json!({ "input": { "from": "2026-10", "to": "2026-12", "overwrite": false } }),
        ),
        json!(2)
    );
}

#[test]
fn b1_clearing_works_on_archived_and_deleted_categories_setting_does_not() {
    let mut env = Env::new("clear-archived");
    env.set("2026-11", &food(), "household", "150.000");
    env.set("2026-11", &food(), "personal", "20.000");
    env.set("2026-11", &gas(), "household", "30.000");
    env.exec(&format!(
        "UPDATE category SET is_archived = 1 WHERE id = '{}'",
        seed_id("expense.variable")
    ));
    // A positive amount is still refused on an archived category.
    let e = env.set_err("2026-11", &food(), "household", "1.000");
    assert_eq!(
        field(&e, "categoryId").as_deref(),
        Some("errors.field.archived")
    );
    // Clearing its existing lines works, with "" and with "0".
    assert_eq!(env.set("2026-11", &food(), "household", ""), Value::Null);
    assert_eq!(env.set("2026-11", &food(), "personal", "0"), Value::Null);
    // And on an empty slot it answers null and writes nothing.
    let before = env.state();
    assert_eq!(env.set("2026-12", &food(), "household", ""), Value::Null);
    assert_eq!(env.state(), before);

    // A deleted category (reachable through sync) keeps a live line: it can be cleared.
    env.exec(&format!(
        "UPDATE category SET deleted = 1 WHERE id = '{}'",
        gas()
    ));
    assert_eq!(env.set("2026-11", &gas(), "household", "0"), Value::Null);
    assert!(env.lines().is_empty());
    let e = env.set_err("2026-11", &gas(), "household", "5");
    assert_eq!(e.code, ErrorCode::NotFound);

    // An unknown category is NOT_FOUND even when clearing.
    let unknown = "0190a5f4-0000-7000-8000-000000000000";
    let e = env.set_err("2026-11", unknown, "household", "");
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[test]
fn b1_copy_copies_my_personal_lines_not_another_members() {
    let mut env = Env::new("copy-members");
    env.set("2026-10", &food(), "household", "150.000");
    env.set("2026-10", &food(), "personal", "20.000");
    // Another member's personal line, as M3/M7 sync could bring in.
    let other = "0190a5f4-0000-7000-8000-0000000000b2";
    env.exec(&format!(
        "INSERT INTO member (id, household_id, display_name, hlc, hlc_device)
           SELECT '{other}', id, 'Otra', 1, 'x' FROM household;
         INSERT INTO budget_line (id, period, category_id, scope, member_id, amount_minor,
                                  currency_code, hlc, hlc_device)
           VALUES ('0190a5f4-0000-7000-8000-0000000000b3', '2026-10', '{}', 'personal',
                   '{other}', 9000, 'CLP', 1, 'x');",
        gas()
    ));
    assert_eq!(env.copy("2026-10", "2026-11"), json!(2));
    let me = env.me.clone();
    let nov: Vec<Line> = env
        .lines()
        .into_iter()
        .filter(|l| l.0 == "2026-11")
        .collect();
    let mut expected: Vec<Line> = vec![
        ("2026-11".into(), food(), "household".into(), None, 150_000),
        (
            "2026-11".into(),
            food(),
            "personal".into(),
            Some(me),
            20_000,
        ),
    ];
    expected.sort();
    assert_eq!(nov, expected);
}

/// DEC-202 Q7: Mío copies only my personal lines and Hogar only household lines, into empty
/// slots, one change-log row per line; the other scope's lines and slots are untouched.
#[test]
fn copy_in_a_lens_copies_only_that_lens_lines() {
    let other = "0190a5f4-0000-7000-8000-0000000000b2";
    for (view, other_scope) in [("personal", "household"), ("household", "personal")] {
        let mut env = Env::new(&format!("copy-lens-{view}"));
        for scope in ["household", "personal"] {
            env.set("2026-10", &food(), scope, "150.000");
            env.set("2026-10", &gas(), scope, "30.000");
            env.set("2026-10", &salary(), scope, "2.000.000");
        }
        // This lens's food slot is filled in November; the other lens's is empty.
        env.set("2026-11", &food(), view, "170.000");
        // Another member's personal line, and a category archived since: neither is copied.
        env.exec(&format!(
            "INSERT INTO member (id, household_id, display_name, hlc, hlc_device)
               SELECT '{other}', id, 'Otra', 1, 'x' FROM household;
             INSERT INTO budget_line (id, period, category_id, scope, member_id, amount_minor,
                                      currency_code, hlc, hlc_device)
               VALUES ('0190a5f4-0000-7000-8000-0000000000b3', '2026-10', '{}', 'personal',
                       '{other}', 9000, 'CLP', 1, 'x');
             UPDATE category SET is_archived = 1 WHERE id = '{}';",
            gas(),
            salary()
        ));
        let (lines, log) = (env.lines(), env.budget_log());
        let args = json!({ "input": { "from": "2026-10", "to": "2026-11", "view": view } });

        assert_eq!(
            env.ok("budget_copy_month", args.clone()),
            json!(1),
            "{view}"
        );
        let member = (view == "personal").then(|| env.me.clone());
        let mut expected = lines;
        expected.push(("2026-11".into(), gas(), view.into(), member, 30_000));
        expected.sort();
        assert_eq!(env.lines(), expected, "{view}");

        let after = env.budget_log();
        assert_eq!(after[..log.len()], log[..], "{view}");
        let new = &after[log.len()..];
        assert_eq!(new.len(), 1, "{view}: {new:?}");
        assert_eq!(new[0].2, "upsert");
        assert_eq!(
            env.int(&format!(
                "SELECT COUNT(*) FROM budget_line WHERE id = '{}' AND period = '2026-11'",
                new[0].1
            )),
            1
        );

        // Again: nothing left to fill in this lens, nothing written.
        let before = env.state();
        assert_eq!(env.ok("budget_copy_month", args), json!(0), "{view}");
        assert_eq!(env.state(), before);
        // The other lens still has its own two empty slots.
        let args = json!({ "input": { "from": "2026-10", "to": "2026-11", "view": other_scope } });
        assert_eq!(env.ok("budget_copy_month", args), json!(2), "{view}");
    }
}

/// X-16/X-19 (F13 ruling): archive cascades through the ancestors as placed; a deleted parent
/// (reachable only through sync) is not placed, so its archive flag no longer applies.
#[test]
fn b1_a_deleted_archived_parent_no_longer_archives_its_live_child() {
    let mut env = Env::new("deleted-archived-parent");
    env.exec(&format!(
        "UPDATE category SET is_archived = 1 WHERE id = '{}'",
        seed_id("expense.fixed")
    ));
    let e = env.set_err("2026-11", &gas(), "household", "1.000");
    assert_eq!(
        field(&e, "categoryId").as_deref(),
        Some("errors.field.archived")
    );
    env.exec(&format!(
        "UPDATE category SET deleted = 1 WHERE id = '{}'",
        seed_id("expense.fixed")
    ));
    let line = env.set("2026-11", &gas(), "household", "1.000");
    assert_eq!(line["amount"]["minor"], "1000");
}
