//! Acceptance tests for M7 slice 3, the exchange (REQ-701 in part, REQ-703). One test per
//! criterion of the build plan, through the engine's contract (`mrk_sync::SyncEngine`) and the
//! app's commands, on real database files. Batches stay opaque: a wrong one is made by a sender
//! whose database was changed behind the app's back, or by replacing a word in a good one.
//! Names and amounts are synthetic.

use std::cell::Cell;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Duration;

use mr_krabs_core::seed::seed_id;
use mrk_sync::{MAX_BATCH_BYTES, MAX_BATCH_ROWS, MAX_HELLO_BYTES, PeerId, SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::{Value, json};

#[path = "sync_exchange/mac.rs"]
mod mac;
#[path = "sync_exchange/measure.rs"]
mod measure;
#[path = "sync_exchange/simulation.rs"]
mod simulation;

use mac::{Mac, T0, couple, delivery, food, link_partner, offer, pair, push, sync};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// Makes an entry so large that no other one fits in its batch.
fn fill_a_batch(mac: &Mac, account: &str) -> String {
    let id = mac.spend(account, &food(), "1000", "relleno");
    let size = MAX_BATCH_BYTES * 5 / 8;
    mac.exec(&format!(
        "UPDATE journal_entry SET memo = replace(hex(zeroblob({})), '00', 'xx') WHERE id = '{id}'",
        size / 2
    ));
    id
}

fn replaced(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains(from), "{from} is not in the batch");
    text.replace(from, to).into_bytes()
}

/// Whether something panicked on this thread since the last call. The engine catches its own and
/// answers `Storage`, like a refusal.
fn panicked() -> bool {
    thread_local! {
        static PANICKED: Cell<bool> = const { Cell::new(false) };
    }
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICKED.set(true);
            before(info);
        }));
    });
    PANICKED.replace(false)
}

/// `apply` refuses with `error` and `to` stays exactly as it was.
fn assert_refused(from: &Mac, to: &Mac, batch: &[u8], error: &SyncError) {
    let before = to.everything();
    panicked();
    let answer = to.engine.apply(&from.peer(), batch);
    assert!(!panicked());
    assert_eq!(answer.as_ref().map(|a| a.changed), Err(error));
    assert_eq!(to.everything(), before);
}

/// What `from` has for `to` is refused with `error`, and `to` stays as it was.
fn assert_offer_refused(from: &Mac, to: &Mac, error: &SyncError) {
    let state = to.hello_for(from);
    let batch = from.batch_for(to, &state).expect("something to send");
    assert_refused(from, to, &batch.bytes, error);
}

// ── The exchange ──

#[test]
fn an_expense_with_its_account_and_category_reaches_an_empty_mac() {
    let a = Mac::new("tracer", 1);
    let b = Mac::new("tracer", 2);
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    pair(&a, &b);
    let account = a.account("Corriente", "shared_full");
    let category = a.category("Mascotas");
    let entry = a.spend(&account, &category, "12000", "veterinaria");
    assert_eq!(push(&a, &b), 1);
    assert_eq!(b.shared(), a.shared());
    let read = |mac: &Mac| mac.ok("tx_get", json!({ "id": entry }));
    assert_eq!(read(&b), read(&a));
    assert_eq!(read(&b)["amount"]["minor"], "12000");
    // They came with the first batch, once.
    let seeded = "SELECT count(*) FROM category WHERE seed_key IS NOT NULL";
    assert_eq!((a.int(seeded), b.int(seeded)), (33, 33));
}

#[test]
fn edits_travel_both_ways_and_then_nothing_is_left_to_send() {
    let (a, b) = couple("both-ways");
    let (mine, theirs) = (
        a.account("De Ana", "shared_full"),
        b.account("De Beto", "shared_full"),
    );
    a.spend(&mine, &food(), "1000", "pan");
    let shared = b.spend(&theirs, &food(), "3000", "cena");
    b.edit(&shared, json!({ "split": b.halves() }));
    push(&a, &b);
    push(&b, &a);
    assert_eq!(a.shared(), b.shared());
    assert_eq!(
        a.int("SELECT count(*) FROM entry_share WHERE deleted = 0"),
        2
    );
    assert!(a.batch_for(&b, &b.hello_for(&a)).is_none());
    assert!(b.batch_for(&a, &a.hello_for(&b)).is_none());
}

#[test]
fn different_fields_both_survive_and_the_later_edit_of_one_field_wins_whichever_comes_first() {
    for a_sends_first in [true, false] {
        for b_edits_later in [true, false] {
            let (mut a, mut b) = couple("fields");
            let account = a.account("Corriente", "shared_full");
            let entry = a.spend(&account, &food(), "1000", "pan");
            sync(&a, &b);
            let late = T0 + 60_000;
            a.set_now(if b_edits_later { late } else { late + 5_000 });
            b.set_now(if b_edits_later { late + 5_000 } else { late });
            a.edit(
                &entry,
                json!({ "description": "de A", "memo": "nota de A" }),
            );
            b.edit(
                &entry,
                json!({ "description": "de B", "date": "2026-11-20" }),
            );
            if a_sends_first {
                sync(&a, &b);
            } else {
                sync(&b, &a);
            }
            assert_eq!(a.shared(), b.shared());
            let tx = a.ok("tx_get", json!({ "id": entry }));
            let winner = if b_edits_later { "de B" } else { "de A" };
            assert_eq!(tx["description"], winner);
            assert_eq!(
                (&tx["memo"], &tx["date"]),
                (&json!("nota de A"), &json!("2026-11-20"))
            );
        }
    }
}

/// The same stamp on both Macs: the higher device id decides, on both.
#[test]
fn the_same_stamp_on_both_macs_is_decided_by_the_device() {
    let (mut a, mut b) = couple("tie");
    let category = a.category("Mascotas");
    sync(&a, &b);
    a.set_now(T0 + 60_000);
    b.set_now(T0 + 60_000);
    a.rename_category(&category, "De A");
    b.rename_category(&category, "De B");
    let stamp =
        format!("SELECT hlc FROM field_clock WHERE entity_id = '{category}' AND field = 'name'");
    assert_eq!(a.int(&stamp), b.int(&stamp));
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    let name = format!("SELECT name FROM category WHERE id = '{category}'");
    assert_eq!(a.text(&name), "De B");
}

#[test]
fn a_deleted_entry_stays_deleted_when_the_other_mac_edits_its_description() {
    for edited_later in [true, false] {
        let (mut a, mut b) = couple("tombstone");
        let account = a.account("Corriente", "shared_full");
        let entry = a.spend(&account, &food(), "1000", "pan");
        sync(&a, &b);
        a.set_now(T0 + if edited_later { 60_000 } else { 65_000 });
        b.set_now(T0 + if edited_later { 65_000 } else { 60_000 });
        a.delete(&entry);
        b.edit(&entry, json!({ "description": "editado" }));
        sync(&a, &b);
        assert_eq!(a.shared(), b.shared());
        for mac in [&a, &b] {
            let deleted = |table: &str, column: &str| {
                mac.int(&format!(
                    "SELECT min(deleted) FROM {table} WHERE {column} = '{entry}'"
                ))
            };
            assert_eq!(
                (
                    deleted("journal_entry", "id"),
                    deleted("posting", "entry_id")
                ),
                (1, 1)
            );
        }
    }
}

