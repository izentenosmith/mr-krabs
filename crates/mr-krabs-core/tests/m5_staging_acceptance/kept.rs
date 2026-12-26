//! What a change to a review must not lose, bring back or decide by itself: the cases that the
//! review of criteria 13 to 37 found.

use pretty_assertions::assert_eq;

use super::edits::{NAMES, PURCHASES, category_of, counts, pair, salary, unclear_transfer};
use super::*;

/// The ids of a row's candidates.
fn shown(row: &Value) -> Vec<Value> {
    let candidates = array(&row["candidates"]).into_iter();
    candidates.map(|c| c["entryId"].clone()).collect()
}

#[test]
fn c13_a_line_brought_back_forgets_the_matches_of_the_account_it_left() {
    let mut env = Env::new("c13-aside");
    let total = env.spend("checking", "2026-11-11", "Total", 700);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-900\n;TOTAL;-700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.choose(&batch, 3, json!({ "type": "restore" }));
    env.change(&batch, &[3], json!({ "date": "2026-11-11" }));
    assert_eq!(shown(&env.row(&batch, 3)), [json!(total)]);

    let input = json!({ "batchId": batch["id"], "accountId": env.accounts["savings"] });
    env.ok("import_account_set", json!({ "input": input }));
    let row = env.row(&batch, 3);
    assert_eq!(shown(&row), Vec::<Value>::new());
    env.choose(&batch, 3, json!({ "type": "restore" }));
    let merge = json!({ "choice": { "type": "merge", "entryId": total } });
    env.change_refused(&batch, 3, merge);
}

#[test]
fn c13_an_account_keeps_its_kind_while_it_has_a_review() {
    let mut env = Env::new("c13-kind");
    let csv = "Fecha;Detalle;Monto;Cuota\n01/11/2026;TELEVISOR;-10.000;01/03\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let to = |env: &Env, kind: &str| {
        json!({ "id": env.accounts["checking"],
                "input": { "name": "checking", "kind": kind, "currency": "CLP" } })
    };
    let card = to(&env, "credit_card");
    let error = env.refused("account_update", card.clone());
    assert_eq!(field_of(&error), ["kind"]);
    // Everything else can change.
    let mut renamed = to(&env, "checking");
    renamed["input"]["name"] = json!("otra");
    env.ok("account_update", renamed);
    env.ok("import_discard", json!({ "id": batch["id"] }));
    env.ok("account_update", card);
}

#[test]
fn c24_a_line_already_imported_stays_the_users_when_its_sign_is_turned() {
    let mut env = Env::new("c24-seen");
    env.category_rule("tienda");
    let entry = env.spend("checking", "2026-11-03", "Tienda inventada", 1_500);
    let first = env.stage_csv("uno.csv", "checking", SMALL);
    let id = text(&env.row(&first, 3)["id"]);
    env.commit(&first, &BTreeMap::from([(id, entry)]));
    let batch = env.stage_csv("dos.csv", "checking", SMALL);
    env.choose(&batch, 3, json!({ "type": "restore" }));
    let change = env.change(&batch, &[3], json!({ "direction": "credit" }));
    assert_eq!(env.row(&batch, 3)["decision"], "pending");
    assert_eq!(change["askedAgain"][0]["row"]["line"], 3);
    // One that is left out stays out, whoever said so, unless this same change brings it back.
    let untouched = env.stage_csv("tres.csv", "checking", SMALL);
    env.choose(&batch, 3, json!({ "type": "skip" }));
    for (batch, side) in [(&batch, "charge"), (&untouched, "credit")] {
        env.change(batch, &[2, 3], json!({ "direction": side }));
        assert_eq!(env.row(batch, 3)["decision"], "skip");
    }
    let back = json!({ "choice": { "type": "restore" }, "direction": "charge" });
    env.change(&untouched, &[3], back);
    assert_eq!(env.row(&untouched, 3)["decision"], "pending");
}

#[test]
fn c27_a_split_that_was_removed_stays_removed() {
    let mut env = Env::new("c27-back");
    let split = env.sixty_forty();
    let first = env.stage_csv("oct.csv", "mine", PURCHASES);
    env.share_usually(&first, &split, true);
    let batch = env.stage_csv("nov.csv", "mine", PURCHASES);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    env.share(&batch, &[2], &Value::Null);
    let turned = env.change(&batch, &[2], json!({ "direction": "credit" }));
    let back = env.change(&batch, &[2], json!({ "direction": "charge" }));
    let row = env.row(&batch, 2);
    assert_eq!(json!([row["canShare"], row["split"]]), json!([true, null]));
    let said = |c: &Value| c["askedAgain"].to_string().contains("\"split\"");
    assert_eq!((said(&turned), said(&back)), (false, false));
}

