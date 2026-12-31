//! Acceptance tests for M7 slice 14: what one Mac sends never shows how many private changes were
//! made (REQ-721), and a private change doesn't make the engine search everything again (X-761). One
//! test per criterion of the build plan, through the engine's contract and the app's commands, on
//! real database files. Names and amounts are synthetic.
//!
//! Every batch is read to check that its stamps are in their sent form (ADR-0027): the time rounded
//! down to 64 ms, and the same 16 bits for all the rows of one entry.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use mr_krabs_core::conflicts::{ConflictAnswer, EntryConflict};
use mrk_store::{Store, Visibility};
use mrk_sync::{SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "sync_exchange/mac.rs"]
mod mac;

use mac::{Mac, T0, couple, delivery, food, link_partner, pair};

/// The step a time is rounded down to when it leaves, in milliseconds.
const STEP: u64 = 64;
const HOUR: u64 = 60 * 60 * 1000;
/// `FORMAT` of the wire on dev just before this change. Set again when the base is merged.
const FORMAT_BEFORE: u64 = 2;

// ── Helpers ──

/// Two Macs in sync, each knowing whose the other is, as pairing leaves them.
fn home(test: &str) -> (Mac, Mac) {
    let (a, b) = couple(test);
    for (mac, other) in [(&a, &b), (&b, &a)] {
        set_member(mac, &other.device, &format!("'{}'", other.me()));
    }
    (a, b)
}
fn set_member(mac: &Mac, device: &str, member: &str) {
    mac.exec(&format!(
        "UPDATE device SET member_id = {member} WHERE id = '{device}'"
    ));
}

/// A name nothing else has.
fn named(what: &str) -> String {
    static NAMES: AtomicU32 = AtomicU32::new(0);
    format!("{what} {}", NAMES.fetch_add(1, Ordering::SeqCst))
}

