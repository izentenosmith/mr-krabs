//! Acceptance tests for M7 slice 2: an entry whose account is hidden on this Mac (REQ-704,
//! REQ-705; DEC-704 Q4, DEC-706 Q8, DEC-712). One test per criterion of `.workflow/brief.md`,
//! named after it, through `commands::dispatch`.
//!
//! Every test records on the payer's Mac with commands and then compares two copies of that
//! database seen by the partner: the *full* one, with every account, and the *hidden* one, with
//! what the partner's Mac would hold. No command writes a hidden part in this slice, so the
//! second copy is made by SQL, and it keeps no trace of the hidden accounts. Every name and
//! amount is invented.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const TODAY: &str = "2026-11-28";
const VIEWS: [&str; 3] = ["personal", "household", "combined"];
const FRIEND: &str = "Amistad Inventada";

// ───────────────────────────── a Mac ─────────────────────────────

/// The app on one database file.
struct Mac {
    path: PathBuf,
    app: App,
}

impl Mac {
    fn open(path: PathBuf) -> Self {
        let mut app = App::open(&path).unwrap();
        app.set_today(Some(TODAY)).unwrap();
        Self { path, app }
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e} {:?}", e.fields))
    }
    /// The refusal of a call that writes nothing at all.
    fn refused(&mut self, name: &str, args: Value) -> ApiError {
        let before = self.contents();
        let error = match self.call(name, args.clone()) {
            Ok(v) => panic!("{name} {args} succeeded: {v}"),
            Err(e) => e,
        };
        assert_eq!(self.contents(), before, "{name} {args} wrote something");
        error
    }
    fn conflict(&mut self, name: &str, args: Value) {
        let error = self.refused(name, args.clone());
        assert_eq!(error.code, ErrorCode::Conflict, "{name} {args}: {error}");
    }

    fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    fn sql(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    /// The first column of every row, as text.
    fn lines(&self, sql: &str) -> Vec<String> {
        let raw = self.raw();
        let mut stmt = raw.connection().prepare(sql).unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    /// Every row of every table.
    fn contents(&self) -> Vec<String> {
        let raw = self.raw();
        let mut out = Vec::new();
        for table in raw.table_names().unwrap() {
            let mut stmt = raw
                .connection()
                .prepare(&format!("SELECT * FROM {table}"))
                .unwrap();
            let columns = stmt.column_count();
            let rows = stmt.query_map([], |r| {
                let cells = (0..columns).map(|i| format!("{:?}|", r.get_ref(i).unwrap()));
                Ok(format!("{table}: {}", cells.collect::<String>()))
            });
            out.extend(rows.unwrap().map(Result::unwrap));
        }
        out
    }

    fn create(&mut self, input: Value) -> String {
        text(&self.ok("tx_create", json!({ "input": input }))["id"])
    }
    fn get(&mut self, id: &str) -> Value {
        self.ok("tx_get", json!({ "id": id }))
    }
    fn delete(&mut self, id: &str) {
        self.ok("tx_delete", json!({ "id": id }));
    }
    fn list(&mut self, mut query: Value) -> Vec<Value> {
        query["limit"] = json!(500);
        array(&self.ok("tx_list", json!({ "query": query }))["items"])
    }
    fn row(&mut self, id: &str) -> Value {
        self.list(json!({ "view": "combined" }))
            .into_iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id} is not listed"))
    }
    fn settle_up(&mut self) -> Value {
        self.ok("settle_up_summary", json!({}))
    }
    fn query(&mut self, command: &str, query: Value) -> Value {
        self.ok(command, json!({ "query": query }))
    }
    /// `[id, balance]` of every account, by id.
    fn balances(&mut self) -> Vec<(String, i64)> {
        let query = json!({ "view": "combined", "includeArchived": true });
        let mut all: Vec<_> = array(&self.query("account_list", query))
            .iter()
            .map(|a| (text(&a["account"]["id"]), minor(&a["balance"])))
            .collect();
        all.sort();
        all
    }
    /// The income and expense reports of the three views, October 2026 to March 2027.
    fn reports(&mut self) -> Vec<(String, Value)> {
        let mut out = Vec::new();
        for view in VIEWS {
            for year in [2026, 2027] {
                let query = json!({ "year": year, "view": view });
                let matrix = self.query("budget_matrix", query);
                out.push((format!("budget_matrix {year} {view}"), matrix));
            }
            for month in [
                "2026-10", "2026-11", "2026-12", "2027-01", "2027-02", "2027-03",
            ] {
                let query = json!({ "month": month, "view": view });
                let calendar = self.query("report_month_calendar", query);
                out.push((format!("report_month_calendar {month} {view}"), calendar));
            }
            for command in ["report_spending", "report_cash_flow"] {
                let query = json!({ "from": "2026-10", "to": "2027-03", "view": view });
                out.push((format!("{command} {view}"), self.query(command, query)));
            }
        }
        out
    }
    /// Spending in `category` in November 2026, in Mío.
    fn november(&mut self, category: &str) -> i64 {
        let query = json!({ "from": "2026-11", "to": "2026-11", "view": "personal" });
        array(&self.query("report_spending", query)["rows"])
            .iter()
            .find(|r| r["category"]["id"] == category)
            .map_or(0, |r| minor(&r["amount"]))
    }
    fn edit(&mut self, input: &Value) -> Value {
        self.ok("tx_edit_details", json!({ "input": input }))
    }
    /// What `tx_edit_details` takes to leave an entry as it is.
    fn details(&mut self, id: &str) -> Value {
        let tx = self.get(id);
        json!({ "id": id, "date": tx["date"], "description": tx["description"],
                "memo": tx["memo"], "categoryId": tx["categoryId"] })
    }
    /// Stages a bank's CSV on an account.
    fn stage(&mut self, account: &str, csv: &str) -> Value {
        let file = self.path.with_extension("csv");
        std::fs::write(&file, csv).unwrap();
        let mapping = json!({
            "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
            "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
            "amount": { "type": "single", "column": 2, "charges": "negative" },
            "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
            "balanceColumn": null
        });
        self.ok(
            "import_stage",
            json!({ "input": { "path": file.to_str().unwrap(), "accountId": account,
                "profile": { "type": "new", "name": "Banco", "scope": "device",
                             "mapping": mapping } } }),
        )
    }
    /// Gives every line of a review the same answer, and commits it.
    fn commit(&mut self, batch: &Value, patch: Value) {
        let rows = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let input = json!({ "batchId": batch["id"], "rows": rows, "patch": patch });
        self.ok("import_rows_update", json!({ "input": input }));
        let answer = self.ok("import_commit", json!({ "id": batch["id"] }));
        assert_eq!(answer["type"], "committed", "{answer}");
    }
}

// ───────────────────────────── the household ─────────────────────────────

