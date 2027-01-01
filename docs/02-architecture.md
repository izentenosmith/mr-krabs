# 02 · Architecture

## Layers at a glance

```mermaid
flowchart TB
    subgraph UI["React + shadcn/ui  (presentation only)"]
        Pages[Pages / components]
        VS[View state: filters, forms, modals]
        Client["@mr-krabs/api-client<br/>(generated, typed)"]
        Pages --> VS --> Client
    end

    subgraph Shell["Tauri v2 shell  (thin)"]
        Cmds["#[tauri::command] handlers<br/>deserialize → delegate → serialize"]
        OS["OS adapters: dialogs, paths,<br/>Keychain, lifecycle, menu"]
    end

    subgraph Core["mr-krabs-core  (Rust workspace — all logic)"]
        Svc["Application services<br/>(use cases)"]
        Dom["Domain: ledger, money,<br/>budgets, reports"]
        Imp[Importers]
        AI["AI extraction<br/>(optional)"]
        Sync["Sync engine<br/>HLC · change log · P2P"]
        Store["Store: rusqlite repositories"]
        Svc --> Dom
        Svc --> Imp --> AI
        Svc --> Sync
        Svc --> Store
        Sync --> Store
    end

    DB[(SQLite file<br/>WAL)]
    Peer[[Partner's Mr Krabs<br/>on LAN]]

    Client -- "invoke() / events" --> Cmds
    Cmds --> Svc
    OS -. "ports (traits)" .-> Svc
    Store --> DB
    Sync <-- "mDNS + Noise/TCP" --> Peer
```

### Responsibilities & hard rules

| Layer | Owns | Must never |
|---|---|---|
| **React UI** | Layout, rendering DTOs, local view state, form input capture, charts (rendering pre-computed series), i18n strings. | Add, subtract, convert or aggregate money; call `@tauri-apps/api` directly (only via `api-client`); read files. |
| **api-client** (TS) | Generated types + thin `invoke` wrappers, event subscriptions, error mapping. | Contain business logic. |
| **Tauri shell** | Window, menus, file dialogs, app paths, Keychain, auto-start of sync, wiring core to OS adapters. | Run SQL, compute balances, validate domain rules. Each command ≤ ~10 lines. |
| **mr-krabs-core** | Everything else: validation, ledger invariants, money math, FX, budgets, reports, import parsing, dedup, sync, migrations. | Depend on Tauri, React, or macOS APIs (OS needs are *ports* = traits implemented by the shell). |
| **SQLite** | Durable storage, indexes, `CHECK`/`FOREIGN KEY`/`UNIQUE` constraints. | Triggers, views with logic, UDFs with side effects, stored procedures. |

> Constraints like `CHECK (amount_minor <> 0)` and foreign keys are **allowed** — they are integrity guards, not business logic. Business rules (balanced entries, budget math) live in Rust.

## Repository layout

Target layout. Not there yet: `src-tauri/src/commands/` and `adapters/` (the shell is still one `lib.rs`), and the AI providers (M6). The two sync crates are there, but nothing syncs yet (M7, M8).

```text
mr-krabs/
├── Cargo.toml                    # Rust workspace
├── package.json / pnpm-workspace.yaml
├── crates/
│   ├── mrk-money/                # Money, Currency, FxRate, rounding — no deps on anything else
│   ├── mrk-domain/               # Ledger rules, budgets, reports, cards, recurring, shares, import matching, rules, suggestions (pure, no IO)
│   ├── mrk-store/                # rusqlite repositories, import staging, change log, migrations (*.sql, no triggers)
│   ├── mrk-import/               # File readers: CSV, XLSX, XLS, PDF and the rate CSV
│   ├── mrk-ai/                   # Optional LLM extraction: today only the provider type; behind a cargo feature from M6
│   ├── mrk-sync/                 # HLC, exchange contract, merge rules, positions, batch format; no network, no storage (mrk-store writes the change log, mr-krabs-core implements the exchange)
│   ├── mrk-net/                  # Finds the other Mac (its own mDNS), pairs by typed code, encrypted sessions (Noise); depends on no other mrk crate
│   └── mr-krabs-core/            # Facade: application services + DTOs + command catalogue
├── apps/
│   ├── devserver/                # Dev-only HTTP shell over the core (docker compose `back`, ADR-0007)
│   └── desktop/
│       ├── src-tauri/            # Tauri v2 shell (depends ONLY on mr-krabs-core)
│       │   ├── src/commands/*.rs
│       │   ├── src/adapters/     # Keychain, paths, dialogs implementing core ports
│       │   └── tauri.conf.json
│       └── src/                  # React app (Vite + TS + Tailwind + shadcn/ui)
│           ├── components/ui/    # shadcn generated components
│           ├── features/         # accounts/, transactions/, budget/, cards/, settle-up/, settings/, …
│           ├── routes/           # TanStack Router route components (router.tsx: hash history)
│           ├── i18n/             # react-i18next resources: es-CL (default), en
│           └── lib/              # class-name helpers, hooks (no money formatting)
├── design-system/mr-krabs/       # UI design system: MASTER.md, patterns/ + pages/<page>.md overrides
├── packages/
│   └── api-client/               # Generated bindings (specta) + typed wrappers
├── docker/                       # back.Dockerfile, front.Dockerfile (dev images)
├── compose.yaml                  # back + front + db (+ test profile)
├── docs/
├── tools/
│   ├── check-no-sql-logic.sh     # CI: fail on CREATE TRIGGER/VIEW/PROCEDURE in migrations
│   ├── release/                  # .dmg build, inspection and launch check
│   └── fixtures/                 # mrk-fixtures: synthetic statements and workbooks, test-only
└── .github/workflows/
    ├── ci.yml                    # branch policy, fmt, clippy, tests, eslint, typecheck, docker, gitleaks
    └── package.yml, macos-bundle.yml, release.yml   # the .dmg: on a PR, the shared build, from a tag
```

