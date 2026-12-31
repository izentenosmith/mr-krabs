//! What an undo reads, and what it leaves in the import's record (REQ-513).

use mrk_store::{CategoryMergeWrite, EntryStampRow, ImportPayment, Store, Visibility};

const ROWS: &str = r#"
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',1,'a');
    INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
        VALUES ('chk','Cuenta','checking','CLP','household','shared_full',1,'a');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device)
        VALUES ('was','expense','Uno','uno',1,'a'), ('into','expense','Dos','dos',1,'a');
    INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
        VALUES ('b1','chk','uno.csv','01','mapping','committed','2026-12-01',50,'a'),
               ('b2','chk','dos.csv','02','mapping','committed','2026-12-02',70,'a');
    INSERT INTO import_batch_local (batch_id,committed_hlc) VALUES ('b1',50),('b2',70);
    INSERT INTO journal_entry (id,entry_date,kind,description,import_batch_id,hlc,hlc_device,deleted)
        VALUES ('e1','2026-11-10','regular','Uno','b1',49,'a',0),
               ('e2','2026-11-11','regular','Dos','b1',60,'a',1);
    INSERT INTO posting (id,entry_id,leg,account_id,amount_minor,currency_code,status,hlc,hlc_device)
        VALUES ('p1','e1','account','chk',-5,'CLP','cleared',69,'a');
    INSERT INTO posting (id,entry_id,leg,category_id,amount_minor,currency_code,hlc,hlc_device)
        VALUES ('p2','e1','category','into',5,'CLP',49,'a');
    INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,old_json,new_json)
        VALUES ('b2',1,1,'posting','p1','updated','status','"pending"','"cleared"'),
               ('b2',2,2,'posting','gone','updated','category_id','"was"','null');
    INSERT INTO import_row (id,batch_id,row_no,currency_code,decision,matched_entry_id)
        VALUES ('r1','b1',1,'CLP','create','e1'), ('r2','b2',1,'CLP','merge','e1');
"#;

fn store() -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.migrate().unwrap();
    s.ensure_local_device().unwrap();
    s.connection().execute_batch(ROWS).unwrap();
    s
}
fn text(s: &Store, sql: &str) -> String {
    s.connection().query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn an_import_gives_what_it_created_and_who_wrote_it_last() {
    let s = store();
    let created = s.entries_of_import("b1").unwrap();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].id, "e1");
    let stamp = |hlc, import_hlc| EntryStampRow {
        entry_id: "e1".into(),
        hlc,
        import_hlc,
    };
    // The later import wrote p1, not the user.
    assert_eq!(
        s.entry_row_stamps(&["e1".into()]).unwrap(),
        [stamp(49, 0), stamp(49, 0), stamp(69, 70)]
    );
}

#[test]
fn only_a_later_import_that_is_not_undone_joined_a_transaction() {
    let s = store();
    let joined = |s: &Store, stamp| {
        let joins = s.later_joins(stamp, &["e1".into()]).unwrap();
        joins.into_iter().map(|j| j.file_name).collect::<Vec<_>>()
    };
    assert_eq!(joined(&s, 50), ["dos.csv"]);
    assert!(joined(&s, 70).is_empty());
    s.write(|w| w.revert_import_batch("b2", "2026-12-03T10:00:00Z", Visibility::Household))
        .unwrap();
    assert!(joined(&s, 50).is_empty());
}

