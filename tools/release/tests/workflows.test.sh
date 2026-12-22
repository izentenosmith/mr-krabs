# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for the release/packaging workflows' structure (REQ-900, REQ-901, REQ-902).
# Read-the-workflow checks: YAML is parsed with Ruby's stdlib (present on macOS and the
# GitHub runners) and queried with jq. What only a run proves is proved by the PR's run.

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

# Criterion: a matching tag creates a draft Release (pre-release for -rc) holding the .dmg,
# and the bundle runs only after the version check passes.
test_release_workflow_is_tag_to_draft_release() {
  f="$WF/release.yml"
  [ -f "$f" ] || fail "release.yml missing"
  assert_eq "$(q "$f" '.on.push.tags | join(",")')" "v*" "triggered by v* tags"
  assert_eq "$(q "$f" '.on.push.branches // "none"')" "none" "not by branch pushes"

  # Job order: version → bundle (the shared workflow) → release.
  version_job="$(q "$f" '[.jobs | to_entries[] | select([.value.steps[]?.run // ""] | join(" ") | test("check-version.sh --on-branch")) | .key] | first // ""')"
  [ -n "$version_job" ] || fail "no job runs check-version.sh --on-branch"
  bundle_job="$(q "$f" '[.jobs | to_entries[] | select(.value.uses == "./.github/workflows/macos-bundle.yml") | .key] | first // ""')"
  [ -n "$bundle_job" ] || fail "no job calls macos-bundle.yml"
  assert_eq "$(q "$f" ".jobs[\"$bundle_job\"].needs | if type == \"array\" then join(\",\") else . end")" "$version_job" "bundle needs the version check"
  release_job="$(q "$f" '[.jobs | to_entries[] | select([.value.steps[]?.run // ""] | join(" ") | test("gh release create")) | .key] | first // ""')"
  [ -n "$release_job" ] || fail "no job creates the release"
  q "$f" ".jobs[\"$release_job\"].needs | if type == \"array\" then .[] else . end" | grep -qx "$bundle_job" ||
    fail "release must need the bundle job"

  OUT="$(job_runs "$f" "$release_job")"
  assert_out_has "--draft"
  assert_out_has "--prerelease"
  assert_out_has ".dmg"
  assert_out_lacks "--latest"
  # The release is created only on a tag push, never on a dispatch dry run.
  OUT="$(q "$f" ".jobs[\"$release_job\"].if // \"\"")"
  assert_out_has "refs/tags/"
}

# Criterion: with no secrets the build is ad-hoc — tauri.conf.json's identity is "-", and
# no updater is configured (DEC-902 Q6).
test_adhoc_identity_and_no_updater_in_tauri_conf() {
  c="$REPO_ROOT/apps/desktop/src-tauri/tauri.conf.json"
  assert_eq "$(jq -r '.bundle.macOS.signingIdentity // "unset"' "$c")" "-"
  assert_eq "$(jq -r '.bundle.createUpdaterArtifacts // false' "$c")" "false"
  assert_eq "$(jq -r '.plugins.updater // "none"' "$c")" "none"
}

