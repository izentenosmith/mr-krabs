//! What changed since the user decided, and what Commit leaves for undo (REQ-512): what the
//! teardown of Commit found, over criteria 8 to 22 of its brief.

use pretty_assertions::assert_eq;

use super::commit::{conversion, done, expense};
use super::edits::{NAMES, salary};
use super::*;

const KIOSK: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n";
const TWO: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n12/11/2026;FERIA;-7.000\n";

pub(super) fn new_in(category: &str) -> Value {
    json!({ "choice": { "type": "create" }, "categoryId": category })
}
fn archive(env: &mut Env, category: &str) {
    let input = json!({ "id": category, "archived": true });
    env.ok("category_archive", json!({ "input": input }));
}
impl Env {
    fn changes(&self) -> Vec<String> {
        self.lines(
            "SELECT unit || ' ' || entity || ' ' || field || ' ' || old_json || ' ' || new_json
                 FROM import_change WHERE op = 'updated' ORDER BY batch_id, seq",
        )
    }
}

// ───────────────────────────── a match that came later ─────────────────────────────

#[test]
fn c15_a_line_the_user_decided_is_not_recorded_again_from_another_file() {
    let cuota = "Fecha;Detalle;Monto;Cuota\n02/11/2026;REFRIGERADOR;-20.000;02/06\n";
    let first_cuota = "Fecha;Detalle;Monto;Cuota\n02/11/2026;TELEVISOR;-20.000;01/06\n";
    for (account, csv, choice) in [
        ("checking", KIOSK, json!({ "type": "create" })),
        ("card", cuota, json!({ "type": "installment_rest" })),
        (
            "card",
            first_cuota,
            json!({ "type": "installment_purchase" }),
        ),
        (
            "checking",
            KIOSK,
            json!({ "type": "transfer", "accountId": null }),
        ),
    ] {
        let kind = text(&choice["type"]);
        let mut env = Env::new(&format!("commit-15-{kind}"));
        let mut patch = json!({ "choice": choice, "categoryId": food() });
        if kind == "transfer" {
            patch = json!({ "choice": { "type": "transfer",
                                        "accountId": env.accounts["savings"] } });
        }
        let first = env.stage_csv("uno.csv", account, csv);
        env.change(&first, &[2], patch.clone());
        let second = env.stage_csv("dos.csv", account, csv);
        env.change(&second, &[2], patch.clone());
        env.record(&first);
        let row = env.row(&second, 2);
        assert_eq!(
            json!([row["decision"], row["pendingReason"], row["seenBefore"]]),
            json!(["pending", "choose_match", "imported"]),
            "{kind}"
        );
        assert_eq!(env.get(&second)["canCommit"], false);
        // Nothing decides it again but the user, who may still want it twice.
        env.stage_csv("otro.csv", "savings", TWO);
        assert_eq!(env.row(&second, 2)["decision"], "pending", "{kind}");
        env.change(&second, &[2], patch);
        env.stage_csv("mas.csv", "savings", TWO);
        assert_eq!(done(&env.record(&second)), json!([1, 0, 0]), "{kind}");
    }
}

#[test]
fn c13_a_match_found_between_two_commits_is_asked_about() {
    let mut env = Env::new("commit-13-between");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    let other = env.stage_csv("otro.csv", "savings", TWO);
    env.change(&batch, &[2], new_in(&food()));
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    // Discarding another review matches this one too, and nobody has seen it since.
    env.ok("import_discard", json!({ "id": other["id"] }));
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["pending", "choose_match"]));
    env.change(&batch, &[2], new_in(&food()));
    assert_eq!(done(&env.record(&batch)), json!([1, 0, 0]));
}

#[test]
fn c13_both_sides_of_a_transfer_wait_when_one_may_be_recorded() {
    let mut env = Env::new("commit-13-pair");
    let from = env.stage_csv("nov.csv", "checking", KIOSK);
    let deposit = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let to = env.stage_csv("ahorro.csv", "savings", deposit);
    let side = env.row(&to, 2)["id"].clone();
    let pair = json!({ "type": "transfer", "accountId": env.accounts["savings"], "rowId": side });
    env.choose(&from, 2, pair);
    // Too far from the deposit to be anything to it.
    env.spend("checking", "2026-11-08", "Kiosco", 5_000);
    env.stage_csv("otro.csv", "card", KIOSK);
    let waits = json!(["pending", "choose_match"]);
    assert_eq!(decision(&env.row(&from, 2)), waits);
    let other = env.row(&to, 2);
    assert_eq!(
        json!([other["decision"], other["pairedRowId"]]),
        json!(["pending", null])
    );
}

