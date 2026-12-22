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
  assert_out_has 'draft-release.sh "$TAG" "$VERSION" "$GITHUB_SHA"'
}

# Criterion (F2): a dispatch builds ad-hoc only — the sign and draft jobs run for a tag push
# and nothing else, whatever ref the dispatch names.
test_dispatch_is_an_unsigned_dry_run() {
  f="$WF/release.yml"
  [ -f "$f" ] || fail "release.yml missing"
  assert_eq "$(q "$f" '.on | has("workflow_dispatch")')" "true" "dispatch exists"
  for job in $(q "$f" '.jobs | to_entries[] | select(((.value.environment // "") | tostring | test("release")) or ([.value.steps[]?.run // ""] | join(" ") | test("draft-release.sh"))) | .key'); do
    cond="$(q "$f" ".jobs[\"$job\"].if // \"\"")"
    case "$cond" in *"github.event_name == 'push'"*) ;; *) fail "$job: if lacks github.event_name == 'push' ($cond)" ;; esac
    case "$cond" in *"refs/tags/v"*) ;; *) fail "$job: if lacks refs/tags/v ($cond)" ;; esac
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
  ungated="$(q "$f" "[.jobs[\"$sign\"].steps[] | select(((.env // {}) | tostring | test(\"secrets\\\\.APPLE_\")) and ((.run // \"\") | test(\"signing-mode.sh\") | not)) | select(((.if // \"\") | test(\"steps.$mode_id.outputs.mode == 'developer-id'\")) | not) | .name] | join(\", \")")"
  assert_eq "$ungated" "" "steps using signing secrets without the developer-id gate"
  OUT="$(job_runs "$f" "$sign")"
  assert_out_has "notarytool submit"
  assert_out_has "--timeout"
  [ "$(printf '%s\n' "$OUT" | grep -c 'stapler staple')" -ge 2 ] || fail "both the app and the dmg are stapled"
  assert_out_has "make-dmg.sh"
  assert_out_has 'inspect-bundle.sh'
  assert_out_has 'developer-id'
  assert_out_has 'launch-check.sh'
}

# Abuse case: PR runs never receive signing secrets and always build ad-hoc.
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
    q "$f" '[.. | objects | .uses? // empty] | .[]' | while read -r u; do
      case "$u" in
        actions/checkout@* | actions/upload-artifact@* | actions/download-artifact@* | \
          dtolnay/rust-toolchain@stable | Swatinem/rust-cache@v2 | pnpm/action-setup@v4 | \
          actions/setup-node@v4 | ./.github/workflows/macos-bundle.yml) ;;
        *) echo "unexpected action: $u" >&2; exit 1 ;;
      esac
    done || fail "$(basename "$f") uses an action outside the allowed set"
  done
  sign="$(q "$WF/release.yml" '[.jobs | to_entries[] | select((.value.environment | if type == "object" then .name else . end) == "release") | .key] | first // ""')"
  [ -n "$sign" ] || fail "no sign job"
  bad="$(q "$WF/release.yml" "[.jobs[\"$sign\"].steps[] | .uses // empty | select(test(\"^actions/(checkout|upload-artifact|download-artifact)@[0-9a-f]{40}\$\") | not)] | join(\", \")")"
  assert_eq "$bad" "" "sign job actions must be SHA-pinned actions/*"
  assert_eq "$(q "$WF/ci.yml" '.jobs | keys | sort | join(",")')" "branch-policy,desktop,docker,frontend,guardrails,rust"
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
  case "$cleanup" in *"rm -f"*) ;; *) fail "no always() step removes the key files" ;; esac
  case "$cleanup" in *"security delete-keychain"*) ;; *) fail "no always() step deletes the keychain" ;; esac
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
