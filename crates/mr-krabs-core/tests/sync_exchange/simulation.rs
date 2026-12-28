//! Random edits on two or three copies, exchanged by a bad network: batches repeated, late,
//! reordered, dropped and cut. After a last full exchange every table that travels must be equal.
//!
//! A failing case prints its steps and is kept beside this file by proptest, which runs it first
//! from then on; stamps and device ids are fixed, so it fails the same way again.
//!
//! Left out by name, each with the slice that adds it:
//! - the money side of one entry changed on two copies, and a delete against it (6): only the
//!   copy that made an entry changes its money, deletes it or restores it;
//! - equal names and keys, moved and deleted categories (8): names, budget months and rate dates
//!   are each copy's own;
//! - a change of an account's visibility, and an entry moved to an account that is not fully
//!   shared (5).

use std::collections::BTreeSet;

use mrk_sync::{Batch, SyncEngine};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

use super::mac::{Mac, couple, food, pair, push};

/// Few rows in a batch, so that most exchanges take several.
const BATCH_ROWS: usize = 12;

/// Later slices add their operations here and to [`World::edit`].
#[derive(Clone, Debug)]
enum Edit {
    Account,
    RenameAccount(Index),
    ArchiveAccount(Index),
    Category,
    RenameCategory(Index),
    ArchiveCategory(Index),
    Spend {
        split: bool,
        amount: u32,
    },
    Transfer {
        amount: u32,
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
        1 => Just(Edit::Category),
        2 => at().prop_map(Edit::RenameCategory),
        1 => at().prop_map(Edit::ArchiveCategory),
        5 => (any::<bool>(), amount()).prop_map(|(split, amount)| Edit::Spend { split, amount }),
        1 => amount().prop_map(|amount| Edit::Transfer { amount }),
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
}

impl World {
    fn new(copies: usize) -> Self {
        let (a, b) = couple(&format!("simulation-{copies}"));
        let mut macs = vec![a, b];
        if copies == 3 {
            let c = Mac::new("simulation-3", 3);
            pair(&macs[0], &c);
            pair(&macs[1], &c);
            push(&macs[0], &c);
            super::link_partner(&macs[0], &c);
            macs.push(c);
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
        Self {
            made: vec![Vec::new(); copies * copies],
            macs,
            accounts,
            names: 0,
        }
    }

    fn name(&mut self, what: &str) -> String {
        self.names += 1;
        format!("{what} {}", self.names)
    }

    fn step(&mut self, step: &Step) {
        let n = self.macs.len();
        match step {
            Step::Edit { on, edit } => self.edit(on.index(n), edit),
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

    fn exchange(&mut self, from: usize, to: usize, deliveries: &[Delivery]) {
        let (sender, receiver) = (&self.macs[from], &self.macs[to]);
        let made = &mut self.made[from * self.macs.len() + to];
        let mut state = receiver.hello_for(sender);
        for delivery in deliveries {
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
        // Accounts that take new entries, and the user's own categories.
        let accounts = "SELECT id FROM account WHERE deleted = 0 AND visibility = 'shared_full' \
             AND scope = 'personal' ORDER BY id";
        let categories = "SELECT id FROM category WHERE deleted = 0 AND seed_key IS NULL \
             ORDER BY id";
        match edit {
            Edit::Account => {
                let name = self.name("Cuenta");
                self.macs[on].account(&name, "shared_full");
            }
            Edit::RenameAccount(at) => {
                if let Some(id) = pick(mac.lines(accounts), at) {
                    let account = mac.ok("account_get", json!({ "id": id }));
                    let account = &account["account"];
                    let input = json!({
                        "name": self.name("Cuenta"), "kind": account["kind"],
                        "currency": account["currency"], "scope": account["scope"],
                        "visibility": account["visibility"],
                    });
                    self.macs[on].ok("account_update", json!({ "id": id, "input": input }));
                }
            }
            Edit::ArchiveAccount(at) => {
                // Not the ones the run posts to.
                let posted: BTreeSet<&String> = self.accounts.iter().map(|(o, _)| o).collect();
                let mut ids = mac.lines(accounts);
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
            Edit::Transfer { amount } => {
                if let Some(to) = mac.lines(accounts).into_iter().find(|id| {
                    *id != open
                        && mac.int(&format!(
                            "SELECT is_archived FROM account WHERE id = '{id}'"
                        )) == 0
                }) {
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
                if let Some(id) = pick(self.expenses(on, true), entry) {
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
                self.edit_any(on, entry, json!({ "categoryId": to }));
            }
            Edit::Delete(at) => {
                if let Some(id) = pick(self.expenses(on, true), at) {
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
             WHERE e.deleted = 0 AND p.account_id IN ({}) ORDER BY e.id",
            accounts.join(", ")
        ))
    }

    fn edit_any(&self, on: usize, entry: &Index, changes: Value) {
        if let Some(id) = pick(self.expenses(on, false), entry) {
            self.macs[on].edit(&id, changes);
        }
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

fn pick(mut ids: Vec<String>, at: &Index) -> Option<String> {
    (!ids.is_empty()).then(|| ids.swap_remove(at.index(ids.len())))
}

pub fn run(copies: usize, cases: u32) {
    let config = Config {
        cases,
        source_file: Some(file!()),
        ..Config::default()
    };
    TestRunner::new(config)
        .run(&steps(), |steps| {
            let mut world = World::new(copies);
            for step in &steps {
                world.step(step);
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
                let others = "SELECT count(*) FROM change_log WHERE entity NOT IN ('household', \
                     'member', 'category', 'account', 'journal_entry', 'posting', 'entry_share', \
                     'budget_line', 'fx_rate')";
                prop_assert_eq!(mac.int(others), 0);
                // It answers whoever asks once more with nothing.
                for other in world.macs.iter().filter(|o| o.device != mac.device) {
                    let state = other.engine.hello(&mac.peer()).unwrap();
                    prop_assert!(mac.batch_for(other, &state).is_none());
                }
            }
            Ok(())
        })
        .unwrap();
}

fn steps_with_private(steps: &[Step], copy: usize, copies: usize) -> i64 {
    let private = |s: &&Step| matches!(s, Step::Edit { on, edit: Edit::Private { .. } } if on.index(copies) == copy);
    steps.iter().filter(private).count() as i64
}
