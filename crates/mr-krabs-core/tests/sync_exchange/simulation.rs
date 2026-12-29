//! Random edits on two or three copies, exchanged by a bad network: batches repeated, late,
//! reordered, dropped and cut. After a last full exchange every table that travels must be equal.
//!
//! A failing case prints its steps and is kept beside this file by proptest, which runs it first
//! from then on; stamps and device ids are fixed, so it fails the same way again.
//!
//! Three copies run without knowing whose the others are, so they don't prove who may see what: only
//! the runs with two do.
//!
//! Left out by name, each with the slice that adds it:
//! - the money side of one entry changed on two copies, and a delete against it (6): only the
//!   copy that made an entry changes its money, deletes it or restores it;
//! - equal names and keys, moved and deleted categories (8): names, budget months and rate dates
//!   are each copy's own;
//! - a change of an account's visibility, and an entry moved to an account that is not fully
//!   shared (5);
//! - the type of an entry changed on one copy and its category on another (6): an entry gets one
//!   or the other;
//! - the currency of an account changed while another copy posts to it: only an account that
//!   nothing else posts to changes it.
//!
//! It also can't produce these, so its passing says nothing about them:
//! - with three copies, before a third Mac is allowed (DEC-730): one in the middle that keeps back
//!   an entry it got, or passes on one that its author has hidden since;
//! - with three copies, by the owner's ruling and only until then (DEC-754): a friend's part deleted,
//!   by itself or with its entry, after a batch had it, which a copy that never had it doesn't
//!   pass on; and the type or currency of an account changed on the second or the third, which are
//!   one person's and don't know it, so each would keep its own. Two copies do both;
//! - with three copies, changes of money made in turn by two that reach the third from the last
//!   one (6);
//! - an account's scope or owner, a card's limit or section, and an opening balance for an account
//!   that another copy made (5, 6, 8);
//! - imports, recurring items and settling up (5, 10);
//! - currency exchanges, an entry moved between two shared accounts, another copy's change of a
//!   transfer or an income, a change of a member or of the household's name, and a budget line
//!   deleted;
//! - a backup restored or a database put back (11).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use mrk_sync::{Batch, SyncEngine};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

use mr_krabs_core::seed::seed_id;

use super::mac::{Mac, couple, food, pair, push};

/// Few rows in a batch, so that most exchanges take several.
const BATCH_ROWS: usize = 12;

/// Later slices add their operations here and to [`World::edit`].
#[derive(Clone, Debug)]
enum Edit {
    Account,
    RenameAccount(Index),
    ArchiveAccount(Index),
    ChangeKind {
        account: Index,
        kind: Index,
    },
    /// Of the copy's own account that has nothing but an opening balance.
    ChangeCurrency {
        amount: u32,
        usd: bool,
    },
    Category,
    RenameCategory(Index),
    ArchiveCategory(Index),
    Spend {
        split: bool,
        amount: u32,
    },
    /// With somebody who is not in the household: the others get what is owed as a hidden part.
    SpendWithFriend {
        amount: u32,
    },
    AddFriend(Index),
    DropFriend(Index),
    Transfer {
        amount: u32,
    },
    /// An expense, an income or a transfer becomes any of the three.
    Retype {
        entry: Index,
        amount: u32,
        to: Index,
    },
    ChangeMoney {
        entry: Index,
        amount: u32,
        split: bool,
    },
    Describe {
        entry: Index,
        text: u8,
    },
    Remark {
        entry: Index,
        text: u8,
    },
    Redate {
        entry: Index,
        day: u8,
    },
    Recategorize {
        entry: Index,
        category: Index,
    },
    Delete(Index),
    Restore(Index),
    Budget {
        month: u8,
        amount: u32,
    },
    ChangeBudget {
        line: Index,
        amount: u32,
    },
    Rate {
        day: u8,
        value: u16,
    },
    DeleteRate(Index),
    BudgetMode(bool),
    /// On an account the other copies must never hear of.
    Private {
        amount: u32,
    },
}