/// The payer's Mac, and the accounts on it.
struct Home {
    dir: PathBuf,
    /// How many copies were made, for their names.
    copies: Cell<u32>,
    payer: Mac,
    me: String,
    partner: String,
    /// The payer's personal accounts, which get hidden.
    mine: String,
    dollars: String,
    card: String,
    /// The partner's own.
    theirs: String,
    their_card: String,
    joint: String,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-m7-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut payer = Mac::open(dir.join("payer.sqlite"));
        let household = json!({ "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" });
        payer.ok("household_create", json!({ "input": household }));
        let me = text(&payer.ok("app_bootstrap", json!({}))["me"]["id"]);
        let partner = json!({ "displayName": "Pareja", "color": "member_b" });
        let partner = text(&payer.ok("member_add", json!({ "input": partner }))["id"]);
        let mut account = |name: &str, kind: &str, currency: &str, owner: Option<&str>| {
            let mut input = json!({ "name": name, "kind": kind, "currency": currency });
            if let Some(owner) = owner {
                input["scope"] = json!("personal");
                input["ownerMemberId"] = json!(owner);
            }
            if kind == "credit_card" {
                input["statementDay"] = json!(20);
                input["dueDay"] = json!(5);
            }
            text(&payer.ok("account_create", json!({ "input": input }))["id"])
        };
        let mine = account("Secreta", "checking", "CLP", Some(&me));
        let dollars = account("Secreta en dólares", "checking", "USD", Some(&me));
        let card = account("Tarjeta secreta", "credit_card", "CLP", Some(&me));
        let theirs = account("Corriente", "checking", "CLP", Some(&partner));
        let their_card = account("Tarjeta", "credit_card", "CLP", Some(&partner));
        let joint = account("Común", "checking", "CLP", None);
        let rate = json!({ "base": "USD", "quote": "CLP", "date": "2026-10-01", "rate": "950" });
        payer.ok("fx_rate_upsert", json!({ "input": rate }));
        Self {
            dir,
            copies: Cell::new(0),
            payer,
            me,
            partner,
            mine,
            dollars,
            card,
            theirs,
            their_card,
            joint,
        }
    }

    /// An equal split between the two members, and a friend when `with_friend`.
    fn split(&self, with_friend: bool) -> Value {
        let mut parts = vec![
            json!({ "memberId": self.me }),
            json!({ "memberId": self.partner }),
        ];
        if with_friend {
            parts.push(json!({ "newParticipantName": FRIEND }));
        }
        json!({ "mode": "equal", "parts": parts })
    }
    /// A shared expense of the payer's.
    fn shared(&mut self, amount: &str, date: &str, with_friend: bool) -> String {
        let split = self.split(with_friend);
        let input = expense(&self.mine, clp(amount), date, "Supermercado", split);
        self.payer.create(input)
    }
    fn settlement(&mut self, from: &str, to: &str, amount: &str, date: &str) -> String {
        let input = json!({ "fromAccountId": from, "toAccountId": to, "amount": clp(amount),
                            "date": date });
        text(
            &self
                .payer
                .ok("settlement_create", json!({ "input": input }))["id"],
        )
    }
    /// The friend pays back their share of `entry` into the payer's account.
    fn reimbursement(&mut self, entry: &str) -> String {
        let shares = array(&self.payer.get(entry)["split"]["shares"]);
        let share = shares.iter().find(|s| s["participantId"].is_string());
        let share = share.expect("a friend's share");
        let input = json!({ "participantId": share["participantId"], "shareIds": [share["id"]],
                            "toAccountId": self.mine, "date": "2026-11-25" });
        text(
            &self
                .payer
                .ok("reimbursement_create", json!({ "input": input }))["id"],
        )
    }
    /// A purchase of 90.000 on the payer's card in three cuotas with interest, shared.
    fn cuotas(&mut self) -> String {
        let split = self.split(false);
        self.payer.create(json!({
            "type": "installment_purchase", "accountId": self.card, "categoryId": home(),
            "price": clp("90.000"), "installments": 3, "installmentAmount": clp("30.501"),
            "interestCategoryId": repairs(), "budgetMode": "per_installment",
            "date": "2026-11-02", "description": "Refrigerador", "split": split
        }))
    }

    /// The accounts the partner's Mac doesn't have, "Por cobrar" included.
    fn hidden_ids(&self) -> BTreeSet<String> {
        let ids = self.payer.lines(&format!(
            "SELECT id FROM account WHERE system_role = 'receivable' AND owner_member_id = '{}'",
            self.me
        ));
        let own = [&self.mine, &self.dollars, &self.card];
        ids.into_iter().chain(own.into_iter().cloned()).collect()
    }

    /// The partner's Mac with every account of the household.
    fn full(&self) -> Mac {
        self.copy(|_| {})
    }

    /// The partner's Mac with the payer's accounts hidden: each of their legs in a shared
    /// expense, a settlement or a reimbursement becomes a hidden part, and nothing else of
    /// those accounts is there.
    fn hidden(&self) -> Mac {
        self.without(&self.hidden_ids())
    }

    /// The partner's Mac when the payer shares their accounts but not "Por cobrar", which never is.
    fn hidden_receivable(&self) -> Mac {
        let own = [&self.mine, &self.dollars, &self.card];
        let mut ids = self.hidden_ids();
        ids.retain(|id| !own.contains(&id));
        assert_eq!(ids.len(), 1);
        self.without(&ids)
    }

    /// The partner's Mac without the accounts `ids`.
    fn without(&self, ids: &BTreeSet<String>) -> Mac {
        let ids: Vec<String> = ids.iter().map(|a| format!("'{a}'")).collect();
        let ids = ids.join(",");
        self.copy(|raw| {
            raw.connection()
                .execute_batch(&format!(
                    "BEGIN;
                     UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL
                         WHERE account_id IN ({ids}) AND entry_id IN (
                             SELECT entry_id FROM entry_share
                             UNION SELECT p.entry_id FROM posting p JOIN account a
                                 ON a.id = p.account_id WHERE a.system_role = 'receivable'
                             UNION SELECT id FROM journal_entry WHERE kind = 'settlement');
                     UPDATE installment_plan SET account_id = NULL WHERE account_id IN ({ids});
                     CREATE TEMP TABLE private AS
                         SELECT DISTINCT entry_id AS id FROM posting WHERE account_id IN ({ids});
                     DELETE FROM posting WHERE entry_id IN (SELECT id FROM private);
                     DELETE FROM journal_entry WHERE id IN (SELECT id FROM private);
                     DELETE FROM account WHERE id IN ({ids});
                     DELETE FROM change_log;
                     DELETE FROM field_clock;
                     COMMIT;"
                ))
                .expect("the database holds a hidden part");
        })
    }

    /// The payer's database with the partner's device, changed by `change`, in a new file.
    fn copy(&self, change: impl FnOnce(&Store)) -> Mac {
        self.copies.set(self.copies.get() + 1);
        let path = self.dir.join(format!("copy-{}.sqlite", self.copies.get()));
        let into = path.to_str().unwrap();
        self.payer.sql(&format!("VACUUM INTO '{into}'"));
        let raw = Store::open(Path::new(into)).unwrap();
        raw.connection()
            .execute(
                "UPDATE device SET member_id = ?1 WHERE is_local = 1",
                [&self.partner],
            )
            .unwrap();
        change(&raw);
        drop(raw);
        Mac::open(path)
    }

    /// A row or a detail of the full copy as the partner's Mac must show it: the same, with no
    /// id or name of a hidden account and the side it is on marked.
    fn masked(&self, tx: &Value) -> Value {
        let hidden = self.hidden_ids();
        let is_hidden = |id: &Value| id.as_str().is_some_and(|id| hidden.contains(id));
        let mut out = tx.clone();
        // Every account hidden here is the payer's (DEC-713: it says whose, never which).
        let whose = |id: &Value| is_hidden(id).then(|| self.me.clone());
        out["isAccountHidden"] = json!(is_hidden(&tx["accountId"]));
        out["hiddenAccountMemberId"] = json!(whose(&tx["accountId"]));
        if is_hidden(&tx["accountId"]) {
            out["accountId"] = json!("");
            if tx.get("accountName").is_some() {
                out["accountName"] = json!("");
            }
        }
        let is_row = tx.get("counterAccountId").is_some();
        let other = if is_row {
            "counterAccountId"
        } else {
            "toAccountId"
        };
        out["isCounterAccountHidden"] = json!(is_hidden(&tx[other]));
        out["hiddenCounterAccountMemberId"] = json!(whose(&tx[other]));
        if is_hidden(&tx[other]) {
            out[other] = Value::Null;
            if is_row {
                out["counterAccountName"] = Value::Null;
            }
        }
        if !is_row {
            // The payer's "Por cobrar" is hidden whatever they paid with. Read from the shares
            // stored: a deleted entry shows none.
            let friends = self.payer.lines(&format!(
                "SELECT id FROM entry_share WHERE entry_id = '{}' AND participant_id IS NOT NULL
                     AND deleted = 0",
                text(&tx["id"])
            ));
            let is_theirs = tx["payerMemberId"] == self.me;
            out["isReceivableHidden"] = json!(!friends.is_empty() && is_theirs);
        }
        out
    }

    /// The row and the detail of an entry are the full copy's, masked.
    fn assert_same(&self, full: &mut Mac, partner: &mut Mac, entry: &str) {
        let (row, detail) = (full.row(entry), full.get(entry));
        assert_eq!(partner.row(entry), self.masked(&row));
        assert_eq!(partner.get(entry), self.masked(&detail));
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("no text: {v}"))
        .to_owned()
}
fn array(v: &Value) -> Vec<Value> {
    v.as_array()
        .unwrap_or_else(|| panic!("no list: {v}"))
        .clone()
}
fn minor(money: &Value) -> i64 {
    text(&money["minor"]).parse().unwrap()
}
fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn food() -> String {
    seed_id("expense.food.supermarket")
}
fn fuel() -> String {
    seed_id("expense.transport.fuel")
}
fn home() -> String {
    seed_id("expense.variable.household")
}
fn repairs() -> String {
    seed_id("expense.variable.repairs")
}
/// An expense in [`food`]; `split` may be null.
fn expense(account: &str, amount: Value, date: &str, description: &str, split: Value) -> Value {
    json!({ "type": "expense", "accountId": account, "categoryId": food(), "amount": amount,
            "date": date, "description": description, "split": split })
}
fn field<'a>(error: &'a ApiError, name: &str) -> Option<&'a str> {
    let fields = error.fields.as_ref()?;
    fields.get(name).map(String::as_str)
}

