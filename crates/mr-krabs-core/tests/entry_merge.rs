//! Acceptance tests for M7 slice 6, part A: one entry changed on both Macs (REQ-710, REQ-711). One
//! test per criterion of the build plan, through the engine's contract, the app's commands and the
//! two functions on conflicts, on real database files. Names and amounts are synthetic.

use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::ErrorCode;
use mr_krabs_core::conflicts::{ConflictAnswer, ConflictKind, EntryConflict};
use mr_krabs_core::seed::seed_id;
use mrk_sync::entry::EntryVersion;
use mrk_sync::{SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "sync_exchange/mac.rs"]
mod mac;

use ConflictAnswer::{Keep, UseOther};
use ConflictKind::{EditVsDelete, EntryMoney};
use mac::{Mac, couple, delivery, food, offer, pair, push};

// ── Helpers ──

#[derive(Clone, Copy, Debug)]
enum Order {
    FirstSends,
    SecondSends,
    /// Both batches are made before either is applied.
    Crossed,
    /// Every batch is applied twice.
    Twice,
}
const ORDERS: [Order; 4] = [
    Order::FirstSends,
    Order::SecondSends,
    Order::Crossed,
    Order::Twice,
];

/// As [`push`], with every batch applied twice.
fn push_twice(from: &Mac, to: &Mac) {
    let mut state = to.hello_for(from);
    while let Some(batch) = from.batch_for(to, &state) {
        state = to.take(from, &batch).unwrap().receipt;
        assert_eq!(to.broken(), Vec::<String>::new());
        let before = to.everything();
        let again = to.take(from, &batch).unwrap();
        assert_eq!((again.changed, again.conflicts), (0, 0));
        assert!(again.receipt == state);
        assert_eq!(to.everything(), before, "the second time changed something");
    }
}

/// Exchanges in this order until neither has anything left. Both copies must be equal, conflicts
/// included, and every entry balanced after every batch.
fn exchange(a: &Mac, b: &Mac, order: Order) {
    match order {
        Order::FirstSends => drop(push(a, b)),
        Order::SecondSends => drop(push(b, a)),
        Order::Crossed => {
            let to_b = a.batch_for(b, &b.hello_for(a));
            let to_a = b.batch_for(a, &a.hello_for(b));
            for (from, to, batch) in [(a, b, to_b), (b, a, to_a)] {
                if let Some(batch) = batch {
                    to.take(from, &batch).unwrap();
                }
                assert_eq!(to.broken(), Vec::<String>::new());
            }
        }
        Order::Twice => {
            push_twice(a, b);
            push_twice(b, a);
        }
    }
    settle(&[a, b]);
}

fn settle(macs: &[&Mac]) {
    for _ in 0..6 {
        let mut batches = 0;
        for from in macs {
            for to in macs.iter().filter(|to| to.device != from.device) {
                batches += push(from, to);
            }
        }
        if batches == 0 {
            for mac in &macs[1..] {
                assert_eq!(mac.shared(), macs[0].shared());
                assert_eq!(open(mac), open(macs[0]));
            }
            return;
        }
    }
    panic!("the copies never finish");
}

fn open(mac: &Mac) -> Vec<EntryConflict> {
    mac.app.lock().unwrap().open_conflicts().unwrap()
}
/// The only open conflict.
fn the_conflict(mac: &Mac) -> EntryConflict {
    let mut all = open(mac);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}
fn answer(mac: &Mac, answer: ConflictAnswer) {
    let id = the_conflict(mac).id;
    let mut app = mac.app.lock().unwrap();
    app.answer_conflict(&id, answer).unwrap();
}
/// What the version spent, or moved.
fn amount_of(version: &EntryVersion) -> i64 {
    let of_accounts = version.parts.iter().filter(|p| p.leg == "account");
    -of_accounts.map(|p| p.amount_minor).min().unwrap()
}

fn clp(amount: &str) -> Value {
    json!({ "amount": { "amount": amount, "currency": "CLP" } })
}
fn tx(mac: &Mac, id: &str) -> Value {
    mac.ok("tx_get", json!({ "id": id }))
}
fn amount(mac: &Mac, id: &str) -> String {
    tx(mac, id)["amount"]["minor"].as_str().unwrap().to_owned()
}
fn is_deleted(mac: &Mac, id: &str) -> bool {
    tx(mac, id)["deleted"].as_bool().unwrap()
}
fn is_split(mac: &Mac, id: &str) -> bool {
    !tx(mac, id)["split"].is_null()
}

