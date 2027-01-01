//! Rows of a review saved together are the same as saved one at a time (X-1502).

use mrk_store::{ImportRowRow, Store};

/// More rows take one category than a statement can bind: SQLite takes 32,766 at most.
const ROWS: i64 = 35_000;

fn review(rows: i64) -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.migrate().unwrap();
    s.ensure_local_device().unwrap();
    s.connection()
        .execute_batch(&format!(
            r#"
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a'),
               ('sav','Ahorro','savings','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device)
        VALUES ('one','expense','Uno','uno',1,'a'), ('two','expense','Dos','dos',1,'a');
    INSERT INTO rule (id,name,scope,hlc,hlc_device) VALUES ('rule','Regla','device',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','chk','banco.csv','01','mapping','staged','2026-12-01',0,'');
    INSERT INTO import_batch_local (batch_id) VALUES ('b');
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows})
    INSERT INTO import_row (id,batch_id,row_no,description,amount_minor,currency_code,decision,category_id)
        SELECT printf('r%05d', i), 'b', i, 'Compra', -i, 'CLP', 'create',
               CASE i % 3 WHEN 0 THEN 'one' END FROM n;
    "#
        ))
        .unwrap();
    s
}

/// Most take the same category; others another one, none, an account, a note, or nothing at all.
fn changed(s: &Store) -> Vec<ImportRowRow> {
    let mut rows = s.import_rows("b").unwrap();
    for (i, row) in rows.iter_mut().enumerate() {
        match i % 100 {
            0 => row.category_id = Some("two".into()),
            1 => row.category_id = None,
            2 => row.account_id = Some("sav".into()),
            3 => row.memo = Some("nota".into()),
            4 => {}
            5 => row.rule_id = Some("rule".into()),
            6 => row.interest_category_id = Some("two".into()),
            _ => {
                row.category_id = Some("one".into());
                row.category_source = Some("user".into());
                row.outcome.decision = "skip".into();
            }
        }
    }
    rows
}

#[test]
fn rows_saved_together_are_as_saved_one_at_a_time() {
    let (together, apart) = (review(ROWS), review(ROWS));
    let stored = together.import_rows("b").unwrap();
    let rows = changed(&together);
    together
        .write(|w| w.update_import_rows(stored.iter().map(Some).zip(&rows)))
        .unwrap();
    apart
        .write(|w| rows.iter().try_for_each(|row| w.update_import_row(row)))
        .unwrap();
    // No `Debug` on a row: it holds the text of a file.
    let saved = together.import_rows("b").unwrap();
    assert_eq!(saved.len(), rows.len());
    assert!(saved == rows, "a row isn't as it was given");
    assert!(saved == apart.import_rows("b").unwrap());
}

#[test]
fn one_that_cannot_be_saved_leaves_every_row_as_it_was() {
    let s = review(1_200);
    let before = s.import_rows("b").unwrap();
    let mut rows = changed(&s);
    rows[1_101].category_id = Some("nobody".into());
    let save = s.write(|w| w.update_import_rows(before.iter().map(Some).zip(&rows)));
    assert!(save.is_err());
    assert!(s.import_rows("b").unwrap() == before);
}
