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
            row("card_due", "2026-12-05", "Visa — pago"),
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
    assert_eq!(overdue, [true, true, true, false, false, false, false]);
    // The salary carries its window and its expected range.
    assert_eq!(items[3]["windowEnd"], "2026-12-13");
    assert_eq!(items[3]["expected"]["mode"], "approximate");
    assert_eq!(items[0]["expected"]["amount"]["minor"], "650000");
    // 1 de 6 was never paid: overdue (X-116).
    assert_eq!(items[2]["leftToPay"]["minor"], "104500");
    // The card bills the open cycle's purchase and January's cuota (DEC-102 Q4).
    assert_eq!(items[6]["billed"]["minor"], "154500");
    assert_eq!(items[6]["leftToPay"]["minor"], "154500");
    assert_eq!(items[6]["cardId"], card_id.as_str());
    assert_eq!(items[7]["amount"]["minor"], "104500");
    assert_eq!(items[7]["cardId"], card_id.as_str());
    assert_eq!(items[7]["paymentListed"], true);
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

// ──────────────── P1b: left to pay (DEC-126 item 1, Q-report-upcoming-3 → B) ────────────────
// The card-due item carries left to pay = the closed statement's billed less the payments dated
// after its statement date up to today, floored at 0; at 0 it is not listed. Card 20/5: the
// cycle 21 Oct–20 Nov is due 5 Dec. Build plan: `artifacts/upcoming-left-to-pay.agent-brief.md`.

fn pay(env: &mut Env, to: &str, amount: Value, date: &str) {
    let from = env.checking.clone();
    env.tx(
        json!({ "type": "transfer", "fromAccountId": from, "toAccountId": to,
                   "amount": amount, "date": date }),
    );
}

fn card_dues(items: &[Value]) -> Vec<&Value> {
    items.iter().filter(|i| i["type"] == "card_due").collect()
}

/// A statement billed 50.000 on a 20/5 card, today 3 Dec.
fn billed_statement() -> (Env, String) {
    let mut env = Env::new("2026-12-03");
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    env.tx(
        json!({ "type": "expense", "accountId": card, "categoryId": household(),
                   "amount": clp("50.000"), "date": "2026-11-01" }),
    );
    (env, card)
}

/// P1b AC1 — P1's probe: the statement paid in full on 2 Dec, before its 5 Dec due date, is
/// no longer listed.
#[test]
fn p1b_ac1_a_statement_paid_before_its_due_date_is_not_listed() {
    let (mut env, card) = billed_statement();
    let before = env.items(30);
    assert_eq!(card_dues(&before).len(), 1, "billed and unpaid: listed");
    assert_eq!(card_dues(&before)[0]["leftToPay"]["minor"], "50000");
    pay(&mut env, &card, clp("50.000"), "2026-12-02");
    assert_eq!(card_dues(&env.items(30)), Vec::<&Value>::new());
}

/// P1b AC2 — a partial payment after the statement date leaves the remainder to pay; billed
/// stays what the statement asked for.
#[test]
fn p1b_ac2_a_partial_payment_leaves_the_remainder() {
    let (mut env, card) = billed_statement();
    pay(&mut env, &card, clp("20.000"), "2026-12-02");
    let items = env.items(30);
    let dues = card_dues(&items);
    assert_eq!(dues.len(), 1);
    assert_eq!(dues[0]["date"], "2026-12-05");
    assert_eq!(dues[0]["leftToPay"]["minor"], "30000");
    assert_eq!(dues[0]["leftToPay"]["currency"], "CLP");
    assert_eq!(dues[0]["billed"]["minor"], "50000");
}

/// P1b AC3 — a cuota whose card payment is paid in full is not "included in" a listed payment.
#[test]
fn p1b_ac3_a_cuota_is_not_included_in_a_payment_that_is_gone() {
    let mut env = Env::new("2026-12-03");
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    // Bought 2 Nov, in the cycle due 5 Dec: 1 de 3 is billed in that statement.
    env.tx(purchase(&card, clp, "300.000", 3, "100.000", "2026-11-02"));
    let before = env.items(20);
    assert_eq!(
        rows(&before),
        [
            row("card_due", "2026-12-05", "Visa — pago"),
            row("installment", "2026-12-05", "Refrigerador 1 de 3"),
        ]
    );
    assert_eq!(before[1]["paymentListed"], true);

    pay(&mut env, &card, clp("100.000"), "2026-12-01");
    let after = env.items(20);
    assert_eq!(
        rows(&after),
        [row("installment", "2026-12-05", "Refrigerador 1 de 3")]
    );
    assert_eq!(after[0]["paymentListed"], false);
}

