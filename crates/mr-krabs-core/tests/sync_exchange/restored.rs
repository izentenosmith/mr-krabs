//! Acceptance tests for M7 slice 11: a restored Mac gets a new identity and catches up, one put back
//! by hand is refused, and a Mac that joins empty or replaced gets everything it may see (REQ-717,
//! REQ-718; DEC-786, DEC-787). One test per criterion of the build plan, `acNN` in its order, through
//! the commands, the engine and the four calls that M8's joining makes. What M8 writes, the rows of
//! `device`, goes in directly. Names and amounts are synthetic.

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use mr_krabs_core::{ApiError, ErrorCode};
use mrk_store::Store;
use mrk_sync::{Hlc, SyncEngine, SyncError};
use pretty_assertions::assert_eq;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

use super::mac::{Mac, food, link_partner, push};
use super::visibility::*;
use super::{DAY_MS, assert_refused, info_log};

/// Room for a few entries in a batch, so that an exchange can be cut.
const FEW_ROWS: usize = 12;
/// When these tests pair, end a pairing or pair again: after everything that happened before.
const LATER: &str = "2027-01-15T12:00:00Z";
const PRE_RESTORE: &str = "mrkrabs.pre-restore-";

// ── Identity ──

/// The device id the database has now.
fn local_id(mac: &Mac) -> String {
    mac.text("SELECT id FROM device WHERE is_local = 1")
}

fn restore(mac: &mut Mac, file: &Path) {
    mac.restore(file);
    mac.device = local_id(mac);
}

fn new_identity(mac: &mut Mac, id: Option<&str>) -> Result<String, ApiError> {
    let given = mac.app.lock().unwrap().take_new_identity(id);
    mac.device = local_id(mac);
    given
}

/// An id that no Mac of these tests has.
fn fresh_id(n: u8) -> String {
    format!("0190d000-0000-7000-8000-0000000000c{n}")
}

fn trusted(mac: &Mac) -> i64 {
    mac.int("SELECT count(*) FROM device WHERE is_local = 0 AND revoked_at IS NULL")
}

/// Trusts `other`, of `member`, and nobody else.
fn trust(mac: &Mac, other: &Mac, member: Option<&str>) {
    let member = member.map_or("NULL".to_owned(), |m| format!("'{m}'"));
    mac.exec(&format!(
        "UPDATE device SET revoked_at = '{LATER}' \
             WHERE is_local = 0 AND revoked_at IS NULL AND id <> '{id}'; \
         INSERT INTO device (id, member_id, name, is_local, paired_at) \
             VALUES ('{id}', {member}, 'otro Mac', 0, '{LATER}') \
             ON CONFLICT (id) DO UPDATE SET member_id = excluded.member_id, \
                 paired_at = excluded.paired_at, revoked_at = NULL;",
        id = other.device
    ));
}

/// Pairs two Macs that both have the household, as M8 does: each unpairs whom it had.
fn pair_anew(a: &Mac, b: &Mac) {
    trust(a, b, Some(&b.me()));
    trust(b, a, Some(&a.me()));
}

/// Pairs a Mac that joins, which knows nobody yet.
fn pair_joining(first: &Mac, joiner: &Mac) {
    let partner = first.text(&format!(
        "SELECT id FROM member WHERE id <> '{}'",
        first.me()
    ));
    trust(first, joiner, Some(&partner));
    trust(joiner, first, None);
}

/// The joining Mac commits to staying, as N-806 has it, and both know whose the other is.
fn finish_join(first: &Mac, joiner: &Mac) {
    link_partner(first, joiner);
    trust(joiner, first, Some(&first.me()));
}

// ── Joining ──

fn replace(mac: &mut Mac, id: &str) -> Result<String, ApiError> {
    let copy = mac.app.lock().unwrap().replace_with_empty(id);
    mac.device = local_id(mac);
    copy
}
fn put_back(mac: &mut Mac) -> Result<(), ApiError> {
    let done = mac.app.lock().unwrap().put_back();
    mac.device = local_id(mac);
    done
}
fn joining(mac: &Mac) -> Option<String> {
    mac.app.lock().unwrap().joining().unwrap()
}
fn forget(mac: &Mac, id: &str) -> Result<(), ApiError> {
    mac.app.lock().unwrap().forget_peer(id)
}
fn code_of<T>(answer: Result<T, ApiError>) -> Option<ErrorCode> {
    answer.err().map(|e| e.code)
}

/// Ana's Mac, with Beto as a member who has no Mac yet.
fn first_mac(test: &str) -> Mac {
    let mut a = Mac::new(test, 1);
    a.ok(
        "household_create",
        json!({ "input": { "name": "Casa", "myName": "Ana", "baseCurrency": "CLP" } }),
    );
    a.ok(
        "member_add",
        json!({ "input": { "displayName": "Beto", "color": "member_b" } }),
    );
    a.tick();
    a
}

/// Beto's Mac, with a household of its own and something in it.
fn other_household(test: &str) -> Mac {
    let mac = Mac::new(test, 2);
    mac.ok(
        "household_create",
        json!({ "input": { "name": "Otra casa", "myName": "Beto", "baseCurrency": "CLP" } }),
    );
    let account = mac.account("De antes", "private");
    mac.spend(&account, &food(), "4321", "de antes");
    mac
}

/// The automatic copies in the data folder.
fn copies(mac: &Mac) -> BTreeSet<String> {
    let files = std::fs::read_dir(&mac.dir).unwrap();
    files
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with(PRE_RESTORE) && name.ends_with(".sqlite"))
        .collect()
}

/// Nothing can be made, renamed or deleted in the data folder while `f` runs.
fn with_locked_folder<T>(mac: &mut Mac, f: impl FnOnce(&mut Mac) -> T) -> T {
    let dir = mac.dir.clone();
    let set = |mode| std::fs::set_permissions(&dir, PermissionsExt::from_mode(mode)).unwrap();
    set(0o500);
    let out = f(mac);
    set(0o700);
    out
}

// ── The exchange ──

/// Takes the first batch only, and says whether more were to come.
fn take_one(from: &Mac, to: &Mac) -> bool {
    let batch = from.batch_for(to, &to.hello_for(from)).unwrap();
    to.take(from, &batch).unwrap();
    batch.remaining > 0
}

/// Sends everything, and gives all the bytes that went.
fn sent(from: &Mac, to: &Mac) -> String {
    let mut all = String::new();
    let mut state = to.hello_for(from);
    for _ in 0..1_000 {
        let Some(batch) = from.batch_for(to, &state) else {
            return all;
        };
        state = to.take(from, &batch).unwrap().receipt;
        all.push_str(&String::from_utf8(batch.bytes).unwrap());
    }
    panic!("the exchange doesn't end")
}

/// All the bytes that `from` sends a Mac that may refuse them, as a changed app can.
fn offered(from: &Mac, to: &Mac) -> String {
    let mut all = String::new();
    let mut state = to.hello_for(from);
    for _ in 0..1_000 {
        let Some(batch) = from.batch_for(to, &state) else {
            break;
        };
        all.push_str(&String::from_utf8(batch.bytes.clone()).unwrap());
        let Ok(applied) = to.take(from, &batch) else {
            break;
        };
        state = applied.receipt;
    }
    all
}

