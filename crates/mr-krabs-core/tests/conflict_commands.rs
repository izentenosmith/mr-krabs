//! Acceptance tests for M7 slice 7: conflicts listed and resolved through commands (REQ-715). One
//! test per criterion of the build plan, through `sync_conflicts` and `sync_conflict_resolve` on
//! real database files, with real exchanges between two Macs. Names and amounts are synthetic.
//!
//! Written before the code and against slice 6's patch: not compiled yet.

use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::{ApiError, ErrorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "sync_exchange/mac.rs"]
mod mac;

use mac::{Mac, T0, couple, delivery, food, push};

// ── Helpers ──

const NOBODY: &str = "0190d000-0000-7000-8000-0000000000ee";

/// Two paired Macs, Ana's and Beto's, each knowing whose the other one is.
fn home(test: &str) -> (Mac, Mac) {
    let (a, b) = couple(&format!("cc-{test}"));
    for (mac, other) in [(&a, &b), (&b, &a)] {
        mac.exec(&format!(
            "UPDATE device SET member_id = '{}' WHERE is_local = 0",
            other.me()
        ));
    }
    (a, b)
}

/// Exchanges until neither has anything left.
fn exchange(a: &Mac, b: &Mac) {
    for _ in 0..6 {
        if push(a, b) + push(b, a) == 0 {
            return;
        }
    }
    panic!("the copies never finish");
}

/// A minute passes on both, which then show the same time.
fn later(a: &mut Mac, b: &mut Mac) {
    let now = a.now().max(b.now()) + 60_000;
    a.set_now(now);
    b.set_now(now);
}

fn clp(amount: &str) -> Value {
    json!({ "amount": { "amount": amount, "currency": "CLP" } })
}
/// The amount, half each.
fn halved(mac: &Mac, amount: &str) -> Value {
    json!({ "amount": clp(amount)["amount"], "split": mac.halves() })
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
/// The amount as the transaction list gives it, signed.
fn listed_amount(mac: &Mac, id: &str) -> Value {
    let page = mac.ok("tx_list", json!({ "query": { "view": "combined" } }));
    let rows = page["items"].as_array().unwrap().clone();
    let row = rows.into_iter().find(|r| r["id"] == json!(id)).unwrap();
    row["amount"].clone()
}

// The commands

fn listed(mac: &Mac) -> Vec<Value> {
    let answer = mac.ok("sync_conflicts", json!({}));
    let conflicts = answer["conflicts"].as_array().unwrap().clone();
    assert_eq!(answer["count"], json!(conflicts.len()));
    conflicts
}
fn only(mac: &Mac) -> Value {
    let mut all = listed(mac);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}
/// The one about this transaction.
fn about(mac: &Mac, entry: &str) -> Value {
    let all = listed(mac).into_iter();
    let mut found: Vec<Value> = all
        .filter(|c| c["content"]["entry"]["id"] == json!(entry))
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}
fn to(conflict: &Value, choice: &str) -> Value {
    json!({ "id": conflict["id"], "token": conflict["token"], "choice": choice })
}
fn try_resolve(mac: &Mac, answers: &[Value]) -> Result<Value, ApiError> {
    let input = json!({ "answers": answers });
    mac.call("sync_conflict_resolve", json!({ "input": input }))
}
fn resolve(mac: &Mac, answers: &[Value]) -> Value {
    try_resolve(mac, answers).unwrap()
}
fn counts(resolved: u32, already: u32, changed: u32, not_possible: u32) -> Value {
    json!({ "resolved": resolved, "alreadyResolved": already, "changed": changed,
            "notPossible": not_possible })
}
/// Makes this choice in the only conflict.
fn choose(mac: &Mac, choice: &str) {
    assert_eq!(resolve(mac, &[to(&only(mac), choice)]), counts(1, 0, 0, 0));
}

fn rows(conflict: &Value) -> Vec<Value> {
    conflict["content"]["rows"].as_array().unwrap().clone()
}
fn fields(conflict: &Value) -> Vec<String> {
    let field = |r: &Value| r["field"].as_str().unwrap().to_owned();
    rows(conflict).iter().map(field).collect()
}
fn row(conflict: &Value, field: &str) -> Value {
    let mut all = rows(conflict).into_iter();
    all.find(|r| r["field"] == json!(field))
        .unwrap_or_else(|| panic!("no row {field}: {conflict}"))
}
/// The amounts in force and of the other version, signed.
fn amounts(conflict: &Value) -> (Value, Value) {
    let row = row(conflict, "amount");
    let minor = |side: &str| row[side]["amount"]["minor"].clone();
    (minor("inForce"), minor("other"))
}
fn is_possible(conflict: &Value, choice: &str) -> bool {
    conflict[choice] == json!({ "type": "available" })
}

/// Nothing left on either, and both hold the same.
fn assert_settled(a: &Mac, b: &Mac) {
    for mac in [a, b] {
        assert_eq!(listed(mac), Vec::<Value>::new());
    }
    assert_eq!(a.shared(), b.shared());
}

// Conflicts

/// An expense of 1.000 on Ana's account, which both see. In sync.
fn spent(a: &mut Mac, b: &mut Mac, description: &str) -> String {
    let account = a.account(&format!("Cuenta de {description}"), "shared_full");
    let entry = a.spend(&account, &food(), "1000", description);
    exchange(a, b);
    later(a, b);
    entry
}
/// Ana made it 2.000, and Beto 3.000 a second later: his holds. In sync since.
fn money_conflict(a: &mut Mac, b: &mut Mac, description: &str) -> String {
    let entry = spent(a, b, description);
    a.edit(&entry, clp("2000"));
    b.tick();
    b.edit(&entry, clp("3000"));
    exchange(a, b);
    later(a, b);
    entry
}
/// Ana deleted it, and Beto made it 2.000. In sync since.
fn deleted_edit(a: &mut Mac, b: &mut Mac, description: &str) -> String {
    let entry = spent(a, b, description);
    a.delete(&entry);
    b.tick();
    b.edit(&entry, clp("2000"));
    exchange(a, b);
    later(a, b);
    entry
}
/// Ana deleted it and undid that, and Beto deleted it in between. In sync since.
fn lost_deletion(a: &mut Mac, b: &mut Mac, description: &str) -> String {
    let entry = spent(a, b, description);
    a.delete(&entry);
    b.tick();
    b.delete(&entry);
    later(a, b);
    a.ok("tx_restore", json!({ "id": entry }));
    exchange(a, b);
    later(a, b);
    entry
}
/// 6.000 half each on an account of Ana's. Beto made it 8.000, and she hid the account before
/// hearing of that: hers holds. In sync since.
fn on_a_hidden_account(a: &mut Mac, b: &mut Mac, description: &str) -> String {
    let entry = spent(a, b, description);
    a.edit(&entry, halved(a, "6000"));
    exchange(a, b);
    later(a, b);
    b.edit(&entry, halved(b, "8000"));
    a.tick();
    let account = tx(a, &entry)["accountId"].as_str().unwrap().to_owned();
    set_account(a, &account, json!({ "visibility": "private" }));
    exchange(a, b);
    later(a, b);
    entry
}
/// Ana shared 6.000 with a friend, who paid their part back. Beto made it 8.000 without knowing.
/// Answers the transaction and the repayment. In sync since.
fn repaid(a: &mut Mac, b: &mut Mac, description: &str) -> (String, String) {
    let entry = spent(a, b, description);
    a.edit(&entry, clp("6000"));
    exchange(a, b);
    later(a, b);
    a.edit(&entry, json!({ "split": a.with_a_friend() }));
    let now = tx(a, &entry);
    let shares = now["split"]["shares"].as_array().unwrap().clone();
    let mut shares = shares.into_iter();
    let share = shares.find(|s| s["participantId"].is_string()).unwrap();
    let input = json!({ "participantId": share["participantId"], "shareIds": [share["id"]],
                        "toAccountId": now["accountId"], "date": "2026-11-25" });
    let paid = a.ok("reimbursement_create", json!({ "input": input }));
    b.tick();
    b.edit(&entry, clp("8000"));
    exchange(a, b);
    later(a, b);
    (entry, paid["id"].as_str().unwrap().to_owned())
}

/// Saves an account again with these fields changed.
fn set_account(mac: &Mac, account: &str, changes: Value) {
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

// ── Resolving, and the other Mac ──

#[test]
fn an_amount_changed_on_both_is_listed_and_resolved_on_both_macs() {
    for is_on_first in [true, false] {
        let (mut a, mut b) = home(&format!("tracer-{is_on_first}"));
        let entry = money_conflict(&mut a, &mut b, "pan");
        for mac in [&a, &b] {
            let conflict = only(mac);
            assert_eq!(conflict["content"]["type"], "entryMoney");
            assert_eq!(conflict["content"]["entry"]["id"], json!(entry));
            assert_eq!(amounts(&conflict), (json!("-3000"), json!("-2000")));
            assert!(is_possible(&conflict, "keep") && is_possible(&conflict, "change"));
        }
        choose(if is_on_first { &a } else { &b }, "change");
        exchange(&a, &b);
        assert_settled(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), "2000");
        }
    }
}

