# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/make-dmg.sh (DEC-916): the signing job rebuilds the .dmg
# around the signed app — the app plus an /Applications link, volume "Mr Krabs".

MAKE_DMG="$RELEASE_DIR/make-dmg.sh"

# Criterion: the image holds exactly the app and the Applications link, and the app inside it
# passes inspection.
test_dmg_holds_the_app_and_an_applications_link() {
  mktmp
  mkdir "$T/in"
  make_app "$T/in" "arm64 x86_64" 0.1.0 cl.mrkrabs.app adhoc
  run "$MAKE_DMG" "$T/in/Mr Krabs.app" "$T/out/Mr Krabs_0.1.0_universal.dmg"
  assert_code 0
  [ -f "$T/out/Mr Krabs_0.1.0_universal.dmg" ] || fail "no dmg written"
  mkdir "$T/mnt"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$T/mnt" "$T/out/Mr Krabs_0.1.0_universal.dmg" || fail "attach"
  listing="$(find "$T/mnt" -mindepth 1 -maxdepth 1 ! -name '.*' -exec basename {} \; | sort | tr '\n' '|')"
  link="$(readlink "$T/mnt/Applications")"
  hdiutil detach -quiet "$T/mnt"
  assert_eq "$listing" "Applications|Mr Krabs.app|"
  assert_eq "$link" "/Applications"
  run "$RELEASE_DIR/inspect-bundle.sh" "$T/out/Mr Krabs_0.1.0_universal.dmg" 0.1.0 adhoc
  assert_code 0 "the app inside the new dmg passes inspection"
}

# Edge case: a missing app, or an existing output, is refused (no silent overwrite).
test_refuses_a_missing_app_or_an_existing_output() {
  mktmp
  run "$MAKE_DMG" "$T/nope.app" "$T/x.dmg"
  assert_nonzero "missing app"
  [ ! -e "$T/x.dmg" ] || fail "wrote a dmg for a missing app"
  mkdir "$T/in"
  make_app "$T/in" "arm64 x86_64" 0.1.0 cl.mrkrabs.app adhoc
  : >"$T/x.dmg"
  run "$MAKE_DMG" "$T/in/Mr Krabs.app" "$T/x.dmg"
  assert_nonzero "existing output"
  [ ! -s "$T/x.dmg" ] || fail "overwrote the existing file"
}

# X-908: the .dmg's own path is never attached while building (`hdiutil create -srcfolder` did
# that and could leave it so), and the scratch volume is detached before the .dmg is written,
# by force when something holds it.
test_the_scratch_volume_is_detached_before_the_dmg_is_written() {
  mktmp
  mkdir "$T/in" "$T/bin"
  make_app "$T/in" "arm64 x86_64" 0.1.0 cl.mrkrabs.app adhoc
  cat >"$T/bin/hdiutil" <<F
#!/bin/bash
echo "\$*" >>"$T/calls"
[ "\$1 \$2" = "detach -quiet" ] && exit 16
[ "\$1" = convert ] && /usr/bin/hdiutil info | grep -F "\$2" >>"$T/held"
exec /usr/bin/hdiutil "\$@"
F
  chmod +x "$T/bin/hdiutil"
  PATH="$T/bin:$PATH" run "$MAKE_DMG" "$T/in/Mr Krabs.app" "$T/x.dmg"
  assert_code 0 "a held volume is detached by force"
  assert_eq "$(cut -d' ' -f1 "$T/calls" | tr '\n' ' ')" "create attach detach detach convert "
  assert_eq "$(grep -F "$T/x.dmg" "$T/calls" | cut -d' ' -f1)" "convert" "only convert names the .dmg"
  [ ! -s "$T/held" ] || fail "converted while the scratch image was attached: $(cat "$T/held")"
}
