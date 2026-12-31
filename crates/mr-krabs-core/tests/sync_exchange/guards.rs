//! What a changed app on the other Mac can't do, and what an honest one always can: no bytes change,
//! learn or stop more than their sender may (REQ-706, DEC-706, DEC-739). Each test crafts a batch
//! from a good one, or writes behind the sender's app. Names and amounts are synthetic.

use mr_krabs_core::ErrorCode;
use mrk_money::MAX_AMOUNT_MINOR;
use mrk_sync::wire::Payload;
use mrk_sync::{Hlc, MAX_BATCH_BYTES, MAX_BATCH_ROWS, SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::mac::{Mac, food, link_partner, pair};
use super::measure::spend_many;
use super::seed_id;
use super::visibility::*;

/// Sends everything, or says why it stopped.
fn try_push(from: &Mac, to: &Mac) -> Result<u64, SyncError> {
    let mut changed = 0;
    for _ in 0..50 {
        let Some(batch) = from.batch_for(to, &to.hello_for(from)) else {
            return Ok(changed);
        };
        changed += to.take(from, &batch)?.changed;
    }
    panic!("the exchange doesn't end")
}

/// The next batch of `from`, changed by `edit`, taken by `to`.
fn craft(from: &Mac, to: &Mac, edit: impl FnOnce(&mut Value, u64)) -> Result<u64, SyncError> {
    let good = from.batch_for(to, &to.hello_for(from)).unwrap().bytes;
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    let late = batch["to"][&from.device].as_u64().unwrap();
    edit(&mut batch, late);
    let bytes = serde_json::to_vec(&batch).unwrap();
    to.engine.apply(&from.peer(), &bytes).map(|a| a.changed)
}

/// What the other Mac hears: the receipt, or one word for every refusal that private data may cause
/// (M8's condition).
fn heard(to: &Mac, from: &Mac, batch: &Value) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(batch).unwrap();
    match to.engine.apply(&from.peer(), &bytes) {
        Ok(applied) => Ok(applied.receipt),
        Err(SyncError::ClockAhead | SyncError::Malformed | SyncError::Storage) => {
            Err("refused".to_owned())
        }
        Err(e) => Err(format!("{e:?}")),
    }
}

/// The next batch of `from`, to be changed before it is sent.
fn next(from: &Mac, to: &Mac) -> (Value, u64) {
    let good = from.batch_for(to, &to.hello_for(from)).unwrap().bytes;
    let batch: Value = serde_json::from_slice(&good).unwrap();
    let late = batch["to"][&from.device].as_u64().unwrap();
    (batch, late)
}

fn row<'b>(batch: &'b mut Value, id: &str) -> &'b mut Value {
    let is_catalogue = batch["catalogue"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == id);
    if is_catalogue {
        let rows = batch["catalogue"].as_array_mut().unwrap();
        return rows.iter_mut().find(|r| r["id"] == id).unwrap();
    }
    let groups = batch["groups"].as_array_mut().unwrap().iter_mut();
    let mut rows = groups.flat_map(|g| g["rows"].as_array_mut().unwrap().iter_mut());
    rows.find(|r| r["id"] == id)
        .expect("the row is in the batch")
}

fn household(mac: &Mac, name: &str) -> String {
    let input = json!({ "name": name, "kind": "checking", "currency": "CLP",
        "scope": "household", "visibility": "shared_full" });
    id(&mac.ok("account_create", json!({ "input": input })))
}

fn part(mac: &Mac, entry: &str, leg: &str) -> String {
    mac.text(&format!(
        "SELECT id FROM posting WHERE entry_id = '{entry}' AND leg = '{leg}' AND deleted = 0"
    ))
}

fn friend_id(mac: &Mac, name: &str) -> String {
    mac.text(&format!(
        "SELECT id FROM external_participant WHERE name = '{name}'"
    ))
}

fn plant_friend(mac: &Mac, id: &str) {
    let sql = format!(
        "INSERT INTO external_participant (id, name, hlc, hlc_device) VALUES ('{id}', 'Caro', 0, '')"
    );
    mac.forge("external_participant", id, &sql);
}

fn share_of_friend(mac: &Mac, entry: &str, amount: u32) {
    plant_friend(mac, FRIEND);
    let share = "0190d000-0000-7000-8000-0000000000f2";
    mac.forge("entry_share", share, &format!(
        "INSERT INTO entry_share (id, entry_id, participant_id, amount_minor, currency_code, hlc, \
         hlc_device) VALUES ('{share}', '{entry}', '{FRIEND}', {amount}, 'CLP', 0, '')"));
}

fn transfer(from: &str, to: &str, amount: &str) -> Value {
    json!({ "type": "transfer", "fromAccountId": from, "toAccountId": to,
            "amount": clp(amount), "date": "2026-11-06" })
}
const FRIEND: &str = "0190d000-0000-7000-8000-0000000000f1";

// ── Friends ──

#[test]
fn a_friend_renamed_after_leaving_a_usual_split_can_be_used_again() {
    let (a, b) = home("f03");
    let open = a.account("Corriente", "shared_full");
    plant_friend(&a, FRIEND);
    let usual = |value: &str| {
        let sql = format!("UPDATE account SET usual_split_json = {value} WHERE id = '{open}'");
        a.forge("account", &open, &sql);
    };
    usual(&format!(
        r#"'{{"mode":"equal","parts":[{{"participantId":"{FRIEND}"}}]}}'"#
    ));
    exchange(&a, &b);
    assert_eq!(friends(&b), ["Caro"]);
    usual("NULL");
    exchange(&a, &b);
    a.ok(
        "participant_rename",
        json!({ "input": { "id": FRIEND, "name": "Carolina" } }),
    );
    let split = json!({ "mode": "equal",
        "parts": [{ "memberId": a.me() }, { "participantId": FRIEND }] });
    split_expense(&a, &open, "8000", &split);
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(friends(&b), ["Carolina"]);
}

/// Nothing says so to a Mac that has every change since: its position is past the friend's.
#[test]
fn a_friend_from_before_goes_with_the_usual_split_that_names_them() {
    let (mut a, b) = home("f45-before");
    let open = a.account("Corriente", "shared_full");
    plant_friend(&a, FRIEND);
    a.tick();
    a.spend(&open, &food(), "1000", "pan");
    exchange(&a, &b);
    assert_eq!(friends(&b), Vec::<String>::new());
    a.tick();
    let usual = format!(r#"{{"mode":"equal","parts":[{{"participantId":"{FRIEND}"}}]}}"#);
    let sql = format!("UPDATE account SET usual_split_json = '{usual}' WHERE id = '{open}'");
    a.forge("account", &open, &sql);
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(friends(&b), ["Caro"]);
}

#[test]
fn the_partner_renames_a_friend_whose_split_was_undone() {
    let (a, b) = home("f03b");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "9000", &with_everyone(&a, "Caro"));
    exchange(&a, &b);
    a.edit(&entry, json!({ "split": null }));
    exchange(&a, &b);
    let caro = friend_id(&b, "Caro");
    b.ok(
        "participant_rename",
        json!({ "input": { "id": caro, "name": "Carolina" } }),
    );
    assert_eq!(try_push(&b, &a).err(), None);
}

// ── The owner's account and money ──

#[test]
fn the_partner_cant_make_the_owners_account_a_por_cobrar() {
    let (a, b) = home("f04");
    let open = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    let sql = format!("UPDATE account SET system_role = 'receivable' WHERE id = '{open}'");
    b.forge("account", &open, &sql);
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
    let role = format!("SELECT ifnull(system_role, 'none') FROM account WHERE id = '{open}'");
    assert_eq!(a.text(&role), "none");
}

#[test]
fn the_partner_cant_move_a_hidden_posting_to_their_account() {
    let (a, b) = home("f05");
    let theirs = b.account("De Beto", "shared_full");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    let hidden = part(&b, &entry, "hidden");
    b.forge(
        "posting",
        &hidden,
        &format!(
            "UPDATE posting SET leg = 'account', account_id = '{theirs}', status = 'cleared' \
         WHERE id = '{hidden}'"
        ),
    );
    b.forge(
        "journal_entry",
        &entry,
        &format!(
            "UPDATE journal_entry SET payer_member_id = '{}' WHERE id = '{entry}'",
            b.me()
        ),
    );
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(balance(&a, &secret), "-20000");
}

#[test]
fn the_partner_cant_change_the_amount_behind_a_hidden_part() {
    let (a, b) = home("f05b");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    for (table, sql) in [
        ("posting", "SELECT id FROM posting"),
        ("entry_share", "SELECT id FROM entry_share"),
    ] {
        for id in b.lines(&format!("{sql} WHERE entry_id = '{entry}'")) {
            b.forge(
                table,
                &id,
                &format!("UPDATE {table} SET amount_minor = amount_minor * 10 WHERE id = '{id}'"),
            );
        }
    }
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(balance(&a, &secret), "-20000");
}

#[test]
fn a_dead_entry_cant_rewrite_the_plan_of_another() {
    let (a, b) = home("f06");
    let joint = household(&a, "Casa");
    let card = account_of(
        &a,
        &a.me(),
        "Tarjeta",
        "shared_full",
        json!({ "kind": "credit_card", "statementDay": 20, "dueDay": 5 }),
    );
    let bought = id(&a.ok(
        "tx_create",
        json!({ "input": { "type": "installment_purchase",
        "accountId": card, "categoryId": food(), "price": clp("90000"), "installments": 3,
        "installmentAmount": clp("30000"), "budgetMode": "per_installment",
        "date": "2026-11-02", "description": "refrigerador" } }),
    ));
    exchange(&a, &b);
    change(
        &a,
        &card,
        json!({ "visibility": "private", "statementDay": 20, "dueDay": 5 }),
    )
    .unwrap();
    let plan = b.text(&format!(
        "SELECT installment_plan_id FROM journal_entry WHERE id = '{bought}'"
    ));
    let (e2, p2) = (
        "0190d000-0000-7000-8000-0000000000e2",
        "0190d000-0000-7000-8000-0000000000e3",
    );
    b.forge(
        "journal_entry",
        e2,
        &format!(
            "INSERT INTO journal_entry (id, entry_date, kind, description, installment_plan_id, \
         deleted, hlc, hlc_device) VALUES ('{e2}', '2026-11-02', 'installment_purchase', 'x', \
         '{plan}', 1, 0, '')"
        ),
    );
    b.forge("posting", p2, &format!(
        "INSERT INTO posting (id, entry_id, leg, account_id, amount_minor, currency_code, status, \
         deleted, hlc, hlc_device) VALUES ('{p2}', '{e2}', 'account', '{joint}', -1, 'CLP', \
         'cleared', 1, 0, '')"));
    b.forge(
        "installment_plan",
        &plan,
        &format!("UPDATE installment_plan SET deleted = 1 WHERE id = '{plan}'"),
    );
    let answer = craft(&b, &a, |batch, _| {
        let groups = batch["groups"].as_array_mut().unwrap();
        groups.retain(|g| g["rows"][0]["id"] == e2);
        assert_eq!(groups.len(), 1, "the dead entry is in the batch");
    });
    let live = format!("SELECT count(*) FROM installment_plan WHERE id = '{plan}' AND deleted = 0");
    assert_eq!(answer, Err(SyncError::Malformed));
    assert_eq!(a.int(&live), 1);
}

/// DEC-767. The app refuses it on both Macs, of a personal account and of the household's. Bytes that
/// change it anyway change nothing here.
#[test]
fn no_currency_changes_once_both_macs_are_paired() {
    let (a, b) = home("currency");
    let (open, joint) = (a.account("Corriente", "shared_full"), household(&a, "Casa"));
    exchange(&a, &b);
    for mac in [&a, &b] {
        let before = mac.everything();
        for account in [&open, &joint] {
            let changed = change(mac, account, json!({ "currency": "USD" }));
            assert_eq!(code(changed), Some(ErrorCode::Conflict));
        }
        assert_eq!(mac.everything(), before);
    }
    let sql = format!("UPDATE account SET currency_code = 'USD' WHERE id = '{joint}'");
    b.forge("account", &joint, &sql);
    let before = a.everything();
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
    assert_eq!(a.everything(), before);
}

/// Before the other person's Mac is paired there is nobody to disagree with.
#[test]
fn a_currency_still_changes_while_no_other_mac_is_paired() {
    let (a, _b) = home("currency-alone");
    let open = a.account("Corriente", "shared_full");
    a.exec("UPDATE device SET paired_at = NULL WHERE is_local = 0");
    change(&a, &open, json!({ "currency": "USD" })).unwrap();
    assert_eq!(settings(&a, &open)[2], json!("USD"));
}

// ── One answer, whatever is stored here ──

