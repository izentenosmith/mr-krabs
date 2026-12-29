//! What Commit writes for each kind of row (REQ-512): criteria 3 to 15 of Commit's brief.

use pretty_assertions::assert_eq;

use super::edits::{pair, salary, unclear_transfer};
use super::*;

impl Env {
    /// Commits a review and gives the import as it is afterwards.
    pub(super) fn record(&mut self, batch: &Value) -> Value {
        let answer = self.ok("import_commit", json!({ "id": batch["id"] }));
        assert_eq!(answer["type"], "committed", "{answer}");
        answer["batch"].clone()
    }
    /// Commits a review that needs the user again, and gives the lines that went back.
    pub(super) fn sent_back(&mut self, batch: &Value) -> Vec<Value> {
        let (before, logged) = (self.ledger(), self.logged(0).len());
        let answer = self.ok("import_commit", json!({ "id": batch["id"] }));
        assert_eq!(answer["type"], "needs_review", "{answer}");
        assert_eq!(answer["budgetsChanged"], false);
        assert_eq!(self.ledger(), before);
        assert_eq!(self.logged(logged), Vec::<String>::new());
        assert_eq!(self.get(batch)["status"], "staged");
        let rows = self.rows(batch);
        let row_ids = array(&answer["rowIds"]);
        let back = rows.iter().filter(|r| row_ids.contains(&r["id"]));
        back.map(|r| {
            assert_eq!(r["decision"], "pending", "{r}");
            r["line"].clone()
        })
        .collect()
    }
    /// The transaction of a line that was committed.
    pub(super) fn tx_at(&mut self, batch: &Value, line: u32) -> Value {
        let id = self.row(batch, line)["matchedEntryId"].clone();
        self.ok("tx_get", json!({ "id": id }))
    }
    pub(super) fn tx(&mut self, id: &str) -> Value {
        self.ok("tx_get", json!({ "id": id }))
    }
    pub(super) fn balance(&mut self, account: &str) -> String {
        let id = json!(self.accounts[account]);
        let list = self.ok("account_list", json!({ "query": { "view": "combined" } }));
        let list = array(&list);
        let found = list.iter().find(|a| a["account"]["id"] == id);
        text(&found.expect("an account")["balance"]["minor"])
    }
    pub(super) fn entries(&self) -> usize {
        self.lines("SELECT id FROM journal_entry WHERE deleted = 0")
            .len()
    }
    /// Closes the statement that holds a transaction (nothing in the app does yet).
    pub(super) fn reconcile(&self, entry: &str) {
        self.sql(&format!(
            "INSERT INTO reconciliation (id, account_id, statement_date, statement_balance_minor,
                 status, hlc, hlc_device)
             SELECT 'closed', account_id, '2026-11-30', 0, 'balanced', 1, 'd' FROM posting
                 WHERE account_id IS NOT NULL AND entry_id = '{entry}' LIMIT 1;
             UPDATE posting SET status = 'reconciled', reconciliation_id = 'closed'
                 WHERE account_id IS NOT NULL AND entry_id = '{entry}'"
        ));
    }
    /// A personal account of the first member, with a card's days when it is one.
    pub(super) fn own(&mut self, name: &'static str, kind: &str, visibility: &str) {
        let me = self.ok("app_bootstrap", json!({}))["me"]["id"].clone();
        let mut input = json!({ "kind": kind, "scope": "personal", "ownerMemberId": me,
                                "visibility": visibility });
        if kind == "credit_card" {
            input["statementDay"] = json!(10);
            input["dueDay"] = json!(25);
        }
        self.account(name, input);
    }
    /// A monthly bill of the 5th, from November on.
    pub(super) fn bill(&mut self, account: &str, split: &Value) -> Value {
        let item = json!({ "name": "Arriendo", "kind": "bill",
            "template": { "type": "expense", "accountId": self.accounts[account],
                "categoryId": housing() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": "2026-11-05", "split": split,
            "amount": { "mode": "exact", "amount": clp(400_000) } });
        self.ok("recurring_upsert", json!({ "input": item }))
    }
    pub(super) fn item(&mut self, id: &Value) -> Value {
        let items = array(&self.ok("recurring_list", json!({})));
        let found = items.iter().find(|i| i["id"] == *id);
        found.expect("an item").clone()
    }
}

/// `[created, merged, skipped]`.
pub(super) fn done(batch: &Value) -> Value {
    json!([
        batch["createdCount"],
        batch["mergedCount"],
        batch["skippedCount"]
    ])
}
const RENT: &str = "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n";
const KIOSK: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n";

