//! Acceptance tests for M7 slice 13 (REQ-720; DEC-760, DEC-779 to 781): a save changes only what
//! the person edited. One test per criterion of the build plan, through the commands. Each form is
//! sent with `opened`, the item as it was when it opened; what changed meanwhile is another save,
//! from the other Mac or another window. Names and amounts are synthetic.

use mr_krabs_core::{ApiError, ErrorCode};
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::{Value, json};

use super::mac::{Mac, food, sync};
use super::visibility::home;
use super::{delivery, info_log, seed_id};

// ── Forms ──

/// An open form: its command, the item and what it showed when it opened. `edited` is what the
/// person changes in it, `newer` what someone else changes meanwhile: the input's key, the value
/// sent, where it is read back and what is read.
struct Form {
    command: &'static str,
    id: String,
    opened: Value,
    edited: Field,
    newer: Field,
}
struct Field(&'static str, Value, &'static str, Value);

fn text(key: &'static str, value: &str, at: &'static str) -> Field {
    Field(key, json!(value), at, json!(value))
}

impl Form {
    fn send(&self, mac: &Mac, input: &Value, opened: Option<&Value>) -> Result<Value, ApiError> {
        send(mac, self.command, &self.id, input, opened)
    }
    fn with(&self, field: &Field) -> Value {
        with(&self.opened, json!({ field.0: field.1 }))
    }
    fn read(&self, mac: &Mac) -> Value {
        read(mac, self.command, &self.id)
    }
    /// Someone else's change, from a form opened after this one.
    fn change_meanwhile(&self, mac: &Mac) {
        self.send(mac, &self.with(&self.newer), None).unwrap();
        assert_eq!(self.shown(mac, &self.newer), self.newer.3);
    }
    fn shown(&self, mac: &Mac, field: &Field) -> Value {
        self.read(mac).pointer(field.2).cloned().unwrap_or_default()
    }
    /// Saves what the person edited, after someone else's change: both stand.
    fn keeps_what_changed_meanwhile(&self, mac: &Mac) {
        self.change_meanwhile(mac);
        self.send(mac, &self.with(&self.edited), Some(&self.opened))
            .unwrap();
        for field in [&self.edited, &self.newer] {
            assert_eq!(self.shown(mac, field), field.3, "{}", self.command);
        }
    }
}

fn send(
    mac: &Mac,
    command: &str,
    id: &str,
    input: &Value,
    opened: Option<&Value>,
) -> Result<Value, ApiError> {
    let mut args = json!({ "input": input });
    if matches!(command, "account_update" | "tx_update") {
        args["id"] = json!(id);
    }
    if let Some(opened) = opened {
        args["opened"] = opened.clone();
    }
    mac.call(command, args)
}
fn save(mac: &Mac, command: &str, id: &str, input: &Value, opened: &Value) {
    send(mac, command, id, input, Some(opened))
        .unwrap_or_else(|e| panic!("{command} {input}: {e} {:?}", e.fields));
}
fn read(mac: &Mac, command: &str, id: &str) -> Value {
    let listed = |list: &str| {
        let all = mac.ok(list, json!({}));
        let found = all.as_array().unwrap().iter().find(|r| r["id"] == id);
        found
            .unwrap_or_else(|| panic!("{id} is not in {list}"))
            .clone()
    };
    match command {
        "account_update" => mac.ok("account_get", json!({ "id": id }))["account"].clone(),
        "recurring_upsert" => listed("recurring_list"),
        "rule_save" => listed("rule_list"),
        _ => mac.ok("tx_get", json!({ "id": id })),
    }
}

/// `input` with these fields changed; `null` leaves the field out.
fn with(input: &Value, changes: Value) -> Value {
    let mut out = input.clone();
    for (key, value) in changes.as_object().unwrap() {
        if value.is_null() {
            out.as_object_mut().unwrap().remove(key);
        } else {
            out[key] = value.clone();
        }
    }
    out
}
fn id(made: &Value) -> String {
    made["id"].as_str().unwrap().to_owned()
}
fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn salary() -> String {
    seed_id("income.salary")
}