// ───────────────────────────── REQ-704: it counts right ─────────────────────────────

#[test]
fn a_shared_expense_with_a_hidden_account_lists_and_opens_with_its_amount_payer_and_split() {
    let mut home = Home::new("tracer");
    let entry = home.shared("10.001", "2026-11-10", false);
    let (mut full, mut partner) = (home.full(), home.hidden());

    let row = partner.row(&entry);
    assert_eq!(
        json!([row["isAccountHidden"], row["accountId"], row["accountName"]]),
        json!([true, "", ""])
    );
    assert_eq!(minor(&row["amount"]), -10_001);
    assert_eq!(row["payerMemberId"], home.me);
    assert_eq!(row["categoryId"], food());
    // The payer takes the odd peso.
    assert_eq!(minor(&row["myShare"]), 5_000);
    let tx = partner.get(&entry);
    assert_eq!(tx["isAccountHidden"], true);
    assert_eq!(minor(&tx["amount"]), 10_001);
    assert_eq!(array(&tx["split"]["shares"]).len(), 2);

    home.assert_same(&mut full, &mut partner, &entry);
}

#[test]
fn the_database_takes_a_hidden_part_and_rejects_a_wrong_one() {
    let mut home = Home::new("storage");
    let entry = home.shared("10.000", "2026-11-10", false);
    let raw = home.payer.raw();
    let insert = |columns: &str, values: &str| {
        raw.connection().execute(
            &format!(
                "INSERT INTO posting (id, entry_id, leg, hlc, hlc_device, {columns})
                 VALUES ('x', '{entry}', 'hidden', 1, 'a', {values})"
            ),
            [],
        )
    };
    assert_eq!(
        insert("amount_minor, currency_code", "-5000, 'CLP'"),
        Ok(1),
        "a hidden part is an amount and a currency"
    );
    raw.connection()
        .execute("DELETE FROM posting WHERE id = 'x'", [])
        .unwrap();
    let (account, category) = (&home.mine, food());
    for (what, columns, values, constraint) in [
        (
            "an account",
            "account_id,",
            format!("'{account}',"),
            "CHECK",
        ),
        (
            "a category",
            "category_id,",
            format!("'{category}',"),
            "CHECK",
        ),
        ("a status", "status,", "'cleared',".to_owned(), "CHECK"),
        (
            "a reconciliation",
            "reconciliation_id,",
            "'r',".to_owned(),
            "CHECK",
        ),
    ] {
        let columns = format!("{columns} amount_minor, currency_code");
        let error = insert(&columns, &format!("{values} -5000, 'CLP'")).expect_err(what);
        assert!(error.to_string().contains(constraint), "{what}: {error}");
    }
    let zero = insert("amount_minor, currency_code", "0, 'CLP'").expect_err("a zero amount");
    assert!(zero.to_string().contains("CHECK"), "{zero}");
    let unknown = insert("amount_minor, currency_code", "-5000, 'XXX'").expect_err("a currency");
    assert!(unknown.to_string().contains("FOREIGN KEY"), "{unknown}");
}

/// A household with everything the reports read: an odd peso, a friend, dollars, the partner's
/// own expenses and a settlement each way. Gives the ids.
fn busy_month(home: &mut Home) -> Vec<String> {
    let mut ids = vec![
        home.shared("10.001", "2026-11-10", false),
        home.shared("20.000", "2026-11-11", true),
    ];
    let usd = json!({ "amount": "10,01", "currency": "USD" });
    let split = home.split(false);
    let (dollars, theirs) = (home.dollars.clone(), home.theirs.clone());
    let joint = home.joint.clone();
    for input in [
        expense(&dollars, usd, "2026-11-12", "Suscripción", split.clone()),
        expense(&theirs, clp("7.001"), "2026-11-13", "Feria", split),
        expense(&theirs, clp("3.000"), "2026-10-14", "Café", Value::Null),
        expense(&joint, clp("8.000"), "2026-12-15", "Luz", Value::Null),
    ] {
        ids.push(home.payer.create(input));
    }
    let mine = home.mine.clone();
    ids.push(home.settlement(&theirs, &mine, "2.000", "2026-11-20"));
    ids.push(home.settlement(&mine, &theirs, "1.000", "2026-11-21"));
    ids
}

#[test]
fn budget_calendar_spending_and_cash_flow_equal_the_full_copy_in_every_view() {
    let mut home = Home::new("reports");
    busy_month(&mut home);
    let (mut full, mut partner) = (home.full(), home.hidden());
    // The figures are there to compare: 5.000 + 6.666 + 3.500 of food, and the dollars.
    assert!(full.november(&food()) > 15_000);
    for ((name, wanted), (_, got)) in full.reports().into_iter().zip(partner.reports()) {
        assert_eq!(got, wanted, "{name}");
    }
}

#[test]
fn an_expense_i_paid_from_an_account_only_the_other_mac_has_gives_the_same_reports() {
    let mut home = Home::new("payer");
    // US$10,10 are 9.595 pesos, shared in equal cents: the payer takes the odd peso.
    let usd = json!({ "amount": "10,10", "currency": "USD" });
    let (theirs, split) = (home.theirs.clone(), home.split(false));
    let input = json!({ "name": "Mía en dólares", "kind": "checking", "currency": "USD",
                        "scope": "personal", "ownerMemberId": home.partner });
    let dollars = text(&home.payer.ok("account_create", json!({ "input": input }))["id"]);
    home.payer
        .create(expense(&dollars, usd, "2026-11-12", "Libro", split.clone()));
    home.payer
        .create(expense(&theirs, clp("7.001"), "2026-11-13", "Feria", split));
    let mut full = home.full();
    let mut partner = home.without(&BTreeSet::from([dollars, theirs]));
    assert_eq!(full.november(&food()), 4_798 + 3_501);
    for ((name, wanted), (_, got)) in full.reports().into_iter().zip(partner.reports()) {
        assert_eq!(got, wanted, "{name}");
    }
}