/// Two Macs in sync that have one expense of 1.000 on the first one's shared account.
fn with_an_expense(test: &str) -> (Mac, Mac, String) {
    let (mut a, mut b) = couple(test);
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    push(&a, &b);
    a.tick();
    b.tick();
    (a, b, entry)
}

/// Both changed the money, in sync since: 3.000 of the second Mac holds and 2.000 lost.
fn with_a_money_conflict(test: &str) -> (Mac, Mac, String) {
    let (mut a, mut b, entry) = with_an_expense(test);
    a.edit(&entry, clp("2000"));
    b.tick();
    b.edit(&entry, clp("3000"));
    exchange(&a, &b, Order::FirstSends);
    later(&mut a, &mut b);
    (a, b, entry)
}

/// The first Mac deleted it and the second one made it 2.000, in sync since.
fn with_a_deleted_edit(test: &str) -> (Mac, Mac, String) {
    let (mut a, mut b, entry) = with_an_expense(test);
    a.delete(&entry);
    b.tick();
    b.edit(&entry, clp("2000"));
    exchange(&a, &b, Order::FirstSends);
    later(&mut a, &mut b);
    (a, b, entry)
}

/// A minute passes on both.
fn later(a: &mut Mac, b: &mut Mac) {
    let now = a.now().max(b.now()) + 60_000;
    a.set_now(now);
    b.set_now(now);
}

/// Turns the expense into an income or a transfer.
fn retype(mac: &Mac, entry: &str, what: &str) {
    let account = tx(mac, entry)["accountId"].clone();
    let mut input = json!({ "type": what, "date": "2026-11-05", "amount": clp("1000")["amount"] });
    if what == "income" {
        input["accountId"] = account;
        input["categoryId"] = json!(seed_id("income.salary"));
    } else {
        input["fromAccountId"] = account;
        input["toAccountId"] = json!(seed_id("account.savings"));
    }
    mac.ok("tx_update", json!({ "id": entry, "input": input }));
}

fn set_status(mac: &Mac, entry: &str, status: &str) {
    let leg = mac.text(&format!(
        "SELECT id FROM posting WHERE entry_id = '{entry}' AND leg = 'account' AND deleted = 0"
    ));
    // Only an import changes it, on a line of a statement.
    let sql = format!("UPDATE posting SET status = '{status}' WHERE id = '{leg}'");
    mac.forge("posting", &leg, &sql);
}

// ── Money changed on both (REQ-710) ──

#[test]
fn the_later_money_wins_whole_and_the_other_version_is_kept_in_a_conflict() {
    for order in ORDERS {
        for is_split_later in [true, false] {
            let (mut a, mut b, entry) =
                with_an_expense(&format!("money-{order:?}-{is_split_later}"));
            if is_split_later { &mut b } else { &mut a }.tick();
            a.edit(&entry, clp("2000"));
            b.edit(&entry, json!({ "split": b.halves() }));
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                let conflict = the_conflict(mac);
                assert_eq!((conflict.kind, &conflict.entry_id), (EntryMoney, &entry));
                let holds = (amount(mac, &entry), is_split(mac, &entry));
                let lost = (amount_of(&conflict.lost), conflict.lost.shares.len());
                let author = &conflict.lost_device;
                if is_split_later {
                    assert_eq!(holds, ("1000".into(), true));
                    assert_eq!((lost, author), ((2000, 0), &a.device));
                } else {
                    assert_eq!(holds, ("2000".into(), false));
                    assert_eq!((lost, author), ((1000, 2), &b.device));
                }
            }
        }
    }
}

#[test]
fn the_other_fields_merge_one_by_one_beside_the_money() {
    for order in ORDERS {
        let (a, mut b, entry) = with_an_expense(&format!("fields-{order:?}"));
        let mut mine = clp("2000");
        mine["description"] = json!("de Ana");
        mine["categoryId"] = json!(delivery());
        mine["date"] = json!("2026-11-06");
        a.edit(&entry, mine);
        b.tick();
        let mut theirs = clp("3000");
        theirs["memo"] = json!("de Beto");
        theirs["date"] = json!("2026-11-07");
        b.edit(&entry, theirs);
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            let tx = tx(mac, &entry);
            assert_eq!(tx["amount"]["minor"], "3000");
            assert_eq!(tx["description"], "de Ana");
            assert_eq!(tx["categoryId"], json!(delivery()));
            assert_eq!(tx["memo"], "de Beto");
            assert_eq!(tx["date"], "2026-11-07");
            assert_eq!(amount_of(&the_conflict(mac).lost), 2000);
        }
    }
}

