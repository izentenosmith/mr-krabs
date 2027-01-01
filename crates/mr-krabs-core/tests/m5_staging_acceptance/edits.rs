//! Changing the rows of a review: criteria 7, 20 to 31, 34, 38 and 39.

use pretty_assertions::assert_eq;

use super::commit::expense;
use super::commit_since::new_in;
use super::*;

impl Env {
    /// Changes the rows on these lines.
    pub(super) fn change(&mut self, batch: &Value, lines: &[u32], patch: Value) -> Value {
        let input = self.change_input(batch, lines, patch);
        self.ok("import_rows_update", json!({ "input": input }))
    }
    pub(super) fn change_input(&mut self, batch: &Value, lines: &[u32], patch: Value) -> Value {
        let ids = self.ids_at(batch, lines);
        json!({ "batchId": batch["id"], "rows": { "type": "ids", "ids": ids }, "patch": patch })
    }
    pub(super) fn change_refused(&mut self, batch: &Value, line: u32, patch: Value) -> ApiError {
        let input = self.change_input(batch, &[line], patch);
        self.refused("import_rows_update", json!({ "input": input }))
    }
    pub(super) fn ids_at(&mut self, batch: &Value, lines: &[u32]) -> Vec<Value> {
        let rows = self.rows(batch);
        lines.iter().map(|l| at(&rows, *l)["id"].clone()).collect()
    }
    pub(super) fn row(&mut self, batch: &Value, line: u32) -> Value {
        at(&self.rows(batch), line).clone()
    }
    pub(super) fn choose(&mut self, batch: &Value, line: u32, choice: Value) -> Value {
        self.change(batch, &[line], json!({ "choice": choice }));
        self.row(batch, line)
    }
    pub(super) fn share(&mut self, batch: &Value, lines: &[u32], split: &Value) -> Value {
        let ids = self.ids_at(batch, lines);
        let input = json!({ "batchId": batch["id"], "rows": { "type": "ids", "ids": ids },
                            "split": split });
        self.ok("import_rows_share", json!({ "input": input }))
    }
    /// Two members, and "mine", an account of the first one. Gives an equal split of both.
    pub(super) fn household(&mut self) -> Value {
        let partner = json!({ "displayName": "Pareja", "color": "member_b" });
        let partner = self.ok("member_add", json!({ "input": partner }))["id"].clone();
        let me = self.ok("app_bootstrap", json!({}))["me"]["id"].clone();
        self.account(
            "mine",
            json!({ "kind": "checking", "scope": "personal", "ownerMemberId": me,
                    "visibility": "shared_full" }),
        );
        json!({ "mode": "equal", "parts": [{ "memberId": me }, { "memberId": partner }] })
    }
    pub(super) fn unknown(&mut self, batch: &Value) -> Vec<Value> {
        array(&self.ok("import_unknown_categories", json!({ "id": batch["id"] })))
    }
    pub(super) fn resolve(
        &mut self,
        batch: &Value,
        name: &str,
        sides: &str,
        category: &str,
    ) -> Value {
        let input = json!({ "batchId": batch["id"], "name": name, "appliesTo": sides,
            "target": { "type": "category", "categoryId": category } });
        self.ok("import_category_resolve", json!({ "input": input }))
    }
}

pub(super) fn counts(change: &Value) -> Value {
    json!([change["changed"], change["skipped"]])
}
pub(super) fn salary() -> String {
    seed_id("income.salary")
}
/// What a row became, as the user reads it.
pub(super) fn category_of(row: &Value) -> Value {
    json!([row["categoryId"], row["categorySource"]])
}

// ───────────────────────────── a card's payment ─────────────────────────────

#[test]
fn c07_a_charge_on_a_card_that_reads_like_its_payment_asks_which_it_is() {
    let mut env = Env::new("c07");
    let paid = env.spend("card", "2026-11-20", "Pago tarjeta", 9_000);
    let phrases = [
        "MONTO CANCELADO",
        "Pago Recibido",
        "SU PAGO - GRACIAS",
        "PAGO TARJETA 1234",
        "PAGO DE TARJETA",
        "PAGO TC",
        "PAYMENT RECEIVED",
        "PAYMENT - THANK YOU",
    ];
    let mut csv = "Fecha;Detalle;Monto;Cuota\n".to_owned();
    for (i, text) in phrases.iter().enumerate() {
        csv += &format!("{:02}/11/2026;{text};-{};\n", i + 1, 1_000 + i);
    }
    csv += "12/11/2026;PAGO NETFLIX;-2.000;\n\
            13/11/2026;REPAGO TCX;-2.100;\n\
            14/11/2026;PAGO TARJETA;-2.200;01/03\n\
            20/11/2026;PAGO TARJETA;-9.000;\n";
    let batch = env.stage_csv("tarjeta.csv", "card", &csv);
    let rows = env.rows(&batch);
    for line in 2..10 {
        let row = at(&rows, line);
        assert_eq!(decision(row), json!(["pending", "maybe_payment"]), "{line}");
    }
    let missing = json!(["pending", "category_missing"]);
    assert_eq!(decision(at(&rows, 10)), missing);
    assert_eq!(decision(at(&rows, 11)), missing);
    assert_eq!(decision(at(&rows, 12)), missing);
    assert_eq!(at(&rows, 13)["matchedEntryId"], json!(paid));

    let elsewhere = "Fecha;Detalle;Monto\n01/11/2026;PAGO TARJETA;-1.000\n";
    let elsewhere = env.stage_csv("cuenta.csv", "checking", elsewhere);
    assert_eq!(decision(&env.rows(&elsewhere)[0]), missing);
}

#[test]
fn c25_a_charge_kept_as_a_purchase_does_not_ask_again() {
    let mut env = Env::new("c25");
    let csv = "Fecha;Detalle;Monto\n01/11/2026;PAGO TARJETA;-1.000\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let row = env.row(&batch, 2);
    assert_eq!(row["options"], json!(["create", "transfer", "skip"]));
    let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
    env.change(&batch, &[2], patch);
    // Another file matches everything again.
    env.stage_csv("nov.csv", "checking", SMALL);
    assert_eq!(decision(&env.row(&batch, 2)), json!(["create", null]));
    assert_eq!(env.get(&batch)["canCommit"], true);
}

#[test]
fn c24_a_charge_turned_into_a_payment_joins_pairs_or_asks_for_its_account() {
    let mut env = Env::new("c24");
    env.category_rule("pago");
    let transfer = json!({ "type": "transfer", "fromAccountId": env.accounts["checking"],
        "toAccountId": env.accounts["card"], "amount": clp(1_000), "date": "2026-11-01",
        "description": "Pago tarjeta" });
    env.ok("tx_create", json!({ "input": transfer }));
    let checking = "Fecha;Detalle;Monto\n05/11/2026;PAGO TARJETA;-2.000\n";
    let checking = env.stage_csv("cuenta.csv", "checking", checking);
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;PAGO TARJETA;-1.000\n\
               05/11/2026;PAGO TARJETA;-2.000\n\
               20/11/2026;PAGO TARJETA;-3.000\n\
               21/11/2026;PAGO TARJETA;-4.000\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    env.change(&batch, &[5], json!({ "categoryId": food() }));
    let change = env.change(&batch, &[2, 3, 4, 5], json!({ "direction": "credit" }));
    assert_eq!(counts(&change), json!([4, 0]));

    let rows = env.rows(&batch);
    let shown: Vec<Value> = rows
        .iter()
        .map(|r| json!([r["amount"]["minor"], decision(r)]))
        .collect();
    let asks = json!(["pending", "account_missing"]);
    assert_eq!(
        json!(shown),
        json!([
            ["1000", ["merge", null]],
            ["2000", ["transfer", null]],
            ["3000", asks],
            // Nor does the category the user chose decide that it is a refund (N-541).
            ["4000", asks],
        ])
    );
    assert_eq!(at(&rows, 3)["pairedRowId"], env.row(&checking, 2)["id"]);
    assert_eq!(category_of(at(&rows, 5)), json!([food(), "user"]));
    let asked: Vec<Value> = array(&change["askedAgain"])
        .iter()
        .map(|a| json!([a["row"]["line"], a["dropped"], a["checkCashPrice"]]))
        .collect();
    assert_eq!(json!(asked), json!([[4, [], false], [5, [], false]]));
    let options = json!(["create", "transfer", "skip"]);
    assert_eq!(at(&rows, 5)["options"], options);

    // The same one again changes nothing, also what was chosen since.
    let account = json!({ "type": "transfer", "accountId": env.accounts["checking"] });
    env.choose(&batch, 4, account);
    let before = env.rows(&batch);
    env.change(&batch, &[2, 3, 4, 5], json!({ "direction": "credit" }));
    assert_eq!(env.rows(&batch), before);
    let refund = env.choose(&batch, 5, json!({ "type": "create" }));
    assert_eq!(
        json!([decision(&refund), refund["isRefund"]]),
        json!([["create", null], true])
    );
    // And back.
    env.change(&batch, &[2, 3, 4, 5], json!({ "direction": "charge" }));
    let back = env.rows(&batch);
    assert_eq!(back[2]["amount"]["minor"], "-3000");
    assert_eq!(decision(&back[2]), json!(["pending", "maybe_payment"]));
}

/// F20
#[test]
fn c24_another_account_gives_back_the_sign_and_the_cells_of_the_file() {
    let mut env = Env::new("c24-account");
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;COMPRA;-1.000\n\
               ayer;KIOSCO;-700\n\
               03/11/2026;CAFE;poco\n";
    let batch = env.stage_csv("nov.csv", "card", csv);
    let fresh = |rows: Vec<Value>| -> Vec<Value> {
        let shown = rows.iter().map(|r| {
            json!([
                r["date"],
                r["amount"],
                r["issues"],
                r["description"],
                r["split"],
                r["cashPrice"],
                r["decision"]
            ])
        });
        shown.collect()
    };
    let before = fresh(env.rows(&batch));
    env.change(
        &batch,
        &[2],
        json!({ "direction": "credit", "description": "Otra" }),
    );
    env.change(&batch, &[3], json!({ "date": "2026-11-02" }));
    env.change(&batch, &[4], json!({ "amount": "-500" }));
    assert_eq!(env.get(&batch)["counts"]["errors"], 0);
    let input = json!({ "batchId": batch["id"], "accountId": env.accounts["checking"] });
    let moved = env.ok("import_account_set", json!({ "input": input }));
    assert_eq!(moved["hasChoices"], false);
    assert_eq!(fresh(env.rows(&batch)), before);
}

#[test]
fn c26_a_turned_line_is_recognised_in_the_next_file() {
    let mut env = Env::new("c26");
    let csv = "Fecha;Detalle;Monto\n01/11/2026;PAGO TARJETA;-1.000\n";
    let batch = env.stage_csv("uno.csv", "card", csv);
    let id = text(&env.row(&batch, 2)["id"]);
    let entry = env.spend("checking", "2026-10-01", "Otro", 1);
    env.change(&batch, &[2], json!({ "direction": "credit" }));
    env.commit(&batch, &BTreeMap::from([(id, entry)]));
    let next = env.stage_csv("dos.csv", "card", csv);
    let row = env.row(&next, 2);
    assert_eq!(
        json!([row["decision"], row["seenBefore"]]),
        json!(["skip", "imported"])
    );
}

// ───────────────────────────── choosing ─────────────────────────────