pub(super) fn expense(env: &Env, account: &str, date: &str, text: &str, amount: i64) -> Value {
    json!({ "type": "expense", "accountId": env.accounts[account], "categoryId": food(),
            "amount": clp(amount), "date": date, "description": text })
}

// ───────────────────────────── new transactions ─────────────────────────────

#[test]
fn c03_a_review_becomes_the_transactions_it_shows() {
    let mut env = Env::new("commit-03");
    env.category_rule("farmacia");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    let typed = json!({ "description": "Remedios", "memo": "con receta" });
    env.change(&batch, &[2], typed);
    env.change(&batch, &[3], json!({ "categoryId": food() }));
    env.change(&batch, &[4], json!({ "categoryId": salary() }));

    let done_batch = env.record(&batch);

    assert_eq!(
        json!([
            done_batch["status"],
            done_batch["canUndo"],
            done(&done_batch)
        ]),
        json!(["committed", true, [3, 0, 0]])
    );
    assert!(done_batch["committedAt"].is_string());
    let checking = json!(env.accounts["checking"]);
    let written: Vec<Value> = [2, 3, 4]
        .iter()
        .map(|line| {
            let tx = env.tx_at(&batch, *line);
            assert_eq!(tx["accountId"], checking);
            json!([
                tx["kind"],
                tx["date"],
                tx["description"],
                tx["memo"],
                tx["amount"]["minor"],
                tx["categoryId"],
                tx["status"]
            ])
        })
        .collect();
    assert_eq!(
        json!(written),
        json!([
            [
                "expense",
                "2026-11-01",
                "Remedios",
                "con receta",
                "990",
                pharmacy(),
                "cleared"
            ],
            [
                "expense",
                "2026-11-03",
                "Tienda Inventada",
                "",
                "1500",
                food(),
                "cleared"
            ],
            [
                "income",
                "2026-11-02",
                "Abono Imaginario",
                "",
                "20000",
                salary(),
                "cleared"
            ],
        ])
    );
    let of_import = format!(
        "SELECT id FROM journal_entry WHERE import_batch_id = '{}'",
        text(&batch["id"])
    );
    assert_eq!(env.lines(&of_import).len(), 3);
    assert_eq!(env.balance("checking"), "17510");
    let query = json!({ "from": "2026-11", "to": "2026-11", "view": "combined" });
    let spent = env.ok("report_spending", json!({ "query": query }));
    assert_eq!(spent["total"]["minor"], "2490");
    let listed = env.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        json!([listed[0]["status"], done(&listed[0])]),
        json!(["committed", [3, 0, 0]])
    );
}

#[test]
fn c04_a_review_that_is_not_ready_or_not_open_is_refused() {
    let mut env = Env::new("commit-04");
    env.category_rule("farmacia");
    let batch = env.stage_csv("nov.csv", "checking", SMALL);
    let commit = json!({ "id": batch["id"] });
    let error = env.refused("import_commit", commit.clone());
    assert_eq!(error.code, ErrorCode::Validation);
    env.change(&batch, &[3, 4], json!({ "choice": { "type": "skip" } }));
    let done_batch = env.record(&batch);
    assert_eq!(done(&done_batch), json!([1, 0, 2]));
    let discarded = env.stage_csv("dic.csv", "savings", SMALL);
    env.ok("import_discard", json!({ "id": discarded["id"] }));
    for id in [&batch["id"], &discarded["id"], &json!(NOBODY)] {
        let error = env.refused("import_commit", json!({ "id": id }));
        assert_eq!(error.code, ErrorCode::NotFound);
    }
}

/// The price leaves interest, which never had a category: nothing changed, so it isn't sent back.
#[test]
fn c04_a_purchase_whose_interest_has_no_category_is_not_ready() {
    let mut env = Env::new("commit-04-interest");
    let csv = "Fecha;Detalle;Monto;Cuota\n02/11/2026;SOFA;-10.000;01/03\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let price = json!({ "categoryId": food(), "cashPrice": "27.000" });
    env.change(&batch, &[2], price);
    let error = env.refused("import_commit", json!({ "id": batch["id"] }));
    assert_eq!(error.code, ErrorCode::Validation);
}

