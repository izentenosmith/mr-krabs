# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Tiny assertion helpers for the release-tooling tests (bash 3.2 on macOS, bash 5 on CI's Linux).
# Sourced by each *.test.sh; run.sh runs every test_* function in a fresh subshell.

RELEASE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(cd "$RELEASE_DIR/../.." && pwd)"

# run <cmd...>: runs a command, capturing stdout+stderr in $OUT and the exit code in $CODE.
run() {
  OUT="$("$@" 2>&1)"
  CODE=$?
}

fail() {
  echo "    FAIL: $*" >&2
  [ -n "${OUT+x}" ] && printf '    output (exit %s):\n%s\n' "$CODE" "$(printf '%s\n' "$OUT" | sed 's/^/      | /')" >&2
  exit 1
}

assert_code() { [ "$CODE" = "$1" ] || fail "expected exit $1, got $CODE${2:+ — $2}"; }
assert_nonzero() { [ "$CODE" != 0 ] || fail "expected a non-zero exit${1:+ — $1}"; }
assert_out_has() {
  case "$OUT" in *"$1"*) ;; *) fail "output lacks: $1" ;; esac
}
assert_out_lacks() {
  case "$OUT" in *"$1"*) fail "output must not contain: $1" ;; esac
}
assert_eq() { [ "$1" = "$2" ] || fail "expected [$2], got [$1]${3:+ — $3}"; }

# mktmp: sets $T to a fresh temp dir, removed when the test's subshell exits.
# Call it directly (not in $(...)), so the trap belongs to the test's subshell.
mktmp() {
  T="$(mktemp -d "${TMPDIR:-/tmp}/mrk-release-test.XXXXXX")"
  T="$(cd "$T" && pwd -P)"
  # shellcheck disable=SC2064
  trap "rm -rf '$T'" EXIT
}

# version_tree <dir> <cargo> <package.json> <tauri.conf>: a fixture tree with the three
# version fields check-version.sh reads, laid out as in the repo.
version_tree() {
  mkdir -p "$1/apps/desktop/src-tauri"
  printf '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "%s"\nedition = "2024"\n\n[workspace.dependencies]\nfoo = { version = "9.9.9" }\n' "$2" >"$1/Cargo.toml"
  printf '{\n  "name": "@mr-krabs/desktop",\n  "version": "%s",\n  "dependencies": { "x": "1.2.3" }\n}\n' "$3" >"$1/apps/desktop/package.json"
  printf '{\n  "productName": "Mr Krabs",\n  "version": "%s",\n  "identifier": "cl.mrkrabs.app"\n}\n' "$4" >"$1/apps/desktop/src-tauri/tauri.conf.json"
}

# Synthetic macOS bundles (clang, Xcode CLT) shaped like Tauri's, for the inspect/dmg tests.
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

# make_dmg <dir-holding-the-app> <out.dmg>: with the script that builds the shipped .dmg.
make_dmg() {
  "$RELEASE_DIR/make-dmg.sh" "$1/Mr Krabs.app" "$2" >/dev/null || fail "make-dmg.sh"
}
