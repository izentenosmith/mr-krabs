//! What a row took from its recurring item is JSON (N-550). One that is damaged must not stop the
//! deletion or the merge of any category, nor keep another row's from following it.

use mrk_store::{CategoryMergeWrite, Store};

const ROWS: &str = r#"
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device)
        VALUES ('from','expense','Uno','uno',1,'a'), ('into','expense','Dos','dos',1,'a'),
               ('free','expense','Tres','tres',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','chk','nov.csv','00','mapping','staged','2026-12-01',0,'');
    INSERT INTO import_row (id,batch_id,row_no,currency_code,decision,item_json)
        VALUES ('r1','b',1,'CLP','pending','{"ruleId":"i","categoryId":"fr'),
               ('r2','b',2,'CLP','pending',''),
               ('r3','b',3,'CLP','pending','[]'),
               ('r4','b',4,'CLP','pending','{"ruleId":"i","categoryId":"from","split":null}');
"#;

fn items(s: &Store) -> Vec<String> {
    let sql = "SELECT quote(item_json) FROM import_row ORDER BY id";
    let mut stmt = s.connection().prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn a_damaged_item_stops_no_category_change() {
    let mut s = Store::open_in_memory().unwrap();
    s.migrate().unwrap();
    s.ensure_local_device().unwrap();
    s.connection().execute_batch(ROWS).unwrap();
    let mut expected = items(&s);

    assert_eq!(s.category_reference_count("free").unwrap(), 0);
    assert_eq!(s.category_reference_count("from").unwrap(), 1);
    s.delete_category("free").unwrap();
    s.apply_category_merge(&CategoryMergeWrite {
        from: "from".into(),
        into: "into".into(),
        reparent: vec![],
        archive: vec![],
        move_budget_lines: vec![],
        sum_budget_lines: vec![],
        clear_suggestions: vec![],
    })
    .unwrap();

    // The damaged ones stay as they were.
    expected[3] = expected[3].replace("from", "into");
    assert_eq!(items(&s), expected);
    assert_eq!(s.category_reference_count("into").unwrap(), 1);
}