#[test]
fn c04_a_row_that_adds_nothing_writes_nothing() {
    let mut env = Env::new("commit-04-nothing");
    let sofa = json!({ "type": "installment_purchase", "accountId": env.accounts["card"],
        "categoryId": food(), "price": clp(30_000), "installments": 3,
        "installmentAmount": clp(10_000), "firstDueMonth": "2026-10",
        "date": "2026-10-02", "description": "Sofa" });
    env.ok("tx_create", json!({ "input": sofa }));
    let csv = "Fecha;Detalle;Monto;Cuota\n\
               02/11/2026;SOFA;-10.000;02/03\n\
               02/11/2026;REFRIGERADOR;-20.000;04/06\n\
               03/11/2026;KIOSCO;-700;\n\
               04/11/2026;CAFE;-800;\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    let known = env.row(&batch, 2);
    assert_eq!(known["decision"], "installment_known");
    env.choose(&batch, 3, json!({ "type": "in_opening_balance" }));
    env.choose(&batch, 4, json!({ "type": "skip" }));
    env.change(&batch, &[5], json!({ "categoryId": food() }));
    let before = env.entries();
    let done_batch = env.record(&batch);
    assert_eq!(done(&done_batch), json!([1, 0, 3]));
    // Only the coffee.
    assert_eq!(env.entries(), before + 1);
    assert_eq!(env.balance("card"), "-30800");
    // The cuota is still known, and none has a transaction.
    let kept: Vec<Value> = [2, 3, 4]
        .iter()
        .map(|line| {
            let row = env.row(&batch, *line);
            json!([row["decision"], row["matchedEntryId"], row["installmentId"]])
        })
        .collect();
    assert_eq!(
        json!(kept),
        json!([
            ["installment_known", null, known["installmentId"]],
            ["in_opening_balance", null, null],
            ["skip", null, null],
        ])
    );
}

// ───────────────────────────── what was already recorded ─────────────────────────────

#[test]
fn c05_a_merge_only_clears_the_lines_side() {
    let mut env = Env::new("commit-05");
    let item = env.bill("checking", &Value::Null);
    let rent = env.spend_in(&housing(), "checking", "2026-11-05", "Arriendo", 400_000);
    let transfer = json!({ "type": "transfer", "fromAccountId": env.accounts["checking"],
        "toAccountId": env.accounts["savings"], "amount": clp(5_000), "date": "2026-11-09",
        "description": "A mis ahorros", "memo": "mensual" });
    let transfer = text(&env.ok("tx_create", json!({ "input": transfer }))["id"]);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let before = [env.tx(&rent), env.tx(&transfer)];
    let csv = "Fecha;Detalle;Monto\n\
               05/11/2026;ARRIENDO;-400.000\n\
               10/11/2026;TRASPASO;-5.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    for (line, entry) in [(2, &rent), (3, &transfer)] {
        env.choose(&batch, line, json!({ "type": "merge", "entryId": entry }));
    }
    let entries = env.entries();
    let done_batch = env.record(&batch);
    assert_eq!(done(&done_batch), json!([0, 2, 0]));
    assert_eq!(env.entries(), entries);
    // A transfer is pending while one of its sides is.
    for (old, status) in before.into_iter().zip(["cleared", "pending"]) {
        let mut wanted = old.clone();
        wanted["status"] = json!(status);
        assert_eq!(env.tx(&text(&old["id"])), wanted);
    }
    let sides = "SELECT a.name || ' ' || p.status FROM posting p JOIN account a
                     ON a.id = p.account_id ORDER BY 1";
    assert_eq!(
        env.lines(sides),
        ["checking cleared", "checking cleared", "savings pending"]
    );
    // N-508: joining a transaction pays no item.
    assert_eq!(env.item(&item["id"]), item);
}

#[test]
fn c05_a_merge_never_undoes_a_reconciled_side() {
    let mut env = Env::new("commit-05-reconciled");
    let entry = env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    env.reconcile(&entry);
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    let before = env.tx(&entry);
    assert_eq!(done(&env.record(&batch)), json!([0, 1, 0]));
    assert_eq!(env.tx(&entry), before);
}

#[test]
fn c06_a_transfer_is_one_transaction_whichever_side_brings_it() {
    let mut env = Env::new("commit-06");
    let card = "Fecha;Detalle;Monto\n20/11/2026;ABONO;9.000\n";
    let card = env.stage_csv("tarjeta.csv", "card", card);
    let from = json!({ "type": "transfer", "accountId": env.accounts["checking"] });
    env.choose(&card, 2, from);
    assert_eq!(done(&env.record(&card)), json!([1, 0, 0]));
    let tx = env.tx_at(&card, 2);
    assert_eq!(
        json!([
            tx["kind"],
            tx["accountId"],
            tx["toAccountId"],
            tx["amount"]["minor"]
        ]),
        json!([
            "transfer",
            env.accounts["checking"],
            env.accounts["card"],
            "9000"
        ])
    );

    // The account's own line of the same payment joins it.
    let csv = "Fecha;Detalle;Monto\n\
               20/11/2026;PAGO TARJETA;-9.000\n\
               21/11/2026;TRASPASO;-4.000\n";
    let checking = env.stage_csv("cuenta.csv", "checking", csv);
    assert_eq!(env.row(&checking, 2)["matchedEntryId"], tx["id"]);
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&checking, 3, to);
    assert_eq!(done(&env.record(&checking)), json!([1, 1, 0]));
    let other = env.tx_at(&checking, 3);
    assert_eq!(
        json!([other["accountId"], other["toAccountId"]]),
        json!([env.accounts["checking"], env.accounts["savings"]])
    );
    assert_eq!(env.entries(), 2);
    let balances = ["checking", "savings", "card"].map(|a| env.balance(a));
    assert_eq!(balances, ["-13000", "4000", "9000"]);
}

