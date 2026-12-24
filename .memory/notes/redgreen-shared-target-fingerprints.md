---
name: redgreen-shared-target-fingerprints
description: a red/green check that shares one cargo target dir between base and head can run head against base's build
type: gotcha
source: session 2026-12-23 (M3 R1 redgreen run); reproduced 2026-12-24 with a one-crate workspace
verified: 2026-12-24
volatility: high
---

When a red/green script symlinks `target/` into a base worktree, cargo's mtime fingerprints can make
the head run reuse the base build (or the reverse), so "red on base, green on head" proves nothing.

**Symptom:** both sides compile instantly and report the same results.
**Avoid by:** give base its own target dir, or touch each changed crate's root source file
before each side's run so cargo rebuilds it.
