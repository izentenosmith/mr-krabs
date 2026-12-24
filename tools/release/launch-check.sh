#!/bin/bash
# Launch check (DEC-904 Q10, Q-release-build-3): starts the built app with HOME (and
# CFFIXED_USER_HOME) in a fresh temp dir, waits until
#   $HOME/Library/Application Support/cl.mrkrabs.app/mrkrabs.sqlite is at the expected schema
#   $HOME/Library/Logs/cl.mrkrabs.app/mrkrabs.*.log holds the "mr krabs started" line
# and the app is still running LAUNCH_SETTLE seconds (default 3) after both were seen, then
# quits the app. Anything short of that within LAUNCH_TIMEOUT seconds (default 120) is
# "NOT VERIFIED" with its reason, and a non-zero exit: never a pass, never skipped.
# Usage: launch-check.sh <App.app> <expected-schema>
set -u

app="${1-}"
want_schema="${2-}"
timeout="${LAUNCH_TIMEOUT:-120}"
settle="${LAUNCH_SETTLE:-3}"

not_verified() { echo "launch check: NOT VERIFIED — $*"; exit 1; }

[ -d "$app" ] || not_verified "no app at [$app]"
case "$want_schema" in '' | *[!0-9]*) not_verified "expected schema must be a number, got [$want_schema]" ;; esac
exe="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist" 2>/dev/null)"
[ -n "$exe" ] && [ -x "$app/Contents/MacOS/$exe" ] || not_verified "no main executable in $app"

home="$(mktemp -d "${TMPDIR:-/tmp}/mrk-launch-home.XXXXXX")"
home="$(cd "$home" && pwd -P)"
db="$home/Library/Application Support/cl.mrkrabs.app/mrkrabs.sqlite"
logs="$home/Library/Logs/cl.mrkrabs.app"
pid=""

quit_app() {
  [ -n "$pid" ] || return 0
  kill -TERM "$pid" 2>/dev/null
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  kill -KILL "$pid" 2>/dev/null
  wait "$pid" 2>/dev/null
  pid=""
}
cleanup() { quit_app; rm -rf "$home"; }
trap cleanup EXIT

# Diagnostics for a failed check: the app's own output and log tail, no data (the DB is new).
show_diagnostics() {
  echo "--- app stdout/stderr (tail) ---"
  tail -n 30 "$home/app-output.txt" 2>/dev/null
  for f in "$logs"/mrkrabs.*.log; do
    [ -f "$f" ] && { echo "--- $(basename "$f") (tail) ---"; tail -n 30 "$f"; }
  done
}

HOME="$home" CFFIXED_USER_HOME="$home" "$app/Contents/MacOS/$exe" >"$home/app-output.txt" 2>&1 &
pid=$!

reason="nothing observed yet"
deadline=$(($(date +%s) + timeout))
while :; do
  if ! kill -0 "$pid" 2>/dev/null; then
    wait "$pid"
    code=$?
    pid=""
    show_diagnostics
    not_verified "the app exited (code $code) before the check completed; last state: $reason"
  fi

  schema=""
  [ -f "$db" ] && schema="$(sqlite3 "file:$db?mode=ro" 'PRAGMA user_version;' 2>/dev/null)"
  log="$(grep -l 'mr krabs started' "$logs"/mrkrabs.*.log 2>/dev/null | head -1)"
  if [ ! -f "$db" ]; then
    reason="no mrkrabs.sqlite under the temp HOME"
  elif [ "$schema" != "$want_schema" ]; then
    reason="mrkrabs.sqlite at schema ${schema:-unreadable}, want $want_schema"
  elif ! ls "$logs"/mrkrabs.*.log >/dev/null 2>&1; then
    reason="no mrkrabs.*.log under the temp HOME"
  elif [ -z "$log" ]; then
    reason="the log has no 'mr krabs started' line"
  else
    # Still up after the start line: an app that dies right after logging is not a launch.
    sleep "$settle"
    if ! kill -0 "$pid" 2>/dev/null; then
      wait "$pid"
      code=$?
      pid=""
      show_diagnostics
      not_verified "the app exited (code $code) ${settle}s after logging 'mr krabs started'"
    fi
    quit_app
    echo "launch check: verified (schema $schema, log $(basename "$log"))"
    exit 0
  fi

  [ "$(date +%s)" -lt "$deadline" ] || {
    show_diagnostics
    not_verified "after ${timeout}s: $reason"
  }
  sleep 1
done
