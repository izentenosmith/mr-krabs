//! Development-only HTTP shell (docker compose `back` service).
//!
//! Mirrors the Tauri shell: it only deserializes requests, calls
//! `mr_krabs_core::SyncService::dispatch`, and serializes the result. The React app talks to
//! it through `@mr-krabs/api-client`'s HTTP transport when it is not running inside Tauri.
//! It is never shipped to users.

mod fake_lock;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mr_krabs_core::{
    ApiError, App, AppLock, ErrorCode, ImportControl, KeySource, KeyStore, KeyStoreError,
    LockStatusDto, MacState, Machine, OpenAloneError, StoredKey, SyncNetwork, SyncService,
    commands,
};
use serde_json::Value;
use tower_http::trace::TraceLayer;

use fake_lock::FakeLock;

type Shared = Arc<Mutex<App>>;

/// Where two devservers look for each other, unless `MRK_SYNC_PORT` says another: on this machine
/// only.
const SYNC_PORT: u16 = 7_879;

/// The app lock, which answers before there is an app, and what is open behind it.
#[derive(Clone)]
struct Shell {
    lock: AppLock,
    open: Arc<OnceLock<Open>>,
    computer_name: String,
    sync_port: u16,
}

/// The app's service, which runs every command, and its imports' progress and cancel, which answer
/// without waiting for the app.
struct Open {
    #[cfg(test)]
    app: Shared,
    sync: Arc<SyncService>,
    imports: ImportControl,
}

impl Shell {
    fn new(lock: AppLock, computer_name: String, sync_port: u16) -> Self {
        Self {
            lock,
            open: Arc::default(),
            computer_name,
            sync_port,
        }
    }

    /// On a database file. If the lock applies, the app opens with the first approval.
    fn start(
        db_path: &std::path::Path,
        keys: Arc<dyn KeySource>,
        mac: Arc<dyn MacState>,
        computer_name: String,
        sync_port: u16,
    ) -> Result<Self, OpenAloneError> {
        let (lock, app) = AppLock::start(db_path, keys, mac)?;
        let shell = Self::new(lock, computer_name, sync_port);
        if let Some(app) = app {
            shell.serve(Arc::new(Mutex::new(app)));
        }
        Ok(shell)
    }

    fn serve(&self, app: Shared) {
        let imports = app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .import_control();
        let sync = sync_service(app.clone(), self.computer_name.clone(), self.sync_port);
        let _ = self.open.set(Open {
            #[cfg(test)]
            app,
            sync,
            imports,
        });
    }

    /// What doesn't wait for the app or for a person; `None` for the rest.
    fn answer_now(&self, command: &str) -> Option<Result<Value, ApiError>> {
        if let Err(locked) = self.lock.check(command) {
            return Some(Err(locked));
        }
        match command {
            "lock_status" => Some(to_json(self.lock.status())),
            _ => commands::while_running(&self.open.get()?.imports, command),
        }
    }

    fn answer(&self, command: &str, args: Value) -> Result<Value, ApiError> {
        if command == "lock_unlock" {
            let status = self
                .lock
                .unlock(|app| self.serve(Arc::new(Mutex::new(app))));
            return to_json(status);
        }
        match self.open.get() {
            Some(open) => open.sync.dispatch(command, args),
            None => Err(ApiError::internal("no database is open")),
        }
    }
}

fn to_json(status: LockStatusDto) -> Result<Value, ApiError> {
    serde_json::to_value(status).map_err(ApiError::internal)
}

/// The key of a devserver, gone when it stops: it must be paired again then.
#[derive(Default)]
struct KeysInMemory(Mutex<Option<StoredKey>>);

impl KeyStore for KeysInMemory {
    fn load(&self) -> Result<Option<StoredKey>, KeyStoreError> {
        Ok(self.entry().clone())
    }
    fn save(&self, key: &StoredKey) -> Result<(), KeyStoreError> {
        *self.entry() = Some(key.clone());
        Ok(())
    }
    fn delete(&self) -> Result<(), KeyStoreError> {
        *self.entry() = None;
        Ok(())
    }
}

