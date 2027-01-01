//! Acceptance tests for M7 slice 6, part A: one entry changed on both Macs (REQ-710, REQ-711). One
//! test per criterion of the build plan, through the engine's contract, the app's commands and the
//! two functions on conflicts, on real database files. Names and amounts are synthetic.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::ErrorCode;
use mr_krabs_core::conflicts::{CannotUse, ConflictAnswer, ConflictKind, EntryConflict};
use mr_krabs_core::seed::seed_id;
use mrk_money::MAX_AMOUNT_MINOR;
use mrk_sync::entry::EntryVersion;
use mrk_sync::{MAX_BATCH_ROWS, SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "sync_exchange/mac.rs"]
mod mac;

use ConflictAnswer::{Keep, UseOther};
use ConflictKind::{EditVsDelete, EntryMoney};
use mac::{Mac, commit, couple, delivery, food, offer, pair, push, stage};

// ── Helpers ──

const RECEIVABLES: &str = "SELECT id FROM account WHERE system_role = 'receivable'";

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
    exchange_but(a, b, order, &[]);
}

/// For an account that its owner hid after sending it: see [`Mac::shared_but`]. TAKE OUT WITH 2A.
fn exchange_but(a: &Mac, b: &Mac, order: Order, hidden_later: &[&str]) {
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
    settle_but(&[a, b], hidden_later);
}

fn settle(macs: &[&Mac]) {
    settle_but(macs, &[]);
}
fn settle_but(macs: &[&Mac], hidden_later: &[&str]) {
    for _ in 0..6 {
        let mut batches = 0;
        for from in macs {
            for to in macs.iter().filter(|to| to.device != from.device) {
                batches += push(from, to);
            }
        }
        if batches == 0 {
            for mac in &macs[1..] {
                let first = macs[0];
                assert_eq!(mac.shared_but(hidden_later), first.shared_but(hidden_later));
                assert_eq!(
                    open_to_both(mac, hidden_later),
                    open_to_both(first, hidden_later)
                );
            }
            return;
        }
    }
    panic!("the copies never finish");
}

fn open(mac: &Mac) -> Vec<EntryConflict> {
    mac.app.lock().unwrap().open_conflicts().unwrap()
}
/// The same, with the accounts that only their owner sees left out.
fn open_to_both(mac: &Mac, hidden_later: &[&str]) -> Vec<EntryConflict> {
    let mut unseen = mac.lines(
        "SELECT id FROM account WHERE system_role = 'receivable' OR visibility <> 'shared_full'",
    );
    unseen.extend(hidden_later.iter().map(|id| (*id).to_owned()));
    let mut all = open(mac);
    for conflict in &mut all {
        // Each person's Mac may do other things with the same conflict.
        conflict.cannot_use = None;
        for part in &mut conflict.lost.parts {
            let is_unseen = |id: &String| unseen.contains(id);
            if part.account_id.as_ref().is_some_and(is_unseen) {
                part.leg = "hidden".into();
                part.account_id = None;
                part.status = None;
            }
        }
        conflict.lost.parts.sort();
    }
    all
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

/// Each was the first to delete it on its own Mac. Both name the same one, and when.
#[test]
fn a_conflict_of_an_entry_deleted_on_both_names_the_same_deletion_on_both() {
    for order in ORDERS {
        for is_b_later in [true, false] {
            let test = format!("both-deleted-{order:?}-{is_b_later}");
            let (mut a, mut b, entry) = with_a_money_conflict(&test);
            if is_b_later { &mut b } else { &mut a }.tick();
            a.delete(&entry);
            b.delete(&entry);
            exchange(&a, &b, order);
            let last = if is_b_later { &b } else { &a };
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry));
                assert_eq!(the_conflict(mac).in_force_device, last.device);
            }
        }
    }
}

/// Two Macs in sync, and the entry, or the account whose opening balance it is.
type Given = fn(&str) -> (Mac, Mac, String);
type Act = fn(&Mac, &str);

/// A way to change an entry's money, whose it is or its deletion, through the app.
struct Change {
    name: &'static str,
    given: Given,
    /// What the other Mac did a little before.
    loses: Act,
    made: Act,
    /// An import is changed on the Mac that made it.
    is_only_on_first: bool,
}