fn is_live(mac: &Mac, entry: &str) -> bool {
    mac.int(&format!(
        "SELECT count(*) FROM journal_entry WHERE id = '{entry}' AND deleted = 0"
    )) == 1
}
fn amount(mac: &Mac, entry: &str) -> Value {
    get(mac, entry)["amount"]["minor"].clone()
}
fn name_of(mac: &Mac, account: &str) -> String {
    mac.text(&format!("SELECT name FROM account WHERE id = '{account}'"))
}
/// How many live parts of an entry have no account that this Mac knows.
fn hidden_parts(mac: &Mac, entry: &str) -> i64 {
    mac.int(&format!(
        "SELECT count(*) FROM posting WHERE entry_id = '{entry}' AND leg = 'hidden' AND deleted = 0"
    ))
}
/// What friends owe by the "Por cobrar" of this Mac.
fn on_receivables(mac: &Mac) -> i64 {
    mac.int(
        "SELECT coalesce(sum(p.amount_minor), 0) FROM posting p \
         JOIN account a ON a.id = p.account_id JOIN journal_entry e ON e.id = p.entry_id \
         WHERE a.system_role = 'receivable' AND p.deleted = 0 AND e.deleted = 0",
    )
}
fn owed_by_friends(mac: &Mac) -> Value {
    mac.ok("settle_up_summary", json!({}))["receivables"].clone()
}
/// What the app tells of the data, without what belongs to this Mac alone.
fn ledger(mac: &Mac) -> Vec<String> {
    let own = ["device: ", "local_setting: ", "peer_state: "];
    let mut all = mac.everything();
    all.retain(|line| !own.iter().any(|table| line.starts_with(table)));
    all
}

/// Makes the last change of the account `id` on `mac` look like one of `device` at `millis`: what a
/// modified app could write.
fn sign_as(mac: &Mac, id: &str, device: &str, millis: u64) {
    let mine = format!("entity_id = '{id}' AND device_id = '{}'", mac.device);
    let last = mac.int(&format!("SELECT max(hlc) FROM change_log WHERE {mine}"));
    let hlc = Hlc::new(millis, 0).as_u64();
    mac.exec(&format!(
        "UPDATE change_log SET device_id = '{device}', hlc = {hlc} WHERE {mine} AND hlc = {last}; \
         UPDATE field_clock SET device_id = '{device}', hlc = {hlc} WHERE {mine} AND hlc = {last}; \
         UPDATE account SET hlc_device = '{device}', hlc = {hlc} WHERE id = '{id}'; \
         INSERT INTO peer_state (origin_device_id, max_hlc) VALUES ('{device}', {hlc}) \
             ON CONFLICT (origin_device_id) DO UPDATE SET max_hlc = max(max_hlc, {hlc});"
    ));
}

// ── Restoring ──

#[test]
fn ac01_a_restored_mac_paired_again_catches_up_and_keeps_its_private_entries() {
    let (mut a, mut b) = home("ac01");
    let account = a.account("Corriente", "shared_full");
    let private = a.account("Secreta", "private");
    let own = a.spend(&private, &food(), "700", "privado");
    let early = a.spend(&account, &food(), "1000", "pan");
    exchange(&a, &b);
    let file = a.backup();
    a.tick();
    b.tick();
    let later = a.spend(&account, &food(), "2000", "leche");
    a.edit(&early, json!({ "description": "pan integral" }));
    let his = b.spend(&account, &food(), "3000", "queso");
    exchange(&a, &b);
    let before = a.shared();

    restore(&mut a, &file);
    assert!(!is_live(&a, &later) && !is_live(&a, &his), "the backup's");
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert_eq!(a.shared(), b.shared());
    assert_eq!(a.shared(), before);
    assert_eq!(amount(&a, &own), "700");
}

#[test]
fn ac02_a_restore_gives_a_new_id_and_trusts_nobody() {
    for is_paired in [true, false] {
        let mut a = if is_paired {
            home("ac02").0
        } else {
            first_mac("ac02-alone")
        };
        let account = a.account("Corriente", "shared_full");
        a.spend(&account, &food(), "1000", "pan");
        let (old, me) = (a.device.clone(), a.me());
        let file = a.backup();
        let saved = ledger(&a);
        a.spend(&account, &food(), "2000", "se pierde");

        restore(&mut a, &file);
        assert_ne!(a.device, old, "{is_paired}");
        assert!(a.device.parse::<uuid::Uuid>().is_ok(), "{}", a.device);
        assert_eq!(
            a.lines(&format!(
                "SELECT is_local, member_id, revoked_at IS NOT NULL FROM device WHERE id = '{old}'"
            )),
            [format!("0|{me}|1")]
        );
        assert_eq!(trusted(&a), 0);
        assert_eq!(a.me(), me);
        assert_eq!(ledger(&a), saved);
    }
}

#[test]
fn ac03_a_change_of_the_backup_that_the_other_mac_lacks_arrives_under_the_old_id() {
    let (mut a, b) = home("ac03");
    let account = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    a.tick();
    let unsent = a.spend(&account, &food(), "1000", "pan");
    let old = a.device.clone();
    let file = a.backup();
    restore(&mut a, &file);
    assert_ne!(a.device, old);
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert!(is_live(&b, &unsent));
    let author = format!("SELECT hlc_device FROM journal_entry WHERE id = '{unsent}'");
    assert_eq!(b.text(&author), old);
    assert_eq!(a.shared(), b.shared());
}

/// Promised to M8. Also when the backup has every change that was sent, which stopped it too.
#[test]
fn ac04_a_backup_older_than_the_last_exchange_never_ends_in_identity_reset() {
    for is_something_lost in [false, true] {
        let (mut a, b) = home(&format!("ac04-{is_something_lost}"));
        let account = a.account("Corriente", "shared_full");
        exchange(&a, &b);
        a.tick();
        a.spend(&account, &food(), "1000", "pan");
        let file = a.backup();
        if is_something_lost {
            a.tick();
            a.spend(&account, &food(), "2000", "leche");
        }
        exchange(&a, &b);
        restore(&mut a, &file);
        pair_anew(&a, &b);
        for (from, to) in [(&a, &b), (&b, &a)] {
            let answer = from.engine.next_batch(&to.peer(), &to.hello_for(from));
            assert_eq!(answer.err(), None, "{is_something_lost}");
        }
        exchange(&a, &b);
        assert_eq!(a.shared(), b.shared());
    }
}

/// F63 of the exchange: the name went ahead of what the batch could claim.
#[test]
fn ac05_a_name_that_went_in_a_batch_cut_short_comes_back() {
    let (a, b) = home("ac05");
    let mut a = a.with_batch_rows(FEW_ROWS);
    let account = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    a.tick();
    for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite", "sal"] {
        a.spend(&account, &food(), "1000", note);
    }
    let file = a.backup();
    a.tick();
    change(&a, &account, json!({ "name": "Nueva" })).unwrap();
    assert!(take_one(&a, &b), "it takes several batches");
    assert_eq!(name_of(&b, &account), "Nueva");

    restore(&mut a, &file);
    assert_eq!(name_of(&a, &account), "Corriente");
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert_eq!(name_of(&a, &account), "Nueva");
    assert_eq!(a.shared(), b.shared());
    for (from, to) in [(&a, &b), (&b, &a)] {
        assert!(from.batch_for(to, &to.hello_for(from)).is_none());
    }
}

#[test]
fn ac06_what_was_changed_between_two_restores_comes_back_as_ones_own() {
    let (mut a, b) = home("ac06");
    let private = a.account("Secreta", "private");
    let entry = split_expense(&a, &private, "8000", &a.halves());
    exchange(&a, &b);
    let file = a.backup();
    restore(&mut a, &file);
    pair_anew(&a, &b);
    a.tick();
    a.edit(&entry, json!({ "amount": clp("9000") }));
    exchange(&a, &b);
    assert_eq!(amount(&b, &entry), "9000");
    let between = a.device.clone();

    restore(&mut a, &file);
    assert_ne!(a.device, between);
    assert_eq!(amount(&a, &entry), "8000");
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert_eq!(amount(&a, &entry), "9000");
    assert_eq!(a.shared(), b.shared());
}

