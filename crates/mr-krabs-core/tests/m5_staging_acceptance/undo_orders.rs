//! Criterion 34 for every order of events, against a model of its own: which date of a recurring
//! item is due after the undo of an import that paid one.

use pretty_assertions::assert_eq;

use super::commit::expense;
use super::undo::with;
use super::*;

/// The fifth of each month from October 2026.
const DATES: [&str; 8] = [
    "2026-10-05",
    "2026-11-05",
    "2026-12-05",
    "2027-01-05",
    "2027-02-05",
    "2027-03-05",
    "2027-04-05",
    "2027-05-05",
];
const NOVEMBER: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    /// The import's transaction of each month.
    Import(usize),
    /// The last one recorded by hand from an item.
    Hand,
}

/// What the user can do. An item goes by its place in the model.
#[derive(Clone, Copy, Debug)]
enum Step {
    Pay(usize),
    Skip(usize),
    DeleteItem(usize),
    Refund(Who),
    /// Makes a refund an expense again, if it is one, and links it to the date due of an item.
    Link(Who, usize),
    Unlink(Who),
    Delete(Who),
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Expense,
    Refund,
    Deleted,
}

#[derive(Clone)]
struct Tx {
    who: Who,
    id: Value,
    month: usize,
    state: State,
    /// The item and the month it is linked to.
    pays: Option<(usize, usize)>,
}

#[derive(Clone)]
struct Item {
    id: Value,
    first: usize,
    /// Its months paid or skipped, from the first: true when a transaction of the import paid it.
    paid: Vec<bool>,
    is_gone: bool,
}

impl Item {
    fn due(&self) -> usize {
        self.first + self.paid.len()
    }
}

#[derive(Clone)]
struct Model {
    items: Vec<Item>,
    txs: Vec<Tx>,
}

impl Model {
    /// The date due of each item, and nothing for one that is gone.
    fn due(&self) -> Vec<Value> {
        let due = |i: &Item| (!i.is_gone).then(|| DATES[i.due()]);
        self.items.iter().map(|i| json!(due(i))).collect()
    }
    /// What the undo has to leave, and how many items it moves: no month at the end of an item
    /// that only the import paid.
    fn undone(&self) -> (Self, usize) {
        let mut model = self.clone();
        let mut moved = 0;
        for item in model.items.iter_mut().filter(|i| !i.is_gone) {
            let before = item.paid.len();
            while item.paid.last() == Some(&true) {
                item.paid.pop();
            }
            moved += usize::from(item.paid.len() != before);
        }
        (model, moved)
    }
    fn find(&mut self, who: Who) -> Option<&mut Tx> {
        self.txs.iter_mut().rev().find(|t| t.who == who)
    }
    /// The item and month that a transaction pays; a link to an item that is gone is none.
    fn paying(&mut self, who: Who) -> Option<(usize, usize)> {
        let pays = self.find(who)?.pays;
        pays.filter(|(item, _)| !self.items[*item].is_gone)
    }
}

