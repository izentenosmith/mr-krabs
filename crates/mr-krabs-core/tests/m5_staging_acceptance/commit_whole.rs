//! That Commit is all or nothing, and what it keeps, logs and forgets (REQ-512, REQ-520):
//! criteria 16 to 26 of Commit's brief.

use pretty_assertions::assert_eq;

use super::commit::done;
use super::edits::{NAMES, salary};
use super::*;

const MIXED: &str = "Fecha;Detalle;Monto;Categoría\n\
                     10/11/2026;KIOSCO;-5.000;Súper\n\
                     11/11/2026;FERIA;-6.000;Verduras\n\
                     12/11/2026;ABONO;7.000;\n";

/// A review with two names resolved, ready to commit.
fn ready(env: &mut Env, account: &str) -> Value {
    let batch = env.stage_csv("nov.csv", account, MIXED);
    env.resolve(&batch, "Súper", "charges", &food());
    env.resolve(&batch, "Verduras", "charges", &pharmacy());
    env.change(&batch, &[4], json!({ "categoryId": salary() }));
    assert_eq!(env.get(&batch)["canCommit"], true);
    batch
}

/// Whether a word is anywhere in the database file or its log.
fn holds(env: &Env, word: &str) -> bool {
    let files = ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"].map(|f| env.dir.join(f));
    files.iter().any(|f| {
        let bytes = std::fs::read(f).unwrap_or_default();
        bytes.windows(word.len()).any(|w| w == word.as_bytes())
    })
}

// ───────────────────────────── all or nothing ─────────────────────────────

#[test]
fn c16_a_failure_while_saving_leaves_everything_as_it_was() {
    let mut env = Env::new("commit-16");
    let batch = ready(&mut env, "checking");
    let commit = json!({ "id": batch["id"] });
    // With room for only one of something, the second one fails: an entry, a remembered name, a
    // row that is cleared, and the import's own record in the log.
    for index in [
        "journal_entry(kind) WHERE import_batch_id IS NOT NULL",
        "import_category_mapping(profile_id)",
        "import_row(batch_id) WHERE description IS NULL",
        "change_log(op) WHERE entity IN ('import_batch', 'import_profile')",
    ] {
        env.sql(&format!("CREATE UNIQUE INDEX stop ON {index}"));
        let error = env.refused("import_commit", commit.clone());
        assert_eq!(error.code, ErrorCode::Internal, "{index}");
        env.sql("DROP INDEX stop");
    }
    assert_eq!(done(&env.record(&batch)), json!([3, 0, 0]));
}

#[test]
fn c16_a_balance_out_of_range_is_refused_whole() {
    let mut env = Env::new("commit-16-range");
    let entry = env.spend("checking", "2026-10-01", "Enorme", 1);
    let batch = ready(&mut env, "checking");
    let huge = |minor: i64| {
        format!(
            "UPDATE posting SET amount_minor = CASE WHEN account_id IS NULL THEN {minor}
                 ELSE -{minor} END WHERE entry_id = '{entry}'"
        )
    };
    env.sql(&huge(i64::MAX - 5_000));
    let error = env.refused("import_commit", json!({ "id": batch["id"] }));
    assert_eq!(error.code, ErrorCode::Validation);
    env.sql(&huge(1));
    env.record(&batch);
}

/// Shared rows log more changes than the counter of one stamp holds (X-537).
#[test]
fn c17_many_rows_are_committed_with_the_clock_behind() {
    let mut env = Env::new("commit-17");
    let batch = many_shared(&mut env, "checking", 20_000);
    env.sql(
        "UPDATE change_log SET hlc = (SELECT max(hlc) FROM change_log) + (3600000 << 16)
         WHERE seq = (SELECT max(seq) FROM change_log)",
    );
    let ahead = "SELECT CAST(max(hlc >> 16) AS TEXT) FROM change_log";
    let before = env.lines(ahead);
    assert_eq!(env.record(&batch)["createdCount"], 20_000);
    // The counter did fill up, and every change still comes after the one before.
    assert_ne!(env.lines(ahead), before);
    let out_of_order = "SELECT CAST(seq AS TEXT) FROM
        (SELECT seq, hlc, lag(hlc) OVER (ORDER BY seq) AS last FROM change_log)
        WHERE hlc <= last";
    assert_eq!(env.lines(out_of_order), Vec::<String>::new());
}

// ───────────────────────────── what is kept and what is forgotten ─────────────────────────────

