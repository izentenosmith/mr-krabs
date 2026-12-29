//! The migration that adds `journal_entry.recurring_date` (REQ-503, DEC-525), through
//! `Store::migrate` on a synthetic database of the schema just before it: no row is lost or
//! changed, and no entry gets a date nobody recorded.

use std::collections::BTreeMap;

use mrk_store::{MIGRATIONS, Store};
use rusqlite::types::Value;

const NAME: &str = "entry_recurring_date";

/// Entries of each shape: paying an item, paying it but deleted, shared, a purchase in cuotas,
/// imported; with what they point at.
const ROWS: &str = "
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m','h','A',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a'),
               ('card','Tarjeta','credit_card','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device) VALUES ('food','expense','Comida','comida',1,'a');
    INSERT INTO installment_plan (id,account_id,purchase_date,total_minor,currency_code,installments,first_due_month,hlc,hlc_device)
        VALUES ('ip','card','2026-11-01',60000,'CLP',3,'2026-12',1,'a');
    INSERT INTO recurring_rule (id,name,kind,rrule,next_date,hlc,hlc_device)
        VALUES ('rr','Luz','bill','FREQ=MONTHLY','2026-12-05',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('ib','chk','nov.csv','00','mapping','committed','2026-12-01',7,'b');
    INSERT INTO journal_entry (id,entry_date,kind,description,memo,payer_member_id,installment_plan_id,recurring_rule_id,import_batch_id,fingerprint,hlc,hlc_device,deleted) VALUES
        ('e1','2026-11-07','regular','LUZ','nota',NULL,NULL,'rr',NULL,NULL,3,'a',0),
        ('e2','2026-10-05','regular','LUZ','',NULL,NULL,'rr',NULL,NULL,4,'b',1),
        ('e3','2026-11-02','regular','SUPER','','m',NULL,NULL,'ib','f1',5,'a',0),
        ('e4','2026-11-01','installment_purchase','TV','',NULL,'ip',NULL,NULL,NULL,6,'a',0);
    INSERT INTO posting (id,entry_id,leg,account_id,category_id,amount_minor,currency_code,status,hlc,hlc_device) VALUES
        ('p1','e1','account','chk',NULL,-5000,'CLP','cleared',1,'a'),
        ('p2','e1','category',NULL,'food',5000,'CLP',NULL,1,'a'),
        ('p3','e3','account','chk',NULL,-900,'CLP','pending',1,'a'),
        ('p4','e3','category',NULL,'food',900,'CLP',NULL,1,'a');
    INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,hlc_device) VALUES ('s1','e3','m',900,'CLP',1,'a');
    INSERT INTO change_log (change_id,hlc,device_id,entity,entity_id,op,fields_json,visibility,applied_at)
        VALUES ('c1',3,'a','journal_entry','e1','upsert','{}','household','2026-11-07');
";

/// A database of the schema just before the migration, holding `ROWS`.
fn before() -> Store {
    let version = MIGRATIONS
        .iter()
        .position(|(name, _)| name.ends_with(NAME))
        .expect("the migration is registered");
    let s = Store::open_in_memory().unwrap();
    let c = s.connection();
    c.pragma_update(None, "foreign_keys", false).unwrap();
    for (name, sql) in &MIGRATIONS[..version] {
        c.execute_batch(&format!("BEGIN;\n{sql}\n;COMMIT;"))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    c.pragma_update(None, "user_version", version as i64)
        .unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    c.execute_batch(ROWS).unwrap();
    s
}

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

/// Every row of `tables`, by the columns each had.
fn contents(
    s: &Store,
    tables: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<Vec<Value>>> {
    tables
        .iter()
        .map(|(table, cols)| {
            let sql = format!("SELECT {} FROM {table} ORDER BY 1, 2", cols.join(", "));
            let mut stmt = s.connection().prepare(&sql).unwrap();
            let rows = stmt
                .query_map([], |r| (0..cols.len()).map(|i| r.get(i)).collect())
                .unwrap()
                .map(Result::unwrap)
                .collect();
            (table.clone(), rows)
        })
        .collect()
}

#[test]
fn every_row_survives_and_no_paid_date_is_made_up() {
    let mut s = before();
    let tables: BTreeMap<_, _> = s
        .table_names()
        .unwrap()
        .into_iter()
        // Made again later with other columns; nothing had ever written it.
        .filter(|t| t != "sync_conflict")
        .map(|t| (t.clone(), columns(&s, &t)))
        .collect();
    let old = contents(&s, &tables);
    assert_eq!(old["journal_entry"].len(), 4);
    assert_eq!(s.migrate().unwrap(), Store::latest_version());
    assert_eq!(contents(&s, &tables), old);
    let dated: i64 = s
        .connection()
        .query_row("SELECT count(recurring_date) FROM journal_entry", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(dated, 0);
}

#[test]
fn the_paid_date_is_a_civil_date_or_nothing() {
    let mut s = before();
    s.migrate().unwrap();
    let set = |v: &str| {
        s.connection().execute(
            "UPDATE journal_entry SET recurring_date = ?1 WHERE id = 'e1'",
            [v],
        )
    };
    assert_eq!(set("2026-11-05").unwrap(), 1);
    assert!(set("05-11-2026").is_err());
}