/// What happens to the next batch of an exchange.
#[derive(Clone, Copy, Debug)]
enum Delivery {
    Applied,
    AppliedTwice,
    /// Lost on the way; the exchange goes on from the old receipt.
    Dropped,
    /// Before it, an old one of the same direction arrives again.
    AfterOld(Index),
    /// One made for what a third copy holds arrives in its place, usually past a gap.
    ForAnother,
}

#[derive(Clone, Debug)]
enum Step {
    Edit {
        on: Index,
        edit: Edit,
    },
    /// One copy's clock moves on, so the copies' clocks drift apart.
    Wait {
        on: Index,
        seconds: u16,
    },
    /// One direction, cut when the deliveries run out.
    Exchange {
        from: Index,
        to: Index,
        deliveries: Vec<Delivery>,
    },
}

fn edits() -> impl Strategy<Value = Edit> {
    let at = any::<Index>;
    let amount = || 1..5_000_000_u32;
    prop_oneof![
        1 => Just(Edit::Account),
        1 => at().prop_map(Edit::RenameAccount),
        1 => at().prop_map(Edit::ArchiveAccount),
        1 => (at(), at()).prop_map(|(account, kind)| Edit::ChangeKind { account, kind }),
        1 => (amount(), any::<bool>())
            .prop_map(|(amount, usd)| Edit::ChangeCurrency { amount, usd }),
        1 => Just(Edit::Category),
        2 => at().prop_map(Edit::RenameCategory),
        1 => at().prop_map(Edit::ArchiveCategory),
        5 => (any::<bool>(), amount()).prop_map(|(split, amount)| Edit::Spend { split, amount }),
        2 => amount().prop_map(|amount| Edit::SpendWithFriend { amount }),
        1 => at().prop_map(Edit::AddFriend),
        3 => at().prop_map(Edit::DropFriend),
        1 => amount().prop_map(|amount| Edit::Transfer { amount }),
        2 => (at(), amount(), at())
            .prop_map(|(entry, amount, to)| Edit::Retype { entry, amount, to }),
        3 => (at(), amount(), any::<bool>())
            .prop_map(|(entry, amount, split)| Edit::ChangeMoney { entry, amount, split }),
        3 => (at(), any::<u8>()).prop_map(|(entry, text)| Edit::Describe { entry, text }),
        2 => (at(), any::<u8>()).prop_map(|(entry, text)| Edit::Remark { entry, text }),
        2 => (at(), 1..29_u8).prop_map(|(entry, day)| Edit::Redate { entry, day }),
        2 => (at(), at()).prop_map(|(entry, category)| Edit::Recategorize { entry, category }),
        2 => at().prop_map(Edit::Delete),
        1 => at().prop_map(Edit::Restore),
        1 => (1..13_u8, amount()).prop_map(|(month, amount)| Edit::Budget { month, amount }),
        1 => (at(), amount()).prop_map(|(line, amount)| Edit::ChangeBudget { line, amount }),
        1 => (1..29_u8, 1..2_000_u16).prop_map(|(day, value)| Edit::Rate { day, value }),
        1 => at().prop_map(Edit::DeleteRate),
        1 => any::<bool>().prop_map(Edit::BudgetMode),
        1 => amount().prop_map(|amount| Edit::Private { amount }),
    ]
}

fn deliveries() -> impl Strategy<Value = Delivery> {
    prop_oneof![
        4 => Just(Delivery::Applied),
        1 => Just(Delivery::AppliedTwice),
        1 => Just(Delivery::Dropped),
        1 => any::<Index>().prop_map(Delivery::AfterOld),
        1 => Just(Delivery::ForAnother),
    ]
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let at = any::<Index>;
    let step = prop_oneof![
        8 => (at(), edits()).prop_map(|(on, edit)| Step::Edit { on, edit }),
        2 => (at(), 0..600_u16).prop_map(|(on, seconds)| Step::Wait { on, seconds }),
        3 => (at(), at(), prop::collection::vec(deliveries(), 1..6))
            .prop_map(|(from, to, deliveries)| Step::Exchange { from, to, deliveries }),
    ];
    prop::collection::vec(step, 1..60)
}