#[test]
fn c21_the_other_side_of_an_undone_transfer_waits_even_with_a_category() {
    let mut env = Env::new("c21-waits");
    env.category_rule("abono");
    let (from, to) = unclear_transfer(&mut env);
    pair(&mut env, &from, &to, 2);
    env.change(&from, &[2], json!({ "direction": "credit" }));
    let freed = env.row(&to, 2);
    assert_eq!(freed["categoryId"], json!(pharmacy()));
    assert_eq!(
        json!([freed["decision"], freed["pairedRowId"]]),
        json!(["pending", null])
    );
    // Whatever else is matched later.
    env.stage_csv("otro.csv", "card", SMALL);
    assert_eq!(env.row(&to, 2)["decision"], "pending");
    // Until the user gives it back to the app.
    let row = env.choose(&to, 2, json!({ "type": "restore" }));
    assert_eq!(row["decision"], "create");
}

#[test]
fn c21_a_chosen_transfer_waits_when_its_other_file_goes_and_keeps_waiting() {
    let mut env = Env::new("c21-gone-rule");
    env.category_rule("traspaso");
    env.account("other", json!({ "kind": "savings" }));
    let (from, to) = unclear_transfer(&mut env);
    pair(&mut env, &from, &to, 2);
    env.ok("import_discard", json!({ "id": to["id"] }));
    let row = env.row(&from, 2);
    assert_eq!(row["categoryId"], json!(pharmacy()));
    assert_eq!(decision(&row), json!(["pending", null]));
    // Two that fit it come and go, and it still waits.
    let csv = "Fecha;Detalle;Monto\n10/11/2026;UNO;5.000\n10/11/2026;DOS;5.000\n";
    let other = env.stage_csv("otra.csv", "other", csv);
    let asks = json!(["pending", "choose_match"]);
    assert_eq!(decision(&env.row(&from, 2)), asks);
    env.ok("import_discard", json!({ "id": other["id"] }));
    assert_eq!(decision(&env.row(&from, 2)), json!(["pending", null]));
}

#[test]
fn c21_a_transfer_the_app_found_and_the_user_undid_waits_too() {
    let mut env = Env::new("c21-found");
    env.category_rule("abono");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;TRASPASO;-5.000\n";
    let from = env.stage_csv("cuenta.csv", "checking", csv);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;ABONO UNO;5.000\n";
    let to = env.stage_csv("ahorro.csv", "savings", csv);
    assert_eq!(env.row(&to, 2)["decision"], "transfer");
    env.change(&from, &[2], json!({ "direction": "credit" }));
    assert_eq!(env.row(&to, 2)["decision"], "pending");
    // Once it fits again, so it is.
    env.change(&from, &[2], json!({ "direction": "charge" }));
    assert_eq!(env.row(&to, 2)["decision"], "transfer");
}

#[test]
fn c21_a_line_brought_back_is_still_the_users_when_its_transfer_is_undone() {
    let mut env = Env::new("c21-seen");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;ABONO UNO;5.000\n";
    let entry = env.spend("savings", "2026-10-01", "Otra cosa", 1);
    let first = env.stage_csv("antes.csv", "savings", csv);
    let id = text(&env.row(&first, 2)["id"]);
    env.commit(&first, &BTreeMap::from([(id, entry)]));
    let csv = "Fecha;Detalle;Monto\n10/11/2026;TRASPASO;-5.000\n";
    let from = env.stage_csv("cuenta.csv", "checking", csv);
    let to = "Fecha;Detalle;Monto\n\
              10/11/2026;ABONO UNO;5.000\n\
              11/11/2026;ABONO DOS;5.000\n";
    let to = env.stage_csv("ahorro.csv", "savings", to);
    assert_eq!(env.row(&to, 2)["decision"], "skip");
    env.choose(&to, 2, json!({ "type": "restore" }));
    pair(&mut env, &from, &to, 2);
    env.ok("import_discard", json!({ "id": from["id"] }));
    assert_eq!(env.row(&to, 2)["decision"], "pending");
}