#[test]
fn a_new_type_holds_whole_against_a_category_changed_on_the_other_mac() {
    for order in ORDERS {
        for what in ["income", "transfer"] {
            for is_category_later in [true, false] {
                let test = format!("type-{what}-{order:?}-{is_category_later}");
                let (mut a, mut b, entry) = with_an_expense(&test);
                if is_category_later { &mut b } else { &mut a }.tick();
                retype(&a, &entry, what);
                b.edit(&entry, json!({ "categoryId": delivery() }));
                exchange(&a, &b, order);
                for mac in [&a, &b] {
                    let tx = tx(mac, &entry);
                    assert_eq!(tx["kind"], what);
                    let category = match what {
                        "income" => json!(seed_id("income.salary")),
                        _ => Value::Null,
                    };
                    assert_eq!(tx["categoryId"], category);
                    let conflict = the_conflict(mac);
                    assert_eq!(conflict.kind, EntryMoney);
                    let mut parts = conflict.lost.parts.iter();
                    let lost = parts.find_map(|p| p.category_id.clone());
                    assert_eq!(lost, Some(delivery()));
                }
            }
        }
    }
}

#[test]
fn a_status_and_the_money_changed_apart_both_survive() {
    for order in ORDERS {
        let (mut a, mut b, entry) = with_an_expense(&format!("status-{order:?}"));
        set_status(&a, &entry, "pending");
        later(&mut a, &mut b);
        push(&a, &b);
        set_status(&a, &entry, "cleared");
        b.edit(&entry, json!({ "split": b.halves() }));
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            assert_eq!(tx(mac, &entry)["status"], "cleared");
            assert!(is_split(mac, &entry));
            assert_eq!(open(mac), []);
        }
    }
}

#[test]
fn the_same_money_edit_on_both_macs_is_no_conflict() {
    for order in ORDERS {
        for is_a_split in [false, true] {
            let (a, mut b, entry) = with_an_expense(&format!("same-{order:?}-{is_a_split}"));
            b.tick();
            for mac in [&a, &b] {
                let change = match is_a_split {
                    true => json!({ "split": mac.halves() }),
                    false => clp("2000"),
                };
                mac.edit(&entry, change);
            }
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert_eq!(open(mac), []);
                assert_eq!(is_split(mac, &entry), is_a_split);
                let shares = "SELECT count(*) FROM entry_share WHERE deleted = 0";
                assert_eq!(mac.int(shares), if is_a_split { 2 } else { 0 });
            }
        }
    }
}

#[test]
fn an_opening_balance_merges_like_any_entry() {
    for order in ORDERS {
        for is_removed in [false, true] {
            let (mut a, mut b) = couple(&format!("opening-{order:?}-{is_removed}"));
            // The household's, so that both may change it.
            let save = |mac: &Mac, id: Option<&str>, amount: Option<&str>| {
                let mut input = json!({ "name": "Común", "kind": "checking", "currency": "CLP",
                                        "scope": "household" });
                if let Some(amount) = amount {
                    input["openingBalance"] = clp(amount);
                    input["openingBalance"]["date"] = json!("2026-11-01");
                }
                match id {
                    Some(id) => mac.ok("account_update", json!({ "id": id, "input": input })),
                    None => mac.ok("account_create", json!({ "input": input })),
                }
            };
            let made = save(&a, None, Some("1000"));
            let id = made["id"].as_str().unwrap().to_owned();
            push(&a, &b);
            later(&mut a, &mut b);
            save(&a, Some(&id), (!is_removed).then_some("2000"));
            b.tick();
            save(&b, Some(&id), Some("3000"));
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                let conflict = the_conflict(mac);
                let live = mac.lines(
                    "SELECT p.amount_minor FROM posting p JOIN journal_entry e \
                     ON e.id = p.entry_id WHERE e.kind = 'opening_balance' AND e.deleted = 0 \
                     AND p.deleted = 0 AND p.leg = 'account'",
                );
                let lost = conflict.lost.parts.iter().find(|p| p.leg == "account");
                let lost = lost.unwrap().amount_minor;
                if is_removed {
                    assert_eq!((conflict.kind, lost), (EditVsDelete, 3000));
                    assert_eq!(live, Vec::<String>::new());
                } else {
                    assert_eq!((conflict.kind, lost), (EntryMoney, 2000));
                    assert_eq!(live, ["3000"]);
                }
            }
        }
    }
}

// ── A delete against an edit (REQ-711) ──