struct World {
    macs: Vec<Mac>,
    /// Each copy's own open account and private one.
    accounts: Vec<(String, String)>,
    /// Batches ever made, by (from, to).
    made: Vec<Vec<Batch>>,
    /// Makes every name of the run its own.
    names: u32,
    /// Each copy's own account whose currency changes.
    coins: Vec<String>,
    retyped: BTreeSet<String>,
    recategorized: BTreeSet<String>,
}

/// Per kind of edit, how many were asked for and how many changed something.
type Tally = BTreeMap<String, (u32, u32)>;

/// Accounts that take new entries.
const ACCOUNTS: &str = "SELECT id FROM account WHERE deleted = 0 AND visibility = 'shared_full' \
     AND scope = 'personal' AND name NOT LIKE 'Moneda%' ORDER BY id";

impl World {
    /// `test` names the folders, which no other test may share.
    fn new(test: &str, copies: usize) -> Self {
        let (a, b) = couple(test);
        let mut macs = vec![a, b];
        if copies == 3 {
            let c = Mac::new(test, 3);
            pair(&macs[0], &c);
            pair(&macs[1], &c);
            push(&macs[0], &c);
            super::link_partner(&macs[0], &c);
            macs.push(c);
        }
        // M8 also tells each Mac whose the others are. With three, two are one person's, and what
        // the first keeps to itself would never reach the other of the two (docs/05).
        if let [a, b] = macs.as_slice() {
            for (mac, other) in [(a, b), (b, a)] {
                mac.exec(&format!(
                    "UPDATE device SET member_id = '{}' WHERE is_local = 0",
                    other.me()
                ));
            }
        }
        let macs: Vec<Mac> = macs
            .into_iter()
            .map(|m| m.with_batch_rows(BATCH_ROWS))
            .collect();
        let accounts = macs
            .iter()
            .enumerate()
            .map(|(i, m)| {
                (
                    m.account(&format!("Abierta {i}"), "shared_full"),
                    m.account(&format!("RESERVADA {i}"), "private"),
                )
            })
            .collect();
        let mut world = Self {
            made: vec![Vec::new(); copies * copies],
            coins: Vec::new(),
            retyped: BTreeSet::new(),
            recategorized: BTreeSet::new(),
            macs,
            accounts,
            names: 0,
        };
        // Something for every kind of edit to act on.
        for on in 0..copies {
            let coin = world.macs[on].account(&format!("Moneda {on}"), "shared_full");
            world.coins.push(coin);
            for edit in [
                Edit::Spend {
                    split: false,
                    amount: 700,
                },
                Edit::Account,
                Edit::Category,
                Edit::Budget {
                    month: 1,
                    amount: 700,
                },
                Edit::Rate { day: 1, value: 700 },
            ] {
                world.edit(on, &edit);
            }
            let deleted = world.expenses(on, true).remove(0);
            world.macs[on].delete(&deleted);
            for split in [false, true] {
                world.edit(on, &Edit::Spend { split, amount: 900 });
            }
            world.edit(on, &Edit::SpendWithFriend { amount: 900 });
        }
        world
    }

    fn name(&mut self, what: &str) -> String {
        self.names += 1;
        format!("{what} {}", self.names)
    }

    fn step(&mut self, step: &Step, tally: &mut Tally) {
        let n = self.macs.len();
        match step {
            Step::Edit { on, edit } => {
                let has_changed = self.has_changed(on.index(n), edit);
                let (asked, done) = tally.entry(kind_of(edit)).or_default();
                *asked += 1;
                *done += u32::from(has_changed);
            }
            Step::Wait { on, seconds } => {
                let mac = &mut self.macs[on.index(n)];
                mac.set_now(mac.now() + u64::from(*seconds) * 1_000);
            }
            Step::Exchange {
                from,
                to,
                deliveries,
            } => {
                let from = from.index(n);
                // Any other copy.
                let to = (from + 1 + to.index(n - 1)) % n;
                self.exchange(from, to, deliveries);
            }
        }
    }