/// A conflict says who made the version in force and when by the parts and the people of the entry,
/// since keeping a version stamps only the entry itself. So every command that makes one has to
/// change those too. Left out: `reimbursement_create`, which closes a share and no money, and what
/// only writes a new entry.
#[test]
fn every_command_that_makes_a_version_is_named_as_its_author_on_both_macs() {
    fn settled(made: (Mac, Mac, String)) -> (Mac, Mac, String) {
        let (mut a, mut b, id) = made;
        later(&mut a, &mut b);
        exchange(&a, &b, Order::FirstSends);
        later(&mut a, &mut b);
        (a, b, id)
    }
    fn expense(test: &str) -> (Mac, Mac, String) {
        settled(at_home(test))
    }
    fn deleted(test: &str) -> (Mac, Mac, String) {
        let (a, b, entry) = expense(test);
        a.delete(&entry);
        settled((a, b, entry))
    }
    fn purchase(test: &str) -> (Mac, Mac, String) {
        let (a, b, _) = expense(test);
        let card = json!({ "name": "Tarjeta", "kind": "credit_card", "currency": "CLP",
            "scope": "personal", "visibility": "shared_full", "statementDay": 20, "dueDay": 5 });
        let card = a.ok("account_create", json!({ "input": card }))["id"].clone();
        let input = json!({ "type": "installment_purchase", "accountId": card,
            "categoryId": food(), "price": clp("90000")["amount"], "installments": 3,
            "installmentAmount": clp("30000")["amount"], "date": "2026-11-02",
            "description": "refrigerador" });
        let made = a.ok("tx_create", json!({ "input": input }));
        settled((a, b, made["id"].as_str().unwrap().to_owned()))
    }
    fn settlement(test: &str) -> (Mac, Mac, String) {
        let (a, b, entry) = expense(test);
        let theirs = b.account("De Beto", "shared_full");
        push(&b, &a);
        let input = json!({ "fromAccountId": account_of(&a, &entry), "toAccountId": theirs,
                            "amount": clp("4000")["amount"], "date": "2026-11-20" });
        let paid = a.ok("settlement_create", json!({ "input": input }));
        settled((a, b, paid["id"].as_str().unwrap().to_owned()))
    }
    /// Of the household, so that both may change it.
    fn open_with(mac: &Mac, id: &str, amount: Option<&str>) -> String {
        let mut input = json!({ "name": "Común", "kind": "checking", "currency": "CLP",
                                "scope": "household" });
        if let Some(amount) = amount {
            input["openingBalance"] = clp(amount);
            input["openingBalance"]["date"] = json!("2026-11-01");
        }
        let made = if id.is_empty() {
            mac.ok("account_create", json!({ "input": input }))
        } else {
            mac.ok("account_update", json!({ "id": id, "input": input }))
        };
        made["id"].as_str().unwrap().to_owned()
    }
    fn opening(test: &str) -> (Mac, Mac, String) {
        let (a, b, _) = expense(test);
        let account = open_with(&a, "", Some("1000"));
        settled((a, b, account))
    }
    fn no_opening(test: &str) -> (Mac, Mac, String) {
        let (a, b, account) = opening(test);
        open_with(&a, &account, None);
        settled((a, b, account))
    }
    fn to_import(test: &str) -> (Mac, Mac, String) {
        let (a, b, entry) = expense(test);
        a.account("Ahorro propio", "shared_full");
        settled((a, b, entry))
    }
    fn convert(mac: &Mac, entry: &str) {
        let savings = mac.text("SELECT id FROM account WHERE name = 'Ahorro propio'");
        let batch = stage(mac, &savings, "06/11/2026;ABONO;6.000");
        let choice = json!({ "choice": { "type": "convert", "entryId": entry } });
        assert_eq!(commit(mac, &batch, choice)["type"], "committed");
    }
    fn converted(test: &str) -> (Mac, Mac, String) {
        let (a, b, entry) = to_import(test);
        convert(&a, &entry);
        settled((a, b, entry))
    }
    fn imported(test: &str) -> (Mac, Mac, String) {
        let (a, b, entry) = expense(test);
        let batch = stage(&a, &account_of(&a, &entry), "20/11/2026;COMPRA;-3.000");
        let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
        assert_eq!(commit(&a, &batch, patch)["type"], "committed");
        let made = a.text("SELECT id FROM journal_entry WHERE import_batch_id IS NOT NULL");
        settled((a, b, made))
    }
    fn undo(mac: &Mac, _: &str) {
        let batch = mac.text("SELECT id FROM import_batch");
        let token = mac.ok("import_undo_preview", json!({ "id": batch }))["token"].clone();
        let input = json!({ "batchId": batch, "token": token });
        let undone = mac.ok("import_undo", json!({ "input": input }));
        assert_eq!(undone["type"], "undone");
    }
    fn other_amount(mac: &Mac, entry: &str) {
        mac.edit(entry, clp("8000"));
    }
    fn other_words(mac: &Mac, entry: &str) {
        let sql = "UPDATE journal_entry SET description = 'otra' WHERE id = ";
        mac.forge("journal_entry", entry, &format!("{sql}'{entry}'"));
    }
    fn restore(mac: &Mac, entry: &str) {
        mac.ok("tx_restore", json!({ "id": entry }));
    }
    fn restore_with_another(mac: &Mac, entry: &str) {
        restore(mac, entry);
        other_amount(mac, entry);
    }
    fn to_own_account(mac: &Mac, entry: &str) {
        let account = mac.account("Otra", "shared_full");
        mac.edit(entry, json!({ "accountId": account }));
    }
    fn as_refund(mac: &Mac, entry: &str) {
        let input = json!({ "type": "refund", "accountId": account_of(mac, entry),
            "categoryId": food(), "amount": clp("6000")["amount"], "date": "2026-11-05" });
        mac.ok("tx_update", json!({ "id": entry, "input": input }));
    }
    fn another_transfer(mac: &Mac, entry: &str) {
        let now = tx(mac, entry);
        let input = json!({ "type": "transfer", "fromAccountId": now["accountId"],
            "toAccountId": now["toAccountId"], "amount": clp("8000")["amount"],
            "date": "2026-11-05" });
        mac.ok("tx_update", json!({ "id": entry, "input": input }));
    }
    fn on_either(name: &'static str, given: Given, loses: Act, made: Act) -> Change {
        Change {
            name,
            given,
            loses,
            made,
            is_only_on_first: false,
        }
    }
    fn on_first(name: &'static str, given: Given, loses: Act, made: Act) -> Change {
        Change {
            is_only_on_first: true,
            ..on_either(name, given, loses, made)
        }
    }
    let all = [
        on_either("amount", expense, other_amount, |mac, e| {
            mac.edit(e, clp("7000"));
        }),
        on_either("account", expense, other_amount, to_own_account),
        on_either("split", expense, other_amount, |mac, e| {
            mac.edit(e, json!({ "split": mac.halves() }));
        }),
        on_either("no-split", with_a_shared_expense, other_amount, |mac, e| {
            mac.edit(e, json!({ "split": null }));
        }),
        on_either("payer", with_a_shared_expense, other_amount, to_own_account),
        on_either("whose", expense, other_amount, |mac, e| {
            mac.edit(e, json!({ "attributedMemberId": mac.me() }));
        }),
        on_either("income", expense, other_amount, |mac, e| {
            retype(mac, e, "income");
        }),
        on_either("transfer", expense, other_amount, |mac, e| {
            retype(mac, e, "transfer");
        }),
        on_either("refund", expense, other_amount, as_refund),
        on_either("delete", expense, other_amount, Mac::delete),
        on_either("restore", deleted, restore_with_another, restore),
        // The two cases that the simulation found: the other Mac never heard that it was deleted.
        on_either("delete-and-restore", expense, other_amount, |mac, e| {
            mac.delete(e);
            restore(mac, e);
        }),
        on_either("purchase", purchase, other_words, Mac::delete),
        on_either("settlement", settlement, other_words, Mac::delete),
        on_either(
            "opening",
            opening,
            |mac, id| drop(open_with(mac, id, Some("3000"))),
            |mac, id| drop(open_with(mac, id, Some("2000"))),
        ),
        on_either(
            "opening-removed",
            opening,
            |mac, id| drop(open_with(mac, id, Some("3000"))),
            |mac, id| drop(open_with(mac, id, None)),
        ),
        on_either(
            "opening-back",
            no_opening,
            |mac, id| drop(open_with(mac, id, Some("3000"))),
            |mac, id| drop(open_with(mac, id, Some("1000"))),
        ),
        on_either(
            "answer",
            with_a_money_conflict,
            |mac, e| mac.edit(e, clp("9000")),
            |mac, _| answer(mac, UseOther),
        ),
        on_first("import-converts", to_import, other_amount, convert),
        on_first("undo-of-conversion", converted, another_transfer, undo),
        on_first("undo-of-import", imported, other_amount, undo),
    ];
    for change in all {
        for order in [Order::FirstSends, Order::SecondSends] {
            for is_on_first in [true, false] {
                if change.is_only_on_first && !is_on_first {
                    continue;
                }
                let test = format!("author-{}-{order:?}-{is_on_first}", change.name);
                let (mut a, mut b, id) = (change.given)(&test);
                let (author, other) = if is_on_first {
                    (&mut a, &mut b)
                } else {
                    (&mut b, &mut a)
                };
                other.tick();
                (change.loses)(other, &id);
                author.set_now(other.now() + 5_000);
                (change.made)(author, &id);
                let made = (author.device.clone(), author.now());
                let loser = other.device.clone();
                exchange(&a, &b, order);
                for mac in [&a, &b] {
                    let found = the_conflict(mac);
                    let in_force = (found.in_force_device, found.in_force_at_ms);
                    assert_eq!(in_force, made, "{test}");
                    assert_eq!(found.lost_device, loser, "{test}");
                }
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
fn the_same_answer_given_on_both_at_once_closes_the_conflict() {
    for order in ORDERS {
        for choice in [Keep, UseOther] {
            let (a, b, entry) = with_a_money_conflict(&format!("both-{order:?}-{choice:?}"));
            answer(&a, choice);
            answer(&b, choice);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                let holds = if choice == Keep { "3000" } else { "2000" };
                assert_eq!((amount(mac, &entry), open(mac)), (holds.into(), vec![]));
            }
        }
    }
}

#[test]
fn only_an_answer_closes_a_conflict_unless_both_versions_end_up_the_same() {
    type Change = fn(&Mac, &str);
    let restore: Change = |mac, id| drop(mac.ok("tx_restore", json!({ "id": id })));
    let changes: [(&str, Change, Option<ConflictKind>); 5] = [
        (
            "description",
            |m, id| m.edit(id, json!({ "description": "otro" })),
            Some(EntryMoney),
        ),
        ("money", |m, id| m.edit(id, clp("4000")), Some(EntryMoney)),
        ("delete", |m, id| m.delete(id), Some(EditVsDelete)),
        ("restore", restore, Some(EntryMoney)),
        ("same", |m, id| m.edit(id, clp("2000")), None),
    ];
    for order in ORDERS {
        for is_on_first in [true, false] {
            for (what, change, left) in changes {
                let test = format!("closes-{what}-{order:?}-{is_on_first}");
                let (mut a, mut b, entry) = match what {
                    "restore" => with_a_deleted_edit(&test),
                    _ => with_a_money_conflict(&test),
                };
                let before = the_conflict(&a);
                change(if is_on_first { &a } else { &b }, &entry);
                exchange(&a, &b, order);
                for mac in [&a, &b] {
                    let kinds: Vec<_> = open(mac).iter().map(|c| c.kind).collect();
                    assert_eq!(kinds, Vec::from_iter(left), "{what}");
                }
                if left.is_some() {
                    assert_eq!(the_conflict(&a).lost, before.lost, "{what}");
                    later(&mut a, &mut b);
                    answer(if is_on_first { &b } else { &a }, Keep);
                    exchange(&a, &b, order);
                    assert_eq!((open(&a), open(&b)), (vec![], vec![]), "{what}");
                }
            }
        }
    }
}

/// "b" edits it again, knowing of the version that lost, before "a" has heard that it did.
#[test]
fn an_edit_never_closes_a_conflict_that_the_other_mac_never_had_open() {
    let (mut a, mut b, entry) = with_an_expense("never-open");
    a.edit(&entry, clp("2000"));
    b.tick();
    b.edit(&entry, clp("3000"));
    push(&a, &b);
    assert_eq!(amount_of(&the_conflict(&b).lost), 2000);
    later(&mut a, &mut b);
    b.edit(&entry, clp("4000"));
    push(&b, &a);
    assert_eq!(amount(&a, &entry), "4000");
    assert_eq!(amount_of(&the_conflict(&a).lost), 2000);
}

#[test]
fn an_answer_about_one_persons_version_leaves_the_other_persons_open() {
    for order in ORDERS {
        // 2.000 of "a" lost, and 3.000 of "b" is in force.
        let (mut a, mut b, entry) = with_a_money_conflict(&format!("two-lost-{order:?}"));
        b.edit(&entry, clp("3200"));
        a.tick();
        a.edit(&entry, clp("3500"));
        exchange(&a, &b, order);
        let lost =
            |mac: &Mac| -> BTreeSet<i64> { open(mac).iter().map(|c| amount_of(&c.lost)).collect() };
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), "3500");
            assert_eq!(lost(mac), BTreeSet::from([2000, 3200]));
        }
        later(&mut a, &mut b);
        let of_b = open(&a).into_iter().find(|c| c.lost_device == b.device);
        let id = of_b.unwrap().id;
        a.app.lock().unwrap().answer_conflict(&id, Keep).unwrap();
        exchange(&a, &b, order);
        assert_eq!(lost(&b), BTreeSet::from([2000]));
        later(&mut a, &mut b);
        answer(&b, UseOther);
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            assert_eq!((amount(mac, &entry), open(mac)), ("2000".into(), vec![]));
        }
    }
}