#[test]
fn a_delete_stands_against_an_edit_made_before_or_after_it() {
    for order in ORDERS {
        for is_edit_later in [true, false] {
            let (mut a, mut b, entry) =
                with_an_expense(&format!("delete-{order:?}-{is_edit_later}"));
            if is_edit_later { &mut b } else { &mut a }.tick();
            a.delete(&entry);
            b.edit(&entry, clp("2000"));
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry));
                let conflict = the_conflict(mac);
                assert_eq!((conflict.kind, &conflict.entry_id), (EditVsDelete, &entry));
                assert_eq!(amount_of(&conflict.lost), 2000);
                assert_eq!(conflict.lost_device, b.device);
            }
        }
    }
}

#[test]
fn a_delete_stands_with_a_conflict_against_a_change_of_any_other_field() {
    for order in ORDERS {
        for what in ["description", "category", "status"] {
            let (mut a, mut b, entry) = with_an_expense(&format!("deleted-{what}-{order:?}"));
            if what == "status" {
                set_status(&a, &entry, "pending");
                later(&mut a, &mut b);
                push(&a, &b);
            }
            a.delete(&entry);
            b.tick();
            match what {
                "description" => b.edit(&entry, json!({ "description": "otro" })),
                "category" => b.edit(&entry, json!({ "categoryId": delivery() })),
                _ => set_status(&b, &entry, "cleared"),
            }
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry), "{what}");
                assert_eq!(the_conflict(mac).kind, EditVsDelete, "{what}");
            }
        }
    }
}

#[test]
fn bringing_it_back_returns_the_entry_to_both_macs_with_the_edit() {
    for order in ORDERS {
        for is_on_first in [true, false] {
            let (a, b, entry) = with_a_deleted_edit(&format!("back-{order:?}-{is_on_first}"));
            answer(if is_on_first { &a } else { &b }, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(!is_deleted(mac, &entry));
                assert_eq!(amount(mac, &entry), "2000");
                assert_eq!(open(mac), []);
            }
        }
    }
}

#[test]
fn deleted_on_both_macs_is_no_conflict() {
    for order in ORDERS {
        for is_edited in [false, true] {
            let (a, mut b, entry) = with_an_expense(&format!("gone-{order:?}-{is_edited}"));
            b.tick();
            if is_edited {
                a.edit(&entry, clp("2000"));
                b.edit(&entry, clp("3000"));
            }
            a.delete(&entry);
            b.delete(&entry);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry));
                assert_eq!(open(mac), []);
            }
        }
    }
}

/// "a" deletes it and undoes that, and "b" deletes it in between.
fn with_a_deletion_that_lost(test: &str, order: Order) -> (Mac, Mac, String) {
    let (mut a, mut b, entry) = with_an_expense(test);
    a.delete(&entry);
    b.tick();
    b.delete(&entry);
    later(&mut a, &mut b);
    a.ok("tx_restore", json!({ "id": entry }));
    exchange(&a, &b, order);
    later(&mut a, &mut b);
    (a, b, entry)
}

#[test]
fn a_deletion_that_loses_to_a_restore_made_without_knowing_it_is_told_and_can_be_chosen() {
    for order in ORDERS {
        for is_on_first in [true, false] {
            for choice in [Keep, UseOther] {
                let test = format!("undone-{order:?}-{is_on_first}-{choice:?}");
                let (a, b, entry) = with_a_deletion_that_lost(&test, order);
                for mac in [&a, &b] {
                    assert!(!is_deleted(mac, &entry));
                    let found = the_conflict(mac);
                    assert_eq!(found.kind, ConflictKind::EditVsDelete);
                    assert!(found.lost.is_deleted);
                }
                assert_eq!(the_conflict(&a), the_conflict(&b));
                answer(if is_on_first { &a } else { &b }, choice);
                exchange(&a, &b, order);
                for mac in [&a, &b] {
                    assert_eq!(is_deleted(mac, &entry), choice == UseOther);
                    assert_eq!(open(mac), []);
                }
            }
        }
        // Each chose another: the later answer holds.
        for is_keep_later in [true, false] {
            let test = format!("undone-both-{order:?}-{is_keep_later}");
            let (mut a, mut b, entry) = with_a_deletion_that_lost(&test, order);
            if is_keep_later { &mut a } else { &mut b }.tick();
            answer(&a, Keep);
            answer(&b, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert_eq!(is_deleted(mac, &entry), !is_keep_later);
                assert_eq!(open(mac), []);
            }
        }
    }
}

// ── Answers ──

