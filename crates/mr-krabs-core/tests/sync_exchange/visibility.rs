//! Acceptance tests for M7 slice 5, part 1: what a member may see of an account, and hidden parts
//! both ways (REQ-706 in part; DEC-704, 712, 739, 742, 746 to 748). One test per criterion of the
//! build plan, through the commands and the engine. Names and amounts are synthetic.

use mr_krabs_core::{ApiError, ErrorCode};
use mrk_sync::{PeerId, SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::mac::{Mac, food, known_couple, pair};
use super::{assert_refused, delivery, seed_id};

/// Two Macs in sync, each knowing whose the other is, as pairing leaves them.
pub fn home(test: &str) -> (Mac, Mac) {
    known_couple(test)
}

/// Both directions until both are done. An answer may need one more turn than a plain exchange.
pub fn exchange(a: &Mac, b: &Mac) {
    for _ in 0..4 {
        if super::push(a, b) + super::push(b, a) == 0 {
            return;
        }
    }
    panic!("the exchange doesn't settle");
}

/// The bytes of everything `from` would send `to` first.
fn first_bytes(from: &Mac, to: &Mac) -> String {
    let batch = from.batch_for(to, &to.hello_for(from));
    batch.map_or_else(String::new, |b| String::from_utf8(b.bytes).unwrap())
}

pub fn id(made: &Value) -> String {
    made["id"].as_str().unwrap().to_owned()
}
pub fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}

/// A personal account of `owner`'s, made on `mac`.
pub fn account_of(mac: &Mac, owner: &str, name: &str, visibility: &str, more: Value) -> String {
    let mut input = json!({ "name": name, "kind": "checking", "currency": "CLP",
        "scope": "personal", "ownerMemberId": owner, "visibility": visibility });
    for (key, value) in more.as_object().unwrap() {
        input[key] = value.clone();
    }
    id(&mac.ok("account_create", json!({ "input": input })))
}

/// Saves an account with these fields changed, as the dialog does.
pub fn change(mac: &Mac, account: &str, changes: Value) -> Result<Value, ApiError> {
    let now = mac.ok("account_get", json!({ "id": account }))["account"].clone();
    let mut input = json!({});
    for key in [
        "name",
        "kind",
        "currency",
        "scope",
        "visibility",
        "ownerMemberId",
    ] {
        input[key] = now[key].clone();
    }
    for (key, value) in changes.as_object().unwrap() {
        input[key] = value.clone();
    }
    mac.call("account_update", json!({ "id": account, "input": input }))
}
pub fn settings(mac: &Mac, account: &str) -> Vec<Value> {
    let now = mac.ok("account_get", json!({ "id": account }))["account"].clone();
    ["visibility", "ownerMemberId", "currency", "kind"]
        .map(|key| now[key].clone())
        .to_vec()
}
pub fn balance(mac: &Mac, account: &str) -> Value {
    mac.ok("account_get", json!({ "id": account }))["balance"]["minor"].clone()
}

pub fn get(mac: &Mac, entry: &str) -> Value {
    mac.ok("tx_get", json!({ "id": entry }))
}
/// An expense on `account`, split as given.
pub fn split_expense(mac: &Mac, account: &str, amount: &str, split: &Value) -> String {
    id(&mac.ok(
        "tx_create",
        json!({ "input": { "type": "expense", "accountId": account, "categoryId": food(),
            "amount": clp(amount), "date": "2026-11-05", "description": "supermercado",
            "split": split } }),
    ))
}
pub fn with_everyone(mac: &Mac, friend: &str) -> Value {
    let mut split = mac.halves();
    let parts = split["parts"].as_array_mut().unwrap();
    parts.push(json!({ "newParticipantName": friend }));
    split
}
pub fn pay(mac: &Mac, from: &str, to: &str, amount: &str) -> String {
    id(&mac.ok(
        "settlement_create",
        json!({ "input": { "fromAccountId": from, "toAccountId": to, "amount": clp(amount),
                           "date": "2026-11-20" } }),
    ))
}
pub fn details(mac: &Mac, entry: &str, changes: Value) -> Value {
    let now = get(mac, entry);
    let mut input = json!({ "id": entry, "date": now["date"], "description": now["description"],
                            "memo": now["memo"], "categoryId": now["categoryId"] });
    for (key, value) in changes.as_object().unwrap() {
        input[key] = value.clone();
    }
    json!({ "input": input })
}
pub fn balances_between(mac: &Mac) -> Value {
    mac.ok("settle_up_summary", json!({}))["balances"].clone()
}
/// What the household spent and budgeted: the same for both people.
fn household_reports(mac: &Mac) -> [Value; 2] {
    let months = json!({ "from": "2026-11", "to": "2026-12", "view": "household" });
    [
        mac.ok("report_spending", json!({ "query": months })),
        mac.ok(
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": "household" } }),
        ),
    ]
}
pub fn friends(mac: &Mac) -> Vec<String> {
    let all = mac.ok("participant_list", json!({}));
    let all = all.as_array().unwrap().iter();
    all.map(|p| p["name"].as_str().unwrap().to_owned())
        .collect()
}
pub fn code(answer: Result<Value, ApiError>) -> Option<ErrorCode> {
    answer.err().map(|e| e.code)
}

