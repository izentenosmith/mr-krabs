# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for the release/packaging workflows' structure (REQ-900, REQ-901, REQ-902,
# DEC-916). Read-the-workflow checks: YAML is parsed with Ruby's stdlib (present on macOS and
# the GitHub runners) and queried with jq. What only a run proves is proved by the PR's run.

WF="$REPO_ROOT/.github/workflows"

# yjson <file>: the workflow as JSON. YAML 1.1 reads the key `on` as true, so it is renamed.
yjson() {
  ruby -ryaml -rjson -e 'd = YAML.safe_load(File.read(ARGV[0]), aliases: false); d["on"] = d.delete(true) if d.key?(true); puts JSON.generate(d)' "$1" ||
    fail "cannot parse $1"
}

# q <file> <jq filter>: the filter's raw output.
q() { yjson "$1" | jq -r "$2"; }

# All step `run:` scripts of a job, concatenated.
job_runs() { q "$1" "[.jobs[\"$2\"].steps[]? | .run // empty] | join(\"\n\")"; }

# The key of the job in <file> whose run scripts match <regex> ("" if none).
job_running() { q "$1" "[.jobs | to_entries[] | select([.value.steps[]?.run // \"\"] | join(\" \") | test(\"$2\")) | .key] | first // \"\""; }

# The job in release.yml that runs in the protected `release` environment.
sign_job() { q "$WF/release.yml" '[.jobs | to_entries[] | select((.value.environment | if type == "object" then .name else . end) == "release") | .key] | first // ""'; }

# run_step <file> <job> <jq step selector>: runs that step's script with bash -e in $T, the
# caller's environment passed through; output in $OUT, exit code in $CODE.
run_step() {
  q "$1" "[.jobs[\"$2\"].steps[] | select($3) | .run] | first // \"\"" >"$T/step.sh"
  [ -s "$T/step.sh" ] || fail "no step in $2 matching $3"
  OUT="$(cd "$T" && bash -e "$T/step.sh" 2>&1)"
  CODE=$?
}

needs_of() { q "$1" ".jobs[\"$2\"].needs | if type == \"array\" then .[] else . end"; }

# Criterion: a v* tag push runs version → bundle (expected version passed in) → sign →
# draft Release (pre-release for -rc, handled by draft-release.sh), in that order.
test_release_workflow_is_tag_to_draft_release() {
  f="$WF/release.yml"
  [ -f "$f" ] || fail "release.yml missing"
  assert_eq "$(q "$f" '.on.push.tags | join(",")')" "v*" "triggered by v* tags"
  assert_eq "$(q "$f" '.on.push.branches // "none"')" "none" "not by branch pushes"

  version_job="$(job_running "$f" 'check-version.sh --on-branch')"
  [ -n "$version_job" ] || fail "no job runs check-version.sh --on-branch"
  bundle_job="$(q "$f" '[.jobs | to_entries[] | select(.value.uses == "./.github/workflows/macos-bundle.yml") | .key] | first // ""')"
  [ -n "$bundle_job" ] || fail "no job calls macos-bundle.yml"
  needs_of "$f" "$bundle_job" | grep -qx "$version_job" || fail "bundle needs the version check"
  assert_eq "$(q "$f" ".jobs[\"$bundle_job\"].with.version")" "\${{ needs.$version_job.outputs.version }}" "bundle inspects against the tag's version (F13)"

  sign_job="$(q "$f" '[.jobs | to_entries[] | select((.value.environment | if type == "object" then .name else . end) == "release") | .key] | first // ""')"
  [ -n "$sign_job" ] || fail "no job runs in the release environment"
  needs_of "$f" "$sign_job" | grep -qx "$bundle_job" || fail "sign needs the bundle"

  release_job="$(job_running "$f" 'draft-release.sh')"
  [ -n "$release_job" ] || fail "no job runs draft-release.sh"
  needs_of "$f" "$release_job" | grep -qx "$sign_job" || fail "the draft needs the sign job"
  OUT="$(job_runs "$f" "$release_job")"
  assert_out_has 'draft-release.sh "$TAG" "$VERSION" "$GITHUB_SHA" dist "$MODE" "$SHA256"'
}

# Criterion (F2): a dispatch builds ad-hoc only — the sign and draft jobs run for a tag push
# and nothing else, whatever ref the dispatch names.
test_dispatch_is_an_unsigned_dry_run() {
  f="$WF/release.yml"
  [ -f "$f" ] || fail "release.yml missing"
  assert_eq "$(q "$f" '.on | has("workflow_dispatch")')" "true" "dispatch exists"
  jobs="$(q "$f" '.jobs | keys | map(select(. != "version" and . != "bundle")) | .[]')"
  [ "$(printf '%s\n' "$jobs" | grep -c .)" -ge 3 ] || fail "expected sign, verify and draft jobs after the bundle, got [$jobs]"
  for job in $jobs; do
    assert_eq "$(q "$f" ".jobs[\"$job\"].if // \"\"")" "github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')" "$job runs for a pushed v* tag only (F24)"
  done
  for job in version bundle; do
    assert_eq "$(q "$f" ".jobs[\"$job\"].if // \"none\"")" "none" "$job runs for dispatches too"
  done
}