#[test]
fn using_the_other_version_puts_its_money_in_force_and_leaves_the_rest() {
    for order in ORDERS {
        for is_on_first in [true, false] {
            let (mut a, mut b, entry) =
                with_a_money_conflict(&format!("other-{order:?}-{is_on_first}"));
            a.edit(&entry, json!({ "description": "corregida" }));
            push(&a, &b);
            later(&mut a, &mut b);
            answer(if is_on_first { &a } else { &b }, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert_eq!(amount(mac, &entry), "2000");
                assert_eq!(tx(mac, &entry)["description"], "corregida");
                assert_eq!(open(mac), []);
            }
        }
    }
}

#[test]
fn keeping_the_version_in_force_changes_no_value_and_closes_the_conflict() {
    for order in ORDERS {
        for is_on_first in [true, false] {
            let test = format!("keep-{order:?}-{is_on_first}");
            for (kind, (a, b, entry)) in [
                (EntryMoney, with_a_money_conflict(&format!("{test}-money"))),
                (
                    EditVsDelete,
                    with_a_deleted_edit(&format!("{test}-deleted")),
                ),
            ] {
                assert_eq!(the_conflict(&a).kind, kind);
                let before = tx(&a, &entry);
                answer(if is_on_first { &a } else { &b }, Keep);
                exchange(&a, &b, order);
                for mac in [&a, &b] {
                    assert_eq!(tx(mac, &entry), before);
                    assert_eq!(open(mac), []);
                }
            }
        }
    }
}

#[test]
fn of_two_different_answers_the_later_one_holds_with_no_new_conflict() {
    for order in ORDERS {
        for is_keep_later in [true, false] {
            let test = format!("answers-{order:?}-{is_keep_later}");
            let (mut a, mut b, entry) = with_a_money_conflict(&format!("{test}-money"));
            if is_keep_later { &mut a } else { &mut b }.tick();
            answer(&a, Keep);
            answer(&b, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                let holds = if is_keep_later { "3000" } else { "2000" };
                assert_eq!(amount(mac, &entry), holds);
                assert_eq!(open(mac), []);
            }

            let (mut a, mut b, entry) = with_a_deleted_edit(&format!("{test}-deleted"));
            if is_keep_later { &mut a } else { &mut b }.tick();
            answer(&a, Keep);
            answer(&b, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert_eq!(is_deleted(mac, &entry), is_keep_later);
                assert_eq!(open(mac), []);
            }
        }
    }
}

#[test]
fn changing_the_money_deleting_or_restoring_closes_a_conflict_and_a_description_does_not() {
    type Change = fn(&Mac, &str);
    let restore: Change = |mac, id| drop(mac.ok("tx_restore", json!({ "id": id })));
    let changes: [(&str, Change, usize); 4] = [
        (
            "description",
            |m, id| m.edit(id, json!({ "description": "otro" })),
            1,
        ),
        ("money", |m, id| m.edit(id, clp("4000")), 0),
        ("delete", |m, id| m.delete(id), 0),
        ("restore", restore, 0),
    ];
    for order in ORDERS {
        for is_on_first in [true, false] {
            for (what, change, left) in changes {
                let test = format!("closes-{what}-{order:?}-{is_on_first}");
                let (a, b, entry) = match what {
                    "restore" => with_a_deleted_edit(&test),
                    _ => with_a_money_conflict(&test),
                };
                assert_eq!(open(&a).len(), 1);
                let mac = if is_on_first { &a } else { &b };
                change(mac, &entry);
                assert_eq!(open(mac).len(), left, "{what}, before the exchange");
                exchange(&a, &b, order);
                assert_eq!(open(&a).len(), left, "{what}");
            }
        }
    }
}

/// The version that lost was on an account that has changed since.
#[test]
fn a_version_that_cannot_be_written_today_is_refused_and_nothing_is_written() {
    for what in ["currency", "owner"] {
        let (mut a, mut b, entry) = with_an_expense(&format!("late-{what}"));
        let other = a.account("Otra", "shared_full");
        push(&a, &b);
        later(&mut a, &mut b);
        b.edit(&entry, json!({ "accountId": other, "split": b.halves() }));
        a.tick();
        a.edit(&entry, clp("3000"));
        exchange(&a, &b, Order::FirstSends);
        later(&mut a, &mut b);
        let mut input = json!({ "name": "Otra", "kind": "checking", "currency": "USD",
                                "scope": "personal", "visibility": "shared_full" });
        if what == "owner" {
            input["currency"] = json!("CLP");
            input["ownerMemberId"] = json!(b.me());
        }
        a.ok("account_update", json!({ "id": other, "input": input }));
        exchange(&a, &b, Order::FirstSends);
        for mac in [&a, &b] {
            let id = the_conflict(mac).id;
            let before = mac.everything();
            let refused = mac.app.lock().unwrap().answer_conflict(&id, UseOther);
            assert_eq!(refused.unwrap_err().code, ErrorCode::Conflict, "{what}");
            assert_eq!(mac.everything(), before);
        }
        answer(&a, Keep);
        exchange(&a, &b, Order::FirstSends);
        assert_eq!(open(&b), []);
        assert_eq!(amount(&b, &entry), "3000");
    }
}