#[test]
fn keeping_the_money_in_force_changes_no_value_and_closes_it_on_both() {
    for is_on_first in [true, false] {
        let (mut a, mut b) = home(&format!("keep-{is_on_first}"));
        let entry = money_conflict(&mut a, &mut b, "pan");
        let before = tx(&a, &entry);
        choose(if is_on_first { &a } else { &b }, "keep");
        exchange(&a, &b);
        assert_settled(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(tx(mac, &entry), before);
        }
    }
}

#[test]
fn an_edit_against_a_deletion_can_come_back_or_stay_deleted_on_both() {
    for choice in ["change", "keep"] {
        let (mut a, mut b) = home(&format!("deleted-{choice}"));
        let entry = deleted_edit(&mut a, &mut b, "pan");
        for mac in [&a, &b] {
            let conflict = only(mac);
            assert_eq!(conflict["content"]["type"], "editVsDelete");
            assert_eq!(conflict["content"]["deleted"], "inForce");
            for row in rows(&conflict) {
                assert_eq!(
                    (&row["inForce"], &row["differs"]),
                    (&Value::Null, &json!(false))
                );
                assert!(!row["other"].is_null(), "an empty row: {row}");
            }
            let shown = ["amount", "account", "category", "date", "description"];
            assert_eq!(fields(&conflict), shown);
            assert_eq!(amounts(&conflict).1, json!("-2000"));
        }
        choose(&a, choice);
        exchange(&a, &b);
        assert_settled(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(is_deleted(mac, &entry), choice == "keep");
            if choice == "change" {
                assert_eq!(amount(mac, &entry), "2000");
            }
        }
    }
}

