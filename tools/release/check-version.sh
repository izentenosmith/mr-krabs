#!/bin/bash
# Release version gate (DEC-902 Q6). A release tag must be vX.Y.Z or vX.Y.Z-rc.N, and X.Y.Z
# must equal the version in all three places it is kept. With --on-branch, the checked-out
# commit must also be on origin/main (vX.Y.Z) or origin/dev (-rc tags).
# Usage: check-version.sh [--on-branch] <tag> [<repo-root>]
# Prints X.Y.Z on success; one line per problem on stderr and exit 1 otherwise.
set -u

on_branch=false
if [ "${1:-}" = "--on-branch" ]; then
  on_branch=true
  shift
fi
tag="${1-}"
root="${2:-$(cd "$(dirname "$0")/../.." && pwd)}"

if ! printf '%s' "$tag" | grep -Eq '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.[1-9][0-9]*)?$'; then
  echo "malformed tag [$tag]: expected vX.Y.Z or vX.Y.Z-rc.N" >&2
  exit 1
fi
version="${tag#v}"
version="${version%%-rc.*}"

# [workspace.package] version in Cargo.toml: the first `version = "…"` inside that table.
cargo_version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]") ; next }
    in_pkg && /^version[[:space:]]*=/ {
      v = $0; sub(/^[^"]*"/, "", v); sub(/".*$/, "", v); print v; exit
    }' "$1"
}

status=0
check() { # <relative path> <found version>
  if [ "$2" != "$version" ]; then
    echo "version mismatch: $1 has [${2:-missing}], tag $tag wants $version" >&2
    status=1
  fi
}
check "Cargo.toml" "$(cargo_version "$root/Cargo.toml" 2>/dev/null)"
check "apps/desktop/package.json" "$(jq -r '.version // empty' "$root/apps/desktop/package.json" 2>/dev/null)"
check "apps/desktop/src-tauri/tauri.conf.json" "$(jq -r '.version // empty' "$root/apps/desktop/src-tauri/tauri.conf.json" 2>/dev/null)"

if $on_branch; then
  case "$tag" in
    *-rc.*) branch=dev ;;
    *) branch=main ;;
  esac
  if ! git -C "$root" merge-base --is-ancestor HEAD "refs/remotes/origin/$branch" 2>/dev/null; then
    echo "tag $tag: commit $(git -C "$root" rev-parse --short HEAD 2>/dev/null) is not on $branch (origin/$branch)" >&2
    status=1
  fi
fi

[ "$status" = 0 ] && echo "$version"
exit "$status"
