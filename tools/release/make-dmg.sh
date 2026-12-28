#!/bin/bash
# Builds the release .dmg around an (already signed) app (DEC-916): the app plus a link to
# /Applications, volume "Mr Krabs", compressed (UDZO). Refuses to overwrite <out.dmg>.
# Usage: make-dmg.sh <App.app> <out.dmg>
set -u
app="${1-}" out="${2-}"
die() { echo "make-dmg: $*" >&2; exit 1; }
[ -d "$app" ] || die "no app at [$app]"
[ -n "$out" ] || die "no output path"
[ ! -e "$out" ] || die "$out exists; not overwriting"
mkdir -p "$(dirname "$out")" || die "cannot create $(dirname "$out")"

work="$(mktemp -d "${TMPDIR:-/tmp}/mrk-dmg-stage.XXXXXX")"
vol="$work/vol" raw="$work/raw.dmg" attached=""
cleanup() {
  [ -z "$attached" ] || hdiutil detach -quiet -force "$vol" 2>/dev/null
  rm -rf "$work"
}
trap cleanup EXIT
mkdir "$vol" || die "cannot create $vol"

# hd <verb> <args...>: hdiutil, failing with its own reason (-quiet would hide it).
hd() {
  local err
  err="$(hdiutil "$@" 2>&1)" || die "hdiutil $1 failed: $(printf '%s' "$err" | tr '\n' ' ')"
}

# Not `hdiutil create -srcfolder "$out"`: it fills a scratch volume of its own and can return
# success with that volume still attached under $out, so the next attach of the .dmg fails with
# "Resource temporarily unavailable" (X-908). Here the scratch image has its own path and must
# be detached before the .dmg is written.
hd create -size "$(($(du -sk "$app" | cut -f1) * 11 / 10 + 20480))k" -fs HFS+ -volname "Mr Krabs" "$raw"
hd attach -nobrowse -noautoopen -mountpoint "$vol" "$raw"
attached=1
ditto "$app" "$vol/$(basename "$app")" || die "cannot copy the app"
ln -s /Applications "$vol/Applications" || die "cannot link /Applications"
# Forced when a scanner or indexer still holds the volume; a forced detach also flushes it.
hdiutil detach -quiet "$vol" || hd detach -force "$vol"
attached=""
hd convert "$raw" -format UDZO -o "$out"
echo "dmg: $out"