/// The bank's other file words it another way, a day later.
#[test]
fn c13_a_line_another_import_recorded_with_other_words_is_asked_about() {
    let later = "Fecha;Detalle;Monto\n11/11/2026;COMPRA KIOSCO;-5.000\n";
    let mut env = Env::new("commit-13-words");
    let first = env.stage_csv("uno.csv", "checking", KIOSK);
    let second = env.stage_csv("dos.csv", "checking", later);
    env.change(&first, &[2], new_in(&food()));
    env.change(&second, &[2], new_in(&food()));
    env.record(&first);
    let waits = json!(["pending", "choose_match"]);
    assert_eq!(decision(&env.row(&second, 2)), waits);
    env.change(&second, &[2], new_in(&food()));
    assert_eq!(done(&env.record(&second)), json!([1, 0, 0]));
}

#[test]
fn c13_a_match_that_two_rows_fit_is_asked_about_once() {
    let mut env = Env::new("commit-13-left");
    env.category_rule("kiosco");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n10/11/2026;OTRO;-5.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.change(&batch, &[3], new_in(&food()));
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    env.stage_csv("otro.csv", "savings", TWO);
    let decisions = |env: &mut Env| [2, 3].map(|line| env.row(&batch, line)["decision"].clone());
    // It may be either, whichever the app gives it to.
    assert_eq!(decisions(&mut env), ["merge", "pending"]);
    env.change(&batch, &[3], new_in(&food()));
    env.change(&batch, &[2], new_in(&food()));
    assert_eq!(decisions(&mut env), ["create", "create"]);
}

/// Two purchases that are the same, and a third one recorded by hand.
#[test]
fn c13_a_match_the_user_said_no_to_is_not_asked_about_again() {
    let mut env = Env::new("commit-13-no");
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    let line = "10/11/2026;KIOSCO;-5.000\n";
    let csv = format!("Fecha;Detalle;Monto\n{line}{line}12/11/2026;FERIA;-7.000\n");
    let batch = env.stage_csv("nov.csv", "checking", &csv);
    for line in [2, 3, 4] {
        env.change(&batch, &[line], new_in(&food()));
    }
    env.change(&batch, &[4], json!({ "memo": "verduras" }));
    assert_eq!(done(&env.record(&batch)), json!([3, 0, 0]));
}

#[test]
fn c15_a_line_two_other_imports_recorded_is_asked_about_each_time() {
    let mut env = Env::new("commit-15-third");
    let names = ["uno.csv", "dos.csv", "tres.csv"];
    let batches = names.map(|name| env.stage_csv(name, "checking", KIOSK));
    env.change(&batches[0], &[2], new_in(&food()));
    env.record(&batches[0]);
    for batch in &batches[1..] {
        env.change(batch, &[2], new_in(&food()));
    }
    env.record(&batches[1]);
    assert_eq!(env.row(&batches[2], 2)["decision"], "pending");
}

/// A movement above the titles, in a file that is under review twice.
#[test]
fn c15_a_line_set_aside_is_not_recorded_again_either() {
    let mut env = Env::new("commit-15-aside");
    let batches = ["uno.csv", "dos.csv"].map(|name| env.stage_csv(name, "checking", KIOSK));
    // As the reader leaves one: skipped, and never matched.
    env.sql(
        "UPDATE import_row SET is_set_aside = 1, decision = 'skip', line_key = NULL;
         DELETE FROM import_row_candidate;",
    );
    env.change(&batches[0], &[2], new_in(&food()));
    env.record(&batches[0]);
    env.change(&batches[1], &[2], new_in(&food()));
    let row = env.row(&batches[1], 2);
    assert_eq!(
        json!([row["decision"], row["seenBefore"]]),
        json!(["pending", "imported"])
    );
}

#[test]
fn c15_a_line_already_imported_is_recorded_when_the_user_says_so() {
    let mut env = Env::new("commit-15-again");
    let first = env.stage_csv("uno.csv", "checking", KIOSK);
    env.change(&first, &[2], new_in(&food()));
    env.record(&first);
    let second = env.stage_csv("dos.csv", "checking", KIOSK);
    assert_eq!(env.row(&second, 2)["decision"], "skip");
    env.change(&second, &[2], new_in(&food()));
    assert_eq!(done(&env.record(&second)), json!([1, 0, 0]));
}

#[test]
fn c13_every_row_that_needs_the_user_goes_back_at_once() {
    let mut env = Env::new("commit-13-both");
    let batch = env.stage_csv("nov.csv", "checking", TWO);
    env.change(&batch, &[2], new_in(&food()));
    env.change(&batch, &[3], new_in(&pharmacy()));
    archive(&mut env, &pharmacy());
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    assert_eq!(env.sent_back(&batch), [2, 3]);
    assert_eq!(env.row(&batch, 2)["pendingReason"], "choose_match");
}

