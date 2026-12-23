# ADR-00NN · Releases are ad-hoc signed until Developer ID secrets exist; tagged from `main`; no updater

**Status:** Proposed (2026-12-22, owner decisions DEC-901 Q2, DEC-902 Q6, DEC-904 Q10 and DEC-916
during M9).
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
- **Signing (DEC-916).** The build never sees a secret. `macos-bundle.yml` builds and checks the
  `.dmg` ad-hoc (`signingIdentity: "-"`) for PRs, dispatches and tags alike, and declares no
  secrets. For a pushed `v*` tag only, a separate `sign` job in release.yml runs in the protected
  GitHub environment **`release`**. That environment holds the six secrets: `APPLE_CERTIFICATE`,
  `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY` and
  `APPLE_API_KEY_P8`. The owner restricts it to `v*` tags, makes themself its required reviewer
  with administrator bypass turned off, and creates the App Store Connect key with the Developer
  role only.
  A tag ruleset limits who may create `v*` tags. The job uses only SHA-pinned `actions/*` and
  Apple's tools, never pnpm, cargo or Tauri, and it never executes the built app:
  1. Import the certificate into a temporary keychain.
  2. Sign the built app with the hardened runtime, then notarize and staple it.
  3. Rebuild the `.dmg` around it (`make-dmg.sh`), then sign, notarize and staple the `.dmg`.
  4. Upload the signed `.dmg`.

  A separate `verify` job, with no environment and no secrets, downloads the `.dmg` that will
  ship, inspects it in the signing mode used, and launch-checks it as its last step. Only after
  that does `draft-release` attach that same artifact. Launching the app next to the keychain or
  the notarization key would let compromised build code use them (ledger F32).

  With none of the secrets in the environment, the job passes the ad-hoc `.dmg` through. With some
  set and others missing, it fails and names the missing ones (`signing-mode.sh`), so a release
  never goes out ad-hoc while it is believed to be signed. `signing-mode.sh` also refuses Developer
  ID for any ref other than `refs/tags/v*`. Only `sign` reads the secrets. PR builds and dispatch
  dry runs never receive them.
- **Proof in CI.** Every release and every PR that touches the shell or the release tooling builds
  the same `.dmg` and inspects the app inside it: both architectures, version, identifier
  `cl.mrkrabs.app`, and an ad-hoc or Developer ID signature. It then launches the app with `HOME`
  in a temp dir and waits for `mrkrabs.sqlite` at the current schema and the "mr krabs started"
  log line (`tools/release/launch-check.sh`). A launch that does not get there fails the run as
  **NOT VERIFIED**, and no draft is created.

## Alternatives
- **Let Tauri sign inside the build job** (the first version of this ADR). Simpler, but every npm and
  crate build script would run next to the certificate and the notarization key, and any
  write-access tag push would run its own workflow with them. Rejected (DEC-916).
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
- The `.dmg` itself contains no secret. Secret values are never printed. The certificate and the App
  Store Connect key exist only as `0600` files under the sign job's temp dir, and the temporary
  keychain is deleted in an `always()` step. The inspection never prints the certificate's
  Authority, which names its owner.
- Every release waits for the owner's approval of the `release` environment, which is also when
  the owner sees the version and the commit before anything is signed.
- A Developer ID `.dmg` is a plain window holding the app and an Applications link, without
  Tauri's dmg styling.
