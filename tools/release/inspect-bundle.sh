#!/bin/bash
# Inspects the app that ships (DEC-904 Q10): given the .dmg (or an .app), checks that the
# main executable is universal (arm64 + x86_64), that Info.plist carries the expected
# version and identifier cl.mrkrabs.app, and that the bundle's signature is ad-hoc or
# Developer ID as expected (and valid). Every check runs; each failure is named.
# Usage: inspect-bundle.sh <file.dmg | App.app> <version> <adhoc|developer-id>
# With a .dmg, also prints "app: <path>" of a copy of the app left in $INSPECT_COPY_TO
# when that variable names a directory (the launch check uses it).
set -u

target="${1-}"
want_version="${2-}"
want_signing="${3-}"
identifier="cl.mrkrabs.app"
plist_buddy=/usr/libexec/PlistBuddy

die() { echo "inspect: $*" >&2; exit 2; }
case "$want_signing" in adhoc | developer-id) ;; *) die "signing mode must be adhoc or developer-id, got [$want_signing]" ;; esac
[ -n "$want_version" ] || die "no expected version"
[ -e "$target" ] || die "no such file: $target"

mnt=""
cleanup() {
  [ -n "$mnt" ] || return 0
  hdiutil detach -quiet "$mnt" 2>/dev/null || hdiutil detach -quiet -force "$mnt" 2>/dev/null
  rmdir "$mnt" 2>/dev/null
}
trap cleanup EXIT

case "$target" in
  *.dmg)
    mnt="$(mktemp -d "${TMPDIR:-/tmp}/mrk-dmg.XXXXXX")"
    # Not -quiet: it closes stderr too, and the reason for a failure would be lost.
    if ! err="$(hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mnt" "$target" 2>&1)"; then
      rmdir "$mnt"; mnt=""
      die "cannot attach $target: $(printf '%s' "$err" | tr '\n' ' ')"
    fi
    apps="$(find "$mnt" -maxdepth 1 -name '*.app' -type d)"
    [ "$(printf '%s\n' "$apps" | grep -c .)" = 1 ] || die "expected exactly one .app in the dmg, found: ${apps:-none}"
    app="$apps"
    ;;
  *.app) app="$target" ;;
  *) die "expected a .dmg or an .app: $target" ;;
esac

failures=0
pass() { echo "$1: $2"; }
bad() { echo "inspect: FAIL $1 — $2"; failures=$((failures + 1)); }
plist() { "$plist_buddy" -c "Print :$1" "$app/Contents/Info.plist" 2>/dev/null; }

exe="$(plist CFBundleExecutable)"
if [ -z "$exe" ] || [ ! -f "$app/Contents/MacOS/$exe" ]; then
  bad archs "no main executable (CFBundleExecutable [$exe])"
else
  archs="$(lipo -archs "$app/Contents/MacOS/$exe" 2>/dev/null | tr ' ' '\n' | grep . | sort | tr '\n' ' ' | sed 's/ $//')"
  if [ "$archs" = "arm64 x86_64" ]; then pass archs "$archs"; else bad archs "want arm64 x86_64, got [${archs:-none}]"; fi
fi

version="$(plist CFBundleShortVersionString)"
if [ "$version" = "$want_version" ]; then pass version "$version"; else bad version "want $want_version, got [$version]"; fi

id="$(plist CFBundleIdentifier)"
if [ "$id" = "$identifier" ]; then pass identifier "$id"; else bad identifier "want $identifier, got [$id]"; fi

sig="$(codesign -dv --verbose=2 "$app" 2>&1)"
if ! codesign --verify --deep --strict "$app" >/dev/null 2>&1; then
  bad signature "codesign --verify --deep --strict fails: $(printf '%s' "$sig" | head -1)"
elif [ "$want_signing" = adhoc ]; then
  if printf '%s\n' "$sig" | grep -qx 'Signature=adhoc'; then pass signature adhoc; else bad signature "want ad-hoc, got: $(printf '%s\n' "$sig" | grep -E '^Signature' | head -1)"; fi
else
  if ! printf '%s\n' "$sig" | grep -q '^Authority=Developer ID Application: '; then
    bad signature "want Developer ID, got: $(printf '%s\n' "$sig" | grep -E '^Signature=' | head -1)"
  elif ! xcrun stapler validate "$app" >/dev/null 2>&1; then
    bad signature "Developer ID signed but the app has no stapled notarization ticket"
  elif [ -n "$mnt" ] && ! codesign --verify --strict "$target" >/dev/null 2>&1; then
    bad signature "the .dmg itself is not validly signed"
  elif [ -n "$mnt" ] && ! xcrun stapler validate "$target" >/dev/null 2>&1; then
    bad signature "the .dmg has no stapled notarization ticket"
  else
    # The Authority line names the certificate's owner: never printed (CLAUDE.md rule 7).
    pass signature "developer-id (notarized, stapled)"
  fi
fi

if [ -n "${INSPECT_COPY_TO:-}" ] && [ "$failures" = 0 ]; then
  ditto "$app" "$INSPECT_COPY_TO/$(basename "$app")" || die "cannot copy the app to $INSPECT_COPY_TO"
  echo "app: $INSPECT_COPY_TO/$(basename "$app")"
fi

[ "$failures" = 0 ] || exit 1