#[test]
fn c18_the_rows_keep_what_recognises_them_again() {
    let mut env = Env::new("commit-18");
    let sofa = json!({ "type": "installment_purchase", "accountId": env.accounts["card"],
        "categoryId": food(), "price": clp(30_000), "installments": 3,
        "installmentAmount": clp(10_000), "firstDueMonth": "2026-10",
        "date": "2026-10-02", "description": "Sofa" });
    env.ok("tx_create", json!({ "input": sofa }));
    let coffee = env.spend("card", "2026-11-04", "Cafe", 800);
    let csv = "Fecha;Detalle;Monto;Cuota\n\
               02/11/2026;SOFA;-10.000;02/03\n\
               03/11/2026;KIOSCO;-700;\n\
               04/11/2026;CAFE;-800;\n\
               05/11/2026;DEVUELTO;-900;\n\
               06/11/2026;OMITIDO;-950;\n";
    let batch = env.stage_csv("uno.csv", "card", csv);
    env.change(&batch, &[5], json!({ "direction": "credit" }));
    let create = json!({ "choice": { "type": "create" }, "categoryId": food() });
    env.change(&batch, &[3, 5], create);
    env.choose(&batch, 6, json!({ "type": "skip" }));
    let before = env.rows(&batch);
    env.record(&batch);

    let rows = env.rows(&batch);
    let kept = |rows: &[Value]| -> Vec<Value> {
        let rows = rows.iter();
        rows.map(|r| {
            json!([
                r["line"],
                r["accountId"],
                r["date"],
                r["decision"],
                r["installmentId"]
            ])
        })
        .collect()
    };
    assert_eq!(kept(&rows), kept(&before));
    let created = |line: u32| {
        let id = text(&at(&rows, line)["matchedEntryId"]);
        env.lines(&format!(
            "SELECT description FROM journal_entry WHERE id = '{id}'"
        ))
    };
    assert_eq!(created(3), ["KIOSCO"]);
    assert_eq!(created(5), ["DEVUELTO"]);
    assert_eq!(at(&rows, 4)["matchedEntryId"], json!(coffee));
    assert!(at(&rows, 2)["installmentId"].is_string());
    let turned = env.lines("SELECT CAST(row_no AS TEXT) FROM import_row WHERE is_flipped = 1");
    assert_eq!(turned, ["5"]);

    let again = env.stage_csv("dos.csv", "card", csv);
    let again: Vec<Value> = env
        .rows(&again)
        .iter()
        .map(|r| r["seenBefore"].clone())
        .collect();
    assert_eq!(
        again,
        ["imported", "imported", "imported", "imported", "skipped"]
    );
}

#[test]
fn c19_no_text_of_the_file_is_left() {
    let mut env = Env::new("commit-19");
    let split = env.household();
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               10/11/2026;SECRETOUNO;-5.000;RUBROUNO\n\
               11/11/2026;SECRETODOS;-6.000;\n\
               CELDAUNO;SECRETOTRES;-7.000;\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    let typed = json!({ "description": "Recordado", "categoryId": food() });
    env.change(&batch, &[2], typed);
    let typed = json!({ "description": "TEXTOUNO", "memo": "NOTAUNO", "categoryId": food() });
    env.change(&batch, &[3], typed);
    let mut friend = split;
    friend["parts"][1] = json!({ "newParticipantName": "AMISTADUNO" });
    env.share(&batch, &[3], &friend);
    env.change(&batch, &[3, 4], json!({ "choice": { "type": "skip" } }));
    let words = [
        "SECRETOUNO",
        "RUBROUNO",
        "SECRETODOS",
        "TEXTOUNO",
        "NOTAUNO",
        "AMISTADUNO",
        "CELDAUNO",
        "SECRETOTRES",
    ];
    for word in words {
        assert!(holds(&env, word), "{word} was never there");
    }
    env.record(&batch);
    for word in words {
        assert!(!holds(&env, word), "{word} is still there");
    }
    assert_eq!(env.tx_at(&batch, 2)["description"], "Recordado");
    // Nor the amounts.
    let amounts = "SELECT id FROM import_row WHERE amount_minor IS NOT NULL
                       OR cash_price_minor IS NOT NULL";
    assert_eq!(env.lines(amounts), Vec::<String>::new());
    let left =
        env.tables(|t| ["import_row_candidate", "import_row_share", "import_name"].contains(&t));
    // The split a row was committed with stays, by who and not by a new name.
    assert!(
        left.iter().all(|r| r.starts_with("import_row_share")),
        "{left:?}"
    );
}

