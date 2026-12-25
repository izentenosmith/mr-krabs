//! M9 E1 acceptance tests: CSV export of the transactions list (REQ-906, DEC-902 Q5), one
//! test per criterion of the E1 build plan (`.workflow/brief.md`), named `e1_c<NN>_…` after
//! it, plus the journey. Every step is an HTTP request to [`crate::router`] on a database
//! file in a temp dir; the exported file is read back from disk and parsed as RFC 4180 with
//! `;`, by header name, and three exports are compared byte for byte with golden files
//! (the constants below: BOM and CRLF spelled out, so no checkout can rewrite them). The
//! columns are DEC-902 Q5's plus M3's four (DEC-911); text columns are neutralised against
//! formula injection (DEC-912); headers and words are fixed es-CL (Q-csv-export-1, M1/DEC-6).
//!
//! All data is synthetic (CLAUDE.md rule 7).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mr_krabs_core::seed::seed_id;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::journey_support::{TempDir, clp, money, post, serve, str_of};

const BOM: &[u8] = b"\xEF\xBB\xBF";
/// The category path separator (U+203A with a space on each side).
const SEP: &str = " \u{203A} ";
/// DEC-902 Q5's columns, in file order (the M3 columns of Q-csv-export-5 sit among them).
const Q5_COLUMNS: [&str; 12] = [
    "Fecha",
    "Tipo",
    "Descripción",
    "Cuenta",
    "Categoría",
    "Otra cuenta",
    "Monto",
    "Moneda",
    "Estado",
    "Cuotas",
    "Monto en otra cuenta",
    "Moneda en otra cuenta",
];

/// The header, DEC-911's full list.
const HEADER: &str = "Fecha;Tipo;Descripción;Cuenta;Categoría;Otra cuenta;Monto;Moneda;\
Mi parte;Estado;Cuotas;Compartido;Pagó;Atribuido a;Monto en otra cuenta;Moneda en otra cuenta";

/// `Household::month`, `{view: combined}`: newest first, one row per `tx_list` row.
const GOLDEN_ALL: &str = concat!(
    "\u{FEFF}",
    "Fecha;Tipo;Descripción;Cuenta;Categoría;Otra cuenta;Monto;Moneda;",
    "Mi parte;Estado;Cuotas;Compartido;Pagó;Atribuido a;Monto en otra cuenta;Moneda en otra cuenta\r\n",
    "2026-11-30;Ingreso;Sueldo;Cuenta corriente;Ingresos › Sueldo;;1500000;CLP;;Liquidado;;;;;;\r\n",
    "2026-11-28;Transferencia;Ahorro;Cuenta corriente;;Ahorro;-200000;CLP;;Liquidado;;;;;;\r\n",
    "2026-11-05;Gasto;Feria;Visa;Comida › Supermercado;;-12000;CLP;;Liquidado;;;;;;\r\n",
    "2026-11-03;Gasto;Supermercado;Cuenta corriente;Comida › Supermercado;;-45990;CLP;;Liquidado;;;;;;\r\n",
    "2026-11-01;Saldo inicial;;Cuenta corriente;;;1000000;CLP;;Liquidado;;;;;;\r\n",
);

/// `Household::month`, `{view: combined, accountId: <seeded Ahorro>}`: the transfer seen from
/// its destination.
const GOLDEN_SAVINGS: &str = concat!(
    "\u{FEFF}",
    "Fecha;Tipo;Descripción;Cuenta;Categoría;Otra cuenta;Monto;Moneda;",
    "Mi parte;Estado;Cuotas;Compartido;Pagó;Atribuido a;Monto en otra cuenta;Moneda en otra cuenta\r\n",
    "2026-11-28;Transferencia;Ahorro;Ahorro;;Cuenta corriente;200000;CLP;;Liquidado;;;;;;\r\n",
);

/// C04's fixture, `{view: personal}`: only the expense on my personal account.
const GOLDEN_PERSONAL: &str = concat!(
    "\u{FEFF}",
    "Fecha;Tipo;Descripción;Cuenta;Categoría;Otra cuenta;Monto;Moneda;",
    "Mi parte;Estado;Cuotas;Compartido;Pagó;Atribuido a;Monto en otra cuenta;Moneda en otra cuenta\r\n",
    "2026-11-10;Gasto;Café;Cuenta personal;Comida › Supermercado;;-7000;CLP;;Liquidado;;;;;;\r\n",
);

/// The characters a spreadsheet reads as the start of a formula (DEC-912).
const TRIGGERS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// DEC-912 as the test's oracle, for names with no separator inside (C02–C04): a name
/// starting with a trigger gets a leading `'`.
fn neutral(text: &str) -> String {
    assert!(
        !text.contains([',', ';', '\t', '\n', '\r']),
        "the oracle is for plain names: {text:?}"
    );
    if text.starts_with(TRIGGERS) {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

/// Every cell a lenient reader splitting on `sep` sees in `text`: it honours a `"` only at
/// the start of a cell (`""` inside is one quote, text after the closing quote is kept), and
/// ends a record at a line break (DEC-923).
fn cells(text: &str, sep: char) -> Vec<String> {
    let mut cells = Vec::new();
    let (mut cell, mut quoted, mut at_start) = (String::new(), false, true);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' && chars.peek() == Some(&'"') {
                chars.next();
                cell.push('"');
            } else if c == '"' {
                quoted = false;
            } else {
                cell.push(c);
            }
            continue;
        }
        if at_start && c == '"' {
            (quoted, at_start) = (true, false);
            continue;
        }
        if c == sep || c == '\n' || c == '\r' {
            cells.push(std::mem::take(&mut cell));
            at_start = true;
            continue;
        }
        at_start = false;
        cell.push(c);
    }
    cells.push(cell);
    cells
}

/// DEC-923: in no reader splitting on `,`, `;` or TAB does a cell, its leading spaces
/// trimmed, start with a formula character, unless the whole cell is a plain number.
fn assert_no_formula_cell(raw: &str) {
    let number = |c: &str| {
        let digits = c.strip_prefix(['-', '+']).unwrap_or(c);
        !digits.is_empty()
            && digits
                .chars()
                .all(|d| d.is_ascii_digit() || d == ',' || d == '.')
    };
    for sep in [',', ';', '\t'] {
        for cell in cells(raw, sep) {
            let cell = cell.trim_start_matches(' ');
            assert!(
                !cell.starts_with(TRIGGERS) || number(cell),
                "a reader splitting on {sep:?} gets the cell {cell:?}"
            );
        }
    }
}