/// Stages a bank's file with these lines on an account.
pub fn stage(mac: &Mac, account: &str, lines: &str) -> Value {
    let file = mac.dir.join("cartola.csv");
    std::fs::write(&file, format!("Fecha;Detalle;Monto\n{lines}\n")).unwrap();
    let mapping = json!({
        "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": null
    });
    mac.ok(
        "import_stage",
        json!({ "input": { "path": file.to_str().unwrap(), "accountId": account,
            "profile": { "type": "new", "name": "Banco", "scope": "device",
                         "mapping": mapping } } }),
    )
}
/// Gives every line of a review the same answer, and commits it.
pub fn commit(mac: &Mac, batch: &Value, patch: Value) -> Value {
    let rows = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
    mac.ok(
        "import_rows_update",
        json!({ "input": { "batchId": batch["id"], "rows": rows, "patch": patch } }),
    );
    mac.ok("import_commit", json!({ "id": batch["id"] }))
}

// ── Hidden parts, both ways ──

#[test]
fn an_expense_on_a_private_account_arrives_hidden_and_the_partners_correction_comes_back() {
    let (a, b) = home("tracer");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    let bytes = first_bytes(&a, &b);
    assert!(!bytes.contains("SECRETA") && !bytes.contains(&secret));
    exchange(&a, &b);

    let (mine, theirs) = (get(&a, &entry), get(&b, &entry));
    assert_eq!(theirs["isAccountHidden"], true);
    assert_eq!(theirs["hiddenAccountMemberId"], json!(a.me()));
    assert_eq!(theirs["amount"], mine["amount"]);
    assert_eq!(theirs["split"], mine["split"]);
    assert_eq!(balances_between(&b), balances_between(&a));
    assert_eq!(household_reports(&b), household_reports(&a));

    let fuel = seed_id("expense.transport.fuel");
    let changes = json!({ "description": "bencina", "categoryId": fuel });
    b.ok("tx_edit_details", details(&b, &entry, changes));
    exchange(&a, &b);
    let back = get(&a, &entry);
    assert_eq!(
        (&back["description"], &back["categoryId"]),
        (&json!("bencina"), &json!(fuel))
    );
    assert_eq!(back["accountId"], json!(secret));
    assert_eq!(balance(&a, &secret), "-20000");
    assert_eq!(household_reports(&b), household_reports(&a));
}

#[test]
fn a_payment_arrives_with_its_hidden_side_and_is_deleted_from_either_mac() {
    let (a, b) = home("payment");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let secret = a.account("SECRETA", "private");
    let paid = [(); 2].map(|()| pay(&a, &secret, &theirs, "4000"));
    exchange(&a, &b);
    for entry in &paid {
        let seen = get(&b, entry);
        assert_eq!(
            (&seen["isAccountHidden"], &seen["toAccountId"]),
            (&json!(true), &json!(theirs))
        );
    }
    assert_eq!(balances_between(&b), balances_between(&a));
    assert_eq!(balance(&b, &theirs), "8000");

    b.delete(&paid[0]);
    a.delete(&paid[1]);
    exchange(&a, &b);
    for mac in [&a, &b] {
        for entry in &paid {
            assert_eq!(get(mac, entry)["deleted"], true);
        }
        assert_eq!(balance(mac, &theirs), "0");
    }
    assert_eq!(balance(&a, &secret), "0");
}

