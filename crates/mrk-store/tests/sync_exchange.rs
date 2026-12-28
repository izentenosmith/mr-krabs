//! What a store sends to another Mac and takes from it: the rules that the acceptance tests of
//! `mr-krabs-core` don't reach through the app. Rows are synthetic.

use mrk_store::{Merged, Store, Visibility};
use mrk_sync::wire::{Payload, Row, Value};
use mrk_sync::{Batch, MAX_BATCH_ROWS, Position, SyncError};

const T0: u64 = 1_800_000_000_000;

/// Two accounts, one of them private, and a category. Nothing is logged yet.
const BASE: &str = "
    INSERT INTO household (id,name,base_currency_code,hlc,hlc_device) VALUES ('h','Casa','CLP',0,'seed');
    INSERT INTO member (id,household_id,display_name,hlc,hlc_device) VALUES ('m1','h','Ana',0,'seed');
    INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,hlc,hlc_device) VALUES
        ('open','Abierta','checking','CLP','personal','m1','shared_full',0,'seed'),
        ('closed','Cerrada','checking','CLP','personal','m1','private',0,'seed');
    INSERT INTO category (id,kind,name,name_key,hlc,hlc_device) VALUES ('food','expense','Comida','comida',0,'seed');
    INSERT INTO external_participant (id,name,hlc,hlc_device) VALUES ('friend','Amigo',0,'seed');
";

struct Mac {
    store: Store,
    device: String,
}

impl Mac {
    fn new(n: u8) -> Self {
        let mut store = Store::open_in_memory().unwrap();
        store.migrate().unwrap();
        store.connection().execute_batch(BASE).unwrap();
        let device = format!("d{n}");
        store
            .connection()
            .execute(
                "INSERT INTO device (id, name, is_local) VALUES (?1, 'local', 1)",
                [&device],
            )
            .unwrap();
        assert_eq!(store.ensure_local_device().unwrap(), device);
        store.set_now_ms(Some(T0));
        Self { store, device }
    }

    /// Runs `sql`, which writes the row `id` of `entity`, and logs it as this Mac's change.
    fn write(&self, entity: &str, id: &str, sql: &str) {
        let tx = self.store.connection().unchecked_transaction().unwrap();
        self.store
            .track(&tx, entity, id, Visibility::Household, |tx| {
                tx.execute_batch(sql)?;
                Ok(())
            })
            .unwrap();
        tx.commit().unwrap();
    }

    fn entry(&self, id: &str) {
        self.write(
            "journal_entry",
            id,
            &format!(
                "INSERT INTO journal_entry (id,entry_date,description,hlc,hlc_device) \
                 VALUES ('{id}','2026-11-05','pan',0,'')"
            ),
        );
    }

    fn leg(&self, id: &str, entry: &str, account: Option<&str>, amount: i64) {
        let (leg, target, status) = match account {
            Some(a) => ("account", format!("'{a}',NULL"), "'cleared'"),
            None => ("category", "NULL,'food'".to_owned(), "NULL"),
        };
        self.write(
            "posting",
            id,
            &format!(
                "INSERT INTO posting (id,entry_id,leg,account_id,category_id,amount_minor,\
                 currency_code,status,hlc,hlc_device) \
                 VALUES ('{id}','{entry}','{leg}',{target},{amount},'CLP',{status},0,'')"
            ),
        );
    }

    /// An expense of 1.000 on `account`, with postings `{id}-a` and `{id}-c`.
    fn expense(&self, id: &str, account: &str) {
        self.entry(id);
        self.leg(&format!("{id}-a"), id, Some(account), -1_000);
        self.leg(&format!("{id}-c"), id, None, 1_000);
    }

    fn set(&self, entity: &str, id: &str, set: &str) {
        self.write(
            entity,
            id,
            &format!("UPDATE {entity} SET {set} WHERE id = '{id}'"),
        );
    }

    fn batch(&self, to: &Mac) -> Option<Batch> {
        self.store
            .next_batch(&to.device, "h", to.store.held().unwrap(), MAX_BATCH_ROWS)
            .unwrap()
    }

    fn payload(&self, to: &Mac) -> Payload {
        let batch = self.batch(to).expect("something to send");
        Payload::decode(&batch.bytes, self.store.schema_version().unwrap()).unwrap()
    }