/// The file compared byte for byte with a golden constant (shown as text when they differ).
fn assert_golden(path: &Path, golden: &str) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&bytes),
        golden,
        "the export differs from its golden file"
    );
}

// ───────────────────────────── the file ─────────────────────────────

/// A parsed export: the header and the data lines, every field unquoted.
struct Csv {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Csv {
    fn col(&self, name: &str) -> usize {
        self.header
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("no column {name} in {:?}", self.header))
    }
    fn get(&self, row: usize, name: &str) -> &str {
        &self.rows[row][self.col(name)]
    }
    fn column(&self, name: &str) -> Vec<&str> {
        let i = self.col(name);
        self.rows.iter().map(|r| r[i].as_str()).collect()
    }
}

/// Parses an export strictly: a UTF-8 BOM, `;` between fields, every record ended by CRLF
/// (a bare LF or CR outside quotes fails), RFC 4180 quotes (`""` inside a quoted field).
fn parse(bytes: &[u8]) -> Csv {
    let text = bytes
        .strip_prefix(BOM)
        .unwrap_or_else(|| panic!("no UTF-8 BOM: {:?}", &bytes[..bytes.len().min(8)]));
    let text = std::str::from_utf8(text).expect("UTF-8 after the BOM");
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut at_field_start = true;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if at_field_start => {
                quoted = true;
                at_field_start = false;
            }
            '"' => panic!("a quote inside an unquoted field: {field:?}"),
            ';' => {
                record.push(std::mem::take(&mut field));
                at_field_start = true;
            }
            '\r' => {
                assert_eq!(chars.next(), Some('\n'), "CR not followed by LF");
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
                at_field_start = true;
            }
            '\n' => panic!("a bare LF ends a record (expected CRLF)"),
            other => {
                field.push(other);
                at_field_start = false;
            }
        }
    }
    assert!(!quoted, "unterminated quoted field");
    assert!(
        record.is_empty() && field.is_empty(),
        "the last record is not ended by CRLF"
    );
    assert!(!records.is_empty(), "no header line");
    let header = records.remove(0);
    for r in &records {
        assert_eq!(r.len(), header.len(), "field count of {r:?} vs the header");
    }
    Csv {
        header,
        rows: records,
    }
}

fn read(path: &Path) -> Csv {
    parse(&std::fs::read(path).unwrap_or_else(|e| panic!("no export file: {e}")))
}

/// What a currency's amount looks like in the file: sign, digits with no grouping, a
/// decimal comma and the currency's minor digits (the test's own oracle, from `minor`).
fn plain(minor: &str, currency: &str) -> String {
    let digits = match currency {
        "CLP" => 0,
        "USD" | "EUR" => 2,
        "CLF" => 4,
        other => panic!("no minor units for {other}"),
    };
    let (sign, abs) = match minor.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", minor),
    };
    if digits == 0 {
        return format!("{sign}{abs}");
    }
    let padded = format!("{abs:0>width$}", width = digits + 1);
    let (int, frac) = padded.split_at(padded.len() - digits);
    format!("{sign}{int},{frac}")
}

fn plain_of(m: &Value) -> String {
    plain(str_of(m, "minor"), str_of(m, "currency"))
}

// ───────────────────────────── HTTP ─────────────────────────────