#[test]
fn a_deletion_that_lost_to_a_restore_can_be_chosen() {
    for choice in ["change", "keep"] {
        let (mut a, mut b) = home(&format!("undone-{choice}"));
        let entry = lost_deletion(&mut a, &mut b, "pan");
        for mac in [&a, &b] {
            let conflict = only(mac);
            assert_eq!(conflict["content"]["type"], "editVsDelete");
            assert_eq!(conflict["content"]["deleted"], "other");
            assert_eq!(conflict["content"]["inForce"]["memberId"], json!(a.me()));
            assert_eq!(conflict["content"]["other"]["memberId"], json!(b.me()));
            assert_eq!(amounts(&conflict), (json!("-1000"), Value::Null));
        }
        choose(&b, choice);
        exchange(&a, &b);
        assert_settled(&a, &b);
        for mac in [&a, &b] {
            assert_eq!(is_deleted(mac, &entry), choice == "change");
        }
    }
}

// ── What is shown ──

/// Set in the child process of the test below.
const ZONE_CHILD: &str = "MRK_CONFLICTS_TIME_ZONE";

/// It reruns itself in a child process, whose time zone it can fix.
#[test]
fn each_version_says_who_made_it_and_when_in_this_macs_time() {
    if std::env::var_os(ZONE_CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "each_version_says_who_made_it_and_when_in_this_macs_time",
                "--exact",
                "--test-threads=1",
            ])
            .env(ZONE_CHILD, "1")
            // Chile's, written as a rule: it needs no time zone files.
            .env("TZ", "<-04>4<-03>,M9.1.6/24,M4.1.6/24")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{out}");
        assert!(out.contains("1 passed"), "the child ran no test: {out}");
        return;
    }
    let (mut a, mut b) = home("zone");
    // 02:59 and 03:00 UTC in January, three hours behind; 03:30 and 04:00 in June, four.
    let day = |of_ana: u64, of_beto: u64, theirs: [&str; 2], his: [&str; 2]| {
        (T0 + of_ana, T0 + of_beto, theirs, his)
    };
    for (i, (of_ana, of_beto, lost, holds)) in [
        day(
            68_340_000,
            68_400_000,
            ["2027-01-15", "23:59"],
            ["2027-01-16", "00:00"],
        ),
        day(
            13_030_200_000,
            13_032_000_000,
            ["2027-06-14", "23:30"],
            ["2027-06-15", "00:00"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for mac in [&mut a, &mut b] {
            mac.set_now(of_ana - 120_000);
        }
        let entry = spent(&mut a, &mut b, &format!("pan {i}"));
        a.set_now(of_ana);
        a.edit(&entry, clp("2000"));
        b.set_now(of_beto);
        b.edit(&entry, clp("3000"));
        later(&mut a, &mut b);
        exchange(&a, &b);
        for mac in [&a, &b] {
            let content = about(mac, &entry)["content"].clone();
            let made = |by: String, [day, time]: [&str; 2]| json!({ "memberId": by, "day": day, "time": time });
            assert_eq!(content["other"], made(a.me(), lost));
            assert_eq!(content["inForce"], made(b.me(), holds));
        }
    }
}

#[test]
fn amounts_are_signed_as_in_the_list_and_what_differs_comes_first() {
    let (mut a, mut b) = home("rows");
    let entry = spent(&mut a, &mut b, "pan");
    let other = b.account("De Beto", "shared_full");
    exchange(&a, &b);
    a.edit(&entry, clp("2000"));
    b.tick();
    // The same amount on another account.
    b.edit(&entry, json!({ "accountId": other }));
    exchange(&a, &b);
    let income = spent(&mut a, &mut b, "sueldo");
    let account = tx(&a, &income)["accountId"].clone();
    for (mac, amount) in [(&a, "500"), (&b, "700")] {
        let salary = mr_krabs_core::seed::seed_id("income.salary");
        let input = json!({ "type": "income", "accountId": account, "categoryId": salary,
                            "amount": clp(amount)["amount"], "date": "2026-11-05" });
        mac.ok("tx_update", json!({ "id": income, "input": input }));
    }
    later(&mut a, &mut b);
    exchange(&a, &b);

    for mac in [&a, &b] {
        let conflict = about(mac, &entry);
        let in_force = row(&conflict, "amount")["inForce"].clone();
        let expected = json!({ "type": "money", "amount": listed_amount(mac, &entry) });
        assert_eq!(in_force, expected);
        assert_eq!(amounts(&conflict), (json!("-1000"), json!("-2000")));
        let names = |side: &str| row(&conflict, "account")[side].clone();
        assert_eq!(
            names("inForce"),
            json!({ "type": "account", "name": "De Beto" })
        );
        assert_eq!(
            names("other"),
            json!({ "type": "account", "name": "Cuenta de pan" })
        );

        let of_income = about(mac, &income);
        let (in_force, _) = amounts(&of_income);
        assert_eq!(in_force, listed_amount(mac, &income)["minor"]);
        assert!(!in_force.as_str().unwrap().starts_with('-'));
        // Only the amount differs, and it goes before the account.
        let differs = |r: &Value| (r["field"].clone(), r["differs"].clone());
        let all: Vec<_> = rows(&of_income).iter().map(differs).collect();
        let expected = [
            (json!("amount"), json!(true)),
            (json!("account"), json!(false)),
        ];
        assert_eq!(all, expected);
    }
}

#[test]
fn two_types_list_the_type_first_and_the_category_only_when_they_share_none() {
    for (what, has_category) in [("transfer", true), ("income", true), ("refund", false)] {
        let (mut a, mut b) = home(&format!("types-{what}"));
        let entry = spent(&mut a, &mut b, "pan");
        b.edit(&entry, clp("2000"));
        a.tick();
        let account = tx(&a, &entry)["accountId"].clone();
        let mut input = json!({ "type": what, "date": "2026-11-05",
                                "amount": clp("1000")["amount"] });
        match what {
            "transfer" => {
                input["fromAccountId"] = account;
                let savings = mr_krabs_core::seed::seed_id("account.savings");
                input["toAccountId"] = json!(savings);
            }
            "income" => {
                input["accountId"] = account;
                let salary = mr_krabs_core::seed::seed_id("income.salary");
                input["categoryId"] = json!(salary);
            }
            _ => {
                input["accountId"] = account;
                input["categoryId"] = json!(food());
            }
        }
        a.ok("tx_update", json!({ "id": entry, "input": input }));
        exchange(&a, &b);
        for mac in [&a, &b] {
            let conflict = only(mac);
            assert_eq!(fields(&conflict)[0], "type", "{what}");
            let kind = row(&conflict, "type");
            assert_eq!(kind["inForce"], json!({ "type": "kind", "kind": what }));
            assert_eq!(kind["other"], json!({ "type": "kind", "kind": "expense" }));
            assert_eq!(kind["differs"], json!(true));
            let shown = fields(&conflict).contains(&"category".to_owned());
            assert_eq!(shown, has_category, "{what}");
            if what == "transfer" {
                for (field, side) in [
                    ("from", "other"),
                    ("to", "other"),
                    ("account", "inForce"),
                    ("category", "inForce"),
                ] {
                    assert_eq!(row(&conflict, field)[side], Value::Null, "{field}");
                }
                let from = json!({ "type": "account", "name": "Cuenta de pan" });
                assert_eq!(row(&conflict, "from")["inForce"], from);
                assert_eq!(row(&conflict, "account")["other"], from);
                let category = json!({ "type": "category", "name": "Supermercado" });
                assert_eq!(row(&conflict, "category")["other"], category);
            }
        }
        // Between two of the same type the category merged on its own.
        let plain = money_conflict(&mut a, &mut b, "leche");
        assert_eq!(fields(&about(&a, &plain)), ["amount", "account"]);
    }
}

#[test]
fn shares_are_shown_by_person_with_the_friends_who_paid_back() {
    let (mut a, mut b) = home("shares");
    let (entry, _) = repaid(&mut a, &mut b, "cena");
    let plain = money_conflict(&mut a, &mut b, "pan");
    for mac in [&a, &b] {
        let conflict = about(mac, &entry);
        let shares = row(&conflict, "shares");
        assert_eq!(
            (&shares["other"], &shares["differs"]),
            (&Value::Null, &json!(true))
        );
        assert_eq!(shares["inForce"]["type"], "shares");
        let people = shares["inForce"]["shares"].as_array().unwrap().clone();
        let shown = |s: &Value| {
            let minor = s["amount"]["minor"].clone();
            (
                s["memberId"].clone(),
                s["friend"].clone(),
                minor,
                s["isRepaid"].clone(),
            )
        };
        let shown: Vec<_> = people.iter().map(shown).collect();
        let (half, no, yes) = (json!("3000"), json!(false), json!(true));
        let of_ana = (json!(a.me()), Value::Null, half.clone(), no);
        let of_friend = (Value::Null, json!("Amiga Prueba"), half, yes);
        assert_eq!(shown, [of_ana, of_friend]);
        assert!(!fields(&about(mac, &plain)).contains(&"shares".to_owned()));
    }
}

#[test]
fn money_comes_before_deletions_and_the_newest_first() {
    let (mut a, mut b) = home("order");
    let first_deleted = deleted_edit(&mut a, &mut b, "uno");
    let first_money = money_conflict(&mut a, &mut b, "dos");
    let last_deleted = lost_deletion(&mut a, &mut b, "tres");
    let last_money = money_conflict(&mut a, &mut b, "cuatro");
    let expected = [last_money, first_money, last_deleted, first_deleted];
    for mac in [&a, &b] {
        let entry = |c: &Value| c["content"]["entry"]["id"].as_str().unwrap().to_owned();
        let order: Vec<String> = listed(mac).iter().map(entry).collect();
        assert_eq!(order, expected);
        assert_eq!(mac.ok("sync_conflicts", json!({}))["count"], json!(4));
    }
}

/// 2.000 of Ana and 3.200 of Beto lost, and 3.500 of Ana is in force.
fn two_of_one_entry(a: &mut Mac, b: &mut Mac) -> String {
    let entry = money_conflict(a, b, "pan");
    b.edit(&entry, clp("3200"));
    a.tick();
    a.edit(&entry, clp("3500"));
    exchange(a, b);
    later(a, b);
    entry
}
fn made_by(mac: &Mac, member: &str) -> Value {
    let mut all = listed(mac).into_iter();
    all.find(|c| c["content"]["other"]["memberId"] == json!(member))
        .unwrap()
}

#[test]
fn each_persons_lost_version_is_a_conflict_of_its_own() {
    let (mut a, mut b) = home("two");
    let entry = two_of_one_entry(&mut a, &mut b);
    for mac in [&a, &b] {
        assert_eq!(listed(mac).len(), 2);
        for (person, lost) in [(&a, "-2000"), (&b, "-3200")] {
            let conflict = made_by(mac, &person.me());
            assert_eq!(amounts(&conflict), (json!("-3500"), json!(lost)));
        }
    }
    let of_beto = made_by(&a, &b.me());
    assert_eq!(resolve(&a, &[to(&of_beto, "change")]), counts(1, 0, 0, 0));
    exchange(&a, &b);
    for mac in [&a, &b] {
        assert_eq!(amount(mac, &entry), "3200");
        assert_eq!(amounts(&only(mac)), (json!("-3200"), json!("-2000")));
    }
}

// ── Several, and both Macs ──

#[test]
fn one_call_resolves_several_and_counts_what_it_leaves_alone() {
    let (mut a, mut b) = home("several");
    let open = money_conflict(&mut a, &mut b, "uno");
    let answered = money_conflict(&mut a, &mut b, "dos");
    let changed = money_conflict(&mut a, &mut b, "tres");
    let hidden = on_a_hidden_account(&mut a, &mut b, "cuatro");
    let deleted = deleted_edit(&mut a, &mut b, "cinco");
    let shown = [&open, &answered, &changed, &hidden, &deleted].map(|e| about(&b, e));
    resolve(&a, &[to(&about(&a, &answered), "keep")]);
    a.edit(&changed, json!({ "description": "otra cosa" }));
    exchange(&a, &b);
    later(&mut a, &mut b);

    let left = |mac: &Mac| [&answered, &changed, &hidden].map(|e| tx(mac, e));
    let before = left(&b);
    let answers = shown.map(|c| to(&c, "change"));
    assert_eq!(resolve(&b, &answers), counts(2, 1, 1, 1));
    assert_eq!(left(&b), before);
    assert_eq!(
        (amount(&b, &open), amount(&b, &deleted)),
        ("2000".into(), "2000".into())
    );
    assert!(!is_deleted(&b, &deleted));
    exchange(&a, &b);
    for mac in [&a, &b] {
        assert_eq!(listed(mac).len(), 2);
        about(mac, &changed);
        about(mac, &hidden);
    }
}

#[test]
fn of_two_different_answers_the_later_one_holds_on_both() {
    for is_keep_later in [true, false] {
        let (mut a, mut b) = home(&format!("apart-{is_keep_later}"));
        let entry = money_conflict(&mut a, &mut b, "pan");
        if is_keep_later { &mut a } else { &mut b }.tick();
        choose(&a, "keep");
        choose(&b, "change");
        exchange(&a, &b);
        assert_settled(&a, &b);
        let expected = if is_keep_later { "3000" } else { "2000" };
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), expected);
        }
    }
}

