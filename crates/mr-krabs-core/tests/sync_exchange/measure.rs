//! How long the exchange takes with a large ledger (REQ-719). It prints the times and checks no
//! limit, because a slow machine would fail it. The owner's limits for one call (DEC-732): 0.5 s in
//! normal use, 2 s while a Mac joins. On 2026-12-30 the slowest took 0.35 s and 0.85 s, with hidden
//! parts too.
//!
//! `cargo test --release --locked -p mr-krabs-core --test sync_exchange -- --ignored --nocapture
//! --test-threads=1 time_of`

use std::ops::Range;
use std::time::{Duration, Instant};

use mrk_store::Visibility;
use mrk_sync::{MAX_BATCH_ROWS, SyncEngine};
use serde_json::json;

use super::guards::about_to_join;
use super::mac::{Mac, couple, food};
use super::visibility::{account_of, clp, details, home, split_expense, with_everyone};

/// An expense of 1.000 on `account` for each of `rows`, logged as the app logs one: an entry and its
/// two postings, and the two members' shares and who paid when `is_split`. The entry's memo is `note`.
pub fn spend_many(mac: &Mac, account: &str, rows: Range<u64>, note: &str, is_split: bool) {
    let mut raw = mac.raw();
    raw.ensure_local_device().unwrap();
    raw.set_now_ms(Some(mac.now() + 1_000));
    let (food, text) = (food(), "x".repeat(20));
    let members = mac.lines("SELECT id FROM member ORDER BY id");
    let owner = mac.text(&format!(
        "SELECT owner_member_id FROM account WHERE id = '{account}'"
    ));
    let payer = if is_split {
        format!("'{owner}'")
    } else {
        "NULL".to_owned()
    };
    let tx = raw.connection().unchecked_transaction().unwrap();
    let add = |entity: &str, id: &str, sql: &str| {
        raw.track(&tx, entity, id, Visibility::Household, |tx| {
            tx.execute(sql, [])?;
            Ok(())
        })
        .unwrap();
    };
    for n in rows {
        let [entry, spent, paid] =
            [1, 2, 3].map(|part| format!("0190e000-0000-7000-800{part}-{n:012x}"));
        add(
            "journal_entry",
            &entry,
            &format!(
                "INSERT INTO journal_entry (id, entry_date, description, memo, payer_member_id,
                     hlc, hlc_device)
                 VALUES ('{entry}', '2026-{:02}-{:02}', '{text}', '{note}', {payer},
                     0, '')",
                1 + n % 12,
                1 + n % 28
            ),
        );
        for (id, leg, target, amount, status) in [
            (&spent, "category", &food, 1_000, "NULL"),
            (&paid, "account", &account.to_owned(), -1_000, "'cleared'"),
        ] {
            add(
                "posting",
                id,
                &format!(
                    "INSERT INTO posting (id, entry_id, leg, {leg}_id, amount_minor, currency_code,
                         status, hlc, hlc_device)
                     VALUES ('{id}', '{entry}', '{leg}', '{target}', {amount}, 'CLP', {status}, 0, '')"
                ),
            );
        }
        for (part, member) in (4..).zip(members.iter().filter(|_| is_split)) {
            let id = format!("0190e000-0000-7000-800{part}-{n:012x}");
            add(
                "entry_share",
                &id,
                &format!(
                    "INSERT INTO entry_share (id, entry_id, member_id, amount_minor, currency_code,
                         hlc, hlc_device)
                     VALUES ('{id}', '{entry}', '{member}', 500, 'CLP', 0, '')"
                ),
            );
        }
    }
    tx.commit().unwrap();
}

/// Sends all `a` has, and prints the first batch, the slowest call and the whole.
fn send_all(what: &str, a: &Mac, b: &Mac) {
    let (mut makes, mut applies) = (Vec::new(), Vec::new());
    let mut state = b.hello_for(a);
    let mut first = None;
    loop {
        let start = Instant::now();
        let batch = a.engine.next_batch(&b.peer(), &state).unwrap();
        makes.push(start.elapsed());
        let Some(batch) = batch else { break };
        first.get_or_insert((batch.bytes.len(), batch.remaining));
        let start = Instant::now();
        state = b.engine.apply(&a.peer(), &batch.bytes).unwrap().receipt;
        applies.push(start.elapsed());
    }
    let (bytes, left) = first.unwrap();
    println!("{what}: {} batches", applies.len());
    println!("  first batch: {bytes} bytes, {left} rows left after it");
    for (call, times) in [("next_batch", &makes), ("apply", &applies)] {
        println!(
            "  {call}: first {:?}, slowest {:?}, last {:?}, all {:?}",
            times[0],
            times.iter().max().unwrap(),
            times.last().unwrap(),
            times.iter().sum::<Duration>()
        );
        let every_tenth: Vec<_> = times.iter().step_by(10).map(Duration::as_millis).collect();
        println!("    every tenth, in ms: {every_tenth:?}");
    }
}