#[test]
fn c20_any_option_of_a_row_can_be_chosen_and_no_other() {
    let mut env = Env::new("c20");
    let one = env.spend("checking", "2026-11-10", "Cafe uno", 5_000);
    let two = env.spend("checking", "2026-11-10", "Cafe dos", 5_000);
    let income = env.spend("savings", "2026-11-12", "Traspaso", 1);
    env.sql(&format!(
        "UPDATE posting SET amount_minor = CASE WHEN account_id IS NULL THEN -6000 ELSE 6000 END,
             category_id = CASE WHEN account_id IS NULL THEN '{}' END WHERE entry_id = '{income}'",
        salary()
    ));
    let csv = "Fecha;Detalle;Monto\n\
               10/11/2026;CAFE;-5.000\n\
               12/11/2026;TRASPASO;-6.000\n\
               20/11/2026;KIOSCO;-700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["pending", "choose_match"]));
    let options = json!(["create", "merge", "transfer", "skip"]);
    assert_eq!(row["options"], options);

    let merge = |id: &str| json!({ "type": "merge", "entryId": id });
    let row = env.choose(&batch, 2, merge(&one));
    assert_eq!(
        json!([decision(&row), row["matchedEntryId"]]),
        json!([["merge", null], one])
    );
    assert_eq!(env.get(&batch)["hasChoices"], true);
    // Another file matches everything again, and the choice stays.
    env.stage_csv("otro.csv", "savings", SMALL);
    assert_eq!(env.row(&batch, 2)["matchedEntryId"], json!(one));
    let row = env.choose(&batch, 2, merge(&two));
    assert_eq!(row["matchedEntryId"], json!(two));
    for (choice, wanted) in [
        (json!({ "type": "skip" }), json!(["skip", null])),
        (
            json!({ "type": "create" }),
            json!(["pending", "category_missing"]),
        ),
        (
            json!({ "type": "transfer", "accountId": env.accounts["savings"] }),
            json!(["transfer", null]),
        ),
        (
            json!({ "type": "restore" }),
            json!(["pending", "choose_match"]),
        ),
    ] {
        assert_eq!(decision(&env.choose(&batch, 2, choice.clone())), wanted);
    }
    let row = env.row(&batch, 3);
    let options = json!(["create", "convert", "transfer", "skip"]);
    assert_eq!(row["options"], options);
    let convert = json!({ "type": "convert", "entryId": income });
    let row = env.choose(&batch, 3, convert);
    assert_eq!(
        json!([decision(&row), row["matchedEntryId"]]),
        json!([["convert", null], income])
    );

    let own = env.accounts["checking"].clone();
    for (line, choice, field) in [
        (4, merge(&one), "choice"),
        (2, merge(&income), "choice.entryId"),
        (2, merge(NOBODY), "choice.entryId"),
        (4, json!({ "type": "installment_purchase" }), "choice"),
        (4, json!({ "type": "in_opening_balance" }), "choice"),
        (
            4,
            json!({ "type": "create", "recurringRuleId": NOBODY }),
            "choice.recurringRuleId",
        ),
        (
            4,
            json!({ "type": "transfer", "accountId": own }),
            "choice.accountId",
        ),
        (
            4,
            json!({ "type": "transfer", "accountId": NOBODY }),
            "choice.accountId",
        ),
        (
            4,
            json!({ "type": "transfer", "accountId": env.accounts["savings"], "rowId": NOBODY }),
            "choice.rowId",
        ),
    ] {
        let error = env.change_refused(&batch, line, json!({ "choice": choice }));
        assert_eq!(field_of(&error), [field], "{choice}");
    }
}

#[test]
fn c20_a_line_of_a_purchase_in_cuotas_has_its_own_options() {
    let mut env = Env::new("c20-cuotas");
    let csv = "Fecha;Detalle;Monto;Cuota\n\
               01/11/2026;TELEVISOR;-10.000;01/03\n\
               02/11/2026;REFRIGERADOR;-20.000;02/06\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let rows = env.rows(&batch);
    let options = [&rows[0]["options"], &rows[1]["options"]];
    assert_eq!(
        json!(options),
        json!([
            ["installment_purchase", "skip"],
            ["installment_rest", "in_opening_balance", "skip"],
        ])
    );
    // Of 6, from the second one on.
    let rest = [&rows[0]["restCount"], &rows[1]["restCount"]];
    assert_eq!(json!(rest), json!([null, 5]));
    let row = env.choose(&batch, 3, json!({ "type": "in_opening_balance" }));
    assert_eq!(decision(&row), json!(["in_opening_balance", null]));
    let patch = json!({ "choice": { "type": "installment_rest" }, "categoryId": food(),
                        "cashPrice": "90.000" });
    env.change(&batch, &[3], patch);
    let row = env.row(&batch, 3);
    // Five are left, 100.000, so 10.000 of them are interest, and it has no category yet.
    assert_eq!(
        json!([
            decision(&row),
            row["cashPrice"]["minor"],
            row["hasInterest"]
        ]),
        json!([["pending", "category_missing"], "90000", true])
    );
    let patch = json!({ "interestCategoryId": pharmacy() });
    env.change(&batch, &[3], patch);
    let row = env.row(&batch, 3);
    assert_eq!(decision(&row), json!(["installment_rest", null]));
    assert_eq!(row["interestCategoryId"], json!(pharmacy()));
    let too_much = env.change_refused(&batch, 3, json!({ "cashPrice": "100.001" }));
    assert_eq!(field_of(&too_much), ["cashPrice"]);
    env.change(&batch, &[3], json!({ "cashPrice": "" }));
    let row = env.row(&batch, 3);
    assert_eq!(
        json!([
            row["cashPrice"]["minor"],
            row["hasInterest"],
            row["interestCategoryId"]
        ]),
        json!(["100000", false, null])
    );
    let zero = env.change_refused(&batch, 3, json!({ "cashPrice": "0" }));
    assert_eq!(field_of(&zero), ["cashPrice"]);
}

#[test]
fn c20_bringing_back_a_line_already_imported_leaves_it_to_the_user() {
    let mut env = Env::new("c20-seen");
    let entry = env.spend("checking", "2026-11-03", "Tienda inventada", 1_500);
    let first = env.stage_csv("uno.csv", "checking", SMALL);
    let id = text(&env.row(&first, 3)["id"]);
    env.commit(&first, &BTreeMap::from([(id, entry.clone())]));
    let batch = env.stage_csv("dos.csv", "checking", SMALL);
    assert_eq!(decision(&env.row(&batch, 3)), json!(["skip", null]));

    let row = env.choose(&batch, 3, json!({ "type": "restore" }));
    assert_eq!(row["decision"], "pending");
    assert_eq!(row["candidates"][0]["isUsedByEarlierImport"], true);
    env.stage_csv("otro.csv", "savings", SMALL);
    assert_eq!(env.row(&batch, 3)["decision"], "pending");
    let row = env.choose(&batch, 3, json!({ "type": "skip" }));
    assert_eq!(decision(&row), json!(["skip", null]));
}

#[test]
fn c20_two_rows_changed_at_once_never_take_the_same_transaction() {
    let mut env = Env::new("c20-once");
    let coffee = env.spend("checking", "2026-11-10", "Cafe", 5_000);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;CAFE UNO;-5.000\n10/11/2026;CAFE DOS;-5.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let merge = json!({ "choice": { "type": "merge", "entryId": coffee } });
    let change = env.change(&batch, &[2, 3], merge);
    assert_eq!(counts(&change), json!([1, 1]));
    let rows = env.rows(&batch);
    assert_eq!(
        json!([rows[0]["matchedEntryId"], rows[1]["matchedEntryId"]]),
        json!([coffee, null])
    );
}

#[test]
fn c20_a_transaction_already_taken_is_refused_while_another_is_free() {
    let mut env = Env::new("c20-taken");
    let one = env.spend("checking", "2026-11-10", "Cafe", 5_000);
    let two = env.spend("checking", "2026-11-10", "Cafe", 5_000);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;CAFE UNO;-5.000\n10/11/2026;CAFE DOS;-5.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let merge = |id: &str| json!({ "type": "merge", "entryId": id });
    env.choose(&batch, 2, merge(&one));
    let row = env.row(&batch, 3);
    let options = json!(["create", "merge", "transfer", "skip"]);
    assert_eq!(row["options"], options);
    let error = env.change_refused(&batch, 3, json!({ "choice": merge(&one) }));
    assert_eq!(field_of(&error), ["choice.entryId"]);
    let row = env.choose(&batch, 3, merge(&two));
    assert_eq!(row["matchedEntryId"], json!(two));
}

#[test]
fn c20_a_transfer_needs_an_account_that_fits() {
    let mut env = Env::new("c20-transfer");
    let dollars = json!({ "name": "Dólares", "kind": "savings", "currency": "USD" });
    let dollars = env.ok("account_create", json!({ "input": dollars }))["id"].clone();
    let csv = "Fecha;Detalle;Monto\n10/11/2026;TRASPASO;-10.000\n";
    let from = env.stage_csv("cuenta.csv", "checking", csv);
    let error = env.change_refused(
        &from,
        2,
        json!({ "choice": { "type": "transfer", "accountId": dollars } }),
    );
    assert_eq!(error.code, ErrorCode::CurrencyMismatch);
    assert_eq!(field_of(&error), ["choice.accountId"]);

    let to = env.stage_csv("ahorro.csv", "savings", &csv.replace('-', ""));
    let other = env.row(&to, 2)["id"].clone();
    let wrong = json!({ "type": "transfer", "accountId": env.accounts["card"], "rowId": other });
    let error = env.change_refused(&from, 2, json!({ "choice": wrong }));
    assert_eq!(field_of(&error), ["choice.accountId"]);
}

#[test]
fn c20_a_cuota_is_a_transfer_only_with_its_other_side() {
    let mut env = Env::new("c20-side");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;ABONO;10.000\n";
    let to = env.stage_csv("cuenta.csv", "checking", csv);
    let csv = "Fecha;Detalle;Monto;Cuota\n10/11/2026;TELEVISOR;-10.000;02/03\n";
    let from = env.stage_csv("tarjeta.csv", "card", csv);
    let options = ["transfer", "installment_rest", "in_opening_balance", "skip"];
    assert_eq!(env.row(&from, 2)["options"], json!(options));
    let mut choice = json!({ "type": "transfer", "accountId": env.accounts["checking"] });
    let error = env.change_refused(&from, 2, json!({ "choice": choice }));
    assert_eq!(field_of(&error), ["choice.rowId"]);
    choice["rowId"] = env.row(&to, 2)["id"].clone();
    let row = env.choose(&from, 2, choice);
    assert_eq!(decision(&row), json!(["transfer", null]));
}

#[test]
fn c20_a_line_set_aside_can_be_brought_back_and_completed() {
    let mut env = Env::new("c20-aside");
    let total = env.spend("checking", "2026-11-11", "Total", 700);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-900\n;TOTAL;-700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.row(&batch, 3)["decision"], "skip");
    let row = env.choose(&batch, 3, json!({ "type": "restore" }));
    assert_eq!(
        json!([decision(&row), row["options"], row["issues"][0]["code"]]),
        json!([["pending", null], ["skip"], "date_missing"])
    );
    let change = env.change(&batch, &[3], json!({ "date": "2026-11-11" }));
    assert_eq!(change["askedAgain"][0]["row"]["date"], "2026-11-11");
    let row = env.row(&batch, 3);
    // Its matches are shown, and none is proposed.
    assert_eq!(row["candidates"][0]["entryId"], json!(total));
    assert_eq!(decision(&row), json!(["pending", null]));
    let options = json!(["create", "merge", "transfer", "skip"]);
    assert_eq!(row["options"], options);
    let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
    env.change(&batch, &[3], patch);
    assert_eq!(decision(&env.row(&batch, 3)), json!(["create", null]));
}

/// DEC-553: the ledger takes no transaction of 0.
#[test]
fn a_line_of_zero_arrives_omitted_and_can_only_be_omitted() {
    let mut env = Env::new("zero");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-900\n11/11/2026;COMISION;0\n\
               ayer;MANTENCION;0\n12/11/2026;FARMACIA;-800\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let is_omitted = |env: &mut Env, line: u32| {
        let row = env.row(&batch, line);
        assert_eq!(
            json!([decision(&row), row["options"]]),
            json!([["skip", null], ["skip"]]),
            "{line}"
        );
    };
    is_omitted(&mut env, 3);
    is_omitted(&mut env, 4);
    let create = json!({ "choice": { "type": "create" }, "categoryId": food() });
    let restore = json!({ "choice": { "type": "restore" } });
    let mut read = restore.clone();
    read["date"] = json!("2026-11-11");
    for (line, patch) in [(3, create.clone()), (3, restore), (4, read)] {
        let error = env.change_refused(&batch, line, patch);
        assert_eq!(field_of(&error), ["choice"]);
    }
    env.choose(&batch, 3, json!({ "type": "skip" }));
    is_omitted(&mut env, 3);
    // Reading its date doesn't make it a movement, whatever is chosen with it.
    env.change(&batch, &[4], json!({ "date": "2026-11-11" }));
    is_omitted(&mut env, 4);
    let mut dated = create.clone();
    dated["date"] = json!("2026-11-12");
    let change = env.change(&batch, &[4], dated);
    assert_eq!(change["askedAgain"][0]["dropped"], json!(["choice"]));
    is_omitted(&mut env, 4);
    // Among several, it is left as it is and counted.
    let change = env.change(&batch, &[2, 3, 4, 5], create);
    assert_eq!(json!([change["changed"], change["skipped"]]), json!([2, 2]));
    assert_eq!(env.record(&batch)["createdCount"], 2);
}

