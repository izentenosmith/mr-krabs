//! Acceptance tests for K1 (M4 cards and installments): REQ-36, REQ-37, REQ-38.
//! Every test acts through `commands::dispatch` on `App::open_in_memory`; one test per
//! `increment.json` step, named after its REQ (agent brief, Acceptance).

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use serde_json::{Value, json};

struct Env {
    app: App,
}

impl Env {
    fn new() -> Self {
        let mut env = Self {
            app: App::open_in_memory().unwrap(),
        };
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

    fn account(&mut self, input: Value) -> String {
        self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn card(&mut self, name: &str, currency: &str, extra: Value) -> String {
        let mut input = json!({ "name": name, "kind": "credit_card", "currency": currency });
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        self.account(input)
    }

    fn checking(&mut self) -> String {
        self.account(json!({ "name": "Cuenta", "kind": "checking", "currency": "CLP" }))
    }

    fn summary(&mut self, card: &str, as_of: &str) -> Value {
        self.ok(
            "card_summary",
            json!({ "query": { "accountId": card, "asOf": as_of } }),
        )
    }

    fn tx_count(&mut self) -> usize {
        self.ok("tx_list", json!({ "query": { "view": "combined" } }))["items"]
            .as_array()
            .unwrap()
            .len()
    }
}

fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn usd(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "USD" })
}
fn household() -> String {
    seed_id("expense.variable.household")
}
fn interest() -> String {
    seed_id("expense.variable.repairs")
}

fn field(e: &ApiError, name: &str) -> bool {
    e.fields.as_ref().is_some_and(|f| f.contains_key(name))
}

fn validation_on(e: &ApiError, name: &str) {
    assert_eq!(e.code, ErrorCode::Validation, "{e} {:?}", e.fields);
    assert!(field(e, name), "expected field {name}: {e} {:?}", e.fields);
}

fn purchase(card: &str, price: &str, n: u8, cuota: &str, date: &str) -> Value {
    json!({ "input": {
        "type": "installment_purchase", "accountId": card, "categoryId": household(),
        "price": clp(price), "installments": n, "installmentAmount": clp(cuota),
        "interestCategoryId": interest(), "date": date, "description": "Refrigerador"
    } })
}

// ───────────────────────────── REQ-36 ─────────────────────────────

#[test]
fn req36_a_clp_card_keeps_its_limit_statement_and_due_days() {
    let mut env = Env::new();
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "creditLimit": clp("2.000.000"), "statementDay": 20, "dueDay": 5 }),
    );
    let got = env.ok("account_get", json!({ "id": card }))["account"].clone();
    assert_eq!(got["creditLimit"]["minor"], "2000000");
    assert_eq!(got["statementDay"], 20);
    assert_eq!(got["dueDay"], 5);
    assert_eq!(got["linkedAccountId"], Value::Null);

    // Edit: the days change, the limit is removed.
    env.ok(
        "account_update",
        json!({ "id": card, "input": { "name": "Visa", "kind": "credit_card", "currency": "CLP",
                 "statementDay": 25, "dueDay": 10 } }),
    );
    let listed = env.ok("account_list", json!({ "query": { "view": "combined" } }));
    let row = &listed
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["account"]["id"] == card.as_str())
        .unwrap()["account"];
    assert_eq!(row["statementDay"], 25);
    assert_eq!(row["dueDay"], 10);
    assert_eq!(row["creditLimit"], Value::Null);
}

#[test]
fn req36_a_usd_card_is_linked_as_the_clp_cards_section() {
    let mut env = Env::new();
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "creditLimit": clp("2.000.000"), "statementDay": 20, "dueDay": 5,
                "linkedAccountId": section }),
    );
    let got = env.ok("account_get", json!({ "id": card }))["account"].clone();
    assert_eq!(got["linkedAccountId"], section.as_str());

    // A second card cannot take the same section.
    let e = env.err(
        "account_create",
        json!({ "input": { "name": "Master", "kind": "credit_card", "currency": "CLP",
                 "linkedAccountId": section } }),
    );
    validation_on(&e, "linkedAccountId");
    // The section cannot stop being a card while linked.
    let e = env.err(
        "account_update",
        json!({ "id": section, "input": { "name": "Visa USD", "kind": "checking", "currency": "USD" } }),
    );
    validation_on(&e, "kind");
}