#[test]
fn c20_a_committed_import_shows_what_it_was_committed_with() {
    let mut env = Env::new("commit-20");
    let split = env.household();
    let item = env.bill("mine", &split);
    let csv = "Fecha;Detalle;Monto\n\
               05/11/2026;ARRIENDO;-400.000\n\
               06/11/2026;KIOSCO;-3.000\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    env.change(&batch, &[3], json!({ "categoryId": pharmacy() }));
    env.share(&batch, &[3], &split);
    let shown = |env: &mut Env| -> Vec<Value> {
        let rows = env.rows(&batch);
        rows.iter()
            .map(|r| {
                json!([
                    r["categoryId"],
                    r["split"],
                    r["recurringRuleId"],
                    r["categorySource"]
                ])
            })
            .collect()
    };
    let before = shown(&mut env);
    let committed = env.record(&batch);
    assert_eq!(shown(&mut env), before);

    let changed = json!({ "id": item["id"], "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": env.accounts["mine"],
            "categoryId": food() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-12-05", "split": null,
        "amount": { "mode": "exact", "amount": clp(500_000) } });
    env.ok("recurring_upsert", json!({ "input": changed }));
    assert_eq!(shown(&mut env), before);
    env.ok("recurring_delete", json!({ "id": item["id"] }));
    let archive = json!({ "id": pharmacy(), "archived": true });
    env.ok("category_archive", json!({ "input": archive }));
    let after = shown(&mut env);
    assert_eq!(after[1], before[1]);
    assert_eq!(after[0][0], before[0][0]);
    let now = env.get(&batch);
    for field in ["counts", "transactionCount", "createdCount", "canCommit"] {
        assert_eq!(now[field], committed[field], "{field}");
    }
}

#[test]
fn c21_the_format_remembers_the_names_by_the_account_of_then() {
    for (scope, account, remembered) in [
        ("household", "checking", 2),
        ("household", "hidden", 0),
        ("device", "hidden", 2),
    ] {
        let mut env = Env::new(&format!("commit-21-{scope}-{account}"));
        env.own("hidden", "checking", "private");
        // Staged for the other one, and moved: only the last account counts.
        let staged = match account {
            "hidden" => "checking",
            _ => "hidden",
        };
        let mut input = env.stage_input("nov.csv", staged, NAMES.as_bytes(), mapping_of(NAMES));
        input["profile"]["scope"] = json!(scope);
        let batch = env.ok("import_stage", json!({ "input": input }));
        let input = json!({ "batchId": batch["id"], "accountId": env.accounts[account] });
        env.ok("import_account_set", json!({ "input": input }));
        env.resolve(&batch, "Súper", "charges", &food());
        env.resolve(&batch, "Pega", "credits", &salary());
        env.change(&batch, &[4], json!({ "categoryId": salary() }));
        env.change(&batch, &[6], json!({ "categoryId": food() }));
        let names = |env: &mut Env| array(&env.ok("import_mapping_list", json!({})));
        assert_eq!(names(&mut env).len(), 0);
        env.record(&batch);
        let names = names(&mut env);
        assert_eq!(names.len(), remembered, "{scope} {account}");
        // The next file of that format knows them.
        let csv = NAMES.replace("/11/", "/12/");
        let mut next = env.stage_input("dic.csv", account, csv.as_bytes(), mapping_of(&csv));
        next["profile"] = json!({ "type": "saved", "id": batch["profileId"] });
        let next = env.ok("import_stage", json!({ "input": next }));
        let unknown = env.unknown(&next).into_iter();
        let unknown: Vec<Value> = unknown
            .map(|n| json!([n["name"], n["chargeCount"], n["creditCount"]]))
            .collect();
        // Nobody said what a credit of "Súper" is.
        let wanted = match remembered {
            2 => json!([["SUPER", 0, 1]]),
            _ => json!([["Súper", 2, 1], ["Pega", 0, 1]]),
        };
        assert_eq!(json!(unknown), wanted, "{scope} {account}");
    }
}