#[test]
fn spending_and_list_filters_keep_the_same_entries_as_the_full_copy() {
    let mut home = Home::new("filters");
    busy_month(&mut home);
    let (mut full, mut partner) = (home.full(), home.hidden());
    let parent = seed_id("expense.food");
    for view in VIEWS {
        for filter in [
            json!({}),
            json!({ "memberId": home.me }),
            json!({ "memberId": home.partner }),
            json!({ "categoryId": food() }),
            json!({ "categoryId": parent }),
            json!({ "categoryId": fuel() }),
            json!({ "from": "2026-11-11", "to": "2026-11-12" }),
            json!({ "accountId": home.theirs }),
        ] {
            let mut query = filter.clone();
            query["view"] = json!(view);
            let wanted: Vec<Value> = full
                .list(query.clone())
                .iter()
                .map(|row| home.masked(row))
                .collect();
            assert_eq!(partner.list(query), wanted, "{view} {filter}");
        }
        for member in [&home.me, &home.partner] {
            let query = json!({ "from": "2026-11", "to": "2026-11", "view": view,
                                "memberId": member });
            assert_eq!(
                partner.query("report_spending", query.clone()),
                full.query("report_spending", query)
            );
        }
    }
    // By the partner's own account: its settlements, and no expense paid from a hidden one.
    let own = partner.list(json!({ "view": "combined", "accountId": home.theirs }));
    assert_eq!(own.iter().filter(|r| r["isSettlement"] == true).count(), 2);
    assert!(own.iter().all(|r| r["isAccountHidden"] == false));
}

#[test]
fn a_settlement_with_either_side_hidden_keeps_its_direction_and_amount() {
    let mut home = Home::new("settlements");
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let paid = home.settlement(&theirs, &mine, "4.000", "2026-11-20");
    let received = home.settlement(&mine, &theirs, "6.000", "2026-11-21");
    let (mut full, mut partner) = (home.full(), home.hidden());

    let row = partner.row(&paid);
    assert_eq!(
        json!([
            row["accountId"],
            row["isAccountHidden"],
            row["isCounterAccountHidden"]
        ]),
        json!([theirs, false, true])
    );
    let row = partner.row(&received);
    assert_eq!(
        json!([
            row["counterAccountId"],
            row["isAccountHidden"],
            row["isCounterAccountHidden"]
        ]),
        json!([theirs, true, false])
    );
    for entry in [&paid, &received] {
        assert_eq!(partner.row(entry)["isSettlement"], true);
        home.assert_same(&mut full, &mut partner, entry);
    }
}

#[test]
fn settle_up_balances_and_entries_equal_the_full_copy() {
    let mut home = Home::new("settle-up");
    busy_month(&mut home);
    let (mut full, mut partner) = (home.full(), home.hidden());
    let (wanted, got) = (full.settle_up(), partner.settle_up());
    assert_eq!(array(&wanted["balances"]).len(), 2, "pesos and dollars");
    assert_eq!(got["balances"], wanted["balances"]);
    assert_eq!(got["entries"], wanted["entries"]);
}

#[test]
fn a_friends_open_share_is_listed_under_the_payer_as_hidden() {
    let mut home = Home::new("receivable");
    home.shared("20.000", "2026-11-11", true);
    let (mut full, mut partner) = (home.full(), home.hidden());
    let mut wanted = array(&full.settle_up()["receivables"]);
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0]["isAccountHidden"], false);
    wanted[0]["isAccountHidden"] = json!(true);
    let got = array(&partner.settle_up()["receivables"]);
    assert_eq!(got, wanted);
    assert_eq!(got[0]["ownerMemberId"], home.me);
    assert_eq!(got[0]["participantName"], FRIEND);
}

#[test]
fn a_friends_reimbursement_with_both_sides_hidden_names_the_friend_and_closes_the_share() {
    let mut home = Home::new("reimbursed");
    let entry = home.shared("20.000", "2026-11-11", true);
    let paid = home.reimbursement(&entry);
    let (mut full, mut partner) = (home.full(), home.hidden());
    let row = partner.row(&paid);
    assert_eq!(
        json!([
            row["kind"],
            row["isSettlement"],
            row["isAccountHidden"],
            row["isCounterAccountHidden"]
        ]),
        json!(["transfer", false, true, true])
    );
    let friend = partner.ok("participant_list", json!({}))[0]["id"].clone();
    assert_eq!(row["reimbursedParticipantId"], friend);
    home.assert_same(&mut full, &mut partner, &paid);
    home.assert_same(&mut full, &mut partner, &entry);
    assert_eq!(partner.settle_up()["receivables"], json!([]));
}

#[test]
fn net_worth_balances_cards_and_upcoming_ignore_hidden_parts() {
    let mut home = Home::new("net-worth");
    busy_month(&mut home);
    home.cuotas();
    let their_card = home.their_card.clone();
    let on_card = expense(&their_card, clp("9.000"), "2026-11-05", "Ropa", Value::Null);
    home.payer.create(on_card);
    let (mut full, mut partner) = (home.full(), home.hidden());
    let hidden = home.hidden_ids();

    let mut wanted = full.balances();
    wanted.retain(|(id, _)| !hidden.contains(id));
    assert_eq!(partner.balances(), wanted);
    let total: i64 = wanted.iter().map(|(_, balance)| balance).sum();
    let months = |view: &str| json!({ "from": "2026-11", "to": "2026-12", "view": view });
    let all = partner.query("report_net_worth", months("combined"));
    assert_eq!(
        minor(&array(&all["points"]).last().unwrap()["netWorth"]),
        total
    );
    for view in ["personal", "household"] {
        assert_eq!(
            partner.query("report_net_worth", months(view)),
            full.query("report_net_worth", months(view)),
            "{view}"
        );
    }
    let card = json!({ "accountId": their_card, "asOf": TODAY });
    assert_eq!(
        partner.query("card_summary", card.clone()),
        full.query("card_summary", card)
    );
    let mut wanted = array(&full.query("report_upcoming", json!({ "days": 90 }))["items"]);
    wanted.retain(|i| !hidden.contains(i["accountId"].as_str().unwrap_or_default()));
    assert!(!wanted.is_empty(), "the partner's card is due");
    let got = partner.query("report_upcoming", json!({ "days": 90 }));
    assert_eq!(array(&got["items"]), wanted);
}

#[test]
fn a_shared_purchase_in_cuotas_on_a_hidden_card_counts_in_each_month() {
    let mut home = Home::new("cuotas");
    let entry = home.cuotas();
    let (mut full, mut partner) = (home.full(), home.hidden());
    let tx = partner.get(&entry);
    assert_eq!(tx["isAccountHidden"], true);
    assert_eq!(array(&tx["installment"]["schedule"]).len(), 3);
    home.assert_same(&mut full, &mut partner, &entry);
    for ((name, wanted), (_, got)) in full.reports().into_iter().zip(partner.reports()) {
        assert_eq!(got, wanted, "{name}");
    }
    let upcoming = partner.query("report_upcoming", json!({ "days": 90 }));
    assert_eq!(upcoming["items"], json!([]));
    let card = json!({ "accountId": home.their_card, "asOf": TODAY });
    let card = partner.query("card_summary", card);
    assert_eq!(minor(&card["used"]), 0);
    assert_eq!(card["plans"], json!([]));
}