#[test]
fn a_friends_share_its_reimbursement_and_shared_cuotas_arrive_with_the_friend_they_name() {
    let (a, b) = home("friends");
    let secret = a.account("SECRETA", "private");
    let card = account_of(
        &a,
        &a.me(),
        "SECRETA tarjeta",
        "private",
        json!({ "kind": "credit_card", "statementDay": 20, "dueDay": 5 }),
    );
    // A friend named only in an expense that nobody shares any more.
    let private = split_expense(&a, &secret, "9000", &with_everyone(&a, "Amigo Oculto"));
    a.edit(&private, json!({ "split": null }));
    // F5: sent first, and split with a friend later.
    let open = a.account("Corriente", "shared_full");
    let later = a.spend(&open, &food(), "6000", "pan");
    exchange(&a, &b);
    a.edit(
        &later,
        json!({ "split": with_everyone(&a, "Amiga Prueba") }),
    );
    let entry = split_expense(&a, &secret, "30000", &with_everyone(&a, "Amiga Prueba"));
    let cuotas = id(&a.ok(
        "tx_create",
        json!({ "input": { "type": "installment_purchase", "accountId": card,
            "categoryId": food(), "price": clp("90000"), "installments": 3,
            "installmentAmount": clp("30000"), "budgetMode": "per_installment",
            "date": "2026-11-02", "description": "refrigerador", "split": a.halves() } }),
    ));
    exchange(&a, &b);
    assert_eq!(friends(&b), ["Amiga Prueba"]);
    b.ok(
        "tx_edit_details",
        details(&b, &later, json!({ "description": "pan y queso" })),
    );
    exchange(&a, &b);
    assert_eq!(get(&a, &later)["description"], "pan y queso");
    let seen = get(&b, &entry);
    assert_eq!(seen["split"], get(&a, &entry)["split"]);
    assert_eq!(seen["isReceivableHidden"], true);
    let plan = get(&b, &cuotas);
    assert_eq!(plan["isAccountHidden"], true);
    assert_eq!(plan["installment"], get(&a, &cuotas)["installment"]);
    assert_eq!(plan["installment"]["schedule"].as_array().unwrap().len(), 3);
    assert_eq!(household_reports(&b), household_reports(&a));

    let shares = get(&a, &entry)["split"]["shares"].clone();
    let mut shares = shares.as_array().unwrap().iter();
    let share = shares.find(|s| s["participantId"].is_string()).unwrap();
    let back = id(&a.ok(
        "reimbursement_create",
        json!({ "input": { "participantId": share["participantId"], "shareIds": [share["id"]],
                           "toAccountId": secret, "date": "2026-11-25" } }),
    ));
    exchange(&a, &b);
    assert_eq!(
        get(&b, &back)["reimbursedParticipantId"],
        share["participantId"]
    );
    let shares = get(&b, &entry)["split"]["shares"].clone();
    assert_eq!(shares, get(&a, &entry)["split"]["shares"]);
}

#[test]
fn a_category_merge_and_a_bank_line_on_the_mac_without_the_account_reach_the_one_that_has_it() {
    let (a, b) = home("comes-back");
    let theirs = b.account("De Beto", "shared_full");
    let pets = b.category("Mascotas");
    exchange(&a, &b);
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    a.edit(&entry, json!({ "categoryId": pets, "split": a.halves() }));
    let paid = pay(&a, &secret, &theirs, "4000");
    let side = |leg: &str| format!("SELECT {leg} FROM posting WHERE entry_id = '{paid}'");
    let arrived = a.text(&side("max(CASE WHEN amount_minor > 0 THEN id END)"));
    a.forge(
        "posting",
        &arrived,
        &format!("UPDATE posting SET status = 'pending' WHERE id = '{arrived}'"),
    );
    exchange(&a, &b);
    for hidden in [&entry, &paid] {
        assert_eq!(get(&b, hidden)["isAccountHidden"], true);
    }

    b.ok(
        "category_delete",
        json!({ "input": { "id": pets, "mergeIntoId": delivery() } }),
    );
    let batch = stage(&b, &theirs, "20/11/2026;ABONO;4.000");
    let choice = json!({ "choice": { "type": "merge", "entryId": paid } });
    assert_eq!(commit(&b, &batch, choice)["type"], "committed");
    exchange(&a, &b);

    assert_eq!(get(&a, &entry)["categoryId"], json!(delivery()));
    let status = side("max(CASE WHEN amount_minor > 0 THEN status END)");
    assert_eq!(a.text(&status), "cleared");
    assert_eq!(get(&a, &entry)["accountId"], json!(secret));
    assert_eq!(balance(&a, &secret), "-24000");
}

