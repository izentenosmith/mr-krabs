//! REQ-909 acceptance tests: the app lock's rules, end to end through the HTTP shell on a real
//! database file, with a fake chip and a Mac whose clock the test moves. Written from the brief
//! before the code. The paired Mac and the log are in the core's `pairing_acceptance/locked.rs`,
//! and the screen in the desktop app's `app-lock.acceptance.test.tsx`.

mod fakes;

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mr_krabs_core::api::ImportStep;
use mr_krabs_core::commands::COMMANDS;
use mr_krabs_core::{KeyRefusal, OpenAloneError};
use serde_json::{Value, json};

use fakes::*;

const ALLOWED: [&str; 2] = ["lock_status", "lock_unlock"];

#[tokio::test(flavor = "multi_thread")]
async fn lock_an_app_that_starts_locked_answers_after_an_approval() {
    let folder = Folder::sealed("tracer");
    let shell = start(&folder);
    shell.refuses("tx_list", list()).await;
    shell.is("locked").await;

    shell.unlock().await;
    assert_eq!(shell.ok("tx_list", list()).await["items"], json!([]));
    assert_eq!(
        shell.status().await,
        json!({ "state": "unlocked", "problem": null })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_every_command_but_the_two_allowed_is_refused() {
    let folder = Folder::sealed("catalogue");
    let shell = start(&folder);
    // Before the first approval, and after a later lock: there is an app behind it then.
    for is_opened in [false, true] {
        if is_opened {
            shell.unlock().await;
            shell.create_household().await;
            shell.lock().await;
        }
        let not_commands = ["no_such_command", "lock_statuses", "LOCK_STATUS"];
        for command in COMMANDS.iter().chain(&not_commands) {
            if ALLOWED.contains(command) {
                continue;
            }
            for args in [json!({}), json!({ "input": 7, "id": [], "query": "x" })] {
                shell.refuses(command, args).await;
            }
        }
        assert_refused("app_health", &shell.get("/api/health").await);
        shell.is("locked").await;
    }
    for command in ALLOWED {
        assert!(COMMANDS.contains(&command), "{command} is not a command");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_without_a_sealed_key_the_app_never_locks() {
    let folder = Folder::new("no-key");
    let shell = start(&folder);
    shell.create_household().await;
    shell.mac.lock(true);
    shell.mac.sleep(minutes(600));
    shell.mac.pass(minutes(600));
    shell.is_open().await;
    shell.ok("app_health", json!({})).await;
    assert_eq!(shell.call("no_such_command", json!({})).await.0, 404);
    // There is nothing to unlock, so nobody is asked.
    shell.ok("lock_unlock", json!({})).await;
    assert_eq!(shell.chip.asked(), 0);
    drop(shell);

    // The contrast: the same data with a key beside it.
    folder.seal();
    start(&folder).is_locked().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_nothing_is_opened_created_or_migrated_before_the_first_approval() {
    let assert_already_open = |folder: &Folder| {
        let second = try_start(folder).err();
        assert!(matches!(second, Some(OpenAloneError::AlreadyOpen)));
    };

    let empty = Folder::sealed("untouched-empty");
    let shell = start(&empty);
    shell.is_locked().await;
    assert!(!empty.database().exists(), "it created the database");
    assert_already_open(&empty);
    shell.unlock().await;
    shell.is_open().await;
    assert!(empty.database().exists());
    assert_already_open(&empty);

    // One with no migration applied yet, so opening it would write.
    let old = Folder::sealed("untouched-old");
    let raw = rusqlite::Connection::open(old.database()).unwrap();
    raw.execute_batch("PRAGMA journal_mode = WAL").unwrap();
    raw.close().unwrap();
    let before = old.contents();
    let shell = start(&old);
    shell.is_locked().await;
    shell.chip.answers(Err(KeyRefusal::Cancelled));
    shell.unlock().await;
    assert!(old.contents() == before, "it touched the database");
    assert_already_open(&old);
    shell.chip.answers(Ok(KEY));
    shell.unlock().await;
    shell.is_open().await;
    assert!(old.contents() != before, "opening it changes nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_it_locks_fifteen_minutes_after_the_last_use_and_not_a_second_before() {
    let folder = Folder::sealed("unused");
    let shell = unlocked(&folder).await;
    shell.mac.touch();
    shell.is_open().await;
    shell.mac.pass(minutes(15) - seconds(1));
    shell.is_open().await;
    shell.mac.pass(seconds(1));
    shell.is_locked().await;

    // Used all the time, it stays open for as long as that lasts.
    shell.mac.touch();
    shell.unlock().await;
    for _ in 0..40 {
        shell.mac.pass(minutes(1));
        shell.mac.touch();
        shell.is_open().await;
    }
    // The Mac is still used, but in another app.
    shell.mac.bring_to_front(false);
    for _ in 0..14 {
        shell.mac.pass(minutes(1));
        shell.mac.touch();
        shell.is_open().await;
    }
    shell.mac.pass(seconds(59));
    shell.mac.touch();
    shell.is_open().await;
    shell.mac.pass(seconds(1));
    shell.mac.touch();
    shell.is_locked().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_nothing_but_use_puts_it_off() {
    let folder = Folder::sealed("not-use");
    let shell = unlocked(&folder).await;
    let app = shell.started.app.get().unwrap().clone();
    let imports = app.lock().unwrap().import_control();
    let import = imports.begin(ImportStep::Reading, Some(1_000));
    shell.ok("sync_join_start", json!({})).await;
    shell.mac.touch();
    shell.is_open().await;
    // Pressed by something that isn't a person, and never answered.
    shell.chip.hold(true);
    let asked = shell.begin("lock_unlock", json!({}));

    for minute in 1..15 {
        shell.mac.pass(minutes(1));
        shell.is_open().await;
        shell.ok("sync_pairing", json!({})).await;
        shell.ok("import_progress", json!({})).await;
        import.advance(minute * 10).unwrap();
    }
    shell.mac.pass(minutes(1));
    shell.refuses("tx_list", list()).await;
    shell.refuses("sync_pairing", json!({})).await;
    shell.refuses("import_progress", json!({})).await;
    shell.chip.hold(false);
    asked.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_it_locks_when_the_mac_locks_or_sleeps_even_if_no_timer_has_run() {
    let folder = Folder::sealed("mac");
    let shell = unlocked(&folder).await;
    // The very next command is refused: nothing else has looked at the Mac since.
    shell.mac.lock(true);
    shell.refuses("tx_list", list()).await;
    // Unlocking the Mac isn't unlocking the app.
    shell.mac.lock(false);
    shell.is_locked().await;

    shell.mac.touch();
    shell.unlock().await;
    // As long awake is not a sleep.
    shell.mac.pass(minutes(1));
    shell.mac.touch();
    shell.is_open().await;
    shell.mac.sleep(minutes(1));
    shell.mac.touch();
    shell.refuses("tx_list", list()).await;
    shell.is_locked().await;

    // Unused for long enough, and no timer looked meanwhile: whoever is back finds it locked.
    shell.unlock().await;
    shell.is_open().await;
    shell.mac.pass(minutes(20));
    shell.mac.touch();
    shell.refuses("tx_list", list()).await;
}

/// Also what the events carry meanwhile, which get through the lock (M8's note of 2026-12-30).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lock_a_running_import_ends_and_is_saved_and_what_waited_for_it_is_refused() {
    let folder = Folder::sealed("import");
    let shell = unlocked(&folder).await;
    let mine = shell
        .ok("account_create", account("Cuenta Inventada"))
        .await;
    let file = folder.file("cartola.csv");
    let rows = "Fecha;Detalle;Monto\n05/11/2026;COMPRA INVENTADA;-12500\n\
                06/11/2026;ABONO INVENTADO;40000\n";
    std::fs::write(&file, rows).unwrap();
    let mapping = json!({
        "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": null
    });
    let profile = json!({ "type": "new", "name": "Banco Inventado", "scope": "device",
                          "mapping": mapping });
    let input = json!({ "path": file, "accountId": mine["id"], "profile": profile });

    // The import stops at its first step, holding the app, until the test lets it go on.
    let (started, has_started) = channel();
    let (let_go, may_go) = channel::<()>();
    let held = Mutex::new(Some(may_go));
    let events = Arc::new(Mutex::new(Vec::new()));
    let app = shell.started.app.get().unwrap().clone();
    let imports = app.lock().unwrap().import_control();
    imports.on_progress({
        let events = events.clone();
        move |progress| {
            events
                .lock()
                .unwrap()
                .push(serde_json::to_value(progress).unwrap());
            if let Some(may_go) = held.lock().unwrap().take() {
                started.send(()).unwrap();
                let _ = may_go.recv_timeout(Duration::from_secs(20));
            }
        }
    });
    let import = shell.begin("import_stage", json!({ "input": input }));
    tokio::task::spawn_blocking(move || has_started.recv_timeout(Duration::from_secs(20)))
        .await
        .unwrap()
        .expect("the import never started");
    let waiting = shell.begin("account_create", account("Cuenta En Espera"));
    // Past the first check, and waiting for the app.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!waiting.is_finished());

    shell.mac.lock(true);
    shell.is("locked").await;
    events.lock().unwrap().clear();
    let_go.send(()).unwrap();
    let (status, batch) = import.await.unwrap();
    assert_eq!(status, 200, "{batch}");
    assert_refused("account_create", &waiting.await.unwrap());

    // Where it is and how many rows: no name, amount or description.
    let events = std::mem::take(&mut *events.lock().unwrap());
    assert!(events.len() > 1, "nothing was told while locked");
    for event in events.iter().filter(|event| !event.is_null()) {
        let event = event.as_object().unwrap();
        for (field, value) in event {
            let is_harmless = match field.as_str() {
                "step" => serde_json::from_value::<ImportStep>(value.clone()).is_ok(),
                "done" => value.is_u64(),
                "total" => value.is_u64() || value.is_null(),
                "cancellable" => value.is_boolean(),
                _ => false,
            };
            assert!(is_harmless, "an event carries {field}: {value}");
        }
    }

    shell.mac.lock(false);
    shell.unlock().await;
    let saved = shell.ok("import_list", json!({})).await;
    assert_eq!(saved.as_array().unwrap().len(), 1);
    assert_eq!(saved[0]["id"], batch["id"]);
    let accounts = shell.ok("account_list", list()).await.to_string();
    assert!(accounts.contains("Cuenta Inventada"));
    assert!(!accounts.contains("Cuenta En Espera"), "it ran");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lock_each_unlock_asks_once_and_two_at_the_same_time_ask_once() {
    let folder = Folder::sealed("once");
    let shell = unlocked(&folder).await;
    assert_eq!(shell.chip.asked(), 1);
    shell.lock().await;
    shell.unlock().await;
    shell.is_open().await;
    assert_eq!(shell.chip.asked(), 2);

    shell.lock().await;
    let first = shell.ask().await;
    let second = shell.begin("lock_unlock", json!({}));
    tokio::time::sleep(Duration::from_millis(200)).await;
    shell.is("asking").await;
    shell.answer(first).await;
    second.await.unwrap();
    shell.is_open().await;
    assert_eq!(shell.chip.asked(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_each_failure_says_which_and_leaves_the_app_locked_and_the_files_as_they_were() {
    let folder = Folder::sealed("failures");
    let shell = unlocked(&folder).await;
    shell.lock().await;
    let before = folder.contents();
    let is_still_locked = async |problem: &str| {
        assert_eq!(
            shell.status().await,
            json!({ "state": "locked", "problem": problem })
        );
        shell.refuses("tx_list", list()).await;
        assert!(folder.contents() == before, "{problem}: a file changed");
    };
    for (refusal, problem) in [
        (KeyRefusal::Cancelled, "cancelled"),
        (KeyRefusal::NotNow, "notAnswering"),
        (KeyRefusal::TooNew, "tooNew"),
        (KeyRefusal::CannotOpen, "cannotOpen"),
        (KeyRefusal::NoChip, "cannotOpen"),
    ] {
        shell.chip.answers(Err(refusal));
        shell.unlock().await;
        is_still_locked(problem).await;
    }

    // Nobody answers for two minutes, and then somebody approves the old dialog.
    shell.chip.answers(Ok(KEY));
    let asking = shell.ask().await;
    shell.mac.pass(minutes(2) - seconds(1));
    shell.is("asking").await;
    shell.mac.pass(seconds(1));
    shell.settled().await;
    is_still_locked("notAnswering").await;
    shell.answer(asking).await;
    is_still_locked("notAnswering").await;

    // It can still be opened, and the old problem is gone.
    shell.mac.touch();
    assert_eq!(
        shell.unlock().await,
        json!({ "state": "unlocked", "problem": null })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_an_approval_that_comes_after_the_mac_locked_or_slept_unlocks_nothing() {
    type Leave = fn(&FakeMac);
    let ways: [(&str, Leave); 2] = [
        ("locked", |mac| {
            mac.lock(true);
        }),
        ("slept", |mac| mac.sleep(minutes(1))),
    ];
    for is_opened in [false, true] {
        for (way, leave) in ways {
            let folder = Folder::sealed(&format!("late-{way}-{is_opened}"));
            let shell = start(&folder);
            if is_opened {
                shell.unlock().await;
                shell.lock().await;
            }
            let asking = shell.ask().await;
            leave(&shell.mac);
            shell.answer(asking).await;
            shell.settled().await;
            shell.is_locked().await;
            // Nor once somebody is back at the Mac.
            shell.mac.lock(false);
            shell.mac.touch();
            shell.is_locked().await;
            assert_eq!(folder.database().exists(), is_opened, "{way}");
            shell.unlock().await;
            shell.is_open().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_a_database_that_does_not_open_is_said_and_can_be_tried_again() {
    let folder = Folder::sealed("broken");
    let garbage = b"this is no database ".repeat(400);
    std::fs::write(folder.database(), &garbage).unwrap();
    let shell = start(&folder);
    for _ in 0..2 {
        assert_eq!(
            shell.unlock().await,
            json!({ "state": "locked", "problem": "openFailed" })
        );
        shell.refuses("tx_list", list()).await;
        assert!(std::fs::read(folder.database()).unwrap() == garbage);
    }
    std::fs::remove_file(folder.database()).unwrap();
    shell.unlock().await;
    shell.is_open().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_an_approval_with_another_key_unlocks_nothing() {
    let folder = Folder::sealed("other-key");
    let shell = unlocked(&folder).await;
    shell.lock().await;
    let mut other = KEY;
    other[31] ^= 1;
    shell.chip.answers(Ok(other));
    let now: Value = shell.unlock().await;
    assert_eq!(now["state"], "locked");
    assert!(!now["problem"].is_null(), "it doesn't say that it failed");
    shell.is_locked().await;

    shell.chip.answers(Ok(KEY));
    shell.unlock().await;
    shell.is_open().await;
}