fn millis(stamp: &Value) -> u64 {
    stamp.as_u64().unwrap() >> 16
}
/// The rows of a batch, each with the id of the entry, or the row by itself, that it is of.
fn rows_of(batch: &Value) -> Vec<(String, Value)> {
    let id = |row: &Value| row["id"].as_str().unwrap().to_owned();
    let catalogue = batch["catalogue"].as_array().unwrap().iter();
    let mut all: Vec<(String, Value)> = catalogue.map(|r| (id(r), r.clone())).collect();
    for group in batch["groups"].as_array().unwrap() {
        let rows = group["rows"].as_array().unwrap();
        all.extend(rows.iter().map(|r| (id(&rows[0]), r.clone())));
    }
    all
}
/// Each stamp in the rows of a batch: whose row, when, and on which device.
fn stamps_of(batch: &Value) -> Vec<(String, u64, String)> {
    let mut all = Vec::new();
    for (root, row) in rows_of(batch) {
        for field in row["fields"].as_object().unwrap().values() {
            if let (Some(hlc), Some(device)) = (field[1].as_u64(), field[2].as_str()) {
                all.push((root.clone(), hlc, device.to_owned()));
            }
        }
    }
    all
}
/// No counter leaves: each time is a whole step, and the rest is the same for all of an entry.
fn assert_sent_form(bytes: &[u8]) {
    let batch: Value = serde_json::from_slice(bytes).unwrap();
    let mut bits = std::collections::BTreeMap::new();
    for (root, hlc, _) in stamps_of(&batch) {
        assert_eq!((hlc >> 16) % STEP, 0, "a time that isn't rounded: {hlc}");
        let first = *bits.entry(root.clone()).or_insert(hlc & 0xffff);
        assert_eq!(hlc & 0xffff, first, "{root} shows a counter");
    }
    // A conflict keeps stamps as values.
    for (_, row) in rows_of(&batch) {
        let fields = row["fields"].as_object().unwrap().iter();
        for (name, field) in fields.filter(|(name, _)| name.ends_with("_hlc")) {
            let at = field[0].as_u64().unwrap_or_default() >> 16;
            assert_eq!(at % STEP, 0, "{name} isn't rounded");
        }
    }
    let seen = batch["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["seen"]);
    for position in seen.chain([&batch["from"], &batch["to"], &batch["held"]]) {
        for hlc in position.as_object().unwrap().values() {
            assert_eq!(millis(hlc) % STEP, 0, "a position that isn't rounded");
        }
    }
}

/// The bytes of the first batch, checked, and how many rows are left after it.
fn next(from: &Mac, to: &Mac, state: &[u8]) -> Option<(Vec<u8>, u64)> {
    let batch = from.batch_for(to, state)?;
    assert_sent_form(&batch.bytes);
    Some((batch.bytes, batch.remaining))
}
/// Everything `from` has for `to`, from its hello on: the batches, what was left after each, and the
/// receipts.
fn push(from: &Mac, to: &Mac) -> Vec<(Vec<u8>, u64, Vec<u8>)> {
    let mut state = to.hello_for(from);
    let mut all = Vec::new();
    while let Some((bytes, left)) = next(from, to, &state) {
        let receipt = to.engine.apply(&from.peer(), &bytes).unwrap().receipt;
        assert_ne!(receipt, state, "a new batch must move the receipt");
        assert_eq!(to.broken(), Vec::<String>::new());
        state.clone_from(&receipt);
        all.push((bytes, left, receipt));
        assert!(all.len() < 5_000, "the exchange doesn't end");
    }
    all
}
fn exchange(a: &Mac, b: &Mac) {
    for _ in 0..6 {
        if push(a, b).len() + push(b, a).len() == 0 {
            return;
        }
    }
    panic!("the exchange doesn't settle");
}

fn get(mac: &Mac, entry: &str) -> Value {
    mac.ok("tx_get", json!({ "id": entry }))
}
fn amount(minor: &str) -> Value {
    json!({ "amount": { "amount": minor, "currency": "CLP" } })
}
fn words(mac: &Mac, entry: &str) -> Value {
    get(mac, entry)["description"].clone()
}
fn change_account(mac: &Mac, account: &str, changes: Value) {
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
    mac.ok("account_update", json!({ "id": account, "input": input }));
}
/// The stamp this Mac keeps of a field.
fn stored(mac: &Mac, id: &str, field: &str) -> i64 {
    mac.int(&format!(
        "SELECT hlc FROM field_clock WHERE entity_id = '{id}' AND field = '{field}'"
    ))
}
fn leg(mac: &Mac, entry: &str, which: &str) -> String {
    mac.text(&format!(
        "SELECT id FROM posting WHERE entry_id = '{entry}' AND leg = '{which}' AND deleted = 0"
    ))
}

/// Changes the note of a private entry this many times, in one transaction.
fn private_changes(mac: &Mac, entry: &str, times: u32) {
    let mut raw = mac.raw();
    raw.ensure_local_device().unwrap();
    raw.set_now_ms(Some(mac.now()));
    let tx = raw.connection().unchecked_transaction().unwrap();
    for n in 0..times {
        let sql = format!("UPDATE journal_entry SET memo = 'RESERVADO {n}' WHERE id = '{entry}'");
        raw.track(&tx, "journal_entry", entry, Visibility::Private, |tx| {
            tx.execute_batch(&sql)?;
            Ok(())
        })
        .unwrap();
    }
    tx.commit().unwrap();
}

/// A home where the first Mac has an account both see and private things, all in sync.
struct Home {
    a: Mac,
    b: Mac,
    open: String,
    /// Expenses on `open`.
    shared: Vec<String>,
    /// Two private accounts, and an entry of the first that the partner never hears of.
    secret: [String; 2],
    private: String,
    /// Shared between the two people, and paid from the first private account.
    common: String,
}

impl Home {
    fn new(test: &str) -> Self {
        let (a, b) = home(test);
        let open = a.account("Corriente", "shared_full");
        let secret = ["RESERVADA uno", "RESERVADA dos"].map(|name| a.account(name, "private"));
        let shared = ["pan", "leche", "queso"].map(|what| a.spend(&open, &food(), "1000", what));
        let private = a.spend(&secret[0], &food(), "7000", "RESERVADO");
        let common = a.spend(&secret[0], &food(), "9000", "feria");
        a.edit(&common, json!({ "split": a.halves() }));
        exchange(&a, &b);
        let shared = shared.to_vec();
        Self {
            a,
            b,
            open,
            shared,
            secret,
            private,
            common,
        }
    }

    /// The partner's clock is almost a day ahead, and this Mac heard from it: from here on each of
    /// its changes only counts on.
    fn held_ahead(test: &str) -> Self {
        let mut home = Self::new(test);
        home.b.set_now(home.a.now() + 23 * HOUR);
        home.b.category("Con el reloj adelantado");
        exchange(&home.a, &home.b);
        home
    }

    /// Every kind of change that the partner is never told of. Each is made `n` times, on this copy.
    fn kinds(&self) -> Vec<(&'static str, Box<dyn Fn(&Mac, u32) + '_>)> {
        vec![
            (
                "an account and its entries",
                Box::new(|a, n| {
                    for _ in 0..n {
                        let made = a.account(&named("RESERVADA nueva"), "private");
                        a.spend(&made, &food(), "100", "RESERVADO");
                    }
                }),
            ),
            (
                "an account shared as a summary",
                Box::new(|a, n| {
                    for _ in 0..n {
                        let made = a.account(&named("RESERVADA resumen"), "shared_summary");
                        a.spend(&made, &food(), "100", "RESERVADO");
                    }
                }),
            ),
            (
                "a personal budget",
                Box::new(|a, n| {
                    for i in 0..n {
                        a.budget("2026-11", &food(), "personal", &format!("{}", 1_000 + i));
                    }
                }),
            ),
            (
                "a rule of this Mac",
                Box::new(|a, n| {
                    for _ in 0..n {
                        let rule = json!({ "name": named("RESERVADA"), "isEnabled": true,
                        "scope": "device",
                        "conditions": [{ "type": "description", "op": "contains",
                                         "text": named("RESERVADO") }],
                        "actions": [{ "type": "category", "categoryId": food() }] });
                        a.ok("rule_save", json!({ "input": rule }));
                    }
                }),
            ),
            (
                "a recurring item",
                Box::new(|a, n| {
                    for _ in 0..n {
                        let item = json!({ "name": named("RESERVADO"), "kind": "bill",
                        "template": { "type": "expense", "accountId": self.secret[0],
                                      "categoryId": food() },
                        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
                        "startDate": "2026-12-05",
                        "amount": { "mode": "exact",
                                    "expected": { "amount": "36200", "currency": "CLP" } } });
                        a.ok("recurring_upsert", json!({ "input": item }));
                    }
                }),
            ),
            (
                "a hidden part that moves",
                Box::new(|a, n| {
                    for i in 0..n {
                        // From the first private account to the second, and back.
                        let to = &self.secret[usize::from(i % 2 == 0)];
                        a.edit(&self.common, json!({ "accountId": to }));
                    }
                }),
            ),
            (
                "a hidden part's status",
                Box::new(|a, n| {
                    let part = leg(a, &self.common, "account");
                    for i in 0..n {
                        let status = ["pending", "cleared"][(i % 2) as usize];
                        let sql =
                            format!("UPDATE posting SET status = '{status}' WHERE id = '{part}'");
                        a.forge("posting", &part, &sql);
                    }
                }),
            ),
        ]
    }

    fn all_kinds(&self, a: &Mac, n: u32) {
        for (_, make) in self.kinds() {
            make(a, n);
        }
    }
}

// ── The count (REQ-721) ──

/// The partner asks for a stamp twice: with an edit it waits for, and with a claim on an account of
/// this Mac's member, which is stamped again and given back.
#[test]
fn asked_twice_the_answer_is_the_same_bytes_whatever_was_changed_in_private() {
    let home = Home::held_ahead("tracer");
    let (a, b) = (&home.a, &home.b);
    let state = b.hello_for(a);
    let sql = format!(
        "UPDATE account SET kind = 'savings' WHERE id = '{}'",
        home.open
    );
    b.forge("account", &home.open, &sql);
    let claim = b.batch_for(a, &a.hello_for(b)).unwrap().bytes;
    let ask = |times: u32| {
        let to = a.twin(&format!("tracer-{times}"));
        to.edit(&home.shared[0], json!({ "description": "primera" }));
        let first = next(&to, b, &state).unwrap();
        private_changes(&to, &home.private, times);
        to.engine.apply(&b.peer(), &claim).unwrap();
        let second = next(&to, b, &state).unwrap();
        private_changes(&to, &home.private, times);
        to.edit(&home.shared[1], json!({ "description": "tercera" }));
        [first, second, next(&to, b, &state).unwrap()]
    };
    let quiet = ask(0);
    for times in [1, 40, 70_000] {
        assert!(ask(times) == quiet, "{times} private changes show");
    }
}

#[test]
fn no_kind_of_private_change_shows_in_what_is_sent_next() {
    let home = Home::held_ahead("kinds");
    let (a, b) = (&home.a, &home.b);
    let state = b.hello_for(a);
    let ask = |make: &dyn Fn(&Mac, u32), times: u32| {
        let to = a.twin("kinds-one");
        make(&to, times);
        to.edit(&home.shared[0], json!({ "description": "a la vista" }));
        next(&to, b, &state).unwrap()
    };
    for (kind, make) in home.kinds() {
        let quiet = ask(&make, 0);
        for times in [1, 4] {
            assert!(ask(&make, times) == quiet, "{kind}, {times} times");
        }
    }
}

/// The number the person sees on the other Mac (N-736).
#[test]
fn what_is_left_to_send_counts_nothing_private() {
    let home = Home::held_ahead("remaining");
    let ask = |times: u32| {
        let a = home
            .a
            .twin(&format!("remaining-a{times}"))
            .with_batch_rows(1);
        let b = home.b.twin(&format!("remaining-b{times}"));
        for (n, entry) in home.shared.iter().chain([&home.common]).enumerate() {
            a.edit(entry, json!({ "description": format!("cambio {n}") }));
            home.all_kinds(&a, times);
        }
        push(&a, &b)
    };
    let quiet = ask(0);
    let left: Vec<u64> = quiet.iter().map(|(_, left, _)| *left).collect();
    assert!(left.len() > 2 && left[0] > 0, "cut small: {left:?}");
    for times in [1, 2] {
        assert!(ask(times) == quiet, "{times} of each kind");
    }
}

/// What the network goes by to send nothing at all (N-736, X-840).
#[test]
fn a_private_change_leaves_nothing_to_send() {
    let home = Home::held_ahead("none");
    let (a, b) = (&home.a, &home.b);
    // An entry with a hidden part is the last thing sent.
    a.edit(&home.common, json!({ "description": "feria del sábado" }));
    let receipt = push(a, b).pop().unwrap().2;
    for (kind, make) in home.kinds() {
        make(a, 3);
        assert!(a.batch_for(b, &receipt).is_none(), "{kind}");
        assert!(a.batch_for(b, &b.hello_for(a)).is_none(), "{kind}");
    }
    // It isn't that nothing goes any more: what both see does, in its sent form.
    a.edit(&home.shared[0], json!({ "description": "a la vista" }));
    assert!(next(a, b, &receipt).is_some());
}

#[test]
fn a_hello_and_a_receipt_name_no_change_of_the_mac_that_writes_them() {
    let home = Home::held_ahead("hello");
    let (a, b) = (&home.a, &home.b);
    home.all_kinds(a, 2);
    a.edit(&home.shared[0], json!({ "description": "a la vista" }));
    let names = |bytes: &[u8], mac: &Mac| {
        let state: Value = serde_json::from_slice(bytes).unwrap();
        state["position"]
            .as_object()
            .unwrap()
            .contains_key(&mac.device)
    };
    assert!(!names(&a.hello_for(b), a));
    let sent = push(a, b);
    let (batch, _, receipt) = &sent[0];
    assert!(!names(receipt, b));
    // The batch does say how far it reaches, and the receipt repeats it: rounded, as all that leaves.
    let batch: Value = serde_json::from_slice(batch).unwrap();
    let receipt: Value = serde_json::from_slice(receipt).unwrap();
    assert_eq!(receipt["position"][&a.device], batch["to"][&a.device]);
}

/// Everything here happens in one moment of both clocks, and then with this Mac's held ahead.
#[test]
fn an_edit_in_the_moment_of_an_exchange_reaches_the_other_mac() {
    for is_ahead in [false, true] {
        let test = format!("moment-{is_ahead}");
        let home = if is_ahead {
            Home::held_ahead(&test)
        } else {
            Home::new(&test)
        };
        let (a, b, entry) = (&home.a, &home.b, &home.shared[0]);
        for n in 0..3 {
            // Right after sending, and right after receiving.
            a.edit(entry, json!({ "description": format!("de A {n}") }));
            exchange(a, b);
            assert_eq!(words(b, entry), format!("de A {n}"));
            b.edit(entry, json!({ "description": format!("de B {n}") }));
            exchange(a, b);
            assert_eq!(words(a, entry), format!("de B {n}"));
        }
    }
}

/// With this Mac's own clock: a command that takes longer than a step would show how long.
#[test]
fn merging_categories_says_one_time_whatever_private_entries_move() {
    let times_of = |private: u32| {
        let test = format!("merge-{private}");
        let (a, b) = (Mac::new(&test, 1), Mac::new(&test, 2));
        for mac in [&a, &b] {
            mac.app.lock().unwrap().set_now_ms(None);
        }
        let home = json!({ "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" });
        a.ok("household_create", json!({ "input": home }));
        let partner = json!({ "displayName": "Beto", "color": "member_b" });
        a.ok("member_add", json!({ "input": partner }));
        pair(&a, &b);
        push(&a, &b);
        link_partner(&a, &b);
        let (open, secret) = (
            a.account("Corriente", "shared_full"),
            a.account("RESERVADA", "private"),
        );
        let old = a.category("Mascotas");
        a.spend(&open, &old, "1000", "a la vista");
        a.budget("2026-11", &old, "household", "5000");
        for _ in 0..private {
            a.spend(&secret, &old, "10", "RESERVADO");
        }
        exchange(&a, &b);
        // Past the step of what was just sent.
        std::thread::sleep(std::time::Duration::from_millis(2 * STEP));
        let start = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let merge = json!({ "id": old, "mergeIntoId": food() });
        a.ok("category_delete", json!({ "input": merge }));
        let (bytes, _) = next(&a, &b, &b.hello_for(&a)).unwrap();
        let batch: Value = serde_json::from_slice(&bytes).unwrap();
        let own = stamps_of(&batch)
            .into_iter()
            .filter(|(_, _, d)| *d == a.device);
        let all: BTreeSet<(String, u64)> = own
            .map(|(root, hlc, _)| (root, hlc >> 16))
            .filter(|(_, at)| at + STEP > start)
            .collect();
        let roots: BTreeSet<&String> = all.iter().map(|(root, _)| root).collect();
        let times: BTreeSet<u64> = all.iter().map(|(_, at)| *at).collect();
        (roots.len(), times.len())
    };
    // The category, the budget and the expense.
    assert_eq!(times_of(0), (3, 1));
    assert_eq!(times_of(1_500), (3, 1));
}

// ── Nothing is lost ──

/// Of so many entries two have the same 16 bits, all but surely.
#[test]
fn two_entries_with_one_sent_form_both_arrive_when_the_batch_is_cut_between_them() {
    let home = Home::new("same-form");
    let Home { a, b, open, .. } = home;
    let made: Vec<String> = (0..1_500)
        .map(|n| a.spend(&open, &food(), "10", &format!("gasto {n}")))
        .collect();
    let mut bits = std::collections::BTreeMap::new();
    let mut twins = None;
    for (bytes, _, _) in push(&a, &b) {
        let batch: Value = serde_json::from_slice(&bytes).unwrap();
        for (root, hlc, _) in stamps_of(&batch) {
            let first = bits.entry(hlc & 0xffff).or_insert_with(|| root.clone());
            if made.contains(&root) && made.contains(first) && *first != root {
                twins = Some([first.clone(), root]);
            }
        }
    }
    let twins = twins.expect("two entries with the same bits");
    let a = a.with_batch_rows(1);
    for entry in &twins {
        a.edit(entry, json!({ "description": "en el mismo momento" }));
    }
    push(&a, &b);
    for entry in &twins {
        assert_eq!(words(&b, entry), "en el mismo momento");
    }
    assert!(a.batch_for(&b, &b.hello_for(&a)).is_none());
}

/// The device decides, not which edit was the later one within the step.
#[test]
fn one_field_edited_on_both_macs_within_a_step_ends_the_same_on_both() {
    let step = T0 + 1_000_000;
    assert_eq!(step % STEP, 0);
    for a_first in [true, false] {
        for (at_a, at_b) in [(5, 40), (40, 5), (20, 20)] {
            let test = format!("step-{a_first}-{at_a}");
            let Home {
                mut a,
                mut b,
                shared,
                private,
                ..
            } = Home::new(&test);
            a.set_now(step + at_a);
            b.set_now(step + at_b);
            // Its own number is far higher than any that the other Mac will send.
            private_changes(&a, &private, 50);
            a.edit(&shared[0], json!({ "description": "de A" }));
            b.edit(&shared[0], json!({ "description": "de B" }));
            if a_first {
                push(&a, &b);
            }
            exchange(&b, &a);
            let author = format!(
                "SELECT device_id FROM field_clock \
                 WHERE entity_id = '{}' AND field = 'description'",
                shared[0]
            );
            for mac in [&a, &b] {
                assert_eq!(words(mac, &shared[0]), "de B", "{test}");
                assert_eq!(mac.text(&author), b.device, "{test}");
            }
        }
    }
}

/// In a batch that brings another field, in that same batch later, and with a version of the money
/// that another Mac made on top of this one's and that is taken back whole.
#[test]
fn this_macs_own_changes_come_back_and_keep_the_stamps_they_had() {
    let Home {
        a,
        b,
        shared,
        private,
        ..
    } = Home::held_ahead("own-back");
    let entry = &shared[0];
    let own_log = format!(
        "SELECT hlc, entity, entity_id, op FROM change_log WHERE device_id = '{}' ORDER BY seq",
        a.device
    );
    private_changes(&a, &private, 30);
    a.edit(entry, json!({ "description": "mía" }));
    push(&a, &b);
    b.edit(entry, json!({ "memo": "de Beto" }));
    let (mine, log) = (stored(&a, entry, "description"), a.lines(&own_log));
    let back = next(&b, &a, &a.hello_for(&b)).unwrap().0;
    let carried: Value = serde_json::from_slice(&back).unwrap();
    assert!(stamps_of(&carried).iter().any(|(_, _, d)| *d == a.device));
    a.engine.apply(&b.peer(), &back).unwrap();
    assert_eq!(get(&a, entry)["memo"], "de Beto");
    assert_eq!(
        (stored(&a, entry, "description"), a.lines(&own_log)),
        (mine, log)
    );
    a.edit(entry, json!({ "description": "la de después" }));
    a.engine.apply(&b.peer(), &back).unwrap();
    assert_eq!(words(&a, entry), "la de después");

    let (mut a, mut b) = couple("own-whole");
    let mut c = Mac::new("own-whole", 3);
    pair(&a, &c);
    pair(&b, &c);
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    push(&a, &b);
    push(&a, &c);
    a.tick();
    b.set_now(a.now());
    a.edit(&entry, amount("2000"));
    let part = leg(&a, &entry, "account");
    let mine = stored(&a, &part, "amount_minor");
    push(&a, &c);
    b.tick();
    b.edit(&entry, amount("3000"));
    push(&b, &a);
    assert_eq!(get(&a, &entry)["amount"]["minor"], "3000");
    c.set_now(b.now() + 60_000);
    c.edit(&entry, json!({ "split": c.halves() }));
    push(&c, &a);
    assert_eq!(get(&a, &entry)["amount"]["minor"], "2000");
    assert_eq!(stored(&a, &part, "amount_minor"), mine);
}

// ── Conflicts ──

fn open_conflicts(mac: &Mac) -> Vec<EntryConflict> {
    mac.app.lock().unwrap().open_conflicts().unwrap()
}
fn answer(mac: &Mac, answer: ConflictAnswer) {
    let mut all = open_conflicts(mac);
    assert_eq!(all.len(), 1, "{all:?}");
    let id = all.remove(0).id;
    mac.app
        .lock()
        .unwrap()
        .answer_conflict(&id, answer)
        .unwrap();
}
/// What each version that lost had spent.
fn lost(mac: &Mac) -> Vec<i64> {
    let all = open_conflicts(mac).into_iter();
    all.map(|c| {
        let parts = c.lost.parts.iter().filter(|p| p.leg == "account");
        -parts.map(|p| p.amount_minor).min().unwrap()
    })
    .collect()
}

/// The answer and the edit are made in one moment. The partner knows of neither and changes the
/// money too: the edit is a version of its own, and has to be kept.
#[test]
fn an_edit_right_after_an_answer_is_not_taken_for_it() {
    for (n, way) in [ConflictAnswer::Keep, ConflictAnswer::UseOther]
        .into_iter()
        .enumerate()
    {
        let Home {
            a, mut b, shared, ..
        } = Home::new(&format!("answered-{n}"));
        let entry = &shared[0];
        a.edit(entry, amount("2000"));
        b.tick();
        b.edit(entry, amount("3000"));
        exchange(&a, &b);
        assert_eq!((lost(&a), lost(&b)), (vec![2000], vec![2000]));
        b.set_now(a.now() + 23 * HOUR);
        b.category("Con el reloj adelantado");
        exchange(&a, &b);

        answer(&a, way);
        a.edit(entry, amount("5000"));
        b.tick();
        b.edit(entry, amount("7000"));
        exchange(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(get(mac, entry)["amount"]["minor"], "7000");
            assert!(
                lost(mac).contains(&5000),
                "the edit was lost without a word"
            );
        }
    }
}

/// A part that a friend had was gone before the deletion, and stays gone.
#[test]
fn a_deletion_that_is_kept_can_still_be_undone_on_either_mac() {
    for is_on_first in [true, false] {
        let Home {
            a, mut b, shared, ..
        } = Home::held_ahead(&format!("kept-{is_on_first}"));
        let entry = &shared[0];
        a.edit(entry, json!({ "split": a.with_a_friend() }));
        a.edit(entry, json!({ "split": null }));
        exchange(&a, &b);
        a.delete(entry);
        b.tick();
        b.edit(entry, amount("2000"));
        exchange(&a, &b);
        answer(&a, ConflictAnswer::Keep);
        exchange(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(get(mac, entry)["deleted"], true);
            assert_eq!(open_conflicts(mac), []);
        }
        let mac = if is_on_first { &a } else { &b };
        mac.ok("tx_restore", json!({ "id": entry }));
        exchange(&a, &b);
        let live =
            format!("SELECT count(*) FROM posting WHERE entry_id = '{entry}' AND deleted = 0");
        for mac in [&a, &b] {
            let tx = get(mac, entry);
            assert_eq!(
                (&tx["deleted"], &tx["split"]),
                (&json!(false), &Value::Null)
            );
            assert_eq!(tx["amount"]["minor"], "1000");
            assert_eq!(mac.int(&live), 2);
        }
    }
}

// ── What was there before, copies and restores ──

/// The stamps stored are those the app has always given, counter and all.
#[test]
fn the_counters_already_stored_never_leave() {
    let Home { a, b, .. } = Home::new("stored");
    let counted = "SELECT count(*) FROM field_clock WHERE hlc & 65535 > 0";
    assert!(a.int(counted) > 0, "the case at hand");
    let joining = Mac::new("stored", 3);
    pair(&a, &joining);
    // `push` checks every stamp.
    assert!(!push(&a, &joining).is_empty());
    exchange(&a, &b);

    // The same database under another device's name, which is of the same person.
    let mut copy = a.twin("stored-copy");
    copy.device = "0190d000-0000-7000-8000-000000000004".to_owned();
    let device = copy.device.clone();
    let copy = copy.reopened(|live| {
        let sql = format!("UPDATE device SET id = '{device}' WHERE is_local = 1");
        let store = Store::open(live).unwrap();
        store.connection().execute_batch(&sql).unwrap();
    });
    pair(&a, &copy);
    let me = format!("'{}'", a.me());
    set_member(&a, &copy.device, &me);
    set_member(&copy, &a.device, &me);
    for (from, to) in [(&a, &copy), (&copy, &a)] {
        let mut state = to.hello_for(from);
        while let Some((bytes, _)) = next(from, to, &state) {
            let applied = to.engine.apply(&from.peer(), &bytes).unwrap();
            assert_eq!(applied.changed, 0, "one change has two stamps");
            state = applied.receipt;
        }
    }
}

/// What was sent never arrived, so nothing tells this Mac that it lost changes.
#[test]
fn after_a_restore_no_sent_stamp_is_given_again() {
    for is_closed in [false, true] {
        let Home {
            mut a, b, shared, ..
        } = Home::held_ahead(&format!("restored-{is_closed}"));
        let entry = &shared[0];
        let of_words = |a: &Mac| {
            let (bytes, _) = next(a, &b, &b.hello_for(a)).unwrap();
            let batch: Value = serde_json::from_slice(&bytes).unwrap();
            let rows = rows_of(&batch).into_iter();
            let row = rows.map(|(_, r)| r).find(|r| r["id"] == *entry).unwrap();
            row["fields"]["description"][1].as_u64().unwrap()
        };
        let file = a.backup();
        a.edit(entry, json!({ "description": "se pierde" }));
        let first = of_words(&a);
        a.edit(entry, json!({ "description": "también se pierde" }));
        let second = of_words(&a);
        assert!(second > first, "one stamp for two values that were sent");
        a.restore(&file);
        a.pair_again(&b);
        if is_closed {
            a = a.reopened(|_| {});
        }
        a.edit(entry, json!({ "description": "otra cosa" }));
        assert!(of_words(&a) > second);
        exchange(&a, &b);
        assert_eq!(words(&b, entry), "otra cosa");
    }
}

// ── How far the engine has looked (X-761) ──

/// The first search reads all the private entries. The next one, after one more, only that one.
#[test]
fn after_a_search_that_found_nothing_only_what_is_new_is_read() {
    let Home {
        a,
        b,
        secret,
        private,
        ..
    } = Home::new("looked");
    for n in 0..3_000 {
        a.spend(&secret[0], &food(), "10", &format!("RESERVADO {n}"));
    }
    let state = b.hello_for(&a);
    let took = |what: &str| {
        let start = Instant::now();
        assert!(a.batch_for(&b, &state).is_none(), "{what}");
        start.elapsed()
    };
    let first = took("all of it");
    private_changes(&a, &private, 1);
    let next_one = (0..3).map(|_| took("one more")).min().unwrap();
    assert!(next_one * 10 < first, "{next_one:?} against {first:?}");
    // It still finds what both see, and the same as an engine that remembers nothing.
    a.edit(&private, json!({ "split": a.halves() }));
    let found = next(&a, &b, &state);
    assert!(found.is_some());
    assert!(found == next(&a.twin("looked-anew"), &b, &state));
}

/// Something old becomes visible, the peer changes, or this Mac's data does.
#[test]
fn what_the_engine_remembers_never_changes_its_answer() {
    type Event = fn(&mut Home);
    let events: [(&str, Event); 7] = [
        ("an account opened", |h| {
            change_account(&h.a, &h.secret[0], json!({ "visibility": "shared_full" }));
        }),
        ("an account handed over", |h| {
            let to = h.b.me();
            change_account(&h.a, &h.secret[0], json!({ "ownerMemberId": to }));
        }),
        ("a member's share", |h| {
            h.a.edit(&h.private, json!({ "split": h.a.halves() }));
        }),
        ("a friend's share", |h| {
            h.a.edit(&h.private, json!({ "split": h.a.with_a_friend() }));
        }),
        ("a member linked to the device", |h| {
            set_member(&h.a, &h.b.device, &format!("'{}'", h.b.me()));
        }),
        ("a peer that lost its data", |_| {}),
        ("a restore", |h| {
            let file = h.a.dir.join("respaldos");
            let file = std::fs::read_dir(file)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            h.a.restore(&file);
            h.a.pair_again(&h.b);
        }),
    ];
    for (n, (what, event)) in events.into_iter().enumerate() {
        let mut home = Home::new(&format!("event-{n}"));
        if what == "a restore" {
            // Made while there was something to send, which the search below no longer finds.
            home.a.edit(
                &home.shared[1],
                json!({ "description": "antes del respaldo" }),
            );
            home.a.backup();
        }
        if what == "a member linked to the device" {
            set_member(&home.a, &home.b.device, "NULL");
            let theirs = json!({ "name": "De Beto", "kind": "checking", "currency": "CLP",
                "scope": "personal", "ownerMemberId": home.b.me(), "visibility": "private" });
            home.a.ok("account_create", json!({ "input": theirs }));
        }
        exchange(&home.a, &home.b);
        let mut state = home.b.hello_for(&home.a);
        assert!(
            home.a.batch_for(&home.b, &state).is_none(),
            "{what}: it looks"
        );
        if what == "a restore" {
            // The partner's Mac is one that never got what the backup still has to send.
            let mut less: Value = serde_json::from_slice(&state).unwrap();
            less["position"] = json!({});
            state = serde_json::to_vec(&less).unwrap();
        }
        event(&mut home);
        if what == "a peer that lost its data" {
            let mut less: Value = serde_json::from_slice(&state).unwrap();
            less["position"] = json!({});
            state = serde_json::to_vec(&less).unwrap();
        }
        let anew = home.a.twin(&format!("event-{n}-anew"));
        let answer = next(&home.a, &home.b, &state);
        assert!(answer.is_some(), "{what}: something to send");
        assert!(answer == next(&anew, &home.b, &state), "{what}");
    }

    // The Mac in the middle has a later change of the third one, and lacks an earlier one.
    let Home { a, b, .. } = Home::new("event-third");
    let c = Mac::new("event-third", 3);
    pair(&a, &c);
    pair(&b, &c);
    push(&a, &c);
    link_partner(&a, &c);
    let account = c.account("De Beto", "shared_full");
    push(&c, &b);
    push(&b, &a);
    let c = c.with_batch_rows(1);
    for what in ["uno", "dos"] {
        c.spend(&account, &food(), "1000", what);
    }
    c.rename_category(&food(), "Almacén");
    let (cut, left) = next(&c, &b, &b.hello_for(&c)).unwrap();
    assert!(left > 0);
    b.engine.apply(&c.peer(), &cut).unwrap();
    push(&b, &a);
    assert!(b.batch_for(&a, &a.hello_for(&b)).is_none(), "it looks");
    push(&c, &b);
    let state = a.hello_for(&b);
    let anew = next(&b.twin("event-third-anew"), &a, &state);
    assert!(anew.is_some());
    assert!(
        next(&b, &a, &state) == anew,
        "a change that can be claimed now"
    );
}

// ── Any order ──

/// Something that changes what both see, made without new ids so that two runs can be compared.
#[derive(Clone, Debug)]
enum Step {
    Edit {
        on_a: bool,
        entry: usize,
        what: u8,
        to: u8,
    },
    Wait {
        on_a: bool,
        ms: i64,
    },
    /// One direction, cut after this many batches.
    Send {
        from_a: bool,
        batches: usize,
    },
}

fn steps(may_go_back: bool) -> impl Strategy<Value = Vec<Step>> {
    let least = if may_go_back { -5_000 } else { 0 };
    let step = prop_oneof![
        5 => (any::<bool>(), 0..4_usize, 0..7_u8, 1..200_u8)
            .prop_map(|(on_a, entry, what, to)| Step::Edit { on_a, entry, what, to }),
        2 => (any::<bool>(), least..5_000_i64).prop_map(|(on_a, ms)| Step::Wait { on_a, ms }),
        1 => any::<bool>().prop_map(|on_a| Step::Wait { on_a, ms: 6 * HOUR as i64 }),
        3 => (any::<bool>(), 1..4_usize)
            .prop_map(|(from_a, batches)| Step::Send { from_a, batches }),
    ];
    prop::collection::vec(step, 1..30)
}

/// Runs the steps on copies of `home`, with this many private changes after each on the first Mac.
/// Answers every byte that was sent, and what each Mac ends with.
fn run(home: &Home, steps: &[Step], private: u32) -> (Vec<Vec<u8>>, [Vec<String>; 2]) {
    static RUN: AtomicU32 = AtomicU32::new(0);
    let n = RUN.fetch_add(1, Ordering::SeqCst);
    let mut a = home.a.twin(&format!("any-{n}-a")).with_batch_rows(1);
    let mut b = home.b.twin(&format!("any-{n}-b")).with_batch_rows(1);
    let entries: Vec<&String> = home.shared.iter().chain([&home.common]).collect();
    let mut wire = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        match step {
            Step::Edit {
                on_a,
                entry,
                what,
                to,
            } => {
                let (mac, entry) = (if *on_a { &a } else { &b }, entries[*entry]);
                // The other person's hidden account: only its owner's Mac changes that entry here.
                if !on_a && *entry == home.common {
                    continue;
                }
                let is_gone = get(mac, entry)["deleted"] == true;
                let id = json!({ "id": entry });
                match what {
                    5 if !is_gone => drop(mac.call("tx_delete", id)),
                    6 if is_gone => drop(mac.call("tx_restore", id)),
                    0..=4 if !is_gone => mac.edit(entry, match what {
                        0 => json!({ "description": format!("texto {to}") }),
                        1 => json!({ "memo": format!("nota {to}") }),
                        2 => json!({ "date": format!("2026-11-{:02}", to % 28 + 1) }),
                        3 => amount(&format!("{}", u32::from(*to) * 100)),
                        _ => json!({ "categoryId": if to % 2 == 0 { food() } else { delivery() } }),
                    }),
                    _ => {}
                }
            }
            Step::Wait { on_a, ms } => {
                let mac = if *on_a { &mut a } else { &mut b };
                // Two clocks may be up to a day apart.
                let (now, start) = (mac.now().saturating_add_signed(*ms), home.a.now());
                mac.set_now(now.clamp(start, start + 23 * HOUR));
            }
            Step::Send { from_a, batches } => {
                let (from, to) = if *from_a { (&a, &b) } else { (&b, &a) };
                let mut state = to.hello_for(from);
                for _ in 0..*batches {
                    let Some((bytes, left)) = next(from, to, &state) else {
                        break;
                    };
                    state = to.engine.apply(&from.peer(), &bytes).unwrap().receipt;
                    wire.extend([bytes, left.to_be_bytes().to_vec(), state.clone()]);
                }
            }
        }
        if private > 0 {
            private_changes(&a, &home.private, (i as u32 * 7 + private) % 40 + 1);
        }
    }
    exchange(&a, &b);
    let ends = [&a, &b].map(|mac| {
        let told = |id: &String| {
            let tx = get(mac, id);
            let keys = [
                "description",
                "memo",
                "date",
                "amount",
                "categoryId",
                "split",
                "deleted",
            ];
            keys.map(|key| format!("{key}: {}", tx[key])).join(", ")
        };
        entries.iter().map(|id| told(id)).collect::<Vec<String>>()
    });
    (wire, ends)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn in_any_order_both_macs_end_equal_and_private_changes_show_in_no_byte(
        steps in steps(false)
    ) {
        static HOME: std::sync::OnceLock<Home> = std::sync::OnceLock::new();
        let home = HOME.get_or_init(|| Home::new("any-order"));
        let (quiet, [a, b]) = run(home, &steps, 0);
        prop_assert_eq!(&a, &b);
        for private in [1, 23] {
            let (wire, ends) = run(home, &steps, private);
            prop_assert!(wire == quiet, "the bytes tell of private changes");
            prop_assert_eq!(&ends, &[a.clone(), b.clone()]);
        }
    }

    /// A clock that is set back may show that something private happened, never lose anything.
    #[test]
    fn with_clocks_that_go_back_both_macs_still_end_equal(steps in steps(true)) {
        static HOME: std::sync::OnceLock<Home> = std::sync::OnceLock::new();
        let home = HOME.get_or_init(|| Home::new("any-back"));
        let (_, [a, b]) = run(home, &steps, 11);
        prop_assert_eq!(a, b);
    }
}

