//! JRN-200, M3's done-when ("a month of shared expenses — 50/50, %, fixed, one with a friend
//! outside the household — yields a correct, exact who-owes-whom; recording the settlement
//! zeroes it; Personal / Household / Combined give the documented totals"), end to end through
//! the HTTP shell on a real database file.
//!
//! A household in CLP: me ("Yo", the creator) and my partner ("Pareja", added on this Mac,
//! DEC-200 Q1); my checking A, the partner's checking B and the household's "Cuenta común" H.
//! November 2026: rent 50/50, a supermarket bill split 60/40 that the partner paid, a
//! restaurant split by fixed amounts, a 3-way streaming bill with a friend ("Amigo", outside
//! the household), an expense on H attributed to the partner, an unshared expense of mine, and
//! a recurring 3-way rule with the friend whose equal weights post as an equal split
//! (DEC-264). Then settle-up, the lenses' report totals and net worth, the settlement that
//! zeroes the balance, the friend's reimbursement, a reopen, and the Mío list.
//!
//! "Today" is fixed at 2026-12-03 with `App::set_today`, as in JRN-3; every other step is an
//! HTTP request to [`crate::router`]. The partner's own Personal lens cannot be opened on this
//! Mac before pairing (ADR-0015), so the partner's side is computed by hand from the inputs
//! (N-207). Every expected amount is worked out by hand in the comments from the inputs, with
//! `Money::allocate`'s rule: each part is ⌊total × w / Σw⌋, the units left go one by one to the
//! largest remainders, ties to the earliest position, and the payer is moved first (DEC-200
//! Q3). All data is synthetic (CLAUDE.md rule 7).

use std::collections::BTreeMap;

use axum::Router;
use mr_krabs_core::seed::seed_id;
use serde_json::{Value, json};

use crate::journey_support::{TempDir, clp, minor, post, serve_on, str_of};

const TODAY: &str = "2026-12-03";
const NOV: &str = "2026-11";
/// November's index in `budget_matrix` (January = 0).
const NOV_I: usize = 10;
/// The lenses, in the order [`lens_totals`] answers them.
const LENSES: [&str; 3] = ["combined", "household", "personal"];

/// `tx_create` of an expense; answers the entry as `TxDetailDto`.
async fn expense(app: &Router, fields: Value) -> Value {
    let mut input = json!({ "type": "expense" });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    let created = post(app, "tx_create", json!({ "input": input })).await;
    assert_eq!(created["kind"], "expense");
    created
}

/// A stored split's shares by holder (member or participant id) → (amount, settledEntryId).
fn shares(detail: &Value) -> BTreeMap<String, (i64, Option<String>)> {
    detail["split"]["shares"]
        .as_array()
        .unwrap_or_else(|| panic!("no split in {detail}"))
        .iter()
        .map(|s| {
            let holder = s["memberId"]
                .as_str()
                .or_else(|| s["participantId"].as_str())
                .unwrap()
                .to_owned();
            let settled = s["settledEntryId"].as_str().map(str::to_owned);
            (holder, (minor(&s["amount"]), settled))
        })
        .collect()
}

/// `holder → (amount, unsettled)` for the expected side of [`shares`].
fn open<S: AsRef<str>>(parts: &[(S, i64)]) -> BTreeMap<String, (i64, Option<String>)> {
    parts
        .iter()
        .map(|(h, a)| (h.as_ref().to_owned(), (*a, None)))
        .collect()
}

