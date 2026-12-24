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

stage="$(mktemp -d "${TMPDIR:-/tmp}/mrk-dmg-stage.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/$(basename "$app")" || die "cannot stage the app"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "Mr Krabs" -srcfolder "$stage" -format UDZO "$out" ||
  die "hdiutil create failed"
echo "dmg: $out"