// ── Edges ──

#[test]
fn the_position_moves_with_every_change_private_ones_and_two_in_one_moment_too() {
    let home = Home::held_ahead("position");
    let (a, b) = (&home.a, &home.b);
    let mut last = a.engine.position();
    let mut moved = |what: &str| {
        let now = a.engine.position();
        assert_ne!(now, last, "{what}");
        last = now;
    };
    for (kind, make) in home.kinds() {
        // A second connection has a counter of its own.
        if kind != "a hidden part's status" {
            make(a, 1);
            moved(kind);
        }
    }
    let state = b.hello_for(a);
    for n in 0..2 {
        a.edit(&home.private, json!({ "memo": format!("RESERVADO {n}") }));
        moved("one of two in the same moment");
        assert!(a.batch_for(b, &state).is_none());
    }
    a.edit(&home.shared[0], json!({ "description": "a la vista" }));
    moved("a shared one");
    assert!(next(a, b, &state).is_some());
}

/// The app from before this change takes two entries with one stamp for the same change.
#[test]
fn a_mac_with_the_app_from_before_is_asked_to_update() {
    let Home { a, b, shared, .. } = Home::new("format");
    b.edit(&shared[0], json!({ "description": "de una app anterior" }));
    let old = |bytes: &[u8]| {
        let mut content: Value = serde_json::from_slice(bytes).unwrap();
        assert!(content["format"].as_u64().unwrap() > FORMAT_BEFORE);
        content["format"] = json!(FORMAT_BEFORE);
        serde_json::to_vec(&content).unwrap()
    };
    let (hello, batch) = (
        old(&b.hello_for(&a)),
        old(&b.batch_for(&a, &a.hello_for(&b)).unwrap().bytes),
    );
    let before = a.everything();
    let theirs = SyncError::UpdateNeeded { this_mac: false };
    assert_eq!(
        a.engine.next_batch(&b.peer(), &hello).err(),
        Some(theirs.clone())
    );
    assert_eq!(a.engine.apply(&b.peer(), &batch).err(), Some(theirs));
    assert_eq!(a.everything(), before);
}

