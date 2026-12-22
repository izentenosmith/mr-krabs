# ADR-00NN · Releases are ad-hoc signed until Developer ID secrets exist; tagged from `main`; no updater

**Status:** Proposed (2026-12-22, owner decisions DEC-901 Q2, DEC-902 Q6, DEC-904 Q10 during M9).
The number is assigned when this is merged.

## Context
Until M9 the app had never been bundled: CI only ran `cargo check` on the Tauri shell. The owner
wants a `.dmg` to install on two household Macs. There are no outside users. An Apple Developer ID
(paid) would let Gatekeeper open the app without a warning, and notarization needs it too. Without
one, an ad-hoc signed app opens after "Open Anyway". An auto-updater needs a signing key, network
calls and a feed. Nothing here has proved that a built bundle launches and creates its database.

## Decision
- **Trigger.** A tag `vX.Y.Z` on a commit on `main` builds the release. `vX.Y.Z-rc.N` on a commit on
  `dev` builds a pre-release for owner checks. The tag must equal the version in the workspace
  `Cargo.toml`, `apps/desktop/package.json` and `tauri.conf.json`. Otherwise the run fails before
  building (`tools/release/check-version.sh`).
- **Artifact.** One universal (`arm64` + `x86_64`) `.dmg` goes into a **draft** GitHub Release, which
  the owner publishes. No updater: updates are manual.
- **Signing.** `tauri.conf.json` signs ad-hoc (`signingIdentity: "-"`). Developer ID signing and
  notarization (Tauri signs, notarizes and staples the app; `notarytool` and `stapler` do the same
  for the `.dmg`) switch on when the owner sets six GitHub secrets: `APPLE_CERTIFICATE`,
  `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY` and
  `APPLE_API_KEY_P8`. With some of them set and others missing, the run fails and names the
  missing ones (`tools/release/signing-mode.sh`), so a release never goes out ad-hoc while it is
  believed to be signed. PR builds and dispatch dry runs never receive or use the secrets.
- **Proof in CI.** Every release and every PR that touches the shell or the release tooling builds
  the same `.dmg` and inspects the app inside it: both architectures, version, identifier
  `cl.mrkrabs.app`, and an ad-hoc or Developer ID signature. It then launches the app with `HOME`
  in a temp dir and waits for `mrkrabs.sqlite` at the current schema and the "mr krabs started"
  log line (`tools/release/launch-check.sh`). A launch that does not get there fails the run as
  **NOT VERIFIED**, and no draft is created.

## Alternatives
- **Pay for Developer ID now.** No Gatekeeper warning, but a yearly cost with no outside users.
  Deferred: turning it on later is a secrets change, not a code change.
- **Updater.** Automatic updates, but it needs a signing key, network calls and a hosted feed, and
  it adds Gatekeeper friction for unsigned builds. Rejected.
- **A `.dmg` on every `dev` push.** Wastes macOS minutes on changes that cannot affect the bundle.
  Rejected; PRs that touch the shell or the tooling get one.
- **Owner checks only, no CI launch.** A broken bundle would be found only on a Mac. Rejected.

## Consequences
- Until the secrets exist, users open the app once with right-click → Open or "Open Anyway".
- Cutting a release is in `docs/08-development.md`: bump the three versions, merge to `main`, tag,
  check the draft, then publish.
- A release whose app does not launch on the runner is not published. If GitHub's runner cannot
  open the window at all, the owner decides (DEC-904 Q10); the check is not loosened.
- The `.dmg` itself contains no secret. Secret values are never printed, and the App Store Connect
  key exists only as a `0600` file under the runner's temp dir, removed in an `always()` step.