#[test]
fn c22_the_first_month_of_a_purchase_is_asked_only_where_it_is_needed() {
    let mut env = Env::new("c22-month");
    env.account("plain", json!({ "kind": "credit_card" }));
    let csv = "Fecha;Detalle;Monto;Cuota\n\
               15/11/2026;TELEVISOR;-10.000;01/03\n\
               ayer;REFRIGERADOR;-20.000;01/06\n\
               16/11/2026;KIOSCO;-700;\n";
    let batch = env.stage_csv("nov.csv", "plain", csv);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["pending", "first_due_missing"]));
    for (line, month) in [(2, "2026-10"), (4, "2026-12")] {
        let month = json!({ "firstDueMonth": month });
        let error = env.change_refused(&batch, line, month);
        assert_eq!(field_of(&error), ["firstDueMonth"]);
    }
    env.change(&batch, &[2], json!({ "firstDueMonth": "2026-12" }));
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["installment_purchase", null]));

    // A corrected date can leave the month behind.
    let patch = json!({ "date": "2026-11-02", "firstDueMonth": "2026-11", "categoryId": food() });
    let change = env.change(&batch, &[3], patch);
    assert_eq!(change["askedAgain"], json!([]));
    let change = env.change(&batch, &[3], json!({ "date": "2026-12-02" }));
    let dropped = &change["askedAgain"][0]["dropped"];
    assert_eq!(*dropped, json!(["first_due_month"]));
    // The card's days say the month.
    let known = env.stage_csv("con-dias.csv", "card", csv);
    let error = env.change_refused(&known, 2, json!({ "firstDueMonth": "2026-12" }));
    assert_eq!(field_of(&error), ["firstDueMonth"]);
    // Interest without a price that leaves any.
    let interest = json!({ "interestCategoryId": pharmacy() });
    let error = env.change_refused(&batch, 2, interest);
    assert_eq!(field_of(&error), ["interestCategoryId"]);
}

// ───────────────────────────── the two sides of a transfer ─────────────────────────────

/// A row of "checking" that fits two of "savings", so nothing is proposed.
pub(super) fn unclear_transfer(env: &mut Env) -> (Value, Value) {
    let csv = "Fecha;Detalle;Monto\n10/11/2026;TRASPASO;-5.000\n";
    let from = env.stage_csv("cuenta.csv", "checking", csv);
    let csv = "Fecha;Detalle;Monto\n\
               10/11/2026;ABONO UNO;5.000\n\
               11/11/2026;ABONO DOS;5.000\n";
    let to = env.stage_csv("ahorro.csv", "savings", csv);
    let row = env.row(&from, 2);
    assert_eq!(decision(&row), json!(["pending", "choose_match"]));
    (from, to)
}

pub(super) fn pair(env: &mut Env, from: &Value, to: &Value, line: u32) {
    let other = env.row(to, line);
    let choice = json!({ "type": "transfer", "accountId": env.accounts["savings"],
                         "rowId": other["id"] });
    let row = env.choose(from, 2, choice);
    let other = env.row(to, line);
    for (row, other, account) in [(&row, &other, "savings"), (&other, &row, "checking")] {
        assert_eq!(decision(row), json!(["transfer", null]));
        assert_eq!(row["pairedRowId"], other["id"]);
        assert_eq!(row["transferAccountId"], json!(env.accounts[account]));
    }
}

#[test]
fn c21_a_transfer_is_chosen_and_undone_on_both_rows() {
    let mut env = Env::new("c21");
    let (from, to) = unclear_transfer(&mut env);
    pair(&mut env, &from, &to, 2);
    assert_eq!(env.get(&to)["hasChoices"], true);
    // Another one takes its place.
    pair(&mut env, &from, &to, 3);
    assert_eq!(env.row(&to, 2)["decision"], "pending");

    let undo: [(&Value, u32, Value); 4] = [
        (&from, 2, json!({ "choice": { "type": "skip" } })),
        (&to, 3, json!({ "choice": { "type": "skip" } })),
        (&from, 2, json!({ "direction": "credit" })),
        (&to, 3, json!({ "choice": { "type": "create" } })),
    ];
    for (batch, line, patch) in undo {
        env.change(batch, &[line], patch.clone());
        let (other, line) = if batch == &from { (&to, 3) } else { (&from, 2) };
        let other = env.row(other, line);
        assert_eq!(other["decision"], "pending", "{patch}");
        assert_eq!(
            json!([other["pairedRowId"], other["transferAccountId"]]),
            json!([null, null])
        );
        env.change(&from, &[2], json!({ "direction": "charge" }));
        env.change(&from, &[2], json!({ "choice": { "type": "restore" } }));
        env.change(&to, &[2, 3], json!({ "choice": { "type": "restore" } }));
        pair(&mut env, &from, &to, 3);
    }
}

/// F18, F19
#[test]
fn c21_the_other_row_is_freed_when_its_side_is_moved_or_discarded() {
    let mut env = Env::new("c21-gone");
    env.account("other", json!({ "kind": "savings" }));
    let (from, to) = unclear_transfer(&mut env);
    pair(&mut env, &from, &to, 2);
    let input = json!({ "batchId": to["id"], "accountId": env.accounts["other"] });
    env.ok("import_account_set", json!({ "input": input }));
    let row = env.row(&from, 2);
    assert_eq!(
        json!([row["decision"], row["transferAccountId"]]),
        json!(["pending", null])
    );

    let input = json!({ "batchId": to["id"], "accountId": env.accounts["savings"] });
    env.ok("import_account_set", json!({ "input": input }));
    pair(&mut env, &from, &to, 2);
    env.ok("import_discard", json!({ "id": to["id"] }));
    let row = env.row(&from, 2);
    assert_eq!(
        json!([row["decision"], row["pairedRowId"], row["candidates"]]),
        json!(["pending", null, []])
    );
    assert_eq!(row["options"], json!(["create", "transfer", "skip"]));
    let row = env.choose(&from, 2, json!({ "type": "restore" }));
    assert_eq!(decision(&row), json!(["pending", "category_missing"]));
}

// ───────────────────────────── the other fields ─────────────────────────────

#[test]
fn c22_fields_change_on_one_row_or_on_a_whole_filter_with_exceptions() {
    let mut env = Env::new("c22");
    env.rule(
        "farmacia",
        json!([{ "type": "memo", "text": "de la regla" }, { "type": "status", "status": "pending" }]),
    );
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["memo"], row["status"]]),
        json!(["de la regla", "pending"])
    );
    let patch = json!({ "description": " Remedios ", "memo": "", "status": "cleared",
                        "categoryId": food() });
    let change = env.change(&batch, &[2], patch);
    assert_eq!(counts(&change), json!([1, 0]));
    assert_eq!(change["batch"], env.get(&batch));
    assert_eq!(change["askedAgain"], json!([]));
    let shown = |r: &Value| {
        json!([
            r["description"],
            r["fileDescription"],
            r["memo"],
            r["status"],
            r["categoryId"],
            r["categorySource"],
            decision(r)
        ])
    };
    let ready = json!(["create", null]);
    assert_eq!(
        shown(&env.row(&batch, 2)),
        json!([
            "Remedios",
            "Farmacia Ficticia",
            "",
            "cleared",
            food(),
            "user",
            ready
        ])
    );
    env.change(&batch, &[2], json!({ "description": "" }));
    assert_eq!(env.row(&batch, 2)["description"], "Farmacia Ficticia");

    // Every row but one. An expense category on money coming in is a refund.
    let but = env.ids_at(&batch, &[2]);
    let all = |patch: Value| {
        json!({ "input": { "batchId": batch["id"], "patch": patch,
            "rows": { "type": "filter", "filter": "all", "exceptIds": but } } })
    };
    let change = env.ok(
        "import_rows_update",
        all(json!({ "categoryId": pharmacy() })),
    );
    assert_eq!(counts(&change), json!([2, 0]));
    assert_eq!(env.row(&batch, 4)["isRefund"], true);
    let change = env.ok("import_rows_update", all(json!({ "categoryId": salary() })));
    assert_eq!(counts(&change), json!([1, 1]));
    assert_eq!(env.row(&batch, 3)["categoryId"], json!(pharmacy()));
    env.choose(&batch, 3, json!({ "type": "skip" }));
    let change = env.ok("import_rows_update", all(json!({ "categoryId": food() })));
    assert_eq!(counts(&change), json!([1, 1]));

    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    for (patch, field) in [
        (json!({ "categoryId": NOBODY }), "categoryId"),
        (json!({ "categoryId": pharmacy() }), "categoryId"),
        (json!({ "description": "x".repeat(501) }), "description"),
        (json!({ "memo": "x".repeat(2_001) }), "memo"),
        (json!({ "accountId": env.accounts["savings"] }), "accountId"),
        (json!({ "date": "2026-11-05" }), "date"),
        (json!({ "amount": "-5" }), "amount"),
        (json!({ "installment": "1/3" }), "installment"),
        (json!({ "firstDueMonth": "2026-13" }), "firstDueMonth"),
    ] {
        let error = env.change_refused(&batch, 2, patch.clone());
        assert_eq!(field_of(&error), [field], "{patch}");
    }
}

/// X-1502: rows are saved together, and one that doesn't take the change is left as it was.
#[test]
fn a_category_for_many_rows_is_as_given_one_row_at_a_time() {
    let mut csv = "Fecha;Detalle;Monto\n".to_owned();
    for n in 1..=24 {
        let sign = if n % 6 == 0 { "" } else { "-" };
        csv += &format!("{n:02}/11/2026;COMPRA INVENTADA {n};{sign}{}\n", 1_000 + n);
    }
    let edited = |name: &str, is_together: bool| {
        let mut env = Env::new(name);
        let batch = env.stage_csv("nov.csv", "checking", &csv);
        let savings = env.accounts["savings"].clone();
        for line in [3, 9] {
            env.choose(&batch, line, json!({ "type": "skip" }));
        }
        for line in [5, 14] {
            env.choose(
                &batch,
                line,
                json!({ "type": "transfer", "accountId": savings }),
            );
        }
        let own = env.ids_at(&batch, &[8]);
        let set = |rows: Value, category: String| json!({ "input": { "batchId": batch["id"], "rows": rows, "patch": { "categoryId": category } } });
        env.ok(
            "import_rows_update",
            set(json!({ "type": "ids", "ids": own }), food()),
        );
        let mut sums = [0, 0];
        if is_together {
            let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
            let change = env.ok("import_rows_update", set(every, pharmacy()));
            sums = [&change["changed"], &change["skipped"]].map(|n| n.as_u64().unwrap());
        } else {
            for row in env.rows(&batch) {
                let one = json!({ "type": "ids", "ids": [row["id"]] });
                match env.call("import_rows_update", set(one, pharmacy())) {
                    Ok(change) => sums[0] += change["changed"].as_u64().unwrap(),
                    Err(_) => sums[1] += 1,
                }
            }
        }
        let rows = env.rows(&batch).into_iter().map(|mut row| {
            // The two databases name these their own way.
            for id in ["id", "accountId", "transferAccountId"] {
                row[id] = json!(row[id].is_null());
            }
            row
        });
        (
            sums,
            rows.collect::<Vec<_>>(),
            env.get(&batch)["counts"].clone(),
        )
    };
    let together = edited("together", true);
    assert_eq!(together, edited("apart", false));
    assert!(together.0.iter().all(|n| *n > 0), "{:?}", together.0);
}

