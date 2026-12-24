---
name: desktop-ci-runner-starvation
description: the macOS `desktop` CI job is often cancelled with no runner; that is not a test failure
type: gotcha
source: PR #83, #84, #85, #91 (M3, 2026-12)
verified: 2026-12-24
volatility: high
---

The `desktop` job (macos-latest) is often cancelled after ~15 min, or sits queued, with no runner
assigned and 0 steps run. That is GitHub runner starvation, not a failing test.

**Symptom:** `desktop` shows CANCELLED or QUEUED while `rust`, `frontend` and `guardrails` are green.
**Avoid by:** check the job's `steps` and `runner_name` before treating it as red; rerun once, then
ask the owner whether to merge with desktop not verified (owner rule M3/DEC-231).
