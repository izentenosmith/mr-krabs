//! What recording a workbook leaves of its review, and of what its labels mean (REQ-514, DEC-504).

use mrk_store::{ImportMappingRow, Store};

const ROWS: &str = r#"
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device)
        VALUES ('in','income','Uno','uno',1,'a'), ('out','expense','Dos','dos',1,'a');
    INSERT INTO import_profile (id,name,format,parser_kind,scope,hlc,hlc_device)
        VALUES ('w','Planilla','xlsx','workbook','household',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','chk','casa.xlsx','01','workbook','staged','2026-12-01',0,'');
    INSERT INTO import_batch_local (batch_id,workbook_year,is_prepared) VALUES ('b',2026,1);
    INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id)
        VALUES ('b','otros','income','Otros','income','in');
    INSERT INTO import_month (batch_id,period,is_included,sheet_total_minor)
        VALUES ('b','2026-01',1,5000), ('b','2026-02',0,7000);
    INSERT INTO import_row (id,batch_id,row_no,description,amount_minor,currency_code,decision)
        VALUES ('r1','b',1,'Otros',5000,'CLP','create'), ('r2','b',2,'Afuera',7000,'CLP','create');
    INSERT INTO import_row_candidate (row_id,position,kind,staged_row_id,taken_by_row_id)
        VALUES ('r1',0,'staged_row','r2',NULL), ('r1',1,'staged_row','r1','r2'), ('r2',0,'staged_row','r1',NULL);
    INSERT INTO import_row_share (row_id,position,member_id,participant_id,new_participant_name,value)
        VALUES ('r2',0,NULL,NULL,'Amistad','1');
"#;

fn store() -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.migrate().unwrap();
    s.ensure_local_device().unwrap();
    s.connection().execute_batch(ROWS).unwrap();
    s
}
fn lines(s: &Store, sql: &str) -> Vec<String> {
    let mut stmt = s.connection().prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn a_recorded_workbook_keeps_which_months_came_in_and_none_of_its_labels_or_totals() {
    let s = store();
    s.write(|w| {
        w.delete_import_rows(&["r2".into()])?;
        w.clear_import_review("b")
    })
    .unwrap();
    let months = "SELECT period || ' ' || is_included || ' ' || ifnull(sheet_total_minor, '-')
                  FROM import_month ORDER BY 1";
    assert_eq!(lines(&s, months), ["2026-01 1 -", "2026-02 0 -"]);
    assert!(lines(&s, "SELECT name FROM import_label").is_empty());
    assert!(lines(&s, "SELECT row_id FROM import_row_share").is_empty());
    let rows = "SELECT id || ifnull(description, '') || ifnull(amount_minor, '') FROM import_row";
    assert_eq!(lines(&s, rows), ["r1"]);
}

/// A review that is closed keeps what its rows were shown, but not the rows left out (F257).
#[test]
fn a_row_left_out_goes_from_the_matches_of_another_review() {
    let s = store();
    let other = r#"
        INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
            VALUES ('c','chk','otra.xlsx','02','workbook','staged','2026-12-02',0,'');
        INSERT INTO import_batch_local (batch_id,workbook_year,is_prepared) VALUES ('c',2025,0);
        INSERT INTO import_row (id,batch_id,row_no,description,amount_minor,currency_code,decision)
            VALUES ('x','c',1,'Otros',5000,'CLP','create');
        INSERT INTO journal_entry (id,kind,entry_date,hlc,hlc_device) VALUES ('e','regular','2026-01-05',1,'a');
        INSERT INTO import_row_candidate (row_id,position,kind,entry_id,staged_row_id,taken_by_row_id)
            VALUES ('x',0,'staged_row',NULL,'r2',NULL), ('x',1,'duplicate','e',NULL,'r2'),
                   ('x',2,'staged_row',NULL,'r1',NULL);
    "#;
    s.connection().execute_batch(other).unwrap();
    s.write(|w| w.delete_import_rows(&["r2".into()])).unwrap();
    let left = "SELECT position || ' ' || kind || ' ' || ifnull(taken_by_row_id, '-')
                FROM import_row_candidate WHERE row_id = 'x' ORDER BY position";
    assert_eq!(lines(&s, left), ["1 duplicate -", "2 staged_row -"]);
}

/// One name under income and under expenses is two (DEC-511), and neither is a bank's.
#[test]
fn a_name_is_remembered_once_for_each_part() {
    let s = store();
    let remember = |id: &str, part: Option<&str>, category: &str| {
        let row = ImportMappingRow {
            id: id.into(),
            profile_id: "w".into(),
            source_name: "Otros".into(),
            applies_to: "both".into(),
            sheet_part: part.map(str::to_owned),
            category_id: Some(category.into()),
            account_id: None,
            scope: "household".into(),
            deleted: false,
        };
        s.write(|w| w.remember_import_name(&row, "otros")).unwrap();
    };
    remember("m1", Some("income"), "in");
    remember("m2", Some("expense"), "out");
    remember("m3", None, "out");
    remember("other", Some("expense"), "in");
    let kept = "SELECT id || ' ' || ifnull(sheet_part, '-') || ' ' || category_id
                FROM import_category_mapping ORDER BY id";
    assert_eq!(
        lines(&s, kept),
        ["m1 income in", "m2 expense in", "m3 - out"]
    );
}
