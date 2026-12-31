//! What a store sends to another Mac and takes from it: the rules that the acceptance tests of
//! `mr-krabs-core` don't reach through the app. Rows are synthetic.

use mrk_store::{Merged, Store, Visibility};
use mrk_sync::wire::{Payload, Row, Value};
use mrk_sync::{Batch, Hlc, MAX_BATCH_ROWS, Position, SyncError};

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
        self.batch_of(to, MAX_BATCH_ROWS)
    }

    fn batch_of(&self, to: &Mac, rows: usize) -> Option<Batch> {
        let held = to.store.held().unwrap();
        self.store
            .write(|w| self.store.next_batch(w, &to.device, "h", held, false, rows))
            .unwrap()
    }

    fn payload(&self, to: &Mac) -> Payload {
        let batch = self.batch(to).expect("something to send");
        Payload::decode(&batch.bytes, self.store.schema_version().unwrap()).unwrap()
    }

    /// Who sent it matters only to payments and members, which `mr-krabs-core` tests.
    fn merge(&self, payload: &Payload) -> Result<Merged, SyncError> {
        self.store.write(|w| w.merge(payload, "sender"))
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
    // A deletion is logged as one, with what was there before.
    a.set("journal_entry", "e", "deleted = 1");
    b.merge(&a.payload(&b)).unwrap();
    let deleted = "SELECT op || fields_json FROM change_log ORDER BY hlc DESC LIMIT 1";
    assert_eq!(b.text(deleted), a.text(deleted));
    assert!(b.text(deleted).starts_with("delete{"));
    let last = a.int("SELECT max(hlc) FROM change_log");
    // This Mac's next change comes after what it took.
    b.set("journal_entry", "e", "description = 'queso'");
    assert!(b.int("SELECT hlc FROM journal_entry") > last);
}

/// A link to an account the other may not see goes empty, and says nothing of when it was made.
#[test]
fn a_link_to_a_private_account_is_neither_sent_nor_touched_nor_hinted_at() {
    let (a, b) = pair();
    for mac in [&a, &b] {
        let card = "UPDATE account SET kind = 'credit_card'";
        mac.store.connection().execute_batch(card).unwrap();
    }
    a.set("account", "open", "name = 'Diaria'");
    b.merge(&a.payload(&b)).unwrap();
    a.set("account", "open", "linked_account_id = 'closed'");
    let hidden = a.int("SELECT max(hlc) FROM change_log");
    assert_eq!(a.batch(&b), None);
    a.set("account", "open", "name = 'Otra'");
    let payload = a.payload(&b);
    let link = &payload.catalogue[0].fields["linked_account_id"];
    assert_eq!((&link.value, &link.stamp), (&Value::Null, &None));
    let bytes = String::from_utf8(payload.encode().unwrap()).unwrap();
    assert!(!bytes.contains("closed") && !bytes.contains(&hidden.to_string()));
    b.set("account", "open", "linked_account_id = 'closed'");
    b.merge(&payload).unwrap();
    let kept = "SELECT name || linked_account_id FROM account WHERE id = 'open'";
    assert_eq!(b.text(kept), "Otraclosed");
}

/// An entry, its postings and its shares travel without their withheld columns, and a change of
/// nothing else is not even in what the sender says it has seen.
#[test]
fn the_withheld_columns_of_an_entry_are_not_sent_nor_hinted_at() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.write(
        "entry_share",
        "s",
        "INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,hlc_device) \
         VALUES ('s','e','m1',1000,'CLP',0,'')",
    );
    let shown = a.int("SELECT max(hlc) FROM change_log");
    a.set(
        "journal_entry",
        "e",
        "fingerprint = 'HUELLA', recurring_date = '2026-10-31'",
    );
    let hidden = a.int("SELECT max(hlc) FROM change_log");
    assert!(hidden > shown);
    let payload = a.payload(&b);
    let withheld = [
        "payee_id",
        "recurring_rule_id",
        "recurring_date",
        "import_batch_id",
        "fingerprint",
        "reconciliation_id",
    ];
    assert_eq!(ids(&payload.groups[0].rows), ["e", "e-a", "e-c", "s"]);
    for field in payload.rows().flat_map(|r| r.fields.keys()) {
        assert!(!withheld.contains(&field.as_str()), "{field}");
    }
    let bytes = String::from_utf8(payload.encode().unwrap()).unwrap();
    assert!(!bytes.contains("HUELLA") && !bytes.contains(&hidden.to_string()));
    b.merge(&payload).unwrap();
    assert_eq!(b.int("SELECT max(hlc) FROM change_log"), shown);
}