#[test]
fn a_transfer_seen_from_one_of_its_accounts_arrives_with_a_hidden_part() {
    let (a, b) = home("transfer");
    let open = a.account("Corriente", "shared_full");
    let secret = a.account("SECRETA", "private");
    let dollars = account_of(
        &a,
        &a.me(),
        "SECRETA dólares",
        "private",
        json!({ "currency": "USD" }),
    );
    let other = a.account("SECRETA dos", "private");
    let transfer = |from: &str, to: &str| {
        id(&a.ok(
            "tx_create",
            json!({ "input": { "type": "transfer", "fromAccountId": from, "toAccountId": to,
                               "amount": clp("1000"), "date": "2026-11-05" } }),
        ))
    };
    let (out, back) = (transfer(&open, &secret), transfer(&secret, &open));
    let unseen = transfer(&secret, &other);
    let exchanged = id(&a.ok(
        "tx_create",
        json!({ "input": { "type": "fx_exchange", "fromAccountId": open,
            "fromAmount": clp("9500"), "toAccountId": dollars,
            "toAmount": { "amount": "10", "currency": "USD" }, "date": "2026-11-06" } }),
    ));
    let bytes = first_bytes(&a, &b);
    for private in [&secret, &dollars, &other, &unseen] {
        assert!(!bytes.contains(private.as_str()));
    }
    exchange(&a, &b);
    assert_eq!(balance(&a, &open), "-9500");
    assert_eq!(balance(&b, &open), "-9500");
    for (entry, hidden) in [
        (&out, "isCounterAccountHidden"),
        (&back, "isAccountHidden"),
        (&exchanged, "isCounterAccountHidden"),
    ] {
        let seen = get(&b, entry);
        assert_eq!(
            (&seen[hidden], &seen["kind"]),
            (&json!(true), &json!("transfer"))
        );
    }
    assert_eq!(
        code(b.call("tx_get", json!({ "id": unseen }))),
        Some(ErrorCode::NotFound)
    );
}

/// A journey: a month of a couple who keep their accounts to themselves, each on their own Mac.
#[test]
fn journey_two_people_with_private_accounts_share_expenses_and_settle_up() {
    let (a, b) = home("journey");
    let hers = a.account("SECRETA de Ana", "private");
    let his = b.account("SECRETA de Beto", "private");
    let agree = |between: bool| {
        exchange(&a, &b);
        assert_eq!(household_reports(&b), household_reports(&a));
        let balances = balances_between(&a);
        assert_eq!(balances_between(&b), balances);
        let owed = balances.to_string().contains("\"minor\":\"5000\"");
        assert_eq!(owed, between, "{balances}");
        for (mac, other) in [(&a, "SECRETA de Beto"), (&b, "SECRETA de Ana")] {
            let found = mac.everything().iter().any(|line| line.contains(other));
            assert!(!found, "{other} is on the other Mac");
        }
    };
    let food_bill = split_expense(&a, &hers, "20000", &a.halves());
    let gas_bill = split_expense(&b, &his, "10000", &b.halves());
    agree(true);
    a.ok(
        "tx_edit_details",
        details(&a, &gas_bill, json!({ "description": "gas de noviembre" })),
    );
    agree(true);
    assert_eq!(get(&b, &gas_bill)["description"], "gas de noviembre");
    b.budget("2026-11", &food(), "household", "50000");
    a.delete(&food_bill);
    agree(true);
    assert_eq!(get(&b, &food_bill)["deleted"], true);
    assert_eq!(
        (balance(&a, &hers), balance(&b, &his)),
        (json!("0"), json!("-10000"))
    );
}

// ── Whose account it is ──

#[test]
fn only_its_owner_changes_a_personal_accounts_visibility_owner_currency_and_type() {
    let (a, b) = home("owner");
    let beto = b.me();
    let four = [
        json!({ "visibility": "shared_summary" }),
        json!({ "ownerMemberId": beto }),
        json!({ "currency": "USD" }),
        json!({ "kind": "savings" }),
        json!({ "scope": "household", "ownerMemberId": null }),
    ];
    for changes in &four {
        let account = a.account("De Ana", "shared_full");
        let joint = id(&a.ok(
            "account_create",
            json!({ "input": { "name": "Común", "kind": "checking", "currency": "CLP",
                               "scope": "household" } }),
        ));
        exchange(&a, &b);
        let before = b.everything();
        assert_eq!(
            code(change(&b, &account, changes.clone())),
            Some(ErrorCode::Conflict),
            "{changes}"
        );
        assert_eq!(b.everything(), before);
        // What isn't one of the four stays open to both, and so does a household account.
        change(&b, &account, json!({ "name": "Corriente" })).unwrap();
        change(&b, &joint, json!({ "kind": "savings" })).unwrap();
        // Before the account is hidden: what comes after is part 2's.
        exchange(&a, &b);
        let own = change(&a, &account, changes.clone());
        if changes.get("currency").is_some() {
            // Once both Macs are paired, not even its owner (DEC-767).
            assert_eq!(code(own), Some(ErrorCode::Conflict));
        } else {
            own.unwrap();
        }
    }
}