#[test]
fn an_undone_import_keeps_the_privacy_of_its_record_and_moves_its_stamp() {
    let s = store();
    s.connection()
        .execute_batch(
            "INSERT INTO change_log (change_id,hlc,device_id,entity,entity_id,op,fields_json,visibility,applied_at)
             SELECT 'x', 50, id, 'import_batch', 'b1', 'upsert', '{}', 'household', '' FROM device LIMIT 1",
        )
        .unwrap();
    for (id, visibility) in [("b1", "household"), ("b2", "private")] {
        s.write(|w| w.revert_import_batch(id, "2026-12-03T10:00:00Z", Visibility::Household))
            .unwrap();
        let last =
            "SELECT entity_id || ' ' || visibility FROM change_log ORDER BY seq DESC LIMIT 1";
        assert_eq!(text(&s, last), format!("{id} {visibility}"));
        let stamp = s.import_stamp(id).unwrap().unwrap();
        assert!(stamp > 70);
        let row = format!("SELECT status || ' ' || hlc FROM import_batch WHERE id = '{id}'");
        assert_eq!(text(&s, &row), format!("reverted {stamp}"));
    }
}

#[test]
fn a_category_an_undo_may_give_back_is_in_use_and_follows_its_merge() {
    let mut s = store();
    assert_eq!(s.category_reference_count("was").unwrap(), 1);
    s.apply_category_merge(&CategoryMergeWrite {
        from: "was".into(),
        into: "into".into(),
        reparent: vec![],
        archive: vec![],
        move_budget_lines: vec![],
        sum_budget_lines: vec![],
        clear_suggestions: vec![],
    })
    .unwrap();
    let changes = s.import_changes("b2").unwrap();
    assert_eq!(changes[1].old_json, "\"into\"");
    // p2 and the change; once undone, only p2.
    assert_eq!(s.category_reference_count("into").unwrap(), 2);
    s.write(|w| w.revert_import_batch("b2", "2026-12-03T10:00:00Z", Visibility::Household))
        .unwrap();
    assert_eq!(s.category_reference_count("into").unwrap(), 1);
}