#[test]
fn c13_what_joins_or_is_only_like_another_line_does_not_go_back() {
    let mut env = Env::new("commit-13-merge");
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    let entry = env.row(&batch, 2)["matchedEntryId"].clone();
    env.choose(&batch, 2, json!({ "type": "merge", "entryId": entry }));
    // One more that is the same: the user already said which one it is.
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    assert_eq!(done(&env.record(&batch)), json!([0, 1, 0]));
}

// ───────────────────────────── what a row uses ─────────────────────────────

#[test]
fn c14_a_match_the_user_chose_goes_back_when_it_changes() {
    let mut env = Env::new("commit-14-chosen");
    let entry = env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    env.choose(&batch, 2, json!({ "type": "merge", "entryId": entry }));
    let input = expense(&env, "checking", "2026-11-10", "Kiosco", 9_000);
    env.ok("tx_update", json!({ "id": entry, "input": input }));
    assert_eq!(env.sent_back(&batch), [2]);
}

#[test]
fn c14_a_transfer_to_an_archived_account_waits_until_it_is_back() {
    let mut env = Env::new("commit-14-pair");
    let from = env.stage_csv("nov.csv", "checking", TWO);
    let deposit = "Fecha;Detalle;Monto\n10/11/2026;ABONO;5.000\n";
    let to = env.stage_csv("ahorro.csv", "savings", deposit);
    assert_eq!(env.row(&from, 2)["decision"], "transfer");
    env.change(&from, &[3], new_in(&food()));
    let savings = json!({ "id": env.accounts["savings"] });
    env.ok("account_archive", savings.clone());
    assert_eq!(env.sent_back(&from), [2]);
    let waits = json!(["pending", "account_missing"]);
    assert_eq!(decision(&env.row(&from, 2)), waits);
    // Its other side too, in the other review.
    assert_eq!(env.row(&to, 2)["decision"], "pending");
    assert_eq!(env.row(&to, 2)["pairedRowId"], Value::Null);
    // Matching again doesn't propose what can't be recorded.
    env.change(&from, &[3], json!({ "memo": "verduras" }));
    assert_eq!(decision(&env.row(&from, 2)), waits);
    env.ok("account_unarchive", savings);
    assert_eq!(env.row(&from, 2)["decision"], "transfer");
    env.record(&from);
}

#[test]
fn c14_the_category_of_an_item_or_of_the_interest_archived_goes_back() {
    let mut env = Env::new("commit-14-item-category");
    env.bill("checking", &Value::Null);
    let rent = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";
    let batch = env.stage_csv("nov.csv", "checking", rent);
    assert_eq!(env.get(&batch)["canCommit"], true);
    archive(&mut env, &housing());
    assert_eq!(env.sent_back(&batch), [2]);

    let mut env = Env::new("commit-14-interest");
    let csv = "Fecha;Detalle;Monto;Cuota\n02/11/2026;SOFA;-10.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let price = json!({ "categoryId": food(), "cashPrice": "27.000" });
    env.change(&batch, &[2], price);
    env.change(&batch, &[2], json!({ "interestCategoryId": pharmacy() }));
    archive(&mut env, &pharmacy());
    assert_eq!(env.sent_back(&batch), [2]);
}

// ───────────────────────────── what a row took from its item (N-549, N-550) ─────────────────────────────

const RENT: &str = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";

/// A review with a row that pays a shared bill, and the bill.
fn paying(env: &mut Env) -> (Value, Value) {
    env.own("mine", "checking", "shared_full");
    let split = env.household();
    let item = env.bill("mine", &split);
    (env.stage_csv("nov.csv", "mine", RENT), item)
}

#[test]
fn c10_a_row_follows_the_category_its_item_had_into_another() {
    let mut env = Env::new("commit-10-merged");
    let (batch, item) = paying(&mut env);
    change_item(&mut env, &item);
    // Only the row has it now.
    let alone = env.refused("category_delete", json!({ "input": { "id": housing() } }));
    assert_eq!(field_of(&alone), ["mergeIntoId"]);
    let merge = json!({ "id": housing(), "mergeIntoId": pharmacy() });
    env.ok("category_delete", json!({ "input": merge }));
    assert_eq!(taken(&env.row(&batch, 2)), json!([pharmacy(), 2, true]));
    env.record(&batch);
    assert_eq!(env.tx_at(&batch, 2)["categoryId"], json!(pharmacy()));
}

#[test]
fn c10_a_row_sent_back_takes_its_item_as_it_is_then() {
    let mut env = Env::new("commit-10-back");
    let (batch, item) = paying(&mut env);
    archive(&mut env, &housing());
    assert_eq!(env.sent_back(&batch), [2]);
    change_item(&mut env, &item);
    let again = json!({ "type": "create", "recurringRuleId": item["id"] });
    env.choose(&batch, 2, again);
    assert_eq!(taken(&env.row(&batch, 2)), json!([food(), null, true]));
}

