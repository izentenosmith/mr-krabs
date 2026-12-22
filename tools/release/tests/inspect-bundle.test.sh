# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/inspect-bundle.sh (REQ-901, DEC-904 Q10).
# Synthetic bundles are compiled in the test (clang, Xcode CLT) — no Tauri needed.

INSPECT="$RELEASE_DIR/inspect-bundle.sh"

# make_app <dir> <archs "arm64 x86_64"> <version> <identifier> <adhoc|unsigned>
# Writes "<dir>/Mr Krabs.app" shaped like Tauri's bundle.
make_app() {
  local app="$1/Mr Krabs.app" a archflags=""
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  for a in $2; do archflags="$archflags -arch $a"; done
  printf 'int main(void){return 0;}\n' >"$1/main.c"
  # shellcheck disable=SC2086
  clang $archflags -o "$app/Contents/MacOS/mr-krabs-desktop" "$1/main.c" || fail "clang"
  rm -f "$1/main.c"
  cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>mr-krabs-desktop</string>
  <key>CFBundleIdentifier</key><string>$4</string>
  <key>CFBundleName</key><string>Mr Krabs</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$3</string>
  <key>CFBundleVersion</key><string>$3</string>
</dict></plist>
EOF
  case "$5" in
    adhoc) codesign --force --deep -s - "$app" >/dev/null 2>&1 || fail "codesign" ;;
    unsigned) codesign --remove-signature "$app/Contents/MacOS/mr-krabs-desktop" || fail "unsign" ;;
  esac
}

# make_dmg <dir-holding-the-app> <out.dmg>
make_dmg() {
  hdiutil create -quiet -volname "Mr Krabs" -srcfolder "$1" -format UDZO -ov "$2" ||
    fail "hdiutil create"
}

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
