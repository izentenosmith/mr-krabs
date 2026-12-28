#!/bin/bash
# Runs every test_* function of the files given, or of every test file: the portable ones in
# this folder (CI: package.yml, on Linux) and the Mac-only ones in macos/ (CI: macos-bundle.yml),
# each in its own subshell, and prints passed / failed / skipped counts.
# Usage: tools/release/tests/run.sh [file.test.sh ...]
set -u
here="$(cd "$(dirname "$0")" && pwd)"
[ $# -gt 0 ] || set -- "$here"/*.test.sh "$here"/macos/*.test.sh

passed=0 failed=0
failures=""
# Each failure's stderr, repeated after the counts so a run read through `tail` shows why.
details="$(mktemp "${TMPDIR:-/tmp}/mrk-release-test-details.XXXXXX")"
trap 'rm -f "$details"' EXIT
for file in "$@"; do
  # A file that does not parse would only define the functions before the error.
  if ! bash -n "$file" 2>/dev/null; then
    failed=$((failed + 1))
    failures="$failures $(basename "$file")"
    echo "FAIL $(basename "$file"): does not parse" | tee -a "$details"
    bash -n "$file" 2>&1 | sed 's/^/    /' | tee -a "$details"
    continue
  fi
  # The file's test functions, however declared: source it (with lib.sh) in a subshell and
  # list the test_* functions it defines that lib.sh does not.
  tests="$(
    # shellcheck source=/dev/null
    . "$here/lib.sh" >/dev/null 2>&1
    before="$(declare -F | awk '{ print $3 }')"
    # shellcheck source=/dev/null
    . "$file" >/dev/null 2>&1
    declare -F | awk '{ print $3 }' | grep '^test_' | grep -vxF "$before"
  )"
  if [ -z "$tests" ]; then
    failed=$((failed + 1))
    failures="$failures $(basename "$file")"
    echo "FAIL $(basename "$file"): no test_* functions" | tee -a "$details"
    continue
  fi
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
      { echo "FAIL $name"; cat "$err"; } >>"$details"
    fi
    rm -f "$err"
  done
done

if [ "$failed" != 0 ]; then
  echo "--- failures ---"
  cat "$details"
fi
echo "release tooling tests: $passed passed / $failed failed / 0 skipped"
[ "$failed" = 0 ] || { echo "failed:$failures"; exit 1; }