    fn merge(&self, payload: &Payload) -> Result<Merged, SyncError> {
        self.store.write(|w| w.merge(payload))
    }

    fn text(&self, sql: &str) -> String {
        self.store
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    fn int(&self, sql: &str) -> i64 {
        self.store
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
}

fn pair() -> (Mac, Mac) {
    (Mac::new(1), Mac::new(2))
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

fn row<'a>(payload: &'a mut Payload, id: &str) -> &'a mut Row {
    payload
        .groups
        .iter_mut()
        .flat_map(|g| &mut g.rows)
        .chain(&mut payload.catalogue)
        .find(|r| r.id == id)
        .unwrap()
}

#[test]
fn a_merge_logs_one_row_per_change_of_the_author_and_holds_it() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.set("journal_entry", "e", "memo = 'nota'");
    let merged = b.merge(&a.payload(&b)).unwrap();
    assert_eq!(
        merged,
        Merged {
            changed: 3,
            entries: vec!["e".into()]
        }
    );
    let log = "SELECT group_concat(entity || ' ' || entity_id || ' ' || hlc || ' ' || device_id \
               || ' ' || op || ' ' || visibility, char(10)) \
               FROM (SELECT * FROM change_log ORDER BY hlc)";
    assert_eq!(b.text(log), a.text(log));
    // The note was written twice: only the change that gave it its value has it.
    let note = "SELECT group_concat(fields_json ->> '$.memo.new', '|') FROM change_log \
                WHERE entity = 'journal_entry'";
    assert_eq!(
        (a.text(note), b.text(note)),
        ("|nota".into(), "nota".into())
    );
    let last = a.int("SELECT max(hlc) FROM change_log");
    assert_eq!(b.int("SELECT max_hlc FROM peer_state"), last);
    assert_eq!(b.int("SELECT hlc FROM journal_entry"), last);
    // This Mac's next change comes after what it took.
    b.set("journal_entry", "e", "description = 'queso'");
    assert!(b.int("SELECT hlc FROM journal_entry") > last);
}

/// The sender's columns that never travel stay as they are here.
#[test]
fn a_withheld_column_is_neither_sent_nor_touched_nor_hinted_at() {
    let (a, b) = pair();
    a.set("account", "open", "name = 'Diaria'");
    b.merge(&a.payload(&b)).unwrap();
    b.set("account", "open", "usual_split_json = '{}'");
    a.set(
        "account",
        "open",
        "linked_account_id = NULL, usual_split_json = '[]'",
    );
    let hidden = a.int("SELECT max(hlc) FROM change_log");
    assert_eq!(a.batch(&b), None);
    a.set("account", "open", "name = 'Otra'");
    let payload = a.payload(&b);
    let fields = &payload.catalogue[0].fields;
    assert!(!fields.contains_key("usual_split_json") && !fields.contains_key("linked_account_id"));
    let bytes = payload.encode().unwrap();
    assert!(
        !String::from_utf8(bytes)
            .unwrap()
            .contains(&hidden.to_string())
    );
    b.merge(&payload).unwrap();
    let kept = "SELECT name || usual_split_json FROM account WHERE id = 'open'";
    assert_eq!(b.text(kept), "Otra{}");
}

/// Its postings are deleted with it, so none is live to say where it was.
#[test]
fn a_deleted_private_entry_is_not_announced() {
    let (a, b) = pair();
    a.expense("e", "closed");
    for (entity, id) in [
        ("posting", "e-a"),
        ("posting", "e-c"),
        ("journal_entry", "e"),
    ] {
        a.set(entity, id, "deleted = 1");
    }
    assert_eq!(a.batch(&b), None);
    a.expense("f", "open");
    for (entity, id) in [
        ("posting", "f-a"),
        ("posting", "f-c"),
        ("journal_entry", "f"),
    ] {
        a.set(entity, id, "deleted = 1");
    }
    assert_eq!(ids(&a.payload(&b).groups[0].rows), ["f", "f-a", "f-c"]);
}