#[test]
fn c23_a_description_that_could_not_be_read_can_be_typed() {
    let mut env = Env::new("c23-text");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    // As the reader leaves a formula that has no result.
    env.sql(
        "UPDATE import_row SET description = '', issues_json = '[{\"code\":\"formula_no_result\",\
             \"field\":\"description\",\"cell\":null,\"isCorrected\":false}]' WHERE row_no = 2",
    );
    assert_eq!(env.row(&batch, 2)["options"], json!(["skip"]));
    let patch = json!({ "description": "Arriendo", "categoryId": food() });
    // Like any cell that couldn't be read, the row starts again with it, and ends as it was sent.
    let both = json!({ "description": "Arriendo", "choice": { "type": "create" } });
    let change = env.change(&batch, &[2], both);
    assert_eq!(change["askedAgain"][0]["dropped"], json!([]));
    assert_eq!(env.row(&batch, 2)["pendingReason"], "category_missing");
    env.change(&batch, &[2], patch);
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([
            row["description"],
            decision(&row),
            row["issues"][0]["isCorrected"]
        ]),
        json!(["Arriendo", ["create", null], true])
    );
    // From then on another text is only a text.
    env.choose(&batch, 2, json!({ "type": "skip" }));
    env.change(&batch, &[2], json!({ "description": "Arriendo dos" }));
    assert_eq!(env.row(&batch, 2)["decision"], "skip");
    // Without it the cell is unread again, and so it is on another account.
    env.change(&batch, &[2], json!({ "description": "" }));
    assert_eq!(env.row(&batch, 2)["options"], json!(["skip"]));
    env.change(&batch, &[2], json!({ "description": "Arriendo" }));
    let input = json!({ "batchId": batch["id"], "accountId": env.accounts["savings"] });
    env.ok("import_account_set", json!({ "input": input }));
    assert_eq!(env.row(&batch, 2)["options"], json!(["skip"]));
}