#[test]
fn an_account_entered_for_the_partner_is_open_here_until_their_mac_is_paired() {
    let a = Mac::new("not-joined", 1);
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    let beto = id(&a.ok(
        "member_add",
        json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
    ));
    let account = account_of(&a, &beto, "De Beto", "shared_summary", json!({}));
    let set = |visibility: &str| code(change(&a, &account, json!({ "visibility": visibility })));
    let revoke = |device: &str| {
        a.exec(&format!(
            "UPDATE device SET revoked_at = '2026-11-02T00:00:00Z' WHERE id = '{device}'"
        ));
    };
    let paired = |n: u8| {
        let b = Mac::new("not-joined-partner", n);
        pair(&a, &b);
        a.exec(&format!(
            "UPDATE device SET member_id = '{beto}' WHERE id = '{}'",
            b.device
        ));
        b
    };
    assert_eq!(set("shared_full"), None);
    let cancelled = paired(2);
    assert_eq!(set("private"), Some(ErrorCode::Conflict));
    revoke(&cancelled.device);
    assert_eq!(set("private"), None);
    let joined = paired(3);
    a.engine.mark_join_final(&joined.peer()).unwrap();
    revoke(&joined.device);
    assert_eq!(set("shared_full"), Some(ErrorCode::Conflict));
}

#[test]
fn a_final_join_is_marked_once_for_a_paired_mac_and_for_nobody_else() {
    let (a, b) = home("final");
    for (mac, other) in [(&a, &b), (&b, &a)] {
        let unmarked = mac.everything();
        mac.engine.mark_join_final(&other.peer()).unwrap();
        let marked = mac.everything();
        assert_ne!(marked, unmarked);
        mac.engine.mark_join_final(&other.peer()).unwrap();
        assert_eq!(mac.everything(), marked);
        let stranger = PeerId::from_device_id("0190d000-0000-7000-8000-000000000009");
        for peer in [&stranger, &mac.peer()] {
            assert_eq!(
                mac.engine.mark_join_final(peer),
                Err(SyncError::UnknownPeer)
            );
        }
        assert_eq!(mac.everything(), marked);
    }
    // The same person's next Mac has none.
    let next = Mac::new("final-next", 3);
    pair(&a, &next);
    let unmarked = a.everything();
    a.engine.mark_join_final(&next.peer()).unwrap();
    assert_ne!(a.everything(), unmarked);
    a.exec("UPDATE device SET revoked_at = '2026-11-02T00:00:00Z' WHERE is_local = 0");
    for peer in [b.peer(), next.peer()] {
        assert_eq!(a.engine.mark_join_final(&peer), Err(SyncError::UnknownPeer));
    }
}

#[test]
fn a_personal_budget_reaches_its_own_members_mac_only() {
    let (a, b) = home("personal-budget");
    a.budget("2026-11", &food(), "personal", "7654321");
    a.budget("2026-11", &food(), "household", "50000");
    // Entered on Ana's Mac for Beto, before he had one.
    let line = "0190d000-0000-7000-8000-0000000000b1";
    a.forge(
        "budget_line",
        line,
        &format!(
            "INSERT INTO budget_line (id, period, category_id, scope, member_id, amount_minor, \
             currency_code, hlc, hlc_device) VALUES ('{line}', '2026-11', '{}', 'personal', \
             '{}', 3456789, 'CLP', 0, 'seed')",
            food(),
            b.me()
        ),
    );
    let bytes = first_bytes(&a, &b);
    assert!(!bytes.contains("7654321"));
    assert!(bytes.contains("3456789"), "his own is sent");
    exchange(&a, &b);
    let lines = "SELECT scope || ' ' || amount_minor FROM budget_line WHERE deleted = 0 ORDER BY 1";
    // It isn't taken: nobody writes another person's budget (DEC-762).
    assert_eq!(b.lines(lines), ["household 50000"]);
}