#[test]
fn a_dead_part_that_points_at_something_private_is_left_out() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.leg("e-old", "e", Some("closed"), -1_000);
    a.write(
        "entry_share",
        "s",
        "INSERT INTO entry_share (id,entry_id,participant_id,amount_minor,currency_code,hlc,hlc_device) \
         VALUES ('s','e','friend',500,'CLP',0,'')",
    );
    assert_eq!(a.batch(&b), None, "while they are live, nothing of it goes");
    a.set("posting", "e-old", "deleted = 1");
    a.set("entry_share", "s", "deleted = 1");
    assert_eq!(ids(&a.payload(&b).groups[0].rows), ["e", "e-a", "e-c"]);
}

#[test]
fn entries_that_later_slices_send_are_not_sent() {
    let (a, b) = pair();
    a.expense("reconciled", "open");
    a.store
        .connection()
        .execute_batch(
            "PRAGMA foreign_keys = OFF; \
             UPDATE posting SET status = 'reconciled', reconciliation_id = 'r' \
             WHERE id = 'reconciled-a'; PRAGMA foreign_keys = ON;",
        )
        .unwrap();
    assert_eq!(a.batch(&b), None);
    a.expense("cuotas", "open");
    a.store
        .connection()
        .execute_batch(
            "PRAGMA foreign_keys = OFF; \
             UPDATE journal_entry SET kind = 'installment_purchase', installment_plan_id = 'p' \
             WHERE id = 'cuotas'; PRAGMA foreign_keys = ON;",
        )
        .unwrap();
    assert_eq!(a.batch(&b), None);
    a.expense("plain", "open");
    assert_eq!(a.payload(&b).groups.len(), 1);
}

#[test]
fn a_part_may_not_move_from_one_entry_to_another() {
    let (a, b) = pair();
    b.expense("mine", "closed");
    a.expense("e", "open");
    let mut payload = a.payload(&b);
    row(&mut payload, "e-a").id = "mine-a".into();
    assert_eq!(b.merge(&payload), Err(SyncError::Malformed));
    assert_eq!(
        b.int("SELECT count(*) FROM posting WHERE entry_id = 'mine'"),
        2
    );
}

#[test]
fn a_group_is_one_entry_with_its_own_parts_or_one_row() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.expense("f", "open");
    let good = a.payload(&b);
    let mut mixed = good.clone();
    let stray = mixed.groups[1].rows.pop().unwrap();
    mixed.groups[0].rows.push(stray);
    let mut headless = good.clone();
    headless.groups[0].rows.remove(0);
    let mut empty = good.clone();
    empty.groups[0].rows.clear();
    let mut in_catalogue = good.clone();
    let rows = in_catalogue.groups.remove(0).rows;
    in_catalogue.catalogue.extend(rows);
    for wrong in [mixed, headless, empty, in_catalogue] {
        assert_eq!(b.merge(&wrong), Err(SyncError::Malformed));
    }
    assert_eq!(b.int("SELECT count(*) FROM journal_entry"), 0);
    assert_eq!(b.merge(&good).unwrap().changed, 6);
}

#[test]
fn values_a_column_cannot_hold_are_malformed() {
    let (a, b) = pair();
    a.expense("e", "open");
    let good = a.payload(&b);
    for (id, field, value) in [
        ("e", "description", Value::Int(7)),
        ("e", "description", Value::Null),
        ("e-a", "amount_minor", Value::Text("1000".into())),
        ("e-a", "amount_minor", Value::Int(0)),
        ("e-a", "account_id", Value::Text("nowhere".into())),
        ("e", "entry_date", Value::Text("ayer".into())),
        ("e", "deleted", Value::Int(2)),
    ] {
        let mut wrong = good.clone();
        row(&mut wrong, id).fields.get_mut(field).unwrap().value = value.clone();
        let refused = b.merge(&wrong);
        assert_eq!(refused, Err(SyncError::Malformed), "{field} = {value:?}");
    }
    let mut short = good.clone();
    row(&mut short, "e").fields.remove("memo");
    assert_eq!(b.merge(&short), Err(SyncError::Malformed));
}