/// P1b AC4 — a payment dated after today has not been made yet: it does not lower left to pay.
#[test]
fn p1b_ac4_a_payment_dated_after_today_does_not_count() {
    let (mut env, card) = billed_statement();
    pay(&mut env, &card, clp("50.000"), "2026-12-04");
    let items = env.items(30);
    let dues = card_dues(&items);
    assert_eq!(dues.len(), 1);
    assert_eq!(dues[0]["leftToPay"]["minor"], "50000");
}

/// P1b AC5 — a linked USD section follows the same rule in its own currency, unconverted.
#[test]
fn p1b_ac5_a_linked_usd_section_pays_down_in_usd() {
    let mut env = Env::new("2026-12-03");
    let section = env.card("Visa USD", "USD", json!({}));
    env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5, "linkedAccountId": section }),
    );
    let dollars =
        env.account(json!({ "name": "Cuenta USD", "kind": "checking", "currency": "USD" }));
    env.tx(
        json!({ "type": "expense", "accountId": section, "categoryId": household(),
                   "amount": usd("100,00"), "date": "2026-11-10" }),
    );
    env.tx(
        json!({ "type": "transfer", "fromAccountId": dollars, "toAccountId": section,
                   "amount": usd("40,00"), "date": "2026-11-25" }),
    );
    let report = env.upcoming(30);
    let items = report["items"].as_array().unwrap();
    let dues = card_dues(items);
    assert_eq!(dues.len(), 1);
    assert_eq!(dues[0]["accountId"], section.as_str());
    assert_eq!(dues[0]["leftToPay"]["currency"], "USD");
    assert_eq!(dues[0]["leftToPay"]["minor"], "6000");
    assert_eq!(dues[0]["billed"]["minor"], "10000");
    assert_eq!(
        report["excluded"],
        json!([{ "currency": "USD", "count": 1 }])
    );

    env.tx(
        json!({ "type": "transfer", "fromAccountId": dollars, "toAccountId": section,
                   "amount": usd("60,00"), "date": "2026-12-01" }),
    );
    let report = env.upcoming(30);
    assert_eq!(
        card_dues(report["items"].as_array().unwrap()),
        Vec::<&Value>::new()
    );
    assert_eq!(report["excluded"], json!([]));
}

// ──────────────── P1c: a payment pays the oldest unpaid statement first (DEC-132) ────────────────
// Card 20/5: the cycle 21 Oct–20 Nov is due 5 Dec, the cycle 21 Nov–20 Dec is due 5 Jan.

fn spend(env: &mut Env, card: &str, amount: Value, date: &str) {
    env.tx(
        json!({ "type": "expense", "accountId": card, "categoryId": household(),
                   "amount": amount, "date": date }),
    );
}

/// `(closed billed, open billed, used)` of a card as of `date`, in minor units.
fn figures(env: &mut Env, card: &str, date: &str) -> (i64, i64, i64) {
    let s = env.ok(
        "card_summary",
        json!({ "query": { "accountId": card, "asOf": date } }),
    );
    let minor = |v: &Value| v["minor"].as_str().unwrap().parse().unwrap();
    (
        minor(&s["closed"]["billed"]),
        minor(&s["open"]["billed"]),
        minor(&s["used"]),
    )
}

/// `(due date, left to pay)` of each card payment listed.
fn left(env: &mut Env) -> Vec<(String, i64)> {
    let items = env.items(30);
    card_dues(&items)
        .iter()
        .map(|d| {
            (
                d["date"].as_str().unwrap().to_owned(),
                d["leftToPay"]["minor"].as_str().unwrap().parse().unwrap(),
            )
        })
        .collect()
}

/// 50.000 billed on 20 Nov and 30.000 bought on 8 Dec, seen on 10 Dec.
fn two_statements() -> (Env, String) {
    let (mut env, card) = billed_statement();
    spend(&mut env, &card, clp("30.000"), "2026-12-08");
    env.app.set_today(Some("2026-12-10")).unwrap();
    (env, card)
}