    /// Makes an edit, and says whether it changed something.
    fn has_changed(&mut self, on: usize, edit: &Edit) -> bool {
        let logged = |w: &Self| w.macs[on].int("SELECT count(*) FROM change_log");
        let before = logged(self);
        self.edit(on, edit);
        logged(self) > before
    }

    fn exchange(&mut self, from: usize, to: usize, deliveries: &[Delivery]) {
        let (sender, receiver) = (&self.macs[from], &self.macs[to]);
        let third = (0..self.macs.len()).find(|i| *i != from && *i != to);
        let made = &mut self.made[from * self.macs.len() + to];
        let mut state = receiver.hello_for(sender);
        for delivery in deliveries {
            if let (Delivery::ForAnother, Some(third)) = (delivery, third) {
                let elsewhere = self.macs[third].hello_for(sender);
                if let Some(batch) = sender.batch_for(receiver, &elsewhere) {
                    state = receiver.take(sender, &batch).unwrap().receipt;
                    made.push(batch);
                    assert_eq!(receiver.broken(), Vec::<String>::new());
                }
                continue;
            }
            let Some(batch) = sender.batch_for(receiver, &state) else {
                return;
            };
            if let Delivery::AfterOld(old) = delivery
                && !made.is_empty()
            {
                receiver.take(sender, old.get(made)).unwrap();
            }
            if !matches!(delivery, Delivery::Dropped) {
                let applied = receiver.take(sender, &batch).unwrap();
                assert_ne!(applied.receipt, state, "a new batch must move the receipt");
                state = applied.receipt;
            }
            if matches!(delivery, Delivery::AppliedTwice) {
                let again = receiver.take(sender, &batch).unwrap();
                assert_eq!(again.changed, 0);
                assert!(again.receipt == state);
            }
            made.push(batch);
            assert_eq!(receiver.broken(), Vec::<String>::new());
        }
    }