/// The same database in another folder.
fn copy(env: &Env, name: &str) -> Env {
    let dir = env
        .dir
        .with_file_name(format!("mrk-k1-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for file in ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"] {
        if env.dir.join(file).exists() {
            std::fs::copy(env.dir.join(file), dir.join(file)).unwrap();
        }
    }
    Env {
        app: App::open(&dir.join("mrkrabs.sqlite")).unwrap(),
        dir,
        accounts: env.accounts.clone(),
    }
}

/// Takes the step in both, or says that nobody could take it now.
fn take(env: &mut Env, model: &mut Model, step: Step) -> bool {
    let input = |env: &Env, tx: &Tx, kind: &str| {
        let mut input = expense(env, "checking", DATES[tx.month], "Arriendo", 400_000);
        input["categoryId"] = json!(housing());
        input["type"] = json!(kind);
        json!({ "id": tx.id, "input": input })
    };
    let occurrence = |item: &Item| {
        let date = DATES[item.due()];
        json!({ "ruleId": item.id, "occurrenceDate": date })
    };
    if let Step::Pay(i) | Step::Skip(i) | Step::DeleteItem(i) | Step::Link(_, i) = step
        && model.items[i].is_gone
    {
        return false;
    }
    match step {
        Step::Pay(i) => {
            let item = &mut model.items[i];
            let mut post = occurrence(item);
            post["date"] = post["occurrenceDate"].clone();
            post["amount"] = clp(400_000);
            let id = env.ok("recurring_post", json!({ "input": post }))["id"].clone();
            model.txs.push(Tx {
                who: Who::Hand,
                id,
                month: item.due(),
                state: State::Expense,
                pays: Some((i, item.due())),
            });
            item.paid.push(false);
        }
        Step::Skip(i) => {
            let item = &mut model.items[i];
            env.ok("recurring_skip", json!({ "input": occurrence(item) }));
            item.paid.push(false);
        }
        Step::DeleteItem(i) => {
            env.ok("recurring_delete", json!({ "id": model.items[i].id }));
            model.items[i].is_gone = true;
        }
        Step::Refund(who) => {
            let paying = model.paying(who);
            let Some(tx) = model.find(who).filter(|t| t.state == State::Expense) else {
                return false;
            };
            env.ok("tx_update", input(env, tx, "refund"));
            (tx.state, tx.pays) = (State::Refund, None);
            // The last month that was paid is due again.
            if let Some((i, month)) = paying
                && month + 1 == model.items[i].due()
            {
                model.items[i].paid.pop();
            }
        }
        Step::Link(who, i) => {
            let is_paying = model.paying(who).is_some();
            let item = model.items[i].clone();
            // A transaction pays only the date it falls on.
            let is_free = |t: &&mut Tx| t.state != State::Deleted && t.month == item.due();
            let Some(tx) = model.find(who).filter(is_free).filter(|_| !is_paying) else {
                return false;
            };
            if tx.state == State::Refund {
                env.ok("tx_update", input(env, tx, "expense"));
            }
            let mut link = occurrence(&item);
            link["entryId"] = tx.id.clone();
            env.ok("recurring_link", json!({ "input": link }));
            (tx.state, tx.pays) = (State::Expense, Some((i, item.due())));
            model.items[i].paid.push(who != Who::Hand);
        }
        Step::Unlink(who) => {
            // Its date still counts as paid.
            if model.paying(who).is_none() {
                return false;
            }
            let Some(tx) = model.find(who).filter(|t| t.state == State::Expense) else {
                return false;
            };
            let mut input = input(env, tx, "expense");
            input["input"]["recurringLink"] = json!({ "ruleId": null });
            env.ok("tx_update", input);
            tx.pays = None;
        }
        Step::Delete(who) => {
            // Its date still counts as paid.
            let Some(tx) = model.find(who).filter(|t| t.state != State::Deleted) else {
                return false;
            };
            env.ok("tx_delete", json!({ "id": tx.id }));
            tx.state = State::Deleted;
        }
    }
    true
}

/// The date due of each item of the model.
fn due(env: &mut Env, model: &Model) -> Vec<Value> {
    let items = array(&env.ok("recurring_list", json!({})));
    let due = |i: &Item| {
        let found = items.iter().find(|shown| shown["id"] == i.id);
        found.map_or(Value::Null, |shown| shown["nextDate"].clone())
    };
    model.items.iter().map(due).collect()
}

struct Walk {
    batch: Value,
    steps: Vec<Step>,
    name: String,
    count: usize,
    wrong: Vec<String>,
}

impl Walk {
    /// Takes one step, undoes the import, and goes on from the step with each one more.
    fn visit(&mut self, from: &Env, model: &Model, step: Step, taken: &[Step], more: usize) {
        let mut env = copy(from, &format!("{}-{more}", self.name));
        let mut model = model.clone();
        if !take(&mut env, &mut model, step) {
            return;
        }
        let taken = [taken, &[step]].concat();
        assert_eq!(
            due(&mut env, &model),
            model.due(),
            "before the undo: {taken:?}"
        );
        self.count += 1;
        let (from, mut undone) = match more {
            0 => (None, env),
            _ => (Some(copy(&env, &format!("{}-from-{more}", self.name))), env),
        };
        let preview = undone.ok("import_undo_preview", json!({ "id": self.batch }));
        let answer = undone.ok("import_undo", with(&preview));
        assert_eq!(answer["type"], "undone", "{taken:?}");
        let (wanted, moved) = model.undone();
        let got = json!([
            due(&mut undone, &model),
            preview["unpaidRecurring"]["count"]
        ]);
        let wanted = json!([wanted.due(), moved]);
        if got != wanted {
            self.wrong.push(format!("{taken:?}: {got}, not {wanted}"));
        }
        // The last step needs no copy to go on from.
        if let Some(from) = from {
            for next in self.steps.clone() {
                self.visit(&from, &model, next, &taken, more - 1);
            }
        }
    }
}

/// Every order of up to `most` steps after an import that paid the first month of each item, with
/// one line more, of December, that is only recorded.
fn every_order(name: &str, items: usize, most: usize) {
    let mut env = Env::new(name);
    let mut model = Model {
        items: Vec::new(),
        txs: Vec::new(),
    };
    let mut csv = "Fecha;Detalle;Monto\n".to_owned();
    // The first is due in November, and the second, for the same bill, since October.
    for (first, amount, text) in [
        (NOVEMBER, 400_000, "ARRIENDO"),
        (0, 390_000, "ARRIENDO VIEJO"),
    ]
    .into_iter()
    .take(items)
    {
        let input = json!({ "name": text, "kind": "bill",
            "template": { "type": "expense", "accountId": env.accounts["checking"],
                "categoryId": housing() },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": DATES[first],
            "amount": { "mode": "exact", "amount": clp(amount) } });
        let id = env.ok("recurring_upsert", json!({ "input": input }))["id"].clone();
        csv += &format!("05/{}/2026;{text};-{amount}\n", 10 + first);
        model.items.push(Item {
            id,
            first,
            paid: vec![true],
            is_gone: false,
        });
    }
    csv += "05/12/2026;ARRIENDO;-400000\n";
    let batch = env.stage_csv("meses.csv", "checking", &csv);
    let last = u32::try_from(items).unwrap() + 2;
    env.change(&batch, &[last], json!({ "categoryId": housing() }));
    env.record(&batch);
    let firsts = model.items.iter().enumerate();
    let mut months: Vec<_> = firsts.map(|(i, x)| (x.first, Some((i, x.first)))).collect();
    months.push((NOVEMBER + 1, None));
    for (row, (month, pays)) in (2..).zip(months) {
        model.txs.push(Tx {
            who: Who::Import(month),
            id: env.row(&batch, row)["matchedEntryId"].clone(),
            month,
            state: State::Expense,
            pays,
        });
    }
    assert_eq!(due(&mut env, &model), model.due());

    let mut steps = Vec::new();
    for i in 0..items {
        steps.extend([Step::Pay(i), Step::Skip(i), Step::DeleteItem(i)]);
    }
    let whos = model.txs.iter().map(|t| t.who).chain([Who::Hand]);
    for who in whos {
        steps.extend([Step::Refund(who), Step::Delete(who)]);
        // With one item, four steps of these too take over a minute (3,364 orders, all right).
        if items > 1 {
            steps.push(Step::Unlink(who));
        }
        steps.extend((0..items).map(|i| Step::Link(who, i)));
    }
    // One thread for each first step.
    let walks = std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for (i, &first) in steps.iter().enumerate() {
            let (env, model) = (copy(&env, &format!("{name}-{i}")), model.clone());
            let mut walk = Walk {
                batch: batch["id"].clone(),
                steps: steps.clone(),
                name: format!("{name}-{i}"),
                count: 0,
                wrong: Vec::new(),
            };
            threads.push(scope.spawn(move || {
                walk.visit(&env, &model, first, &[], most - 1);
                walk
            }));
        }
        let walks = threads.into_iter().map(|t| t.join().unwrap());
        walks.collect::<Vec<_>>()
    });
    let count: usize = walks.iter().map(|w| w.count).sum();
    let wrong: Vec<_> = walks.into_iter().flat_map(|w| w.wrong).collect();
    println!("{name}: {count} orders");
    assert!(
        wrong.is_empty(),
        "{} of {count}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(count > 1_000, "only {count} orders");
}

#[test]
fn c34_every_order_of_four_steps_leaves_due_what_nothing_that_stays_paid() {
    every_order("orders-one", 1, 4);
}

/// Of two items for the same bill: a payment can go from one to the other, on the same date too.
#[test]
fn c34_every_order_of_three_steps_with_two_items_goes_by_each_ones_payments() {
    every_order("orders-two", 2, 3);
}