/// Each Mac's change is right; together they break a rule. Nobody sent a wrong batch.
#[test]
fn two_right_changes_that_do_not_fit_together_are_not_the_senders_fault() {
    let (a, b) = pair();
    for mac in [&a, &b] {
        mac.store
            .connection()
            .execute_batch("UPDATE account SET kind = 'credit_card' WHERE id = 'open'")
            .unwrap();
    }
    a.set("account", "open", "kind = 'checking'");
    b.set("account", "open", "due_day = 5");
    assert_eq!(b.merge(&a.payload(&b)), Err(SyncError::Storage));
}

#[test]
fn a_household_that_is_not_the_batchs_is_malformed() {
    let (a, b) = pair();
    a.set("household", "h", "name = 'Hogar'");
    let mut payload = a.payload(&b);
    row(&mut payload, "h").id = "other".into();
    assert_eq!(b.merge(&payload), Err(SyncError::Malformed));
}

#[test]
fn the_position_counter_moves_with_the_log_and_passes_to_the_next_store() {
    use std::sync::atomic::Ordering::SeqCst;
    let (a, b) = pair();
    let counter = b.store.position_counter();
    let mut last = counter.load(SeqCst);
    let mut moved = |what: &str| {
        let now = counter.load(SeqCst);
        assert_ne!(now, last, "{what}");
        last = now;
    };
    b.set("category", "food", "icon = 'x'");
    moved("a change");
    a.expense("e", "open");
    b.merge(&a.payload(&b)).unwrap();
    moved("a merge");
    let mut next = Mac::new(3);
    next.store.continue_from(&b.store);
    moved("another store in its place");
    next.set("category", "food", "icon = 'y'");
    moved("a change there");
    assert_eq!(a.batch(&b), None);
}

/// `a` makes two expenses and then `later`, and `b` gets only the first batch: one expense, and
/// `later` with it, because the household, accounts and categories go ahead.
fn cut_after_one_batch(later: impl FnOnce(&Mac)) -> (Mac, Mac, Mac) {
    let (a, b, c) = (Mac::new(1), Mac::new(2), Mac::new(3));
    a.expense("e", "open");
    a.expense("f", "open");
    later(&a);
    let batch = a
        .store
        .next_batch(&b.device, "h", b.store.held().unwrap(), 1)
        .unwrap()
        .unwrap();
    assert_eq!(batch.remaining, 3);
    let schema = a.store.schema_version().unwrap();
    b.merge(&Payload::decode(&batch.bytes, schema).unwrap())
        .unwrap();
    (a, b, c)
}

/// The second Mac has the later change without the expense before it, and must not tell the third
/// that it is up to date with the first.
#[test]
fn a_relay_claims_no_more_than_it_holds() {
    let (a, b, c) = cut_after_one_batch(|a| a.set("household", "h", "name = 'Hogar'"));
    assert_eq!(b.text("SELECT name FROM household"), "Hogar");
    c.merge(&b.payload(&c)).unwrap();
    assert_eq!(c.store.held().unwrap(), b.store.held().unwrap());
    assert_eq!(b.batch(&c), None, "what it can't claim is not sent forever");
    c.merge(&a.payload(&c)).unwrap();
    assert_eq!(c.int("SELECT count(*) FROM journal_entry"), 2);
}

#[test]
fn a_relay_still_sends_the_account_its_own_entry_needs() {
    let (a, b, c) = cut_after_one_batch(|a| {
        a.write(
            "account",
            "new",
            "INSERT INTO account (id,name,kind,currency_code,scope,owner_member_id,visibility,\
             hlc,hlc_device) \
             VALUES ('new','Nueva','checking','CLP','personal','m1','shared_full',0,'')",
        );
    });
    b.expense("g", "new");
    c.merge(&b.payload(&c)).unwrap();
    assert_eq!(c.text("SELECT name FROM account WHERE id = 'new'"), "Nueva");
    c.merge(&a.payload(&c)).unwrap();
    assert_eq!(c.int("SELECT count(*) FROM journal_entry"), 3);
}

#[test]
fn a_position_never_goes_back() {
    let (a, b) = pair();
    a.expense("e", "open");
    let first = a.payload(&b);
    b.merge(&first).unwrap();
    a.expense("f", "open");
    b.merge(&a.payload(&b)).unwrap();
    let held = b.store.held().unwrap();
    assert_ne!(held, Position::default());
    assert_eq!(b.merge(&first).unwrap(), Merged::default());
    assert_eq!(b.store.held().unwrap(), held);
}