    fn edit(&mut self, on: usize, edit: &Edit) {
        let (open, private) = self.accounts[on].clone();
        let mac = &self.macs[on];
        let clp = |amount: u32| json!({ "amount": amount.to_string(), "currency": "CLP" });
        // The user's own.
        let categories = "SELECT id FROM category WHERE deleted = 0 AND seed_key IS NULL \
             ORDER BY id";
        match edit {
            Edit::Account => {
                let name = self.name("Cuenta");
                self.macs[on].account(&name, "shared_full");
            }
            Edit::RenameAccount(at) => {
                if let Some(id) = pick(mac.lines(ACCOUNTS), at) {
                    let name = self.name("Cuenta");
                    self.save_account(on, &id, json!({ "name": name }));
                }
            }
            // See the top: with three copies only the first is the only one of its person.
            Edit::ChangeKind { .. } | Edit::ChangeCurrency { .. }
                if self.macs.len() == 3 && on != 0 => {}
            Edit::ChangeKind { account, kind } => {
                // Only its owner changes what an account is.
                if let Some(id) = pick(self.own_accounts(on), account) {
                    let kind = kind.get(&["checking", "savings", "cash"]);
                    self.save_account(on, &id, json!({ "kind": kind }));
                }
            }
            Edit::ChangeCurrency { amount, usd } => {
                let currency = if *usd { "USD" } else { "CLP" };
                let opening = json!({ "date": "2026-11-01",
                    "amount": { "amount": amount.to_string(), "currency": currency } });
                let changes = json!({ "currency": currency, "openingBalance": opening });
                self.save_account(on, &self.coins[on], changes);
            }
            Edit::ArchiveAccount(at) => {
                // Not the ones the run posts to.
                let posted: BTreeSet<&String> = self.accounts.iter().map(|(o, _)| o).collect();
                let mut ids = mac.lines(ACCOUNTS);
                ids.retain(|id| !posted.contains(id));
                if let Some(id) = pick(ids, at) {
                    let archived = mac.int(&format!(
                        "SELECT is_archived FROM account WHERE id = '{id}'"
                    ));
                    let command = ["account_archive", "account_unarchive"][archived as usize];
                    mac.ok(command, json!({ "id": id }));
                }
            }
            Edit::Category => {
                let name = self.name("Categoría");
                self.macs[on].category(&name);
            }
            Edit::RenameCategory(at) => {
                if let Some(id) = pick(mac.lines(categories), at) {
                    let name = self.name("Categoría");
                    self.macs[on].rename_category(&id, &name);
                }
            }
            Edit::ArchiveCategory(at) => {
                if let Some(id) = pick(mac.lines(categories), at) {
                    let sql = format!("SELECT is_archived FROM category WHERE id = '{id}'");
                    let archived = mac.int(&sql) == 0;
                    mac.ok(
                        "category_archive",
                        json!({ "input": { "id": id, "archived": archived } }),
                    );
                }
            }
            Edit::Spend { split, amount } => {
                let mut input = json!({
                    "type": "expense", "accountId": open, "categoryId": food(),
                    "amount": clp(*amount), "date": "2026-11-05", "description": "gasto",
                });
                if *split {
                    input["split"] = mac.halves();
                }
                mac.ok("tx_create", json!({ "input": input }));
            }
            Edit::SpendWithFriend { amount } => {
                // Enough for two parts.
                let amount = clp(*amount + 10);
                mac.ok(
                    "tx_create",
                    json!({ "input": { "type": "expense", "accountId": open,
                        "categoryId": food(), "amount": amount, "date": "2026-11-05",
                        "description": "con amiga", "split": mac.with_a_friend() } }),
                );
            }
            Edit::AddFriend(at) => {
                if let Some(id) = pick(self.expenses(on, true), at) {
                    let split = mac.with_a_friend();
                    mac.edit(&id, json!({ "amount": clp(900), "split": split }));
                }
            }
            Edit::DropFriend(at) => {
                let friends = mac.lines(
                    "SELECT entry_id FROM entry_share WHERE deleted = 0 \
                     AND participant_id IS NOT NULL",
                );
                let mut ids = self.expenses(on, true);
                ids.retain(|id| friends.contains(id));
                ids.retain(|id| self.may_lose_its_friend(id));
                if let Some(id) = pick(ids, at) {
                    mac.edit(&id, json!({ "split": null }));
                }
            }
            Edit::Retype { entry, amount, to } => {
                // The entries this copy made: another's transfer may also touch its account.
                let mut ids = mac.lines(&format!(
                    "SELECT DISTINCT p.entry_id FROM posting p JOIN journal_entry e \
                         ON e.id = p.entry_id AND e.deleted = 0 \
                     JOIN field_clock c ON c.entity = 'posting' AND c.entity_id = p.id \
                         AND c.field = 'entry_id' AND c.device_id = '{}' \
                     WHERE p.deleted = 0 AND p.account_id = '{open}' ORDER BY p.entry_id",
                    mac.device
                ));
                ids.retain(|id| !self.recategorized.contains(id) && self.may_lose_its_friend(id));
                let Some(id) = pick(ids, entry) else { return };
                let mut input = json!({ "type": to.get(&["expense", "income", "transfer"]),
                    "amount": clp(*amount), "date": "2026-11-05", "description": "otro tipo" });
                if input["type"] == "transfer" {
                    let Some(to) = self.transfer_target(on) else {
                        return;
                    };
                    input["fromAccountId"] = json!(open);
                    input["toAccountId"] = json!(to);
                } else {
                    let is_income = input["type"] == "income";
                    input["accountId"] = json!(open);
                    input["categoryId"] = json!(if is_income {
                        seed_id("income.salary")
                    } else {
                        food()
                    });
                }
                mac.ok("tx_update", json!({ "id": id, "input": input }));
                self.retyped.insert(id);
            }
            Edit::Transfer { amount } => {
                if let Some(to) = self.transfer_target(on) {
                    mac.ok(
                        "tx_create",
                        json!({ "input": { "type": "transfer", "fromAccountId": open,
                            "toAccountId": to, "amount": clp(*amount), "date": "2026-11-06" } }),
                    );
                }
            }
            Edit::ChangeMoney {
                entry,
                amount,
                split,
            } => {
                let mut ids = self.expenses(on, true);
                ids.retain(|id| self.may_lose_its_friend(id));
                if let Some(id) = pick(ids, entry) {
                    let split = if *split { mac.halves() } else { Value::Null };
                    mac.edit(&id, json!({ "amount": clp(*amount), "split": split }));
                }
            }
            Edit::Describe { entry, text } => {
                self.edit_any(on, entry, json!({ "description": format!("texto {text}") }));
            }
            Edit::Remark { entry, text } => {
                self.edit_any(on, entry, json!({ "memo": format!("nota {text}") }));
            }
            Edit::Redate { entry, day } => {
                self.edit_any(on, entry, json!({ "date": format!("2026-11-{day:02}") }));
            }
            Edit::Recategorize { entry, category } => {
                let free = format!(
                    "SELECT id FROM ({categories}) WHERE id IN \
                     (SELECT id FROM category WHERE is_archived = 0)"
                );
                let mut ids = mac.lines(&free);
                ids.push(food());
                let to = category.get(&ids).clone();
                let mut entries = self.expenses(on, false);
                entries.retain(|id| !self.retyped.contains(id));
                if let Some(id) = pick(entries, entry) {
                    self.edit_words(on, &id, json!({ "categoryId": to }));
                    self.recategorized.insert(id);
                }
            }
            Edit::Delete(at) => {
                let mut ids = self.expenses(on, true);
                ids.retain(|id| self.may_lose_its_friend(id));
                if let Some(id) = pick(ids, at) {
                    mac.delete(&id);
                }
            }
            Edit::Restore(at) => {
                let sql = format!(
                    "SELECT e.id FROM journal_entry e JOIN posting p ON p.entry_id = e.id \
                     WHERE e.deleted = 1 AND p.account_id = '{open}' ORDER BY e.id"
                );
                if let Some(id) = pick(mac.lines(&sql), at) {
                    mac.ok("tx_restore", json!({ "id": id }));
                }
            }
            Edit::Budget { month, amount } => {
                // A year per copy, so two copies never make the same line.
                let period = format!("{}-{month:02}", 2027 + on);
                mac.budget(&period, &food(), "household", &amount.to_string());
            }
            Edit::ChangeBudget { line, amount } => {
                let sql = "SELECT period FROM budget_line WHERE deleted = 0 ORDER BY period";
                if let Some(period) = pick(mac.lines(sql), line) {
                    mac.budget(&period, &food(), "household", &amount.to_string());
                }
            }
            Edit::Rate { day, value } => {
                mac.rate(&format!("2026-{:02}-{day:02}", 1 + on), &value.to_string());
            }
            Edit::DeleteRate(at) => {
                // Only its own: a copy that lacks the delete could enter that date again.
                let sql = format!(
                    "SELECT id FROM fx_rate WHERE deleted = 0 \
                     AND rate_date LIKE '2026-{:02}-%' ORDER BY id",
                    1 + on
                );
                if let Some(id) = pick(mac.lines(&sql), at) {
                    mac.ok("fx_rate_delete", json!({ "id": id }));
                }
            }
            Edit::BudgetMode(at_purchase) => {
                let mode = ["per_installment", "at_purchase"][usize::from(*at_purchase)];
                mac.ok(
                    "settings_update",
                    json!({ "input": { "budgetMode": mode } }),
                );
            }
            Edit::Private { amount } => {
                mac.spend(&private, &food(), &amount.to_string(), "RESERVADO");
            }
        }
    }