/// A review of two lines: the first pays a shared bill, and what it took can't be read.
fn damaged(env: &mut Env) -> (Value, Value) {
    let (other, item) = paying(env);
    env.ok("import_discard", json!({ "id": other["id"] }));
    let csv = RENT.to_owned() + "12/11/2026;FERIA;-7.000\n";
    let batch = env.stage_csv("dic.csv", "mine", &csv);
    env.change(&batch, &[3], new_in(&food()));
    env.sql("UPDATE import_row SET item_json = '{\"ruleId\":' WHERE item_json IS NOT NULL");
    (batch, item)
}

#[test]
fn c10_a_damaged_row_stops_no_other_review() {
    let mut env = Env::new("commit-10-damaged-other");
    damaged(&mut env);
    let other = env.stage_csv("otro.csv", "savings", KIOSK);
    env.change(&other, &[2], new_in(&food()));
    assert_eq!(done(&env.record(&other)), json!([1, 0, 0]));
}

#[test]
fn c10_a_damaged_row_can_be_seen_and_discarded() {
    let mut env = Env::new("commit-10-damaged-seen");
    let (batch, _) = damaged(&mut env);
    assert_eq!(env.get(&batch)["canCommit"], false);
    // Not with what the item has now, which nobody was shown.
    let row = env.row(&batch, 2);
    assert_eq!(taken(&row), json!([null, null, true]));
    assert_eq!(decision(&row), json!(["pending", "category_missing"]));
    env.ok("import_discard", json!({ "id": batch["id"] }));
}

#[test]
fn c10_a_damaged_row_goes_back_and_the_rest_of_its_review_stays() {
    for has_own_category in [false, true] {
        let mut env = Env::new(&format!("commit-10-damaged-{has_own_category}"));
        let (batch, item) = damaged(&mut env);
        if has_own_category {
            // Only its split is missing now, so nothing else says that it must be decided.
            env.sql(&format!(
                "UPDATE import_row SET category_id = '{}', category_source = 'user'
                     WHERE item_json IS NOT NULL",
                food()
            ));
            assert_eq!(env.sent_back(&batch), [2]);
        } else {
            env.change(&batch, &[3], json!({ "memo": "verduras" }));
        }
        assert_eq!(env.row(&batch, 2)["decision"], "pending");
        assert_eq!(env.row(&batch, 3)["decision"], "create");
        let again = json!({ "type": "create", "recurringRuleId": item["id"] });
        let row = env.choose(&batch, 2, again);
        assert_eq!(taken(&row)[1], 2);
        assert_eq!(done(&env.record(&batch)), json!([2, 0, 0]));
    }
}

/// The bill with another category, and no longer shared.
fn change_item(env: &mut Env, item: &Value) {
    let input = json!({ "id": item["id"], "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["mine"],
            "categoryId": food() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "split": null,
        "amount": { "mode": "exact", "amount": clp(400_000) } });
    env.ok("recurring_upsert", json!({ "input": input }));
}
/// Its category, how many share it, and whether it pays an item.
fn taken(row: &Value) -> Value {
    let parts = row["split"]["parts"].as_array().map(Vec::len);
    json!([row["categoryId"], parts, row["recurringRuleId"].is_string()])
}

#[test]
fn c10_what_a_row_took_from_its_item_is_what_is_recorded() {
    for is_matched_again in [false, true] {
        let mut env = Env::new(&format!("commit-10-taken-{is_matched_again}"));
        let (batch, item) = paying(&mut env);
        let shown = json!([housing(), 2, true]);
        assert_eq!(taken(&env.row(&batch, 2)), shown);
        change_item(&mut env, &item);
        if is_matched_again {
            env.stage_csv("otro.csv", "savings", KIOSK);
        }
        assert_eq!(taken(&env.row(&batch, 2)), shown);
        assert_eq!(done(&env.record(&batch)), json!([1, 0, 0]));
        let tx = env.tx_at(&batch, 2);
        assert_eq!(
            json!([
                tx["categoryId"],
                array(&tx["split"]["shares"]).len(),
                tx["recurringRuleId"]
            ]),
            json!([housing(), 2, item["id"]])
        );
        let kept = "SELECT id FROM import_row WHERE item_json IS NOT NULL";
        assert_eq!(env.lines(kept), Vec::<String>::new());
    }
}

