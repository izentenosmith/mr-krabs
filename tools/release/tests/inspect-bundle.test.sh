# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/inspect-bundle.sh (REQ-901, DEC-904 Q10).
# Synthetic bundles are compiled in the test (clang, Xcode CLT) — no Tauri needed.

INSPECT="$RELEASE_DIR/inspect-bundle.sh"

# Criterion (happy path, part of the tracer bullet): the app inside the .dmg is universal,
# at the expected version and identifier, ad-hoc signed — and inspection says so.
test_inspects_the_app_inside_the_dmg() {
  mktmp
  mkdir "$T/stage"
  make_app "$T/stage" "arm64 x86_64" 0.1.0 cl.mrkrabs.app adhoc
  make_dmg "$T/stage" "$T/Mr Krabs_0.1.0_universal.dmg"
  run "$INSPECT" "$T/Mr Krabs_0.1.0_universal.dmg" 0.1.0 adhoc
  assert_code 0
  assert_out_has "archs: arm64 x86_64"
  assert_out_has "version: 0.1.0"
  assert_out_has "identifier: cl.mrkrabs.app"
  assert_out_has "signature: adhoc"
  # The image is detached afterwards.
  if hdiutil info | grep -q "$T/Mr Krabs_0.1.0_universal.dmg"; then fail "dmg left attached"; fi

  run "$INSPECT" "$T/stage/Mr Krabs.app" 0.1.0 adhoc
  assert_code 0 "an .app path works too"
}

# Criterion: each broken property fails, naming the check.
test_each_wrong_property_fails_naming_its_check() {
  mktmp
  mkdir "$T/ok" "$T/thin" "$T/ver" "$T/id" "$T/unsigned"
  make_app "$T/ok" "arm64 x86_64" 0.1.0 cl.mrkrabs.app adhoc
  run "$INSPECT" "$T/ok/Mr Krabs.app" 0.1.0 adhoc
  assert_code 0 "contrast: the good bundle passes"

  make_app "$T/thin" "arm64" 0.1.0 cl.mrkrabs.app adhoc
  run "$INSPECT" "$T/thin/Mr Krabs.app" 0.1.0 adhoc
  assert_nonzero "single-arch"
  assert_out_has "FAIL archs"

  make_app "$T/ver" "arm64 x86_64" 0.2.0 cl.mrkrabs.app adhoc
  run "$INSPECT" "$T/ver/Mr Krabs.app" 0.1.0 adhoc
  assert_nonzero "wrong version"
  assert_out_has "FAIL version"

  make_app "$T/id" "arm64 x86_64" 0.1.0 com.example.other adhoc
  run "$INSPECT" "$T/id/Mr Krabs.app" 0.1.0 adhoc
  assert_nonzero "wrong identifier"
  assert_out_has "FAIL identifier"

  make_app "$T/unsigned" "arm64 x86_64" 0.1.0 cl.mrkrabs.app unsigned
  run "$INSPECT" "$T/unsigned/Mr Krabs.app" 0.1.0 adhoc
  assert_nonzero "unsigned"
  assert_out_has "FAIL signature"

  run "$INSPECT" "$T/ok/Mr Krabs.app" 0.1.0 developer-id
  assert_nonzero "ad-hoc where Developer ID is expected"
  assert_out_has "FAIL signature"

  run "$INSPECT" "$T/ok/Mr Krabs.app" 0.1.0 sometimes
  assert_nonzero "unknown signing mode"
}

# Criterion (F16): with INSPECT_COPY_TO, a passing inspection prints the app: line and leaves
# a launchable copy there; without it, nothing is copied; a failing one copies nothing.
test_inspect_copies_the_app_for_the_launch_check() {
  mktmp
  mkdir "$T/stage" "$T/copy" "$T/nocopy" "$T/badcopy"
  make_app "$T/stage" "arm64 x86_64" 0.1.0 cl.mrkrabs.app adhoc
  make_dmg "$T/stage" "$T/x.dmg"
  INSPECT_COPY_TO="$T/copy" run "$INSPECT" "$T/x.dmg" 0.1.0 adhoc
  assert_code 0
  assert_out_has "app: $T/copy/Mr Krabs.app"
  [ -x "$T/copy/Mr Krabs.app/Contents/MacOS/mr-krabs-desktop" ] || fail "no copied executable"
  codesign --verify --deep --strict "$T/copy/Mr Krabs.app" 2>/dev/null || fail "the copy lost its signature"

  (cd "$T/nocopy" && run "$INSPECT" "$T/x.dmg" 0.1.0 adhoc && [ "$CODE" = 0 ]) || fail "plain inspect"
  [ -z "$(ls -A "$T/nocopy")" ] || fail "copied without INSPECT_COPY_TO"

  INSPECT_COPY_TO="$T/badcopy" run "$INSPECT" "$T/x.dmg" 9.9.9 adhoc
  assert_nonzero
  [ -z "$(ls -A "$T/badcopy")" ] || fail "copied after a failed inspection"
}

# Never-logged (F18): the Developer ID pass line names the mode, never the certificate's
# Authority (the owner's name and team id). Read from the script: no cert exists here.
test_developer_id_line_does_not_print_the_authority() {
  line="$(grep -n 'pass signature' "$INSPECT")"
  [ -n "$line" ] || fail "no signature pass line"
  case "$line" in *'$authority'* | *'${authority'*) fail "the pass line prints the Authority: $line" ;; esac
  grep -q 'pass signature "developer-id (notarized, stapled)"' "$INSPECT" || fail "developer-id pass line"
}
