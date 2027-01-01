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
//! - equal names and keys, moved and deleted categories (8): names, budget months and rate dates
//!   are each copy's own;
//! - a change of an account's visibility; and an entry that the other person could see and can't any
//!   more, because it moved to a private account or its split was undone there (part 2 of 5): what
//!   is on a private account stays shared;
//! - with three copies, the type of an entry changed on one and its category on another: an entry
//!   gets one or the other;
//! - the currency of an account: once two copies are paired nothing changes it (DEC-767), so with
//!   two the runs ask for it and are refused, and with three they don't ask.
//!
//! Not compared, also with two copies, by the owner's ruling (DEC-785): what comes deleted to a copy
//! that never had it, which ignores it (docs/05, N-718). That is an entry with a hidden or a friend's
//! part, which is alive on none, and a hidden part that was gone before its entry, of one that every
//! copy had. One that went with its entry is on all of them (DEC-790). A copy that was sent the entry
//! alive has to have it, and all those that have it are compared whole; the hidden parts say only
//! that they are deleted, and when.
//!
//! It also can't produce these, so its passing says nothing about them:
//! - with three copies, before a third Mac is allowed (DEC-730): one in the middle that keeps back
//!   an entry it got, or passes on one that its author has hidden since;
//! - with three copies, by the owner's ruling and only until then (DEC-754): a friend's part deleted,
//!   by itself or with its entry, after a batch had it, which a copy that never had it doesn't
//!   pass on; and the type of an account changed on the second or the third, which are
//!   one person's and don't know it, so each would keep its own. Two copies do both;
//! - with three copies, by the owner's ruling and only until then (DEC-778): the deletion of an
//!   expense that has or had a friend's part, once a batch had the expense and while a copy lacks
//!   it. That copy ignores the deletion, and its next batch claims it. Two copies do it;
//! - an account's scope or owner, a card's limit or section, and an opening balance for an account
//!   that another copy made (5, 6, 8);
//! - with three copies, by the owner's ruling and until all seven are tested, before a third Mac is
//!   allowed (DEC-785, DEC-1707): `SpendHidden`, `MoveHidden`, `Buy`, `Reimburse`, `Pay`,
//!   `DeletePayment`, and `Retype` of a transfer between two open accounts of one person into one
//!   to their private account. Where two copies are one person's, the second keeps its own
//!   account's side, which the first moved (F134). It goes to an open account instead. An expense
//!   or an income does become a transfer to the private account;
//! - imports and recurring items (5, 10);
//! - accounts of the household, and one of them made somebody's; an account entered for the other
//!   person; a friend renamed; the usual split of an account; a split between more than two; a
//!   friend's payment for an expense on the other person's account; a card's link. Each has its own
//!   tests in `guards` or `visibility`;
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

use mr_krabs_core::conflicts::{ConflictAnswer, EntryConflict};
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, ErrorCode};

