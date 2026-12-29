//! Acceptance tests for M5's migration (REQ-500, C0), through `Store::migrate` on a synthetic
//! version-4 database file: every row survives, `payee_rule` becomes rules, replicated tables
//! carry the sync columns and local ones don't, and each constraint refuses what it is for.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mrk_store::{MIGRATIONS, Store};
use rusqlite::types::Value;

const V4: usize = 4;

/// The M5 tables that sync (DEC-504 Q11).
const REPLICATED: [&str; 6] = [
    "rule",
    "rule_condition",
    "rule_action",
    "import_profile",
    "import_category_mapping",
    "import_batch",
];
/// The M5 tables that never leave this Mac (DEC-504 Q11).
const LOCAL: [&str; 9] = [
    "import_batch_local",
    "import_row",
    "import_row_share",
    "import_row_candidate",
    "import_label",
    "import_month",
    "import_budget_row",
    "import_change",
    "ignored_suggestion",
];

struct Db(PathBuf);

impl Db {
    /// A database at schema version 4, built from the applied migrations, holding `rows`.
    fn v4(name: &str, rows: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-m5-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Self(dir);
        let s = db.open();
        let c = s.connection();
        c.pragma_update(None, "foreign_keys", false).unwrap();
        for (name, sql) in &MIGRATIONS[..V4] {
            c.execute_batch(&format!("BEGIN;\n{sql}\n;COMMIT;"))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        c.pragma_update(None, "user_version", V4 as i64).unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        c.execute_batch(rows).unwrap();
        db
    }

    fn open(&self) -> Store {
        Store::open(&self.0.join("mrkrabs.sqlite")).unwrap()
    }

    /// The database after the migrations of this build; there must be one past version 4.
    fn migrated(&self) -> Store {
        let mut s = self.open();
        let version = s.migrate().unwrap();
        assert!(version > V4 as u32, "no migration after version {V4}");
        s
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Synthetic rows for every table M5 touches and the ones they point at.
const ROWS: &str = "
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m','h','A',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','personal','m','private',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('sav','Ahorro','savings','CLP','household','shared_full',1,'a'),
               ('card','Tarjeta','credit_card','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device)
        VALUES ('food','expense','Comida','comida',1,'a'), ('fun','expense','Ocio','ocio',1,'a');
    INSERT INTO payee (id,name,hlc,hlc_device) VALUES ('py','Super',1,'a');
    INSERT INTO tag (id,name,hlc,hlc_device) VALUES ('tg','viaje',1,'a');
    INSERT INTO installment_plan (id,account_id,purchase_date,total_minor,currency_code,installments,first_due_month,hlc,hlc_device)
        VALUES ('ip','card','2026-11-01',60000,'CLP',3,'2026-12',1,'a');
    INSERT INTO installment (id,plan_id,number,due_month,amount_minor,hlc,hlc_device)
        VALUES ('in1','ip',1,'2026-12',20000,1,'a');
    INSERT INTO recurring_rule (id,name,kind,rrule,next_date,hlc,hlc_device)
        VALUES ('rr','Luz','bill','FREQ=MONTHLY','2026-12-05',1,'a');
    INSERT INTO import_profile (id,name,format,parser_kind,bank,doc_type,mapping_json,hlc,hlc_device) VALUES
        ('pr1','Banco X tarjeta','pdf','builtin','banco_x','card',NULL,7,'b'),
        ('pr2','Banco X','csv','mapping','banco_x',NULL,'{\"date\":0}',7,'b');
    INSERT INTO import_batch (id,account_id,profile_id,file_name,file_sha256,extractor,status,statement_period_start,statement_period_end,statement_closing_minor,created_at,hlc,hlc_device) VALUES
        ('ib1','chk','pr2','nov.csv','00','mapping','committed','2026-11-01','2026-11-30',125000,'2026-12-01',7,'b'),
        ('ib2','chk','pr2','dic.csv','01','mapping','staged',NULL,NULL,NULL,'2026-12-02',7,'b');
    INSERT INTO journal_entry (id,entry_date,description,import_batch_id,fingerprint,hlc,hlc_device)
        VALUES ('e1','2026-11-02','SUPER','ib1','f1',1,'a');
    INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device)
        VALUES ('p1','e1','account','chk',-5000,'CLP','cleared',1,'a');
    INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,hlc_device)
        VALUES ('p2','e1','category','food',5000,'CLP',1,'a');
    INSERT INTO budget_line (id,period,category_id,scope,amount_minor,currency_code,hlc,hlc_device)
        VALUES ('b1','2026-11','food','household',300000,'CLP',1,'a');
    INSERT INTO import_row (id,batch_id,row_no,raw_json,txn_date,description,amount_minor,currency_code,installment_no,installment_total,suggested_category_id,suggested_payee_id,confidence,duplicate_of_entry_id,decision,issues_json) VALUES
        ('r1','ib2',1,'[\"02/12\"]','2026-12-02','SUPER',-5000,'CLP',NULL,NULL,'food','py','0.9',NULL,'accept','[]'),
        ('r2','ib2',2,'[\"03/12\"]','2026-12-03','CINE',-8000,'CLP',2,3,'fun',NULL,NULL,'e1','merge','[]'),
        ('r3','ib2',3,'[\"x\"]',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'pending','[\"date\"]'),
        ('r4','ib2',4,'[\"04/12\"]','2026-12-04','PAGO',9000,'CLP',NULL,NULL,NULL,NULL,NULL,NULL,'skip','[]'),
        ('r5','ib2',5,'[\"05/12\"]','2026-12-05','ROTO',-1,'CLP',NULL,NULL,NULL,NULL,NULL,NULL,'merge','[]'),
        ('r6','ib1',1,'[\"a\"]','2026-11-02','SUPER',-5000,'CLP',NULL,NULL,'food',NULL,NULL,'e1','skip','[]'),
        ('r7','ib1',2,'[\"b\"]','2026-11-03','PAN',-900,'CLP',NULL,NULL,'food',NULL,NULL,NULL,'accept','[]');
    INSERT INTO change_log (change_id,hlc,device_id,entity,entity_id,op,fields_json,visibility,applied_at)
        VALUES ('c1',1,'a','journal_entry','e1','upsert','{}','private','2026-11-02');
";

/// All four match kinds, each target, with and without an account, and a deleted one.
const PAYEE_RULES: &str = "
    INSERT INTO payee_rule (id,priority,match_kind,pattern,account_id,set_payee_id,set_category_id,hlc,hlc_device,deleted) VALUES
        ('q1',10,'contains','SUPER',NULL,NULL,'food',5,'b',0),
        ('q2',20,'starts_with','CINE','chk','py',NULL,6,'b',0),
        ('q3',30,'regex','^UBER.*',NULL,'py','fun',7,'b',0),
        ('q4',40,'exact','PAN','sav',NULL,'food',8,'b',1);
";

fn columns(s: &Store, table: &str) -> Vec<String> {
    let mut stmt = s
        .connection()
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
        .unwrap();
    stmt.query_map([table], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn rows(s: &Store, sql: &str) -> Vec<Vec<Value>> {
    let mut stmt = s
        .connection()
        .prepare(sql)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    let n = stmt.column_count();
    stmt.query_map([], |r| (0..n).map(|i| r.get(i)).collect())
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// Rows of text columns joined with `|`, `-` for NULL.
fn lines(s: &Store, sql: &str) -> Vec<String> {
    rows(s, sql)
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|v| match v {
                    Value::Null => "-".to_owned(),
                    Value::Integer(i) => i.to_string(),
                    Value::Text(t) => t,
                    other => panic!("unexpected value {other:?}"),
                })
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect()
}

/// Every version-4 table, by the columns it had then.
fn contents(
    s: &Store,
    tables: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<Vec<Value>>> {
    tables
        .iter()
        .map(|(t, cols)| {
            let cols = cols.join(", ");
            (
                t.clone(),
                rows(s, &format!("SELECT {cols} FROM {t} ORDER BY 1, 2")),
            )
        })
        .collect()
}

#[test]
fn a_version_4_database_migrates_without_losing_a_row() {
    let db = Db::v4("rows", ROWS);
    let before = db.open();
    // import_row is rebuilt and payee_rule replaced: each has its own check. sync_conflict is made
    // again by a later migration; nothing had ever written it.
    let tables: BTreeMap<String, Vec<String>> = before
        .table_names()
        .unwrap()
        .into_iter()
        .filter(|t| !["import_row", "payee_rule", "sync_conflict"].contains(&t.as_str()))
        .map(|t| {
            let cols = columns(&before, &t);
            (t, cols)
        })
        .collect();
    let want = contents(&before, &tables);
    drop(before);

    let s = db.migrated();
    assert_eq!(contents(&s, &tables), want);
    assert_eq!(
        lines(
            &s,
            "SELECT id, batch_id, row_no, raw_json, txn_date, description, amount_minor, currency_code, \
                    installment_no, installment_total, category_id, suggested_payee_id, confidence, \
                    matched_entry_id, decision, pending_reason, issues_json FROM import_row ORDER BY id"
        ),
        [
            r#"r1|ib2|1|["02/12"]|2026-12-02|SUPER|-5000|CLP|-|-|food|py|0.9|-|create|-|[]"#,
            r#"r2|ib2|2|["03/12"]|2026-12-03|CINE|-8000|CLP|2|3|fun|-|-|e1|merge|-|[]"#,
            r#"r3|ib2|3|["x"]|-|-|-|-|-|-|-|-|-|-|pending|-|["date"]"#,
            r#"r4|ib2|4|["04/12"]|2026-12-04|PAGO|9000|CLP|-|-|-|-|-|-|skip|-|[]"#,
            // A merge that named no transaction is a choice still to make.
            r#"r5|ib2|5|["05/12"]|2026-12-05|ROTO|-1|CLP|-|-|-|-|-|-|pending|choose_match|[]"#,
            // An import already committed, and a skipped line that is a transaction already recorded.
            r#"r6|ib1|1|["a"]|2026-11-02|SUPER|-5000|CLP|-|-|food|-|-|e1|skip|-|[]"#,
            r#"r7|ib1|2|["b"]|2026-11-03|PAN|-900|CLP|-|-|food|-|-|-|create|-|[]"#,
        ]
    );
    assert_eq!(s.foreign_key_violations().unwrap(), 0);
    assert!(s.integrity_ok().unwrap());
}

#[test]
fn each_payee_rule_becomes_one_rule_with_the_same_id() {
    let db = Db::v4("rules", &format!("{ROWS}{PAYEE_RULES}"));
    let s = db.migrated();
    assert_eq!(
        lines(
            &s,
            "SELECT id, name, stage, priority, is_enabled, origin, scope, hlc, hlc_device, deleted \
             FROM rule ORDER BY id"
        ),
        [
            "q1|SUPER|default|10|1|manual|device|5|b|0",
            "q2|CINE|default|20|1|manual|device|6|b|0",
            "q3|^UBER.*|default|30|1|manual|device|7|b|0",
            "q4|PAN|default|40|1|manual|device|8|b|1",
        ]
    );
    assert_eq!(
        lines(
            &s,
            "SELECT rule_id, field, op, text_value, account_id, hlc, hlc_device, deleted \
             FROM rule_condition ORDER BY rule_id, field DESC"
        ),
        [
            "q1|description|contains|SUPER|-|5|b|0",
            "q2|description|starts_with|CINE|-|6|b|0",
            "q2|account|is|-|chk|6|b|0",
            "q3|description|matches|^UBER.*|-|7|b|0",
            "q4|description|is|PAN|-|8|b|1",
            "q4|account|is|-|sav|8|b|1",
        ]
    );
    assert_eq!(
        lines(
            &s,
            "SELECT rule_id, action, category_id, payee_id, hlc, hlc_device, deleted \
             FROM rule_action ORDER BY rule_id, action"
        ),
        [
            "q1|set_category|food|-|5|b|0",
            "q2|set_payee|-|py|6|b|0",
            "q3|set_category|fun|-|7|b|0",
            "q3|set_payee|-|py|7|b|0",
            "q4|set_category|food|-|8|b|1",
        ]
    );
    // Two Macs that migrate the same rules get the same child ids, whatever order they hold them in.
    let ids = "SELECT rule_id || '|' || field || '|' || id FROM rule_condition \
               UNION ALL SELECT rule_id || '|' || action || '|' || id FROM rule_action ORDER BY 1";
    let (insert, values) = PAYEE_RULES.split_once("VALUES").unwrap();
    let mut values: Vec<&str> = values.trim().trim_end_matches(';').split(",\n").collect();
    values.reverse();
    let reversed = format!("{ROWS}{insert}VALUES {};", values.join(",\n"));
    let other = Db::v4("rules-b", &reversed);
    assert_eq!(lines(&s, ids), lines(&other.migrated(), ids));
    assert!(!s.table_names().unwrap().contains(&"payee_rule".to_owned()));
}

/// Schema SQL without comments, quotes or layout.
fn schema(c: &rusqlite::Connection) -> BTreeMap<String, String> {
    let mut stmt = c
        .prepare("SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .map(|row| {
            let (name, sql) = row.unwrap();
            let text: Vec<&str> = sql
                .lines()
                .map(|l| l.find("--").map_or(l, |i| &l[..i]))
                .collect();
            let flat = text.join(" ").replace('"', "");
            (name, flat.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .collect()
}

#[test]
fn the_migrated_schema_is_the_documented_one_with_every_m5_table() {
    let db = Db::v4("schema", ROWS);
    let s = db.migrated();
    let tables = s.table_names().unwrap();
    for t in REPLICATED.iter().chain(&LOCAL) {
        assert!(tables.iter().any(|n| n == t), "missing table {t}");
    }
    let design = rusqlite::Connection::open_in_memory().unwrap();
    design
        .execute_batch(include_str!("../../../docs/db-review/design/schema.sql"))
        .unwrap();
    assert_eq!(schema(s.connection()), schema(&design));
    assert_eq!(s.sql_logic_object_count().unwrap(), 0);
}

#[test]
fn replicated_m5_tables_carry_sync_columns_and_scope_and_local_ones_do_not() {
    let db = Db::v4("sync", ROWS);
    let s = db.migrated();
    for t in REPLICATED {
        let cols = columns(&s, t);
        for c in ["hlc", "hlc_device", "deleted"] {
            assert!(cols.iter().any(|n| n == c), "{t} has no {c}");
        }
    }
    for t in LOCAL {
        let cols = columns(&s, t);
        assert!(!cols.is_empty(), "missing table {t}");
        for c in ["hlc", "hlc_device", "deleted"] {
            assert!(!cols.iter().any(|n| n == c), "local {t} has {c}");
        }
    }
    for t in ["rule", "import_profile"] {
        assert!(
            columns(&s, t).iter().any(|n| n == "scope"),
            "{t} has no scope"
        );
    }
    for c in [
        "created_count",
        "merged_count",
        "skipped_count",
        "budget_count",
    ] {
        assert!(
            columns(&s, "import_batch").iter().any(|n| n == c),
            "import_batch has no {c}"
        );
    }
    assert!(
        columns(&s, "import_row")
            .iter()
            .any(|n| n == "source_category"),
        "import_row has no source_category"
    );
    // What existed before nobody marked as shared: it starts on this Mac only.
    assert_eq!(
        lines(&s, "SELECT id, scope FROM import_profile ORDER BY id"),
        ["pr1|device", "pr2|device"]
    );
}

/// The rows of `import_change` for the three cases of N-500, then what undo must read back.
#[test]
fn import_change_stores_a_conversion_a_paid_item_and_an_opening_balance() {
    let db = Db::v4("change", ROWS);
    let s = db.migrated();
    let c = s.connection();
    c.execute_batch(
        r#"INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,old_json,new_json) VALUES
            ('ib1',1,1,'posting','p2','updated','leg','"category"','"account"'),
            ('ib1',2,1,'posting','p2','updated','category_id','"food"','null'),
            ('ib1',3,1,'posting','p2','updated','account_id','null','"sav"'),
            ('ib1',4,1,'posting','p2','updated','status','null','"cleared"'),
            ('ib1',6,2,'recurring_rule','rr','updated','next_date','"2026-12-05"','"2027-01-05"'),
            ('ib1',7,3,'journal_entry','o','created',NULL,NULL,NULL),
            ('ib1',8,3,'posting','o1','created',NULL,NULL,NULL),
            ('ib1',9,3,'posting','o2','created',NULL,NULL,NULL),
            ('ib1',10,3,'posting','o1','updated','amount_minor','0','900000'),
            ('ib1',11,3,'journal_entry','o','updated','entry_date','null','"2026-01-01"'),
            ('ib1',12,4,'posting','x1','updated','amount_minor','900000','650000'),
            ('ib1',13,4,'journal_entry','x','updated','entry_date','"2026-01-01"','"2025-12-31"'),
            ('ib1',14,5,'journal_entry','y','updated','deleted','0','1'),
            ('ib1',15,5,'posting','y1','updated','amount_minor','900000','0'),
            ('ib1',16,5,'journal_entry','y','updated','entry_date','"2026-01-01"','null'),
            ('ib1',17,6,'journal_entry','z','updated','deleted','1','0'),
            ('ib1',18,6,'posting','z1','updated','amount_minor','0','70000'),
            ('ib1',19,6,'journal_entry','z','updated','entry_date','null','"2026-01-01"');"#,
    )
    .unwrap();
    // Undo reads the units from last to first, each whole.
    assert_eq!(
        lines(
            &s,
            "SELECT unit, entity, entity_id, op, field, old_json, new_json FROM import_change \
             WHERE batch_id = 'ib1' ORDER BY unit DESC, seq DESC"
        ),
        [
            // An opening balance brought back, taken to zero, moved, and created.
            r#"6|journal_entry|z|updated|entry_date|null|"2026-01-01""#,
            "6|posting|z1|updated|amount_minor|0|70000",
            "6|journal_entry|z|updated|deleted|1|0",
            r#"5|journal_entry|y|updated|entry_date|"2026-01-01"|null"#,
            "5|posting|y1|updated|amount_minor|900000|0",
            "5|journal_entry|y|updated|deleted|0|1",
            r#"4|journal_entry|x|updated|entry_date|"2026-01-01"|"2025-12-31""#,
            "4|posting|x1|updated|amount_minor|900000|650000",
            r#"3|journal_entry|o|updated|entry_date|null|"2026-01-01""#,
            "3|posting|o1|updated|amount_minor|0|900000",
            "3|posting|o2|created|-|-|-",
            "3|posting|o1|created|-|-|-",
            "3|journal_entry|o|created|-|-|-",
            // A recurring item paid, then an expense turned into a transfer.
            r#"2|recurring_rule|rr|updated|next_date|"2026-12-05"|"2027-01-05""#,
            r#"1|posting|p2|updated|status|null|"cleared""#,
            r#"1|posting|p2|updated|account_id|null|"sav""#,
            r#"1|posting|p2|updated|category_id|"food"|null"#,
            r#"1|posting|p2|updated|leg|"category"|"account""#,
        ]
    );
    // What the imports still in place did to one row is looked up on every undo (DEC-510).
    let plan: String = c
        .query_row(
            "EXPLAIN QUERY PLAN SELECT * FROM import_change WHERE entity = 'posting' AND entity_id = 'x1'",
            [],
            |r| r.get(3),
        )
        .unwrap();
    assert!(plan.ends_with("(entity=? AND entity_id=?)"), "{plan}");
    for sql in [
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,old_json,new_json) VALUES ('ib1',20,5,'posting','x','created','leg',NULL,NULL)",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,old_json,new_json) VALUES ('ib1',21,5,'posting','x','updated','1','2')",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,old_json) VALUES ('ib1',26,5,'posting','x','created','1')",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,new_json) VALUES ('ib1',27,5,'posting','x','created','1')",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,old_json) VALUES ('ib1',22,5,'posting','x','updated','leg','null')",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,new_json) VALUES ('ib1',25,5,'posting','x','updated','leg','null')",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op) VALUES ('ib1',23,5,'posting','x','removed')",
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op) VALUES ('nope',24,5,'posting','x','created')",
    ] {
        assert!(c.execute(sql, []).is_err(), "accepted: {sql}");
    }
}

/// Each refused row differs from an accepted one only in what its constraint is about.
#[test]
fn each_new_constraint_refuses_the_row_it_is_for() {
    let db = Db::v4("constraints", ROWS);
    let s = db.migrated();
    let c = s.connection();
    let run = |sql: &str| c.execute(sql, []);
    for sql in [
        "INSERT INTO rule (id,name,scope,hlc,hlc_device) VALUES ('ru','Super','device',1,'a')",
        "INSERT INTO rule_condition (id,rule_id,field,op,text_value,hlc,hlc_device) VALUES ('c1','ru','description','contains','SUPER',1,'a')",
        "INSERT INTO rule_condition (id,rule_id,field,op,amount_min_minor,amount_max_minor,currency_code,hlc,hlc_device) VALUES ('c2','ru','amount','between',1,9,'CLP',1,'a')",
        "INSERT INTO rule_action (id,rule_id,action,category_id,hlc,hlc_device) VALUES ('a1','ru','set_category','food',1,'a')",
        "INSERT INTO rule_action (id,rule_id,action,text_value,hlc,hlc_device) VALUES ('a2','ru','set_status','pending',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device) VALUES ('m1','pr2','super','Súper','food',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,account_id,hlc,hlc_device) VALUES ('m2','pr2','ahorro','Ahorro','sav',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,category_id,hlc,hlc_device) VALUES ('m3','pr2','varios','Varios','charges','food',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,category_id,hlc,hlc_device) VALUES ('m4','pr2','varios','Varios','credits','fun',1,'a')",
        "INSERT INTO import_batch_local (batch_id,workbook_year,budget_scope) VALUES ('ib2',2026,'household')",
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('ib2','super','expense','Súper','expense','food')",
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) VALUES ('ib2','fondo','savings','Fondo','savings')",
        "INSERT INTO import_row (id,batch_id,row_no,decision,matched_entry_id) VALUES ('w1','ib2',11,'merge','e1')",
        "INSERT INTO import_row (id,batch_id,row_no,decision,installment_id) VALUES ('w2','ib2',12,'installment_known','in1')",
        "INSERT INTO import_row (id,batch_id,row_no,decision,first_due_month) VALUES ('w3','ib2',13,'installment_purchase','2027-01')",
        "INSERT INTO import_row_share (row_id,position,new_participant_name,value) VALUES ('w1',0,'Ana','50')",
        "INSERT INTO import_row_candidate (row_id,position,kind,entry_id,score) VALUES ('w1',0,'duplicate','e1',80)",
        "INSERT INTO import_month (batch_id,period,is_included) VALUES ('ib2','2026-12',0)",
        // one name in two parts of the sheet: each has its own label, rows and remembered target
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) VALUES ('ib2','super','income','Súper','income')",
        "INSERT INTO import_row (id,batch_id,row_no,sheet_part,source_category) VALUES ('w11','ib2',30,'income','Súper'), ('w12','ib2',31,'expense','Súper')",
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,amount_minor,currency_code) VALUES ('g2','ib2',30,'budget','2026-12','income','Súper',1000,'CLP')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,sheet_part,category_id,hlc,hlc_device) VALUES ('m5','pr2','bono','Bono','expense','food',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,sheet_part,category_id,hlc,hlc_device) VALUES ('m6','pr2','bono','Bono','income','fun',1,'a')",
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,amount_minor,currency_code) VALUES ('g3','ib2',31,'savings','2026-12','savings','Fondo',1000,'CLP')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,sheet_part,account_id,hlc,hlc_device) VALUES ('m7','pr2','fondo','Fondo','savings','sav',1,'a')",
        // every other decision, pending reason, candidate, condition and action
        "INSERT INTO import_row (id,batch_id,row_no,decision,matched_entry_id) VALUES ('w4','ib2',14,'convert','e1')",
        "INSERT INTO import_row (id,batch_id,row_no,decision,transfer_account_id,paired_row_id) VALUES ('w5','ib2',15,'transfer','sav','w1')",
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('w6','ib2',16,'installment_rest')",
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('w7','ib2',17,'in_opening_balance')",
        "INSERT INTO import_row (id,batch_id,row_no,pending_reason) VALUES ('w8','ib2',18,'choose_match')",
        "INSERT INTO import_row (id,batch_id,row_no,pending_reason) VALUES ('w9','ib2',19,'account_missing')",
        "INSERT INTO import_row (id,batch_id,row_no,pending_reason) VALUES ('w10','ib2',20,'choose_installment')",
        "INSERT INTO import_row_candidate (row_id,position,kind,entry_id) VALUES ('w1',1,'recorded_transfer','e1')",
        "INSERT INTO import_row_candidate (row_id,position,kind,entry_id) VALUES ('w1',2,'convertible','e1')",
        "INSERT INTO import_row_candidate (row_id,position,kind,staged_row_id) VALUES ('w1',3,'staged_row','w2')",
        "INSERT INTO import_row_candidate (row_id,position,kind,installment_id) VALUES ('w1',4,'installment','in1')",
        "INSERT INTO import_row_candidate (row_id,position,kind,recurring_rule_id) VALUES ('w1',5,'recurring','rr')",
        "INSERT INTO rule_condition (id,rule_id,field,op,payee_id,hlc,hlc_device) VALUES ('c3','ru','payee','is','py',1,'a')",
        "INSERT INTO rule_condition (id,rule_id,field,op,date_from,date_to,hlc,hlc_device) VALUES ('c4','ru','date','between','2026-01-01','2026-12-31',1,'a')",
        "INSERT INTO rule_action (id,rule_id,action,payee_id,hlc,hlc_device) VALUES ('a3','ru','set_payee','py',1,'a')",
        "INSERT INTO rule_action (id,rule_id,action,tag_id,hlc,hlc_device) VALUES ('a4','ru','add_tag','tg',1,'a')",
        "INSERT INTO rule_action (id,rule_id,action,text_value,hlc,hlc_device) VALUES ('a5','ru','set_memo','nota',1,'a')",
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,amount_minor,currency_code) VALUES ('g1','ib2',1,'budget','2026-12','expense','Comida',1000,'CLP')",
        "INSERT INTO ignored_suggestion (id,text_key,text_shown,category_id) VALUES ('s1','super','SUPER','food')",
        // the user's split, kept on a row that can't use it, and one the user removed
        "UPDATE import_row SET share_mode = 'percent', is_share_edited = 1 WHERE id = 'w1'",
        "UPDATE import_row SET is_share_edited = 1 WHERE id = 'w6'",
    ] {
        run(sql).unwrap_or_else(|e| panic!("refused: {sql}: {e}"));
    }
    // No other row, migrated or new, has a split of the user's.
    assert_eq!(
        lines(
            &s,
            "SELECT id FROM import_row WHERE is_share_edited = 1 ORDER BY id"
        ),
        ["w1", "w6"]
    );
    // One name in two parts: each row and planned amount finds the label of its own part.
    assert_eq!(
        lines(
            &s,
            "SELECT r.id || '|' || l.kind FROM import_label l JOIN
                 (SELECT id, batch_id, source_category, sheet_part FROM import_row
                  UNION ALL SELECT id, batch_id, source_category, sheet_part FROM import_budget_row) r
                 ON r.batch_id = l.batch_id AND r.sheet_part = l.sheet_part AND r.source_category = l.name
             WHERE l.name_key = 'super' ORDER BY 1"
        ),
        ["g2|income", "w11|income", "w12|expense"]
    );
    for sql in [
        // scope
        "INSERT INTO rule (id,name,scope,hlc,hlc_device) VALUES ('x','Super','shared',1,'a')",
        "INSERT INTO rule (id,name,hlc,hlc_device) VALUES ('x','Super',1,'a')",
        "UPDATE import_profile SET scope = 'shared' WHERE id = 'pr2'",
        // a condition without its value, and a range upside down
        "INSERT INTO rule_condition (id,rule_id,field,op,hlc,hlc_device) VALUES ('x','ru','description','contains',1,'a')",
        "INSERT INTO rule_condition (id,rule_id,field,op,hlc,hlc_device) VALUES ('x','ru','account','is',1,'a')",
        "INSERT INTO rule_condition (id,rule_id,field,op,amount_min_minor,amount_max_minor,currency_code,hlc,hlc_device) VALUES ('x','ru','amount','between',9,1,'CLP',1,'a')",
        // an action without its target
        "INSERT INTO rule_action (id,rule_id,action,hlc,hlc_device) VALUES ('x','ru','set_category',1,'a')",
        "INSERT INTO rule_action (id,rule_id,action,text_value,hlc,hlc_device) VALUES ('x','ru','set_status','reconciled',1,'a')",
        // a remembered category with neither or both targets, or twice for one name
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,hlc,hlc_device) VALUES ('x','pr2','otro','Otro',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,account_id,hlc,hlc_device) VALUES ('x','pr2','otro','Otro','food','sav',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device) VALUES ('x','pr2','super','SUPER','fun',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,category_id,hlc,hlc_device) VALUES ('x','pr2','varios','VARIOS','charges','fun',1,'a')",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,applies_to,category_id,hlc,hlc_device) VALUES ('x','pr2','otro','Otro','refunds','fun',1,'a')",
        // a label of no known kind, with the other kind's target, or twice
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) VALUES ('ib2','otro','expense','Otro','budget')",
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('ib2','otro','expense','Otro','savings','food')",
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,savings_account_id) VALUES ('ib2','otro','expense','Otro','expense','sav')",
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) VALUES ('ib2','super','expense','SUPER','expense')",
        // a planned amount with no part, or a remembered name with a part and one side
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,source_category,amount_minor,currency_code) VALUES ('x','ib2',2,'budget','2026-12','Comida',1,'CLP')",
        "UPDATE import_category_mapping SET applies_to = 'charges' WHERE id = 'm5'",
        // a part the sheet does not have, or a remembered name twice in one part
        "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind) VALUES ('ib2','otro','other','Otro','expense')",
        "INSERT INTO import_label (batch_id,name_key,name,kind) VALUES ('ib2','otro','Otro','expense')",
        "UPDATE import_row SET sheet_part = 'other' WHERE id = 'w11'",
        "UPDATE import_budget_row SET sheet_part = 'other' WHERE id = 'g2'",
        "UPDATE import_category_mapping SET sheet_part = 'other' WHERE id = 'm5'",
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,sheet_part,category_id,hlc,hlc_device) VALUES ('x','pr2','bono','BONO','income','food',1,'a')",
        // staged rows whose decision names nothing
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('x','ib2',21,'merge')",
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('x','ib2',21,'convert')",
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('x','ib2',21,'transfer')",
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('x','ib2',21,'installment_known')",
        "INSERT INTO import_row (id,batch_id,row_no,decision) VALUES ('x','ib2',21,'accept')",
        "INSERT INTO import_row (id,batch_id,row_no,decision,first_due_month) VALUES ('x','ib2',21,'installment_purchase','2027-01-05')",
        // a share of nobody or of two people
        "INSERT INTO import_row_share (row_id,position) VALUES ('w1',1)",
        "INSERT INTO import_row_share (row_id,position,member_id,new_participant_name) VALUES ('w1',1,'m','Ana')",
        // a candidate without its target, with another kind's, or off the scale
        "INSERT INTO import_row_candidate (row_id,position,kind,score) VALUES ('w1',9,'duplicate',80)",
        "INSERT INTO import_row_candidate (row_id,position,kind,entry_id) VALUES ('w1',9,'installment','e1')",
        "INSERT INTO import_row_candidate (row_id,position,kind,entry_id,score) VALUES ('w1',9,'duplicate','e1',101)",
        "INSERT INTO import_row_candidate (row_id,position,kind) VALUES ('w1',9,'staged_row')",
        "INSERT INTO import_row_candidate (row_id,position,kind) VALUES ('w1',9,'recurring')",
        // a value outside its list, and a reason to wait on a row that is decided
        "UPDATE import_row SET pending_reason = 'choose_match' WHERE id = 'w1'",
        "UPDATE import_row SET pending_reason = 'other' WHERE id = 'w8'",
        "UPDATE import_row SET category_source = 'other' WHERE id = 'w1'",
        "UPDATE import_row SET decided_by = 'other' WHERE id = 'w1'",
        "UPDATE import_row SET status = 'reconciled' WHERE id = 'w1'",
        "UPDATE import_row SET share_mode = 'other' WHERE id = 'w1'",
        "UPDATE import_row SET is_share_edited = 2 WHERE id = 'w1'",
        "UPDATE import_row SET is_share_edited = NULL WHERE id = 'w1'",
        "UPDATE rule SET stage = 'other' WHERE id = 'ru'",
        "UPDATE rule SET origin = 'other' WHERE id = 'ru'",
        "UPDATE rule SET is_enabled = 2 WHERE id = 'ru'",
        "UPDATE rule_condition SET op = 'between' WHERE id = 'c1'",
        "UPDATE rule_condition SET op = 'contains' WHERE id = 'c2'",
        "UPDATE rule_condition SET amount_min_minor = -1 WHERE id = 'c2'",
        "UPDATE rule_condition SET payee_id = NULL WHERE id = 'c3'",
        "UPDATE rule_condition SET date_from = NULL WHERE id = 'c4'",
        "UPDATE rule_condition SET date_to = '2025-12-31' WHERE id = 'c4'",
        "UPDATE rule_action SET payee_id = NULL WHERE id = 'a3'",
        "UPDATE rule_action SET tag_id = NULL WHERE id = 'a4'",
        "UPDATE rule_action SET text_value = NULL WHERE id = 'a5'",
        "UPDATE import_batch SET created_count = -1 WHERE id = 'ib2'",
        "UPDATE import_batch SET merged_count = -1 WHERE id = 'ib2'",
        "UPDATE import_batch SET skipped_count = -1 WHERE id = 'ib2'",
        "UPDATE import_batch SET budget_count = -1 WHERE id = 'ib2'",
        "UPDATE import_batch_local SET is_prepared = 2 WHERE batch_id = 'ib2'",
        "UPDATE import_batch_local SET has_choices = 2 WHERE batch_id = 'ib2'",
        "UPDATE import_budget_row SET kind = 'other' WHERE id = 'g1'",
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,amount_minor,currency_code) VALUES ('x','ib2',1,'budget','2026-12','expense','Comida',1,'CLP')",
        "UPDATE import_budget_row SET period = '2026-12-01' WHERE id = 'g1'",
        "UPDATE import_budget_row SET decision = 'other' WHERE id = 'g1'",
        "UPDATE import_month SET is_included = 2 WHERE batch_id = 'ib2'",
        "INSERT INTO import_row_candidate (row_id,position,kind) VALUES ('w1',9,'other')",
        "UPDATE rule_condition SET field = 'other' WHERE id = 'c1'",
        "UPDATE rule_condition SET currency_code = NULL WHERE id = 'c2'",
        "UPDATE rule_action SET action = 'other' WHERE id = 'a1'",
        "UPDATE rule SET deleted = 2 WHERE id = 'ru'",
        "UPDATE rule_condition SET deleted = 2 WHERE id = 'c1'",
        "UPDATE rule_action SET deleted = 2 WHERE id = 'a1'",
        "UPDATE import_category_mapping SET deleted = 2 WHERE id = 'm1'",
        // the rest
        "INSERT INTO import_batch_local (batch_id,budget_scope) VALUES ('ib1','shared')",
        "INSERT INTO import_month (batch_id,period,is_included) VALUES ('ib2','2026-12-01',1)",
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,amount_minor,currency_code) VALUES ('x','ib2',2,'budget','2026-12','expense','Comida',-1,'CLP')",
        "INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,amount_minor,currency_code,decision) VALUES ('x','ib2',2,'savings','2026-12','expense','Ahorro',1,'CLP','accept')",
        "INSERT INTO ignored_suggestion (id,text_key,text_shown,category_id) VALUES ('x','super','Super','food')",
    ] {
        assert!(run(sql).is_err(), "accepted: {sql}");
    }
}