#[test]
fn c21_a_name_said_again_takes_the_place_of_the_remembered_one() {
    let mut env = Env::new("commit-21-again");
    let first = ready(&mut env, "checking");
    env.record(&first);
    let csv = MIXED.replace("/11/", "/12/").replace("Verduras", "SUPER");
    let mut input = env.stage_input("dic.csv", "checking", csv.as_bytes(), mapping_of(&csv));
    input["profile"] = json!({ "type": "saved", "id": first["profileId"] });
    let next = env.ok("import_stage", json!({ "input": input }));
    env.change(&next, &[4], json!({ "categoryId": salary() }));
    // One a discarded review resolved is never remembered.
    let discarded = env.stage_csv("otro.csv", "savings", NAMES);
    env.resolve(&discarded, "Súper", "both", &food());
    env.ok("import_discard", json!({ "id": discarded["id"] }));
    let names = "SELECT source_name || ' ' || category_id FROM import_category_mapping
                     WHERE deleted = 0 ORDER BY 1";
    let wanted = [
        format!("Súper {}", food()),
        format!("Verduras {}", pharmacy()),
    ];
    assert_eq!(env.lines(names), wanted);
    env.record(&next);
    assert_eq!(env.lines(names), wanted);
}

// ───────────────────────────── the change log ─────────────────────────────

/// `entity id`, with every replicated row as it is.
pub(super) fn replicated(env: &Env) -> BTreeMap<String, String> {
    let raw = env.raw();
    let mut rows = BTreeMap::new();
    for table in raw.table_names().unwrap() {
        let sql = format!("SELECT * FROM {table}");
        let mut stmt = raw.connection().prepare(&sql).unwrap();
        let names: Vec<String> = stmt
            .column_names()
            .iter()
            .map(|n| (*n).to_owned())
            .collect();
        let of = |name: &str| names.iter().position(|n| n == name);
        let (Some(id), Some(hlc)) = (of("id"), of("hlc")) else {
            continue;
        };
        let device = of("hlc_device").unwrap();
        let found = stmt.query_map([], |r| {
            let kept = (0..names.len()).filter(|i| *i != hlc && *i != device);
            let cells = kept.map(|i| format!("{}={:?}|", names[i], r.get_ref(i).unwrap()));
            Ok((r.get::<_, String>(id)?, cells.collect::<String>()))
        });
        for (id, row) in found.unwrap().map(Result::unwrap) {
            rows.insert(format!("{table} {id}"), row);
        }
    }
    rows
}

#[test]
fn c22_the_import_is_logged_whole_and_as_private_as_what_it_wrote() {
    for (account, other, label) in [
        ("checking", "savings", "household"),
        ("checking", "hidden", "private"),
        ("hidden", "savings", "private"),
    ] {
        let mut env = Env::new(&format!("commit-22-{account}-{other}"));
        env.own("hidden", "checking", "private");
        let csv = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n11/11/2026;TRASPASO;-6.000\n";
        let batch = env.stage_csv("nov.csv", account, csv);
        env.change(&batch, &[2], json!({ "categoryId": food() }));
        let to = json!({ "type": "transfer", "accountId": env.accounts[other] });
        env.choose(&batch, 3, to);
        let before = env.logged(0).len();
        env.record(&batch);
        let logged = env.logged(before);
        let of_import: Vec<&String> = logged.iter().filter(|l| l.starts_with("import_")).collect();
        assert_eq!(of_import, [&format!("import_batch|upsert|{label}")]);
        if account == "hidden" {
            assert!(logged.iter().all(|l| l.ends_with("|private")), "{logged:?}");
        }
        let fields = env.lines(&format!(
            "SELECT j.key FROM change_log c, json_each(c.fields_json) j
                 WHERE c.entity = 'import_batch' AND c.entity_id = '{}'",
            text(&batch["id"])
        ));
        for field in [
            "file_name",
            "account_id",
            "status",
            "committed_at",
            "created_count",
        ] {
            assert!(fields.iter().any(|f| f == field), "{field} in {fields:?}");
        }
    }
}