/// Whatever died first: of the part on the private account only its deletion goes.
#[test]
fn a_deleted_entry_is_announced_and_its_private_posting_says_only_that_it_died() {
    let entry = ("journal_entry", "e");
    let (account, category, old) = (("posting", "e-a"), ("posting", "e-c"), ("posting", "e-old"));
    for order in [
        [old, entry, account, category],
        [entry, account, category, old],
        [old, account, category, entry],
    ] {
        let (a, b) = pair();
        a.expense("e", "open");
        a.leg("e-old", "e", Some("closed"), SECRET);
        for (entity, id) in order {
            a.set(entity, id, "deleted = 1");
        }
        let payload = deletion(&a, &b, "e-old");
        assert_eq!(ids(&payload.groups[0].rows), ["e", "e-a", "e-c", "e-old"]);
    }
}

/// A shared expense is household data, whoever it is shared with.
#[test]
fn a_live_share_of_a_friend_goes_with_the_friend_it_names() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.write(
        "entry_share",
        "s",
        "INSERT INTO entry_share (id,entry_id,participant_id,amount_minor,currency_code,hlc,hlc_device) \
         VALUES ('s','e','friend',500,'CLP',0,'')",
    );
    let payload = a.payload(&b);
    assert_eq!(ids(&payload.groups[0].rows), ["e", "e-a", "e-c", "s"]);
    assert_eq!(ids(&payload.catalogue), ["friend"]);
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

/// An amount that no stamp or id holds by chance.
const SECRET: i64 = -987_654_321;

/// What `a` tells `b` of the deleted hidden part `id`: that it is deleted, and nothing else.
fn deletion(a: &Mac, b: &Mac, id: &str) -> Payload {
    let mut payload = a.payload(b);
    let bytes = String::from_utf8(payload.encode().unwrap()).unwrap();
    assert!(!bytes.contains("987654321"), "the amount is in the bytes");
    let part = row(&mut payload, id);
    let told: Vec<&str> = part
        .fields
        .iter()
        .filter(|(_, f)| f.stamp.is_some())
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(told, ["deleted"]);
    assert_eq!(part.fields["amount_minor"].value, Value::Null);
    assert_eq!(part.fields["currency_code"].value, Value::Null);
    payload
}

/// The second Mac has the part, although what it says it holds doesn't reach it.
#[test]
fn a_hidden_part_deleted_after_a_batch_cut_short_is_deleted_there() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.expense("f", "open");
    a.leg("e-x", "e", Some("closed"), SECRET);
    let cut = a.batch_of(&b, 1).unwrap();
    let schema = a.store.schema_version().unwrap();
    b.merge(&Payload::decode(&cut.bytes, schema).unwrap())
        .unwrap();
    let live = "SELECT count(*) FROM posting WHERE id = 'e-x' AND deleted = 0";
    assert_eq!(b.int(live), 1);
    let made = "SELECT hlc FROM field_clock WHERE entity_id = 'e-x' AND field = 'entry_id'";
    let made = Hlc::from_u64(a.int(made) as u64);
    let held = b.store.held().unwrap();
    assert!(held.iter().all(|(_, hlc)| hlc < made), "the case at hand");

    a.set("posting", "e-x", "deleted = 1");
    b.merge(&deletion(&a, &b, "e-x")).unwrap();
    assert_eq!(b.int(live), 0);
    let amount = "SELECT amount_minor FROM posting WHERE id = 'e-x'";
    assert_eq!(b.int(amount), SECRET, "it keeps what it knew");
    assert_eq!(a.batch(&b), None);
}

/// Its amount no longer goes, but the other Mac was told of that change while the part was live, and
/// must not take it for one that this Mac doesn't know.
#[test]
fn what_was_told_of_a_hidden_part_still_counts_as_seen_once_the_other_mac_deletes_it() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.leg("e-x", "e", Some("closed"), 1);
    // A payment, which either Mac can delete.
    a.set("journal_entry", "e", "kind = 'settlement'");
    a.set("posting", "e-x", &format!("amount_minor = {SECRET}"));
    let told = Hlc::from_u64(a.int("SELECT max(hlc) FROM change_log") as u64);
    b.merge(&a.payload(&b)).unwrap();
    b.set("posting", "e-x", "deleted = 1");
    a.merge(&b.payload(&a)).unwrap();

    let payload = deletion(&a, &Mac::new(3), "e-x");
    assert_eq!(payload.groups[0].seen.get(&a.device), Some(told));
}