// ── What changed since it was shown ──

#[test]
fn an_answer_about_something_that_changed_since_is_counted_and_writes_nothing() {
    for what in ["description", "amount"] {
        let (mut a, mut b) = home(&format!("changed-{what}"));
        let entry = money_conflict(&mut a, &mut b, "pan");
        let shown = only(&b);
        let change = match what {
            "amount" => clp("4000"),
            _ => json!({ "description": "pan integral" }),
        };
        a.edit(&entry, change);
        exchange(&a, &b);
        later(&mut a, &mut b);
        for choice in ["keep", "change"] {
            let before = b.everything();
            assert_eq!(resolve(&b, &[to(&shown, choice)]), counts(0, 0, 1, 0));
            assert_eq!(b.everything(), before);
        }
        let now = only(&b);
        assert_eq!(now["id"], shown["id"]);
        assert_ne!(now["token"], shown["token"]);
        choose(&b, "change");
        assert_eq!(amount(&b, &entry), "2000");
    }
}

#[test]
fn a_change_that_the_conflict_does_not_show_leaves_the_answer_good() {
    let (mut a, mut b) = home("unshown");
    let entry = money_conflict(&mut a, &mut b, "pan");
    let shown = only(&b);
    a.edit(
        &entry,
        json!({ "memo": "con semillas", "categoryId": delivery() }),
    );
    exchange(&a, &b);
    later(&mut a, &mut b);
    assert_eq!(only(&b)["token"], shown["token"]);
    assert_eq!(resolve(&b, &[to(&shown, "change")]), counts(1, 0, 0, 0));
    let now = tx(&b, &entry);
    assert_eq!(
        (&now["memo"], &now["categoryId"]),
        (&json!("con semillas"), &json!(delivery()))
    );
    assert_eq!(amount(&b, &entry), "2000");
}