/// P1c AC1 — X-111's probe: the payment that settled the closed statement does not lower the
/// open cycle too.
#[test]
fn p1c_ac1_a_payment_of_the_closed_statement_does_not_lower_the_open_cycle() {
    let (mut env, card) = two_statements();
    pay(&mut env, &card, clp("50.000"), "2026-12-02");
    assert_eq!(
        figures(&mut env, &card, "2026-12-10"),
        (50_000, 30_000, 30_000)
    );
    assert_eq!(left(&mut env), [("2027-01-05".into(), 30_000)]);
}

/// P1c AC2 — a partial payment: the remainder stays on the closed statement.
#[test]
fn p1c_ac2_a_partial_payment_leaves_the_open_cycle_whole() {
    let (mut env, card) = two_statements();
    pay(&mut env, &card, clp("20.000"), "2026-12-02");
    assert_eq!(
        figures(&mut env, &card, "2026-12-10"),
        (50_000, 30_000, 60_000)
    );
    // On 10 Dec the 30.000 still owed of November is overdue, on its own date (X-116).
    assert_eq!(
        left(&mut env),
        [("2026-12-05".into(), 30_000), ("2027-01-05".into(), 30_000)]
    );
    env.app.set_today(Some("2026-12-03")).unwrap();
    assert_eq!(left(&mut env), [("2026-12-05".into(), 30_000)]);
}

/// P1c AC3 — an overpayment: only the excess lowers the open cycle.
#[test]
fn p1c_ac3_only_the_excess_of_an_overpayment_lowers_the_open_cycle() {
    let (mut env, card) = two_statements();
    pay(&mut env, &card, clp("60.000"), "2026-12-02");
    assert_eq!(
        figures(&mut env, &card, "2026-12-10"),
        (50_000, 20_000, 20_000)
    );
    assert_eq!(left(&mut env), [("2027-01-05".into(), 20_000)]);
}

/// P1c AC4 — October's bill paid inside November's cycle does not lower November's.
#[test]
fn p1c_ac4_a_payment_of_the_statement_before_does_not_lower_the_closed_one() {
    let (mut env, card) = billed_statement();
    spend(&mut env, &card, clp("40.000"), "2026-10-10");
    pay(&mut env, &card, clp("40.000"), "2026-11-03");
    assert_eq!(figures(&mut env, &card, "2026-12-03"), (50_000, 0, 50_000));
    assert_eq!(left(&mut env), [("2026-12-05".into(), 50_000)]);
}

/// P1c AC5 — a payment dated after today is not applied to any cycle before its date.
#[test]
fn p1c_ac5_a_future_payment_is_not_applied_early() {
    let (mut env, card) = two_statements();
    pay(&mut env, &card, clp("80.000"), "2026-12-11");
    assert_eq!(
        figures(&mut env, &card, "2026-12-10"),
        (50_000, 30_000, 80_000)
    );
    assert_eq!(
        left(&mut env),
        [("2026-12-05".into(), 50_000), ("2027-01-05".into(), 30_000)]
    );
    assert_eq!(figures(&mut env, &card, "2026-12-11"), (50_000, 0, 0));
}

/// P1c AC6 — each currency section allocates its own payments.
#[test]
fn p1c_ac6_a_linked_section_allocates_in_its_own_currency() {
    let mut env = Env::new("2026-12-10");
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5, "linkedAccountId": section }),
    );
    let dollars =
        env.account(json!({ "name": "Cuenta USD", "kind": "checking", "currency": "USD" }));
    spend(&mut env, &card, clp("50.000"), "2026-11-01");
    spend(&mut env, &card, clp("30.000"), "2026-12-08");
    spend(&mut env, &section, usd("100,00"), "2026-11-01");
    spend(&mut env, &section, usd("20,00"), "2026-12-08");
    env.tx(
        json!({ "type": "transfer", "fromAccountId": dollars, "toAccountId": section,
                   "amount": usd("105,00"), "date": "2026-12-02" }),
    );
    let s = env.ok("card_summary", json!({ "query": { "accountId": card } }));
    assert_eq!(s["closed"]["billed"]["minor"], "50000");
    assert_eq!(s["open"]["billed"]["minor"], "30000");
    assert_eq!(s["linked"]["closed"]["billed"]["minor"], "10000");
    assert_eq!(s["linked"]["open"]["billed"]["minor"], "1500");
    assert_eq!(s["linked"]["open"]["billed"]["currency"], "USD");
}