#[test]
fn an_edit_made_without_knowing_of_an_answer_opens_the_conflict_again() {
    for order in ORDERS {
        for choice in [Keep, UseOther] {
            let test = format!("unheard-answer-{order:?}-{choice:?}");
            let (a, mut b, entry) = with_a_money_conflict(&test);
            answer(&a, choice);
            b.tick();
            b.edit(&entry, clp("4000"));
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert_eq!(amount(mac, &entry), "4000");
                assert_eq!(amount_of(&the_conflict(mac).lost), 2000);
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
            refuses_the_other(mac, CannotUse::Changed);
        }
        answer(&a, Keep);
        exchange(&a, &b, Order::FirstSends);
        assert_eq!(open(&b), []);
        assert_eq!(amount(&b, &entry), "3000");
    }
}

/// What a statement confirmed isn't edited, and nothing over the limit is written (DEC-771), though
/// this Mac had that version from before.
#[test]
fn a_version_is_not_used_over_a_reconciled_side_nor_over_the_limit() {
    let (a, _b, entry) = with_a_money_conflict("reconciled");
    assert_eq!(the_conflict(&a).cannot_use, None);
    let account = account_of(&a, &entry);
    a.exec(&format!(
        "INSERT INTO reconciliation (id, account_id, statement_date, statement_balance_minor, \
             status, hlc, hlc_device) VALUES ('r', '{account}', '2026-11-30', 0, 'balanced', 0, ''); \
         UPDATE posting SET status = 'reconciled', reconciliation_id = 'r' \
             WHERE entry_id = '{entry}' AND account_id = '{account}';"
    ));
    refuses_the_other(&a, CannotUse::Changed);

    for (over, refusal) in [(0, None), (1, Some(CannotUse::Changed))] {
        let (a, _b, _) = with_a_money_conflict(&format!("limit-{over}"));
        let mut lost: Value =
            serde_json::from_str(&a.text("SELECT lost_json FROM sync_conflict")).unwrap();
        for part in lost["parts"].as_array_mut().unwrap() {
            let sign = part["amount_minor"].as_i64().unwrap().signum();
            part["amount_minor"] = json!(sign * (MAX_AMOUNT_MINOR + over));
        }
        a.exec(&format!("UPDATE sync_conflict SET lost_json = '{lost}'"));
        assert_eq!(the_conflict(&a).cannot_use, refusal);
    }
}

// ── What is no new conflict ──

#[test]
fn an_edit_made_after_another_arrived_and_lost_leaves_the_same_conflict_open() {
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
    // The one there was, against the new edit: only an answer closes it (DEC-776).
    assert_eq!(amount_of(&the_conflict(&a).lost), 2000);
    assert_eq!(amount(&b, &entry), "4000");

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
        (
            "over the limit",
            with_lost(&|l| {
                for p in l["parts"].as_array_mut().unwrap() {
                    let sign = p["amount_minor"].as_i64().unwrap().signum();
                    p["amount_minor"] = json!(sign * (MAX_AMOUNT_MINOR + 1));
                }
            }),
        ),
    ] {
        let before = a.everything();
        let answer = a.engine.apply(&b.peer(), &bytes).map(|x| x.changed);
        assert_eq!(answer, Err(SyncError::Malformed), "{what}");
        assert_eq!(a.everything(), before, "{what}");
    }
    assert!(a.engine.apply(&b.peer(), &good).unwrap().changed > 0);
}

/// DEC-771. It would wait in a conflict that the other Mac then refuses for good.
#[test]
fn an_amount_over_the_limit_is_refused_also_when_it_would_wait() {
    let (a, mut b, entry) = at_home("limit-waits");
    share_with_a_friend(&a, &entry);
    b.tick();
    b.edit(&entry, clp("8000"));
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    for group in batch["groups"].as_array_mut().unwrap() {
        for row in group["rows"].as_array_mut().unwrap() {
            let amount = row["fields"]["amount_minor"][0].as_i64();
            if let Some(amount) = amount.filter(|_| row["table"] == "posting") {
                let over = json!(amount.signum() * (MAX_AMOUNT_MINOR + 1));
                row["fields"]["amount_minor"][0] = over;
            }
        }
    }
    let before = a.everything();
    let bytes = serde_json::to_vec(&batch).unwrap();
    let answer = a.engine.apply(&b.peer(), &bytes).map(|x| x.changed);
    assert_eq!(answer, Err(SyncError::Malformed));
    assert_eq!(a.everything(), before);
    assert_eq!(a.engine.apply(&b.peer(), &good).unwrap().conflicts, 1);
}