// ── What is no new conflict ──

#[test]
fn an_edit_made_after_another_arrived_and_lost_is_no_second_conflict() {
    let (mut a, mut b, entry) = with_an_expense("lost-money");
    b.edit(&entry, clp("2000"));
    a.tick();
    a.edit(&entry, clp("3000"));
    push(&b, &a);
    assert_eq!(amount_of(&the_conflict(&a).lost), 2000);
    later(&mut a, &mut b);
    // The first Mac has seen both versions.
    a.edit(&entry, clp("4000"));
    exchange(&a, &b, Order::FirstSends);
    assert_eq!((open(&a), amount(&b, &entry)), (vec![], "4000".into()));

    let (mut a, mut b, entry) = with_an_expense("lost-category");
    let mine = a.category("Mascotas");
    b.edit(&entry, json!({ "categoryId": delivery() }));
    a.tick();
    a.edit(&entry, json!({ "categoryId": mine }));
    push(&b, &a);
    later(&mut a, &mut b);
    retype(&a, &entry, "income");
    exchange(&a, &b, Order::FirstSends);
    assert_eq!(open(&a), []);
    assert_eq!(tx(&b, &entry)["kind"], "income");
}

#[test]
fn changes_made_in_turn_are_never_a_conflict_whichever_copy_brings_them() {
    for is_third_first in [true, false] {
        let (mut a, mut b) = couple(&format!("in-turn-{is_third_first}"));
        let c = Mac::new(&format!("in-turn-{is_third_first}"), 3);
        pair(&a, &c);
        pair(&b, &c);
        let account = a.account("Corriente", "shared_full");
        let entry = a.spend(&account, &food(), "1000", "pan");
        push(&a, &b);
        push(&a, &c);
        later(&mut a, &mut b);
        b.edit(&entry, clp("2000"));
        push(&b, &a);
        later(&mut a, &mut b);
        a.edit(&entry, clp("3000"));
        // The third copy gets only the last change, and then hears of the one before.
        push(&a, &c);
        if is_third_first {
            push(&c, &b);
            push(&b, &c);
        } else {
            push(&b, &c);
            push(&c, &b);
        }
        settle(&[&a, &b, &c]);
        for mac in [&a, &b, &c] {
            assert_eq!(open(mac), []);
            assert_eq!(amount(mac, &entry), "3000");
        }
    }
}

#[test]
fn an_edit_made_without_knowing_of_a_conflict_leaves_it_open() {
    let (mut a, mut b, entry) = with_an_expense("unaware");
    b.edit(&entry, clp("2000"));
    a.tick();
    a.edit(&entry, clp("3000"));
    // Only the second Mac knows that its version lost.
    push(&a, &b);
    assert_eq!(amount_of(&the_conflict(&b).lost), 2000);
    later(&mut a, &mut b);
    a.edit(&entry, clp("4000"));
    exchange(&a, &b, Order::FirstSends);
    for mac in [&a, &b] {
        assert_eq!(amount(mac, &entry), "4000");
        assert_eq!(amount_of(&the_conflict(mac).lost), 2000);
    }
}

#[test]
fn a_second_losing_edit_takes_the_place_of_the_first_in_one_conflict() {
    for order in ORDERS {
        let (mut a, mut b, entry) = with_an_expense(&format!("second-{order:?}"));
        b.edit(&entry, clp("2000"));
        a.set_now(a.now() + 60_000);
        a.edit(&entry, clp("3000"));
        push(&b, &a);
        assert_eq!(amount_of(&the_conflict(&a).lost), 2000);
        b.tick();
        b.edit(&entry, clp("2500"));
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), "3000");
            assert_eq!(amount_of(&the_conflict(mac).lost), 2500);
        }
    }
}