#[test]
fn c23_a_correction_starts_the_row_again_and_says_what_was_lost() {
    let mut env = Env::new("c23");
    let split = env.household();
    let coffee = env.spend("mine", "2026-11-10", "Cafe imaginario", 5_000);
    let csv = "Fecha;Detalle;Monto\n\
               ayer;CAFE IMAGINARIO;-5.000\n\
               11/11/2026;KIOSCO;poco\n\
               12/11/2026;SUELDO;mucho\n\
               20/11/2026;UNO;-1\n\
               21/11/2026;DOS;-2\n\
               22/11/2026;TRES;-3\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    let rows = env.rows(&batch);
    assert_eq!(rows[0]["options"], json!(["skip"]));
    assert_eq!(batch["counts"]["errors"], 3);

    // The choice sent with it goes too, when the row ends otherwise.
    let patch = json!({ "date": "2026-11-10", "memo": "nota", "choice": { "type": "create" } });
    let change = env.change(&batch, &[2], patch);
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["decision"], row["matchedEntryId"], row["memo"]]),
        json!(["merge", coffee, "nota"])
    );
    let issue = &row["issues"][0];
    assert_eq!(
        json!([issue["cell"], issue["isCorrected"]]),
        json!(["ayer", true])
    );
    assert_eq!(change["batch"]["counts"]["errors"], 2);
    assert_eq!(
        change["askedAgain"],
        json!([{ "row": row, "dropped": ["choice"], "checkCashPrice": false }])
    );

    // Simply new, as marked: nothing to ask.
    let patch = json!({ "amount": "-700", "categoryId": food(), "choice": { "type": "create" } });
    let change = env.change(&batch, &[3], patch);
    assert_eq!(change["askedAgain"], json!([]));
    env.share(&batch, &[3], &split);
    assert_eq!(env.row(&batch, 3)["split"]["mode"], "equal");
    // Saving the same value is not a correction.
    let change = env.change(&batch, &[3], json!({ "amount": "-700", "memo": "otra" }));
    assert_eq!(change["askedAgain"], json!([]));
    assert_eq!(env.row(&batch, 3)["split"]["mode"], "equal");
    env.change(&batch, &[3], json!({ "status": "pending" }));
    let change = env.change(&batch, &[3], json!({ "amount": "-800" }));
    assert_eq!(change["askedAgain"][0]["dropped"], json!(["split"]));
    let row = env.row(&batch, 3);
    assert_eq!(
        json!([row["split"], category_of(&row), row["memo"], decision(&row)]),
        json!([null, [food(), "user"], "otra", ["create", null]])
    );
    assert_eq!(row["status"], "pending");

    // An income category doesn't fit money going out.
    let patch = json!({ "amount": "900.000", "categoryId": salary() });
    env.change(&batch, &[4], patch);
    let change = env.change(&batch, &[4], json!({ "amount": "-900.000" }));
    assert_eq!(change["askedAgain"][0]["dropped"], json!(["category"]));
    assert_eq!(env.row(&batch, 4)["categoryId"], Value::Null);
    for amount in ["", "0", "cinco", "1,5", "99999999999999999999"] {
        let error = env.change_refused(&batch, 4, json!({ "amount": amount }));
        assert_eq!(field_of(&error), ["amount"], "{amount}");
    }
    let error = env.change_refused(&batch, 2, json!({ "date": "2026-02-30" }));
    assert_eq!(field_of(&error), ["date"]);
}

#[test]
fn c23_a_cash_price_typed_before_a_correction_is_checked_again() {
    let mut env = Env::new("c23-price");
    let csv = "Fecha;Detalle;Monto;Cuota\n01/11/2026;TELEVISOR;-10.000;uno de tres\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let patch = json!({ "installment": "1/3", "categoryId": food(), "cashPrice": "27.000",
                        "interestCategoryId": pharmacy() });
    let change = env.change(&batch, &[2], patch);
    // Typed in this same save.
    assert_eq!(change["askedAgain"], json!([]));
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["installment_purchase", null]));

    let change = env.change(&batch, &[2], json!({ "installment": "1/6" }));
    let asked = &change["askedAgain"][0];
    assert_eq!(
        json!([asked["dropped"], asked["checkCashPrice"]]),
        json!([[], true])
    );
    assert_eq!(env.row(&batch, 2)["cashPrice"]["minor"], "27000");
    // Two of 10.000 are less than that price, so it no longer fits, nor does its interest.
    let change = env.change(&batch, &[2], json!({ "installment": "1/2" }));
    let asked = &change["askedAgain"][0];
    assert_eq!(
        json!([asked["dropped"], asked["checkCashPrice"]]),
        json!([["cash_price", "interest_category"], false])
    );
    // An ordinary purchase.
    env.change(&batch, &[2], json!({ "installment": "" }));
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["installment"], decision(&row), row["cashPrice"]]),
        json!([null, ["create", null], null])
    );
    for wrong in ["3/2", "0/3", "1/73", "x"] {
        let error = env.change_refused(&batch, 2, json!({ "installment": wrong }));
        assert_eq!(field_of(&error), ["installment"], "{wrong}");
    }
}

#[test]
fn c23_a_choice_of_another_number_of_cuotas_is_lost() {
    let mut env = Env::new("c23-cuotas");
    let csv = "Fecha;Detalle;Monto;Cuota\n01/11/2026;TELEVISOR;-10.000;uno de tres\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let patch = json!({ "installment": "1/3", "categoryId": food() });
    env.change(&batch, &[2], patch);
    env.choose(&batch, 2, json!({ "type": "installment_purchase" }));
    let change = env.change(&batch, &[2], json!({ "installment": "1/6" }));
    let asked = &change["askedAgain"][0];
    assert_eq!(asked["dropped"], json!(["choice"]));
    assert_eq!(asked["row"]["decision"], "installment_purchase");
}

/// The next file is compared with the sign the file gives, and a typed amount has its own.
#[test]
fn c24_an_amount_typed_after_turning_another_is_not_turned() {
    let mut env = Env::new("c24-typed");
    let csv = "Fecha;Detalle;Monto\n01/11/2026;UNO;poco\n02/11/2026;DOS;-2\n03/11/2026;TRES;-3\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.change(
        &batch,
        &[2],
        json!({ "amount": "-500", "direction": "credit" }),
    );
    let turned = "SELECT is_flipped || '|' || amount_minor FROM import_row WHERE row_no = 2";
    assert_eq!(env.lines(turned), ["1|500"]);
    env.change(&batch, &[2], json!({ "amount": "700" }));
    assert_eq!(env.lines(turned), ["0|700"]);
}

// ───────────────────────────── sharing ─────────────────────────────

#[test]
fn c27_a_split_is_saved_kept_aside_and_removed() {
    let mut env = Env::new("c27");
    let split = env.household();
    env.category_rule("i");
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;FERIA;-1.000\n\
               02/11/2026;LIBROS;-2.000\n\
               03/11/2026;ABONO MIO;3.000\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    let shareable: Vec<Value> = env
        .rows(&batch)
        .iter()
        .map(|r| r["canShare"].clone())
        .collect();
    assert_eq!(json!(shareable), json!([true, true, false]));
    let change = env.share(&batch, &[2, 3, 4], &split);
    assert_eq!(counts(&change), json!([2, 1]));
    assert_eq!(change["batch"]["hasChoices"], true);
    assert_eq!(env.row(&batch, 2)["split"]["mode"], "equal");

    // Kept aside while the row can't use it.
    let row = env.choose(&batch, 2, json!({ "type": "skip" }));
    assert_eq!(json!([row["split"], row["canShare"]]), json!([null, false]));
    let row = env.choose(&batch, 2, json!({ "type": "restore" }));
    assert_eq!(row["split"]["mode"], "equal");
    let change = env.share(&batch, &[2, 3, 4], &Value::Null);
    assert_eq!(counts(&change), json!([2, 1]));
    assert_eq!(env.row(&batch, 2)["split"], Value::Null);

    let mut fixed = split.clone();
    fixed["mode"] = json!("fixed");
    fixed["parts"][0]["value"] = json!("400");
    fixed["parts"][1]["value"] = json!("600");
    env.share(&batch, &[2], &fixed);
    let row = env.row(&batch, 2);
    assert_eq!(row["split"]["parts"][1]["value"], "600");
    let mut friend = split.clone();
    friend["mode"] = json!("percent");
    friend["parts"] = json!([{ "memberId": split["parts"][0]["memberId"], "value": "70" },
                             { "newParticipantName": "Amistad Inventada", "value": "30" }]);
    env.share(&batch, &[2, 3], &friend);
    let row = env.row(&batch, 3);
    assert_eq!(
        row["split"]["parts"][1]["newParticipantName"],
        "Amistad Inventada"
    );
    // Only Commit creates that friend.
    assert_eq!(
        env.lines("SELECT name FROM external_participant"),
        [""; 0].map(str::to_owned)
    );

    let ids = env.ids_at(&batch, &[2, 3]);
    let mut short = friend.clone();
    short["parts"][1]["value"] = json!("20");
    let alone = json!({ "mode": "equal", "parts": [split["parts"][0]] });
    for wrong in [&fixed, &short, &alone] {
        let input = json!({ "batchId": batch["id"], "split": wrong,
                            "rows": { "type": "ids", "ids": ids } });
        let error = env.refused("import_rows_share", json!({ "input": input }));
        assert_eq!(error.code, ErrorCode::Validation);
        assert!(field_of(&error)[0].starts_with("split"), "{error:?}");
        let is_refused_as_fixed = format!("{error:?}").contains("errors.field.notAllowed");
        assert_eq!(is_refused_as_fixed, wrong["mode"] == "fixed");
    }
    let shared = env.stage_csv("casa.csv", "checking", csv);
    let change = env.share(&shared, &[2, 3], &split);
    assert_eq!(counts(&change), json!([0, 2]));
}

#[test]
fn c27_a_purchase_in_cuotas_is_shared_whole_and_between_members_only() {
    let mut env = Env::new("c27-cuotas");
    let split = env.household();
    let me = split["parts"][0]["memberId"].clone();
    let card = json!({ "kind": "credit_card", "scope": "personal", "ownerMemberId": me,
                       "visibility": "shared_full" });
    env.account("own card", card);
    let csv = "Fecha;Detalle;Monto;Cuota\n01/11/2026;TELEVISOR;-10.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "own card", csv);
    let ids = env.ids_at(&batch, &[2]);
    let fixed = |mine: &str, theirs: &str| {
        let mut fixed = split.clone();
        fixed["mode"] = json!("fixed");
        fixed["parts"][0]["value"] = json!(mine);
        fixed["parts"][1]["value"] = json!(theirs);
        fixed
    };
    let friend = json!({ "mode": "equal",
        "parts": [{ "memberId": me }, { "newParticipantName": "Amistad Inventada" }] });
    for wrong in [fixed("4.000", "6.000"), friend] {
        let input = json!({ "batchId": batch["id"], "split": wrong,
                            "rows": { "type": "ids", "ids": ids } });
        let error = env.refused("import_rows_share", json!({ "input": input }));
        assert_eq!(field_of(&error), ["split"]);
    }
    env.share(&batch, &[2], &fixed("10.000", "20.000"));
    assert_eq!(env.row(&batch, 2)["split"]["mode"], "fixed");
}

#[test]
fn c27_what_the_user_did_wins_over_the_split_of_a_recurring_item() {
    let mut env = Env::new("c27-item");
    let split = env.household();
    let item = json!({ "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["mine"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "split": split,
        "amount": { "mode": "exact", "amount": clp(400_000) } });
    env.ok("recurring_upsert", json!({ "input": item }));
    let csv = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    assert_eq!(env.row(&batch, 2)["split"]["mode"], "equal");
    let plain = json!({ "choice": { "type": "create" }, "categoryId": food() });
    env.change(&batch, &[2], plain);
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["recurringRuleId"], row["split"]]),
        json!([null, null])
    );
    let row = env.choose(&batch, 2, json!({ "type": "restore" }));
    assert_eq!(row["split"]["mode"], "equal");
    env.share(&batch, &[2], &Value::Null);
    env.choose(&batch, 2, json!({ "type": "skip" }));
    let row = env.choose(&batch, 2, json!({ "type": "restore" }));
    assert_eq!(
        json!([row["recurringRuleId"].is_string(), row["split"]]),
        json!([true, null])
    );
}

