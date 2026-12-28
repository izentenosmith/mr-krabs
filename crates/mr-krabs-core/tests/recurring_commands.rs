//! Acceptance tests for slice R1 (recurring rules): REQ-40, REQ-41, REQ-42, REQ-43
//! (DEC-102 Q6, DEC-103 Q7–Q8, DEC-108). Every test acts through `commands::dispatch` on an
//! app opened on a temp file, with "today" fixed by `App::set_today`. One test per brief
//! criterion (`artifacts/recurring.agent-brief.md`, AC1–AC8), named after its step.

use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use serde_json::{Value, json};

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
    checking: String,
    savings: String,
}

impl Env {
    fn new(name: &str, today: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-r1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let mut app = App::open(&path).unwrap();
        app.set_today(Some(today)).unwrap();
        let mut env = Self {
            dir,
            path,
            app,
            checking: String::new(),
            savings: String::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.checking = env.account("Cuenta corriente", "checking");
        env.savings = env.account("Ahorro", "savings");
        env
    }

    fn account(&mut self, name: &str, kind: &str) -> String {
        let a = self.ok(
            "account_create",
            json!({ "input": { "name": name, "kind": kind, "currency": "CLP" } }),
        );
        a["id"].as_str().unwrap().to_owned()
    }

    /// Reopens the same database file (a new launch), keeping today.
    fn reopen(&mut self, today: &str) {
        self.app = App::open(&self.path).unwrap();
        self.app.set_today(Some(today)).unwrap();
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

    /// Creates a rule from its wire input; answers the rule DTO.
    fn rule(&mut self, input: Value) -> Value {
        self.ok("recurring_upsert", json!({ "input": input }))
    }

    fn since(&mut self) -> Vec<Value> {
        self.ok("recurring_since_last_run", json!({}))
            .as_array()
            .unwrap()
            .clone()
    }

    fn expense(&mut self, category: &str, amount: &str, date: &str, description: &str) -> Value {
        let input = json!({
            "type": "expense", "accountId": self.checking, "categoryId": category,
            "amount": clp(amount), "date": date, "description": description
        });
        self.ok("tx_create", json!({ "input": input }))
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

fn rent() -> String {
    seed_id("expense.fixed.housing")
}

fn monthly(day: i64) -> Value {
    json!({ "freq": "monthly", "interval": 1, "monthDay": day })
}

fn bill(env: &Env, name: &str, recurrence: Value, start: &str, amount: Value) -> Value {
    json!({
        "name": name, "kind": "bill",
        "template": { "type": "expense", "accountId": env.checking, "categoryId": rent() },
        "recurrence": recurrence, "startDate": start, "amount": amount
    })
}

fn dates(occurrences: &[Value]) -> Vec<&str> {
    occurrences
        .iter()
        .map(|o| o["date"].as_str().unwrap())
        .collect()
}

fn field(e: &ApiError, name: &str) -> Option<String> {
    e.fields.as_ref().and_then(|f| f.get(name).cloned())
}

// ───────────────────────────── REQ-40 ─────────────────────────────

/// AC1 — "monthly on 31 → Feb 28/29": the occurrences clamp to February's end and return
/// to the 31st.
#[test]
fn ac1_monthly_on_31_clamps_to_february() {
    let mut env = Env::new("ac1", "2027-03-31");
    let input = bill(&env, "Arriendo", monthly(31), "2027-01-31", Value::Null);
    let rule = env.rule(input);
    assert_eq!(rule["recurrence"], monthly(31));
    assert_eq!(rule["nextDate"], "2027-01-31");
    assert_eq!(
        dates(&env.since()),
        ["2027-01-31", "2027-02-28", "2027-03-31"]
    );
    // In a leap year February ends on the 29th; `monthDay: null` takes the start's day.
    let mut leap = Env::new("ac1-leap", "2028-03-31");
    let mut input = bill(&leap, "Arriendo", monthly(31), "2028-01-31", Value::Null);
    input["recurrence"]["monthDay"] = Value::Null;
    let rule = leap.rule(input);
    assert_eq!(rule["recurrence"]["monthDay"], 31);
    assert_eq!(
        dates(&leap.since()),
        ["2028-01-31", "2028-02-29", "2028-03-31"]
    );
}

/// AC2 — "salary day 20 + window 5": the occurrence is due on the 20th, payable until the
/// 25th, and overdue only after it.
#[test]
fn ac2_salary_day_20_with_a_window_of_5() {
    let mut env = Env::new("ac2", "2026-12-25");
    let salary = json!({
        "name": "Sueldo", "kind": "income",
        "template": { "type": "income", "accountId": env.checking,
                      "categoryId": seed_id("income.salary") },
        "recurrence": monthly(20), "startDate": "2026-12-01", "windowDays": 5,
        "amount": { "mode": "range", "min": clp("1.000.000"), "max": clp("1.100.000") }
    });
    let rule = env.rule(salary);
    assert_eq!(
        (rule["nextDate"].clone(), rule["windowDays"].clone()),
        (json!("2026-12-20"), json!(5))
    );
    let since = env.since();
    assert_eq!(dates(&since), ["2026-12-20"]);
    assert_eq!(since[0]["windowEnd"], "2026-12-25");
    assert_eq!(since[0]["overdue"], false);
    assert_eq!(since[0]["kind"], "income");
    env.app.set_today(Some("2026-12-26")).unwrap();
    assert_eq!(env.since()[0]["overdue"], true);
}

/// AC3 — "yearly subscription": one occurrence a year, on its day.
#[test]
fn ac3_yearly_subscription() {
    let mut env = Env::new("ac3", "2028-03-10");
    let sub = json!({
        "name": "Antivirus", "kind": "subscription",
        "template": { "type": "expense", "accountId": env.checking,
                      "categoryId": seed_id("expense.subscriptions") },
        "recurrence": { "freq": "yearly", "interval": 1, "monthDay": 10 },
        "startDate": "2026-03-01", "amount": { "mode": "exact", "amount": clp("39.990") }
    });
    let rule = env.rule(sub);
    assert_eq!(rule["kind"], "subscription");
    assert_eq!(
        dates(&env.since()),
        ["2026-03-10", "2027-03-10", "2028-03-10"]
    );
    let listed = env.ok("recurring_list", json!({}));
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["amount"]["amount"]["minor"], "39990");
}

/// AC4 — "rrule outside the subset → VALIDATION", each on the field it concerns; nothing
/// is written.
#[test]
fn ac4_a_rule_outside_the_subset_is_validation() {
    let mut env = Env::new("ac4", "2026-12-08");
    let base = bill(&env, "Luz", monthly(12), "2026-12-12", Value::Null);
    let cases: Vec<(&str, Value, &str)> = vec![
        ("/recurrence/interval", json!(0), "recurrence.interval"),
        ("/recurrence/monthDay", json!(32), "recurrence.monthDay"),
        ("/recurrence/monthDay", json!(0), "recurrence.monthDay"),
        ("/recurrence/monthDay", json!(-2), "recurrence.monthDay"),
        (
            "/recurrence",
            json!({ "freq": "weekly", "interval": 1, "monthDay": 3 }),
            "recurrence.monthDay",
        ),
        ("/windowDays", json!(28), "windowDays"),
        ("/startDate", json!("2026-02-30"), "startDate"),
        ("/kind", json!("income"), "kind"),
        (
            "/amount",
            json!({ "mode": "approximate", "amount": clp("10.000"), "tolerancePct": 101 }),
            "amount.tolerancePct",
        ),
        (
            "/amount",
            json!({ "mode": "range", "min": clp("30.000"), "max": clp("20.000") }),
            "amount.min",
        ),
        (
            "/amount",
            json!({ "mode": "exact", "amount": { "amount": "10", "currency": "USD" } }),
            "amount.amount",
        ),
        (
            "/template/categoryId",
            json!(seed_id("income.salary")),
            "template.categoryId",
        ),
    ];
    for (pointer, value, name) in cases {
        let mut input = base.clone();
        let mut slot = &mut input;
        for key in pointer.trim_start_matches('/').split('/') {
            slot = &mut slot[key];
        }
        *slot = value;
        let e = env.err("recurring_upsert", json!({ "input": input }));
        assert_eq!(e.code, ErrorCode::Validation, "{pointer}: {e}");
        assert!(field(&e, name).is_some(), "{pointer}: {:?}", e.fields);
    }
    // A transfer to the same account.
    let same = json!({
        "name": "Ahorro", "kind": "transfer",
        "template": { "type": "transfer", "fromAccountId": env.checking, "toAccountId": env.checking },
        "recurrence": monthly(1), "startDate": "2026-12-01"
    });
    let e = env.err("recurring_upsert", json!({ "input": same }));
    assert_eq!(
        field(&e, "template.toAccountId").as_deref(),
        Some("errors.field.sameAccount")
    );
    // An account id that is not one: the reason is an i18n key like every other (REQ-907).
    let mut input = base.clone();
    input["template"]["accountId"] = json!("not-an-id");
    let e = env.err("recurring_upsert", json!({ "input": input }));
    assert_eq!(
        field(&e, "template.accountId").as_deref(),
        Some("errors.field.notFound")
    );
    assert!(env.since().is_empty());
    assert_eq!(env.ok("recurring_list", json!({})), json!([]));
}

// ───────────────────────────── REQ-41 ─────────────────────────────

/// AC5 — "two months closed → two occurrences listed"; "post one, skip one → list empty,
/// next_date past both". Only the oldest is actionable; the later one is refused first.
#[test]
fn ac5_post_one_skip_one_empties_the_list() {
    let mut env = Env::new("ac5", "2026-12-08");
    let input = bill(
        &env,
        "Arriendo",
        monthly(5),
        "2026-11-01",
        json!({ "mode": "exact", "amount": clp("650.000") }),
    );
    let rule = env.rule(input);
    let id = rule["id"].as_str().unwrap().to_owned();
    let since = env.since();
    assert_eq!(dates(&since), ["2026-11-05", "2026-12-05"]);
    assert_eq!(
        (
            since[0]["actionable"].clone(),
            since[1]["actionable"].clone()
        ),
        (json!(true), json!(false))
    );
    assert_eq!(since[1]["ruleNextDate"], "2026-11-05");
    // The later one cannot go first.
    let later = json!({ "input": { "ruleId": id, "occurrenceDate": "2026-12-05" } });
    let e = env.err("recurring_skip", later.clone());
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        field(&e, "occurrenceDate").as_deref(),
        Some("errors.field.notActionable")
    );
    // Post the first with the confirmed amount, skip the second.
    let tx = env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-11-05",
                            "amount": clp("650.000"), "date": "2026-11-06" } }),
    );
    assert_eq!(tx["recurringRuleId"], json!(id));
    assert_eq!(
        (tx["kind"].clone(), tx["date"].clone()),
        (json!("expense"), json!("2026-11-06"))
    );
    assert_eq!(tx["amount"]["minor"], "650000");
    assert_eq!(tx["description"], "Arriendo");
    let skipped = env.ok("recurring_skip", later);
    assert_eq!(skipped["nextDate"], "2027-01-05");
    assert!(env.since().is_empty());
    // A settled occurrence is no longer open: NOT_FOUND.
    let e = env.err(
        "recurring_post",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-11-05", "amount": clp("1") } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
    let listed = env.ok("recurring_list", json!({}));
    assert_eq!(listed[0]["lastPaid"]["date"], "2026-11-05");
    assert_eq!(listed[0]["lastPaid"]["entryId"], tx["id"]);
}

