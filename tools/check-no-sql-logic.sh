#!/usr/bin/env bash
# Fails if SQL business logic constructs appear in migrations or Rust SQL strings.
set -euo pipefail
pattern='CREATE[[:space:]]+(TEMP[[:space:]]+|TEMPORARY[[:space:]]+)?(TRIGGER|VIEW)|PROCEDURE|create_(scalar_)?function|create_aggregate_function'
# The one exemption (DEC-915): B1's acceptance tests forge a backup holding a trigger and a
# view to prove that a restore refuses it (ADR-0002, finding F1). Nothing else is skipped.
exempt='^apps/devserver/src/backup_acceptance\.rs:'
hits=$(grep -RInE --include='*.sql' --include='*.rs' "$pattern" crates apps 2>/dev/null | grep -vE "$exempt" || true)
if [ -n "$hits" ]; then
  echo "$hits"
  echo "❌ SQL logic constructs are banned (see docs/adr/0002)." >&2
  exit 1
fi
echo "✅ No SQL triggers/views/procedures/UDFs found."