#[test]
fn c20_a_cuota_and_a_recurring_item_can_be_chosen_once() {
    let mut env = Env::new("c20-links");
    let purchase = json!({ "type": "installment_purchase", "accountId": env.accounts["card"],
        "categoryId": food(), "price": clp(30_000), "installments": 3,
        "installmentAmount": clp(10_000), "firstDueMonth": "2026-11", "date": "2026-10-20",
        "description": "Televisor" });
    env.ok("tx_create", json!({ "input": purchase }));
    let csv = "Fecha;Detalle;Monto;Cuota\n\
               01/11/2026;TELEVISOR;-10.000;01/03\n\
               01/11/2026;TELEVISOR;-10.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let rows = env.rows(&batch);
    let cuota = rows[0]["candidates"][0]["installmentId"].clone();
    assert!(cuota.is_string(), "{rows:?}");
    env.change(&batch, &[2, 3], json!({ "choice": { "type": "skip" } }));
    let choice = json!({ "choice": { "type": "installment_known", "installmentId": cuota } });
    let change = env.change(&batch, &[2, 3], choice);
    assert_eq!(counts(&change), json!([1, 1]));
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["decision"], row["installmentId"]]),
        json!(["installment_known", cuota])
    );

    let item = json!({ "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "amount": { "mode": "exact", "amount": clp(400_000) } });
    let item = env.ok("recurring_upsert", json!({ "input": item }))["id"].clone();
    let csv = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.choose(&batch, 2, json!({ "type": "skip" }));
    let row = env.choose(
        &batch,
        2,
        json!({ "type": "create", "recurringRuleId": item }),
    );
    assert_eq!(
        json!([decision(&row), row["recurringRuleId"]]),
        json!([["create", null], item])
    );
}

#[test]
fn c23_a_changed_amount_asks_for_the_cash_price_again() {
    let mut env = Env::new("c23-amount");
    let csv = "Fecha;Detalle;Monto;Cuota\n01/11/2026;TELEVISOR;diez mil;01/03\n\
               02/11/2026;KIOSCO;-700;\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let patch = json!({ "amount": "-10.000", "categoryId": food(), "cashPrice": "27.000" });
    env.change(&batch, &[2], patch);
    let change = env.change(&batch, &[2], json!({ "amount": "-11.000" }));
    assert_eq!(change["askedAgain"][0]["checkCashPrice"], true);
}

#[test]
fn c29_a_name_reaches_the_row_whose_own_category_was_archived() {
    let mut env = Env::new("c29-archived");
    let batch = env.stage_csv("nov.csv", "checking", NAMES);
    env.change(&batch, &[5], json!({ "categoryId": salary() }));
    let archive = json!({ "id": salary(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    let names = |env: &mut Env| -> Vec<Value> {
        let names = env.unknown(&batch).into_iter();
        names.map(|n| n["name"].clone()).collect()
    };
    assert!(names(&mut env).contains(&json!("Pega")));
    let change = env.resolve(&batch, "Pega", "both", &food());
    assert_eq!(counts(&change), json!([1, 0]));
    assert_eq!(category_of(&env.row(&batch, 5)), json!([food(), "file"]));
    assert!(!names(&mut env).contains(&json!("Pega")));
}

#[test]
fn c30_a_row_that_goes_back_to_new_takes_what_the_rules_give_now() {
    let mut env = Env::new("c30-back");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    env.choose(&batch, 2, json!({ "type": "skip" }));
    env.category_rule("farmacia");
    let row = env.choose(&batch, 2, json!({ "type": "create" }));
    assert_eq!(category_of(&row), json!([pharmacy(), "rule"]));

    // Also one that was a transfer; but the one it has doesn't change by choosing it.
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-700\n";
    let batch = env.stage_csv("dic.csv", "checking", csv);
    let account = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&batch, 2, account);
    let rule = env.category_rule("kiosco");
    let create = json!({ "type": "create" });
    let shown = category_of(&env.choose(&batch, 2, create.clone()));
    assert_eq!(shown, json!([pharmacy(), "rule"]));
    env.ok("rule_delete", json!({ "id": rule }));
    assert_eq!(category_of(&env.choose(&batch, 2, create)), shown);
}

#[test]
fn c33_names_and_people_of_a_review_are_not_logged() {
    let mut env = Env::new("c33-people");
    let mut split = env.household();
    split["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    let batch = env.stage_csv("nov.csv", "mine", NAMES);
    let before = env.logged(0).len();
    env.resolve(&batch, "Pega", "both", &pharmacy());
    env.resolve(&batch, "super", "charges", &food());
    env.share(&batch, &[2], &split);
    assert_eq!(env.logged(before), [""; 0]);
}

#[test]
fn c34_a_file_read_again_leaves_nothing_of_the_review_it_replaces() {
    let mut env = Env::new("c34-again");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    env.change(&batch, &[2], json!({ "memo": "NOTAUNO" }));
    let mut input = env.stage_input("nov.csv", "checking", SMALL.as_bytes(), mapping_of(SMALL));
    input["profile"]["name"] = json!("otro");
    input["replacesBatchId"] = batch["id"].clone();
    let holds = |env: &Env| {
        let files = ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"].map(|f| env.dir.join(f));
        files.iter().any(|f| {
            let bytes = std::fs::read(f).unwrap_or_default();
            bytes.windows(7).any(|w| w == b"NOTAUNO")
        })
    };
    assert!(holds(&env));
    env.ok("import_stage", json!({ "input": input }));
    assert!(!holds(&env));
}

#[test]
fn c36c_a_stored_split_that_cannot_be_read_shares_nothing() {
    let mut env = Env::new("c36c-odd");
    env.household();
    env.sql("UPDATE account SET usual_split_json = '{\"mode\":\"RESERVADO\"}' WHERE name = 'mine'");
    let batch = env.stage_csv("nov.csv", "mine", PURCHASES);
    assert_eq!(batch["arrivedSplit"], Value::Null);
    // One of the review itself is an error, which doesn't quote it.
    env.sql("UPDATE import_batch_local SET arrived_split_json = '{\"mode\":\"RESERVADO\"}'");
    let error = env.call("import_get", json!({ "id": batch["id"] }));
    let error = format!("{:?}", error.unwrap_err());
    assert!(!error.contains("RESERVADO"), "{error}");
}

#[test]
fn c36c_a_household_account_shares_nothing_as_usual() {
    let mut env = Env::new("c36c-household");
    let split = env.sixty_forty();
    env.sql(&format!(
        "UPDATE account SET usual_split_json = '{split}' WHERE id = '{}'",
        env.accounts["checking"]
    ));
    let batch = env.stage_csv("nov.csv", "checking", PURCHASES);
    assert_eq!(batch["arrivedSplit"], Value::Null);
}

#[test]
fn c37_an_expense_on_the_edge_of_what_is_read_is_listed_once() {
    for day in 1..=8 {
        let mut env = Env::new(&format!("c37-{day}"));
        let whole = env.spend("card", &format!("2026-11-0{day}"), "Zapatillas", 90_000);
        let csv = "Fecha;Detalle;Monto;Cuota\n08/11/2026;TIENDA;-30.000;02/03\n";
        let batch = env.stage_csv("nov.csv", "card", csv);
        assert_eq!(shown(&env.row(&batch, 2)), [json!(whole)], "{day}");
    }
}