    /// Saves an account with these fields changed, as the dialog does.
    fn save_account(&self, on: usize, id: &str, changes: Value) {
        let mac = &self.macs[on];
        let account = &mac.ok("account_get", json!({ "id": id }))["account"];
        let mut input = json!({
            "name": account["name"], "kind": account["kind"], "currency": account["currency"],
            "scope": account["scope"], "visibility": account["visibility"],
        });
        for (key, value) in changes.as_object().unwrap() {
            input[key] = value.clone();
        }
        mac.ok("account_update", json!({ "id": id, "input": input }));
    }

    fn transfer_target(&self, on: usize) -> Option<String> {
        let mac = &self.macs[on];
        mac.lines(ACCOUNTS).into_iter().find(|id| {
            let archived = format!("SELECT is_archived FROM account WHERE id = '{id}'");
            *id != self.accounts[on].0 && mac.int(&archived) == 0
        })
    }

    /// With three copies, not once a batch had its friend's part.
    fn may_lose_its_friend(&self, id: &str) -> bool {
        let friend = format!(
            "SELECT count(*) FROM entry_share WHERE entry_id = '{id}' AND deleted = 0 \
             AND participant_id IS NOT NULL"
        );
        let mut batches = self.made.iter().flatten();
        self.macs.len() == 2
            || self.macs.iter().all(|m| m.int(&friend) == 0)
            || !batches.any(|b| b.bytes.windows(id.len()).any(|w| w == id.as_bytes()))
    }