use super::mac::{Mac, couple, food, known_couple, pair, push};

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
    /// Refused (DEC-767). Of the copy's own account that has nothing but an opening balance.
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
    /// From this copy's private account.
    TransferHidden {
        amount: u32,
    },
    /// The next ones use this copy's private account or card when `hidden`. With two copies only.
    SpendHidden {
        amount: u32,
        friend: bool,
    },
    /// A shared expense goes to the private account, or comes back.
    MoveHidden(Index),
    Pay {
        amount: u32,
        hidden: bool,
    },
    DeletePayment(Index),
    Buy {
        hidden: bool,
    },
    /// A friend pays back an expense made for it.
    Reimburse {
        amount: u32,
        hidden: bool,
    },
    /// An expense, an income or a transfer becomes any of the three. A transfer may go to the
    /// private account.
    Retype {
        entry: Index,
        amount: u32,
        to: Index,
        hidden: bool,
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
    /// Of an open conflict, any of the two versions.
    Answer {
        conflict: Index,
        other: bool,
    },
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
        // An entry that changes after it was sent and is then deleted is what `died_with` needs.
        30 => at().prop_map(Edit::AddFriend),
        3 => at().prop_map(Edit::DropFriend),
        1 => amount().prop_map(|amount| Edit::Transfer { amount }),
        1 => amount().prop_map(|amount| Edit::TransferHidden { amount }),
        3 => (amount(), any::<bool>())
            .prop_map(|(amount, friend)| Edit::SpendHidden { amount, friend }),
        3 => at().prop_map(Edit::MoveHidden),
        1 => (amount(), any::<bool>()).prop_map(|(amount, hidden)| Edit::Pay { amount, hidden }),
        1 => at().prop_map(Edit::DeletePayment),
        1 => any::<bool>().prop_map(|hidden| Edit::Buy { hidden }),
        1 => (amount(), any::<bool>())
            .prop_map(|(amount, hidden)| Edit::Reimburse { amount, hidden }),
        2 => (at(), amount(), at(), any::<bool>())
            .prop_map(|(entry, amount, to, hidden)| Edit::Retype { entry, amount, to, hidden }),
        3 => (at(), amount(), any::<bool>())
            .prop_map(|(entry, amount, split)| Edit::ChangeMoney { entry, amount, split }),
        3 => (at(), any::<u8>()).prop_map(|(entry, text)| Edit::Describe { entry, text }),
        2 => (at(), any::<u8>()).prop_map(|(entry, text)| Edit::Remark { entry, text }),
        2 => (at(), 1..29_u8).prop_map(|(entry, day)| Edit::Redate { entry, day }),
        2 => (at(), at()).prop_map(|(entry, category)| Edit::Recategorize { entry, category }),
        30 => at().prop_map(Edit::Delete),
        2 => at().prop_map(Edit::Restore),
        3 => (at(), any::<bool>())
            .prop_map(|(conflict, other)| Edit::Answer { conflict, other }),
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
    /// Each copy's own open card and private one.
    cards: Vec<(String, String)>,
    /// Batches ever made, by (from, to).
    made: Vec<Vec<Batch>>,
    /// The entries that each copy was sent alive in a batch it took.
    got: Vec<BTreeSet<String>>,
    /// Makes every name of the run its own.
    names: u32,
    /// Each copy's own account whose currency would change.
    coins: Vec<String>,
    retyped: BTreeSet<String>,
    recategorized: BTreeSet<String>,
    /// The copy that last gave an entry a friend's part or a private account, by what it did and not
    /// by what a batch left. Money there is its owner's to change (DEC-775). Two copies can both do it
    /// before syncing, once one moved the expense to an open account of its own: no ruling says yet
    /// whose it is then, and this has the last one of the run.
    owners: BTreeMap<String, usize>,
}

/// Per kind of edit, how many were asked for and how many changed something.
type Tally = BTreeMap<String, (u32, u32)>;

/// Accounts that take new entries.
const ACCOUNTS: &str = "SELECT id FROM account WHERE deleted = 0 AND visibility = 'shared_full' \
     AND scope = 'personal' AND kind <> 'credit_card' AND name NOT LIKE 'Moneda%' ORDER BY id";

/// Live entries with a part on an account that no other copy sees.
const WITH_HIDDEN: &str = "SELECT DISTINCT e.id FROM journal_entry e \
     JOIN posting p ON p.entry_id = e.id AND p.deleted = 0 JOIN account a ON a.id = p.account_id \
     WHERE e.deleted = 0 AND (a.visibility <> 'shared_full' OR a.system_role IS NOT NULL)";

