# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/signing-mode.sh (REQ-902, DEC-901 Q2, Q-release-build-2).

MODE="$RELEASE_DIR/signing-mode.sh"
SECRETS="APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_P8"

# with_secrets <n>: runs signing-mode.sh with the first n secrets set to distinct dummy
# values and the rest set to "" (how GitHub passes a secret that does not exist).
with_secrets() {
  local n=$1 i=0 s args=""
  for s in $SECRETS; do
    i=$((i + 1))
    if [ $i -le "$n" ]; then args="$args $s=dummy-value-$i-xyzzy"; else args="$args $s="; fi
  done
  # shellcheck disable=SC2086
  run env -i PATH="$PATH" $args "$MODE"
}

# Criterion: no secrets → adhoc (unset and empty both count as absent).
test_no_secrets_is_adhoc() {
  run env -i PATH="$PATH" "$MODE"
  assert_code 0
  assert_eq "$OUT" "adhoc"
  with_secrets 0
  assert_code 0
  assert_eq "$OUT" "adhoc" "empty strings are absent"
}

# Criterion: all six → developer-id.
test_all_six_secrets_is_developer_id() {
  with_secrets 6
  assert_code 0
  assert_eq "$OUT" "developer-id"
  assert_out_lacks "xyzzy"
}

# Abuse case: a partial set fails, naming the missing secrets and never any value.
test_partial_secrets_fail_naming_only_the_missing() {
  for n in 1 3 5; do
    with_secrets "$n"
    assert_nonzero "$n of 6 secrets"
    assert_out_lacks "xyzzy"
    i=0
    for s in $SECRETS; do
      i=$((i + 1))
      if [ $i -gt "$n" ]; then assert_out_has "$s"; fi
    done
  done
  # Exactly the missing ones are named: with 5 set, only APPLE_API_KEY_P8 is named.
  with_secrets 5
  assert_out_has "APPLE_API_KEY_P8"
  assert_out_lacks "APPLE_CERTIFICATE"
  assert_out_lacks "APPLE_API_ISSUER"
}