#[test]
fn no_answer_confirms_the_account_behind_a_hidden_part() {
    let (a, b) = home("f07");
    let secret = a.account("SECRETA", "private");
    let other = a.account("Otra", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    let hidden = part(&a, &entry, "account");
    let status = a.text(&format!("SELECT status FROM posting WHERE id = '{hidden}'"));
    b.ok(
        "tx_edit_details",
        details(&b, &entry, json!({ "description": "x" })),
    );
    let ask = |n: u8, account: &str| {
        craft(&b, &a.twin(&format!("f07-{n}")), |batch, late| {
            let fields = &mut row(batch, &hidden)["fields"];
            fields["leg"] = json!(["account"]);
            fields["account_id"] = json!([account]);
            fields["status"] = json!([status]);
            fields["amount_minor"] = json!([0, late, b.device]);
        })
    };
    assert_eq!(ask(1, &secret), ask(2, &other));
}

/// The stamp of a hidden part, asked with an entry that brings something and with one this Mac has
/// whole. The second is left out before anything here is compared, so alone it proves nothing.
#[test]
fn a_probe_of_a_hidden_part_gets_one_answer() {
    let (a, mut b) = home("h08");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    b.tick();
    let hidden = part(&a, &entry, "account");
    let real = a.int(&format!(
        "SELECT hlc FROM field_clock WHERE entity_id = '{hidden}' AND field = 'account_id'"
    ));
    b.ok(
        "tx_edit_details",
        details(&b, &entry, json!({ "description": "x" })),
    );
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    for is_known in [false, true] {
        if is_known {
            super::push(&b, &a);
        }
        for column in ["account_id", "status"] {
            let ask = |n: usize, stamp: i64| {
                let mut batch: Value = serde_json::from_slice(&good).unwrap();
                let fields = &mut row(&mut batch, &hidden)["fields"];
                fields["leg"] = json!(["account"]);
                fields["account_id"] = json!(["0190d000-0000-7000-8000-00000000dead"]);
                fields["status"] = json!(["cleared"]);
                if column == "status" {
                    fields["status"] = json!([null, stamp, b.device]);
                } else {
                    fields["account_id"] =
                        json!(["0190d000-0000-7000-8000-00000000dead", stamp, b.device]);
                }
                let to = a.twin(&format!("h08-{is_known}-{column}-{n}"));
                let answer = heard(&to, &b, &batch);
                assert_eq!(
                    get(&to, &entry)["accountId"],
                    json!(secret),
                    "it stays where it is"
                );
                answer
            };
            let answers: Vec<_> = [real - 100_000, real - 1, real + 1, real + 100_000]
                .into_iter()
                .enumerate()
                .map(|(n, stamp)| ask(n, stamp))
                .collect();
            let case = format!("{column}, known: {is_known}");
            assert!(
                answers.iter().all(|x| *x == answers[0]),
                "{case}: {answers:?}"
            );
            assert!(
                answers[0].is_ok(),
                "{case}: it gets as far as the comparison"
            );
        }
    }
}

#[test]
fn no_answer_tells_an_imported_entry_from_a_typed_one() {
    let (a, mut b) = home("g17");
    let secret = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    b.tick();
    b.edit(&entry, json!({ "description": "x" }));
    let mut all = Vec::new();
    for (column, value) in [("kind", json!("x")), ("deleted", json!(2))] {
        let ask = |to: &Mac| {
            craft(&b, to, |batch, late| {
                row(batch, &entry)["fields"][column] = json!([value, late, b.device]);
            })
        };
        let (typed, imported) = (
            a.twin(&format!("g17-1{column}")),
            a.twin(&format!("g17-2{column}")),
        );
        imported.exec(&format!(
            "UPDATE journal_entry SET fingerprint = 'x' WHERE id = '{entry}'"
        ));
        all.push((column, ask(&typed), ask(&imported)));
    }
    println!("G17 {all:?}");
    assert!(
        all.iter().all(|(_, typed, imported)| typed == imported),
        "{all:?}"
    );
}

// ── Entries the app doesn't write ──

#[test]
fn a_friends_share_of_nothing_doesnt_break_settle_up() {
    let (a, b) = home("f21");
    let open = b.account("De Beto", "shared_full");
    let entry = split_expense(&b, &open, "1000", &b.halves());
    share_of_friend(&b, &entry, 0);
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
    assert_eq!(
        a.call("settle_up_summary", json!({}))
            .err()
            .map(|e| e.message),
        None
    );
}

#[test]
fn only_a_reimbursement_closes_a_friends_share() {
    let (a, b) = home("f22");
    let open = b.account("De Beto", "shared_full");
    let entry = split_expense(&b, &open, "9000", &with_everyone(&b, "Caro"));
    let share = b.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    b.forge(
        "entry_share",
        &share,
        &format!("UPDATE entry_share SET settled_entry_id = '{entry}' WHERE id = '{share}'"),
    );
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
}

/// A payment of somebody else, a deleted one, and two that are no friend's payment: a transfer, and
/// a payment between the two people, of which Ana's Mac has only one side.
#[test]
fn only_a_live_payment_of_that_friend_closes_their_share() {
    let (a, b) = home("f72");
    let hers = a.account("De Ana", "shared_full");
    let (open, other) = (
        b.account("De Beto", "shared_full"),
        b.account("Otra de Beto", "shared_full"),
    );
    let secret = b.account("SECRETA", "private");
    exchange(&a, &b);
    let owed = |friend: &str| {
        let entry = split_expense(&b, &open, "9000", &with_everyone(&b, friend));
        b.text(&format!(
            "SELECT id FROM entry_share WHERE entry_id = '{entry}' AND participant_id IS NOT NULL"
        ))
    };
    let collect = |friend: &str, share: &str| {
        id(&b.ok(
            "reimbursement_create",
            json!({ "input": { "participantId": friend_id(&b, friend), "shareIds": [share],
                "toAccountId": open, "date": "2026-11-25" } }),
        ))
    };
    let share = owed("Dani");
    let of_caro = collect("Caro", &owed("Caro"));
    let deleted = collect("Dani", &share);
    let moved = id(&b.ok(
        "tx_create",
        json!({ "input": transfer(&open, &other, "3000") }),
    ));
    let settled = pay(&b, &secret, &hers, "3000");
    exchange(&a, &b);
    b.delete(&deleted);
    // Its two sides stay, as no command leaves them: with them gone it is no payment anyway.
    for leg in b.lines(&format!(
        "SELECT id FROM posting WHERE entry_id = '{deleted}'"
    )) {
        let sql = format!("UPDATE posting SET deleted = 0 WHERE id = '{leg}'");
        b.forge("posting", &leg, &sql);
    }
    exchange(&a, &b);
    for (name, paid) in [
        ("another friend's", &of_caro),
        ("deleted", &deleted),
        ("a transfer", &moved),
        ("between the two", &settled),
    ] {
        let (to, from) = (
            a.twin(&format!("f72-a-{paid}")),
            b.twin(&format!("f72-b-{paid}")),
        );
        let sql =
            format!("UPDATE entry_share SET settled_entry_id = '{paid}' WHERE id = '{share}'");
        from.forge("entry_share", &share, &sql);
        assert_eq!(try_push(&from, &to), Err(SyncError::Malformed), "{name}");
    }
    // One of that friend's does.
    collect("Dani", &share);
    assert_eq!(try_push(&b, &a).err(), None);
}

/// F75. The same bytes to a hidden account without an opening balance and to one with it. The
/// partner's app sends them when it hasn't heard yet that the account was hidden.
#[test]
fn an_opening_balance_for_a_hidden_account_gets_one_answer() {
    let (a, mut b) = home("f75");
    let open = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    let opening =
        |amount| json!({ "openingBalance": { "date": "2026-11-01", "amount": clp(amount) } });
    let (none, some) = (a.twin("f75-none"), a.twin("f75-some"));
    change(&some, &open, opening("5000")).unwrap();
    b.tick();
    change(&b, &open, opening("700")).unwrap();
    let (batch, _) = next(&b, &none);
    assert!(batch.to_string().contains("opening_balance"), "it is sent");
    let answer = heard(&none, &b, &batch);
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(answer, heard(&some, &b, &batch));
    // What comes later still arrives, and the partner's copy keeps what they typed.
    let later = b.category("Mascotas");
    for (mac, kept) in [(&none, "0"), (&some, "5000")] {
        assert_eq!(try_push(&b, mac).err(), None);
        let arrived = format!("SELECT count(*) FROM category WHERE id = '{later}'");
        assert_eq!(mac.int(&arrived), 1);
        assert_eq!(balance(mac, &open), kept);
    }
    assert_eq!(balance(&b, &open), "700");
}

/// Then the owner shares the account again: with an opening balance of its own, the partner's Mac
/// has two, and what it hears stops until they remove theirs (docs/05).
#[test]
fn an_opening_balance_left_out_meets_the_owners_once_the_account_is_shared_again() {
    let (mut a, mut b) = home("f75-again");
    let open = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    let opening =
        |amount| json!({ "openingBalance": { "date": "2026-11-01", "amount": clp(amount) } });
    let mut hidden = opening("5000");
    hidden["visibility"] = json!("private");
    change(&a, &open, hidden).unwrap();
    b.tick();
    change(&b, &open, opening("700")).unwrap();
    assert_eq!(try_push(&b, &a).err(), None);
    a.tick();
    let mut shared = opening("5000");
    shared["visibility"] = json!("shared_full");
    change(&a, &open, shared).unwrap();
    assert_eq!(try_push(&a, &b), Err(SyncError::Storage));
    b.tick();
    change(&b, &open, json!({ "openingBalance": null })).unwrap();
    exchange(&a, &b);
    for mac in [&a, &b] {
        assert_eq!(balance(mac, &open), "5000");
    }
}

#[test]
fn a_usual_split_of_megabytes_is_refused() {
    let (a, b) = home("f24");
    let joint = household(&b, "Casa");
    b.forge(
        "account",
        &joint,
        &format!(
            "UPDATE account SET usual_split_json = '{}' WHERE id = '{joint}'",
            "x".repeat(2_500_000)
        ),
    );
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
}

#[test]
fn a_stamp_far_ahead_is_refused_on_a_row_left_out() {
    let (a, b) = home("f37");
    let secret = b.account("De Beto", "private");
    let entry = split_expense(&b, &secret, "20000", &b.halves());
    b.delete(&entry);
    let far = i64::MAX as u64;
    let answer = craft(&b, &a, |batch, _| {
        row(batch, &entry)["fields"]["deleted"] = json!([1, far, b.device]);
        batch["to"][&b.device] = json!(far);
    });
    assert_eq!(answer, Err(SyncError::ClockAhead));
}

#[test]
fn an_unstamped_row_that_is_no_default_is_refused() {
    let (a, b) = home("unstamped");
    let ids = [b.category("Uno"), b.account("Una", "shared_full")];
    // Sent too, so that the batch claims no more than it carries.
    b.category("Dos");
    for (n, id) in ids.iter().enumerate() {
        let answer = craft(&b, &a.twin(&format!("unstamped-{n}")), |batch, _| {
            let made = row(batch, id);
            let is_category = made["table"] == "category";
            for field in made["fields"].as_object_mut().unwrap().values_mut() {
                *field = json!([field[0]]);
            }
            if is_category {
                // Its id is what its key gives, but the app has no such default.
                made["id"] = json!(seed_id("zzz"));
                made["fields"]["seed_key"] = json!(["zzz"]);
            }
        });
        assert_eq!(answer, Err(SyncError::Malformed));
    }
}

#[test]
fn a_category_that_exists_nowhere_is_the_senders_fault() {
    let (a, b) = home("f39");
    let open = b.account("De Beto", "shared_full");
    let entry = b.spend(&open, &food(), "1000", "pan");
    let leg = part(&b, &entry, "category");
    let answer = craft(&b, &a, |batch, _| {
        row(batch, &leg)["fields"]["category_id"][0] =
            json!("0190d000-0000-7000-8000-00000000dead");
    });
    assert_eq!(answer, Err(SyncError::Malformed));
}

#[test]
fn a_deleted_entry_that_never_added_up_isnt_restored() {
    let (a, b) = home("f40");
    let open = b.account("De Beto", "shared_full");
    let entry = split_expense(&b, &open, "1000", &b.halves());
    let share = b.text("SELECT min(id) FROM entry_share");
    b.delete(&entry);
    b.forge(
        "entry_share",
        &share,
        &format!("UPDATE entry_share SET amount_minor = 900 WHERE id = '{share}'"),
    );
    assert_eq!(try_push(&b, &a).err(), None);
    assert!(a.call("tx_restore", json!({ "id": entry })).is_err());
}

#[test]
fn a_refused_batch_leaves_this_macs_clock_as_it_was() {
    let (a, mut b) = home("f43");
    let open = a.account("Corriente", "shared_full");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let start = a.now();
    b.set_now(start + 23 * 60 * 60 * 1000);
    b.forge(
        "account",
        &open,
        &format!("UPDATE account SET kind = 'savings' WHERE id = '{open}'"),
    );
    let entry = b.spend(&theirs, &food(), "1000", "pan");
    let leg = part(&b, &entry, "category");
    let answer = craft(&b, &a, |batch, _| {
        // Two parts that don't add up: refused after the owner's values were stamped again.
        let fields = &mut row(batch, &leg)["fields"];
        fields["amount_minor"][0] = json!(999);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
    a.category("Mascotas");
    let last = Hlc::from_u64(a.int("SELECT max(hlc) FROM change_log") as u64);
    assert!(last.millis() < start + 60 * 60 * 1000, "it ran ahead");
}

// ── Honest cases nothing else covers ──

/// The other side of F20: the app makes the partner's "Por cobrar" when their account pays.
#[test]
fn a_por_cobrar_the_app_made_for_the_partner_arrives() {
    let (a, b) = home("f20b");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let entry = split_expense(&a, &theirs, "9000", &with_everyone(&a, "Caro"));
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(get(&b, &entry)["split"], get(&a, &entry)["split"]);
    let roles = "SELECT count(*) FROM account WHERE system_role = 'receivable'";
    assert_eq!(b.int(roles), 1);
}

#[test]
fn an_expense_and_its_reimbursement_arrive_over_small_batches() {
    let (a, b) = home("f28");
    let a = a.with_batch_rows(1);
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "9000", &with_everyone(&a, "Caro"));
    let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    a.ok(
        "reimbursement_create",
        json!({ "input": { "participantId": friend_id(&a, "Caro"),
        "shareIds": [share], "toAccountId": secret, "date": "2026-11-25" } }),
    );
    exchange(&a, &b);
    assert_eq!(get(&b, &entry)["split"], get(&a, &entry)["split"]);
}

#[test]
fn a_mac_joins_a_household_that_has_hidden_parts() {
    let (a, b) = home("f29-old");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    let next = Mac::new("f29", 3);
    super::mac::pair(&a, &next);
    a.exec(&format!(
        "UPDATE device SET member_id = '{}' WHERE id = '{}'",
        b.me(),
        next.device
    ));
    assert_eq!(try_push(&a, &next).err(), None);
    super::link_partner(&a, &next);
    assert_eq!(get(&next, &entry)["isAccountHidden"], true);
}

#[test]
fn a_payment_to_a_private_account_arrives() {
    let (a, b) = home("f30");
    let secret = a.account("SECRETA", "private");
    let theirs = account_of(&a, &b.me(), "De Beto", "shared_full", json!({}));
    let paid = pay(&a, &theirs, &secret, "4000");
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(get(&b, &paid)["isCounterAccountHidden"], true);
}

/// N-721: the app makes a "Por cobrar", as a new account. Nothing becomes one later.
#[test]
fn an_account_of_the_household_never_becomes_a_por_cobrar() {
    let (a, b) = home("system-role");
    let joint = household(&a, "Casa");
    exchange(&a, &b);
    let sql = format!("UPDATE account SET sort_order = 7 WHERE id = '{joint}'");
    b.forge("account", &joint, &sql);
    let answer = craft(&b, &a, |batch, late| {
        row(batch, &joint)["fields"]["system_role"] = json!(["receivable", late, b.device]);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
}

/// Whose it is and who sees it go together: the household is not a way around.
#[test]
fn the_partner_cant_give_the_owners_account_to_the_household() {
    let (a, b) = home("to-household");
    let open = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    b.forge(
        "account",
        &open,
        &format!(
            "UPDATE account SET scope = 'household', owner_member_id = NULL WHERE id = '{open}'"
        ),
    );
    exchange(&a, &b);
    let whose =
        format!("SELECT scope || ifnull(owner_member_id, '') FROM account WHERE id = '{open}'");
    for mac in [&a, &b] {
        assert_eq!(mac.text(&whose), format!("personal{}", a.me()));
    }
}

/// DEC-706 Q8 is about money: the partner's words, and a payment's deletion, still count.
#[test]
fn what_the_partner_may_change_of_an_entry_with_a_hidden_part_arrives() {
    let (a, b) = home("may-change");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    let paid = pay(&a, &secret, &theirs, "4000");
    exchange(&a, &b);
    b.ok(
        "tx_edit_details",
        details(
            &b,
            &entry,
            json!({ "description": "feria", "date": "2026-11-07" }),
        ),
    );
    b.delete(&paid);
    exchange(&a, &b);
    let now = get(&a, &entry);
    assert_eq!(
        (&now["description"], &now["date"]),
        (&json!("feria"), &json!("2026-11-07"))
    );
    assert_eq!(get(&a, &paid)["deleted"], true);
    assert_eq!(balance(&a, &secret), "-20000");
}

/// DEC-765: made before the owner hid the account, it isn't applied either: that date could be made
/// up. Until entry-merge offers it as a conflict it stays on the partner's Mac.
#[test]
fn an_amount_corrected_before_the_account_was_hidden_waits() {
    let (mut a, b) = home("before-hiding");
    let open = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    b.edit(&entry, json!({ "amount": clp("30000") }));
    a.tick();
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(balance(&a, &open), "-20000");
    // A new entry always arrives (DEC-765).
    b.spend(&open, &food(), "1000", "pan");
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(balance(&a, &open), "-21000");
}

/// DEC-770: the split, the account and the deletion go the way of the amount.
#[test]
fn a_split_a_move_or_a_deletion_from_before_the_account_was_hidden_waits() {
    type Edit = fn(&Mac, &str, &str);
    let edits: [(&str, Edit); 3] = [
        ("split", |b, entry, _| {
            b.edit(entry, json!({ "split": null }))
        }),
        ("move", |b, entry, theirs| {
            b.edit(entry, json!({ "accountId": theirs }))
        }),
        ("deletion", |b, entry, _| b.delete(entry)),
    ];
    for (name, edit) in edits {
        let (mut a, b) = home(&format!("before-hiding-{name}"));
        let open = a.account("Corriente", "shared_full");
        let theirs = b.account("De Beto", "shared_full");
        let entry = split_expense(&a, &open, "20000", &a.halves());
        exchange(&a, &b);
        edit(&b, &entry, &theirs);
        a.tick();
        change(&a, &open, json!({ "visibility": "private" })).unwrap();
        let before = (get(&a, &entry), balance(&a, &open), balances_between(&a));
        assert_eq!(try_push(&b, &a).err(), None, "{name}");
        let after = (get(&a, &entry), balance(&a, &open), balances_between(&a));
        assert_eq!(after, before, "{name}");
    }
}

/// The same, made after: the owner's amount holds and nothing stops.
#[test]
fn an_amount_corrected_after_the_account_was_hidden_doesnt_replace_the_owners() {
    let (a, mut b) = home("after-hiding");
    let open = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    b.tick();
    b.edit(&entry, json!({ "amount": clp("30000") }));
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(balance(&a, &open), "-20000");
}

fn cuotas(mac: &Mac, card: &str) -> String {
    id(&mac.ok(
        "tx_create",
        json!({ "input": { "type": "installment_purchase", "accountId": card,
            "categoryId": food(), "price": clp("90000"), "installments": 3,
            "installmentAmount": clp("30000"), "budgetMode": "per_installment",
            "date": "2026-11-02", "description": "refrigerador", "split": mac.halves() } }),
    ))
}

#[test]
fn a_purchase_whose_installments_dont_fit_its_plan_is_refused() {
    let (a, b) = home("cuotas");
    let card = |name: &str, visibility: &str| {
        let more = json!({ "kind": "credit_card", "statementDay": 20, "dueDay": 5 });
        account_of(&a, &a.me(), name, visibility, more)
    };
    let open = cuotas(&a, &card("Tarjeta", "shared_full"));
    let hidden = cuotas(&a, &card("SECRETA", "private"));
    for (n, bought) in [&open, &hidden].into_iter().enumerate() {
        let first = a.text(&format!(
            "SELECT i.id FROM installment i JOIN journal_entry e \
             ON e.installment_plan_id = i.plan_id WHERE e.id = '{bought}' AND i.number = 1"
        ));
        for (field, value) in [
            ("amount_minor", json!(29_999)),
            ("due_month", json!("2026-13")),
            ("number", json!(4)),
            ("deleted", json!(1)),
        ] {
            let to = b.twin(&format!("cuotas-{n}-{field}"));
            let answer = craft(&a, &to, |batch, _| {
                row(batch, &first)["fields"][field][0] = value;
            });
            assert_eq!(answer, Err(SyncError::Malformed), "{field}");
        }
    }
    exchange(&a, &b);
    for bought in [&open, &hidden] {
        assert_eq!(
            get(&b, bought)["installment"],
            get(&a, bought)["installment"]
        );
    }
}

/// F81.
#[test]
fn two_new_purchases_with_one_plan_are_refused() {
    let (a, b) = home("one-plan");
    let more = json!({ "kind": "credit_card", "statementDay": 20, "dueDay": 5 });
    let card = account_of(&a, &a.me(), "Tarjeta", "shared_full", more);
    let (first, second) = (cuotas(&a, &card), cuotas(&a, &card));
    let plan = a.text(&format!(
        "SELECT installment_plan_id FROM journal_entry WHERE id = '{first}'"
    ));
    let answer = craft(&a, &b.twin("one-plan-crafted"), |batch, _| {
        row(batch, &second)["fields"]["installment_plan_id"][0] = json!(plan);
        let mut groups = batch["groups"].as_array_mut().unwrap().iter_mut();
        let group = groups.find(|g| g["rows"][0]["id"] == second).unwrap();
        let rows = group["rows"].as_array_mut().unwrap();
        rows.retain(|r| {
            !["installment_plan", "installment"]
                .map(Value::from)
                .contains(&r["table"])
        });
    });
    assert_eq!(answer, Err(SyncError::Malformed));
    assert_eq!(try_push(&a, &b).err(), None);
}

#[test]
fn shares_that_dont_match_what_the_friends_owe_are_refused() {
    let (a, b) = home("owed");
    let open = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &open, "9000", &with_everyone(&a, "Caro"));
    let share = |who: &str| {
        a.text(&format!(
            "SELECT min(id) FROM entry_share WHERE entry_id = '{entry}' AND {who} IS NOT NULL"
        ))
    };
    let (friend, member) = (share("participant_id"), share("member_id"));
    let moved = craft(&a, &b.twin("owed-moved"), |batch, _| {
        row(batch, &friend)["fields"]["amount_minor"][0] = json!(4000);
        row(batch, &member)["fields"]["amount_minor"][0] = json!(2000);
    });
    assert_eq!(moved, Err(SyncError::Malformed));
    let settled = craft(&a, &b.twin("owed-settled"), |batch, _| {
        row(batch, &member)["fields"]["settled_entry_id"][0] = json!(entry);
    });
    assert_eq!(settled, Err(SyncError::Malformed));
    exchange(&a, &b);
    assert_eq!(get(&b, &entry)["split"], get(&a, &entry)["split"]);
}

/// Only a lost or restored database gets one: taking it would give the account to the other.
#[test]
fn a_hidden_part_for_an_account_of_this_member_is_left_out() {
    let (a, b) = home("lost-here");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let entry = split_expense(&a, &theirs, "9000", &a.halves());
    let leg = part(&a, &entry, "account");
    let answer = craft(&a, &b, |batch, _| {
        let fields = &mut row(batch, &leg)["fields"];
        fields["leg"] = json!(["hidden"]);
        fields["account_id"] = json!([null]);
        fields["status"] = json!([null]);
    });
    assert_eq!(answer, Ok(0));
    let held = format!("SELECT count(*) FROM journal_entry WHERE id = '{entry}'");
    assert_eq!(b.int(&held), 0);
}

/// A friend's reimbursement may hide both accounts; nothing else that arrives does.
#[test]
fn an_opening_balance_or_an_exchange_with_hidden_parts_only_is_refused() {
    let (a, b) = home("only-hidden");
    let open = b.account("Pesos", "shared_full");
    let usd = account_of(
        &b,
        &b.me(),
        "Dólares",
        "shared_full",
        json!({ "currency": "USD" }),
    );
    change(
        &b,
        &open,
        json!({ "openingBalance": { "date": "2026-11-01", "amount": clp("5000") } }),
    )
    .unwrap();
    let opening = b.text("SELECT id FROM journal_entry WHERE kind = 'opening_balance'");
    let hide = |batch: &mut Value, entry: &str| {
        let legs = b.lines(&format!(
            "SELECT id FROM posting WHERE entry_id = '{entry}' AND leg = 'account'"
        ));
        for leg in legs {
            let fields = &mut row(batch, &leg)["fields"];
            fields["leg"] = json!(["hidden"]);
            fields["account_id"] = json!([null]);
            fields["status"] = json!([null]);
        }
    };
    let answer = craft(&b, &a.twin("only-hidden-1"), |batch, _| {
        hide(batch, &opening)
    });
    assert_eq!(answer, Err(SyncError::Malformed));
    let sold = id(&b.ok(
        "tx_create",
        json!({ "input": { "type": "fx_exchange", "fromAccountId": open, "toAccountId": usd, "fromAmount": clp("950000"),
            "toAmount": { "amount": "1000", "currency": "USD" }, "date": "2026-11-08" } }),
    ));
    let answer = craft(&b, &a.twin("only-hidden-2"), |batch, _| hide(batch, &sold));
    assert_eq!(answer, Err(SyncError::Malformed));
}

// ── Money that leaves an account the other sees (DEC-758) ──

#[test]
fn an_expense_turned_into_a_transfer_to_a_private_account_arrives() {
    let (a, b) = home("f01");
    let (open, secret) = (household(&a, "Casa"), a.account("SECRETA", "private"));
    let entry = a.spend(&open, &food(), "5000", "pan");
    exchange(&a, &b);
    a.ok(
        "tx_update",
        json!({ "id": entry, "input": transfer(&open, &secret, "5000") }),
    );
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(get(&b, &entry)["isCounterAccountHidden"], true);
}

#[test]
fn a_shared_expense_moved_to_a_private_account_in_dollars_arrives() {
    let (a, b) = home("f09");
    let open = a.account("Corriente", "shared_full");
    let usd = account_of(
        &a,
        &a.me(),
        "SECRETA",
        "private",
        json!({ "currency": "USD" }),
    );
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    a.edit(
        &entry,
        json!({ "accountId": usd, "amount": { "amount": "20", "currency": "USD" } }),
    );
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(get(&b, &entry)["isAccountHidden"], true);
}

#[test]
fn money_moved_to_a_hidden_account_leaves_the_visible_one_on_both() {
    let (a, b) = home("f15");
    let (joint, open, secret) = (
        household(&a, "Casa"),
        a.account("Corriente", "shared_full"),
        a.account("SECRETA", "private"),
    );
    let entry = id(&a.ok(
        "tx_create",
        json!({ "input": transfer(&joint, &open, "5000") }),
    ));
    exchange(&a, &b);
    a.ok(
        "tx_update",
        json!({ "id": entry, "input": transfer(&joint, &secret, "5000") }),
    );
    exchange(&a, &b);
    assert_eq!(balance(&b, &open), balance(&a, &open));
}

/// Only when it left what they saw is told: not a move between two private accounts.
#[test]
fn a_move_between_two_private_accounts_is_still_not_told() {
    let (mut a, b) = home("private-moves");
    let open = a.account("Corriente", "shared_full");
    let (one, two) = (
        a.account("SECRETA", "private"),
        a.account("SECRETA dos", "private"),
    );
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    a.edit(&entry, json!({ "accountId": one }));
    exchange(&a, &b);
    assert_eq!(get(&b, &entry)["isAccountHidden"], true);
    assert_eq!(balance(&b, &open), "0");
    let left = format!(
        "SELECT hlc FROM field_clock WHERE field = 'account_id' AND entity_id IN \
         (SELECT id FROM posting WHERE entry_id = '{entry}' AND leg = 'hidden')"
    );
    let told = b.int(&left);
    a.tick();
    a.edit(&entry, json!({ "accountId": two }));
    assert_eq!(super::push(&a, &b), 0);
    a.edit(&entry, json!({ "description": "feria" }));
    exchange(&a, &b);
    assert_eq!(b.int(&left), told, "only the first move has a date there");
    a.edit(&entry, json!({ "accountId": open }));
    exchange(&a, &b);
    assert_eq!(get(&b, &entry)["accountId"], json!(open));
    assert_eq!(
        (balance(&a, &open), balance(&b, &open)),
        (json!("-20000"), json!("-20000"))
    );
}

/// The bytes say that Beto's money left his own account for a hidden one of Ana's.
#[test]
fn money_never_leaves_an_account_of_this_member_for_a_hidden_one() {
    let (a, b) = home("not-from-mine");
    let theirs = b.account("De Beto", "shared_full");
    let entry = b.spend(&theirs, &food(), "20000", "pan");
    exchange(&a, &b);
    a.edit(&entry, json!({ "description": "feria" }));
    let leg = part(&b, &entry, "account");
    let answer = craft(&a, &b, |batch, late| {
        let fields = &mut row(batch, &leg)["fields"];
        fields["leg"] = json!(["hidden"]);
        fields["account_id"] = json!([null, late, a.device]);
        fields["status"] = json!([null]);
    });
    assert_eq!(answer, Ok(1));
    assert_eq!(balance(&b, &theirs), "-20000");
    assert_eq!(get(&b, &entry)["description"], "feria");
}

// ── Whose an account is (DEC-759, DEC-762, DEC-766) ──

/// DEC-766, N-726: whoever created it, on either Mac, and for either person. The default accounts are
/// of whoever started the household.
#[test]
fn only_who_created_a_household_account_makes_it_somebodys() {
    let (a, b) = home("creator");
    let (hers, his) = (household(&a, "De Ana"), household(&b, "De Beto"));
    let default = a.text("SELECT id FROM account WHERE hlc = 0 ORDER BY id LIMIT 1");
    exchange(&a, &b);
    let to = |mac: &Mac| json!({ "scope": "personal", "ownerMemberId": mac.me() });
    for (mac, account) in [(&b, &hers), (&b, &default), (&a, &his)] {
        let before = mac.everything();
        for whose in [&a, &b] {
            let answer = change(mac, account, to(whose));
            assert_eq!(code(answer), Some(ErrorCode::Conflict));
        }
        assert_eq!(mac.everything(), before);
    }
    change(&a, &hers, to(&b)).unwrap();
    change(&a, &default, to(&a)).unwrap();
    change(&b, &his, to(&b)).unwrap();
    exchange(&a, &b);
    for mac in [&a, &b] {
        let owners = [&hers, &default, &his].map(|id| settings(mac, id)[1].clone());
        assert_eq!(owners, [json!(b.me()), json!(a.me()), json!(b.me())]);
    }
}

/// A changed app makes it its member's, or says that they created it.
#[test]
fn a_household_account_claimed_by_the_other_member_stays_the_households() {
    let (a, b) = home("claimed");
    let joint = household(&a, "Casa");
    exchange(&a, &b);
    let beto = b.me();
    let sql = format!(
        "UPDATE account SET scope = 'personal', owner_member_id = '{beto}', \
         visibility = 'private' WHERE id = '{joint}'"
    );
    b.forge("account", &joint, &sql);
    // Their Mac doesn't send one that it says is private.
    exchange(&a, &b);
    assert_eq!(settings(&a, &joint)[1], Value::Null);
    let sql = format!("UPDATE account SET visibility = 'shared_full' WHERE id = '{joint}'");
    b.forge("account", &joint, &sql);
    exchange(&a, &b);
    for mac in [&a, &b] {
        assert_eq!(settings(mac, &joint)[1], Value::Null);
    }
    let sql = format!("UPDATE account SET created_by_member_id = '{beto}' WHERE id = '{joint}'");
    b.forge("account", &joint, &sql);
    let before = a.everything();
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
    assert_eq!(a.everything(), before);
}

/// A changed app says that it claimed the account before its owner did, long after both agreed.
#[test]
fn a_claim_dated_before_the_last_change_that_came_is_not_the_first() {
    let (mut a, mut b) = home("backdated");
    let joint = household(&a, "Casa");
    exchange(&a, &b);
    change(
        &a,
        &joint,
        json!({ "scope": "personal", "ownerMemberId": a.me() }),
    )
    .unwrap();
    let claimed = a.int("SELECT max(hlc) FROM change_log");
    exchange(&a, &b);
    b.tick();
    a.tick();
    b.category("Mascotas");
    exchange(&a, &b);
    b.forge(
        "account",
        &joint,
        &format!("UPDATE account SET sort_order = 7 WHERE id = '{joint}'"),
    );
    let answer = craft(&b, &a, |batch, _| {
        let fields = &mut row(batch, &joint)["fields"];
        fields["owner_member_id"] = json!([b.me(), claimed - 1, b.device]);
        fields["scope"] = json!(["personal", claimed - 1, b.device]);
    });
    assert_eq!(answer.err(), None);
    assert_eq!(settings(&a, &joint)[1], json!(a.me()));
}

/// Beto's private account and what Ana had entered there: hers to change until his Mac is paired.
#[test]
fn what_was_entered_on_the_partners_private_account_is_theirs_to_correct() {
    let (a, b) = home("closed");
    for visibility in ["private", "shared_summary"] {
        let theirs = account_of(
            &a,
            &b.me(),
            &format!("De Beto {visibility}"),
            visibility,
            json!({}),
        );
        let entry = a.spend(&theirs, &food(), "3000", "pan");
        let gone = a.spend(&theirs, &food(), "1000", "leche");
        a.exec("UPDATE device SET paired_at = NULL WHERE is_local = 0");
        a.delete(&gone);
        a.exec("UPDATE device SET paired_at = '2026-11-01T00:00:00Z' WHERE is_local = 0");
        exchange(&a, &b);
        let before = a.everything();
        let now = get(&a, &entry);
        let input = json!({ "type": "expense", "accountId": theirs, "categoryId": food(),
            "amount": clp("3000"), "date": now["date"], "description": "pan y queso" });
        for (command, args) in [
            ("tx_update", json!({ "id": entry, "input": input })),
            ("tx_delete", json!({ "id": entry })),
            ("tx_restore", json!({ "id": gone })),
            ("account_archive", json!({ "id": theirs })),
        ] {
            assert_eq!(
                code(a.call(command, args)),
                Some(ErrorCode::Conflict),
                "{command}"
            );
        }
        let renamed = change(&a, &theirs, json!({ "name": "Beto sueldo" }));
        assert_eq!(code(renamed), Some(ErrorCode::Conflict));
        assert_eq!(a.everything(), before);
        // A new one still goes in, and its owner corrects them all.
        a.spend(&theirs, &food(), "2000", "queso");
        b.edit(&entry, json!({ "description": "pan y queso" }));
        assert_eq!(try_push(&a, &b).err(), None);
        assert_eq!(balance(&b, &theirs), "-5000");
        assert_eq!(get(&b, &entry)["description"], "pan y queso");
    }
}

/// Beto's private account, entered on Ana's Mac before his had joined: `is_closed` once it has.
fn his_account(test: &str, is_closed: bool, before: impl FnOnce(&Mac, &str)) -> Mac {
    let (a, b) = home(&format!("{test}-{is_closed}"));
    a.exec("UPDATE device SET paired_at = NULL WHERE is_local = 0");
    let theirs = account_of(&a, &b.me(), "De Beto", "private", json!({}));
    before(&a, &theirs);
    if is_closed {
        a.exec("UPDATE device SET paired_at = '2026-11-01T00:00:00Z' WHERE is_local = 0");
    }
    a
}

/// DEC-759, on the way of a bank's file: a line that would confirm an expense on his account, and
/// one on Ana's that would make it a transfer.
#[test]
fn a_bank_line_doesnt_change_what_is_on_the_partners_closed_account() {
    for choice in ["merge", "convert"] {
        for is_closed in [false, true] {
            let (mut entry, mut batch) = (String::new(), Value::Null);
            let a = his_account(&format!("line-{choice}"), is_closed, |a, theirs| {
                entry = split_expense(a, theirs, "3000", &Value::Null);
                let leg = part(a, &entry, "account");
                let sql = format!("UPDATE posting SET status = 'pending' WHERE id = '{leg}'");
                a.forge("posting", &leg, &sql);
                batch = if choice == "merge" {
                    stage(a, theirs, "05/11/2026;COMPRA;-3.000")
                } else {
                    let mine = a.account("Corriente", "shared_full");
                    stage(a, &mine, "05/11/2026;ABONO;3.000")
                };
            });
            let before = get(&a, &entry);
            let patch = json!({ "choice": { "type": choice, "entryId": entry } });
            let answer = commit(&a, &batch, patch);
            let wanted = if is_closed {
                "needs_review"
            } else {
                "committed"
            };
            assert_eq!(answer["type"], wanted, "{choice}");
            assert_eq!(get(&a, &entry) == before, is_closed, "{choice}");
        }
    }
}

#[test]
fn the_usual_split_of_the_partners_closed_account_is_theirs() {
    for is_closed in [false, true] {
        let mut batch = Value::Null;
        let a = his_account("usual", is_closed, |a, theirs| {
            batch = stage(a, theirs, "05/11/2026;COMPRA;-3.000");
        });
        let rows = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let answer = a.call(
            "import_rows_share",
            json!({ "input": { "batchId": batch["id"], "rows": rows, "split": a.halves(),
                               "isUsual": true } }),
        );
        assert_eq!(code(answer), is_closed.then_some(ErrorCode::Conflict));
        let usual = "SELECT count(*) FROM account WHERE usual_split_json IS NOT NULL";
        assert_eq!(a.int(usual), i64::from(!is_closed));
    }
}

#[test]
fn an_import_on_the_partners_closed_account_is_not_undone() {
    for is_closed in [false, true] {
        let mut batch = Value::Null;
        let a = his_account("undo", is_closed, |a, theirs| {
            batch = stage(a, theirs, "05/11/2026;COMPRA;-3.000");
            let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
            assert_eq!(commit(a, &batch, patch)["type"], "committed");
        });
        let preview = a.ok("import_undo_preview", json!({ "id": batch["id"] }));
        let blockers = preview["blockers"].as_array().unwrap().iter();
        let reasons: Vec<&Value> = blockers.map(|b| &b["reason"]).collect();
        let wanted = if is_closed {
            vec!["account_hidden"]
        } else {
            vec![]
        };
        assert_eq!(reasons, wanted);
        let undone = a.call(
            "import_undo",
            json!({ "input": { "batchId": batch["id"], "token": preview["token"] } }),
        );
        assert_eq!(code(undone), is_closed.then_some(ErrorCode::Conflict));
        let live = "SELECT count(*) FROM journal_entry WHERE deleted = 0";
        assert_eq!(a.int(live), i64::from(is_closed));
    }
}

#[test]
fn a_rule_doesnt_change_what_is_on_the_partners_closed_account() {
    for is_closed in [false, true] {
        let mut entry = String::new();
        let a = his_account("rule", is_closed, |a, theirs| {
            entry = a.spend(theirs, &food(), "3000", "FARMACIA SUR");
        });
        let delivery = seed_id("expense.food.delivery");
        let rule = json!({ "name": "farmacia", "isEnabled": true, "scope": "device",
            "conditions": [{ "type": "description", "op": "contains", "text": "farmacia" }],
            "actions": [{ "type": "category", "categoryId": delivery }] });
        let rule = id(&a.ok("rule_save", json!({ "input": rule }))["rule"]);
        let preview = a.ok("rule_apply_preview", json!({ "input": { "ruleId": rule } }));
        let listed = preview["rows"].as_array().unwrap().len();
        assert_eq!(listed, usize::from(!is_closed));
        // Asked for by name all the same.
        let args = json!({ "input": { "ruleId": rule, "entryIds": [entry],
                                      "token": preview["token"] } });
        let answer = a.call("rule_apply", args);
        let wanted = if is_closed { food() } else { delivery };
        assert_eq!(get(&a, &entry)["categoryId"], json!(wanted), "{answer:?}");
    }
}

#[test]
fn a_personal_budget_never_comes_from_the_other_members_mac() {
    let (a, b) = home("my-budget");
    let line = "0190d000-0000-7000-8000-0000000000b1";
    b.forge(
        "budget_line",
        line,
        &format!(
            "INSERT INTO budget_line (id, period, category_id, scope, member_id, amount_minor, \
             currency_code, hlc, hlc_device) VALUES ('{line}', '2026-11', '{}', 'personal', \
             '{}', 30000, 'CLP', 0, '')",
            food(),
            a.me()
        ),
    );
    let (none, some) = (a.twin("my-budget-none"), a.twin("my-budget-some"));
    assert!(next(&b, &none).0.to_string().contains(line), "it is sent");
    some.budget("2026-11", &food(), "personal", "7000");
    let lines = "SELECT amount_minor FROM budget_line WHERE scope = 'personal'";
    let before = (none.lines(lines), some.lines(lines));
    assert_eq!(try_push(&b, &none), try_push(&b, &some));
    assert_eq!((none.lines(lines), some.lines(lines)), before);
}

/// What Ana still sees keeps its words open to her, and only those (DEC-706, N-725): an expense with
/// a friend on Beto's "Completa" account, whose friend's part is on his "Por cobrar", and a shared
/// one on an account of his of which she sees only the balance.
#[test]
fn the_words_of_an_entry_still_seen_stay_open_and_its_money_doesnt() {
    let (a, b) = home("words");
    let whole = b.account("De Beto", "shared_full");
    let balance_only = account_of(&a, &b.me(), "De Beto dos", "shared_summary", json!({}));
    let mine = a.account("De Ana", "shared_full");
    exchange(&a, &b);
    let with_friend = split_expense(&a, &whole, "9000", &with_everyone(&a, "Caro"));
    let shared = split_expense(&a, &balance_only, "20000", &a.halves());
    exchange(&a, &b);
    for entry in [&with_friend, &shared] {
        let money = |mac: &Mac| {
            let now = get(mac, entry);
            (
                now["amount"].clone(),
                now["accountId"].clone(),
                now["split"].clone(),
            )
        };
        let before = money(&a);
        a.edit(
            entry,
            json!({ "description": "feria", "date": "2026-11-09", "memo": "nota",
                    "categoryId": seed_id("expense.food.delivery") }),
        );
        exchange(&a, &b);
        for mac in [&a, &b] {
            let now = get(mac, entry);
            assert_eq!(
                (
                    &now["description"],
                    &now["date"],
                    &now["memo"],
                    &now["categoryId"]
                ),
                (
                    &json!("feria"),
                    &json!("2026-11-09"),
                    &json!("nota"),
                    &json!(seed_id("expense.food.delivery"))
                )
            );
        }
        assert_eq!(money(&a), before);
        let kept = a.everything();
        let now = get(&a, entry);
        let save = |changes: Value| {
            let shares = now["split"]["shares"].as_array().unwrap().iter();
            let parts: Vec<Value> = shares
                .map(|s| match &s["memberId"] {
                    Value::Null => json!({ "participantId": s["participantId"] }),
                    member => json!({ "memberId": member }),
                })
                .collect();
            let mut input = json!({ "type": "expense", "accountId": now["accountId"],
                "categoryId": now["categoryId"], "date": now["date"],
                "amount": clp(now["amount"]["minor"].as_str().unwrap()),
                "description": now["description"], "memo": now["memo"],
                "split": { "mode": "equal", "parts": parts } });
            for (key, value) in changes.as_object().unwrap() {
                input[key] = value.clone();
            }
            code(a.call("tx_update", json!({ "id": entry, "input": input })))
        };
        for changes in [
            json!({ "amount": clp("30000") }),
            json!({ "accountId": mine }),
            json!({ "split": null }),
        ] {
            assert_eq!(
                save(changes.clone()),
                Some(ErrorCode::Conflict),
                "{changes}"
            );
        }
        assert_eq!(
            code(a.call("tx_delete", json!({ "id": entry }))),
            Some(ErrorCode::Conflict)
        );
        assert_eq!(a.everything(), kept);
        assert_eq!(save(json!({})), None);
    }
    assert_eq!(balances_between(&b), balances_between(&a));
}

/// DEC-764. To an account both see it still goes, and before his Mac is paired nothing is refused.
#[test]
fn money_on_the_partners_account_isnt_moved_to_one_they_cant_see() {
    let (a, b) = home("out-of-sight");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let hidden = ["private", "shared_summary"].map(|v| a.account(&format!("SECRETA {v}"), v));
    let open = a.account("De Ana", "shared_full");
    let expense = a.spend(&theirs, &food(), "20000", "pan");
    let shared = split_expense(&a, &theirs, "10000", &a.halves());
    let sent = id(&a.ok(
        "tx_create",
        json!({ "input": transfer(&theirs, &open, "5000") }),
    ));
    exchange(&a, &b);
    let before = a.everything();
    for to in &hidden {
        for entry in [&expense, &shared] {
            let now = get(&a, entry);
            let mut input = json!({ "type": "expense", "accountId": to, "categoryId": food(),
                "amount": clp(now["amount"]["minor"].as_str().unwrap()), "date": now["date"],
                "description": now["description"] });
            if entry == &shared {
                input["split"] = a.halves();
            }
            let answer = a.call("tx_update", json!({ "id": entry, "input": input }));
            assert_eq!(code(answer), Some(ErrorCode::Conflict));
        }
        let input = transfer(to, &open, "5000");
        let answer = a.call("tx_update", json!({ "id": sent, "input": input }));
        assert_eq!(code(answer), Some(ErrorCode::Conflict));
    }
    assert_eq!(a.everything(), before);
    a.edit(&expense, json!({ "accountId": open }));
    exchange(&a, &b);
    assert_eq!(balance(&b, &theirs), balance(&a, &theirs));
    a.exec("UPDATE device SET paired_at = NULL WHERE is_local = 0");
    a.edit(&shared, json!({ "accountId": hidden[0] }));
}

// ── A transfer between two private accounts (DEC-768) ──

/// Either deletes it, with the other side hidden or, until part 2, still as it was before. Where it
/// is hidden nobody edits its amount, nor restores it from one side.
#[test]
fn a_transfer_between_two_private_accounts_is_deleted_from_either_mac() {
    for (n, (is_ana_deleting, is_side_hidden)) in
        [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .enumerate()
    {
        let (a, mut b) = home(&format!("transfer-{n}"));
        let hers = a.account("De Ana", "shared_full");
        let his = b.account("De Beto", "shared_full");
        exchange(&a, &b);
        let moved = id(&a.ok(
            "tx_create",
            json!({ "input": transfer(&hers, &his, "4000") }),
        ));
        exchange(&a, &b);
        change(&a, &hers, json!({ "visibility": "private" })).unwrap();
        change(&b, &his, json!({ "visibility": "private" })).unwrap();
        for (mac, theirs) in [(&a, &his), (&b, &hers)] {
            if is_side_hidden {
                mac.exec(&format!(
                    "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL \
                     WHERE account_id = '{theirs}'"
                ));
            }
        }
        b.tick();
        let (from, to) = if is_ana_deleting { (&a, &b) } else { (&b, &a) };
        if is_side_hidden {
            let input = transfer(&hers, &his, "5000");
            let edited = from.call("tx_update", json!({ "id": moved, "input": input }));
            assert!(edited.is_err());
        }
        from.delete(&moved);
        assert_eq!(try_push(from, to).err(), None);
        for (mac, account) in [(&a, &hers), (&b, &his)] {
            assert_eq!(get(mac, &moved)["deleted"], true, "{n}");
            assert_eq!(balance(mac, account), "0", "{n}");
        }
        if is_side_hidden {
            assert!(to.call("tx_restore", json!({ "id": moved })).is_err());
        }
    }
}

/// A friend paid Ana back on an account that she then gave to Beto. His Mac has the same two sides,
/// one hidden, but it closes a share.
#[test]
fn a_reimbursement_is_not_a_transfer_between_two_private_accounts() {
    let (a, b) = home("not-a-transfer");
    let open = a.account("Corriente", "shared_full");
    let given = a.account("Regalada", "shared_full");
    split_expense(&a, &open, "9000", &with_everyone(&a, "Caro"));
    let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    let paid = id(&a.ok(
        "reimbursement_create",
        json!({ "input": { "participantId": friend_id(&a, "Caro"), "shareIds": [share],
            "toAccountId": given, "date": "2026-11-25" } }),
    ));
    exchange(&a, &b);
    change(&a, &given, json!({ "ownerMemberId": b.me() })).unwrap();
    exchange(&a, &b);
    change(&b, &given, json!({ "visibility": "private" })).unwrap();
    assert_eq!(balance(&b, &given), "3000");
    assert!(b.call("tx_delete", json!({ "id": paid })).is_err());
}

// ── How many devices (F61) ──

/// Each device a batch names stays in what this Mac says it holds, for good.
#[test]
fn a_batch_that_names_hundreds_of_devices_is_malformed() {
    let (a, b) = home("devices");
    for (count, is_taken) in [(100, true), (300, false)] {
        for n in 0..60 {
            b.category(&format!("Categoría {count} {n}"));
        }
        let before = a.everything();
        let answer = craft(&b, &a, |batch, late| {
            let mut named = Vec::new();
            for row in batch["catalogue"].as_array_mut().unwrap() {
                for (_, field) in row["fields"].as_object_mut().unwrap() {
                    // The last change stays Beto's, which the batch claims.
                    if named.len() < count && field[1].is_u64() && field[1] != json!(late) {
                        let device = format!("0190d000-0000-7000-8000-{:012}", 100 + named.len());
                        field[2] = json!(device);
                        named.push((device, field[1].clone()));
                    }
                }
            }
            assert_eq!(named.len(), count);
            for (device, hlc) in named {
                batch["held"][&device] = hlc.clone();
                batch["to"][&device] = hlc;
            }
        });
        if is_taken {
            assert_eq!(answer.err(), None);
        } else {
            assert_eq!(answer, Err(SyncError::Malformed));
            assert_eq!(a.everything(), before);
        }
    }
}

// ── The second review: red until each is fixed ──

/// A device that nobody knows.
const STRANGER: &str = "0190d000-0000-7000-8000-00000000abcd";

fn hlc_of(mac: &Mac, id: &str, field: &str) -> u64 {
    let sql = format!("SELECT hlc FROM field_clock WHERE entity_id = '{id}' AND field = '{field}'");
    mac.int(&sql) as u64
}
/// What `b` hears for the same batch with each of these stamps on the account of `hidden`. The new
/// description keeps the batch from being an old one.
fn probe(
    b: &Mac,
    a: &Mac,
    entry: &str,
    hidden: &str,
    stamps: &[(u64, &str)],
    name: &str,
) -> Vec<Result<Vec<u8>, String>> {
    b.ok(
        "tx_edit_details",
        details(b, entry, json!({ "description": "x" })),
    );
    let asked = stamps.iter().enumerate();
    asked
        .map(|(n, (hlc, device))| {
            let to = a.twin(&format!("{name}-{n}"));
            let (mut batch, _) = next(b, &to);
            batch["groups"][0]["seen"] = json!({});
            let fields = &mut row(&mut batch, hidden)["fields"];
            fields["leg"] = json!(["hidden"]);
            fields["status"] = json!([null]);
            fields["account_id"] = json!([null, hlc, device]);
            heard(&to, b, &batch)
        })
        .collect()
}

/// F47. The friend's part of an expense on Beto's account is on his "Por cobrar": he collects it.
#[test]
fn a_friends_part_on_the_partners_account_is_collected_on_their_mac() {
    let (a, b) = home("r47");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let entry = split_expense(&a, &theirs, "9000", &with_everyone(&a, "Caro"));
    exchange(&a, &b);
    let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    let input = |mac: &Mac| {
        json!({ "input": { "participantId": friend_id(mac, "Caro"), "shareIds": [share],
            "toAccountId": theirs, "date": "2026-11-25" } })
    };
    let before = a.everything();
    let here = a.call("reimbursement_create", input(&a));
    assert_eq!(code(here), Some(ErrorCode::Conflict));
    assert_eq!(a.everything(), before);
    b.ok("reimbursement_create", input(&b));
    exchange(&a, &b);
    assert_eq!(get(&a, &entry)["split"], get(&b, &entry)["split"]);
}

/// F56. Read by anybody who asks from the start, with no crafted bytes.
#[test]
fn what_a_batch_says_it_has_seen_leaves_out_moves_between_hidden_accounts() {
    let (mut a, b) = home("r56");
    let open = a.account("Corriente", "shared_full");
    let (one, two) = (
        a.account("SECRETA", "private"),
        a.account("SECRETA dos", "private"),
    );
    let entry = split_expense(&a, &open, "20000", &a.halves());
    a.edit(&entry, json!({ "accountId": one }));
    let leg = part(&a, &entry, "account");
    let told = hlc_of(&a, &leg, "account_id");
    a.tick();
    a.edit(&entry, json!({ "accountId": two }));
    let mut state: Value = serde_json::from_slice(&b.hello_for(&a)).unwrap();
    state["position"] = json!({});
    let batch = a
        .batch_for(&b, &serde_json::to_vec(&state).unwrap())
        .unwrap();
    let batch: Value = serde_json::from_slice(&batch.bytes).unwrap();
    let mut groups = batch["groups"].as_array().unwrap().iter();
    let group = groups.find(|g| g["rows"][0]["id"] == *entry).unwrap();
    assert_eq!(group["seen"][&a.device], json!(told));
}

/// F57. A card that never had a link looks the same as one whose hidden link ended.
#[test]
fn the_end_of_a_hidden_link_is_not_told() {
    let (a, b) = home("r57");
    let card = |name: &str, visibility: &str, more: Value| {
        let mut all = json!({ "kind": "credit_card" });
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        account_of(&a, &a.me(), name, visibility, all)
    };
    let usd = card("SECRETA", "private", json!({ "currency": "USD" }));
    let main = card("Tarjeta", "shared_full", json!({ "linkedAccountId": usd }));
    exchange(&a, &b);
    let sql = format!("UPDATE account SET linked_account_id = NULL WHERE id = '{main}'");
    a.forge("account", &main, &sql);
    assert_eq!(super::push(&a, &b), 0);
}

/// F63.
#[test]
fn money_on_an_account_that_is_opened_later_is_seen_on_it() {
    let (a, b) = home("r63");
    let (open, secret) = (
        a.account("Corriente", "shared_full"),
        a.account("SECRETA", "private"),
    );
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    a.edit(&entry, json!({ "accountId": secret }));
    exchange(&a, &b);
    change(&a, &secret, json!({ "visibility": "shared_full" })).unwrap();
    a.edit(&entry, json!({ "description": "feria" }));
    exchange(&a, &b);
    let seen = get(&b, &entry);
    assert_eq!(
        (&seen["isAccountHidden"], &seen["accountId"]),
        (&json!(false), &json!(secret))
    );
    assert_eq!(balance(&b, &secret), balance(&a, &secret));
}

/// F64, F58. The amount stays the owner's, however the setting changes later; the category arrives.
#[test]
fn after_an_amount_that_was_not_taken_the_words_still_arrive() {
    let (mut a, mut b) = home("r64");
    let open = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    b.tick();
    b.edit(&entry, json!({ "amount": clp("30000") }));
    exchange(&a, &b);
    a.set_now(a.now() + 5_000);
    b.set_now(b.now() + 9_000);
    change(&a, &open, json!({ "visibility": "shared_summary" })).unwrap();
    let delivery = seed_id("expense.food.delivery");
    b.edit(&entry, json!({ "categoryId": delivery }));
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(balance(&a, &open), "-20000");
    assert_eq!(get(&a, &entry)["categoryId"], json!(delivery));
}

/// F48.
#[test]
fn a_private_account_is_never_given_up_to_a_claim_by_an_unknown_device() {
    let (a, b) = home("r48");
    let joint = household(&a, "Casa");
    exchange(&a, &b);
    change(
        &a,
        &joint,
        json!({ "scope": "personal", "ownerMemberId": a.me() }),
    )
    .unwrap();
    let claimed = hlc_of(&a, &joint, "owner_member_id");
    exchange(&a, &b);
    change(&a, &joint, json!({ "visibility": "private" })).unwrap();
    let sql = format!("UPDATE account SET sort_order = 7 WHERE id = '{joint}'");
    b.forge("account", &joint, &sql);
    let answer = craft(&b, &a, |batch, _| {
        batch["held"][&a.device] = json!(i64::MAX);
        let fields = &mut row(batch, &joint)["fields"];
        fields["scope"] = json!(["personal", claimed - 1, STRANGER]);
        fields["owner_member_id"] = json!([b.me(), claimed - 1, STRANGER]);
    });
    // It is private by then: any change of it that this Mac hasn't had is refused.
    assert_eq!(answer, Err(SyncError::Malformed));
    assert_eq!(settings(&a, &joint)[1], json!(a.me()));
}

/// F49 and M8's first condition: no amount that could overflow a balance by itself gets as far as
/// that balance. Many entries still could, over 9,000 of them (docs/05); this doesn't prove that.
#[test]
fn a_search_for_the_balance_of_a_private_account_hears_one_answer() {
    let (a, b) = home("r49");
    let theirs = b.account("De Beto", "shared_full");
    let secret = a.account("SECRETA", "private");
    let income = |account: &str, amount: &str| {
        json!({ "input": { "type": "income", "accountId": account, "amount": clp(amount),
            "categoryId": seed_id("income.salary"), "date": "2026-11-05", "description": "x" } })
    };
    a.ok("tx_create", income(&secret, "1000"));
    exchange(&a, &b);
    let entry = id(&b.ok("tx_create", income(&theirs, "5")));
    let (paid, category) = (part(&b, &entry, "account"), part(&b, &entry, "category"));
    for is_kept in [true, false] {
        // What each amount hears where the balance is 1.000, and where it is 5.000.
        let ask = |amount: i64| {
            let answers = [None, Some("4000")].map(|more| {
                let to = a.twin(&format!("r49-{is_kept}-{amount}-{}", more.is_some()));
                if let Some(more) = more {
                    to.ok("tx_create", income(&secret, more));
                }
                let (mut batch, late) = next(&b, &to);
                let fields = &mut row(&mut batch, &paid)["fields"];
                fields["account_id"][0] = json!(secret);
                fields["amount_minor"][0] = json!(amount);
                row(&mut batch, &category)["fields"]["amount_minor"][0] = json!(-amount);
                if !is_kept {
                    let nobody = json!(["0190d000-0000-7000-8000-00000000dead", late, b.device]);
                    row(&mut batch, &entry)["fields"]["attributed_member_id"] = nobody;
                }
                heard(&to, &b, &batch)
            });
            assert_eq!(answers[0], answers[1], "{is_kept} {amount}");
            answers[0].clone()
        };
        assert_eq!(ask(MAX_AMOUNT_MINOR).is_ok(), is_kept);
        // 1.000 fits what is left by the third and not by the fourth; 5.000 by neither.
        for amount in [
            MAX_AMOUNT_MINOR + 1,
            i64::MAX / 2,
            i64::MAX - 1000,
            i64::MAX - 999,
            i64::MAX,
        ] {
            assert_eq!(ask(amount), Err("refused".to_owned()), "{is_kept} {amount}");
        }
    }
}

/// M8's third condition: a hello that names a private change of this Mac hears what one that names
/// a moment beside it does.
#[test]
fn a_search_for_the_time_of_a_private_change_hears_one_answer() {
    let (mut a, b) = home("r-position");
    let open = a.account("Corriente", "shared_full");
    a.spend(&open, &food(), "1000", "pan");
    exchange(&a, &b);
    a.tick();
    let secret = a.account("SECRETA", "private");
    let entry = a.spend(&secret, &food(), "2000", "RESERVADO");
    let private = hlc_of(&a, &entry, "description");
    a.tick();
    a.spend(&open, &food(), "3000", "leche");
    let hello: Value = serde_json::from_slice(&b.hello_for(&a)).unwrap();
    let ask = |hlc: u64| {
        let mut state = hello.clone();
        state["position"][&a.device] = json!(hlc);
        let answer = a
            .engine
            .next_batch(&b.peer(), &serde_json::to_vec(&state).unwrap());
        // Asked from later on, less is left to send: only whether it answers counts.
        answer.map(|_| ()).map_err(|e| format!("{e:?}"))
    };
    // One save logs several changes in a row: a whole millisecond away there is none.
    let ms = 1 << 16;
    let answers = [private - ms, private, private + ms].map(ask);
    assert!(answers.iter().all(|x| *x == answers[0]), "{answers:?}");
}

/// F50, F51. Dated by the partner's Mac, by a stranger and by this very one.
#[test]
fn no_date_on_a_hidden_account_gets_another_answer() {
    let (a, mut b) = home("r50");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    b.tick();
    let hidden = part(&a, &entry, "account");
    let real = hlc_of(&a, &hidden, "account_id");
    let (one, two, three) = (a.device.clone(), b.device.clone(), STRANGER.to_owned());
    let mut stamps = Vec::new();
    for device in [&one, &two, &three] {
        for hlc in [real - 1, real + 1] {
            stamps.push((hlc, device.as_str()));
        }
    }
    let answers = probe(&b, &a, &entry, &hidden, &stamps, "r50");
    // Who it says changed it may get another answer: that is in the bytes, not here.
    for pair in answers.chunks(2) {
        assert_eq!(pair[0], pair[1]);
    }
}

/// F52, F55. An entry older than the hiding, changed with a date from before it.
#[test]
fn an_old_date_doesnt_change_money_on_a_private_account() {
    let (mut a, mut b) = home("r52");
    let open = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    a.set_now(a.now() + 60_000);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    let hidden_at = hlc_of(&a, &open, "visibility");
    b.set_now(b.now() + 120_000);
    b.edit(&entry, json!({ "description": "x" }));
    let parts = b.lines(&format!(
        "SELECT id FROM posting WHERE entry_id = '{entry}' UNION \
         SELECT id FROM entry_share WHERE entry_id = '{entry}'"
    ));
    let answer = craft(&b, &a, |batch, _| {
        for id in &parts {
            let amount = &mut row(batch, id)["fields"]["amount_minor"];
            let tenfold = amount[0].as_i64().unwrap() * 10;
            *amount = json!([tenfold, hidden_at - 1, STRANGER]);
        }
    });
    assert_eq!(answer.err(), None);
    assert_eq!(balance(&a, &open), "-20000");
    // Something new, or there would be no batch.
    b.edit(&entry, json!({ "description": "y" }));
    let deleted = craft(&b, &a, |batch, _| {
        for id in parts.iter().chain([&entry]) {
            row(batch, id)["fields"]["deleted"] = json!([1, hidden_at - 1, STRANGER]);
        }
    });
    assert_eq!(deleted.err(), None);
    assert_eq!(get(&a, &entry)["deleted"], false);
}

/// F59.
#[test]
fn a_deleted_payment_is_not_brought_back_by_the_other_mac() {
    let (a, mut b) = home("r59");
    let theirs = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    let secret = a.account("SECRETA", "private");
    let paid = pay(&a, &secret, &theirs, "4000");
    exchange(&a, &b);
    a.delete(&paid);
    exchange(&a, &b);
    b.tick();
    for (table, id) in [("journal_entry", paid.clone())].into_iter().chain(
        b.lines(&format!("SELECT id FROM posting WHERE entry_id = '{paid}'"))
            .into_iter()
            .map(|id| ("posting", id)),
    ) {
        b.forge(
            table,
            &id,
            &format!("UPDATE {table} SET deleted = 0 WHERE id = '{id}'"),
        );
    }
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(get(&a, &paid)["deleted"], true);
}

/// F62. N-723 is about the name.
#[test]
fn the_other_mac_cant_delete_a_friend_who_owes_money_here() {
    let (a, b) = home("r62");
    let open = a.account("Corriente", "shared_full");
    split_expense(&a, &open, "9000", &with_everyone(&a, "Caro"));
    exchange(&a, &b);
    let caro = friend_id(&b, "Caro");
    let sql = format!("UPDATE external_participant SET deleted = 1 WHERE id = '{caro}'");
    b.forge("external_participant", &caro, &sql);
    assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
    assert_eq!(friends(&a), ["Caro"]);
}

// ── Beside those fixes ──

/// F57. A visible card of the household with Ana's private section. Beto isn't told of it, and may
/// say that the account is no card.
#[test]
fn a_card_with_a_hidden_link_can_stop_being_a_card() {
    let (a, b) = home("r57-kind");
    let card = |name: &str, more: Value| {
        let mut all = json!({ "kind": "credit_card" });
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        account_of(&a, &a.me(), name, "private", all)
    };
    let usd = card("SECRETA", json!({ "currency": "USD" }));
    let joint = card(
        "Tarjeta de la casa",
        json!({ "scope": "household", "ownerMemberId": null, "visibility": "shared_full",
            "linkedAccountId": usd }),
    );
    exchange(&a, &b);
    change(&b, &joint, json!({ "kind": "savings" })).unwrap();
    assert_eq!(try_push(&b, &a).err(), None);
    let kept = a.ok("account_get", json!({ "id": joint }))["account"].clone();
    assert_eq!(
        (&kept["kind"], &kept["linkedAccountId"]),
        (&json!("savings"), &Value::Null)
    );
    exchange(&a, &b);
}

/// F57. A link both saw ends on both, also when it goes to a section only its owner sees; and once
/// there is none, the other Mac can give the card another.
#[test]
fn a_link_both_saw_ends_on_the_other_mac_and_another_can_follow() {
    let (mut a, mut b) = home("r57-seen");
    let card = |name: &str, scope: Value| {
        let mut all = json!({ "kind": "credit_card", "currency": "USD" });
        for (key, value) in scope.as_object().unwrap() {
            all[key] = value.clone();
        }
        account_of(&a, &a.me(), name, "private", all)
    };
    let joint = json!({ "scope": "household", "ownerMemberId": null, "visibility": "shared_full" });
    let (first, next) = (card("Dólares", joint.clone()), card("Otros dólares", joint));
    let secret = card("SECRETA", json!({}));
    let main = card(
        "Tarjeta",
        json!({ "scope": "household", "ownerMemberId": null, "visibility": "shared_full",
            "currency": "CLP", "linkedAccountId": first }),
    );
    exchange(&a, &b);
    let set = |mac: &Mac, link: Option<&str>| {
        let link = link.map_or_else(|| "NULL".to_owned(), |l| format!("'{l}'"));
        let sql = format!("UPDATE account SET linked_account_id = {link} WHERE id = '{main}'");
        mac.forge("account", &main, &sql);
    };
    let link = |mac: &Mac| {
        mac.ok("account_get", json!({ "id": main }))["account"]["linkedAccountId"].clone()
    };
    assert_eq!(link(&b), json!(first));
    set(&a, Some(&secret));
    exchange(&a, &b);
    assert_eq!((link(&a), link(&b)), (json!(secret), Value::Null));
    a.set_now(a.now() + 5_000);
    set(&a, None);
    assert_eq!(super::push(&a, &b), 0);
    b.set_now(b.now() + 9_000);
    set(&b, Some(&next));
    exchange(&a, &b);
    assert_eq!((link(&a), link(&b)), (json!(next), json!(next)));
}

/// F64. The category carries the entry's type, and with it the sign of an amount that wasn't taken.
#[test]
fn a_type_changed_after_an_amount_that_was_not_taken_is_left_out() {
    let (mut a, mut b) = home("r64-type");
    let open = a.account("Corriente", "shared_full");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    b.tick();
    b.edit(&entry, json!({ "amount": clp("30000") }));
    exchange(&a, &b);
    a.set_now(a.now() + 5_000);
    b.set_now(b.now() + 9_000);
    let leg = part(&b, &entry, "category");
    let salary = seed_id("income.salary");
    let sql = format!("UPDATE posting SET category_id = '{salary}' WHERE id = '{leg}'");
    b.forge("posting", &leg, &sql);
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(get(&a, &entry)["categoryId"], json!(food()));
    assert_eq!(balance(&a, &open), "-20000");
}

/// F60. While no Mac of Beto's has joined, an account entered for him may become Ana's (DEC-747). A
/// Mac whose join was cancelled is none, so the next one can't take the account back.
#[test]
fn an_account_taken_after_a_cancelled_join_stays_with_who_took_it() {
    let (mut a, cancelled) = home("r60");
    let beto = cancelled.me();
    let account = account_of(&a, &beto, "De Beto", "shared_full", json!({}));
    a.exec("UPDATE device SET revoked_at = '2026-11-02T00:00:00Z' WHERE is_local = 0");
    change(&a, &account, json!({ "ownerMemberId": a.me() })).unwrap();
    a.tick();
    let mut next = Mac::new("r60-next", 3);
    pair(&a, &next);
    // Later than the change: the tests start in January of 2027.
    a.exec(&format!(
        "UPDATE device SET member_id = '{beto}', paired_at = '2027-02-01T00:00:00Z' \
         WHERE id = '{}'",
        next.device
    ));
    super::push(&a, &next);
    link_partner(&a, &next);
    next.exec(&format!(
        "UPDATE device SET member_id = '{}' WHERE is_local = 0",
        a.me()
    ));
    next.set_now(a.now() + 5_000);
    let sql = format!("UPDATE account SET owner_member_id = '{beto}' WHERE id = '{account}'");
    next.forge("account", &account, &sql);
    exchange(&a, &next);
    for mac in [&a, &next] {
        assert_eq!(settings(mac, &account)[1], json!(a.me()));
    }
}

/// As an entry from before DEC-771 has it: this many pesos on each side.
fn set_amount(mac: &Mac, entry: &str, minor: i64) {
    mac.exec(&format!(
        "UPDATE posting SET amount_minor = sign(amount_minor) * {minor} WHERE entry_id = '{entry}'"
    ));
}

/// DEC-771. One from before the limit is nobody's fault: the rest goes on.
#[test]
fn an_amount_over_the_limit_stays_on_its_mac_until_it_is_corrected_or_deleted() {
    let (mut a, b) = home("limit-send");
    let account = a.account("Corriente", "shared_full");
    let large = [
        a.spend(&account, &food(), "1000", "uno"),
        a.spend(&account, &food(), "1000", "dos"),
    ];
    for entry in &large {
        set_amount(&a, entry, MAX_AMOUNT_MINOR + 1);
    }
    let other = a.spend(&account, &food(), "2000", "tres");
    exchange(&a, &b);
    let entries = "SELECT id FROM journal_entry WHERE deleted = 0 ORDER BY id";
    assert_eq!(b.lines(entries), [other.as_str()]);

    a.tick();
    a.edit(&large[0], json!({ "amount": clp("5000") }));
    a.delete(&large[1]);
    exchange(&a, &b);
    assert_eq!(b.lines(entries), a.lines(entries));
    assert_eq!(b.shared(), a.shared());
}

#[test]
fn a_live_amount_over_the_limit_is_refused_and_a_deleted_one_is_taken() {
    let (a, b) = home("limit-take");
    let account = b.account("Corriente", "shared_full");
    exchange(&a, &b);
    let entry = b.spend(&account, &food(), "1000", "pan");
    let (paid, category) = (part(&b, &entry, "account"), part(&b, &entry, "category"));
    for (name, amount, is_deleted, is_taken) in [
        ("over", MAX_AMOUNT_MINOR + 1, false, false),
        ("limit", MAX_AMOUNT_MINOR, false, true),
        ("deleted", MAX_AMOUNT_MINOR + 1, true, true),
    ] {
        let to = a.twin(&format!("limit-take-{name}"));
        let before = to.everything();
        let answer = craft(&b, &to, |batch, _| {
            row(batch, &paid)["fields"]["amount_minor"][0] = json!(-amount);
            row(batch, &category)["fields"]["amount_minor"][0] = json!(amount);
            row(batch, &entry)["fields"]["deleted"][0] = json!(i64::from(is_deleted));
        });
        if is_taken {
            assert!(answer.is_ok(), "{name}: {answer:?}");
        } else {
            assert_eq!(answer, Err(SyncError::Malformed), "{name}");
            assert_eq!(to.everything(), before, "{name}");
        }
    }
}

/// F109. The bytes say that the entry is deleted, or how much it is, with a stamp that loses: what
/// counts is what would be left here.
#[test]
fn a_field_that_loses_doesnt_let_an_amount_over_the_limit_in() {
    let (a, mut b) = home("f109");
    let theirs = b.account("De Beto", "shared_full");
    let secret = a.account("SECRETA", "private");
    let income = |account: &str, amount: &str| {
        json!({ "type": "income", "accountId": account, "amount": clp(amount),
            "categoryId": seed_id("income.salary"), "date": "2026-11-05", "description": "x" })
    };
    a.ok("tx_create", json!({ "input": income(&secret, "1000") }));
    let entry = id(&b.ok("tx_create", json!({ "input": income(&theirs, "5") })));
    b.budget("2026-11", &food(), "household", "50000");
    let line = b.text("SELECT id FROM budget_line");
    exchange(&a, &b);
    let (paid, category) = (part(&b, &entry, "account"), part(&b, &entry, "category"));
    b.tick();
    b.ok(
        "tx_update",
        json!({ "id": entry, "input": income(&theirs, "7") }),
    );
    b.budget("2026-11", &food(), "household", "60000");

    let mut answers = Vec::new();
    for more in [None, Some("4000")] {
        for amount in [MAX_AMOUNT_MINOR + 1, i64::MAX - 1000, i64::MAX - 999] {
            let to = a.twin(&format!("f109-{}-{amount}", more.is_some()));
            if let Some(more) = more {
                to.ok("tx_create", json!({ "input": income(&secret, more) }));
            }
            let before = to.everything();
            let (mut batch, late) = next(&b, &to);
            let stamped = |value: Value| json!([value, late, b.device]);
            let fields = &mut row(&mut batch, &paid)["fields"];
            fields["account_id"] = stamped(json!(secret));
            fields["amount_minor"] = stamped(json!(amount));
            row(&mut batch, &category)["fields"]["amount_minor"] = stamped(json!(-amount));
            row(&mut batch, &entry)["fields"]["deleted"] = json!([1]);
            answers.push(heard(&to, &b, &batch));
            assert_eq!(to.everything(), before);
        }
    }
    let refused = vec![Err("refused".to_owned()); 6];
    assert_eq!(answers, refused);

    let answer = craft(&b, &a.twin("f109-budget"), |batch, late| {
        let fields = &mut row(batch, &line)["fields"];
        fields["amount_minor"] = json!([MAX_AMOUNT_MINOR + 1, late, b.device]);
        fields["deleted"] = json!([1]);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
}

/// F109. Deleted, it was taken. It doesn't come back to life with bytes that say less.
#[test]
fn a_deleted_amount_over_the_limit_is_not_restored() {
    let (a, mut b) = home("f109-back");
    let account = b.account("Corriente", "shared_full");
    let entry = b.spend(&account, &food(), "1000", "pan");
    let (paid, category) = (part(&b, &entry, "account"), part(&b, &entry, "category"));
    let answer = craft(&b, &a, |batch, late| {
        row(batch, &paid)["fields"]["amount_minor"][0] = json!(-MAX_AMOUNT_MINOR - 1);
        row(batch, &category)["fields"]["amount_minor"][0] = json!(MAX_AMOUNT_MINOR + 1);
        row(batch, &entry)["fields"]["deleted"] = json!([1, late, b.device]);
    });
    assert_eq!(answer.err(), None);
    b.tick();
    b.edit(&entry, json!({ "description": "feria" }));
    let answer = craft(&b, &a, |batch, late| {
        row(batch, &entry)["fields"]["deleted"] = json!([0, late, b.device]);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
    let deleted = format!("SELECT deleted FROM journal_entry WHERE id = '{entry}'");
    assert_eq!(a.int(&deleted), 1);
}

/// F130. The partner was never told of it, and changes its category or its words: nobody's fault.
#[test]
fn an_amount_that_was_over_the_limit_here_doesnt_stop_the_partners_words() {
    let (a, mut b) = home("f130");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    a.budget("2026-11", &food(), "household", "50000");
    exchange(&a, &b);
    set_amount(&a, &entry, MAX_AMOUNT_MINOR + 1);
    let over = MAX_AMOUNT_MINOR + 1;
    a.exec(&format!("UPDATE budget_line SET amount_minor = {over}"));
    b.tick();
    b.edit(&entry, json!({ "description": "feria" }));
    let into = json!({ "id": food(), "mergeIntoId": super::mac::delivery() });
    b.ok("category_delete", json!({ "input": into }));
    assert_eq!(try_push(&b, &a).err(), None);
    assert_eq!(get(&a, &entry)["description"], "feria");
    let moved = format!(
        "SELECT count(*) FROM budget_line WHERE amount_minor = {over} AND category_id = '{}'",
        super::mac::delivery()
    );
    assert_eq!(a.int(&moved), 1);

    // Another amount over it is still refused there.
    let (paid, category) = (part(&b, &entry, "account"), part(&b, &entry, "category"));
    b.tick();
    b.edit(&entry, json!({ "amount": clp("2000") }));
    let answer = craft(&b, &a, |batch, _| {
        row(batch, &paid)["fields"]["amount_minor"][0] = json!(-over - 1);
        row(batch, &category)["fields"]["amount_minor"][0] = json!(over + 1);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
}

/// The latest change of this Mac that it says it ever sent.
fn last_sent(mac: &Mac) -> u64 {
    let sql = format!(
        "SELECT value FROM local_setting WHERE key = 'sync.sent.{}'",
        mac.device
    );
    mac.text(&sql).parse().unwrap()
}

/// The stamps of `mac` in the rows of a batch.
fn own_stamps(mac: &Mac, bytes: &[u8]) -> Vec<u64> {
    let schema = mac.raw().schema_version().unwrap();
    let batch = Payload::decode(bytes, schema).unwrap();
    let stamps = batch.rows().flat_map(|r| r.stamps());
    stamps
        .filter(|s| s.device == mac.device)
        .map(|s| s.hlc.as_u64())
        .collect()
}

/// DEC-772. Read through another connection, as an app that opens after a power cut would.
#[test]
fn what_was_sent_last_is_saved_before_the_bytes_are_out_and_tells_nothing_private() {
    let (mut a, b) = home("sent");
    let open = a.account("Corriente", "shared_full");
    let secret = a.account("SECRETA", "private");
    exchange(&a, &b);
    let before = last_sent(&a);
    a.tick();
    a.spend(&open, &food(), "1000", "pan");
    a.tick();
    a.spend(&secret, &food(), "2000", "RESERVADO");
    let position = a.engine.position();
    let batch = a.batch_for(&b, &b.hello_for(&a)).unwrap();
    let own = own_stamps(&a, &batch.bytes);
    assert_eq!(Some(&last_sent(&a)), own.iter().max());
    assert!(last_sent(&a) > before);
    assert_eq!(a.engine.position(), position, "nobody has to be told");

    b.take(&a, &batch).unwrap();
    let everything = a.everything();
    assert_eq!(a.batch_for(&b, &b.hello_for(&a)), None);
    assert_eq!(a.everything(), everything, "nothing new was sent");
}

/// Puts in the place of `table`, whose key is its first column, one with the same rows that takes
/// only new ones that pass `check`: a write that fails. Answers what puts the first one back.
fn narrow(mac: &Mac, table: &str, second: &str, check: &str) -> String {
    let key = mac.text(&format!(
        "SELECT name FROM pragma_table_info('{table}') WHERE cid = 0"
    ));
    mac.exec(&format!(
        "ALTER TABLE {table} RENAME TO kept; \
         CREATE TABLE {table} ({key} TEXT PRIMARY KEY, {second}, CHECK ({check})) STRICT; \
         INSERT INTO {table} SELECT * FROM kept;"
    ));
    format!("DROP TABLE {table}; ALTER TABLE kept RENAME TO {table};")
}

/// N-728: no receipt for what couldn't be saved. Once there is one, another connection reads it.
#[test]
fn a_receipt_and_the_final_mark_are_answered_only_once_saved() {
    let (a, b) = home("saved");
    let account = a.account("Corriente", "shared_full");
    a.spend(&account, &food(), "1000", "pan");
    let batch = a.batch_for(&b, &b.hello_for(&a)).unwrap();
    let held = format!(
        "SELECT max_hlc FROM peer_state WHERE origin_device_id = '{}'",
        a.device
    );
    let before = b.int(&held);
    let check = format!("max_hlc <= {before}");
    let put_back = narrow(&b, "peer_state", "max_hlc INTEGER NOT NULL", &check);
    assert_eq!(b.take(&a, &batch), Err(SyncError::Storage));
    assert_eq!(b.int(&held), before);
    b.exec(&put_back);
    let receipt = b.take(&a, &batch).unwrap().receipt;
    let told: Value = serde_json::from_slice(&receipt).unwrap();
    assert!(b.int(&held) > before);
    assert_eq!(told["position"][&a.device], json!(b.int(&held)));

    let check = "key NOT LIKE 'sync.join_final.%'";
    b.exec("DELETE FROM local_setting WHERE key LIKE 'sync.join_final.%'");
    let put_back = narrow(&b, "local_setting", "value TEXT NOT NULL", check);
    assert_eq!(b.engine.mark_join_final(&a.peer()), Err(SyncError::Storage));
    b.exec(&put_back);
    assert_eq!(b.engine.mark_join_final(&a.peer()), Ok(()));
    let marks = "SELECT count(*) FROM local_setting WHERE key LIKE 'sync.join_final.%'";
    assert_eq!(b.int(marks), 1);
}

/// DEC-772: a batch that couldn't be noted isn't sent.
#[test]
fn a_batch_whose_last_change_cant_be_saved_is_storage_and_the_next_call_gives_it() {
    let (a, b) = home("sent-fails");
    let account = a.account("Corriente", "shared_full");
    a.spend(&account, &food(), "1000", "pan");
    let state = b.hello_for(&a);
    let expected = a.twin("sent-fails").batch_for(&b, &state);
    assert!(expected.is_some());
    // It takes no later change than the one it has.
    let check = format!("key NOT LIKE 'sync.sent.%' OR value = '{}'", last_sent(&a));
    let put_back = narrow(&a, "local_setting", "value TEXT NOT NULL", &check);
    let refused = a.engine.next_batch(&b.peer(), &state);
    assert_eq!(refused, Err(SyncError::Storage));
    a.exec(&put_back);
    assert_eq!(a.batch_for(&b, &state), expected);
}

/// A change of this Mac's that it never sent, whether it made one then or not: the partner's Mac
/// can't have it.
#[test]
fn a_row_dated_by_this_mac_after_what_it_sent_hears_one_answer() {
    let (mut a, b) = home("sent-rows");
    let open = a.account("Corriente", "shared_full");
    let entry = a.spend(&open, &food(), "1000", "pan");
    exchange(&a, &b);
    a.tick();
    let secret = a.account("SECRETA", "private");
    let hidden = a.spend(&secret, &food(), "2000", "RESERVADO");
    let private = hlc_of(&a, &hidden, "description");
    // The note keeps the date that the batch says it reaches.
    b.edit(&entry, json!({ "description": "x", "memo": "y" }));
    let sent = last_sent(&a);
    let ms = 1 << 16;
    for (n, hlc) in [private - ms, private, private + ms, sent + 1]
        .into_iter()
        .enumerate()
    {
        let to = a.twin(&format!("sent-rows-{n}"));
        let answer = craft(&b, &to, |batch, _| {
            let field = &mut row(batch, &entry)["fields"]["description"];
            field[1] = json!(hlc);
            field[2] = json!(a.device);
        });
        assert_eq!(answer, Err(SyncError::IdentityReset), "{n}");
    }
    // Made up as well, but not later: this Mac keeps what it has and says nothing.
    let answer = craft(&b, &a, |batch, _| {
        let field = &mut row(batch, &entry)["fields"]["description"];
        field[1] = json!(sent);
        field[2] = json!(a.device);
    });
    assert_eq!(answer, Ok(1), "the note");
    assert_eq!(get(&a, &entry)["description"], "pan");
}

/// F41. Deep categories are the app's own. An expense on a deleted one comes when the other Mac
/// deleted it meanwhile (docs/05): the lists and reports still open, the same on both.
#[test]
fn a_deep_category_and_an_expense_on_a_deleted_one_can_be_shown() {
    let (a, b) = home("f41");
    let open = b.account("De Beto", "shared_full");
    let under = |parent: &str, name: &str| {
        let input = json!({ "kind": "expense", "name": name, "parentId": parent });
        id(&b.ok("category_create", json!({ "input": input })))
    };
    let top = b.category("Hogar");
    let deep = under(&under(&under(&top, "Cocina"), "Horno"), "Repuestos");
    let gone = under(&top, "Jardín");
    b.budget("2026-11", &deep, "household", "5000");
    let kept = b.spend(&open, &deep, "1000", "perilla");
    let left = b.spend(&open, &gone, "2000", "manguera");
    let sql = format!("UPDATE category SET deleted = 1 WHERE id = '{gone}'");
    b.forge("category", &gone, &sql);
    exchange(&a, &b);
    let months = json!({ "from": "2026-11", "to": "2026-12", "view": "household" });
    for (command, args) in [
        ("category_tree", json!({ "query": { "kind": "expense" } })),
        ("report_spending", json!({ "query": months })),
        (
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": "household" } }),
        ),
        ("tx_get", json!({ "id": kept })),
        ("tx_get", json!({ "id": left })),
    ] {
        assert_eq!(
            a.ok(command, args.clone()),
            b.ok(command, args),
            "{command}"
        );
    }
    assert_eq!(balance(&a, &open), "-3000");
}

/// F76. Nobody is told of the partner's "Por cobrar", so each Mac makes him one. He is owed both
/// debts, also with one of the two archived, and collects each on its own. The other Mac lists them
/// apart: it has only the one it made.
#[test]
fn a_second_por_cobrar_loses_no_debt() {
    let (a, b) = home("f76");
    let theirs = b.account("De Beto", "shared_full");
    let mut entries = vec![split_expense(
        &b,
        &theirs,
        "9000",
        &with_everyone(&b, "Caro"),
    )];
    exchange(&a, &b);
    let caro = friend_id(&a, "Caro");
    let mut split = a.halves();
    let parts = split["parts"].as_array_mut().unwrap();
    parts.push(json!({ "participantId": caro }));
    entries.push(split_expense(&a, &theirs, "6000", &split));
    exchange(&a, &b);
    let made = b.lines("SELECT id FROM account WHERE system_role = 'receivable' ORDER BY id");
    assert_eq!(made.len(), 2);
    let owed = |mac: &Mac| {
        let all = mac.ok("settle_up_summary", json!({}))["receivables"].clone();
        let all = all.as_array().unwrap().iter();
        all.map(|r| r["amount"]["minor"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (owed(&a), owed(&b)),
        (vec![json!("2000"), json!("3000")], vec![json!("5000")])
    );
    b.ok("account_archive", json!({ "id": made[0] }));
    exchange(&a, &b);
    assert_eq!(
        (owed(&a), owed(&b)),
        (vec![json!("2000"), json!("3000")], vec![json!("5000")])
    );
    for entry in entries {
        let share = b.text(&format!(
            "SELECT id FROM entry_share WHERE entry_id = '{entry}' AND participant_id IS NOT NULL"
        ));
        b.ok(
            "reimbursement_create",
            json!({ "input": { "participantId": caro, "shareIds": [share],
                "toAccountId": theirs, "date": "2026-11-25" } }),
        );
    }
    exchange(&a, &b);
    assert_eq!((owed(&a), owed(&b)), (vec![], vec![]));
    assert_eq!(b.broken(), Vec::<String>::new());
}

/// F82. What was confirmed while its account was private is news to the partner once it opens. If
/// they confirmed their side before hearing of it, both changed the money side (docs/05, slice 6).
#[test]
fn what_is_not_merged_yet_a_side_confirmed_before_hearing_that_the_other_account_opened() {
    for has_heard in [true, false] {
        let (mut a, mut b) = home(&format!("f82-{has_heard}"));
        let theirs = b.account("De Beto", "shared_full");
        exchange(&a, &b);
        let secret = a.account("SECRETA", "private");
        let paid = pay(&a, &secret, &theirs, "4000");
        let leg = |account: &str| {
            a.text(&format!(
                "SELECT id FROM posting WHERE entry_id = '{paid}' AND account_id = '{account}'"
            ))
        };
        let (from, to) = (leg(&secret), leg(&theirs));
        let set = |mac: &Mac, leg: &str, status: &str| {
            let sql = format!("UPDATE posting SET status = '{status}' WHERE id = '{leg}'");
            mac.forge("posting", leg, &sql);
        };
        set(&a, &from, "pending");
        set(&a, &to, "pending");
        exchange(&a, &b);
        a.tick();
        set(&a, &from, "cleared");
        exchange(&a, &b);
        a.tick();
        change(&a, &secret, json!({ "visibility": "shared_full" })).unwrap();
        if has_heard {
            exchange(&a, &b);
        }
        b.tick();
        set(&b, &to, "cleared");
        if !has_heard {
            assert_eq!(try_push(&a, &b), Err(SyncError::Storage));
            assert_eq!(try_push(&b, &a), Err(SyncError::Storage));
            continue;
        }
        exchange(&a, &b);
        let statuses =
            format!("SELECT status FROM posting WHERE entry_id = '{paid}' AND deleted = 0");
        for mac in [&a, &b] {
            assert_eq!(mac.lines(&statuses), ["cleared", "cleared"]);
        }
    }
}

// ── The last review ──

/// F85. An opening balance both see, moved to a private account with one of its own and to one
/// without.
#[test]
fn an_opening_balance_moved_to_a_hidden_account_gets_one_answer() {
    let (a, mut b) = home("f85");
    let (open, joint) = (a.account("Corriente", "shared_full"), household(&b, "Casa"));
    let opening =
        |amount| json!({ "openingBalance": { "date": "2026-11-01", "amount": clp(amount) } });
    change(&b, &joint, opening("700")).unwrap();
    exchange(&a, &b);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    let (none, some) = (a.twin("f85-none"), a.twin("f85-some"));
    change(&some, &open, opening("5000")).unwrap();
    let entry = b.text("SELECT id FROM journal_entry WHERE kind = 'opening_balance'");
    let leg = part(&b, &entry, "account");
    b.tick();
    let sql = format!("UPDATE posting SET account_id = '{open}' WHERE id = '{leg}'");
    b.forge("posting", &leg, &sql);
    let (batch, _) = next(&b, &none);
    let answer = heard(&none, &b, &batch);
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(answer, heard(&some, &b, &batch));
    for (mac, kept) in [(&none, "0"), (&some, "5000")] {
        assert_eq!(
            (balance(mac, &open), balance(mac, &joint)),
            (json!(kept), json!("700"))
        );
    }
}

/// F110. The same with bytes that call it an ordinary entry, beside another opening balance.
#[test]
fn an_entry_never_changes_its_kind() {
    let (a, mut b) = home("f110");
    let open = a.account("Corriente", "shared_full");
    let (joint, other) = (household(&b, "Casa"), b.account("De Beto", "shared_full"));
    change(&b, &joint, with_opening("700")).unwrap();
    exchange(&a, &b);
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    let (none, some) = (a.twin("f110-none"), a.twin("f110-some"));
    change(&some, &open, with_opening("5000")).unwrap();
    let entry = b.text("SELECT id FROM journal_entry WHERE kind = 'opening_balance'");
    let leg = part(&b, &entry, "account");
    b.tick();
    change(&b, &other, with_opening("300")).unwrap();
    let sql = format!("UPDATE posting SET account_id = '{open}' WHERE id = '{leg}'");
    b.forge("posting", &leg, &sql);
    let (mut batch, late) = next(&b, &none);
    for kind in [json!(["regular"]), json!(["regular", late, b.device])] {
        row(&mut batch, &entry)["fields"]["kind"] = kind;
        for mac in [&none, &some] {
            let before = mac.everything();
            assert_eq!(heard(mac, &b, &batch), Err("refused".to_owned()));
            assert_eq!(mac.everything(), before);
        }
    }
}

/// Room for an expense with the reimbursement that closed it, and little more.
const FEW_ROWS: usize = 12;

/// Ana's Mac, in batches of `rows`, with what she entered for Beto before he joined. His Mac is empty
/// and paired with it; hers knows whose it is before the first batch (docs/05).
pub fn about_to_join(test: &str, rows: usize, before: impl FnOnce(&Mac, &str)) -> (Mac, Mac) {
    let a = Mac::new(test, 1).with_batch_rows(rows);
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    a.ok(
        "member_add",
        json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
    );
    let beto = a.text("SELECT id FROM member WHERE display_name = 'Beto'");
    before(&a, &beto);
    let b = Mac::new(test, 2);
    pair(&a, &b);
    a.exec(&format!(
        "UPDATE device SET member_id = '{beto}' WHERE is_local = 0"
    ));
    (a, b)
}

/// Takes the first batch only, and says whether more were to come.
fn take_one(from: &Mac, to: &Mac) -> bool {
    let batch = from.batch_for(to, &to.hello_for(from)).unwrap();
    to.take(from, &batch).unwrap();
    batch.remaining > 0
}

fn with_opening(amount: &str) -> Value {
    json!({ "openingBalance": { "date": "2026-11-01", "amount": clp(amount) } })
}

/// Whether this Mac has the account, and how many opening balances.
fn has_opened(mac: &Mac, account: &str) -> (i64, i64) {
    (
        mac.int(&format!(
            "SELECT count(*) FROM account WHERE id = '{account}'"
        )),
        mac.int(&format!(
            "SELECT count(*) FROM posting p JOIN journal_entry e ON e.id = p.entry_id \
             WHERE e.kind = 'opening_balance' AND p.account_id = '{account}'"
        )),
    )
}

/// F86. What a friend paid back before he joined is closed on his Mac too, also when the join is
/// cut and the app closed.
#[test]
fn a_reimbursement_from_before_the_partner_joined_closes_the_debt_on_their_mac() {
    // With one before it, the expense would still fit in that batch, and not with what closed it.
    for (is_cut, before) in [(false, 1), (false, 4), (true, 4)] {
        let mut entry = String::new();
        let test = format!("f86-{is_cut}-{before}");
        let (a, mut b) = about_to_join(&test, FEW_ROWS, |a, beto| {
            let theirs = account_of(a, beto, "De Beto", "shared_full", json!({}));
            for note in &["pan", "leche", "queso", "fruta"][..before] {
                a.spend(&theirs, &food(), "1000", note);
            }
            entry = split_expense(a, &theirs, "9000", &with_everyone(a, "Caro"));
            for note in ["arroz", "aceite", "sal", "miel"] {
                a.spend(&theirs, &food(), "1000", note);
            }
            let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
            a.ok(
                "reimbursement_create",
                json!({ "input": { "participantId": friend_id(a, "Caro"), "shareIds": [share],
                    "toAccountId": theirs, "date": "2026-11-25" } }),
            );
        });
        if is_cut {
            assert!(take_one(&a, &b), "it takes several batches");
            b = b.reopened(|_| {});
        }
        assert_eq!(try_push(&a, &b).err(), None);
        link_partner(&a, &b);
        for mac in [&a, &b] {
            let owed = mac.ok("settle_up_summary", json!({}))["receivables"].clone();
            assert_eq!(owed, json!([]), "{test}");
        }
        assert_eq!(get(&b, &entry)["split"], get(&a, &entry)["split"]);
    }
}

/// F87, joining. His account and its opening balance come together, whatever comes before them.
#[test]
fn an_opening_balance_entered_for_the_partner_arrives_when_they_join() {
    for visibility in ["shared_full", "shared_summary", "private"] {
        let mut theirs = String::new();
        let (a, b) = about_to_join(&format!("f87-{visibility}"), FEW_ROWS, |a, beto| {
            let hers = a.account("Corriente", "shared_full");
            for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite"] {
                a.spend(&hers, &food(), "1000", note);
            }
            theirs = account_of(a, beto, "De Beto", visibility, with_opening("5000"));
        });
        assert!(take_one(&a, &b), "it takes several batches");
        assert_eq!(has_opened(&b, &theirs), (1, 1), "{visibility}");
        assert_eq!(try_push(&a, &b).err(), None);
        link_partner(&a, &b);
        assert_eq!(balance(&b, &theirs), "5000", "{visibility}");
    }
}

/// F126. Only on the other person's account does it go beside the catalogue, which is never cut.
#[test]
fn the_opening_balances_of_ones_own_accounts_are_cut_like_any_entry() {
    let (a, b) = about_to_join("f126-own", FEW_ROWS, |a, _| {
        for n in 0..6 {
            let name = format!("Corriente {n}");
            account_of(a, &a.me(), &name, "shared_full", with_opening("5000"));
        }
    });
    let opened = "SELECT count(*) FROM journal_entry WHERE kind = 'opening_balance'";
    assert!(take_one(&a, &b), "it takes several batches");
    assert_eq!(b.int(opened), 4);
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(b.int(opened), 6);
}

/// F87 between two Macs already linked, in batches of the size the app uses: after a long time
/// apart, and after the partner restored a backup from before the account.
#[test]
fn an_account_made_for_the_partner_arrives_with_its_opening_balance_after_over_1000_rows() {
    for is_restored in [false, true] {
        let (mut a, b) = home(&format!("f87-linked-{is_restored}"));
        let hers = a.account("Corriente", "shared_full");
        exchange(&a, &b);
        let backup = is_restored.then(|| b.backup());
        a.tick();
        // Three rows each.
        spend_many(&a, &hers, 0..350, "", false);
        let theirs = account_of(
            &a,
            &b.me(),
            "De Beto",
            "shared_summary",
            with_opening("5000"),
        );
        a.spend(&theirs, &food(), "1000", "pan");
        if let Some(file) = backup {
            b.restore(&file);
            b.pair_again(&a);
        }
        assert!(take_one(&a, &b), "it takes several batches");
        assert_eq!(has_opened(&b, &theirs), (1, 1), "{is_restored}");
        assert_eq!(try_push(&a, &b).err(), None);
        assert_eq!(balance(&b, &theirs), "4000", "{is_restored}");
        assert_eq!(b.broken(), Vec::<String>::new());
    }
}

/// One payment that closed more expenses than fit in a batch: it goes again with those of the next
/// one, and each arrives closed.
#[test]
fn a_reimbursement_of_more_expenses_than_a_batch_holds_closes_them_all() {
    let (a, b) = about_to_join("f86-many", MAX_BATCH_ROWS, |a, beto| {
        let theirs = account_of(a, beto, "De Beto", "shared_full", json!({}));
        split_expense(a, &theirs, "9000", &with_everyone(a, "Caro"));
        let caro = friend_id(a, "Caro");
        let mut split = a.halves();
        let parts = split["parts"].as_array_mut().unwrap();
        parts.push(json!({ "participantId": caro }));
        // Seven rows each: 1,050 with the first.
        for _ in 1..150 {
            split_expense(a, &theirs, "9000", &split);
        }
        let shares = a.lines("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
        assert_eq!(shares.len(), 150);
        a.ok(
            "reimbursement_create",
            json!({ "input": { "participantId": caro, "shareIds": shares,
                "toAccountId": theirs, "date": "2026-11-25" } }),
        );
    });
    let paid =
        a.text("SELECT DISTINCT settled_entry_id FROM entry_share WHERE settled_entry_id > ''");
    let open = "SELECT count(*) FROM entry_share WHERE participant_id IS NOT NULL \
                AND settled_entry_id IS NULL";
    let mut with_payment = 0;
    while let Some(batch) = a.batch_for(&b, &b.hello_for(&a)) {
        let rows: Value = serde_json::from_slice(&batch.bytes).unwrap();
        let mut groups = rows["groups"].as_array().unwrap().iter();
        with_payment += i32::from(groups.any(|g| g["rows"][0]["id"] == paid));
        b.take(&a, &batch).unwrap();
        assert_eq!(b.int(open), 0, "none arrives open");
        assert!(with_payment < 10, "the exchange doesn't end");
    }
    assert!(with_payment > 1, "it goes with the expenses of each batch");
    link_partner(&a, &b);
    for mac in [&a, &b] {
        let summary = mac.ok("settle_up_summary", json!({}));
        assert_eq!(summary["receivables"], json!([]));
    }
}

/// The ceiling (docs/05): what is never cut, four rows for each of these accounts beside the 39 of a
/// new household, has to fit in one batch. One more stops the direction, and nothing is lost: it
/// goes on once an opening balance is removed (F116).
#[test]
fn two_hundred_and_forty_accounts_for_the_partner_fit_with_their_opening_balances() {
    let (a, b) = about_to_join("f87-ceiling", MAX_BATCH_ROWS, |a, beto| {
        for n in 0..240 {
            account_of(
                a,
                beto,
                &format!("De Beto {n}"),
                "private",
                with_opening("5000"),
            );
        }
    });
    let beto = a.text("SELECT id FROM member WHERE display_name = 'Beto'");
    let opened = "SELECT count(*) FROM journal_entry WHERE kind = 'opening_balance'";
    let hello = b.hello_for(&a);
    let batch = a.batch_for(&b, &hello).unwrap();
    assert_eq!(batch.remaining, 0);
    // "Completa": once the two are paired, she can't change what is on another kind of his.
    let more = account_of(&a, &beto, "Una más", "shared_full", with_opening("5000"));
    let refused = a.engine.next_batch(&b.peer(), &hello).err();
    assert!(
        matches!(refused, Some(SyncError::TooLarge { .. })),
        "{refused:?}"
    );
    let without = a.twin("f87-way-out");
    change(&without, &more, json!({ "openingBalance": null })).unwrap();
    let batch_without = without.batch_for(&b, &hello).unwrap();
    assert_eq!(batch_without.remaining, 0);
    let to = b.twin("f87-way-out-to");
    to.take(&without, &batch_without).unwrap();
    assert_eq!((to.int(opened), has_opened(&to, &more)), (240, (1, 0)));
    // Then that it was removed goes too, as it does when a cut batch had brought it (F129).
    assert_eq!(try_push(&without, &to).err(), None);
    let live = format!("{opened} AND deleted = 0");
    assert_eq!((to.int(opened), to.int(&live)), (241, 240));
    assert!(without.batch_for(&to, &to.hello_for(&without)).is_none());
    b.take(&a, &batch).unwrap();
    assert_eq!(b.int(opened), 240);
    // What is over goes once the rest is there.
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!(b.int(opened), 241);
}

/// F129. A batch that was cut brings it and claims less, so the position doesn't say that he has it.
#[test]
fn an_opening_balance_removed_after_a_batch_that_was_cut_is_removed_on_both() {
    let mut theirs = String::new();
    let (mut a, b) = about_to_join("f129", FEW_ROWS, |a, beto| {
        let hers = a.account("Corriente", "shared_full");
        for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite"] {
            a.spend(&hers, &food(), "1000", note);
        }
        theirs = account_of(a, beto, "De Beto", "shared_full", with_opening("5000"));
    });
    assert!(take_one(&a, &b), "it takes several batches");
    let live = "SELECT count(*) FROM journal_entry WHERE kind = 'opening_balance' AND deleted = 0";
    assert_eq!((a.int(live), b.int(live)), (1, 1));
    a.tick();
    change(&a, &theirs, json!({ "openingBalance": null })).unwrap();
    assert_eq!(try_push(&a, &b).err(), None);
    assert_eq!((a.int(live), b.int(live)), (0, 0));
}

/// F114. An expense and what closed it that don't fit beside what is never cut: 991 rows of it, and
/// 8 and 3 more. On his account the share could never be closed later, so nothing goes. On hers it
/// goes as open, and the next batch closes it.
#[test]
fn an_expense_that_fits_only_without_its_reimbursement_waits_on_the_partners_account() {
    for is_his in [true, false] {
        let mut accounts = Vec::new();
        let (a, b) = about_to_join(&format!("f114-{is_his}"), MAX_BATCH_ROWS, |a, beto| {
            // His "Por cobrar" goes, as his; hers doesn't.
            let first = if is_his { beto.to_owned() } else { a.me() };
            let kind = if is_his { "private" } else { "shared_full" };
            accounts.push(account_of(a, &first, "Donde se paga", kind, json!({})));
            for n in 0..237 {
                let name = format!("De Beto {n}");
                let kind = if n == 0 { "shared_full" } else { "private" };
                accounts.push(account_of(a, beto, &name, kind, with_opening("5000")));
            }
            for n in 0..if is_his { 2 } else { 3 } {
                a.account(&format!("Otra {n}"), "shared_full");
            }
            split_expense(a, &accounts[0], "9000", &with_everyone(a, "Caro"));
            let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
            a.ok(
                "reimbursement_create",
                json!({ "input": { "participantId": friend_id(a, "Caro"), "shareIds": [share],
                    "toAccountId": accounts[0], "date": "2026-11-25" } }),
            );
        });
        if is_his {
            let refused = a.engine.next_batch(&b.peer(), &b.hello_for(&a)).err();
            assert!(
                matches!(refused, Some(SyncError::TooLarge { .. })),
                "{refused:?}"
            );
            // The way out (docs/05), on one of his that is "Completa".
            change(&a, &accounts[1], json!({ "openingBalance": null })).unwrap();
        } else {
            assert!(take_one(&a, &b), "the reimbursement waits");
        }
        assert_eq!(try_push(&a, &b).err(), None);
        link_partner(&a, &b);
        let owed = b.ok("settle_up_summary", json!({}))["receivables"].clone();
        assert_eq!(owed, json!([]), "{is_his}");
    }
}

/// Why F86 needs no more between two linked Macs, nor F87 an opening balance of the next day: the
/// app refuses both on an account of the partner's that isn't "Completa".
#[test]
fn whoever_made_the_partners_account_doesnt_open_it_later_nor_collect_on_it() {
    let (a, b) = home("next-day");
    exchange(&a, &b);
    let theirs = account_of(&a, &b.me(), "De Beto", "shared_summary", json!({}));
    let entry = split_expense(&a, &theirs, "9000", &with_everyone(&a, "Caro"));
    let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    let before = a.everything();
    let opened = change(&a, &theirs, with_opening("5000"));
    let collected = a.call(
        "reimbursement_create",
        json!({ "input": { "participantId": friend_id(&a, "Caro"), "shareIds": [share],
            "toAccountId": theirs, "date": "2026-11-25" } }),
    );
    for answer in [opened, collected] {
        assert_eq!(code(answer), Some(ErrorCode::Conflict));
    }
    assert_eq!(a.everything(), before);
    exchange(&a, &b);
    assert_eq!(get(&b, &entry)["split"], get(&a, &entry)["split"]);
}

/// The other Mac may send an opening balance only with an account this one doesn't have. For one it
/// made and that is hidden since, it is left out as for any other.
#[test]
fn an_opening_balance_for_an_account_here_is_left_out_from_who_made_it_too() {
    let (mut a, mut b) = home("joined");
    let theirs = account_of(&a, &b.me(), "De Beto", "shared_full", json!({}));
    exchange(&a, &b);
    b.tick();
    change(&b, &theirs, json!({ "visibility": "private" })).unwrap();
    let (none, some) = (b.twin("joined-none"), b.twin("joined-some"));
    change(&some, &theirs, with_opening("5000")).unwrap();
    a.tick();
    change(&a, &theirs, with_opening("700")).unwrap();
    let (batch, _) = next(&a, &none);
    let answer = heard(&none, &a, &batch);
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(answer, heard(&some, &a, &batch));
    for (mac, kept) in [(&none, "0"), (&some, "5000")] {
        assert_eq!(balance(mac, &theirs), kept);
    }
}

/// F90. The partner made the account for its owner, who hid it: an edit of theirs is refused, as on
/// any other, so it isn't lost once the account is shared again.
#[test]
fn an_edit_by_whoever_made_the_account_waits_until_it_is_shared_again() {
    let (mut a, mut b) = home("f90");
    let theirs = account_of(&a, &b.me(), "De Beto", "shared_full", json!({}));
    exchange(&a, &b);
    b.tick();
    change(&b, &theirs, json!({ "visibility": "private" })).unwrap();
    a.tick();
    change(&a, &theirs, json!({ "name": "Sueldo" })).unwrap();
    assert_eq!(try_push(&a, &b), Err(SyncError::Malformed));
    b.tick();
    change(&b, &theirs, json!({ "visibility": "shared_full" })).unwrap();
    exchange(&a, &b);
    for mac in [&a, &b] {
        let name = mac.ok("account_get", json!({ "id": theirs }))["account"]["name"].clone();
        assert_eq!(name, "Sueldo");
    }
}

/// F112. The same when the account came in a batch that was cut, so that nothing says yet that this
/// Mac has it.
#[test]
fn an_edit_waits_too_when_the_account_came_in_a_batch_that_was_cut() {
    let (a, mut b) = home("f112");
    let mut a = a.with_batch_rows(FEW_ROWS);
    let hers = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    a.tick();
    for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite"] {
        a.spend(&hers, &food(), "1000", note);
    }
    a.tick();
    let theirs = account_of(&a, &b.me(), "De Beto", "shared_full", json!({}));
    assert!(take_one(&a, &b), "it takes several batches");
    assert_eq!(has_opened(&b, &theirs), (1, 0));
    b.tick();
    change(&b, &theirs, json!({ "visibility": "private" })).unwrap();
    a.tick();
    change(&a, &theirs, json!({ "name": "Sueldo" })).unwrap();
    assert_eq!(try_push(&a, &b), Err(SyncError::Malformed));
    b.tick();
    change(&b, &theirs, json!({ "visibility": "shared_full" })).unwrap();
    exchange(&a, &b);
    for mac in [&a, &b] {
        let name = mac.ok("account_get", json!({ "id": theirs }))["account"]["name"].clone();
        assert_eq!(name, "Sueldo");
    }
}

/// F94. A card of the household that stops being one, with a link in the bytes: the same with a
/// hidden link here and with none.
#[test]
fn a_link_in_the_bytes_doesnt_tell_whether_a_card_has_a_hidden_one() {
    let (a, b) = home("f94");
    let secret = account_of(
        &a,
        &a.me(),
        "SECRETA",
        "private",
        json!({ "kind": "credit_card", "currency": "USD" }),
    );
    // Both have it, so nothing but the kind is wrong with a link to it.
    let section = joint_card(&a, "Dólares", json!({ "currency": "USD" }));
    for (n, link) in [Value::Null, json!(secret)].into_iter().enumerate() {
        let card = json!({ "kind": "credit_card", "scope": "household", "ownerMemberId": null,
            "linkedAccountId": link });
        let card = account_of(&a, &a.me(), &format!("Tarjeta {n}"), "shared_full", card);
        exchange(&a, &b);
        change(&b, &card, json!({ "kind": "savings" })).unwrap();
        for (field, value) in [
            ("linked_account_id", json!(section)),
            ("credit_limit_minor", json!(1000)),
            ("statement_day", json!(20)),
            ("due_day", json!(5)),
        ] {
            let answer = craft(&b, &a.twin(&format!("f94-{n}-{field}")), |batch, _| {
                row(batch, &card)["fields"][field] = json!([value]);
            });
            assert_eq!(answer, Err(SyncError::Malformed), "{n} {field}");
        }
        exchange(&a, &b);
    }
}

/// F111. A card that stays one, with a link that no card may have. One to itself is refused, and one
/// to nowhere is left out (F136).
#[test]
fn a_link_to_nowhere_doesnt_tell_whether_a_card_has_a_hidden_one() {
    let (a, mut b) = home("f111");
    let usd = json!({ "kind": "credit_card", "currency": "USD" });
    let secret = account_of(&a, &a.me(), "SECRETA", "private", usd);
    let nowhere = "0190d000-0000-7000-8000-00000000dead".to_owned();
    for (n, link) in [Value::Null, json!(secret)].into_iter().enumerate() {
        let card = json!({ "kind": "credit_card", "scope": "household", "ownerMemberId": null,
            "linkedAccountId": &link });
        let card = account_of(&a, &a.me(), &format!("Tarjeta {n}"), "shared_full", card);
        exchange(&a, &b);
        b.tick();
        change(&b, &card, json!({ "name": format!("Visa {n}") })).unwrap();
        // Also one without its stamp, which would never be saved.
        let itself = Err(SyncError::Malformed);
        let links = [
            (&card, true, &itself),
            (&nowhere, true, &Ok(1)),
            (&card, false, &itself),
        ];
        for (i, (to, is_stamped, expected)) in links.into_iter().enumerate() {
            let mac = a.twin(&format!("f111-{n}-{i}"));
            let before = mac.everything();
            let answer = craft(&b, &mac, |batch, late| {
                let link = match is_stamped {
                    true => json!([to, late, b.device]),
                    false => json!([to]),
                };
                row(batch, &card)["fields"]["linked_account_id"] = link;
            });
            assert_eq!(answer, *expected, "{n} {i}");
            assert_eq!(link_of(&mac, &card), link, "{n} {i}");
            if expected.is_err() {
                assert_eq!(mac.everything(), before);
            }
        }
        exchange(&a, &b);
    }
}

/// A card of the household, or the section of one, with `more` of its fields.
fn joint_card(mac: &Mac, name: &str, more: Value) -> String {
    let mut all = json!({ "kind": "credit_card", "scope": "household", "ownerMemberId": null });
    for (key, value) in more.as_object().unwrap() {
        all[key] = value.clone();
    }
    account_of(mac, &mac.me(), name, "shared_full", all)
}
fn set_link(mac: &Mac, card: &str, link: Option<&str>) {
    let link = link.map_or_else(|| "NULL".to_owned(), |l| format!("'{l}'"));
    let sql = format!("UPDATE account SET linked_account_id = {link} WHERE id = '{card}'");
    mac.forge("account", card, &sql);
}
fn link_of(mac: &Mac, card: &str) -> Value {
    mac.ok("account_get", json!({ "id": card }))["account"]["linkedAccountId"].clone()
}
/// The link of `card`, with its stamp, as `from` tells it to whoever asks from the start.
fn told_link(from: &Mac, to: &Mac, card: &str) -> Value {
    let mut state: Value = serde_json::from_slice(&to.hello_for(from)).unwrap();
    state["position"] = json!({});
    let state = serde_json::to_vec(&state).unwrap();
    let mut batch = serde_json::from_slice(&from.batch_for(to, &state).unwrap().bytes).unwrap();
    row(&mut batch, card)["fields"]["linked_account_id"].clone()
}

/// F131, DEC-1700. Beto gives a card a link, earlier than what Ana did there out of his sight. He
/// hears the same, and reads the same afterwards, whether she did nothing, linked it or unlinked it.
#[test]
fn a_link_from_the_partner_doesnt_tell_whether_a_card_had_a_hidden_one() {
    let (mut a, b) = home("f131");
    let usd = json!({ "currency": "USD" });
    let dollars = joint_card(&a, "Dólares", usd);
    let secrets = ["SECRETA", "SECRETA dos"].map(|name| {
        let usd = json!({ "kind": "credit_card", "currency": "USD" });
        account_of(&a, &a.me(), name, "private", usd)
    });
    let none = joint_card(&a, "Tarjeta 0", json!({}));
    let hidden = joint_card(&a, "Tarjeta 1", json!({}));
    let ended = joint_card(&a, "Tarjeta 2", json!({ "linkedAccountId": secrets[1] }));
    exchange(&a, &b);
    a.set_now(a.now() + 5_000);
    set_link(&a, &hidden, Some(&secrets[0]));
    set_link(&a, &ended, None);
    assert_eq!(super::push(&a, &b), 0);

    let mut answers = Vec::new();
    for (n, card) in [none, hidden, ended].iter().enumerate() {
        let (mut hers, his) = (
            a.twin(&format!("f131-{n}-a")),
            b.twin(&format!("f131-{n}-b")),
        );
        set_link(&his, card, Some(&dollars));
        let given = json!([dollars, hlc_of(&his, card, "linked_account_id"), his.device]);
        if n > 0 {
            let hidden_change = hlc_of(&hers, card, "linked_account_id");
            assert!(given[1].as_u64().unwrap() < hidden_change, "his is earlier");
        }
        let (batch, _) = next(&his, &hers);
        answers.push(heard(&hers, &his, &batch));
        assert_eq!(link_of(&hers, card), json!(dollars), "{n}");
        assert_eq!(told_link(&hers, &his, card), given, "{n}");
        assert_eq!(super::push(&hers, &his), 0, "{n}");

        // She ends the one both see: he is told that, with its own date.
        hers.set_now(hers.now() + 9_000);
        set_link(&hers, card, None);
        let end = json!([null, hlc_of(&hers, card, "linked_account_id"), hers.device]);
        assert_eq!(told_link(&hers, &his, card), end, "{n}");
        exchange(&hers, &his);
        assert_eq!(link_of(&his, card), Value::Null, "{n}");
    }
    assert!(answers[0].is_ok(), "{:?}", answers[0]);
    assert_eq!(answers[1], answers[0]);
    assert_eq!(answers[2], answers[0]);
}

/// F95, DEC-793. By the app's own commands: Ana sees that hers was replaced and can put it back.
/// Beto's other changes of the card leave hers as it is.
#[test]
fn a_card_that_both_link_ends_with_the_partners_link_on_both() {
    let (mut a, mut b) = home("f95");
    let dollars = joint_card(&a, "Dólares", json!({ "currency": "USD" }));
    let usd = json!({ "kind": "credit_card", "currency": "USD" });
    let secret = account_of(&a, &a.me(), "SECRETA", "private", usd);
    let card = joint_card(&a, "Tarjeta", json!({ "linkedAccountId": secret }));
    exchange(&a, &b);
    b.tick();
    change(&b, &card, json!({ "name": "Visa" })).unwrap();
    exchange(&a, &b);
    assert_eq!(link_of(&a, &card), json!(secret), "he only renamed it");
    b.tick();
    change(
        &b,
        &card,
        json!({ "name": "Visa", "linkedAccountId": dollars }),
    )
    .unwrap();
    exchange(&a, &b);
    assert_eq!(
        [link_of(&a, &card), link_of(&b, &card)],
        [json!(dollars), json!(dollars)]
    );
    a.set_now(b.now() + 5_000);
    change(
        &a,
        &card,
        json!({ "name": "Visa", "linkedAccountId": secret }),
    )
    .unwrap();
    exchange(&a, &b);
    assert_eq!(
        [link_of(&a, &card), link_of(&b, &card)],
        [json!(secret), Value::Null]
    );
}

/// F131. A row goes whole: Beto's Mac repeats a link that Ana replaced, or ended, where he can't
/// see. It isn't a new one.
#[test]
fn a_link_that_comes_again_with_another_change_doesnt_replace_a_later_one() {
    for (n, ends) in [false, true].into_iter().enumerate() {
        let (mut a, mut b) = home(&format!("f131-again-{n}"));
        let usd = || json!({ "kind": "credit_card", "currency": "USD" });
        let dollars = account_of(&a, &a.me(), "Dólares", "shared_full", usd());
        let secret = account_of(&a, &a.me(), "SECRETA", "private", usd());
        let card = joint_card(&a, "Tarjeta", json!({}));
        exchange(&a, &b);
        b.tick();
        set_link(&b, &card, Some(&dollars));
        exchange(&a, &b);
        assert_eq!(link_of(&a, &card), json!(dollars));
        a.set_now(b.now() + 5_000);
        change(&a, &dollars, json!({ "visibility": "private" })).unwrap();
        let later = (!ends).then_some(secret.as_str());
        set_link(&a, &card, later);
        exchange(&a, &b);
        b.set_now(a.now() + 5_000);
        let sql = format!("UPDATE account SET name = 'Visa' WHERE id = '{card}'");
        b.forge("account", &card, &sql);
        exchange(&a, &b);
        let kept = a.ok("account_get", json!({ "id": card }))["account"].clone();
        assert_eq!(
            (&kept["name"], &kept["linkedAccountId"]),
            (&json!("Visa"), &json!(later))
        );
    }
}

/// F99, DEC-771. Every amount that is received has the limit, not only an entry's.
#[test]
fn a_budget_or_a_card_limit_over_the_limit_is_malformed() {
    let (a, b) = home("f99");
    let more = json!({ "kind": "credit_card", "creditLimit": clp("1000"), "statementDay": 20,
        "dueDay": 5 });
    let card = account_of(&b, &b.me(), "Tarjeta", "shared_full", more);
    b.budget("2026-11", &food(), "household", "50000");
    let line = b.text("SELECT id FROM budget_line");
    for (n, (id, field)) in [(&card, "credit_limit_minor"), (&line, "amount_minor")]
        .into_iter()
        .enumerate()
    {
        for (amount, is_taken) in [(MAX_AMOUNT_MINOR, true), (MAX_AMOUNT_MINOR + 1, false)] {
            let to = a.twin(&format!("f99-{n}-{is_taken}"));
            let answer = craft(&b, &to, |batch, _| {
                row(batch, id)["fields"][field][0] = json!(amount);
            });
            assert_eq!(
                answer.err(),
                (!is_taken).then_some(SyncError::Malformed),
                "{field}"
            );
        }
    }
}

/// F126. As with an entry: deleted, it adds nothing.
#[test]
fn a_deleted_budget_over_the_limit_is_taken() {
    let (a, b) = home("f126-budget");
    b.budget("2026-11", &food(), "household", "50000");
    let line = b.text("SELECT id FROM budget_line");
    let answer = craft(&b, &a, |batch, late| {
        let fields = &mut row(batch, &line)["fields"];
        fields["amount_minor"][0] = json!(MAX_AMOUNT_MINOR + 1);
        fields["deleted"] = json!([1, late, b.device]);
    });
    assert_eq!(answer.err(), None);
    assert_eq!(a.int("SELECT deleted FROM budget_line"), 1);
}

/// The account of a part decides for its leg and status: here a hidden part comes back with the
/// account it had before the move, beside a new description. By parts it would be on no account and
/// still confirmed.
#[test]
fn a_hidden_part_stays_whole_when_its_account_is_from_before_the_move() {
    let (mut a, b) = home("f01-before");
    let open = a.account("Corriente", "shared_full");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    let moved = part(&a, &entry, "account");
    let (mut before, _) = next(&a, &b);
    let before = row(&mut before, &moved)["fields"].clone();
    a.tick();
    a.edit(&entry, json!({ "accountId": secret }));
    exchange(&a, &b);
    let hidden = format!("SELECT leg, account_id, status FROM posting WHERE id = '{moved}'");
    let as_told = b.lines(&hidden);
    assert_eq!(get(&b, &entry)["isAccountHidden"], true);
    a.tick();
    a.edit(&entry, json!({ "description": "feria" }));
    let answer = craft(&a, &b, |batch, _| {
        for field in ["leg", "account_id", "status"] {
            row(batch, &moved)["fields"][field] = before[field].clone();
        }
    });
    assert_eq!(answer.err(), None);
    assert_eq!(b.lines(&hidden), as_told);
    assert_eq!(get(&b, &entry)["description"], "feria");
}

/// F92, left for part 2 (DEC-782, docs/05): the other Mac isn't told that an expense left an account
/// while it was private, not even once the account is shared again.
#[test]
fn what_is_not_sent_yet_an_expense_moved_while_its_account_was_private() {
    let (mut a, b) = home("f92");
    let open = a.account("Corriente", "shared_full");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &open, "20000", &a.halves());
    exchange(&a, &b);
    a.tick();
    change(&a, &open, json!({ "visibility": "private" })).unwrap();
    a.tick();
    a.edit(&entry, json!({ "accountId": secret }));
    a.tick();
    a.edit(&entry, json!({ "description": "feria" }));
    exchange(&a, &b);
    a.tick();
    change(&a, &open, json!({ "visibility": "shared_full" })).unwrap();
    exchange(&a, &b);
    assert_eq!(balance(&a, &open), "0");
    assert_eq!(balance(&b, &open), "-20000");
}

// ── What no honest app sends ──

/// X-767, F135. Each change adds up and reads well, so nothing else would stop it.
#[test]
fn a_change_of_a_field_that_no_command_changes_is_malformed() {
    let (a, b) = home("x767");
    let open = b.account("De Beto", "shared_full");
    let halves = split_expense(&b, &open, "9000", &b.halves());
    let with_friend = split_expense(&b, &open, "8000", &b.with_a_friend());
    let pets = b.category("Mascotas");
    b.budget("2026-11", &food(), "household", "50000");
    let rate = b.rate("2026-11-05", "950,12");
    plant_friend(&b, FRIEND);
    exchange(&a, &b);
    let line = b.text("SELECT id FROM budget_line");
    let share = |entry: &str, of: &str| {
        b.text(&format!(
            "SELECT id FROM entry_share WHERE entry_id = '{entry}' AND {of}"
        ))
    };
    let (ana, beto) = (a.me(), b.me());
    let hers = share(&halves, &format!("member_id = '{ana}'"));
    let his = share(&halves, &format!("member_id = '{beto}'"));
    let beside_a_friend = share(&with_friend, "member_id IS NOT NULL");
    let friends = share(&with_friend, "participant_id IS NOT NULL");
    let set = |table: &'static str, id: &str, set: &str| {
        let sql = format!("UPDATE {table} SET {set} WHERE id = '{id}'");
        (table, id.to_owned(), sql)
    };
    let cases = [
        (
            "share-member",
            vec![set(
                "entry_share",
                &beside_a_friend,
                &format!("member_id = '{ana}'"),
            )],
        ),
        (
            "share-friend",
            vec![set(
                "entry_share",
                &friends,
                &format!("participant_id = '{FRIEND}'"),
            )],
        ),
        (
            "share-amount",
            vec![
                set("entry_share", &hers, "amount_minor = amount_minor + 100"),
                set("entry_share", &his, "amount_minor = amount_minor - 100"),
            ],
        ),
        (
            "share-currency",
            vec![
                set("entry_share", &hers, "currency_code = 'USD'"),
                set("entry_share", &his, "currency_code = 'USD'"),
            ],
        ),
        (
            "budget-month",
            vec![set("budget_line", &line, "period = '2026-12'")],
        ),
        (
            // The category may change (a merge of two moves it), and takes nothing else with it.
            "budget-month-and-category",
            vec![set(
                "budget_line",
                &line,
                &format!("period = '2026-12', category_id = '{pets}'"),
            )],
        ),
        (
            "budget-currency",
            vec![set("budget_line", &line, "currency_code = 'USD'")],
        ),
        (
            "budget-currency-and-amount",
            vec![set(
                "budget_line",
                &line,
                "currency_code = 'USD', amount_minor = 60000",
            )],
        ),
        (
            "rate-base",
            vec![set("fx_rate", &rate, "base_code = 'EUR'")],
        ),
        (
            "rate-quote",
            vec![set("fx_rate", &rate, "quote_code = 'EUR'")],
        ),
        (
            "rate-date",
            vec![set("fx_rate", &rate, "rate_date = '2026-11-06'")],
        ),
        (
            "category-seed",
            vec![set("category", &food(), "seed_key = 'expense.otra'")],
        ),
    ];
    let mut taken = Vec::new();
    for (what, writes) in cases {
        let (from, to) = (
            b.twin(&format!("x767-from-{what}")),
            a.twin(&format!("x767-to-{what}")),
        );
        for (table, id, sql) in writes {
            from.forge(table, &id, &sql);
        }
        let before = to.everything();
        let answer = try_push(&from, &to);
        if answer != Err(SyncError::Malformed) || to.everything() != before {
            taken.push((what, answer));
        }
    }
    assert!(taken.is_empty(), "{taken:?}");

    // An honest database doesn't send these two, so the bytes say them.
    let from = b.twin("x767-from-scope");
    from.budget("2026-11", &food(), "household", "60000");
    let answer = craft(&from, &a, |batch, late| {
        let fields = &mut row(batch, &line)["fields"];
        fields["scope"] = json!(["personal", late, from.device]);
        fields["member_id"] = json!([beto, late, from.device]);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
    b.ok(
        "member_update",
        json!({ "input": { "id": beto, "displayName": "Beto dos" } }),
    );
    let answer = craft(&b, &a, |batch, late| {
        let other = "0190d000-0000-7000-8000-0000000000c1";
        row(batch, &beto)["fields"]["household_id"] = json!([other, late, b.device]);
    });
    assert_eq!(answer, Err(SyncError::Malformed));
}

/// F136. Not here, private, or one of which only the balance is seen: the same answer, and the rest
/// of the card arrives. Also of a card that is new.
#[test]
fn a_link_to_an_account_its_sender_may_not_see_is_left_out() {
    let (a, mut b) = home("f136");
    let section = |name: &str, visibility: &str| {
        let usd = json!({ "kind": "credit_card", "currency": "USD" });
        account_of(&a, &a.me(), name, visibility, usd)
    };
    let nowhere = "0190d000-0000-7000-8000-00000000dead".to_owned();
    let unseen = [
        nowhere,
        section("SECRETA", "private"),
        section("De Ana", "shared_summary"),
    ];
    let seen = section("Dólares", "shared_full");
    let card = joint_card(&a, "Tarjeta", json!({}));
    exchange(&a, &b);
    b.tick();
    change(&b, &card, json!({ "name": "Visa" })).unwrap();
    let new = joint_card(&b, "Nueva", json!({}));
    let ask = |of: &str, link: &str| {
        let to = a.twin(&format!("f136-{link}"));
        let (mut batch, late) = next(&b, &to);
        row(&mut batch, of)["fields"]["linked_account_id"] = json!([link, late, b.device]);
        let answer = heard(&to, &b, &batch);
        let name = |id: &str| to.ok("account_get", json!({ "id": id }))["account"]["name"].clone();
        assert_eq!([name(&card), name(&new)], [json!("Visa"), json!("Nueva")]);
        assert_eq!(super::push(&to, &b), 0);
        (answer, link_of(&to, of))
    };
    for of in [&card, &new] {
        let answers = unseen.each_ref().map(|link| ask(of, link));
        assert!(answers[0].0.is_ok(), "{:?}", answers[0]);
        assert_eq!(answers[0].1, Value::Null);
        assert_eq!(answers[1], answers[0]);
        assert_eq!(answers[2], answers[0]);
        assert_eq!(ask(of, &seen).1, json!(seen));
    }
}

/// F137. Deleted, it was taken whatever its amount. Restored, it counts again.
#[test]
fn restoring_an_amount_over_the_limit_is_refused() {
    for (amount, refusal) in [
        (MAX_AMOUNT_MINOR, None),
        (MAX_AMOUNT_MINOR + 1, Some(ErrorCode::Validation)),
    ] {
        let (a, b) = home(&format!("f137-{}", refusal.is_some()));
        let account = b.account("Corriente", "shared_full");
        let entry = b.spend(&account, &food(), "1000", "pan");
        let (paid, category) = (part(&b, &entry, "account"), part(&b, &entry, "category"));
        let answer = craft(&b, &a, |batch, late| {
            row(batch, &paid)["fields"]["amount_minor"][0] = json!(-amount);
            row(batch, &category)["fields"]["amount_minor"][0] = json!(amount);
            row(batch, &entry)["fields"]["deleted"] = json!([1, late, b.device]);
        });
        assert_eq!(answer.err(), None);
        let is_refused = refusal.is_some();
        assert_eq!(code(a.call("tx_restore", json!({ "id": entry }))), refusal);
        assert_eq!(get(&a, &entry)["deleted"], is_refused);
    }
}

/// F140, F35. The app has no command that reconciles yet.
#[test]
fn the_partners_words_get_one_answer_whether_or_not_the_hidden_side_is_reconciled() {
    let (a, mut b) = home("f140");
    let secret = a.account("SECRETA", "private");
    let entry = split_expense(&a, &secret, "20000", &a.halves());
    exchange(&a, &b);
    let macs = [a.twin("f140-open"), a.twin("f140-reconciled")];
    let leg = part(&a, &entry, "account");
    macs[1].exec(&format!(
        "INSERT INTO reconciliation (id, account_id, statement_date, statement_balance_minor, \
             status, hlc, hlc_device) VALUES ('r', '{secret}', '2026-11-30', -20000, 'balanced', 0, ''); \
         UPDATE posting SET status = 'reconciled', reconciliation_id = 'r' WHERE id = '{leg}';"
    ));
    b.tick();
    b.ok(
        "tx_edit_details",
        details(&b, &entry, json!({ "description": "feria" })),
    );
    let (batch, _) = next(&b, &macs[0]);
    let answers = macs.each_ref().map(|mac| heard(mac, &b, &batch));
    assert!(answers[0].is_ok(), "{:?}", answers[0]);
    assert_eq!(answers[1], answers[0]);
    for mac in &macs {
        assert_eq!(get(mac, &entry)["description"], "feria");
        assert_eq!(super::push(mac, &b), 0);
    }
    let status = format!("SELECT status FROM posting WHERE id = '{leg}'");
    assert_eq!(macs[1].text(&status), "reconciled");
}

/// X-772, F100. Whatever is left out or stops a sync says why, and never of which row.
#[test]
fn the_log_names_the_rule_and_no_id() {
    let log = super::info_log("sync-log-no-ids", || {
        let (a, b) = home("log-over");
        let account = a.account("Corriente", "shared_full");
        let entry = a.spend(&account, &food(), "1000", "pan");
        set_amount(&a, &entry, MAX_AMOUNT_MINOR + 1);
        assert_eq!(try_push(&a, &b).err(), None);

        let (a, b) = home("log-budget");
        let line = "0190d000-0000-7000-8000-0000000000b1";
        let sql = format!(
            "INSERT INTO budget_line (id, period, category_id, scope, member_id, amount_minor, \
             currency_code, hlc, hlc_device) VALUES ('{line}', '2026-11', '{}', 'personal', \
             '{}', 30000, 'CLP', 0, '')",
            food(),
            a.me()
        );
        b.forge("budget_line", line, &sql);
        assert_eq!(try_push(&b, &a).err(), None);

        // The partner hasn't heard that the account was hidden.
        let (a, mut b) = home("log-hidden");
        let open = a.account("Corriente", "shared_full");
        let empty = a.account("Vista", "shared_full");
        let shared = split_expense(&a, &open, "20000", &a.halves());
        exchange(&a, &b);
        for account in [&open, &empty] {
            change(&a, account, json!({ "visibility": "private" })).unwrap();
        }
        b.tick();
        let (opening, money, whose) = (
            b.twin("log-hidden-opening"),
            b.twin("log-hidden-money"),
            b.twin("log-hidden-whose"),
        );
        change(&opening, &empty, with_opening("700")).unwrap();
        money.edit(&shared, json!({ "amount": clp("30000") }));
        let sql = format!("UPDATE account SET visibility = 'shared_summary' WHERE id = '{open}'");
        whose.forge("account", &open, &sql);
        for (n, from) in [&opening, &money, &whose].into_iter().enumerate() {
            let answer = try_push(from, &a.twin(&format!("log-hidden-{n}")));
            assert_eq!(answer.err(), None, "{n}");
        }

        let (a, b) = home("log-lost");
        let theirs = b.account("De Beto", "shared_full");
        exchange(&a, &b);
        let entry = split_expense(&a, &theirs, "9000", &a.halves());
        let leg = part(&a, &entry, "account");
        let answer = craft(&a, &b, |batch, _| {
            let fields = &mut row(batch, &leg)["fields"];
            fields["leg"] = json!(["hidden"]);
            fields["account_id"] = json!([null]);
            fields["status"] = json!([null]);
        });
        assert_eq!(answer, Ok(0));

        let (a, b) = home("log-large");
        let account = a.account("Corriente", "shared_full");
        super::large_entry(&a, &account, MAX_BATCH_BYTES * 5 / 4);
        let refused = a.engine.next_batch(&b.peer(), &b.hello_for(&a)).err();
        assert!(matches!(refused, Some(SyncError::TooLarge { .. })));

        let (a, b) = home("log-name");
        a.category("Mascotas");
        b.category("Mascotas");
        assert_eq!(try_push(&b, &a), Err(SyncError::Storage));

        let (a, b) = home("log-rule");
        let household = b.text("SELECT id FROM household");
        let sql =
            format!("UPDATE household SET base_currency_code = 'USD' WHERE id = '{household}'");
        b.forge("household", &household, &sql);
        assert_eq!(try_push(&b, &a), Err(SyncError::Malformed));
    });
    for said in [
        "over the limit of an amount",
        "only its member's own Mac changes a budget",
        "an opening balance of an account not shared",
        "only the Mac with the account changes its money",
        "only its owner changes who sees an account",
        "an account of this Mac's member is missing",
        "too large to send",
        "UNIQUE constraint failed",
        "a field that no command changes",
    ] {
        assert!(log.contains(said), "{said}\n{log}");
    }
    let is_id = |word: &&str| word.len() == 36 && word.matches('-').count() == 4;
    let words = log.split(|c: char| !c.is_ascii_hexdigit() && c != '-');
    let ids: Vec<&str> = words.filter(is_id).collect();
    assert_eq!(ids, Vec::<&str>::new(), "{log}");
}

/// X-774, DEC-1712. A payment from before the limit stays here. The share it closed goes as open,
/// and nothing waits for it. Deleted and recorded again, it closes the share on both Macs.
#[test]
fn a_payment_over_the_limit_that_closed_a_share_stops_nothing() {
    for has_expense in [false, true] {
        let (mut a, b) = home(&format!("x774-{has_expense}"));
        let account = a.account("Corriente", "shared_full");
        let entry = split_expense(&a, &account, "9000", &with_everyone(&a, "Caro"));
        if has_expense {
            exchange(&a, &b);
            a.tick();
        }
        let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
        let pay = |a: &Mac| {
            let input = json!({ "participantId": friend_id(a, "Caro"), "shareIds": [share],
                "toAccountId": account, "date": "2026-11-25" });
            a.ok("reimbursement_create", json!({ "input": input }));
            a.text(&format!(
                "SELECT settled_entry_id FROM entry_share WHERE id = '{share}'"
            ))
        };
        let paid = pay(&a);
        set_amount(&a, &paid, MAX_AMOUNT_MINOR + 1);
        let closed_by = format!(
            "SELECT ifnull(settled_entry_id, 'open') FROM entry_share WHERE id = '{share}'"
        );
        let arrived = format!("SELECT count(*) FROM journal_entry WHERE id = '{paid}'");

        // The closing change is the last one of this Mac. What it says it has sent covers it, or
        // the partner's next hello would look like that of a database put back.
        exchange(&a, &b);
        assert_eq!((b.text(&closed_by), b.int(&arrived)), ("open".into(), 0));

        // More than one batch, all of it after that change.
        a.tick();
        let later = MAX_BATCH_ROWS as u64 / 3 + 20;
        spend_many(&a, &account, 0..later, "", false);
        exchange(&a, &b);
        let entries = "SELECT count(*) FROM journal_entry WHERE deleted = 0";
        assert_eq!(b.int(entries), a.int(entries) - 1);

        // The expense goes again, and still names no payment that isn't there.
        a.tick();
        a.ok(
            "tx_edit_details",
            details(&a, &entry, json!({ "description": "feria" })),
        );
        exchange(&a, &b);
        assert_eq!(get(&b, &entry)["description"], "feria");
        assert_eq!(b.text(&closed_by), "open");

        a.tick();
        a.delete(&paid);
        exchange(&a, &b);
        a.tick();
        let again = pay(&a);
        exchange(&a, &b);
        assert_eq!(b.text(&closed_by), again);
        assert_eq!(b.shared(), a.shared());
    }
}