/// X-741. A table of the open database is out of the way: its log can't be read.
#[test]
fn ac07_a_restore_works_when_the_old_database_cant_be_read() {
    let (mut a, _b) = home("ac07");
    let account = a.account("Corriente", "shared_full");
    let entry = a.spend(&account, &food(), "1000", "pan");
    let old = a.device.clone();
    let file = a.backup();
    a.exec("ALTER TABLE change_log RENAME TO change_log_lost");
    restore(&mut a, &file);
    assert_ne!(a.device, old);
    assert_eq!(trusted(&a), 0);
    assert!(is_live(&a, &entry));
}

/// F67 of the exchange. The last stamp is kept up to the drift that the other Mac takes.
#[test]
fn ac09_a_restore_keeps_the_last_stamp_unless_it_is_over_a_day_ahead() {
    for (ahead, is_kept) in [(DAY_MS, true), (DAY_MS + 1, false)] {
        let (mut a, b) = home(&format!("ac09-{is_kept}"));
        let account = a.account("Corriente", "shared_full");
        exchange(&a, &b);
        let file = a.backup();
        let now = a.now();
        a.set_now(now + ahead);
        let lost = a.spend(&account, &food(), "1000", "con el reloj adelantado");
        let stamp = |mac: &Mac, id: &str| {
            mac.int(&format!("SELECT hlc FROM journal_entry WHERE id = '{id}'"))
        };
        let wrong = stamp(&a, &lost);
        a.set_now(now);
        restore(&mut a, &file);
        let entry = a.spend(&account, &food(), "2000", "pan");
        assert_eq!(stamp(&a, &entry) > wrong, is_kept);
        pair_anew(&a, &b);
        exchange(&a, &b);
        assert!(is_live(&b, &entry), "{is_kept}");
    }
}

#[test]
fn ac10_a_backup_from_before_a_mac_was_revoked_doesnt_bring_it_back() {
    let (mut a, b) = home("ac10");
    let old = a.device.clone();
    let file = a.backup();
    assert!(a.engine.hello(&b.peer()).is_ok());
    a.exec(&format!(
        "UPDATE device SET revoked_at = '{LATER}' WHERE is_local = 0"
    ));
    restore(&mut a, &file);
    // Known by its old id, that Mac would still be let in on the other side.
    assert_ne!(a.device, old);
    assert_eq!(trusted(&a), 0);
    assert_eq!(a.engine.hello(&b.peer()), Err(SyncError::UnknownPeer));
}

// ── What comes back as one's own ──

#[test]
fn ac11_money_the_owner_changed_on_a_private_account_after_the_backup_comes_back() {
    let (mut a, b) = home("ac11");
    let private = a.account("Secreta", "private");
    let [corrected, resplit, deleted, unsplit] =
        ["1000", "2000", "3000", "4000"].map(|x| split_expense(&a, &private, x, &a.halves()));
    exchange(&a, &b);
    let file = a.backup();
    a.tick();
    a.edit(&corrected, json!({ "amount": clp("1200") }));
    a.edit(&resplit, json!({ "split": with_everyone(&a, "Caro") }));
    a.delete(&deleted);
    a.edit(&unsplit, json!({ "split": null }));
    exchange(&a, &b);
    let settled = balances_between(&b);
    assert_eq!(balances_between(&a), settled);

    restore(&mut a, &file);
    assert_ne!(balances_between(&a), settled, "the backup's");
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert_eq!(amount(&a, &corrected), "1200");
    assert_eq!(get(&a, &resplit)["split"], get(&b, &resplit)["split"]);
    assert!(!is_live(&a, &deleted));
    assert_eq!(get(&a, &unsplit)["split"], Value::Null);
    assert_eq!(balances_between(&a), settled);
    assert_eq!(balances_between(&b), settled);
    assert_eq!(balance(&a, &private), "-7200");
    assert_eq!(a.broken(), Vec::<String>::new());
}

/// The owner's Mac only. That it closes on the partner's too needs what part 2b removes.
#[test]
fn ac13_an_account_opened_after_the_backup_stays_closed_on_the_restored_mac() {
    let (mut a, b) = home("ac13");
    let account = a.account("Secreta", "private");
    exchange(&a, &b);
    let file = a.backup();
    a.tick();
    change(&a, &account, json!({ "visibility": "shared_full" })).unwrap();
    exchange(&a, &b);
    assert_eq!(settings(&b, &account)[0], "shared_full");

    restore(&mut a, &file);
    pair_anew(&a, &b);
    a.spend(&account, &food(), "7654321", "RESERVADO");
    let said = sent(&a, &b);
    exchange(&a, &b);
    assert_eq!(settings(&a, &account)[0], "private");
    for secret in ["7654321", "RESERVADO"] {
        assert!(!said.contains(secret), "{secret}");
    }
    let there = "SELECT count(*) FROM journal_entry WHERE description = 'RESERVADO'";
    assert_eq!((a.int(there), b.int(there)), (1, 0));
}

#[test]
fn ac14_an_account_given_away_after_the_backup_can_be_given_again() {
    let (mut a, b) = home("ac14");
    let account = a.account("Secreta", "private");
    exchange(&a, &b);
    let file = a.backup();
    a.tick();
    let give = |a: &Mac| change(a, &account, json!({ "ownerMemberId": b.me() })).unwrap();
    give(&a);
    exchange(&a, &b);
    assert_eq!(settings(&b, &account)[1], b.me());

    restore(&mut a, &file);
    pair_anew(&a, &b);
    a.spend(&account, &food(), "7654321", "RESERVADO");
    let said = sent(&a, &b);
    exchange(&a, &b);
    assert_eq!(settings(&a, &account)[1], a.me());
    assert!(!said.contains("7654321") && !said.contains("RESERVADO"));

    a.tick();
    give(&a);
    exchange(&a, &b);
    assert_eq!(settings(&a, &account), settings(&b, &account));
    assert_eq!(settings(&a, &account)[1], b.me());
    assert_eq!(balance(&a, &account), balance(&b, &account));
}

#[test]
fn ac15_an_opening_balance_from_the_partner_is_taken_though_the_account_was_closed_later() {
    let (mut a, mut b) = home("ac15");
    let account = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    let file = a.backup();
    b.tick();
    let opening = json!({ "date": "2026-11-01", "amount": clp("5000") });
    change(&b, &account, json!({ "openingBalance": opening })).unwrap();
    exchange(&a, &b);
    a.set_now(b.now() + 1_000);
    change(&a, &account, json!({ "visibility": "private" })).unwrap();
    exchange(&a, &b);

    restore(&mut a, &file);
    assert_eq!(balance(&a, &account), "0");
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert_eq!(balance(&a, &account), "5000");
}

/// DEC-787. The account was made after the backup, or is there and private: Beto's Mac never says
/// which one it was.
#[test]
fn ac16_a_shared_expense_whose_account_isnt_known_is_kept_with_that_part_hidden() {
    for is_account_lost in [true, false] {
        let (mut a, b) = home(&format!("ac16-{is_account_lost}"));
        let known = a.account("Secreta", "private");
        exchange(&a, &b);
        let file = a.backup();
        a.tick();
        let paying = if is_account_lost {
            a.account("Más nueva", "private")
        } else {
            known.clone()
        };
        let entry = split_expense(&a, &paying, "8000", &a.halves());
        exchange(&a, &b);
        let settled = balances_between(&b);
        assert_eq!(settled[0]["amount"]["minor"], "4000");

        restore(&mut a, &file);
        pair_anew(&a, &b);
        exchange(&a, &b);
        assert!(is_live(&a, &entry), "{is_account_lost}");
        assert_eq!(hidden_parts(&a, &entry), 1);
        assert_eq!(balances_between(&a), settled);
        assert_eq!(balances_between(&b), settled);
        assert_eq!(balance(&a, &known), "0", "it isn't guessed");
        assert_eq!(a.broken(), Vec::<String>::new());
    }
}