/// The third copy has this Mac's edit, which lost here meanwhile, and edits on top of it.
#[test]
fn a_stamp_of_this_mac_is_accepted_when_its_log_has_it_and_not_otherwise() {
    for is_forged_first in [false, true] {
        a_third_copy_sends_a_stamp_of_this_mac(is_forged_first);
    }
}
fn a_third_copy_sends_a_stamp_of_this_mac(is_forged_first: bool) {
    let test = format!("own-stamp-{is_forged_first}");
    let (mut a, mut b) = couple(&test);
    let mut c = Mac::new(&test, 3);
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
    // "b" didn't know of the 2.000 of "a".
    let of_b = ("3000".to_owned(), open(&a));
    assert_eq!((amount(&a, &entry), of_b.1.len()), ("3000".into(), 1));
    c.set_now(b.now() + 60_000);
    c.edit(&entry, json!({ "split": c.halves() }));
    let good = c.batch_for(&a, &a.hello_for(&c)).unwrap().bytes;
    if !is_forged_first {
        assert!(a.engine.apply(&c.peer(), &good).unwrap().changed > 0);
        assert_eq!(
            (amount(&a, &entry), is_split(&a, &entry)),
            ("2000".into(), true)
        );
        return;
    }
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
    // It isn't later than what this Mac has sent since: the entry is left out, and nothing says so.
    let later = a.spend(&account, &food(), "10", "té");
    push(&a, &b);
    let forged = serde_json::to_vec(&batch).unwrap();
    a.engine.apply(&c.peer(), &forged).unwrap();
    assert_eq!((amount(&a, &entry), open(&a)), of_b);
    a.delete(&later);
    // Who sent that has said that all of its changes had gone: the entry comes with its next one.
    c.edit(&entry, json!({ "description": "pan y té" }));
    push(&c, &a);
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
    let (mut errors, mut ids) = (Vec::new(), Vec::new());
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
        ids.extend([entry, id]);
    });
    assert_eq!(errors[0].code, ErrorCode::Conflict);
    assert!(log.contains("conflict"), "{log}");
    // X-772.
    assert!(ids.iter().all(|id| !log.contains(id)), "{log}");
    for text in errors.iter().map(|e| format!("{e} {e:?}")).chain([log]) {
        for secret in ["RESERVADO", "765432"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

// ── Shares of friends, and purchases in cuotas (DEC-755) ──

/// As [`with_an_expense`], of 6.000, with each Mac knowing whose the other one is.
fn at_home(test: &str) -> (Mac, Mac, String) {
    let (a, b, entry) = with_an_expense(test);
    for (mac, other) in [(&a, &b), (&b, &a)] {
        mac.exec(&format!(
            "UPDATE device SET member_id = '{}' WHERE is_local = 0",
            other.me()
        ));
    }
    a.edit(&entry, clp("6000"));
    push(&a, &b);
    (a, b, entry)
}

fn share_with_a_friend(mac: &Mac, entry: &str) {
    mac.edit(entry, json!({ "split": mac.with_a_friend() }));
}
/// The friend's share of an expense, or null.
fn friends_share(mac: &Mac, entry: &str) -> Value {
    let split = tx(mac, entry)["split"].clone();
    let shares = split["shares"].as_array().cloned().unwrap_or_default();
    let mut shares = shares.into_iter();
    shares
        .find(|s| s["participantId"].is_string())
        .unwrap_or_default()
}
/// The friend and the amount of the only friend's share of a version, as it is kept.
fn friend_in(version: &EntryVersion) -> (String, i64) {
    let version = serde_json::to_value(version).unwrap();
    let shares = version["shares"].as_array().unwrap().clone();
    let of_friends = |s: &&Value| s["participant_id"].is_string();
    let shares: Vec<&Value> = shares.iter().filter(of_friends).collect();
    assert_eq!(shares.len(), 1, "{version}");
    let friend = shares[0]["participant_id"].as_str().unwrap();
    (
        friend.to_owned(),
        shares[0]["amount_minor"].as_i64().unwrap(),
    )
}
/// What friends owe, by the settling up.
fn owed(mac: &Mac) -> i64 {
    let summary = mac.ok("settle_up_summary", json!({}));
    let receivables = summary["receivables"].as_array().unwrap().iter();
    let minor = |r: &Value| {
        r["amount"]["minor"]
            .as_str()
            .unwrap()
            .parse::<i64>()
            .unwrap()
    };
    receivables.map(minor).sum()
}
/// What the only "Por cobrar" of this Mac holds.
fn receivable_balance(mac: &Mac) -> String {
    let account = mac.text(RECEIVABLES);
    let account = mac.ok("account_get", json!({ "id": account }));
    account["balance"]["minor"].as_str().unwrap().to_owned()
}
/// The friend pays their share back into the account that paid the expense.
fn reimburse(mac: &Mac, entry: &str) -> String {
    let share = friends_share(mac, entry);
    let input = json!({ "participantId": share["participantId"], "shareIds": [share["id"]],
                        "toAccountId": tx(mac, entry)["accountId"], "date": "2026-11-25" });
    let made = mac.ok("reimbursement_create", json!({ "input": input }));
    made["id"].as_str().unwrap().to_owned()
}
/// The other version can't be chosen on this Mac: the list says why, and neither that nor trying
/// writes anything.
fn refuses_the_other(mac: &Mac, why: CannotUse) {
    let before = mac.everything();
    let conflict = the_conflict(mac);
    assert_eq!(conflict.cannot_use, Some(why));
    let id = conflict.id;
    let refused = mac.app.lock().unwrap().answer_conflict(&id, UseOther);
    assert_eq!(refused.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(mac.everything(), before);
}

/// "a" shared it with a friend, and "b" made it 8.000 later without knowing: that waits.
fn with_an_edit_that_waits(test: &str, order: Order) -> (Mac, Mac, String) {
    let (mut a, mut b, entry) = at_home(test);
    share_with_a_friend(&a, &entry);
    b.tick();
    b.edit(&entry, clp("8000"));
    exchange(&a, &b, order);
    later(&mut a, &mut b);
    (a, b, entry)
}

/// The friend paid "a" back, and "b" made it 8.000 before or after without knowing.
fn with_a_reimbursement(test: &str, order: Order, is_edit_later: bool) -> (Mac, Mac, String) {
    let (mut a, mut b, entry) = at_home(test);
    if is_edit_later { &mut b } else { &mut a }.tick();
    share_with_a_friend(&a, &entry);
    reimburse(&a, &entry);
    b.edit(&entry, clp("8000"));
    exchange(&a, &b, order);
    later(&mut a, &mut b);
    (a, b, entry)
}

#[test]
fn an_expense_with_a_friends_share_holds_against_the_partners_changes() {
    for order in ORDERS {
        for is_share_later in [true, false] {
            for is_a_deletion in [false, true] {
                let test = format!("friend-{order:?}-{is_share_later}-{is_a_deletion}");
                let (mut a, mut b, entry) = at_home(&test);
                if is_share_later { &mut a } else { &mut b }.tick();
                share_with_a_friend(&a, &entry);
                if is_a_deletion {
                    b.delete(&entry);
                } else {
                    b.edit(&entry, clp("8000"));
                }
                exchange(&a, &b, order);
                let friend = a.text("SELECT id FROM external_participant");
                for mac in [&a, &b] {
                    assert!(!is_deleted(mac, &entry));
                    assert_eq!((amount(mac, &entry), owed(mac)), ("6000".into(), 3000));
                    let share = friends_share(mac, &entry);
                    assert_eq!(share["participantId"], json!(friend));
                    let conflict = the_conflict(mac);
                    assert_eq!(conflict.lost_device, b.device);
                    assert_eq!(conflict.lost.is_deleted, is_a_deletion);
                    if !is_a_deletion {
                        assert_eq!(conflict.kind, EntryMoney);
                        assert_eq!(amount_of(&conflict.lost), 8000);
                    }
                }
                assert_eq!(receivable_balance(&a), "3000");
            }
        }
    }
}

#[test]
fn only_the_owner_uses_a_version_without_the_friends_share() {
    for order in ORDERS {
        let (a, b, entry) = with_an_edit_that_waits(&format!("friend-gone-{order:?}"), order);
        // The version in force names an account that "b" doesn't have (DEC-706 Q8).
        refuses_the_other(&b, CannotUse::OtherMac);
        answer(&a, UseOther);
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            assert_eq!((amount(mac, &entry), owed(mac)), ("8000".into(), 0));
            assert_eq!(friends_share(mac, &entry), Value::Null);
            assert_eq!(open(mac), [], "{order:?} {}", mac.device);
        }
        assert_eq!(receivable_balance(&a), "0");
    }
}

#[test]
fn a_reimbursement_stands_against_an_edit_made_before_or_after_it() {
    for order in ORDERS {
        for is_edit_later in [true, false] {
            let test = format!("repaid-{order:?}-{is_edit_later}");
            let (a, b, entry) = with_a_reimbursement(&test, order, is_edit_later);
            for mac in [&a, &b] {
                assert_eq!(amount(mac, &entry), "6000");
                let share = friends_share(mac, &entry);
                assert!(share["settledEntryId"].is_string(), "{share}");
                assert_eq!(owed(mac), 0);
                let conflict = the_conflict(mac);
                assert_eq!(conflict.kind, EntryMoney);
                assert_eq!(amount_of(&conflict.lost), 8000);
                assert_eq!(conflict.lost_device, b.device);
            }
            assert_eq!(receivable_balance(&a), "0");
        }
    }
}

#[test]
fn an_edit_against_a_reimbursement_can_be_used_only_once_that_is_deleted() {
    for is_edit_later in [true, false] {
        let test = format!("repaid-use-{is_edit_later}");
        let (mut a, mut b, entry) = with_a_reimbursement(&test, Order::FirstSends, is_edit_later);
        refuses_the_other(&a, CannotUse::Reimbursed);
        refuses_the_other(&b, CannotUse::OtherMac);
        let share = friends_share(&a, &entry);
        a.delete(share["settledEntryId"].as_str().unwrap());
        exchange(&a, &b, Order::FirstSends);
        later(&mut a, &mut b);
        // Deleting it answers nothing: the edit is still there to choose.
        assert_eq!(amount_of(&the_conflict(&b).lost), 8000);
        answer(&a, UseOther);
        exchange(&a, &b, Order::FirstSends);
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), "8000");
            assert_eq!(friends_share(mac, &entry), Value::Null);
            assert_eq!(owed(mac), 0);
            assert_eq!(open(mac), []);
        }
    }
}

#[test]
fn a_reimbursement_stands_against_a_deletion_which_can_be_used_once_it_is_deleted() {
    for order in ORDERS {
        for is_deletion_later in [true, false] {
            let test = format!("repaid-deleted-{order:?}-{is_deletion_later}");
            let (mut a, mut b, entry) = at_home(&test);
            if is_deletion_later { &mut b } else { &mut a }.tick();
            share_with_a_friend(&a, &entry);
            let paid = reimburse(&a, &entry);
            b.delete(&entry);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(!is_deleted(mac, &entry));
                assert_eq!(friends_share(mac, &entry)["settledEntryId"], json!(paid));
                let conflict = the_conflict(mac);
                assert_eq!(conflict.kind, EditVsDelete);
                assert!(conflict.lost.is_deleted);
                assert_eq!(conflict.lost_device, b.device);
            }
            refuses_the_other(&a, CannotUse::Reimbursed);
            refuses_the_other(&b, CannotUse::OtherMac);
            assert_eq!(receivable_balance(&a), "0");

            later(&mut a, &mut b);
            a.delete(&paid);
            exchange(&a, &b, order);
            later(&mut a, &mut b);
            assert!(the_conflict(&b).lost.is_deleted);
            answer(&a, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry));
                assert_eq!((owed(mac), open(mac)), (0, vec![]));
            }
            assert_eq!(receivable_balance(&a), "0");
        }
    }
}