# Criterion: with no secrets the build is ad-hoc — tauri.conf.json's identity is "-", and
# no updater is configured (DEC-902 Q6).
test_adhoc_identity_and_no_updater_in_tauri_conf() {
  c="$REPO_ROOT/apps/desktop/src-tauri/tauri.conf.json"
  assert_eq "$(jq -r '.bundle.macOS.signingIdentity // "unset"' "$c")" "-"
  assert_eq "$(jq -r '.bundle.createUpdaterArtifacts // false' "$c")" "false"
  assert_eq "$(jq -r '.plugins.updater // "none"' "$c")" "none"
}

# Abuse case (F1, F3, DEC-916): the signing secrets appear in exactly one job — the release
# environment's sign job — which runs no pnpm, cargo or Tauri build; the build workflow
# declares and reads no secret at all.
test_secrets_only_in_the_release_environment_job() {
  for f in "$WF/release.yml" "$WF/macos-bundle.yml" "$WF/package.yml"; do
    [ -f "$f" ] || fail "$(basename "$f") missing"
  done
  assert_eq "$(q "$WF/macos-bundle.yml" '.on.workflow_call.secrets // "none"')" "none" "macos-bundle declares no secrets"
  grep -q 'secrets\.' "$WF/macos-bundle.yml" "$WF/package.yml" && fail "a build workflow references secrets"
  holders="$(q "$WF/release.yml" '[.jobs | to_entries[] | select(.value | tostring | test("secrets\\.APPLE_")) | .key] | join(",")')"
  [ -n "$holders" ] || fail "no job holds the signing secrets"
  case "$holders" in *,*) fail "more than one job holds signing secrets: $holders" ;; esac
  assert_eq "$(q "$WF/release.yml" ".jobs[\"$holders\"].environment | if type == \"object\" then .name else . end")" "release" "the holder runs in the release environment"
  assert_eq "$(q "$WF/release.yml" ".jobs[\"$holders\"].secrets // \"none\"")" "none" "the holder is not a reusable-workflow call"
  OUT="$(job_runs "$WF/release.yml" "$holders")"
  for tool in pnpm npm npx cargo 'tauri build' yarn; do assert_out_lacks "$tool "; done
}