// ───────────────────────────── the file's categories ─────────────────────────────

pub(super) const NAMES: &str = "Fecha;Detalle;Monto;Categoría\n\
                     01/11/2026;UNO;-1.000;Súper\n\
                     02/11/2026;DOS;-2.000;super\n\
                     03/11/2026;TRES;3.000;SUPER\n\
                     04/11/2026;CUATRO;4.000;Pega\n\
                     05/11/2026;CINCO;-5.000;\n";

#[test]
fn c28_the_names_that_mean_nothing_are_listed_by_side() {
    let mut env = Env::new("c28");
    let batch = env.stage_csv("nov.csv", "checking", NAMES);
    let list = |env: &mut Env, batch: &Value| -> Value {
        let names = env.unknown(batch);
        let shown = names.iter().map(|n| {
            json!([
                n["name"],
                n["chargeCount"],
                n["creditCount"],
                n["suggestedKind"],
                n["isRemembered"]
            ])
        });
        json!(shown.collect::<Vec<_>>())
    };
    assert_eq!(
        list(&mut env, &batch),
        json!([
            ["Súper", 2, 1, "expense", true],
            ["Pega", 0, 1, "income", true]
        ])
    );
    // The sign that most of its rows have (DEC-513).
    let mostly = "Fecha;Detalle;Monto;Categoría\n01/11/2026;A;-1;Mixta\n02/11/2026;B;2;Mixta\n\
                  03/11/2026;C;3;Mixta\n";
    let mostly = env.stage_csv("mixta.csv", "checking", mostly);
    assert_eq!(
        list(&mut env, &mostly),
        json!([["Mixta", 1, 2, "income", true]])
    );

    // A format of the household's on an account it doesn't see whole.
    let me = env.ok("app_bootstrap", json!({}))["me"]["id"].clone();
    env.account(
        "own",
        json!({ "kind": "checking", "scope": "personal", "ownerMemberId": me }),
    );
    let mut input = env.stage_input("mia.csv", "own", NAMES.as_bytes(), mapping_of(NAMES));
    input["profile"]["scope"] = json!("household");
    let batch = env.ok("import_stage", json!({ "input": input }));
    assert_eq!(list(&mut env, &batch)[0][4], false);
}

#[test]
fn c29_a_name_resolved_once_reaches_its_rows_and_waits_for_commit() {
    let mut env = Env::new("c29");
    let batch = env.stage_csv("nov.csv", "checking", NAMES);
    env.change(&batch, &[3], json!({ "categoryId": pharmacy() }));
    let sides = |env: &mut Env| -> Value {
        let names = env.unknown(&batch);
        let shown = names
            .iter()
            .map(|n| json!([n["name"], n["chargeCount"], n["creditCount"]]));
        json!(shown.collect::<Vec<_>>())
    };
    // An income category takes only the credits; the charges stay in the list.
    let change = env.resolve(&batch, "SÚPER", "both", &salary());
    assert_eq!(change["changed"], 1);
    assert_eq!(category_of(&env.row(&batch, 4)), json!([salary(), "file"]));
    assert_eq!(sides(&mut env), json!([["Súper", 1, 0], ["Pega", 0, 1]]));
    let change = env.resolve(&batch, "super", "charges", &food());
    assert_eq!(counts(&change), json!([1, 1]));
    let rows = env.rows(&batch);
    assert_eq!(category_of(at(&rows, 2)), json!([food(), "file"]));
    assert_eq!(category_of(at(&rows, 3)), json!([pharmacy(), "user"]));
    let stored = "SELECT source_name_key || '|' || applies_to FROM import_name ORDER BY 1";
    assert_eq!(env.lines(stored), ["super|charges", "super|credits"]);
    // `both` takes the place of the two.
    env.resolve(&batch, "super", "both", &food());
    assert_eq!(env.lines(stored), ["super|both"]);
    assert_eq!(category_of(&env.row(&batch, 4)), json!([food(), "file"]));
    // And one side of it can change alone.
    env.resolve(&batch, "super", "credits", &salary());
    assert_eq!(env.lines(stored), ["super|charges", "super|credits"]);
    assert_eq!(category_of(&env.row(&batch, 2)), json!([food(), "file"]));
    // Not in the format until Commit.
    assert_eq!(
        env.lines("SELECT source_name FROM import_category_mapping"),
        [""; 0].map(str::to_owned)
    );

    let target = |category: &str| json!({ "type": "category", "categoryId": category });
    let account = json!({ "type": "account", "accountId": env.accounts["savings"] });
    for (name, sides, target, field) in [
        ("Nada", "both", target(&food()), "name"),
        ("Pega", "both", target(NOBODY), "target.categoryId"),
        ("super", "charges", target(&salary()), "target.categoryId"),
        ("Pega", "both", account, "target"),
    ] {
        let input = json!({ "batchId": batch["id"], "name": name, "appliesTo": sides,
                            "target": target });
        let error = env.refused("import_category_resolve", json!({ "input": input }));
        assert_eq!(field_of(&error), [field], "{name} {sides}");
    }
    // Another account forgets them.
    let input = json!({ "batchId": batch["id"], "accountId": env.accounts["savings"] });
    env.ok("import_account_set", json!({ "input": input }));
    assert_eq!(sides(&mut env), json!([["Súper", 2, 1], ["Pega", 0, 1]]));
}

/// F27, F29, F30
#[test]
fn c30_rules_and_category_changes_reach_the_review() {
    let mut env = Env::new("c30");
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               01/11/2026;ABONO TIENDA;1.000;\n\
               02/11/2026;UNO;-2.000;Varios\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["pending", "account_missing"]));
    let rule = json!({ "name": "Tienda", "isEnabled": true, "scope": "household",
        "reviewId": batch["id"],
        "conditions": [{ "type": "description", "op": "contains", "text": "tienda" }],
        "actions": [{ "type": "category", "categoryId": food() }] });
    env.ok("rule_save", json!({ "input": rule }));
    assert_eq!(decision(&env.row(&batch, 2)), json!(["create", null]));

    env.resolve(&batch, "Varios", "charges", &pharmacy());
    let refused = env.refused("category_delete", json!({ "input": { "id": pharmacy() } }));
    assert_eq!(field_of(&refused), ["mergeIntoId"]);
    let merge = json!({ "id": pharmacy(), "mergeIntoId": housing() });
    env.ok("category_delete", json!({ "input": merge }));
    assert_eq!(category_of(&env.row(&batch, 3)), json!([housing(), "file"]));
    assert_eq!(
        env.lines("SELECT category_id FROM import_name"),
        [housing()]
    );
    assert_eq!(env.unknown(&batch), Vec::<Value>::new());
}

#[test]
fn c30_a_category_that_only_a_name_means_is_still_in_use() {
    let mut env = Env::new("c30-name");
    let batch = env.stage_csv("nov.csv", "checking", NAMES);
    env.resolve(&batch, "Pega", "both", &pharmacy());
    env.change(&batch, &[5], json!({ "categoryId": food() }));
    let delete = json!({ "input": { "id": pharmacy() } });
    let refused = env.refused("category_delete", delete);
    assert_eq!(field_of(&refused), ["mergeIntoId"]);
}

/// F49
#[test]
fn c39_a_row_matched_while_its_category_was_archived_is_ready_once_it_is_back() {
    let mut env = Env::new("c39");
    env.category_rule("abono");
    let csv = "Fecha;Detalle;Monto\n02/11/2026;ABONO;2.000\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let archive = |is: bool| json!({ "input": { "id": pharmacy(), "archived": is } });
    env.ok("category_archive", archive(true));
    let waits = json!(["pending", "account_missing"]);
    assert_eq!(decision(&env.row(&batch, 2)), waits);
    env.ok("category_archive", archive(false));
    assert_eq!(decision(&env.row(&batch, 2)), json!(["create", null]));
}

/// F23
#[test]
fn c38_a_candidate_used_by_another_review_says_so() {
    let mut env = Env::new("c38");
    let coffee = env.spend("checking", "2026-11-10", "Cafe imaginario", 5_000);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;CAFE IMAGINARIO;-5.000\n";
    let first = env.stage_csv("uno.csv", "checking", csv);
    let merge = json!({ "type": "merge", "entryId": coffee });
    env.choose(&first, 2, merge.clone());
    let second = env.stage_csv("dos.csv", "checking", &csv.replace("CAFE", "UN CAFE"));
    let row = env.row(&second, 2);
    let used = &row["candidates"][0];
    assert_eq!(
        json!([
            used["entryId"],
            used["takenByDate"],
            used["isUsedByEarlierImport"],
            used["isUsedByAnotherReview"]
        ]),
        json!([coffee, null, false, true])
    );
    assert_eq!(row["options"], json!(["create", "transfer", "skip"]));
    let error = env.change_refused(&second, 2, json!({ "choice": merge }));
    assert_eq!(field_of(&error), ["choice"]);
}

// ───────────────────────────── edges ─────────────────────────────

#[test]
fn c31_only_the_rows_of_an_open_review_change() {
    let mut env = Env::new("c31");
    let batch = env.stage_csv("nov.csv", "checking", NAMES);
    let other = env.stage_csv("otro.csv", "savings", SMALL);
    let split = env.household();
    let target = json!({ "type": "category", "categoryId": food() });
    let calls = |id: &Value, rows: Value| {
        [
            (
                "import_rows_update",
                json!({ "input": { "batchId": id, "rows": rows, "patch": { "memo": "x" } } }),
            ),
            (
                "import_rows_share",
                json!({ "input": { "batchId": id, "rows": rows, "split": split } }),
            ),
        ]
    };
    let names = |id: &Value| {
        let input = json!({ "batchId": id, "name": "Pega", "appliesTo": "both", "target": target });
        [
            ("import_unknown_categories", json!({ "id": id })),
            ("import_category_resolve", json!({ "input": input })),
        ]
    };
    // One of them is of another review, or of none.
    let own = env.row(&batch, 2)["id"].clone();
    for stranger in [env.row(&other, 2)["id"].clone(), json!(NOBODY)] {
        let rows = json!({ "type": "ids", "ids": [own, stranger] });
        for (command, args) in calls(&batch["id"], rows) {
            let error = env.refused(command, args);
            assert_eq!(error.code, ErrorCode::NotFound, "{command}");
        }
    }
    let gone = env.stage_csv("fuera.csv", "savings", &SMALL.replace("990", "991"));
    env.ok("import_discard", json!({ "id": gone["id"] }));
    env.commit(&batch, &BTreeMap::new());
    let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
    for id in [&batch["id"], &gone["id"], &json!(NOBODY)] {
        for (command, args) in calls(id, every.clone()).into_iter().chain(names(id)) {
            let error = env.refused(command, args);
            assert_eq!(error.code, ErrorCode::NotFound, "{command}");
        }
    }
}

#[test]
fn c34_a_discarded_review_leaves_no_text_in_the_database_file() {
    let mut env = Env::new("c34");
    let mut csv = "Fecha;Detalle;Monto;Categoría\n".to_owned();
    for i in 0..400 {
        csv += &format!(
            "01/11/2026;SECRETOUNO {i} {};-{i}1;RUBROUNO\n",
            "x".repeat(200)
        );
    }
    // Only the format stays, and its name with it.
    let bytes = csv.as_bytes();
    let mut input = env.stage_input("reservadouno.csv", "checking", bytes, mapping_of(&csv));
    input["profile"]["name"] = json!("banco");
    let batch = env.ok("import_stage", json!({ "input": input }));
    env.change(
        &batch,
        &[2, 3],
        json!({ "memo": "NOTAUNO", "description": "TEXTOUNO" }),
    );
    env.resolve(&batch, "RUBROUNO", "charges", &food());
    let holds = |env: &Env, word: &str| {
        let files = ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"].map(|f| env.dir.join(f));
        files.iter().any(|f| {
            let bytes = std::fs::read(f).unwrap_or_default();
            bytes.windows(word.len()).any(|w| w == word.as_bytes())
        })
    };
    let words = [
        "SECRETOUNO",
        "RUBROUNO",
        "NOTAUNO",
        "TEXTOUNO",
        "rubrouno",
        "reservadouno",
    ];
    for word in words {
        assert!(holds(&env, word), "{word} was never there");
    }
    env.ok("import_discard", json!({ "id": batch["id"] }));
    for word in words {
        assert!(!holds(&env, word), "{word} is still there");
    }
}