/// The share arrives as still open, and its reimbursement a batch later (N-735). In between the
/// other Mac keeps its own version, and finds a conflict with the one that ends in force.
#[test]
fn a_conflict_that_says_the_same_as_what_is_in_force_is_not_open() {
    for is_a_deletion in [true, false] {
        for is_b_heard_first in [true, false] {
            let test = format!("batch-behind-{is_a_deletion}-{is_b_heard_first}");
            let (a, mut b, entry) = at_home(&test);
            share_with_a_friend(&a, &entry);
            b.tick();
            if is_a_deletion {
                b.delete(&entry);
            } else {
                b.edit(&entry, clp("8000"));
            }
            let first = a.batch_for(&b, &b.hello_for(&a)).unwrap();
            b.take(&a, &first).unwrap();
            assert_eq!(is_deleted(&b, &entry), is_a_deletion);
            assert_eq!(friend_in(&the_conflict(&b).lost).1, 3000);
            reimburse(&a, &entry);
            if is_b_heard_first {
                // What "b" sends says so before the rest arrives.
                push(&b, &a);
            }
            exchange(&a, &b, Order::FirstSends);
            for mac in [&a, &b] {
                assert!(!is_deleted(mac, &entry));
                assert_eq!(amount(mac, &entry), "6000");
                assert!(friends_share(mac, &entry)["settledEntryId"].is_string());
                let conflict = the_conflict(mac);
                assert_eq!(conflict.lost.is_deleted, is_a_deletion);
                assert_eq!(conflict.lost_device, b.device);
            }
        }
    }
}

/// "b" answers about the version of "a" while "a" closes that same conflict, as the friend paid and
/// its version is in force after all.
#[test]
fn an_answer_given_while_the_other_mac_closes_its_own_version_ends_the_same_on_both() {
    for order in ORDERS {
        for is_b_later in [true, false] {
            let (mut a, mut b, entry) = at_home(&format!("closed-{order:?}-{is_b_later}"));
            share_with_a_friend(&a, &entry);
            b.tick();
            b.edit(&entry, clp("8000"));
            let first = a.batch_for(&b, &b.hello_for(&a)).unwrap();
            b.take(&a, &first).unwrap();
            assert_eq!(the_conflict(&b).lost_device, a.device);
            later(&mut a, &mut b);
            if is_b_later { &mut b } else { &mut a }.tick();
            reimburse(&a, &entry);
            push(&b, &a);
            answer(&b, Keep);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert_eq!((amount(mac, &entry), owed(mac)), ("6000".into(), 0));
                // What "b" wanted may still be chosen. That of "a" is in force.
                assert!(open(mac).iter().all(|c| c.lost_device == b.device));
            }
        }
    }
}

/// The reimbursement doesn't fit beside a batch full of accounts, so the share goes as open (F114),
/// and "b" finds its conflict before the rest comes.
#[test]
fn a_conflict_found_while_a_reimbursement_is_held_back_ends_with_the_other_version_only() {
    for is_a_deletion in [true, false] {
        let (a, mut b, entry) = at_home(&format!("held-back-{is_a_deletion}"));
        share_with_a_friend(&a, &entry);
        reimburse(&a, &entry);
        let parts = a.int(&format!(
            "SELECT (SELECT count(*) FROM posting WHERE entry_id = '{entry}') \
             + (SELECT count(*) FROM entry_share WHERE entry_id = '{entry}')"
        ));
        // The entry and the friend, and one row to spare: a reimbursement is three.
        let room = i64::try_from(MAX_BATCH_ROWS).unwrap() - parts - 3;
        for n in 0..room {
            a.account(&format!("Otra {n}"), "shared_full");
        }
        b.tick();
        if is_a_deletion {
            b.delete(&entry);
        } else {
            b.edit(&entry, clp("8000"));
        }
        let first = a.batch_for(&b, &b.hello_for(&a)).unwrap();
        assert!(first.remaining > 0, "the reimbursement waits");
        b.take(&a, &first).unwrap();
        assert_eq!(is_deleted(&b, &entry), is_a_deletion);
        let found = the_conflict(&b);
        assert_eq!(found.lost_device, a.device);
        assert!(
            found
                .lost
                .shares
                .iter()
                .all(|s| s.settled_entry_id.is_none())
        );

        exchange(&a, &b, Order::FirstSends);
        for mac in [&a, &b] {
            assert!(!is_deleted(mac, &entry));
            assert_eq!((amount(mac, &entry), owed(mac)), ("6000".into(), 0));
            let conflict = the_conflict(mac);
            assert_eq!(conflict.lost.is_deleted, is_a_deletion);
            assert_eq!(conflict.lost_device, b.device);
        }
    }
}

#[test]
fn a_purchase_in_cuotas_is_deleted_and_brought_back_with_its_plan() {
    let live = "SELECT (SELECT count(*) FROM installment_plan WHERE deleted = 0) || ' ' || \
                (SELECT count(*) FROM installment WHERE deleted = 0)";
    for order in ORDERS {
        // The app never edits one: only a category that is merged changes it.
        for what in ["description", "category"] {
            let (a, mut b, _) = at_home(&format!("cuotas-{order:?}-{what}"));
            let pets = a.category("Mascotas");
            let card = json!({ "name": "Tarjeta", "kind": "credit_card", "currency": "CLP",
                "scope": "personal", "visibility": "shared_full", "statementDay": 20,
                "dueDay": 5 });
            let card = a.ok("account_create", json!({ "input": card }))["id"].clone();
            let purchase = json!({ "type": "installment_purchase", "accountId": card,
                "categoryId": pets, "price": clp("90000")["amount"], "installments": 3,
                "installmentAmount": clp("30000")["amount"], "date": "2026-11-02",
                "description": "refrigerador" });
            let made = a.ok("tx_create", json!({ "input": purchase }));
            let entry = made["id"].as_str().unwrap().to_owned();
            exchange(&a, &b, Order::FirstSends);
            let plan = tx(&a, &entry)["installment"].clone();
            assert_eq!(plan["schedule"].as_array().unwrap().len(), 3);

            a.delete(&entry);
            b.tick();
            if what == "description" {
                let sql = "UPDATE journal_entry SET description = 'cocina' WHERE id = ";
                b.forge("journal_entry", &entry, &format!("{sql}'{entry}'"));
                b.tick();
            } else {
                let merge = json!({ "id": pets, "mergeIntoId": delivery() });
                b.ok("category_delete", json!({ "input": merge }));
            }
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry), "{what}");
                assert_eq!(the_conflict(mac).kind, EditVsDelete);
                assert_eq!(mac.text(live), "0 0");
            }

            b.tick();
            answer(&b, UseOther);
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                let back = tx(mac, &entry);
                assert_eq!(back["deleted"], false);
                assert_eq!(back["installment"], plan);
                assert_eq!(mac.text(live), "1 3");
                match what {
                    "description" => assert_eq!(back["description"], "cocina"),
                    _ => assert_eq!(back["categoryId"], json!(delivery())),
                }
                assert_eq!(open(mac), []);
            }
        }
    }
}

/// "a" deleted it, and "b" described it: the version that lost has the friend's part.
#[test]
fn a_lost_version_keeps_the_por_cobrar_whole_for_its_owner_and_hidden_for_the_partner() {
    for order in ORDERS {
        let (mut a, mut b, entry) = at_home(&format!("hidden-{order:?}"));
        share_with_a_friend(&a, &entry);
        push(&a, &b);
        later(&mut a, &mut b);
        a.delete(&entry);
        let now = tx(&b, &entry);
        let details = json!({ "id": entry, "date": now["date"], "description": "corregida",
                              "memo": now["memo"], "categoryId": now["categoryId"] });
        b.ok("tx_edit_details", json!({ "input": details }));
        exchange(&a, &b, order);
        later(&mut a, &mut b);

        let receivable = a.text(RECEIVABLES);
        let part_of = |mac: &Mac| {
            let conflict = the_conflict(mac);
            assert_eq!(conflict.kind, EditVsDelete);
            assert_eq!(friend_in(&conflict.lost).1, 3000);
            let mut parts = conflict.lost.parts.into_iter();
            parts.find(|p| p.amount_minor == 3000 && p.category_id.is_none())
        };
        let mine = part_of(&a).expect("the friend's part, whole");
        assert_eq!(mine.account_id.as_ref(), Some(&receivable));
        let theirs = part_of(&b).expect("the friend's part, hidden");
        assert_eq!((theirs.leg.as_str(), theirs.account_id), ("hidden", None));
        let is_told = |line: &String| line.contains(&receivable);
        assert!(!b.everything().iter().any(is_told), "its account was sent");

        refuses_the_other(&b, CannotUse::OtherMac);
        answer(&a, UseOther);
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            assert_eq!((amount(mac, &entry), owed(mac)), ("6000".into(), 3000));
            assert_eq!(tx(mac, &entry)["description"], "corregida");
            assert_eq!(open(mac), []);
        }
        assert_eq!(receivable_balance(&a), "3000");
    }
}

