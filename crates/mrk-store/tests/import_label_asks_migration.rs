//! The migration that lets a workbook's label wait for the user (REQ-514, DEC-577, DEC-581),
//! through `Store::migrate` on a synthetic database of the schema just before it: every open review
//! keeps its labels, and a label can have no type yet, and no part of the sheet.

use mrk_store::{MIGRATIONS, Store};

const ROWS: &str = "
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device) VALUES
        ('chk','Cuenta','checking','CLP','household','shared_full',1,'a'),
        ('sav','Ahorro','savings','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,name,name_key,kind,sort_order,hlc,hlc_device)
        VALUES ('food','Comida','comida','expense',0,1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','chk','casa.xlsx','00','workbook','staged','2026-12-01',0,''),
               ('n','chk','nov.csv','01','mapping','staged','2026-12-01',0,'');
    INSERT INTO import_batch_local (batch_id,workbook_year,is_prepared,has_choices,
            arrived_split_json,checks_json)
        VALUES ('b',2026,1,1,NULL,NULL), ('n',NULL,0,1,'{\"mode\":\"equal\"}','[]');
    INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id,savings_account_id,account_id)
        VALUES ('b','feria','expense','Feria','expense','food',NULL,NULL),
               ('b','fondo','savings','Fondo','savings',NULL,'sav',NULL),
               ('b','otros','expense','Otros','skip',NULL,NULL,'sav'),
               ('b','otros','income','Otros','income',NULL,NULL,NULL);
    INSERT INTO import_row (id,batch_id,row_no,txn_date,description,source_category,sheet_part,
            amount_minor,currency_code,decision)
        VALUES ('r1','b',1,'2026-11-05','Feria','Feria','expense',-4000,'CLP','create');
";

fn lines(s: &Store, sql: &str) -> Vec<String> {
    let mut stmt = s.connection().prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Every row of a table, in `columns`.
fn rows_of(s: &Store, table: &str, columns: &[String]) -> Vec<String> {
    let cells = columns.iter().map(|c| format!("quote({c})"));
    let cells = cells.collect::<Vec<_>>().join(" || '|' || ");
    lines(s, &format!("SELECT {cells} FROM {table} ORDER BY 1"))
}

fn before_the_migration() -> Store {
    let version = MIGRATIONS
        .iter()
        .position(|(name, _)| name.ends_with("import_label_asks"))
        .expect("the migration is registered");
    let s = Store::open_in_memory().unwrap();
    for (name, sql) in &MIGRATIONS[..version] {
        let sql = format!("PRAGMA foreign_keys = OFF; BEGIN;\n{sql}\n;COMMIT;");
        let done = s.connection().execute_batch(&sql);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    s.connection()
        .pragma_update(None, "user_version", version as i64)
        .unwrap();
    s
}

#[test]
fn workbook_ac51_the_migration_keeps_every_open_review() {
    let mut s = before_the_migration();
    s.connection().execute_batch(ROWS).unwrap();
    // Every column that was there, whatever it is.
    let tables = ["import_label", "import_batch_local", "import_row"].map(|table| {
        let columns = format!("SELECT name FROM pragma_table_info('{table}')");
        (table, lines(&s, &columns))
    });
    let all = |s: &Store| {
        tables
            .clone()
            .map(|(table, columns)| rows_of(s, table, &columns))
    };
    let before = all(&s);
    assert_eq!(before.each_ref().map(Vec::len), [4, 2, 1]);
    s.migrate().unwrap();
    assert_eq!(all(&s), before);
    let uncounted = "SELECT batch_id FROM import_batch_local WHERE sums_left_out IS NOT NULL";
    assert!(lines(&s, uncounted).is_empty());
    assert_eq!(s.foreign_key_violations().unwrap(), 0);
}

#[test]
fn a_label_can_wait_for_its_type_and_have_no_part() {
    let mut s = before_the_migration();
    s.connection().execute_batch(ROWS).unwrap();
    s.migrate().unwrap();
    let insert = |values: &str| {
        s.connection().execute_batch(&format!(
            "INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id,
                 savings_account_id) VALUES ('b',{values})"
        ))
    };
    // One name can be in two parts of the sheet and in none.
    insert("'otros','','Otros',NULL,NULL,NULL").unwrap();
    insert("'luz','expense','Luz',NULL,NULL,NULL").unwrap();
    for values in [
        "'otros','','Otros',NULL,NULL,NULL",
        "'gas','expense','Gas',NULL,'food',NULL",
        "'gas','expense','Gas',NULL,NULL,'sav'",
        "'gas','expense','Gas','skip','food',NULL",
        "'gas','expense','Gas','other',NULL,NULL",
        "'gas','other','Gas','expense',NULL,NULL",
        "'gas',NULL,'Gas','expense',NULL,NULL",
    ] {
        assert!(insert(values).is_err(), "{values}");
    }
}