#[test]
fn c10_a_row_takes_its_item_again_when_it_starts_again_or_pays_it_anew() {
    let now = json!([food(), null, true]);
    let mut env = Env::new("commit-10-corrected");
    let (other, item) = paying(&mut env);
    env.ok("import_discard", json!({ "id": other["id"] }));
    let csv = KIOSK.to_owned() + "ayer;ARRIENDO;-400.000\n12/11/2026;FERIA;-7.000\n";
    let batch = env.stage_csv("dic.csv", "mine", &csv);
    env.change(&batch, &[3], json!({ "date": "2026-11-05" }));
    assert_eq!(taken(&env.row(&batch, 3))[0], json!(housing()));
    change_item(&mut env, &item);
    env.change(&batch, &[3], json!({ "date": "2026-11-06" }));
    assert_eq!(taken(&env.row(&batch, 3)), now);

    let mut env = Env::new("commit-10-anew");
    let (batch, item) = paying(&mut env);
    change_item(&mut env, &item);
    env.choose(&batch, 2, json!({ "type": "skip" }));
    env.choose(&batch, 2, json!({ "type": "restore" }));
    assert_eq!(taken(&env.row(&batch, 2)), now);

    // One of a review from before this was kept.
    let mut env = Env::new("commit-10-none");
    let (batch, item) = paying(&mut env);
    env.sql("UPDATE import_row SET item_json = NULL");
    change_item(&mut env, &item);
    assert_eq!(taken(&env.row(&batch, 2)), now);
    env.record(&batch);
    assert_eq!(env.tx_at(&batch, 2)["categoryId"], json!(food()));
}

#[test]
fn c14_the_archived_category_of_an_item_is_not_replaced_by_a_rules() {
    let mut env = Env::new("commit-14-rule");
    env.category_rule("arriendo");
    let (batch, _) = paying(&mut env);
    archive(&mut env, &housing());
    let row = env.row(&batch, 2);
    assert_eq!(decision(&row), json!(["pending", "category_missing"]));
    assert_eq!(row["categoryId"], Value::Null);
    assert_eq!(env.sent_back(&batch), [2]);
}

/// The account becomes the household's.
fn leave_to_all(env: &mut Env) {
    let input = json!({ "name": "mine", "kind": "checking", "currency": "CLP",
                        "scope": "household", "visibility": "shared_full" });
    let input = json!({ "id": env.accounts["mine"], "input": input });
    env.ok("account_update", input);
}

#[test]
fn c14_a_split_goes_back_when_the_account_is_nobodys_now() {
    for whose in ["item", "row", "account"] {
        let mut env = Env::new(&format!("commit-14-owner-{whose}"));
        let batch = if whose == "item" {
            paying(&mut env).0
        } else {
            env.own("mine", "checking", "shared_full");
            let split = env.household();
            let mut batch = env.stage_csv("nov.csv", "mine", KIOSK);
            env.change(&batch, &[2], new_in(&food()));
            if whose == "row" {
                env.share(&batch, &[2], &split);
            } else {
                env.share_usually(&batch, &split, true);
                env.ok("import_discard", json!({ "id": batch["id"] }));
                batch = env.stage_csv("dic.csv", "mine", KIOSK);
                env.change(&batch, &[2], new_in(&food()));
            }
            batch
        };
        assert!(env.row(&batch, 2)["split"].is_object(), "{whose}");
        leave_to_all(&mut env);
        assert_eq!(env.sent_back(&batch), [2], "{whose}");
        // The user sees it without a split, and may record it so.
        assert_eq!(env.row(&batch, 2)["split"], Value::Null);
        let parts = "SELECT row_id FROM import_row_share";
        assert_eq!(env.lines(parts), Vec::<String>::new());
        env.change(&batch, &[2], new_in(&food()));
        assert_eq!(done(&env.record(&batch)), json!([1, 0, 0]), "{whose}");
        assert_eq!(env.tx_at(&batch, 2)["split"], Value::Null);
    }
}

#[test]
fn c14_a_split_the_row_does_not_use_sends_nothing_back() {
    // The item's, whose account was nobody's already.
    let mut env = Env::new("commit-14-unused-item");
    let (batch, _) = paying(&mut env);
    env.ok("import_discard", json!({ "id": batch["id"] }));
    leave_to_all(&mut env);
    let batch = env.stage_csv("dic.csv", "mine", RENT);
    assert_eq!(env.row(&batch, 2)["split"], Value::Null);
    assert_eq!(done(&env.record(&batch)), json!([1, 0, 0]));

    // One kept aside by a transfer, or dropped when the money came in.
    for is_transfer in [true, false] {
        let mut env = Env::new(&format!("commit-14-unused-{is_transfer}"));
        env.own("mine", "checking", "shared_full");
        let split = env.household();
        let batch = env.stage_csv("nov.csv", "mine", KIOSK);
        env.change(&batch, &[2], new_in(&food()));
        env.share(&batch, &[2], &split);
        if is_transfer {
            let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
            env.choose(&batch, 2, to);
        } else {
            env.change(&batch, &[2], json!({ "direction": "credit" }));
            env.change(&batch, &[2], new_in(&food()));
        }
        leave_to_all(&mut env);
        assert_eq!(done(&env.record(&batch)), json!([1, 0, 0]), "{is_transfer}");
    }
}

