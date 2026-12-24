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
use mr_krabs_core::import_match::{ImportMatch, MatchTarget, Pending, Proposal, TakenBy};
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
    /// joined, and no text. `entry_of` gives each written row its transaction.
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
            "UPDATE import_row SET txn_date=NULL, description=NULL, amount_minor=NULL, \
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
                let second = env.text(&format!(
                    "SELECT i.id FROM installment i JOIN journal_entry e \
                     ON e.installment_plan_id = i.plan_id WHERE i.number = 2 AND e.id = '{}'",
                    env.entries[recorded]
                ));
                Some(Proposal::InstallmentKnown {
                    installment_id: second,
                })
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
    assert_eq!(
        m.proposal,
        Some(Proposal::Skip),
        "the same line, by its key"
    );
    env.sql(&format!(
        "UPDATE import_row SET description = description || ' SUCURSAL' WHERE id = '{row}'"
    ));
    let m = &env.matches()[&row];
    assert_eq!(m.proposal, merge(&format!("entry of book:{}", book[1].row)));
    assert_eq!(m.candidates[0].taken, None);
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
    let buf = Buf::default();
    let writer = buf.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let (matches, error) = tracing::subscriber::with_default(subscriber, || {
        let matches = env.app.import_match().unwrap();
        env.sql("UPDATE import_row SET txn_date = 'SECRETO' WHERE txn_date IS NOT NULL");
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

/// DEC-505: the whole preparation has 10 s for 20,000 rows and 1 s for 500, with 20,000
/// transactions recorded. Run with `--release`; it prints this part's time and checks no limit.
#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn time_of_matching_against_20_000_transactions() {
    for rows in [500, 20_000] {
        let env = Env::new(&format!("time-{rows}"));
        let checking = &env.accounts["checking"];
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
                 hlc_device) SELECT 'c' || i, 'e' || i, 'category', '{}', \
                 1000 + (i * 7919) % 1000, 'CLP', 1, 'a' FROM n; \
             INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,\
                 created_at,hlc,hlc_device) VALUES ('b','{checking}','x','x','mapping','staged',\
                 '2026-12-01',0,''); \
             INSERT INTO import_batch_local (batch_id) VALUES ('b'); \
             INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,\
                 currency_code) SELECT 'r' || i, 'b', i, \
                 date('2026-01-01', '+' || ((i + 1) % 365) || ' days'), \
                 'COMPRA COMERCIO FICTICIO ' || (i % 300), -1000 - (i * 7919) % 1000, 'CLP' \
                 FROM n WHERE i < {rows}; \
             COMMIT;",
            seed_id("expense.food"),
        ));
        let mut times: Vec<_> = (0..5)
            .map(|_| {
                let started = Instant::now();
                assert_eq!(env.app.import_match().unwrap().len(), rows);
                started.elapsed()
            })
            .collect();
        times.sort();
        println!("{rows} rows: median {:?}, worst {:?}", times[2], times[4]);
    }
}