#[test]
fn c07_the_other_side_in_another_review_joins_the_recorded_transfer() {
    let mut env = Env::new("commit-07");
    let (from, to) = unclear_transfer(&mut env);
    pair(&mut env, &from, &to, 2);
    env.choose(&to, 3, json!({ "type": "skip" }));
    env.record(&from);
    let entry = env.tx_at(&from, 2)["id"].clone();
    let other = env.row(&to, 2);
    assert_eq!(
        json!([
            decision(&other),
            other["matchedEntryId"],
            other["pairedRowId"]
        ]),
        json!([["merge", null], entry, null])
    );
    // The user's, so that nothing decides it again.
    env.stage_csv("otro.csv", "card", SMALL);
    assert_eq!(env.row(&to, 2)["matchedEntryId"], entry);
    assert_eq!(done(&env.record(&to)), json!([0, 1, 1]));
    assert_eq!(env.entries(), 1);
    assert_eq!(
        ["checking", "savings"].map(|a| env.balance(a)),
        ["-5000", "5000"]
    );
}

/// Records an expense, and stages the deposit that makes it a transfer to savings.
pub(super) fn conversion(env: &mut Env, account: &str) -> (String, Value) {
    let entry = env.spend(account, "2026-11-10", "A mis ahorros", 5_000);
    let csv = "Fecha;Detalle;Monto\n11/11/2026;ABONO;5.000\n";
    let batch = env.stage_csv("ahorro.csv", "savings", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    (entry, batch)
}

#[test]
fn c08_a_conversion_makes_the_recorded_expense_a_transfer() {
    let mut env = Env::new("commit-08");
    let (entry, batch) = conversion(&mut env, "checking");
    let before = env.tx(&entry);
    assert_eq!(done(&env.record(&batch)), json!([0, 1, 0]));
    let mut wanted = before;
    wanted["kind"] = json!("transfer");
    wanted["categoryId"] = Value::Null;
    wanted["toAccountId"] = json!(env.accounts["savings"]);
    assert_eq!(env.tx(&entry), wanted);
    assert_eq!(env.entries(), 1);
    assert_eq!(
        ["checking", "savings"].map(|a| env.balance(a)),
        ["-5000", "5000"]
    );
}

#[test]
fn c08_a_recorded_income_becomes_a_transfer_too() {
    let mut env = Env::new("commit-08-income");
    let income = json!({ "type": "income", "accountId": env.accounts["savings"],
        "categoryId": salary(), "amount": clp(6_000), "date": "2026-11-12",
        "description": "Llegó plata" });
    let entry = text(&env.ok("tx_create", json!({ "input": income }))["id"]);
    let csv = "Fecha;Detalle;Monto\n12/11/2026;TRASPASO;-6.000\n";
    let batch = env.stage_csv("nov.csv", "checking", csv);
    env.choose(&batch, 2, json!({ "type": "convert", "entryId": entry }));
    env.record(&batch);
    let tx = env.tx(&entry);
    assert_eq!(
        json!([
            tx["kind"],
            tx["accountId"],
            tx["toAccountId"],
            tx["description"]
        ]),
        json!([
            "transfer",
            env.accounts["checking"],
            env.accounts["savings"],
            "Llegó plata"
        ])
    );
}

#[test]
fn c08_what_can_no_longer_be_converted_goes_back_to_the_user() {
    type Change = fn(&mut Env, &str, &Value);
    let cases: [(&str, Change); 4] = [
        ("shared", |env, entry, split| {
            let mut input = expense(env, "mine", "2026-11-10", "A mis ahorros", 5_000);
            input["split"] = split.clone();
            env.ok("tx_update", json!({ "id": entry, "input": input }));
        }),
        ("refund", |env, entry, _| {
            let mut input = expense(env, "mine", "2026-11-10", "A mis ahorros", 5_000);
            input["type"] = json!("refund");
            env.ok("tx_update", json!({ "id": entry, "input": input }));
        }),
        ("reconciled", |env, entry, _| env.reconcile(entry)),
        ("recurring", |env, entry, _| {
            let item = json!({ "name": "Ahorro", "kind": "bill",
                "template": { "type": "expense", "accountId": env.accounts["mine"],
                    "categoryId": food() },
                "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 10 },
                "startDate": "2026-11-10" });
            let item = env.ok("recurring_upsert", json!({ "input": item }));
            let link = json!({ "ruleId": item["id"], "occurrenceDate": "2026-11-10",
                               "entryId": entry });
            env.ok("recurring_link", json!({ "input": link }));
        }),
    ];
    for (name, change) in cases {
        let mut env = Env::new(&format!("commit-08-{name}"));
        let split = env.household();
        let (entry, batch) = conversion(&mut env, "mine");
        change(&mut env, &entry, &split);
        assert_eq!(env.sent_back(&batch), [2], "{name}");
    }
}

// ───────────────────────────── cuotas, items, refunds and splits ─────────────────────────────

#[test]
fn c09_a_purchase_in_cuotas_is_written_with_its_plan() {
    let mut env = Env::new("commit-09");
    let split = env.household();
    env.own("own card", "credit_card", "shared_full");
    let csv = "Fecha;Detalle;Monto;Cuota\n\
               01/11/2026;TELEVISOR;-10.000;01/03\n\
               02/11/2026;REFRIGERADOR;-20.000;02/06\n";
    let batch = env.stage_csv("tarjeta.csv", "own card", csv);
    let purchase = json!({ "categoryId": food(), "cashPrice": "27.000" });
    env.change(&batch, &[2], purchase);
    env.change(&batch, &[2], json!({ "interestCategoryId": pharmacy() }));
    let rest = json!({ "choice": { "type": "installment_rest" }, "categoryId": food() });
    env.change(&batch, &[3], rest);
    env.share(&batch, &[2], &split);
    assert_eq!(done(&env.record(&batch)), json!([2, 0, 0]));

    let plan = |tx: &Value| {
        let i = &tx["installment"];
        let numbers = array(&i["schedule"]).into_iter();
        let numbers: Vec<Value> = numbers.map(|c| c["number"].clone()).collect();
        json!([
            tx["amount"]["minor"],
            i["price"]["minor"],
            i["installmentAmount"]["minor"],
            i["interest"]["minor"],
            i["interestCategoryId"],
            i["firstDueMonth"],
            numbers
        ])
    };
    let (television, fridge) = (env.tx_at(&batch, 2), env.tx_at(&batch, 3));
    assert_eq!(
        plan(&television),
        json!([
            "30000",
            "27000",
            "10000",
            "3000",
            pharmacy(),
            "2026-11",
            [1, 2, 3]
        ])
    );
    // The five that are left count from 1, and start when the second of six is due (DEC-574).
    assert_eq!(
        plan(&fridge),
        json!([
            "100000",
            "100000",
            "20000",
            "0",
            null,
            "2026-12",
            [1, 2, 3, 4, 5]
        ])
    );
    let parts = array(&television["split"]["shares"]).into_iter();
    let parts: Vec<Value> = parts.map(|s| s["amount"]["minor"].clone()).collect();
    assert_eq!(parts, ["15000", "15000"]);
    assert_eq!(fridge["split"], Value::Null);
    assert_eq!(env.balance("own card"), "-130000");
}

/// DEC-574: the bank dates every cuota on the day of the purchase.
#[test]
fn c09_the_cuotas_that_are_left_start_when_that_cuota_is_due() {
    let mut env = Env::new("commit-09-rest");
    let csv = "Fecha;Detalle;Monto;Cuota\n15/01/2025;SOFA;-10.000;20/24\n";
    let batch = env.stage_csv("t.csv", "card", csv);
    let rest = json!({ "choice": { "type": "installment_rest" }, "categoryId": food() });
    env.change(&batch, &[2], rest);
    env.record(&batch);
    // Statement day 10, due day 25: cuota 1 was due in February 2025.
    let plan = &env.tx_at(&batch, 2)["installment"];
    let months = array(&plan["schedule"]).into_iter();
    let months: Vec<Value> = months.map(|c| c["dueMonth"].clone()).collect();
    let left = ["2026-09", "2026-10", "2026-11", "2026-12", "2027-01"];
    assert_eq!(months, left);
    assert_eq!(plan["firstDueMonth"], "2026-09");
}

#[test]
fn c10_a_row_that_pays_an_item_records_it_as_shown_and_moves_the_item() {
    let mut env = Env::new("commit-10");
    let split = env.household();
    let item = env.bill("mine", &split);
    let batch = env.stage_csv("nov.csv", "mine", RENT);
    assert_eq!(env.row(&batch, 2)["recurringRuleId"], item["id"]);
    env.record(&batch);
    let tx = env.tx_at(&batch, 2);
    let parts = array(&tx["split"]["shares"]).into_iter();
    let parts: Vec<Value> = parts.map(|s| s["amount"]["minor"].clone()).collect();
    assert_eq!(
        json!([
            tx["recurringRuleId"],
            tx["categoryId"],
            tx["split"]["mode"],
            parts
        ]),
        json!([item["id"], housing(), "equal", ["200000", "200000"]])
    );
    let paid = env.lines("SELECT recurring_date FROM journal_entry");
    assert_eq!(paid, ["2026-11-05"]);
    let item = env.item(&item["id"]);
    assert_eq!(
        json!([item["nextDate"], item["lastPaid"]["entryId"]]),
        json!(["2026-12-05", tx["id"]])
    );
}

/// DEC-523: a line pays the oldest unpaid date, so the next month's is only one more expense.
#[test]
fn c10_an_import_pays_only_the_oldest_date_of_an_item() {
    let mut env = Env::new("commit-10-two");
    let item = env.bill("checking", &Value::Null);
    let csv = format!("{RENT}05/12/2026;ARRIENDO;-400.000\n");
    let batch = env.stage_csv("nov.csv", "checking", &csv);
    let create = json!({ "choice": { "type": "create" }, "categoryId": housing() });
    env.change(&batch, &[3], create);
    let paying: Vec<Value> = env
        .rows(&batch)
        .iter()
        .map(|r| r["recurringRuleId"].clone())
        .collect();
    assert_eq!(paying, [item["id"].clone(), Value::Null]);
    env.record(&batch);
    let paid =
        env.lines("SELECT ifnull(recurring_date, '-') FROM journal_entry ORDER BY entry_date");
    assert_eq!(paid, ["2026-11-05", "-"]);
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05");
}

/// What the review showed wins: the item's date moves and the category is the user's (N-531).
#[test]
fn c10_a_row_that_pays_an_item_keeps_the_category_the_user_chose() {
    let mut env = Env::new("commit-10-category");
    let item = env.bill("checking", &Value::Null);
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    env.change(&batch, &[2], json!({ "categoryId": food() }));
    let row = env.row(&batch, 2);
    assert_eq!(
        json!([row["categoryId"], row["recurringRuleId"]]),
        json!([food(), item["id"]])
    );
    env.record(&batch);
    let tx = env.tx_at(&batch, 2);
    assert_eq!(
        json!([tx["categoryId"], tx["recurringRuleId"]]),
        json!([food(), item["id"]])
    );
    assert_eq!(env.item(&item["id"])["nextDate"], "2026-12-05");
}

/// A row the user marked as pending at the bank is recorded so.
#[test]
fn c03_a_row_keeps_its_status() {
    let mut env = Env::new("commit-03-status");
    env.category_rule("kiosco");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    env.change(&batch, &[2], json!({ "status": "pending" }));
    env.record(&batch);
    assert_eq!(env.tx_at(&batch, 2)["status"], "pending");
}

#[test]
fn c11_a_credit_in_an_expense_category_is_a_refund_and_everything_opens() {
    let mut env = Env::new("commit-11");
    let month = Month::new(&mut env);
    let mut batches = Vec::new();
    for file in [CHECKING, SAVINGS, CARD] {
        batches.push(month.stage(&mut env, file));
    }
    let mut credits = 0;
    for batch in &batches {
        for row in env.rows(batch) {
            if row["decision"] != "pending" {
                continue;
            }
            let options = array(&row["options"]);
            let line = u32::try_from(row["line"].as_u64().unwrap()).unwrap();
            let choice = if options.contains(&json!("installment_rest")) {
                "installment_rest"
            } else if options.contains(&json!("installment_purchase")) {
                "installment_purchase"
            } else {
                "create"
            };
            env.change(
                batch,
                &[line],
                json!({ "choice": { "type": choice }, "categoryId": food() }),
            );
            if choice == "create" && !text(&row["amount"]["minor"]).starts_with('-') {
                assert_eq!(env.row(batch, line)["isRefund"], true);
                credits += 1;
            }
        }
    }
    assert!(credits > 0);
    for batch in &batches {
        env.record(batch);
    }
    let query = json!({ "view": "combined", "limit": 200 });
    let listed = env.ok("tx_list", json!({ "query": query }));
    let listed = array(&listed["items"]);
    assert_eq!(listed.len(), env.entries());
    let mut refunds = 0;
    for tx in &listed {
        let tx = env.tx(&text(&tx["id"]));
        refunds += u32::from(tx["kind"] == "refund");
    }
    assert_eq!(refunds, credits);
    let mixed = "SELECT p.entry_id FROM posting p JOIN category c ON c.id = p.category_id
                     GROUP BY p.entry_id HAVING count(DISTINCT c.kind) > 1";
    assert_eq!(env.lines(mixed), Vec::<String>::new());
}

#[test]
fn c12_rows_are_shared_as_shown_and_need_one_friend_and_one_receivable() {
    let mut env = Env::new("commit-12");
    let usual = env.sixty_forty();
    let csv = "Fecha;Detalle;Monto\n\
               10/11/2026;KIOSCO;-10.000\n\
               11/11/2026;FERIA;-6.000\n\
               12/11/2026;CAFE;-3.000\n";
    let first = env.stage_csv("oct.csv", "mine", &csv.replace("/11/", "/10/"));
    env.share_usually(&first, &usual, true);
    let batch = env.stage_csv("nov.csv", "mine", csv);
    let me = usual["parts"][0]["memberId"].clone();
    let friend = json!({ "mode": "equal", "parts": [
        { "memberId": me }, { "newParticipantName": "Amistad Inventada" }] });
    env.share(&batch, &[3], &friend);
    let again = json!({ "mode": "equal", "parts": [
        { "memberId": me }, { "newParticipantName": "amistad inventada" }] });
    env.share(&batch, &[4], &again);
    env.change(&batch, &[2, 3, 4], json!({ "categoryId": food() }));
    env.record(&batch);

    let shares = |tx: &Value| -> Vec<Value> {
        let shares = array(&tx["split"]["shares"]).into_iter();
        shares.map(|s| s["amount"]["minor"].clone()).collect()
    };
    let txs = [2, 3, 4].map(|line| env.tx_at(&batch, line));
    let sixty = array(&txs[0]["split"]["shares"]).into_iter();
    let sixty: Vec<Value> = sixty
        .filter(|s| s["memberId"] == me)
        .map(|s| s["amount"]["minor"].clone())
        .collect();
    assert_eq!(sixty, ["6000"]);
    assert_eq!(shares(&txs[0]).len(), 2);
    assert_eq!(shares(&txs[1]), ["3000", "3000"]);
    assert_eq!(shares(&txs[2]), ["1500", "1500"]);
    let friends = array(&env.ok("participant_list", json!({})));
    assert_eq!(friends.len(), 1);
    assert_eq!(friends[0]["name"], "Amistad Inventada");
    let owed = env.lines(
        "SELECT CAST(sum(p.amount_minor) AS TEXT) FROM account a JOIN posting p
             ON p.account_id = a.id WHERE a.system_role IS NOT NULL GROUP BY a.id",
    );
    assert_eq!(owed, ["4500"]);
}

// ───────────────────────────── what changed meanwhile ─────────────────────────────

#[test]
fn c13_a_match_recorded_since_goes_back_to_the_user_once() {
    let mut env = Env::new("commit-13");
    env.category_rule("kiosco");
    let csv = format!("{KIOSK}12/11/2026;KIOSCO LEJANO;-7.000\n");
    let batch = env.stage_csv("nov.csv", "checking", &csv);
    let entry = env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    assert_eq!(env.sent_back(&batch), [2]);
    let row = env.row(&batch, 2);
    assert_eq!(row["candidates"][0]["entryId"], json!(entry));
    assert_eq!(env.get(&batch)["canCommit"], false);
    // Shown now, so the user's word is enough.
    env.choose(&batch, 2, json!({ "type": "create" }));
    assert_eq!(done(&env.record(&batch)), json!([2, 0, 0]));
    assert_eq!(env.entries(), 3);
}

#[test]
fn c13_a_match_already_shown_does_not_go_back() {
    let mut env = Env::new("commit-13-shown");
    env.category_rule("kiosco");
    env.spend("checking", "2026-11-10", "Kiosco", 5_000);
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    env.choose(&batch, 2, json!({ "type": "create" }));
    assert_eq!(done(&env.record(&batch)), json!([1, 0, 0]));
    // A second one that nobody has seen is another matter.
    let next = "Fecha;Detalle;Monto\n20/11/2026;KIOSCO;-8.000\n";
    env.spend("checking", "2026-11-20", "Kiosco", 8_000);
    let next = env.stage_csv("dic.csv", "checking", next);
    env.choose(&next, 2, json!({ "type": "create" }));
    env.spend("checking", "2026-11-20", "Kiosco otra vez", 8_000);
    assert_eq!(env.sent_back(&next), [2]);
}

#[test]
fn c14_what_a_row_uses_changed_so_it_goes_back() {
    type Change = fn(&mut Env, &str);
    let to_savings =
        |env: &Env| json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    let currency = |env: &mut Env, _: &str| {
        let input = json!({ "name": "savings", "kind": "savings", "currency": "USD" });
        let args = json!({ "id": env.accounts["savings"], "input": input });
        env.ok("account_update", args);
    };
    let merges: [(&str, Change); 2] = [
        ("edited", |env, entry| {
            let input = expense(env, "checking", "2026-11-10", "Kiosco", 9_000);
            env.ok("tx_update", json!({ "id": entry, "input": input }));
        }),
        ("deleted", |env, entry| {
            env.ok("tx_delete", json!({ "id": entry }));
        }),
    ];
    for (name, change) in merges {
        let mut env = Env::new(&format!("commit-14-{name}"));
        let entry = env.spend("checking", "2026-11-10", "Kiosco", 5_000);
        let batch = env.stage_csv("nov.csv", "checking", KIOSK);
        assert_eq!(env.row(&batch, 2)["decision"], "merge");
        change(&mut env, &entry);
        assert_eq!(env.sent_back(&batch), [2], "{name}");
    }

    let mut env = Env::new("commit-14-category");
    env.category_rule("kiosco");
    let batch = env.stage_csv("nov.csv", "checking", KIOSK);
    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    assert_eq!(env.sent_back(&batch), [2]);

    let transfers: [(&str, Change); 2] = [
        ("archived", |env, _| {
            env.ok("account_archive", json!({ "id": env.accounts["savings"] }));
        }),
        ("currency", currency),
    ];
    for (name, change) in transfers {
        let mut env = Env::new(&format!("commit-14-other-{name}"));
        let batch = env.stage_csv("nov.csv", "checking", KIOSK);
        let choice = to_savings(&env);
        env.choose(&batch, 2, choice);
        change(&mut env, "");
        assert_eq!(env.sent_back(&batch), [2], "{name}");
    }

    let mut env = Env::new("commit-14-item");
    let item = env.bill("checking", &Value::Null);
    let batch = env.stage_csv("nov.csv", "checking", RENT);
    // Paid by a transaction that can't be the line's.
    let post = json!({ "ruleId": item["id"], "occurrenceDate": "2026-11-05",
                       "amount": clp(1_000), "date": "2026-11-01" });
    env.ok("recurring_post", json!({ "input": post }));
    assert_eq!(env.sent_back(&batch), [2]);

    let mut env = Env::new("commit-14-cuota");
    let sofa = json!({ "type": "installment_purchase", "accountId": env.accounts["card"],
        "categoryId": food(), "price": clp(30_000), "installments": 3,
        "installmentAmount": clp(10_000), "firstDueMonth": "2026-10",
        "date": "2026-10-02", "description": "Sofa" });
    let sofa = env.ok("tx_create", json!({ "input": sofa }))["id"].clone();
    let csv = "Fecha;Detalle;Monto;Cuota\n02/11/2026;SOFA;-10.000;02/03\n";
    let batch = env.stage_csv("tarjeta.csv", "card", csv);
    assert_eq!(env.row(&batch, 2)["decision"], "installment_known");
    env.ok("tx_delete", json!({ "id": sofa }));
    assert_eq!(env.sent_back(&batch), [2]);
}

#[test]
fn c14_the_reviews_own_account_archived_sends_no_row_back() {
    let mut env = Env::new("commit-14-own");
    env.category_rule("kiosco");
    let batch = env.stage_csv("nov.csv", "savings", KIOSK);
    let rows = env.rows(&batch);
    let account = json!({ "id": env.accounts["savings"] });
    env.ok("account_archive", account.clone());
    assert_eq!(env.sent_back(&batch), Vec::<Value>::new());
    assert_eq!(env.rows(&batch), rows);
    env.ok("account_unarchive", account);
    env.record(&batch);
}

#[test]
fn c15_two_overlapping_reviews_record_their_common_lines_once() {
    let mut env = Env::new("commit-15");
    for word in ["farmacia", "tienda", "abono", "cafe"] {
        env.category_rule(word);
    }
    let later = "Fecha;Detalle;Monto\n\
                 03/11/2026;Tienda Inventada;-1.500\n\
                 02/11/2026;Abono Imaginario;20.000\n\
                 09/11/2026;Cafe;-700\n";
    let first = env.stage_csv("uno.csv", "checking", SMALL);
    let second = env.stage_csv("dos.csv", "checking", later);
    env.record(&first);
    let common: Vec<Value> = [2, 3]
        .iter()
        .map(|line| {
            let row = env.row(&second, *line);
            json!([row["decision"], row["seenBefore"]])
        })
        .collect();
    assert_eq!(
        json!(common),
        json!([["skip", "imported"], ["skip", "imported"]])
    );
    assert_eq!(done(&env.record(&second)), json!([1, 0, 2]));
    assert_eq!(env.entries(), 4);
    assert_eq!(env.balance("checking"), "16810");
}
