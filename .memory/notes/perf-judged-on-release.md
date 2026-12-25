---
name: perf-judged-on-release
description: performance is judged only on --release runs against an owner-recorded budget; debug wall-clock asserts flake
type: convention
source: PR #91, PR #92, PR #94 (M3 K1 F23/F25), M3/DEC-236, M3/DEC-249
verified: 2026-12-24
volatility: low
---

A performance finding counts only when measured with `--release` against a budget the owner
recorded (list page ≤ 1 s, M3/DEC-236). Never assert wall-clock time in the debug test suite: a
`took < 1s` assert in `crates/mr-krabs-core/tests/household_commands.rs` failed CI under load and was
removed (PR #92). Its 1 s bound was measured by a release bench whose numbers are in PR #94; the
bench itself is not in this repo. Example of a real finding: a correlated `EXISTS` on `entry_share`
by `member_id` cost seconds per Mío page at 20k entries until rewritten as an uncorrelated `IN`
(PR #91, `page_sql` in `crates/mrk-store/src/entries.rs`).
