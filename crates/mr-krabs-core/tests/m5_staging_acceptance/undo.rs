//! That an import is undone whole or not at all, after a preview (REQ-513, REQ-520): criteria 27
//! to 42 of Commit's brief.

use pretty_assertions::assert_eq;

use super::commit::{conversion, expense};
use super::commit_whole::{many, many_shared, replicated};
use super::edits::salary;
use super::*;

const TWO: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n12/11/2026;FERIA;-7.000\n";
const KIOSK: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n";
const RENT: &str = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";

impl Env {
    fn preview(&mut self, batch: &Value) -> Value {
        self.ok("import_undo_preview", json!({ "id": batch["id"] }))
    }
    /// Undoes an import with a preview just asked for, and gives that preview.
    pub(super) fn undo(&mut self, batch: &Value) -> Value {
        let preview = self.preview(batch);
        let answer = self.ok("import_undo", with(&preview));
        assert_eq!(answer["type"], "undone", "{answer}");
        assert_eq!(
            json!([answer["batch"]["status"], answer["batch"]["canUndo"]]),
            json!(["reverted", false])
        );
        assert!(answer["batch"]["revertedAt"].is_string());
        preview
    }
    /// A review of `csv` with every line new, in one category, committed.
    pub(super) fn recorded(&mut self, name: &str, account: &str, csv: &str) -> Value {
        let batch = self.stage_csv(name, account, csv);
        let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
        let input = json!({ "batchId": batch["id"], "rows": every, "patch": patch });
        self.ok("import_rows_update", json!({ "input": input }));
        self.record(&batch);
        batch
    }
    /// What the user sees of their money, by the accounts of the test.
    fn seen(&mut self) -> BTreeMap<String, Value> {
        let mut seen = BTreeMap::new();
        for name in self.accounts.keys().copied().collect::<Vec<_>>() {
            seen.insert(format!("balance {name}"), json!(self.balance(name)));
        }
        let months = json!({ "from": "2026-10", "to": "2026-12", "view": "combined" });
        for (command, query) in [
            ("report_spending", months.clone()),
            ("report_cash_flow", months.clone()),
            ("report_net_worth", months),
            (
                "report_month_calendar",
                json!({ "month": "2026-11", "view": "combined" }),
            ),
            ("budget_matrix", json!({ "year": 2026, "view": "combined" })),
            ("tx_list", json!({ "view": "combined" })),
        ] {
            let answer = self.ok(command, json!({ "query": query }));
            seen.insert(command.to_owned(), answer);
        }
        for command in ["settle_up_summary", "recurring_list"] {
            let answer = self.ok(command, json!({}));
            seen.insert(command.to_owned(), answer);
        }
        seen
    }
    /// Pays one date of a bill by hand.
    fn pay(&mut self, item: &Value, date: &str) {
        let input = json!({ "ruleId": item["id"], "occurrenceDate": date, "date": date,
                            "amount": clp(400_000) });
        self.ok("recurring_post", json!({ "input": input }));
    }
    fn delete(&mut self, entry: &Value) {
        self.ok("tx_delete", json!({ "id": entry }));
    }
    fn merge_category(&mut self, from: &str, into: &str) {
        let merge = json!({ "id": from, "mergeIntoId": into });
        self.ok("category_delete", json!({ "input": merge }));
    }
    /// Closes the leg on one account in a statement.
    fn close_side(&self, entry: &str, account: &str) {
        let side = &self.accounts[account];
        self.sql(&format!(
            "INSERT INTO reconciliation (id, account_id, statement_date, statement_balance_minor,
                 status, hlc, hlc_device) VALUES ('c', '{side}', '2026-11-30', 0, 'balanced', 1, 'd');
             UPDATE posting SET status = 'reconciled', reconciliation_id = 'c'
                 WHERE account_id = '{side}' AND entry_id = '{entry}'"
        ));
    }
    fn statuses(&self, entry: &str) -> Vec<String> {
        self.lines(&format!(
            "SELECT status FROM posting WHERE entry_id = '{entry}' AND account_id IS NOT NULL
                 AND deleted = 0 ORDER BY status"
        ))
    }
}

/// The input that undoes what a preview shows.
pub(super) fn with(preview: &Value) -> Value {
    json!({ "input": { "batchId": preview["batchId"], "token": preview["token"] } })
}
/// The input that gives an account, named as its kind, another opening balance.
pub(super) fn opening(env: &Env, account: &str, amount: i64) -> Value {
    let input = json!({ "name": account, "kind": account, "currency": "CLP",
        "openingBalance": { "amount": clp(amount), "date": "2026-10-01" } });
    json!({ "id": env.accounts[account], "input": input })
}
/// `[deleted, edited, restored, unpaid]`.
fn counts(preview: &Value) -> Value {
    json!([
        preview["deletedCount"],
        preview["editedCount"],
        preview["restoredCount"],
        preview["unpaidRecurring"]["count"]
    ])
}