/// Unless the first answer keeps what is in force: then nothing that the second shows has changed.
#[test]
fn the_second_conflict_of_one_entry_in_a_call_has_changed() {
    let (mut a, mut b) = home("second");
    let entry = two_of_one_entry(&mut a, &mut b);
    let (of_ana, of_beto) = (made_by(&a, &a.me()), made_by(&a, &b.me()));
    let answers = [to(&of_beto, "change"), to(&of_ana, "change")];
    assert_eq!(resolve(&a, &answers), counts(1, 0, 1, 0));
    assert_eq!(amount(&a, &entry), "3200");
    assert_eq!(amounts(&only(&a)), (json!("-3200"), json!("-2000")));

    let (mut a, mut b) = home("second-kept");
    let entry = two_of_one_entry(&mut a, &mut b);
    let (of_ana, of_beto) = (made_by(&a, &a.me()), made_by(&a, &b.me()));
    let answers = [to(&of_beto, "keep"), to(&of_ana, "change")];
    assert_eq!(resolve(&a, &answers), counts(2, 0, 0, 0));
    assert_eq!(amount(&a, &entry), "2000");
    exchange(&a, &b);
    assert_settled(&a, &b);
}

#[test]
fn one_answered_on_the_other_mac_or_that_never_existed_was_already_resolved() {
    let (mut a, mut b) = home("already");
    let entry = money_conflict(&mut a, &mut b, "pan");
    let shown = only(&b);
    choose(&a, "keep");
    exchange(&a, &b);
    let unknown = json!({ "id": NOBODY, "token": shown["token"], "choice": "change" });
    for answer in [to(&shown, "change"), unknown] {
        let before = b.everything();
        assert_eq!(resolve(&b, &[answer]), counts(0, 1, 0, 0));
        assert_eq!(b.everything(), before);
    }
    assert_eq!(amount(&b, &entry), "3000");
}