#[test]
fn req36_a_checking_account_with_card_fields_is_refused() {
    let mut env = Env::new();
    let before = env.ok("account_list", json!({ "query": { "view": "combined" } }));
    let e = env.err(
        "account_create",
        json!({ "input": { "name": "Cuenta", "kind": "checking", "currency": "CLP", "statementDay": 20 } }),
    );
    validation_on(&e, "statementDay");
    let e = env.err(
        "account_create",
        json!({ "input": { "name": "Cuenta", "kind": "checking", "currency": "CLP",
                 "creditLimit": clp("1.000") } }),
    );
    validation_on(&e, "creditLimit");
    assert_eq!(
        env.ok("account_list", json!({ "query": { "view": "combined" } })),
        before
    );
}

#[test]
fn req36_bad_days_limits_and_links_are_refused() {
    let mut env = Env::new();
    let base = |extra: Value| {
        let mut i = json!({ "name": "Visa", "kind": "credit_card", "currency": "CLP" });
        for (k, v) in extra.as_object().unwrap() {
            i[k] = v.clone();
        }
        json!({ "input": i })
    };
    let e = env.err("account_create", base(json!({ "statementDay": 0 })));
    validation_on(&e, "statementDay");
    let e = env.err("account_create", base(json!({ "dueDay": 32 })));
    validation_on(&e, "dueDay");
    let e = env.err("account_create", base(json!({ "creditLimit": clp("-1") })));
    validation_on(&e, "creditLimit");
    let e = env.err("account_create", base(json!({ "creditLimit": usd("10") })));
    assert_eq!(e.code, ErrorCode::CurrencyMismatch);

    let checking = env.checking();
    let e = env.err(
        "account_create",
        base(json!({ "linkedAccountId": checking })),
    );
    validation_on(&e, "linkedAccountId");
    let other_clp = env.card("Otra", "CLP", json!({}));
    let e = env.err(
        "account_create",
        base(json!({ "linkedAccountId": other_clp })),
    );
    validation_on(&e, "linkedAccountId");
    let e = env.err(
        "account_update",
        json!({ "id": other_clp, "input": { "name": "Otra", "kind": "credit_card",
                 "currency": "CLP", "linkedAccountId": other_clp } }),
    );
    validation_on(&e, "linkedAccountId");
}

// ───────────────────────────── REQ-37 ─────────────────────────────

#[test]
fn req37_a_statement_day_31_clamps_in_february() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 31, "dueDay": 10 }));
    let s = env.summary(&card, "2027-02-15");
    assert_eq!(s["open"]["from"], "2027-02-01");
    assert_eq!(s["open"]["to"], "2027-02-28");
    assert_eq!(s["open"]["dueDate"], "2027-03-10");
    assert_eq!(s["closed"]["from"], "2027-01-01");
    assert_eq!(s["closed"]["to"], "2027-01-31");
    assert_eq!(s["closed"]["dueDate"], "2027-02-10");
}

#[test]
fn req37_billed_and_used_count_purchases_installments_and_payments() {
    let mut env = Env::new();
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "creditLimit": clp("2.000.000"), "statementDay": 20, "dueDay": 5 }),
    );
    let checking = env.checking();
    // Cycle 2026-10-21..2026-11-20, due 2026-12-05.
    env.ok(
        "tx_create",
        json!({ "input": { "type": "expense", "accountId": card, "categoryId": household(),
                 "amount": clp("50.000"), "date": "2026-11-01" } }),
    );
    // 6 cuotas of 104.500 for 600.000, first due in December (the cycle's due month).
    env.ok(
        "tx_create",
        purchase(&card, "600.000", 6, "104.500", "2026-11-02"),
    );
    // A payment into the card in the cycle.
    env.ok(
        "tx_create",
        json!({ "input": { "type": "transfer", "fromAccountId": checking, "toAccountId": card,
                 "amount": clp("20.000"), "date": "2026-11-10" } }),
    );
    let s = env.summary(&card, "2026-11-25");
    // The closed cycle: 50.000 − 20.000 + the December installment 104.500.
    assert_eq!(s["closed"]["to"], "2026-11-20");
    assert_eq!(s["closed"]["dueDate"], "2026-12-05");
    assert_eq!(s["closed"]["billed"]["minor"], "134500");
    // The open cycle: nothing yet + the January installment.
    assert_eq!(s["open"]["billed"]["minor"], "104500");
    // Used: 50.000 + 6 × 104.500 − 20.000.
    assert_eq!(s["used"]["minor"], "657000");
    // The plan is listed with its next installment.
    let plans = s["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0]["installments"], 6);
}