#[test]
fn a_deleted_expense_whose_friends_part_was_removed_before_still_opens() {
    let mut home = Home::new("deleted");
    let with_friend = home.shared("20.000", "2026-11-11", true);
    let without = home.shared("30.000", "2026-11-12", true);
    let split = home.split(false);
    let input = expense(
        &home.mine,
        clp("30.000"),
        "2026-11-12",
        "Supermercado",
        split,
    );
    home.payer
        .ok("tx_update", json!({ "id": without, "input": input }));
    home.payer.delete(&with_friend);
    home.payer.delete(&without);
    let (mut full, mut partner) = (home.full(), home.hidden());
    for (entry, amount) in [(&with_friend, 20_000), (&without, 30_000)] {
        let tx = partner.get(entry);
        assert_eq!(tx["deleted"], true);
        assert_eq!(minor(&tx["amount"]), amount);
        assert_eq!(tx, home.masked(&full.get(entry)));
    }
}

#[test]
fn the_csv_names_whose_account_a_hidden_side_is() {
    let mut home = Home::new("csv");
    let ids = busy_month(&mut home);
    home.reimbursement(&ids[1]);
    let hidden: BTreeSet<String> = home
        .payer
        .lines("SELECT id || '|' || name FROM account")
        .iter()
        .filter_map(|line| line.split_once('|'))
        .filter(|(id, _)| home.hidden_ids().contains(*id))
        .map(|(_, name)| name.to_owned())
        .collect();
    let (mut full, mut partner) = (home.full(), home.hidden());
    let export = |mac: &mut Mac| -> Vec<Vec<String>> {
        let path = mac.path.with_extension("csv");
        let input = json!({ "query": { "view": "combined" }, "path": path.to_str().unwrap() });
        mac.ok("tx_export_csv", json!({ "input": input }));
        let csv = std::fs::read_to_string(&path).unwrap();
        csv.lines()
            .map(|line| line.split(';').map(str::to_owned).collect())
            .collect()
    };
    let mut wanted = export(&mut full);
    let columns = ["Cuenta", "Otra cuenta"].map(|title| {
        let at = wanted[0].iter().position(|t| t.trim_matches('"') == title);
        at.unwrap_or_else(|| panic!("no column {title}: {:?}", wanted[0]))
    });
    let mut renamed = [0, 0];
    for row in wanted.iter_mut().skip(1) {
        for (n, column) in columns.into_iter().enumerate() {
            if hidden.contains(row[column].trim_matches('"')) {
                row[column] = "Cuenta de Yo".to_owned();
                renamed[n] += 1;
            }
        }
    }
    assert!(renamed[0] > 0 && renamed[1] > 0, "{renamed:?}");
    assert_eq!(export(&mut partner), wanted);
}

// ───────────────────────────── REQ-705: what the partner may change ─────────────────────────────

/// What `tx_edit_details` must leave alone: every leg but its category, and every share.
fn money_side(mac: &Mac) -> Vec<String> {
    let mut rows = mac.lines(
        "SELECT id || '|' || entry_id || '|' || leg || '|' || ifnull(account_id, '-') || '|' ||
                amount_minor || '|' || currency_code || '|' || ifnull(status, '-') || '|' || deleted
             FROM posting ORDER BY id",
    );
    rows.extend(mac.lines(
        "SELECT id || '|' || entry_id || '|' || ifnull(member_id, participant_id) || '|' ||
                amount_minor || '|' || deleted FROM entry_share ORDER BY id",
    ));
    rows.extend(mac.lines("SELECT ifnull(payer_member_id, '-') FROM journal_entry ORDER BY id"));
    rows
}

#[test]
fn the_partner_saves_date_description_notes_and_category_and_nothing_else_changes() {
    let mut home = Home::new("edit");
    let entry = home.shared("20.000", "2026-11-11", true);
    let mut partner = home.hidden();
    let changes = [
        ("date", json!("2026-11-15"), "journal_entry", "entry_date"),
        (
            "description",
            json!("Feria"),
            "journal_entry",
            "description",
        ),
        ("memo", json!("con boleta"), "journal_entry", "memo"),
        ("categoryId", json!(fuel()), "posting", "category_id"),
    ];
    let money = money_side(&partner);
    let logged = |mac: &Mac| {
        mac.lines(
            "SELECT entity || '|' || op || '|' || visibility || '|' || fields_json
                 FROM change_log ORDER BY seq",
        )
    };
    let fields = |line: &str| -> BTreeSet<String> {
        let json = line.splitn(4, '|').nth(3).unwrap();
        let fields: Value = serde_json::from_str(json).unwrap();
        fields.as_object().unwrap().keys().cloned().collect()
    };
    // Each alone.
    for (name, value, entity, column) in &changes {
        let before = partner.get(&entry);
        let skip = logged(&partner).len();
        let mut input = partner.details(&entry);
        input[name] = value.clone();
        let answer = partner.edit(&input);
        let mut wanted = before.clone();
        wanted[name] = value.clone();
        assert_eq!(answer, wanted, "{name}");
        assert_eq!(partner.get(&entry), wanted, "{name}");
        assert_eq!(money_side(&partner), money, "{name}");
        let new = logged(&partner).split_off(skip);
        assert_eq!(new.len(), 1, "{name}: {new:?}");
        assert!(
            new[0].starts_with(&format!("{entity}|upsert|household|")),
            "{new:?}"
        );
        assert_eq!(fields(&new[0]), BTreeSet::from([(*column).to_owned()]));
    }
    // All together, back to how it was.
    let skip = logged(&partner).len();
    let input = json!({ "id": entry, "date": "2026-11-11", "description": "Supermercado",
                        "memo": "", "categoryId": food() });
    partner.edit(&input);
    assert_eq!(partner.details(&entry), input);
    assert_eq!(money_side(&partner), money);
    let new = logged(&partner).split_off(skip);
    assert!(
        new.iter().all(|l| l.contains("|upsert|household|")),
        "{new:?}"
    );
    let all: BTreeSet<String> = new.iter().flat_map(|l| fields(l)).collect();
    let columns = changes.iter().map(|(_, _, _, column)| (*column).to_owned());
    assert_eq!(all, columns.collect());
}

#[test]
fn an_expense_whose_friends_part_alone_is_hidden_is_edited_as_one_with_a_hidden_account() {
    let mut home = Home::new("edit-receivable");
    let entry = home.shared("30.000", "2026-11-11", true);
    let (mine, split) = (home.mine.clone(), home.split(true));
    let mut full = home.full();
    let mut partner = home.hidden_receivable();
    assert_eq!(full.get(&entry)["isReceivableHidden"], false);
    let mut wanted = full.get(&entry);
    wanted["isReceivableHidden"] = json!(true);
    // Its account is here, and only the friends' part is not.
    assert_eq!(partner.get(&entry), wanted);
    assert_eq!(wanted["accountId"], mine);
    assert_eq!(partner.row(&entry), full.row(&entry));

    let money = money_side(&partner);
    let mut input = partner.details(&entry);
    input["description"] = json!("Feria");
    input["categoryId"] = json!(fuel());
    let answer = partner.edit(&input);
    wanted["description"] = json!("Feria");
    wanted["categoryId"] = json!(fuel());
    assert_eq!(answer, wanted);
    assert_eq!(money_side(&partner), money);
    let same = expense(&mine, clp("30.000"), "2026-11-11", "Otra", split);
    partner.conflict("tx_update", json!({ "id": entry, "input": same }));
    partner.conflict("tx_delete", json!({ "id": entry }));
}

