//! Acceptance tests for P1 (`report_upcoming`): REQ-44 (DEC-103 Q7, DEC-102 Q4, DEC-116,
//! X-102, pages/dashboard.md "Próximos"). Every test acts through `commands::dispatch` on
//! `App::open_in_memory` with "today" fixed by `App::set_today`; one test per build-plan
//! criterion (`artifacts/report-upcoming.agent-brief.md`, AC1–AC7).

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use serde_json::{Value, json};

struct Env {
    app: App,
    checking: String,
}

impl Env {
    fn new(today: &str) -> Self {
        let mut app = App::open_in_memory().unwrap();
        app.set_today(Some(today)).unwrap();
        let mut env = Self {
            app,
            checking: String::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.checking =
            env.account(json!({ "name": "Cuenta", "kind": "checking", "currency": "CLP" }));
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

    fn rule(&mut self, input: Value) -> String {
        self.ok("recurring_upsert", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn upcoming(&mut self, days: u16) -> Value {
        self.ok("report_upcoming", json!({ "query": { "days": days } }))
    }

    fn items(&mut self, days: u16) -> Vec<Value> {
        self.upcoming(days)["items"].as_array().unwrap().clone()
    }

    fn tx(&mut self, input: Value) -> Value {
        self.ok("tx_create", json!({ "input": input }))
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
fn monthly(day: i64) -> Value {
    json!({ "freq": "monthly", "interval": 1, "monthDay": day })
}

fn rent(env: &Env, start: &str) -> Value {
    json!({
        "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.checking,
                      "categoryId": seed_id("expense.fixed.housing") },
        "recurrence": monthly(5), "startDate": start,
        "amount": { "mode": "exact", "amount": clp("650.000") }
    })
}

fn salary(env: &Env, day: i64, start: &str, window: u16) -> Value {
    json!({
        "name": "Sueldo", "kind": "income",
        "template": { "type": "income", "accountId": env.checking,
                      "categoryId": seed_id("income.salary") },
        "recurrence": monthly(day), "startDate": start, "windowDays": window,
        "amount": { "mode": "approximate", "amount": clp("3.000.000"), "tolerancePct": 5 }
    })
}

fn purchase(
    card: &str,
    amount: fn(&str) -> Value,
    price: &str,
    n: u8,
    cuota: &str,
    date: &str,
) -> Value {
    named_purchase(card, amount, price, n, cuota, date, "Refrigerador")
}

fn named_purchase(
    card: &str,
    amount: fn(&str) -> Value,
    price: &str,
    n: u8,
    cuota: &str,
    date: &str,
    description: &str,
) -> Value {
    json!({
        "type": "installment_purchase", "accountId": card, "categoryId": household(),
        "price": amount(price), "installments": n, "installmentAmount": amount(cuota),
        "date": date, "description": description
    })
}

/// `(type, date, name)` per item, the name as the UI builds it.
fn rows(items: &[Value]) -> Vec<(String, String, String)> {
    items
        .iter()
        .map(|i| {
            let s = |k: &str| i[k].as_str().unwrap().to_owned();
            let name = match s("type").as_str() {
                "occurrence" => s("ruleName"),
                "card_due" => format!("{} — pago", s("accountName")),
                _ => format!(
                    "{} {} de {}",
                    s("description"),
                    i["number"],
                    i["installments"]
                ),
            };
            (s("type"), s("date"), name)
        })
        .collect()
}

fn row(t: &str, date: &str, name: &str) -> (String, String, String) {
    (t.into(), date.into(), name.into())
}

// ───────────────────────────── REQ-44 ─────────────────────────────

/// AC1 — REQ-44 step 1: "fixture with rent, salary window, card, cuotas → items in date
/// order, overdue first". Today 2026-12-10, 30 days → up to 2027-01-09.
#[test]
fn ac1_rent_salary_window_card_and_cuotas_in_date_order_overdue_first() {
    let mut env = Env::new("2026-12-10");
    env.rule(rent(&env, "2026-11-05"));
    // Due 3 Dec, payable until 13 Dec: due, not overdue, though dated before rent's 5 Dec.
    env.rule(salary(&env, 3, "2026-12-01", 10));
    // Statement 20, due 5: the closed cycle (due 5 Dec) has passed; the open one (21 Nov–20 Dec)
    // is due 5 Jan.
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    let card_id = card.clone();
    env.tx(
        json!({ "type": "expense", "accountId": card, "categoryId": household(),
                   "amount": clp("50.000"), "date": "2026-12-01" }),
    );
    // 6 cuotas from December: 1 de 6 was due 5 Dec (past), 2 de 6 is due 5 Jan.
    env.tx(purchase(&card, clp, "627.000", 6, "104.500", "2026-11-02"));

    let report = env.upcoming(30);
    let items = report["items"].as_array().unwrap();
    assert_eq!(
        rows(items),
        [
            row("occurrence", "2026-11-05", "Arriendo"),
            row("occurrence", "2026-12-05", "Arriendo"),
            row("occurrence", "2026-12-03", "Sueldo"),
            row("occurrence", "2027-01-03", "Sueldo"),
            row("occurrence", "2027-01-05", "Arriendo"),
            row("card_due", "2027-01-05", "Visa — pago"),
            row("installment", "2027-01-05", "Refrigerador 2 de 6"),
        ]
    );
    let overdue: Vec<bool> = items
        .iter()
        .filter_map(|i| i["overdue"].as_bool())
        .collect();
    assert_eq!(overdue, [true, true, false, false, false]);
    // The salary carries its window and its expected range.
    assert_eq!(items[2]["windowEnd"], "2026-12-13");
    assert_eq!(items[2]["expected"]["mode"], "approximate");
    assert_eq!(items[0]["expected"]["amount"]["minor"], "650000");
    // The card bills the open cycle's purchase and January's cuota (DEC-102 Q4).
    assert_eq!(items[5]["billed"]["minor"], "154500");
    assert_eq!(items[5]["cardId"], card_id.as_str());
    assert_eq!(items[6]["amount"]["minor"], "104500");
    assert_eq!(items[6]["cardId"], card_id.as_str());
    assert_eq!(items[6]["paymentListed"], true);
    // Everything is in the base currency.
    assert_eq!(report["excluded"], json!([]));
    assert_eq!(report["converted"], json!([]));
}

/// AC2 — REQ-44 step 2: "paid occurrence absent", whether posted from the rule or linked.
#[test]
fn ac2_a_paid_occurrence_is_absent() {
    let mut env = Env::new("2026-12-10");
    let id = env.rule(rent(&env, "2026-11-05"));
    env.ok(
        "recurring_post",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-11-05", "amount": clp("650.000") } }),
    );
    let dates: Vec<String> = rows(&env.items(30)).into_iter().map(|r| r.1).collect();
    assert_eq!(dates, ["2026-12-05", "2027-01-05"]);

    let paid = env.tx(json!({ "type": "expense", "accountId": env.checking,
        "categoryId": seed_id("expense.fixed.housing"), "amount": clp("650.000"),
        "date": "2026-12-05", "description": "Pago arriendo" }));
    env.ok(
        "recurring_link",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-12-05", "entryId": paid["id"] } }),
    );
    let dates: Vec<String> = rows(&env.items(30)).into_iter().map(|r| r.1).collect();
    assert_eq!(dates, ["2027-01-05"]);
}

/// AC3 — due vs overdue: an occurrence whose date has passed but whose window is open is
/// due, listed after the overdue rows; the day after its window ends it is overdue.
#[test]
fn ac3_an_open_window_is_due_and_a_closed_one_overdue() {
    let mut env = Env::new("2026-12-13");
    env.rule(salary(&env, 3, "2026-12-01", 10));
    env.rule(rent(&env, "2026-12-05"));
    let items = env.items(10);
    assert_eq!(
        rows(&items),
        [
            row("occurrence", "2026-12-05", "Arriendo"),
            row("occurrence", "2026-12-03", "Sueldo"),
        ]
    );
    assert_eq!(items[0]["overdue"], true);
    assert_eq!(items[1]["overdue"], false);
    assert_eq!(items[1]["windowEnd"], "2026-12-13");

    env.app.set_today(Some("2026-12-14")).unwrap();
    let items = env.items(10);
    assert_eq!(
        rows(&items),
        [
            row("occurrence", "2026-12-03", "Sueldo"),
            row("occurrence", "2026-12-05", "Arriendo"),
        ]
    );
    assert_eq!(items[0]["overdue"], true);
}

/// AC4 — a linked USD section: its payment and cuotas name the CLP card (`cardId`), stay in
/// USD unconverted, and are counted in `excluded`.
#[test]
fn ac4_a_linked_usd_section_resolves_to_the_clp_card() {
    let mut env = Env::new("2026-12-10");
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5, "linkedAccountId": section }),
    );
    env.tx(
        json!({ "type": "expense", "accountId": section, "categoryId": household(),
                   "amount": usd("12,50"), "date": "2026-12-01" }),
    );
    env.tx(purchase(&section, usd, "300", 3, "100", "2026-11-25"));

    let report = env.upcoming(30);
    let items = report["items"].as_array().unwrap();
    assert_eq!(
        rows(items),
        [
            row("card_due", "2027-01-05", "Visa USD — pago"),
            row("installment", "2027-01-05", "Refrigerador 1 de 3"),
        ]
    );
    for i in items {
        assert_eq!(i["accountId"], section.as_str());
        assert_eq!(i["cardId"], card.as_str());
    }
    assert_eq!(items[0]["billed"]["currency"], "USD");
    assert_eq!(items[0]["billed"]["minor"], "11250");
    assert_eq!(items[1]["paymentListed"], true);
    assert_eq!(
        report["excluded"],
        json!([{ "currency": "USD", "count": 2 }])
    );
    assert_eq!(report["converted"], json!([]));
}

/// AC5 — "Incluida en el pago de {tarjeta}": a cuota says whether its card's payment is in
/// the list. The next payment (15 Dec) is listed; January's cuota (15 Jan) is not part of it.
/// A card with nothing billed lists no payment, so its cuota is not included in one.
#[test]
fn ac5_a_cuota_says_whether_its_cards_payment_is_listed() {
    let mut env = Env::new("2026-12-10");
    // Statement 1, due 15: the closed cycle (2 Nov–1 Dec) is due 15 Dec, still ahead.
    let visa = env.card("Visa", "CLP", json!({ "statementDay": 1, "dueDay": 15 }));
    env.tx(purchase(&visa, clp, "300.000", 3, "100.000", "2026-11-20"));
    // A card whose only cuota is covered by a payment in its cycle: billed 0.
    let master = env.card("Master", "CLP", json!({ "statementDay": 1, "dueDay": 15 }));
    env.tx(named_purchase(
        &master,
        clp,
        "200.000",
        2,
        "100.000",
        "2026-11-20",
        "Lavadora",
    ));
    env.tx(
        json!({ "type": "transfer", "fromAccountId": env.checking, "toAccountId": master,
                   "amount": clp("100.000"), "date": "2026-11-25" }),
    );

    let items = env.items(40);
    let names = rows(&items);
    assert_eq!(
        names,
        [
            row("card_due", "2026-12-15", "Visa — pago"),
            row("installment", "2026-12-15", "Lavadora 1 de 2"),
            row("installment", "2026-12-15", "Refrigerador 1 de 3"),
            row("installment", "2027-01-15", "Lavadora 2 de 2"),
            row("installment", "2027-01-15", "Refrigerador 2 de 3"),
        ]
    );
    let listed = |i: &Value| {
        (
            i["accountId"].as_str() == Some(visa.as_str()),
            i["paymentListed"].as_bool(),
        )
    };
    assert_eq!(items[0]["billed"]["minor"], "100000");
    assert_eq!(listed(&items[1]), (false, Some(false)));
    assert_eq!(listed(&items[2]), (true, Some(true)));
    assert_eq!(listed(&items[3]), (false, Some(false)));
    assert_eq!(listed(&items[4]), (true, Some(false)));
}

/// AC6 — `days` is 1–366: 0 and 367 are refused on `days`; the horizon's last day counts.
#[test]
fn ac6_days_bounds() {
    let mut env = Env::new("2026-12-10");
    for days in [0, 367] {
        let e = env.err("report_upcoming", json!({ "query": { "days": days } }));
        assert_eq!(e.code, ErrorCode::Validation, "{days}");
        assert!(
            e.fields.as_ref().is_some_and(|f| f.contains_key("days")),
            "{days} {e}"
        );
    }
    let mut on_11 = rent(&env, "2026-12-11");
    on_11["recurrence"] = monthly(11);
    env.rule(on_11);
    assert_eq!(
        rows(&env.items(1)),
        [row("occurrence", "2026-12-11", "Arriendo")]
    );
    // 11 Dec 2026 … 11 Dec 2027, both ends included.
    assert_eq!(env.items(366).len(), 13);
    env.app.set_today(Some("2026-12-09")).unwrap();
    assert!(env.items(1).is_empty());
}

/// AC7 — a rule pending since 1990 does not enumerate its whole past: each rule lists at most
/// 100 occurrences, the oldest (the one to settle first) first.
#[test]
fn ac7_a_rule_pending_for_decades_lists_at_most_100_occurrences() {
    let mut env = Env::new("2026-12-10");
    env.rule(json!({
        "name": "Diario", "kind": "subscription",
        "template": { "type": "expense", "accountId": env.checking, "categoryId": household() },
        "recurrence": { "freq": "weekly", "interval": 1 }, "startDate": "1990-01-01"
    }));
    let items = env.items(30);
    assert_eq!(items.len(), 100);
    assert_eq!(items[0]["date"], "1990-01-01");
    assert_eq!(items[0]["actionable"], true);
    assert_eq!(items[99]["date"], "1991-11-25");
    assert!(items.iter().all(|i| i["overdue"] == true));
}

/// AC8 (tyr round 1, F4) — a recurring rule in another currency than the base is listed in its
/// own currency, unconverted, and counted in `excluded` with the base items left out.
#[test]
fn ac8_a_usd_recurring_rule_is_counted_in_excluded() {
    let mut env = Env::new("2026-12-10");
    let dollars =
        env.account(json!({ "name": "Cuenta USD", "kind": "checking", "currency": "USD" }));
    env.rule(json!({
        "name": "Hosting", "kind": "subscription",
        "template": { "type": "expense", "accountId": dollars, "categoryId": household() },
        "recurrence": monthly(15), "startDate": "2026-12-15",
        "amount": { "mode": "exact", "amount": usd("12,00") }
    }));
    env.rule(rent(&env, "2026-12-05"));
    let report = env.upcoming(30);
    let items = report["items"].as_array().unwrap();
    assert_eq!(
        rows(items),
        [
            row("occurrence", "2026-12-05", "Arriendo"),
            row("occurrence", "2026-12-15", "Hosting"),
            row("occurrence", "2027-01-05", "Arriendo"),
        ]
    );
    assert_eq!(items[1]["currency"], "USD");
    assert_eq!(items[1]["expected"]["amount"]["currency"], "USD");
    assert_eq!(items[1]["expected"]["amount"]["minor"], "1200");
    assert_eq!(
        report["excluded"],
        json!([{ "currency": "USD", "count": 1 }])
    );
    assert_eq!(report["converted"], json!([]));
}