/// `POST /api/invoke/<command>` answering any status.
async fn call(app: &Router, command: &str, args: Value) -> (StatusCode, Value) {
    let req = Request::post(format!("/api/invoke/{command}"))
        .header("content-type", "application/json")
        .body(Body::from(args.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn export(app: &Router, query: Value, path: &Path) -> (StatusCode, Value) {
    call(
        app,
        "tx_export_csv",
        json!({ "input": { "query": query, "path": path.to_str().unwrap() } }),
    )
    .await
}

/// `tx_export_csv` that must succeed; answers `rows`.
async fn export_ok(app: &Router, query: Value, path: &Path) -> u64 {
    let (status, body) = export(app, query, path).await;
    assert_eq!(status, StatusCode::OK, "tx_export_csv → {body}");
    body["rows"]
        .as_u64()
        .unwrap_or_else(|| panic!("rows missing in {body}"))
}

/// Every `tx_list` row for `query`, all pages, in the list's order.
async fn list_all(app: &Router, query: &Value) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut cursor = Value::Null;
    loop {
        let mut q = query.clone();
        q["limit"] = json!(500);
        if !cursor.is_null() {
            q["cursor"] = cursor.clone();
        }
        let page = post(app, "tx_list", json!({ "query": q })).await;
        rows.extend(page["items"].as_array().unwrap().iter().cloned());
        cursor = page["nextCursor"].clone();
        if cursor.is_null() {
            return rows;
        }
    }
}

/// The file says what `tx_list` says, row for row, in order, in the columns DEC-902 Q5 names.
fn assert_same_rows(csv: &Csv, rows: &[Value]) {
    assert_eq!(csv.rows.len(), rows.len(), "data lines vs tx_list rows");
    for (i, r) in rows.iter().enumerate() {
        let at = format!("row {i}: {r}");
        assert_eq!(csv.get(i, "Fecha"), str_of(r, "date"), "{at}");
        assert_eq!(
            csv.get(i, "Descripción"),
            neutral(str_of(r, "description")),
            "{at}"
        );
        assert_eq!(
            csv.get(i, "Cuenta"),
            neutral(str_of(r, "accountName")),
            "{at}"
        );
        assert_eq!(csv.get(i, "Monto"), plain_of(&r["amount"]), "{at}");
        assert_eq!(
            csv.get(i, "Moneda"),
            str_of(&r["amount"], "currency"),
            "{at}"
        );
        let tipo = match (str_of(r, "kind"), r["installments"].is_null()) {
            ("expense", _) => "Gasto",
            ("income", _) => "Ingreso",
            ("transfer", _) => "Transferencia",
            ("opening_balance", _) => "Saldo inicial",
            (other, _) => panic!("kind {other}"),
        };
        assert_eq!(csv.get(i, "Tipo"), tipo, "{at}");
        let estado = match str_of(r, "status") {
            "pending" => "Pendiente",
            "cleared" => "Liquidado",
            "reconciled" => "Conciliado",
            other => panic!("status {other}"),
        };
        assert_eq!(csv.get(i, "Estado"), estado, "{at}");
        let other = neutral(r["counterAccountName"].as_str().unwrap_or(""));
        assert_eq!(csv.get(i, "Otra cuenta"), other, "{at}");
        let cuotas = r["installments"]
            .as_u64()
            .map(|n| n.to_string())
            .unwrap_or_default();
        assert_eq!(csv.get(i, "Cuotas"), cuotas, "{at}");
    }
}

// ───────────────────────────── the household ─────────────────────────────

struct Household {
    _dir: TempDir,
    dir: PathBuf,
    app: Router,
    checking: String,
    usd: String,
    card: String,
    savings: String,
    food: String,
}

impl Household {
    /// A household in CLP with a checking account (opening balance), a USD account, a credit
    /// card and the seeded savings account.
    async fn new(name: &str) -> Self {
        let dir = TempDir::new(&format!("e1-{name}"));
        let root = dir.0.clone();
        let app = serve(&root.join("mrkrabs.sqlite"));
        post(
            &app,
            "household_create",
            json!({ "input": {
                "name": "Casa", "myName": "Yo", "baseCurrency": "CLP", "locale": "es-CL"
            } }),
        )
        .await;
        let checking = account(
            &app,
            json!({ "name": "Cuenta corriente", "kind": "checking", "currency": "CLP",
                    "openingBalance": { "amount": clp("1.000.000"), "date": "2026-11-01" } }),
        )
        .await;
        let usd = account(
            &app,
            json!({ "name": "Cuenta dólares", "kind": "checking", "currency": "USD" }),
        )
        .await;
        let card = account(
            &app,
            json!({ "name": "Visa", "kind": "credit_card", "currency": "CLP",
                    "statementDay": 20, "dueDay": 5 }),
        )
        .await;
        Self {
            _dir: dir,
            dir: root,
            app,
            checking,
            usd,
            card,
            savings: seed_id("account.savings"),
            food: seed_id("expense.food.supermarket"),
        }
    }

    fn out(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    async fn expense(&self, account: &str, category: &str, amount: Value, date: &str, d: &str) {
        post(
            &self.app,
            "tx_create",
            json!({ "input": { "type": "expense", "accountId": account, "categoryId": category,
                               "amount": amount, "date": date, "description": d } }),
        )
        .await;
    }

    async fn transfer(&self, from: &str, to: &str, amount: Value, date: &str) {
        post(
            &self.app,
            "tx_create",
            json!({ "input": { "type": "transfer", "fromAccountId": from, "toAccountId": to,
                               "amount": amount, "date": date, "description": "Ahorro" } }),
        )
        .await;
    }

    /// A small month: expenses, an income, a transfer to savings.
    async fn month(&self) {
        let salary = seed_id("income.salary");
        self.expense(
            &self.checking,
            &self.food,
            clp("45.990"),
            "2026-11-03",
            "Supermercado",
        )
        .await;
        self.expense(&self.card, &self.food, clp("12.000"), "2026-11-05", "Feria")
            .await;
        post(
            &self.app,
            "tx_create",
            json!({ "input": { "type": "income", "accountId": self.checking,
                               "categoryId": salary, "amount": clp("1.500.000"),
                               "date": "2026-11-30", "description": "Sueldo" } }),
        )
        .await;
        // Its own date: two entries on one day would order by id, and ids made in the same
        // millisecond are not ordered, so the golden file would not be stable.
        self.transfer(&self.checking, &self.savings, clp("200.000"), "2026-11-28")
            .await;
    }
}

async fn account(app: &Router, input: Value) -> String {
    str_of(
        &post(app, "account_create", json!({ "input": input })).await,
        "id",
    )
    .to_owned()
}

/// Every file name under `dir`, recursively (to see that nothing was written).
fn snapshot(dir: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p.clone());
            }
            out.insert(p);
        }
    }
    out
}

// ───────────────────────────── criteria ─────────────────────────────

/// C01 (tracer): every `tx_list` row, in order, one CRLF line each after a BOM and a header;
/// the bytes are `GOLDEN_ALL`.
#[tokio::test]
async fn e1_c01_tracer_exports_every_tx_list_row_in_order() {
    let h = Household::new("c01").await;
    h.month().await;
    let path = h.out("transacciones.csv");
    let rows = export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let listed = list_all(&h.app, &json!({ "view": "combined" })).await;
    assert_eq!(rows, listed.len() as u64);
    let csv = read(&path);
    let positions: Vec<usize> = Q5_COLUMNS.iter().map(|c| csv.col(c)).collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "DEC-902 Q5 columns out of order: {:?}",
        csv.header
    );
    assert_eq!(csv.header.join(";"), HEADER);
    assert_same_rows(&csv, &listed);
    assert_golden(&path, GOLDEN_ALL);
}

/// C02: signed, decimal comma, no thousands separator, no currency symbol.
#[tokio::test]
async fn e1_c02_amounts_have_a_decimal_comma_no_grouping_and_no_symbol() {
    let h = Household::new("c02").await;
    let uf = account(
        &h.app,
        json!({ "name": "Ahorro UF", "kind": "savings", "currency": "CLF" }),
    )
    .await;
    h.expense(&h.checking, &h.food, clp("45.990"), "2026-11-03", "A")
        .await;
    h.expense(&h.usd, &h.food, money("12,50", "USD"), "2026-11-04", "B")
        .await;
    h.expense(&uf, &h.food, money("1.234,5678", "CLF"), "2026-11-05", "C")
        .await;
    let path = h.out("montos.csv");
    export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let csv = read(&path);
    let by_description = |d: &str| {
        let i = csv
            .column("Descripción")
            .iter()
            .position(|x| *x == d)
            .unwrap();
        (
            csv.get(i, "Monto").to_owned(),
            csv.get(i, "Moneda").to_owned(),
        )
    };
    assert_eq!(by_description("A"), ("-45990".into(), "CLP".into()));
    assert_eq!(by_description("B"), ("-12,50".into(), "USD".into()));
    assert_eq!(by_description("C"), ("-1234,5678".into(), "CLF".into()));
    // The opening balance: positive, no sign, no grouping.
    let i = csv
        .column("Tipo")
        .iter()
        .position(|t| *t == "Saldo inicial")
        .unwrap();
    assert_eq!(csv.get(i, "Monto"), "1000000");
    for m in csv.column("Monto") {
        assert!(
            m.chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == ','),
            "Monto {m:?} has a symbol or a grouping dot"
        );
    }
}