#[test]
fn edit_details_refuses_a_bad_date_text_or_category_as_tx_update_does() {
    let mut home = Home::new("edit-invalid");
    let entry = home.shared("20.000", "2026-11-11", false);
    // The partner's own shared expense, to compare with `tx_update`.
    let (theirs, split) = (home.theirs.clone(), home.split(false));
    let own = home
        .payer
        .create(expense(&theirs, clp("5.000"), "2026-11-11", "Feria", split));
    let archived = json!({ "parentId": seed_id("expense.food"), "kind": "expense",
                           "name": "Archivada" });
    let archived = home
        .payer
        .ok("category_create", json!({ "input": archived }));
    let archived = text(&archived["id"]);
    home.payer.ok(
        "category_archive",
        json!({ "input": { "id": archived, "archived": true } }),
    );
    let split = home.split(false);
    let mut partner = home.hidden();
    let nobody = "00000000-0000-7000-8000-0000000000ff";
    for (name, value) in [
        ("date", json!("2026-02-30")),
        ("description", json!("x".repeat(5_000))),
        ("memo", json!("x".repeat(50_000))),
        ("categoryId", json!(nobody)),
        ("categoryId", json!(archived)),
        ("categoryId", json!(seed_id("income.salary"))),
    ] {
        let mut input = partner.details(&entry);
        input[name] = value.clone();
        let got = partner.refused("tx_edit_details", json!({ "input": input }));
        let mut same = expense(&theirs, clp("5.000"), "2026-11-11", "Feria", split.clone());
        same[name] = value.clone();
        let wanted = partner.refused("tx_update", json!({ "id": own, "input": same }));
        assert_eq!(
            (got.code, &got.fields),
            (wanted.code, &wanted.fields),
            "{name}"
        );
        assert!(
            field(&got, name).is_some(),
            "{name}: {got} {:?}",
            got.fields
        );
    }
}

#[test]
fn edit_details_is_only_for_a_live_entry_with_a_hidden_part() {
    let mut home = Home::new("edit-other");
    let deleted = home.shared("20.000", "2026-11-11", false);
    home.payer.delete(&deleted);
    let live = home.shared("10.000", "2026-11-11", false);
    let (theirs, split) = (home.theirs.clone(), home.split(false));
    let own = home
        .payer
        .create(expense(&theirs, clp("5.000"), "2026-11-11", "Feria", split));
    let mut partner = home.hidden();
    for (entry, code) in [
        (own.as_str(), ErrorCode::Validation),
        (deleted.as_str(), ErrorCode::NotFound),
        ("00000000-0000-7000-8000-0000000000ff", ErrorCode::NotFound),
    ] {
        let mut input = partner.details(&live);
        input["id"] = json!(entry);
        input["description"] = json!("Otra");
        let error = partner.refused("tx_edit_details", json!({ "input": input }));
        assert_eq!(error.code, code, "{entry}: {error}");
    }
    let mut input = partner.details(&live);
    input["description"] = json!("Otra");
    assert_eq!(partner.edit(&input)["description"], "Otra");
}

#[test]
fn tx_update_of_an_entry_with_a_hidden_part_is_always_a_conflict() {
    let mut home = Home::new("update");
    let entry = home.shared("20.000", "2026-11-11", false);
    let (mine, theirs, split) = (home.mine.clone(), home.theirs.clone(), home.split(false));
    let settlement = home.settlement(&theirs, &mine, "1.000", "2026-11-20");
    let own = expense(&theirs, clp("5.000"), "2026-11-11", "Feria", split.clone());
    let own_id = home.payer.create(own.clone());
    let mut partner = home.hidden();
    let same = |account: &str| {
        expense(
            account,
            clp("20.000"),
            "2026-11-11",
            "Supermercado",
            split.clone(),
        )
    };
    let mut other_amount = same(&theirs);
    other_amount["amount"] = clp("21.000");
    let mut other_text = same(&theirs);
    other_text["description"] = json!("Feria");
    let mut unshared = same(&theirs);
    unshared["split"] = Value::Null;
    let transfer = json!({ "type": "transfer", "fromAccountId": theirs,
        "toAccountId": home.joint, "amount": clp("20.000"), "date": "2026-11-11" });
    let cuotas = json!({ "type": "installment_purchase", "accountId": home.their_card,
        "categoryId": food(), "price": clp("20.000"), "installments": 2,
        "installmentAmount": clp("10.000"), "date": "2026-11-11", "description": "Supermercado" });
    for input in [
        cuotas,
        same(&theirs),
        same(""),
        same(&mine),
        other_amount,
        other_text,
        unshared,
        transfer,
    ] {
        for id in [&entry, &settlement] {
            partner.conflict("tx_update", json!({ "id": id, "input": input }));
        }
    }
    // The partner still edits what is theirs.
    let mut input = own;
    input["amount"] = clp("6.000");
    let answer = partner.ok("tx_update", json!({ "id": own_id, "input": input }));
    assert_eq!(minor(&answer["amount"]), 6_000);
}

#[test]
fn only_a_settlement_with_a_visible_side_is_deleted() {
    let mut home = Home::new("delete");
    let entry = home.shared("20.000", "2026-11-11", true);
    let paid = home.reimbursement(&entry);
    let cuotas = home.cuotas();
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let sent = home.settlement(&theirs, &mine, "4.000", "2026-11-20");
    let received = home.settlement(&mine, &theirs, "1.000", "2026-11-21");
    let (mut full, mut partner) = (home.full(), home.hidden());
    for id in [&entry, &paid, &cuotas] {
        partner.conflict("tx_delete", json!({ "id": id }));
    }
    for id in [&sent, &received] {
        for mac in [&mut full, &mut partner] {
            mac.delete(id);
        }
        assert_eq!(partner.get(id)["deleted"], true);
        assert_eq!(
            partner.settle_up()["balances"],
            full.settle_up()["balances"]
        );
    }
    // Neither side here: nobody on this Mac holds an account of it.
    let mut partner = home.hidden();
    partner.sql(&format!(
        "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL
             WHERE entry_id = '{received}' AND leg = 'account'"
    ));
    partner.conflict("tx_delete", json!({ "id": received }));
    partner.delete(&sent);
}

#[test]
fn a_settlement_from_a_private_account_with_its_other_side_hidden_is_deleted_for_both() {
    let mut home = Home::new("private-side");
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let paid = home.settlement(&theirs, &mine, "4.000", "2026-11-20");
    let mut partner = home.hidden();
    partner.sql(&format!(
        "UPDATE account SET visibility = 'private' WHERE id = '{theirs}'"
    ));
    partner.delete(&paid);
    let logged = partner.lines("SELECT DISTINCT visibility FROM change_log");
    assert_eq!(logged, ["household"]);
}

#[test]
fn a_deleted_entry_with_a_hidden_part_is_not_restored() {
    let mut home = Home::new("restore");
    let entry = home.shared("20.000", "2026-11-11", false);
    home.payer.delete(&entry);
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let settlement = home.settlement(&theirs, &mine, "4.000", "2026-11-20");
    let own = expense(&theirs, clp("5.000"), "2026-11-11", "Feria", Value::Null);
    let own = home.payer.create(own);
    let cuotas = home.cuotas();
    let shared = home.shared("12.000", "2026-11-12", true);
    let paid = home.reimbursement(&shared);
    for id in [&cuotas, &paid] {
        home.payer.delete(id);
    }
    let mut partner = home.hidden();
    partner.delete(&settlement);
    partner.delete(&own);
    for id in [&entry, &settlement, &cuotas, &paid] {
        partner.conflict("tx_restore", json!({ "id": id }));
    }
    partner.ok("tx_restore", json!({ "id": own }));
    assert_eq!(partner.get(&own)["deleted"], false);
}