# Criterion: in the sign job, every step that uses a signing secret is gated on
# signing-mode.sh's developer-id output, and the app and the dmg are both notarized (with a
# timeout) and stapled, the dmg rebuilt around the signed app, then inspected and launched.
test_signing_steps_are_gated_on_the_signing_mode() {
  f="$WF/release.yml"
  sign="$(q "$f" '[.jobs | to_entries[] | select((.value.environment | if type == "object" then .name else . end) == "release") | .key] | first // ""')"
  [ -n "$sign" ] || fail "no sign job"
  mode_id="$(q "$f" "[.jobs[\"$sign\"].steps[] | select((.run // \"\") | test(\"signing-mode.sh\")) | .id] | first // \"\"")"
  [ -n "$mode_id" ] || fail "a step with an id runs signing-mode.sh"
  q "$f" ".jobs[\"$sign\"].steps[] | select(.id == \"$mode_id\") | .run" | grep -q 'signing-mode.sh "$GITHUB_REF"' ||
    fail "signing-mode.sh is given the ref (F5)"
  ungated="$(q "$f" "[.jobs[\"$sign\"].steps[] | select(((.env // {}) | tostring | test(\"secrets\\\\.APPLE_\")) and ((.run // \"\") | test(\"signing-mode.sh\") | not)) | select((.if // \"\") != \"steps.$mode_id.outputs.mode == 'developer-id'\") | .name] | join(\", \")")"
  assert_eq "$ungated" "" "steps using signing secrets without the developer-id gate"
  OUT="$(job_runs "$f" "$sign")"
  assert_out_has "notarytool submit"
  assert_eq "$(printf '%s\n' "$OUT" | grep -c -- '--timeout')" "$(printf '%s\n' "$OUT" | grep -c 'notarytool submit')" "every notarytool submit is bounded (F25)"
  [ "$(printf '%s\n' "$OUT" | grep -c 'stapler staple')" -ge 2 ] || fail "both the app and the dmg are stapled"
  assert_out_has "make-dmg.sh"
}

# Abuse case: PR runs never receive signing secrets and always build ad-hoc.
test_pr_runs_get_no_secrets() {
  f="$WF/package.yml"
  [ -f "$f" ] || fail "package.yml missing"
  for p in 'apps/desktop/src-tauri/**' '.github/workflows/release.yml' '.github/workflows/macos-bundle.yml' '.github/workflows/package.yml' 'tools/release/**' Cargo.toml Cargo.lock; do
    q "$f" '.on.pull_request.paths[]' | grep -qxF "$p" || fail "package.yml paths lack $p"
  done
  assert_eq "$(q "$f" '.on.pull_request_target // "none"')" "none" "never pull_request_target"
  bundle_job="$(q "$f" '[.jobs | to_entries[] | select(.value.uses == "./.github/workflows/macos-bundle.yml") | .key] | first // ""')"
  [ -n "$bundle_job" ] || fail "package.yml calls macos-bundle.yml"
  assert_eq "$(q "$f" ".jobs[\"$bundle_job\"].secrets // \"none\"")" "none" "no secrets passed on PRs"
  q "$f" '[.jobs[].steps[]? | .run // empty] | join("\n")' | grep -q "tools/release/tests/run.sh" ||
    fail "package.yml runs the release tooling tests"
}

# Abuse case: least privilege, known actions only, and SHA pins in the job that holds the
# signing material (F4).
test_least_privilege_and_known_actions() {
  for f in "$WF/release.yml" "$WF/macos-bundle.yml" "$WF/package.yml"; do
    [ -f "$f" ] || fail "$(basename "$f") missing"
    assert_eq "$(q "$f" '.permissions | tostring')" '{"contents":"read"}' "$(basename "$f") top-level permissions"
    writers="$(q "$f" '[.jobs | to_entries[] | select((.value.permissions // {}) | tostring | test("write")) | .key] | join(",")')"
    case "$(basename "$f")" in
      release.yml)
        [ "$writers" = "$(job_running "$f" 'draft-release.sh')" ] || fail "release.yml: only the draft job may write (got [$writers])"
        assert_eq "$(q "$f" ".jobs[\"$writers\"].permissions | tostring")" '{"contents":"write"}' "the draft job writes contents only"
        ;;
      *) assert_eq "$writers" "" "$(basename "$f"): no job writes" ;;
    esac
    unknown="$(q "$f" '[.. | objects | .uses? // empty] | .[]' | grep -Evx 'actions/(checkout|upload-artifact|download-artifact)@(v4|[0-9a-f]{40})|actions/setup-node@v4|pnpm/action-setup@v4|dtolnay/rust-toolchain@stable|Swatinem/rust-cache@v2|\./\.github/workflows/macos-bundle\.yml')"
    assert_eq "$unknown" "" "$(basename "$f"): actions outside the allowed set and refs (F27)"
  done
  sign="$(q "$WF/release.yml" '[.jobs | to_entries[] | select((.value.environment | if type == "object" then .name else . end) == "release") | .key] | first // ""')"
  [ -n "$sign" ] || fail "no sign job"
  bad="$(q "$WF/release.yml" "[.jobs[\"$sign\"].steps[] | .uses // empty | select(test(\"^actions/(checkout|upload-artifact|download-artifact)@[0-9a-f]{40}\$\") | not)] | join(\", \")")"
  assert_eq "$bad" "" "sign job actions must be SHA-pinned actions/*"
  assert_eq "$(q "$WF/ci.yml" '.jobs | keys | sort | join(",")')" "branch-policy,desktop,desktop-linux,docker,frontend,guardrails,macos-tests,rust"
}

# Never-logged: key and certificate files are 0600 under RUNNER_TEMP, the keychain and both
# files are removed in an always() step, nothing traces commands, and no run script
# interpolates a secret.
test_secret_material_is_never_logged() {
  f="$WF/release.yml"
  sign="$(q "$f" '[.jobs | to_entries[] | select((.value.environment | if type == "object" then .name else . end) == "release") | .key] | first // ""')"
  [ -n "$sign" ] || fail "no sign job"
  OUT="$(job_runs "$f" "$sign")"
  assert_out_has 'RUNNER_TEMP'
  assert_out_has 'umask 077'
  assert_out_lacks 'set -x'
  assert_out_lacks 'set -o xtrace'
  assert_out_lacks 'echo "$APPLE_'
  assert_out_lacks 'echo $APPLE_'
  cleanup="$(q "$f" "[.jobs[\"$sign\"].steps[] | select((.if // \"\") | test(\"always\\\\(\\\\)\")) | .run // \"\"] | join(\"\n\")")"
  for file in cert.p12 AuthKey.p8; do
    writer="$(q "$f" "[.jobs[\"$sign\"].steps[] | select((.run // \"\") | contains(\">\\\"\$RUNNER_TEMP/$file\\\"\")) | .run] | first // \"\"")"
    [ -n "$writer" ] || fail "no step writes \$RUNNER_TEMP/$file"
    um="$(printf '%s\n' "$writer" | grep -n 'umask 077' | head -1 | cut -d: -f1)"
    wr="$(printf '%s\n' "$writer" | grep -nF ">\"\$RUNNER_TEMP/$file\"" | head -1 | cut -d: -f1)"
    [ -n "$um" ] && [ "$um" -lt "$wr" ] || fail "the step writing $file does not set umask 077 before the write (F29, F42)"
    case "$cleanup" in *"rm -f"*"\"\$RUNNER_TEMP/$file\""*) ;; *) fail "the always() step does not remove \$RUNNER_TEMP/$file (F29)" ;; esac
  done
  case "$cleanup" in *'security delete-keychain "$RUNNER_TEMP/signing.keychain-db"'*) ;; *) fail "no always() step deletes the signing keychain" ;; esac
  for w in "$WF/release.yml" "$WF/macos-bundle.yml" "$WF/package.yml"; do
    case "$(q "$w" '[.jobs[].steps[]? | .run // empty] | join("\n")')" in
      *'${{ secrets.'*) fail "$(basename "$w"): a run script interpolates a secret" ;;
    esac
  done
}

# Criterion (F6): release (tag) builds restore and save no rust-cache.
test_release_builds_use_no_cache() {
  f="$WF/macos-bundle.yml"
  conds="$(q "$f" '[.jobs[].steps[] | select((.uses // "") | startswith("Swatinem/rust-cache")) | .if // "always"] | join("|")')"
  [ -n "$conds" ] || fail "no rust-cache step (expected one, skipped on tags)"
  case "$conds" in *"github.ref_type != 'tag'"*) ;; *) fail "rust-cache runs on tags: $conds" ;; esac
}

