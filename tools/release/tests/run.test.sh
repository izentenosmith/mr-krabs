# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/tests/run.sh itself (ledger F15): every test_* function
# runs however it is declared, a file with none fails, and the counts are what ran.

RUNNER="$RELEASE_DIR/tests/run.sh"

test_runner_finds_every_declaration_style() {
  mktmp
  cat >"$T/styles.test.sh" <<'T'
test_plain() { :; }
test_spaced () { :; }
function test_keyword { :; }
function test_keyword_parens() { false; }
  test_indented() { :; }
helper_not_a_test() { false; }
T
  run "$RUNNER" "$T/styles.test.sh"
  assert_nonzero "one of them fails"
  assert_out_has "4 passed / 1 failed / 0 skipped"
  assert_out_has "FAIL styles.test.sh::test_keyword_parens"
  assert_out_lacks "helper_not_a_test"
}

test_runner_fails_a_file_without_tests() {
  mktmp
  printf 'helper() { :; }\n' >"$T/empty.test.sh"
  printf 'test_ok() { :; }\n' >"$T/ok.test.sh"
  run "$RUNNER" "$T/ok.test.sh"
  assert_code 0 "contrast: a file with a passing test"
  assert_out_has "1 passed / 0 failed / 0 skipped"
  run "$RUNNER" "$T/ok.test.sh" "$T/empty.test.sh"
  assert_nonzero "a file without tests"
  assert_out_has "empty.test.sh: no test_* functions"
}

# Edge case (F28): a test file that does not parse fails as a file, instead of silently
# running only the functions defined before the error.
test_runner_fails_a_file_that_does_not_parse() {
  mktmp
  printf '%s\n' 'test_a() { :; }' 'case x in' 'test_b() { false; }' >"$T/broken.test.sh"
  printf 'test_ok() { :; }\n' >"$T/ok.test.sh"
  run "$RUNNER" "$T/ok.test.sh" "$T/broken.test.sh"
  assert_nonzero "a file with a syntax error"
  assert_out_has "FAIL broken.test.sh: does not parse"
  assert_out_has "1 passed / 1 failed / 0 skipped"
  assert_out_lacks "broken.test.sh::test_a"
}

# A failing test's stderr is repeated after the counts, so the last lines of a run name the
# cause (a flake seen only through `tail` must still say why it failed).
test_runner_repeats_failure_output_after_the_counts() {
  mktmp
  printf '%s\n' 'test_ok() { :; }' 'test_bad() { echo "why it failed: 42" >&2; false; }' >"$T/f.test.sh"
  printf 'test_ok() { echo "noise from a pass" >&2; }\n' >"$T/ok.test.sh"
  run "$RUNNER" "$T/ok.test.sh"
  assert_code 0 "contrast: a passing run"
  assert_out_lacks "--- failures ---"
  run "$RUNNER" "$T/f.test.sh"
  assert_nonzero "one test fails"
  local tail_part
  tail_part="$(printf '%s\n' "$OUT" | sed -n '/^--- failures ---$/,$p')"
  case "$tail_part" in
    *"FAIL f.test.sh::test_bad"*"why it failed: 42"*"1 passed / 1 failed / 0 skipped"*) ;;
    *) fail "the failure's stderr is not repeated before the counts line: [$tail_part]" ;;
  esac
}

# Criterion (DEC-929): with no arguments the runner runs every file, portable and Mac-only.
test_runner_without_arguments_runs_both_groups() {
  mktmp
  mkdir -p "$T/tests/macos"
  cp "$RUNNER" "$RELEASE_DIR/tests/lib.sh" "$T/tests/"
  printf 'test_a() { :; }\n' >"$T/tests/portable.test.sh"
  printf 'test_b() { :; }\n' >"$T/tests/macos/mac.test.sh"
  run "$T/tests/run.sh"
  assert_code 0
  assert_out_has "ok   portable.test.sh::test_a"
  assert_out_has "ok   mac.test.sh::test_b"
  assert_out_has "2 passed / 0 failed / 0 skipped"
}