#[test]
fn a_cards_link_arrives_when_both_are_seen_and_the_usual_split_with_an_account_seen_whole() {
    let (a, b) = home("card-link");
    let me = a.me();
    let card = |name: &str, visibility: &str, more: Value| {
        let mut all = json!({ "kind": "credit_card" });
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        account_of(&a, &me, name, visibility, all)
    };
    let usd = json!({ "currency": "USD" });
    let seen = card("Dólares", "shared_full", usd.clone());
    let unseen = card("SECRETA dólares", "private", usd);
    let whole = card("Tarjeta", "shared_full", json!({ "linkedAccountId": seen }));
    let half = card("Otra", "shared_full", json!({ "linkedAccountId": unseen }));
    let usual = format!(r#"{{"mode":"equal","parts":[{{"memberId":"{me}"}}]}}"#);
    a.forge(
        "account",
        &whole,
        &format!("UPDATE account SET usual_split_json = '{usual}' WHERE id = '{whole}'"),
    );
    assert!(!first_bytes(&a, &b).contains(&unseen));
    exchange(&a, &b);
    let link = |account: &str| {
        b.ok("account_get", json!({ "id": account }))["account"]["linkedAccountId"].clone()
    };
    assert_eq!(link(&whole), json!(seen));
    assert_eq!(link(&half), Value::Null);
    let stored = format!("SELECT ifnull(usual_split_json, '') FROM account WHERE id = '{whole}'");
    assert_eq!(b.text(&stored), usual);
}

#[test]
fn the_category_of_an_entry_with_a_hidden_part_keeps_to_its_recurring_item() {
    let (a, b) = home("recurring");
    let account = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &account, "20000", &a.halves());
    exchange(&a, &b);
    let item = b.ok(
        "recurring_upsert",
        json!({ "input": { "name": "Supermercado", "kind": "bill",
            "template": { "type": "expense", "accountId": account, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": "2026-11-05", "windowDays": 3,
            "amount": { "mode": "exact", "amount": clp("20000") } } }),
    );
    b.ok(
        "recurring_link",
        json!({ "input": { "ruleId": item["id"], "occurrenceDate": "2026-11-05",
                           "entryId": entry } }),
    );
    let now = get(&b, &entry);
    let whole = json!({ "type": "expense", "accountId": account, "categoryId": delivery(),
        "amount": clp("20000"), "date": now["date"], "description": now["description"],
        "split": b.halves() });
    let update = b
        .call("tx_update", json!({ "id": entry, "input": whole }))
        .unwrap_err();
    a.edit(
        &entry,
        json!({ "split": with_everyone(&a, "Amiga Prueba") }),
    );
    exchange(&a, &b);
    let now = get(&b, &entry);
    assert_eq!(
        (&now["isReceivableHidden"], &now["recurringRuleId"]),
        (&json!(true), &item["id"])
    );
    let before = b.everything();
    let edited = b
        .call(
            "tx_edit_details",
            details(&b, &entry, json!({ "categoryId": delivery() })),
        )
        .unwrap_err();
    assert_eq!((edited.code, edited.fields), (update.code, update.fields));
    assert_eq!(b.everything(), before);
    // The rest of it is free.
    b.ok(
        "tx_edit_details",
        details(&b, &entry, json!({ "description": "feria" })),
    );
}

// ── Edges ──

/// F53: the owner's last change is one the partner is never told of, and later than its deletion.
#[test]
fn an_entry_deleted_by_a_mac_with_a_slow_clock_is_deleted_on_the_other() {
    let (mut a, b) = home("slow-clock");
    let account = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &account, "30000", &with_everyone(&a, "Amiga Prueba"));
    exchange(&a, &b);
    assert_eq!(get(&b, &entry)["isReceivableHidden"], true);
    a.tick();
    a.edit(&entry, json!({ "split": a.halves() }));
    exchange(&a, &b);
    a.set_now(a.now() + 60_000);
    a.forge(
        "journal_entry",
        &entry,
        &format!("UPDATE journal_entry SET fingerprint = 'x' WHERE id = '{entry}'"),
    );
    assert_eq!(super::push(&a, &b), 0, "the partner isn't told");
    b.delete(&entry);
    let last = |mac: &Mac| mac.int("SELECT max(hlc) FROM change_log");
    assert!(last(&b) < last(&a), "the clock that is behind");
    exchange(&a, &b);
    assert_eq!(get(&a, &entry)["deleted"], true);
    assert_eq!(balance(&a, &account), "0");
    assert_eq!(a.broken(), Vec::<String>::new());
}