#[test]
fn a_reimbursement_of_a_share_with_a_hidden_part_is_a_conflict() {
    let mut home = Home::new("reimburse");
    home.shared("20.000", "2026-11-11", true);
    // The same friend owes the partner too, and that one can be recorded here.
    let friend = home.payer.ok("participant_list", json!({}))[0]["id"].clone();
    let theirs = home.theirs.clone();
    let split = json!({ "mode": "equal", "parts": [{ "memberId": home.partner },
                                                     { "participantId": friend }] });
    home.payer
        .create(expense(&theirs, clp("6.000"), "2026-11-12", "Feria", split));
    let mut partner = home.hidden();
    let groups = array(&partner.settle_up()["receivables"]);
    let share = |owner: &str| {
        let group = groups.iter().find(|g| g["ownerMemberId"] == owner);
        group.expect("a group")["shares"][0]["shareId"].clone()
    };
    let input = |share: Value| {
        json!({ "input": { "participantId": friend, "shareIds": [share],
                           "toAccountId": theirs, "date": "2026-11-25" } })
    };
    partner.conflict("reimbursement_create", input(share(&home.me)));
    partner.ok("reimbursement_create", input(share(&home.partner)));
}

#[test]
fn edit_details_of_a_settlement_reimbursement_or_cuotas_is_a_conflict() {
    let mut home = Home::new("edit-kinds");
    let entry = home.shared("20.000", "2026-11-11", true);
    let paid = home.reimbursement(&entry);
    let cuotas = home.cuotas();
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let settlement = home.settlement(&theirs, &mine, "4.000", "2026-11-20");
    let mut partner = home.hidden();
    let mut input = partner.details(&entry);
    input["description"] = json!("Otra");
    for id in [&paid, &cuotas, &settlement] {
        let mut input = input.clone();
        input["id"] = json!(id);
        partner.conflict("tx_edit_details", json!({ "input": input }));
    }
    assert_eq!(partner.edit(&input)["description"], "Otra");
}

#[test]
fn a_recurring_item_is_not_linked_to_an_entry_with_a_hidden_part() {
    let mut home = Home::new("recurring");
    let entry = home.shared("20.000", "2026-11-05", false);
    let theirs = home.theirs.clone();
    let own = expense(
        &theirs,
        clp("20.000"),
        "2026-11-05",
        "Supermercado",
        Value::Null,
    );
    let own = home.payer.create(own);
    let mut partner = home.hidden();
    let item = json!({ "name": "Supermercado", "kind": "bill",
        "template": { "type": "expense", "accountId": theirs, "categoryId": food() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "windowDays": 3,
        "amount": { "mode": "exact", "amount": clp("20.000") } });
    let item = partner.ok("recurring_upsert", json!({ "input": item }));
    let link = |entry: &str| {
        json!({ "input": { "ruleId": item["id"], "occurrenceDate": "2026-11-05",
                           "entryId": entry } })
    };
    partner.conflict("recurring_link", link(&entry));
    let linked = partner.ok("recurring_link", link(&own));
    assert_eq!(linked["recurringRuleId"], item["id"]);
}

// ───────────────────────────── imports, rules and categories ─────────────────────────────

#[test]
fn a_bank_line_confirms_my_side_of_a_settlement_and_leaves_the_hidden_one() {
    let mut home = Home::new("bank-line");
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let entry = home.settlement(&mine, &theirs, "10.000", "2026-11-20");
    let mut partner = home.hidden();
    partner.sql("UPDATE posting SET status = 'pending' WHERE leg = 'account'");
    assert_eq!(partner.row(&entry)["status"], "pending");
    let sides = |mac: &Mac| {
        mac.lines(&format!(
            "SELECT leg || '|' || amount_minor || '|' || ifnull(status, '-') || '|' || deleted
                 FROM posting WHERE entry_id = '{entry}' ORDER BY amount_minor"
        ))
    };
    assert_eq!(
        sides(&partner),
        ["hidden|-10000|-|0", "account|10000|pending|0"]
    );
    let batch = partner.stage(&theirs, "Fecha;Detalle;Monto\n20/11/2026;ABONO;10.000\n");
    let choice = json!({ "type": "merge", "entryId": entry });
    partner.commit(&batch, json!({ "choice": choice }));
    assert_eq!(
        sides(&partner),
        ["hidden|-10000|-|0", "account|10000|cleared|0"]
    );
    assert_eq!(partner.list(json!({ "view": "combined" })).len(), 1);
}

#[test]
fn a_bank_line_confirms_an_expense_whose_friends_part_alone_is_hidden_and_nothing_else() {
    let mut home = Home::new("bank-line-receivable");
    let entry = home.shared("30.000", "2026-11-11", true);
    let mine = home.mine.clone();
    let mut partner = home.hidden_receivable();
    partner.sql("UPDATE posting SET status = 'pending' WHERE leg = 'account'");
    let before = partner.get(&entry);
    assert_eq!(before["status"], "pending");
    let batch = partner.stage(&mine, "Fecha;Detalle;Monto\n11/11/2026;COMPRA;-30.000\n");
    let choice = json!({ "type": "merge", "entryId": entry });
    partner.commit(&batch, json!({ "choice": choice }));
    let mut wanted = before;
    wanted["status"] = json!("cleared");
    assert_eq!(partner.get(&entry), wanted);
    assert_eq!(partner.list(json!({ "view": "combined" })).len(), 1);
}

#[test]
fn an_import_whose_entry_has_a_hidden_part_now_is_not_undone() {
    for is_hidden in [true, false] {
        let home = Home::new(&format!("undo-{is_hidden}"));
        let (theirs, split) = (home.theirs.clone(), home.split(false));
        let mut partner = home.full();
        let batch = partner.stage(&theirs, "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n");
        partner.commit(
            &batch,
            json!({ "choice": { "type": "create" }, "categoryId": food() }),
        );
        let entry = text(&partner.list(json!({ "view": "combined" }))[0]["id"]);
        let input = expense(&theirs, clp("5.000"), "2026-11-10", "KIOSCO", split);
        partner.ok("tx_update", json!({ "id": entry, "input": input }));
        if is_hidden {
            // As when it moves to an account this Mac doesn't have.
            partner.sql(&format!(
                "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL
                     WHERE entry_id = '{entry}' AND leg = 'account'"
            ));
        }
        let preview = partner.ok("import_undo_preview", json!({ "id": batch["id"] }));
        let undo = json!({ "input": { "batchId": batch["id"], "token": preview["token"] } });
        if is_hidden {
            assert_eq!(
                preview["blockers"],
                json!([{ "entryId": entry, "date": "2026-11-10", "description": "KIOSCO",
                         "reason": "account_hidden", "participantName": null,
                         "accountId": null }])
            );
            partner.conflict("import_undo", undo);
        } else {
            assert_eq!(preview["blockers"], json!([]));
            assert_eq!(partner.ok("import_undo", undo)["type"], "undone");
        }
    }
}

#[test]
fn an_import_that_confirmed_a_leg_hidden_now_is_not_undone() {
    let mut home = Home::new("undo-changed");
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let entry = home.settlement(&mine, &theirs, "10.000", "2026-11-20");
    let mut partner = home.full();
    partner.sql("UPDATE posting SET status = 'pending' WHERE leg = 'account'");
    let batch = partner.stage(&mine, "Fecha;Detalle;Monto\n20/11/2026;CARGO;-10.000\n");
    let choice = json!({ "type": "merge", "entryId": entry });
    partner.commit(&batch, json!({ "choice": choice }));
    let preview = partner.ok("import_undo_preview", json!({ "id": batch["id"] }));
    assert_eq!(preview["blockers"], json!([]));
    partner.sql(&format!(
        "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL
             WHERE account_id = '{mine}'"
    ));
    let preview = partner.ok("import_undo_preview", json!({ "id": batch["id"] }));
    let reasons: Vec<Value> = array(&preview["blockers"])
        .iter()
        .map(|b| json!([b["entryId"], b["reason"]]))
        .collect();
    assert_eq!(reasons, [json!([entry, "account_hidden"])]);
    let undo = json!({ "input": { "batchId": batch["id"], "token": preview["token"] } });
    partner.conflict("import_undo", undo);
}

#[test]
fn a_rule_from_a_hidden_expense_starts_on_this_mac_and_none_lists_it() {
    let mut home = Home::new("rules");
    let entry = home.shared("20.000", "2026-11-11", false);
    let joint = home.joint.clone();
    let common = expense(
        &joint,
        clp("8.000"),
        "2026-11-12",
        "Supermercado",
        Value::Null,
    );
    let common = home.payer.create(common);
    let mut partner = home.hidden();
    for (id, scope) in [(&entry, "device"), (&common, "household")] {
        let input = json!({ "type": "entry", "entryId": id });
        let proposal = partner.ok("rule_propose", json!({ "input": input }));
        assert_eq!(proposal["scope"], scope);
        assert_eq!(proposal["categoryId"], food());
    }
    let rule = json!({ "name": "Super", "isEnabled": true, "scope": "household",
        "conditions": [{ "type": "description", "op": "contains", "text": "supermercado" }],
        "actions": [{ "type": "category", "categoryId": fuel() }] });
    let rule = partner.ok("rule_save", json!({ "input": rule }))["rule"]["id"].clone();
    let preview = partner.ok("rule_apply_preview", json!({ "input": { "ruleId": rule } }));
    let listed: Vec<Value> = array(&preview["rows"])
        .iter()
        .map(|r| r["entryId"].clone())
        .collect();
    assert_eq!(listed, [json!(common)]);
}

#[test]
fn a_rule_leaves_out_an_expense_whose_friends_part_alone_is_hidden() {
    let mut home = Home::new("rules-receivable");
    home.shared("30.000", "2026-11-11", true);
    let (theirs, split) = (home.theirs.clone(), home.split(false));
    let own = expense(&theirs, clp("8.000"), "2026-11-12", "Supermercado", split);
    let own = home.payer.create(own);
    let mut partner = home.hidden_receivable();
    let rule = json!({ "name": "Super", "isEnabled": true, "scope": "household",
        "conditions": [{ "type": "description", "op": "contains", "text": "supermercado" }],
        "actions": [{ "type": "status", "status": "pending" }] });
    let rule = partner.ok("rule_save", json!({ "input": rule }))["rule"]["id"].clone();
    let preview = partner.ok("rule_apply_preview", json!({ "input": { "ruleId": rule } }));
    let listed: Vec<Value> = array(&preview["rows"])
        .iter()
        .map(|r| r["entryId"].clone())
        .collect();
    assert_eq!(listed, [json!(own)]);
}

#[test]
fn merging_a_category_moves_expenses_with_a_hidden_part_too() {
    let mut home = Home::new("merge");
    let old = json!({ "parentId": seed_id("expense.food"), "kind": "expense", "name": "Vieja" });
    let old = home.payer.ok("category_create", json!({ "input": old }));
    let old = text(&old["id"]);
    let split = home.split(false);
    let mut input = expense(&home.mine, clp("20.000"), "2026-11-11", "Kiosco", split);
    input["categoryId"] = json!(old);
    let entry = home.payer.create(input);
    let mut partner = home.hidden();
    let money = money_side(&partner);
    assert_eq!(partner.november(&old), 10_000);
    let merge = json!({ "id": old, "mergeIntoId": food() });
    partner.ok("category_delete", json!({ "input": merge }));
    assert_eq!(partner.get(&entry)["categoryId"], food());
    assert_eq!(partner.november(&food()), 10_000);
    assert_eq!(money_side(&partner), money);
}

// ───────────────────────────── privacy ─────────────────────────────

/// What `f` logs at `info` or above. The subscriber is global: a scoped one can miss lines when
/// other tests run at the same time.
fn info_log(f: impl FnOnce() + Send) -> String {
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
    const THREAD: &str = "m7-info-capture";
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap();
    });
    let bytes = buf.0.lock().unwrap().clone();
    let log = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = log.lines().filter(|l| l.contains(THREAD)).collect();
    lines.join("\n")
}