/// P1c AC7 — the installments due in a statement are paid with it, before the next cycle.
#[test]
fn p1c_ac7_a_payment_covers_the_statements_installments_first() {
    let mut env = Env::new("2026-12-10");
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    // 1 de 3 is due 5 Dec, 2 de 3 on 5 Jan.
    env.tx(purchase(&card, clp, "300.000", 3, "100.000", "2026-11-02"));
    pay(&mut env, &card, clp("120.000"), "2026-12-02");
    assert_eq!(
        figures(&mut env, &card, "2026-12-10"),
        (100_000, 80_000, 180_000)
    );
    assert_eq!(left(&mut env), [("2027-01-05".into(), 80_000)]);
}

/// P1c AC8 — a statement overpaid before it closed bills 0 and the rest reaches the next cycle;
/// a credit past the open cycle's charges shows there, negative (Q-3).
#[test]
fn p1c_ac8_a_credit_moves_on_and_shows_on_the_open_cycle() {
    let (mut env, card) = two_statements();
    pay(&mut env, &card, clp("70.000"), "2026-11-10");
    assert_eq!(figures(&mut env, &card, "2026-12-10"), (0, 10_000, 10_000));
    pay(&mut env, &card, clp("40.000"), "2026-12-09");
    assert_eq!(
        figures(&mut env, &card, "2026-12-10"),
        (0, -30_000, -30_000)
    );
    assert_eq!(left(&mut env), []);
}

/// P1c AC9 — debt from before the closed statement is paid first: an opening balance and a past
/// installment, both overdue in one row on the oldest one's due date (X-116).
#[test]
fn p1c_ac9_older_debt_is_paid_before_the_closed_statement() {
    let mut env = Env::new("2026-12-03");
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5,
                "openingBalance": { "amount": clp("-40.000"), "date": "2026-09-01" } }),
    );
    // Bought 10 Oct: 1 de 3 was due 5 Nov, 2 de 3 is in the statement due 5 Dec.
    env.tx(purchase(&card, clp, "30.000", 3, "10.000", "2026-10-10"));
    spend(&mut env, &card, clp("50.000"), "2026-11-01");
    assert_eq!(
        left(&mut env),
        [("2026-10-05".into(), 50_000), ("2026-12-05".into(), 60_000)]
    );
    // 40.000 opening + 10.000 past installment, then 5.000 of the closed statement.
    pay(&mut env, &card, clp("55.000"), "2026-12-02");
    assert_eq!(left(&mut env), [("2026-12-05".into(), 55_000)]);
    assert_eq!(
        figures(&mut env, &card, "2026-12-03"),
        (60_000, 10_000, 65_000)
    );
}

/// The card payments listed, overdue or not: `(due date, billed, left to pay)`.
fn payments(env: &mut Env, overdue: bool) -> Vec<(String, i64, i64)> {
    let items = env.items(30);
    card_dues(&items)
        .iter()
        .filter(|d| d["overdue"] == json!(overdue))
        .map(|d| {
            let minor = |k: &str| d[k]["minor"].as_str().unwrap().parse().unwrap();
            (
                d["date"].as_str().unwrap().to_owned(),
                minor("billed"),
                minor("leftToPay"),
            )
        })
        .collect()
}
/// The one next payment listed.
fn due(env: &mut Env) -> (String, i64, i64) {
    let mut next = payments(env, false);
    assert_eq!(next.len(), 1, "{next:?}");
    next.remove(0)
}
/// The one overdue payment listed, if any.
fn overdue(env: &mut Env) -> Option<(String, i64, i64)> {
    let mut late = payments(env, true);
    assert!(late.len() <= 1, "{late:?}");
    late.pop()
}

