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

Every visual decision is in [MASTER.md](../design-system/mr-krabs/MASTER.md) and the page's own spec in [`pages/`](../design-system/mr-krabs/pages/). Read both first, with the [`patterns/`](../design-system/mr-krabs/patterns/) files they link to, and update them in the same PR.

## Endpoints (devserver)

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/api/health` | Core health (version, schema). Used by the compose healthcheck. |
| `GET` | `/api/commands` | Command catalogue. |
| `POST` | `/api/invoke/{command}` | Same commands as Tauri, JSON args/result. Errors: `422` refused input or file, `404` unknown, `409` conflict or a cancelled import, `423` while the app is locked (`/api/health` too), `501` registered but not built, `500` internal. |

The devserver binds to `127.0.0.1:7878` by default (`MRK_BIND`), and its database is the file in `MRK_DB_PATH` (by default, one under `./.data/`). A second devserver on the same file is refused: it says that it is already open and exits. A request whose `Host` is not this machine or compose's `back` gets `403`, and so does one from a page of another site, by its `Origin`. The container sets `0.0.0.0` and compose publishes it on `127.0.0.1` only. Two devservers on this machine can be paired: give each its own `MRK_BIND`, `MRK_DB_PATH` and `MRK_COMPUTER_NAME`, and the same `MRK_SYNC_PORT` (7879 by default). It shuts down cleanly on Ctrl-C and SIGTERM (`docker stop`, cargo-watch restarts), and it is never packaged with the app.

### The lock screen in a browser

The app lock applies only with a `database-key` file beside the database. The devserver has a made-up chip and Mac to try it, which the desktop app doesn't have. Use a folder of its own, never one with real data:

```bash
mkdir -p .data/lock && touch .data/lock/database-key
MRK_DB_PATH=.data/lock/mrkrabs.sqlite MRK_FAKE_LOCK=cancelled,approved cargo run -p mrk-devserver
```

`MRK_FAKE_LOCK` lists the answers in order, and the last one repeats: `approved`, `cancelled`, `not_now`, `too_new`, `cannot_open`. Each takes 3 seconds. The app locks again 30 seconds after each approval, or after `MRK_FAKE_LOCK_SECONDS`. Without `MRK_FAKE_LOCK` there is no chip, and nothing unlocks.

## Logs (desktop app)

The Tauri shell writes a daily-rotated `mrkrabs.*.log` (14 files kept) to the app log directory, `~/Library/Logs/cl.mrkrabs.app/` on macOS. `RUST_LOG` overrides the default `info` level. There is no remote sink.

## Cutting a release (macOS)

Releases are universal `.dmg` files in a **draft** GitHub Release, built by `.github/workflows/release.yml` from a version tag ([ADR-0018](adr/0018-release-signing.md), DEC-902 Q6). Nothing is published until the owner publishes the draft. There is no updater.

1. Bump the version to `X.Y.Z` in all three places: `[workspace.package]` in `Cargo.toml`, `apps/desktop/package.json` and `apps/desktop/src-tauri/tauri.conf.json`. Then open a PR into `dev`. It runs `package.yml`, which builds, inspects and launch-checks an ad-hoc `.dmg` and uploads it as an artifact.
2. Merge `dev` into `main` (owner approval). For an owner check before that, tag a pre-release on `dev` instead: `vX.Y.Z-rc.N`.
3. Tag and push: `git tag vX.Y.Z origin/main && git push origin vX.Y.Z`.
4. The workflow first runs `tools/release/check-version.sh --on-branch`. The tag must equal the three versions, and its commit must be on `main` (`-rc` tags: on `dev`). It then builds, inspects (`tools/release/inspect-bundle.sh`) and launch-checks (`tools/release/launch-check.sh`) the ad-hoc `.dmg`. After that, the `sign` job waits for the owner's approval, the `verify` job inspects and launch-checks the `.dmg` that will ship, and the workflow creates the draft (a pre-release for `-rc`; its notes state the signing mode). If a release for the tag already exists, delete it before re-running. If the `sign` job failed, use **Re-run failed jobs** and approve it again. If `verify` or the draft failed, use it too, but in Developer ID mode that works only within a day of the `sign` job, because the signed `.dmg` artifact expires then. After that, or once the ad-hoc artifacts expire (14 days), use **Re-run all jobs**, which builds and signs again and waits for the owner's approval again.
5. Download the `.dmg` from the draft and install it on a Mac. Open it with right-click → Open, or System Settings → Privacy & Security → Open Anyway, unless it is Developer ID signed. Run the owner checklist, then publish the draft.

**Signing (DEC-916).** Builds never see a secret: they are always ad-hoc (`bundle.macOS.signingIdentity: "-"`). For a pushed `v*` tag, release.yml's `sign` job runs in the protected GitHub environment `release`. When **all six** of its secrets are set, it Developer ID signs, notarizes and staples the app and the `.dmg`. It never runs the app. The launch check happens afterwards, in the `verify` job, which holds no secrets. The secrets are `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY` (App Store Connect key id) and `APPLE_API_KEY_P8` (the key's contents). Create the App Store Connect API key with the **Developer** role, the least that notarization needs, and use it for nothing else. With none set it passes the ad-hoc `.dmg` through, and a partial set fails, naming what is missing. Every release waits for the environment's reviewer (the owner). The sign job records the `.dmg`'s SHA-256; the `verify` job and `draft-release` refuse any other file. One-time setup on GitHub, done before the first `v*` tag is pushed (a job that names a missing environment creates it with no protection rules):

- **Settings → Environments → New environment `release`**:
  - **Deployment branches and tags:** "Selected branches and tags", with a single tag rule `v*`.
  - **Required reviewers:** the owner.
  - **Allow administrators to bypass configured protection rules:** unticked (it is ticked by default), so the approval also applies to the owner.
  - **Environment secrets:** the six above. Put them here, never as repository secrets.
- **Settings → Rules → Rulesets → New tag ruleset**:
  - Target: tags matching `v*`.
  - Enforcement: Active.
  - Rules: restrict creations, updates and deletions.
  - Bypass list: the narrowest entry the picker offers that covers the owner (on a personal repository this is usually the "Repository admin" role).
- **Check:** there are no repository-level `APPLE_*` secrets (Settings → Secrets and variables → Actions → Repository secrets). A job in the environment would read them too, and so would every other workflow.
- **Before adding the Developer ID secrets (owner check #3):** confirm on a `macos-latest` run that Spotlight does not index `$RUNNER_TEMP` or the image `hdiutil` mounts while it builds the `.dmg` (`mdutil -s`). A Spotlight or QuickLook plug-in inside the app could otherwise be loaded next to the unlocked keychain (ledger F50).
- **Approvals stay human.** A deployment can also be approved through the API with the owner's token. Agent sessions use that token to push, so an agent session never approves a `release` deployment. The owner approves it on the run's page after checking the tag and the commit.

**Checks in CI.** The app inside the `.dmg` must be `arm64` + `x86_64`, at the tagged version, with identifier `cl.mrkrabs.app` and the expected signature. Launched with `HOME` in a temp dir, it must create `mrkrabs.sqlite` at the current schema (the number of `MIGRATIONS` entries) and log `mr krabs started`. Otherwise the run fails with `launch check: NOT VERIFIED — <reason>`. On a Mac, `bash tools/release/tests/run.sh` runs all of the scripts' own tests. On a PR, `package.yml` runs the portable ones (`tools/release/tests/`) on Linux, and the bundle's Mac runs the Mac-only ones (`tools/release/tests/macos/`) before it builds.

**Undo.** Delete a bad draft, and delete the run's artifacts too (the run page → Artifacts): a public repository's artifacts can be downloaded by any signed-in user. The signed `.dmg` artifact expires after one day; the ad-hoc ones after 14. For a published release, unpublish or delete it and remove the tag: `git push origin :refs/tags/vX.Y.Z`.