/// "b" was sent the friend's part, hidden, and so can't change the money. A modified app leaves
/// the part out, and says that it knew all that "a" had done.
#[test]
fn a_version_that_leaves_a_friends_part_out_never_lowers_the_debt() {
    for is_a_deletion in [false, true] {
        let (mut a, mut b, entry) = at_home(&format!("left-out-{is_a_deletion}"));
        share_with_a_friend(&a, &entry);
        push(&a, &b);
        later(&mut a, &mut b);
        assert_eq!((owed(&a), owed(&b)), (3000, 3000));

        b.exec(&format!(
            "DELETE FROM posting WHERE entry_id = '{entry}' AND leg = 'hidden';
             DELETE FROM entry_share WHERE entry_id = '{entry}' AND participant_id IS NOT NULL;
             UPDATE posting SET amount_minor = 6000
                 WHERE entry_id = '{entry}' AND leg = 'category' AND deleted = 0;
             INSERT OR REPLACE INTO entry_seen (entry_id, device_id, hlc)
                 SELECT '{entry}', device_id, max(hlc) FROM change_log WHERE device_id = '{}';",
            a.device
        ));
        if is_a_deletion {
            b.delete(&entry);
        } else {
            let mut whole = clp("1000");
            whole["split"] = Value::Null;
            b.edit(&entry, whole);
        }
        push(&b, &a);

        assert!(!is_deleted(&a, &entry));
        assert_eq!((amount(&a, &entry), owed(&a)), ("6000".into(), 3000));
        assert_eq!(receivable_balance(&a), "3000");
        let conflict = the_conflict(&a);
        assert_eq!(conflict.lost.is_deleted, is_a_deletion);
        assert!(is_a_deletion || amount_of(&conflict.lost) == 1000);
    }
}

// ── Accounts that the other person doesn't see ──

/// The same from a private account of "a", which "b" has only as a hidden part.
fn with_a_hidden_expense(test: &str) -> (Mac, Mac, String) {
    let (mut a, mut b, _) = at_home(test);
    let secret = a.account("SECRETA", "private");
    let entry = a.spend(&secret, &food(), "6000", "súper");
    a.edit(&entry, json!({ "split": a.halves() }));
    push(&a, &b);
    later(&mut a, &mut b);
    (a, b, entry)
}

/// "a" paid 6.000, half and half, from an account that both see. In sync.
fn with_a_shared_expense(test: &str) -> (Mac, Mac, String) {
    let (mut a, mut b, entry) = at_home(test);
    a.edit(&entry, json!({ "split": a.halves() }));
    push(&a, &b);
    later(&mut a, &mut b);
    (a, b, entry)
}

fn set_visibility(mac: &Mac, account: &str, visibility: &str) {
    let now = mac.ok("account_get", json!({ "id": account }))["account"].clone();
    let mut input = json!({ "visibility": visibility });
    for key in ["name", "kind", "currency", "scope", "ownerMemberId"] {
        input[key] = now[key].clone();
    }
    mac.ok("account_update", json!({ "id": account, "input": input }));
}
fn account_of(mac: &Mac, entry: &str) -> String {
    tx(mac, entry)["accountId"].as_str().unwrap().to_owned()
}

#[test]
fn what_the_partner_changed_on_an_account_hidden_meanwhile_waits_and_can_be_used() {
    for order in ORDERS {
        for is_change_later in [true, false] {
            for what in ["amount", "split", "move", "deletion"] {
                let test = format!("hidden-{what}-{order:?}-{is_change_later}");
                let (mut a, mut b, entry) = with_a_shared_expense(&test);
                let theirs = b.account("De Beto", "shared_full");
                let account = account_of(&a, &entry);
                if is_change_later { &mut b } else { &mut a }.tick();
                match what {
                    "amount" => {
                        let mut whole = clp("8000");
                        whole["split"] = b.halves();
                        b.edit(&entry, whole);
                    }
                    "split" => b.edit(&entry, json!({ "split": null })),
                    "move" => b.edit(&entry, json!({ "accountId": theirs })),
                    _ => b.delete(&entry),
                }
                set_visibility(&a, &account, "private");
                exchange_but(&a, &b, order, &[&account]);
                for mac in [&a, &b] {
                    assert!(!is_deleted(mac, &entry), "{what}");
                    assert_eq!(amount(mac, &entry), "6000", "{what}");
                    assert!(is_split(mac, &entry), "{what}");
                    let conflict = the_conflict(mac);
                    assert_eq!(conflict.lost_device, b.device);
                    assert_eq!(conflict.lost.is_deleted, what == "deletion");
                }
                assert_eq!(account_of(&a, &entry), account, "{what}");

                // "b" can't tell yet that it was hidden: part 2 of slice 5 removes its copy.
                later(&mut a, &mut b);
                if ["amount", "deletion"].contains(&what) {
                    answer(&a, UseOther);
                    exchange_but(&a, &b, order, &[&account]);
                    for mac in [&a, &b] {
                        assert_eq!(is_deleted(mac, &entry), what == "deletion");
                        assert!(what == "deletion" || amount(mac, &entry) == "8000");
                        assert_eq!(open(mac), []);
                    }
                }
            }
        }
    }
}

/// X-752: the owner corrects the amount that the partner had corrected too.
#[test]
fn the_owners_own_correction_passes_after_the_partners_was_left_waiting() {
    for order in ORDERS {
        let (mut a, mut b, entry) = with_a_shared_expense(&format!("x-752-{order:?}"));
        let halves = |mac: &Mac, amount: &str| {
            let mut whole = clp(amount);
            whole["split"] = mac.halves();
            mac.edit(&entry, whole);
        };
        halves(&b, "8000");
        let account = account_of(&a, &entry);
        set_visibility(&a, &account, "private");
        push(&b, &a);
        assert_eq!(amount(&a, &entry), "6000");
        later(&mut a, &mut b);
        halves(&a, "7000");
        exchange_but(&a, &b, order, &[&account]);
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), "7000");
            assert_eq!(amount_of_hidden(&the_conflict(mac).lost), 8000);
        }
    }
}
/// As [`amount_of`], also on the Mac that doesn't have the account.
fn amount_of_hidden(version: &EntryVersion) -> i64 {
    -version.parts.iter().map(|p| p.amount_minor).min().unwrap()
}

/// X-750: "a" confirmed their side while the account was private and then shared it, and "b"
/// confirmed theirs before hearing of that.
#[test]
fn a_payment_confirmed_by_both_around_an_opened_account_passes() {
    for order in ORDERS {
        let (mut a, mut b, _) = at_home(&format!("x-750-{order:?}"));
        let theirs = b.account("De Beto", "shared_full");
        push(&b, &a);
        let secret = a.account("SECRETA", "private");
        let input = json!({ "fromAccountId": secret, "toAccountId": theirs,
                            "amount": clp("4000")["amount"], "date": "2026-11-20" });
        let paid = a.ok("settlement_create", json!({ "input": input }));
        let paid = paid["id"].as_str().unwrap().to_owned();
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
        later(&mut a, &mut b);
        exchange(&a, &b, Order::FirstSends);
        set(&a, &from, "cleared");
        a.tick();
        set_visibility(&a, &secret, "shared_full");
        b.tick();
        set(&b, &to, "cleared");
        exchange(&a, &b, order);
        let live = format!(
            "SELECT leg, account_id, status FROM posting \
             WHERE entry_id = '{paid}' AND deleted = 0 ORDER BY id"
        );
        assert_eq!(b.lines(&live), a.lines(&live));
        let cleared = format!(
            "SELECT count(*) FROM posting WHERE entry_id = '{paid}' AND status = 'cleared'"
        );
        assert_eq!((a.int(&cleared), b.int(&cleared)), (2, 2));
        assert_eq!((open(&a), open(&b)), (vec![], vec![]));
    }
}