/// The bytes say that the account was hidden later than anything the owner did.
#[test]
fn a_hidden_part_never_replaces_the_owners_account_or_status() {
    let (a, mut b) = home("not-replaced");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    b.tick();
    b.ok(
        "tx_edit_details",
        details(&b, &entry, json!({ "description": "feria" })),
    );
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap();
    let mut batch: Value = serde_json::from_slice(&good.bytes).unwrap();
    let rows = batch["groups"][0]["rows"].as_array_mut().unwrap();
    let later = rows[0]["fields"]["description"].clone();
    let hidden = rows
        .iter_mut()
        .find(|r| r["fields"]["leg"][0] == "hidden")
        .unwrap();
    let since = |value: &Value| json!([value[0], later[1], later[2]]);
    let well_formed = since(&hidden["fields"]["account_id"]);
    hidden["fields"]["account_id"] = well_formed;
    let good_shape = serde_json::to_vec(&batch).unwrap();
    let rows = batch["groups"][0]["rows"].as_array_mut().unwrap();
    let hidden = rows
        .iter_mut()
        .find(|r| r["fields"]["leg"][0] == "hidden")
        .unwrap();
    let good_part = hidden["fields"].clone();
    let mut bad_shapes = Vec::new();
    for fields in [&["leg"][..], &["status"], &["leg", "status"]] {
        let rows = batch["groups"][0]["rows"].as_array_mut().unwrap();
        let mut hidden = rows
            .iter_mut()
            .filter(|r| r["fields"]["leg"][0] == "hidden");
        let hidden = &mut hidden.next().unwrap()["fields"];
        *hidden = good_part.clone();
        for field in fields {
            hidden[*field] = since(&good_part[*field]);
        }
        bad_shapes.push((
            serde_json::to_vec(&batch).unwrap(),
            Err(SyncError::Malformed),
        ));
    }
    let side = format!(
        "SELECT leg, account_id, status, amount_minor FROM posting \
         WHERE entry_id = '{entry}' AND amount_minor < 0"
    );
    let before = a.lines(&side);
    // Only the account may say since when. Said of the owner's own, it moves nothing.
    for (bytes, wanted) in bad_shapes.into_iter().chain([(good_shape, Ok(1))]) {
        let answer = a.engine.apply(&b.peer(), &bytes).map(|a| a.changed);
        assert_eq!(answer, wanted);
        assert_eq!(a.lines(&side), before);
    }
    exchange(&a, &b);
    assert_eq!(a.lines(&side), before);
    assert_eq!(get(&a, &entry)["description"], "feria");
}

/// N-709: whoever entered it, its owner gets it whole.
#[test]
fn no_part_is_hidden_from_the_member_whose_account_it_is() {
    let (a, b) = home("own-account");
    let beto = b.me();
    let account = account_of(&a, &beto, "De Beto", "private", json!({}));
    let entry = split_expense(&a, &account, "20000", &a.halves());
    let alone = a.spend(&account, &food(), "3000", "solo suyo");
    exchange(&a, &b);
    assert_eq!(balance(&b, &account), "-23000");
    for id in [&entry, &alone] {
        let seen = get(&b, id);
        assert_eq!(
            (&seen["isAccountHidden"], &seen["accountId"]),
            (&json!(false), &json!(account))
        );
    }
    assert_eq!(
        b.int("SELECT count(*) FROM posting WHERE leg = 'hidden'"),
        0
    );
}

// ── Hostile bytes ──

/// A partner whose app was changed sets the owner's account; the owner's values end on both.
#[test]
fn the_partners_bytes_never_change_whose_an_account_is_or_who_sees_it() {
    let (a, b) = home("reopened");
    let beto = b.me();
    let sets = [
        ("visibility", "visibility = 'private'".to_owned()),
        ("owner", format!("owner_member_id = '{beto}'")),
        ("currency", "currency_code = 'USD'".to_owned()),
        ("kind", "kind = 'savings'".to_owned()),
    ];
    for (what, set) in sets {
        let account = a.account(what, "shared_full");
        exchange(&a, &b);
        let mine = settings(&a, &account);
        b.forge(
            "account",
            &account,
            &format!("UPDATE account SET {set} WHERE id = '{account}'"),
        );
        exchange(&a, &b);
        assert_eq!(settings(&a, &account), mine, "{what}");
        assert_eq!(settings(&b, &account), mine, "{what}");
    }
    // One made private isn't opened again, and nothing of it leaves.
    let account = a.account("Reservada", "shared_full");
    exchange(&a, &b);
    change(&a, &account, json!({ "visibility": "private" })).unwrap();
    a.spend(&account, &food(), "7654321", "RESERVADO");
    // Two changes, or the one that opens it would change nothing there and not be sent.
    for visibility in ["private", "shared_full"] {
        b.forge(
            "account",
            &account,
            &format!(
                "UPDATE account SET visibility = '{visibility}', sort_order = 3 \
                 WHERE id = '{account}'"
            ),
        );
    }
    super::push(&b, &a);
    assert_eq!(settings(&a, &account)[0], "private");
    assert!(!first_bytes(&a, &b).contains("RESERVADO"));
}