#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_one_batch_at_the_caps() {
    // The longest memo the app takes, of characters that JSON writes with six bytes.
    let long = "\u{1}".repeat(2_000);
    for (what, count, note) in [("1,000 rows", 333, ""), ("4 MiB", 330, long.as_str())] {
        let (a, b) = couple(&format!("time-caps-{}", note.len()));
        let account = a.account("Corriente", "shared_full");
        spend_many(&a, &account, 0..count, note, false);
        send_all(what, &a, &b);
    }
}

#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_next_batch_over_20_000_private_changes() {
    let (a, b) = couple("time-private");
    let account = a.account("Reservada", "private");
    spend_many(&a, &account, 0..20_000, "", false);
    let state = b.hello_for(&a);
    for _ in 0..3 {
        let start = Instant::now();
        let batch = a.engine.next_batch(&b.peer(), &state).unwrap();
        println!("20,000 private entries: next_batch {:?}", start.elapsed());
        assert!(batch.is_none());
    }
}

#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_sending_20_000_transactions() {
    let (a, b) = couple("time-all");
    let account = a.account("Corriente", "shared_full");
    spend_many(&a, &account, 0..20_000, "", false);
    send_all("20,000 transactions", &a, &b);
    assert_eq!(a.shared(), b.shared());
}

#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_sending_2_000_split_transactions() {
    for is_split in [false, true] {
        let (a, b) = couple("time-split");
        let account = a.account("Corriente", "shared_full");
        spend_many(&a, &account, 0..2_000, "", is_split);
        send_all(&format!("2,000 transactions, split: {is_split}"), &a, &b);
        assert_eq!(a.shared(), b.shared());
    }
}

/// Each hidden part reads its own log. 300 changed on each Mac: a month of corrections at once.
#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_sending_2_000_hidden_parts_among_20_000_transactions() {
    let (a, b) = home("time-hidden");
    let (open, secret) = (
        a.account("Corriente", "shared_full"),
        a.account("Reservada", "private"),
    );
    spend_many(&a, &open, 0..18_000, "", false);
    spend_many(&a, &secret, 18_000..20_000, "", true);
    send_all("joining, 2,000 of 20,000 with a hidden part", &a, &b);
    let hidden = b.lines("SELECT entry_id FROM posting WHERE leg = 'hidden' ORDER BY entry_id");
    assert_eq!(hidden.len(), 2_000);
    let changes = json!({ "description": "corregida" });
    for entry in &hidden[..300] {
        a.edit(entry, changes.clone());
    }
    send_all("300 changed by the owner", &a, &b);
    for entry in &hidden[300..600] {
        b.ok("tx_edit_details", details(&b, entry, changes.clone()));
    }
    send_all("300 changed by the other", &b, &a);
    assert_eq!(a.shared(), b.shared());
}

/// F125. Expenses that a friend paid back one by one, which go with what closed them; and opening
/// balances that are never cut. In normal use on one's own account, and joining, on the partner's.
#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_sending_2_000_expenses_each_with_its_reimbursement() {
    let fill = |mac: &Mac, account: &str| {
        split_expense(mac, account, "9000", &with_everyone(mac, "Caro"));
        let caro = mac.text("SELECT id FROM external_participant");
        let mut split = mac.halves();
        let parts = split["parts"].as_array_mut().unwrap();
        parts.push(json!({ "participantId": caro }));
        for _ in 1..2_000 {
            split_expense(mac, account, "9000", &split);
        }
        for share in mac.lines("SELECT id FROM entry_share WHERE participant_id IS NOT NULL") {
            mac.ok(
                "reimbursement_create",
                json!({ "input": { "participantId": caro, "shareIds": [share],
                    "toAccountId": account, "date": "2026-11-25" } }),
            );
        }
    };
    let (a, b) = home("time-paid");
    let account = a.account("Corriente", "shared_full");
    fill(&a, &account);
    send_all("2,000 expenses, each paid back", &a, &b);
    assert_eq!(a.shared(), b.shared());

    let (a, b) = about_to_join("time-paid-joining", MAX_BATCH_ROWS, |a, beto| {
        let opening = json!({ "openingBalance": { "date": "2026-11-01", "amount": clp("5000") } });
        let mut account = String::new();
        for n in 0..150 {
            let name = format!("De Beto {n}");
            account = account_of(a, beto, &name, "shared_full", opening.clone());
        }
        fill(a, &account);
    });
    send_all("joining, the same and 150 opening balances", &a, &b);
}