### Crate dependency graph (enforced by Cargo)

```mermaid
flowchart LR
    money[mrk-money]
    domain[mrk-domain]
    store[mrk-store]
    import[mrk-import]
    ai["mrk-ai<br/>(types only until M6)"]
    sync[mrk-sync]
    net[mrk-net]
    core[mr-krabs-core]
    tauri[src-tauri]

    domain --> money
    store --> sync
    store -- "limit of an amount" --> money
    import --> domain & money
    core --> store & import & ai & sync & net & domain & money
    tauri --> core
    devserver["devserver<br/>(dev only)"] --> core
```

`src-tauri` and `devserver` depend **only** on `mr-krabs-core`. `mrk-domain` has no IO dependencies (no `rusqlite`, no `tokio`), so all financial rules are testable as pure functions.

### Boundary enforcement

| Boundary | Mechanism |
|---|---|
| No floats in money | Workspace-wide: root `clippy.toml` `disallowed-types = ["f32", "f64"]` plus `[workspace.lints.clippy]` `disallowed_types` and `float_arithmetic` = `deny`; CI runs clippy with `-D warnings`. |
| No SQL logic | `tools/check-no-sql-logic.sh` greps migrations + `.rs` SQL strings for `TRIGGER`, `CREATE VIEW`, `PROCEDURE`, `create_function`. CI fails on hit. |
| Tauri stays thin | Shell depends only on `mr-krabs-core`; review rule: commands contain no `rusqlite`, no arithmetic. |
| React stays presentational | ESLint `no-restricted-imports` for `@tauri-apps/*` outside `packages/api-client`; money values arrive as `MoneyDto` with a pre-formatted string; no arithmetic helpers exported for money. |

## Runtime view

### Command request (e.g. create transaction)

```mermaid
sequenceDiagram
    autonumber
    participant C as React component
    participant A as api-client
    participant T as Tauri command
    participant S as core::App
    participant D as domain::JournalEntry
    participant R as store::Store
    participant L as store::change_log

    C->>A: api.tx.create(input)
    A->>T: invoke("tx_create", { input })
    T->>S: app.tx_create(input)
    S->>D: validate & build JournalEntry (balanced?)
    D-->>S: Ok(entry) / DomainError
    S->>R: BEGIN, insert entry and postings
    S->>L: append change rows (HLC, device)
    S->>R: COMMIT
    S-->>T: TxDetailDto
    T-->>A: Result<TxDetailDto, ApiError>
    A-->>C: typed result
    C->>C: invalidate its queries
```

The UI refreshes its own queries. An event for changes it didn't ask for, `ledger:changed`, comes with sync (M7).