impl World {
    /// `test` names the folders, which no other test may share.
    fn new(test: &str, copies: usize) -> Self {
        // With three, two are one person's, and what the first keeps to itself would never reach the
        // other of the two (docs/05): none knows whose the others are.
        let (a, b) = if copies == 2 {
            known_couple(test)
        } else {
            couple(test)
        };
        let mut macs = vec![a, b];
        if copies == 3 {
            let c = Mac::new(test, 3);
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
        let card = |m: &Mac, name: String, visibility: &str| {
            let input = json!({ "name": name, "kind": "credit_card", "currency": "CLP",
                "scope": "personal", "visibility": visibility, "statementDay": 20, "dueDay": 5 });
            let made = m.ok("account_create", json!({ "input": input }));
            made["id"].as_str().unwrap().to_owned()
        };
        let cards = macs
            .iter()
            .enumerate()
            .map(|(i, m)| {
                (
                    card(m, format!("Tarjeta {i}"), "shared_full"),
                    card(m, format!("OCULTA {i}"), "private"),
                )
            })
            .collect();
        let mut world = Self {
            cards,
            made: vec![Vec::new(); copies * copies],
            got: vec![BTreeSet::new(); copies],
            coins: Vec::new(),
            retyped: BTreeSet::new(),
            recategorized: BTreeSet::new(),
            owners: BTreeMap::new(),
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
            world.has_changed(on, &Edit::SpendWithFriend { amount: 900 });
        }
        // An open conflict on the first two.
        let entry = world.expenses(0, true).remove(0);
        let all = [Delivery::Applied; 50];
        world.exchange(0, 1, &all);
        for (on, amount) in [(0, "901"), (1, "902")] {
            let amount = json!({ "amount": { "amount": amount, "currency": "CLP" } });
            world.macs[on].edit(&entry, amount);
        }
        world.exchange(0, 1, &all);
        world.exchange(1, 0, &all);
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
                if self.is_left_out(on.index(n), edit) {
                    return;
                }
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

    /// With three copies, what this one never makes: see the top.
    fn is_left_out(&self, on: usize, edit: &Edit) -> bool {
        let of_two = matches!(
            edit,
            Edit::SpendHidden { .. }
                | Edit::MoveHidden(_)
                | Edit::Pay { .. }
                | Edit::DeletePayment(_)
                | Edit::Buy { .. }
                | Edit::Reimburse { .. }
                | Edit::ChangeCurrency { .. }
        );
        let of_the_first = matches!(edit, Edit::ChangeKind { .. });
        self.macs.len() == 3 && (of_two || (of_the_first && on != 0))
    }

    /// Makes an edit, and says whether it changed something. Notes whose the entry is from now on; a
    /// deleted one goes on being what it was.
    fn has_changed(&mut self, on: usize, edit: &Edit) -> bool {
        let logged = |w: &Self| w.macs[on].int("SELECT count(*) FROM change_log");
        let hidden = |w: &Self| BTreeSet::from_iter(w.macs[on].lines(WITH_HIDDEN));
        let (logged_before, before) = (logged(self), hidden(self));
        self.edit(on, edit);
        let (mac, after) = (&self.macs[on], hidden(self));
        self.owners
            .retain(|id, _| !before.contains(id) || after.contains(id) || is_dead(mac, id));
        let new = after.difference(&before).cloned();
        self.owners.extend(new.map(|id| (id, on)));
        logged(self) > logged_before
    }

    fn exchange(&mut self, from: usize, to: usize, deliveries: &[Delivery]) {
        let (sender, receiver) = (&self.macs[from], &self.macs[to]);
        let third = (0..self.macs.len()).find(|i| *i != from && *i != to);
        let made = &mut self.made[from * self.macs.len() + to];
        let got = &mut self.got[to];
        let mut state = receiver.hello_for(sender);
        // One that doesn't move the receipt brought nothing: it was known, or left a gap.
        let mut take = |batch: &Batch, before: &[u8]| {
            let applied = receiver.take(sender, batch).unwrap();
            if applied.receipt != before {
                got.extend(live_entries(batch));
            }
            applied
        };
        for delivery in deliveries {
            if let (Delivery::ForAnother, Some(third)) = (delivery, third) {
                let elsewhere = self.macs[third].hello_for(sender);
                if let Some(batch) = sender.batch_for(receiver, &elsewhere) {
                    state = take(&batch, &state).receipt;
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
                take(old.get(made), &state);
            }
            if !matches!(delivery, Delivery::Dropped) {
                let applied = take(&batch, &state);
                assert_ne!(applied.receipt, state, "a new batch must move the receipt");
                state = applied.receipt;
            }
            if matches!(delivery, Delivery::AppliedTwice) {
                let again = take(&batch, &state);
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
            _ if self.is_left_out(on, edit) => {}
            Edit::TransferHidden { amount } => {
                mac.ok(
                    "tx_create",
                    json!({ "input": { "type": "transfer", "fromAccountId": open,
                        "toAccountId": private, "amount": clp(*amount), "date": "2026-11-06" } }),
                );
            }
            Edit::SpendHidden { amount, friend } => {
                let split = if *friend {
                    mac.with_a_friend()
                } else {
                    mac.halves()
                };
                spend_shared(mac, &private, *amount, &split);
            }
            Edit::MoveHidden(at) => {
                let mut ids = self.expenses(on, true);
                ids.retain(|id| self.is_shared(on, id));
                let Some(id) = pick(ids, at) else {
                    spend_shared(mac, &private, 900, &mac.halves());
                    return;
                };
                let paid_from = mac.ok("tx_get", json!({ "id": id }))["accountId"].clone();
                let to = if paid_from == json!(open) {
                    &private
                } else {
                    &open
                };
                mac.edit(&id, json!({ "accountId": to }));
            }
            Edit::Pay { amount, hidden } => {
                let theirs = &self.accounts[1 - on].0;
                let has_it = format!("SELECT count(*) FROM account WHERE id = '{theirs}'");
                if mac.int(&has_it) == 1 {
                    let from = if *hidden { &private } else { &open };
                    mac.ok(
                        "settlement_create",
                        json!({ "input": { "fromAccountId": from, "toAccountId": theirs,
                            "amount": clp(*amount), "date": "2026-11-20" } }),
                    );
                }
            }
            Edit::DeletePayment(at) => {
                let paid = mac.lines(
                    "SELECT id FROM journal_entry WHERE kind = 'settlement' AND deleted = 0 \
                     ORDER BY id",
                );
                // Without one it makes one, for a later step to delete.
                match pick(paid, at) {
                    Some(id) => mac.delete(&id),
                    None => self.edit(
                        on,
                        &Edit::Pay {
                            amount: 900,
                            hidden: true,
                        },
                    ),
                }
            }
            Edit::Buy { hidden } => {
                let (seen, unseen) = &self.cards[on];
                mac.ok(
                    "tx_create",
                    json!({ "input": { "type": "installment_purchase",
                        "accountId": if *hidden { unseen } else { seen },
                        "categoryId": food(), "price": clp(90_000), "installments": 3,
                        "installmentAmount": clp(30_000), "budgetMode": "per_installment",
                        "date": "2026-11-02", "description": "en cuotas",
                        "split": mac.halves() } }),
                );
            }
            Edit::Reimburse { amount, hidden } => {
                let account = if *hidden { &private } else { &open };
                let entry = spend_shared(mac, account, *amount, &mac.with_a_friend());
                let of_friend = |column: &str| {
                    mac.text(&format!(
                        "SELECT {column} FROM entry_share WHERE entry_id = '{entry}' \
                         AND participant_id IS NOT NULL AND deleted = 0"
                    ))
                };
                mac.ok(
                    "reimbursement_create",
                    json!({ "input": { "participantId": of_friend("participant_id"),
                        "shareIds": [of_friend("id")], "toAccountId": account,
                        "date": "2026-11-25" } }),
                );
            }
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
                let answer = self.try_save_account(on, &self.coins[on], changes);
                // Asked for the one it has, there is nothing to refuse.
                assert_eq!(answer.is_err(), *usd);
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
                    let is_private = self.is_private(on, &id);
                    let split = if is_private {
                        mac.halves()
                    } else {
                        Value::Null
                    };
                    mac.edit(&id, json!({ "split": split }));
                }
            }
            Edit::Retype {
                entry,
                amount,
                to,
                hidden,
            } => {
                let mut ids = mac.lines(&format!(
                    "SELECT DISTINCT p.entry_id FROM posting p JOIN journal_entry e \
                         ON e.id = p.entry_id AND e.deleted = 0 AND e.kind = 'regular' \
                         AND NOT EXISTS (SELECT 1 FROM entry_share s \
                             WHERE s.settled_entry_id = e.id AND s.deleted = 0) \
                     WHERE p.deleted = 0 AND p.account_id IN ({}) ORDER BY p.entry_id",
                    self.open_accounts()
                ));
                ids.retain(|id| self.may_change_money(on, id));
                ids.retain(|id| self.macs.len() == 2 || !self.recategorized.contains(id));
                let Some(id) = pick(ids, entry) else { return };
                let mut input = json!({ "type": to.get(&["expense", "income", "transfer"]),
                    "amount": clp(*amount), "date": "2026-11-05", "description": "otro tipo" });
                if input["type"] == "transfer" {
                    // Not off the other person's account: that is refused (DEC-764).
                    let theirs = format!(
                        "SELECT count(*) FROM posting p JOIN account a ON a.id = p.account_id \
                         WHERE p.entry_id = '{id}' AND p.deleted = 0 AND a.scope = 'personal' \
                           AND a.owner_member_id <> '{}'",
                        mac.me()
                    );
                    // See the top: with three copies, not a transfer between two open accounts.
                    let others = format!(
                        "SELECT count(*) FROM posting p JOIN account a ON a.id = p.account_id \
                         WHERE p.entry_id = '{id}' AND p.deleted = 0 AND a.system_role IS NULL \
                           AND a.id NOT IN ('{open}', '{private}')"
                    );
                    let may_hide = self.macs.len() == 2 || mac.int(&others) == 0;
                    let is_hidden = *hidden && may_hide && mac.int(&theirs) == 0;
                    let hidden = is_hidden.then(|| private.clone());
                    let Some(to) = hidden.or_else(|| self.transfer_target(on)) else {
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
                let mut ids = self.expenses(on, false);
                ids.retain(|id| self.may_change_money(on, id));
                if let Some(id) = pick(ids, entry) {
                    let is_shared = *split || self.is_private(on, &id);
                    let split = if is_shared { mac.halves() } else { Value::Null };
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
                entries.retain(|id| self.macs.len() == 2 || !self.retyped.contains(id));
                if let Some(id) = pick(entries, entry) {
                    self.edit_words(on, &id, json!({ "categoryId": to }));
                    self.recategorized.insert(id);
                }
            }
            Edit::Delete(at) => {
                let mut ids = self.expenses(on, false);
                ids.retain(|id| self.may_change_money(on, id) && self.may_be_deleted(on, id));
                if let Some(id) = pick(ids, at) {
                    mac.delete(&id);
                }
            }
            Edit::Restore(at) => {
                let sql = format!(
                    "SELECT DISTINCT e.id FROM journal_entry e JOIN posting p ON p.entry_id = e.id \
                     WHERE e.deleted = 1 AND e.kind = 'regular' AND (p.account_id IN ({}) \
                         OR (p.account_id = '{private}' AND EXISTS (SELECT 1 FROM entry_share s \
                             WHERE s.entry_id = e.id AND s.deleted = 0))) \
                       AND NOT EXISTS (SELECT 1 FROM posting h WHERE h.entry_id = e.id \
                             AND h.leg = 'hidden') ORDER BY e.id",
                    self.open_accounts()
                );
                if let Some(id) = pick(mac.lines(&sql), at)
                    && let Err(e) = mac.call("tx_restore", json!({ "id": id }))
                {
                    assert_archived(mac, &id, &e);
                }
            }
            Edit::Answer { conflict, other } => {
                let mut app = mac.app.lock().unwrap();
                let open = app.open_conflicts().unwrap().into_iter().map(|c| c.id);
                if let Some(id) = pick(open.collect(), conflict) {
                    let answer = if *other {
                        ConflictAnswer::UseOther
                    } else {
                        ConflictAnswer::Keep
                    };
                    // The other version may use an account or a category archived since.
                    if let Err(e) = app.answer_conflict(&id, answer) {
                        assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
                    }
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

    /// Brings every deleted entry back with the app. One with a friend's part or a private account only
    /// its owner does (DEC-775, DEC-790): another copy is refused, or its restore waits for them. Not
    /// a friend's reimbursement, which is recorded again (DEC-244): two parts, one on a "Por cobrar".
    fn restore_all(&self) {
        let all = |sql: &str| -> BTreeSet<String> {
            self.macs.iter().flat_map(|m| m.lines(sql)).collect()
        };
        let mut dead = all("SELECT id FROM journal_entry \
             WHERE deleted = 1 AND kind IN ('regular', 'settlement')");
        let reimbursements = all("SELECT p.entry_id FROM posting p \
             JOIN account a ON a.id = p.account_id AND a.system_role = 'receivable' \
             WHERE (SELECT count(*) FROM posting o WHERE o.entry_id = p.entry_id) = 2");
        dead.retain(|id| !reimbursements.contains(id));
        for is_owners_turn in [false, true] {
            let mut done = Vec::new();
            for (at, id) in dead.iter().enumerate() {
                let owner = self.owners.get(id).copied();
                let n = self.macs.len();
                let mut turns: Vec<usize> = (0..n).map(|i| (at + i) % n).collect();
                turns.retain(|on| {
                    is_dead(&self.macs[*on], id) && (owner == Some(*on)) == is_owners_turn
                });
                // Of what anybody may bring back, one does.
                turns.truncate(if owner.is_none() { 1 } else { n });
                for on in turns {
                    let may = owner.is_none_or(|o| o == on);
                    match self.macs[on].call("tx_restore", json!({ "id": id })) {
                        Ok(_) => done.push((id, owner.filter(|_| !may))),
                        Err(e) if may => assert_archived(&self.macs[on], id, &e),
                        Err(e) => assert_hidden(&self.macs[on], id, &e),
                    }
                }
            }
            self.settle();
            for (id, waits_for) in done {
                let Some(owner) = waits_for.map(|o| &self.macs[o]) else {
                    assert!(
                        !self.macs.iter().any(|m| is_dead(m, id)),
                        "{id} is not back"
                    );
                    continue;
                };
                let open = owner.app.lock().unwrap().open_conflicts().unwrap();
                let is_told = open.iter().any(|c| c.entry_id == *id);
                assert!(
                    is_dead(owner, id) && is_told,
                    "{id} didn't wait for its owner"
                );
            }
        }
    }

    /// Saves an account with these fields changed, as the dialog does.
    fn save_account(&self, on: usize, id: &str, changes: Value) {
        self.try_save_account(on, id, changes).unwrap();
    }

    fn try_save_account(&self, on: usize, id: &str, changes: Value) -> Result<Value, ApiError> {
        let mac = &self.macs[on];
        let account = &mac.ok("account_get", json!({ "id": id }))["account"];
        let mut input = json!({
            "name": account["name"], "kind": account["kind"], "currency": account["currency"],
            "scope": account["scope"], "visibility": account["visibility"],
        });
        for (key, value) in changes.as_object().unwrap() {
            input[key] = value.clone();
        }
        mac.call("account_update", json!({ "id": id, "input": input }))
    }

    fn transfer_target(&self, on: usize) -> Option<String> {
        let mac = &self.macs[on];
        mac.lines(ACCOUNTS).into_iter().find(|id| {
            let archived = format!("SELECT is_archived FROM account WHERE id = '{id}'");
            *id != self.accounts[on].0 && mac.int(&archived) == 0
        })
    }

    /// With three copies, not once a batch had its friend's part (DEC-754).
    fn may_lose_its_friend(&self, id: &str) -> bool {
        let friends = format!(
            "SELECT id FROM entry_share WHERE entry_id = '{id}' AND deleted = 0 \
             AND participant_id IS NOT NULL"
        );
        self.macs.len() == 2
            || !self
                .macs
                .iter()
                .any(|m| m.lines(&friends).iter().any(|share| self.was_sent(share)))
    }

    /// With three copies, not an expense with a friend's part, now or before, that a batch had and
    /// a copy lacks (DEC-778).
    fn may_be_deleted(&self, on: usize, id: &str) -> bool {
        let friends = format!(
            "SELECT count(*) FROM posting p JOIN account a ON a.id = p.account_id \
             WHERE p.entry_id = '{id}' AND a.system_role = 'receivable'"
        );
        let has_it = format!("SELECT count(*) FROM journal_entry WHERE id = '{id}'");
        self.macs.len() == 2
            || self.macs[on].int(&friends) == 0
            || !self.was_sent(id)
            || self.macs.iter().all(|m| m.int(&has_it) == 1)
    }

    /// Whether any batch made so far names this row.
    fn was_sent(&self, id: &str) -> bool {
        let mut batches = self.made.iter().flatten();
        batches.any(|b| b.bytes.windows(id.len()).any(|w| w == id.as_bytes()))
    }

    /// The open accounts of every copy, for a query.
    fn open_accounts(&self) -> String {
        let open: Vec<String> = self
            .accounts
            .iter()
            .map(|(o, _)| format!("'{o}'"))
            .collect();
        open.join(", ")
    }

    /// Whether this copy's app lets its person change the money of this entry, or delete it: all its
    /// accounts are here, and no friend has paid back their share.
    fn may_change_money(&self, on: usize, id: &str) -> bool {
        let of_others = format!(
            "SELECT (SELECT count(*) FROM posting WHERE entry_id = '{id}' AND leg = 'hidden' \
                 AND deleted = 0) \
             + (SELECT count(*) FROM entry_share WHERE entry_id = '{id}' AND deleted = 0 \
                 AND settled_entry_id IS NOT NULL)"
        );
        self.macs[on].int(&of_others) == 0 && self.may_lose_its_friend(id)
    }

    /// Live expenses this copy holds, and of a private account only the shared ones; `own`: only
    /// those on its own accounts whose money it may still change.
    fn expenses(&self, on: usize, own: bool) -> Vec<String> {
        let of = |i: usize| {
            let (open, private) = &self.accounts[i];
            format!(
                "p.account_id = '{open}' OR (p.account_id = '{private}' AND EXISTS \
                 (SELECT 1 FROM entry_share s WHERE s.entry_id = e.id AND s.deleted = 0))"
            )
        };
        let which = if own {
            format!(
                "({}) AND NOT EXISTS (SELECT 1 FROM entry_share s WHERE s.entry_id = e.id \
                 AND s.deleted = 0 AND s.settled_entry_id IS NOT NULL)",
                of(on)
            )
        } else {
            let all: Vec<String> = (0..self.accounts.len()).map(of).collect();
            format!("({} OR p.leg = 'hidden')", all.join(" OR "))
        };
        self.macs[on].lines(&format!(
            "SELECT DISTINCT e.id FROM journal_entry e \
             JOIN posting p ON p.entry_id = e.id AND p.deleted = 0 \
             JOIN posting c ON c.entry_id = e.id AND c.deleted = 0 AND c.leg = 'category' \
             WHERE e.deleted = 0 AND e.kind = 'regular' AND p.leg <> 'category' \
               AND p.amount_minor < 0 AND {which} ORDER BY e.id"
        ))
    }

    fn is_shared(&self, on: usize, id: &str) -> bool {
        let shares =
            format!("SELECT count(*) FROM entry_share WHERE entry_id = '{id}' AND deleted = 0");
        self.macs[on].int(&shares) > 0
    }

    /// Paid from this copy's private account.
    fn is_private(&self, on: usize, id: &str) -> bool {
        let private = &self.accounts[on].1;
        let legs = format!(
            "SELECT count(*) FROM posting WHERE entry_id = '{id}' AND account_id = '{private}' \
             AND deleted = 0"
        );
        self.macs[on].int(&legs) > 0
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

/// The open conflicts, without what each copy alone knows of them: the accounts that only their owner
/// sees, and whether it can use the other version. Nor those of an entry that some copy never had.
fn open_to_all(mac: &Mac, missing: &BTreeSet<String>) -> Vec<EntryConflict> {
    let unseen = mac.lines(
        "SELECT id FROM account WHERE system_role = 'receivable' OR visibility <> 'shared_full'",
    );
    let mut all = mac.app.lock().unwrap().open_conflicts().unwrap();
    all.retain(|c| !missing.contains(&c.entry_id));
    for conflict in &mut all {
        conflict.cannot_use = None;
        for part in &mut conflict.lost.parts {
            if part
                .account_id
                .as_ref()
                .is_some_and(|id| unseen.contains(id))
            {
                part.leg = "hidden".into();
                part.account_id = None;
                part.status = None;
            }
        }
        conflict.lost.parts.sort();
    }
    all
}

/// The entries that go alive in a batch.
fn live_entries(batch: &Batch) -> Vec<String> {
    let content: Value = serde_json::from_slice(&batch.bytes).unwrap();
    let groups = content["groups"].as_array().unwrap().iter();
    let roots = groups.map(|g| &g["rows"][0]);
    let live = roots.filter(|r| r["table"] == "journal_entry" && r["fields"]["deleted"][0] == 0);
    live.map(|r| r["id"].as_str().unwrap().to_owned()).collect()
}

fn spend_shared(mac: &Mac, account: &str, amount: u32, split: &Value) -> String {
    // Enough for two parts.
    let amount = json!({ "amount": (amount + 10).to_string(), "currency": "CLP" });
    let input = json!({ "type": "expense", "accountId": account, "categoryId": food(),
        "amount": amount, "date": "2026-11-05", "description": "compartido", "split": split });
    let made = mac.ok("tx_create", json!({ "input": input }));
    made["id"].as_str().unwrap().to_owned()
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
    // One for `DeletePayment`, which comes before `Pay`.
    let payment = Edit::Pay {
        amount: 900,
        hidden: true,
    };
    assert!(world.has_changed(0, &payment));
    let mut idle = Vec::new();
    for (kind, drawn) in kinds {
        if kind == "DropFriend" {
            // The deletions drawn before may have taken the only one with a friend.
            world.edit(0, &Edit::SpendWithFriend { amount: 900 });
        }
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

fn is_dead(mac: &Mac, id: &str) -> bool {
    mac.int(&format!(
        "SELECT count(*) FROM journal_entry WHERE id = '{id}' AND deleted = 1"
    )) == 1
}

/// The only reason not to bring back an entry of one's own.
fn assert_archived(mac: &Mac, id: &str, e: &ApiError) {
    let archived = mac.int(&format!(
        "SELECT count(*) FROM posting p JOIN category c ON c.id = p.category_id \
         WHERE p.entry_id = '{id}' AND c.is_archived = 1"
    ));
    assert!(e.code == ErrorCode::Validation && archived > 0, "{e:?}");
}

/// The only reason not to bring back somebody else's: this copy lacks an account it has a part on.
fn assert_hidden(mac: &Mac, id: &str, e: &ApiError) {
    let hidden = format!("SELECT count(*) FROM posting WHERE entry_id = '{id}' AND leg = 'hidden'");
    let why = "the transaction uses an account this Mac doesn't have";
    let is_it = (e.code, e.message.as_str()) == (ErrorCode::Conflict, why);
    assert!(is_it && mac.int(&hidden) > 0, "{e:?}");
}

fn pick(mut ids: Vec<String>, at: &Index) -> Option<String> {
    (!ids.is_empty()).then(|| ids.swap_remove(at.index(ids.len())))
}

/// Every copy holds the same, and adds up.
fn compare(world: &World) -> Result<(), TestCaseError> {
    let (first, others) = world.macs.split_first().unwrap();
    let out: BTreeSet<String> = world
        .macs
        .iter()
        .flat_map(Mac::deleted_out_of_sight)
        .collect();
    let hidden: BTreeSet<String> = world.macs.iter().flat_map(Mac::hidden_postings).collect();
    let mut missing = BTreeSet::new();
    for id in &out {
        let count = format!("SELECT count(*) FROM journal_entry WHERE id = '{id}'");
        let mut having = Vec::new();
        for (mac, got) in world.macs.iter().zip(&world.got) {
            prop_assert_eq!(mac.int(&format!("{count} AND deleted = 0")), 0);
            if mac.int(&count) == 1 {
                having.push(mac.deleted_entry(id, &hidden));
            } else {
                // A copy that never had it ignores its deletion (docs/05). One that was
                // sent it alive lost it.
                prop_assert!(!got.contains(id), "{} lost {}", mac.device, id);
                missing.insert(id.clone());
            }
        }
        for pair in having.windows(2) {
            prop_assert_eq!(&pair[0], &pair[1]);
        }
    }
    // The same rule for a part, of any entry: who never had it ignores its deletion, and
    // the others say the same of it.
    for id in &hidden {
        let told: BTreeSet<String> = world
            .macs
            .iter()
            .filter_map(|m| m.hidden_part(id))
            .collect();
        prop_assert_eq!(told.len(), 1, "{}: {:?}", id, told);
        // One that went with its entry is on every copy that has the entry (DEC-790).
        let entry = world.macs.iter().find_map(|m| m.died_with(id));
        if entry.is_some_and(|entry| !missing.contains(&entry)) {
            prop_assert!(
                world.macs.iter().all(|m| m.hidden_part(id).is_some()),
                "{}",
                id
            );
        }
    }
    // A part is hidden because the copy that has its account keeps it.
    for mac in &world.macs {
        for id in mac.lines("SELECT id FROM posting WHERE leg = 'hidden'") {
            prop_assert!(hidden.contains(&id), "{} hides {}", mac.device, id);
        }
    }
    let seen = |mac: &Mac| {
        let mut lines = mac.shared();
        lines.retain(|line| !line.split(['|', ' ']).any(|word| out.contains(word)));
        lines
    };
    let expected = seen(first);
    for other in others {
        prop_assert_eq!(&seen(other), &expected);
    }
    let expected_open = open_to_all(first, &missing);
    // One per entry and Mac whose version lost.
    let of: BTreeSet<(&String, &String)> = expected_open
        .iter()
        .map(|c| (&c.entry_id, &c.lost_device))
        .collect();
    prop_assert_eq!(of.len(), expected_open.len());
    for other in others {
        prop_assert_eq!(&open_to_all(other, &missing), &expected_open);
    }
    for mac in &world.macs {
        prop_assert_eq!(mac.broken(), Vec::<String>::new());
    }
    Ok(())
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
            compare(&world)?;
            world.restore_all();
            compare(&world)?;
            for (i, mac) in world.macs.iter().enumerate() {
                // Nothing private arrived, and every private entry is still where it was made.
                let foreign = format!(
                    "SELECT count(*) FROM account WHERE (name LIKE 'RESERVADA%' \
                     OR name LIKE 'OCULTA%') AND name NOT IN ('RESERVADA {i}', 'OCULTA {i}')"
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
                     'entry_share', 'sync_conflict', 'budget_line', 'fx_rate', \
                     'external_participant', 'installment_plan', 'installment')",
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
