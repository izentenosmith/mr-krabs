//! Acceptance test for M5's contract (REQ-500, C0) over HTTP: progress and cancel answer while
//! another request holds the app, as a long import will.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mr_krabs_core::api::ImportStep;
use mr_krabs_core::{App, ErrorCode};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::router;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn progress_and_cancel_answer_while_another_request_holds_the_app() {
    let app = Arc::new(Mutex::new(App::open_in_memory().unwrap()));
    // An import is running, as its slice will report it.
    let run = app
        .lock()
        .unwrap()
        .import_control()
        .begin(ImportStep::Reading, Some(3));
    let shell = router(app.clone());
    // Another thread holds the app until this test is done asking.
    let (held, wait_held) = std::sync::mpsc::channel();
    let (release, wait_release) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        let _guard = app.lock().unwrap();
        held.send(()).unwrap();
        // The limit frees a request that wrongly waits for the app, so the test ends: `false`.
        wait_release.recv_timeout(Duration::from_secs(5)).is_ok()
    });
    wait_held.recv().unwrap();

    // More requests than workers wait for the app.
    for _ in 0..4 {
        let request = Request::post("/api/invoke/import_list")
            .body(Body::empty())
            .unwrap();
        tokio::spawn(shell.clone().oneshot(request));
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut answers = Vec::new();
    for command in ["import_progress", "import_cancel"] {
        let request = Request::post(format!("/api/invoke/{command}"))
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let call = tokio::spawn(shell.clone().oneshot(request));
        let answer = match tokio::time::timeout(Duration::from_secs(2), call).await {
            Err(_) => None,
            Ok(response) => {
                let response = response.unwrap().unwrap();
                let status = response.status();
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                Some((status, serde_json::from_slice::<Value>(&bytes).unwrap()))
            }
        };
        answers.push((command, answer));
    }
    let _ = release.send(());
    assert!(holder.join().unwrap(), "the answers waited for the app");

    assert_eq!(
        answers,
        [
            (
                "import_progress",
                Some((
                    StatusCode::OK,
                    json!({ "step": "reading", "done": 0, "total": 3, "cancellable": true })
                ))
            ),
            ("import_cancel", Some((StatusCode::OK, json!(true)))),
        ]
    );
    assert_eq!(run.advance(1).unwrap_err().code, ErrorCode::ImportCancelled);
}