#[test]
fn texts_the_app_never_writes_and_new_rows_nobody_stamped_are_malformed() {
    let (a, b) = home("crafted");
    let account = b.account("Corriente", "shared_full");
    let category = b.category("Mascotas");
    let entry = b.spend(&account, &category, "1000", "uno");
    let leg = b.text(&format!(
        "SELECT min(id) FROM posting WHERE entry_id = '{entry}'"
    ));
    let member = b.me();
    b.rate("2026-11-05", "950,12");
    exchange(&a, &b);
    let long = |n: usize| "x".repeat(n);
    // The longest text a command takes, and one letter more.
    let edges = [
        ("journal_entry", &entry, "description", 500),
        ("journal_entry", &entry, "memo", 2_000),
        ("account", &account, "name", 100),
        ("account", &account, "institution", 100),
        ("account", &account, "number_mask", 20),
        ("member", &member, "display_name", 100),
        ("account", &account, "usual_split_json", 10_000),
        ("category", &category, "icon", 64),
        ("posting", &leg, "memo", 2_000),
    ];
    for (n, (table, row, column, most)) in edges.into_iter().enumerate() {
        for (length, is_taken) in [(most, true), (most + 1, false)] {
            let from = b.twin(&format!("crafted-{n}-{length}"));
            let to = a.twin(&format!("crafted-to-{n}-{length}"));
            from.forge(
                table,
                row,
                &format!(
                    "UPDATE {table} SET {column} = '{}' WHERE id = '{row}'",
                    long(length)
                ),
            );
            let bytes = from.batch_for(&to, &to.hello_for(&from)).unwrap().bytes;
            if is_taken {
                let taken = to.engine.apply(&from.peer(), &bytes);
                assert_eq!(taken.map(|t| t.changed), Ok(1), "{table}.{column}");
            } else {
                assert_refused(&from, &to, &bytes, &SyncError::Malformed);
            }
        }
    }
    let wrong = [
        ("account", &account, "name", ""),
        ("account", &account, "name", "  "),
        ("account", &account, "number_mask", "•••• 44170"),
        ("member", &member, "display_name", ""),
        ("category", &category, "name", ""),
    ];
    for (n, (table, row, column, text)) in wrong.into_iter().enumerate() {
        let from = b.twin(&format!("crafted-wrong-{n}"));
        // The table refuses an empty name, so the bytes say it.
        from.forge(
            table,
            row,
            &format!("UPDATE {table} SET {column} = 'Otro' WHERE id = '{row}'"),
        );
        let good = from.batch_for(&a, &a.hello_for(&from)).unwrap().bytes;
        let mut batch: Value = serde_json::from_slice(&good).unwrap();
        let mut rows = batch["catalogue"].as_array_mut().unwrap().iter_mut();
        let sent = rows.find(|r| r["id"] == **row).unwrap();
        sent["fields"][column][0] = json!(text);
        if table == "category" {
            sent["fields"]["name_key"][0] = json!(text);
        }
        let bytes = serde_json::to_vec(&batch).unwrap();
        assert_refused(&from, &a, &bytes, &SyncError::Malformed);
    }
    // A second rate beside a good one, of which nobody says who made it.
    b.rate("2026-11-06", "951,00");
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    let mut group = batch["groups"][0].clone();
    let row = &mut group["rows"][0];
    row["id"] = json!("0190d000-0000-7000-8000-0000000000f1");
    row["fields"]["rate_date"][0] = json!("2026-11-07");
    for field in row["fields"].as_object_mut().unwrap().values_mut() {
        *field = json!([field[0]]);
    }
    batch["groups"].as_array_mut().unwrap().push(group);
    let bytes = serde_json::to_vec(&batch).unwrap();
    assert_refused(&b, &a, &bytes, &SyncError::Malformed);
    assert_eq!(a.engine.apply(&b.peer(), &good).unwrap().changed, 1);
}
