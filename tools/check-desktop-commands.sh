#!/usr/bin/env bash
# Fails if a command of the desktop shell runs on the window's thread (REQ-519, DEC-589). There, one
# that waits for the app freezes the window while an import is saved.
# Usage: check-desktop-commands.sh [file]
set -euo pipefail
file="${1:-apps/desktop/src-tauri/src/lib.rs}"
# These wait for nothing: not the app, the network, the disk or the key store.
never_wait='import_progress import_cancel sync_status sync_join_code sync_join_confirm sync_pairing sync_pair_cancel'

awk -v never_wait="$never_wait" '
  BEGIN { split(never_wait, names, " "); for (i in names) may[names[i]] = 1 }
  /^[[:space:]]*#\[(tauri::)?command/ { attribute = $0; next }
  attribute != "" && /(^|[[:space:]])fn[[:space:]]/ {
    name = $0
    sub(/^.*fn[[:space:]]+/, "", name)
    sub(/[^A-Za-z0-9_].*$/, "", name)
    count++
    if (attribute !~ /[(,][[:space:]]*async[[:space:]]*[,)]/ && $0 !~ /async[[:space:]]+fn/ && !(name in may)) {
      printf "%s:%d: %s\n", FILENAME, FNR, name
      bad++
    }
    attribute = ""
  }
  END {
    if (count == 0) { print FILENAME ": no commands found"; exit 1 }
    if (bad) exit 1
    printf "✅ None of the %d desktop commands waits on the window'"'"'s thread.\n", count
  }
' "$file" || {
  echo "❌ Write #[tauri::command(async)]: a plain command holds the window's thread (docs/04)." >&2
  exit 1
}