/// C03: account, category (with descendants) and date filters give `tx_list`'s rows; a
/// transfer seen from its destination is positive with the source as `Otra cuenta`.
#[tokio::test]
async fn e1_c03_each_filter_gives_the_rows_tx_list_gives() {
    let h = Household::new("c03").await;
    h.month().await;
    let groceries_parent = {
        let tree = post(
            &h.app,
            "category_tree",
            json!({ "query": { "kind": "expense" } }),
        )
        .await;
        parent_of(&tree, &h.food).expect("the seeded food category has a parent")
    };
    let queries = [
        json!({ "view": "combined", "accountId": h.checking }),
        json!({ "view": "combined", "accountId": h.savings }),
        json!({ "view": "combined", "categoryId": h.food }),
        json!({ "view": "combined", "categoryId": groceries_parent }),
        json!({ "view": "combined", "from": "2026-11-04", "to": "2026-11-30" }),
        json!({ "view": "combined", "accountId": h.checking, "from": "2026-11-30",
                "to": "2026-11-30" }),
    ];
    for (n, q) in queries.iter().enumerate() {
        let path = h.out(&format!("filtro-{n}.csv"));
        let rows = export_ok(&h.app, q.clone(), &path).await;
        let listed = list_all(&h.app, q).await;
        assert_eq!(rows, listed.len() as u64, "{q}");
        assert_same_rows(&read(&path), &listed);
    }
    let path = h.out("ahorro.csv");
    export_ok(
        &h.app,
        json!({ "view": "combined", "accountId": h.savings }),
        &path,
    )
    .await;
    let csv = read(&path);
    let i = csv
        .column("Tipo")
        .iter()
        .position(|t| *t == "Transferencia")
        .unwrap();
    assert_eq!(csv.get(i, "Monto"), "200000");
    assert_eq!(csv.get(i, "Otra cuenta"), "Cuenta corriente");
    assert_eq!(csv.get(i, "Categoría"), "");
    assert_golden(&path, GOLDEN_SAVINGS);
}

/// C04 (F18, F22): member names reach the file neutralised (DEC-917), and an export with a
/// `memberId` holds exactly the rows `tx_list` gives for it.
#[tokio::test]
async fn e1_c04_member_names_are_neutralised_and_the_member_filter_follows_the_list() {
    let h = Household::new("c04m").await;
    let bootstrap = post(&h.app, "app_bootstrap", json!({})).await;
    let me = str_of(&bootstrap["me"], "id").to_owned();
    post(
        &h.app,
        "member_update",
        json!({ "input": { "id": me, "displayName": "@Yo" } }),
    )
    .await;
    let ana = post(
        &h.app,
        "member_add",
        json!({ "input": { "displayName": "=Ana", "color": "member_b" } }),
    )
    .await;
    let ana = str_of(&ana, "id").to_owned();
    // A shared expense is paid from a personal account; its payer is that account's owner.
    let mine = account(
        &h.app,
        json!({ "name": "Cuenta personal", "kind": "checking", "currency": "CLP",
                "scope": "personal" }),
    )
    .await;
    let expense = |date: &str, d: &str, extra: (&str, Value)| {
        let account = if extra.0 == "split" {
            &mine
        } else {
            &h.checking
        };
        let mut input = json!({ "type": "expense", "accountId": account,
                                "categoryId": h.food, "amount": clp("10.000"),
                                "date": date, "description": d });
        input[extra.0] = extra.1;
        input
    };
    for input in [
        expense("2026-11-01", "de Ana", ("attributedMemberId", json!(ana))),
        expense("2026-11-02", "mío", ("attributedMemberId", json!(me))),
        expense(
            "2026-11-03",
            "a medias",
            (
                "split",
                json!({ "mode": "equal", "parts": [{ "memberId": me }, { "memberId": ana }] }),
            ),
        ),
    ] {
        post(&h.app, "tx_create", json!({ "input": input })).await;
    }

    let path = h.out("miembros.csv");
    export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let csv = read(&path);
    let row = |d: &str| {
        (0..csv.rows.len())
            .find(|&i| csv.get(i, "Descripción") == d)
            .unwrap_or_else(|| panic!("no row {d}"))
    };
    assert_eq!(csv.get(row("de Ana"), "Atribuido a"), "'=Ana");
    assert_eq!(csv.get(row("mío"), "Atribuido a"), "'@Yo");
    assert_eq!(csv.get(row("a medias"), "Pagó"), "'@Yo");
    assert_eq!(csv.get(row("a medias"), "Compartido"), "Sí");

    let q = json!({ "view": "combined", "memberId": ana });
    let path = h.out("solo-ana.csv");
    let rows = export_ok(&h.app, q.clone(), &path).await;
    let listed = list_all(&h.app, &q).await;
    assert_eq!(rows, listed.len() as u64);
    assert!(
        rows < csv.rows.len() as u64,
        "the member filter was not applied"
    );
    assert_same_rows(&read(&path), &listed);
}