/// P1c AC11 — 100.000 due in November was never paid and the statement due 5 Dec bills 285.000.
/// Each has its own row and they add up to the 385.000 owed (X-116, in place of DEC-133).
#[test]
fn p1c_ac11_older_unpaid_debt_is_overdue_and_not_in_the_next_payment() {
    let mut env = Env::new("2026-12-03");
    let card = env.card("Visa", "CLP", json!({ "statementDay": 25, "dueDay": 5 }));
    // 1 de 3 was due 5 Nov.
    env.tx(named_purchase(
        &card,
        clp,
        "300.000",
        3,
        "100.000",
        "2026-10-10",
        "Pasajes",
    ));
    // The statement due 5 Dec: 80.000 + 105.000 + Pasajes 2 de 3.
    spend(&mut env, &card, clp("80.000"), "2026-11-10");
    env.tx(purchase(&card, clp, "630.000", 6, "105.000", "2026-11-20"));
    let on = |left| ("2026-12-05".to_owned(), 285_000, left);
    assert_eq!(due(&mut env), on(285_000));
    assert_eq!(
        overdue(&mut env),
        Some(("2026-11-05".into(), 100_000, 100_000))
    );
    pay(&mut env, &card, clp("200.000"), "2026-12-02");
    assert_eq!(due(&mut env), on(185_000));
    assert_eq!(overdue(&mut env), None);
    pay(&mut env, &card, clp("85.000"), "2026-12-03");
    assert_eq!(due(&mut env), on(100_000));
    // Still listed, so its cuotas are still included in it; the last 100.000 settles it.
    let listed = |env: &mut Env| -> Vec<Value> {
        env.items(20)
            .iter()
            .filter(|i| i["type"] == "installment")
            .map(|i| i["paymentListed"].clone())
            .collect()
    };
    assert_eq!(listed(&mut env), [true, true]);
    pay(&mut env, &card, clp("100.000"), "2026-12-03");
    assert_eq!(left(&mut env), []);
    assert_eq!(listed(&mut env), [false, false]);
}

/// P1c AC12, X-116 — a statement whose due date passed unpaid has its own overdue row, first in
/// the list, until it is paid; a part payment lowers it and not the next payment.
#[test]
fn p1c_ac12_an_overdue_statement_has_its_own_row_until_it_is_paid() {
    let (mut env, card) = two_statements();
    let next = ("2027-01-05".to_owned(), 30_000, 30_000);
    assert_eq!(due(&mut env), next);
    assert_eq!(
        overdue(&mut env),
        Some(("2026-12-05".into(), 50_000, 50_000))
    );
    assert_eq!(env.items(30)[0]["overdue"], true);
    // Outside the horizon the next payment is not listed; what is overdue always is.
    assert_eq!(payments(&mut env, true).len(), 1);
    let soon = env.items(1);
    assert_eq!(rows(&soon), [row("card_due", "2026-12-05", "Visa — pago")]);
    pay(&mut env, &card, clp("20.000"), "2026-12-08");
    assert_eq!(due(&mut env), next);
    assert_eq!(
        overdue(&mut env),
        Some(("2026-12-05".into(), 50_000, 30_000))
    );
    pay(&mut env, &card, clp("30.000"), "2026-12-09");
    assert_eq!(due(&mut env), next);
    assert_eq!(overdue(&mut env), None);
}

/// X-116 — a statement is due through its due date and overdue the day after.
#[test]
fn x116_a_statement_is_overdue_from_the_day_after_its_due_date() {
    let (mut env, _) = billed_statement();
    env.app.set_today(Some("2026-12-05")).unwrap();
    assert_eq!(due(&mut env), ("2026-12-05".into(), 50_000, 50_000));
    assert_eq!(overdue(&mut env), None);
    env.app.set_today(Some("2026-12-06")).unwrap();
    assert_eq!(payments(&mut env, false), []);
    assert_eq!(
        overdue(&mut env),
        Some(("2026-12-05".into(), 50_000, 50_000))
    );
}

/// X-116 — several unpaid statements are one row: the oldest unpaid due date, all the debt. As
/// payments cover the oldest, the row moves on to the next unpaid statement's date.
#[test]
fn x116_several_overdue_statements_are_one_row_on_the_oldest_unpaid_date() {
    let mut env = Env::new("2026-12-10");
    let card = env.card("Visa", "CLP", json!({ "statementDay": 20, "dueDay": 5 }));
    spend(&mut env, &card, clp("10.000"), "2026-09-10");
    spend(&mut env, &card, clp("20.000"), "2026-10-10");
    spend(&mut env, &card, clp("40.000"), "2026-11-10");
    assert_eq!(
        overdue(&mut env),
        Some(("2026-10-05".into(), 10_000, 70_000))
    );
    pay(&mut env, &card, clp("10.000"), "2026-12-08");
    assert_eq!(
        overdue(&mut env),
        Some(("2026-11-05".into(), 20_000, 60_000))
    );
    pay(&mut env, &card, clp("25.000"), "2026-12-09");
    assert_eq!(
        overdue(&mut env),
        Some(("2026-12-05".into(), 40_000, 35_000))
    );
    assert_eq!(payments(&mut env, false), []);
}

