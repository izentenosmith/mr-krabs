#!/bin/bash
# Runs every test_* function of tools/release/tests/*.test.sh (or of the files given),
# each in its own subshell, and prints passed / failed / skipped counts.
# Usage: tools/release/tests/run.sh [file.test.sh ...]
set -u
here="$(cd "$(dirname "$0")" && pwd)"
[ $# -gt 0 ] || set -- "$here"/*.test.sh

passed=0 failed=0
failures=""
for file in "$@"; do
  # List the file's test functions without running anything else in it.
  tests="$(grep -oE '^test_[A-Za-z0-9_]+\(\)' "$file" | tr -d '()')"
  for t in $tests; do
    name="$(basename "$file")::$t"
    err="$(mktemp "${TMPDIR:-/tmp}/mrk-release-test-err.XXXXXX")"
    if (
      # shellcheck source=/dev/null
      . "$here/lib.sh"
      # shellcheck source=/dev/null
      . "$file"
      "$t"
    ) 2>"$err"; then
      passed=$((passed + 1))
      echo "ok   $name"
    else
      failed=$((failed + 1))
      failures="$failures $name"
      echo "FAIL $name"
      cat "$err"
    fi
    rm -f "$err"
  done
done

echo "release tooling tests: $passed passed / $failed failed / 0 skipped"
[ "$failed" = 0 ] || { echo "failed:$failures"; exit 1; }