/// AC6 — "hand-entered rent offered as candidate and linked"; a linked entry is no longer
/// offered and cannot be linked twice; a transfer rule's candidates are transfers Desde →
/// Hacia; `tx_update`'s `recurringLink` links and clears.
#[test]
fn ac6_a_hand_entered_rent_is_offered_and_linked() {
    let mut env = Env::new("ac6", "2026-12-08");
    let input = bill(&env, "Arriendo", monthly(5), "2026-12-01", Value::Null);
    let mut input = input;
    input["windowDays"] = json!(3);
    let rule = env.rule(input);
    let id = rule["id"].as_str().unwrap().to_owned();
    let rent_tx = env.expense(&rent(), "650.000", "2026-12-07", "Pago arriendo");
    // Not candidates: outside the window, another category.
    env.expense(&rent(), "650.000", "2026-12-09", "Fuera de ventana");
    env.expense(
        &seed_id("expense.food.supermarket"),
        "650.000",
        "2026-12-06",
        "Super",
    );
    let occurrence = json!({ "input": { "ruleId": id, "occurrenceDate": "2026-12-05" } });
    let candidates = env.ok("recurring_candidates", occurrence.clone());
    assert_eq!(candidates.as_array().unwrap().len(), 1, "{candidates}");
    assert_eq!(candidates[0]["id"], rent_tx["id"]);
    let link = json!({ "input": { "ruleId": id, "occurrenceDate": "2026-12-05",
                                   "entryId": rent_tx["id"] } });
    let linked = env.ok("recurring_link", link.clone());
    assert_eq!(linked["recurringRuleId"], json!(id));
    assert!(env.since().is_empty());
    assert_eq!(
        env.ok("recurring_list", json!({}))[0]["nextDate"],
        "2027-01-05"
    );
    assert_eq!(env.ok("recurring_candidates", occurrence), json!([]));
    // Linking it again (to the next occurrence) is refused: it is already linked.
    let mut again = link.clone();
    again["input"]["occurrenceDate"] = json!("2027-01-05");
    let e = env.err("recurring_link", again);
    assert_eq!(
        field(&e, "entryId").as_deref(),
        Some("errors.field.alreadyLinked")
    );

    // A transfer rule's candidates are transfers from Desde to Hacia only.
    let (from, to) = (env.checking.clone(), env.savings.clone());
    let saving = env.rule(json!({
        "name": "Ahorro mensual", "kind": "transfer",
        "template": { "type": "transfer", "fromAccountId": from, "toAccountId": to },
        "recurrence": monthly(1), "startDate": "2026-12-01", "windowDays": 4
    }));
    let saving_id = saving["id"].as_str().unwrap().to_owned();
    let transfer = |from: &str, to: &str| {
        json!({ "input": { "type": "transfer", "fromAccountId": from, "toAccountId": to,
                           "amount": clp("100.000"), "date": "2026-12-02" } })
    };
    let good = env.ok("tx_create", transfer(&from, &to));
    env.ok("tx_create", transfer(&to, &from));
    let offered = env.ok(
        "recurring_candidates",
        json!({ "input": { "ruleId": saving_id, "occurrenceDate": "2026-12-01" } }),
    );
    assert_eq!(offered.as_array().unwrap().len(), 1, "{offered}");
    assert_eq!(offered[0]["id"], good["id"]);

    // tx_update links an entry to the rule's next occurrence and clears it.
    let mut edit = json!({ "type": "transfer", "fromAccountId": from, "toAccountId": to,
                           "amount": clp("100.000"), "date": "2026-12-02",
                           "recurringLink": { "ruleId": saving_id } });
    let tx = env.ok("tx_update", json!({ "id": good["id"], "input": edit }));
    assert_eq!(tx["recurringRuleId"], json!(saving_id));
    let listed = env.ok("recurring_list", json!({}));
    let saving_now = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(saving_id))
        .unwrap();
    assert_eq!(saving_now["nextDate"], "2027-01-01");
    edit["recurringLink"] = json!({ "ruleId": null });
    let tx = env.ok("tx_update", json!({ "id": good["id"], "input": edit }));
    assert_eq!(tx["recurringRuleId"], Value::Null);
    // An entry whose legs are not the rule's is refused.
    let wrong = json!({ "type": "expense", "accountId": from, "categoryId": rent(),
                        "amount": clp("1.000"), "date": "2026-12-02",
                        "recurringLink": { "ruleId": saving_id } });
    let e = env.err("tx_create", json!({ "input": wrong }));
    assert_eq!(
        field(&e, "recurringLink").as_deref(),
        Some("errors.field.notTemplate")
    );
    // Deleting the rule leaves the entry, which reads as unlinked.
    env.ok("recurring_delete", json!({ "id": id }));
    env.ok("recurring_delete", json!({ "id": id }));
    let read = env.ok("tx_get", json!({ "id": rent_tx["id"] }));
    assert_eq!(read["recurringRuleId"], Value::Null);
}