#[test]
fn an_old_batch_after_the_answer_opens_nothing() {
    for choice in [Keep, UseOther] {
        let (mut a, mut b, entry) = with_an_expense(&format!("old-{choice:?}"));
        a.edit(&entry, clp("2000"));
        b.tick();
        b.edit(&entry, clp("3000"));
        let old = [
            (&a, &b, a.batch_for(&b, &b.hello_for(&a)).unwrap()),
            (&b, &a, b.batch_for(&a, &a.hello_for(&b)).unwrap()),
        ]
        .map(|(_, _, batch)| batch);
        exchange(&a, &b, Order::FirstSends);
        later(&mut a, &mut b);
        answer(&a, choice);
        exchange(&a, &b, Order::FirstSends);
        for (from, to, batch) in [(&a, &b, &old[0]), (&b, &a, &old[1])] {
            let before = to.everything();
            let applied = to.take(from, batch).unwrap();
            assert_eq!((applied.changed, applied.conflicts), (0, 0));
            assert_eq!(to.everything(), before);
            assert_eq!(open(to), []);
        }
    }
}

#[test]
fn a_batch_says_how_many_conflicts_it_left_open() {
    let (mut a, b, entry) = with_an_expense("count");
    let other = a.spend(
        tx(&a, &entry)["accountId"].as_str().unwrap(),
        &food(),
        "10",
        "té",
    );
    push(&a, &b);
    a.tick();
    for id in [&entry, &other] {
        a.edit(id, clp("3000"));
        b.edit(id, clp("2000"));
    }
    let batch = a.batch_for(&b, &b.hello_for(&a)).unwrap();
    assert_eq!(b.take(&a, &batch).unwrap().conflicts, 2);
    assert_eq!(b.take(&a, &batch).unwrap().conflicts, 0);
    // The other Mac gets them with this batch.
    assert_eq!(offer(&b, &a).unwrap().conflicts, 2);
}

// ── A partner that sends what no app writes, and what is private ──

#[test]
fn a_conflict_that_no_app_writes_is_malformed() {
    let (mut a, b, entry) = with_an_expense("crafted");
    let account = tx(&a, &entry)["accountId"].as_str().unwrap().to_owned();
    let other = a.spend(&account, &food(), "10", "té");
    push(&a, &b);
    a.tick();
    a.edit(&entry, clp("3000"));
    b.edit(&entry, clp("2000"));
    push(&a, &b);
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let with = |change: &dyn Fn(&mut Value)| {
        let mut batch: Value = serde_json::from_slice(&good).unwrap();
        let groups = batch["groups"].as_array_mut().unwrap().iter_mut();
        let mut rows = groups.flat_map(|g| g["rows"].as_array_mut().unwrap());
        let row = rows.find(|r| r["table"] == "sync_conflict").unwrap();
        change(&mut row["fields"]);
        serde_json::to_vec(&batch).unwrap()
    };
    let with_lost = |change: &dyn Fn(&mut Value)| {
        with(&|fields| {
            let text = fields["lost_json"][0].as_str().unwrap();
            let mut lost: Value = serde_json::from_str(text).unwrap();
            change(&mut lost);
            fields["lost_json"][0] = json!(lost.to_string());
        })
    };
    let nobody = "0190d000-0000-7000-8000-0000000000aa";
    // A part of the version, the one with this field.
    let part = |lost: &mut Value, field: &str, value: Value| {
        let parts = lost["parts"].as_array_mut().unwrap().iter_mut();
        let mut parts = parts.filter(|p| !p[field].is_null());
        parts.next().unwrap()[field] = value;
    };
    for (what, bytes) in [
        ("unreadable", with(&|f| f["lost_json"][0] = json!("{"))),
        (
            "unbalanced",
            with_lost(&|l| part(l, "amount_minor", json!(7))),
        ),
        (
            "no account",
            with_lost(&|l| part(l, "account_id", json!(nobody))),
        ),
        (
            "no category",
            with_lost(&|l| part(l, "category_id", json!(nobody))),
        ),
        ("another entry", with(&|f| f["entry_id"][0] = json!(other))),
    ] {
        let before = a.everything();
        let answer = a.engine.apply(&b.peer(), &bytes).map(|x| x.changed);
        assert_eq!(answer, Err(SyncError::Malformed), "{what}");
        assert_eq!(a.everything(), before, "{what}");
    }
    assert!(a.engine.apply(&b.peer(), &good).unwrap().changed > 0);
}