/// N-735. Also when the expense itself is from after the backup.
#[test]
fn ac17_a_friends_debt_collected_after_the_backup_is_closed() {
    for is_expense_lost in [false, true] {
        let (mut a, b) = home(&format!("ac17-{is_expense_lost}"));
        let private = a.account("Secreta", "private");
        exchange(&a, &b);
        let empty = a.backup();
        a.tick();
        let entry = split_expense(&a, &private, "9000", &with_everyone(&a, "Caro"));
        exchange(&a, &b);
        let file = if is_expense_lost { empty } else { a.backup() };
        a.tick();
        let owed = owed_by_friends(&a);
        assert_eq!(on_receivables(&a), 3000);
        a.ok(
            "reimbursement_create",
            json!({ "input": { "participantId": owed[0]["participantId"],
                "shareIds": [owed[0]["shares"][0]["shareId"]], "toAccountId": private,
                "date": "2026-11-25" } }),
        );
        exchange(&a, &b);

        restore(&mut a, &file);
        let before = if is_expense_lost { 0 } else { 3000 };
        assert_eq!(on_receivables(&a), before, "the backup's");
        pair_anew(&a, &b);
        exchange(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(owed_by_friends(mac), json!([]), "{is_expense_lost}");
        }
        assert_eq!(on_receivables(&a), 0, "{is_expense_lost}");
        assert_eq!(get(&a, &entry)["split"], get(&b, &entry)["split"]);
    }
}

/// X-748. Beto's Mac never had the expense, so it left its deletion out.
#[test]
fn ac18_a_deletion_the_other_mac_left_out_reaches_the_restored_one() {
    let (mut a, b) = home("ac18");
    let account = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    a.tick();
    let entry = split_expense(&a, &account, "9000", &a.with_a_friend());
    let file = a.backup();
    a.tick();
    a.delete(&entry);
    a.tick();
    a.category("Mascotas");
    exchange(&a, &b);
    let known = format!("SELECT count(*) FROM journal_entry WHERE id = '{entry}'");
    assert_eq!(b.int(&known), 0);

    restore(&mut a, &file);
    assert!(is_live(&a, &entry), "the backup's");
    pair_anew(&a, &b);
    exchange(&a, &b);
    assert!(!is_live(&a, &entry));
    assert_eq!(b.int(&known), 0);
}

/// F97. The backup is from before the final mark, which comes over from the replaced database.
#[test]
fn ac19_the_partners_private_account_stays_theirs_until_the_macs_are_paired_again() {
    let (mut a, b) = home("ac19");
    let theirs = account_of(&a, &b.me(), "De Beto", "private", json!({}));
    exchange(&a, &b);
    let file = a.backup();
    a.engine.mark_join_final(&b.peer()).unwrap();
    let rename = |a: &Mac| code(change(a, &theirs, json!({ "name": "Cambiada" })));
    assert_eq!(rename(&a), Some(ErrorCode::Conflict));
    restore(&mut a, &file);
    assert_eq!(trusted(&a), 0);
    assert_eq!(rename(&a), Some(ErrorCode::Conflict));
    assert_eq!(name_of(&a, &theirs), "De Beto");
}

/// Closing an account is a change that is taken from the old id (DEC-786), so it shows whose word
/// counts. After the old id was retired it can't have made any.
#[test]
fn ac20_a_change_signed_with_the_old_id_after_it_was_retired_isnt_ones_own() {
    let closed_as = |signer: &str, seconds_after: i64| {
        let (mut a, mut b) = home(&format!("ac20-{signer}-{seconds_after}"));
        let account = a.account("Corriente", "shared_full");
        exchange(&a, &b);
        let file = a.backup();
        let old = a.device.clone();
        a.set_now(a.now() + 60_000);
        b.set_now(a.now());
        restore(&mut a, &file);
        pair_anew(&a, &b);
        b.forge(
            "account",
            &account,
            &format!("UPDATE account SET visibility = 'private' WHERE id = '{account}'"),
        );
        let device = if signer == "old" { &old } else { &b.device };
        let at = a.now().checked_add_signed(seconds_after * 1_000).unwrap();
        sign_as(&b, &account, device, at);
        let batch = b.batch_for(&a, &a.hello_for(&b)).unwrap();
        let answer = a.take(&b, &batch).map(|_| ());
        (answer, settings(&a, &account)[0].clone())
    };
    let is_open = (Ok(()), json!("shared_full"));
    assert_eq!(closed_as("old", -30), (Ok(()), json!("private")));
    assert_eq!(closed_as("old", 1), is_open);
    assert_eq!(closed_as("partner", 1), is_open);
}

#[test]
fn ac21_no_change_signed_with_the_old_id_opens_anything_to_the_partner() {
    let opened = [
        "visibility = 'shared_full'",
        "owner_member_id = (SELECT member_id FROM device WHERE is_local = 1)",
        "scope = 'household', owner_member_id = NULL, visibility = 'shared_full'",
    ];
    for (case, sets) in opened.iter().enumerate() {
        for seconds_after in [-30, 1] {
            let (mut a, mut b) = home(&format!("ac21-{case}-{seconds_after}"));
            let account = a.account("Secreta", "shared_full");
            let entry = split_expense(&a, &account, "8000", &a.halves());
            exchange(&a, &b);
            a.tick();
            change(&a, &account, json!({ "visibility": "private" })).unwrap();
            exchange(&a, &b);
            let file = a.backup();
            let old = a.device.clone();
            a.tick();
            a.edit(&entry, json!({ "amount": clp("9000") }));
            exchange(&a, &b);
            a.set_now(a.now() + 60_000);
            b.set_now(a.now());
            restore(&mut a, &file);
            pair_anew(&a, &b);
            // His copy goes with part 2b. Until then he can forge on it.
            let there = format!("SELECT count(*) FROM account WHERE id = '{account}'");
            if b.int(&there) == 1 {
                b.forge(
                    "account",
                    &account,
                    &format!("UPDATE account SET {sets} WHERE id = '{account}'"),
                );
                let at = a.now().checked_add_signed(seconds_after * 1_000).unwrap();
                sign_as(&b, &account, &old, at);
            }
            // It may be refused or left out; what counts is what it changes.
            if let Some(batch) = b.batch_for(&a, &a.hello_for(&b)) {
                let _ = a.take(&b, &batch);
            }
            let now = settings(&a, &account);
            assert_eq!(
                (&now[0], &now[1]),
                (&json!("private"), &json!(a.me())),
                "{sets}"
            );
            a.spend(&account, &food(), "7654321", "RESERVADO");
            assert!(!offered(&a, &b).contains("7654321"), "{sets}");
        }
        // What the old id really changed does come back: the money, not the account.
        let (mut a, b) = home(&format!("ac21-{case}-honest"));
        let account = a.account("Secreta", "private");
        let entry = split_expense(&a, &account, "8000", &a.halves());
        exchange(&a, &b);
        let file = a.backup();
        a.tick();
        a.edit(&entry, json!({ "amount": clp("9000") }));
        exchange(&a, &b);
        restore(&mut a, &file);
        pair_anew(&a, &b);
        exchange(&a, &b);
        assert_eq!(amount(&a, &entry), "9000");
        assert_eq!(settings(&a, &account)[0], "private");
    }
}