// ───────────────────────────── the usual split (DEC-550) ─────────────────────────────

pub(super) const PURCHASES: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-10.000\n11/11/2026;ABONO;5.000\n\
                         12/11/2026;FERIA;-1\n";

impl Env {
    /// Shares a row and says whether the account's next ones arrive like it.
    pub(super) fn share_usually(&mut self, batch: &Value, split: &Value, is_usual: bool) -> Value {
        let input = self.usual_input(batch, split, is_usual);
        self.ok("import_rows_share", json!({ "input": input }))
    }
    fn usual_input(&mut self, batch: &Value, split: &Value, is_usual: bool) -> Value {
        json!({ "batchId": batch["id"], "split": split, "isUsual": is_usual,
                "rows": { "type": "ids", "ids": self.ids_at(batch, &[2]) } })
    }
    /// Each row's split, as the mode it is in.
    pub(super) fn modes(&mut self, batch: &Value) -> Vec<Value> {
        let rows = self.rows(batch).into_iter();
        rows.map(|r| r["split"]["mode"].clone()).collect()
    }
    /// [`Env::household`]'s two people, `60 / 40`.
    pub(super) fn sixty_forty(&mut self) -> Value {
        let mut split = self.household();
        split["mode"] = json!("percent");
        split["parts"][0]["value"] = json!("60");
        split["parts"][1]["value"] = json!("40");
        // As the app answers it.
        for part in split["parts"].as_array_mut().unwrap() {
            part["participantId"] = Value::Null;
            part["newParticipantName"] = Value::Null;
        }
        split
    }
}

#[test]
fn c36_the_usual_split_of_an_account_reaches_its_next_review() {
    let mut env = Env::new("c36");
    let split = env.sixty_forty();
    let me = split["parts"][0]["memberId"].clone();
    let card = json!({ "kind": "credit_card", "scope": "personal", "ownerMemberId": me,
                       "visibility": "shared_full" });
    env.account("own card", card);
    let csv = "Fecha;Detalle;Monto;Cuota\n10/11/2026;KIOSCO;-10.000;\n11/11/2026;TV;-3.000;01/03\n\
               12/11/2026;SU PAGO;-9.000;\n13/11/2026;ABONO;5.000;\n14/11/2026;FERIA;-2.000;\n";
    let first = env.stage_csv("oct.csv", "own card", csv);
    assert_eq!(
        json!([first["arrivedSplit"], first["hasUsualSplit"]]),
        json!([null, false])
    );
    let change = env.share_usually(&first, &split, true);
    assert_eq!(change["batch"]["hasUsualSplit"], true);

    let next = env.stage_csv("nov.csv", "own card", &csv.replace("/11/", "/12/"));
    assert_eq!(next["arrivedSplit"], split);
    assert_eq!(next["hasChoices"], false);
    // Neither what may be the card's payment nor a credit.
    let modes = env.modes(&next);
    let shared = json!("percent");
    assert_eq!(
        modes,
        [
            shared.clone(),
            shared.clone(),
            Value::Null,
            Value::Null,
            shared
        ]
    );
    assert_eq!(env.row(&next, 2)["split"], split);
    // Kept as a purchase, it is one like the others.
    env.choose(&next, 4, json!({ "type": "create" }));
    assert_eq!(env.row(&next, 4)["split"], split);
    // Each one is changed like any other.
    env.share(&next, &[2], &Value::Null);
    assert_eq!(env.row(&next, 2)["split"], Value::Null);
    let equal = env.usual_input(&next, &split, false);
    let mut equal = equal["split"].clone();
    equal["mode"] = json!("equal");
    for part in equal["parts"].as_array_mut().unwrap() {
        part.as_object_mut().unwrap().remove("value");
    }
    env.share(&next, &[6], &equal);
    assert_eq!(env.row(&next, 6)["split"]["mode"], "equal");
    // Another account's arrive as always.
    let other = env.stage_csv("otra.csv", "mine", PURCHASES);
    assert_eq!(other["arrivedSplit"], Value::Null);
    assert!(env.modes(&other).iter().all(Value::is_null));
}

#[test]
fn c36b_an_open_review_keeps_the_split_it_arrived_with() {
    let mut env = Env::new("c36b");
    let split = env.sixty_forty();
    let first = env.stage_csv("oct.csv", "mine", PURCHASES);
    env.share_usually(&first, &split, true);
    // Only the row that was chosen.
    assert_eq!(
        env.modes(&first),
        [json!("percent"), Value::Null, Value::Null]
    );
    let csv = PURCHASES.replace("-10.000", "poco");
    let next = env.stage_csv("nov.csv", "mine", &csv);
    let change = env.share_usually(&first, &split, false);
    assert_eq!(change["batch"]["hasUsualSplit"], false);
    let read = env.get(&next);
    assert_eq!(
        json!([read["arrivedSplit"], read["hasUsualSplit"]]),
        json!([split, false])
    );
    // The amount that couldn't be read is a purchase like the others once it is typed.
    env.change(&next, &[2], json!({ "amount": "-700" }));
    env.choose(&next, 2, json!({ "type": "create" }));
    assert_eq!(env.row(&next, 2)["split"], split);
    env.change(&next, &[2], json!({ "direction": "credit" }));
    assert_eq!(env.row(&next, 2)["split"], Value::Null);
    env.change(&next, &[2], json!({ "direction": "charge" }));
    assert_eq!(env.row(&next, 2)["split"], split);
    // A split that was removed stays so when the row is corrected.
    env.share(&next, &[2], &Value::Null);
    let change = env.change(&next, &[2], json!({ "amount": "-800" }));
    assert_eq!(change["askedAgain"][0]["dropped"], json!([]));
    assert_eq!(env.row(&next, 2)["split"], Value::Null);
    // The next one arrives as the account says now.
    let last = env.stage_csv("dic.csv", "mine", PURCHASES);
    assert_eq!(last["arrivedSplit"], Value::Null);
    // Another account's review has that account's.
    env.share_usually(&last, &split, true);
    let moved = env.stage_csv("ene.csv", "checking", PURCHASES);
    let mut to = |account: &str| {
        let input = json!({ "batchId": moved["id"], "accountId": env.accounts[account] });
        let batch = env.ok("import_account_set", json!({ "input": input }));
        (batch["arrivedSplit"].clone(), env.modes(&moved)[0].clone())
    };
    assert_eq!(to("mine"), (split.clone(), json!("percent")));
    assert_eq!(to("checking"), (Value::Null, Value::Null));
}

#[test]
fn c36c_a_usual_split_that_no_longer_holds_leaves_the_purchases_unshared() {
    let mut env = Env::new("c36c");
    let split = env.sixty_forty();
    let me = split["parts"][0]["memberId"].clone();
    let batch = env.stage_csv("oct.csv", "mine", PURCHASES);
    env.share_usually(&batch, &split, true);
    let usual = "SELECT usual_split_json FROM account WHERE usual_split_json IS NOT NULL";
    let stored = env.lines(usual)[0].clone();
    let set = |env: &Env, json: &str| {
        env.sql(&format!(
            "UPDATE account SET usual_split_json = '{json}' WHERE usual_split_json IS NOT NULL"
        ));
    };
    // Somebody who is gone.
    let gone = split["parts"][1]["memberId"].as_str().unwrap();
    set(&env, &stored.replace(gone, NOBODY));
    let next = env.stage_csv("nov.csv", "mine", PURCHASES);
    assert_eq!(next["arrivedSplit"], Value::Null);
    assert!(env.modes(&next).iter().all(Value::is_null));

    // A friend has no part in cuotas; the other purchases still have theirs.
    let mut friend = split.clone();
    friend["parts"][1] = json!({ "newParticipantName": "Amistad Inventada", "value": "40" });
    env.share(&batch, &[2], &friend);
    let id = NOBODY;
    env.sql(&format!(
        "INSERT INTO external_participant (id,name,hlc,hlc_device) VALUES ('{id}','Amistad',1,'a')"
    ));
    let card = json!({ "kind": "credit_card", "scope": "personal", "ownerMemberId": me,
                       "visibility": "shared_full" });
    env.account("own card", card);
    let csv = "Fecha;Detalle;Monto;Cuota\n10/11/2026;KIOSCO;-10.000;\n11/11/2026;TV;-3.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "own card", csv);
    friend["parts"][1] = json!({ "participantId": id, "value": "40" });
    env.share_usually(&batch, &friend, true);
    let next = env.stage_csv("tarjeta2.csv", "own card", &csv.replace("/11/", "/12/"));
    assert_eq!(env.modes(&next), [json!("percent"), Value::Null]);
}

#[test]
fn c36d_only_a_split_that_can_be_repeated_is_usual() {
    let mut env = Env::new("c36d");
    let split = env.sixty_forty();
    let batch = env.stage_csv("nov.csv", "mine", PURCHASES);
    let mut fixed = split.clone();
    fixed["mode"] = json!("fixed");
    fixed["parts"][0]["value"] = json!("6.000");
    fixed["parts"][1]["value"] = json!("4.000");
    let mut friend = split.clone();
    friend["parts"][1] = json!({ "newParticipantName": "Amistad Inventada", "value": "40" });
    for wrong in [fixed, friend, Value::Null] {
        let input = env.usual_input(&batch, &wrong, true);
        let error = env.refused("import_rows_share", json!({ "input": input }));
        assert_eq!(field_of(&error), ["isUsual"], "{wrong}");
    }
    // Nobody owns a household account, so nothing of it is shared.
    let batch = env.stage_csv("casa.csv", "checking", PURCHASES);
    let input = env.usual_input(&batch, &split, true);
    env.refused("import_rows_share", json!({ "input": input }));
}

#[test]
fn c36e_the_usual_split_is_logged_as_its_account_is() {
    for (visibility, label) in [("shared_full", "household"), ("private", "private")] {
        let mut env = Env::new(&format!("c36e-{label}"));
        let split = env.sixty_forty();
        let me = split["parts"][0]["memberId"].clone();
        let own = json!({ "kind": "checking", "scope": "personal", "ownerMemberId": me,
                          "visibility": visibility });
        env.account("own", own);
        let batch = env.stage_csv("nov.csv", "own", PURCHASES);
        let before = env.logged(0).len();
        env.share_usually(&batch, &split, true);
        assert_eq!(env.logged(before), [format!("account|upsert|{label}")]);
        let fields = "SELECT group_concat(key) FROM json_each(
                          (SELECT fields_json FROM change_log ORDER BY seq DESC LIMIT 1))";
        assert_eq!(env.lines(fields), ["usual_split_json"]);
        // Said again, nothing changes; and a review that arrives with it logs only its format.
        env.share_usually(&batch, &split, true);
        assert_eq!(env.logged(before).len(), 1);
        env.stage_csv("dic.csv", "own", PURCHASES);
        let logged = env.logged(before + 1);
        assert!(
            logged.iter().all(|l| l.starts_with("import_profile|")),
            "{logged:?}"
        );
        // The account's own form doesn't lose it.
        let form = json!({ "name": "Otra", "kind": "checking", "currency": "CLP",
                           "scope": "personal", "ownerMemberId": me, "visibility": visibility });
        let args = json!({ "id": env.accounts["own"], "input": form });
        env.ok("account_update", args);
        assert_eq!(env.get(&batch)["hasUsualSplit"], true);
    }
}

// ───────────────────────────── a later cuota (DEC-550) ─────────────────────────────