/// C04: each lens gives `tx_list`'s rows for that view; the M3 columns (DEC-911) carry the
/// row's own fields (`myShare`, `isShared`, the payer's and attributed member's names,
/// neutralised as DEC-912 per DEC-917), empty where the row has none. The personal export's
/// bytes are `GOLDEN_PERSONAL`.
#[tokio::test]
async fn e1_c04_the_lens_gives_the_rows_tx_list_gives() {
    let h = Household::new("c04").await;
    h.month().await;
    let mine = account(
        &h.app,
        json!({ "name": "Cuenta personal", "kind": "checking", "currency": "CLP",
                "scope": "personal" }),
    )
    .await;
    h.expense(&mine, &h.food, clp("7.000"), "2026-11-10", "Café")
        .await;
    let bootstrap = post(&h.app, "app_bootstrap", json!({})).await;
    let name_of = |id: &Value| -> String {
        id.as_str()
            .map(|id| {
                bootstrap["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|m| m["id"] == id)
                    .map(|m| str_of(m, "displayName").to_owned())
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    };
    let mut counts = Vec::new();
    for view in ["personal", "household", "combined"] {
        let q = json!({ "view": view });
        let path = h.out(&format!("lente-{view}.csv"));
        let rows = export_ok(&h.app, q.clone(), &path).await;
        let listed = list_all(&h.app, &q).await;
        assert_eq!(rows, listed.len() as u64, "{view}");
        let csv = read(&path);
        assert_same_rows(&csv, &listed);
        for (i, r) in listed.iter().enumerate() {
            let share = if r["myShare"].is_null() {
                String::new()
            } else {
                plain_of(&r["myShare"])
            };
            assert_eq!(csv.get(i, "Mi parte"), share, "{view} {r}");
            let shared = if r["isShared"] == true { "Sí" } else { "" };
            assert_eq!(csv.get(i, "Compartido"), shared, "{view} {r}");
            assert_eq!(
                csv.get(i, "Pagó"),
                neutral(&name_of(&r["payerMemberId"])),
                "{view} {r}"
            );
            assert_eq!(
                csv.get(i, "Atribuido a"),
                neutral(&name_of(&r["attributedMemberId"])),
                "{view} {r}"
            );
        }
        counts.push(rows);
    }
    // The lenses differ, so following them is observable: Mío holds the personal expense
    // only, Hogar the household month, Todo both.
    assert_eq!(counts[2], counts[0] + counts[1], "{counts:?}");
    assert!(counts[0] >= 1 && counts[1] >= 1, "{counts:?}");
    assert_golden(&h.out("lente-personal.csv"), GOLDEN_PERSONAL);
}

/// C05: more than one 500-row page is exported whole; an empty result is the header only.
#[tokio::test]
async fn e1_c05_every_page_and_an_empty_result() {
    let h = Household::new("c05").await;
    let many = account(
        &h.app,
        json!({ "name": "Caja chica", "kind": "cash", "currency": "CLP" }),
    )
    .await;
    for n in 0..501 {
        let day = 1 + n % 28;
        h.expense(
            &many,
            &h.food,
            clp("1.000"),
            &format!("2026-10-{day:02}"),
            &format!("Gasto {n}"),
        )
        .await;
    }
    let q = json!({ "view": "combined", "accountId": many });
    let path = h.out("muchas.csv");
    assert_eq!(export_ok(&h.app, q.clone(), &path).await, 501);
    let csv = read(&path);
    assert_same_rows(&csv, &list_all(&h.app, &q).await);

    let empty = h.out("vacio.csv");
    let q = json!({ "view": "combined", "from": "2001-01-01", "to": "2001-01-31" });
    assert_eq!(export_ok(&h.app, q, &empty).await, 0);
    let bytes = std::fs::read(&empty).unwrap();
    let csv = parse(&bytes);
    assert!(csv.rows.is_empty());
    let header_line = format!("{}\r\n", csv.header.join(";"));
    assert_eq!(&bytes[BOM.len()..], header_line.as_bytes());
}

/// C06: the category is its path from the root, archived included; a transfer has none.
#[tokio::test]
async fn e1_c06_category_is_its_path_from_the_root() {
    let h = Household::new("c06").await;
    let create = |parent: Option<String>, name: &'static str| {
        let app = h.app.clone();
        async move {
            let c = post(
                &app,
                "category_create",
                json!({ "input": { "kind": "expense", "parentId": parent, "name": name } }),
            )
            .await;
            str_of(&c, "id").to_owned()
        }
    };
    let root = create(None, "Raíz E1").await;
    let mid = create(Some(root.clone()), "Medio E1").await;
    let leaf = create(Some(mid.clone()), "Hoja E1").await;
    h.expense(&h.checking, &leaf, clp("1.000"), "2026-11-02", "en la hoja")
        .await;
    h.expense(&h.checking, &root, clp("1.000"), "2026-11-03", "en la raíz")
        .await;
    h.transfer(&h.checking, &h.savings, clp("1.000"), "2026-11-04")
        .await;
    post(
        &h.app,
        "category_archive",
        json!({ "input": { "id": leaf, "archived": true } }),
    )
    .await;
    let path = h.out("rutas.csv");
    export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let csv = read(&path);
    let category = |d: &str| {
        let i = csv
            .column("Descripción")
            .iter()
            .position(|x| *x == d)
            .unwrap();
        csv.get(i, "Categoría").to_owned()
    };
    assert_eq!(
        category("en la hoja"),
        ["Raíz E1", "Medio E1", "Hoja E1"].join(SEP)
    );
    assert_eq!(category("en la raíz"), "Raíz E1");
    assert_eq!(category("Ahorro"), "");
}

/// C07: an installment purchase is a Gasto with its count and its card leg (or, filtered by
/// category, the matched legs); an FX exchange carries the other leg, signed from the other
/// account, seen from either side.
#[tokio::test]
async fn e1_c07_cuotas_and_fx_rows() {
    let h = Household::new("c07").await;
    post(
        &h.app,
        "tx_create",
        json!({ "input": { "type": "installment_purchase", "accountId": h.card,
                           "categoryId": h.food, "price": clp("12.000"), "installments": 3,
                           "installmentAmount": clp("4.000"), "date": "2026-11-06",
                           "description": "Refrigerador" } }),
    )
    .await;
    post(
        &h.app,
        "tx_create",
        json!({ "input": { "type": "fx_exchange", "fromAccountId": h.checking,
                           "fromAmount": clp("950.000"), "toAccountId": h.usd,
                           "toAmount": money("1.000,00", "USD"), "date": "2026-11-07",
                           "description": "Compra dólares" } }),
    )
    .await;
    for q in [
        json!({ "view": "combined" }),
        json!({ "view": "combined", "categoryId": h.food }),
        json!({ "view": "combined", "accountId": h.usd }),
    ] {
        let path = h.out("cuotas-fx.csv");
        export_ok(&h.app, q.clone(), &path).await;
        assert_same_rows(&read(&path), &list_all(&h.app, &q).await);
    }

    let path = h.out("todo.csv");
    export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let csv = read(&path);
    let at = |d: &str| {
        csv.column("Descripción")
            .iter()
            .position(|x| *x == d)
            .unwrap()
    };
    let cuotas = at("Refrigerador");
    assert_eq!(csv.get(cuotas, "Tipo"), "Gasto");
    assert_eq!(csv.get(cuotas, "Cuotas"), "3");
    assert_eq!(csv.get(cuotas, "Cuenta"), "Visa");
    assert_eq!(csv.get(cuotas, "Monto en otra cuenta"), "");
    let fx = at("Compra dólares");
    assert_eq!(csv.get(fx, "Tipo"), "Transferencia");
    assert_eq!(csv.get(fx, "Cuenta"), "Cuenta corriente");
    assert_eq!(csv.get(fx, "Monto"), "-950000");
    assert_eq!(csv.get(fx, "Moneda"), "CLP");
    assert_eq!(csv.get(fx, "Otra cuenta"), "Cuenta dólares");
    assert_eq!(csv.get(fx, "Monto en otra cuenta"), "1000,00");
    assert_eq!(csv.get(fx, "Moneda en otra cuenta"), "USD");
    assert_eq!(csv.get(fx, "Cuotas"), "");

    let path = h.out("dolares.csv");
    export_ok(
        &h.app,
        json!({ "view": "combined", "accountId": h.usd }),
        &path,
    )
    .await;
    let csv = read(&path);
    let fx = csv
        .column("Descripción")
        .iter()
        .position(|x| *x == "Compra dólares")
        .unwrap();
    assert_eq!(csv.get(fx, "Cuenta"), "Cuenta dólares");
    assert_eq!(csv.get(fx, "Monto"), "1000,00");
    assert_eq!(csv.get(fx, "Moneda"), "USD");
    assert_eq!(csv.get(fx, "Otra cuenta"), "Cuenta corriente");
    assert_eq!(csv.get(fx, "Monto en otra cuenta"), "-950000");
    assert_eq!(csv.get(fx, "Moneda en otra cuenta"), "CLP");
}

/// C08: `;`, `"`, LF and CRLF inside a description round-trip; a plain field is bare; a
/// text field (Descripción, Cuenta, Categoría, Otra cuenta) starting with `=`, `+`, `-` or
/// `@` gets a leading `'` (DEC-912), while amounts stay as they are. (TAB and CR can't lead
/// a name or description: Rust trims them on the way in.)
#[tokio::test]
async fn e1_c08_quoting_round_trips_and_plain_fields_are_bare() {
    let h = Household::new("c08").await;
    // (description, what reads back) — DEC-912, DEC-918 and DEC-923.
    let cases = [
        ("pan; leche", "pan; leche"),
        ("dijo \"hola\"", "dijo \"hola\""),
        ("línea 1\nlínea 2", "línea 1\nlínea 2"),
        ("fila 1\r\nfila 2", "fila 1\r\nfila 2"),
        ("plano e1", "plano e1"),
        ("=1+1", "'=1+1"),
        ("+56 9 1234", "'+56 9 1234"),
        ("-guion", "'-guion"),
        ("@arroba", "'@arroba"),
        ("Almuerzo,=1+1", "Almuerzo,'=1+1"),
        ("nota\n=1+1", "nota\n'=1+1"),
        ("otra\r\n@x", "otra\r\n'@x"),
        ("Almuerzo,\"=1+1", "Almuerzo,\"'=1+1"),
        ("cita\n\"@x", "cita\n\"'@x"),
        ("Feria\t=1+1", "Feria\t'=1+1"),
        ("vuelto; -500", "vuelto; '-500"),
        ("x, +1", "x, '+1"),
    ];
    let descriptions = cases.map(|(d, _)| d);
    for (n, d) in descriptions.iter().enumerate() {
        h.expense(
            &h.checking,
            &h.food,
            clp("1.000"),
            &format!("2026-11-{:02}", n + 1),
            d,
        )
        .await;
    }
    let path = h.out("comillas.csv");
    export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let csv = read(&path);
    let got: BTreeSet<&str> = csv.column("Descripción").into_iter().collect();
    for (d, back) in cases {
        assert!(
            got.contains(back),
            "{d:?} did not read back as {back:?}: {got:?}"
        );
    }
    let raw = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
    assert!(raw.contains(";plano e1;"), "a plain field is quoted");
    assert!(raw.contains(";\"pan; leche\";"));
    assert!(raw.contains(";\"dijo \"\"hola\"\"\";"));
    // DEC-918 quotes a text field with a comma; DEC-923 neutralises every place a reader
    // splitting on `,`, `;` or TAB could start a cell inside a text field (F17, F23, F24).
    assert!(raw.contains(";\"Almuerzo,'=1+1\";"), "{raw}");
    assert_no_formula_cell(&raw);
    for d in ["'=1+1", "'+56 9 1234", "'-guion", "'@arroba"] {
        assert!(raw.contains(&format!(";{d};")), "{d:?} not neutralised");
    }
    assert!(!raw.contains(";'-1000;"), "an amount was neutralised");
    assert!(raw.contains(";-1000;CLP;"));

    // Cuenta, Otra cuenta and Categoría are text columns too.
    let at = account(
        &h.app,
        json!({ "name": "@Cuenta rara", "kind": "cash", "currency": "CLP" }),
    )
    .await;
    let formula = post(
        &h.app,
        "category_create",
        json!({ "input": { "kind": "expense", "parentId": null, "name": "=Fórmula" } }),
    )
    .await;
    h.expense(
        &at,
        str_of(&formula, "id"),
        clp("2.000"),
        "2026-12-01",
        "en cuenta rara",
    )
    .await;
    h.transfer(&h.checking, &at, clp("3.000"), "2026-12-02")
        .await;
    let path = h.out("formulas.csv");
    export_ok(
        &h.app,
        json!({ "view": "combined", "from": "2026-12-01" }),
        &path,
    )
    .await;
    let csv = read(&path);
    let at_row = |d: &str| {
        csv.column("Descripción")
            .iter()
            .position(|x| *x == d)
            .unwrap()
    };
    let e = at_row("en cuenta rara");
    assert_eq!(csv.get(e, "Cuenta"), "'@Cuenta rara");
    assert_eq!(csv.get(e, "Categoría"), "'=Fórmula");
    assert_eq!(csv.get(e, "Monto"), "-2000");
    let t = at_row("Ahorro");
    assert_eq!(csv.get(t, "Cuenta"), "Cuenta corriente");
    assert_eq!(csv.get(t, "Otra cuenta"), "'@Cuenta rara");
}

/// C09: `cursor` or `limit` in the query → VALIDATION on `query`, no file.
#[tokio::test]
async fn e1_c09_cursor_or_limit_is_refused() {
    let h = Household::new("c09").await;
    h.month().await;
    for q in [
        json!({ "view": "combined", "limit": 10 }),
        json!({ "view": "combined", "cursor": "2026-11-30~0190b000-0000-7000-8000-000000000001" }),
    ] {
        let path = h.out("paginado.csv");
        let (status, body) = export(&h.app, q.clone(), &path).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{q} → {body}");
        assert_eq!(body["code"], "VALIDATION", "{body}");
        assert_eq!(body["fields"]["query"], "invalid", "{body}");
        assert!(!path.exists(), "{q} wrote a file");
    }
}

/// C10: an invalid query answers exactly `tx_list`'s error for it, and no file.
#[tokio::test]
async fn e1_c10_an_invalid_query_answers_tx_lists_error() {
    let h = Household::new("c10").await;
    let unknown = "0190b000-0000-7000-8000-00000000e1e1";
    for q in [
        json!({ "view": "everything" }),
        json!({ "view": "combined", "colour": "red" }),
        json!({ "view": "combined", "from": "2026-13-01" }),
        json!({ "view": "combined", "categoryId": unknown }),
        json!({ "view": "combined", "accountId": unknown }),
        json!({ "view": "combined", "categoryId": "not-a-uuid" }),
    ] {
        let (list_status, list_body) = call(&h.app, "tx_list", json!({ "query": q })).await;
        assert_ne!(
            list_status,
            StatusCode::OK,
            "{q} should be invalid for tx_list"
        );
        let path = h.out("invalido.csv");
        let (status, body) = export(&h.app, q.clone(), &path).await;
        assert_eq!(status, list_status, "{q}: {body} vs {list_body}");
        assert_eq!(body["code"], list_body["code"], "{q}");
        assert_eq!(body["fields"], list_body["fields"], "{q}");
        assert!(!path.exists(), "{q} wrote a file");
    }
}

/// A directory that exists and refuses a new file even to root: `/proc` on Linux (Docker and
/// CI run as root), the read-only `/dev` on macOS, where `/proc` does not exist (F9).
fn refused_dir() -> &'static Path {
    Path::new(if cfg!(target_os = "linux") {
        "/proc"
    } else {
        "/dev"
    })
}

/// C11: a write the OS refuses is `unwritable` and leaves nothing; a successful export
/// replaces a file already at the path and leaves no temp file beside it.
#[tokio::test]
async fn e1_c11_a_failed_write_is_unwritable_and_success_replaces() {
    let h = Household::new("c11").await;
    h.month().await;
    let refused = refused_dir().join("mrk-e1-export.csv");
    let (status, body) = export(&h.app, json!({ "view": "combined" }), &refused).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "VALIDATION");
    assert_eq!(body["fields"]["path"], "unwritable", "{body}");
    assert!(
        !str_of(&body, "message").contains(refused_dir().to_str().unwrap()),
        "{body}"
    );

    let folder = h.out("carpeta");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("existente.csv");
    std::fs::write(&path, "viejo").unwrap();
    let rows = export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let csv = read(&path);
    assert_eq!(csv.rows.len() as u64, rows);
    let left: Vec<PathBuf> = snapshot(&folder).into_iter().collect();
    assert_eq!(left, vec![path.clone()], "a temp file was left beside it");
}

