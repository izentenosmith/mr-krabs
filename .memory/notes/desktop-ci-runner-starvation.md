---
name: desktop-ci-runner-starvation
description: a `desktop` CI job cancelled with 0 steps got no macOS runner; that is not a test failure
type: gotcha
source: PR #83, #84, #85, #91 (M3, 2026-12); PR #99, PR #106 (X-112)
verified: 2026-12-24
volatility: high
---

A `desktop` job cancelled after 15 min with 0 steps run got no GitHub macOS runner. That is runner
starvation, not a failing test. Since PR #99 (2026-12-24) the job runs on `macos-26-intel`, because
the shortage is of arm64 runners, and `desktop-linux` compiles the shell beside it.

**Symptom:** `desktop` shows CANCELLED or QUEUED while `rust`, `frontend` and `guardrails` are green.
**Avoid by:** check the job's `steps` and `runner_name` before treating it as red, then follow
"When CI's `desktop` job gets no runner" in `docs/08-development.md`: rerun once, then ask the owner
(owner rule M3/DEC-231). It also has the same check to run on a Mac.