/// X-758. The last change before each is a private one.
#[test]
fn ac22_no_hello_after_a_new_identity_has_a_stamp_of_a_private_change() {
    for is_restored in [true, false] {
        let (mut a, b) = home(&format!("ac22-{is_restored}"));
        let account = a.account("Corriente", "shared_full");
        let private = a.account("Secreta", "private");
        a.spend(&account, &food(), "1000", "pan");
        exchange(&a, &b);
        a.tick();
        let secret = a.spend(&private, &food(), "700", "privado");
        let old = a.device.clone();
        if is_restored {
            let file = a.backup();
            restore(&mut a, &file);
        } else {
            new_identity(&mut a, None).unwrap();
        }
        pair_anew(&a, &b);
        let hello = String::from_utf8(a.hello_for(&b)).unwrap();
        assert!(hello.contains(&old), "it says what it has of the old id");
        let stamps = a.lines(&format!(
            "SELECT DISTINCT hlc FROM change_log WHERE entity_id = '{secret}' OR entity_id IN \
             (SELECT id FROM posting WHERE entry_id = '{secret}')"
        ));
        assert!(!stamps.is_empty());
        for stamp in stamps {
            assert!(!hello.contains(&stamp), "{is_restored}");
        }
    }
}

/// DEC-795. She had moved it to a private account, from one of hers or of the household. The backup
/// has it where it was, and Beto's Mac knows only that it left.
#[test]
fn ac44_an_expense_moved_out_of_sight_after_the_backup_is_kept_without_its_account() {
    for scope in ["personal", "household"] {
        let (mut a, b) = home(&format!("ac44-{scope}"));
        let seen = id(&a.ok(
            "account_create",
            json!({ "input": { "name": "Corriente", "kind": "checking", "currency": "CLP",
                "scope": scope, "visibility": "shared_full" } }),
        ));
        let private = a.account("Secreta", "private");
        a.spend(&seen, &food(), "1000", "pan");
        let moved = a.spend(&seen, &food(), "7654321", "RESERVADO");
        exchange(&a, &b);
        assert!(is_live(&b, &moved));
        let file = a.backup();
        a.tick();
        a.edit(&moved, json!({ "accountId": private }));
        exchange(&a, &b);
        assert!(!is_live(&b, &moved));

        restore(&mut a, &file);
        assert_eq!(balance(&a, &seen), "-7655321", "the backup's");
        pair_anew(&a, &b);
        let mut said = String::new();
        for _ in 0..2 {
            push(&b, &a);
            said.push_str(&sent(&a, &b));
        }
        exchange(&a, &b);
        assert!(is_live(&a, &moved), "{scope}");
        assert_eq!(hidden_parts(&a, &moved), 1);
        for mac in [&a, &b] {
            assert_eq!(balance(mac, &seen), "-1000", "{scope}");
        }
        assert_eq!(balance(&a, &private), "0", "it isn't guessed");
        assert!(!is_live(&b, &moved));
        assert!(!said.contains("7654321") && !said.contains("RESERVADO"));
    }
}

// ── Put back by hand ──

/// An older file of `mac` takes the place of the live one, with the app closed.
fn put_back_by_hand(mac: Mac, old: &Path) -> Mac {
    mac.reopened(|live| {
        std::fs::copy(old, live).unwrap();
    })
}
fn copy_by_hand(mac: &Mac) -> PathBuf {
    let old = mac.dir.join("antes.sqlite");
    mac.raw().snapshot_to(&old).unwrap();
    old
}
/// Both calls answer `IdentityReset`, whichever comes first, and nothing is written.
fn assert_must_pair_again(a: &Mac, b: &Mac) {
    let batch = b.batch_for(a, &a.hello_for(b)).expect("something to send");
    assert_refused(b, a, &batch.bytes, &SyncError::IdentityReset);
    let before = a.everything();
    let answer = a.engine.next_batch(&b.peer(), &b.hello_for(a));
    assert_eq!(answer.err(), Some(SyncError::IdentityReset));
    assert_eq!(a.everything(), before);
}

/// F52 of the exchange: the first batch uses a category that this Mac lost.
#[test]
fn ac23_a_file_put_back_by_hand_is_refused_by_either_call() {
    let (mut a, mut b) = home("ac23");
    let account = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    let old = copy_by_hand(&a);
    a.tick();
    let lost = a.category("Mascotas");
    exchange(&a, &b);
    b.set_now(a.now() + 1_000);
    b.spend(&account, &lost, "2000", "alimento");
    a = put_back_by_hand(a, &old);
    assert_must_pair_again(&a, &b);
}

/// F63 of the exchange, by hand: what the batch claimed stops before the change that is missing.
#[test]
fn ac24_a_file_put_back_is_noticed_when_the_exchange_was_cut_short() {
    let (a, mut b) = home("ac24");
    let mut a = a.with_batch_rows(FEW_ROWS);
    let account = a.account("Corriente", "shared_full");
    exchange(&a, &b);
    a.tick();
    for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite", "sal"] {
        a.spend(&account, &food(), "1000", note);
    }
    let old = copy_by_hand(&a);
    a.tick();
    change(&a, &account, json!({ "name": "Nueva" })).unwrap();
    assert!(take_one(&a, &b), "it takes several batches");
    b.set_now(a.now() + 1_000);
    b.category("De Beto");
    a = put_back_by_hand(a, &old);
    assert_eq!(name_of(&a, &account), "Corriente");
    assert_must_pair_again(&a, &b);
}