#[test]
fn req37_available_is_the_limit_less_used_in_clp_and_the_usd_section_is_listed_apart() {
    let mut env = Env::new();
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "creditLimit": clp("1.000.000"), "statementDay": 20, "dueDay": 5,
                "linkedAccountId": section }),
    );
    env.ok(
        "tx_create",
        json!({ "input": { "type": "expense", "accountId": card, "categoryId": household(),
                 "amount": clp("300.000"), "date": "2026-11-01" } }),
    );
    env.ok(
        "tx_create",
        json!({ "input": { "type": "expense", "accountId": section, "categoryId": household(),
                 "amount": usd("40"), "date": "2026-11-02" } }),
    );
    let s = env.summary(&card, "2026-11-10");
    assert_eq!(s["currency"], "CLP");
    assert_eq!(s["used"]["minor"], "300000");
    assert_eq!(s["available"]["minor"], "700000");
    assert_eq!(s["linked"]["accountId"], section.as_str());
    assert_eq!(s["linked"]["used"]["minor"], "4000");
    assert_eq!(s["linked"]["state"], "notIncluded");
    // The section's cycles follow the CLP card's days.
    assert_eq!(s["linked"]["open"]["to"], "2026-11-20");
}

#[test]
fn req37_a_non_card_is_refused_and_a_card_without_days_has_no_cycle() {
    let mut env = Env::new();
    let checking = env.checking();
    let e = env.err(
        "card_summary",
        json!({ "query": { "accountId": checking, "asOf": "2026-11-10" } }),
    );
    validation_on(&e, "accountId");
    let card = env.card("Visa", "CLP", json!({}));
    let s = env.summary(&card, "2026-11-10");
    assert_eq!(s["open"], Value::Null);
    assert_eq!(s["closed"], Value::Null);
    assert_eq!(s["available"], Value::Null);
}

// ───────────────────────────── REQ-38 ─────────────────────────────

#[test]
fn req38_six_cuotas_without_interest_sum_exactly_to_the_total() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    let p = env.ok(
        "installment_plan_preview",
        json!({ "input": { "accountId": card, "price": clp("600.000"), "installments": 6,
                 "installmentAmount": clp("100.000"), "date": "2026-11-21" } }),
    );
    let schedule = p["schedule"].as_array().unwrap();
    assert_eq!(schedule.len(), 6);
    let sum: i64 = schedule
        .iter()
        .map(|i| {
            i["amount"]["minor"]
                .as_str()
                .unwrap()
                .parse::<i64>()
                .unwrap()
        })
        .sum();
    assert_eq!(sum, 600_000);
    assert_eq!(p["total"]["minor"], "600000");
    assert_eq!(p["interest"]["minor"], "0");
    // Bought after the 20th: first due in January.
    assert_eq!(schedule[0]["dueMonth"], "2027-01");
    assert_eq!(schedule[5]["dueMonth"], "2027-06");
    assert_eq!(env.tx_count(), 0, "the preview writes nothing");

    // Saved without interest, no interest category is needed.
    let created = env.ok(
        "tx_create",
        json!({ "input": { "type": "installment_purchase", "accountId": card,
                 "categoryId": household(), "price": clp("600.000"), "installments": 6,
                 "installmentAmount": clp("100.000"), "date": "2026-11-21" } }),
    );
    assert_eq!(created["kind"], "expense");
    assert_eq!(
        created["installment"]["schedule"].as_array().unwrap().len(),
        6
    );
    assert_eq!(created["installment"]["interestCategoryId"], Value::Null);
}

#[test]
fn req38_with_the_banks_cuota_the_interest_leg_is_n_times_cuota_less_price() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    let created = env.ok(
        "tx_create",
        purchase(&card, "600.000", 6, "104.500", "2026-11-02"),
    );
    let plan = &created["installment"];
    assert_eq!(plan["total"]["minor"], "627000");
    assert_eq!(plan["interest"]["minor"], "27000");
    assert_eq!(plan["price"]["minor"], "600000");
    assert_eq!(plan["interestCategoryId"], interest().as_str());
    assert_eq!(plan["firstDueMonth"], "2026-12");
    assert_eq!(plan["budgetMode"], "per_installment");
    assert_eq!(created["amount"]["minor"], "627000");
    assert_eq!(created["categoryId"], household().as_str());

    // The interest category is suggested next time.
    let p = env.ok(
        "installment_plan_preview",
        json!({ "input": { "accountId": card, "price": clp("100.000"), "installments": 2,
                 "installmentAmount": clp("50.000"), "date": "2026-11-02" } }),
    );
    assert_eq!(p["defaultInterestCategoryId"], interest().as_str());

    // Listed once, on the card, with the card's leg.
    let rows = env.ok(
        "tx_list",
        json!({ "query": { "view": "combined", "accountId": card } }),
    );
    let rows = rows["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["amount"]["minor"], "-627000");
    assert_eq!(rows[0]["categoryId"], household().as_str());
}