#[test]
fn c23_every_replicated_change_is_logged_and_nothing_else_is() {
    let mut env = Env::new("commit-23");
    let split = env.household();
    env.bill("mine", &split);
    env.own("own card", "credit_card", "shared_full");
    let merged = env.spend("mine", "2026-11-09", "Cafe", 800);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let converted = env.spend("checking", "2026-11-12", "A mi cuenta", 9_000);
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               05/11/2026;ARRIENDO;-400.000;\n\
               09/11/2026;CAFE;-800;\n\
               10/11/2026;FERIA;-5.000;Verduras\n\
               12/11/2026;ABONO;9.000;\n\
               13/11/2026;TRASPASO;-2.000;\n";
    let batch = env.stage_csv("nov.csv", "mine", csv);
    env.resolve(&batch, "Verduras", "charges", &food());
    let mut friend = split.clone();
    friend["parts"][1] = json!({ "newParticipantName": "Amistad Inventada" });
    env.share(&batch, &[4], &friend);
    env.choose(&batch, 3, json!({ "type": "merge", "entryId": merged }));
    env.choose(
        &batch,
        5,
        json!({ "type": "convert", "entryId": converted }),
    );
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.choose(&batch, 6, to);
    let card = "Fecha;Detalle;Monto;Cuota\n01/11/2026;TELEVISOR;-10.000;01/03\n";
    let card = env.stage_csv("tarjeta.csv", "own card", card);
    env.change(&card, &[2], json!({ "categoryId": food() }));
    env.share(&card, &[2], &split);

    for review in [&batch, &card] {
        let before = replicated(&env);
        let skip = env.logged(0).len();
        env.record(review);
        let after = replicated(&env);
        let changed: BTreeSet<&String> = after
            .iter()
            .filter(|(id, row)| before.get(*id) != Some(row))
            .map(|(id, _)| id)
            .collect();
        let sql = "SELECT entity || ' ' || entity_id FROM change_log ORDER BY seq";
        let logged = env.lines(sql).split_off(skip);
        assert_eq!(logged.iter().collect::<BTreeSet<_>>(), changed);
    }
    let fields = |entry: &str| {
        env.lines(&format!(
            "SELECT c.entity || ' ' || group_concat(j.key, ' ') FROM change_log c,
                 json_each(c.fields_json) j
             WHERE c.op = 'upsert' AND c.seq > (SELECT max(seq) FROM change_log
                     WHERE entity_id IN (SELECT id FROM posting WHERE entry_id = '{entry}')
                         AND fields_json LIKE '%amount_minor%')
                 AND c.entity_id IN (SELECT id FROM posting WHERE entry_id = '{entry}'
                     UNION SELECT '{entry}')
             GROUP BY c.seq ORDER BY c.seq"
        ))
    };
    assert_eq!(fields(&merged), ["posting status"]);
    let wanted = "posting account_id category_id leg status";
    let mut turned: Vec<&str> = Vec::new();
    let found = fields(&converted);
    for line in &found {
        turned.extend(line.split(' '));
    }
    turned.sort_unstable();
    let mut wanted: Vec<&str> = wanted.split(' ').collect();
    wanted.sort_unstable();
    assert_eq!(turned, wanted);
}

// ───────────────────────────── progress, privacy and time ─────────────────────────────

#[test]
fn c24_commit_says_how_far_it_is_and_can_be_cancelled_until_it_saves() {
    let mut env = Env::new("commit-24");
    let batch = ready(&mut env, "checking");
    let commit = json!({ "id": batch["id"] });
    let control = env.app.import_control();
    for step in ["matching", "preparing"] {
        let reached = Arc::new(Mutex::new(false));
        let (stop, seen) = (control.clone(), Arc::clone(&reached));
        control.on_progress(move |p| {
            if p.is_some_and(|p| json!(p.step) == step && p.cancellable) {
                *seen.lock().unwrap() = stop.cancel();
            }
        });
        let error = env.refused("import_commit", commit.clone());
        assert_eq!(error.code, ErrorCode::ImportCancelled, "{step}");
        assert!(*reached.lock().unwrap(), "{step} was never reached");
        assert!(control.progress().is_none());
    }
    let heard = Arc::new(Mutex::new(Vec::new()));
    let (stop, sink) = (control.clone(), Arc::clone(&heard));
    control.on_progress(move |p| {
        if let Some(p) = p.filter(|p| !p.cancellable) {
            let step = json!([p.step, p.done, p.total]);
            sink.lock().unwrap().push((step, stop.cancel()));
        }
    });
    env.record(&batch);
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard[0], (json!(["saving", 0, 3]), false));
    assert_eq!(heard.last(), Some(&(json!(["saving", 3, 3]), false)));
    assert!(heard.iter().all(|(_, is_cancelled)| !is_cancelled));
}