/// C12 (abuse): hostile paths are refused as `invalid` and nothing is written anywhere.
#[tokio::test]
async fn e1_c12_hostile_paths_are_refused_and_nothing_is_written() {
    let h = Household::new("c12").await;
    h.month().await;
    let dir_named_csv = h.out("carpeta.csv");
    std::fs::create_dir(&dir_named_csv).unwrap();
    let a_file = h.out("archivo.txt");
    std::fs::write(&a_file, "x").unwrap();
    let paths: Vec<String> = vec![
        String::new(),
        "relativo.csv".into(),
        h.out(".zshrc").to_str().unwrap().into(),
        h.out("a.csv.sh").to_str().unwrap().into(),
        h.out("sin-extension").to_str().unwrap().into(),
        dir_named_csv.to_str().unwrap().into(),
        h.out("no-existe/a.csv").to_str().unwrap().into(),
        a_file.join("dentro.csv").to_str().unwrap().into(),
    ];
    let before = snapshot(&h.dir);
    for p in &paths {
        let (status, body) = call(
            &h.app,
            "tx_export_csv",
            json!({ "input": { "query": { "view": "combined" }, "path": p } }),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{p:?} → {body}");
        assert_eq!(body["code"], "VALIDATION", "{p:?}");
        assert_eq!(body["fields"]["path"], "invalid", "{p:?} → {body}");
        if !p.is_empty() {
            assert!(!str_of(&body, "message").contains(p.as_str()), "{body}");
        }
    }
    assert_eq!(snapshot(&h.dir), before, "a refused export wrote a file");
    assert!(!Path::new("relativo.csv").exists());
}

/// The variable that makes C13's test run its logging half (in a child process).
const C13_CHILD: &str = "MRK_E1_C13_LOG_CHILD";

/// C13: no log line at any level holds the path, a description or an amount; the export's
/// `info` line says the command, its outcome and the row count.
///
/// The devserver runs each command on a blocking thread, and `tracing` caches a callsite's
/// interest process-wide, so a test's thread-local subscriber misses lines. As B1's
/// `never_logged_passphrase_paths_or_content`, the test reruns itself in a child process with
/// a global subscriber at TRACE and checks what the child wrote.
#[tokio::test]
async fn e1_c13_nothing_sensitive_is_logged() {
    if let Some(out) = std::env::var_os(C13_CHILD) {
        return c13_log_scenario(PathBuf::from(out)).await;
    }
    let dir = TempDir::new("e1-c13-parent");
    let out = dir.0.join("logs.txt");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "acceptance_e1::e1_c13_nothing_sensitive_is_logged",
            "--exact",
            "--test-threads=1",
        ])
        .env(C13_CHILD, &out)
        .output()
        .unwrap();
    // Its output stays out of this run's (its own `test result` line would be counted).
    assert!(
        child.status.success(),
        "the logging scenario failed: {}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("tx_export_csv"),
        "no export log line:\n{text}"
    );
    let info: Vec<&str> = text
        .lines()
        .filter(|l| l.contains(" INFO ") && l.contains("tx_export_csv") && l.contains("OK"))
        .collect();
    assert!(
        info.iter().any(|l| l.contains("rows=2")),
        "the info line has no row count (expense + opening balance):\n{text}"
    );
    let refused = refused_dir().join("e1.csv");
    let paths = std::fs::read_to_string(out.with_extension("paths")).unwrap();
    let mut secrets = vec![
        "registro-secreto",
        refused.to_str().unwrap(),
        "x.txt",
        "Descripción secreta E1",
        "7316249",
        "7.316.249",
        "1000000",
    ];
    secrets.extend(paths.lines());
    assert!(paths.lines().count() >= 2, "the child's paths: {paths:?}");
    for secret in secrets {
        let hits: Vec<&str> = text.lines().filter(|l| l.contains(secret)).collect();
        assert!(hits.is_empty(), "{secret:?} was logged: {hits:#?}");
    }
}