/// Two reviews with every kind of row, ready to commit: "mine" and a card.
fn every_kind(env: &mut Env) -> [(Value, &'static str, String); 2] {
    let split = env.household();
    env.bill("mine", &split);
    env.own("own card", "credit_card", "shared_full");
    let budget = json!({ "period": "2026-11", "categoryId": food(), "scope": "household",
                         "amount": "150.000" });
    env.ok("budget_set", json!({ "input": budget }));
    let merged = env.spend("mine", "2026-11-09", "Cafe", 800);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let converted = env.spend("checking", "2026-11-12", "A mi cuenta", 9_000);
    let csv = "Fecha;Detalle;Monto\n\
               05/11/2026;ARRIENDO;-400.000\n\
               09/11/2026;CAFE;-800\n\
               10/11/2026;FERIA;-5.000\n\
               12/11/2026;ABONO;9.000\n\
               13/11/2026;TRASPASO;-2.000\n\
               14/11/2026;DEVOLUCION;1.500\n\
               15/11/2026;SUELDO;70.000\n\
               16/11/2026;OMITIDO;-300\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    let mut friend = split.clone();
    friend["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    env.change(&batch, &[4, 7], json!({ "categoryId": food() }));
    env.change(&batch, &[8], json!({ "categoryId": salary() }));
    env.share(&batch, &[4], &friend);
    env.choose(&batch, 3, json!({ "type": "merge", "entryId": merged }));
    let convert = json!({ "type": "convert", "entryId": converted });
    env.choose(&batch, 5, convert);
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&batch, 6, to);
    env.choose(&batch, 9, json!({ "type": "skip" }));
    let cuotas = "Fecha;Detalle;Monto;Cuota\n\
                  01/11/2026;TELEVISOR;-10.000;01/03\n\
                  02/11/2026;REFRIGERADOR;-20.000;02/06\n";
    let card = env.stage_csv("tarjeta.csv", "own card", cuotas);
    env.change(&card, &[2], json!({ "categoryId": food() }));
    let rest = json!({ "choice": { "type": "installment_rest" }, "categoryId": food() });
    env.change(&card, &[3], rest);
    env.share(&card, &[2], &split);
    [
        (batch, "mine", csv.to_owned()),
        (card, "own card", cuotas.to_owned()),
    ]
}

// ───────────────────────────── what goes back ─────────────────────────────

#[test]
fn c27_an_import_of_every_kind_of_row_is_undone() {
    let mut env = Env::new("undo-27");
    let reviews = every_kind(&mut env);
    let before = env.seen();
    for (batch, ..) in &reviews {
        env.record(batch);
    }
    assert_ne!(env.seen(), before);
    for (batch, ..) in &reviews {
        env.undo(batch);
    }
    assert_eq!(env.seen(), before);
    let listed = env.list();
    assert!(listed.iter().all(|b| b["status"] == "reverted"));

    // The same files again: nothing of them was seen before, and the bill is there to pay.
    for (_, account, csv) in &reviews {
        let again = env.stage_csv(&format!("otra {account}.csv"), account, csv);
        let rows = env.rows(&again);
        assert!(rows.iter().all(|r| r["seenBefore"].is_null()), "{rows:?}");
        if *account == "mine" {
            assert!(at(&rows, 2)["recurringRuleId"].is_string());
        }
    }
}

#[test]
fn c28_the_preview_says_what_undo_then_does() {
    let mut env = Env::new("undo-28");
    let [(batch, ..), (card, ..)] = every_kind(&mut env);
    env.record(&batch);
    env.record(&card);
    let of_import = |env: &Env, deleted: u8| {
        env.lines(&format!(
            "SELECT id FROM journal_entry WHERE deleted = {deleted} AND import_batch_id = '{}'",
            text(&batch["id"])
        ))
        .len()
    };
    let live = of_import(&env, 0);
    let edited = env.row(&batch, 8)["matchedEntryId"].clone();
    let mut input = expense(&env, "mine", "2026-11-15", "Sueldo de noviembre", 70_000);
    input["type"] = json!("income");
    input["categoryId"] = json!(salary());
    env.ok("tx_update", json!({ "id": edited, "input": input }));

    let entries = env.entries();
    let preview = env.undo(&batch);
    assert_eq!(counts(&preview), json!([live, 1, 2, 1]));
    assert_eq!(preview["unpaidRecurring"]["names"], json!(["Arriendo"]));
    assert_eq!(
        json!([
            preview["openingBalanceCount"],
            preview["laterMerges"],
            preview["changesSettlement"],
            preview["blockers"]
        ]),
        json!([0, [], false, []])
    );
    assert_eq!((of_import(&env, 0), of_import(&env, 1)), (0, live));
    assert_eq!(env.entries(), entries - live);
    assert_eq!(counts(&env.preview(&card)), json!([2, 0, 0, 0]));
}

#[test]
fn c29_what_the_user_changed_is_deleted_and_what_they_deleted_is_left() {
    let mut env = Env::new("undo-29");
    let batch = env.recorded("nov.csv", "checking", TWO);
    let [edited, gone] = [2, 3].map(|line| env.row(&batch, line)["matchedEntryId"].clone());
    let input = expense(&env, "checking", "2026-11-10", "Diarios", 5_500);
    env.ok("tx_update", json!({ "id": edited, "input": input }));
    env.delete(&gone);
    let of_gone = |env: &Env| {
        let id = text(&gone);
        let rows = env.tables(|t| ["journal_entry", "posting"].contains(&t));
        let rows = rows.into_iter().filter(|r| r.contains(&id));
        rows.collect::<Vec<_>>()
    };
    let before = of_gone(&env);
    let preview = env.undo(&batch);
    assert_eq!(counts(&preview), json!([1, 1, 0, 0]));
    assert_eq!(env.tx(&text(&edited))["deleted"], true);
    assert_eq!(of_gone(&env), before);
}

/// The sync tells by this order whether a posting died with its entry (docs/05).
#[test]
fn an_undone_import_deletes_an_entry_before_its_postings() {
    let mut env = Env::new("undo-order");
    let batch = env.recorded("nov.csv", "checking", KIOSK);
    let entry = text(&env.row(&batch, 2)["matchedEntryId"]);
    env.undo(&batch);
    let order = env.lines(&format!(
        "SELECT CAST(ce.hlc < cp.hlc AS TEXT) FROM posting p
         JOIN field_clock ce ON ce.entity = 'journal_entry' AND ce.entity_id = p.entry_id
             AND ce.field = 'deleted'
         JOIN field_clock cp ON cp.entity = 'posting' AND cp.entity_id = p.id
             AND cp.field = 'deleted'
         WHERE p.entry_id = '{entry}' AND p.deleted = 1"
    ));
    assert_eq!(order, ["1", "1"]);
}

#[test]
fn c30_a_merged_transaction_is_pending_again_only_if_nobody_changed_it() {
    let mut env = Env::new("undo-30");
    let entries = [
        ("2026-11-10", "Kiosco", 5_000),
        ("2026-11-12", "Feria", 7_000),
    ]
    .map(|(date, name, amount)| env.spend("checking", date, name, amount));
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let batch = env.stage_csv("nov.csv", "checking", TWO);
    env.record(&batch);
    // Closed in a statement since: undo has nothing to change there, so it isn't blocked.
    env.reconcile(&entries[1]);
    let preview = env.undo(&batch);
    // One goes back and one stays: only the first is counted (N-551).
    assert_eq!(counts(&preview), json!([0, 0, 1, 0]));
    assert_eq!(env.statuses(&entries[0]), ["pending"]);
    assert_eq!(env.statuses(&entries[1]), ["reconciled"]);
}

/// What keeps a conversion says nothing of a merge.
#[test]
fn c30_a_merged_transaction_that_pays_an_item_since_is_pending_again() {
    let mut env = Env::new("undo-30-item");
    let entry = env.spend_in(&housing(), "checking", "2026-11-05", "Arriendo", 400_000);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    env.record(&batch);
    assert_eq!(env.statuses(&entry), ["cleared"]);
    let item = env.bill("checking", &Value::Null);
    let link = json!({ "ruleId": item["id"], "occurrenceDate": "2026-11-05", "entryId": entry });
    env.ok("recurring_link", json!({ "input": link }));
    assert_eq!(counts(&env.undo(&batch)), json!([0, 0, 1, 0]));
    assert_eq!(env.statuses(&entry), ["pending"]);
}

#[test]
fn c30_a_merge_that_changed_nothing_is_not_counted() {
    let mut env = Env::new("undo-30-cleared");
    let entry = env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    env.sql("UPDATE posting SET status = 'cleared' WHERE account_id IS NOT NULL");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    env.record(&batch);
    let before = env.tx(&entry);
    assert_eq!(counts(&env.undo(&batch)), json!([0, 0, 0, 0]));
    assert_eq!(env.tx(&entry), before);
}

#[test]
fn c31_a_converted_transaction_is_what_it_was() {
    let mut env = Env::new("undo-31");
    let split = env.household();
    let mut input = expense(&env, "checking", "2026-11-10", "A mis ahorros", 5_000);
    input["attributedMemberId"] = split["parts"][1]["memberId"].clone();
    let entry = text(&env.ok("tx_create", json!({ "input": input }))["id"]);
    let before = env.tx(&entry);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("ahorro.csv", "savings", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    env.record(&batch);
    assert_eq!(env.tx(&entry)["kind"], "transfer");
    assert_eq!(counts(&env.undo(&batch)), json!([0, 0, 1, 0]));
    assert_eq!(env.tx(&entry), before);
}

#[test]
fn c31_a_converted_income_is_income_again() {
    let mut env = Env::new("undo-31-income");
    let mut income = expense(&env, "savings", "2026-11-12", "Llegó plata", 6_000);
    income["type"] = json!("income");
    income["categoryId"] = json!(salary());
    let entry = text(&env.ok("tx_create", json!({ "input": income }))["id"]);
    let before = env.tx(&entry);
    let csv = "Fecha;Detalle;Monto\n12/11/2026;TRASPASO;-6.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    env.record(&batch);
    env.undo(&batch);
    assert_eq!(env.tx(&entry), before);
}

#[test]
fn c31_a_conversion_changed_since_goes_back_whole_or_stays_whole() {
    // Its text is not what the import changed; its account is.
    for (to, kind) in [("savings", "expense"), ("card", "transfer")] {
        let mut env = Env::new(&format!("undo-31-{to}"));
        let (entry, batch) = conversion(&mut env, "checking");
        env.record(&batch);
        let input = json!({ "type": "transfer", "fromAccountId": env.accounts["checking"],
            "toAccountId": env.accounts[to], "amount": clp(5_000), "date": "2026-11-10",
            "description": "Texto nuevo" });
        env.ok("tx_update", json!({ "id": entry, "input": input }));
        let edited = env.tx(&entry);
        let preview = env.undo(&batch);
        let goes_back = u8::from(kind == "expense");
        assert_eq!(counts(&preview), json!([0, 0, goes_back, 0]), "{to}");
        let tx = env.tx(&entry);
        assert_eq!(
            json!([tx["kind"], tx["description"]]),
            json!([kind, "Texto nuevo"])
        );
        match kind {
            "transfer" => assert_eq!(tx, edited),
            _ => assert_eq!(tx["categoryId"], json!(food())),
        }
    }
}

#[test]
fn c31_any_changed_part_keeps_the_conversion_whole() {
    let leg = "account_id = (SELECT id FROM account WHERE name = 'savings')";
    let member = "UPDATE journal_entry SET attributed_member_id = (SELECT id FROM member LIMIT 1)";
    for (part, change) in [
        (
            "status",
            format!("UPDATE posting SET status = 'pending' WHERE {leg}"),
        ),
        ("member", member.to_owned()),
        (
            "leg",
            format!(
                "UPDATE posting SET leg = 'category', category_id = '{}', account_id = NULL, status = NULL WHERE {leg}",
                food()
            ),
        ),
    ] {
        let mut env = Env::new(&format!("undo-31-part-{part}"));
        let (_, batch) = conversion(&mut env, "checking");
        // A transfer is nobody's: the import takes the member off it.
        env.sql(member);
        env.record(&batch);
        env.sql(&change);
        let rows = |env: &Env| env.tables(|t| ["journal_entry", "posting"].contains(&t));
        let before = rows(&env);
        assert_eq!(counts(&env.preview(&batch))[2], 0, "{part}");
        env.undo(&batch);
        assert_eq!(rows(&env), before, "{part}");
    }
}

/// The item would be left paid by an expense that isn't what it asks for.
#[test]
fn c31_a_converted_transaction_that_pays_an_item_since_stays() {
    let mut env = Env::new("undo-31-item");
    let (entry, batch) = conversion(&mut env, "checking");
    env.record(&batch);
    let item = json!({ "name": "Ahorro", "kind": "transfer",
        "template": { "type": "transfer", "fromAccountId": env.accounts["checking"],
            "toAccountId": env.accounts["savings"] },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 10 },
        "startDate": "2026-11-10" });
    let item = env.ok("recurring_upsert", json!({ "input": item }));
    let link = json!({ "ruleId": item["id"], "occurrenceDate": "2026-11-10", "entryId": entry });
    env.ok("recurring_link", json!({ "input": link }));
    let shown = env.preview(&batch);
    assert_eq!(counts(&shown), json!([0, 0, 0, 0]));
    // The item is gone, so it needs nothing.
    env.ok("recurring_delete", json!({ "id": item["id"] }));
    let stale = env.ok("import_undo", with(&shown));
    assert_eq!(stale["type"], "preview_changed");
    assert_eq!(counts(&env.undo(&batch)), json!([0, 0, 1, 0]));
    assert_eq!(env.tx(&entry)["kind"], "expense");
}

#[test]
fn c31_a_conversion_goes_back_to_an_archived_category_and_not_to_one_that_is_gone() {
    for (change, kind) in [("is_archived", "expense"), ("deleted", "transfer")] {
        let mut env = Env::new(&format!("undo-31-category-{change}"));
        let (entry, batch) = conversion(&mut env, "checking");
        env.record(&batch);
        env.sql(&format!(
            "UPDATE category SET {change} = 1 WHERE id = '{}'",
            food()
        ));
        env.undo(&batch);
        assert_eq!(env.tx(&entry)["kind"], kind);
    }
}

#[test]
fn c31_a_converted_transaction_the_user_deleted_is_left() {
    let mut env = Env::new("undo-31-deleted");
    let (entry, batch) = conversion(&mut env, "checking");
    env.record(&batch);
    env.delete(&json!(entry));
    let before = env.tx(&entry);
    assert_eq!(counts(&env.undo(&batch)), json!([0, 0, 0, 0]));
    assert_eq!(env.tx(&entry), before);
}

/// DEC-553, Q-m5-commit-4.
#[test]
fn c32_a_converted_expense_goes_back_to_the_category_its_own_was_merged_into() {
    let mut env = Env::new("undo-32");
    let entry = env.spend_in(
        &pharmacy(),
        "checking",
        "2026-11-10",
        "A mis ahorros",
        5_000,
    );
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("ahorro.csv", "savings", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    env.record(&batch);
    // Only the undo needs it now, and still it asks where its things go, each time.
    let common = seed_id("expense.fixed.common_charges");
    for (from, into) in [(pharmacy(), common.clone()), (common, housing())] {
        let alone = env.refused("category_delete", json!({ "input": { "id": from } }));
        assert_eq!(field_of(&alone), ["mergeIntoId"]);
        env.merge_category(&from, &into);
    }
    env.undo(&batch);
    let tx = env.tx(&entry);
    assert_eq!(
        json!([tx["kind"], tx["categoryId"]]),
        json!(["expense", housing()])
    );
}

/// DEC-553, Q-m5-commit-5.
#[test]
fn c33_a_converted_transaction_that_a_later_import_joined_stays_a_transfer() {
    let checking = "Fecha;Detalle;Monto\n10/11/2026;A MIS AHORROS;-5.000\n";
    for is_joined in [true, false] {
        let mut env = Env::new(&format!("undo-33-{is_joined}"));
        let (entry, first) = conversion(&mut env, "checking");
        env.record(&first);
        let second = env.stage_csv("cuenta.csv", "checking", checking);
        assert_eq!(env.row(&second, 2)["matchedEntryId"], json!(entry));
        if !is_joined {
            env.choose(&second, 2, json!({ "type": "skip" }));
        }
        env.record(&second);
        let before = env.tx(&entry);
        let preview = env.undo(&first);
        assert_eq!(counts(&preview), json!([0, 0, u8::from(!is_joined), 0]));
        // It is about the ones that are deleted.
        assert_eq!(preview["laterMerges"], json!([]));
        if !is_joined {
            assert_eq!(env.tx(&entry)["kind"], "expense");
            continue;
        }
        assert_eq!(env.tx(&entry), before);
        assert_eq!(
            ["checking", "savings"].map(|a| env.balance(a)),
            ["-5000", "5000"]
        );
        // The same file is offered the transfer, and joined it adds nothing.
        let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
        let again = env.stage_csv("otra.csv", "savings", csv);
        assert_eq!(env.row(&again, 2)["candidates"][0]["entryId"], json!(entry));
        env.choose(&again, 2, json!({ "type": "merge", "entryId": entry }));
        env.record(&again);
        assert_eq!(env.entries(), 1);
    }
}

#[test]
fn c33_undone_from_the_last_import_a_conversion_goes_back() {
    let mut env = Env::new("undo-33-order");
    let (entry, first) = conversion(&mut env, "checking");
    let before = env.tx(&entry);
    env.record(&first);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;A MIS AHORROS;-5.000\n";
    let second = env.stage_csv("cuenta.csv", "checking", csv);
    env.record(&second);
    env.undo(&second);
    env.undo(&first);
    assert_eq!(env.tx(&entry), before);
}

#[test]
fn c33_an_earlier_import_does_not_keep_a_conversion() {
    let mut env = Env::new("undo-33-earlier");
    let first = "Fecha;Detalle;Monto\n10/11/2026;A MIS AHORROS;-5.000\n";
    let first = env.recorded("cuenta.csv", "checking", first);
    let entry = env.tx_at(&first, 2);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let second = env.stage_csv("ahorro.csv", "savings", csv);
    let convert = json!({ "type": "convert", "entryId": entry["id"] });
    env.choose(&second, 2, convert);
    env.record(&second);
    env.undo(&second);
    assert_eq!(env.tx_at(&first, 2), entry);
}

#[test]
fn c34_a_paid_item_is_unpaid_again_unless_it_moved_on() {
    for is_skipped in [false, true] {
        let mut env = Env::new(&format!("undo-34-{is_skipped}"));
        let item = env.bill("checking", &Value::Null);
        let batch = env.stage_csv("nov.csv", "checking", RENT);
        env.record(&batch);
        if is_skipped {
            let next = json!({ "ruleId": item["id"], "occurrenceDate": "2026-12-05" });
            env.ok("recurring_skip", json!({ "input": next }));
        }
        let paid = env.item(&item["id"])["nextDate"].clone();
        let preview = env.undo(&batch);
        assert_eq!(counts(&preview), json!([1, 0, 0, u8::from(!is_skipped)]));
        let next = env.item(&item["id"])["nextDate"].clone();
        assert_eq!(
            next,
            if is_skipped {
                paid
            } else {
                json!("2026-11-05")
            }
        );
    }
}

#[test]
fn c34_an_item_paid_later_stays_paid() {
    let mut env = Env::new("undo-34-later");
    let item = env.bill("checking", &Value::Null);
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    env.record(&batch);
    env.pay(&item, "2026-12-05");
    assert_eq!(counts(&env.undo(&batch)), json!([1, 0, 0, 0]));
    assert_eq!(env.item(&item["id"])["nextDate"], "2027-01-05");
}

/// The date was due again, and it is the import's own transaction that pays it, so it goes too.
#[test]
fn c34_an_item_the_imports_transaction_pays_again_is_unpaid() {
    let mut env = Env::new("undo-34-relinked");
    let item = env.bill("checking", &Value::Null);
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    env.record(&batch);
    let entry = env.row(&batch, 2)["matchedEntryId"].clone();
    let mut input = expense(&env, "checking", "2026-11-05", "Arriendo", 400_000);
    input["categoryId"] = json!(housing());
    let mut refund = input.clone();
    refund["type"] = json!("refund");
    env.ok("tx_update", json!({ "id": entry, "input": refund }));
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-11-05");
    input["recurringLink"] = json!({ "ruleId": item["id"] });
    env.ok("tx_update", json!({ "id": entry, "input": input }));
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05");
    assert_eq!(counts(&env.undo(&batch)), json!([1, 1, 0, 1]));
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-11-05");
}

#[test]
fn c34_two_months_undone_from_the_last_are_both_due() {
    let mut env = Env::new("undo-34-months");
    let item = env.bill("checking", &Value::Null);
    let november = env.stage_csv("nov.csv", "checking", RENT);
    env.record(&november);
    let december = RENT.replace("05/11", "05/12");
    let december = env.stage_csv("dic.csv", "checking", &december);
    env.record(&december);
    assert_eq!(env.item(&item["id"])["nextDate"], "2027-01-05");
    // Neither another item due in November nor another name says that this one was due again.
    env.bill("savings", &Value::Null);
    let renamed = json!({ "id": item["id"], "name": "Arriendo nuevo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05",
        "amount": { "mode": "exact", "amount": clp(400_000) } });
    env.ok("recurring_upsert", json!({ "input": renamed }));
    // Its payment deleted by hand, November still counts as paid until the undo.
    let paid = env.row(&november, 2)["matchedEntryId"].clone();
    env.delete(&paid);
    for (batch, deleted, due) in [(december, 1, "2026-12-05"), (november, 0, "2026-11-05")] {
        assert_eq!(
            counts(&env.undo(&batch)),
            json!([deleted, 0, 0, 1]),
            "{due}"
        );
        assert_eq!(env.item(&item["id"])["nextDate"], due);
    }
}

/// Each date that only this import's transactions paid is due again, back to the first that
/// something else paid.
#[test]
fn c34_a_later_date_paid_by_the_same_import_is_due_again_too() {
    for (november, due) in [("import", "2026-11-05"), ("hand", "2026-12-05")] {
        let mut env = Env::new(&format!("undo-34-both-{november}"));
        let item = env.bill("checking", &Value::Null);
        let two = format!("{RENT}05/12/2026;ARRIENDO;-400.000\n");
        let batch = env.stage_csv("dos.csv", "checking", &two);
        env.change(&batch, &[3], json!({ "categoryId": housing() }));
        env.record(&batch);
        assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05");
        let first = env.row(&batch, 2)["matchedEntryId"].clone();
        let second = env.row(&batch, 3)["matchedEntryId"].clone();
        let mut edited = 1;
        if november == "hand" {
            let refund = json!({ "type": "refund", "accountId": env.accounts["checking"],
                "categoryId": housing(), "amount": clp(400_000), "date": "2026-11-05",
                "description": "Devuelto" });
            env.ok("tx_update", json!({ "id": first, "input": refund }));
            env.pay(&item, "2026-11-05");
            edited = 2;
        }
        let link = json!({ "ruleId": item["id"], "occurrenceDate": "2026-12-05",
            "entryId": second });
        env.ok("recurring_link", json!({ "input": link }));
        assert_eq!(env.item(&item["id"])["nextDate"], "2027-01-05");
        assert_eq!(
            counts(&env.undo(&batch)),
            json!([2, edited, 0, 1]),
            "{november}"
        );
        assert_eq!(env.item(&item["id"])["nextDate"], due, "{november}");
    }
}

/// Two transactions pay the date: an older payment, made a refund, had made it due again while the
/// import's still paid it. The one that stays keeps it paid.
#[test]
fn c34_a_date_that_another_transaction_pays_too_stays_paid() {
    let mut env = Env::new("undo-34-twice");
    let input = json!({ "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-10-05",
        "amount": { "mode": "exact", "amount": clp(400_000) } });
    let item = env.ok("recurring_upsert", json!({ "input": input }));
    let paying = |env: &Env, date: &str, amount: i64, link: bool| {
        let mut input = expense(env, "checking", date, "Arriendo", amount);
        input["categoryId"] = json!(housing());
        if link {
            input["recurringLink"] = json!({ "ruleId": item["id"] });
        }
        input
    };
    let refund = |env: &Env, date: &str, amount: i64| {
        let mut input = paying(env, date, amount, false);
        input["type"] = json!("refund");
        input
    };
    let input = paying(&env, "2026-11-07", 390_000, false);
    let older = env.ok("tx_create", json!({ "input": input }))["id"].clone();
    let input = paying(&env, "2026-11-07", 390_000, true);
    env.ok("tx_update", json!({ "id": older, "input": input }));
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    env.record(&batch);
    let entry = env.row(&batch, 2)["matchedEntryId"].clone();
    let input = refund(&env, "2026-11-05", 400_000);
    env.ok("tx_update", json!({ "id": entry, "input": input }));
    let input = paying(&env, "2026-11-05", 400_000, true);
    env.ok("tx_update", json!({ "id": entry, "input": input }));
    let input = refund(&env, "2026-11-07", 390_000);
    env.ok("tx_update", json!({ "id": older, "input": input }));
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-11-05");
    env.pay(&item, "2026-11-05");
    assert_eq!(counts(&env.undo(&batch)), json!([1, 1, 0, 0]));
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05");
}

/// The import paid another item on the same date that this one was paid by hand.
#[test]
fn c34_each_item_goes_by_its_own_payments() {
    let mut env = Env::new("undo-34-two-items");
    let rent = env.bill("checking", &Value::Null);
    let power = json!({ "name": "Luz", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-12-05",
        "amount": { "mode": "exact", "amount": clp(90_000) } });
    let power = env.ok("recurring_upsert", json!({ "input": power }));
    let csv = format!("{RENT}05/12/2026;LUZ;-90.000\n");
    let batch = env.stage_csv("dos.csv", "checking", &csv);
    env.record(&batch);
    assert_eq!(env.item(&power["id"])["nextDate"], "2027-01-05");
    env.pay(&rent, "2026-12-05");
    let shown = env.undo(&batch);
    assert_eq!(
        shown["unpaidRecurring"],
        json!({ "count": 1, "names": ["Luz"] })
    );
    assert_eq!(env.item(&rent["id"])["nextDate"], "2027-01-05");
    assert_eq!(env.item(&power["id"])["nextDate"], "2026-12-05");
}

/// Of two items for one bill, one is deleted and its payment linked to the other: the same date.
#[test]
fn c34_a_payment_moved_from_a_deleted_item_is_the_imports_too() {
    let mut env = Env::new("undo-34-moved");
    let kept = json!({ "name": "Arriendo viejo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["checking"],
            "categoryId": housing() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-10-05",
        "amount": { "mode": "exact", "amount": clp(390_000) } });
    let kept = env.ok("recurring_upsert", json!({ "input": kept }));
    let double = env.bill("checking", &Value::Null);
    let csv = format!("{RENT}05/10/2026;ARRIENDO VIEJO;-390.000\n");
    let batch = env.stage_csv("dos.csv", "checking", &csv);
    env.record(&batch);
    assert_eq!(env.item(&kept["id"])["nextDate"], "2026-11-05");
    assert_eq!(env.item(&double["id"])["nextDate"], "2026-12-05");
    let paid = env.row(&batch, 2)["matchedEntryId"].clone();
    env.ok("recurring_delete", json!({ "id": double["id"] }));
    let link = json!({ "ruleId": kept["id"], "occurrenceDate": "2026-11-05", "entryId": paid });
    env.ok("recurring_link", json!({ "input": link }));
    assert_eq!(env.item(&kept["id"])["nextDate"], "2026-12-05");
    assert_eq!(counts(&env.undo(&batch))[3], 1);
    assert_eq!(env.item(&kept["id"])["nextDate"], "2026-10-05");
}

#[test]
fn c34_an_item_that_is_gone_or_no_longer_has_the_date_stays_as_it_is() {
    let weekly = json!({ "freq": "weekly", "interval": 1 });
    let other_months = json!({ "freq": "monthly", "interval": 2, "monthDay": 5 });
    for (change, recurrence, next, due) in [
        ("gone", &Value::Null, "", ""),
        ("weekly", &weekly, "2026-12-05", "2026-12-05"),
        // November is still one of its dates, and nothing pays it now.
        (
            "every other month",
            &other_months,
            "2027-01-05",
            "2026-11-05",
        ),
    ] {
        let mut env = Env::new(&format!("undo-34-changed-{change}"));
        let item = env.bill("checking", &Value::Null);
        let batch = env.stage_csv("nov.csv", "checking", RENT);
        env.record(&batch);
        if change == "gone" {
            env.ok("recurring_delete", json!({ "id": item["id"] }));
        } else {
            let input = json!({ "id": item["id"], "name": "Arriendo", "kind": "bill",
                "template": { "type": "expense", "accountId": env.accounts["checking"],
                    "categoryId": housing() },
                "recurrence": recurrence, "startDate": next,
                "amount": { "mode": "exact", "amount": clp(400_000) } });
            env.ok("recurring_upsert", json!({ "input": input }));
        }
        assert_eq!(
            counts(&env.undo(&batch)),
            json!([1, 0, 0, i32::from(next != due)]),
            "{change}"
        );
        if change != "gone" {
            assert_eq!(env.item(&item["id"])["nextDate"], due, "{change}");
        }
    }
}

/// A refund pays nothing, but these didn't make the date due again.
#[test]
fn c34_an_item_whose_payment_became_a_refund_without_reopening_it_is_unpaid_again() {
    for kind in ["income", "unlinked bill"] {
        let mut env = Env::new(&format!("undo-34-refund-{kind}"));
        let (item, csv) = if kind == "income" {
            let item = json!({ "name": "Sueldo", "kind": "income",
                "template": { "type": "income", "accountId": env.accounts["checking"],
                    "categoryId": salary() },
                "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
                "startDate": "2026-11-05",
                "amount": { "mode": "exact", "amount": clp(400_000) } });
            let item = env.ok("recurring_upsert", json!({ "input": item }));
            (item, RENT.replace("ARRIENDO;-", "SUELDO;"))
        } else {
            (env.bill("checking", &Value::Null), RENT.to_owned())
        };
        let batch = env.stage_csv("nov.csv", "checking", &csv);
        env.record(&batch);
        assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05", "{kind}");
        let entry = env.row(&batch, 2)["matchedEntryId"].clone();
        if kind != "income" {
            let mut input = expense(&env, "checking", "2026-11-05", "Arriendo", 400_000);
            input["categoryId"] = json!(housing());
            input["recurringLink"] = json!({ "ruleId": null });
            env.ok("tx_update", json!({ "id": entry, "input": input }));
        }
        let refund = json!({ "type": "refund", "accountId": env.accounts["checking"],
            "categoryId": housing(), "amount": clp(400_000), "date": "2026-11-05",
            "description": "Devuelto" });
        env.ok("tx_update", json!({ "id": entry, "input": refund }));
        assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05", "{kind}");
        assert_eq!(counts(&env.undo(&batch)), json!([1, 1, 0, 1]), "{kind}");
        assert_eq!(env.item(&item["id"])["nextDate"], "2026-11-05", "{kind}");
    }
}

/// Its payment became a refund, so the same date was free, and it was paid or skipped again.
#[test]
fn c34_a_date_paid_or_skipped_again_since_stays_so() {
    for again in ["paid", "skipped", "linked", "paid, and an expense again"] {
        let mut env = Env::new(&format!("undo-34-again-{again}"));
        let item = env.bill("checking", &Value::Null);
        let batch = env.stage_csv("nov.csv", "checking", RENT);
        env.record(&batch);
        let entry = env.row(&batch, 2)["matchedEntryId"].clone();
        let refund = json!({ "type": "refund", "accountId": env.accounts["checking"],
            "categoryId": housing(), "amount": clp(400_000), "date": "2026-11-05",
            "description": "Arriendo" });
        env.ok("tx_update", json!({ "id": entry, "input": refund }));
        assert_eq!(env.item(&item["id"])["nextDate"], "2026-11-05");
        let mut date = json!({ "ruleId": item["id"], "occurrenceDate": "2026-11-05" });
        match again {
            "paid" => env.pay(&item, "2026-11-05"),
            "paid, and an expense again" => {
                env.pay(&item, "2026-11-05");
                let input = expense(&env, "checking", "2026-11-05", "Arriendo", 400_000);
                env.ok("tx_update", json!({ "id": entry, "input": input }));
            }
            "skipped" => {
                env.ok("recurring_skip", json!({ "input": date }));
            }
            _ => {
                let other = env.spend_in(&housing(), "checking", "2026-11-05", "Otro", 400_000);
                date["entryId"] = json!(other);
                env.ok("recurring_link", json!({ "input": date }));
            }
        }
        assert_eq!(counts(&env.undo(&batch)), json!([1, 1, 0, 0]), "{again}");
        assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05", "{again}");
    }
}

#[test]
fn c35_a_purchase_goes_with_its_cuotas_and_their_lines_are_free() {
    let mut env = Env::new("undo-35");
    let first = "Fecha;Detalle;Monto;Cuota\n02/11/2026;TELEVISOR;-10.000;01/03\n";
    let first = env.stage_csv("nov.csv", "card", first);
    env.change(&first, &[2], json!({ "categoryId": food() }));
    env.record(&first);
    let next = "Fecha;Detalle;Monto;Cuota\n02/12/2026;TELEVISOR;-10.000;02/03\n";
    let second = env.stage_csv("dic.csv", "card", next);
    assert_eq!(env.row(&second, 2)["decision"], "installment_known");
    env.record(&second);
    env.undo(&first);
    for table in ["installment_plan", "installment"] {
        let live = format!("SELECT id FROM {table} WHERE deleted = 0");
        assert_eq!(env.lines(&live), Vec::<String>::new(), "{table}");
    }
    let again = env.stage_csv("otra.csv", "card", next);
    let row = env.row(&again, 2);
    assert_eq!(
        json!([row["seenBefore"], row["installmentId"]]),
        json!([null, null])
    );
    assert_ne!(row["decision"], "skip");
    // The purchase imported again, the line is one of its cuotas again.
    let bought = "Fecha;Detalle;Monto;Cuota\n02/11/2026;TELEVISOR;-10.000;01/03\n";
    let bought = env.stage_csv("nov otra vez.csv", "card", bought);
    env.change(&bought, &[2], json!({ "categoryId": food() }));
    env.record(&bought);
    assert_eq!(env.row(&again, 2)["decision"], "installment_known");
}

// ───────────────────────────── what is left afterwards (DEC-590) ─────────────────────────────

#[test]
fn after_undo_the_opening_balance_can_be_changed() {
    let mut env = Env::new("after-opening");
    let batch = env.recorded("nov.csv", "checking", TWO);
    // One that the user deleted before is of the undone import too.
    let gone = env.row(&batch, 3)["matchedEntryId"].clone();
    env.delete(&gone);
    let refused = env.refused("account_update", opening(&env, "checking", 900_000));
    assert_eq!(field_of(&refused), ["openingBalance.amount"]);
    env.undo(&batch);
    env.ok("account_update", opening(&env, "checking", 900_000));
    assert_eq!(env.balance("checking"), "900000");
}

#[test]
fn after_undo_another_deleted_transaction_still_fixes_the_opening_balance() {
    let mut env = Env::new("after-others");
    let undone = env.recorded("nov.csv", "checking", KIOSK);
    let stands = env.recorded("arriendo.csv", "checking", RENT);
    env.undo(&undone);
    let of_import = env.row(&stands, 2)["matchedEntryId"].clone();
    env.delete(&of_import);
    let change = opening(&env, "checking", 900_000);
    let refused = env.refused("account_update", change.clone());
    assert_eq!(field_of(&refused), ["openingBalance.amount"]);
    env.undo(&stands);
    let by_hand = env.spend("checking", "2026-11-20", "Pan", 1_000);
    env.delete(&json!(by_hand));
    let refused = env.refused("account_update", change);
    assert_eq!(field_of(&refused), ["openingBalance.amount"]);
    // Because it can come back.
    env.ok("tx_restore", json!({ "id": by_hand }));
}

#[test]
fn after_undo_the_currency_stays_fixed() {
    let mut env = Env::new("after-currency");
    let batch = env.recorded("nov.csv", "checking", KIOSK);
    env.undo(&batch);
    let input = json!({ "name": "checking", "kind": "checking", "currency": "USD" });
    let change = json!({ "id": env.accounts["checking"], "input": input });
    let refused = env.refused("account_update", change);
    assert_eq!(refused.code, ErrorCode::CurrencyMismatch);
    assert_eq!(field_of(&refused), ["currency"]);
}

#[test]
fn after_undo_no_transaction_comes_back_alone() {
    let mut env = Env::new("after-restore");
    let batch = env.recorded("nov.csv", "checking", TWO);
    let [kept, gone] = [2, 3].map(|line| env.row(&batch, line)["matchedEntryId"].clone());
    // While its import stands it does.
    env.delete(&kept);
    env.ok("tx_restore", json!({ "id": kept }));
    env.delete(&gone);
    let bought = "Fecha;Detalle;Monto;Cuota\n02/11/2026;TELEVISOR;-10.000;01/03\n";
    let bought = env.stage_csv("tarjeta.csv", "card", bought);
    env.change(&bought, &[2], json!({ "categoryId": food() }));
    env.record(&bought);
    let purchase = env.row(&bought, 2)["matchedEntryId"].clone();
    env.undo(&batch);
    env.undo(&bought);
    for id in [kept, gone, purchase] {
        assert!(id.is_string());
        let before = env.ledger();
        let refused = env.refused("tx_restore", json!({ "id": id }));
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert_eq!(env.ledger(), before);
    }
}

/// It was there before the import that joined it, so it is the user's again.
#[test]
fn after_undo_a_transaction_that_was_there_can_still_be_deleted_and_restored() {
    let mut env = Env::new("after-joined");
    let by_hand = env.spend("checking", "2026-11-10", "KIOSCO", 5_000);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    env.choose(&batch, 2, json!({ "type": "merge", "entryId": by_hand }));
    env.record(&batch);
    env.undo(&batch);
    env.delete(&json!(by_hand));
    let refused = env.refused("account_update", opening(&env, "checking", 900_000));
    assert_eq!(field_of(&refused), ["openingBalance.amount"]);
    env.ok("tx_restore", json!({ "id": by_hand }));
    assert_eq!(env.balance("checking"), "-5000");
}

// ───────────────────────────── what stops it or is warned about ─────────────────────────────

#[test]
fn c36_a_reconciled_transaction_blocks_the_undo() {
    // Created, and converted, closed on either side: each would have to change.
    for (is_converted, side) in [(false, "checking"), (true, "checking"), (true, "savings")] {
        let mut env = Env::new(&format!("undo-36-{is_converted}-{side}"));
        let (entry, batch) = if is_converted {
            let (entry, batch) = conversion(&mut env, "checking");
            env.record(&batch);
            (entry, batch)
        } else {
            let batch = env.recorded("nov.csv", "checking", KIOSK);
            (text(&env.tx_at(&batch, 2)["id"]), batch)
        };
        env.close_side(&entry, side);
        let preview = env.preview(&batch);
        let tx = env.tx(&entry);
        assert_eq!(
            preview["blockers"],
            json!([{ "entryId": entry, "date": "2026-11-10", "description": tx["description"],
                     "reason": "reconciled", "participantName": null, "accountId": null }])
        );
        let error = env.refused("import_undo", with(&preview));
        assert_eq!(error.code, ErrorCode::Conflict);
    }
}

/// A transaction is closed whole, as for `tx_update`, whichever side the statement is of.
#[test]
fn c36_a_merged_transfer_closed_on_its_other_side_blocks_the_undo() {
    let mut env = Env::new("undo-36-merged");
    let input = json!({ "type": "transfer", "fromAccountId": env.accounts["checking"],
        "toAccountId": env.accounts["savings"], "amount": clp(5_000), "date": "2026-11-10",
        "description": "Kiosco" });
    let entry = text(&env.ok("tx_create", json!({ "input": input }))["id"]);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    env.choose(&batch, 2, json!({ "type": "merge", "entryId": entry }));
    env.record(&batch);
    assert_eq!(env.statuses(&entry), ["cleared", "pending"]);
    env.close_side(&entry, "savings");
    assert_eq!(env.preview(&batch)["blockers"][0]["entryId"], json!(entry));
}

#[test]
fn c36_every_transaction_that_blocks_is_listed_by_date() {
    let mut env = Env::new("undo-36-many");
    let csv = "Fecha;Detalle;Monto\n12/11/2026;FERIA;-7.000\n10/11/2026;KIOSCO;-5.000\n";
    let batch = env.recorded("nov.csv", "checking", csv);
    // Created in the order of their dates, and one moved since.
    let first = text(&env.row(&batch, 3)["matchedEntryId"]);
    let input = expense(&env, "checking", "2026-11-14", "Kiosco", 5_000);
    env.ok("tx_update", json!({ "id": first, "input": input }));
    env.reconcile(&first);
    env.sql(
        "UPDATE posting SET status = 'reconciled', reconciliation_id = 'closed'
             WHERE account_id IS NOT NULL",
    );
    let blockers = array(&env.preview(&batch)["blockers"]);
    let dates: Vec<&Value> = blockers.iter().map(|b| &b["date"]).collect();
    assert_eq!(dates, ["2026-11-12", "2026-11-14"]);
}

#[test]
fn c36_a_share_already_paid_back_blocks_the_undo_until_it_is_deleted() {
    let mut env = Env::new("undo-36-friend");
    let mut split = env.household();
    split["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    let batch = env.stage_csv("nov.csv", "mine", TWO);
    env.change(&batch, &[2, 3], json!({ "categoryId": food() }));
    env.share(&batch, &[2], &split);
    env.record(&batch);
    let friend = env.ok("participant_list", json!({}))[0]["id"].clone();
    let shares = env.lines("SELECT id FROM entry_share WHERE participant_id IS NOT NULL");
    let paid = json!({ "participantId": friend, "shareIds": shares,
        "toAccountId": env.accounts["mine"], "date": "2026-11-25" });
    let paid = env.ok("reimbursement_create", json!({ "input": paid }));
    let preview = env.preview(&batch);
    let entry = env.row(&batch, 2)["matchedEntryId"].clone();
    assert_eq!(
        preview["blockers"],
        json!([{ "entryId": entry, "date": "2026-11-10", "description": "KIOSCO",
                 "reason": "reimbursed", "participantName": "Amistad Inventada",
                 "accountId": null }])
    );
    let error = env.refused("import_undo", with(&preview));
    assert_eq!(error.code, ErrorCode::Conflict);
    env.delete(&paid["id"]);
    assert_eq!(counts(&env.undo(&batch))[0], 2);
}

#[test]
fn c37_a_later_import_that_joined_is_named() {
    let mut env = Env::new("undo-37");
    let csv = "Fecha;Detalle;Monto\n20/11/2026;ABONO;9.000\n21/11/2026;ABONO;8.000\n";
    let card = env.stage_csv("tarjeta.csv", "card", csv);
    let from = json!({ "type": "transfer", "accountId": env.accounts["checking"] });
    env.choose(&card, 2, from.clone());
    env.choose(&card, 3, from);
    env.record(&card);
    let csv =
        "Fecha;Detalle;Monto\n20/11/2026;PAGO TARJETA;-9.000\n21/11/2026;PAGO TARJETA;-8.000\n";
    let checking = env.stage_csv("cuenta.csv", "checking", csv);
    env.record(&checking);
    assert_eq!(env.entries(), 2);
    let preview = env.undo(&card);
    assert_eq!(counts(&preview), json!([2, 0, 0, 0]));
    assert_eq!(
        preview["laterMerges"],
        json!([{ "count": 2, "fileName": "cuenta.csv" }])
    );
    assert_eq!(env.entries(), 0);
    // The later one is undone too, with nothing left to do.
    assert_eq!(counts(&env.undo(&checking)), json!([0, 0, 0, 0]));
    assert_eq!(env.balance("card"), "0");
}

/// What a later import wrote isn't an edit of the user's.
#[test]
fn c37_a_created_transaction_that_a_later_import_converted_was_not_edited() {
    let mut env = Env::new("undo-37-converted");
    let csv = "Fecha;Detalle;Monto\n10/11/2026;A MIS AHORROS;-5.000\n";
    let first = env.recorded("cuenta.csv", "checking", csv);
    let entry = text(&env.row(&first, 2)["matchedEntryId"]);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let second = env.stage_csv("ahorro.csv", "savings", csv);
    env.choose(&second, 2, json!({ "type": "convert", "entryId": entry }));
    env.record(&second);
    assert_eq!(env.tx(&entry)["kind"], "transfer");
    let preview = env.preview(&first);
    assert_eq!(counts(&preview), json!([1, 0, 0, 0]));
    assert_eq!(
        preview["laterMerges"],
        json!([{ "count": 1, "fileName": "ahorro.csv" }])
    );
    let input = json!({ "type": "transfer", "fromAccountId": env.accounts["checking"],
        "toAccountId": env.accounts["savings"], "amount": clp(5_000), "date": "2026-11-10",
        "description": "Texto nuevo" });
    env.ok("tx_update", json!({ "id": entry, "input": input }));
    assert_eq!(counts(&env.undo(&first)), json!([1, 1, 0, 0]));
}

#[test]
fn c37_a_settlement_since_is_warned_about() {
    for is_since in [true, false] {
        let mut env = Env::new(&format!("undo-37-{is_since}"));
        let split = env.household();
        let partner = split["parts"][1]["memberId"].clone();
        env.account(
            "theirs",
            json!({ "kind": "checking", "scope": "personal", "ownerMemberId": partner,
                    "visibility": "shared_full" }),
        );
        let pay = |env: &mut Env| {
            let input = json!({ "fromAccountId": env.accounts["theirs"],
                "toAccountId": env.accounts["mine"], "amount": clp(1_000),
                "date": "2026-11-25" });
            env.ok("settlement_create", json!({ "input": input }));
        };
        let mut shared = expense(&env, "mine", "2026-11-01", "Antes", 2_000);
        shared["split"] = split.clone();
        env.ok("tx_create", json!({ "input": shared }));
        if !is_since {
            pay(&mut env);
        }
        let batch = env.stage_csv("nov.csv", "mine", TWO);
        env.change(&batch, &[2, 3], json!({ "categoryId": food() }));
        env.share(&batch, &[2], &split);
        env.record(&batch);
        if is_since {
            pay(&mut env);
        }
        assert_eq!(env.undo(&batch)["changesSettlement"], is_since);
    }
}

#[test]
fn c37_a_settlement_since_says_nothing_of_what_is_not_shared() {
    let mut env = Env::new("undo-37-alone");
    let split = env.household();
    let partner = split["parts"][1]["memberId"].clone();
    env.account(
        "theirs",
        json!({ "kind": "checking", "scope": "personal", "ownerMemberId": partner,
                "visibility": "shared_full" }),
    );
    let mut shared = expense(&env, "mine", "2026-11-01", "Antes", 2_000);
    shared["split"] = split.clone();
    env.ok("tx_create", json!({ "input": shared }));
    // One line is nobody else's, and the other is shared with a friend.
    let mut friend = split;
    friend["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    let batch = env.stage_csv("nov.csv", "mine", TWO);
    env.change(&batch, &[2, 3], json!({ "categoryId": food() }));
    env.share(&batch, &[2], &friend);
    env.record(&batch);
    let input = json!({ "fromAccountId": env.accounts["theirs"],
        "toAccountId": env.accounts["mine"], "amount": clp(1_000), "date": "2026-11-25" });
    env.ok("settlement_create", json!({ "input": input }));
    assert_eq!(env.undo(&batch)["changesSettlement"], false);
}

#[test]
fn c38_what_changed_since_the_preview_is_shown_again_first() {
    let mut env = Env::new("undo-38");
    let batch = env.recorded("nov.csv", "checking", TWO);
    let other = "Fecha;Detalle;Monto\n01/10/2026;OTRO;-1.000\n";
    let other = env.recorded("oct.csv", "checking", other);
    let old = env.preview(&batch);
    // Nothing of this import: the preview still holds.
    env.spend("checking", "2026-11-30", "Aparte", 100);
    assert_eq!(env.preview(&batch)["token"], old["token"]);

    let entry = env.row(&batch, 2)["matchedEntryId"].clone();
    for amount in [5_500, 5_600] {
        // The second edit changes no count, and still it is another preview.
        let before = env.preview(&batch);
        let input = expense(&env, "checking", "2026-11-10", "Kiosco", amount);
        env.ok("tx_update", json!({ "id": entry, "input": input }));
        let contents = env.contents();
        let answer = env.ok("import_undo", with(&before));
        assert_eq!(env.contents(), contents);
        let now = env.preview(&batch);
        assert_eq!(answer, json!({ "type": "preview_changed", "preview": now }));
        assert_ne!(now["token"], before["token"]);
        assert_eq!(now["editedCount"], 1);
    }
    let foreign = env.preview(&other)["token"].clone();
    for token in [foreign, json!(""), json!("no")] {
        let contents = env.contents();
        let input = json!({ "input": { "batchId": batch["id"], "token": token } });
        assert_eq!(env.ok("import_undo", input)["type"], "preview_changed");
        assert_eq!(env.contents(), contents);
    }
}

/// None of these writes to a transaction of the import.
#[test]
fn c38_what_changed_around_the_import_is_shown_again_first() {
    let stale = |env: &mut Env, old: &Value| {
        let contents = env.contents();
        assert_eq!(env.ok("import_undo", with(old))["type"], "preview_changed");
        assert_eq!(env.contents(), contents);
    };
    let mut env = Env::new("undo-38-item");
    let item = env.bill("checking", &Value::Null);
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    env.record(&batch);
    let old = env.preview(&batch);
    let next = json!({ "ruleId": item["id"], "occurrenceDate": "2026-12-05" });
    env.ok("recurring_skip", json!({ "input": next }));
    stale(&mut env, &old);

    let mut env = Env::new("undo-38-category");
    let (_, batch) = conversion(&mut env, "checking");
    env.record(&batch);
    let old = env.preview(&batch);
    env.merge_category(&food(), &housing());
    stale(&mut env, &old);

    let mut env = Env::new("undo-38-later");
    let csv = "Fecha;Detalle;Monto\n20/11/2026;ABONO;9.000\n";
    let card = env.stage_csv("tarjeta.csv", "card", csv);
    let from = json!({ "type": "transfer", "accountId": env.accounts["checking"] });
    env.choose(&card, 2, from);
    env.record(&card);
    let old = env.preview(&card);
    let csv = "Fecha;Detalle;Monto\n20/11/2026;PAGO TARJETA;-9.000\n";
    let checking = env.stage_csv("cuenta.csv", "checking", csv);
    env.record(&checking);
    assert_eq!(env.entries(), 1);
    stale(&mut env, &old);
}

#[test]
fn c39_only_a_committed_import_of_this_mac_can_be_undone() {
    let mut env = Env::new("undo-39");
    let undone = env.recorded("uno.csv", "checking", KIOSK);
    env.undo(&undone);
    let foreign = "Fecha;Detalle;Monto\n01/10/2026;OTRO;-1.000\n";
    let foreign = env.recorded("dos.csv", "checking", foreign);
    env.sql(&format!(
        "DELETE FROM import_batch_local WHERE batch_id = '{}'",
        text(&foreign["id"])
    ));
    let open = env.stage_csv("tres.csv", "savings", TWO);
    let discarded = env.stage_csv("cuatro.csv", "card", TWO);
    env.ok("import_discard", json!({ "id": discarded["id"] }));
    let ids = [&undone, &foreign, &open, &discarded].map(|b| b["id"].clone());
    for id in ids.into_iter().chain([json!(NOBODY)]) {
        let asked = env.refused("import_undo_preview", json!({ "id": id }));
        let input = json!({ "input": { "batchId": id, "token": "t" } });
        let tried = env.refused("import_undo", input);
        assert_eq!(
            [asked.code, tried.code],
            [ErrorCode::NotFound, ErrorCode::NotFound]
        );
    }
}

// ───────────────────────────── all or nothing, privacy and time ─────────────────────────────

#[test]
fn c40_a_balance_out_of_range_is_refused_whole() {
    let mut env = Env::new("undo-40-range");
    let huge = env.spend("checking", "2026-10-01", "Enorme", 1);
    env.spend("checking", "2026-10-02", "Otro", 3_000);
    let csv = "Fecha;Detalle;Monto\n10/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    let from = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&batch, 2, from);
    env.record(&batch);
    // Only what the import brought keeps the account within range.
    env.sql(&format!(
        "UPDATE posting SET amount_minor = CASE WHEN account_id IS NULL THEN {0} ELSE -{0} END
             WHERE entry_id = '{huge}'",
        i64::MAX
    ));
    let preview = env.preview(&batch);
    let error = env.refused("import_undo", with(&preview));
    assert_eq!(error.code, ErrorCode::Validation);
}

#[test]
fn c40_a_failure_while_undoing_leaves_everything_as_it_was() {
    let mut env = Env::new("undo-40");
    let batch = env.recorded("nov.csv", "checking", TWO);
    let preview = env.preview(&batch);
    // With room for only one of something: a deleted transaction, and the import's own record.
    for index in [
        "journal_entry(kind) WHERE deleted = 1",
        "change_log(op) WHERE entity = 'import_batch'",
    ] {
        env.sql(&format!("CREATE UNIQUE INDEX stop ON {index}"));
        let error = env.refused("import_undo", with(&preview));
        assert_eq!(error.code, ErrorCode::Internal, "{index}");
        env.sql("DROP INDEX stop");
    }
    assert_eq!(env.ok("import_undo", with(&preview))["type"], "undone");
}

#[test]
fn c40_something_undo_does_not_know_stops_it() {
    let mut env = Env::new("undo-40-unknown");
    let batch = env.recorded("nov.csv", "checking", KIOSK);
    env.sql(&format!(
        "INSERT INTO import_change (batch_id, seq, unit, entity, entity_id, op, field, old_json,
             new_json) VALUES ('{}', 1, 1, 'budget_line', 'x', 'updated', 'amount_minor', '1', '2')",
        text(&batch["id"])
    ));
    let error = env.refused("import_undo_preview", json!({ "id": batch["id"] }));
    assert_eq!(error.code, ErrorCode::Internal);
}

#[test]
fn c40_open_reviews_are_matched_again() {
    let mut env = Env::new("undo-40-open");
    env.category_rule("kiosco");
    let batch = env.recorded("nov.csv", "checking", KIOSK);
    let open = "Fecha;Detalle;Monto\n10/11/2026;Compra Kiosco;-5.000\n";
    let open = env.stage_csv("otra.csv", "checking", open);
    let entry = env.row(&batch, 2)["matchedEntryId"].clone();
    let offers = |env: &mut Env| {
        let row = env.row(&open, 2);
        let found = array(&row["candidates"]);
        found.iter().any(|c| c["entryId"] == entry)
    };
    assert!(offers(&mut env));
    env.undo(&batch);
    assert!(!offers(&mut env));
    assert_eq!(env.row(&open, 2)["decision"], "create");
}

#[test]
fn c41_what_undo_writes_is_logged_and_as_private_as_its_rows() {
    let mut env = Env::new("undo-41");
    for (batch, ..) in every_kind(&mut env) {
        env.record(&batch);
        let (before, skip) = (replicated(&env), env.logged(0).len());
        env.undo(&batch);
        let after = replicated(&env);
        let changed = after
            .iter()
            .filter(|(id, row)| before.get(*id) != Some(row));
        let changed: BTreeSet<&String> = changed.map(|(id, _)| id).collect();
        let sql = "SELECT entity || ' ' || entity_id FROM change_log ORDER BY seq";
        let logged = env.lines(sql).split_off(skip);
        assert_eq!(logged.iter().collect::<BTreeSet<_>>(), changed);
    }
    for (account, other, label) in [
        ("checking", "savings", "household"),
        ("checking", "hidden", "private"),
        ("hidden", "savings", "private"),
        ("checking", "summary", "private"),
    ] {
        let mut env = Env::new(&format!("undo-41-{account}-{other}"));
        env.own("hidden", "checking", "private");
        env.own("summary", "checking", "shared_summary");
        let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n11/11/2026;TRASPASO;-6.000\n";
        let batch = env.stage_csv("nov.csv", account, csv);
        env.change(&batch, &[2], json!({ "categoryId": food() }));
        let to = json!({ "type": "transfer", "accountId": env.accounts[other] });
        env.choose(&batch, 3, to);
        env.record(&batch);
        // Its record says the same whatever became of what it wrote.
        let moved = env.row(&batch, 3)["matchedEntryId"].clone();
        env.delete(&moved);
        let skip = env.logged(0).len();
        env.undo(&batch);
        let logged = env.logged(skip);
        let of_import: Vec<&String> = logged.iter().filter(|l| l.starts_with("import_")).collect();
        assert_eq!(of_import, [&format!("import_batch|upsert|{label}")]);
        if account == "hidden" {
            assert!(logged.iter().all(|l| l.ends_with("|private")), "{logged:?}");
        }
    }
}

#[test]
fn c41_each_row_is_logged_as_private_as_what_it_touches() {
    // By row: its entity, its id and its label, from the undo on.
    let labels = |env: &Env, skip: usize| {
        let sql = "SELECT entity || ' ' || entity_id || ' ' || visibility FROM change_log
                       ORDER BY seq";
        env.lines(sql).split_off(skip)
    };
    let of = |env: &Env, logged: &[String], entry: &str| -> BTreeSet<String> {
        let legs = format!("SELECT id FROM posting WHERE entry_id = '{entry}'");
        let mut ids = env.lines(&legs);
        ids.push(entry.to_owned());
        let its = logged
            .iter()
            .filter(|l| ids.iter().any(|id| l.contains(id)));
        its.map(|l| l.rsplit(' ').next().unwrap().to_owned())
            .collect()
    };
    let only = |label: &str| BTreeSet::from([label.to_owned()]);

    // Two that the import created, one of them with a leg on a private account.
    let mut env = Env::new("undo-41-created");
    env.own("hidden", "checking", "private");
    let batch = env.stage_csv("nov.csv", "checking", TWO);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    let to = json!({ "type": "transfer", "accountId": env.accounts["hidden"] });
    env.choose(&batch, 3, to);
    env.record(&batch);
    let [open, hidden] = [2, 3].map(|line| text(&env.row(&batch, line)["matchedEntryId"]));
    let skip = env.logged(0).len();
    env.undo(&batch);
    let logged = labels(&env, skip);
    assert_eq!(of(&env, &logged, &open), only("household"));
    assert_eq!(of(&env, &logged, &hidden), only("private"));

    // One that it converted, and an item that it paid.
    for (account, label) in [("checking", "household"), ("hidden", "private")] {
        let mut env = Env::new(&format!("undo-41-changed-{account}"));
        env.own("hidden", "checking", "private");
        let (entry, batch) = conversion(&mut env, account);
        env.record(&batch);
        let skip = env.logged(0).len();
        env.undo(&batch);
        let logged = labels(&env, skip);
        assert_eq!(of(&env, &logged, &entry), only(label));

        let item = env.bill(account, &Value::Null);
        let batch = env.stage_csv("nov.csv", account, RENT);
        env.record(&batch);
        let skip = env.logged(0).len();
        env.undo(&batch);
        let wanted = format!("recurring_rule {} {label}", text(&item["id"]));
        assert!(labels(&env, skip).contains(&wanted), "{wanted}");
    }
}

/// Every change of a private account's import is private. One of a shared account's isn't, wherever
/// one of its transactions was moved: the other Mac has to know that it was undone.
#[test]
fn c41_the_record_is_open_only_while_its_account_is() {
    for (change, label) in [
        ("private", "private"),
        ("shared_summary", "private"),
        ("moved", "household"),
    ] {
        let mut env = Env::new(&format!("undo-41-since-{change}"));
        env.own("own", "checking", "shared_full");
        env.own("hidden", "checking", "private");
        let batch = env.recorded("nov.csv", "own", TWO);
        if change == "moved" {
            let entry = env.row(&batch, 2)["matchedEntryId"].clone();
            let input = expense(&env, "hidden", "2026-11-10", "Kiosco", 5_000);
            env.ok("tx_update", json!({ "id": entry, "input": input }));
        } else {
            let me = env.ok("app_bootstrap", json!({}))["me"]["id"].clone();
            let input = json!({ "name": "own", "kind": "checking", "currency": "CLP",
                "scope": "personal", "ownerMemberId": me, "visibility": change });
            let input = json!({ "id": env.accounts["own"], "input": input });
            env.ok("account_update", input);
        }
        let skip = env.logged(0).len();
        env.undo(&batch);
        let logged = env.logged(skip);
        let wanted = format!("import_batch|upsert|{label}");
        assert!(logged.contains(&wanted), "{change}: {logged:?}");
        if change == "private" {
            assert!(logged.iter().all(|l| l.ends_with("|private")), "{logged:?}");
        }
    }
}

#[test]
fn c41_neither_a_log_nor_an_error_says_what_the_import_holds() {
    let mut env = Env::new("undo-41-log");
    let log = Sink::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let csv = "Fecha;Detalle;Monto\n\
               01/11/2026;Secreto Uno;-7.654.321\n\
               02/11/2026;Secreto Dos;-8.765.432\n";
    let mut errors = Vec::new();
    // With one subscriber alive, a test on another thread that logs first turns the line off for
    // all. With two, each is asked.
    let _second = tracing::Dispatch::new(tracing_subscriber::registry());
    tracing::subscriber::with_default(subscriber, || {
        let batch = env.recorded("reservado.csv", "checking", csv);
        let preview = env.preview(&batch);
        env.sql("CREATE UNIQUE INDEX stop ON journal_entry(kind) WHERE deleted = 1");
        errors.push(env.refused("import_undo", with(&preview)));
        env.sql("DROP INDEX stop");
        let entry = text(&env.row(&batch, 2)["matchedEntryId"]);
        env.reconcile(&entry);
        let blocked = env.preview(&batch);
        errors.push(env.refused("import_undo", with(&blocked)));
        env.sql(
            "UPDATE posting SET status = 'cleared', reconciliation_id = NULL
                 WHERE status = 'reconciled'",
        );
        env.undo(&batch);
        errors.push(env.refused("import_undo", with(&preview)));
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("\"import_undo\""));
    let said = format!("{log}{errors:?}{}", json!(errors)).to_lowercase();
    for word in [
        "reservado",
        ".csv",
        "secreto",
        "7654321",
        "7.654.321",
        "8765432",
        "8.765.432",
    ] {
        assert!(!said.contains(word), "{word}");
    }
}

#[test]
fn c41_undoing_is_reported_once_accepted_and_cannot_be_cancelled() {
    let mut env = Env::new("undo-41-steps");
    let batch = env.recorded("nov.csv", "checking", TWO);
    let control = env.app.import_control();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let (stop, sink) = (control.clone(), Arc::clone(&heard));
    control.on_progress(move |p| {
        if let Some(p) = p {
            let step = json!([p.step, p.done, p.total]);
            sink.lock().unwrap().push((step, stop.cancel()));
        }
    });
    let refused = json!({ "input": { "batchId": batch["id"], "token": "no" } });
    env.ok("import_undo", refused);
    assert!(heard.lock().unwrap().is_empty());
    env.undo(&batch);
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard.first(), Some(&(json!(["undoing", 0, 2]), false)));
    assert_eq!(heard.last(), Some(&(json!(["undoing", 2, 2]), false)));
    assert!(control.progress().is_none());
}

#[test]
fn c42_many_rows_are_undone_with_the_clock_behind() {
    let mut env = Env::new("undo-42-clock");
    let batch = many_shared(&mut env, "checking", 20_000);
    env.record(&batch);
    env.sql(
        "UPDATE change_log SET hlc = (((max >> 16) + 3600000) << 16) + 10000
         FROM (SELECT max(hlc) AS max FROM change_log)
         WHERE seq = (SELECT max(seq) FROM change_log)",
    );
    let ahead = "SELECT CAST(max(hlc >> 16) AS TEXT) FROM change_log";
    let before = env.lines(ahead);
    let preview = env.undo(&batch);
    assert_eq!(preview["deletedCount"], 20_000);
    assert_eq!(env.entries(), 0);
    // The counter did fill up, and every change still comes after the one before.
    assert_ne!(env.lines(ahead), before);
    let out_of_order = "SELECT CAST(seq AS TEXT) FROM
        (SELECT seq, hlc, lag(hlc) OVER (ORDER BY seq) AS last FROM change_log)
        WHERE hlc <= last";
    assert_eq!(env.lines(out_of_order), Vec::<String>::new());
}

#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn c42_undo_is_within_its_budget() {
    let mut slow = Vec::new();
    for (rows, most) in [(500_usize, 2_000), (20_000, 30_000)] {
        for kind in ["plain", "checking", "credit_card", "merged"] {
            let mut env = Env::new(&format!("undo-42-{kind}-{rows}"));
            env.record_many();
            let batch = match kind {
                "plain" => many(&mut env, rows),
                "merged" => env.stage_csv("nov.csv", "savings", KIOSK),
                kind => many_shared(&mut env, kind, rows),
            };
            if kind == "merged" {
                env.choose(&batch, 2, json!({ "type": "skip" }));
            }
            env.record(&batch);
            if kind == "merged" {
                // As if it had marked that many recorded transactions "Liquidado".
                env.sql(&format!(
                    "INSERT INTO import_change
                         (batch_id, seq, unit, entity, entity_id, op, field, old_json, new_json)
                     SELECT '{}', n, n, 'posting', id, 'updated', 'status', '\"pending\"',
                         '\"cleared\"'
                     FROM (SELECT id, row_number() OVER (ORDER BY id) AS n FROM posting
                           WHERE entry_id LIKE 'e%' AND account_id IS NOT NULL LIMIT {rows})",
                    text(&batch["id"])
                ));
            }
            if kind == "plain" {
                // As if it had paid an item too: the log of every row is read for it.
                let item = env.bill("checking", &Value::Null);
                env.sql(&format!(
                    "INSERT INTO import_change
                         (batch_id, seq, unit, entity, entity_id, op, field, old_json, new_json)
                     VALUES ('{}', 99999, 99999, 'recurring_rule', '{}', 'updated', 'next_date',
                         '\"2026-11-05\"', '\"2026-12-05\"')",
                    text(&batch["id"]),
                    text(&item["id"])
                ));
            }
            let ask = ("import_undo_preview", json!({ "id": batch["id"] }));
            let preview = timed(&mut env, &mut slow, rows, ask, most);
            let undo = ("import_undo", with(&preview));
            let answer = timed(&mut env, &mut slow, rows, undo, most);
            assert_eq!(answer["type"], "undone", "{kind}");
            if kind == "merged" {
                assert_eq!(preview["restoredCount"], rows);
            }
        }
    }
    assert!(slow.is_empty(), "{slow:#?}");
}