    /// Live expenses this copy holds; `own`: only the ones it made.
    fn expenses(&self, on: usize, own: bool) -> Vec<String> {
        let accounts: Vec<String> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(i, _)| !own || *i == on)
            .map(|(_, (open, _))| format!("'{open}'"))
            .collect();
        self.macs[on].lines(&format!(
            "SELECT e.id FROM journal_entry e \
             JOIN posting p ON p.entry_id = e.id AND p.deleted = 0 AND p.leg = 'account' \
             JOIN posting c ON c.entry_id = e.id AND c.deleted = 0 AND c.leg = 'category' \
             WHERE e.deleted = 0 AND p.amount_minor < 0 AND p.account_id IN ({}) ORDER BY e.id",
            accounts.join(", ")
        ))
    }

    fn edit_any(&self, on: usize, entry: &Index, changes: Value) {
        if let Some(id) = pick(self.expenses(on, false), entry) {
            self.edit_words(on, &id, changes);
        }
    }

    /// Changes the date, description, note or category, as the screen does: with a command of its
    /// own where part of the entry is hidden.
    fn edit_words(&self, on: usize, id: &str, changes: Value) {
        let mac = &self.macs[on];
        let hidden = format!(
            "SELECT count(*) FROM posting WHERE entry_id = '{id}' AND leg = 'hidden' \
             AND deleted = 0"
        );
        if mac.int(&hidden) == 0 {
            mac.edit(id, changes);
            return;
        }
        let entry = mac.ok("tx_get", json!({ "id": id }));
        let mut input = json!({ "id": id, "date": entry["date"],
            "description": entry["description"], "memo": entry["memo"],
            "categoryId": entry["categoryId"] });
        for (key, value) in changes.as_object().unwrap() {
            input[key] = value.clone();
        }
        mac.ok("tx_edit_details", json!({ "input": input }));
    }

    fn own_accounts(&self, on: usize) -> Vec<String> {
        let mac = &self.macs[on];
        let mut ids = mac.lines(ACCOUNTS);
        let own = mac.lines(&format!(
            "SELECT id FROM account WHERE owner_member_id = '{}'",
            mac.me()
        ));
        ids.retain(|id| own.contains(id));
        ids
    }

    /// Every pair, both ways, until a whole round finds nothing to send.
    fn settle(&self) {
        let n = self.macs.len();
        for _ in 0..10 {
            let mut batches = 0;
            for from in 0..n {
                for to in (0..n).filter(|to| *to != from) {
                    batches += push(&self.macs[from], &self.macs[to]);
                }
            }
            if batches == 0 {
                return;
            }
        }
        panic!("the copies never finish");
    }
}

