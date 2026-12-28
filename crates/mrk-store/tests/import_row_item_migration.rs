//! The migration that keeps what a row took from its recurring item (REQ-512, N-549), through
//! `Store::migrate` on a synthetic database of the schema just before it: no row under review
//! loses anything, and none has something taken.

use mrk_store::{MIGRATIONS, Store};
use rusqlite::types::Value;

const ROWS: &str = "
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','chk','nov.csv','00','mapping','staged','2026-12-01',0,'');
    INSERT INTO import_row (id,batch_id,row_no,txn_date,description,amount_minor,currency_code,
            decision,decided_by,share_mode,is_share_edited)
        VALUES ('r1','b',2,'2026-11-05','ARRIENDO',-400000,'CLP','create','user','equal',1),
               ('r2','b',3,NULL,'ROTA',NULL,'CLP','pending',NULL,NULL,0);
";

fn rows(s: &Store, table: &str) -> Vec<Vec<Value>> {
    let sql = format!("SELECT * FROM {table} ORDER BY 1");
    let mut stmt = s.connection().prepare(&sql).unwrap();
    let columns = stmt.column_count();
    let rows = stmt.query_map([], |r| (0..columns).map(|i| r.get(i)).collect());
    rows.unwrap().map(Result::unwrap).collect()
}

#[test]
fn rows_under_review_keep_everything_and_have_taken_nothing() {
    let version = MIGRATIONS
        .iter()
        .position(|(name, _)| name.ends_with("import_row_item"))
        .expect("the migration is registered");
    let mut s = Store::open_in_memory().unwrap();
    for (name, sql) in &MIGRATIONS[..version] {
        let sql = format!("PRAGMA foreign_keys = OFF; BEGIN;\n{sql}\n;COMMIT;");
        s.connection()
            .execute_batch(&sql)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    s.connection()
        .pragma_update(None, "user_version", version as i64)
        .unwrap();
    s.connection().execute_batch(ROWS).unwrap();
    let tables = ["import_row"];
    let before = tables.map(|t| rows(&s, t));
    s.migrate().unwrap();
    for (table, before) in tables.into_iter().zip(before) {
        assert!(!before.is_empty());
        let with_nothing_taken = before.into_iter().map(|mut row| {
            row.push(Value::Null);
            row
        });
        assert_eq!(
            rows(&s, table),
            with_nothing_taken.collect::<Vec<_>>(),
            "{table}"
        );
    }
    assert_eq!(s.foreign_key_violations().unwrap(), 0);
}
