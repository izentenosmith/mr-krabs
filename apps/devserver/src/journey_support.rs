//! What the journeys (JRN-1, JRN-2, JRN-3, JRN-200, JRN-500 to JRN-502) share: a database file in a
//! temp directory, the devserver as `main` builds it on that file, and `POST /api/invoke/<command>`
//! over the router.

use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mr_krabs_core::App;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::router;

/// A fresh directory for the database file, removed when the test ends.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-devserver-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The devserver as `main` builds it, on the database file at `path`.
pub fn serve(path: &FsPath) -> Router {
    router(Arc::new(Mutex::new(App::open(path).unwrap())))
}

/// `POST /api/invoke/<command>`; panics unless the shell answers 200.
pub async fn post(app: &Router, command: &str, args: Value) -> Value {
    let req = Request::post(format!("/api/invoke/{command}"))
        .header("content-type", "application/json")
        .body(Body::from(args.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{command} {args} → {body}");
    body
}

/// A `MoneyInput`: the amount as typed, in `currency`.
pub fn money(amount: &str, currency: &str) -> Value {
    json!({ "amount": amount, "currency": currency })
}

pub fn clp(amount: &str) -> Value {
    money(amount, "CLP")
}

pub fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} missing in {v}"))
}

/// Depth-first search of `category_tree`'s nodes by name.
pub fn find_category<'a>(nodes: &'a Value, name: &str) -> Option<&'a Value> {
    nodes.as_array()?.iter().find_map(|n| {
        if n["name"] == name {
            Some(n)
        } else {
            find_category(&n["children"], name)
        }
    })
}

/// The devserver as `main` builds it, on the file at `path`, with "today" fixed by the test
/// hook `App::set_today` (no command sets it).
pub fn serve_on(path: &FsPath, today: &str) -> Router {
    let mut app = App::open(path).unwrap();
    app.set_today(Some(today)).unwrap();
    router(Arc::new(Mutex::new(app)))
}

/// A `MoneyDto`'s minor units.
pub fn minor(m: &Value) -> i64 {
    str_of(m, "minor")
        .parse()
        .unwrap_or_else(|_| panic!("minor is not an integer in {m}"))
}

pub fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("no list: {v}"))
}

pub async fn input(app: &Router, command: &str, input: Value) -> Value {
    post(app, command, json!({ "input": input })).await
}

pub async fn query(app: &Router, command: &str, query: Value) -> Value {
    post(app, command, json!({ "query": query })).await
}

/// Creates what `command` creates, and gives its id.
pub async fn create(app: &Router, command: &str, fields: Value) -> String {
    str_of(&input(app, command, fields).await, "id").to_owned()
}

pub async fn onboard(app: &Router) {
    let home = json!({ "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" });
    input(app, "household_create", home).await;
}

pub fn write(dir: &TempDir, name: &str, bytes: &[u8]) -> String {
    let path = dir.0.join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_owned()
}