### Process & threads
- Tauri main thread: UI/IPC.
- **Until M7** the core is synchronous: the shell holds one `App` (one SQLite connection, WAL) behind a `Mutex`, and every `App` method is one call and one SQL transaction. Commands that can take long, such as imports, backups and the CSV export, run off the main thread, so the window keeps responding. `import_progress` and `import_cancel` answer without waiting for that lock, and the shell emits `import:progress` meanwhile.
- **From M7** (sync), the core moves onto a **tokio** runtime owned by the shell: one **writer** connection (serialized through an `mpsc` actor) + a small pool of **read** connections (WAL allows concurrent reads). The `App` API stays the same, so callers don't change.
- **One process per database**: a shell opens it with `App::open_alone`, which locks an empty file beside it (`mrkrabs.lock`) for as long as the app runs. A second copy says that the app is already open and closes, before it touches the database or has a window. The system releases the lock however the process ends; the file stays and is never deleted. If the lock can't be taken for another reason, the app opens and logs a warning.
- **The app lock** (`AppLock`, REQ-909) lives beside the `App`, and before it. It applies only with a sealed `database-key` file beside the database. Then the app starts locked: it takes the one-copy lock, and the database is neither opened nor created until the first approval. It locks again after 15 minutes without use, and when the Mac locks or sleeps; the clocks are read each time somebody asks, so a late timer never leaves it open. A later lock refuses commands and hides the page; the database stays open, and what is running goes on. Each shell gives it a `KeySource` and a `MacState`. The desktop app uses a lock that never locks until its own two are built.
- Pairing (M8) runs beside the `App`, in `SyncService`, on ordinary threads. Each shell gives it a `KeyStore`, the computer's name and the network to use. Its commands start something or read a state, and return; the threads wait for the network, the key store and the two people. They take the `App` only for one short transaction, so `sync_status` and `sync_pairing` answer while an import holds it.
- Locks are taken in this order: the `App`, the service's state, what is known of the paired Mac. The app lock's state comes after the `App`, and while holding it only the `MacState` is read, which answers at once. Nobody asks for the `App` while holding the state.
- The rest of the sync engine will be a background task too.
- AI extraction runs as a cancellable background job emitting progress events.

## Deployment view

```mermaid
flowchart LR
    subgraph HomeLAN["Home Wi-Fi / LAN"]
        subgraph MacA["Mac A (you)"]
            AppA[Mr Krabs.app] --- DBA[(mrkrabs.sqlite)]
            AppA --- KCA["The shell's key store: device key<br/>Keychain: DB key"]
        end
        subgraph MacB["Mac B (partner)"]
            AppB[Mr Krabs.app] --- DBB[(mrkrabs.sqlite)]
            AppB --- KCB["The same"]
        end
        AppA <-- "_mrkrabs._tcp mDNS<br/>Noise XX over TCP" --> AppB
    end
    AppA -. "opt-in only" .-> LLM["AI provider<br/>(local Ollama or user's own API key)"]
    AppA -. "opt-in only" .-> FX[Public FX source]
```

Data location: `~/Library/Application Support/cl.mrkrabs.app/` (`mrkrabs.sqlite`, the empty `mrkrabs.lock`, and the last three `mrkrabs.pre-restore-*.sqlite` copies a restore keeps). Backups go to the folder the user picks ([ADR-0017](adr/0017-backup-file-format.md)).

A backup or pre-restore copy made while an import is under review keeps that import's bank text, even after the review is finished or discarded. Backups are encrypted; pre-restore copies are plain SQLite files. The app keeps the newest three pre-restore copies, and you can delete them from this folder by hand.

## Cross-cutting concerns

| Concern | Approach |
|---|---|
| Errors | `thiserror` in core → `ApiError { code, message }` (serializable, stable `code` enum; per-field `fields` added with the first forms, see [04](04-command-boundary.md#errors)). UI maps `code` to i18n text. |
| Logging | `tracing` + `tracing-appender`: daily-rotated local file in the app log dir, 14 files kept; never logs amounts/descriptions at `info`; no remote sink. |
| Migrations | Forward-only numbered SQL files embedded in `mrk-store`, run at startup, each in its own transaction; schema version in `PRAGMA user_version`. Sync refuses peers with incompatible schema. |
| Time | Dates of transactions are civil `NaiveDate` (no TZ); audit timestamps are HLC (UTC ms + counter). |
| IDs | UUIDv7 (time-ordered, globally unique, good B-tree locality), except seeded rows and remembered category names, which use UUIDv5 ([ADR-0008](adr/0008-deterministic-ids-for-seeded-rows.md)). |
| i18n | `es-CL` default, `en`. UI strings live in typed `react-i18next` resources (`apps/desktop/src/i18n/`). Number formatting performed in Rust (`MoneyDto.display`) to guarantee consistency; UI may use `Intl` for non-money numbers. |
| UI design | [Design system](../design-system/mr-krabs/MASTER.md): semantic tokens in `apps/desktop/src/index.css`, aqua, celadon, rose and orchid on a white base ([§2](../design-system/mr-krabs/MASTER.md#2-color)), light/dark via macOS appearance, system fonts only (offline), color never the sole signal. |
| Testing | Unit + property tests (proptest) in money/domain; `insta` snapshots for wire contracts; repository tests on in-memory SQLite; importer golden files; whole months run over HTTP through the devserver (`apps/devserver/src/journey*.rs`); Vitest + Testing Library and axe-core for the UI. From M7, sync simulation tests (two in-process peers with random offline edits). |