# Criterion (F13): the bundle is inspected against the version it is given, not one it
# reads from the tree it built.
test_inspection_uses_the_given_version() {
  f="$WF/macos-bundle.yml"
  assert_eq "$(q "$f" '.on.workflow_call.inputs.version != null')" "true" "a version input"
  q "$f" '[.jobs[].steps[] | select((.run // "") | test("inspect-bundle.sh")) | .env.VERSION // ""] | .[]' | grep -q 'inputs.version' ||
    fail "Inspect takes VERSION from inputs.version"
}

# Abuse case (F32): nothing built by the bundle job runs while signing material exists — the
# sign job never launches the app; a separate job with no environment and no secrets
# inspects and launch-checks the sign job's artifact, and the draft waits for it.
test_no_build_code_runs_next_to_signing_material() {
  f="$WF/release.yml"
  sign="$(sign_job)"
  [ -n "$sign" ] || fail "no sign job"
  OUT="$(job_runs "$f" "$sign")"
  assert_out_lacks "launch-check.sh"
  assert_out_lacks "Contents/MacOS"
  # Every line that names the app starts with a command that only reads, signs or packs it.
  odd="$(printf '%s\n' "$OUT" | grep -E '\$\{?(app|APP)\b' | sed 's/^[[:space:]]*//' |
    grep -Ev '^(app="\$\(find |\[ -n "\$app" \]|codesign |ditto |xcrun (notarytool|stapler) |echo "APP=\$app"|tools/release/make-dmg\.sh "\$APP")' || true)"
  assert_eq "$odd" "" "the sign job does something else with the app (F39)"
  verify="$(job_running "$f" 'launch-check.sh')"
  [ -n "$verify" ] || fail "no release.yml job launch-checks the release artifact"
  [ "$verify" != "$sign" ] || fail "the sign job launch-checks"
  assert_eq "$(q "$f" ".jobs[\"$verify\"].environment // \"none\"")" "none" "the verify job has no environment"
  q "$f" ".jobs[\"$verify\"] | tostring" | grep -q 'secrets\.' && fail "the verify job references secrets"
  needs_of "$f" "$verify" | grep -qx "$sign" || fail "verify needs the sign job"
  OUT="$(job_runs "$f" "$verify")"
  assert_out_has 'inspect-bundle.sh'
  assert_out_has '"$MODE"'
  assert_eq "$(q "$f" "[.jobs[\"$verify\"].steps[] | select((.run // \"\") | test(\"inspect-bundle.sh\")) | .env.MODE] | first // \"\"")" "\${{ needs.$sign.outputs.mode }}" "verify inspects in the sign job's mode"
  draft="$(job_running "$f" 'draft-release.sh')"
  needs_of "$f" "$draft" | grep -qx "$verify" || fail "the draft needs the verify job"
}