#[test]
fn req38_the_card_owes_n_times_cuota_at_purchase() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    env.ok(
        "tx_create",
        purchase(&card, "600.000", 6, "104.500", "2026-11-02"),
    );
    let got = env.ok("account_get", json!({ "id": card }));
    assert_eq!(got["balance"]["minor"], "-627000");
}

#[test]
fn req38_bad_purchases_are_refused_and_write_nothing() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    let checking = env.checking();
    let mut cases: Vec<(Value, &str)> = vec![
        (
            purchase(&card, "600.000", 0, "100.000", "2026-11-02"),
            "installments",
        ),
        (
            purchase(&card, "600.000", 73, "100.000", "2026-11-02"),
            "installments",
        ),
        (
            purchase(&card, "600.000", 6, "99.999", "2026-11-02"),
            "installmentAmount",
        ),
        (
            purchase(&checking, "600.000", 6, "100.000", "2026-11-02"),
            "accountId",
        ),
    ];
    let mut no_interest_category = purchase(&card, "600.000", 6, "104.500", "2026-11-02");
    no_interest_category["input"]
        .as_object_mut()
        .unwrap()
        .remove("interestCategoryId");
    cases.push((no_interest_category, "interestCategoryId"));
    for (args, f) in cases {
        let e = env.err("tx_create", args.clone());
        validation_on(&e, f);
        let mut pv = args["input"].clone();
        let o = pv.as_object_mut().unwrap();
        for k in ["type", "categoryId", "interestCategoryId", "description"] {
            o.remove(k);
        }
        if f != "interestCategoryId" {
            let e = env.err("installment_plan_preview", json!({ "input": pv }));
            validation_on(&e, f);
        }
    }
    assert_eq!(env.tx_count(), 0);
    assert_eq!(
        env.ok("account_get", json!({ "id": card }))["balance"]["minor"],
        "0"
    );
}

#[test]
fn req38_a_card_without_days_needs_a_first_due_month() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({}));
    let e = env.err(
        "tx_create",
        purchase(&card, "600.000", 6, "100.000", "2026-11-02"),
    );
    validation_on(&e, "firstDueMonth");
    let mut args = purchase(&card, "600.000", 6, "100.000", "2026-11-02");
    args["input"]["firstDueMonth"] = json!("2027-03");
    let created = env.ok("tx_create", args);
    assert_eq!(created["installment"]["schedule"][0]["dueMonth"], "2027-03");
}

#[test]
fn req38_an_installment_purchase_is_read_only_and_deletes_and_restores_with_its_plan() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    let id = env.ok(
        "tx_create",
        purchase(&card, "600.000", 6, "104.500", "2026-11-02"),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // DEC-109: not editable.
    let e = env.err(
        "tx_update",
        json!({ "id": id, "input": { "type": "expense", "accountId": card,
                 "categoryId": household(), "amount": clp("1.000"), "date": "2026-11-02" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        env.ok("tx_get", json!({ "id": id }))["amount"]["minor"],
        "627000"
    );

    env.ok("tx_delete", json!({ "id": id }));
    assert_eq!(env.tx_count(), 0);
    assert_eq!(
        env.ok("account_get", json!({ "id": card }))["balance"]["minor"],
        "0"
    );
    assert_eq!(
        env.summary(&card, "2026-11-25")["plans"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    env.ok("tx_restore", json!({ "id": id }));
    let got = env.ok("tx_get", json!({ "id": id }));
    assert_eq!(got["installment"]["schedule"].as_array().unwrap().len(), 6);
    assert_eq!(
        env.ok("account_get", json!({ "id": card }))["balance"]["minor"],
        "-627000"
    );
    assert_eq!(
        env.summary(&card, "2026-11-25")["closed"]["billed"]["minor"],
        "104500"
    );
}

#[test]
fn req38_the_budget_mode_defaults_to_the_households_and_can_be_chosen() {
    let mut env = Env::new();
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    let mut args = purchase(&card, "600.000", 6, "100.000", "2026-11-02");
    args["input"]["budgetMode"] = json!("at_purchase");
    let created = env.ok("tx_create", args);
    assert_eq!(created["installment"]["budgetMode"], "at_purchase");
}