#[test]
fn a_malformed_call_is_validation_and_writes_nothing() {
    let (mut a, mut b) = home("malformed");
    money_conflict(&mut a, &mut b, "pan");
    let good = to(&only(&a), "keep");
    let with = |key: &str, value: Value| {
        let mut answer = good.clone();
        answer[key] = value;
        answer
    };
    let before = a.everything();
    for answers in [
        vec![],
        vec![good.clone(), good.clone()],
        vec![with("id", json!("uno"))],
        vec![with("choice", json!("both"))],
        vec![with("otherKey", json!(1))],
        // A good one before a bad one isn't resolved either.
        vec![good.clone(), with("id", json!("uno"))],
    ] {
        let refused = try_resolve(&a, &answers).unwrap_err();
        assert_eq!(refused.code, ErrorCode::Validation, "{answers:?}");
        assert_eq!(a.everything(), before, "{answers:?}");
    }
    assert_eq!(resolve(&a, &[good]), counts(1, 0, 0, 0));
}

// ── What can't be chosen ──

#[test]
fn a_friends_repayment_stops_the_other_version_until_it_is_deleted() {
    let (mut a, mut b) = home("repaid");
    let (entry, paid) = repaid(&mut a, &mut b, "cena");
    let conflict = only(&a);
    let stopped = json!({ "type": "repaidByFriend", "friend": "Amiga Prueba" });
    assert_eq!(conflict["change"], stopped);
    assert!(is_possible(&conflict, "keep"));
    let before = a.everything();
    assert_eq!(resolve(&a, &[to(&conflict, "change")]), counts(0, 0, 0, 1));
    assert_eq!(a.everything(), before);

    a.delete(&paid);
    assert!(is_possible(&only(&a), "change"));
    choose(&a, "change");
    exchange(&a, &b);
    assert_settled(&a, &b);
    assert_eq!(amount(&b, &entry), "8000");
}

/// Its owner and its currency change only while nobody's Mac is known to have joined, so here
/// neither knows whose the other one is.
#[test]
fn a_version_that_no_mac_can_use_is_not_listed_until_it_can_be() {
    for what in ["archived", "owner", "currency"] {
        let (mut a, mut b) = couple(&format!("cc-unusable-{what}"));
        let entry = spent(&mut a, &mut b, "pan");
        let other = a.account("Otra", "shared_full");
        exchange(&a, &b);
        later(&mut a, &mut b);
        b.edit(&entry, json!({ "accountId": other, "split": b.halves() }));
        a.tick();
        a.edit(&entry, clp("3000"));
        exchange(&a, &b);
        later(&mut a, &mut b);
        let shown = only(&a);
        assert!(is_possible(&shown, "change"));

        let (broken, mended) = match what {
            "owner" => (
                json!({ "ownerMemberId": b.me() }),
                json!({ "ownerMemberId": a.me() }),
            ),
            _ => (json!({ "currency": "USD" }), json!({ "currency": "CLP" })),
        };
        match what {
            "archived" => drop(a.ok("account_archive", json!({ "id": other }))),
            _ => set_account(&a, &other, broken),
        }
        exchange(&a, &b);
        later(&mut a, &mut b);
        for mac in [&a, &b] {
            assert_eq!(listed(mac), Vec::<Value>::new(), "{what}");
        }
        let before = a.everything();
        assert_eq!(resolve(&a, &[to(&shown, "change")])["resolved"], json!(0));
        assert_eq!(a.everything(), before, "{what}");

        match what {
            "archived" => drop(a.ok("account_unarchive", json!({ "id": other }))),
            // Only its owner gives it back.
            "owner" => set_account(&b, &other, mended),
            _ => set_account(&a, &other, mended),
        }
        exchange(&a, &b);
        for mac in [&a, &b] {
            assert!(is_possible(&only(mac), "change"), "{what}");
        }
    }
}

#[test]
fn a_change_by_a_device_this_mac_does_not_know_has_no_member() {
    // Paired, but nobody has said whose the other Mac is.
    let (mut a, mut b) = couple("cc-unknown");
    money_conflict(&mut a, &mut b, "pan");
    let content = only(&a)["content"].clone();
    assert_eq!(content["other"]["memberId"], json!(a.me()));
    assert_eq!(content["inForce"]["memberId"], Value::Null);
    for key in ["day", "time"] {
        assert!(content["inForce"][key].is_string(), "{content}");
    }
}

