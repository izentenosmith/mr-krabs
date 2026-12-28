# 08 · Development Environment

Development runs in **Docker** so every machine gets the same toolchain. The shipped product is the Tauri desktop app; in Docker the same `mr-krabs-core` runs behind a small **dev-only HTTP shell** so the UI can be developed in a browser ([ADR-0007](adr/0007-devserver-http-shell.md)).

## Services

```mermaid
flowchart LR
    Browser["Browser<br/>localhost:5173"] --> front
    subgraph compose["docker compose (project: checkout dir)"]
        front["front<br/>Vite + React + shadcn<br/>:5173"] -- "/api proxy" --> back["back<br/>mrk-devserver (axum)<br/>+ mr-krabs-core<br/>:7878"]
        back --> vol[("mrk-data volume<br/>/data/mrkrabs.sqlite")]
        db["db<br/>sqlite-web (read-only)<br/>:8081"] --> vol
    end
    Browser2["Browser<br/>localhost:8081"] --> db
```

| Service | What it runs | Port | Notes |
|---|---|---|---|
| `back` | `cargo watch … run -p mrk-devserver` | 7878 | Hot-reloads on changes in `crates/` and `apps/devserver/`. First start compiles everything (several minutes). |
| `front` | `vite` dev server | 5173 | Proxies `/api/*` to `back`. `@mr-krabs/api-client` auto-selects the HTTP transport in the browser. |
| `db` | `sqlite-web --read-only` | 8081 | SQLite is an embedded file, not a server: this service shares the data volume and lets you browse tables. Writes go only through the core. |
| `test-back` *(profile `test`)* | SQL-logic guardrail, migrations apply, `cargo fmt --check`, `clippy -D warnings`, `cargo test` (all `--locked`) | – | Same steps as CI's `guardrails` (except the gitleaks scan) and `rust` jobs. Own target volume (no lock contention with `back`) and no dev DB mount. |
| `test-front` *(profile `test`)* | `pnpm install --frozen-lockfile`, `lint`, `typecheck`, `test`, `build` | – | Same steps as CI's `frontend` job. |

## Everyday commands

```bash
docker compose up --build            # start back + front + db
docker compose logs -f back          # follow the core
docker compose --profile test run --rm test-back
docker compose --profile test run --rm test-front
docker compose down                  # stop (keeps data)
docker compose down -v               # stop and wipe data + caches
```

`Cargo.lock` and `pnpm-lock.yaml` are committed and CI installs from them frozen; commit any change to them along with the manifest change that caused it.

The compose project name comes from the checkout directory, so each git worktree gets its own volumes (build cache and dev DB). Ports are fixed and bound to `127.0.0.1`, so run one worktree's stack at a time.

## Native (desktop app)

The Tauri window must run natively on macOS:

```bash
# prerequisites: Rust (rustup), Node 22, pnpm (corepack enable), Xcode CLT
pnpm install
pnpm tauri dev          # opens the desktop app, UI talks to Rust over IPC
pnpm tauri build        # .app / .dmg in target/release/bundle
```

## Native (without Docker)

```bash
cargo test --workspace --exclude mr-krabs-desktop
cargo run -p mrk-devserver               # http://127.0.0.1:7878, DB in ./.data/
pnpm install && pnpm dev                 # http://localhost:5173
pnpm lint && pnpm typecheck && pnpm test
```

## When CI's `desktop` job gets no runner

`desktop` compiles the Tauri shell for Apple silicon on a free GitHub Intel macOS runner (the arm64 ones are the scarce ones). When none is free, GitHub cancels the job after 15 minutes with **0 steps** run and the annotation "The job was not acquired by Runner of type hosted". That says nothing about the code; `desktop-linux` still compiled the shell, except for its macOS-only dependencies. Re-run it once (`gh run rerun <run-id> --failed`); if it is cancelled again, ask the owner.

The same check runs on any Mac with the native prerequisites above, from the root of a clean checkout of the PR's head:

```bash
pnpm install --frozen-lockfile
pnpm build                                  # first: the shell embeds apps/desktop/dist
cargo check --locked -p mr-krabs-desktop
```

Report it with the commit it ran on. It informs the owner's decision; it does not turn the CI job green.

## Changing the UI

Every visual decision is in [MASTER.md](../design-system/mr-krabs/MASTER.md) and the page's own spec in [`pages/`](../design-system/mr-krabs/pages/). Read both first, and update them in the same PR.

## Endpoints (devserver)

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/api/health` | Core health (version, schema). Used by the compose healthcheck. |
| `GET` | `/api/commands` | Command catalogue. |
| `POST` | `/api/invoke/{command}` | Same commands as Tauri, JSON args/result. Errors: `422` refused input or file, `404` unknown, `409` conflict or a cancelled import, `501` registered but not built, `500` internal. |

The devserver binds to `127.0.0.1:7878` by default (`MRK_BIND`), and its database is the file in `MRK_DB_PATH` (by default, one under `./.data/`). A request whose `Host` is not this machine or compose's `back` gets `403`. The container sets `0.0.0.0` and compose publishes it on `127.0.0.1` only. It shuts down cleanly on Ctrl-C and SIGTERM (`docker stop`, cargo-watch restarts), and it is never packaged with the app.

## Logs (desktop app)

The Tauri shell writes a daily-rotated `mrkrabs.*.log` (14 files kept) to the app log directory, `~/Library/Logs/cl.mrkrabs.app/` on macOS. `RUST_LOG` overrides the default `info` level. There is no remote sink.
