# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/launch-check.sh (REQ-901, DEC-904 Q10).
# The "app" is a fake bundle whose executable is a script behaving like the shell does
# (DB under app_data_dir, log under app_log_dir) or failing in one way.

LAUNCH="$RELEASE_DIR/launch-check.sh"
REAL_HOME="$HOME"
DATA_REL="Library/Application Support/cl.mrkrabs.app"
LOGS_REL="Library/Logs/cl.mrkrabs.app"

# fake_app <dir> <mode> — modes: ok, exits, no-db, old-schema, no-log, no-start-line,
# dies-after-log (writes the DB and the start line, then exits 1.5 s later)
fake_app() {
  local app="$1/Mr Krabs.app"
  mkdir -p "$app/Contents/MacOS"
  cat >"$app/Contents/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>mr-krabs-desktop</string>
  <key>CFBundleIdentifier</key><string>cl.mrkrabs.app</string>
</dict></plist>
EOF
  cat >"$app/Contents/MacOS/mr-krabs-desktop" <<EOF
#!/bin/bash
# Never write under the real home: if HOME was not redirected, do nothing.
[ "\$HOME" != "$REAL_HOME" ] || exit 3
echo \$\$ >"$1/fake.pid"
mode=$2
data="\$HOME/$DATA_REL"; logs="\$HOME/$LOGS_REL"
[ "\$mode" = exits ] && exit 1
mkdir -p "\$data" "\$logs"
schema=3; [ "\$mode" = old-schema ] && schema=2
[ "\$mode" = no-db ] || sqlite3 "\$data/mrkrabs.sqlite" "CREATE TABLE t(x); PRAGMA user_version=\$schema;"
case "\$mode" in
  no-log) ;;
  no-start-line) echo "INFO something else" >"\$logs/mrkrabs.2026-12-21.log" ;;
  *) echo "2026-12-21T00:00:00Z  INFO mr_krabs_desktop_lib: mr krabs started version=\"0.1.0\"" >"\$logs/mrkrabs.2026-12-21.log" ;;
esac
[ "\$mode" = dies-after-log ] && { sleep 1.5; exit 1; }
while :; do sleep 1; done
EOF
  chmod +x "$app/Contents/MacOS/mr-krabs-desktop"
}

# The real ~/Library paths' state, to show the check never touches them.
real_state() {
  ls -ld "$REAL_HOME/$DATA_REL" "$REAL_HOME/$LOGS_REL" 2>&1
  ls -l "$REAL_HOME/$DATA_REL" "$REAL_HOME/$LOGS_REL" 2>&1
}

# The fake's process is gone after the check returns.
assert_quit() {
  local left
  left="$(find "$T" -name fake.pid -exec cat {} + 2>/dev/null | while read -r p; do
    kill -0 "$p" 2>/dev/null && { kill "$p" 2>/dev/null; echo "$p"; }
  done)"
  [ -z "$left" ] || fail "the app was left running (pid $left)"
}

# Criterion: a launch that creates the DB at the expected schema and the log line is
# verified, the app is quit, and the real ~/Library is untouched.
test_verified_launch_under_a_temp_home() {
  mktmp
  before="$(real_state)"
  fake_app "$T" ok
  LAUNCH_TIMEOUT=10 run "$LAUNCH" "$T/Mr Krabs.app" 3
  assert_code 0
  assert_out_has "launch check: verified (schema 3"
  assert_out_has "mrkrabs.2026-12-21.log"
  assert_quit
  assert_eq "$(real_state)" "$before" "the real ~/Library must be untouched"
}

# Criterion (edge): each way a launch can fall short fails with NOT VERIFIED and a reason,
# within the bounded wait.
test_incomplete_launches_are_not_verified() {
  mktmp
  for mode in exits no-db old-schema no-log no-start-line; do
    mkdir "$T/$mode"
    fake_app "$T/$mode" "$mode"
    start=$(date +%s)
    LAUNCH_TIMEOUT=4 run "$LAUNCH" "$T/$mode/Mr Krabs.app" 3
    elapsed=$(($(date +%s) - start))
    assert_nonzero "mode $mode"
    assert_out_has "launch check: NOT VERIFIED — "
    assert_out_lacks "launch check: verified"
    [ "$elapsed" -le 15 ] || fail "mode $mode took ${elapsed}s, past the bounded wait"
    assert_quit
  done
  # The reasons differ by cause.
  fake_app "$T/exits" exits
  LAUNCH_TIMEOUT=4 run "$LAUNCH" "$T/exits/Mr Krabs.app" 3
  assert_out_has "exited"
  LAUNCH_TIMEOUT=4 run "$LAUNCH" "$T/old-schema/Mr Krabs.app" 3
  assert_out_has "schema 2"

  run "$LAUNCH" "$T/nope.app" 3
  assert_nonzero "a missing app"
  assert_out_has "NOT VERIFIED"
}

# Criterion (F12): verified only if the app is still running after the DB and the start line
# were seen — an app that dies right after logging is NOT VERIFIED.
test_an_app_that_dies_after_logging_is_not_verified() {
  mktmp
  mkdir "$T/ok" "$T/dies"
  fake_app "$T/ok" ok
  LAUNCH_TIMEOUT=10 run "$LAUNCH" "$T/ok/Mr Krabs.app" 3
  assert_code 0 "contrast: an app that stays up"
  fake_app "$T/dies" dies-after-log
  LAUNCH_TIMEOUT=10 run "$LAUNCH" "$T/dies/Mr Krabs.app" 3
  assert_nonzero "died after logging"
  assert_out_has "launch check: NOT VERIFIED — "
  assert_out_has "exited"
  assert_out_lacks "launch check: verified"
  assert_quit
}