/// One Mac with a household of two members, before any other is paired.
fn alone(test: &str) -> Mac {
    let mut mac = Mac::new(test, 1);
    mac.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    mac.ok(
        "member_add",
        json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
    );
    mac.tick();
    mac
}
fn joint(name: &str) -> Value {
    json!({ "name": name, "kind": "checking", "currency": "CLP", "scope": "household",
            "visibility": "shared_full", "institution": "Banco Uno" })
}
fn mine(name: &str) -> Value {
    with(&joint(name), json!({ "scope": "personal" }))
}
fn open_account(mac: &Mac, input: &Value) -> String {
    id(&mac.ok("account_create", json!({ "input": input })))
}
fn expense(account: &str) -> Value {
    json!({ "type": "expense", "accountId": account, "categoryId": food(),
            "amount": clp("10.000"), "date": "2026-11-05", "description": "mercado",
            "memo": "con boleta" })
}
fn enter(mac: &Mac, input: &Value) -> String {
    id(&mac.ok("tx_create", json!({ "input": input })))
}
fn fixed(mac: &Mac, first: &str, second: &str) -> Value {
    let mut split = mac.halves();
    split["mode"] = json!("fixed");
    split["parts"][0]["value"] = json!(first);
    split["parts"][1]["value"] = json!(second);
    split
}
fn shares(tx: &Value) -> Vec<Value> {
    let mut all: Vec<Value> = tx["split"]["shares"]
        .as_array()
        .map(|s| s.iter().map(|s| s["amount"]["minor"].clone()).collect())
        .unwrap_or_default();
    all.sort_by_key(Value::to_string);
    all
}
fn bill(account: &str) -> Value {
    json!({ "name": "Arriendo", "kind": "bill",
            "template": { "type": "expense", "accountId": account, "categoryId": food() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": "2030-01-05", "windowDays": 0,
            "amount": { "mode": "exact", "amount": clp("650.000") }, "description": "pago" })
}
fn rule(name: &str) -> Value {
    json!({ "name": name, "isEnabled": true, "scope": "household",
            "conditions": [{ "type": "description", "op": "contains", "text": "MERCADO" }],
            "actions": [{ "type": "category", "categoryId": food() }] })
}
/// Creates it with a command that also edits, and answers its id and what an edit form sends.
fn made_by(mac: &Mac, command: &str, input: &Value) -> (String, Value) {
    let made = mac.ok(command, json!({ "input": input }));
    let id = id(made.get("rule").unwrap_or(&made));
    let opened = with(input, json!({ "id": id }));
    (id, opened)
}

/// Every form that sends `opened`, open on the second Mac, whose member may save each one. The
/// details are those of an expense the first one's member paid from an account they keep private.
fn five_forms(test: &str) -> (Mac, Mac, Vec<Form>) {
    let (a, b) = home(test);
    let shared = joint("Conjunta");
    let account = open_account(&b, &shared);
    let own = open_account(&b, &mine("De Beto"));
    let entry = enter(&b, &expense(&own));
    let private = open_account(
        &a,
        &with(&mine("De Ana"), json!({ "visibility": "private" })),
    );
    let paid = enter(
        &a,
        &with(&expense(&private), json!({ "split": a.halves() })),
    );
    sync(&a, &b);
    let (recurring, bill) = made_by(&b, "recurring_upsert", &bill(&own));
    let (rule_id, rule) = made_by(&b, "rule_save", &rule("Mercados"));
    let details = json!({ "id": paid, "date": "2026-11-05", "description": "mercado",
                          "memo": "con boleta", "categoryId": food() });
    let words = |command, id, opened| Form {
        command,
        id,
        opened,
        edited: text("description", "feria", "/description"),
        newer: text("memo", "nota nueva", "/memo"),
    };
    let forms = vec![
        Form {
            command: "account_update",
            id: account,
            opened: shared,
            edited: text("name", "Otro nombre", "/name"),
            newer: text("institution", "Banco Dos", "/institution"),
        },
        words("tx_update", entry, expense(&own)),
        words("tx_edit_details", paid, details),
        Form {
            command: "recurring_upsert",
            id: recurring,
            opened: bill,
            edited: text("name", "Otro nombre", "/name"),
            newer: Field("windowDays", json!(3), "/windowDays", json!(3)),
        },
        Form {
            command: "rule_save",
            id: rule_id,
            opened: rule,
            edited: text("name", "Otro nombre", "/name"),
            newer: Field(
                "actions",
                json!([{ "type": "category", "categoryId": delivery() }]),
                "/actions/0/categoryId",
                json!(delivery()),
            ),
        },
    ];
    (a, b, forms)
}

fn logged(mac: &Mac) -> i64 {
    mac.int("SELECT count(*) FROM change_log")
}

// ── The account ──

#[test]
fn c01_a_name_saved_here_and_a_bank_changed_on_the_other_mac_both_stand_on_both() {
    let (a, b) = home("form-tracer");
    let opened = joint("Conjunta");
    let account = open_account(&a, &opened);
    sync(&a, &b);
    let theirs = with(&opened, json!({ "institution": "Banco Dos" }));
    save(&b, "account_update", &account, &theirs, &opened);
    sync(&a, &b);
    let ours = with(&opened, json!({ "name": "Otro nombre" }));
    save(&a, "account_update", &account, &ours, &opened);
    sync(&a, &b);
    for mac in [&a, &b] {
        let now = read(mac, "account_update", &account);
        assert_eq!(now["name"], "Otro nombre");
        assert_eq!(now["institution"], "Banco Dos");
    }
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn c03_an_emptied_field_is_cleared_and_one_filled_meanwhile_stays_filled() {
    let mac = alone("form-cleared");
    let opened = joint("Conjunta");
    let account = open_account(&mac, &opened);
    let newer = with(&opened, json!({ "numberMask": "9876" }));
    save(&mac, "account_update", &account, &newer, &opened);
    let emptied = with(&opened, json!({ "institution": null }));
    save(&mac, "account_update", &account, &emptied, &opened);
    let now = read(&mac, "account_update", &account);
    assert_eq!(now["institution"], Value::Null);
    assert_eq!(now["numberMask"], "9876");
}

#[test]
fn c04_the_card_fields_go_with_the_type_and_stay_when_neither_was_touched() {
    let mac = alone("form-card");
    let plain = joint("Conjunta");
    let card = with(
        &plain,
        json!({ "kind": "credit_card", "creditLimit": clp("500.000"), "statementDay": 5, "dueDay": 20 }),
    );
    let days = |now: &Value| {
        [
            now["kind"].clone(),
            now["statementDay"].clone(),
            now["dueDay"].clone(),
        ]
    };

    // Neither touched: the day changed meanwhile stays, and so does a type changed meanwhile.
    let account = open_account(&mac, &card);
    let newer = with(&card, json!({ "dueDay": 25 }));
    save(&mac, "account_update", &account, &newer, &card);
    let renamed = with(&card, json!({ "name": "Visa" }));
    save(&mac, "account_update", &account, &renamed, &card);
    let now = read(&mac, "account_update", &account);
    assert_eq!(days(&now), [json!("credit_card"), json!(5), json!(25)]);
    assert_eq!(now["name"], "Visa");

    let other = open_account(&mac, &with(&plain, json!({ "name": "Otra" })));
    let opened = with(&plain, json!({ "name": "Otra" }));
    let became = with(&card, json!({ "name": "Otra" }));
    save(&mac, "account_update", &other, &became, &opened);
    let renamed = with(&opened, json!({ "name": "Tercera" }));
    save(&mac, "account_update", &other, &renamed, &opened);
    let now = read(&mac, "account_update", &other);
    assert_eq!(days(&now), [json!("credit_card"), json!(5), json!(20)]);
    assert_eq!(now["creditLimit"]["minor"], "500000");

    // The type edited: its fields go with it, the bank changed meanwhile stays.
    let newer = with(
        &became,
        json!({ "name": "Tercera", "institution": "Banco Dos" }),
    );
    save(&mac, "account_update", &other, &newer, &became);
    save(&mac, "account_update", &other, &opened, &became);
    let now = read(&mac, "account_update", &other);
    assert_eq!(days(&now), [json!("checking"), Value::Null, Value::Null]);
    assert_eq!(now["creditLimit"], Value::Null);
    assert_eq!(now["institution"], "Banco Dos");
}

#[test]
fn c05_an_untouched_owner_scope_or_visibility_stays_as_stored_and_is_not_refused_as_a_move() {
    let (a, b) = home("form-owner");
    let opened = joint("Conjunta");
    let account = open_account(&a, &opened);
    sync(&a, &b);
    // Who created it makes it their own while the partner has the form open.
    let own = with(
        &opened,
        json!({ "scope": "personal", "ownerMemberId": a.me() }),
    );
    save(&a, "account_update", &account, &own, &opened);
    sync(&a, &b);
    let renamed = with(&opened, json!({ "name": "Otro nombre" }));
    save(&b, "account_update", &account, &renamed, &opened);
    let now = read(&b, "account_update", &account);
    assert_eq!(now["name"], "Otro nombre");
    assert_eq!(now["scope"], "personal");
    assert_eq!(now["ownerMemberId"], json!(a.me()));

    let opened = mine("Reservada");
    let account = open_account(&a, &opened);
    let hidden = with(&opened, json!({ "visibility": "private" }));
    save(&a, "account_update", &account, &hidden, &opened);
    let renamed = with(&opened, json!({ "name": "Otro nombre" }));
    save(&a, "account_update", &account, &renamed, &opened);
    let now = read(&a, "account_update", &account);
    assert_eq!(now["name"], "Otro nombre");
    assert_eq!(now["visibility"], "private");
}

/// The form sends an amount as it is shown or as it was typed: both are the same one.
#[test]
fn c19_a_negative_balance_written_another_way_is_not_an_edit_and_another_sign_is() {
    let mac = alone("form-negative");
    let opening = |amount: &str, date: &str| json!({ "openingBalance": { "amount": clp(amount), "date": date } });
    let balance = |account: &str| {
        let now = mac.ok("account_get", json!({ "id": account }));
        now["openingBalance"]["amount"]["minor"].clone()
    };
    let opened = with(&joint("Conjunta"), opening("-$5.000", "2026-01-01"));
    for (n, same) in ["-5000", "\u{2212}5.000", "\u{2212}$5.000", "(5.000)"]
        .into_iter()
        .enumerate()
    {
        let name = json!({ "name": format!("Cuenta {n}") });
        let opened = with(&opened, name);
        let account = open_account(&mac, &opened);
        let newer = with(&opened, opening("-7.000", "2026-01-01"));
        save(&mac, "account_update", &account, &newer, &opened);

        let typed = with(&opened, opening(same, "2026-01-01"));
        let before = logged(&mac);
        save(&mac, "account_update", &account, &typed, &opened);
        assert_eq!(logged(&mac), before, "{same}");
        let ours = with(&typed, json!({ "institution": "Banco Dos" }));
        save(&mac, "account_update", &account, &ours, &opened);
        assert_eq!(balance(&account), "-7000", "{same}");

        // Contrast: the sign is part of the amount.
        let positive = with(&opened, opening("5.000", "2026-01-01"));
        save(&mac, "account_update", &account, &positive, &opened);
        assert_eq!(balance(&account), "5000", "{same}");
    }
}

// ── A transaction ──

#[test]
fn c06_an_amount_saved_here_leaves_the_words_category_and_account_changed_meanwhile() {
    let mac = alone("form-amount");
    let (one, other) = (
        open_account(&mac, &mine("Una")),
        open_account(&mac, &mine("Otra")),
    );
    let opened = expense(&one);
    for (key, value) in [
        ("description", json!("feria")),
        ("date", json!("2026-11-09")),
        ("memo", json!("nota nueva")),
        ("categoryId", json!(delivery())),
        ("accountId", json!(other)),
    ] {
        let entry = enter(&mac, &opened);
        let newer = with(&opened, json!({ key: value }));
        save(&mac, "tx_update", &entry, &newer, &opened);
        let ours = with(&opened, json!({ "amount": clp("5.000") }));
        save(&mac, "tx_update", &entry, &ours, &opened);
        let now = read(&mac, "tx_update", &entry);
        assert_eq!(now[key], value, "{key}");
        assert_eq!(now["amount"]["minor"], "5000", "{key}");
        assert_eq!(mac.broken(), Vec::<String>::new());
    }
}

#[test]
fn c07_a_category_saved_here_leaves_the_amount_and_the_split_changed_meanwhile() {
    let mac = alone("form-category");
    let opened = expense(&open_account(&mac, &mine("Una")));
    let ours = with(&opened, json!({ "categoryId": delivery() }));
    for (newer, amount, parts) in [
        (json!({ "amount": clp("8.000") }), "8000", vec![]),
        (
            json!({ "split": mac.halves() }),
            "10000",
            vec![json!("5000"), json!("5000")],
        ),
    ] {
        let entry = enter(&mac, &opened);
        save(&mac, "tx_update", &entry, &with(&opened, newer), &opened);
        save(&mac, "tx_update", &entry, &ours, &opened);
        let now = read(&mac, "tx_update", &entry);
        assert_eq!(now["categoryId"], json!(delivery()));
        assert_eq!(now["amount"]["minor"], amount);
        assert_eq!(shares(&now), parts);
    }
}

#[test]
fn c08_an_amount_keeps_the_account_it_was_typed_for_when_the_other_one_has_another_currency() {
    let mac = alone("form-currency");
    let pesos = open_account(&mac, &mine("Pesos"));
    let dollars = open_account(&mac, &with(&mine("Dólares"), json!({ "currency": "USD" })));
    let opened = expense(&pesos);
    let entry = enter(&mac, &opened);
    let newer = with(
        &opened,
        json!({ "accountId": dollars, "amount": { "amount": "9,50", "currency": "USD" },
                "memo": "nota nueva" }),
    );
    save(&mac, "tx_update", &entry, &newer, &opened);
    let ours = with(&opened, json!({ "amount": clp("5.000") }));
    save(&mac, "tx_update", &entry, &ours, &opened);
    let now = read(&mac, "tx_update", &entry);
    assert_eq!(now["accountId"], json!(pesos));
    assert_eq!(now["amount"]["currency"], "CLP");
    assert_eq!(now["amount"]["minor"], "5000");
    // Contrast: what the amount doesn't need stays.
    assert_eq!(now["memo"], "nota nueva");
}

#[test]
fn c09_an_amount_and_a_split_in_fixed_amounts_are_saved_together() {
    let mac = alone("form-fixed");
    let account = open_account(&mac, &mine("Una"));
    let base = expense(&account);
    let newer = json!({ "amount": clp("20.000"), "split": fixed(&mac, "8.000", "12.000"),
                        "memo": "nota nueva" });

    // The split edited here is in fixed amounts: it brings its amount.
    let opened = with(&base, json!({ "split": fixed(&mac, "4.000", "6.000") }));
    let entry = enter(&mac, &opened);
    save(
        &mac,
        "tx_update",
        &entry,
        &with(&opened, newer.clone()),
        &opened,
    );
    let ours = with(&opened, json!({ "split": fixed(&mac, "3.000", "7.000") }));
    save(&mac, "tx_update", &entry, &ours, &opened);
    let now = read(&mac, "tx_update", &entry);
    assert_eq!(now["amount"]["minor"], "10000");
    assert_eq!(shares(&now), [json!("3000"), json!("7000")]);
    assert_eq!(now["memo"], "nota nueva");

    // The stored one is, and the amount is edited here: the split goes with it.
    let opened = with(&base, json!({ "split": mac.halves() }));
    let entry = enter(&mac, &opened);
    save(&mac, "tx_update", &entry, &with(&opened, newer), &opened);
    let ours = with(&opened, json!({ "amount": clp("30.000") }));
    save(&mac, "tx_update", &entry, &ours, &opened);
    let now = read(&mac, "tx_update", &entry);
    assert_eq!(now["amount"]["minor"], "30000");
    assert_eq!(shares(&now), [json!("15000"), json!("15000")]);
    assert_eq!(now["memo"], "nota nueva");
}

#[test]
fn c10_money_saved_here_brings_the_type_it_was_typed_for_and_untouched_money_keeps_the_new_one() {
    let mac = alone("form-type");
    let account = open_account(&mac, &mine("Una"));
    let opened = with(&expense(&account), json!({ "split": mac.halves() }));
    let newer = with(
        &opened,
        json!({ "type": "income", "categoryId": salary(), "amount": clp("90.000"), "split": null,
                "memo": "nota nueva" }),
    );
    let entry = enter(&mac, &opened);
    save(&mac, "tx_update", &entry, &newer, &opened);
    let ours = with(&opened, json!({ "amount": clp("5.000") }));
    save(&mac, "tx_update", &entry, &ours, &opened);
    let now = read(&mac, "tx_update", &entry);
    assert_eq!(now["kind"], "expense");
    assert_eq!(now["categoryId"], json!(food()));
    assert_eq!(now["amount"]["minor"], "5000");
    assert_eq!(shares(&now), [json!("2500"), json!("2500")]);
    assert_eq!(now["memo"], "nota nueva");

    let entry = enter(&mac, &opened);
    save(&mac, "tx_update", &entry, &newer, &opened);
    let ours = with(&opened, json!({ "description": "feria" }));
    save(&mac, "tx_update", &entry, &ours, &opened);
    let now = read(&mac, "tx_update", &entry);
    assert_eq!(now["kind"], "income");
    assert_eq!(now["categoryId"], json!(salary()));
    assert_eq!(now["amount"]["minor"], "90000");
    assert_eq!(now["description"], "feria");
}

#[test]
fn c11_each_detail_of_a_transaction_on_a_hidden_account_is_kept_when_untouched() {
    let (_a, b, forms) = five_forms("form-details");
    let form = forms
        .iter()
        .find(|f| f.command == "tx_edit_details")
        .unwrap();
    let changes = [
        (
            "date",
            json!("2026-11-05"),
            json!("2026-11-09"),
            json!("2026-11-12"),
        ),
        (
            "description",
            json!("mercado"),
            json!("feria"),
            json!("otra"),
        ),
        (
            "memo",
            json!("con boleta"),
            json!("nota nueva"),
            json!("otra nota"),
        ),
        (
            "categoryId",
            json!(food()),
            json!(delivery()),
            json!(seed_id("expense.food.restaurants")),
        ),
    ];
    for (edited, _, _, ours) in &changes {
        // Back to what the form opened with, then everything changes but what it will edit.
        form.send(&b, &form.opened, None).unwrap();
        let mut newer = form.opened.clone();
        for (key, _, theirs, _) in changes.iter().filter(|c| c.0 != *edited) {
            newer[key] = theirs.clone();
        }
        form.send(&b, &newer, None).unwrap();
        let input = with(&form.opened, json!({ *edited: ours }));
        form.send(&b, &input, Some(&form.opened)).unwrap();
        let now = form.read(&b);
        for (key, _, theirs, _) in &changes {
            let expected = if key == edited { ours } else { theirs };
            assert_eq!(&now[key], expected, "{key} after editing {edited}");
        }
    }
}

// ── A recurring item and a rule ──

#[test]
fn c12_a_recurring_items_name_saved_here_leaves_its_amount_repetition_and_split() {
    let mac = alone("form-recurring");
    let input = bill(&open_account(&mac, &mine("Una")));
    for (newer, at, shown) in [
        (
            json!({ "amount": { "mode": "exact", "amount": clp("700.000") } }),
            "/amount/amount/minor",
            json!("700000"),
        ),
        (
            json!({ "recurrence": { "freq": "monthly", "interval": 2, "monthDay": 5 } }),
            "/recurrence/interval",
            json!(2),
        ),
        (
            json!({ "split": mac.halves() }),
            "/split/mode",
            json!("equal"),
        ),
    ] {
        let (id, opened) = made_by(&mac, "recurring_upsert", &input);
        save(
            &mac,
            "recurring_upsert",
            &id,
            &with(&opened, newer),
            &opened,
        );
        let ours = with(&opened, json!({ "name": "Otro nombre" }));
        save(&mac, "recurring_upsert", &id, &ours, &opened);
        let now = read(&mac, "recurring_upsert", &id);
        assert_eq!(now["name"], "Otro nombre");
        assert_eq!(now.pointer(at), Some(&shown), "{at}");
    }
}

#[test]
fn c13_a_rules_name_saved_here_leaves_its_conditions_actions_and_scope_and_their_rows() {
    let mac = alone("form-rule");
    let memo = json!({ "type": "memo", "text": "receta" });
    let category = json!({ "type": "category", "categoryId": food() });
    for (n, newer, at, shown) in [
        (
            1,
            json!({ "conditions": [{ "type": "description", "op": "contains", "text": "FERIA" }] }),
            "/conditions/0/text",
            json!("FERIA"),
        ),
        (
            2,
            json!({ "actions": [category, memo] }),
            "/actions/1/text",
            json!("receta"),
        ),
        (3, json!({ "scope": "device" }), "/scope", json!("device")),
    ] {
        let (id, opened) = made_by(&mac, "rule_save", &rule(&format!("Regla {n}")));
        save(&mac, "rule_save", &id, &with(&opened, newer), &opened);
        let rows = || {
            mac.lines(&format!(
                "SELECT id FROM rule_condition WHERE rule_id = '{id}' AND deleted = 0 ORDER BY id"
            ))
        };
        let before = rows();
        let ours = with(&opened, json!({ "name": format!("Otra {n}") }));
        save(&mac, "rule_save", &id, &ours, &opened);
        let now = read(&mac, "rule_save", &id);
        assert_eq!(now["name"], json!(format!("Otra {n}")));
        assert_eq!(now.pointer(at), Some(&shown), "{at}");
        assert_eq!(rows(), before, "{at}");
    }
}

// ── Every form ──

#[test]
fn c16_a_save_with_nothing_edited_logs_nothing_and_answers_the_item_as_stored() {
    let (_a, b, forms) = five_forms("form-nothing");
    for form in &forms {
        form.change_meanwhile(&b);
        let (stored, before) = (form.read(&b), logged(&b));
        let answer = form.send(&b, &form.opened, Some(&form.opened)).unwrap();
        assert_eq!(
            answer.get("rule").unwrap_or(&answer),
            &stored,
            "{}",
            form.command
        );
        assert_eq!(form.read(&b), stored, "{}", form.command);
        assert_eq!(logged(&b), before, "{}", form.command);
    }
}

/// The partner's account that only they may change (DEC-759): saved as it was, there is nothing to
/// refuse.
#[test]
fn c16_the_partners_closed_account_saved_as_it_was_writes_nothing_and_is_not_refused() {
    let (a, b) = home("form-closed");
    for visibility in ["private", "shared_summary"] {
        let opened = with(
            &mine(&format!("De Beto {visibility}")),
            json!({ "visibility": visibility, "ownerMemberId": b.me() }),
        );
        let account = open_account(&a, &opened);
        let (stored, before) = (read(&a, "account_update", &account), a.everything());
        // Contrast: it is closed to her, with or without what the form opened with.
        let renamed = with(&opened, json!({ "name": "Otro nombre" }));
        for (input, opened) in [(&opened, None), (&renamed, None), (&renamed, Some(&opened))] {
            let e = send(&a, "account_update", &account, input, opened).unwrap_err();
            assert_eq!(e.code, ErrorCode::Conflict, "{visibility}");
        }
        let answer = send(&a, "account_update", &account, &opened, Some(&opened))
            .unwrap_or_else(|e| panic!("{visibility}: {e}"));
        assert_eq!(answer, stored, "{visibility}");
        assert_eq!(a.everything(), before, "{visibility}");
    }
}

/// An entry on the partner's closed account that this member still sees: its words are theirs to
/// change and its money isn't, as without `opened`.
#[test]
fn c27_the_words_of_an_entry_whose_money_is_closed_are_saved_and_its_money_is_refused() {
    let (a, b) = home("form-closed-money");
    let closed = open_account(
        &a,
        &with(
            &mine("De Beto"),
            json!({ "visibility": "shared_summary", "ownerMemberId": b.me() }),
        ),
    );
    let opened = with(&expense(&closed), json!({ "split": a.halves() }));
    let form = Form {
        command: "tx_update",
        id: enter(&a, &opened),
        opened: opened.clone(),
        edited: text("description", "feria", "/description"),
        newer: text("memo", "nota nueva", "/memo"),
    };
    let money = |now: &Value| [now["amount"].clone(), now["accountId"].clone()];
    let before = (money(&form.read(&a)), shares(&form.read(&a)));
    form.keeps_what_changed_meanwhile(&a);
    let now = form.read(&a);
    assert_eq!((money(&now), shares(&now)), before);

    let own = open_account(&a, &mine("De Ana"));
    let kept = a.everything();
    for change in [
        json!({ "amount": clp("30.000") }),
        json!({ "accountId": own }),
        json!({ "split": null }),
    ] {
        let input = with(&opened, change.clone());
        for opened in [None, Some(&opened)] {
            let e = form.send(&a, &input, opened).unwrap_err();
            assert_eq!(e.code, ErrorCode::Conflict, "{change}");
        }
    }
    form.send(&a, &opened, Some(&opened)).unwrap();
    assert_eq!(a.everything(), kept);
}

#[test]
fn c17_the_same_field_changed_by_both_keeps_the_save_with_no_conflict() {
    let (_a, b, forms) = five_forms("form-same-field");
    for form in &forms {
        form.change_meanwhile(&b);
        let key = form.edited.0;
        let theirs = with(&form.with(&form.newer), json!({ key: "de otra persona" }));
        form.send(&b, &theirs, None).unwrap();
        let ours = form.with(&form.edited);
        form.send(&b, &ours, Some(&form.opened)).unwrap();
        assert_eq!(
            form.shown(&b, &form.edited),
            form.edited.3,
            "{}",
            form.command
        );
        // Contrast: only that field.
        assert_eq!(
            form.shown(&b, &form.newer),
            form.newer.3,
            "{}",
            form.command
        );
    }
    assert_eq!(b.int("SELECT count(*) FROM sync_conflict"), 0);
}

#[test]
fn c18_without_what_it_opened_with_a_save_writes_every_field_as_before() {
    let (_a, b, forms) = five_forms("form-without");
    for form in &forms {
        form.keeps_what_changed_meanwhile(&b);
        let answer = form.send(&b, &form.opened, None).unwrap();
        let now = form.read(&b);
        assert_eq!(
            answer.get("rule").unwrap_or(&answer),
            &now,
            "{}",
            form.command
        );
        for field in [&form.edited, &form.newer] {
            assert_ne!(now.pointer(field.2), Some(&field.3), "{}", form.command);
        }
    }
}

#[test]
fn c20_a_form_of_an_item_deleted_meanwhile_answers_not_found_and_writes_nothing() {
    let (_a, b, forms) = five_forms("form-deleted");
    for form in &forms {
        form.keeps_what_changed_meanwhile(&b);
        let table = match form.command {
            "account_update" => "account",
            "recurring_upsert" => "recurring_rule",
            "rule_save" => "rule",
            _ => "journal_entry",
        };
        b.exec(&format!(
            "UPDATE {table} SET deleted = 1 WHERE id = '{}'",
            form.id
        ));
        let before = b.everything();
        for input in [form.with(&form.edited), form.opened.clone()] {
            let e = form.send(&b, &input, Some(&form.opened)).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotFound, "{}", form.command);
        }
        assert_eq!(b.everything(), before, "{}", form.command);
    }
}

// ── Refusals ──

#[test]
fn c25_a_false_opened_changes_nothing_of_the_partners_account_that_is_theirs_to_change() {
    let (a, b) = home("form-abuse-account");
    let truth = with(&mine("De Ana"), json!({ "ownerMemberId": a.me() }));
    let account = open_account(&a, &truth);
    sync(&a, &b);
    let form = Form {
        command: "account_update",
        id: account.clone(),
        opened: truth.clone(),
        edited: text("name", "Otro nombre", "/name"),
        newer: text("institution", "Banco Dos", "/institution"),
    };
    form.keeps_what_changed_meanwhile(&b);
    let before = b.everything();
    for change in [
        json!({ "ownerMemberId": b.me() }),
        json!({ "scope": "household", "ownerMemberId": null }),
        json!({ "visibility": "shared_summary" }),
        json!({ "currency": "USD" }),
        json!({ "kind": "savings" }),
    ] {
        let input = with(&truth, change.clone());
        let without = form.send(&b, &input, None).unwrap_err();
        assert_eq!(without.code, ErrorCode::Conflict, "{change}");
        // It says that it opened with something that was never stored.
        let lie = with(
            &truth,
            json!({ "visibility": "private", "currency": "EUR", "kind": "cash",
                    "ownerMemberId": "nadie" }),
        );
        for opened in [&truth, &lie] {
            let e = form.send(&b, &input, Some(opened)).unwrap_err();
            assert_eq!(e.code, ErrorCode::Conflict, "{change}");
        }
        // It says that it opened with the change itself: nothing was edited.
        form.send(&b, &input, Some(&input)).unwrap();
        assert_eq!(b.everything(), before, "{change}");
    }
}

#[test]
fn c26_a_false_opened_writes_no_split_that_does_not_add_up_and_no_amount_in_another_currency() {
    let mac = alone("form-abuse-split");
    let account = open_account(&mac, &mine("Una"));
    let opened = with(
        &expense(&account),
        json!({ "split": fixed(&mac, "4.000", "6.000") }),
    );
    let form = Form {
        command: "tx_update",
        id: enter(&mac, &opened),
        opened: opened.clone(),
        edited: text("description", "feria", "/description"),
        newer: text("memo", "nota nueva", "/memo"),
    };
    form.keeps_what_changed_meanwhile(&mac);
    let before = mac.everything();
    let lie = with(
        &opened,
        json!({ "amount": clp("1"), "split": mac.halves() }),
    );
    for (change, code) in [
        (
            json!({ "split": fixed(&mac, "4.000", "5.000") }),
            ErrorCode::Validation,
        ),
        (
            json!({ "amount": { "amount": "10", "currency": "USD" } }),
            ErrorCode::CurrencyMismatch,
        ),
    ] {
        let input = with(&opened, change.clone());
        let without = form.send(&mac, &input, None).unwrap_err();
        assert_eq!(without.code, code, "{change}");
        for opened in [&opened, &lie] {
            let e = form.send(&mac, &input, Some(opened)).unwrap_err();
            assert_eq!(
                (e.code, e.fields),
                (without.code, without.fields.clone()),
                "{change}"
            );
        }
        assert_eq!(mac.everything(), before, "{change}");
    }
}

#[test]
fn c27_who_may_save_each_form_is_the_same_with_and_without_what_it_opened_with() {
    let (a, b, forms) = five_forms("form-who");
    // The second Mac's member may save the five.
    for form in &forms {
        form.keeps_what_changed_meanwhile(&b);
    }
    // The first one's may not save what isn't on their Mac, nor the details of an entry they see
    // whole; the second one's may not save as a whole an entry with a hidden part.
    let own = open_account(
        &b,
        &with(&mine("Reservada"), json!({ "visibility": "private" })),
    );
    let unseen = enter(&b, &expense(&own));
    sync(&a, &b);
    let of = |command: &str| forms.iter().find(|f| f.command == command).unwrap();
    let details = of("tx_edit_details");
    let whole = with(&expense(&own), json!({ "split": b.halves() }));
    let reserved = with(&mine("Reservada"), json!({ "visibility": "private" }));
    for (mac, command, id, opened, code) in [
        (&a, "account_update", &own, &reserved, ErrorCode::NotFound),
        (
            &a,
            "tx_update",
            &unseen,
            &expense(&own),
            ErrorCode::NotFound,
        ),
        (
            &a,
            "tx_edit_details",
            &details.id,
            &details.opened,
            ErrorCode::Validation,
        ),
        (
            &a,
            "recurring_upsert",
            &of("recurring_upsert").id,
            &of("recurring_upsert").opened,
            ErrorCode::NotFound,
        ),
        (
            &a,
            "rule_save",
            &of("rule_save").id,
            &of("rule_save").opened,
            ErrorCode::NotFound,
        ),
        (&b, "tx_update", &details.id, &whole, ErrorCode::Conflict),
    ] {
        let before = mac.everything();
        let key = if matches!(command, "tx_update" | "tx_edit_details") {
            "description"
        } else {
            "name"
        };
        let edited = with(opened, json!({ key: "otro texto" }));
        for sent in [None, Some(opened)] {
            let e = send(mac, command, id, &edited, sent).unwrap_err();
            assert_eq!(e.code, code, "{command}");
        }
        // Nothing edited: nothing to refuse, unless the item isn't there.
        let refused = send(mac, command, id, opened, Some(opened)).err();
        let missing = (code == ErrorCode::NotFound).then_some(code);
        assert_eq!(refused.map(|e| e.code), missing, "{command}");
        assert_eq!(mac.everything(), before, "{command}");
    }
}

#[test]
fn c28_no_name_amount_or_description_of_what_a_form_opened_with_is_logged_or_in_an_error() {
    let (_a, b, forms) = five_forms("form-log");
    const SECRET: &str = "Zapato Secreto";
    let log = info_log("form-saves-info-capture", || {
        for form in &forms {
            form.keeps_what_changed_meanwhile(&b);
            let opened = with(&form.opened, json!({ form.edited.0: SECRET }));
            form.send(&b, &form.opened, Some(&opened)).unwrap();
            // Refused: the item isn't there.
            b.exec(&format!(
                "UPDATE {} SET deleted = 1 WHERE id = '{}'",
                match form.command {
                    "account_update" => "account",
                    "recurring_upsert" => "recurring_rule",
                    "rule_save" => "rule",
                    _ => "journal_entry",
                },
                form.id
            ));
            let e = form.send(&b, &form.opened, Some(&opened)).unwrap_err();
            let said = format!("{e} {e:?}");
            for private in [SECRET, "650.000", "10.000"] {
                assert!(!said.contains(private), "{}: {said}", form.command);
            }
        }
    });
    for private in [SECRET, "650.000", "650000", "10.000", "Conjunta", "mercado"] {
        assert!(!log.contains(private), "{private} is in the log");
    }
}