/// A category's spending in a `report_spending` answer; 0 when it has no row.
fn spent(spending: &Value, category: &str) -> i64 {
    spending["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == category)
        .map_or(0, |r| minor(&r["amount"]))
}

async fn spending(app: &Router, view: &str) -> Value {
    post(
        app,
        "report_spending",
        json!({ "query": { "from": NOV, "to": NOV, "view": view } }),
    )
    .await
}

/// November's expense per lens (combined, household, personal), as three reports give it:
/// `(spending total, cash-flow expense, budget-matrix expense actual)`.
async fn lens_totals(app: &Router) -> Vec<(i64, i64, i64)> {
    let mut out = Vec::new();
    for view in LENSES {
        let s = spending(app, view).await;
        let cf = post(
            app,
            "report_cash_flow",
            json!({ "query": { "from": NOV, "to": NOV, "view": view } }),
        )
        .await;
        let matrix = post(
            app,
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": view } }),
        )
        .await;
        out.push((
            minor(&s["total"]),
            minor(&cf["months"][0]["expense"]),
            minor(&matrix["summary"]["expense"]["months"][NOV_I]["actual"]),
        ));
    }
    out
}

/// What [`lens_totals`] answers when all three reports give `expected[i]` for lens `i`.
fn three(expected: [i64; 3]) -> Vec<(i64, i64, i64)> {
    expected.iter().map(|&e| (e, e, e)).collect()
}

/// Net worth at November's end, per lens (combined, household, personal).
async fn net_worth(app: &Router) -> Vec<i64> {
    let mut out = Vec::new();
    for view in LENSES {
        let nw = post(
            app,
            "report_net_worth",
            json!({ "query": { "from": NOV, "to": NOV, "view": view } }),
        )
        .await;
        let point = &nw["points"][0];
        assert_eq!(point["date"], "2026-11-30");
        out.push(minor(&point["netWorth"]));
    }
    out
}

/// The "Por cobrar" accounts (DEC-201 Q5) by owner → (account, balance).
async fn receivable_accounts(app: &Router) -> BTreeMap<String, (Value, i64)> {
    let list = post(
        app,
        "account_list",
        json!({ "query": { "view": "combined" } }),
    )
    .await;
    list.as_array()
        .unwrap()
        .iter()
        .filter(|s| s["account"]["systemRole"] == "receivable")
        .map(|s| {
            (
                str_of(&s["account"], "ownerMemberId").to_owned(),
                (s["account"].clone(), minor(&s["balance"])),
            )
        })
        .collect()
}

/// `settle_up_summary`'s balances as `(currency, debtor, creditor, amount)`.
fn balances(su: &Value) -> Vec<(String, Option<String>, Option<String>, i64)> {
    su["balances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                str_of(b, "currency").to_owned(),
                b["debtorMemberId"].as_str().map(str::to_owned),
                b["creditorMemberId"].as_str().map(str::to_owned),
                minor(&b["amount"]),
            )
        })
        .collect()
}

/// `settle_up_summary`'s receivables as `(owner, participant, amount, [share ids])`.
fn receivables(su: &Value) -> Vec<(String, String, i64, Vec<String>)> {
    su["receivables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            assert_eq!(r["currency"], "CLP");
            (
                str_of(r, "ownerMemberId").to_owned(),
                str_of(r, "participantId").to_owned(),
                minor(&r["amount"]),
                r["shares"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| str_of(s, "shareId").to_owned())
                    .collect(),
            )
        })
        .collect()
}

/// The id of the share `holder` holds in `detail`.
fn share_id(detail: &Value, holder: &str) -> String {
    detail["split"]["shares"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["memberId"] == holder || s["participantId"] == holder)
        .map(|s| str_of(s, "id").to_owned())
        .unwrap_or_else(|| panic!("{holder} holds no share in {detail}"))
}