#[test]
fn there_are_none_without_conflicts_nor_before_the_household() {
    let none = json!({ "count": 0, "conflicts": [] });
    let new = Mac::new("cc-new", 1);
    assert_eq!(new.ok("sync_conflicts", json!({})), none);
    let (mut a, mut b) = home("none");
    spent(&mut a, &mut b, "pan");
    for mac in [&a, &b] {
        assert_eq!(mac.ok("sync_conflicts", json!({})), none);
    }
}

#[test]
fn a_storage_failure_halfway_leaves_the_earlier_ones_resolved() {
    let (mut a, mut b) = home("failure");
    let first = money_conflict(&mut a, &mut b, "uno");
    let second = money_conflict(&mut a, &mut b, "dos");
    let answers = [&first, &second].map(|e| to(&about(&a, e), "change"));
    // From now on the database takes one answered conflict and no more.
    a.exec("CREATE UNIQUE INDEX one_answer ON sync_conflict (answered_device)");
    let failed = try_resolve(&a, &answers).unwrap_err();
    assert_eq!(failed.code, ErrorCode::Internal);
    a.exec("DROP INDEX one_answer");
    assert_eq!(
        (amount(&a, &first), amount(&a, &second)),
        ("2000".into(), "3000".into())
    );
    assert_eq!(only(&a)["content"]["entry"]["id"], json!(second));
    choose(&a, "change");
    assert_eq!(amount(&a, &second), "2000");
}

// ── Accounts that the other person doesn't see ──

#[test]
fn only_the_mac_with_the_account_changes_and_both_may_keep() {
    for (who, choice) in [("ana", "change"), ("ana", "keep"), ("beto", "keep")] {
        let (mut a, mut b) = home(&format!("rights-{who}-{choice}"));
        let entry = on_a_hidden_account(&mut a, &mut b, "pan");
        assert!(is_possible(&only(&a), "change"));
        let of_beto = only(&b);
        assert_eq!(
            of_beto["change"],
            json!({ "type": "onlyOther", "memberId": a.me() })
        );
        assert!(is_possible(&of_beto, "keep"));
        let before = b.everything();
        assert_eq!(resolve(&b, &[to(&of_beto, "change")]), counts(0, 0, 0, 1));
        assert_eq!(b.everything(), before);

        choose(if who == "ana" { &a } else { &b }, choice);
        exchange(&a, &b);
        assert_settled(&a, &b);
        let expected = if choice == "change" { "8000" } else { "6000" };
        for mac in [&a, &b] {
            assert_eq!(amount(mac, &entry), expected);
        }
    }
}

#[test]
fn a_private_account_is_never_named_and_two_hidden_ones_are_equal() {
    let (mut a, mut b) = home("hidden");
    let entry = on_a_hidden_account(&mut a, &mut b, "pan");
    let account = tx(&a, &entry)["accountId"].as_str().unwrap().to_owned();
    set_account(&a, &account, json!({ "name": "SECRETA uno" }));
    exchange(&a, &b);
    let shown = only(&b);
    let hidden = json!({ "type": "hiddenAccount", "memberId": a.me() });
    let of_account = row(&shown, "account");
    assert_eq!(
        (&of_account["inForce"], &of_account["other"]),
        (&hidden, &hidden)
    );
    assert_eq!(of_account["differs"], json!(false));
    let text = b.ok("sync_conflicts", json!({})).to_string();
    // Its first name too, which this Mac did see once.
    for secret in ["SECRETA", "Cuenta de pan", account.as_str()] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }

    // Ana makes it his amount, on another private account: only the account differs now.
    later(&mut a, &mut b);
    let other = a.account("SECRETA dos", "private");
    let mut whole = halved(&a, "8000");
    whole["accountId"] = json!(other);
    a.edit(&entry, whole);
    exchange(&a, &b);
    let of_ana = only(&a);
    let differs = |r: &&Value| r["differs"] == json!(true);
    let all = rows(&of_ana);
    let differing: Vec<&Value> = all.iter().filter(differs).collect();
    assert_eq!(differing.len(), 1);
    assert_eq!(differing[0]["field"], "account");
    assert_eq!(listed(&b), Vec::<Value>::new());
}

/// An expense of the household's account that each moved to a private account of their own.
fn moved_apart(a: &mut Mac, b: &mut Mac) {
    let input = json!({ "name": "Común", "kind": "checking", "currency": "CLP",
                        "scope": "household" });
    let shared = a.ok("account_create", json!({ "input": input }));
    let entry = a.spend(shared["id"].as_str().unwrap(), &food(), "1000", "taxi");
    exchange(a, b);
    later(a, b);
    for mac in [&*a, &*b] {
        let own = mac.account("SECRETA", "private");
        mac.edit(&entry, json!({ "accountId": own }));
    }
    exchange(a, b);
    later(a, b);
}

#[test]
fn an_entry_that_each_moved_to_a_private_account_is_listed_on_neither() {
    let (mut a, mut b) = home("apart-private");
    moved_apart(&mut a, &mut b);
    // The list works: it has another one, and only that.
    let entry = money_conflict(&mut a, &mut b, "pan");
    for mac in [&a, &b] {
        assert_eq!(only(mac)["content"]["entry"]["id"], json!(entry));
    }
}