/// It may say that something private was changed just before, by its time. Not how many times.
#[test]
fn after_a_clock_is_set_back_one_private_change_looks_like_many() {
    let home = Home::new("set-back");
    let state = home.b.hello_for(&home.a);
    let ask = |times: u32| {
        let mut to = home.a.twin(&format!("set-back-{times}"));
        to.set_now(to.now() + 10_000);
        private_changes(&to, &home.private, times);
        to.set_now(to.now() - 9_000);
        to.edit(&home.shared[0], json!({ "description": "a la vista" }));
        next(&to, &home.b, &state).unwrap()
    };
    let one = ask(1);
    for times in [2, 40, 3_000] {
        assert!(ask(times) == one, "{times}");
    }
}

// ── Abuse ──

/// A counter or a millisecond of its own in a batch, on a row both see and on a hidden part, whether
/// this Mac changed that part in private or not.
#[test]
fn a_stamp_that_is_not_in_its_sent_form_is_malformed_and_changes_nothing() {
    let Home {
        a,
        mut b,
        shared,
        common,
        secret,
        ..
    } = Home::new("unrounded");
    let hidden = leg(&a, &common, "account");
    b.tick();
    b.edit(&shared[0], json!({ "description": "de Beto" }));
    let details = |mac: &Mac| {
        let now = get(mac, &common);
        json!({ "input": { "id": common, "date": now["date"], "description": "de Beto",
                           "memo": now["memo"], "categoryId": now["categoryId"] } })
    };
    b.ok("tx_edit_details", details(&b));
    let good = next(&b, &a, &a.hello_for(&b)).unwrap().0;
    let good: Value = serde_json::from_slice(&good).unwrap();
    let changed = a.twin("unrounded-changed");
    changed.edit(&common, json!({ "accountId": secret[1] }));
    let forged = |id: &str, field: &str, by: u64| {
        let mut batch = good.clone();
        let mut found = 0;
        for group in batch["groups"].as_array_mut().unwrap() {
            let rows = group["rows"].as_array_mut().unwrap();
            let at = rows[0]["fields"]["description"][1].as_u64().unwrap();
            for row in rows.iter_mut().filter(|r| r["id"] == *id) {
                let value = row["fields"][field][0].clone();
                row["fields"][field] = json!([value, at + by, b.device]);
                found += 1;
            }
        }
        assert_eq!(found, 1);
        serde_json::to_vec(&batch).unwrap()
    };
    for (id, field) in [(&shared[0], "description"), (&hidden, "account_id")] {
        // Another counter, a millisecond more, and both.
        for by in [1, 1 << 16, (1 << 16) + 1] {
            for mac in [&a, &changed] {
                let before = mac.everything();
                let answer = mac.engine.apply(&b.peer(), &forged(id, field, by));
                assert_eq!(answer.err(), Some(SyncError::Malformed), "{field} {by}");
                assert_eq!(mac.everything(), before);
            }
        }
    }
    let good = serde_json::to_vec(&good).unwrap();
    assert!(a.engine.apply(&b.peer(), &good).unwrap().changed > 0);
}

