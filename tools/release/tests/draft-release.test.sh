# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/draft-release.sh (REQ-900; ledger F11, F17), with a fake
# `gh` on PATH that records its arguments and answers the tag → commit lookup.

DRAFT="$RELEASE_DIR/draft-release.sh"
BUILT=1111111111111111111111111111111111111111

# fake_gh: a gh that logs each call (one argument per line, calls separated by "--")
# to $T/gh.log and resolves `api repos/<repo>/commits/<tag> --jq .sha` to $FAKE_TAG_SHA.
fake_gh() {
  mkdir -p "$T/bin"
  cat >"$T/bin/gh" <<EOF
#!/bin/bash
{ for a in "\$@"; do printf '%s\n' "\$a"; done; echo --; } >>"$T/gh.log"
if [ "\$1 \$2" = "release view" ]; then
  case "\${FAKE_RELEASE_EXISTS:-no}" in
    yes) exit 0 ;;
    no) echo "release not found" >&2; exit 1 ;;
    *) echo "HTTP 502: Bad Gateway" >&2; exit 1 ;;
  esac
fi
if [ "\$1" = api ]; then
  case "\$2" in repos/*/commits/*) echo "\$FAKE_TAG_SHA"; exit 0 ;; esac
  exit 1
fi
exit 0
EOF
  chmod +x "$T/bin/gh"
  : >"$T/gh.log"
}

# The SHA-256 of the one .dmg in <dist>.
dist_sha() { shasum -a 256 "$1"/*.dmg | cut -d' ' -f1; }

draft() { # <tag> <dist> [tag sha] [signing mode] [digest]
  FAKE_TAG_SHA="${3:-$BUILT}" GH_REPO=owner/repo PATH="$T/bin:$PATH" run "$DRAFT" "$1" 1.2.3 "$BUILT" "$2" "${4:-adhoc}" "${5:-$(dist_sha "$2" 2>/dev/null)}"
}

# The arguments of the `release view` call, one per line.
view_args() { awk '/^release$/{getline n; if (n=="view") {p=1; next}} p && /^--$/{exit} p' "$T/gh.log"; }

# The arguments of the `release create` call, one per line ("" if there was none).
create_args() { awk '/^release$/{getline n; if (n=="create") {p=1; next}} p && /^--$/{exit} p' "$T/gh.log"; }

# Criterion: an -rc tag is a draft pre-release holding exactly the one .dmg; a final tag is a
# draft without --prerelease; neither is marked latest.
test_draft_release_holds_exactly_the_dmg() {
  mktmp
  fake_gh
  mkdir "$T/dist"
  : >"$T/dist/Mr Krabs_1.2.3_universal.dmg"

  draft v1.2.3-rc.1 "$T/dist"
  assert_code 0
  args="$(create_args)"
  assert_eq "$(printf '%s\n' "$args" | head -1)" "v1.2.3-rc.1" "the tag is the first argument"
  printf '%s\n' "$args" | grep -qx -- "--draft" || fail "rc: no --draft"
  printf '%s\n' "$args" | grep -qx -- "--prerelease" || fail "rc: no --prerelease"
  printf '%s\n' "$args" | grep -qx -- "--verify-tag" || fail "rc: no --verify-tag"
  assert_eq "$(printf '%s\n' "$args" | grep -c '\.dmg$')" "1" "exactly one asset"
  printf '%s\n' "$args" | grep -qxF "$T/dist/Mr Krabs_1.2.3_universal.dmg" || fail "the asset is the .dmg"
  if printf '%s\n' "$args" | grep -qx -- "--latest"; then fail "rc marked latest"; fi

  fake_gh
  draft v1.2.3 "$T/dist"
  assert_code 0
  args="$(create_args)"
  printf '%s\n' "$args" | grep -qx -- "--draft" || fail "final: no --draft"
  if printf '%s\n' "$args" | grep -qx -- "--prerelease"; then fail "final tag marked pre-release"; fi
  assert_eq "$(printf '%s\n' "$args" | grep -c '\.dmg$')" "1"
}

# Edge case: no .dmg or more than one → refused before any release is created.
test_refuses_without_exactly_one_dmg() {
  mktmp
  fake_gh
  mkdir "$T/none" "$T/two"
  : >"$T/two/a.dmg"
  : >"$T/two/b.dmg"
  for d in none two; do
    fake_gh
    draft v1.2.3 "$T/$d"
    assert_nonzero "$d"
    assert_eq "$(create_args)" "" "$d: no release created"
  done
}

# Abuse case (F17): the tag was moved after the build → refused, no release created.
test_refuses_when_the_tag_moved() {
  mktmp
  fake_gh
  mkdir "$T/dist"
  : >"$T/dist/x.dmg"
  draft v1.2.3 "$T/dist" "$BUILT"
  assert_code 0 "contrast: the tag still names the built commit"
  fake_gh
  draft v1.2.3 "$T/dist" 2222222222222222222222222222222222222222
  assert_nonzero "tag moved"
  assert_out_has "2222222"
  assert_out_has "1111111"
  assert_eq "$(create_args)" "" "no release created"
}

# Edge case (F30): a release (draft or published) already exists for the tag → refused
# before anything is created.
test_refuses_when_a_release_exists() {
  mktmp
  fake_gh
  mkdir "$T/dist"
  : >"$T/dist/x.dmg"
  draft v1.2.3 "$T/dist"
  assert_code 0 "contrast: no release yet"
  assert_eq "$(view_args | head -1)" "v1.2.3" "the lookup is for the tag (F41)"
  fake_gh
  FAKE_RELEASE_EXISTS=yes draft v1.2.3 "$T/dist"
  assert_nonzero "a release exists"
  assert_out_has "already exists"
  assert_eq "$(create_args)" "" "no release created"
  fake_gh
  FAKE_RELEASE_EXISTS=error draft v1.2.3 "$T/dist"
  assert_nonzero "the lookup failed (F41)"
  assert_out_has "cannot check"
  assert_eq "$(create_args)" "" "no release created"
}

# Criterion (F35): the draft's notes state the signing mode it was built with; an unknown
# mode is refused.
test_notes_state_the_signing_mode() {
  mktmp
  mkdir "$T/dist"
  : >"$T/dist/x.dmg"
  fake_gh
  draft v1.2.3 "$T/dist" "$BUILT" adhoc
  assert_code 0
  create_args | grep -q "Signing: ad-hoc" || fail "adhoc notes lack the mode"
  fake_gh
  draft v1.2.3 "$T/dist" "$BUILT" developer-id
  assert_code 0
  create_args | grep -q "Signing: Developer ID" || fail "developer-id notes lack the mode"
  fake_gh
  draft v1.2.3 "$T/dist" "$BUILT" sorta
  assert_nonzero "unknown mode"
  assert_eq "$(create_args)" "" "no release created"
}

# Abuse case (F46): the .dmg must have the digest the sign job recorded.
test_refuses_a_dmg_with_another_digest() {
  mktmp
  fake_gh
  mkdir "$T/dist"
  printf 'dmg' >"$T/dist/x.dmg"
  draft v1.2.3 "$T/dist" "$BUILT" adhoc "$(dist_sha "$T/dist")"
  assert_code 0 "contrast: the recorded digest"
  fake_gh
  draft v1.2.3 "$T/dist" "$BUILT" adhoc 1111111111111111111111111111111111111111111111111111111111111111
  assert_nonzero "another digest"
  assert_out_has "digest mismatch"
  assert_eq "$(create_args)" "" "no release created"
  fake_gh
  GH_REPO=owner/repo PATH="$T/bin:$PATH" run "$DRAFT" v1.2.3 1.2.3 "$BUILT" "$T/dist" adhoc
  assert_nonzero "no digest given"
}
