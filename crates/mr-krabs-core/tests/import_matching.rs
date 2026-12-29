//! Matching an import against a database (REQ-506, REQ-507, REQ-508), through
//! `App::import_match` and the synthetic month of `mrk-fixtures`. The rules one by one are in
//! `mrk-domain`'s `import_matching`. Nothing stages or commits a file yet, so rows go in by SQL
//! as those slices will leave them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mr_krabs_core::App;
use mr_krabs_core::api::ImportSeenBefore;
use mr_krabs_core::commands::dispatch;
use mr_krabs_core::import_match::{
    ImportMatch, MatchTarget, NotConvertible, Pending, Proposal, TakenBy,
};
use mr_krabs_core::seed::seed_id;
use mrk_fixtures::{Case, Expected, ExpectedRow, HouseholdMonth, RecordedKind, month};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const CHECKING: &str = "month-checking-csv";
const SAVINGS: &str = "month-savings-csv";
const CARD: &str = "month-card-xlsx";
const OVERLAP: &str = "month-checking-overlap-csv";

struct Env {
    dir: PathBuf,
    app: App,
    db: Store,
    /// Account ids by the fixture's name.
    accounts: BTreeMap<&'static str, String>,
    /// Entry ids, or the rule's for the rent, by the fixture's name.
    entries: BTreeMap<&'static str, String>,
    month: HouseholdMonth,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-m5-match-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let app = App::open(&path).unwrap();
        let mut env = Self {
            dir,
            app,
            db: Store::open(&path).unwrap(),
            accounts: BTreeMap::new(),
            entries: BTreeMap::new(),
            month: month(7),
        };
        env.ok(
            "household_create",
            json!({ "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" }),
        );
        let days = env.month.card;
        for (name, input) in [
            ("checking", json!({ "kind": "checking" })),
            ("savings", json!({ "kind": "savings" })),
            (
                "card",
                json!({ "kind": "credit_card", "statementDay": days.statement_day,
                        "dueDay": days.due_day }),
            ),
        ] {
            let mut input = input;
            input["name"] = json!(name);
            input["currency"] = json!("CLP");
            let id = env.ok("account_create", input);
            env.accounts.insert(name, id);
        }
        env
    }

    /// Runs a command and returns the id it answers.
    fn ok(&mut self, name: &str, input: Value) -> String {
        let out = dispatch(&mut self.app, name, json!({ "input": input }))
            .unwrap_or_else(|e| panic!("{name} failed: {e} {:?}", e.fields));
        let id = [&out["id"], &out["row"]["id"], &out["tx"]["id"]];
        id.into_iter()
            .find_map(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    fn sql(&self, sql: &str) {
        self.db.connection().execute_batch(sql).unwrap();
    }

    fn text(&self, sql: &str) -> String {
        let db = self.db.connection();
        db.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// Records what the month says was there before importing.
    fn record_month(&mut self) {
        for r in self.month.recorded.clone() {
            let clp = |minor: i64| json!({ "amount": minor.to_string(), "currency": "CLP" });
            let account = self.accounts[r.account].clone();
            let mut input = match r.kind {
                RecordedKind::Movement => json!({ "type": "expense", "accountId": account,
                    "categoryId": seed_id("expense.food"), "amount": clp(-r.amount_minor) }),
                RecordedKind::Transfer { to } => json!({ "type": "transfer",
                    "fromAccountId": account, "toAccountId": self.accounts[to],
                    "amount": clp(-r.amount_minor) }),
                RecordedKind::Purchase {
                    installments,
                    first_due,
                } => json!({ "type": "installment_purchase", "accountId": account,
                    "categoryId": seed_id("expense.food"), "price": clp(-r.amount_minor),
                    "installments": installments,
                    "installmentAmount": clp(-r.amount_minor / i64::from(installments)),
                    "firstDueMonth": first_due.to_string()[..7] }),
                RecordedKind::UnpaidRecurring => {
                    let id = self.ok(
                        "recurring_upsert",
                        json!({ "name": r.text, "kind": "bill",
                            "template": { "type": "expense", "accountId": account,
                                "categoryId": seed_id("expense.fixed.housing") },
                            "recurrence": { "freq": "monthly", "interval": 1,
                                "monthDay": r.date.day() },
                            "startDate": r.date.to_string(),
                            "amount": { "mode": "exact", "amount": clp(-r.amount_minor) } }),
                    );
                    self.entries.insert(r.id, id);
                    continue;
                }
            };
            input["date"] = json!(r.date.to_string());
            input["description"] = json!(r.text);
            self.ok("tx_create", input);
            let id = self.text(&format!(
                "SELECT id FROM journal_entry WHERE entry_date = '{}' AND description = '{}'",
                r.date, r.text
            ));
            self.entries.insert(r.id, id);
        }
    }

    fn rows(&self, file: &str) -> Vec<ExpectedRow> {
        let found = self.month.files.iter().find(|f| f.fixture.name == file);
        match &found.expect("a file of the month").fixture.expected {
            Expected::Rows(rows) => rows.clone(),
            _ => panic!("{file} has rows"),
        }
    }

    /// Stages a file of the month as the review will.
    fn stage(&self, file: &str) {
        let account = self.month.files.iter().find(|f| f.fixture.name == file);
        let account = account.expect("a file of the month").account;
        self.stage_rows(file, account, &self.rows(file));
    }

    fn stage_rows(&self, batch: &str, account: &str, rows: &[ExpectedRow]) {
        let account = &self.accounts[account];
        let mut sql = format!(
            "BEGIN; INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,\
             status,created_at,hlc,hlc_device) VALUES ('{batch}','{account}','x','{batch}',\
             'mapping','staged','2026-12-01',0,''); \
             INSERT INTO import_batch_local (batch_id) VALUES ('{batch}');"
        );
        for r in rows {
            let or_null = |v: Option<String>| v.map_or("NULL".into(), |v| format!("'{v}'"));
            let (number, of) = r.installment.map_or((None, None), |c| {
                (Some(c.number.to_string()), Some(c.of.to_string()))
            });
            let (decision, by) = if r.is_skipped {
                ("skip", "'auto'")
            } else {
                ("pending", "NULL")
            };
            sql += &format!(
                "INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,\
                 currency_code,source_category,installment_no,installment_total,decision,\
                 decided_by) VALUES ('{batch}:{no}','{batch}',{no},{},'{}',{},'CLP',{},{},{},\
                 '{decision}',{by});",
                or_null(r.date.map(|d| d.to_string())),
                r.text,
                or_null(r.amount_minor.map(|a| a.to_string())),
                or_null(r.category.clone()),
                or_null(number),
                or_null(of),
                no = r.row,
            );
        }
        self.sql(&(sql + "COMMIT;"));
    }

    /// Leaves a review as Commit will: every row with its key, its decision and what it wrote or
    /// joined, and no text but its day (N-539). `entry_of` gives each written row its transaction.
    fn commit(&self, batch: &str, entry_of: impl Fn(&ImportMatch) -> Option<String>) {
        for m in self.matches().values().filter(|m| m.batch_id == batch) {
            let (decision, by, entry) = match &m.proposal {
                Some(Proposal::Merge { entry_id }) => ("merge", "auto", Some(entry_id.clone())),
                Some(Proposal::Skip) => ("skip", "auto", None),
                _ => match entry_of(m) {
                    Some(entry) => ("create", "user", Some(entry)),
                    None => ("skip", "user", None),
                },
            };
            let entry = entry.map_or("NULL".into(), |e| format!("'{e}'"));
            self.sql(&format!(
                "UPDATE import_row SET line_key='{}', decision='{decision}', decided_by='{by}', \
                 matched_entry_id={entry} WHERE id='{}'",
                m.line_key, m.row_id
            ));
        }
        self.sql(&format!(
            "UPDATE import_row SET description=NULL, amount_minor=NULL, \
             source_category=NULL WHERE batch_id='{batch}'; \
             UPDATE import_batch SET status='committed' WHERE id='{batch}';"
        ));
    }

    /// A plain expense or income written for a row, as `create` does.
    fn write_entry(&self, m: &ImportMatch) -> String {
        let id = format!("entry of {}", m.row_id);
        let (row, account) = (&m.row_id, &self.accounts["checking"]);
        self.sql(&format!(
            "INSERT INTO journal_entry (id,entry_date,kind,description,hlc,hlc_device) \
             SELECT '{id}',txn_date,'regular',description,1,'a' FROM import_row WHERE id='{row}'; \
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,\
             hlc,hlc_device) SELECT '{id} a','{id}','account','{account}',amount_minor,'CLP',\
             'cleared',1,'a' FROM import_row WHERE id='{row}'; \
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,\
             hlc_device) SELECT '{id} c','{id}','category',CASE WHEN amount_minor < 0 THEN '{}' \
             ELSE '{}' END,-amount_minor,'CLP',1,'a' FROM import_row WHERE id='{row}';",
            seed_id("expense.food"),
            seed_id("income.salary"),
        ));
        id
    }

    /// One line more in `batch`, on `account`, in pesos. Returns its id.
    fn put(&self, batch: &str, account: &str, date: &str, text: &str, minor: i64) -> String {
        let account = &self.accounts[account];
        let count =
            format!("SELECT CAST(count(*) AS TEXT) FROM import_row WHERE batch_id='{batch}'");
        let no = self.text(&count).parse::<i64>().unwrap() + 1;
        self.sql(&format!(
            "INSERT OR IGNORE INTO import_batch (id,account_id,file_name,file_sha256,extractor,\
             status,created_at,hlc,hlc_device) VALUES ('{batch}','{account}','x','{batch}',\
             'mapping','staged','2026-12-01',0,''); \
             INSERT OR IGNORE INTO import_batch_local (batch_id) VALUES ('{batch}'); \
             INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,\
             currency_code) VALUES ('{batch}:{no}','{batch}',{no},'{date}','{text}',{minor},'CLP');"
        ));
        format!("{batch}:{no}")
    }

    fn set(&self, row: &str, what: &str) {
        self.sql(&format!("UPDATE import_row SET {what} WHERE id = '{row}'"));
    }

    fn set_status(&self, batch: &str, status: &str) {
        self.sql(&format!(
            "UPDATE import_batch SET status = '{status}' WHERE id = '{batch}'"
        ));
    }

    /// Records a plain expense or income in pesos.
    fn record(&self, id: &str, account: &str, date: &str, text: &str, minor: i64) {
        let account = &self.accounts[account];
        let category = seed_id(if minor < 0 {
            "expense.food"
        } else {
            "income.salary"
        });
        self.sql(&format!(
            "INSERT INTO journal_entry (id,entry_date,kind,description,hlc,hlc_device) \
             VALUES ('{id}','{date}','regular','{text}',1,'a'); \
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,\
             hlc,hlc_device) VALUES ('{id} a','{id}','account','{account}',{minor},'CLP',\
             'cleared',1,'a'); \
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,\
             hlc_device) VALUES ('{id} c','{id}','category','{category}',-({minor}),'CLP',1,'a');"
        ));
    }

    /// Records a purchase of `each` in `total` cuotas on a card, the first due in November.
    /// Returns its transaction.
    fn purchase(&mut self, account: &str, text: &str, total: i64, each: (i64, &str)) -> String {
        let (each, currency) = each;
        let money = |minor: i64| {
            let amount = match currency {
                "USD" => format!("{},00", minor / 100),
                _ => minor.to_string(),
            };
            json!({ "amount": amount, "currency": currency })
        };
        let input = json!({ "type": "installment_purchase", "accountId": self.accounts[account],
            "categoryId": seed_id("expense.food"), "price": money(each * total),
            "installments": total, "installmentAmount": money(each),
            "firstDueMonth": "2026-11", "date": "2026-11-05", "description": text });
        self.ok("tx_create", input);
        self.text(&format!(
            "SELECT id FROM journal_entry WHERE description = '{text}'"
        ))
    }

    fn cuota_id(&self, entry: &str, number: u8) -> String {
        self.text(&format!(
            "SELECT i.id FROM installment i JOIN journal_entry e \
             ON e.installment_plan_id = i.plan_id WHERE i.number = {number} AND e.id = '{entry}'"
        ))
    }

    fn matches(&self) -> BTreeMap<String, ImportMatch> {
        let all = self.app.import_match().unwrap();
        all.into_iter().map(|m| (m.row_id.clone(), m)).collect()
    }

    /// The row of the file that is there for a case.
    fn row(&self, file: &str, wanted: impl Fn(&Case) -> bool) -> String {
        let rows = self.rows(file);
        let row = rows.iter().find(|r| r.case.as_ref().is_some_and(&wanted));
        format!("{file}:{}", row.expect("a row for the case").row)
    }
}

fn merge(entry_id: &str) -> Option<Proposal> {
    Some(Proposal::Merge {
        entry_id: entry_id.into(),
    })
}

fn create() -> Option<Proposal> {
    Some(Proposal::Create {
        recurring_rule_id: None,
    })
}

fn known(installment_id: String) -> Option<Proposal> {
    Some(Proposal::InstallmentKnown { installment_id })
}

const CHOOSE: Option<Proposal> = Some(Proposal::Pending(Pending::ChooseMatch));

/// Everything the app keeps, but SQLite's own tables.
fn snapshot(db: &Store) -> Vec<String> {
    let mut out = Vec::new();
    for table in db.table_names().unwrap() {
        let mut stmt = db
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

#[test]
fn ac01_a_recorded_purchase_is_proposed_as_a_merge_and_nothing_is_written() {
    let mut env = Env::new("ac01");
    env.record_month();
    env.stage(CHECKING);
    let before = snapshot(&env.db);
    let row = env.row(CHECKING, |c| {
        *c == Case::Duplicate {
            recorded: "groceries",
        }
    });
    let m = &env.matches()[&row];
    let entry_id = env.entries["groceries"].clone();
    assert_eq!(m.proposal, merge(&entry_id));
    assert_eq!(m.candidates.len(), 1);
    assert_eq!(m.candidates[0].target, MatchTarget::Duplicate { entry_id });
    // A day apart, and both recorded words are in the line.
    assert_eq!(m.candidates[0].score, Some(90));
    assert_eq!(snapshot(&env.db), before);
}

/// The whole month at once: each line gets what its case says, and the rest are new. The rent
/// is recorded as a recurring item and the sofa as a purchase in 6 cuotas.
#[test]
fn every_line_of_the_month_gets_the_proposal_of_its_case() {
    let mut env = Env::new("ac25");
    env.record_month();
    let files = [CHECKING, SAVINGS, CARD];
    for file in files {
        env.stage(file);
    }
    let matches = env.matches();
    let mut seen = 0;
    for (file, r) in files
        .iter()
        .flat_map(|f| env.rows(f).into_iter().map(move |r| (*f, r)))
    {
        let id = format!("{file}:{}", r.row);
        if r.date.is_none() {
            assert!(!matches.contains_key(&id), "a closing line is left out");
            continue;
        }
        let expected = match &r.case {
            None | Some(Case::Refund) => create(),
            Some(
                Case::Duplicate { recorded }
                | Case::CardPayment {
                    recorded: Some(recorded),
                },
            ) => merge(&env.entries[recorded]),
            Some(Case::Ambiguous { .. }) => CHOOSE,
            Some(Case::Transfer { file, row }) => Some(Proposal::Transfer {
                account_id: env.accounts[if *file == SAVINGS {
                    "savings"
                } else {
                    "checking"
                }]
                .clone(),
                row_id: format!("{file}:{row}"),
            }),
            Some(Case::CardPayment { recorded: None }) => {
                Some(Proposal::Pending(Pending::AccountMissing))
            }
            Some(Case::RecordedInstallment { recorded }) => {
                known(env.cuota_id(&env.entries[recorded], 2))
            }
            Some(Case::Recurring { recorded }) => Some(Proposal::Create {
                recurring_rule_id: Some(env.entries[recorded].clone()),
            }),
            Some(Case::FirstInstallment) => Some(Proposal::InstallmentPurchase),
            Some(Case::LaterInstallment) => Some(Proposal::Pending(Pending::ChooseInstallment)),
            Some(Case::AlreadyImported { .. }) => panic!("only in the overlapping file"),
        };
        assert_eq!(matches[&id].proposal, expected, "{id} {:?}", r.case);
        seen += 1;
    }
    assert_eq!(seen, 20);
}

#[test]
fn ac04_lines_of_a_committed_statement_are_skipped_in_the_next_one() {
    let env = Env::new("ac04");
    env.stage(CHECKING);
    env.commit(CHECKING, |m| Some(env.write_entry(m)));
    env.stage(OVERLAP);
    let matches = env.matches();
    let rows = env.rows(OVERLAP);
    let rows: Vec<_> = rows.iter().filter(|r| r.date.is_some()).collect();
    assert_eq!(matches.len(), rows.len());
    let mut skipped = 0;
    for r in rows {
        let m = &matches[&format!("{OVERLAP}:{}", r.row)];
        if matches!(r.case, Some(Case::AlreadyImported { .. })) {
            assert_eq!(m.proposal, Some(Proposal::Skip));
            assert_eq!(m.seen_before, Some(ImportSeenBefore::Imported));
            assert_eq!(m.candidates, []);
            skipped += 1;
        } else {
            assert_eq!((m.proposal.clone(), m.seen_before), (create(), None));
        }
    }
    assert_eq!(skipped, 3);
}

#[test]
fn a_line_omitted_deleted_or_undone_is_matched_as_the_first_time() {
    let env = Env::new("ac06");
    env.stage(CHECKING);
    let first = env.matches();
    let cinema = first.keys().next().unwrap().clone();
    env.commit(CHECKING, |m| {
        (m.row_id != cinema).then(|| env.write_entry(m))
    });
    // The same file again.
    let rows = env.rows(CHECKING);
    env.stage_rows("again", "checking", &rows);
    let again = |row: &str| env.matches()[&row.replace(CHECKING, "again")].clone();
    let omitted = again(&cinema);
    assert_eq!(omitted.proposal, create());
    assert_eq!(omitted.seen_before, Some(ImportSeenBefore::Skipped));
    let other = first.keys().nth(1).unwrap();
    assert_eq!(again(other).proposal, Some(Proposal::Skip));
    env.sql(&format!(
        "UPDATE journal_entry SET deleted = 1 WHERE id = 'entry of {other}'"
    ));
    assert_eq!(
        (again(other).proposal, again(other).seen_before),
        (create(), None)
    );
    // The whole import undone: no line of it counts, omitted or not.
    env.sql(&format!(
        "UPDATE journal_entry SET deleted = 1; \
         UPDATE import_batch SET status = 'reverted' WHERE id = '{CHECKING}'"
    ));
    for m in env.matches().values() {
        assert_eq!((m.proposal.clone(), m.seen_before), (create(), None));
    }
}

#[test]
fn the_card_payment_joins_both_files_also_one_after_the_other() {
    let mut env = Env::new("ac08");
    env.record_month();
    env.stage(CHECKING);
    env.stage(CARD);
    let payment = env.entries["card-payment"].clone();
    let out = env.row(CHECKING, |c| {
        *c == Case::Duplicate {
            recorded: "card-payment",
        }
    });
    let into = env.row(CARD, |c| {
        matches!(c, Case::CardPayment { recorded: Some(_) })
    });
    let matches = env.matches();
    assert_eq!(matches[&out].proposal, merge(&payment));
    assert_eq!(matches[&into].proposal, merge(&payment));
    // Once the account's file is committed, its side is used and the card's is not.
    env.commit(CHECKING, |_| None);
    assert_eq!(env.matches()[&into].proposal, merge(&payment));
    let line = env.rows(CHECKING);
    let mut line = line
        .into_iter()
        .find(|r| out.ends_with(&format!(":{}", r.row)))
        .unwrap();
    line.text = "OTRO PAGO TARJETA FICTICIA".into();
    line.row = 1;
    env.stage_rows("later", "checking", &[line]);
    let late = &env.matches()["later:1"];
    assert_eq!(late.candidates[0].taken, Some(TakenBy::EarlierImport));
    assert_eq!(late.proposal, CHOOSE);
}

/// What the user chose, and what an earlier statement was recognised as, are read back.
#[test]
fn a_cuota_or_item_already_taken_is_not_proposed_again() {
    let mut env = Env::new("taken");
    env.record_month();
    env.stage(CARD);
    env.stage(CHECKING);
    let sofa = env.row(CARD, |c| matches!(c, Case::RecordedInstallment { .. }));
    let rent = env.row(CHECKING, |c| matches!(c, Case::Recurring { .. }));
    let copy_of = |file: &str, row: &str| {
        let rows = env.rows(file).into_iter();
        let mut rows = rows.filter(|r| row.ends_with(&format!(":{}", r.row)));
        let mut copy = rows.next().unwrap();
        copy.text += " SUCURSAL";
        copy.row = 900;
        copy
    };
    // Under review: the same line twice, one of them decided by the user.
    let matches = env.matches();
    let Some(Proposal::InstallmentKnown { installment_id }) = matches[&sofa].proposal.clone()
    else {
        panic!("the sofa's cuota is recognised");
    };
    let rule = env.entries["rent"].clone();
    env.stage_rows("sofa again", "card", &[copy_of(CARD, &sofa)]);
    env.stage_rows("rent again", "checking", &[copy_of(CHECKING, &rent)]);
    env.sql(&format!(
        "UPDATE import_row SET batch_id = 'sofa again', row_no = 1, decided_by = 'user', \
             decision = 'installment_known', installment_id = '{installment_id}' \
             WHERE id = '{sofa}'; \
         UPDATE import_row SET batch_id = 'rent again', row_no = 1, decided_by = 'user', \
             decision = 'create', recurring_rule_id = '{rule}' WHERE id = '{rent}';"
    ));
    let matches = env.matches();
    let (cuota, item) = (&matches["sofa again:900"], &matches["rent again:900"]);
    assert_eq!(cuota.candidates[0].taken, Some(TakenBy::Row(sofa.clone())));
    assert_eq!(cuota.proposal, CHOOSE);
    assert_eq!(item.candidates[0].taken, Some(TakenBy::Row(rent)));
    assert_eq!(item.proposal, create());
    // Once committed, a cuota stays taken for every later statement.
    env.sql("UPDATE import_batch SET status = 'committed' WHERE id = 'sofa again'");
    env.stage_rows("later", "card", &[copy_of(CARD, &sofa)]);
    let later = &env.matches()["later:900"];
    assert_eq!(later.candidates[0].taken, Some(TakenBy::EarlierImport));
    assert_eq!(later.proposal, CHOOSE);
}

#[test]
fn ac22_a_transaction_recorded_meanwhile_is_a_new_candidate() {
    let mut env = Env::new("ac22");
    env.stage(CHECKING);
    let row = env.row(CHECKING, |c| {
        *c == Case::Duplicate {
            recorded: "groceries",
        }
    });
    assert_eq!(env.matches()[&row].proposal, create());
    env.record_month();
    assert_eq!(
        env.matches()[&row].proposal,
        merge(&env.entries["groceries"])
    );
}

/// A workbook's rows: the account of their label, months left out, labels not imported, and a
/// page still open. Its transactions are not a bank's lines, so a statement can join them.
#[test]
fn a_workbook_takes_part_only_with_what_it_will_import() {
    let env = Env::new("ac26");
    let rows = env.rows(CHECKING);
    let mut book: Vec<ExpectedRow> = rows.into_iter().filter(|r| r.date.is_some()).collect();
    book.truncate(3);
    env.stage_rows("book", "savings", &book);
    let checking = &env.accounts["checking"];
    env.sql(&format!(
        "UPDATE import_batch_local SET workbook_year = 2026; \
         UPDATE import_row SET sheet_part = 'expense', source_category = 'Súper'; \
         UPDATE import_row SET source_category = 'Notas' WHERE row_no = {}; \
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,account_id) VALUES \
             ('book','super','expense','Súper','expense','{checking}'), \
             ('book','notas','expense','Notas','skip',NULL);",
        book[0].row
    ));
    assert_eq!(env.matches().len(), 0, "still being prepared");
    env.sql("UPDATE import_batch_local SET is_prepared = 1");
    let matches = env.matches();
    assert_eq!(matches.len(), 2, "the label that is not imported is out");
    env.sql("INSERT INTO import_month (batch_id,period,is_included) VALUES ('book','2026-11',0)");
    assert_eq!(env.matches().len(), 0);
    env.sql("UPDATE import_month SET is_included = 1");
    // The label's account: the statement of that account finds what the workbook wrote.
    env.commit("book", |m| Some(env.write_entry(m)));
    env.stage(CHECKING);
    let row = format!("{CHECKING}:{}", book[1].row);
    let m = &env.matches()[&row];
    assert_eq!(m.proposal, merge(&format!("entry of book:{}", book[1].row)));
    assert_eq!(m.candidates[0].taken, None);
}

/// F49: the row's own account, then its label's; and a label is its workbook, part and name.
#[test]
fn a_row_finds_its_own_label_and_its_account_counts_first() {
    let env = Env::new("labels");
    let (checking, savings) = (&env.accounts["checking"], &env.accounts["savings"]);
    let row = |batch: &str, part: &str, minor| {
        let row = env.put(batch, "card", "2026-11-10", "LUZ", minor);
        env.set(
            &row,
            &format!("sheet_part = '{part}', source_category = 'Luz'"),
        );
        row
    };
    let bill = row("book", "expense", -1_000);
    let moved = row("book", "expense", -2_000);
    let left_out = row("book", "savings", -3_000);
    let other = row("other", "expense", -4_000);
    env.set(&moved, &format!("account_id = '{savings}'"));
    env.sql(&format!(
        "UPDATE import_batch_local SET workbook_year = 2026, is_prepared = 1; \
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,account_id) VALUES \
             ('book','luz','expense','Luz','expense','{checking}'), \
             ('book','luz','savings','Luz','skip',NULL), \
             ('other','luz','expense','Luz','expense','{savings}');"
    ));
    env.record("bill", "checking", "2026-11-10", "Luz", -1_000);
    env.record("moved", "savings", "2026-11-10", "Luz", -2_000);
    env.record("other", "savings", "2026-11-10", "Luz", -4_000);
    let matches = env.matches();
    assert_eq!(matches[&bill].proposal, merge("bill"));
    assert_eq!(matches[&moved].proposal, merge("moved"));
    assert_eq!(matches[&other].proposal, merge("other"));
    assert!(!matches.contains_key(&left_out));
}

/// F52: what makes a row a workbook's is its file, at both ends.
#[test]
fn a_workbooks_row_is_one_also_without_its_part_of_the_sheet() {
    let env = Env::new("kind");
    env.record("e", "checking", "2026-11-10", "Bus", -5_000);
    let first = env.put("book", "checking", "2026-11-10", "BUS", -5_000);
    let account = &env.accounts["checking"];
    env.set(
        &first,
        &format!(
            "account_id = '{account}', decision = 'create', decided_by = 'user', \
             matched_entry_id = 'e'"
        ),
    );
    env.set_status("book", "committed");
    let next = env.put("again", "checking", "2026-11-10", "METRO", -5_000);
    env.sql("UPDATE import_batch_local SET workbook_year = 2026, is_prepared = 1");
    let m = &env.matches()[&next];
    assert_eq!(m.candidates[0].taken, Some(TakenBy::EarlierImport));
    assert_eq!(m.proposal, CHOOSE);
}

/// F74: without it, its bank line would be proposed as new and counted twice.
#[test]
fn a_recorded_date_that_cannot_be_read_stops_the_call() {
    let env = Env::new("bad-entry");
    env.record("bad", "checking", "2026-02-30", "Bus", -5_000);
    env.put("file", "checking", "2026-02-28", "BUS", -5_000);
    env.put("file", "checking", "2026-03-02", "PAN", -900);
    let error = env.app.import_match().unwrap_err();
    assert_eq!(error.message, "a stored date is not a civil date");
}

/// F79: nor may a late payment, which is read apart from those near the file's dates.
#[test]
fn a_late_payments_date_that_cannot_be_read_stops_the_call() {
    let mut env = Env::new("bad-late-payment");
    let rent = env.ok(
        "recurring_upsert",
        json!({ "name": "Arriendo", "kind": "bill", "windowDays": 6,
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 28 },
            "template": { "type": "expense", "accountId": env.accounts["checking"],
                "categoryId": seed_id("expense.fixed.housing") },
            "startDate": "2026-03-28",
            "amount": { "mode": "exact", "amount": { "amount": "400000", "currency": "CLP" } } }),
    );
    env.record("bad", "checking", "2026-02-30", "Arriendo", -400_000);
    env.sql(&format!(
        "UPDATE journal_entry SET recurring_rule_id = '{rent}' WHERE id = 'bad'"
    ));
    let row = env.put("file", "checking", "2026-03-05", "ARRIENDO", -400_000);
    let error = env.app.import_match().unwrap_err();
    assert_eq!(error.message, "a stored date is not a civil date");
    // Once its window is long over, it can't be this line.
    env.set(&row, "txn_date = '2026-05-15'");
    assert_eq!(env.matches()[&row].candidates, []);
}

/// F92: a date that may still matter stops the call, and an old one never does.
#[test]
fn f92_an_impossible_date_stops_the_call_only_while_it_may_matter() {
    let mut env = Env::new("f92");
    let rent = env.ok(
        "recurring_upsert",
        json!({ "name": "Arriendo", "kind": "bill", "windowDays": 3,
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "template": { "type": "expense", "accountId": env.accounts["checking"],
                "categoryId": seed_id("expense.fixed.housing") },
            "startDate": "2027-02-05",
            "amount": { "mode": "exact", "amount": { "amount": "400000", "currency": "CLP" } } }),
    );
    env.record("paid", "checking", "2026-11-05", "Arriendo", -400_000);
    env.sql(&format!(
        "UPDATE journal_entry SET recurring_rule_id = '{rent}' WHERE id = 'paid'"
    ));
    let row = env.put("file", "checking", "2026-11-28", "PAN", -900);
    let stops = |entry: &str, paid: &str, line: &str| {
        env.sql(&format!(
            "UPDATE journal_entry SET entry_date = '{entry}', recurring_date = {paid} \
             WHERE id = 'paid'"
        ));
        env.set(&row, &format!("txn_date = '{line}'"));
        let error = env.app.import_match().err();
        if let Some(error) = &error {
            assert_eq!(error.message, "a stored date is not a civil date");
        }
        error.is_some()
    };
    // The date it paid: near the file, still open, and long over.
    assert!(stops("2026-11-28", "'2026-11-31'", "2026-11-28"));
    assert!(stops("2026-11-20", "'2026-11-31'", "2026-12-04"));
    assert!(!stops("2026-02-10", "'2026-02-30'", "2026-11-28"));
    assert!(!stops("2026-11-28", "NULL", "2026-11-28"));
    // Its own date, after the last day that the file reaches: the month and the year end there.
    assert!(stops("2026-11-31", "NULL", "2026-11-28"));
    assert!(stops("2026-13-05", "NULL", "2026-12-29"));
    assert!(!stops("2026-11-31", "NULL", "2026-10-20"));
    assert!(!stops("2025-13-05", "NULL", "2026-11-28"));
    // Only its month, or its year, is known: it may be any day of it.
    assert!(stops("2026-13-05", "NULL", "2026-11-28"));
    assert!(stops("2026-11-31", "NULL", "2026-11-20"));
    // Near the file, but what it paid was over long ago.
    assert!(!stops("2026-11-27", "'2026-02-30'", "2026-11-28"));
    // The last day there is.
    assert!(stops("9999-12-31", "'9999-12-32'", "9999-12-31"));
    // The day after the last one that matters is not read.
    assert!(!stops("2026-12-01", "NULL", "2026-11-28"));
}

#[test]
fn f103_a_line_on_the_last_day_there_is_joins_its_transaction() {
    let env = Env::new("f103");
    env.record("last", "checking", "9999-12-31", "Pan", -900);
    let row = env.put("file", "checking", "9999-12-31", "PAN", -900);
    assert_eq!(env.matches()[&row].proposal, merge("last"));
}

/// F86: the day of a committed row is read back, by kind of file.
#[test]
fn f86_the_day_of_a_committed_row_is_compared_with_the_other_side() {
    let env = Env::new("f86");
    env.record("t", "checking", "2026-11-11", "Traspaso", -70_000);
    let savings = &env.accounts["savings"];
    env.sql(&format!(
        "UPDATE posting SET leg = 'account', account_id = '{savings}', category_id = NULL, \
         status = 'cleared' WHERE id = 't c'"
    ));
    let first = env.put("bank", "checking", "2026-11-10", "TRASPASO", -70_000);
    let other = env.put("more", "savings", "2026-11-12", "TRASPASO", 70_000);
    env.set(
        &first,
        "decision = 'merge', decided_by = 'user', matched_entry_id = 't'",
    );
    let proposed = |status: &str, date: &str| {
        env.set_status("bank", status);
        env.set(&other, &format!("txn_date = '{date}'"));
        env.matches()[&other].proposal.clone()
    };
    assert_eq!(proposed("committed", "2026-11-12"), CHOOSE);
    assert_eq!(proposed("committed", "2026-11-11"), merge("t"));
    // An import undone says nothing.
    assert_eq!(proposed("reverted", "2026-11-12"), merge("t"));
    // One without its day, or with one that doesn't exist, can't show that it is near.
    for day in ["NULL", "'2026-02-30'"] {
        env.set(&first, &format!("txn_date = {day}"));
        assert_eq!(proposed("committed", "2026-11-11"), CHOOSE);
    }
}

/// X-532: the expense comes from the ledger, and nothing is written.
#[test]
fn x532_the_first_cuota_of_a_purchase_recorded_by_hand_shows_that_expense() {
    let env = Env::new("x532");
    env.record("shoes", "card", "2026-11-05", "Zapatillas", -90_000);
    let row = env.put("file", "card", "2026-11-07", "TIENDA FICTICIA", -30_000);
    env.set(&row, "installment_no = 1, installment_total = 3");
    let rows = "SELECT CAST(count(*) AS TEXT) || ' ' || max(decision) FROM import_row";
    let before = env.text(rows);
    let m = &env.matches()[&row];
    let target = MatchTarget::WholePurchase {
        entry_id: "shoes".into(),
    };
    assert_eq!(m.candidates.len(), 1);
    assert_eq!(m.candidates[0].target, target);
    assert_eq!(m.proposal, CHOOSE);
    assert_eq!(env.text(rows), before);
}

/// F89: an omitted row is told from one that the user said is new.
#[test]
fn f89_a_line_imported_and_omitted_again_makes_no_other_line_wait() {
    let env = Env::new("f89");
    env.record("bus", "checking", "2026-11-11", "Traspaso", -70_000);
    let savings = &env.accounts["savings"];
    env.sql(&format!(
        "UPDATE posting SET leg = 'account', account_id = '{savings}', category_id = NULL, \
         status = 'cleared' WHERE id = 'bus c'"
    ));
    env.record("before", "checking", "2026-11-10", "Traspaso", -70_000);
    let old = env.put("bank", "checking", "2026-11-10", "TRASPASO", -70_000);
    let key = env.matches()[&old].line_key.clone();
    env.set(
        &old,
        &format!(
            "decision = 'merge', decided_by = 'user', matched_entry_id = 'before', \
             line_key = '{key}'"
        ),
    );
    env.set_status("bank", "committed");
    let again = env.put("next", "checking", "2026-11-10", "TRASPASO", -70_000);
    let own = env.put("next", "checking", "2026-11-11", "TRASPASO", -70_000);
    let proposed = |decision: &str| {
        env.set(
            &again,
            &format!("decision = '{decision}', decided_by = 'user'"),
        );
        env.matches()[&own].proposal.clone()
    };
    assert_eq!(proposed("skip"), merge("bus"));
    assert_eq!(proposed("create"), CHOOSE);
}

/// F75: only a workbook's row has a label, and its key changes with the part of the sheet.
#[test]
fn the_part_of_the_sheet_counts_only_in_a_workbook() {
    let env = Env::new("parts");
    let row = env.put("file", "checking", "2026-11-10", "BUS", -5_000);
    let key = |part: &str| {
        env.set(
            &row,
            &format!("source_category = 'Luz', sheet_part = {part}"),
        );
        env.matches()[&row].line_key.clone()
    };
    assert_eq!(key("'expense'"), key("NULL"));
    env.sql("UPDATE import_batch_local SET workbook_year = 2026, is_prepared = 1");
    assert_ne!(key("'expense'"), key("'income'"));
}

/// N-525: a savings label makes its rows transfers, so only what is recorded is offered.
#[test]
fn a_workbooks_savings_row_is_only_compared_with_what_is_recorded() {
    let env = Env::new("savings-label");
    let row = env.put("book", "checking", "2026-11-12", "AHORRO", -7_000);
    env.put("file", "savings", "2026-11-12", "AHORRO", 7_000);
    env.sql(
        "UPDATE import_batch_local SET workbook_year = 2026, is_prepared = 1 \
             WHERE batch_id = 'book'; \
         UPDATE import_row SET sheet_part = 'savings', source_category = 'Fondo' \
             WHERE batch_id = 'book'; \
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) \
             VALUES ('book','fondo','savings','Fondo','expense');",
    );
    assert_eq!(
        env.matches()[&row].candidates.len(),
        1,
        "not a savings label yet"
    );
    env.sql("UPDATE import_label SET kind = 'savings'");
    let m = &env.matches()[&row];
    assert_eq!((m.proposal.clone(), m.candidates.len()), (create(), 0));
    env.record("e", "checking", "2026-11-12", "Ahorro", -7_000);
    assert_eq!(env.matches()[&row].proposal, merge("e"));
}

/// DEC-524: a daily expense of the same amount needs no click.
#[test]
fn ac25_the_same_fare_on_consecutive_days_is_matched_day_by_day() {
    let env = Env::new("ac25-days");
    for day in 9..=11 {
        let date = format!("2026-11-{day:02}");
        env.record(&format!("bus {day}"), "checking", &date, "Bus", -800);
        env.put("file", "checking", &date, "BUS", -800);
    }
    let matches = env.matches();
    for (row, id) in [
        ("file:1", "bus 9"),
        ("file:2", "bus 10"),
        ("file:3", "bus 11"),
    ] {
        assert_eq!(matches[row].proposal, merge(id), "{row}");
        assert!(matches[row].candidates.len() > 1);
    }
}

#[test]
fn ac24_logs_errors_and_debug_output_have_no_text_or_amount() {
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
    let mut env = Env::new("ac24");
    env.record_month();
    env.stage(CHECKING);
    let first = env.matches().into_keys().next().unwrap();
    let buf = Buf::default();
    let writer = buf.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let (matches, error) = tracing::subscriber::with_default(subscriber, || {
        let matches = env.app.import_match().unwrap();
        env.set(&first, "txn_date = 'SECRETO'");
        assert_eq!(env.app.import_match().unwrap().len(), matches.len() - 1);
        env.sql(
            "INSERT INTO entry_kind (code, sort_order) VALUES ('strange', 99); \
             UPDATE journal_entry SET kind = 'strange' WHERE kind = 'regular'",
        );
        (matches, env.app.import_match().unwrap_err())
    });
    let logged = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let shown = format!("{matches:?} {error:?} {error} {logged}");
    assert!(shown.contains("Merge"));
    assert!(!shown.contains("SECRETO"));
    for r in env.rows(CHECKING).iter().filter(|r| r.date.is_some()) {
        assert!(!shown.contains(&r.text), "{}", r.row);
        let amount = r.amount_minor.unwrap().unsigned_abs().to_string();
        let digits = shown.split(|c: char| !c.is_ascii_alphanumeric());
        assert!(!digits.into_iter().any(|word| word == amount), "{}", r.row);
    }
}

#[test]
fn a_transaction_a_day_or_two_outside_the_files_dates_is_found() {
    let env = Env::new("around");
    env.put("file", "checking", "2026-11-10", "ALMACEN", -5_000);
    env.put("file", "checking", "2026-11-11", "FARMACIA", -6_000);
    env.record("before", "checking", "2026-11-08", "Almacen", -5_000);
    env.record("after", "checking", "2026-11-13", "Farmacia", -6_000);
    let matches = env.matches();
    assert_eq!(matches["file:1"].proposal, merge("before"));
    assert_eq!(matches["file:2"].proposal, merge("after"));
}

#[test]
fn a_rows_own_account_counts_before_its_files_and_only_what_was_imported_is_used() {
    let env = Env::new("own-account");
    env.record("e", "checking", "2026-11-10", "Almacen", -5_000);
    let row = env.put("first", "savings", "2026-11-10", "ALMACEN", -5_000);
    assert_eq!(env.matches()[&row].proposal, create());
    let checking = &env.accounts["checking"];
    env.set(&row, &format!("account_id = '{checking}'"));
    assert_eq!(env.matches()[&row].proposal, merge("e"));
    env.set(
        &row,
        "decision = 'merge', decided_by = 'auto', matched_entry_id = 'e'",
    );
    env.set_status("first", "committed");
    let next = env.put("next", "checking", "2026-11-10", "ALMACEN SUR", -5_000);
    let m = &env.matches()[&next];
    assert_eq!(m.candidates[0].taken, Some(TakenBy::EarlierImport));
    assert_eq!(m.proposal, CHOOSE);
    // Undone, or omitted, it uses nothing.
    env.set_status("first", "reverted");
    assert_eq!(env.matches()[&next].proposal, merge("e"));
    env.set_status("first", "committed");
    env.set(&row, "decision = 'skip'");
    assert_eq!(env.matches()[&next].proposal, merge("e"));
}

/// F2: a workbook's transaction is free for a bank's line, but not once its own line is there.
#[test]
fn a_line_repeated_after_a_workbook_is_not_merged_into_the_first_one() {
    let env = Env::new("repeated");
    env.record("e", "checking", "2026-11-10", "Bus", -5_000);
    let row = env.put("book", "checking", "2026-11-10", "BUS", -5_000);
    let as_workbook = |label: &str| {
        env.sql(&format!(
            "UPDATE import_batch_local SET workbook_year = 2026, is_prepared = 1; \
             UPDATE import_row SET sheet_part = 'expense', source_category = '{label}';"
        ));
    };
    as_workbook("Transporte");
    let key = env.matches()[&row].line_key.clone();
    env.set(
        &row,
        &format!(
            "line_key = '{key}', decision = 'create', decided_by = 'user', \
                  matched_entry_id = 'e'"
        ),
    );
    env.set_status("book", "committed");
    let first = env.put("next", "checking", "2026-11-10", "BUS", -5_000);
    let second = env.put("next", "checking", "2026-11-10", "BUS", -5_000);
    // The same day, amount and text under another label is another line (N-527).
    as_workbook("Colegio");
    assert_eq!(env.matches()[&first].seen_before, None);
    as_workbook("Transporte");
    let matches = env.matches();
    assert_eq!(matches[&first].proposal, Some(Proposal::Skip));
    assert_eq!(matches[&second].proposal, CHOOSE);
    let taken = Some(TakenBy::EarlierImport);
    assert_eq!(matches[&second].candidates[0].taken, taken);
    // Brought back, the first one still leaves it used: the workbook's row stands for it.
    env.set(&first, "decision = 'create', decided_by = 'user'");
    let m = &env.matches()[&second];
    assert_eq!(
        (m.proposal.clone(), &m.candidates[0].taken),
        (CHOOSE, &taken)
    );
    // Another kind of file isn't concerned: it is free for a bank's line (DEC-526).
    let bank = env.put("bank", "checking", "2026-11-10", "BUS", -5_000);
    assert_eq!(env.matches()[&bank].proposal, merge("e"));
}

/// DEC-526: the other way round, on the account the workbook's row says, or on any if it doesn't.
#[test]
fn f35_a_workbook_row_joins_what_a_statement_wrote_once() {
    let env = Env::new("both-kinds");
    env.record("e", "checking", "2026-11-10", "Bus", -5_000);
    let bank = env.put("bank", "checking", "2026-11-10", "BUS", -5_000);
    let used = "decision = 'merge', decided_by = 'auto', matched_entry_id = 'e'";
    env.set(&bank, used);
    env.set_status("bank", "committed");
    let in_book = |batch: &str, label: &str| {
        let row = env.put(batch, "savings", "2026-11-10", label, -5_000);
        let account = &env.accounts["checking"];
        env.sql(&format!(
            "UPDATE import_batch_local SET workbook_year = 2026, is_prepared = 1 \
                 WHERE batch_id = '{batch}'; \
             UPDATE import_row SET sheet_part = 'expense', source_category = '{label}', \
                 account_id = '{account}' WHERE id = '{row}';"
        ));
        row
    };
    let first = in_book("book", "Bus");
    assert_eq!(env.matches()[&first].proposal, merge("e"));
    env.set(&first, used);
    env.set_status("book", "committed");
    let next = in_book("again", "Metro");
    for account in [format!("'{}'", env.accounts["checking"]), "NULL".into()] {
        env.set(&first, &format!("account_id = {account}"));
        let m = &env.matches()[&next];
        assert_eq!(m.candidates[0].taken, Some(TakenBy::EarlierImport));
        assert_eq!(m.proposal, CHOOSE);
    }
}

/// The review stores what this proposed; asking again must not take it for the user's choice.
#[test]
fn a_decision_the_app_stored_is_proposed_again() {
    let env = Env::new("auto");
    env.record("e", "checking", "2026-11-10", "Bus", -5_000);
    let best = env.put("file", "checking", "2026-11-10", "BUS", -5_000);
    let other = env.put("file", "checking", "2026-11-11", "BUS", -5_000);
    let before = env.matches();
    assert_eq!(before[&best].proposal, merge("e"));
    env.set(
        &best,
        "decision = 'merge', decided_by = 'auto', matched_entry_id = 'e'",
    );
    env.set(&other, "decision = 'create', decided_by = 'auto'");
    let after = env.matches();
    for row in [&best, &other] {
        assert_eq!(after[row].proposal, before[row].proposal);
        assert_eq!(after[row].candidates, before[row].candidates);
    }
}

#[test]
fn a_cuota_or_opening_balance_line_is_skipped_while_its_result_exists() {
    let mut env = Env::new("kept");
    let sofa = env.purchase("card", "Sofa", 3, (5_000, "CLP"));
    let cuota = env.cuota_id(&sofa, 1);
    let line = |env: &Env, batch: &str, text: &str, of: u8| {
        let row = env.put(batch, "card", "2026-11-05", text, -5_000);
        env.set(
            &row,
            &format!("installment_no = 1, installment_total = {of}"),
        );
        row
    };
    let known_row = line(&env, "first", "SOFA", 3);
    let opening_row = line(&env, "first", "TELE", 6);
    let matches = env.matches();
    assert_eq!(matches[&known_row].proposal, known(cuota.clone()));
    for (row, decision) in [
        (
            &known_row,
            format!("'installment_known', installment_id = '{cuota}'"),
        ),
        (&opening_row, "'in_opening_balance'".into()),
    ] {
        let key = &matches[row].line_key;
        env.set(
            row,
            &format!("line_key = '{key}', decided_by = 'user', decision = {decision}"),
        );
    }
    env.set_status("first", "committed");
    let again = [
        line(&env, "again", "SOFA", 3),
        line(&env, "again", "TELE", 6),
    ];
    let matches = env.matches();
    for row in &again {
        assert_eq!(matches[row].proposal, Some(Proposal::Skip));
    }
    // Without its purchase, the cuota is unknown again.
    env.sql(&format!(
        "UPDATE journal_entry SET deleted = 1 WHERE id = '{sofa}'; \
         UPDATE installment_plan SET deleted = 1; UPDATE installment SET deleted = 1;"
    ));
    assert_eq!(
        env.matches()[&again[0]].proposal,
        Some(Proposal::InstallmentPurchase)
    );
}

/// F3: the line that created a purchase stands for its first cuota, picked up midway or not.
#[test]
fn another_shops_cuota_is_not_taken_for_one_an_import_created() {
    let mut env = Env::new("created");
    let shoes = env.purchase("card", "Zapatos", 3, (5_000, "CLP"));
    let fridge = env.purchase("card", "Refrigerador", 3, (8_000, "CLP"));
    let line = |env: &Env, batch: &str, text: &str, minor, no: u8, of: u8| {
        let row = env.put(batch, "card", "2026-11-05", text, minor);
        env.set(
            &row,
            &format!("installment_no = {no}, installment_total = {of}"),
        );
        row
    };
    let created = [
        (
            line(&env, "first", "ZAPATOS", -5_000, 1, 3),
            "purchase",
            &shoes,
        ),
        (
            line(&env, "first", "REFRIGERADOR", -8_000, 4, 6),
            "rest",
            &fridge,
        ),
    ];
    for (row, kind, entry) in &created {
        env.set(
            row,
            &format!(
                "decision = 'installment_{kind}', decided_by = 'user', \
                      matched_entry_id = '{entry}'"
            ),
        );
    }
    env.set_status("first", "committed");
    let other = line(&env, "next", "COMERCIO", -5_000, 1, 3);
    let midway = line(&env, "next", "REFRIGERADOR SUR", -8_000, 4, 6);
    let second = line(&env, "next", "ZAPATOS", -5_000, 2, 3);
    let matches = env.matches();
    for row in [&other, &midway] {
        assert_eq!(matches[row].proposal, CHOOSE);
        let taken = &matches[row].candidates[0].taken;
        assert_eq!(*taken, Some(TakenBy::EarlierImport));
    }
    assert_eq!(matches[&second].proposal, known(env.cuota_id(&shoes, 2)));
    // An import undone, or a line omitted, holds no cuota.
    let first = known(env.cuota_id(&shoes, 1));
    env.set_status("first", "reverted");
    assert_eq!(env.matches()[&other].proposal, first);
    env.set_status("first", "committed");
    let cuota = env.cuota_id(&shoes, 1);
    env.set(
        &created[0].0,
        &format!("decision = 'skip', installment_id = '{cuota}'"),
    );
    assert_eq!(env.matches()[&other].proposal, first);
}

/// Without a shared word, only the due month tells: it comes from the card's days, and a section
/// in another currency goes by those of its card.
#[test]
fn a_purchase_picked_up_midway_is_found_by_the_cards_days() {
    let mut env = Env::new("card-days");
    let input = json!({ "name": "section", "kind": "credit_card", "currency": "USD" });
    let section = env.ok("account_create", input);
    let card = env.accounts["card"].clone();
    env.sql(&format!(
        "UPDATE account SET statement_day = 10, due_day = 25, linked_account_id = '{section}' \
         WHERE id = '{card}'"
    ));
    env.accounts.insert("section", section);
    for (account, currency) in [("card", "CLP"), ("section", "USD")] {
        let entry = env.purchase(account, &format!("Compra {account}"), 3, (5_000, currency));
        // The bank dates every cuota on the day of the purchase: the fourth is due in November.
        let row = env.put(account, account, "2026-08-05", "COMERCIO", -5_000);
        let set =
            format!("installment_no = 4, installment_total = 6, currency_code = '{currency}'");
        env.set(&row, &set);
        let first = known(env.cuota_id(&entry, 1));
        assert_eq!(env.matches()[&row].proposal, first, "{account}");
    }
}

#[test]
fn a_saved_expense_is_offered_to_convert_or_says_why_it_cannot_be() {
    let mut env = Env::new("convert");
    env.record_month();
    let rule = env.entries["rent"].clone();
    let member = env.text("SELECT id FROM member LIMIT 1");
    let checking = env.accounts["checking"].clone();
    for (i, id) in ["plain", "shared", "reconciled", "recurring"]
        .iter()
        .enumerate()
    {
        let minor = 700_001 + i64::try_from(i).unwrap();
        env.record(id, "checking", "2026-11-12", "Traspaso", -minor);
        env.put("file", "savings", "2026-11-12", "TRASPASO", minor);
    }
    env.sql(&format!(
        "INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,hlc_device) \
             VALUES ('s','shared','{member}',1,'CLP',1,'a'); \
         INSERT INTO reconciliation (id,account_id,statement_date,statement_balance_minor,status,\
             hlc,hlc_device) VALUES ('r','{checking}','2026-11-30',0,'open',1,'a'); \
         UPDATE posting SET status = 'reconciled', reconciliation_id = 'r' \
             WHERE id = 'reconciled a'; \
         UPDATE journal_entry SET recurring_rule_id = '{rule}' WHERE id = 'recurring';"
    ));
    let matches = env.matches();
    let plain = MatchTarget::Convertible {
        entry_id: "plain".into(),
    };
    assert_eq!(matches["file:1"].candidates[0].target, plain);
    for (row, id, reason) in [
        ("file:2", "shared", NotConvertible::Shared),
        ("file:3", "reconciled", NotConvertible::Reconciled),
        ("file:4", "recurring", NotConvertible::PaysRecurring),
    ] {
        let entry_id = id.into();
        let target = MatchTarget::NotConvertible { entry_id, reason };
        assert_eq!(matches[row].candidates[0].target, target);
        assert_eq!(matches[row].proposal, CHOOSE, "{row}");
    }
    // A refund, and a purchase in cuotas.
    let phone = env.purchase("card", "Telefono", 3, (300_000, "CLP"));
    env.record("refund", "checking", "2026-11-12", "Devolucion", 800_001);
    env.sql(&format!(
        "UPDATE posting SET category_id = '{}' WHERE id = 'refund c'",
        seed_id("expense.food")
    ));
    let back = env.put("file", "savings", "2026-11-12", "DEVOLUCION", -800_001);
    let paid = env.put("file", "savings", "2026-11-05", "TELEFONO", 900_000);
    let matches = env.matches();
    for (row, entry_id, reason) in [
        (&back, "refund".into(), NotConvertible::Refund),
        (&paid, phone, NotConvertible::InstallmentPurchase),
    ] {
        let target = MatchTarget::NotConvertible { entry_id, reason };
        assert_eq!(matches[row].candidates[0].target, target);
    }
    // What a friend owes is not an account of the household's: no transfer, and no side of one.
    env.sql(&format!(
        "INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,\
             system_role,hlc,hlc_device) SELECT 'owed','Por cobrar',kind,currency_code,scope,\
             owner_member_id,visibility,'receivable',1,'a' FROM account WHERE id = '{checking}'; \
         UPDATE posting SET leg = 'account', account_id = 'owed', category_id = NULL, \
             status = 'cleared' WHERE id = 'plain c';"
    ));
    let row = env.put("own", "checking", "2026-11-12", "TRASPASO", -700_001);
    let m = &env.matches()[&row];
    let entry_id = "plain".into();
    assert_eq!(m.candidates[0].target, MatchTarget::Duplicate { entry_id });
}

#[test]
fn what_the_user_chose_for_a_row_is_read_back() {
    let env = Env::new("choices");
    let savings = env.accounts["savings"].clone();
    env.record("bus", "checking", "2026-11-12", "Bus", -800);
    env.record("gift", "checking", "2026-11-12", "Regalo", -900);
    for (account, text, minor, decision) in [
        ("checking", "BUS", -800, "'merge', matched_entry_id = 'bus'"),
        (
            "savings",
            "REGALO",
            900,
            "'convert', matched_entry_id = 'gift'",
        ),
    ] {
        let chosen = env.put(account, account, "2026-11-12", text, minor);
        let other = env.put(account, account, "2026-11-12", text, minor);
        env.set(
            &chosen,
            &format!("decided_by = 'user', decision = {decision}"),
        );
        let matches = env.matches();
        assert_eq!(matches[&chosen].proposal, None);
        let taken = Some(TakenBy::Row(chosen));
        assert_eq!(matches[&other].candidates[0].taken, taken);
        assert_eq!(matches[&other].proposal, CHOOSE);
    }
    let out = env.put("checking", "checking", "2026-11-20", "TRASPASO", -1_000);
    let into = env.put("savings", "savings", "2026-11-20", "TRASPASO", 1_000);
    env.set(
        &out,
        &format!(
            "decided_by = 'user', decision = 'transfer', paired_row_id = '{into}', \
                  transfer_account_id = '{savings}'"
        ),
    );
    let transfer = Proposal::Transfer {
        account_id: env.accounts["checking"].clone(),
        row_id: out,
    };
    assert_eq!(env.matches()[&into].proposal, Some(transfer));
}

#[test]
fn an_income_pays_an_income_and_a_transfer_item_is_not_proposed() {
    let mut env = Env::new("items");
    let (checking, savings) = (
        env.accounts["checking"].clone(),
        env.accounts["savings"].clone(),
    );
    let day = json!({ "freq": "monthly", "interval": 1, "monthDay": 10 });
    let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
    let salary = env.ok(
        "recurring_upsert",
        json!({ "name": "Sueldo", "kind": "income", "recurrence": day, "windowDays": 5,
            "template": { "type": "income", "accountId": checking,
                "categoryId": seed_id("income.salary") }, "startDate": "2026-11-10",
            "amount": { "mode": "range", "min": clp("900000"), "max": clp("990000") } }),
    );
    env.ok(
        "recurring_upsert",
        json!({ "name": "Ahorro", "kind": "transfer", "recurrence": day,
            "template": { "type": "transfer", "fromAccountId": checking, "toAccountId": savings },
            "startDate": "2026-11-10",
            "amount": { "mode": "exact", "amount": clp("50000") } }),
    );
    // Five days to pay, and two more.
    let paid = env.put("file", "checking", "2026-11-17", "SUELDO", 950_000);
    let moved = env.put("file", "checking", "2026-11-10", "AHORRO", -50_000);
    let back = env.put("file", "checking", "2026-11-10", "AHORRO", 50_000);
    let matches = env.matches();
    let pays = Some(Proposal::Create {
        recurring_rule_id: Some(salary),
    });
    assert_eq!(matches[&paid].proposal, pays);
    for row in [&moved, &back] {
        assert_eq!(matches[row].proposal, create());
        assert_eq!(matches[row].candidates, []);
    }
}

/// DEC-525: rent recorded in Recurrentes on the 3rd and charged on the 10th, with the statement
/// starting after it was recorded.
#[test]
fn ac27_a_recorded_payment_of_an_item_is_found_until_its_window_ends() {
    let mut env = Env::new("ac27");
    let rent = env.ok(
        "recurring_upsert",
        json!({ "name": "Arriendo", "kind": "bill", "windowDays": 3,
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "template": { "type": "expense", "accountId": env.accounts["checking"],
                "categoryId": seed_id("expense.fixed.housing") },
            "startDate": "2026-12-05",
            "amount": { "mode": "exact", "amount": { "amount": "400000", "currency": "CLP" } } }),
    );
    env.record("paid", "checking", "2026-11-03", "Arriendo", -400_000);
    env.record("other", "checking", "2026-11-03", "Mueble", -90_000);
    // An old payment with a date that can't be read doesn't stop the rest.
    env.record("broken", "checking", "2019-02-30", "Arriendo", -400_000);
    env.record("worse", "checking", "2019-13-05", "Arriendo", -400_000);
    env.sql(&format!(
        "UPDATE journal_entry SET recurring_rule_id = '{rent}' \
         WHERE id IN ('paid', 'broken', 'worse')"
    ));
    let last = env.put("file", "checking", "2026-11-10", "CARGO 1", -400_000);
    let other = env.put("file", "checking", "2026-11-10", "MUEBLE", -90_000);
    let matches = env.matches();
    let target = MatchTarget::Duplicate {
        entry_id: "paid".into(),
    };
    assert_eq!(matches[&last].candidates[0].target, target);
    assert_eq!(matches[&last].proposal, CHOOSE);
    assert_eq!(matches[&other].proposal, create());
    // A day later it is another movement.
    env.set(&last, "txn_date = '2026-11-11'");
    assert_eq!(env.matches()[&last].candidates, []);
    // Recorded around the lines as well: it is one candidate.
    env.set(&last, "txn_date = '2026-11-05'");
    env.set(&other, "txn_date = '2026-11-05'");
    assert_eq!(env.matches()[&last].candidates.len(), 1);
    env.set(&other, "txn_date = '2026-11-10'");
    env.set(&last, "txn_date = '2026-11-10'");
    // The stored date counts before the guess: it paid October's, whose window ended (DEC-525).
    let stored = |date: &str| {
        env.sql(&format!(
            "UPDATE journal_entry SET recurring_date = '{date}' WHERE id = 'paid'"
        ));
        env.matches()[&last].candidates.len()
    };
    assert_eq!((stored("2026-10-05"), stored("2026-11-05")), (0, 1));
    // One that can't be read stands for the last day it may be: that window is long over.
    assert_eq!(stored("2026-02-30"), 0);
    // Without the item, the transaction is like any other.
    env.sql(&format!(
        "UPDATE recurring_rule SET deleted = 1 WHERE id = '{rent}'"
    ));
    assert_eq!(env.matches()[&last].proposal, create());
}

/// DEC-525: one cuota of one.
#[test]
fn ac26_a_card_line_marked_01_01_is_an_ordinary_purchase() {
    let env = Env::new("ac26-one");
    env.record("saved", "card", "2026-11-12", "Farmacia", -9_000);
    let one = "installment_no = 1, installment_total = 1";
    let joins = env.put("file", "card", "2026-11-12", "FARMACIA", -9_000);
    let new = env.put("file", "card", "2026-11-12", "LIBRERIA", -7_000);
    env.set(&joins, one);
    env.set(&new, one);
    let matches = env.matches();
    assert_eq!(matches[&joins].proposal, merge("saved"));
    assert_eq!(matches[&new].proposal, create());
}

#[test]
fn a_card_credit_has_a_category_only_if_it_is_more_than_a_guess() {
    let env = Env::new("category");
    let row = env.put("file", "card", "2026-11-12", "ABONO", 9_000);
    let food = seed_id("expense.food");
    let asks = Some(Proposal::Pending(Pending::AccountMissing));
    for (set, expected) in [
        ("source_category = NULL".to_owned(), asks.clone()),
        ("source_category = ' '".to_owned(), asks.clone()),
        ("source_category = 'Abonos'".to_owned(), create()),
        (
            format!(
                "source_category = NULL, category_id = '{food}', category_source = 'suggested'"
            ),
            asks,
        ),
        ("category_source = 'rule'".to_owned(), create()),
    ] {
        env.set(&row, &set);
        assert_eq!(env.matches()[&row].proposal, expected, "{set}");
    }
}

#[test]
fn a_row_that_cannot_be_read_or_has_no_live_account_is_left_out_alone() {
    let env = Env::new("left-out");
    let bad = env.put("file", "checking", "2026-02-30", "UNO", -1_000);
    let good = env.put("file", "checking", "2026-11-12", "DOS", -2_000);
    env.put("closed", "savings", "2026-11-12", "TRES", -3_000);
    env.put("dropped", "checking", "2026-11-12", "CUATRO", -4_000);
    env.sql(&format!(
        "UPDATE account SET deleted = 1 WHERE id = '{}'; \
         UPDATE import_batch SET deleted = 1 WHERE id = 'dropped'",
        env.accounts["savings"]
    ));
    let matches = env.matches();
    assert!(!matches.contains_key(&bad));
    assert_eq!(matches.into_keys().collect::<Vec<_>>(), [good]);
}

/// DEC-505: the whole preparation has 10 s for 20,000 rows and 1 s for 500, with 20,000
/// transactions recorded. Run with `--release`; it prints this part's time and checks no limit.
/// There are also 2,000 purchases in 6 cuotas, 50 recurring items and 20,000 lines of earlier
/// imports. One line in ten is a cuota, and one in five was already imported. The second time,
/// every purchase has the same cuota and no line is one of them: the dearest case.
#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_matching_against_20_000_transactions() {
    for (rows, is_dearest) in [(500, false), (20_000, false), (500, true), (20_000, true)] {
        let mut env = Env::new(&format!("time-{rows}-{is_dearest}"));
        let (checking, card) = (
            env.accounts["checking"].clone(),
            env.accounts["card"].clone(),
        );
        let food = seed_id("expense.food");
        for i in 1..=50 {
            env.ok(
                "recurring_upsert",
                json!({ "name": format!("Cuenta{i}"), "kind": "bill",
                    "template": { "type": "expense", "accountId": checking, "categoryId": food },
                    "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 1 + i % 28 },
                    "startDate": "2026-11-01" }),
            );
        }
        // The cuota of purchase n.i, and what a line says of its own.
        let (cuota, year, line_cuota, number, total) = if is_dearest {
            ("3000", "2020", "3000", 4, 8)
        } else {
            (
                "(3000 + n.i * 13)",
                "2026",
                "(3000 + (row_no / 10 % 2000) * 13)",
                2,
                6,
            )
        };
        // A year of 20,000 transactions with about 1,000 different amounts.
        env.sql(&format!(
            "BEGIN; \
             CREATE TEMP TABLE n AS WITH RECURSIVE c(i) AS \
                 (SELECT 0 UNION ALL SELECT i + 1 FROM c WHERE i < 19999) SELECT i FROM c; \
             INSERT INTO journal_entry (id,entry_date,kind,description,hlc,hlc_device) \
                 SELECT 'e' || i, date('2026-01-01', '+' || (i % 365) || ' days'), 'regular', \
                 'COMERCIO FICTICIO ' || (i % 300) || ' SANTIAGO', 1, 'a' FROM n; \
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,\
                 hlc,hlc_device) SELECT 'a' || i, 'e' || i, 'account', '{checking}', \
                 -1000 - (i * 7919) % 1000, 'CLP', 'cleared', 1, 'a' FROM n; \
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,\
                 hlc_device) SELECT 'c' || i, 'e' || i, 'category', '{food}', \
                 1000 + (i * 7919) % 1000, 'CLP', 1, 'a' FROM n; \
             INSERT INTO installment_plan (id,account_id,purchase_date,total_minor,currency_code,\
                 installments,first_due_month,hlc,hlc_device) SELECT 'p' || i, '{card}', \
                 '2026-01-01', 6 * {cuota}, 'CLP', 6, '{year}-01', 1, 'a' FROM n WHERE i < 2000; \
             INSERT INTO installment (id,plan_id,number,due_month,amount_minor,hlc,hlc_device) \
                 SELECT 'q' || n.i || '-' || k.i, 'p' || n.i, k.i, '{year}-0' || k.i, {cuota}, \
                 1, 'a' FROM n JOIN n k ON k.i BETWEEN 1 AND 6 WHERE n.i < 2000; \
             INSERT INTO journal_entry (id,entry_date,kind,description,installment_plan_id,hlc,\
                 hlc_device) SELECT 'pe' || i, '2026-01-01', 'installment_purchase', \
                 'TIENDA INVENTADA ' || i, 'p' || i, 1, 'a' FROM n WHERE i < 2000; \
             INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,\
                 created_at,hlc,hlc_device) VALUES ('b','{checking}','x','x','mapping','staged',\
                 '2026-12-01',0,''), ('old','{checking}','y','y','mapping','committed',\
                 '2026-12-01',0,''); \
             INSERT INTO import_batch_local (batch_id) VALUES ('b'), ('old'); \
             INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,\
                 currency_code) SELECT 'r' || i, 'b', i, \
                 date('2026-01-01', '+' || ((i + 1) % 365) || ' days'), \
                 'COMPRA COMERCIO FICTICIO ' || (i % 300), -1000 - (i * 7919) % 1000, 'CLP' \
                 FROM n WHERE i < {rows}; \
             UPDATE import_row SET account_id = '{card}', description = 'COMPRA EN CUOTAS', \
                 amount_minor = -{line_cuota}, installment_no = {number}, \
                 installment_total = {total} WHERE batch_id = 'b' AND row_no % 10 = 0; \
             INSERT INTO import_row (id,batch_id,row_no,line_key,decision,decided_by,\
                 matched_entry_id) SELECT 'o' || i, 'old', i, 'key ' || i, 'create', 'user', \
                 'e' || i FROM n; \
             COMMIT;"
        ));
        // Ten years of payments of the recurring items.
        env.sql(&format!(
            "BEGIN; \
             INSERT INTO journal_entry (id,entry_date,kind,description,recurring_rule_id,hlc,\
                 hlc_device) SELECT 'm' || r.id || k.i, \
                 date('2017-01-01', '+' || k.i || ' months', '+' || (k.i % 28) || ' days'), \
                 'regular', r.name, r.id, 1, 'a' FROM recurring_rule r JOIN n k ON k.i < 120; \
             INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,\
                 hlc,hlc_device) SELECT 'a' || id, id, 'account', '{checking}', \
                 -1000 - rowid % 1000, 'CLP', 'cleared', 1, 'a' FROM journal_entry \
                 WHERE recurring_rule_id IS NOT NULL; \
             INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,\
                 hlc_device) SELECT 'c' || entry_id, entry_id, 'category', '{food}', \
                 -amount_minor, 'CLP', 1, 'a' FROM posting \
                 WHERE id LIKE 'am%' AND account_id IS NOT NULL; \
             COMMIT;"
        ));
        // One line in twenty is a deposit whose other side is the line two after it, one is like
        // an item (the first line of each item is on its date), and one in four is a workbook's.
        let savings = &env.accounts["savings"];
        env.sql(&format!(
            "BEGIN; \
             UPDATE import_row SET account_id = '{savings}', description = 'TRASPASO', \
                 amount_minor = 700000 + row_no WHERE batch_id = 'b' AND row_no % 20 = 5; \
             UPDATE import_row SET description = 'TRASPASO', amount_minor = -700000 - row_no + 2, \
                 txn_date = date(txn_date, '-1 day') WHERE batch_id = 'b' AND row_no % 20 = 7; \
             UPDATE import_row SET description = 'CUENTA' || (1 + row_no / 20 % 50), \
                 txn_date = date('2026-11-01', '+' || ((1 + row_no / 20 % 50) % 28 \
                     + (row_no >= 1000)) || ' days'), \
                 amount_minor = -500000 - row_no WHERE batch_id = 'b' AND row_no % 20 = 9; \
             INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,\
                 created_at,hlc,hlc_device) VALUES ('w','{checking}','w','w','mapping','staged',\
                 '2026-12-01',0,''); \
             INSERT INTO import_batch_local (batch_id,workbook_year,is_prepared) \
                 VALUES ('w',2026,1); \
             INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) \
                 SELECT 'w', 'etiqueta ' || i, 'expense', 'Etiqueta ' || i, 'expense' \
                 FROM n WHERE i < 40; \
             UPDATE import_row SET batch_id = 'w', sheet_part = 'expense', \
                 source_category = 'Etiqueta ' || (row_no % 40) \
                 WHERE batch_id = 'b' AND row_no % 4 = 3; \
             COMMIT;"
        ));
        // And a line as old as the first of them.
        if is_dearest {
            env.set("r3", "txn_date = '2017-01-05'");
        }
        // Half of the ledger came from earlier imports, one line in five of them in this file.
        env.sql(
            "UPDATE import_row SET matched_entry_id = NULL, decision = 'skip' \
                 WHERE batch_id = 'old' AND row_no % 2 = 0; BEGIN",
        );
        for m in env.matches().values() {
            let no: usize = m.row_id[1..].parse().unwrap();
            if no % 5 == 1 {
                let key = &m.line_key;
                env.sql(&format!(
                    "UPDATE import_row SET line_key = '{key}', decision = 'create', \
                     matched_entry_id = 'e{no}' WHERE id = 'o{no}'"
                ));
            }
        }
        env.sql("COMMIT");
        let mut times: Vec<_> = (0..5)
            .map(|_| {
                let started = Instant::now();
                assert_eq!(env.app.import_match().unwrap().len(), rows);
                started.elapsed()
            })
            .collect();
        times.sort();
        let matches = env.matches();
        let count = |wanted: fn(&Proposal) -> bool| {
            let all = matches.values().filter_map(|m| m.proposal.as_ref());
            all.filter(|p| wanted(p)).count()
        };
        let transfers = count(|p| matches!(p, Proposal::Transfer { .. }));
        let paying = count(
            |p| matches!(p, Proposal::Create { recurring_rule_id } if recurring_rule_id.is_some()),
        );
        assert!(transfers > 0 && paying > 0, "a rule is not measured");
        println!(
            "{rows} rows, dearest {is_dearest}: median {:?}, worst {:?}; {} skipped, {} cuotas, \
             {} merged, {} transfers, {} waiting, {} with an item",
            times[2],
            times[4],
            count(|p| *p == Proposal::Skip),
            count(|p| matches!(p, Proposal::InstallmentKnown { .. })),
            count(|p| matches!(p, Proposal::Merge { .. })),
            transfers,
            count(|p| matches!(p, Proposal::Pending(_))),
            paying,
        );
    }
}
