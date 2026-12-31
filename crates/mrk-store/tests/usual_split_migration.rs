//! The migration that gives an account its usual split (REQ-511, DEC-550), through
//! `Store::migrate` on a synthetic database of the schema just before it: no account or review
//! loses anything, and none is shared by itself.

use mrk_store::{MIGRATIONS, Store};
use rusqlite::types::Value;

/// An account with something of its own in every column, and its open review.
const ROWS: &str = "
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m','h','A',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,institution,
            number_mask,credit_limit_minor,statement_day,due_day,linked_account_id,is_archived,
            sort_order,hlc,hlc_device,deleted,system_role)
        VALUES ('card','Tarjeta','credit_card','CLP','personal','m','private','Banco',
            '1234',500000,10,25,'chk',1,3,7,'b',1,'receivable');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','card','nov.csv','00','mapping','staged','2026-12-01',0,'');
    INSERT INTO import_batch_local (batch_id,has_choices) VALUES ('b',1);
";

fn rows(s: &Store, table: &str) -> Vec<Vec<Value>> {
    let sql = format!("SELECT * FROM {table} ORDER BY 1");
    let mut stmt = s.connection().prepare(&sql).unwrap();
    let columns = stmt.column_count();
    let rows = stmt.query_map([], |r| (0..columns).map(|i| r.get(i)).collect());
    rows.unwrap().map(Result::unwrap).collect()
}

#[test]
fn accounts_and_reviews_keep_everything_and_have_no_split() {
    let version = MIGRATIONS
        .iter()
        .position(|(name, _)| name.ends_with("usual_split"))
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
    let tables = ["account", "import_batch_local"];
    let before = tables.map(|t| rows(&s, t));
    s.migrate().unwrap();
    for (table, before) in tables.into_iter().zip(before) {
        assert!(!before.is_empty());
        // A later migration can add columns too: they are empty as well, but for who created an
        // account, which is the household's first member (DEC-766).
        let after = rows(&s, table);
        let with_nothing_new = before.into_iter().zip(&after).map(|(mut row, after)| {
            assert!(after.len() > row.len(), "{table}");
            let creator = row.len() + 1;
            row.resize(after.len(), Value::Null);
            if table == "account" {
                row[creator] = Value::Text("m".into());
            }
            row
        });
        assert_eq!(after, with_nothing_new.collect::<Vec<_>>(), "{table}");
    }
    assert_eq!(s.foreign_key_violations().unwrap(), 0);
}