fn kind_of(edit: &Edit) -> String {
    let name = format!("{edit:?}");
    let kind = name.split(|c: char| !c.is_alphanumeric()).next();
    kind.unwrap().to_owned()
}

/// Every kind of edit the runs draw from changes something at least once, and the other copy is
/// sent it, but for the one that stays home.
pub fn every_kind_of_edit_counts() {
    let mut runner = TestRunner::deterministic();
    let mut kinds: BTreeMap<String, Vec<Edit>> = BTreeMap::new();
    for _ in 0..2_000 {
        let edit = edits().new_tree(&mut runner).unwrap().current();
        kinds.entry(kind_of(&edit)).or_default().push(edit);
    }
    let mut world = World::new("simulation-kinds", 2);
    world.settle();
    let mut idle = Vec::new();
    for (kind, drawn) in kinds {
        let stays_home = kind == "Private";
        let counts = drawn.iter().any(|edit| {
            let has_changed = world.has_changed(0, edit);
            let is_sent = push(&world.macs[0], &world.macs[1]) > 0;
            has_changed && (stays_home || is_sent)
        });
        if !counts {
            idle.push(kind);
        }
    }
    assert_eq!(idle, Vec::<String>::new());
}

fn pick(mut ids: Vec<String>, at: &Index) -> Option<String> {
    (!ids.is_empty()).then(|| ids.swap_remove(at.index(ids.len())))
}

pub fn run(copies: usize, cases: u32) {
    let config = Config {
        cases,
        source_file: Some(file!()),
        ..Config::default()
    };
    let tally = RefCell::new(Tally::new());
    TestRunner::new(config)
        .run(&steps(), |steps| {
            let mut world = World::new(&format!("simulation-{copies}"), copies);
            for step in &steps {
                world.step(step, &mut tally.borrow_mut());
            }
            world.settle();
            let (first, others) = world.macs.split_first().unwrap();
            let expected = first.shared();
            for other in others {
                prop_assert_eq!(&other.shared(), &expected);
            }
            for (i, mac) in world.macs.iter().enumerate() {
                prop_assert_eq!(mac.broken(), Vec::<String>::new());
                // Nothing private arrived, and every private entry is still where it was made.
                let foreign = format!(
                    "SELECT count(*) FROM account WHERE name LIKE 'RESERVADA%' \
                     AND name <> 'RESERVADA {i}'"
                );
                prop_assert_eq!(mac.int(&foreign), 0);
                let private: i64 =
                    mac.int("SELECT count(*) FROM journal_entry WHERE description = 'RESERVADO'");
                let made = steps_with_private(&steps, i, copies);
                prop_assert_eq!(private, made);
                // Making the app write outside the tables that travel is not for a sync to do.
                let others = format!(
                    "SELECT count(*) FROM change_log WHERE device_id <> '{}' AND entity NOT IN \
                     ('household', 'member', 'category', 'account', 'journal_entry', 'posting', \
                     'entry_share', 'budget_line', 'fx_rate', 'external_participant')",
                    mac.device
                );
                prop_assert_eq!(mac.int(&others), 0);
                // It answers whoever asks once more with nothing.
                for other in world.macs.iter().filter(|o| o.device != mac.device) {
                    let state = other.engine.hello(&mac.peer()).unwrap();
                    prop_assert!(mac.batch_for(other, &state).is_none());
                }
            }
            Ok(())
        })
        .unwrap();
    // A kind of edit that never finds anything to change would prove nothing.
    for (kind, (asked, done)) in tally.into_inner() {
        assert!(
            done > 0 || asked < 10,
            "{kind}: none of {asked} did anything"
        );
    }
}

fn steps_with_private(steps: &[Step], copy: usize, copies: usize) -> i64 {
    let private = |s: &&Step| matches!(s, Step::Edit { on, edit: Edit::Private { .. } } if on.index(copies) == copy);
    steps.iter().filter(private).count() as i64
}
