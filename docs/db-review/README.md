# Schema review of 2026-11-22

The audit, redesign and proposal of the database before M1. The owner accepted it, and migration 0002 built it. It explains why the schema looks as it does. It is **historical**: its counts, findings and diagrams describe the schema of that day.

| Path | Kept current? |
|---|---|
| `analysis/` | No: the audit of `0001_init.sql` |
| `design/design.md`, `proposal/proposal.md` | No: the accepted design and the plan |
| `diagrams/` | No: they show tables that later migrations dropped, such as `payee_rule`, and lack those of M5 |
| `design/schema.sql` | **Yes**: the schema after the latest migration, compared with the migrations by a test in `mrk-store` |
| `design/schema-planned.sql`, `design/negative-tests.sql` | **Yes**: what is still to be built, and the writes the schema must refuse |

For the schema as it is, read [docs/03](../03-data-model.md).
