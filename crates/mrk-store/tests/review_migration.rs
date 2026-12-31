//! The migration that lets a review remember what it needs (REQ-511), through `Store::migrate` on
//! a synthetic database of the schema just before it: the rows under review and what hangs from
//! them survive, and each new list accepts its values and no other.

use mrk_store::{MIGRATIONS, Store};

const ROWS: &str = "
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device) VALUES ('food','expense','Comida','comida',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a'),
               ('sav','Ahorro','savings','CLP','household','shared_full',1,'a');
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m','h','A',1,'a');
    INSERT INTO journal_entry (id,entry_date,kind,description,hlc,hlc_device)
        VALUES ('e','2026-11-07','regular','PAN',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b','chk','nov.csv','00','mapping','staged','2026-12-01',0,'');
    INSERT INTO import_row (id,batch_id,row_no,line_key,txn_date,description,amount_minor,currency_code,category_id,
            category_source,memo,decision,decided_by,matched_entry_id)
        VALUES ('r1','b',2,'k1','2026-11-07','PAN',-900,'CLP','food','user','nota','merge','user','e');
    INSERT INTO import_row (id,batch_id,row_no,description,amount_minor,currency_code,decision,decided_by,
            transfer_account_id,paired_row_id)
        VALUES ('r2','b',3,'TRASPASO',-500,'CLP','transfer','auto','sav','r1');
    INSERT INTO import_row_candidate (row_id,position,kind,entry_id,score) VALUES ('r1',0,'duplicate','e',90);
    INSERT INTO import_row_candidate (row_id,position,kind,staged_row_id) VALUES ('r2',0,'staged_row','r1');
    INSERT INTO import_row_share (row_id,position,member_id) VALUES ('r1',0,'m');
";

/// Every column that was there before.
const COPIED: &str = "
    SELECT json_array(id, batch_id, row_no, raw_json, line_key, source_category, sheet_part, txn_date,
        description, edited_description, amount_minor, currency_code, account_id, category_id,
        category_source, rule_id, memo, status, installment_no, installment_total, first_due_month,
        cash_price_minor, interest_category_id, suggested_payee_id, confidence, decision,
        pending_reason, decided_by, matched_entry_id, transfer_account_id, paired_row_id,
        installment_id, recurring_rule_id, share_mode, is_share_edited, issues_json)
    FROM import_row WHERE id = 'full'";

fn migrated() -> Store {
    let s = before();
    s.connection().execute_batch(ROWS).unwrap();
    after(s)
}

fn after(mut s: Store) -> Store {
    s.migrate().unwrap();
    s
}

/// A database of the schema just before the migration.
fn before() -> Store {
    let version = MIGRATIONS
        .iter()
        .position(|(name, _)| name.ends_with("review"))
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
    s
}

fn text(s: &Store, sql: &str) -> String {
    let c = s.connection();
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn a_review_survives_with_its_candidates_and_shares() {
    let s = migrated();
    let rows = text(
        &s,
        "SELECT group_concat(concat_ws('|', id, row_no, line_key, txn_date, description, amount_minor,
             category_id, category_source, memo, decision, decided_by, matched_entry_id,
             transfer_account_id, paired_row_id, seen_before, is_set_aside, is_flipped), ' / ')
         FROM (SELECT * FROM import_row ORDER BY row_no)",
    );
    assert_eq!(
        rows,
        "r1|2|k1|2026-11-07|PAN|-900|food|user|nota|merge|user|e|0|0 / \
         r2|3|TRASPASO|-500|transfer|auto|sav|r1|0|0"
    );
    let candidates = text(
        &s,
        "SELECT group_concat(concat_ws('|', row_id, kind, entry_id, staged_row_id, score,
             is_used_by_earlier), ' / ') FROM import_row_candidate",
    );
    assert_eq!(candidates, "r1|duplicate|e|90|0 / r2|staged_row|r1|0");
    assert_eq!(text(&s, "SELECT row_id FROM import_row_share"), "r1");
    assert_eq!(s.foreign_key_violations().unwrap(), 0);
}

/// Every column is filled with something of its own, so none can be lost or change places.
#[test]
fn every_column_of_a_row_is_copied_to_its_place() {
    let s = before();
    let c = s.connection();
    c.execute_batch(ROWS).unwrap();
    // What they point at isn't there: only the copy is looked at.
    c.pragma_update(None, "foreign_keys", false).unwrap();
    c.execute_batch(
        "INSERT INTO import_row (id, batch_id, row_no, raw_json, line_key, source_category,
             sheet_part, txn_date, description, edited_description, amount_minor, currency_code,
             account_id, category_id, category_source, rule_id, memo, status, installment_no,
             installment_total, first_due_month, cash_price_minor, interest_category_id,
             suggested_payee_id, confidence, decision, pending_reason, decided_by,
             matched_entry_id, transfer_account_id, paired_row_id, installment_id,
             recurring_rule_id, share_mode, is_share_edited, issues_json)
         VALUES ('full','b',9,'raw','key','name','expense','2026-11-08','text','edited',-7,'CLP',
             'acc','cat','rule','rul','memo','cleared',2,3,'2026-12',8,'int','pay','high','pending',
             'choose_match','user','ent','tra','r1','ins','rec','equal',1,'[1]');",
    )
    .unwrap();
    let old = text(&s, COPIED);
    assert!(!old.contains("null"), "{old}");
    let version: u32 = c
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    c.execute_batch(MIGRATIONS[version as usize].1).unwrap();
    assert_eq!(text(&s, COPIED), old);
}

#[test]
fn each_new_value_is_accepted_and_no_other() {
    let s = migrated();
    let c = s.connection();
    let does = |sql: &str| c.execute(sql, []).is_ok();
    let waits =
        "UPDATE import_row SET decision = 'pending', matched_entry_id = NULL, pending_reason";
    assert!(does(&format!("{waits} = 'maybe_payment' WHERE id = 'r1'")));
    assert!(!does(&format!("{waits} = 'maybe' WHERE id = 'r1'")));
    for (column, good, bad) in [
        ("seen_before", "'imported'", "'pending'"),
        ("is_set_aside", "1", "2"),
        ("is_flipped", "1", "2"),
    ] {
        assert!(does(&format!("UPDATE import_row SET {column} = {good}")));
        assert!(!does(&format!("UPDATE import_row SET {column} = {bad}")));
    }
    let candidate =
        "INSERT INTO import_row_candidate (row_id,position,entry_id,kind,not_convertible_reason)";
    assert!(does(&format!(
        "{candidate} VALUES ('r1',1,'e','not_convertible','shared')"
    )));
    assert!(does(&format!(
        "{candidate} VALUES ('r1',2,'e','whole_purchase',NULL)"
    )));
    // A reason goes with its kind, and each kind with its link.
    assert!(!does(&format!(
        "{candidate} VALUES ('r1',3,'e','not_convertible',NULL)"
    )));
    assert!(!does(&format!(
        "{candidate} VALUES ('r1',3,'e','duplicate','shared')"
    )));
    assert!(!does(&format!(
        "{candidate} VALUES ('r1',3,NULL,'whole_purchase',NULL)"
    )));
    let name = "INSERT INTO import_name (batch_id,source_name_key,applies_to,category_id)";
    assert!(does(&format!(
        "{name} VALUES ('b','super','charges','food')"
    )));
    assert!(!does(&format!(
        "{name} VALUES ('b','super','charges','food')"
    )));
    assert!(!does(&format!("{name} VALUES ('b','super','all','food')")));
}