#[test]
fn c37_a_later_cuota_names_the_expense_it_may_be_part_of() {
    let mut env = Env::new("c37");
    let whole = env.spend("card", "2026-10-05", "Zapatillas", 90_000);
    let before = env.ledger();
    // It asks again each month.
    for (name, date, number) in [("nov.csv", "05/11/2026", 2), ("dic.csv", "05/12/2026", 3)] {
        let csv = format!("Fecha;Detalle;Monto;Cuota\n{date};TIENDA;-30.000;0{number}/03\n");
        let batch = env.stage_csv(name, "card", &csv);
        let row = env.row(&batch, 2);
        assert_eq!(decision(&row), json!(["pending", "choose_match"]));
        let shown = &row["candidates"][0];
        assert_eq!(
            json!([shown["kind"], shown["entryId"], row["options"]]),
            json!([
                "whole_purchase",
                whole,
                ["installment_rest", "in_opening_balance", "skip"]
            ])
        );
        // The user omits it, or creates them anyway.
        let anyway = json!({ "choice": { "type": "installment_rest" }, "categoryId": food() });
        env.change(&batch, &[2], anyway);
        assert_eq!(env.row(&batch, 2)["decision"], "installment_rest");
        env.choose(&batch, 2, json!({ "type": "skip" }));
    }
    assert_eq!(env.ledger(), before);
}

/// REQ-516 (MASTER §2, design/DEC-1002): money in reads "+", also before it has a category, and a
/// transfer has no sign.
#[test]
fn a_reviews_amounts_carry_their_sign_except_a_transfers() {
    let mut env = Env::new("signs");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-900\n11/11/2026;ABONO;1200\n12/11/2026;COMISION;0\n13/11/2026;TRASPASO;-5000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let savings = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&batch, 5, savings);
    let shows = |env: &mut Env, line: u32| env.row(&batch, line)["amount"]["display"].clone();
    assert_eq!(shows(&mut env, 2), "\u{2212}$900");
    assert_eq!(shows(&mut env, 3), "+$1.200");
    assert_eq!(shows(&mut env, 4), "$0");
    assert_eq!(shows(&mut env, 5), "$5.000");
    assert_eq!(env.row(&batch, 5)["amount"]["minor"], "-5000");
}

/// REQ-516 (N-552): the page tells a line that is no movement from one the user omitted, and knows
/// which of them can come back.
#[test]
fn an_omitted_line_says_why_and_whether_it_can_come_back() {
    let mut env = Env::new("omitted");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-900\n11/11/2026;COMISION;0\n;TOTAL;-700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let says = |env: &mut Env, line: u32| {
        let row = env.row(&batch, line);
        json!([row["decision"], row["canRestore"], row["isNotMovement"]])
    };
    assert_eq!(says(&mut env, 2), json!(["pending", false, false]));
    assert_eq!(says(&mut env, 3), json!(["skip", false, true]));
    assert_eq!(says(&mut env, 4), json!(["skip", true, true]));

    env.choose(&batch, 2, json!({ "type": "skip" }));
    assert_eq!(says(&mut env, 2), json!(["skip", true, false]));
    // What it says is what happens.
    env.choose(&batch, 2, json!({ "type": "restore" }));
    assert_eq!(says(&mut env, 2), json!(["pending", false, false]));
    env.change_refused(&batch, 3, json!({ "choice": { "type": "restore" } }));
    env.choose(&batch, 4, json!({ "type": "restore" }));
    assert_eq!(says(&mut env, 4)[0], "pending");
    assert_eq!(says(&mut env, 4)[1], false);
}

// ───────────────────────────── what the page has to know (REQ-516) ─────────────────────────────

/// DEC-571 (4): each archived account is named, with the rows of the transfers that go there.
#[test]
fn each_archived_account_is_named_with_the_rows_that_go_there() {
    let mut env = Env::new("archived-each");
    env.account("old", json!({ "kind": "checking" }));
    let csv = "Fecha;Detalle;Monto\n10/11/2026;UNO;-100\n11/11/2026;DOS;-200\n\
               12/11/2026;TRES;-300\n13/11/2026;CUATRO;-400\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    for (line, account) in [(2, "savings"), (3, "old"), (4, "savings")] {
        let to = json!({ "type": "transfer", "accountId": env.accounts[account] });
        env.choose(&batch, line, to);
    }
    env.change(&batch, &[5], new_in(&food()));
    for account in ["savings", "old"] {
        env.ok("account_archive", json!({ "id": env.accounts[account] }));
    }
    let goes = |env: &mut Env, account: &str, lines: &[u32]| {
        let rows: Vec<Value> = lines
            .iter()
            .map(|line| env.row(&batch, *line)["id"].clone())
            .collect();
        json!([
            "account_archived",
            [env.accounts[account]],
            rows.len(),
            rows
        ])
    };
    let says = |env: &mut Env| {
        let batch = env.get(&batch);
        let named = array(&batch["warnings"]).into_iter();
        let mut named: Vec<Value> = named
            .map(|w| json!([w["code"], w["accountIds"], w["rowCount"], w["rowIds"]]))
            .collect();
        named.sort_by_key(|w| w[1].to_string());
        (batch["canCommit"].clone(), named)
    };
    let mut both = vec![
        goes(&mut env, "savings", &[2, 4]),
        goes(&mut env, "old", &[3]),
    ];
    both.sort_by_key(|w| w[1].to_string());
    assert_eq!(says(&mut env), (json!(false), both.clone()));

    // The review's own has no rows to change.
    env.ok("account_archive", json!({ "id": env.accounts["checking"] }));
    both.push(goes(&mut env, "checking", &[]));
    both.sort_by_key(|w| w[1].to_string());
    assert_eq!(says(&mut env), (json!(false), both));

    env.ok(
        "account_unarchive",
        json!({ "id": env.accounts["checking"] }),
    );
    env.ok("account_unarchive", json!({ "id": env.accounts["old"] }));
    let last = vec![goes(&mut env, "savings", &[2, 4])];
    assert_eq!(says(&mut env), (json!(false), last));
    // A row that goes there no more needs nothing.
    env.change(&batch, &[2, 4], json!({ "choice": { "type": "skip" } }));
    assert_eq!(says(&mut env), (json!(true), Vec::new()));
}

/// N-557 (MASTER §2): a transfer already recorded has no sign, as a match and once joined.
#[test]
fn a_recorded_transfer_shows_no_sign() {
    let mut env = Env::new("signs-recorded");
    let transfer = json!({ "type": "transfer", "fromAccountId": env.accounts["checking"],
        "toAccountId": env.accounts["savings"], "amount": clp(5_000), "date": "2026-11-10",
        "description": "A mis ahorros" });
    env.ok("tx_create", json!({ "input": transfer }));
    env.spend("checking", "2026-11-12", "Kiosco", 900);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;A MIS AHORROS;-5000\n12/11/2026;KIOSCO;-900\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let shows = |env: &mut Env, line: u32| {
        let row = env.row(&batch, line);
        let shown = &row["candidates"][0];
        json!([
            row["decision"],
            row["amount"]["display"],
            row["amount"]["minor"],
            shown["kind"],
            shown["amount"]["display"],
        ])
    };
    assert_eq!(
        shows(&mut env, 2),
        json!(["merge", "$5.000", "-5000", "recorded_transfer", "$5.000"])
    );
    let spent = "\u{2212}$900";
    assert_eq!(
        shows(&mut env, 3),
        json!(["merge", spent, "-900", "duplicate", spent])
    );
    // Not joined, it is a charge like any other.
    env.change(&batch, &[2], new_in(&food()));
    assert_eq!(
        shows(&mut env, 2),
        json!([
            "create",
            "\u{2212}$5.000",
            "-5000",
            "recorded_transfer",
            "$5.000"
        ])
    );
    // Nor when it joins an expense, though the transfer fits too.
    let spent = env.spend("checking", "2026-11-10", "A mis ahorros", 5_000);
    // Another file matches everything again.
    env.stage_csv("otro.csv", "savings", SMALL);
    let row = env.choose(&batch, 2, json!({ "type": "merge", "entryId": spent }));
    let candidates = array(&row["candidates"]);
    let mut kinds = candidates.iter().map(|c| &c["kind"]);
    assert!(kinds.any(|k| k == "recorded_transfer"), "{candidates:?}");
    assert_eq!(row["amount"]["display"], "\u{2212}$5.000");
}

/// DEC-549: a charge that reads like the card's payment says so whatever was chosen for it.
#[test]
fn a_charge_that_may_be_the_payment_says_so_after_it_is_decided() {
    let mut env = Env::new("maybe-payment");
    let csv = "Fecha;Detalle;Monto;Cuota\n01/11/2026;PAGO TARJETA;-1.000;\n\
               02/11/2026;KIOSCO;-900;\n03/11/2026;PAGO TARJETA;1.200;\n\
               04/11/2026;PAGO TARJETA;-2.200;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let may = |env: &mut Env| -> Vec<Value> {
        let rows = env.rows(&batch).into_iter();
        rows.map(|r| r["mayBePayment"].clone()).collect()
    };
    let only_the_first = [true, false, false, false].map(Value::from);
    assert_eq!(may(&mut env), only_the_first);
    env.change(&batch, &[2], new_in(&food()));
    assert_eq!(may(&mut env), only_the_first);
    let checking = json!({ "type": "transfer", "accountId": env.accounts["checking"] });
    env.choose(&batch, 2, checking);
    assert_eq!(may(&mut env), only_the_first);

    let elsewhere = "Fecha;Detalle;Monto\n01/11/2026;PAGO TARJETA;-1.000\n";
    let elsewhere = env.stage_csv("cuenta.csv", "checking", elsewhere);
    assert_eq!(env.row(&elsewhere, 2)["mayBePayment"], false);
}

/// F30: "Con error" means that there is a cell left to fix.
#[test]
fn a_category_that_could_not_be_read_is_corrected_by_what_the_row_becomes() {
    let mut env = Env::new("category-cell");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    env.sql(
        "UPDATE import_row SET issues_json = '[{\"code\":\"formula_no_result\",\
             \"field\":\"category\",\"cell\":null,\"isCorrected\":false}]' WHERE row_no IN (2, 3)",
    );
    let says = |env: &mut Env, line: u32| {
        let is_corrected = env.row(&batch, line)["issues"][0]["isCorrected"].clone();
        let failed = env.rows_by(&batch, "errors", 500);
        let is_failed = failed.iter().any(|r| r["line"] == line);
        json!([is_corrected, is_failed, env.get(&batch)["counts"]["errors"]])
    };
    assert_eq!(says(&mut env, 2), json!([false, true, 2]));
    env.change(&batch, &[2], new_in(&pharmacy()));
    assert_eq!(says(&mut env, 2), json!([true, false, 1]));
    // It is missing again without its category.
    let archive = |is: bool| json!({ "input": { "id": pharmacy(), "archived": is } });
    env.ok("category_archive", archive(true));
    assert_eq!(says(&mut env, 2), json!([false, true, 2]));
    env.ok("category_archive", archive(false));
    // A transfer takes none.
    let savings = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&batch, 3, savings);
    assert_eq!(says(&mut env, 3), json!([true, false, 0]));

    // One that has its category and still waits for something else.
    let (from, _) = unclear_transfer(&mut env);
    env.sql(&format!(
        "UPDATE import_row SET issues_json = '[{{\"code\":\"formula_no_result\",\
             \"field\":\"category\",\"cell\":null,\"isCorrected\":false}}]' WHERE batch_id = '{}'",
        text(&from["id"])
    ));
    assert_eq!(env.row(&from, 2)["issues"][0]["isCorrected"], false);
    env.change(&from, &[2], json!({ "categoryId": food() }));
    let row = env.row(&from, 2);
    assert_eq!(
        json!([row["decision"], row["issues"][0]["isCorrected"]]),
        json!(["pending", true])
    );
}

