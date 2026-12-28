#!/bin/bash
# Prints the schema version a fresh database reaches: the number of entries registered in
# mrk_store::MIGRATIONS ("the index + 1 is the schema version"). The registry, not the
# migrations directory, is the source of truth.
# Usage: expected-schema.sh [<path to crates/mrk-store/src/lib.rs>]
set -u
src="${1:-$(cd "$(dirname "$0")/../.." && pwd)/crates/mrk-store/src/lib.rs}"

n="$(awk '
  /^pub const MIGRATIONS:/ { inside = 1; found = 1; next }
  inside && /^\];/ { inside = 0 }
  inside { count += gsub(/include_str!\(/, "") }
  END { if (found) print count + 0 }' "$src")"

if [ -z "$n" ] || [ "$n" = 0 ]; then
  echo "no MIGRATIONS registry found in $src" >&2
  exit 1
fi
echo "$n"