#[test]
fn c25_neither_a_log_nor_an_error_says_what_the_import_holds() {
    let mut env = Env::new("commit-25");
    let log = Sink::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let csv = "Fecha;Detalle;Monto;Categoría\n\
               01/11/2026;Secreto Uno;-7.654.321;Rubro Oculto\n\
               02/11/2026;Secreto Dos;-8.765.432;Rubro Oculto\n";
    let mut errors = Vec::new();
    tracing::subscriber::with_default(subscriber, || {
        let batch = env.stage_csv("reservado.csv", "checking", csv);
        let commit = json!({ "id": batch["id"] });
        errors.push(env.refused("import_commit", commit.clone()));
        env.resolve(&batch, "Rubro Oculto", "charges", &food());
        for index in [
            "journal_entry(kind) WHERE import_batch_id IS NOT NULL",
            "import_row(batch_id) WHERE description IS NULL",
        ] {
            env.sql(&format!("CREATE UNIQUE INDEX stop ON {index}"));
            errors.push(env.refused("import_commit", commit.clone()));
            env.sql("DROP INDEX stop");
        }
        env.spend("checking", "2026-11-01", "Secreto uno", 7_654_321);
        assert_eq!(env.sent_back(&batch), [2]);
        env.choose(&batch, 2, json!({ "type": "create" }));
        env.record(&batch);
        errors.push(env.refused("import_commit", commit));
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("import_commit"));
    let said = format!("{log}{errors:?}{}", json!(errors)).to_lowercase();
    for word in [
        "reservado",
        ".csv",
        "secreto",
        "rubro",
        "oculto",
        "7654321",
        "7.654.321",
        "8765432",
        "8.765.432",
    ] {
        assert!(!said.contains(word), "{word}");
    }
}

/// A review of `rows` new movements, each with its category.
pub(super) fn many(env: &mut Env, rows: usize) -> Value {
    let file = sized::csv_of_movements(7, rows);
    let mapping = month_mapping(CHECKING);
    let batch = env.stage(&format!("{rows}.csv"), "checking", &file.bytes, mapping);
    let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
    let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
    let input = json!({ "batchId": batch["id"], "rows": every, "patch": patch });
    env.ok("import_rows_update", json!({ "input": input }));
    batch
}

/// A review of `rows` shared expenses, each the first of 12 cuotas on a card.
pub(super) fn many_shared(env: &mut Env, kind: &str, rows: usize) -> Value {
    env.own("own", kind, "shared_full");
    let mut csv = "Fecha;Detalle;Monto;Cuota\n".to_owned();
    for i in 0..rows {
        let cuota = if kind == "checking" { "" } else { "01/12" };
        csv += &format!(
            "{:02}/11/2026;TIENDA {i};-{};{cuota}\n",
            i % 28 + 1,
            1_000 + i
        );
    }
    let batch = env.stage_csv("nov.csv", "own", &csv);
    let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
    let input = json!({ "batchId": batch["id"], "rows": every,
                        "patch": { "categoryId": food() } });
    env.ok("import_rows_update", json!({ "input": input }));
    let split = env.household();
    let input = json!({ "batchId": batch["id"], "rows": every, "split": split });
    env.ok("import_rows_share", json!({ "input": input }));
    batch
}

#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn c26_commit_is_within_its_budget() {
    let mut slow = Vec::new();
    for (rows, most) in [(500, 2_000), (20_000, 30_000)] {
        let mut env = Env::new(&format!("commit-26-{rows}"));
        env.record_many();
        let batch = many(&mut env, rows);
        let commit = ("import_commit", json!({ "id": batch["id"] }));
        let answer = timed(&mut env, &mut slow, rows, commit, most);
        assert_eq!(answer["batch"]["createdCount"], rows);
    }
    assert!(slow.is_empty(), "{slow:#?}");
}

/// The rows that write the most: every expense shared, and every line the first of 12 cuotas.
#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn c26_shared_rows_and_purchases_are_within_it_too() {
    let mut slow = Vec::new();
    for (rows, most) in [(500_usize, 2_000), (20_000, 30_000)] {
        for kind in ["checking", "credit_card"] {
            let mut env = Env::new(&format!("commit-26-{kind}-{rows}"));
            env.record_many();
            let batch = many_shared(&mut env, kind, rows);
            let commit = ("import_commit", json!({ "id": batch["id"] }));
            let answer = timed(&mut env, &mut slow, rows, commit, most);
            assert_eq!(answer["batch"]["createdCount"], rows, "{kind}");
        }
    }
    assert!(slow.is_empty(), "{slow:#?}");
}