impl KeysInMemory {
    fn entry(&self) -> MutexGuard<'_, Option<StoredKey>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn sync_service(app: Shared, computer_name: String, port: u16) -> Arc<SyncService> {
    let machine = Machine {
        keys: Arc::new(KeysInMemory::default()),
        computer_name,
    };
    Arc::new(SyncService::new(app, machine, SyncNetwork::loopback(port)))
}

/// The shell on a database file, with the app lock's fakes.
#[cfg(test)]
pub struct Started {
    pub router: Router,
    pub app: OpenedApp,
}

/// Empty until the app opens.
#[cfg(test)]
pub struct OpenedApp(Shell);

#[cfg(test)]
impl OpenedApp {
    pub fn get(&self) -> Option<&Shared> {
        self.0.open.get().map(|open| &open.app)
    }
}

#[cfg(test)]
pub fn start_on(
    db_path: &std::path::Path,
    keys: Arc<dyn KeySource>,
    mac: Arc<dyn MacState>,
    sync_port: u16,
) -> Result<Started, OpenAloneError> {
    let shell = Shell::start(db_path, keys, mac, "Mac de prueba".into(), sync_port)?;
    Ok(Started {
        router: router_with(shell.clone()),
        app: OpenedApp(shell),
    })
}

#[cfg(test)]
pub fn router(app: Shared) -> Router {
    let shell = Shell::new(AppLock::off(), "Mac de prueba".into(), SYNC_PORT);
    shell.serve(app);
    router_with(shell)
}

fn router_with(shell: Shell) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/commands", get(list_commands))
        .route("/api/invoke/{command}", post(invoke))
        .layer(middleware::from_fn(local_host_only))
        .layer(TraceLayer::new_for_http())
        .with_state(shell)
}