/// C13's child half: a global subscriber at TRACE into `out`, then one export and three
/// refusals (a `.txt` path, a folder that refuses writes, a `limit`).
async fn c13_log_scenario(out: PathBuf) {
    let file = std::fs::File::create(&out).unwrap();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .without_time()
        .with_writer(Mutex::new(file))
        .init();
    let h = Household::new("c13").await;
    h.expense(
        &h.checking,
        &h.food,
        clp("7.316.249"),
        "2026-11-03",
        "Descripción secreta E1",
    )
    .await;
    let path = h.out("registro-secreto.csv");
    let paths = [
        path.display().to_string(),
        h.out("x.txt").display().to_string(),
    ];
    std::fs::write(out.with_extension("paths"), paths.join("\n")).unwrap();
    export_ok(&h.app, json!({ "view": "combined" }), &path).await;
    let _ = export(&h.app, json!({ "view": "combined" }), &h.out("x.txt")).await;
    let _ = export(
        &h.app,
        json!({ "view": "combined" }),
        &refused_dir().join("e1.csv"),
    )
    .await;
    let _ = export(&h.app, json!({ "view": "combined", "limit": 1 }), &path).await;
}

/// C14 (shell): the window's capability is exactly core IPC, open and save dialogs.
#[test]
fn e1_c14_the_shell_grants_dialog_save_and_nothing_else_new() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../desktop/src-tauri/capabilities/default.json");
    let caps: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut permissions: Vec<&str> = caps["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    permissions.sort_unstable();
    assert_eq!(
        permissions,
        ["core:default", "dialog:allow-open", "dialog:allow-save"]
    );
}