# Criterion (F33): the drafted .dmg is the artifact the verify job inspected, uploaded by the
# sign job before any launch, and nothing runs in the verify job after the launch check.
test_the_drafted_dmg_is_the_verified_one() {
  f="$WF/release.yml"
  sign="$(sign_job)"
  verify="$(job_running "$f" 'launch-check.sh')"
  draft="$(job_running "$f" 'draft-release.sh')"
  [ -n "$sign" ] && [ -n "$verify" ] && [ -n "$draft" ] || fail "sign, verify and draft jobs"
  want="\${{ needs.$sign.outputs.artifact }}"
  for job in "$verify" "$draft"; do
    assert_eq "$(q "$f" "[.jobs[\"$job\"].steps[] | select((.uses // \"\") | startswith(\"actions/download-artifact\")) | .with.name] | join(\",\")")" "$want" "$job downloads the sign job's artifact"
  done
  assert_eq "$(q "$f" "[.jobs[\"$verify\"].steps[-1].run // \"\"] | first | test(\"launch-check.sh\")")" "true" "the launch check is the verify job's last step"
  assert_eq "$(q "$f" ".jobs[\"$sign\"].outputs.artifact")" "\${{ steps.out.outputs.artifact }}" "sign exports the chosen artifact"
  assert_eq "$(q "$f" ".jobs[\"$sign\"].outputs.mode")" "\${{ steps.mode.outputs.mode }}" "sign exports the signing mode"
  assert_eq "$(q "$f" "[.jobs[\"$sign\"].steps[] | select((.uses // \"\") | startswith(\"actions/upload-artifact\")) | .with[\"retention-days\"]] | first")" "1" "the signed artifact lives one day (F47)"
}

# Criterion (F23, F35): the sign job's artifact choice — the signed .dmg in developer-id
# mode, the bundle's ad-hoc .dmg otherwise — run as written, and the mode goes to the summary.
test_sign_job_picks_the_artifact_of_its_mode() {
  mktmp
  f="$WF/release.yml"
  sign="$(sign_job)"
  mkdir -p "$T/out-dmg" "$T/adhoc"
  printf 'signed' >"$T/out-dmg/Mr Krabs_1.2.3_universal.dmg"
  printf 'adhoc' >"$T/adhoc/Mr Krabs_1.2.3_universal.dmg"
  signed_sha="$(shasum -a 256 "$T/out-dmg/Mr Krabs_1.2.3_universal.dmg" | cut -d' ' -f1)"
  adhoc_sha="$(shasum -a 256 "$T/adhoc/Mr Krabs_1.2.3_universal.dmg" | cut -d' ' -f1)"
  : >"$T/out" ; : >"$T/sum"
  MODE=developer-id VERSION=1.2.3 ADHOC=mr-krabs-1.2.3-universal-dmg DMG="$T/out-dmg/Mr Krabs_1.2.3_universal.dmg" RUNNER_TEMP="$T" \
    GITHUB_OUTPUT="$T/out" GITHUB_STEP_SUMMARY="$T/sum" run_step "$f" "$sign" '.id == "out"'
  assert_code 0
  assert_eq "$(cat "$T/out")" "$(printf 'artifact=mr-krabs-1.2.3-universal-dmg-signed\nsha256=%s' "$signed_sha")" "developer-id → the signed dmg and its digest, nothing else (F46, F52)"
  grep -q "Developer ID" "$T/sum" || fail "summary lacks the developer-id mode"
  assert_eq "$(q "$f" "[.jobs[\"$sign\"].steps[] | select((.uses // \"\") | startswith(\"actions/upload-artifact\")) | .with.name] | first // \"\"")" "mr-krabs-\${{ env.VERSION }}-universal-dmg-signed" "the signed upload has that name"
  : >"$T/out" ; : >"$T/sum"
  MODE=adhoc VERSION=1.2.3 ADHOC=mr-krabs-1.2.3-universal-dmg RUNNER_TEMP="$T" \
    GITHUB_OUTPUT="$T/out" GITHUB_STEP_SUMMARY="$T/sum" run_step "$f" "$sign" '.id == "out"'
  assert_code 0
  assert_eq "$(cat "$T/out")" "$(printf 'artifact=mr-krabs-1.2.3-universal-dmg\nsha256=%s' "$adhoc_sha")" "adhoc → the bundle's dmg and its digest, nothing else (F46, F52)"
  grep -q "ad-hoc" "$T/sum" || fail "summary lacks the ad-hoc mode"
  assert_eq "$(q "$f" ".jobs[\"$sign\"].steps[] | select(.id == \"out\") | .env.ADHOC")" "\${{ needs.bundle.outputs.artifact }}" "ADHOC is the bundle's artifact"
  assert_eq "$(q "$f" ".jobs[\"$sign\"].outputs.sha256")" "\${{ steps.out.outputs.sha256 }}" "sign exports the digest"
  assert_eq "$(q "$f" "[.jobs[\"$sign\"].steps[] | select((.uses // \"\") | startswith(\"actions/download-artifact\")) | select(.with.name == \"\${{ needs.bundle.outputs.artifact }}\") | .with.path] | first // \"\"")" "\${{ runner.temp }}/adhoc" "adhoc mode fetches the bundle's dmg to digest it"
}

# Abuse case (F46): verify and draft-release refuse a .dmg whose digest is not the one the
# sign job recorded.
test_later_jobs_check_the_signed_digest() {
  mktmp
  f="$WF/release.yml"
  sign="$(sign_job)"
  verify="$(job_running "$f" 'launch-check.sh')"
  draft="$(job_running "$f" 'draft-release.sh')"
  want='${{ needs.'"$sign"'.outputs.sha256 }}'
  assert_eq "$(q "$f" "[.jobs[\"$verify\"].steps[] | select((.run // \"\") | test(\"inspect-bundle.sh\")) | .env.SHA256] | first // \"\"")" "$want" "verify gets the digest"
  assert_eq "$(q "$f" "[.jobs[\"$draft\"].steps[] | select((.run // \"\") | test(\"draft-release.sh\")) | .env.SHA256] | first // \"\"")" "$want" "draft gets the digest"
  OUT="$(job_runs "$f" "$draft")"
  assert_out_has 'draft-release.sh "$TAG" "$VERSION" "$GITHUB_SHA" dist "$MODE" "$SHA256"'
  mkdir -p "$T/dist"
  printf 'dmg' >"$T/dist/Mr Krabs_1.2.3_universal.dmg"
  good="$(shasum -a 256 "$T/dist/Mr Krabs_1.2.3_universal.dmg" | cut -d' ' -f1)"
  sel='(.run // "") | test("inspect-bundle.sh")'
  SHA256=0000000000000000000000000000000000000000000000000000000000000000 RUNNER_TEMP="$T" MODE=adhoc VERSION=1.2.3 \
    run_step "$f" "$verify" "$sel"
  assert_nonzero "verify: wrong digest"
  assert_out_has "digest mismatch"
  SHA256="$good" RUNNER_TEMP="$T" MODE=adhoc VERSION=1.2.3 run_step "$f" "$verify" "$sel"
  assert_out_lacks "digest mismatch"
}

# Edge case (F26): a non-PR bundle with no expected version fails instead of reading
# tauri.conf.json; the version job's output is the checked version.
test_a_release_bundle_needs_its_expected_version() {
  mktmp
  b="$WF/macos-bundle.yml"
  sel='(.run // "") | test("inspect-bundle.sh")'
  VERSION="" GITHUB_EVENT_NAME=push run_step "$b" bundle "$sel"
  assert_nonzero "push with no version"
  assert_out_has "no expected version"
  mkdir -p "$T/apps/desktop/src-tauri" "$T/tools/release"
  printf '{"version": "9.8.7"}\n' >"$T/apps/desktop/src-tauri/tauri.conf.json"
  printf '#!/bin/bash\necho "inspect called: $2 $3"\n' >"$T/tools/release/inspect-bundle.sh"
  chmod +x "$T/tools/release/inspect-bundle.sh"
  VERSION="" GITHUB_EVENT_NAME=pull_request RUNNER_TEMP="$T" GITHUB_STEP_SUMMARY="$T/sum" DMG=x.dmg run_step "$b" bundle "$sel"
  assert_code 0 "a PR bundle falls back to its tree's version (F38)"
  assert_out_has "inspect called: 9.8.7 adhoc"
  VERSION=1.2.3 GITHUB_EVENT_NAME=push RUNNER_TEMP="$T" GITHUB_STEP_SUMMARY="$T/sum" DMG=x.dmg run_step "$b" bundle "$sel"
  assert_out_has "inspect called: 1.2.3 adhoc"
  f="$WF/release.yml"
  assert_eq "$(q "$f" '.jobs.version.outputs.version')" '${{ steps.check.outputs.version }}' "version job output wiring"
  q "$f" '.jobs.version.steps[] | select(.id == "check") | .run' | grep -qF 'echo "version=$version" >>"$GITHUB_OUTPUT"' ||
    fail "the check step writes version= to GITHUB_OUTPUT"
}

# Criterion (F9, F36, F37): the release docs name every secret release.yml reads, put them in
# the `release` environment, and tell the owner to turn administrator bypass off, to keep
# approvals human, and to give the App Store Connect key the Developer role only.
test_release_docs_name_the_owner_setup() {
  d="$REPO_ROOT/docs/08-development.md"
  OUT="$(cat "$d")"
  names="$(grep -oE 'secrets\.[A-Z0-9_]+' "$WF/release.yml" | sort -u | sed 's/secrets\.//')"
  [ "$(printf '%s\n' "$names" | grep -c .)" = 6 ] || fail "expected the six signing secrets, got [$names]"
  while read -r s; do
    assert_out_has "\`$s\`"
  done <<<"$names"
  assert_out_has "New environment \`release\`"
  assert_out_has "never as repository secrets"
  assert_out_has "Allow administrators to bypass configured protection rules:** unticked"
  assert_out_has "an agent session never approves a \`release\` deployment"
  assert_out_has "with the **Developer** role"
  assert_out_has "tags matching \`v*\`"
  assert_out_has "before the first \`v*\` tag"
  assert_out_has "no repository-level \`APPLE_*\` secrets"
  assert_out_has "delete the run's artifacts"
  assert_out_has "owner check #3"
}

# The steps that run the release tooling tests, by job.
portable_job() { job_running "$WF/package.yml" 'tests/run\\.sh'; }
RUNS_TESTS='(.run // "") | test("tests/run\\.sh")'

# Criterion (DEC-929): on a PR the portable tests run on Linux and gate the bundle; the
# Mac-only ones run on the bundle's own Apple-silicon runner, before it builds.
test_portable_tests_gate_the_bundle_and_mac_tests_run_on_its_mac() {
  p="$WF/package.yml" b="$WF/macos-bundle.yml"
  job="$(portable_job)"
  [ -n "$job" ] || fail "no package.yml job runs the tooling tests"
  assert_eq "$(q "$p" ".jobs[\"$job\"][\"runs-on\"]")" "ubuntu-latest" "the portable tests run on Linux"
  assert_eq "$(q "$p" '[.jobs[] | select(.["runs-on"] // "" | test("macos"))] | length')" "0" "package.yml starts no Mac of its own"
  needs_of "$p" bundle | grep -qx "$job" || fail "the bundle needs the portable tests"
  assert_eq "$(q "$p" "[.jobs[\"$job\"], .jobs.bundle, (.jobs[\"$job\"].steps[] | select($RUNS_TESTS)) | .if, .[\"continue-on-error\"] | values] | length")" "0" "nothing skips the portable tests or lets the bundle run after they fail"
  assert_eq "$(q "$b" "[.jobs.bundle, (.jobs.bundle.steps[] | select($RUNS_TESTS)) | .[\"continue-on-error\"] | values] | length")" "0" "a failing Mac-only test stops the build"
  assert_eq "$(q "$b" '.jobs.bundle["runs-on"]')" "macos-latest" "the bundle's runner"
  order="$(q "$b" "[.jobs.bundle.steps | to_entries[] | select(.value | $RUNS_TESTS) | .key] | first // -1")"
  build="$(q "$b" '[.jobs.bundle.steps | to_entries[] | select((.value.run // "") | test("tauri build")) | .key] | first // -1')"
  [ "$order" -ge 0 ] || fail "the bundle job does not run the Mac-only tests"
  [ "$order" -lt "$build" ] || fail "the Mac-only tests run after the build (step $order, build $build)"
}

# Criterion (DEC-929): each test file is run by exactly one of the two jobs. Both steps run as
# written, against a tree with this repo's test files and a runner that prints its arguments.
test_every_test_file_runs_in_exactly_one_job() {
  mktmp
  (cd "$REPO_ROOT" && find tools/release/tests -name '*.test.sh') | sort >"$T/all"
  while read -r file; do mkdir -p "$T/$(dirname "$file")" && : >"$T/$file"; done <"$T/all"
  for f in "$WF/package.yml:$(portable_job)" "$WF/macos-bundle.yml:bundle"; do
    assert_eq "$(q "${f%:*}" "[.jobs[].steps[]? | select($RUNS_TESTS)] | length")" "1" "$(basename "${f%:*}"): one step runs the tooling tests"
    printf '#!/bin/bash\nexit 1\n' >"$T/tools/release/tests/run.sh"
    run_step "${f%:*}" "${f##*:}" "$RUNS_TESTS"
    assert_nonzero "${f##*:}: a failing test fails the step"
  done
  printf '#!/bin/bash\nprintf "%%s\\n" "$@"\n' >"$T/tools/release/tests/run.sh"
  run_step "$WF/package.yml" "$(portable_job)" "$RUNS_TESTS"
  assert_code 0
  printf '%s\n' "$OUT" >"$T/linux"
  run_step "$WF/macos-bundle.yml" bundle "$RUNS_TESTS"
  assert_code 0
  printf '%s\n' "$OUT" >"$T/mac"
  assert_eq "$(sort "$T/linux" "$T/mac")" "$(cat "$T/all")" "the two jobs together run every file once"
  for file in inspect-bundle launch-check make-dmg; do
    grep -q "/$file.test.sh$" "$T/mac" || fail "$file.test.sh needs a Mac"
  done
}

# Criterion: the tooling tests are a PR check; a tag or dispatch build does not run them.
test_tooling_tests_run_for_prs_only() {
  assert_eq "$(q "$WF/macos-bundle.yml" "[.jobs.bundle.steps[] | select($RUNS_TESTS) | .if] | join(\"|\")")" "github.event_name == 'pull_request'" "the Mac-only tests' condition"
  assert_eq "$(job_running "$WF/release.yml" 'tests/run\\.sh')" "" "release.yml runs no tooling tests"
}

# Abuse case: neither place that runs the tooling tests can read a secret.
test_the_test_jobs_see_no_secret() {
  job="$(portable_job)"
  [ -n "$job" ] || fail "no portable job"
  for f in "$WF/package.yml" "$WF/macos-bundle.yml"; do
    assert_eq "$(q "$f" '[.. | strings | select(test("\\$\\{\\{[\\s\\S]*\\bsecrets\\b"; "i"))] | length')" "0" "$(basename "$f") reads a secret"
    assert_eq "$(q "$f" '[.jobs[] | select(has("secrets") or has("environment"))] | length')" "0" "$(basename "$f"): a job takes secrets or an environment"
  done
}

# Criterion (F53): the sign job's output step fails by itself, saying why and writing no
# digest, unless there is exactly one .dmg it can digest.
test_sign_job_fails_without_exactly_one_dmg_to_digest() {
  mktmp
  f="$WF/release.yml"
  sign="$(sign_job)"
  mkdir -p "$T/adhoc" "$T/bin"
  out_step() {
    : >"$T/out"
    : >"$T/sum"
    VERSION=1.2.3 ADHOC=a RUNNER_TEMP="$T" GITHUB_OUTPUT="$T/out" GITHUB_STEP_SUMMARY="$T/sum" run_step "$f" "$sign" '.id == "out"'
  }
  refused() {
    assert_nonzero "$1"
    assert_out_has "::error::"
    assert_out_has "$2"
    assert_eq "$(cat "$T/out" "$T/sum")" "" "$1: writes no output and no signing mode"
  }
  MODE=developer-id DMG="" out_step
  refused "developer-id, empty DMG" "no .dmg to digest"
  MODE=developer-id DMG="$T/gone.dmg" out_step
  refused "developer-id, missing file" "no .dmg to digest"
  MODE=adhoc out_step
  refused "adhoc, no .dmg" "expected one ad-hoc .dmg, found 0"
  printf 'one' >"$T/adhoc/one.dmg"
  MODE=adhoc out_step
  assert_code 0 "contrast: one .dmg"
  printf 'two' >"$T/adhoc/two.dmg"
  MODE=adhoc out_step
  refused "adhoc, two .dmgs" "expected one ad-hoc .dmg, found 2"
  printf '#!/bin/bash\nexit 1\n' >"$T/bin/shasum"
  chmod +x "$T/bin/shasum"
  PATH="$T/bin:$PATH" MODE=developer-id DMG="$T/adhoc/one.dmg" out_step
  refused "shasum fails" "cannot digest"
}

# sign_dmg_lines <release.yml>: the condition of each of its sign job's downloads, then every line
# of that job, in any field, that could reach a .dmg or hand one to something else: naming one,
# its folder or a wildcard, searching, changing folder, calling a script, or mounting.
sign_dmg_lines() {
  yjson "$1" | jq -r '[.jobs[] | select(.environment == "release")][0]
    | ([.steps[] | select((.uses // "") | startswith("actions/download-artifact")) | "download \(.with.name) if \(.if)"]),
      ([del(.steps[].name) | .. | strings | split("\n")[] | sub("^\\s+"; "") | select(startswith("#") | not)
        | select(test("dmg|adhoc|\\*|\\bfind |\\bcd |\\.sh\\b|\\./|tools/|\\bgh |RUNNER_TEMP}?\"?([ ;)]|$)|runner\\.temp *}}/?$|hdiutil|diskutil|\\bopen |installer|osascript|/Volumes"; "i"))]
        + [.. | objects | .["working-directory"]? // empty | "working-directory \(.)"] | sort)
    | .[]'
}

# Abuse case (F61): the bundle's .dmg reaches the job that holds the secrets in adhoc mode only,
# and nothing there mounts, opens or runs a .dmg: the lines that could are exactly these. Adding
# one here means checking that it does not. Each broken copy must be caught.
test_no_foreign_dmg_is_opened_next_to_the_secrets() {
  mktmp
  f="$WF/release.yml"
  cat >"$T/allowed" <<'LINES'
download ${{ needs.bundle.outputs.app-artifact }} if steps.mode.outputs.mode == 'developer-id'
download ${{ needs.bundle.outputs.artifact }} if steps.mode.outputs.mode == 'adhoc'
LINES
  LC_ALL=C sort >>"$T/allowed" <<'LINES'
mode="$(tools/release/signing-mode.sh "$GITHUB_REF")" || exit 1
app="$(find "$RUNNER_TEMP/app" -maxdepth 1 -name '*.app' -type d | head -1)"
dmg="$RUNNER_TEMP/out/Mr Krabs_${VERSION}_universal.dmg"
tools/release/make-dmg.sh "$APP" "$dmg"
codesign --force --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$dmg"
xcrun notarytool submit "$dmg" --key "$RUNNER_TEMP/AuthKey.p8" \
xcrun stapler staple "$dmg"
echo "DMG=$dmg" >>"$GITHUB_ENV"
mr-krabs-${{ env.VERSION }}-universal-dmg-signed
${{ env.DMG }}
steps.mode.outputs.mode == 'adhoc'
${{ runner.temp }}/adhoc
dmg="$DMG"
artifact="mr-krabs-$VERSION-universal-dmg-signed"
dmgs=("$RUNNER_TEMP"/adhoc/*.dmg)
[ "${#dmgs[@]}" = 1 ] || { echo "::error::expected one ad-hoc .dmg, found ${#dmgs[@]}"; exit 1; }
dmg="${dmgs[0]}"
artifact="$ADHOC"
[ -f "$dmg" ] || { echo "::error::no .dmg to digest: [$dmg]"; exit 1; }
sha="$(shasum -a 256 "$dmg" | cut -d' ' -f1)"
[[ "$sha" =~ ^[0-9a-f]{64}$ ]] || { echo "::error::cannot digest the .dmg file"; exit 1; }
LINES
  sign_dmg_lines "$f" >"$T/lines"
  assert_eq "$(cat "$T/lines")" "$(cat "$T/allowed")" "the sign job's lines that could reach a .dmg"

  sign="$(sign_job)"
  broken() { # <what> <jq update of the steps>
    yjson "$f" | jq ".jobs[\"$sign\"].steps |= ($2)" >"$T/broken.yml"
    [ -s "$T/broken.yml" ] || fail "$1: no broken copy"
    ! sign_dmg_lines "$T/broken.yml" | cmp -s - "$T/allowed" || fail "not caught: $1"
  }
  yjson "$f" | jq . >"$T/same.yml"
  assert_eq "$(sign_dmg_lines "$T/same.yml")" "$(cat "$T/allowed")" "contrast: an unbroken copy matches"
  is_adhoc='.with.path == "${{ runner.temp }}/adhoc"'
  broken "the ad-hoc download without its condition" "map(if $is_adhoc then del(.if) else . end)"
  broken "the two downloads' conditions swapped" 'map(if (.uses // "" | startswith("actions/download-artifact")) then .if = (if .if == "steps.mode.outputs.mode == '"'adhoc'"'" then "steps.mode.outputs.mode == '"'developer-id'"'" else "steps.mode.outputs.mode == '"'adhoc'"'" end) else . end)'
  broken "mounting it" '. + [{run: "hdiutil attach \"$dmg\""}]'
  broken "running it" '. + [{run: "\"$dmg\""}]'
  broken "a command after an allowed one" 'map(if .run then .run |= sub("stapler staple \"\\$dmg\""; "stapler staple \"$dmg\"; \"$dmg\"") else . end)'
  broken "its path in env" '. + [{env: {F: "${{ runner.temp }}/adhoc/x.dmg"}, run: "\"$F\""}]'
  broken "its folder in env" '. + [{env: {F: "${{ runner.temp }}/adhoc"}, run: "true"}]'
  broken "a wildcard" '. + [{run: "for f in \"$RUNNER_TEMP\"/*/*; do \"$f\"; done"}]'
  broken "searching for it" '. + [{run: "f=$(find \"$RUNNER_TEMP\" -type f)"}]'
  broken "working in its folder" '. + [{"working-directory": "${{ runner.temp }}", run: "true"}]'
  broken "a new helper script" '. + [{run: "tools/release/new-helper.sh"}]'
  broken "a helper in another language" '. + [{run: "python3 tools/release/check_image.py"}]'
  broken "a download by command" '. + [{run: "gh run download -D in"}]'
}

# Criterion (F51, DEC-929): docs/08 says how long a failed draft can be re-run, and where the
# tooling tests run.
test_release_docs_say_how_to_rerun_and_where_tests_run() {
  OUT="$(cat "$REPO_ROOT/docs/08-development.md")"
  assert_out_has 'If the `sign` job failed, use **Re-run failed jobs**'
  assert_out_has 'in Developer ID mode that works only within a day of the `sign` job'
  assert_out_has '**Re-run all jobs**'
  assert_out_has 'tools/release/tests/macos/'
  assert_out_has 'bash tools/release/tests/run.sh'
}