/// The third copy has this Mac's edit, which lost here meanwhile, and edits on top of it.
#[test]
fn a_stamp_of_this_mac_is_accepted_when_its_log_has_it_and_not_otherwise() {
    let (mut a, mut b) = couple("own-stamp");
    let mut c = Mac::new("own-stamp", 3);
    pair(&a, &c);
    pair(&b, &c);
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    push(&a, &b);
    push(&a, &c);
    later(&mut a, &mut b);
    a.edit(&entry, clp("2000"));
    push(&a, &c);
    b.tick();
    b.edit(&entry, clp("3000"));
    push(&b, &a);
    assert_eq!(amount(&a, &entry), "3000");
    c.set_now(b.now() + 60_000);
    c.edit(&entry, json!({ "split": c.halves() }));
    let good = c.batch_for(&a, &a.hello_for(&c)).unwrap().bytes;
    // The same batch, with a change of this Mac that it never made.
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    let groups = batch["groups"].as_array_mut().unwrap().iter_mut();
    let rows = groups.flat_map(|g| g["rows"].as_array_mut().unwrap());
    let mut forged = 0;
    for row in rows.filter(|r| r["table"] == "posting") {
        let field = &mut row["fields"]["amount_minor"];
        if field[2] == json!(a.device) {
            field[1] = json!(field[1].as_u64().unwrap() + 1);
            forged += 1;
        }
    }
    assert_eq!(forged, 2);
    let before = a.everything();
    let answer = a
        .engine
        .apply(&c.peer(), &serde_json::to_vec(&batch).unwrap());
    assert_eq!(answer.map(|x| x.changed), Err(SyncError::IdentityReset));
    assert_eq!(a.everything(), before);
    assert!(a.engine.apply(&c.peer(), &good).unwrap().changed > 0);
    assert_eq!(
        (amount(&a, &entry), is_split(&a, &entry)),
        ("2000".into(), true)
    );
}

#[test]
fn a_conflict_that_names_a_private_account_is_in_no_batch_and_its_entry_still_goes() {
    let (mut a, mut b, entry) = with_an_expense("private-version");
    let other = a.account("Otra", "shared_full");
    push(&a, &b);
    later(&mut a, &mut b);
    let mut moved = clp("7654321");
    moved["accountId"] = json!(other);
    b.edit(&entry, moved);
    a.tick();
    a.edit(&entry, clp("3000"));
    push(&b, &a);
    let conflict = the_conflict(&a);
    a.ok(
        "account_update",
        json!({ "id": other, "input": { "name": "Otra", "kind": "checking", "currency": "CLP",
            "scope": "personal", "visibility": "private" } }),
    );
    let mut state = b.hello_for(&a);
    let mut sent = String::new();
    while let Some(batch) = a.batch_for(&b, &state) {
        state = b.take(&a, &batch).unwrap().receipt;
        sent.push_str(&String::from_utf8(batch.bytes).unwrap());
    }
    assert!(sent.contains(&entry));
    for secret in [conflict.id.as_str(), "7654321", other.as_str()] {
        assert!(!sent.contains(secret), "{secret} was sent");
    }
    assert_eq!(amount(&b, &entry), "3000");
    assert_eq!(open(&a), [conflict]);
    assert_eq!(open(&b), []);
}

/// Every event at `info` and above that `f` emits (as in `tests/sync_exchange.rs`).
fn info_log(thread: &str, f: impl FnOnce() + Send) -> String {
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    static LOG: OnceLock<Buf> = OnceLock::new();
    let buf = LOG.get_or_init(|| {
        let buf = Buf::default();
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_thread_names(true)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buf
    });
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name(thread.into())
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap();
    });
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let mine: Vec<&str> = text.lines().filter(|l| l.contains(thread)).collect();
    mine.join("\n")
}

#[test]
fn a_conflict_is_logged_without_names_or_amounts() {
    let mut errors = Vec::new();
    let log = info_log("conflict-info-capture", || {
        let (mut a, b) = couple("conflict-log");
        let account = a.account("RESERVADO cuenta", "shared_full");
        let entry = a.spend(&account, &food(), "7654321", "RESERVADO gasto");
        push(&a, &b);
        a.tick();
        a.edit(&entry, clp("7654322"));
        b.edit(&entry, clp("7654323"));
        exchange(&a, &b, Order::FirstSends);
        let id = the_conflict(&a).id;
        answer(&a, UseOther);
        // It is closed by now.
        let again = a.app.lock().unwrap().answer_conflict(&id, UseOther);
        errors.push(again.unwrap_err());
    });
    assert_eq!(errors[0].code, ErrorCode::Conflict);
    assert!(log.contains("conflict"), "{log}");
    for text in errors.iter().map(|e| format!("{e} {e:?}")).chain([log]) {
        for secret in ["RESERVADO", "765432"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}