#[test]
fn an_entry_is_never_split_and_no_batch_passes_a_cap() {
    let (a, b) = couple("caps");
    let account = a.account("Corriente", "shared_full");
    // By rows: 350 entries of five rows, more than one batch takes.
    let halves = a.halves();
    for i in 0..350 {
        let id = a.spend(&account, &food(), "1000", &format!("gasto {i}"));
        a.edit(&id, json!({ "split": halves }));
    }
    // By bytes: three entries, each over half the cap.
    for _ in 0..3 {
        fill_a_batch(&a, &account);
    }
    let rows = |mac: &Mac| {
        ["journal_entry", "posting", "entry_share"]
            .map(|t| mac.int(&format!("SELECT count(*) FROM {t}")))
            .iter()
            .sum::<i64>()
    };
    let half_entries = "SELECT count(*) FROM journal_entry e WHERE \
         (SELECT count(*) FROM posting p WHERE p.entry_id = e.id) <> 2 OR \
         (SELECT count(*) FROM entry_share s WHERE s.entry_id = e.id) \
           <> (CASE WHEN e.description = 'relleno' THEN 0 ELSE 2 END)";
    let (mut state, mut batches, mut left) = (b.hello_for(&a), 0, u64::MAX);
    while let Some(batch) = a.batch_for(&b, &state) {
        assert!(batch.bytes.len() <= MAX_BATCH_BYTES);
        assert!(batch.remaining < left, "remaining goes down");
        left = batch.remaining;
        let before = rows(&b);
        state = b.take(&a, &batch).unwrap().receipt;
        assert!(rows(&b) - before <= MAX_BATCH_ROWS as i64);
        assert_eq!(b.int(half_entries), 0);
        batches += 1;
    }
    assert_eq!(left, 0);
    // 199 entries with the account; the other 151 with the first large one; the other two.
    assert_eq!(batches, 4);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn a_batch_cut_anywhere_applies() {
    let (a, b) = couple("cuts");
    let account = a.account("Corriente", "shared_full");
    let opening = |currency: &str, amount: &str| {
        json!({ "name": "Viajes", "kind": "savings", "currency": currency, "scope": "personal",
                "visibility": "shared_full",
                "openingBalance": { "amount": { "amount": amount, "currency": currency },
                                    "date": "2026-11-01" } })
    };
    let trips = a.ok(
        "account_create",
        json!({ "input": opening("CLP", "50000") }),
    )["id"]
        .clone();
    let (one, two) = (a.category("Uno"), a.category("Dos"));
    let merged = a.category("Por fusionar");
    let moved = a.spend(&account, &merged, "2000", "se mueve");
    sync(&a, &b);
    // Two entries that no batch holds together are always waiting, and only one batch goes after
    // each step. So the catalogue of every step arrives by itself, before the entries it touches,
    // as things were between two steps.
    let steps: [&dyn Fn(); 5] = [
        &|| a.rename_category(&one, "Uno provisorio"),
        &|| a.rename_category(&two, "Uno"),
        &|| a.rename_category(&one, "Dos"),
        &|| {
            a.ok(
                "account_update",
                json!({ "id": trips, "input": opening("USD", "60") }),
            );
        },
        &|| {
            a.ok(
                "category_delete",
                json!({ "input": { "id": merged, "mergeIntoId": two } }),
            );
        },
    ];
    let names = format!("SELECT name FROM category WHERE id IN ('{one}', '{two}') ORDER BY name");
    let mut arrived = Vec::new();
    fill_a_batch(&a, &account);
    fill_a_batch(&a, &account);
    for step in steps {
        step();
        fill_a_batch(&a, &account);
        let batch = a.batch_for(&b, &b.hello_for(&a)).unwrap();
        assert!(batch.remaining > 0);
        b.take(&a, &batch).unwrap();
        assert_eq!(b.broken(), Vec::<String>::new());
        arrived.push(b.lines(&names).join(", "));
    }
    assert_eq!(
        arrived,
        [
            "Dos, Uno provisorio",
            "Uno, Uno provisorio",
            "Dos, Uno",
            "Dos, Uno",
            "Dos, Uno"
        ]
    );
    // And a whole swap at once: neither name is free when the other row takes it.
    for (id, name) in [(&one, "Uno provisorio"), (&two, "Dos"), (&one, "Uno")] {
        a.rename_category(id, name);
    }
    a.spend(&account, &two, "3000", "en la fusionada");
    assert!(push(&a, &b) >= 1);
    assert_eq!(a.shared(), b.shared());
    let category = b.ok("tx_get", json!({ "id": moved }))["categoryId"].clone();
    assert_eq!(category, json!(two));
}

#[test]
fn a_batch_applied_twice_changes_nothing_the_second_time() {
    let (a, b) = couple("twice");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    fill_a_batch(&a, &account);
    fill_a_batch(&a, &account);
    a.edit(&entry, json!({ "memo": "después" }));
    a.rate("2026-11-05", "950,12");
    let (mut state, mut batches) = (b.hello_for(&a), Vec::new());
    while let Some(batch) = a.batch_for(&b, &state) {
        let first = b.take(&a, &batch).unwrap();
        assert!(first.changed > 0);
        let before = b.everything();
        let again = b.take(&a, &batch).unwrap();
        assert_eq!((again.changed, again.conflicts), (0, 0));
        assert_eq!(again.receipt, first.receipt);
        assert_eq!(b.everything(), before);
        state = first.receipt;
        batches.push(batch);
    }
    assert!(batches.len() > 1);
    // And all of them once more, late, last one first.
    let before = b.everything();
    for batch in batches.iter().rev() {
        assert_eq!(b.take(&a, batch).unwrap().changed, 0);
    }
    assert_eq!(b.everything(), before);
}

#[test]
fn a_third_copy_gets_the_changes_from_the_second_with_their_authors_stamps() {
    let (a, b) = couple("relay");
    let c = Mac::new("relay", 3);
    pair(&a, &c);
    pair(&b, &c);
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    sync(&a, &b);
    b.edit(&entry, json!({ "memo": "de B" }));
    push(&b, &c);
    assert_eq!(c.shared(), b.shared());
    let author = |field: &str| {
        c.text(&format!(
            "SELECT device_id FROM field_clock WHERE entity_id = '{entry}' AND field = '{field}'"
        ))
    };
    assert_eq!(
        (author("description"), author("memo")),
        (a.device.clone(), b.device.clone())
    );
    assert!(a.batch_for(&c, &c.hello_for(&a)).is_none());
    // The third copy brings the second one's edit to the first.
    push(&c, &a);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn the_same_state_gives_the_same_bytes_and_a_new_batch_moves_the_receipt() {
    let (a, b) = couple("bytes");
    let account = a.account("Corriente", "shared_full");
    for i in 0..20 {
        a.spend(&account, &food(), "1000", &format!("gasto {i}"));
    }
    let state = b.hello_for(&a);
    let batch = a.batch_for(&b, &state).unwrap();
    assert!(a.batch_for(&b, &state).unwrap() == batch);
    let a = a.reopened(|_| {});
    assert!(
        a.batch_for(&b, &state).unwrap() == batch,
        "also after opening the app again"
    );
    let receipt = b.take(&a, &batch).unwrap().receipt;
    assert_ne!(receipt, state);
    a.rate("2026-11-05", "950,12");
    let next = a.batch_for(&b, &receipt).unwrap();
    assert_ne!(b.take(&a, &next).unwrap().receipt, receipt);
}

#[test]
fn position_moves_with_every_logged_change_and_never_waits_for_the_app() {
    let (a, b) = couple("position");
    let mut last = a.engine.position();
    let mut moved = |what: &str, mac: &Mac| {
        let now = mac.engine.position();
        assert_ne!(now, last, "{what}");
        last = now;
    };
    let account = a.account("Corriente", "shared_full");
    moved("an account", &a);
    let category = a.category("Mascotas");
    moved("a category", &a);
    a.ok("category_delete", json!({ "input": { "id": category } }));
    moved("a deleted category", &a);
    a.spend(&account, &food(), "1000", "pan");
    moved("an expense", &a);
    b.category("De Beto");
    push(&b, &a);
    moved("an apply", &a);

    let folder = a.dir.join("respaldos");
    std::fs::create_dir_all(&folder).unwrap();
    let pass = "frase de prueba larga";
    let made = a.ok(
        "backup_create",
        json!({ "input": { "folder": folder, "passphrase": pass } }),
    );
    let file = folder.join(made["fileName"].as_str().unwrap());
    a.ok(
        "backup_restore",
        json!({ "input": { "path": file, "passphrase": pass } }),
    );
    last = a.engine.position();
    a.category("Después del respaldo");
    assert_ne!(a.engine.position(), last, "after a restore");

    let (held, is_held) = channel();
    let (release, released) = channel();
    let app = a.app.clone();
    let holder = std::thread::spawn(move || {
        let _app = app.lock().unwrap();
        held.send(()).unwrap();
        // Times out, and fails the test, when reading the position waits for this lock.
        released.recv_timeout(Duration::from_secs(20)).is_ok()
    });
    is_held.recv().unwrap();
    a.engine.position();
    let _ = release.send(());
    assert!(holder.join().unwrap(), "position waited for the app");
}

#[test]
fn an_empty_mac_has_nothing_to_send_and_gets_the_household_first() {
    let a = Mac::new("join", 1);
    let b = Mac::new("join", 2);
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    a.ok(
        "member_add",
        json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
    );
    let account = a.account("Corriente", "shared_full");
    fill_a_batch(&a, &account);
    fill_a_batch(&a, &account);
    pair(&a, &b);
    assert!(b.batch_for(&a, &a.hello_for(&b)).is_none());
    let first = a.batch_for(&b, &b.hello_for(&a)).unwrap();
    assert!(first.remaining > 0);
    b.take(&a, &first).unwrap();
    let who = "SELECT h.name || ':' || m.display_name FROM household h JOIN member m \
               ON m.household_id = h.id ORDER BY m.display_name";
    assert_eq!(b.lines(who), ["Casa:Ana", "Casa:Beto"]);
    push(&a, &b);
    link_partner(&a, &b);
    assert_eq!(
        b.ok("app_bootstrap", json!({}))["me"]["displayName"],
        "Beto"
    );
    assert!(b.batch_for(&a, &a.hello_for(&b)).is_none());
}

fn new_household(test: &str) -> (Mac, Mac) {
    let (a, b) = (Mac::new(test, 1), Mac::new(test, 2));
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    pair(&a, &b);
    (a, b)
}

/// Nobody ever changed the default accounts and categories, so no change says they exist.
#[test]
fn an_empty_mac_joins_with_an_entry_on_a_default_account() {
    let (a, b) = new_household("join-default");
    let account = a.account("Corriente", "shared_full");
    a.ok(
        "tx_create",
        json!({ "input": { "type": "transfer", "fromAccountId": account,
            "toAccountId": seed_id("account.savings"),
            "amount": { "amount": "5000", "currency": "CLP" }, "date": "2026-11-05" } }),
    );
    push(&a, &b);
    assert_eq!(b.shared(), a.shared());
}

/// The defaults of the Mac that joins are the household's, changed or not, and one made private
/// is not made again.
#[test]
fn an_empty_mac_gets_the_defaults_as_the_household_has_them() {
    let (a, b) = new_household("join-renamed");
    let account = a.account("Corriente", "shared_full");
    a.rename_category(&seed_id("expense.food"), "Alimentación");
    let own = a.category("Comida");
    a.ok(
        "category_create",
        json!({ "input": { "kind": "expense", "name": "Supermercado", "parentId": own } }),
    );
    a.spend(&account, &food(), "1000", "pan");
    let savings = seed_id("account.savings");
    a.ok(
        "account_update",
        json!({ "id": savings, "input": { "name": "Ahorro", "kind": "savings",
            "currency": "CLP", "scope": "personal", "visibility": "private" } }),
    );
    push(&a, &b);
    assert_eq!(b.shared(), a.shared());
    let there = format!("SELECT count(*) FROM account WHERE id = '{savings}'");
    assert_eq!(b.int(&there), 0);
}

/// An expense split with a friend on `a` and then not, and only then sent.
fn split_undone_before_it_is_sent(test: &str) -> (Mac, Mac, String) {
    let (a, b) = couple(test);
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "9000", "cena");
    a.edit(&entry, json!({ "split": a.with_a_friend() }));
    a.edit(&entry, json!({ "split": null }));
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    (a, b, entry)
}

#[test]
fn a_deletion_arrives_after_a_split_with_a_friend_was_undone() {
    let (a, b, entry) = split_undone_before_it_is_sent("undone-delete");
    a.delete(&entry);
    sync(&a, &b);
    let deleted = format!("SELECT deleted FROM journal_entry WHERE id = '{entry}'");
    assert_eq!(b.int(&deleted), 1);
    assert_eq!(a.shared(), b.shared());
}

/// The exchange tells a posting that died with its entry from an older one by this order. An undone
/// import has the same test beside its own.
#[test]
fn an_entry_is_deleted_before_its_postings() {
    let (mac, _) = couple("delete-order");
    let account = mac.account("Corriente", "shared_full");
    let entry = mac.spend(&account, &food(), "9000", "cena");
    mac.edit(&entry, json!({ "split": mac.halves() }));
    mac.delete(&entry);
    let input = json!({ "name": "Viajes", "kind": "savings", "currency": "CLP",
        "scope": "personal", "visibility": "shared_full" });
    let mut opened = input.clone();
    opened["openingBalance"] =
        json!({ "amount": { "amount": "50000", "currency": "CLP" }, "date": "2026-11-01" });
    let trips = mac.ok("account_create", json!({ "input": opened }))["id"].clone();
    mac.ok("account_update", json!({ "id": trips, "input": input }));
    let order = "SELECT e.kind || ' ' || (e.deleted = 1 AND p.deleted = 1 AND ce.hlc < cp.hlc)
         FROM journal_entry e JOIN posting p ON p.entry_id = e.id
         JOIN field_clock ce ON ce.entity = 'journal_entry' AND ce.entity_id = e.id
             AND ce.field = 'deleted'
         JOIN field_clock cp ON cp.entity = 'posting' AND cp.entity_id = p.id
             AND cp.field = 'deleted'
         ORDER BY e.kind";
    let kind = mac.text(&format!(
        "SELECT kind FROM journal_entry WHERE id = '{entry}'"
    ));
    let mut expected = [
        kind.as_str(),
        kind.as_str(),
        "opening_balance",
        "opening_balance",
    ]
    .map(|k| format!("{k} 1"));
    expected.sort();
    assert_eq!(mac.lines(order), expected);
}

#[test]
fn an_edit_is_no_conflict_with_a_split_undone_before_it_was_sent() {
    let (a, b, entry) = split_undone_before_it_is_sent("undone-edit");
    b.edit(
        &entry,
        json!({ "amount": { "amount": "9500", "currency": "CLP" } }),
    );
    sync(&a, &b);
    let read = a.ok("tx_get", json!({ "id": entry }));
    assert_eq!(read["amount"]["minor"], "9500");
    assert_eq!(a.shared(), b.shared());
}

// ── Refusals ──

#[test]
fn a_missed_batch_changes_nothing_and_the_receipt_says_where_to_resume() {
    let (a, b) = couple("gap");
    let account = a.account("Corriente", "shared_full");
    for _ in 0..3 {
        fill_a_batch(&a, &account);
    }
    // The twin gets the first batch, so `a` goes on to the second; `b` never saw the first.
    let twin = b.twin("gap");
    let state = b.hello_for(&a);
    let first = a.batch_for(&b, &state).unwrap();
    let second = a
        .batch_for(&b, &twin.take(&a, &first).unwrap().receipt)
        .unwrap();
    let before = b.everything();
    let gap = b.take(&a, &second).unwrap();
    assert_eq!((gap.changed, gap.conflicts), (0, 0));
    assert_eq!(b.everything(), before);
    assert!(a.batch_for(&b, &gap.receipt).unwrap() == first);
    push(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn different_schema_versions_refuse_and_name_the_mac_to_update() {
    let (a, b) = couple("versions");
    a.category("De Ana");
    b.category("De Beto");
    let now = a.int("SELECT user_version FROM pragma_user_version");
    let set = |mac: &Mac, version: i64| mac.exec(&format!("PRAGMA user_version = {version}"));
    // Each one's bytes, made while the other was older or newer.
    let (hello_of_b, batch_of_b) = (
        b.hello_for(&a),
        b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes,
    );
    set(&a, now + 1);
    let hello_of_newer = a.hello_for(&b);
    let refused = |this_mac| SyncError::UpdateNeeded { this_mac };
    assert_eq!(
        a.engine.next_batch(&b.peer(), &hello_of_b).err(),
        Some(refused(false))
    );
    assert_refused(&b, &a, &batch_of_b, &refused(false));
    assert_eq!(
        b.engine.next_batch(&a.peer(), &hello_of_newer).err(),
        Some(refused(true))
    );
    set(&b, now + 1);
    let batch_of_newer = a.batch_for(&b, &b.hello_for(&a)).unwrap().bytes;
    set(&b, now);
    assert_refused(&a, &b, &batch_of_newer, &refused(true));
    // Equal again, it goes through.
    set(&a, now);
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn another_household_is_refused() {
    let (a, b) = couple("households");
    let other = Mac::new("households", 3);
    other.ok(
        "household_create",
        json!({ "input": { "name": "Otra", "myName": "Carla", "baseCurrency": "CLP" } }),
    );
    let empty = Mac::new("households", 4);
    pair(&a, &other);
    pair(&a, &empty);
    let foreign = other.hello_for(&a);
    assert_eq!(
        a.engine.next_batch(&other.peer(), &foreign).err(),
        Some(SyncError::OtherHousehold)
    );
    let batch = a.batch_for(&empty, &empty.hello_for(&a)).unwrap();
    assert_refused(&a, &other, &batch.bytes, &SyncError::OtherHousehold);
    // The same bytes are fine for a Mac with no household.
    empty.take(&a, &batch).unwrap();
    drop(b);
}

#[test]
fn an_entry_too_large_for_a_batch_stops_the_sync_by_name() {
    let (a, b) = couple("too-large");
    let account = a.account("Corriente", "shared_full");
    let id = fill_a_batch(&a, &account);
    a.exec(&format!(
        "UPDATE journal_entry SET memo = memo || memo WHERE id = '{id}'"
    ));
    match a.engine.next_batch(&b.peer(), &b.hello_for(&a)) {
        Err(SyncError::TooLarge { id: named, bytes }) => {
            assert_eq!(named, id);
            assert!(bytes > MAX_BATCH_BYTES as u64);
        }
        other => panic!("{:?}", other.map(|b| b.map(|b| b.remaining))),
    }
}

#[test]
fn stamps_over_24_hours_ahead_are_refused_and_exactly_24_hours_are_not() {
    for (ahead, refused) in [(DAY_MS + 1, true), (DAY_MS, false)] {
        let (mut a, mut b) = couple("clock");
        let now = T0 + 60_000;
        b.set_now(now);
        a.set_now(now + ahead);
        a.category("Del futuro");
        if refused {
            assert_offer_refused(&a, &b, &SyncError::ClockAhead);
        } else {
            offer(&a, &b).unwrap();
            assert_eq!(a.shared(), b.shared());
        }
    }
}

#[test]
fn a_database_put_back_by_hand_is_noticed_by_that_mac_only() {
    for changed_since in [false, true] {
        let (mut a, b) = couple("put-back");
        let account = a.account("Corriente", "shared_full");
        a.spend(&account, &food(), "1000", "pan");
        sync(&a, &b);
        let old = a.dir.join("antes.sqlite");
        a.raw().snapshot_to(&old).unwrap();
        a.tick();
        a.spend(&account, &food(), "2000", "se pierde");
        push(&a, &b);
        a = a.reopened(|live| {
            std::fs::copy(&old, live).unwrap();
        });
        if changed_since {
            a.tick();
            a.spend(&account, &food(), "3000", "nuevo");
        }
        let before = a.everything();
        assert_eq!(
            a.engine.next_batch(&b.peer(), &b.hello_for(&a)).err(),
            Some(SyncError::IdentityReset)
        );
        assert_eq!(a.everything(), before);
        // The other Mac sees nothing wrong by itself.
        assert!(b.engine.next_batch(&a.peer(), &a.hello_for(&b)).is_ok());
    }
}

/// The partner's clock is ahead, so this Mac only counts on from the partner's last stamp. What it
/// changes after a restore must not get the stamps of what the restore lost.
#[test]
fn a_restore_never_gives_a_stamp_twice() {
    let (a, mut b) = couple("stamps-again");
    let account = a.account("Corriente", "shared_full");
    sync(&a, &b);
    b.set_now(b.now() + 600_000);
    b.category("Con el reloj adelantado");
    sync(&a, &b);
    let file = a.backup();
    let lost = a.spend(&account, &food(), "2000", "se pierde");
    push(&a, &b);
    a.restore(&file);
    a.spend(&account, &food(), "3000", "nuevo");
    assert_eq!(
        b.lines(&format!(
            "SELECT count(*) FROM journal_entry WHERE id = '{lost}'"
        )),
        ["1"]
    );
    assert_eq!(
        a.engine.next_batch(&b.peer(), &b.hello_for(&a)).err(),
        Some(SyncError::IdentityReset)
    );
}

/// The log of the backup is all that is read when the app opens again.
#[test]
fn a_restore_gives_no_stamp_twice_when_the_app_closes_before_the_next_change() {
    let (mut a, mut b) = couple("stamps-closed");
    let account = a.account("Corriente", "shared_full");
    sync(&a, &b);
    b.set_now(b.now() + 600_000);
    b.category("Con el reloj adelantado");
    sync(&a, &b);
    let file = a.backup();
    a.spend(&account, &food(), "2000", "se pierde");
    push(&a, &b);
    a.restore(&file);
    a = a.reopened(|_| {});
    a.spend(&account, &food(), "3000", "nuevo");
    assert_eq!(
        a.engine.next_batch(&b.peer(), &b.hello_for(&a)).err(),
        Some(SyncError::IdentityReset)
    );
}

#[test]
fn an_open_engine_goes_on_after_the_app_restores_a_backup() {
    let (a, b) = couple("restore-open");
    let account = a.account("Corriente", "shared_full");
    sync(&a, &b);
    let file = a.backup();
    let before = a.engine.position();
    a.restore(&file);
    assert_ne!(a.engine.position(), before, "the restore itself");
    // Nothing was lost, so the exchange goes on.
    a.spend(&account, &food(), "1000", "pan");
    b.spend(&account, &food(), "2000", "queso");
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    // The two entries are not in the backup.
    a.restore(&file);
    assert_eq!(
        a.engine.next_batch(&b.peer(), &b.hello_for(&a)).err(),
        Some(SyncError::IdentityReset)
    );
}

#[test]
fn a_poisoned_app_answers_storage_and_position_still_works() {
    let (a, b) = couple("poison");
    a.category("Mascotas");
    let state = b.hello_for(&a);
    let batch = a.batch_for(&b, &state).unwrap();
    let position = a.engine.position();
    let app = a.app.clone();
    let panicked = std::thread::spawn(move || {
        let _held = app.lock().unwrap();
        panic!("on purpose");
    })
    .join();
    assert!(panicked.is_err());
    assert_eq!(a.engine.hello(&b.peer()).err(), Some(SyncError::Storage));
    assert_eq!(
        a.engine.next_batch(&b.peer(), &state).err(),
        Some(SyncError::Storage)
    );
    assert_eq!(
        a.engine.apply(&b.peer(), &batch.bytes).err(),
        Some(SyncError::Storage)
    );
    assert_eq!(a.engine.position(), position);
}

// ── What slices 6 and 8 will merge is refused until then (DEC-718, Q-3) ──

/// Both take what the other has, and end the same (see `entry_merge.rs` for what holds).
fn assert_both_merge(a: &Mac, b: &Mac) {
    while push(a, b) + push(b, a) > 0 {}
    assert_eq!(a.shared(), b.shared());
    assert_eq!((a.broken(), b.broken()), (vec![], vec![]));
}

/// Both Macs refuse what the other has, and both stay as they were.
fn assert_neither_takes(a: &Mac, b: &Mac) {
    assert_offer_refused(a, b, &SyncError::Storage);
    assert_offer_refused(b, a, &SyncError::Storage);
}

#[test]
fn the_money_side_of_one_entry_changed_on_both_merges() {
    let (a, b) = couple("money");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    sync(&a, &b);
    // One after the other is no conflict.
    a.edit(
        &entry,
        json!({ "amount": { "amount": "1500", "currency": "CLP" } }),
    );
    sync(&a, &b);
    b.edit(
        &entry,
        json!({ "amount": { "amount": "1700", "currency": "CLP" } }),
    );
    sync(&b, &a);
    assert_eq!(a.shared(), b.shared());
    a.edit(
        &entry,
        json!({ "amount": { "amount": "2000", "currency": "CLP" } }),
    );
    b.edit(&entry, json!({ "split": b.halves() }));
    assert_both_merge(&a, &b);
}

#[test]
fn an_entry_deleted_on_one_and_its_money_changed_on_the_other_merges() {
    let (a, b) = couple("delete-money");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    sync(&a, &b);
    a.delete(&entry);
    b.edit(
        &entry,
        json!({ "amount": { "amount": "2000", "currency": "CLP" } }),
    );
    assert_both_merge(&a, &b);
}

/// Its category says what an entry is, so a change of type and one of category are the same thing
/// changed on both.
#[test]
fn the_type_of_an_entry_changed_on_one_and_its_category_on_the_other_merge() {
    for what in ["income", "transfer"] {
        let (a, mut b) = couple(&format!("type-{what}"));
        let account = a.account("Corriente", "shared_full");
        let entry = a.spend(&account, &food(), "1000", "pan");
        sync(&a, &b);
        let mut input = json!({ "type": what, "date": "2026-11-05",
            "amount": { "amount": "1000", "currency": "CLP" } });
        if what == "income" {
            input["accountId"] = json!(account);
            input["categoryId"] = json!(seed_id("income.salary"));
        } else {
            input["fromAccountId"] = json!(account);
            input["toAccountId"] = json!(seed_id("account.savings"));
        }
        a.ok("tx_update", json!({ "id": entry, "input": input }));
        b.tick();
        b.edit(&entry, json!({ "categoryId": delivery() }));
        assert_both_merge(&a, &b);
    }
}

#[test]
fn what_is_not_merged_yet_equal_names_and_keys() {
    type Make = fn(&Mac);
    let made: [(&str, Make); 3] = [
        ("name", |m| drop(m.category("Mascotas"))),
        ("budget", |m| {
            m.budget("2026-11", &food(), "household", "100000")
        }),
        ("rate", |m| drop(m.rate("2026-11-05", "950,12"))),
    ];
    for (what, make) in made {
        let (a, b) = couple(what);
        make(&a);
        make(&b);
        assert_neither_takes(&a, &b);
    }
}

/// Each Mac made its own entry, so no key is equal: only the account's balance would tell.
#[test]
fn what_is_not_merged_yet_two_opening_balances_of_one_account() {
    let (a, b) = couple("openings");
    let id = a.account("Corriente", "shared_full");
    sync(&a, &b);
    for (mac, amount) in [(&a, "500000"), (&b, "400000")] {
        mac.ok(
            "account_update",
            json!({ "id": id, "input": {
                "name": "Corriente", "kind": "checking", "currency": "CLP", "scope": "personal",
                "visibility": "shared_full",
                "openingBalance": { "amount": { "amount": amount, "currency": "CLP" },
                                    "date": "2026-11-01" } } }),
        );
    }
    assert_neither_takes(&a, &b);
}

/// The way out (docs/05): one of the two removes its opening balance.
#[test]
fn removing_one_of_two_opening_balances_releases_both_macs() {
    let (mut a, b) = couple("openings-out");
    let id = a.account("Corriente", "shared_full");
    sync(&a, &b);
    let checking = json!({ "name": "Corriente", "kind": "checking", "currency": "CLP",
                           "scope": "personal", "visibility": "shared_full" });
    for (mac, amount) in [(&a, "500000"), (&b, "400000")] {
        let mut input = checking.clone();
        input["openingBalance"] = json!({ "amount": { "amount": amount, "currency": "CLP" },
                                          "date": "2026-11-01" });
        mac.ok("account_update", json!({ "id": id, "input": input }));
    }
    // Transactions on the Mac that keeps its own don't matter.
    b.spend(&id, &food(), "1000", "pan");
    assert_neither_takes(&a, &b);
    a.tick();
    a.ok("account_update", json!({ "id": id, "input": checking }));
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    let openings = "SELECT count(*) FROM journal_entry \
                    WHERE kind = 'opening_balance' AND deleted = 0";
    assert_eq!((a.int(openings), b.int(openings)), (1, 1));
}

/// A limit is an amount in the card's currency.
#[test]
fn what_is_not_merged_yet_the_currency_of_a_card_and_its_limit() {
    let (a, mut b) = couple("limit");
    let card = |currency: &str, limit: &str| {
        json!({ "name": "Tarjeta", "kind": "credit_card", "currency": currency,
                "scope": "personal", "visibility": "shared_full",
                "creditLimit": { "amount": limit, "currency": currency } })
    };
    let made = a.ok("account_create", json!({ "input": card("CLP", "500000") }));
    let id = made["id"].as_str().unwrap();
    sync(&a, &b);
    let change = |mac: &Mac, input: Value| {
        mac.ok("account_update", json!({ "id": id, "input": input }));
    };
    // One after the other is no conflict.
    change(&a, card("USD", "5000"));
    sync(&a, &b);
    change(&b, card("USD", "900"));
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    // 900,00 and 90.000 are one stored number, so here only the currency changes.
    change(&a, card("CLP", "90000"));
    b.tick();
    change(&b, card("USD", "700"));
    assert_neither_takes(&a, &b);
}

/// The second Mac moved an entry to its own private account, and the third one gets everything
/// else from it. The third then never asks the first for that entry.
#[test]
fn what_is_not_merged_yet_an_entry_that_the_copy_in_the_middle_keeps_to_itself() {
    let (a, b) = couple("middle");
    let c = Mac::new("middle", 3);
    pair(&a, &c);
    pair(&b, &c);
    let account = a.account("Corriente", "shared_full");
    let moved = a.spend(&account, &food(), "1000", "uno");
    a.spend(&account, &food(), "2000", "dos");
    push(&a, &b);
    let private = b.account("Reservada", "private");
    b.edit(&moved, json!({ "accountId": private }));
    push(&b, &c);
    assert!(a.batch_for(&c, &c.hello_for(&a)).is_none());
    let has = format!("SELECT count(*) FROM journal_entry WHERE id = '{moved}'");
    assert_eq!((a.int(&has), c.int(&has)), (1, 0));
}

/// The first Mac knew the second one's change when it made its own. The third got only the last
/// one, and what came with it says so.
#[test]
fn two_changes_in_turn_that_a_third_copy_got_from_the_last_merge() {
    let (mut a, mut b) = couple("in-turn");
    let c = Mac::new("in-turn", 3);
    pair(&a, &c);
    pair(&b, &c);
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    push(&a, &b);
    push(&a, &c);
    let amount = |minor: &str| json!({ "amount": { "amount": minor, "currency": "CLP" } });
    b.tick();
    b.edit(&entry, amount("2000"));
    push(&b, &a);
    a.tick();
    a.tick();
    a.edit(&entry, amount("3000"));
    push(&a, &c);
    assert_both_merge(&b, &c);
}

#[test]
fn what_is_not_merged_yet_two_moves_that_form_a_loop() {
    let (a, b) = couple("loop");
    let (x, y) = (a.category("Equis"), a.category("Ye"));
    sync(&a, &b);
    let under = |mac: &Mac, id: &str, parent: &str| {
        mac.ok(
            "category_move",
            json!({ "input": { "id": id, "parentId": parent, "index": 0 } }),
        );
    };
    under(&a, &x, &y);
    under(&b, &y, &x);
    assert_neither_takes(&a, &b);
}

/// The second rename changes only the letters' case, so the key it is found by stays as it was.
#[test]
fn a_name_and_the_key_it_is_found_by_win_together() {
    let (mut a, mut b) = couple("name-key");
    let id = a.category("Comida rara");
    sync(&a, &b);
    b.tick();
    b.rename_category(&id, "Víveres");
    a.tick();
    a.tick();
    a.rename_category(&id, "COMIDA RARA");
    sync(&a, &b);
    let names = format!("SELECT name, name_key FROM category WHERE id = '{id}'");
    assert_eq!(a.lines(&names), ["COMIDA RARA|comida rara"]);
    assert_eq!(a.shared(), b.shared());
}

/// The later change sets the same source, so only the rate looks changed.
#[test]
fn a_rate_and_its_source_win_together() {
    let (mut a, mut b) = couple("rate-source");
    a.rate("2026-11-05", "950,12");
    sync(&a, &b);
    let file = b.dir.join("tasas.csv");
    std::fs::write(&file, "fecha;valor\n05-11-2026;960,5\n").unwrap();
    b.tick();
    b.ok(
        "fx_rate_import_csv",
        json!({ "input": { "path": file, "base": "USD", "quote": "CLP", "overwrite": true } }),
    );
    a.tick();
    a.tick();
    a.rate("2026-11-05", "970");
    sync(&a, &b);
    let rate = "SELECT rate, source FROM fx_rate";
    assert_eq!(a.lines(rate), ["970|manual"]);
    assert_eq!(a.shared(), b.shared());
}

/// A household account has no owner, so an owner given to it on the other Mac brings its scope along.
#[test]
fn the_scope_of_an_account_and_its_owner_win_together() {
    let (a, mut b) = couple("scope-owner");
    let id = a.account("Corriente", "shared_full");
    sync(&a, &b);
    let checking = json!({ "name": "Corriente", "kind": "checking", "currency": "CLP" });
    let mut household = checking.clone();
    household["scope"] = json!("household");
    a.ok("account_update", json!({ "id": id, "input": household }));
    b.tick();
    let mut handed_over = checking;
    handed_over["scope"] = json!("personal");
    handed_over["visibility"] = json!("shared_full");
    handed_over["ownerMemberId"] = json!(b.me());
    b.ok("account_update", json!({ "id": id, "input": handed_over }));
    sync(&a, &b);
    let account = format!("SELECT scope, owner_member_id FROM account WHERE id = '{id}'");
    assert_eq!(a.lines(&account), [format!("personal|{}", b.me())]);
    assert_eq!(a.shared(), b.shared());
}

/// The app keeps who owns an account that paid something shared: the payer is its owner (DEC-203).
#[test]
fn what_is_not_merged_yet_an_account_handed_over_and_what_its_owner_paid_from_it() {
    type Pay = fn(&Mac, &str, &str);
    let split: Pay = |mac, account, _| {
        let entry = mac.spend(account, &food(), "1000", "pan");
        mac.edit(&entry, json!({ "split": mac.halves() }));
    };
    fn pay_between(mac: &Mac, from: &str, to: &str) {
        mac.ok(
            "settlement_create",
            json!({ "input": { "fromAccountId": from, "toAccountId": to, "date": "2026-11-05",
                               "amount": { "amount": "1000", "currency": "CLP" } } }),
        );
    }
    let settle: Pay = pay_between;
    let receive: Pay = |mac, to, from| pay_between(mac, from, to);
    let answers = [
        ("household-split", "household", split),
        ("partner-split", "personal", split),
        ("household-settled", "household", settle),
        ("partner-settled", "personal", settle),
        ("household-received", "household", receive),
        ("partner-received", "personal", receive),
    ]
    .map(|(what, scope, pay)| {
        let (a, b) = couple(what);
        let id = a.account("De Ana", "shared_full");
        let theirs = b.account("De Beto", "shared_full");
        sync(&a, &b);
        let mut input = json!({ "name": "De Ana", "kind": "checking", "currency": "CLP",
                                "scope": scope });
        if scope == "personal" {
            input["visibility"] = json!("shared_full");
            input["ownerMemberId"] = json!(b.me());
        }
        a.ok("account_update", json!({ "id": id, "input": input }));
        pay(&b, &id, &theirs);
        let changed = |from: &Mac, to: &Mac| offer(from, to).map(|x| x.changed);
        (what, changed(&a, &b), changed(&b, &a))
    });
    let refused = Err(SyncError::Storage);
    assert_eq!(
        answers,
        [
            "household-split",
            "partner-split",
            "household-settled",
            "partner-settled",
            "household-received",
            "partner-received"
        ]
        .map(|w| (w, refused.clone(), refused.clone()))
    );
}

/// The person who paid from it undoes the split, and both Macs go on.
#[test]
fn undoing_what_was_paid_releases_an_account_handed_over() {
    for way_out in ["deleted", "split-undone"] {
        let (a, mut b) = couple(&format!("handed-{way_out}"));
        let account = a.account("De Ana", "shared_full");
        sync(&a, &b);
        a.ok(
            "account_update",
            json!({ "id": account, "input": { "name": "De Ana", "kind": "checking",
                "currency": "CLP", "scope": "household" } }),
        );
        let entry = b.spend(&account, &food(), "1000", "pan");
        b.edit(&entry, json!({ "split": b.halves() }));
        assert_neither_takes(&a, &b);
        b.tick();
        if way_out == "deleted" {
            b.delete(&entry);
        } else {
            b.edit(&entry, json!({ "split": null }));
        }
        sync(&a, &b);
        assert_eq!(a.shared(), b.shared(), "{way_out}");
    }
}

/// One person alone undoes a split and then hands the account over, and a cut comes between the
/// two: accounts go in the first batch, and the entry in a later one.
#[test]
fn an_account_handed_over_arrives_before_the_split_undone_for_it() {
    let (a, b) = couple("handed-cut");
    let a = a.with_batch_rows(1);
    let account = a.account("De Ana", "shared_full");
    let other = a.account("Otra", "shared_full");
    sync(&a, &b);
    // Recorded by the other Mac: only what the sender holds says that it knew.
    let entry = b.spend(&account, &food(), "1000", "pan");
    b.edit(&entry, json!({ "split": b.halves() }));
    sync(&a, &b);
    for amount in ["2000", "3000"] {
        a.spend(&other, &food(), amount, "antes");
    }
    a.delete(&entry);
    a.ok(
        "account_update",
        json!({ "id": account, "input": { "name": "De Ana", "kind": "checking",
            "currency": "CLP", "scope": "household" } }),
    );
    assert!(push(&a, &b) > 1);
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

/// Two people tidy up the same duplicate, each the other way: no category would be left.
#[test]
fn what_is_not_merged_yet_two_categories_merged_into_each_other() {
    let (mut a, b) = couple("merged-both-ways");
    let (one, two) = (a.category("Mascota"), a.category("Mascotas"));
    let third = a.category("Animales");
    sync(&a, &b);
    let merge = |mac: &Mac, from: &str, into: &str| {
        mac.ok(
            "category_delete",
            json!({ "input": { "id": from, "mergeIntoId": into } }),
        );
    };
    merge(&a, &one, &two);
    merge(&b, &two, &one);
    assert_neither_takes(&a, &b);
    // The way out: merge the one that is left into another.
    a.tick();
    merge(&a, &two, &third);
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn an_entry_deleted_on_both_macs_stops_nothing() {
    let (a, mut b) = couple("deleted-twice");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "repetido");
    sync(&a, &b);
    a.delete(&entry);
    b.tick();
    b.delete(&entry);
    let answers = [offer(&a, &b), offer(&b, &a)].map(|x| x.err());
    assert_eq!(answers, [None, None]);
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

/// What each changed before it still counts, for when the entry is restored.
#[test]
fn an_entry_deleted_on_both_macs_merges_whatever_each_changed_before() {
    for is_edited_twice in [false, true] {
        let (a, mut b) = couple("edited-and-deleted");
        let account = a.account("Corriente", "shared_full");
        let entry = a.spend(&account, &food(), "1000", "pan");
        sync(&a, &b);
        b.tick();
        let to = |amount: &str| json!({ "amount": { "amount": amount, "currency": "CLP" } });
        a.edit(&entry, to("2000"));
        if is_edited_twice {
            b.edit(&entry, to("3000"));
        }
        a.delete(&entry);
        b.delete(&entry);
        assert_both_merge(&a, &b);
    }
}

/// Each Mac adds one partner, as it may: only both together make three members.
#[test]
fn what_is_not_merged_yet_a_partner_added_on_both_macs() {
    let (a, b) = new_household("two-partners");
    push(&a, &b);
    b.exec("UPDATE device SET member_id = (SELECT id FROM member) WHERE is_local = 1");
    for mac in [&a, &b] {
        mac.ok(
            "member_add",
            json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
        );
    }
    assert_neither_takes(&a, &b);
}

/// Between two people, and between two currencies: entries with rules of their own.
#[test]
fn a_settlement_and_a_currency_exchange_arrive() {
    let (a, b) = couple("settled-exchanged");
    let (mine, theirs) = (
        a.account("De Ana", "shared_full"),
        b.account("De Beto", "shared_full"),
    );
    let dollars = a.ok(
        "account_create",
        json!({ "input": { "name": "Dólares", "kind": "checking", "currency": "USD",
                           "scope": "personal", "visibility": "shared_full" } }),
    );
    sync(&a, &b);
    let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
    let settled = b.ok(
        "settlement_create",
        json!({ "input": { "fromAccountId": theirs, "toAccountId": mine,
                           "amount": clp("1000"), "date": "2026-11-05" } }),
    );
    let exchanged = a.ok(
        "tx_create",
        json!({ "input": { "type": "fx_exchange", "fromAccountId": mine, "fromAmount": clp("95000"),
                           "toAccountId": dollars["id"],
                           "toAmount": { "amount": "100,00", "currency": "USD" },
                           "date": "2026-11-05" } }),
    );
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    for made in [settled, exchanged] {
        let read = |mac: &Mac| mac.ok("tx_get", json!({ "id": made["id"] }));
        assert_eq!(read(&a), read(&b));
    }
    let summary = |mac: &Mac| mac.ok("settle_up_summary", json!({}))["balances"].clone();
    assert_eq!(summary(&a), summary(&b));
}

// ── Privacy and trust ──

#[test]
fn private_changes_leave_no_trace_in_what_is_sent() {
    let (a, b) = couple("private");
    let open = a.account("Corriente", "shared_full");
    a.spend(&open, &food(), "1000", "a la vista");
    sync(&a, &b);
    let quiet = b.hello_for(&a);
    let last = a.int("SELECT max(hlc) FROM change_log");

    let hidden = a.account("SECRETO cuenta", "private");
    let summary = a.account("SECRETO resumen", "shared_summary");
    a.spend(&hidden, &food(), "7654321", "SECRETO gasto");
    a.spend(&summary, &food(), "8765432", "SECRETO resumido");
    a.budget("2026-11", &food(), "personal", "6543219");
    a.ok(
        "rule_save",
        json!({ "input": { "name": "SECRETO regla", "isEnabled": true, "scope": "device",
            "conditions": [{ "type": "description", "op": "contains", "text": "SECRETO" }],
            "actions": [{ "type": "category", "categoryId": food() }] } }),
    );
    // Not even an entry no batch could take.
    a.exec(&format!(
        "UPDATE journal_entry SET memo = replace(hex(zeroblob({MAX_BATCH_BYTES})), '00', 'xx') \
         WHERE description = 'SECRETO gasto'"
    ));
    assert!(a.batch_for(&b, &quiet).is_none());

    let mut marks = a.lines(&format!(
        "SELECT entity_id FROM change_log WHERE hlc > {last} \
         UNION SELECT hlc FROM change_log WHERE hlc > {last}"
    ));
    assert!(marks.len() > 10);
    marks.extend(["SECRETO", "7654321", "8765432", "6543219"].map(str::to_owned));
    let clean = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes).into_owned();
        for mark in &marks {
            assert!(!text.contains(mark.as_str()), "{mark} was sent");
        }
    };
    clean(&a.hello_for(&b));
    a.spend(&open, &food(), "2000", "también a la vista");
    let batch = a.batch_for(&b, &quiet).unwrap();
    assert_eq!(batch.remaining, 0);
    clean(&batch.bytes);
    clean(&b.take(&a, &batch).unwrap().receipt);
    assert_eq!(a.shared(), b.shared());
    assert_eq!(
        b.int("SELECT count(*) FROM account WHERE name LIKE 'SECRETO%'"),
        0
    );
}

#[test]
fn a_table_without_an_entry_is_not_sent_and_is_refused_on_arrival() {
    let (a, b) = couple("tables");
    let state = b.hello_for(&a);
    a.ok(
        "rule_save",
        json!({ "input": { "name": "Farmacia", "isEnabled": true, "scope": "household",
            "conditions": [{ "type": "description", "op": "contains", "text": "farmacia" }],
            "actions": [{ "type": "category", "categoryId": food() }] } }),
    );
    assert!(a.batch_for(&b, &state).is_none());
    a.rate("2026-11-05", "950,12");
    let batch = a.batch_for(&b, &state).unwrap().bytes;
    for table in [
        "rule",
        "device",
        "local_setting",
        "change_log",
        "no_such_table",
    ] {
        let wrong = replaced(&batch, "fx_rate", table);
        assert_refused(&a, &b, &wrong, &SyncError::Malformed);
    }
    b.engine.apply(&a.peer(), &batch).unwrap();
}

#[test]
fn a_private_account_of_this_mac_is_not_changed_by_the_other() {
    type Write = fn(&Mac, &str);
    let narrow = |mac: &Mac, id: &str| {
        mac.ok(
            "account_update",
            json!({ "id": id, "input": { "name": "Corriente", "kind": "checking",
                "currency": "CLP", "scope": "personal", "visibility": "private" } }),
        );
    };
    let writes: [(&str, Write); 3] = [
        ("open-again", |mac, id| {
            for visibility in ["shared_summary", "shared_full"] {
                mac.ok(
                    "account_update",
                    json!({ "id": id, "input": { "name": "Corriente", "kind": "checking",
                        "currency": "CLP", "scope": "personal", "visibility": visibility } }),
                );
            }
        }),
        ("archive", |mac, id| {
            mac.ok("account_archive", json!({ "id": id }));
        }),
        ("post", |mac, id| {
            drop(mac.spend(id, &food(), "1000", "ajeno"))
        }),
    ];
    for (what, write) in writes {
        let (a, mut b) = couple(what);
        let account = a.account("Corriente", "shared_full");
        sync(&a, &b);
        narrow(&a, &account);
        b.tick();
        write(&b, &account);
        assert_offer_refused(&b, &a, &SyncError::Malformed);
    }
}

/// The sender says it knew of the move, so nothing looks changed on both.
#[test]
fn an_entry_moved_to_a_private_account_is_not_moved_back_by_the_other() {
    let (a, mut b) = couple("move-back");
    let (one, two) = (
        a.account("Corriente", "shared_full"),
        a.account("Vista", "shared_full"),
    );
    let hidden = a.account("Reservada", "private");
    let entry = a.spend(&one, &food(), "1000", "pan");
    sync(&a, &b);
    a.edit(
        &entry,
        json!({ "accountId": hidden, "description": "RESERVADO" }),
    );
    let known = a.int("SELECT max(hlc) FROM change_log");
    b.tick();
    b.edit(&entry, json!({ "accountId": two }));
    b.exec(&format!(
        "INSERT INTO change_log (change_id, hlc, device_id, entity, entity_id, op, fields_json, \
         visibility, applied_at) VALUES ('forged', {known}, '{}', 'journal_entry', '{entry}', \
         'upsert', '{{\"memo\":{{}}}}', 'household', '2026-11-05')",
        a.device
    ));
    assert_offer_refused(&b, &a, &SyncError::Malformed);
}

/// An old batch arrives again after the account in it was made private here: nothing in it is new.
#[test]
fn a_batch_from_before_an_account_was_made_private_changes_nothing() {
    let (a, b) = couple("old-and-private");
    let account = b.account("Conjunta", "shared_full");
    let old = b.batch_for(&a, &a.hello_for(&b)).unwrap();
    a.take(&b, &old).unwrap();
    a.ok(
        "account_update",
        json!({ "id": account, "input": { "name": "Conjunta", "kind": "checking",
            "currency": "CLP", "scope": "personal", "visibility": "private" } }),
    );
    assert_eq!(a.take(&b, &old).unwrap().changed, 0);
}

/// Values the schema takes and the app never writes: each would leave a screen or a command broken.
#[test]
fn values_this_macs_screens_cannot_show_are_malformed() {
    let (a, b) = couple("values");
    let account = b.account("Corriente", "shared_full");
    let category = b.category("Mascotas");
    let entry = b.spend(&account, &category, "1000", "uno");
    let other = b.spend(&account, &category, "2000", "dos");
    b.rate("2026-11-05", "950,12");
    b.budget("2026-11", &category, "household", "100000");
    sync(&a, &b);
    let rate = b.text("SELECT id FROM fx_rate");
    let line = b.text("SELECT id FROM budget_line");
    let set = |table: &'static str, id: &str, set: &str| {
        let sql = format!("UPDATE {table} SET {set} WHERE id = '{id}'");
        vec![(table, id.to_owned(), sql)]
    };
    let huge = [&entry, &other]
        .iter()
        .flat_map(|e| {
            b.lines(&format!(
                "SELECT id, sign(amount_minor) FROM posting WHERE entry_id = '{e}'"
            ))
        })
        .flat_map(|line| {
            let (id, sign) = line.split_once('|').unwrap();
            let amount = sign.parse::<i64>().unwrap() * (i64::MAX - 1);
            set("posting", id, &format!("amount_minor = {amount}"))
        })
        .collect();
    let cases = [
        (
            "account-order",
            set("account", &account, "sort_order = 1099511627776"),
        ),
        (
            "category-order",
            set("category", &category, "sort_order = 1099511627776"),
        ),
        ("name-key", set("category", &category, "name_key = 'otra'")),
        (
            "entry-date",
            set("journal_entry", &entry, "entry_date = '2026-02-31'"),
        ),
        (
            "rate-date",
            set("fx_rate", &rate, "rate_date = '2026-02-31'"),
        ),
        ("period", set("budget_line", &line, "period = '2026-13'")),
        ("balance", huge),
        (
            "id",
            vec![(
                "category",
                "suelta".to_owned(),
                "INSERT INTO category (id, kind, name, name_key, hlc, hlc_device) \
                 VALUES ('suelta', 'expense', 'Suelta', 'suelta', 0, '')"
                    .to_owned(),
            )],
        ),
    ];
    for (what, writes) in cases {
        let twin = b.twin(&format!("values-{what}"));
        for (table, id, sql) in writes {
            twin.forge(table, &id, &sql);
        }
        let before = a.everything();
        let answer = offer(&twin, &a).map(|x| x.changed);
        assert_eq!(answer, Err(SyncError::Malformed), "{what}");
        assert_eq!(a.everything(), before, "{what}");
    }
}

/// Entries and rates that the schema takes and a list of this Mac could not show.
#[test]
fn an_entry_or_a_rate_that_no_command_writes_is_malformed() {
    let (a, b) = couple("shapes");
    let account = b.account("Corriente", "shared_full");
    let entry = b.spend(&account, &food(), "1000", "uno");
    let rate = b.rate("2026-11-05", "950,12");
    sync(&a, &b);
    let leg = b.text(&format!(
        "SELECT id FROM posting WHERE entry_id = '{entry}' AND leg = 'account'"
    ));
    let cases = [
        (
            "kind",
            "journal_entry",
            &entry,
            "kind = 'fx_exchange'".to_owned(),
        ),
        (
            "legs",
            "posting",
            &leg,
            format!(
                "leg = 'category', account_id = NULL, status = NULL, category_id = '{}'",
                delivery()
            ),
        ),
        ("rate", "fx_rate", &rate, "rate = 'abc'".to_owned()),
    ];
    let answers = cases.map(|(what, table, id, set)| {
        let twin = b.twin(&format!("shapes-{what}"));
        twin.forge(
            table,
            id,
            &format!("UPDATE {table} SET {set} WHERE id = '{id}'"),
        );
        let copy = a.twin(&format!("shapes-to-{what}"));
        (what, offer(&twin, &copy).map(|x| x.changed))
    });
    let malformed = Err(SyncError::Malformed);
    assert_eq!(
        answers,
        ["kind", "legs", "rate"].map(|w| (w, malformed.clone()))
    );
}

/// What settling up reads without asking again: who paid, and that there are two members.
#[test]
fn what_settling_up_cannot_read_is_malformed() {
    let (a, b) = couple("settling");
    let account = b.account("Corriente", "shared_full");
    let shared = b.spend(&account, &food(), "1000", "uno");
    b.edit(&shared, json!({ "split": b.halves() }));
    let moved = b.ok(
        "tx_create",
        json!({ "input": { "type": "transfer", "fromAccountId": account,
            "toAccountId": seed_id("account.savings"),
            "amount": { "amount": "5000", "currency": "CLP" }, "date": "2026-11-05" } }),
    );
    let moved = moved["id"].as_str().unwrap().to_owned();
    sync(&a, &b);
    let third = "0190d000-0000-7000-8000-0000000000cc".to_owned();
    let entry = |id: &str, set: &str| format!("UPDATE journal_entry SET {set} WHERE id = '{id}'");
    let cases = [
        (
            "payer",
            "journal_entry",
            &shared,
            entry(&shared, "payer_member_id = NULL"),
        ),
        (
            "settlement",
            "journal_entry",
            &moved,
            entry(&moved, "kind = 'settlement'"),
        ),
        (
            "opening",
            "journal_entry",
            &moved,
            entry(&moved, "kind = 'opening_balance'"),
        ),
        (
            "member",
            "member",
            &third,
            format!(
                "INSERT INTO member (id, household_id, display_name, hlc, hlc_device) \
                 SELECT '{third}', id, 'Tercera', 0, '' FROM household"
            ),
        ),
    ];
    let answers = cases.map(|(what, table, id, sql)| {
        let twin = b.twin(&format!("settling-{what}"));
        twin.forge(table, id, &sql);
        let copy = a.twin(&format!("settling-to-{what}"));
        (what, offer(&twin, &copy).map(|x| x.changed))
    });
    let malformed = Err(SyncError::Malformed);
    assert_eq!(
        answers,
        ["payer", "settlement", "opening", "member"].map(|w| (w, malformed.clone()))
    );
}

/// Until slice 5 decides what each person sees, no Mac tells another about an entry that uses an
/// account it doesn't have: it would arrive as if nobody had that account.
#[test]
fn an_entry_with_a_hidden_part_stays_on_its_mac() {
    let (a, b) = couple("hidden-kept");
    let account = a.account("De Ana", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    a.edit(&entry, json!({ "split": a.halves() }));
    sync(&a, &b);
    b.exec(&format!(
        "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL \
         WHERE entry_id = '{entry}' AND leg = 'account'"
    ));
    b.ok(
        "tx_edit_details",
        json!({ "input": { "id": entry, "date": "2026-11-06", "description": "RESERVADO",
                           "memo": "", "categoryId": food() } }),
    );
    assert!(b.batch_for(&a, &a.hello_for(&b)).is_none());
    b.category("Mascotas");
    let batch = b.batch_for(&a, &a.hello_for(&b)).unwrap();
    let text = String::from_utf8(batch.bytes.clone()).unwrap();
    assert!(!text.contains("RESERVADO") && !text.contains(&entry));
    assert!(a.take(&b, &batch).unwrap().changed > 0);
    let leg = format!("SELECT leg FROM posting WHERE entry_id = '{entry}' AND amount_minor < 0");
    assert_eq!(a.text(&leg), "account");
    // What the Mac with the account changes of it is not taken either.
    a.edit(&entry, json!({ "description": "pan y queso" }));
    assert_offer_refused(&a, &b, &SyncError::Malformed);
}

/// Its hidden part is deleted with it, and is no less hidden.
#[test]
fn a_payment_deleted_where_it_has_a_hidden_part_stays_on_its_mac() {
    let (a, b) = couple("hidden-deleted");
    let (theirs, mine) = (
        a.account("De Ana", "shared_full"),
        b.account("De Beto", "shared_full"),
    );
    sync(&a, &b);
    let paid = b.ok(
        "settlement_create",
        json!({ "input": { "fromAccountId": mine, "toAccountId": theirs, "date": "2026-11-05",
                           "amount": { "amount": "1000", "currency": "CLP" } } }),
    );
    let paid = paid["id"].as_str().unwrap();
    sync(&a, &b);
    let is_compared = |mac: &Mac| mac.shared().iter().any(|line| line.contains(paid));
    assert!(is_compared(&a) && is_compared(&b));
    b.exec(&format!(
        "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL \
         WHERE account_id = '{theirs}'"
    ));
    assert!(!is_compared(&b));
    b.delete(paid);
    assert!(b.batch_for(&a, &a.hello_for(&b)).is_none());
    assert!(!is_compared(&b));
}

#[test]
fn a_hidden_part_that_arrives_is_malformed() {
    let (a, b) = couple("hidden-arrives");
    let (theirs, mine) = (
        a.account("De Ana", "shared_full"),
        b.account("De Beto", "shared_full"),
    );
    let known = a.spend(&theirs, &food(), "1000", "pan");
    sync(&a, &b);
    let hide = |row: &mut Value| {
        row["fields"]["leg"][0] = json!("hidden");
        row["fields"]["account_id"][0] = Value::Null;
        row["fields"]["status"][0] = Value::Null;
    };
    for what in ["expense", "shared", "paid", "received", "known", "dead"] {
        let from = b.twin(&format!("hidden-{what}"));
        let to = a.twin(&format!("hidden-to-{what}"));
        match what {
            "known" => from.edit(&known, json!({ "description": "pan y queso" })),
            "paid" | "received" => {
                from.ok(
                    "settlement_create",
                    json!({ "input": { "fromAccountId": mine, "toAccountId": theirs,
                        "date": "2026-11-05",
                        "amount": { "amount": "1000", "currency": "CLP" } } }),
                );
            }
            _ => {
                let entry = from.spend(&mine, &food(), "1000", "uno");
                if what == "shared" {
                    from.edit(&entry, json!({ "split": from.halves() }));
                }
            }
        }
        let good = from.batch_for(&to, &to.hello_for(&from)).unwrap();
        let mut batch: Value = serde_json::from_slice(&good.bytes).unwrap();
        let rows = batch["groups"][0]["rows"].as_array_mut().unwrap();
        let account = if what == "received" { &theirs } else { &mine };
        let account = if what == "known" { &theirs } else { account };
        let leg = rows
            .iter_mut()
            .find(|r| r["fields"]["account_id"][0] == **account)
            .unwrap();
        if what == "dead" {
            // Beside the live ones, a part that somebody took out.
            let mut gone = leg.clone();
            gone["id"] = json!("0190d000-0000-7000-8000-0000000000dd");
            gone["fields"]["deleted"][0] = json!(1);
            hide(&mut gone);
            rows.push(gone);
        } else {
            hide(leg);
        }
        let bytes = serde_json::to_vec(&batch).unwrap();
        assert_refused(&from, &to, &bytes, &SyncError::Malformed);
        assert!(to.take(&from, &good).unwrap().changed > 0, "{what}");
    }
}

/// Rows that no command writes, each valid by itself: every one would change what this Mac's
/// screens say, with no command to put it right.
#[test]
fn a_row_that_no_command_writes_is_malformed() {
    let (a, b) = couple("no-command");
    let account = b.account("Corriente", "shared_full");
    let category = b.category("Mascotas");
    b.spend(&account, &category, "1000", "uno");
    sync(&a, &b);
    let household = b.text("SELECT id FROM household");
    let answers = [
        ("household", &household, "base_currency_code = 'USD'"),
        ("category", &category, "kind = 'income'"),
    ]
    .map(|(table, id, set)| {
        let twin = b.twin(&format!("no-command-{table}"));
        twin.forge(
            table,
            id,
            &format!("UPDATE {table} SET {set} WHERE id = '{id}'"),
        );
        let copy = a.twin(&format!("no-command-to-{table}"));
        (table, offer(&twin, &copy).map(|x| x.changed))
    });
    let malformed = Err(SyncError::Malformed);
    assert_eq!(
        answers,
        ["household", "category"].map(|w| (w, malformed.clone()))
    );
}

/// No command deletes an account, and an honest Mac would not send one, so the bytes say it.
#[test]
fn a_deleted_account_is_malformed() {
    let (a, b) = couple("account-deleted");
    let account = b.account("Corriente", "shared_full");
    b.spend(&account, &food(), "1000", "uno");
    sync(&a, &b);
    b.ok("account_archive", json!({ "id": account }));
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    let mut rows = batch["catalogue"].as_array_mut().unwrap().iter_mut();
    let row = rows.find(|r| r["id"] == account).unwrap();
    // As changed together with the archiving.
    row["fields"]["deleted"] = row["fields"]["is_archived"].clone();
    assert_eq!(row["fields"]["deleted"][0], 1);
    let twin = a.twin("account-deleted-good");
    assert!(twin.engine.apply(&b.peer(), &good).unwrap().changed > 0);
    let bytes = serde_json::to_vec(&batch).unwrap();
    assert_refused(&b, &a, &bytes, &SyncError::Malformed);
}

/// The shares add up to what was spent, and settling up can't read them.
#[test]
fn a_share_below_zero_and_a_shared_refund_are_malformed() {
    let (a, b) = couple("share-signs");
    let account = b.account("Corriente", "shared_full");
    // One peso can't be halved, so one of the two owes nothing, and that is right.
    let peso = b.spend(&account, &food(), "1", "dulce");
    b.edit(&peso, json!({ "split": b.halves() }));
    let of_peso =
        format!("SELECT amount_minor FROM entry_share WHERE entry_id = '{peso}' ORDER BY 1");
    assert_eq!(b.lines(&of_peso), ["0", "1"]);
    let entry = b.spend(&account, &food(), "1000", "uno");
    b.edit(&entry, json!({ "split": b.halves() }));
    sync(&a, &b);
    assert_eq!(a.lines(&of_peso), ["0", "1"]);
    let ids = |table: &str| {
        b.lines(&format!(
            "SELECT id FROM {table} WHERE entry_id = '{entry}' ORDER BY id"
        ))
    };
    let (postings, shares) = (ids("posting"), ids("entry_share"));
    let set = |table: &'static str, id: &str, amount: &str| {
        let sql = format!("UPDATE {table} SET amount_minor = {amount} WHERE id = '{id}'");
        (table, id.to_owned(), sql)
    };
    let below = vec![
        set("entry_share", &shares[0], "-1000"),
        set("entry_share", &shares[1], "2000"),
    ];
    let refund = postings
        .iter()
        .map(|id| set("posting", id, "-amount_minor"))
        .chain(
            shares
                .iter()
                .map(|id| set("entry_share", id, "-amount_minor")),
        )
        .collect();
    let answers = [("below-zero", below), ("refund", refund)].map(|(what, writes)| {
        let twin = b.twin(&format!("signs-{what}"));
        for (table, id, sql) in writes {
            twin.forge(table, &id, &sql);
        }
        let copy = a.twin(&format!("signs-to-{what}"));
        (what, offer(&twin, &copy).map(|x| x.changed))
    });
    let malformed = Err(SyncError::Malformed);
    assert_eq!(
        answers,
        ["below-zero", "refund"].map(|w| (w, malformed.clone()))
    );
}

/// A settlement is between two people and a transfer between two accounts. An account handed over
/// meanwhile gives the first too, so which refusal it is doesn't matter here.
#[test]
fn a_settlement_with_oneself_and_a_transfer_to_the_same_account_are_refused() {
    let (a, b) = couple("same-account");
    let (mine, other) = (
        b.account("De Beto", "shared_full"),
        b.account("Vista de Beto", "shared_full"),
    );
    let theirs = a.account("De Ana", "shared_full");
    let food = food();
    let spent = b.spend(&mine, &food, "1000", "uno");
    sync(&a, &b);
    let money = json!({ "amount": "5000", "currency": "CLP" });
    let settled = b.ok(
        "settlement_create",
        json!({ "input": { "fromAccountId": mine, "toAccountId": theirs, "amount": money,
                           "date": "2026-11-05" } }),
    );
    let moved = b.ok(
        "tx_create",
        json!({ "input": { "type": "transfer", "fromAccountId": mine, "toAccountId": other,
                           "amount": money, "date": "2026-11-05" } }),
    );
    sync(&a, &b);
    let arriving = |entry: &Value| {
        b.text(&format!(
            "SELECT id FROM posting WHERE entry_id = {} AND amount_minor > 0",
            entry["id"].to_string().replace('"', "'")
        ))
    };
    let to = |account: &str| format!("account_id = '{account}'");
    let answers = [
        ("settled", "posting", arriving(&settled), to(&other)),
        ("moved", "posting", arriving(&moved), to(&mine)),
        // Paid by somebody, but to a category.
        (
            "spent",
            "journal_entry",
            spent,
            format!("kind = 'settlement', payer_member_id = '{}'", b.me()),
        ),
    ]
    .map(|(what, table, id, set)| {
        let twin = b.twin(&format!("same-{what}"));
        twin.forge(
            table,
            &id,
            &format!("UPDATE {table} SET {set} WHERE id = '{id}'"),
        );
        let copy = a.twin(&format!("same-to-{what}"));
        (what, offer(&twin, &copy).map(|x| x.changed))
    });
    // An account handed over meanwhile looks like the first one.
    assert_eq!(
        answers,
        [
            ("settled", Err(SyncError::Storage)),
            ("moved", Err(SyncError::Malformed)),
            ("spent", Err(SyncError::Malformed))
        ]
    );
}

/// The account came with a batch that was cut, and its last change could not be claimed yet: the
/// next batch brings it again, and nothing in it is new.
#[test]
fn an_account_made_private_between_two_batches_stops_nothing() {
    let (a, b) = couple("private-between");
    let b = b.with_batch_rows(1);
    let account = b.account("Conjunta", "shared_full");
    let other = b.account("De Beto", "shared_full");
    for amount in ["1000", "2000", "3000"] {
        b.spend(&other, &food(), amount, "pan");
    }
    b.ok("account_archive", json!({ "id": account }));
    let first = b.batch_for(&a, &a.hello_for(&b)).unwrap();
    assert!(first.remaining > 0);
    a.take(&b, &first).unwrap();
    a.ok(
        "account_update",
        json!({ "id": account, "input": { "name": "Conjunta", "kind": "checking",
            "currency": "CLP", "scope": "personal", "visibility": "private" } }),
    );
    assert!(push(&b, &a) > 0);
    assert_eq!(
        a.int("SELECT count(*) FROM journal_entry WHERE kind = 'regular'"),
        3
    );
}

/// The other Mac held the account once, and asks with one stamp after another, of either Mac.
#[test]
fn when_a_private_account_changed_is_not_told() {
    let (mut a, mut b) = couple("private-when");
    let account = a.account("Corriente", "shared_full");
    sync(&a, &b);
    a.tick();
    a.ok(
        "account_update",
        json!({ "id": account, "input": { "name": "Corriente", "kind": "checking",
            "currency": "CLP", "scope": "personal", "visibility": "private" } }),
    );
    let made_private = a.int(&format!(
        "SELECT hlc FROM field_clock WHERE entity = 'account' AND entity_id = '{account}' \
         AND field = 'visibility'"
    ));
    b.tick();
    b.ok("account_archive", json!({ "id": account }));
    let sent = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let ask = |device: &str, hlc: i64| {
        let mut batch: Value = serde_json::from_slice(&sent).unwrap();
        batch["from"] = json!({});
        batch["to"] = json!({});
        let rows = batch["catalogue"].as_array_mut().unwrap();
        rows.retain(|r| r["id"] == account);
        for field in rows[0]["fields"].as_object_mut().unwrap().values_mut() {
            field.as_array_mut().unwrap().truncate(1);
        }
        let field = rows[0]["fields"]["visibility"].as_array_mut().unwrap();
        field.extend([json!(hlc), json!(device)]);
        let bytes = serde_json::to_vec(&batch).unwrap();
        a.engine.apply(&b.peer(), &bytes).map(|x| x.changed)
    };
    for device in [&a.device, &b.device] {
        let [before, after] = [-1, 1].map(|by| ask(device, made_private + by));
        assert_eq!(before, after, "{device}");
    }
}

/// The other Mac can't know of the link, which is never sent, so it did nothing wrong.
#[test]
fn a_card_with_a_section_that_the_other_mac_makes_another_account_is_not_its_fault() {
    let (a, b) = couple("section");
    let card = |name: &str, currency: &str| {
        json!({ "name": name, "kind": "credit_card", "currency": currency,
                "scope": "personal", "visibility": "shared_full" })
    };
    let section = a.ok(
        "account_create",
        json!({ "input": card("Tarjeta USD", "USD") }),
    );
    let mut input = card("Tarjeta", "CLP");
    input["linkedAccountId"] = section["id"].clone();
    let made = a.ok("account_create", json!({ "input": input }));
    sync(&a, &b);
    let mut input = card("Tarjeta", "CLP");
    input["kind"] = json!("checking");
    b.ok(
        "account_update",
        json!({ "id": made["id"], "input": input }),
    );
    assert_offer_refused(&b, &a, &SyncError::Storage);
}

/// "Por cobrar" is the app's own and never fully shared: one that comes from the other Mac would
/// take this Mac's friends' debts with it.
#[test]
fn an_account_only_the_app_makes_is_refused() {
    let (a, b) = couple("planted");
    let account = a.account("Corriente", "shared_full");
    sync(&a, &b);
    let planted = "0190d000-0000-7000-8000-0000000000aa";
    b.forge(
        "account",
        planted,
        &format!(
            "INSERT INTO account (id, name, kind, currency_code, scope, owner_member_id, \
             visibility, sort_order, hlc, hlc_device) VALUES ('{planted}', \
             'Por cobrar', 'other_asset', 'CLP', 'personal', '{}', 'shared_full', -1, 0, '')",
            a.me()
        ),
    );
    // An honest Mac never sends one, so the bytes say what the account is.
    let good = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let mut batch: Value = serde_json::from_slice(&good).unwrap();
    let mut rows = batch["catalogue"].as_array_mut().unwrap().iter_mut();
    let row = rows.find(|r| r["id"] == planted).unwrap();
    row["fields"]["system_role"][0] = json!("receivable");
    let bytes = serde_json::to_vec(&batch).unwrap();
    let twin = a.twin("planted");
    assert!(twin.engine.apply(&b.peer(), &good).unwrap().changed > 0);
    let answer = a.engine.apply(&b.peer(), &bytes).map(|x| x.changed);
    let entry = a.spend(&account, &food(), "9000", "cena");
    a.edit(&entry, json!({ "split": a.with_a_friend() }));
    let share = a.text("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    let friend = a.text("SELECT id FROM external_participant");
    a.ok(
        "reimbursement_create",
        json!({ "input": { "participantId": friend, "shareIds": [share], "toAccountId": account,
            "date": "2026-11-06", "description": "RESERVADO reembolso" } }),
    );
    if let Some(batch) = a.batch_for(&b, &b.hello_for(&a)) {
        let text = String::from_utf8(batch.bytes).unwrap();
        assert!(!text.contains("RESERVADO"), "the reimbursement was sent");
    }
    assert_eq!(answer, Err(SyncError::Malformed));
}

#[test]
fn a_stamp_of_this_mac_newer_than_its_own_record_is_an_identity_reset() {
    let (a, b) = couple("forged-stamp");
    let category = a.category("Mascotas");
    sync(&a, &b);
    b.rename_category(&category, "Animales");
    b.exec(&format!(
        "UPDATE field_clock SET device_id = '{}', hlc = hlc + 1 \
         WHERE entity_id = '{category}' AND field = 'kind'",
        a.device
    ));
    assert_offer_refused(&b, &a, &SyncError::IdentityReset);
}

#[test]
fn a_wrong_batch_is_refused_whole() {
    let (a, b) = couple("wrong");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "PALABRA");
    a.edit(&entry, json!({ "split": a.halves() }));
    a.rate("2026-11-05", "950,12");
    let good = a.batch_for(&b, &b.hello_for(&a)).unwrap().bytes;
    // An unknown column, one that is never sent, and a number where a text goes.
    for (from, to) in [
        ("\"rate_date\"", "\"rate_dato\""),
        ("\"institution\"", "\"usual_split_json\""),
        ("\"PALABRA\"", "7"),
    ] {
        assert_refused(&a, &b, &replaced(&good, from, to), &SyncError::Malformed);
    }
    // An entry that doesn't balance, and shares that don't add up.
    for sql in [
        "UPDATE posting SET amount_minor = amount_minor + 1 WHERE leg = 'category'",
        "UPDATE entry_share SET amount_minor = amount_minor + 1",
    ] {
        let twin = a.twin("wrong");
        twin.exec(sql);
        assert_offer_refused(&twin, &b, &SyncError::Malformed);
    }
    b.engine.apply(&a.peer(), &good).unwrap();
}

/// Ids are compared as they are written, so the same one in capitals would name another Mac.
#[test]
fn a_device_id_written_another_way_is_malformed() {
    let (a, b) = couple("device-capitals");
    a.category("Mascotas");
    let good = a.batch_for(&b, &b.hello_for(&a)).unwrap().bytes;
    let capitals = replaced(&good, &a.device, &a.device.to_uppercase());
    // What this Mac held stays as it was: a position it doesn't know would be a gap.
    let from = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["from"].clone();
    let mut batch: Value = serde_json::from_slice(&capitals).unwrap();
    assert_ne!(batch["from"], from(&good));
    batch["from"] = from(&good);
    let batch = serde_json::to_vec(&batch).unwrap();
    assert_refused(&a, &b, &batch, &SyncError::Malformed);
}

/// What came is right, and this Mac can't read one of its own entries to add up the balances.
#[test]
fn a_database_that_cannot_be_read_is_not_the_senders_fault() {
    let (a, b) = couple("unreadable");
    let account = b.account("Corriente", "shared_full");
    let old = b.spend(&account, &food(), "1000", "uno");
    sync(&a, &b);
    b.spend(&account, &food(), "2000", "dos");
    a.exec(&format!(
        "PRAGMA ignore_check_constraints = ON; \
         UPDATE journal_entry SET entry_date = CAST(X'FF' AS TEXT) WHERE id = '{old}'"
    ));
    assert_eq!(offer(&b, &a).map(|x| x.changed), Err(SyncError::Storage));
}

/// Whoever a stamp or a position names is kept and sent back in every hello.
#[test]
fn a_device_whose_id_is_not_a_uuid_is_malformed() {
    let (a, b) = couple("device-ids");
    a.category("Mascotas");
    let state = b.hello_for(&a);
    let good = a.batch_for(&b, &state).unwrap().bytes;
    for wrong in ["otro".to_owned(), "x".repeat(65_536)] {
        let renamed = |bytes: &[u8]| {
            let text = String::from_utf8(bytes.to_vec()).unwrap();
            assert!(text.contains(&a.device));
            text.replace(&a.device, &wrong).into_bytes()
        };
        assert_refused(&a, &b, &renamed(&good), &SyncError::Malformed);
        let before = a.everything();
        let answer = a.engine.next_batch(&b.peer(), &renamed(&state));
        assert_eq!(answer.map(|b| b.is_some()), Err(SyncError::Malformed));
        assert_eq!(a.everything(), before);
    }
    assert!(b.engine.apply(&a.peer(), &good).unwrap().changed > 0);
}

#[test]
fn bytes_that_cannot_be_read_are_malformed_and_never_a_panic() {
    let (a, b) = couple("bytes-fuzz");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    a.edit(&entry, json!({ "split": a.halves() }));
    let state = b.hello_for(&a);
    let batch = a.batch_for(&b, &state).unwrap().bytes;
    let before = b.everything();
    let unreadable = |bytes: &[u8]| {
        assert_eq!(
            b.engine.apply(&a.peer(), bytes).map(|a| a.changed),
            Err(SyncError::Malformed)
        );
        assert_eq!(
            a.engine.next_batch(&b.peer(), bytes).map(|b| b.is_some()),
            Err(SyncError::Malformed)
        );
    };
    for len in 0..batch.len().min(400) {
        unreadable(&batch[..len]);
    }
    for len in 0..state.len() {
        unreadable(&state[..len]);
    }
    proptest!(ProptestConfig::with_cases(200), |(bytes in prop::collection::vec(any::<u8>(), 0..300))| {
        unreadable(&bytes);
    });
    // A changed byte may still make sense; it must not panic, nor break an entry.
    proptest!(ProptestConfig::with_cases(200), |(at in any::<prop::sample::Index>(), byte in any::<u8>())| {
        let (mut wrong, mut wrong_state) = (batch.clone(), state.clone());
        let i = at.index(wrong_state.len());
        wrong_state[i] = byte;
        panicked();
        let _ = a.engine.next_batch(&b.peer(), &wrong_state);
        let i = at.index(wrong.len());
        wrong[i] = byte;
        let twin = b.twin("bytes-fuzz");
        let _ = twin.engine.apply(&a.peer(), &wrong);
        prop_assert!(!panicked());
        prop_assert_eq!(twin.broken(), Vec::<String>::new());
    });
    // Over the caps, by one byte, with bytes that are otherwise good.
    let padded = |bytes: &[u8], size: usize| {
        let mut out = bytes.to_vec();
        out.resize(size, b' ');
        out
    };
    let over = padded(&batch, MAX_BATCH_BYTES + 1);
    assert_refused(&a, &b, &over, &SyncError::Malformed);
    let over = padded(&state, MAX_HELLO_BYTES + 1);
    assert_eq!(
        a.engine.next_batch(&b.peer(), &over).err(),
        Some(SyncError::Malformed)
    );
    assert_eq!(b.everything(), before);
    b.engine.apply(&a.peer(), &batch).unwrap();
}

#[test]
fn only_a_paired_mac_is_answered() {
    let (a, b) = couple("paired");
    b.category("De Beto");
    a.category("De Ana");
    let state = b.hello_for(&a);
    let batch = b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes;
    let unpaired = "0190d000-0000-7000-8000-000000000008";
    a.exec(&format!(
        "INSERT INTO device (id, name, is_local) VALUES ('{unpaired}', 'a medio parear', 0)"
    ));
    let refused = |id: &str| {
        let peer = PeerId::from_device_id(id);
        let before = a.everything();
        assert_eq!(
            a.engine.hello(&peer).err(),
            Some(SyncError::UnknownPeer),
            "{id}"
        );
        assert_eq!(
            a.engine.next_batch(&peer, &state).err(),
            Some(SyncError::UnknownPeer),
            "{id}"
        );
        assert_eq!(
            a.engine.apply(&peer, &batch).err(),
            Some(SyncError::UnknownPeer),
            "{id}"
        );
        assert_eq!(a.everything(), before);
    };
    refused("0190d000-0000-7000-8000-000000000009");
    refused(unpaired);
    refused(&a.device);
    // The paired one is answered, until it is revoked between two calls.
    assert!(a.engine.hello(&b.peer()).is_ok());
    assert!(a.batch_for(&b, &state).is_some());
    a.exec(&format!(
        "UPDATE device SET revoked_at = '2026-11-02T00:00:00Z' WHERE id = '{}'",
        b.device
    ));
    refused(&b.device);
    a.exec("UPDATE device SET revoked_at = NULL");
    a.engine.apply(&b.peer(), &batch).unwrap();
}

/// Every event at `info` and above that `f` emits (as in `tests/household_commands.rs`). No other
/// call uses the name `thread`.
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
    let bytes = buf.0.lock().unwrap().clone();
    let text = String::from_utf8(bytes).unwrap();
    let mine: Vec<&str> = text.lines().filter(|l| l.contains(thread)).collect();
    mine.join("\n")
}

#[test]
fn no_name_description_or_amount_is_logged_or_in_an_error() {
    let mut errors = Vec::new();
    let log = info_log("sync-info-capture", || {
        // Its money changed on both.
        let (a, b) = couple("log-money");
        let account = a.account("RESERVADO cuenta", "shared_full");
        let entry = a.spend(&account, &food(), "7654321", "RESERVADO gasto");
        sync(&a, &b);
        for (mac, amount) in [(&a, "7654322"), (&b, "7654323")] {
            mac.edit(
                &entry,
                json!({ "amount": { "amount": amount, "currency": "CLP" } }),
            );
        }
        assert_eq!(offer(&a, &b).unwrap().conflicts, 1);
        // One name on both: the database refuses it.
        let (a, b) = couple("log-name");
        a.category("RESERVADO nombre");
        b.category("RESERVADO nombre");
        errors.push(offer(&b, &a).unwrap_err());
        // An entry that doesn't balance.
        let (a, b) = couple("log-balance");
        let account = b.account("RESERVADO cuenta", "shared_full");
        b.spend(&account, &food(), "7654321", "RESERVADO gasto");
        b.exec("UPDATE posting SET amount_minor = amount_minor + 1 WHERE leg = 'category'");
        errors.push(offer(&b, &a).unwrap_err());
    });
    assert_eq!(errors, [SyncError::Storage, SyncError::Malformed]);
    assert!(log.contains("has a conflict"), "{log}");
    assert!(log.contains("sync stopped by the database"), "{log}");
    for text in errors.iter().map(|e| format!("{e} {e:?}")).chain([log]) {
        for secret in ["RESERVADO", "765432"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

/// A refusal that comes again and again until somebody acts has to be findable in the log.
#[test]
fn a_refusal_leaves_a_line_in_the_log() {
    // Both gave one account its opening balance: refused, with no error of the database.
    let (a, b) = couple("log-refusal");
    let id = a.account("Corriente", "shared_full");
    sync(&a, &b);
    for (mac, amount) in [(&a, "2000"), (&b, "3000")] {
        let opening = json!({ "amount": { "amount": amount, "currency": "CLP" },
                              "date": "2026-11-01" });
        mac.ok(
            "account_update",
            json!({ "id": id, "input": {
                "name": "Corriente", "kind": "checking", "currency": "CLP", "scope": "personal",
                "visibility": "shared_full", "openingBalance": opening } }),
        );
    }
    let refused = info_log("sync-log-refused", || {
        assert_eq!(offer(&a, &b).err(), Some(SyncError::Storage));
    });
    let app = a.app.clone();
    let poisoned = std::thread::spawn(move || {
        let _held = app.lock().unwrap();
        panic!("on purpose");
    });
    assert!(poisoned.join().is_err());
    let poisoned = info_log("sync-log-poisoned", || {
        assert_eq!(a.engine.hello(&b.peer()).err(), Some(SyncError::Storage));
    });
    let is_silent = |log: String| log.is_empty();
    assert_eq!(
        [
            ("refused", is_silent(refused)),
            ("poisoned", is_silent(poisoned))
        ],
        [("refused", false), ("poisoned", false)]
    );
}

// ── Any order ──

#[test]
fn simulation_two_copies_end_identical() {
    simulation::run(2, 32);
}

#[test]
fn simulation_three_copies_end_identical() {
    simulation::run(3, 24);
}

#[test]
fn every_kind_of_edit_of_the_simulation_changes_something_that_is_sent() {
    simulation::every_kind_of_edit_counts();
}

/// The sweep above never moves a category; this one does, on one Mac at a time.
#[test]
fn a_moved_category_and_a_changed_member_arrive() {
    let (a, b) = couple("moved");
    let category = a.category("Mascotas");
    a.ok(
        "category_move",
        json!({ "input": { "id": category, "parentId": delivery(), "index": 0 } }),
    );
    let me = a.me();
    a.ok(
        "member_update",
        json!({ "input": { "id": me, "displayName": "Ana María" } }),
    );
    sync(&a, &b);
    assert_eq!(a.shared(), b.shared());
    let parent = format!("SELECT parent_id FROM category WHERE id = '{category}'");
    assert_eq!(b.text(&parent), delivery());
}