#[test]
fn a_conflict_this_mac_does_not_list_answers_as_one_that_never_existed() {
    let (mut a, mut b) = home("unlisted");
    let entry = on_a_hidden_account(&mut a, &mut b, "pan");
    let shown = only(&b);
    let other = a.account("SECRETA dos", "private");
    let mut whole = halved(&a, "8000");
    whole["accountId"] = json!(other);
    a.edit(&entry, whole);
    exchange(&a, &b);
    // Ana has it open, and Beto's Mac says nothing of it.
    assert_eq!(only(&a)["id"], shown["id"]);
    assert_eq!(listed(&b), Vec::<Value>::new());
    for choice in ["keep", "change"] {
        for token in [shown["token"].clone(), json!("inventado")] {
            let ask = |id: Value| json!({ "id": id, "token": token, "choice": choice });
            let before = b.everything();
            let unlisted = resolve(&b, &[ask(shown["id"].clone())]);
            assert_eq!(unlisted, resolve(&b, &[ask(json!(NOBODY))]));
            assert_eq!(unlisted, counts(0, 1, 0, 0));
            assert_eq!(b.everything(), before);
        }
    }
}

/// What `f` logs at info or above. It runs in a thread of its own, whose name tells its lines.
/// Without the time of each line: it could hold one of the amounts by chance (X-743).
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
            .without_time()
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
fn nothing_of_a_conflict_reaches_a_log_or_an_error() {
    let mut errors = Vec::new();
    let log = info_log("conflict-commands-capture", || {
        let (mut a, mut b) = home("log");
        let entry = spent(&mut a, &mut b, "RESERVADO");
        a.edit(&entry, clp("7654322"));
        b.edit(&entry, clp("7654323"));
        exchange(&a, &b);
        let shown = only(&a);
        errors.push(try_resolve(&a, &[]).unwrap_err());
        let mut wrong = to(&shown, "change");
        wrong["choice"] = json!("RESERVADO");
        errors.push(try_resolve(&a, &[wrong]).unwrap_err());
        choose(&a, "change");
        resolve(&a, &[to(&shown, "change")]);
    });
    for command in ["sync_conflicts", "sync_conflict_resolve"] {
        assert!(log.contains(command), "{log}");
    }
    for text in errors.iter().map(|e| format!("{e} {e:?}")).chain([log]) {
        for secret in ["RESERVADO", "765432"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

// ── The wire ──

/// Puts a name in the place of what is different in each run.
fn scrubbed(conflict: &Value, names: &[(&str, &str)]) -> Value {
    let mut conflict = conflict.clone();
    for key in ["id", "token"] {
        assert!(conflict[key].is_string());
        conflict[key] = json!(key.to_uppercase());
    }
    for side in ["inForce", "other"] {
        for key in ["day", "time"] {
            assert!(conflict["content"][side][key].is_string());
            conflict["content"][side][key] = json!(key.to_uppercase());
        }
    }
    let mut text = conflict.to_string();
    for (id, name) in names {
        text = text.replace(id, name);
    }
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_wire_form_of_each_kind_and_of_the_counts_is_fixed() {
    let (mut a, mut b) = home("wire");
    let money = money_conflict(&mut a, &mut b, "pan");
    let deleted = deleted_edit(&mut a, &mut b, "leche");
    let (ana, beto) = (a.me(), b.me());
    let names = [
        (money.as_str(), "MONEY"),
        (deleted.as_str(), "DELETED"),
        (ana.as_str(), "ANA"),
        (beto.as_str(), "BETO"),
    ];
    let clp = |minor: &str, display: &str| {
        json!({ "type": "money",
                "amount": { "minor": minor, "currency": "CLP", "display": display } })
    };
    let made = |by: &str| json!({ "memberId": by, "day": "DAY", "time": "TIME" });
    let account = |name: &str| json!({ "type": "account", "name": name });
    let available = json!({ "type": "available" });
    assert_eq!(
        scrubbed(&about(&a, &money), &names),
        json!({
            "id": "ID",
            "token": "TOKEN",
            "keep": available,
            "change": available,
            "content": {
                "type": "entryMoney",
                "entry": { "id": "MONEY", "date": "2026-11-05", "description": "pan",
                           "kind": "expense", "categoryName": "Supermercado" },
                "inForce": made("BETO"),
                "other": made("ANA"),
                "rows": [
                    { "field": "amount", "differs": true,
                      "inForce": clp("-3000", "-$3.000"), "other": clp("-2000", "-$2.000") },
                    { "field": "account", "differs": false,
                      "inForce": account("Cuenta de pan"), "other": account("Cuenta de pan") },
                ],
            },
        })
    );
    let only_other = |field: &str, value: Value| json!({ "field": field, "differs": false, "inForce": null, "other": value });
    assert_eq!(
        scrubbed(&about(&a, &deleted), &names),
        json!({
            "id": "ID",
            "token": "TOKEN",
            "keep": available,
            "change": available,
            "content": {
                "type": "editVsDelete",
                "deleted": "inForce",
                "entry": { "id": "DELETED", "date": "2026-11-05", "description": "leche",
                           "kind": "expense", "categoryName": "Supermercado" },
                "inForce": made("ANA"),
                "other": made("BETO"),
                "rows": [
                    only_other("amount", clp("-2000", "-$2.000")),
                    only_other("account", account("Cuenta de leche")),
                    only_other("category", json!({ "type": "category", "name": "Supermercado" })),
                    only_other("date", json!({ "type": "date", "date": "2026-11-05" })),
                    only_other("description", json!({ "type": "text", "text": "leche" })),
                ],
            },
        })
    );
    let answers = [&money, &deleted].map(|e| to(&about(&a, e), "keep"));
    assert_eq!(resolve(&a, &answers), counts(2, 0, 0, 0));
}