// ───────────────────────────── REQ-42 ─────────────────────────────

/// Posts the rule's next occurrence with `amount` and answers the rule's `lastPaid.flag`.
fn flag_after_paying(env: &mut Env, amount_rule: Value, paid: &str) -> Value {
    let input = bill(env, "Gasto", monthly(1), "2026-12-01", amount_rule);
    let rule = env.rule(input);
    let id = rule["id"].clone();
    env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-12-01", "amount": clp(paid) } }),
    );
    let listed = env.ok("recurring_list", json!({}));
    let rule = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap()
        .clone();
    rule["lastPaid"]["flag"].clone()
}

/// AC7 — FR-BU-06 on read, bounds inclusive: "approximate 10% on 50 000: 55 000 ok, 55 001
/// flagged"; "range 20 000–30 000: 30 001 flagged"; "exact differs → flagged".
#[test]
fn ac7_the_flag_is_computed_on_read_with_inclusive_bounds() {
    let mut env = Env::new("ac7", "2026-12-08");
    let approx = json!({ "mode": "approximate", "amount": clp("50.000"), "tolerancePct": 10 });
    let range = json!({ "mode": "range", "min": clp("20.000"), "max": clp("30.000") });
    let exact = json!({ "mode": "exact", "amount": clp("9.990") });
    let cases = [
        (approx.clone(), "55.000", json!("in_range")),
        (approx.clone(), "45.000", json!("in_range")),
        (approx, "55.001", json!("out_of_range")),
        (range.clone(), "30.000", json!("in_range")),
        (range.clone(), "20.000", json!("in_range")),
        (range, "30.001", json!("out_of_range")),
        (exact.clone(), "9.990", json!("in_range")),
        (exact, "9.991", json!("out_of_range")),
        (Value::Null, "123", Value::Null),
    ];
    for (rule, paid, want) in cases {
        assert_eq!(
            flag_after_paying(&mut env, rule.clone(), paid),
            want,
            "{rule} paid {paid}"
        );
    }
}