/// X-116 — a card and its USD section are overdue each in its own currency.
#[test]
fn x116_a_linked_section_has_its_own_overdue_row() {
    let mut env = Env::new("2026-12-10");
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5, "linkedAccountId": section }),
    );
    spend(&mut env, &card, clp("50.000"), "2026-11-01");
    spend(&mut env, &section, usd("30"), "2026-10-01");
    let report = env.upcoming(30);
    let items = report["items"].as_array().unwrap();
    assert_eq!(
        rows(items),
        [
            row("card_due", "2026-11-05", "Visa USD — pago"),
            row("card_due", "2026-12-05", "Visa — pago"),
        ]
    );
    assert!(items.iter().all(|i| i["overdue"] == true));
    assert!(items.iter().all(|i| i["cardId"] == json!(card)));
    assert_eq!(items[0]["leftToPay"]["currency"], "USD");
}

/// P1c AC13 — a statement that bills nothing itself is not listed; the older debt is, overdue.
#[test]
fn p1c_ac13_a_statement_at_zero_is_not_listed_and_older_debt_is_overdue() {
    let mut env = Env::new("2026-12-03");
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5,
                "openingBalance": { "amount": clp("-40.000"), "date": "2026-09-01" } }),
    );
    assert_eq!(payments(&mut env, false), []);
    assert_eq!(
        overdue(&mut env),
        Some(("2026-10-05".into(), 40_000, 40_000))
    );
    pay(&mut env, &card, clp("40.000"), "2026-12-02");
    assert_eq!(left(&mut env), []);
}

/// P1c AC14 — an archived card is not listed, neither its payment nor its cuotas (DEC-135): no
/// payment to it can be recorded. What it owes still counts everywhere else.
#[test]
fn p1c_ac14_an_archived_card_is_not_listed() {
    let (mut env, card) = two_statements();
    env.tx(purchase(&card, clp, "300.000", 3, "100.000", "2026-12-01"));
    let worth = json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "household" } });
    let before = (
        figures(&mut env, &card, "2026-12-10"),
        env.ok("report_net_worth", worth.clone()),
    );
    // Net worth holds the debt: 50.000 + 30.000 + 3 × 100.000.
    assert_eq!(before.1["points"][0]["liabilities"]["minor"], "380000");
    assert_eq!(
        rows(&env.items(30)),
        [
            row("card_due", "2026-12-05", "Visa — pago"),
            row("card_due", "2027-01-05", "Visa — pago"),
            row("installment", "2027-01-05", "Refrigerador 1 de 3"),
        ]
    );
    env.ok("account_archive", json!({ "id": card }));
    assert_eq!(env.items(30), Vec::<Value>::new());
    let after = (
        figures(&mut env, &card, "2026-12-10"),
        env.ok("report_net_worth", worth),
    );
    assert_eq!(after, before);
}

/// P1c AC15 — a card and its linked section are archived one by one: each is listed by its own
/// state, and a live section keeps its archived card's due date.
#[test]
fn p1c_ac15_an_archived_card_or_section_does_not_hide_the_other() {
    let owing = || {
        let mut env = Env::new("2026-12-03");
        let section = env.card("Visa USD", "USD", json!({}));
        let card = env.card(
            "Visa",
            "CLP",
            json!({ "statementDay": 20, "dueDay": 5, "linkedAccountId": section }),
        );
        spend(&mut env, &card, clp("50.000"), "2026-11-01");
        env.tx(purchase(&section, usd, "300", 3, "100", "2026-11-02"));
        (env, card, section)
    };
    let visa = row("card_due", "2026-12-05", "Visa — pago");
    let section_rows = [
        row("card_due", "2026-12-05", "Visa USD — pago"),
        row("installment", "2026-12-05", "Refrigerador 1 de 3"),
    ];

    let (mut env, _, section) = owing();
    assert_eq!(
        rows(&env.items(30)),
        [
            visa.clone(),
            section_rows[0].clone(),
            section_rows[1].clone()
        ]
    );
    env.ok("account_archive", json!({ "id": section }));
    let report = env.upcoming(30);
    assert_eq!(rows(report["items"].as_array().unwrap()), [visa]);
    assert_eq!(report["excluded"], json!([]));

    let (mut env, card, section) = owing();
    let pages = |env: &mut Env| -> Vec<Value> {
        env.items(30).iter().map(|i| i["cardId"].clone()).collect()
    };
    assert_eq!(pages(&mut env), [json!(card), json!(card), json!(card)]);
    env.ok("account_archive", json!({ "id": card }));
    assert_eq!(rows(&env.items(30)), section_rows);
    // X-119: an archived card has no page, so its live section's items open the section's own.
    assert_eq!(pages(&mut env), [json!(section), json!(section)]);
}