/// F27: an account without its row undoes the pair, and yet the money is counted once.
#[test]
fn a_transfer_sent_without_its_pair_is_recorded_once() {
    let mut env = Env::new("unpaired");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;TRASPASO;-5.000\n";
    let from = env.stage_csv("cuenta.csv", "checking", csv);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;ABONO;5.000\n";
    let to = env.stage_csv("ahorro.csv", "savings", csv);
    assert_eq!(env.row(&from, 2)["pairedRowId"], env.row(&to, 2)["id"]);
    let savings = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&from, 2, savings);
    env.record(&from);
    let entry = env.tx_at(&from, 2)["id"].clone();
    let other = env.row(&to, 2);
    assert_eq!(
        json!([decision(&other), other["matchedEntryId"]]),
        json!([["merge", null], entry])
    );
    env.record(&to);
    assert_eq!(env.entries(), 1);
    assert_eq!(
        ["checking", "savings"].map(|a| env.balance(a)),
        ["-5000", "5000"]
    );
}

/// F41: an amount that can't be shown is not saved.
#[test]
fn the_lowest_amount_is_refused_and_the_page_still_opens() {
    let mut env = Env::new("lowest");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;nada\n11/11/2026;TIENDA;-700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let lowest = json!({ "amount": "-9223372036854775808" });
    let error = env.change_refused(&batch, 2, lowest);
    assert_eq!(field_of(&error), ["amount"]);
    assert_eq!(env.rows(&batch).len(), 2);
}

/// F41: nor does one in the file keep the review from opening.
#[test]
fn a_file_with_the_lowest_amount_still_opens() {
    let mut env = Env::new("lowest-file");
    let csv =
        "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-9223372036854775808\n11/11/2026;TIENDA;-700\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.rows(&batch).len(), 2);
    let row = env.row(&batch, 2);
    let issue = &row["issues"][0];
    assert_eq!(
        json!([row["decision"], row["amount"], issue["code"], issue["cell"]]),
        json!(["pending", null, "amount_unreadable", "-9223372036854775808"])
    );
}

/// F44: only a review's row comes back.
#[test]
fn an_omitted_row_of_a_recorded_import_can_not_come_back() {
    let mut env = Env::new("omitted-recorded");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK_AND_MORE);
    env.change(&batch, &[2], new_in(&food()));
    env.choose(&batch, 3, json!({ "type": "skip" }));
    assert_eq!(env.row(&batch, 3)["canRestore"], true);
    env.record(&batch);
    assert_eq!(env.row(&batch, 3)["canRestore"], false);
    env.change_refused(&batch, 3, json!({ "choice": { "type": "restore" } }));
}

/// F47: a line already imported can come back, and a conversion has no sign.
#[test]
fn an_imported_line_can_come_back_and_a_conversion_has_no_sign() {
    let mut env = Env::new("imported-back");
    let first = env.stage_csv("nov.csv", "checking", KIOSK_AND_MORE);
    env.change(&first, &[2, 3], new_in(&food()));
    env.record(&first);
    let again = env.stage_csv("otra.csv", "checking", KIOSK_AND_MORE);
    let row = env.row(&again, 2);
    assert_eq!(
        json!([row["decision"], row["seenBefore"], row["canRestore"]]),
        json!(["skip", "imported", true])
    );

    let spent = env.spend("checking", "2026-11-20", "A mis ahorros", 5_000);
    let csv = "Fecha;Detalle;Monto\n21/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("ahorro.csv", "savings", csv);
    let row = env.choose(&batch, 2, json!({ "type": "convert", "entryId": spent }));
    assert_eq!(
        json!([row["decision"], row["amount"]["display"]]),
        json!(["convert", "$5.000"])
    );
}

/// F47: the last cuota creates one, and amounts in dollars carry the same signs.
#[test]
fn the_last_cuota_counts_itself_and_dollars_have_their_sign() {
    let mut env = Env::new("last-cuota");
    let csv = "Fecha;Detalle;Monto;Cuota\n10/11/2026;TIENDA;-30.000;03/03\n\
               11/11/2026;OTRA;-30.000;02/03\n12/11/2026;KIOSCO;-900;\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let rows = env.rows(&batch);
    let counts: Vec<&Value> = rows.iter().map(|r| &r["restCount"]).collect();
    assert_eq!(json!(counts), json!([1, 2, null]));

    let dollars = json!({ "name": "usd", "kind": "checking", "currency": "USD" });
    let id = text(&env.ok("account_create", json!({ "input": dollars }))["id"]);
    env.accounts.insert("usd", id);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;CLOUD;-9,50\n11/11/2026;ABONO;20,00\n";
    let batch = env.stage_csv("usd.csv", "usd", csv);
    let rows = env.rows(&batch);
    let shown: Vec<String> = rows.iter().map(|r| text(&r["amount"]["display"])).collect();
    assert!(
        shown[0].starts_with('\u{2212}') && shown[1].starts_with('+'),
        "{shown:?}"
    );
}

const KIOSK_AND_MORE: &str =
    "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-900\n11/11/2026;TIENDA;-700\n";

/// F59: the category sent with a choice is the one recorded, though its rule changed since.
#[test]
fn a_category_sent_with_a_choice_wins_over_a_rule_changed_since() {
    let mut env = Env::new("seen-category");
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    env.category_rule("kiosco");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let seen = env.row(&batch, 2);
    assert_eq!(
        json!([seen["decision"], seen["categoryId"]]),
        json!(["merge", pharmacy()])
    );
    let mut rule = env.ok("rule_list", json!({}))[0].clone();
    rule["actions"] = json!([{ "type": "category", "categoryId": food() }]);
    let rule = json!({ "id": rule["id"], "name": rule["name"], "isEnabled": true,
        "scope": rule["scope"], "conditions": rule["conditions"], "actions": rule["actions"] });
    env.ok("rule_save", json!({ "input": rule }));
    env.change(&batch, &[2], new_in(&pharmacy()));
    assert_eq!(env.row(&batch, 2)["categoryId"], json!(pharmacy()));
}

/// F60: a row shown as a plain one stays so, whatever category it takes.
#[test]
fn a_refund_that_takes_an_income_category_pays_no_item() {
    let mut env = Env::new("refund-item");
    let item = json!({ "name": "Sueldo", "kind": "income",
        "template": { "type": "income", "accountId": env.accounts["checking"],
            "categoryId": salary() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "amount": { "mode": "exact", "amount": clp(400_000) } });
    let item = env.ok("recurring_upsert", json!({ "input": item }));
    let csv = "Fecha;Detalle;Monto\n05/11/2026;SUELDO;400000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.row(&batch, 2)["recurringRuleId"], item["id"]);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    let refund = env.row(&batch, 2);
    assert_eq!(
        json!([refund["isRefund"], refund["recurringRuleId"]]),
        json!([true, null])
    );
    env.change(&batch, &[2], json!({ "categoryId": salary() }));
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([decision(&row), row["categoryId"], row["recurringRuleId"]]),
        json!([["create", null], salary(), null])
    );
    // The user can still say that it pays it.
    let pays = json!({ "type": "create", "recurringRuleId": item["id"] });
    assert_eq!(env.choose(&batch, 2, pays)["recurringRuleId"], item["id"]);
}

/// F109: a refund holds no item, so another line can pay it.
#[test]
fn a_row_made_a_refund_leaves_its_item_to_another_line() {
    let mut env = Env::new("refund-frees-item");
    let item = json!({ "name": "Sueldo", "kind": "income",
        "template": { "type": "income", "accountId": env.accounts["checking"],
            "categoryId": salary() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "amount": { "mode": "exact", "amount": clp(400_000) } });
    let item = env.ok("recurring_upsert", json!({ "input": item }));
    let csv = "Fecha;Detalle;Monto\n05/11/2026;ABONO UNO;400000\n05/11/2026;ABONO DOS;400000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let pays = json!({ "type": "create", "recurringRuleId": item["id"] });
    env.choose(&batch, 2, pays.clone());
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    assert_eq!(env.row(&batch, 2)["isRefund"], true);
    assert_eq!(env.choose(&batch, 3, pays)["recurringRuleId"], item["id"]);
}

/// F70: with its format gone there is nothing to remember the names for.
#[test]
fn the_names_of_a_deleted_format_serve_only_for_this_import() {
    let mut env = Env::new("names-deleted");
    let csv = "Fecha;Detalle;Monto;Categoría\n10/11/2026;KIOSCO;-5000;Rubro raro\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.unknown(&batch)[0]["isRemembered"], true);
    env.ok("import_profile_delete", json!({ "id": batch["profileId"] }));
    assert_eq!(env.unknown(&batch)[0]["isRemembered"], false);
}

/// F80: once the card has its days, the month typed before no longer counts.
#[test]
fn a_month_typed_before_the_card_had_its_days_is_not_used() {
    let mut env = Env::new("month-before-days");
    let card = env.account("plain", json!({ "kind": "credit_card" }));
    let csv = "Fecha;Detalle;Monto;Cuota\n20/11/2026;SOFA;-10.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "plain", csv);
    let typed = json!({ "categoryId": food(), "firstDueMonth": "2027-03" });
    env.change(&batch, &[2], typed);
    assert_eq!(env.row(&batch, 2)["firstDueMonth"], "2027-03");
    let days = json!({ "name": "plain", "kind": "credit_card", "currency": "CLP",
        "statementDay": 10, "dueDay": 25 });
    env.ok("account_update", json!({ "id": card, "input": days }));
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["needsFirstDueMonth"], row["firstDueMonth"]]),
        json!([false, null])
    );
    env.record(&batch);
    let tx = env.tx_at(&batch, 2);
    assert_eq!(tx["installment"]["firstDueMonth"], "2026-12");
}

/// X-580: a payment between people is in no category, so it is neither an income nor an expense.
#[test]
fn a_payment_between_people_shows_no_sign() {
    let mut env = Env::new("between-people");
    let split = env.household();
    let partner = split["parts"][1]["memberId"].clone();
    env.account(
        "theirs",
        json!({ "kind": "checking", "scope": "personal", "ownerMemberId": partner,
                "visibility": "shared_full" }),
    );
    let settled = json!({ "fromAccountId": env.accounts["theirs"],
        "toAccountId": env.accounts["mine"], "amount": clp(1_000), "date": "2026-11-20" });
    env.ok("settlement_create", json!({ "input": settled }));
    let mut shared = expense(&env, "mine", "2026-11-01", "Antes", 4_000);
    shared["split"] = split;
    shared["split"]["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    env.ok("tx_create", json!({ "input": shared }));
    let friend = env.ok("participant_list", json!({}))[0]["id"].clone();
    let shares = env.lines("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    let paid = json!({ "participantId": friend, "shareIds": shares,
        "toAccountId": env.accounts["mine"], "date": "2026-11-25" });
    env.ok("reimbursement_create", json!({ "input": paid }));

    let csv = "Fecha;Detalle;Monto\n20/11/2026;ABONO;1.000\n25/11/2026;ABONO;2.000\n26/11/2026;SUELDO;9.000\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    for (line, display) in [(2, "$1.000"), (3, "$2.000")] {
        let row = env.row(&batch, line);
        let candidate = &row["candidates"][0];
        assert_eq!(
            json!([
                row["decision"],
                row["transfer"],
                row["amount"]["display"],
                candidate["amount"]["display"]
            ]),
            json!(["merge", "between_people", display, display])
        );
    }
    let income = env.row(&batch, 4);
    assert_eq!(
        json!([income["transfer"], income["amount"]["display"]]),
        json!([null, "+$9.000"])
    );
}

#[test]
fn a_purchase_says_its_total_before_its_first_month() {
    let mut env = Env::new("total-before-month");
    env.account("plain", json!({ "kind": "credit_card" }));
    let csv = "Fecha;Detalle;Monto;Cuota\n20/11/2026;SOFA;-10.000;01/03\n21/11/2026;MESA;-10.000;02/03\n22/11/2026;PAN;-10.000;\n";
    let batch = env.stage_csv("tarjeta.csv", "plain", csv);
    let total = |env: &mut Env, line| env.row(&batch, line)["purchaseTotal"]["display"].clone();
    assert_eq!(env.row(&batch, 2)["needsFirstDueMonth"], true);
    assert_eq!(total(&mut env, 2), "$30.000");
    assert_eq!(total(&mut env, 3), "$20.000");
    assert_eq!(total(&mut env, 4), json!(null));
}
