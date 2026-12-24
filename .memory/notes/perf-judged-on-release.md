---
name: perf-judged-on-release
description: performance is judged only on --release runs against an owner-recorded budget; debug wall-clock asserts flake
type: convention
source: PR #91, PR #92 (M3 K1 F23/F25), M3/DEC-236, M3/DEC-249
verified: 2026-12-24
volatility: low
---

A performance finding counts only when measured with `--release` against a budget the owner
recorded (list page ≤ 1 s, M3/DEC-236). Never assert wall-clock time in the debug test suite: a
`took < 1s` assert in `crates/mr-krabs-core/tests/household_commands.rs` failed CI under load and was
moved to a release bench (PR #92). Example of a real finding: a correlated `EXISTS` on `entry_share`
by `member_id` cost seconds per Mío page at 20k entries until rewritten (PR #91).