/// N-718, DEC-790: "a" deleted an expense that "b" had, before it heard of a friend added to it, or
/// of another amount on an account that was hidden from it.
#[test]
fn an_expense_deleted_with_what_the_other_mac_never_had_is_restored_only_by_its_author() {
    for order in ORDERS {
        for is_a_friend in [true, false] {
            let test = format!("never-had-{order:?}-{is_a_friend}");
            let (mut a, mut b, entry) = if is_a_friend {
                with_a_shared_expense(&test)
            } else {
                with_a_hidden_expense(&test)
            };
            if is_a_friend {
                share_with_a_friend(&a, &entry);
            } else {
                let mut whole = clp("7000");
                whole["split"] = a.halves();
                a.edit(&entry, whole);
            }
            a.delete(&entry);
            exchange(&a, &b, order);
            let money = format!(
                "SELECT id, amount_minor, currency_code, deleted FROM posting \
                 WHERE entry_id = '{entry}' ORDER BY id"
            );
            assert_eq!(b.lines(&money), a.lines(&money));
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry));
                assert_eq!(open(mac), []);
            }

            later(&mut a, &mut b);
            let before = b.everything();
            let refused = b.call("tx_restore", json!({ "id": entry }));
            assert_eq!(refused.unwrap_err().code, ErrorCode::Conflict);
            assert_eq!(b.everything(), before);
            a.ok("tx_restore", json!({ "id": entry }));
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(!is_deleted(mac, &entry));
                let expected = if is_a_friend {
                    ("6000", 3000)
                } else {
                    ("7000", 0)
                };
                assert_eq!((amount(mac, &entry).as_str(), owed(mac)), expected);
            }
        }
    }
}

/// "a" added a friend to an expense and deleted it, and "b" deleted it too, without knowing. What is
/// under the two deletions is what the owner of the money deleted, on both.
#[test]
fn what_is_under_two_deletions_is_what_the_owner_of_the_money_deleted() {
    for order in ORDERS {
        for is_owner_later in [true, false] {
            let test = format!("under-two-{order:?}-{is_owner_later}");
            let (mut a, mut b, entry) = with_a_shared_expense(&test);
            share_with_a_friend(&a, &entry);
            if is_owner_later { &mut a } else { &mut b }.tick();
            a.delete(&entry);
            b.delete(&entry);
            exchange(&a, &b, order);
            let money = format!(
                "SELECT id, amount_minor, currency_code, deleted FROM posting \
                 WHERE entry_id = '{entry}' ORDER BY id"
            );
            assert_eq!(b.lines(&money), a.lines(&money), "{test}");
            for mac in [&a, &b] {
                assert!(is_deleted(mac, &entry));
                assert_eq!(open(mac), []);
            }

            later(&mut a, &mut b);
            a.ok("tx_restore", json!({ "id": entry }));
            exchange(&a, &b, order);
            for mac in [&a, &b] {
                assert!(!is_deleted(mac, &entry));
                let found = (amount(mac, &entry), owed(mac));
                assert_eq!(found, ("6000".to_owned(), 3000), "{test}");
            }
        }
    }
}

/// "a" added a friend and took them out again after "b" had deleted the expense, without knowing:
/// the friend's part was gone before the deletion got here, and is no reason to keep "b" from
/// bringing the expense back.
#[test]
fn a_friend_taken_out_without_knowing_of_a_deletion_did_not_go_with_it() {
    for is_a_first in [true, false] {
        let (mut a, mut b, entry) = with_a_shared_expense(&format!("taken-out-{is_a_first}"));
        b.delete(&entry);
        a.tick();
        share_with_a_friend(&a, &entry);
        a.edit(&entry, json!({ "split": a.halves() }));
        // "b" ignores the deletion of a part it never had, so the rows of the two differ in that.
        if !is_a_first {
            push(&b, &a);
        }
        for _ in 0..3 {
            push(&a, &b);
            push(&b, &a);
        }
        for mac in [&a, &b] {
            assert!(is_deleted(mac, &entry));
            assert_eq!(the_conflict(mac).in_force_device, b.device);
        }
        later(&mut a, &mut b);
        b.ok("tx_restore", json!({ "id": entry }));
        for _ in 0..3 {
            push(&b, &a);
            push(&a, &b);
        }
        for mac in [&a, &b] {
            assert!(!is_deleted(mac, &entry), "{is_a_first}");
            assert_eq!((amount(mac, &entry).as_str(), owed(mac)), ("6000", 0));
        }
    }
}

/// "b" doesn't know yet that the account was hidden, and brings the expense back: that waits for who
/// has the account, like any change of its money.
#[test]
fn a_restore_by_the_partner_waits_when_the_account_was_hidden_later() {
    for order in ORDERS {
        let (mut a, mut b, entry) = with_a_shared_expense(&format!("restore-later-{order:?}"));
        let account = account_of(&a, &entry);
        a.delete(&entry);
        push(&a, &b);
        later(&mut a, &mut b);
        set_visibility(&a, &account, "private");
        b.tick();
        b.ok("tx_restore", json!({ "id": entry }));
        exchange_but(&a, &b, order, &[&account]);
        for mac in [&a, &b] {
            assert!(is_deleted(mac, &entry));
            let conflict = the_conflict(mac);
            assert_eq!(conflict.kind, EditVsDelete);
            assert_eq!(conflict.lost_device, b.device);
            assert!(!conflict.lost.is_deleted);
        }
        later(&mut a, &mut b);
        answer(&a, UseOther);
        exchange_but(&a, &b, order, &[&account]);
        for mac in [&a, &b] {
            assert!(!is_deleted(mac, &entry));
            assert_eq!((amount(mac, &entry), open(mac)), ("6000".into(), vec![]));
        }
        assert_eq!(account_of(&a, &entry), account);
    }
}

/// N-735: a reimbursement travels again with each expense that it closed.
#[test]
fn a_reimbursement_that_arrives_more_than_once_changes_nothing() {
    for order in ORDERS {
        let (a, mut b, first) = at_home(&format!("again-{order:?}"));
        let second = a.spend(&account_of(&a, &first), &food(), "4000", "té");
        share_with_a_friend(&a, &first);
        let friend = friends_share(&a, &first)["participantId"].clone();
        let split = json!({ "mode": "equal",
                            "parts": [{ "memberId": a.me() }, { "participantId": friend }] });
        a.edit(&second, json!({ "split": split }));
        let shares = [&first, &second].map(|e| friends_share(&a, e)["id"].clone());
        let input = json!({ "participantId": friend, "shareIds": shares,
                            "toAccountId": account_of(&a, &first), "date": "2026-11-25" });
        let paid = a.ok("reimbursement_create", json!({ "input": input }))["id"].clone();
        // One expense in each batch, both with what paid them back.
        let a = a.with_batch_rows(12);
        exchange(&a, &b, order);
        for mac in [&a, &b] {
            for entry in [&first, &second] {
                assert_eq!(friends_share(mac, entry)["settledEntryId"], paid);
            }
            assert_eq!((owed(mac), open(mac)), (0, vec![]));
        }
        b.tick();
        // It comes once more with a change of only one of the two.
        a.edit(&second, json!({ "description": "corregida" }));
        push(&a, &b);
        assert_eq!((owed(&b), open(&b)), (0, vec![]));
    }
}

