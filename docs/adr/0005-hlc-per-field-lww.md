# ADR-0005 · HLC + per-field LWW change log

**Status:** Accepted · amended 2026-12-27 (DEC-553), see [Amendment](#amendment-2026-12-27) · amended by [ADR-0024](0024-the-money-of-an-entry-is-one-value.md): the money of an entry merges whole, never field by field

## Context
Both partners edit offline. We need deterministic convergence without a server and with good auditability.

## Decision
- Hybrid Logical Clocks order all changes; ties broken by device ID.
- Every mutation appends to an append-only `change_log` in the same SQL transaction; per-field clocks implement last-writer-wins per field.
- Soft deletes (tombstones); domain-level invariants re-checked after merge, producing user-visible conflicts when meaning is at stake (unbalanced entry, edit vs delete, reconciled edits, duplicates).
- Derived values are never synced.

## Alternatives
- Full CRDT library (Automerge/Yrs): strong guarantees but opaque storage and poor fit for relational queries and accounting invariants.
- Row-level LWW: simpler but loses concurrent edits of different fields.

## Consequences
- ✅ Simple to reason about, relational data stays queryable, full audit trail for free.
- ❌ Requires careful grouping of entry + postings; covered by simulation property tests.

## Amendment (2026-12-27)
A stamp's counter goes up to 65,535, so one millisecond holds 65,536 changes. With the Mac's clock behind the last change, the millisecond doesn't move, so one large command, such as an import of 20,000 shared rows, filled the counter and failed whole (X-537).

When the counter is full, the stamp goes to the next millisecond with the counter at 0. This holds for a local change and for one received (DEC-553).

- ✅ No import, undo or sync fails for this. Stamps stay strictly increasing, and stored ones stay valid.
- ❌ Stamps may run a few milliseconds ahead of the clock. The other Mac accepts up to 24 hours, so it doesn't notice.