// ───────────────────────────── what is written ─────────────────────────────

#[test]
fn c08_a_converted_expense_is_nobodys() {
    let mut env = Env::new("commit-08-attributed");
    let split = env.household();
    let mut input = expense(&env, "checking", "2026-11-10", "A mis ahorros", 5_000);
    input["attributedMemberId"] = split["parts"][1]["memberId"].clone();
    let entry = text(&env.ok("tx_create", json!({ "input": input }))["id"]);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("ahorro.csv", "savings", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    env.record(&batch);
    assert_eq!(env.tx(&entry)["attributedMemberId"], Value::Null);
    let member = &split["parts"][1]["memberId"];
    let member = format!("1 journal_entry attributed_member_id {member} null");
    assert!(env.changes().contains(&member), "{:?}", env.changes());
}

#[test]
fn c09_a_purchase_keeps_its_import_status_text_and_typed_month() {
    let mut env = Env::new("commit-09-month");
    env.account("plain", json!({ "kind": "credit_card" }));
    let csv = "Fecha;Detalle;Monto;Cuota\n07/11/2026;SOFA;-10.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "plain", csv);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    // Never resolved: the card doesn't say when it is paid.
    let error = env.refused("import_commit", json!({ "id": batch["id"] }));
    assert_eq!(error.code, ErrorCode::Validation);
    let typed = json!({ "firstDueMonth": "2027-01", "status": "pending", "memo": "a medias" });
    env.change(&batch, &[2], typed);
    env.record(&batch);
    let tx = env.tx_at(&batch, 2);
    assert_eq!(
        json!([
            tx["installment"]["firstDueMonth"],
            tx["status"],
            tx["date"],
            tx["description"],
            tx["memo"]
        ]),
        json!(["2027-01", "pending", "2026-11-07", "SOFA", "a medias"])
    );
    let import = env.lines("SELECT import_batch_id FROM journal_entry");
    assert_eq!(json!(import), json!([batch["id"]]));
}

/// As `tx_update` says: a refund pays nothing.
#[test]
fn c10_a_refund_pays_no_item() {
    let mut env = Env::new("commit-10-refund");
    let item = json!({ "name": "Sueldo", "kind": "income",
        "template": { "type": "income", "accountId": env.accounts["checking"],
            "categoryId": salary() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05",
        "amount": { "mode": "exact", "amount": clp(500_000) } });
    let item = env.ok("recurring_upsert", json!({ "input": item }));
    let csv = "Fecha;Detalle;Monto\n05/11/2026;SUELDO;500.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    assert_eq!(env.row(&batch, 2)["recurringRuleId"], item["id"]);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    assert_eq!(env.row(&batch, 2)["recurringRuleId"], Value::Null);
    env.record(&batch);
    let tx = env.tx_at(&batch, 2);
    assert_eq!(
        json!([tx["kind"], tx["recurringRuleId"]]),
        json!(["refund", null])
    );
    assert_eq!(env.item(&item["id"]), item);
    let kept = "SELECT id FROM import_row WHERE recurring_rule_id IS NOT NULL";
    assert_eq!(env.lines(kept), Vec::<String>::new());
}

#[test]
fn c03_the_transactions_are_created_by_day() {
    let mut env = Env::new("commit-03-order");
    let csv = "Fecha;Detalle;Monto\n12/11/2026;TERCERO;-1\n10/11/2026;PRIMERO;-2\n\
               11/11/2026;SEGUNDO;-3\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.change(&batch, &[2, 3, 4], json!({ "categoryId": food() }));
    env.record(&batch);
    let created = env.lines("SELECT description FROM journal_entry ORDER BY id");
    assert_eq!(created, ["PRIMERO", "SEGUNDO", "TERCERO"]);
}

// ───────────────────────────── what undo needs ─────────────────────────────

#[test]
fn c18_what_the_import_changed_is_kept_with_its_old_and_new_values() {
    let mut env = Env::new("commit-18-changes");
    let item = env.bill("savings", &Value::Null);
    let (_, _) = (item, env.spend("savings", "2026-11-08", "Cafe", 800));
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    env.spend("savings", "2026-11-09", "Kiosco", 700);
    env.spend("checking", "2026-11-10", "A mis ahorros", 5_000);
    let csv = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n08/11/2026;CAFE;-800\n\
               09/11/2026;KIOSCO;-700\n11/11/2026;ABONO;5.000\n12/11/2026;FERIA;-300\n";
    let batch = env.stage_csv("ahorro.csv", "savings", csv);
    let to_convert = env.lines("SELECT id FROM journal_entry WHERE description LIKE 'A mis%'");
    let convert = json!({ "type": "convert", "entryId": to_convert[0] });
    env.choose(&batch, 5, convert);
    env.change(&batch, &[6], json!({ "categoryId": food() }));
    assert_eq!(done(&env.record(&batch)), json!([2, 3, 0]));
    let savings = &env.accounts["savings"];
    let food = food();
    // Nothing for the one already cleared, nor for what the import created.
    assert_eq!(
        env.changes(),
        [
            "1 recurring_rule next_date \"2026-11-05\" \"2026-12-05\"".to_owned(),
            "2 posting status \"pending\" \"cleared\"".to_owned(),
            "3 posting leg \"category\" \"account\"".to_owned(),
            format!("3 posting account_id null \"{savings}\""),
            format!("3 posting category_id \"{food}\" null"),
            "3 posting status null \"cleared\"".to_owned(),
        ]
    );
    // The stamp that tells what was edited since: the last one of the import.
    let stamps = env.lines(
        "SELECT (l.committed_hlc = (SELECT max(hlc) FROM change_log)) || ' ' ||
                (l.committed_hlc = (SELECT hlc FROM change_log WHERE entity = 'import_batch'))
             FROM import_batch_local l",
    );
    assert_eq!(stamps, ["1 1"]);
}

// ───────────────────────────── what is forgotten and remembered ─────────────────────────────

#[test]
fn c19_the_names_prices_matches_and_usual_split_are_cleared_too() {
    let mut env = Env::new("commit-19-more");
    let usual = env.sixty_forty();
    env.own("own card", "credit_card", "shared_full");
    let csv = "Fecha;Detalle;Monto;Cuota;Categoría\n\
               10/11/2026;KIOSCO;-5.000;;Rubro\n\
               11/11/2026;SOFA;-10.000;01/03;\n";
    let first = csv.replace("/11/", "/10/");
    let first = env.stage_csv("oct.csv", "own card", &first);
    env.share_usually(&first, &usual, true);
    env.spend("own card", "2026-11-10", "Kiosco", 5_000);
    let batch = env.stage_csv("nov.csv", "own card", csv);
    env.resolve(&batch, "Rubro", "charges", &food());
    let price = json!({ "categoryId": food(), "cashPrice": "30.000" });
    env.change(&batch, &[3], price);
    let id = text(&batch["id"]);
    let left = [
        format!("SELECT id FROM import_row WHERE batch_id = '{id}' AND cash_price_minor > 0"),
        format!(
            "SELECT c.row_id FROM import_row_candidate c JOIN import_row r ON r.id = c.row_id
                 WHERE r.batch_id = '{id}'"
        ),
        format!("SELECT batch_id FROM import_name WHERE batch_id = '{id}'"),
        format!(
            "SELECT batch_id FROM import_batch_local
                 WHERE batch_id = '{id}' AND arrived_split_json IS NOT NULL"
        ),
    ];
    for sql in &left {
        assert!(!env.lines(sql).is_empty(), "{sql}");
    }
    env.record(&batch);
    for sql in &left {
        assert_eq!(env.lines(sql), Vec::<String>::new(), "{sql}");
    }
}

/// Large enough for its rows to be moved between the pages of the file, which leaves copies.
#[test]
fn c19_no_text_of_a_long_file_is_left() {
    for is_discarded in [false, true] {
        let mut env = Env::new(&format!("commit-19-long-{is_discarded}"));
        let mut csv = "Fecha;Detalle;Monto;Categoría\n".to_owned();
        for i in 0..600 {
            csv += &format!("10/11/2026;TOKDET{i:04}X;-{};TOKCAT{i:04}X\n", 1_000 + i);
        }
        let batch = env.stage_csv("largo.csv", "checking", &csv);
        for i in (0..600).step_by(60) {
            let long = format!("TOKTYP{i:04}X {}", "largo ".repeat(60));
            env.change(&batch, &[i + 2], json!({ "description": long }));
        }
        let all = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let input = json!({ "batchId": batch["id"], "rows": all,
                            "patch": { "choice": { "type": "skip" } } });
        env.ok("import_rows_update", json!({ "input": input }));
        let left = |env: &Env| {
            let files = ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"].map(|f| env.dir.join(f));
            files.map(|f| {
                let bytes = std::fs::read(f).unwrap_or_default();
                let words = ["TOKDET", "TOKCAT", "TOKTYP"].map(str::as_bytes);
                bytes.windows(6).filter(|w| words.contains(w)).count()
            })
        };
        assert!(left(&env).iter().sum::<usize>() > 1_200);
        if is_discarded {
            env.ok("import_discard", json!({ "id": batch["id"] }));
        } else {
            env.record(&batch);
        }
        assert_eq!(left(&env), [0, 0], "discarded: {is_discarded}");
    }
}

#[test]
fn c21_a_name_resolved_again_changes_only_the_side_it_was_resolved_for() {
    let mut env = Env::new("commit-21-sides");
    let live = "SELECT m.source_name || ' ' || m.applies_to || ' ' || c.seed_key
                    FROM import_category_mapping m JOIN category c ON c.id = m.category_id
                    WHERE m.deleted = 0 ORDER BY 1";
    let first = env.stage_csv("nov.csv", "checking", NAMES);
    env.resolve(&first, "Súper", "charges", &food());
    env.resolve(&first, "Pega", "credits", &salary());
    env.change(&first, &[4, 6], json!({ "choice": { "type": "skip" } }));
    env.record(&first);
    let stage = |env: &mut Env, month: &str| {
        let csv = NAMES.replace("/11/", month);
        let name = format!("f{}.csv", &month[1..3]);
        let mut input = env.stage_input(&name, "checking", csv.as_bytes(), mapping_of(&csv));
        input["profile"] = json!({ "type": "saved", "id": first["profileId"] });
        env.ok("import_stage", json!({ "input": input }))
    };
    let skip = json!({ "choice": { "type": "skip" } });

    let second = stage(&mut env, "/12/");
    env.resolve(&second, "Súper", "credits", &salary());
    env.change(&second, &[6], skip.clone());
    env.record(&second);
    assert_eq!(
        env.lines(live),
        [
            "Pega credits income.salary",
            "Súper charges expense.food",
            "Súper credits income.salary"
        ]
    );
    // One meaning for both sides takes the place of the two.
    let third = stage(&mut env, "/10/");
    env.resolve(&third, "Súper", "both", &pharmacy());
    env.change(&third, &[6], skip);
    env.record(&third);
    let now = env.lines(live);
    assert_eq!(now.len(), 2, "{now:?}");
    assert!(now[1].starts_with("Súper both"), "{now:?}");
    // The same on every Mac: ids made from what they name (ADR-0008).
    let ids = "SELECT DISTINCT substr(id, 15, 1) FROM import_category_mapping";
    assert_eq!(env.lines(ids), ["5"]);
}

#[test]
fn c21_c22_an_account_shared_only_in_summary_counts_as_not_shared() {
    let mut env = Env::new("commit-22-summary");
    env.own("summary", "checking", "shared_summary");
    let mut input = env.stage_input("nov.csv", "summary", NAMES.as_bytes(), mapping_of(NAMES));
    input["profile"]["scope"] = json!("household");
    let batch = env.ok("import_stage", json!({ "input": input }));
    env.resolve(&batch, "Súper", "both", &food());
    env.change(&batch, &[5, 6], json!({ "choice": { "type": "skip" } }));
    env.record(&batch);
    let names = "SELECT id FROM import_category_mapping";
    assert_eq!(env.lines(names), Vec::<String>::new());
    let label = "SELECT visibility FROM change_log WHERE entity = 'import_batch'";
    assert_eq!(env.lines(label), ["private"]);

    // Nor is one that a shared account's import pays into.
    let batch = env.stage_csv("dic.csv", "checking", KIOSK);
    let to = json!({ "type": "transfer", "accountId": env.accounts["summary"] });
    env.choose(&batch, 2, to);
    env.record(&batch);
    assert_eq!(env.lines(label), ["private", "private"]);
}

#[test]
fn c22_what_a_friend_owes_makes_the_record_private() {
    let mut env = Env::new("commit-22-friend");
    let mut split = env.household();
    split["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    let batch = env.stage_csv("nov.csv", "mine", KIOSK);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    env.share(&batch, &[2], &split);
    env.record(&batch);
    let label = "SELECT visibility FROM change_log WHERE entity = 'import_batch'";
    assert_eq!(env.lines(label), ["private"]);
}

#[test]
fn c22_a_conversion_from_a_private_account_is_private() {
    // One shared in summary: what it writes is the household's, but not the file's name.
    let mut env = Env::new("commit-22-convert-summary");
    env.own("summary", "checking", "shared_summary");
    let (_, batch) = conversion(&mut env, "summary");
    env.record(&batch);
    let label = "SELECT visibility FROM change_log WHERE entity = 'import_batch'";
    assert_eq!(env.lines(label), ["private"]);

    let mut env = Env::new("commit-22-convert");
    env.own("hidden", "checking", "private");
    let entry = env.spend("checking", "2026-11-10", "A mi cuenta", 5_000);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("nov.csv", "hidden", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    let before = env.logged(0).len();
    env.record(&batch);
    let logged = env.logged(before);
    assert!(logged.iter().all(|l| l.ends_with("|private")), "{logged:?}");

    // And from a shared one, of an expense of the private one.
    let mut env = Env::new("commit-22-converted");
    env.own("hidden", "checking", "private");
    let (_, batch) = conversion(&mut env, "hidden");
    let before = env.logged(0).len();
    env.record(&batch);
    let logged = env.logged(before);
    assert!(logged.iter().all(|l| l.ends_with("|private")), "{logged:?}");
}