/// A modified app puts a hidden part of its own in the place of the owner's, and pays with it. It
/// waits in a conflict, which can't be used: it would take the expense off the owner's account.
#[test]
fn a_forged_hidden_part_changes_nothing_and_cannot_be_used() {
    for is_dropped in [true, false] {
        let (a, b, entry) = with_a_hidden_expense(&format!("forged-{is_dropped}"));
        a_forged_part_waits(&a, &b, &entry, is_dropped);
    }
}
/// The same when "b" still has the account, which its owner hid later.
#[test]
fn a_forged_hidden_part_changes_nothing_on_an_account_hidden_later() {
    for is_dropped in [true, false] {
        let (a, b, entry) = with_a_shared_expense(&format!("forged-later-{is_dropped}"));
        set_visibility(&a, &account_of(&a, &entry), "private");
        a_forged_part_waits(&a, &b, &entry, is_dropped);
    }
}
fn a_forged_part_waits(a: &Mac, b: &Mac, entry: &str, is_dropped: bool) {
    let account = account_of(a, entry);
    let now = tx(b, entry);
    let details = json!({ "id": entry, "date": now["date"], "description": "corregida",
                          "memo": now["memo"], "categoryId": now["categoryId"] });
    if now["accountId"].as_str().is_none_or(str::is_empty) {
        b.ok("tx_edit_details", json!({ "input": details }));
    } else {
        b.edit(entry, json!({ "description": "corregida" }));
    }
    let good = b.batch_for(a, &a.hello_for(b)).unwrap().bytes;
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    let groups = batch["groups"].as_array_mut().unwrap().iter_mut();
    let rows = groups
        .map(|g| g["rows"].as_array_mut().unwrap())
        .find(|rows| rows[0]["id"] == json!(entry))
        .unwrap();
    let hlc = rows[0]["fields"]["description"][1].clone();
    let of_b = |value: Value| json!([value, hlc, b.device]);
    rows[0]["fields"]["payer_member_id"] = of_b(json!(b.me()));
    let at = rows
        .iter()
        .position(|r| {
            ["hidden", "account"]
                .map(|l| json!(l))
                .contains(&r["fields"]["leg"][0])
        })
        .unwrap();
    let mut own = rows[at].clone();
    own["id"] = json!("0190d000-0000-7000-8000-0000000000f1");
    for field in own["fields"].as_object_mut().unwrap().values_mut() {
        // What a hidden part doesn't say has no stamp.
        if field.as_array().unwrap().len() > 1 {
            *field = of_b(field[0].clone());
        }
    }
    // As it goes when its account isn't shared, also if "b" still has that one.
    own["fields"]["leg"] = json!(["hidden"]);
    own["fields"]["account_id"] = json!([null]);
    own["fields"]["status"] = json!([null]);
    own["fields"]["amount_minor"] = of_b(json!(-9000));
    let category = rows
        .iter_mut()
        .find(|r| r["fields"]["leg"][0] == "category");
    category.unwrap()["fields"]["amount_minor"] = of_b(json!(9000));
    own["fields"]["deleted"] = of_b(json!(0));
    if is_dropped {
        rows.remove(at);
    } else if rows[at]["fields"]["leg"][0] == "account" {
        rows[at]["fields"]["deleted"] = of_b(json!(1));
    } else {
        // As a deleted hidden part goes: it says nothing else (N-718).
        for (name, field) in rows[at]["fields"].as_object_mut().unwrap() {
            *field = match name.as_str() {
                "deleted" => of_b(json!(1)),
                "entry_id" | "leg" => json!([field[0]]),
                _ => json!([null]),
            };
        }
    }
    rows.push(own);
    let before = (tx(a, entry)["split"].clone(), balance(a, &account));
    let bytes = serde_json::to_vec(&batch).unwrap();
    a.engine.apply(&b.peer(), &bytes).unwrap();
    assert_eq!(account_of(a, entry), account);
    assert_eq!(amount(a, entry), "6000");
    let after = (tx(a, entry)["split"].clone(), balance(a, &account));
    assert_eq!(after, before);
    refuses_the_other(a, CannotUse::OtherMac);
}
fn balance(mac: &Mac, account: &str) -> Value {
    mac.ok("account_get", json!({ "id": account }))["balance"]["minor"].clone()
}

/// X-755: who doesn't have the account may keep what is in force, and that closes the conflict on
/// both Macs. Not when the owner has changed it since.
#[test]
fn keeping_the_owners_version_from_the_mac_without_the_account_closes_the_conflict() {
    for order in ORDERS {
        for what in ["amount", "deletion", "friend"] {
            for is_changed_since in [false, true] {
                let test = format!("x-755-{what}-{order:?}-{is_changed_since}");
                let mut hidden_later = None;
                let (mut a, mut b, entry) = if what == "friend" {
                    with_an_edit_that_waits(&test, Order::FirstSends)
                } else {
                    let (a, mut b, entry) = with_a_shared_expense(&test);
                    b.tick();
                    if what == "amount" {
                        let mut whole = clp("8000");
                        whole["split"] = b.halves();
                        b.edit(&entry, whole);
                    } else {
                        b.delete(&entry);
                    }
                    let account = account_of(&a, &entry);
                    set_visibility(&a, &account, "private");
                    exchange_but(&a, &b, Order::FirstSends, &[&account]);
                    hidden_later = Some(account);
                    (a, b, entry)
                };
                later(&mut a, &mut b);
                if is_changed_since {
                    let split = if what == "friend" {
                        let friend = friends_share(&a, &entry)["participantId"].clone();
                        let parts = [
                            json!({ "memberId": a.me() }),
                            json!({ "participantId": friend }),
                        ];
                        json!({ "mode": "equal", "parts": parts })
                    } else {
                        a.halves()
                    };
                    let mut whole = clp("7000");
                    whole["split"] = split;
                    a.edit(&entry, whole);
                }
                b.tick();
                answer(&b, Keep);
                assert_eq!(open(&b), []);
                let hidden_later: Vec<&str> = hidden_later.as_deref().into_iter().collect();
                exchange_but(&a, &b, order, &hidden_later);
                for mac in [&a, &b] {
                    let expected = if is_changed_since { "7000" } else { "6000" };
                    assert!(!is_deleted(mac, &entry), "{what}");
                    assert_eq!(amount(mac, &entry), expected, "{what}");
                    assert_eq!(open(mac).len(), usize::from(is_changed_since), "{what}");
                }
            }
        }
    }
}

/// X-756: the list says who made each version and when, whoever stamped it again since.
#[test]
fn a_conflict_says_who_made_each_version_and_when() {
    let (mut a, mut b, entry) = with_a_shared_expense("who-made");
    let made_at = a.now();
    a.edit(
        &entry,
        json!({ "amount": clp("7000")["amount"], "split": a.halves() }),
    );
    b.tick();
    let lost_at = b.now();
    b.edit(
        &entry,
        json!({ "amount": clp("8000")["amount"], "split": b.halves() }),
    );
    let account = account_of(&a, &entry);
    set_visibility(&a, &account, "private");
    later(&mut a, &mut b);
    // Her money is stamped again here, a minute later.
    exchange_but(&a, &b, Order::SecondSends, &[&account]);
    for mac in [&a, &b] {
        let conflict = the_conflict(mac);
        assert_eq!(
            (conflict.lost_at_ms, &conflict.lost_device),
            (lost_at, &b.device)
        );
        let in_force = (conflict.in_force_at_ms, &conflict.in_force_device);
        assert_eq!(in_force, (made_at, &a.device));
    }
    assert_eq!(the_conflict(&a).cannot_use, None);
    let before = a.everything();
    drop(open(&a));
    assert_eq!(
        a.everything(),
        before,
        "asking whether it can be used wrote something"
    );
}

/// X-764: the network asks for a batch whenever the position moves. Finding out whether a version
/// can be used writes it and takes it back, and that is nothing to tell.
#[test]
fn listing_the_conflicts_does_not_move_the_position_and_an_answer_does() {
    let test = "position";
    let (a, b, _) = with_a_money_conflict(test);
    let (c, _d, _) = with_an_edit_that_waits(&format!("{test}-friend"), Order::FirstSends);
    for mac in [&a, &c] {
        let before = mac.engine.position();
        // It can be used, so all of it was written.
        assert_eq!(the_conflict(mac).cannot_use, None);
        assert_eq!(mac.engine.position(), before);
    }

    // Nor does one that is refused halfway, in the list or as an answer.
    let (e, _f, entry) = with_a_money_conflict(&format!("{test}-refused"));
    let archived = account_of(&e, &entry);
    e.ok("account_archive", json!({ "id": archived }));
    let before = e.engine.position();
    refuses_the_other(&e, CannotUse::Changed);
    assert_eq!(e.engine.position(), before);

    for (mac, choice) in [(&a, UseOther), (&c, Keep)] {
        let before = mac.engine.position();
        answer(mac, choice);
        assert_ne!(mac.engine.position(), before, "{choice:?}");
    }
    let before = b.engine.position();
    push(&a, &b);
    assert_ne!(b.engine.position(), before, "an apply");
}

/// What a version that lost leaves behind, a friend's part that the other Mac never had, says nothing
/// of who made the one in force.
#[test]
fn a_friend_of_a_version_that_lost_doesnt_name_who_made_the_one_in_force() {
    for is_a_first in [true, false] {
        let (mut a, mut b, entry) = at_home(&format!("lost-friend-{is_a_first}"));
        later(&mut a, &mut b);
        // A restore counts before any other change of the money, also a later one.
        b.delete(&entry);
        b.ok("tx_restore", json!({ "id": entry }));
        a.tick();
        share_with_a_friend(&a, &entry);
        a.edit(
            &entry,
            json!({ "split": Value::Null, "amount": clp("7000")["amount"] }),
        );
        // Not `exchange`: "b" never has the friend's part, which stays deleted on "a".
        let (first, second) = if is_a_first { (&a, &b) } else { (&b, &a) };
        for _ in 0..3 {
            push(first, second);
            push(second, first);
        }
        for mac in [&a, &b] {
            assert_eq!(the_conflict(mac).in_force_device, b.device, "{is_a_first}");
        }
    }
}