#[tokio::test]
async fn jrn200_m3_household_month_over_http_on_a_file_db() {
    let dir = TempDir::new("jrn200");
    let db = dir.0.join("mrkrabs.sqlite");
    let app = serve_on(&db, TODAY);

    let housing = seed_id("expense.fixed.housing");
    let supermarket = seed_id("expense.food.supermarket");
    let restaurants = seed_id("expense.food.restaurants");
    let streaming = seed_id("expense.subscriptions.streaming");
    let subs_other = seed_id("expense.subscriptions.other");
    let cinema = seed_id("expense.leisure.cinema");
    let public = seed_id("expense.transport.public");

    // ── AC2: the household, my partner, three accounts ──
    post(
        &app,
        "household_create",
        json!({ "input": {
            "name": "Casa", "myName": "Yo", "baseCurrency": "CLP", "locale": "es-CL"
        } }),
    )
    .await;
    let partner = post(
        &app,
        "member_add",
        json!({ "input": { "displayName": "Pareja", "color": "member_b" } }),
    )
    .await;
    assert_eq!(partner["color"], "member_b");
    let partner = str_of(&partner, "id").to_owned();
    let boot = post(&app, "app_bootstrap", json!({})).await;
    let me = str_of(&boot["me"], "id").to_owned();
    assert_eq!(boot["me"]["color"], "member_a");
    assert_eq!(boot["members"].as_array().unwrap().len(), 2);

    let account = |name: &str, extra: Value, opening: &str| {
        let mut input = json!({
            "name": name, "kind": "checking", "currency": "CLP",
            "openingBalance": { "amount": clp(opening), "date": "2026-11-01" }
        });
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        input
    };
    let a = post(
        &app,
        "account_create",
        json!({ "input": account("Mi cuenta", json!({ "scope": "personal" }), "2.000.000") }),
    )
    .await;
    assert_eq!(a["scope"], "personal");
    assert_eq!(a["ownerMemberId"], me.as_str());
    let a = str_of(&a, "id").to_owned();
    let b = post(
        &app,
        "account_create",
        json!({ "input": account(
            "Cuenta de Pareja",
            json!({ "scope": "personal", "ownerMemberId": partner }),
            "1.500.000",
        ) }),
    )
    .await;
    assert_eq!(b["scope"], "personal");
    assert_eq!(b["ownerMemberId"], partner.as_str());
    let b = str_of(&b, "id").to_owned();
    let h = post(
        &app,
        "account_create",
        json!({ "input": account("Cuenta común", json!({ "scope": "household" }), "500.000") }),
    )
    .await;
    assert_eq!(h["scope"], "household");
    assert_eq!(h["visibility"], "shared_full");
    assert_eq!(h["ownerMemberId"], Value::Null);
    let h = str_of(&h, "id").to_owned();

    // ── AC1 (tracer): rent 600.000 from A, Partes iguales me/partner ──
    // 600.000 / 2 = 300.000 each, no remainder. The partner owes me their 300.000.
    let rent = expense(
        &app,
        json!({
            "accountId": a, "categoryId": housing, "amount": clp("600.000"),
            "date": "2026-11-01", "description": "Arriendo",
            "split": { "mode": "equal", "parts": [{ "memberId": me }, { "memberId": partner }] }
        }),
    )
    .await;
    let rent_id = str_of(&rent, "id").to_owned();
    let got = post(&app, "tx_get", json!({ "id": rent_id })).await;
    assert_eq!(got["payerMemberId"], me.as_str());
    assert_eq!(got["split"]["mode"], "equal");
    assert_eq!(shares(&got), open(&[(&me, 300_000), (&partner, 300_000)]));
    let su = post(&app, "settle_up_summary", json!({})).await;
    assert_eq!(
        balances(&su),
        vec![(
            "CLP".to_owned(),
            Some(partner.clone()),
            Some(me.clone()),
            300_000
        )]
    );

    // ── AC3: supermarket 85.001 from B (the partner pays), Porcentaje me 60 / partner 40 ──
    // Payer first: weights [partner 4000, me 6000] of 10 000.
    //   partner: 85.001 × 4000 = 340.004.000 → 34.000, remainder 4.000
    //   me:      85.001 × 6000 = 510.006.000 → 51.000, remainder 6.000
    // 85.001 − 85.000 = 1 unit left → the larger remainder (me): me 51.001 · partner 34.000.
    // Equal parts would be 42.501 / 42.500, so it reads back "fixed" (DEC-200 Q3).
    let groceries = expense(
        &app,
        json!({
            "accountId": b, "categoryId": supermarket, "amount": clp("85.001"),
            "date": "2026-11-05", "description": "Supermercado",
            "split": { "mode": "percent", "parts": [
                { "memberId": me, "value": "60" }, { "memberId": partner, "value": "40" }
            ] }
        }),
    )
    .await;
    let groceries_id = str_of(&groceries, "id").to_owned();
    assert_eq!(groceries["payerMemberId"], partner.as_str());
    assert_eq!(groceries["split"]["mode"], "fixed");
    assert_eq!(
        shares(&groceries),
        open(&[(&me, 51_001), (&partner, 34_000)])
    );

    // ── AC4: restaurant 47.500 from A, Montos fijos me 20.000 / partner 27.500 ──
    let dinner = expense(
        &app,
        json!({
            "accountId": a, "categoryId": restaurants, "amount": clp("47.500"),
            "date": "2026-11-10", "description": "Restaurante",
            "split": { "mode": "fixed", "parts": [
                { "memberId": me, "value": "20.000" }, { "memberId": partner, "value": "27.500" }
            ] }
        }),
    )
    .await;
    let dinner_id = str_of(&dinner, "id").to_owned();
    assert_eq!(shares(&dinner), open(&[(&me, 20_000), (&partner, 27_500)]));

    // ── AC5: streaming 10.000 from A, Partes iguales me / partner / a new friend "Amigo" ──
    // 10.000 / 3 = 3.333 remainder 1 each; 1 unit left, a three-way tie → the earliest, the
    // payer (me, moved first): me 3.334 · partner 3.333 · Amigo 3.333. The members' part is
    // the category leg, 3.334 + 3.333 = 6.667; Amigo's 3.333 goes to my "Por cobrar".
    let stream = expense(
        &app,
        json!({
            "accountId": a, "categoryId": streaming, "amount": clp("10.000"),
            "date": "2026-11-12", "description": "Streaming",
            "split": { "mode": "equal", "parts": [
                { "memberId": me }, { "memberId": partner }, { "newParticipantName": "Amigo" }
            ] }
        }),
    )
    .await;
    let stream_id = str_of(&stream, "id").to_owned();
    let friends = post(&app, "participant_list", json!({})).await;
    let friends = friends.as_array().unwrap();
    assert_eq!(friends.len(), 1);
    assert_eq!(friends[0]["name"], "Amigo");
    assert_eq!(friends[0]["inUse"], true);
    let amigo = str_of(&friends[0], "id").to_owned();
    assert_eq!(stream["split"]["mode"], "equal");
    assert_eq!(
        shares(&stream),
        open(&[(&me, 3_334), (&partner, 3_333), (&amigo, 3_333)])
    );
    let por_cobrar = receivable_accounts(&app).await;
    assert_eq!(por_cobrar.len(), 1);
    let (mine_rc, mine_rc_balance) = &por_cobrar[&me];
    assert_eq!(mine_rc["kind"], "other_asset");
    assert_eq!(mine_rc["scope"], "personal");
    assert_eq!(mine_rc["visibility"], "shared_summary"); // DEC-211
    assert_eq!(*mine_rc_balance, 3_333);

    // ── AC6: cinema 25.000 on H, unshared, attributed to the partner (DEC-201 Q6) ──
    let movie = expense(
        &app,
        json!({
            "accountId": h, "categoryId": cinema, "amount": clp("25.000"),
            "date": "2026-11-15", "description": "Cine", "attributedMemberId": partner
        }),
    )
    .await;
    let movie_id = str_of(&movie, "id").to_owned();
    assert_eq!(movie["attributedMemberId"], partner.as_str());
    let by_member = |member: &str| json!({ "query": { "from": NOV, "to": NOV, "view": "combined", "memberId": member } });
    let theirs = post(&app, "report_spending", by_member(&partner)).await;
    assert_eq!(minor(&theirs["total"]), 25_000);
    assert_eq!(spent(&theirs, &cinema), 25_000);
    let mine = post(&app, "report_spending", by_member(&me)).await;
    assert_eq!(minor(&mine["total"]), 0);
    let listed = post(
        &app,
        "tx_list",
        json!({ "query": { "view": "combined", "memberId": partner } }),
    )
    .await;
    let listed: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| str_of(r, "id"))
        .collect();
    assert_eq!(listed, vec![movie_id.as_str()]);

    // My unshared bus fare: 12.000 from A, in my Personal only (not Household).
    expense(
        &app,
        json!({
            "accountId": a, "categoryId": public, "amount": clp("12.000"),
            "date": "2026-11-18", "description": "Micro"
        }),
    )
    .await;

    // ── AC7: a recurring rule paid from B, Partes iguales partner / me / Amigo (DEC-202 Q8) ──
    // Weights: 10 000 bp / 3, payer (partner) first → 3.334 / 3.333 / 3.333, read back "equal".
    let rule = post(
        &app,
        "recurring_upsert",
        json!({ "input": {
            "name": "Plan familiar", "kind": "subscription",
            "template": { "type": "expense", "accountId": b, "categoryId": subs_other },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": null },
            "startDate": "2026-11-20",
            "split": { "mode": "equal", "parts": [
                { "memberId": partner }, { "memberId": me }, { "participantId": amigo }
            ] }
        } }),
    )
    .await;
    let rule_id = str_of(&rule, "id").to_owned();
    assert_eq!(rule["split"]["mode"], "equal");
    let weights: Vec<(Option<&str>, i64)> = rule["split"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["memberId"]
                    .as_str()
                    .or_else(|| p["participantId"].as_str()),
                p["weight"]["bp"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        weights,
        vec![
            (Some(partner.as_str()), 3_334),
            (Some(me.as_str()), 3_333),
            (Some(amigo.as_str()), 3_333)
        ]
    );
    // Posting 12.990 as an equal split (DEC-264): 12.990 / 3 = 4.330 each, no remainder.
    // As Porcentaje by the weights it would have been: partner 12.990 × 3.334 = 43.308.660 →
    // 4.330 r8.660; me and Amigo 12.990 × 3.333 = 43.295.670 → 4.329 r5.670 each; 2 units
    // left → partner (8.660), then me (earliest of the 5.670 tie): 4.331 / 4.330 / 4.329.
    let plan = post(
        &app,
        "recurring_post",
        json!({ "input": {
            "ruleId": rule_id, "occurrenceDate": "2026-11-20", "amount": clp("12.990")
        } }),
    )
    .await;
    let plan_id = str_of(&plan, "id").to_owned();
    assert_eq!(plan["recurringRuleId"], rule_id.as_str());
    assert_eq!(plan["payerMemberId"], partner.as_str());
    assert_eq!(plan["split"]["mode"], "equal");
    assert_eq!(
        shares(&plan),
        open(&[(&partner, 4_330), (&me, 4_330), (&amigo, 4_330)])
    );
    let por_cobrar = receivable_accounts(&app).await;
    assert_eq!(por_cobrar.len(), 2);
    assert_eq!(por_cobrar[&me].1, 3_333);
    assert_eq!(por_cobrar[&partner].1, 4_330);

    // ── AC8: settle-up ──
    // Signed "the partner owes me", in date order:
    //   rent +300.000 → 300.000; groceries −51.001 → 248.999; dinner +27.500 → 276.499;
    //   streaming +3.333 → 279.832; plan −4.330 → 275.502.
    // Never 0 on the way, so all five entries are open: the partner owes me 275.502.
    let su = post(&app, "settle_up_summary", json!({})).await;
    assert_eq!(
        balances(&su),
        vec![(
            "CLP".to_owned(),
            Some(partner.clone()),
            Some(me.clone()),
            275_502
        )]
    );
    let entries: Vec<(String, String, String, i64)> = su["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                str_of(e, "entryId").to_owned(),
                str_of(e, "kind").to_owned(),
                str_of(e, "payerMemberId").to_owned(),
                minor(&e["amount"]),
            )
        })
        .collect();
    let shared = |id: &str, payer: &str, owed: i64| {
        (id.to_owned(), "shared".to_owned(), payer.to_owned(), owed)
    };
    // What the other member owes each entry's payer, newest first.
    assert_eq!(
        entries,
        vec![
            shared(&plan_id, &partner, 4_330),
            shared(&stream_id, &me, 3_333),
            shared(&dinner_id, &me, 27_500),
            shared(&groceries_id, &partner, 51_001),
            shared(&rent_id, &me, 300_000),
        ]
    );
    let amigo_on_stream = share_id(&stream, &amigo);
    let amigo_on_plan = share_id(&plan, &amigo);
    let mut owed = receivables(&su);
    owed.sort();
    let mut expected = vec![
        (
            me.clone(),
            amigo.clone(),
            3_333,
            vec![amigo_on_stream.clone()],
        ),
        (
            partner.clone(),
            amigo.clone(),
            4_330,
            vec![amigo_on_plan.clone()],
        ),
    ];
    expected.sort();
    assert_eq!(owed, expected);

    // ── AC9: the lenses' November totals ──
    // Combined, every category leg at full: 600.000 + 85.001 + 47.500 + 6.667 + 25.000
    //   + 12.000 + 8.660 = 784.828.
    // Household, H plus shared entries at full: 600.000 + 85.001 + 47.500 + 6.667 + 8.660
    //   + 25.000 = 772.828 (my unshared 12.000 is not in it).
    // Personal, my shares plus my unshared: 300.000 + 51.001 + 20.000 + 3.334 + 4.330
    //   + 12.000 = 390.665 (each shared category leg equals the members' total, so its
    //   allocation by the members' shares gives me exactly my share).
    const BEFORE: [i64; 3] = [784_828, 772_828, 390_665];
    assert_eq!(lens_totals(&app).await, three(BEFORE));
    let household = spending(&app, "household").await;
    let personal = spending(&app, "personal").await;
    // Per category: (category, Household, my Personal, the partner's share by hand).
    // The partner's shares (N-207): 300.000, 34.000, 27.500, 3.333 and 4.330.
    let rows = [
        (&housing, 600_000, 300_000, 300_000),
        (&supermarket, 85_001, 51_001, 34_000),
        (&restaurants, 47_500, 20_000, 27_500),
        (&streaming, 6_667, 3_334, 3_333),
        (&subs_other, 8_660, 4_330, 4_330),
    ];
    for &(category, hh, mine, theirs) in &rows {
        assert_eq!(spent(&household, category), hh, "Household {category}");
        assert_eq!(spent(&personal, category), mine, "Personal {category}");
        // My Personal + the partner's Personal = the shared total in Household.
        assert_eq!(mine + theirs, hh, "identity {category}");
    }
    assert_eq!(spent(&household, &cinema), 25_000);
    assert_eq!(spent(&household, &public), 0);
    assert_eq!(spent(&personal, &cinema), 0);
    assert_eq!(spent(&personal, &public), 12_000);
    // Shared totals: mine 378.665 + the partner's 369.163 = 747.828 = 772.828 − 25.000.
    let mine_total: i64 = rows.iter().map(|r| r.2).sum();
    let theirs_total: i64 = rows.iter().map(|r| r.3).sum();
    assert_eq!((mine_total, theirs_total), (378_665, 369_163));
    assert_eq!(mine_total + theirs_total, BEFORE[1] - 25_000);

    // ── AC10: net worth at 2026-11-30, before settling ──
    // A: 2.000.000 − 600.000 − 47.500 − 10.000 − 12.000 = 1.330.500; my Por cobrar 3.333.
    // B: 1.500.000 − 85.001 − 12.990 = 1.402.009; the partner's Por cobrar 4.330.
    // H: 500.000 − 25.000 = 475.000.
    // Combined: 1.330.500 + 3.333 + 1.402.009 + 4.330 + 475.000 = 3.215.172
    //   (= 4.000.000 opened − 784.828 spent). Household: 475.000.
    // Personal (my accounts incl. my Por cobrar, DEC-202 Q7): 1.333.833.
    assert_eq!(net_worth(&app).await, vec![3_215_172, 475_000, 1_333_833]);

    // ── AC11: the partner pays me 275.502 from B into A; the balance is zero ──
    let settlement = post(
        &app,
        "settlement_create",
        json!({ "input": {
            "fromAccountId": b, "toAccountId": a, "amount": clp("275.502"),
            "date": "2026-11-28", "description": "Liquidación"
        } }),
    )
    .await;
    assert_eq!(settlement["isSettlement"], true);
    assert_eq!(settlement["reimbursedParticipantId"], Value::Null);
    let su = post(&app, "settle_up_summary", json!({})).await;
    assert_eq!(balances(&su), vec![("CLP".to_owned(), None, None, 0)]);
    assert_eq!(su["entries"], json!([]));
    let mut owed = receivables(&su);
    owed.sort();
    assert_eq!(owed, expected);

    // ── AC12: a settlement is a transfer, so no lens's spending moves ──
    // Net worth: A 1.330.500 + 275.502 = 1.606.002, + my Por cobrar 3.333 → Personal
    // 1.609.335; Household untouched; Combined unchanged (B −275.502, A +275.502).
    assert_eq!(lens_totals(&app).await, three(BEFORE));
    assert_eq!(net_worth(&app).await, vec![3_215_172, 475_000, 1_609_335]);

    // ── AC13: Amigo pays back the streaming share (3.333) into A ──
    let refund = post(
        &app,
        "reimbursement_create",
        json!({ "input": {
            "participantId": amigo, "shareIds": [amigo_on_stream], "toAccountId": a,
            "date": "2026-11-29", "description": "Reembolso de Amigo"
        } }),
    )
    .await;
    let refund_id = str_of(&refund, "id").to_owned();
    assert_eq!(refund["isSettlement"], false);
    assert_eq!(refund["reimbursedParticipantId"], amigo.as_str());
    let got = post(&app, "tx_get", json!({ "id": stream_id })).await;
    let mut closed = open(&[(&me, 3_334), (&partner, 3_333), (&amigo, 3_333)]);
    closed.get_mut(&amigo).unwrap().1 = Some(refund_id);
    assert_eq!(shares(&got), closed);
    let su = post(&app, "settle_up_summary", json!({})).await;
    assert_eq!(
        receivables(&su),
        vec![(partner.clone(), amigo.clone(), 4_330, vec![amigo_on_plan])]
    );
    assert_eq!(balances(&su), vec![("CLP".to_owned(), None, None, 0)]);
    let por_cobrar = receivable_accounts(&app).await;
    assert_eq!(por_cobrar[&me].1, 0); // 3.333 − 3.333
    assert_eq!(por_cobrar[&partner].1, 4_330);
    // A +3.333 and my Por cobrar −3.333: Personal stays 1.609.335, Combined 3.215.172.
    assert_eq!(lens_totals(&app).await, three(BEFORE));
    assert_eq!(net_worth(&app).await, vec![3_215_172, 475_000, 1_609_335]);

    // ── AC14: the same numbers on a fresh router over the same file ──
    drop(app);
    let app = serve_on(&db, TODAY);
    let su = post(&app, "settle_up_summary", json!({})).await;
    assert_eq!(balances(&su), vec![("CLP".to_owned(), None, None, 0)]);
    assert_eq!(receivables(&su).len(), 1);
    let reopened: Vec<i64> = lens_totals(&app).await.iter().map(|t| t.0).collect();
    assert_eq!(reopened, BEFORE.to_vec());

    // ── AC15: the Mío list (DEC-207, DEC-233) ──
    // Entries the partner paid are listed at their full amount with my share; the cinema on
    // H is not (no posting on my accounts, no share of mine).
    let mio = post(
        &app,
        "tx_list",
        json!({ "query": { "view": "personal", "from": "2026-11-01", "to": "2026-11-30" } }),
    )
    .await;
    let mio_rows: BTreeMap<&str, &Value> = mio["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (str_of(r, "id"), r))
        .collect();
    let row = |id: &str| {
        *mio_rows
            .get(id)
            .unwrap_or_else(|| panic!("{id} not in Mío"))
    };
    assert_eq!(minor(&row(&groceries_id)["amount"]).abs(), 85_001);
    assert_eq!(minor(&row(&groceries_id)["myShare"]), 51_001);
    assert_eq!(minor(&row(&plan_id)["amount"]).abs(), 12_990);
    assert_eq!(minor(&row(&plan_id)["myShare"]), 4_330);
    assert!(!mio_rows.contains_key(movie_id.as_str()));
}