// ───────────────────────────── REQ-43 ─────────────────────────────

/// AC8 — "synthetic 4 monthly rents → one MONTHLY suggestion, exact"; "varying gas bills →
/// range min–max"; "dismissed suggestion not returned again", also after reopening the
/// database.
#[test]
fn ac8_detection_suggests_and_a_dismissal_sticks() {
    let mut env = Env::new("ac8", "2026-12-08");
    for day in ["2026-08-05", "2026-09-05", "2026-10-06", "2026-11-05"] {
        env.expense(&rent(), "650.000", day, "ARRIENDO Depto");
    }
    let gas = seed_id("expense.fixed.gas");
    for (day, amount) in [
        ("2026-09-12", "31.000"),
        ("2026-10-11", "42.500"),
        ("2026-11-12", "28.900"),
    ] {
        env.expense(&gas, amount, day, "Gasco");
    }
    // Irregular and linked entries are not patterns.
    env.expense(
        &seed_id("expense.food.restaurants"),
        "9.000",
        "2026-11-20",
        "Cine",
    );
    let found = env.ok("recurring_detect", json!({ "query": {} }));
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    let rents = found
        .iter()
        .find(|s| s["description"] == "arriendo depto")
        .unwrap();
    assert_eq!(rents["recurrence"], monthly(5));
    assert_eq!(rents["kind"], "bill");
    assert_eq!(rents["amount"]["mode"], "exact");
    assert_eq!(rents["amount"]["amount"]["minor"], "650000");
    assert_eq!(
        (rents["count"].clone(), rents["startDate"].clone()),
        (json!(4), json!("2026-12-05"))
    );
    let gas_s = found.iter().find(|s| s["description"] == "gasco").unwrap();
    assert_eq!(gas_s["amount"]["mode"], "range");
    assert_eq!(gas_s["amount"]["min"]["minor"], "28900");
    assert_eq!(gas_s["amount"]["max"]["minor"], "42500");
    // Dismiss the rents: gone now and after a new launch on the same database.
    let key = rents["key"].clone();
    env.ok("recurring_dismiss", json!({ "input": { "key": key } }));
    let after = env.ok("recurring_detect", json!({ "query": {} }));
    assert_eq!(after.as_array().unwrap().len(), 1);
    env.reopen("2026-12-08");
    let after = env.ok("recurring_detect", json!({ "query": {} }));
    assert_eq!(after.as_array().unwrap().len(), 1);
    assert_eq!(after[0]["description"], "gasco");
    // A rule made from a suggestion covers it: a later search does not offer it again.
    let gas_rule = json!({
        "name": "gasco", "kind": "bill",
        "template": { "type": "expense", "accountId": env.checking, "categoryId": gas },
        "recurrence": monthly(11), "startDate": "2026-12-11", "windowDays": 1
    });
    env.rule(gas_rule);
    assert_eq!(
        env.ok("recurring_detect", json!({ "query": {} })),
        json!([])
    );
    // A window outside the entries finds nothing; from after to is refused.
    let none = env.ok(
        "recurring_detect",
        json!({ "query": { "from": "2025-01-01", "to": "2025-12-31" } }),
    );
    assert_eq!(none, json!([]));
    let e = env.err(
        "recurring_detect",
        json!({ "query": { "from": "2026-12-01", "to": "2026-11-01" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
}

// ──────────────────────── Remediation (ledger iteration 1) ────────────────────────

/// F2 — editing a rule never brings a posted or skipped occurrence back (DEC-118): its
/// next date stays where acting on it left it, on the edited rule's own dates.
#[test]
fn f2_an_edit_keeps_settled_occurrences_settled() {
    let mut env = Env::new("f2", "2026-12-08");
    let input = bill(&env, "Arriendo", monthly(5), "2026-11-01", Value::Null);
    let id = env.rule(input.clone())["id"].clone();
    env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-11-05", "amount": clp("1") } }),
    );
    env.ok(
        "recurring_skip",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-12-05" } }),
    );
    let mut edit = input;
    edit["id"] = id.clone();
    edit["name"] = json!("Arriendo depto");
    assert_eq!(env.rule(edit.clone())["nextDate"], "2027-01-05");
    assert!(env.since().is_empty());
    // A new month day lands on the edited rule's first date after the stored one.
    edit["recurrence"] = monthly(10);
    assert_eq!(env.rule(edit.clone())["nextDate"], "2027-01-10");
    edit["recurrence"] = monthly(1);
    assert_eq!(env.rule(edit.clone())["nextDate"], "2027-02-01");
    // A later start still moves it forward.
    edit["startDate"] = json!("2027-03-01");
    assert_eq!(env.rule(edit)["nextDate"], "2027-03-01");
}

/// F4 — a linked entry edited off its rule's template is refused, not left linked.
#[test]
fn f4_a_linked_entry_cannot_leave_its_template() {
    let mut env = Env::new("f4", "2026-12-08");
    let rule = env.rule(bill(
        &env,
        "Arriendo",
        monthly(5),
        "2026-12-01",
        Value::Null,
    ));
    let tx = env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": rule["id"], "occurrenceDate": "2026-12-05",
                            "amount": clp("1") } }),
    );
    let mut edit = json!({
        "type": "expense", "accountId": env.checking,
        "categoryId": seed_id("expense.food.supermarket"), "amount": clp("1"),
        "date": "2026-12-05"
    });
    for link in [None, Some(json!({ "ruleId": rule["id"] }))] {
        if let Some(l) = link {
            edit["recurringLink"] = l;
        }
        let e = env.err(
            "tx_update",
            json!({ "id": tx["id"], "input": edit.clone() }),
        );
        assert_eq!(e.code, ErrorCode::Validation);
        assert_eq!(
            field(&e, "recurringLink").as_deref(),
            Some("errors.field.notTemplate")
        );
    }
    // Clearing the link in the same edit is allowed.
    edit["recurringLink"] = json!({ "ruleId": null });
    let updated = env.ok("tx_update", json!({ "id": tx["id"], "input": edit }));
    assert_eq!(updated["recurringRuleId"], Value::Null);
}

