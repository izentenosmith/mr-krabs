//! What a restore leaves on the disk when it stops halfway, or can't open what it restored.

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;

use super::{KEY, files, is_plain, open, power_cut, serve};
use crate::backup_acceptance::{
    Fixture, MARKER, PASS, backup, backups_dir, call, descriptions, expense, fixture_with,
    pre_restore_files, restore_args,
};
use crate::journey_support::post;

const LATER: &str = "Despues-del-respaldo-E1";

/// Calls `watch` after each step of `f`'s restores.
fn watch(f: &Fixture, watch: impl FnMut(&'static str) + Send + 'static) {
    f.core
        .lock()
        .unwrap()
        .set_restore_watch(Some(Box::new(watch)));
}

/// Criterion 13.
#[tokio::test]
async fn a_stop_after_any_step_of_a_restore_leaves_a_whole_database() {
    let f = fixture_with("e1-stops", Some(KEY)).await;
    let (file, _) = backup(&f, &backups_dir(&f)).await;
    let backed_up = descriptions(&f.app).await;
    expense(&f, LATER, "1.000").await;
    let live = descriptions(&f.app).await;
    assert_ne!(live, backed_up);

    let steps = Arc::new(Mutex::new(Vec::new()));
    let (seen, stops) = (steps.clone(), f.dir.0.join("stops"));
    let (data, to) = (f.db.parent().unwrap().to_owned(), stops.clone());
    watch(&f, move |step| {
        power_cut(&data, &to.join(step));
        seen.lock().unwrap().push(step);
    });
    post(&f.app, "backup_restore", restore_args(&file, PASS)).await;

    let steps = steps.lock().unwrap().clone();
    let expected = [
        "candidate-written",
        "pre-restore-copied",
        "live-closed",
        "renamed",
    ];
    assert_eq!(steps, expected);
    for step in steps {
        let place = stops.join(step);
        for (name, bytes) in files(&place) {
            assert!(!is_plain(&bytes, MARKER), "{step}: {name} can be read");
        }
        let db = place.join("mrkrabs.sqlite");
        assert!(
            open(&db, Some(KEY)).unwrap().integrity_ok().unwrap(),
            "{step}"
        );
        let whole = if step == "renamed" { &backed_up } else { &live };
        assert_eq!(&descriptions(&serve(&db, Some(KEY))).await, whole, "{step}");
    }
}

/// Criterion 14.
#[tokio::test]
async fn a_restore_that_cannot_reopen_puts_the_copy_back() {
    let f = fixture_with("e1-reopen", Some(KEY)).await;
    let (file, _) = backup(&f, &backups_dir(&f)).await;
    expense(&f, LATER, "1.000").await;
    let live = descriptions(&f.app).await;

    let db = f.db.clone();
    watch(&f, move |step| {
        if step == "renamed" {
            std::fs::write(&db, b"no es una base ".repeat(600)).unwrap();
        }
    });
    let (status, error) = call(&f.app, "backup_restore", restore_args(&file, PASS)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{error}");
    assert_eq!(error["code"], "INTERNAL");

    // The app goes on, and so does the file once it is opened again.
    assert_eq!(descriptions(&f.app).await, live);
    let data = f.db.parent().unwrap();
    let copy = data.join(&pre_restore_files(data)[0]);
    drop((f.app, f.core));
    for path in [&f.db, &copy] {
        assert!(!is_plain(&std::fs::read(path).unwrap(), MARKER));
        assert!(open(path, None).is_err());
        assert_eq!(descriptions(&serve(path, Some(KEY))).await, live);
    }
}
