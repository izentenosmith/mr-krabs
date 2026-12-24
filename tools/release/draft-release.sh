#!/bin/bash
# Creates the DRAFT GitHub Release for a release tag (DEC-902 Q6): exactly one .dmg from
# <dist-dir> as its asset, a pre-release for vX.Y.Z-rc.N, never marked latest. Refuses when
# the tag no longer names <built-sha> (a tag moved after the build) or a release for the tag
# already exists, or when the .dmg's SHA-256 is not <dmg-sha256> (the digest the sign job
# recorded). The notes state the signing mode. Needs gh with GH_TOKEN and GH_REPO set.
# Usage: draft-release.sh <tag> <version> <built-sha> <dist-dir> <adhoc|developer-id> <dmg-sha256>
set -u
tag="${1-}" version="${2-}" built="${3-}" dist="${4-}" mode="${5-}" want_sha="${6-}"
die() { echo "draft-release: $*" >&2; exit 1; }
[ -n "$tag" ] && [ -n "$version" ] && [ -n "$built" ] && [ -d "$dist" ] ||
  die "usage: draft-release.sh <tag> <version> <built-sha> <dist-dir> <adhoc|developer-id> <dmg-sha256>"
[[ "$want_sha" =~ ^[0-9a-f]{64}$ ]] || die "expected the .dmg's SHA-256 (64 hex digits), got [$want_sha]"
case "$mode" in
  adhoc) signing="Signing: ad-hoc (not Developer ID). Open it once with right-click → Open, or System Settings → Privacy & Security → Open Anyway." ;;
  developer-id) signing="Signing: Developer ID, notarized and stapled." ;;
  *) die "signing mode must be adhoc or developer-id, got [$mode]" ;;
esac
[ -n "${GH_REPO:-}" ] || die "GH_REPO is not set"

dmgs=()
for f in "$dist"/*.dmg; do [ -f "$f" ] && dmgs+=("$f"); done
[ "${#dmgs[@]}" = 1 ] || die "expected exactly one .dmg in $dist, found ${#dmgs[@]}"
got_sha="$(shasum -a 256 "${dmgs[0]}" | cut -d' ' -f1)"
[ "$got_sha" = "$want_sha" ] ||
  die "digest mismatch: the .dmg is ${got_sha:0:12}…, the sign job recorded ${want_sha:0:12}…; not drafting"

tag_sha="$(gh api "repos/$GH_REPO/commits/$tag" --jq .sha)" || die "cannot resolve tag $tag"
[ "$tag_sha" = "$built" ] ||
  die "tag $tag now points at ${tag_sha:0:7}, but this run built ${built:0:7}; not drafting"

if view="$(gh release view "$tag" 2>&1 >/dev/null)"; then
  die "a release for $tag already exists; delete it (or its draft) before re-running"
fi
case "$view" in
  *"release not found"*) ;;
  *) die "cannot check for an existing release of $tag: $(printf '%s' "$view" | head -1)" ;;
esac

pre=()
case "$tag" in *-rc.*) pre=(--prerelease) ;; esac
gh release create "$tag" "${dmgs[0]}" --draft ${pre[@]+"${pre[@]}"} --verify-tag \
  --title "Mr Krabs $tag" \
  --notes "Mr Krabs $version (universal .dmg). $signing Draft: the owner checks it (docs/08-development.md, Cutting a release) and publishes it."