/// One step past the last stamp sent it is a change this Mac lost; with a counter, just made up.
#[test]
fn a_stamp_of_this_mac_later_than_what_it_sent_is_an_identity_reset() {
    let Home {
        a,
        mut b,
        shared,
        private,
        ..
    } = Home::new("later-own");
    let entry = &shared[0];
    a.edit(entry, json!({ "description": "lo último" }));
    push(&a, &b);
    private_changes(&a, &private, 5);
    b.tick();
    b.edit(entry, json!({ "memo": "de Beto" }));
    let (good, _) = next(&b, &a, &a.hello_for(&b)).unwrap();
    let forged = |by: u64| {
        let mut batch: Value = serde_json::from_slice(&good).unwrap();
        let mut found = 0;
        for group in batch["groups"].as_array_mut().unwrap() {
            for row in group["rows"].as_array_mut().unwrap() {
                if row["id"] == *entry {
                    let field = &mut row["fields"]["description"];
                    assert_eq!(field[2], json!(a.device));
                    field[1] = json!(field[1].as_u64().unwrap() + by);
                    found += 1;
                }
            }
        }
        assert_eq!(found, 1);
        serde_json::to_vec(&batch).unwrap()
    };
    let before = a.everything();
    for (by, error) in [
        (STEP << 16, SyncError::IdentityReset),
        (1, SyncError::Malformed),
    ] {
        assert_eq!(a.engine.apply(&b.peer(), &forged(by)).err(), Some(error));
        assert_eq!(a.everything(), before);
    }
    assert!(a.engine.apply(&b.peer(), &good).unwrap().changed > 0);
}