/// Serves only requests addressed to this machine or to compose's `back` (the Vite proxy's
/// target): a page from another name that re-resolves to 127.0.0.1 (DNS rebinding) gets 403
/// and runs nothing (Q-fx-rates-exchange-3). So does a page of another site, which its browser
/// names in Origin (X-831). Browsers always send Host, and Origin with any POST; a request
/// without them is not a browser's and passes.
async fn local_host_only(req: Request, next: Next) -> Response {
    let headers = req.headers();
    if is_each(headers, header::HOST, is_local_host)
        && is_each(headers, header::ORIGIN, is_local_page)
    {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

/// Whether every header of this name is fine; with none, it is.
fn is_each(headers: &HeaderMap, name: HeaderName, is_fine: fn(&str) -> bool) -> bool {
    let mut all = headers.get_all(name).iter();
    all.all(|value| value.to_str().is_ok_and(is_fine))
}

/// Not `back`: only Vite calls it that, in Host, and it leaves the page's Origin as it is.
fn is_local_page(origin: &str) -> bool {
    let host = origin.strip_prefix("http://");
    host.is_some_and(|host| is_named(host, &THIS_MACHINE))
}

/// One of this machine's names or `back`.
fn is_local_host(host: &str) -> bool {
    is_named(host, &THIS_MACHINE) || is_named(host, &["back"])
}

const THIS_MACHINE: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// `name` or `name:port`, with one of these names, in any case.
fn is_named(host: &str, names: &[&str]) -> bool {
    let (name, rest) = match host.find(']') {
        Some(end) if host.starts_with('[') => host.split_at(end + 1),
        _ => host.split_at(host.find(':').unwrap_or(host.len())),
    };
    let port_ok = rest.is_empty()
        || rest
            .strip_prefix(':')
            .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    port_ok && names.iter().any(|n| name.eq_ignore_ascii_case(n))
}

async fn health(State(shell): State<Shell>) -> Response {
    run(
        shell,
        "app_health".into(),
        Value::Object(Default::default()),
    )
    .await
}

async fn list_commands() -> Json<&'static [&'static str]> {
    Json(commands::COMMANDS)
}

async fn invoke(
    State(shell): State<Shell>,
    Path(command): Path<String>,
    body: Option<Json<Value>>,
) -> Response {
    let args = body
        .map(|Json(v)| v)
        .unwrap_or_else(|| Value::Object(Default::default()));
    run(shell, command, args).await
}

async fn run(shell: Shell, command: String, args: Value) -> Response {
    let result = match shell.answer_now(&command) {
        Some(result) => result,
        // Waiting for the app must not hold a worker: progress and cancel need one.
        None => tokio::task::spawn_blocking(move || shell.answer(&command, args))
            .await
            .unwrap_or_else(|_| Err(ApiError::internal("the command panicked"))),
    };
    match result {
        Ok(v) => (StatusCode::OK, Json(v)).into_response(),
        Err(e) => (status_for(e.code), Json(e)).into_response(),
    }
}

fn status_for(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::Validation
        | ErrorCode::CurrencyMismatch
        | ErrorCode::UnbalancedEntry
        | ErrorCode::BackupPassphrase
        | ErrorCode::BackupTooNew
        | ErrorCode::BackupInvalid
        | ErrorCode::ImportParse => StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCode::NotFound | ErrorCode::UnknownCommand => StatusCode::NOT_FOUND,
        ErrorCode::Conflict | ErrorCode::ImportCancelled => StatusCode::CONFLICT,
        ErrorCode::NotImplemented => StatusCode::NOT_IMPLEMENTED,
        ErrorCode::AppLocked => StatusCode::LOCKED,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=info".into()),
        )
        .init();

    let db_path = std::env::var("MRK_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| mr_krabs_core::default_db_file(&PathBuf::from(".data")));
    let bind: SocketAddr = std::env::var("MRK_BIND")
        .unwrap_or_else(|_| "127.0.0.1:7878".into())
        .parse()?;

    let computer_name = std::env::var("MRK_COMPUTER_NAME").unwrap_or_default();
    let sync_port = match std::env::var("MRK_SYNC_PORT") {
        Ok(port) => port.parse()?,
        Err(_) => SYNC_PORT,
    };

    let fake = Arc::new(FakeLock::from_env()?);
    // As text: `main` prints its error's `Debug`.
    let shell = Shell::start(&db_path, fake.clone(), fake, computer_name, sync_port)
        .map_err(|e| e.to_string())?;

    let listener = tokio::net::TcpListener::bind(bind).await?;
    // The port it got: with port 0 the system picks a free one.
    let bind = listener.local_addr()?;
    tracing::info!(db = %db_path.display(), %bind, "mr krabs devserver ready");

    axum::serve(listener, router_with(shell.clone()))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    if let Some(open) = shell.open.get() {
        open.sync.close();
    }
    Ok(())
}

/// Ctrl-C locally, SIGTERM under `docker stop` / cargo-watch restarts.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            // Can't listen for SIGTERM: fall back to Ctrl-C only, don't shut down.
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = term => {},
    }
}