#[test]
fn no_log_line_holds_the_amount_description_or_note_of_a_hidden_entry() {
    let mut home = Home::new("log");
    let split = home.split(true);
    let mut input = expense(
        &home.mine,
        clp("7.654.321"),
        "2026-11-11",
        "Reservado",
        split,
    );
    input["memo"] = json!("Nota oculta");
    let entry = home.payer.create(input);
    let mut partner = home.hidden();
    let log = info_log(|| {
        let mut input = partner.details(&entry);
        input["description"] = json!("Reservado dos");
        input["memo"] = json!("Nota oculta dos");
        partner.edit(&input);
        partner.row(&entry);
        partner.settle_up();
        partner.reports();
        input["date"] = json!("2026-02-30");
        partner.refused("tx_edit_details", json!({ "input": input }));
        for command in ["tx_delete", "tx_restore"] {
            let _ = partner.call(command, json!({ "id": entry }));
        }
    });
    assert!(log.contains("tx_edit_details"), "nothing was logged: {log}");
    for secret in ["7654321", "7.654.321", "Reservado", "Nota oculta", FRIEND] {
        assert!(!log.contains(secret), "{secret} is in the log");
    }
}

// ───────────────────────────── the journey ─────────────────────────────

#[test]
fn journey_the_partner_reviews_the_month_corrects_an_expense_and_deletes_a_wrong_settlement() {
    let mut home = Home::new("journey");
    let entry = home.shared("20.000", "2026-11-11", false);
    let (mine, theirs) = (home.mine.clone(), home.theirs.clone());
    let wrong = home.settlement(&theirs, &mine, "3.000", "2026-11-20");
    let mut partner = home.hidden();
    let owed = |mac: &mut Mac| minor(&mac.settle_up()["balances"][0]["amount"]);

    // The month shows my half, and what I still owe.
    assert_eq!(partner.november(&food()), 10_000);
    assert_eq!(owed(&mut partner), 7_000);
    // It was fuel: the money moves in the reports and the debt stays.
    let mut input = partner.details(&entry);
    input["categoryId"] = json!(fuel());
    input["description"] = json!("Bencina");
    partner.edit(&input);
    assert_eq!(partner.november(&food()), 0);
    assert_eq!(partner.november(&fuel()), 10_000);
    assert_eq!(owed(&mut partner), 7_000);
    // The payment never happened.
    partner.delete(&wrong);
    assert_eq!(owed(&mut partner), 10_000);
    assert_eq!(partner.balances().iter().map(|(_, b)| b).sum::<i64>(), 0);
    // The amount is not mine to change, nor the expense to delete.
    let split = home.split(false);
    let more = expense(&theirs, clp("30.000"), "2026-11-11", "Bencina", split);
    partner.conflict("tx_update", json!({ "id": entry, "input": more }));
    partner.conflict("tx_delete", json!({ "id": entry }));
    assert_eq!(partner.row(&entry)["description"], "Bencina");
}