/// X-118 — an archived card takes no payment; unarchived, it does, and it is listed again with
/// the debt it had. Its archived USD section stays archived (the owner's ruling, 2026-12-23).
#[test]
fn x118_an_unarchived_card_is_listed_and_paid_again_and_its_section_stays_archived() {
    let mut env = Env::new("2026-12-03");
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "statementDay": 20, "dueDay": 5, "linkedAccountId": section }),
    );
    spend(&mut env, &card, clp("50.000"), "2026-11-01");
    spend(&mut env, &section, usd("30"), "2026-11-01");
    let checking = env.checking.clone();
    let payment = json!({ "input": { "type": "transfer", "fromAccountId": checking,
        "toAccountId": card, "amount": clp("50.000"), "date": "2026-12-03" } });
    env.ok("account_archive", json!({ "id": section }));
    env.ok("account_archive", json!({ "id": card }));
    assert_eq!(env.items(30), Vec::<Value>::new());
    let refused = env.err("tx_create", payment.clone());
    assert_eq!(refused.code, ErrorCode::Validation);
    assert_eq!(
        refused.fields.unwrap()["toAccountId"],
        "errors.field.archived"
    );

    let back = env.ok("account_unarchive", json!({ "id": card }));
    assert_eq!(back["linkedAccountId"], json!(section));
    assert_eq!(
        (back["statementDay"].clone(), back["dueDay"].clone()),
        (json!(20), json!(5))
    );
    let items = env.items(30);
    assert_eq!(rows(&items), [row("card_due", "2026-12-05", "Visa — pago")]);
    assert_eq!(items[0]["leftToPay"]["minor"], "50000");
    let still = env.ok("account_get", json!({ "id": section }));
    assert_eq!(still["account"]["isArchived"], true);
    env.ok("tx_create", payment);
    assert_eq!(env.items(30), Vec::<Value>::new());
}

/// X-118 — a recurring rule is not paused by the archive: posting is refused while its account
/// is archived and works again once it is back, with nothing to turn on.
#[test]
fn x118_a_rule_posts_again_once_its_account_is_unarchived() {
    let mut env = Env::new("2026-12-10");
    let rule = env.rule(rent(&env, "2026-12-05"));
    let checking = env.checking.clone();
    let post = json!({ "input": { "ruleId": rule, "occurrenceDate": "2026-12-05",
                                    "amount": clp("650.000") } });
    env.ok("account_archive", json!({ "id": checking }));
    let refused = env.err("recurring_post", post.clone());
    assert_eq!(refused.code, ErrorCode::Validation);
    assert_eq!(
        refused.fields.unwrap()["accountId"],
        "errors.field.archived"
    );
    env.ok("account_unarchive", json!({ "id": checking }));
    env.ok("recurring_post", post);
}

// ───────────── P1d: a statement has its own due month in a short month (X-115) ─────────────

/// A card whose statement (30) and due (31) days both fall on the last day of a short month.
fn card_30_31(today: &str) -> (Env, String) {
    let mut env = Env::new(today);
    let card = env.card("Visa", "CLP", json!({ "statementDay": 30, "dueDay": 31 }));
    (env, card)
}

/// One installment of 20.000 due in February 2027 and one of 70.000 due in March.
fn february_and_march_installments(today: &str) -> (Env, String) {
    let (mut env, card) = card_30_31(today);
    for (amount, month) in [("20.000", "2027-02"), ("70.000", "2027-03")] {
        let mut input = purchase(&card, clp, amount, 1, amount, "2027-01-10");
        input["firstDueMonth"] = json!(month);
        env.tx(input);
    }
    (env, card)
}

/// `(statement date, due date, billed)` of the last cycle closed before `date`.
fn closed(env: &mut Env, card: &str, date: &str) -> (String, String, i64) {
    let s = env.ok(
        "card_summary",
        json!({ "query": { "accountId": card, "asOf": date } }),
    );
    let c = &s["closed"];
    (
        c["to"].as_str().unwrap().to_owned(),
        c["dueDate"].as_str().unwrap().to_owned(),
        c["billed"]["minor"].as_str().unwrap().parse().unwrap(),
    )
}