/// JRN-900 (DEC-904; B1 and E1, owned by E1 as the slice merged last): over HTTP on a
/// file-backed DB, a household's month → a backup with a passphrase → a change → a restore →
/// the data is back and the pre-restore copy exists → the export is the golden file.
#[tokio::test]
async fn jrn900_backup_restore_then_export_matches_the_golden_file() {
    let h = Household::new("jrn900").await;
    h.month().await;
    let all = json!({ "view": "combined" });
    let before = list_all(&h.app, &all).await;
    let folder = h.out("respaldos");
    std::fs::create_dir_all(&folder).unwrap();
    let passphrase = "frase de prueba jrn900";
    let made = post(
        &h.app,
        "backup_create",
        json!({ "input": { "folder": folder.display().to_string(), "passphrase": passphrase } }),
    )
    .await;
    let file = folder.join(str_of(&made, "fileName"));

    h.expense(
        &h.checking,
        &h.food,
        clp("3.000"),
        "2026-11-15",
        "Después del respaldo",
    )
    .await;
    assert_ne!(list_all(&h.app, &all).await, before);
    // The changed data exports something else: the golden file below proves the restore.
    let changed = h.out("antes-de-restaurar.csv");
    export_ok(&h.app, all.clone(), &changed).await;
    assert_ne!(std::fs::read_to_string(&changed).unwrap(), GOLDEN_ALL);

    let restored = post(
        &h.app,
        "backup_restore",
        json!({ "input": { "path": file.display().to_string(), "passphrase": passphrase } }),
    )
    .await;
    assert_eq!(list_all(&h.app, &all).await, before, "the data is back");
    let pre = str_of(&restored, "preRestoreFileName");
    assert!(h.dir.join(pre).is_file(), "no pre-restore copy {pre:?}");

    let path = h.out("despues-de-restaurar.csv");
    assert_eq!(export_ok(&h.app, all, &path).await, 5);
    assert_golden(&path, GOLDEN_ALL);
}

/// Journey (REQ-906 step 1): a household's month, filtered by account, exported over HTTP
/// and opened as an es-CL spreadsheet would read it.
#[tokio::test]
async fn e1_journey_export_a_filtered_list_over_http() {
    let h = Household::new("jrn").await;
    h.month().await;
    let q = json!({ "view": "combined", "accountId": h.checking });
    let path = h.out("cuenta-corriente.csv");
    let rows = export_ok(&h.app, q.clone(), &path).await;
    let listed = list_all(&h.app, &q).await;
    assert_eq!(rows, listed.len() as u64);
    let csv = read(&path);
    assert_same_rows(&csv, &listed);
    assert!(
        csv.column("Cuenta")
            .iter()
            .all(|c| *c == "Cuenta corriente")
    );
    let total: i64 = csv
        .column("Monto")
        .iter()
        .map(|m| m.parse::<i64>().unwrap())
        .sum();
    // 1.000.000 opening − 45.990 + 1.500.000 − 200.000, all CLP (no decimals).
    assert_eq!(total, 2_254_010);
}

/// The parent id of category `id` in a `category_tree` answer.
fn parent_of(nodes: &Value, id: &str) -> Option<String> {
    nodes.as_array()?.iter().find_map(|n| {
        let children = n["children"].as_array()?;
        if children.iter().any(|c| c["id"] == id) {
            Some(str_of(n, "id").to_owned())
        } else {
            parent_of(&n["children"], id)
        }
    })
}
