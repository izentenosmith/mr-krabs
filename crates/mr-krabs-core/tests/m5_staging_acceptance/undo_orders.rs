//! Criterion 34 for every order of events, against a model of its own: which date of a recurring
//! item is due after the undo of an import that paid one.

use pretty_assertions::assert_eq;

use super::commit::expense;
use super::undo::with;
use super::*;

/// Two months of a bill. The import pays November; December's line is only recorded.
const TWO: &str =
    "Fecha;Detalle;Monto\n05/11/2026;ARRIENDO;-400.000\n05/12/2026;ARRIENDO;-400.000\n";
const DATES: [&str; 7] = [
    "2026-11-05",
    "2026-12-05",
    "2027-01-05",
    "2027-02-05",
    "2027-03-05",
    "2027-04-05",
    "2027-05-05",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    /// The import's transaction of each month.
    Import(usize),
    /// The last one recorded by hand from the item.
    Hand,
}
const ALL: [Who; 3] = [Who::Import(0), Who::Import(1), Who::Hand];

#[derive(Clone, Copy, Debug)]
enum Step {
    Pay,
    Skip,
    Refund(Who),
    /// Makes a refund an expense again, if it is one, and links it to the date due.
    Link(Who),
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
    /// The place in `paid` of the date it is linked to.
    pays: Option<usize>,
}

/// The dates paid or skipped, oldest first: true for one that a transaction of the import paid.
#[derive(Clone)]
struct Model {
    paid: Vec<bool>,
    txs: Vec<Tx>,
}

impl Model {
    fn due(&self) -> &'static str {
        DATES[self.paid.len()]
    }
    /// What the undo has to leave: no date at the end that only the import paid.
    fn undone(&self) -> Self {
        let mut model = self.clone();
        while model.paid.last() == Some(&true) {
            model.paid.pop();
        }
        model
    }
    fn find(&mut self, who: Who) -> Option<&mut Tx> {
        self.txs.iter_mut().rev().find(|t| t.who == who)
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
fn take(env: &mut Env, model: &mut Model, item: &Value, step: Step) -> bool {
    let due = model.paid.len();
    let occurrence = json!({ "ruleId": item, "occurrenceDate": model.due() });
    let input = |env: &Env, tx: &Tx, kind: &str| {
        let mut input = expense(env, "checking", DATES[tx.month], "Arriendo", 400_000);
        input["categoryId"] = json!(housing());
        input["type"] = json!(kind);
        json!({ "id": tx.id, "input": input })
    };
    match step {
        Step::Pay => {
            let mut post = occurrence;
            post["date"] = json!(model.due());
            post["amount"] = clp(400_000);
            let id = env.ok("recurring_post", json!({ "input": post }))["id"].clone();
            model.paid.push(false);
            model.txs.push(Tx {
                who: Who::Hand,
                id,
                month: due,
                state: State::Expense,
                pays: Some(due),
            });
        }
        Step::Skip => {
            env.ok("recurring_skip", json!({ "input": occurrence }));
            model.paid.push(false);
        }
        Step::Refund(who) => {
            let Some(tx) = model.find(who).filter(|t| t.state == State::Expense) else {
                return false;
            };
            env.ok("tx_update", input(env, tx, "refund"));
            tx.state = State::Refund;
            if tx.pays.take().is_some_and(|date| date + 1 == due) {
                model.paid.pop();
            }
        }
        Step::Link(who) => {
            // A transaction pays only the date it falls on.
            let free =
                |t: &&mut Tx| t.state != State::Deleted && t.pays.is_none() && t.month == due;
            let Some(tx) = model.find(who).filter(free) else {
                return false;
            };
            if tx.state == State::Refund {
                env.ok("tx_update", input(env, tx, "expense"));
            }
            let mut link = occurrence;
            link["entryId"] = tx.id.clone();
            env.ok("recurring_link", json!({ "input": link }));
            (tx.state, tx.pays) = (State::Expense, Some(due));
            model.paid.push(who != Who::Hand);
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

struct Walk {
    item: Value,
    batch: Value,
    steps: Vec<Step>,
    name: String,
    count: usize,
    wrong: Vec<String>,
}

impl Walk {
    /// Undoes the import after these steps, then goes on with each step more.
    fn visit(&mut self, env: &Env, model: &Model, taken: &mut Vec<Step>, more: usize) {
        self.count += 1;
        let mut undone = copy(env, &format!("{}-undo", self.name));
        let preview = undone.ok("import_undo_preview", json!({ "id": self.batch }));
        let answer = undone.ok("import_undo", with(&preview));
        assert_eq!(answer["type"], "undone", "{taken:?}");
        let wanted = model.undone();
        let moved = usize::from(wanted.paid.len() != model.paid.len());
        let got = json!([next(&mut undone), preview["unpaidRecurring"]["count"]]);
        if got != json!([wanted.due(), moved]) {
            let wanted = wanted.due();
            self.wrong.push(format!("{taken:?}: {got}, not {wanted}"));
        }
        if more == 0 {
            return;
        }
        for step in self.steps.clone() {
            let mut env = copy(env, &format!("{}-{more}", self.name));
            let mut model = model.clone();
            if take(&mut env, &mut model, &self.item, step) {
                taken.push(step);
                assert_eq!(next(&mut env), model.due(), "before the undo: {taken:?}");
                self.visit(&env, &model, taken, more - 1);
                taken.pop();
            }
        }
    }
}

fn next(env: &mut Env) -> Value {
    env.ok("recurring_list", json!({}))[0]["nextDate"].clone()
}

#[test]
fn c34_every_order_of_four_steps_leaves_due_what_nothing_that_stays_paid() {
    let mut env = Env::new("undo-orders");
    let item = env.bill("checking", &Value::Null)["id"].clone();
    let batch = env.stage_csv("dos.csv", "checking", TWO);
    env.change(&batch, &[3], json!({ "categoryId": housing() }));
    env.record(&batch);
    let tx = |env: &mut Env, month: usize| Tx {
        who: Who::Import(month),
        id: env.row(&batch, [2, 3][month])["matchedEntryId"].clone(),
        month,
        state: State::Expense,
        pays: (month == 0).then_some(0),
    };
    let model = Model {
        paid: vec![true],
        txs: vec![tx(&mut env, 0), tx(&mut env, 1)],
    };
    assert_eq!(next(&mut env), model.due());

    let mut steps = vec![Step::Pay, Step::Skip];
    for who in ALL {
        steps.extend([Step::Refund(who), Step::Link(who), Step::Delete(who)]);
    }
    // One thread for each first step.
    let walks = std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for (i, &first) in steps.iter().enumerate() {
            let (mut env, mut model) = (copy(&env, &format!("orders-{i}")), model.clone());
            let mut walk = Walk {
                item: item.clone(),
                batch: batch["id"].clone(),
                steps: steps.clone(),
                name: format!("orders-{i}"),
                count: 0,
                wrong: Vec::new(),
            };
            threads.push(scope.spawn(move || {
                if take(&mut env, &mut model, &walk.item, first) {
                    assert_eq!(next(&mut env), model.due(), "before the undo: {first:?}");
                    walk.visit(&env, &model, &mut vec![first], 3);
                }
                walk
            }));
        }
        let walks = threads.into_iter().map(|t| t.join().unwrap());
        walks.collect::<Vec<_>>()
    });
    let count: usize = walks.iter().map(|w| w.count).sum();
    let wrong: Vec<_> = walks.into_iter().flat_map(|w| w.wrong).collect();
    println!("{count} orders");
    assert!(
        wrong.is_empty(),
        "{} of {count}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(count > 1_000, "only {count} orders");
}