# Criterion: the Developer ID steps are gated on signing-mode.sh's output.
test_signing_steps_are_gated_on_the_signing_mode() {
  f="$WF/macos-bundle.yml"
  [ -f "$f" ] || fail "macos-bundle.yml missing"
  assert_eq "$(q "$f" '.on.workflow_call != null')" "true" "a reusable workflow"
  mode_step_id="$(q "$f" '[.jobs[].steps[]? | select((.run // "") | test("signing-mode.sh")) | .id] | first // ""')"
  [ -n "$mode_step_id" ] || fail "a step with an id runs signing-mode.sh"
  # Every step that uses a signing secret is gated on that step's output being developer-id.
  ungated="$(q "$f" "[.jobs[].steps[]? | select(((.env // {}) | tostring | test(\"secrets\\\\.APPLE_\")) and ((.run // \"\") | test(\"signing-mode.sh\") | not)) | select(((.if // \"\") | test(\"steps.$mode_step_id.outputs.[a-z_]+ == 'developer-id'\")) | not) | .name] | join(\", \")")"
  assert_eq "$ungated" "" "steps using signing secrets without the developer-id gate"
  n="$(q "$f" "[.jobs[].steps[]? | select((.if // \"\") | test(\"developer-id\"))] | length")"
  [ "$n" -ge 2 ] || fail "expected the sign/notarize and dmg notarize+staple steps to be gated (found $n)"
  OUT="$(job_runs "$f" "$(q "$f" '.jobs | keys[0]')")"
  assert_out_has "notarytool submit"
  assert_out_has "stapler staple"
}

# Abuse case: PR runs never receive signing secrets and always build ad-hoc; the bundle
# workflow refuses developer-id outside a tag push or a dispatch.
test_pr_runs_get_no_secrets() {
  f="$WF/package.yml"
  [ -f "$f" ] || fail "package.yml missing"
  for p in 'apps/desktop/src-tauri/**' '.github/workflows/release.yml' '.github/workflows/macos-bundle.yml' '.github/workflows/package.yml' 'tools/release/**'; do
    q "$f" '.on.pull_request.paths[]' | grep -qxF "$p" || fail "package.yml paths lack $p"
  done
  assert_eq "$(q "$f" '.on.pull_request_target // "none"')" "none" "never pull_request_target"
  bundle_job="$(q "$f" '[.jobs | to_entries[] | select(.value.uses == "./.github/workflows/macos-bundle.yml") | .key] | first // ""')"
  [ -n "$bundle_job" ] || fail "package.yml calls macos-bundle.yml"
  assert_eq "$(q "$f" ".jobs[\"$bundle_job\"].secrets // \"none\"")" "none" "no secrets passed on PRs"
  assert_eq "$(q "$f" ".jobs[\"$bundle_job\"].with.signing")" "adhoc"
  # The release tooling tests run on these PRs too.
  q "$f" '[.jobs[].steps[]? | .run // empty] | join("\n")' | grep -q "tools/release/tests/run.sh" ||
    fail "package.yml runs the release tooling tests"

  OUT="$(job_runs "$WF/macos-bundle.yml" "$(q "$WF/macos-bundle.yml" '.jobs | keys[0]')")"
  assert_out_has "refs/tags/"
}

# Abuse case: least privilege and no new third-party actions.
test_least_privilege_and_known_actions() {
  for f in "$WF/release.yml" "$WF/macos-bundle.yml" "$WF/package.yml"; do
    [ -f "$f" ] || fail "$(basename "$f") missing"
    assert_eq "$(q "$f" '.permissions | tostring')" '{"contents":"read"}' "$(basename "$f") top-level permissions"
    writers="$(q "$f" '[.jobs | to_entries[] | select((.value.permissions // {}) | tostring | test("write")) | .key] | join(",")')"
    case "$(basename "$f")" in
      release.yml)
        [ "$(printf '%s' "$writers" | tr ',' '\n' | grep -c .)" = 1 ] || fail "release.yml: exactly one job may write (got [$writers])"
        assert_eq "$(q "$f" ".jobs[\"$writers\"].permissions | tostring")" '{"contents":"write"}' "the release job writes contents only"
        ;;
      *) assert_eq "$writers" "" "$(basename "$f"): no job writes" ;;
    esac
    q "$f" '[.. | objects | .uses? // empty] | .[]' | while read -r u; do
      case "$u" in
        actions/checkout@v4 | actions/upload-artifact@v4 | actions/download-artifact@v4 | \
          dtolnay/rust-toolchain@stable | Swatinem/rust-cache@v2 | pnpm/action-setup@v4 | \
          actions/setup-node@v4 | ./.github/workflows/macos-bundle.yml) ;;
        *) echo "unexpected action: $u" >&2; exit 1 ;;
      esac
    done || fail "$(basename "$f") uses an action outside the allowed set"
  done
  # ci.yml keeps its jobs (required checks unchanged).
  assert_eq "$(q "$WF/ci.yml" '.jobs | keys | sort | join(",")')" "branch-policy,desktop,docker,frontend,guardrails,rust"
}

# Never-logged: the App Store Connect key goes to a 0600 file outside the workspace, removed
# in an always() step; nothing traces commands while secrets are in env.
test_secret_material_is_never_logged() {
  f="$WF/macos-bundle.yml"
  [ -f "$f" ] || fail "macos-bundle.yml missing"
  all="$(q "$f" '[.jobs[].steps[]? | .run // empty] | join("\n")')"
  OUT="$all"
  assert_out_has 'RUNNER_TEMP'
  assert_out_has 'umask 077'
  assert_out_lacks 'set -x'
  assert_out_lacks 'set -o xtrace'
  assert_out_lacks 'echo "$APPLE_'
  assert_out_lacks 'echo $APPLE_'
  cleanup="$(q "$f" '[.jobs[].steps[]? | select((.if // "") | test("always\\(\\)")) | .run // ""] | join("\n")')"
  case "$cleanup" in *"rm -f"*) ;; *) fail "no always() step removes the key file" ;; esac
  # Secrets reach steps only through env, never interpolated into a run script.
  case "$all" in *'${{ secrets.'*) fail "a run script interpolates a secret" ;; esac
}
