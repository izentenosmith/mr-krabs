# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/check-version.sh (REQ-900, DEC-902 Q6).

CHECK="$RELEASE_DIR/check-version.sh"

# Criterion: the repo's own version passes; the next patch fails naming all three files; a fixture
# where only one file differs names only that file. rc tags compare their X.Y.Z.
test_tag_must_equal_the_three_version_fields() {
  repo_version="$(jq -r .version "$REPO_ROOT/apps/desktop/src-tauri/tauri.conf.json")"
  run "$CHECK" "v$repo_version" "$REPO_ROOT"
  assert_code 0 "the repo is at $repo_version"
  assert_eq "$OUT" "$repo_version"

  next_patch="$(echo "$repo_version" | awk -F. '{ print $1 "." $2 "." $3 + 1 }')"
  run "$CHECK" "v$next_patch" "$REPO_ROOT"
  assert_nonzero "v$next_patch does not match"
  assert_out_has "Cargo.toml"
  assert_out_has "apps/desktop/package.json"
  assert_out_has "apps/desktop/src-tauri/tauri.conf.json"

  mktmp
  version_tree "$T" 1.2.3 1.2.3 1.2.4
  run "$CHECK" v1.2.3 "$T"
  assert_nonzero "tauri.conf.json is 1.2.4"
  assert_out_has "apps/desktop/src-tauri/tauri.conf.json"
  assert_out_has "1.2.4"
  assert_out_lacks "Cargo.toml"
  assert_out_lacks "package.json"

  # Dependency versions elsewhere in the files are not the version fields.
  version_tree "$T" 9.9.9 1.2.3 1.2.3
  run "$CHECK" v1.2.3 "$T"
  assert_nonzero "Cargo.toml's [workspace.package] version is 9.9.9"
  assert_out_has "Cargo.toml"
  assert_out_lacks "package.json"

  version_tree "$T" 1.2.3 1.2.3 1.2.3
  run "$CHECK" v1.2.3 "$T"
  assert_code 0
  run "$CHECK" v1.2.3-rc.2 "$T"
  assert_code 0 "an rc tag compares its X.Y.Z"
  assert_eq "$OUT" "1.2.3"
}

# Criterion (edge): malformed tags fail before any build.
test_malformed_tags_fail() {
  mktmp
  version_tree "$T" 0.1.0 0.1.0 0.1.0
  run "$CHECK" v0.1.0 "$T"
  assert_code 0 "contrast: a well-formed tag passes"
  for tag in 0.1.0 v0.1 v0.1.0-beta v0.1.0-rc v0.1.0-rc.x v01.0.0 "v0.1.0 " vv0.1.0 ""; do
    run "$CHECK" "$tag" "$T"
    assert_nonzero "tag [$tag] is malformed"
    assert_out_has "malformed tag"
  done
}

# Criterion (edge): with --on-branch a vX.Y.Z tag's commit must be on origin/main and a
# -rc tag's on origin/dev.
test_tag_commit_must_be_on_its_branch() {
  mktmp
  version_tree "$T" 0.1.0 0.1.0 0.1.0
  g() { git -C "$T" -c user.name=t -c user.email=t@example.invalid "$@"; }
  { g init -q -b main && g add -A && g commit -qm main &&
    g update-ref refs/remotes/origin/main HEAD &&
    g commit -q --allow-empty -m dev-only &&
    g update-ref refs/remotes/origin/dev HEAD; } >/dev/null 2>&1 || fail "fixture repo"
  main_sha="$(g rev-parse origin/main)"
  dev_sha="$(g rev-parse origin/dev)"

  g checkout -q --detach "$main_sha"
  run "$CHECK" --on-branch v0.1.0 "$T"
  assert_code 0 "v0.1.0 on main"
  run "$CHECK" --on-branch v0.1.0-rc.1 "$T"
  assert_code 0 "main is in dev's history, so an rc there is on dev"

  g checkout -q --detach "$dev_sha"
  run "$CHECK" --on-branch v0.1.0 "$T"
  assert_nonzero "a final tag on a dev-only commit"
  assert_out_has "not on main"
  run "$CHECK" --on-branch v0.1.0-rc.1 "$T"
  assert_code 0 "an rc tag on dev"

  g checkout -q -b side "$main_sha"
  g commit -q --allow-empty -m side
  run "$CHECK" --on-branch v0.1.0-rc.1 "$T"
  assert_nonzero "an rc tag on a commit on neither branch"
  assert_out_has "not on dev"
}
