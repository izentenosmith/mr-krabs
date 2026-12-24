# shellcheck shell=bash disable=SC2016,SC2034  # sourced by run.sh; literal $ patterns and shared OUT/CODE/T are intended
# Acceptance tests for tools/release/expected-schema.sh: the schema version a fresh launch
# must reach is the number of entries in mrk_store::MIGRATIONS.

SCHEMA="$RELEASE_DIR/expected-schema.sh"

# Criterion (edge): on this tree, the number of numbered migration files (each is registered); a fixture registry with a fourth entry gives 4, and a
# migration file that is not registered does not count.
test_counts_the_registered_migrations() {
  run "$SCHEMA"
  assert_code 0
  files="$(find "$REPO_ROOT/crates/mrk-store/migrations" -name '[0-9][0-9][0-9][0-9]_*.sql' | wc -l | tr -d ' ')"
  assert_eq "$OUT" "$files" "this tree registers every numbered migration"
  [ "$OUT" -ge 3 ] || fail "0001–0003 exist on dev"

  mktmp
  cat >"$T/lib.rs" <<'EOF'
/// Ordered, embedded, forward-only migrations. The index + 1 is the schema version.
pub const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init", include_str!("../migrations/0001_init.sql")),
    (
        "0002_ledger_legs_and_category_keys",
        include_str!("../migrations/0002_ledger_legs_and_category_keys.sql"),
    ),
    ("0003_x", include_str!("../migrations/0003_x.sql")),
    ("0004_y", include_str!("../migrations/0004_y.sql")),
];

#[cfg(test)]
mod tests {
    const OTHER: &str = include_str!("../migrations/0001_init.sql");
}
EOF
  run "$SCHEMA" "$T/lib.rs"
  assert_code 0
  assert_eq "$OUT" "4" "only entries inside MIGRATIONS count"

  printf 'pub const NOTHING: u8 = 0;\n' >"$T/empty.rs"
  run "$SCHEMA" "$T/empty.rs"
  assert_nonzero "no MIGRATIONS registry"
}