#[cfg(test)]
mod acceptance_e1;
#[cfg(test)]
mod app_lock_acceptance;
#[cfg(test)]
mod backup_acceptance;
#[cfg(test)]
mod backup_reminder_acceptance;
#[cfg(test)]
mod journey;
#[cfg(test)]
mod journey_m2;
#[cfg(test)]
mod journey_m3;
#[cfg(test)]
mod journey_m4;
#[cfg(test)]
mod journey_support;
#[cfg(test)]
mod m5_contract_acceptance;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_router() -> Router {
        router(Arc::new(Mutex::new(App::open_in_memory().unwrap())))
    }

    async fn body_json(resp: Response) -> Value {
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn health_endpoint() {
        let resp = test_router()
            .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_json(resp).await["status"], "ok");
    }

    #[tokio::test]
    async fn invoke_money_parse() {
        let req = Request::post("/api/invoke/money_parse")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"input":{"amount":"$1.234.567","currency":"CLP"}}"#,
            ))
            .unwrap();
        let resp = test_router().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_json(resp).await["display"], "$1.234.567");
    }

    #[tokio::test]
    async fn validation_errors_are_422() {
        let req = Request::post("/api/invoke/money_parse")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"input":{"amount":"x","currency":"CLP"}}"#))
            .unwrap();
        let resp = test_router().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body_json(resp).await["code"], "VALIDATION");
    }

    #[tokio::test]
    async fn unknown_command_is_404() {
        let resp = test_router()
            .oneshot(
                Request::post("/api/invoke/nope")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn tx_list_is_served_over_http() {
        // S5 replaced the last M1 stub; NOT_IMPLEMENTED → 501 stays in `status_for`.
        let req = Request::post("/api/invoke/tx_list")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"query":{"view":"combined"}}"#))
            .unwrap();
        let resp = test_router().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let page = body_json(resp).await;
        assert_eq!(page["items"], Value::Array(Vec::new()));
        assert_eq!(page["nextCursor"], Value::Null);
    }

    /// F2 replaced the last M4 stub: `report_net_worth` is served over HTTP (REQ-49), and
    /// NOT_IMPLEMENTED → 501 stays in `status_for`.
    #[tokio::test]
    async fn report_net_worth_is_served_over_http() {
        let router = test_router();
        let post = |name: &str, body: &str| {
            Request::post(format!("/api/invoke/{name}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap()
        };
        let created = router
            .clone()
            .oneshot(post(
                "household_create",
                r#"{"input":{"name":"Casa","myName":"Yo","baseCurrency":"CLP"}}"#,
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let resp = router
            .oneshot(post(
                "report_net_worth",
                r#"{"query":{"from":"2026-01","to":"2026-12","view":"combined"}}"#,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let nw = body_json(resp).await;
        assert_eq!(nw["points"].as_array().unwrap().len(), 12);
        assert_eq!(nw["isEmpty"], true);
        assert_eq!(
            status_for(ErrorCode::NotImplemented),
            StatusCode::NOT_IMPLEMENTED
        );
    }

    /// K2 replaced the last M3 stub: settle-up is served over HTTP (REQ-210), its writes refuse
    /// unknown ids as client errors, and NOT_IMPLEMENTED → 501 stays in `status_for`.
    #[tokio::test]
    async fn settle_up_is_served_over_http() {
        let clp = |amount: &str| serde_json::json!({ "amount": amount, "currency": "CLP" });
        let post = |name: &str, body: String| {
            Request::post(format!("/api/invoke/{name}"))
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap()
        };
        let router = test_router();
        let created = router
            .clone()
            .oneshot(post(
                "household_create",
                r#"{"input":{"name":"Casa","myName":"Yo","baseCurrency":"CLP"}}"#.to_owned(),
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let resp = router
            .clone()
            .oneshot(post("settle_up_summary", "{}".to_owned()))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            body_json(resp).await,
            serde_json::json!({ "balances": [], "entries": [], "receivables": [] })
        );
        let writes = [
            (
                "settlement_create",
                serde_json::json!({ "input": { "fromAccountId": "a", "toAccountId": "b",
                    "amount": clp("7.500"), "date": "2026-12-21" } }),
                ErrorCode::Validation,
                "VALIDATION",
            ),
            (
                "reimbursement_create",
                serde_json::json!({ "input": { "participantId": "p", "shareIds": ["s"],
                    "toAccountId": "a", "date": "2026-12-21" } }),
                ErrorCode::NotFound,
                "NOT_FOUND",
            ),
        ];
        for (name, args, code, wire) in writes {
            let resp = router
                .clone()
                .oneshot(post(name, args.to_string()))
                .await
                .unwrap();
            assert_eq!(resp.status(), status_for(code), "{name}");
            assert_eq!(body_json(resp).await["code"], wire, "{name}");
        }
        assert_eq!(
            status_for(ErrorCode::NotImplemented),
            StatusCode::NOT_IMPLEMENTED
        );
        let listed = body_json(
            router
                .oneshot(Request::get("/api/commands").body(Body::empty()).unwrap())
                .await
                .unwrap(),
        )
        .await;
        for name in ["member_add", "settle_up_summary", "reimbursement_create"] {
            assert!(
                listed.as_array().unwrap().contains(&Value::from(name)),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn lists_every_command() {
        let resp = test_router()
            .oneshot(Request::get("/api/commands").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let listed = body_json(resp).await;
        assert_eq!(listed.as_array().unwrap().len(), commands::COMMANDS.len());
        assert!(listed.as_array().unwrap().contains(&Value::from("tx_list")));
        assert!(
            listed
                .as_array()
                .unwrap()
                .contains(&Value::from("report_net_worth"))
        );
    }

    #[test]
    fn new_error_codes_map_to_http_statuses() {
        assert_eq!(
            status_for(ErrorCode::ImportParse),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(status_for(ErrorCode::ImportCancelled), StatusCode::CONFLICT);
        assert_eq!(status_for(ErrorCode::Conflict), StatusCode::CONFLICT);
        assert_eq!(
            status_for(ErrorCode::NotImplemented),
            StatusCode::NOT_IMPLEMENTED
        );
        assert_eq!(
            status_for(ErrorCode::CurrencyMismatch),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status_for(ErrorCode::UnbalancedEntry),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    fn household_create(host: Option<&str>) -> Request<Body> {
        let mut req = Request::post("/api/invoke/household_create")
            .header("content-type", "application/json");
        if let Some(host) = host {
            req = req.header("host", host);
        }
        req.body(Body::from(
            r#"{"input":{"name":"Casa","myName":"Yo","baseCurrency":"CLP"}}"#,
        ))
        .unwrap()
    }

    /// X-831: a page of another site needs no preflight for a POST with no body, and the browser
    /// addresses it to this machine by its right name.
    #[tokio::test]
    async fn a_foreign_page_is_refused_and_runs_nothing() {
        let app = test_router();
        let post = |origin: Option<&str>, command: &str| {
            let mut req = Request::post(format!("/api/invoke/{command}"));
            req = req.header("host", "127.0.0.1:7878");
            if let Some(origin) = origin {
                req = req.header("origin", origin);
            }
            app.clone().oneshot(req.body(Body::empty()).unwrap())
        };
        for origin in [
            "https://evil.example",
            "http://evil.example:7878",
            "http://localhost.evil.example",
            // Compose's name, which is somebody else's in another network.
            "http://back",
            "http://back:7878",
            "null",
            "",
            "file://",
        ] {
            let resp = post(Some(origin), "sync_join_start").await.unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{origin}");
        }
        // No window was opened.
        let resp = post(None, "sync_pairing").await.unwrap();
        let body = axum::body::to_bytes(resp.into_body(), 1_000).await.unwrap();
        assert_eq!(&body[..], b"null");
        for origin in [
            "http://localhost:5173",
            "http://127.0.0.1:5173",
            "http://[::1]:5173",
        ] {
            let resp = post(Some(origin), "sync_status").await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{origin}");
        }
    }

    /// Q-fx-rates-exchange-3 (F2): a request naming another host (a DNS-rebinding page) is
    /// refused with 403 and runs nothing; this machine's names and compose's `back` are served.
    #[tokio::test]
    async fn a_foreign_host_is_refused_and_runs_nothing() {
        let app = test_router();
        for host in [
            "evil.example",
            "evil.example:7878",
            "localhost.evil.example",
            "back.evil",
        ] {
            let resp = app
                .clone()
                .oneshot(household_create(Some(host)))
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{host}");
        }
        // Nothing ran: the household is still to be created.
        let resp = app
            .clone()
            .oneshot(household_create(Some("localhost:7878")))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        for host in [
            "localhost",
            "127.0.0.1:7878",
            "[::1]:7878",
            "back:7878",
            "LOCALHOST:5173",
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::get("/api/health")
                        .header("host", host)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{host}");
        }
    }
}