#[test]
fn ac25_a_new_identity_after_a_file_put_back_loses_neither_side() {
    let (mut a, b) = home("ac25");
    let account = a.account("Corriente", "shared_full");
    let early = a.spend(&account, &food(), "1000", "pan");
    exchange(&a, &b);
    let file = copy_by_hand(&a);
    a.tick();
    let lost = a.spend(&account, &food(), "2000", "se pierde");
    a.edit(&early, json!({ "description": "pan integral" }));
    exchange(&a, &b);
    let old = a.device.clone();
    let now = a.now();
    a = put_back_by_hand(a, &file);
    a.set_now(now + 1_000);
    let new = a.spend(&account, &food(), "3000", "nuevo");
    let answer = a.engine.next_batch(&b.peer(), &b.hello_for(&a));
    assert_eq!(answer.err(), Some(SyncError::IdentityReset));

    let given = new_identity(&mut a, None).unwrap();
    assert_eq!(given, a.device);
    assert_ne!(given, old);
    assert_eq!(trusted(&a), 0);
    pair_anew(&a, &b);
    exchange(&a, &b);
    for mac in [&a, &b] {
        assert!(is_live(mac, &lost) && is_live(mac, &new));
        assert_eq!(get(mac, &early)["description"], "pan integral");
    }
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn ac26_an_id_that_is_known_or_is_no_id_is_refused() {
    let (mut a, b) = home("ac26");
    let (in_positions, in_the_log) = (fresh_id(1), fresh_id(2));
    a.exec(&format!(
        "INSERT INTO peer_state (origin_device_id, max_hlc) VALUES ('{in_positions}', 1); \
         INSERT INTO change_log (change_id, hlc, device_id, entity, entity_id, op, fields_json, \
             visibility, applied_at) \
         VALUES ('inventado', 1, '{in_the_log}', 'category', '{}', 'upsert', '{{}}', 'household', \
             '{LATER}')",
        food()
    ));
    let known = [a.device.clone(), b.device.clone(), in_positions, in_the_log]
        .map(|id| (id, ErrorCode::Conflict));
    let upper = fresh_id(3).to_uppercase();
    let no_ids = ["", "no-es-un-id", &upper].map(|id| (id.to_owned(), ErrorCode::Validation));
    let (before, files) = (a.everything(), copies(&a));
    for (id, expected) in known.into_iter().chain(no_ids) {
        assert_eq!(
            code_of(new_identity(&mut a, Some(&id))),
            Some(expected),
            "{id}"
        );
        assert_eq!(code_of(replace(&mut a, &id)), Some(expected), "{id}");
        assert_eq!(a.everything(), before, "{id}");
        assert_eq!(copies(&a), files, "{id}");
    }
    let id = fresh_id(4);
    assert_eq!(new_identity(&mut a, Some(&id)).unwrap(), id);
    assert_eq!(a.device, id);
}

// ── Joining ──

#[test]
fn ac27_an_empty_mac_joins_and_gets_everything_once() {
    let a = first_mac("ac27");
    let account = a.account("Corriente", "shared_full");
    a.spend(&account, &food(), "1000", "pan");
    a.account("Secreta", "private");
    let mut b = Mac::new("ac27", 2);
    replace(&mut b, &fresh_id(1)).unwrap();
    assert_eq!(b.device, fresh_id(1));
    pair_joining(&a, &b);
    take_one(&a, &b);
    assert_eq!(b.int("SELECT count(*) FROM household"), 1);
    assert_eq!(b.int("SELECT count(*) FROM member"), 2);
    push(&a, &b);
    finish_join(&a, &b);
    exchange(&a, &b);
    assert_eq!(a.shared(), b.shared());
    let defaults = "SELECT seed_key, count(*) FROM category WHERE seed_key IS NOT NULL \
                    GROUP BY seed_key ORDER BY seed_key";
    assert_eq!(b.lines(defaults), a.lines(defaults));
    assert!(b.lines(defaults).iter().all(|line| line.ends_with("|1")));
    assert_eq!(
        b.int("SELECT count(*) FROM account WHERE name = 'Secreta'"),
        0
    );
}

#[test]
fn ac28_a_replaced_mac_has_nothing_left_and_joins_as_an_empty_one() {
    let a = first_mac("ac28");
    let mut b = other_household("ac28");
    // It was paired once, had synced and was marked.
    let earlier = Mac::new("ac28-earlier", 7);
    trust(&b, &earlier, None);
    b.engine.mark_join_final(&earlier.peer()).unwrap();
    b.engine
        .next_batch(&earlier.peer(), &earlier_hello(&earlier, &b))
        .unwrap();
    let had = ledger(&b);

    let copy = replace(&mut b, &fresh_id(1)).unwrap();
    assert_eq!(ledger(&b), ledger(&Mac::new("ac28-new", 8)));
    assert_eq!(b.lines("SELECT id FROM device"), [fresh_id(1)]);
    assert_eq!(b.int("SELECT count(*) FROM peer_state"), 0);
    let kept = b.lines("SELECT key || value FROM local_setting").join(" ");
    for gone in ["join_final", "sync.sent", earlier.device.as_str()] {
        assert!(!kept.contains(gone), "{kept}");
    }
    let saved = Store::open(&b.dir.join(&copy)).unwrap();
    let count = "SELECT count(*) FROM journal_entry WHERE description = 'de antes'";
    let entries: i64 = saved
        .connection()
        .query_row(count, [], |r| r.get(0))
        .unwrap();
    assert_eq!(entries, 1);
    drop(saved);
    assert!(had.iter().any(|line| line.contains("de antes")));

    pair_joining(&a, &b);
    push(&a, &b);
    finish_join(&a, &b);
    exchange(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

/// The hello of a Mac with no household, which trusts `other`.
fn earlier_hello(mac: &Mac, other: &Mac) -> Vec<u8> {
    trust(mac, other, None);
    mac.hello_for(other)
}

/// X-737, promised to M8. Both are Ana's until the second one's data is replaced.
#[test]
fn ac29_a_backup_restored_beside_its_original_joins_it_once_replaced() {
    let a = first_mac("ac29");
    let account = a.account("Corriente", "shared_full");
    a.spend(&account, &food(), "1000", "pan");
    let file = a.backup();
    let mut b = Mac::new("ac29", 2);
    restore(&mut b, &file);
    assert_ne!(b.device, a.device);
    assert_eq!(b.me(), a.me());
    replace(&mut b, &fresh_id(1)).unwrap();
    pair_joining(&a, &b);
    push(&a, &b);
    finish_join(&a, &b);
    exchange(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn ac30_a_replaced_mac_that_closed_too_soon_can_be_put_back() {
    let mut b = other_household("ac30");
    let (device, before) = (b.device.clone(), b.everything());
    assert_eq!(joining(&b), None);
    let copy = replace(&mut b, &fresh_id(1)).unwrap();
    // The app crashed before it saved the other Mac.
    b = b.reopened(|_| {});
    assert_eq!(b.device, fresh_id(1));
    assert_eq!(joining(&b), Some(copy));
    put_back(&mut b).unwrap();
    assert_eq!(b.device, device);
    assert_eq!(b.everything(), before);
    assert_eq!(joining(&b), None);
}

#[test]
fn ac31_a_join_cancelled_halfway_leaves_everything_as_it_was() {
    let a = first_mac("ac31").with_batch_rows(FEW_ROWS);
    let account = a.account("Corriente", "shared_full");
    for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite", "sal"] {
        a.spend(&account, &food(), "1000", note);
    }
    let mut b = other_household("ac31");
    let before = b.everything();
    replace(&mut b, &fresh_id(1)).unwrap();
    pair_joining(&a, &b);
    assert!(take_one(&a, &b), "it takes several batches");
    put_back(&mut b).unwrap();
    assert_eq!(b.everything(), before);
    forget(&a, &fresh_id(1)).unwrap();

    replace(&mut b, &fresh_id(2)).unwrap();
    pair_joining(&a, &b);
    push(&a, &b);
    finish_join(&a, &b);
    exchange(&a, &b);
    assert_eq!(a.shared(), b.shared());
}

#[test]
fn ac32_cancelled_tries_remove_none_of_the_persons_own_copies() {
    let mut b = other_household("ac32");
    let file = b.backup();
    for _ in 0..3 {
        restore(&mut b, &file);
    }
    let own = copies(&b);
    assert_eq!(own.len(), 3);
    for n in 1..=3 {
        replace(&mut b, &fresh_id(n)).unwrap();
        assert!(copies(&b).is_superset(&own), "try {n}");
        put_back(&mut b).unwrap();
        assert_eq!(copies(&b), own, "try {n}");
    }
}

/// The data folder can't be written, so each call fails before it changes anything. What a crash
/// leaves between two steps is one of the two files: the test above and the next ones open both.
#[test]
fn ac33_a_failure_leaves_the_earlier_file_or_one_that_can_be_put_back() {
    let mut b = other_household("ac33");
    let (device, before) = (b.device.clone(), b.everything());
    assert!(
        with_locked_folder(&mut b, |b| b
            .app
            .lock()
            .unwrap()
            .replace_with_empty(&fresh_id(1)))
        .is_err()
    );
    b = b.reopened(|_| {});
    assert_eq!(b.everything(), before);
    assert_eq!(joining(&b), None);

    let copy = replace(&mut b, &fresh_id(1)).unwrap();
    assert!(with_locked_folder(&mut b, |b| b.app.lock().unwrap().put_back()).is_err());
    b = b.reopened(|_| {});
    assert_eq!(joining(&b), Some(copy));
    put_back(&mut b).unwrap();
    assert_eq!(b.device, device);
    assert_eq!(b.everything(), before);
}

#[test]
fn ac34_put_back_can_be_repeated_and_needs_its_copy() {
    let mut b = other_household("ac34");
    let before = b.everything();
    put_back(&mut b).unwrap();
    assert_eq!(b.everything(), before, "no join in progress");
    replace(&mut b, &fresh_id(1)).unwrap();
    for _ in 0..2 {
        put_back(&mut b).unwrap();
        assert_eq!(b.everything(), before);
    }

    let copy = replace(&mut b, &fresh_id(2)).unwrap();
    let (at, aside) = (b.dir.join(&copy), b.dir.join("aparte.sqlite"));
    std::fs::rename(&at, &aside).unwrap();
    let replaced = b.everything();
    for is_damaged in [false, true] {
        if is_damaged {
            std::fs::write(&at, "esto no es una base de datos").unwrap();
        }
        assert!(put_back(&mut b).is_err(), "{is_damaged}");
        assert_eq!(b.everything(), replaced);
        assert_eq!(joining(&b), Some(copy.clone()));
    }
    std::fs::rename(&aside, &at).unwrap();
    put_back(&mut b).unwrap();
    assert_eq!(b.everything(), before);
}

#[test]
fn ac35_put_back_takes_the_copy_of_this_join() {
    let mut b = other_household("ac35");
    let before = b.everything();
    let copy = replace(&mut b, &fresh_id(1)).unwrap();
    let stranger = first_mac("ac35-stranger");
    let newer = format!("{PRE_RESTORE}99990101T000000000Z.sqlite");
    assert!(newer > copy);
    stranger.raw().snapshot_to(&b.dir.join(&newer)).unwrap();
    put_back(&mut b).unwrap();
    assert_eq!(b.everything(), before);
    assert_eq!(copies(&b), BTreeSet::from([newer]));
}

#[test]
fn ac36_a_joining_mac_isnt_replaced_again() {
    let mut b = other_household("ac36");
    let before = b.everything();
    let copy = replace(&mut b, &fresh_id(1)).unwrap();
    let (replaced, files) = (b.everything(), copies(&b));
    assert_eq!(
        code_of(replace(&mut b, &fresh_id(2))),
        Some(ErrorCode::Conflict)
    );
    assert_eq!((b.everything(), copies(&b)), (replaced, files));
    assert_eq!(joining(&b), Some(copy));
    put_back(&mut b).unwrap();
    assert_eq!(b.everything(), before);
}

/// N-806: the member is written as the Mac commits to staying.
#[test]
fn ac37_a_join_that_has_ended_cant_be_put_back() {
    let a = first_mac("ac37");
    let mut b = other_household("ac37");
    let copy = replace(&mut b, &fresh_id(1)).unwrap();
    pair_joining(&a, &b);
    push(&a, &b);
    assert_eq!(joining(&b), Some(copy));
    finish_join(&a, &b);
    assert_eq!(joining(&b), None);
    let joined = b.everything();
    assert_eq!(code_of(put_back(&mut b)), Some(ErrorCode::Conflict));
    assert_eq!(b.everything(), joined);
}

#[test]
fn ac38_a_restored_backup_isnt_joining() {
    let mut b = other_household("ac38");
    let file = b.backup();
    replace(&mut b, &fresh_id(1)).unwrap();
    assert!(joining(&b).is_some());
    restore(&mut b, &file);
    assert_eq!(joining(&b), None);
    assert_ne!(b.device, fresh_id(1));
}

/// X-763: without its copy there is no way back, so there has to be one ahead.
#[test]
fn ac39_a_joining_mac_whose_copy_is_gone_takes_a_new_identity_and_finishes() {
    for is_damaged in [false, true] {
        let test = format!("ac39-{is_damaged}");
        let a = first_mac(&test).with_batch_rows(FEW_ROWS);
        let account = a.account("Corriente", "shared_full");
        for note in ["pan", "leche", "queso", "fruta", "arroz", "aceite", "sal"] {
            a.spend(&account, &food(), "1000", note);
        }
        let mut b = other_household(&test);
        let copy = replace(&mut b, &fresh_id(1)).unwrap();
        pair_joining(&a, &b);
        assert!(take_one(&a, &b), "it takes several batches");
        if is_damaged {
            std::fs::write(b.dir.join(&copy), "esto no es una base de datos").unwrap();
        } else {
            std::fs::remove_file(b.dir.join(&copy)).unwrap();
        }
        assert!(put_back(&mut b).is_err());

        let id = new_identity(&mut b, Some(&fresh_id(2))).unwrap();
        assert_eq!((id.as_str(), trusted(&b)), (fresh_id(2).as_str(), 0));
        assert_eq!(joining(&b), Some(copy));
        forget(&a, &fresh_id(1)).unwrap();
        pair_joining(&a, &b);
        push(&a, &b);
        finish_join(&a, &b);
        exchange(&a, &b);
        assert_eq!(joining(&b), None);
        assert_eq!(a.shared(), b.shared());
    }
}

/// Nothing outside the log of changes, their stamps and what this Mac holds names the forgotten id.
#[test]
fn ac40_a_cancelled_mac_is_forgotten_and_one_that_joined_isnt() {
    let a = first_mac("ac40");
    let account = a.account("Corriente", "shared_full");
    a.spend(&account, &food(), "1000", "pan");
    let mut b = Mac::new("ac40", 2);
    replace(&mut b, &fresh_id(1)).unwrap();
    pair_joining(&a, &b);
    push(&a, &b);
    let id = b.device.clone();
    a.exec(&format!(
        "INSERT INTO peer_state (origin_device_id, max_hlc) VALUES ('{id}', 1) \
         ON CONFLICT DO NOTHING"
    ));
    let held = |a: &Mac| {
        a.lines(&format!(
            "SELECT max_hlc FROM peer_state WHERE origin_device_id = '{id}'"
        ))
    };
    let holds = held(&a);
    forget(&a, &id).unwrap();
    assert_eq!(a.engine.hello(&b.peer()), Err(SyncError::UnknownPeer));
    assert_eq!(held(&a), holds);
    let forgotten = a.everything();
    let of_changes = ["change_log: ", "field_clock: ", "peer_state: "];
    let named: Vec<&String> = forgotten
        .iter()
        .filter(|line| line.contains(&id) && !of_changes.iter().any(|t| line.starts_with(t)))
        .collect();
    assert_eq!(named, Vec::<&String>::new());
    forget(&a, &id).unwrap();
    assert_eq!(a.everything(), forgotten);

    let mut c = Mac::new("ac40", 3);
    replace(&mut c, &fresh_id(2)).unwrap();
    pair_joining(&a, &c);
    push(&a, &c);
    finish_join(&a, &c);
    a.engine.mark_join_final(&c.peer()).unwrap();
    let joined = a.everything();
    assert_eq!(code_of(forget(&a, &c.device)), Some(ErrorCode::Conflict));
    assert_eq!(a.everything(), joined);
}

// ── Always ──

#[test]
fn ac42_no_name_amount_or_path_is_logged_or_in_an_error() {
    let mut errors = Vec::new();
    let mut folders = Vec::new();
    let ids = [fresh_id(1), fresh_id(2), fresh_id(3)];
    let log = info_log("restored-info-capture", || {
        let a = first_mac("ac42");
        let account = a.account("RESERVADO cuenta", "shared_full");
        a.spend(&account, &food(), "7654321", "RESERVADO gasto");
        let mut b = other_household("ac42");
        b.account("RESERVADO de antes", "private");
        folders.extend([&a, &b].map(|m| m.dir.display().to_string()));
        let copy = replace(&mut b, &ids[0]).unwrap();
        errors.push(replace(&mut b, &ids[1]).unwrap_err());
        put_back(&mut b).unwrap();
        errors.push(new_identity(&mut b, Some("RESERVADO")).unwrap_err());
        new_identity(&mut b, Some(&ids[1])).unwrap();
        let second = replace(&mut b, &ids[2]).unwrap();
        assert_ne!(second, copy);
        pair_joining(&a, &b);
        push(&a, &b);
        std::fs::remove_file(b.dir.join(&second)).unwrap();
        errors.push(put_back(&mut b).unwrap_err());
        forget(&a, &ids[2]).unwrap();
        let file = a.backup();
        a.restore(&file);
    });
    // Each new identity, replacement and forgotten Mac can be found by its id.
    for id in &ids {
        assert!(log.contains(id.as_str()), "{id} is not in: {log}");
    }
    let told = errors.iter().map(|e| format!("{e} {e:?}")).chain([log]);
    for text in told {
        assert!(
            !text.contains("RESERVADO") && !text.contains("765432"),
            "{text}"
        );
        assert!(!folders.iter().any(|f| text.contains(f.as_str())), "{text}");
    }
}

/// One thing that happens on Ana's Mac or on Beto's. Each changes only the money it entered.
#[derive(Clone, Debug)]
enum Event {
    Spend {
        on: usize,
        amount: u32,
    },
    SpendPrivate {
        on: usize,
        amount: u32,
    },
    Correct {
        on: usize,
        entry: usize,
        amount: u32,
    },
    Delete {
        on: usize,
        entry: usize,
    },
    Rename {
        on: usize,
    },
    Backup {
        on: usize,
    },
    Restore {
        on: usize,
    },
    /// `batches` of one direction only: the exchange is cut there.
    Exchange {
        from: usize,
        batches: usize,
    },
}

fn events() -> impl Strategy<Value = Vec<Event>> {
    let on = 0..2_usize;
    let amount = 1..9_000_000_u32;
    let event = prop_oneof![
        3 => (on.clone(), amount.clone()).prop_map(|(on, amount)| Event::Spend { on, amount }),
        3 => (on.clone(), amount.clone())
            .prop_map(|(on, amount)| Event::SpendPrivate { on, amount }),
        3 => (on.clone(), 0..20_usize, amount)
            .prop_map(|(on, entry, amount)| Event::Correct { on, entry, amount }),
        2 => (on.clone(), 0..20_usize).prop_map(|(on, entry)| Event::Delete { on, entry }),
        1 => on.clone().prop_map(|on| Event::Rename { on }),
        2 => on.clone().prop_map(|on| Event::Backup { on }),
        2 => on.clone().prop_map(|on| Event::Restore { on }),
        4 => (on, 1..4_usize).prop_map(|(from, batches)| Event::Exchange { from, batches }),
    ];
    prop::collection::vec(event, 1..30)
}

/// The deleted entries of a Mac, with their parts.
fn deleted(mac: &Mac) -> BTreeSet<String> {
    let gone = "SELECT id FROM journal_entry WHERE deleted = 1";
    let ids = mac.lines(&format!(
        "{gone} UNION SELECT id FROM posting WHERE entry_id IN ({gone}) \
         UNION SELECT id FROM entry_share WHERE entry_id IN ({gone})"
    ));
    ids.into_iter().collect()
}

/// Everything here is shared, so both copies end with the same rows, whatever was restored. An
/// expense whose account a restore lost keeps that part hidden, which the comparison allows. A
/// deleted entry that one Mac never had may be on the other only (DEC-785): it is alive on none.
/// The wider simulation gets these steps when it is built on the finished exchange.
#[test]
fn ac43_random_edits_exchanges_and_restores_end_with_both_copies_equal() {
    let config = Config {
        cases: 24,
        source_file: Some(file!()),
        ..Config::default()
    };
    let restored = std::cell::Cell::new(0);
    TestRunner::new(config)
        .run(&events(), |events| {
            let (a, b) = home("ac43");
            let mut macs = [a.with_batch_rows(FEW_ROWS), b.with_batch_rows(FEW_ROWS)];
            let open = macs
                .each_ref()
                .map(|m| m.account("Corriente", "shared_full"));
            let private = macs.each_ref().map(|m| m.account("Secreta", "private"));
            exchange(&macs[0], &macs[1]);
            let mut files = macs.each_ref().map(Mac::backup);
            let mut names = 0;
            for event in &events {
                let now = macs[0].now() + 1_000;
                for mac in &mut macs {
                    mac.set_now(now);
                }
                match event {
                    Event::Spend { on, amount } => {
                        macs[*on].spend(&open[*on], &food(), &amount.to_string(), "compra");
                    }
                    Event::SpendPrivate { on, amount } => {
                        let mac = &macs[*on];
                        // An even amount, so that both halves are the same.
                        let amount = (amount * 2).to_string();
                        split_expense(mac, &private[*on], &amount, &mac.halves());
                    }
                    Event::Correct { on, entry, amount } => {
                        if let Some(id) = entered_on(&macs[*on], *entry) {
                            let amount = (amount * 2).to_string();
                            macs[*on].edit(&id, json!({ "amount": clp(&amount) }));
                        }
                    }
                    Event::Delete { on, entry } => {
                        if let Some(id) = entered_on(&macs[*on], *entry) {
                            macs[*on].delete(&id);
                        }
                    }
                    Event::Rename { on } => {
                        names += 1;
                        let name = json!({ "name": format!("Corriente {names}") });
                        change(&macs[*on], &open[*on], name).unwrap();
                    }
                    Event::Backup { on } => files[*on] = macs[*on].backup(),
                    Event::Restore { on } => {
                        restore(&mut macs[*on], &files[*on]);
                        pair_anew(&macs[0], &macs[1]);
                        restored.set(restored.get() + 1);
                    }
                    Event::Exchange { from, batches } => {
                        let (from, to) = (&macs[*from], &macs[1 - from]);
                        for _ in 0..*batches {
                            let Some(batch) = from.batch_for(to, &to.hello_for(from)) else {
                                break;
                            };
                            to.take(from, &batch).unwrap();
                        }
                    }
                }
            }
            exchange(&macs[0], &macs[1]);
            let gone: BTreeSet<String> = macs.iter().flat_map(deleted).collect();
            let [ours, theirs] = macs.each_ref().map(|mac| {
                assert!(!gone.iter().any(|id| is_live(mac, id)));
                let mut rows = mac.shared();
                rows.retain(|line| !line.split(['|', ' ']).any(|word| gone.contains(word)));
                rows
            });
            prop_assert_eq!(ours, theirs);
            prop_assert_eq!(balances_between(&macs[0]), balances_between(&macs[1]));
            for mac in &macs {
                prop_assert_eq!(mac.broken(), Vec::<String>::new());
            }
            Ok(())
        })
        .unwrap();
    assert!(restored.get() > 0, "no case restored anything");
}

/// A live expense on an account of this Mac's member that is known here: only that Mac changes it.
fn entered_on(mac: &Mac, at: usize) -> Option<String> {
    let ids = mac.lines(&format!(
        "SELECT DISTINCT e.id FROM journal_entry e JOIN posting p ON p.entry_id = e.id \
         JOIN account a ON a.id = p.account_id \
         WHERE e.deleted = 0 AND p.deleted = 0 AND a.owner_member_id = '{}' ORDER BY e.id",
        mac.me()
    ));
    (!ids.is_empty()).then(|| ids[at % ids.len()].clone())
}