/// P1d AC1 — X-115: each installment is billed by one statement.
#[test]
fn p1d_ac1_each_installment_is_billed_by_its_own_statement() {
    let (mut env, card) = february_and_march_installments("2027-04-01");
    assert_eq!(
        closed(&mut env, &card, "2027-03-01"),
        ("2027-02-28".into(), "2027-02-28".into(), 20_000)
    );
    assert_eq!(
        closed(&mut env, &card, "2027-03-31"),
        ("2027-03-30".into(), "2027-03-31".into(), 70_000)
    );
}

/// P1d AC2 — Próximos lists February's payment through its due date, then as overdue (X-116).
#[test]
fn p1d_ac2_the_short_months_payment_is_listed_through_its_due_date() {
    let (mut env, _) = february_and_march_installments("2027-02-27");
    for today in ["2027-02-27", "2027-02-28"] {
        env.app.set_today(Some(today)).unwrap();
        assert_eq!(due(&mut env), ("2027-02-28".into(), 20_000, 20_000));
        let february = env.items(1);
        let cuota = february.iter().find(|i| i["type"] == "installment");
        assert_eq!(cuota.unwrap()["date"], "2027-02-28");
        assert_eq!(cuota.unwrap()["paymentListed"], true);
    }
    env.app.set_today(Some("2027-03-01")).unwrap();
    assert_eq!(due(&mut env), ("2027-03-31".into(), 70_000, 70_000));
    assert_eq!(
        overdue(&mut env),
        Some(("2027-02-28".into(), 20_000, 20_000))
    );
}

/// P1d AC3 — a 30-day month; and a payment made on the due date settles it.
#[test]
fn p1d_ac3_a_30_day_month_closes_and_is_due_on_its_last_day() {
    let (mut env, card) = card_30_31("2027-04-29");
    spend(&mut env, &card, clp("100.000"), "2027-04-10");
    for today in ["2027-04-29", "2027-04-30"] {
        env.app.set_today(Some(today)).unwrap();
        assert_eq!(due(&mut env), ("2027-04-30".into(), 100_000, 100_000));
    }
    env.app.set_today(Some("2027-05-01")).unwrap();
    assert_eq!(payments(&mut env, false), []);
    assert_eq!(
        overdue(&mut env),
        Some(("2027-04-30".into(), 100_000, 100_000))
    );
    env.app.set_today(Some("2027-04-30")).unwrap();
    pay(&mut env, &card, clp("100.000"), "2027-04-30");
    assert_eq!(left(&mut env), []);
    env.app.set_today(Some("2027-05-01")).unwrap();
    assert_eq!(left(&mut env), []);
}

/// P1d AC4 — a new purchase starts in the month of the cycle it falls in, and that cycle
/// bills it.
#[test]
fn p1d_ac4_a_purchase_in_the_short_month_is_first_due_in_it() {
    let (mut env, card) = card_30_31("2027-04-01");
    let mut first_due = |date: &str| {
        let preview = env.ok(
            "installment_plan_preview",
            json!({ "input": { "accountId": card, "price": clp("60.000"), "installments": 2,
                               "installmentAmount": clp("30.000"), "date": date } }),
        );
        preview["schedule"][0]["dueMonth"].clone()
    };
    assert_eq!(first_due("2027-02-10"), "2027-02");
    assert_eq!(first_due("2027-02-28"), "2027-02");
    assert_eq!(first_due("2027-03-01"), "2027-03");
    env.tx(purchase(&card, clp, "60.000", 2, "30.000", "2027-02-10"));
    assert_eq!(closed(&mut env, &card, "2027-03-01").2, 30_000);
    assert_eq!(closed(&mut env, &card, "2027-03-31").2, 30_000);
    assert_eq!(closed(&mut env, &card, "2027-05-01").2, 0);
}

/// P1d AC5 — a plan the old rule stored a month later (bought in February, first due in March)
/// keeps its months, and each installment is billed once.
#[test]
fn p1d_ac5_a_plan_stored_by_the_old_rule_is_billed_once_per_installment() {
    let (mut env, card) = card_30_31("2027-06-01");
    let mut input = purchase(&card, clp, "50.000", 2, "25.000", "2027-02-10");
    input["firstDueMonth"] = json!("2027-03");
    env.tx(input);
    let billed: Vec<i64> = ["2027-03-01", "2027-03-31", "2027-05-01", "2027-05-31"]
        .iter()
        .map(|on| closed(&mut env, &card, on).2)
        .collect();
    assert_eq!(billed, [0, 25_000, 25_000, 0]);
}