#[test]
fn a_hidden_part_made_and_deleted_before_the_other_mac_had_it_leaves_nothing_there() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.leg("e-x", "e", Some("closed"), SECRET);
    a.set("posting", "e-x", "deleted = 1");
    // A payment between members, whole: it is known only by its deletion.
    a.entry("p");
    a.set("journal_entry", "p", "kind = 'settlement'");
    a.leg("p-x", "p", Some("closed"), SECRET);
    a.set("journal_entry", "p", "deleted = 1");
    a.set("posting", "p-x", "deleted = 1");
    let payload = deletion(&a, &b, "e-x");
    deletion(&a, &b, "p-x");
    for _ in 0..2 {
        b.merge(&payload).unwrap();
        assert_eq!(b.int("SELECT count(*) FROM posting"), 2);
        assert_eq!(b.text("SELECT group_concat(id) FROM journal_entry"), "e");
    }
    assert_eq!(a.batch(&b), None, "it isn't told again");

    // Restored, the payment it never had arrives whole.
    a.set("journal_entry", "p", "deleted = 0");
    a.set("posting", "p-x", "deleted = 0");
    b.merge(&a.payload(&b)).unwrap();
    let amount = "SELECT amount_minor FROM posting WHERE id = 'p-x' AND deleted = 0";
    assert_eq!(b.int(amount), SECRET);
}

#[test]
fn a_hidden_part_that_comes_back_to_life_arrives_with_its_amount() {
    for had_it in [true, false] {
        let (a, b) = pair();
        a.expense("e", "open");
        a.leg("e-x", "e", Some("closed"), SECRET);
        if had_it {
            b.merge(&a.payload(&b)).unwrap();
        }
        a.set("posting", "e-x", "deleted = 1");
        b.merge(&deletion(&a, &b, "e-x")).unwrap();
        a.set("posting", "e-x", "deleted = 0");
        b.merge(&a.payload(&b)).unwrap();
        let amount = "SELECT amount_minor FROM posting WHERE id = 'e-x' AND deleted = 0";
        assert_eq!(b.int(amount), SECRET, "had it: {had_it}");
        assert_eq!(b.text("SELECT leg FROM posting WHERE id = 'e-x'"), "hidden");
    }
}

#[test]
fn the_deletion_of_a_hidden_part_arrives_twice_and_changes_once() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.leg("e-x", "e", Some("closed"), SECRET);
    b.merge(&a.payload(&b)).unwrap();
    a.set("posting", "e-x", "deleted = 1");
    let payload = deletion(&a, &b, "e-x");
    assert_eq!(b.merge(&payload).unwrap().changed, 1);
    let logged = b.int("SELECT count(*) FROM change_log");
    assert_eq!(b.merge(&payload).unwrap().changed, 0);
    assert_eq!(b.int("SELECT count(*) FROM change_log"), logged);
}

#[test]
fn a_deleted_hidden_part_that_says_more_is_malformed() {
    let (a, b) = pair();
    a.expense("e", "open");
    a.leg("e-x", "e", Some("closed"), SECRET);
    a.set("posting", "e-x", "deleted = 1");
    let mut payload = deletion(&a, &b, "e-x");
    let fields = &mut row(&mut payload, "e-x").fields;
    fields.get_mut("amount_minor").unwrap().value = Value::Int(5);
    assert_eq!(b.merge(&payload), Err(SyncError::Malformed));
}