/// F8 — a rule that runs out of dates says so on its occurrence.
#[test]
fn f8_running_out_of_dates_names_the_field() {
    let mut env = Env::new("f8", "2026-12-08");
    let yearly = json!({ "freq": "yearly", "interval": 1 });
    let rule = env.rule(bill(&env, "Fin", yearly, "9999-06-01", Value::Null));
    let e = env.err(
        "recurring_skip",
        json!({ "input": { "ruleId": rule["id"], "occurrenceDate": "9999-06-01" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert!(field(&e, "occurrenceDate").is_some(), "{:?}", e.fields);
}

/// F9 — after its rule's template changes, a paid entry whose legs stay put is still
/// editable and keeps its link, with the link omitted or restated.
#[test]
fn f9_a_paid_entry_stays_editable_after_a_template_edit() {
    let mut env = Env::new("f9", "2026-12-08");
    let input = bill(&env, "Arriendo", monthly(5), "2026-12-01", Value::Null);
    let rule = env.rule(input.clone());
    let tx = env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": rule["id"], "occurrenceDate": "2026-12-05",
                            "amount": clp("1") } }),
    );
    let mut edit_rule = input;
    edit_rule["id"] = rule["id"].clone();
    edit_rule["template"]["categoryId"] = json!(seed_id("expense.fixed.gas"));
    env.rule(edit_rule);
    let mut edit = json!({
        "type": "expense", "accountId": env.checking, "categoryId": rent(),
        "amount": clp("1"), "date": "2026-12-05", "memo": "pagado"
    });
    for link in [None, Some(json!({ "ruleId": rule["id"] }))] {
        if let Some(l) = link {
            edit["recurringLink"] = l;
        }
        let updated = env.ok(
            "tx_update",
            json!({ "id": tx["id"], "input": edit.clone() }),
        );
        assert_eq!(updated["recurringRuleId"], rule["id"]);
    }
}