#[test]
fn the_payments_of_an_import_are_read_from_the_log() {
    let s = store();
    // What changed each time: e1 pays an item, gives it up, pays it again, and then another item
    // on the same date. e2 is deleted, and x is no transaction of the import.
    for (hlc, entry, fields) in [
        (
            10,
            "e1",
            r#"{"recurring_rule_id":{"new":"r"},"recurring_date":{"new":"2026-11-05"}}"#,
        ),
        (
            20,
            "e1",
            r#"{"recurring_rule_id":{"new":null},"recurring_date":{"new":null}}"#,
        ),
        (21, "e1", r#"{"recurring_rule_id":{"new":"r"}}"#),
        (22, "e1", r#"{"recurring_rule_id":{"new":null}}"#),
        (
            30,
            "e1",
            r#"{"recurring_rule_id":{"new":"r"},"recurring_date":{"new":"2026-11-05"}}"#,
        ),
        (31, "e1", r#"{"description":{"new":"Otro"}}"#),
        (40, "e1", r#"{"recurring_rule_id":{"new":"s"}}"#),
        (
            15,
            "e2",
            r#"{"recurring_rule_id":{"new":"r"},"recurring_date":{"new":"2026-12-05"}}"#,
        ),
        (
            16,
            "x",
            r#"{"recurring_rule_id":{"new":"r"},"recurring_date":{"new":"2027-01-05"}}"#,
        ),
    ] {
        s.connection()
            .execute(
                "INSERT INTO change_log (change_id,hlc,device_id,entity,entity_id,op,fields_json,visibility,applied_at)
                 SELECT ?1, ?1, id, 'journal_entry', ?2, 'upsert', ?3, 'household', '' FROM device LIMIT 1",
                (hlc, entry, fields),
            )
            .unwrap();
    }
    let paid = |rule_id: &str, date: &str, hlc| ImportPayment {
        rule_id: rule_id.into(),
        date: date.into(),
        hlc,
    };
    assert_eq!(
        s.payments_of_import("b1").unwrap(),
        [
            paid("r", "2026-11-05", 30),
            paid("r", "2026-12-05", 15),
            paid("s", "2026-11-05", 40),
        ]
    );
    assert!(s.payments_of_import("b2").unwrap().is_empty());
}

/// Ordered by when each was recorded, also one that was undone since (X-510).
#[test]
fn what_each_import_did_to_an_opening_balance_stays_after_its_undo() {
    let s = store();
    s.connection()
        .execute_batch(
            r#"INSERT INTO import_batch (id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
                   VALUES ('b3','chk','tres.csv','03','workbook','staged','2026-12-03',0,'');
               INSERT INTO import_batch_local (batch_id) VALUES ('b3');
               INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,old_json,new_json)
                   VALUES ('b1',1,1,'account','chk','updated','opening_minor','0','5'),
                          ('b1',2,1,'account','other','updated','opening_minor','0','6'),
                          ('b2',3,3,'account','chk','updated','opening_minor','5','7'),
                          ('b3',1,1,'account','chk','updated','opening_minor','7','9');
               INSERT INTO change_log (change_id,hlc,device_id,entity,entity_id,op,fields_json,visibility,applied_at)
                   SELECT b.id, b.hlc, d.id, 'import_batch', b.id, 'upsert', '{}', 'household', ''
                       FROM import_batch b, (SELECT id FROM device LIMIT 1) d WHERE b.id <> 'b3'"#,
        )
        .unwrap();
    s.write(|w| w.revert_import_batch("b1", "2026-12-03T10:00:00Z", Visibility::Household))
        .unwrap();
    let undone = s.import_stamp("b1").unwrap();
    let changes = s.opening_changes_of(&["chk".into()]).unwrap().into_iter();
    let changes = changes.map(|c| (c.batch_id, c.new_json, c.recorded_hlc, c.undone_hlc));
    assert_eq!(
        changes.collect::<Vec<_>>(),
        [
            ("b1".into(), "5".into(), 50, undone),
            ("b2".into(), "7".into(), 70, None),
        ]
    );
}

/// What can come back fixes an opening balance, and nothing of an undone import can.
#[test]
fn a_deleted_transaction_counts_unless_its_import_was_undone() {
    let s = store();
    let set = |sql: &str| s.connection().execute_batch(sql).unwrap();
    let counts = |except| s.account_has_transactions_outside("chk", except).unwrap();
    assert!(counts(None));
    assert!(!counts(Some("e1")));
    set("UPDATE journal_entry SET deleted = 1 WHERE id = 'e1'; UPDATE posting SET deleted = 1");
    assert!(counts(None));
    set("UPDATE import_batch SET status = 'reverted' WHERE id = 'b1'");
    assert!(!counts(None));
    // Its amount is still there, in the account's currency.
    assert!(s.account_has_postings_outside("chk", None).unwrap());
    // One that is there counts, whatever its import says.
    set("UPDATE journal_entry SET deleted = 0 WHERE id = 'e1'");
    assert!(counts(None));
    // One made by hand has no import to be undone.
    set("UPDATE journal_entry SET deleted = 1, import_batch_id = NULL WHERE id = 'e1'");
    assert!(counts(None));
}

/// Its undo takes back what it moved, so nobody else changes it before.
#[test]
fn an_opening_balance_that_a_standing_import_moved_is_fixed() {
    let s = store();
    let set = |sql: &str| s.connection().execute_batch(sql).unwrap();
    let is_fixed = |id| s.account_has_transactions_outside(id, None).unwrap();
    set(
        "INSERT INTO account (id,name,kind,currency_code,scope,visibility,hlc,hlc_device)
             VALUES ('other','Otra','checking','CLP','household','shared_full',1,'a')",
    );
    assert!(!is_fixed("other"));
    set(
        "INSERT INTO import_change (batch_id,seq,unit,entity,entity_id,op,field,old_json,new_json)
             VALUES ('b2',9,9,'account','other','updated','opening_minor','0','5')",
    );
    assert!(is_fixed("other"));
    set("UPDATE import_batch SET status = 'reverted' WHERE id = 'b2'");
    assert!(!is_fixed("other"));
}