#[test]
fn a_reconciled_entry_is_not_sent() {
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
    // A row that goes by itself can't bring an entry's rows past the checks of an entry.
    a.write(
        "fx_rate",
        "r",
        "INSERT INTO fx_rate (id,base_code,quote_code,rate_date,rate,source,hlc,hlc_device) \
         VALUES ('r','USD','CLP','2026-11-05','950','manual',0,'')",
    );
    let rate = a.payload(&b).groups.pop().unwrap();
    assert_eq!(ids(&rate.rows), ["r"]);
    let mut followed = good.clone();
    followed.groups[0].rows.insert(0, rate.rows[0].clone());
    for wrong in [mixed, headless, empty, in_catalogue, followed] {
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

/// Also when this Mac has the row, as long as nothing here has a part in it.
#[test]
fn a_bad_value_for_a_row_this_mac_has_is_malformed_too() {
    let (a, b) = pair();
    a.set("account", "open", "is_archived = 1");
    let mut payload = a.payload(&b);
    let fields = &mut row(&mut payload, "open").fields;
    fields.get_mut("is_archived").unwrap().value = Value::Int(7);
    assert_eq!(b.merge(&payload), Err(SyncError::Malformed));
}

#[test]
fn a_household_or_a_member_that_is_deleted_is_malformed() {
    let (a, b) = pair();
    a.set("household", "h", "name = 'Hogar'");
    a.set("member", "m1", "display_name = 'Anita'");
    let good = a.payload(&b);
    for (id, renamed) in [("h", "name"), ("m1", "display_name")] {
        let mut wrong = good.clone();
        let fields = &mut row(&mut wrong, id).fields;
        let mut deleted = fields[renamed].clone();
        deleted.value = Value::Int(1);
        fields.insert("deleted".into(), deleted);
        assert_eq!(b.merge(&wrong), Err(SyncError::Malformed), "{id}");
    }
    assert_eq!(b.merge(&good).unwrap().changed, 2);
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
    next.store.set_now_ms(None);
    next.store.continue_from(&b.store);
    moved("another store in its place");
    next.set("category", "food", "icon = 'y'");
    moved("a change there");
    let written = next.int("SELECT max(hlc) FROM change_log");
    assert_eq!(Hlc::from_u64(written as u64).millis(), T0, "the test clock");
    assert_eq!(a.batch(&b), None);
}

/// `a` makes two expenses and then `later`, and `b` gets only the first batch: one expense, and
/// `later` with it, because the household, accounts and categories go ahead.
fn cut_after_one_batch(later: impl FnOnce(&Mac)) -> (Mac, Mac, Mac) {
    let (a, b, c) = (Mac::new(1), Mac::new(2), Mac::new(3));
    a.expense("e", "open");
    a.expense("f", "open");
    later(&a);
    let batch = a.batch_of(&b, 1).unwrap();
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

/// A batch may name this Mac's own changes in what it reaches; this Mac knows them itself.
#[test]
fn a_mac_keeps_no_position_of_itself() {
    let (a, b) = pair();
    a.expense("e", "open");
    let mut payload = a.payload(&b);
    payload.to.raise(&b.device, Hlc::new(T0, 9));
    b.merge(&payload).unwrap();
    assert_eq!(b.int("SELECT count(*) FROM peer_state"), 1);
    assert_eq!(b.store.held().unwrap().get(&b.device), None);
}

#[test]
fn a_change_is_stamped_with_the_time_of_this_mac() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    };
    let mut mac = Mac::new(1);
    mac.store.set_now_ms(None);
    let before = now();
    mac.set("category", "food", "icon = 'x'");
    let after = now();
    let stamp = Hlc::from_u64(mac.int("SELECT max(hlc) FROM change_log") as u64);
    assert!((before..=after).contains(&stamp.millis()), "{stamp:?}");
}

/// The first batches of a Mac that has nothing, each of at most `rows` rows in its groups.
fn join(from: &Mac, to: &Mac, rows: usize) -> Option<Batch> {
    let held = to.store.held().unwrap();
    from.store
        .write(|w| from.store.next_batch(w, &to.device, "h", held, true, rows))
        .unwrap()
}

fn may_have(mac: &Mac, peer: &Mac, ids: &[(&str, &str)]) -> Vec<bool> {
    let ask = |(entity, id): &(&str, &str)| mac.store.may_have(&peer.device, entity, id).unwrap();
    ids.iter().map(ask).collect()
}

/// N-724. Of a Mac that joined with nothing, what isn't in the record was never sent.
#[test]
fn what_was_sent_to_a_mac_that_joined_is_known_row_by_row() {
    let (a, b) = pair();
    let third = Mac::new(3);
    a.expense("e1", "open");
    a.expense("e2", "open");
    let rows = [
        ("account", "open"),
        ("journal_entry", "e1"),
        ("posting", "e1-a"),
        ("posting", "e1-c"),
        ("journal_entry", "e2"),
        ("posting", "e2-a"),
        ("account", "closed"),
    ];
    let first = join(&a, &b, 1).unwrap();
    assert_eq!(first.remaining, 3);
    let sent = [true, true, true, true, false, false, false];
    assert_eq!(may_have(&a, &b, &rows), sent);
    // Asked again, as when the batch was lost: the record changes nothing of what goes.
    assert_eq!(join(&a, &b, 1).unwrap(), first);
    assert_eq!(may_have(&a, &b, &rows), sent);
    // Nothing is known of another Mac.
    assert_eq!(may_have(&a, &third, &rows), [true; 7]);
}

/// After a restore or a new pairing the other Mac has the household, and nobody knows how much.
#[test]
fn no_record_says_nothing_of_a_mac_that_had_the_household() {
    let (a, b) = pair();
    a.expense("e1", "open");
    a.batch(&b).unwrap();
    a.expense("e2", "open");
    assert_eq!(
        may_have(&a, &b, &[("journal_entry", "e1"), ("journal_entry", "e2")]),
        [true, true]
    );
}

#[test]
fn a_mac_has_what_it_made() {
    let (a, b) = pair();
    join(&a, &b, MAX_BATCH_ROWS).unwrap();
    b.expense("theirs", "open");
    a.expense("mine", "open");
    a.merge(&b.payload(&a)).unwrap();
    a.set("journal_entry", "theirs", "description = 'queso'");
    assert_eq!(
        may_have(
            &a,
            &b,
            &[("journal_entry", "theirs"), ("journal_entry", "mine")]
        ),
        [true, false]
    );
}

#[test]
fn a_hidden_part_that_goes_as_a_deletion_only_was_not_sent() {
    let (a, b) = pair();
    a.expense("e", "closed");
    a.leg("gone", "e", Some("closed"), -500);
    a.set("posting", "gone", "deleted = 1");
    a.write(
        "entry_share",
        "s",
        "INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,hlc_device) \
         VALUES ('s','e','m1',1000,'CLP',0,'')",
    );
    join(&a, &b, MAX_BATCH_ROWS).unwrap();
    let rows = [
        ("posting", "e-a"),
        ("entry_share", "s"),
        ("posting", "gone"),
    ];
    assert_eq!(may_have(&a, &b, &rows), [true, true, false]);
}

/// The contract: the same `peer_state` gives the same bytes. The first call writes the record that
/// the second one reads, whether the deleted rows had been sent before or not.
#[test]
fn a_batch_with_deletions_is_the_same_once_the_record_is_written() {
    let (a, b) = pair();
    let share = |id: &str, entry: &str| {
        a.write(
            "entry_share",
            id,
            &format!(
                "INSERT INTO entry_share (id,entry_id,member_id,amount_minor,currency_code,hlc,\
                 hlc_device) VALUES ('{id}','{entry}','m1',1000,'CLP',0,'')"
            ),
        );
    };
    let count = || a.int("SELECT count(*) FROM sync_sent");
    let delete = |entry: &str| a.set("journal_entry", entry, "deleted = 1");

    a.expense("seen", "open");
    a.expense("never", "open");
    delete("never");
    a.expense("hidden", "closed");
    share("s1", "hidden");
    a.leg("gone", "hidden", Some("closed"), -500);
    a.set("posting", "gone", "deleted = 1");
    assert_eq!(count(), 0);
    let first = join(&a, &b, MAX_BATCH_ROWS).unwrap();
    assert!(count() > 0, "the first call writes it");
    assert_eq!(join(&a, &b, MAX_BATCH_ROWS).unwrap(), first);
    let version = a.store.schema_version().unwrap();
    b.merge(&Payload::decode(&first.bytes, version).unwrap())
        .unwrap();

    // Later, one that was sent and one that never was.
    delete("seen");
    a.expense("new", "closed");
    share("s2", "new");
    delete("new");
    a.expense("alive", "open");
    let before = count();
    let next = a.batch(&b).unwrap();
    assert!(count() > before, "and so does this one");
    assert_eq!(a.batch(&b).unwrap(), next);
    let sent = Payload::decode(&next.bytes, version).unwrap();
    let entries: Vec<&str> = sent.groups.iter().map(|g| g.rows[0].id.as_str()).collect();
    for entry in ["seen", "new", "alive"] {
        assert!(
            entries.contains(&entry),
            "{entry} is in the batch: {entries:?}"
        );
    }
}

#[test]
fn what_was_sent_is_forgotten_with_the_mac_or_with_every_pairing() {
    let (a, b) = pair();
    let third = Mac::new(3);
    for mac in [&b, &third] {
        join(&a, mac, MAX_BATCH_ROWS).unwrap();
    }
    a.expense("e", "open");
    let unsent = [("journal_entry", "e")];
    let held = a.store.held().unwrap();
    let known = |mac: &Mac| may_have(&a, mac, &unsent) == [false];
    assert_eq!((known(&b), known(&third)), (true, true));

    let run = |f: &dyn Fn(&mrk_store::Write<'_>) -> mrk_store::Result<()>| {
        a.store.write::<_, mrk_store::StoreError>(|w| f(w)).unwrap();
    };
    run(&|w| w.delete_other_device(&b.device));
    assert_eq!((known(&b), known(&third)), (false, true));
    let of = |mac: &Mac| {
        a.int(&format!(
            "SELECT count(*) FROM sync_sent WHERE device_id = '{}'",
            mac.device
        ))
    };
    assert_eq!(of(&b), 0);
    assert!(of(&third) > 0);

    run(&|w| w.revoke_other_devices("2026-12-31T00:00:00Z"));
    assert_eq!((known(&third), of(&third)), (false, 0));
    assert_eq!(a.store.held().unwrap(), held);
}
