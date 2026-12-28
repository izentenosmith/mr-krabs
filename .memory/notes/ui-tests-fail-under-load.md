---
name: ui-tests-fail-under-load
description: a batch of UI test failures in a full run on a busy Mac may be load, not the change; rerun alone first
type: gotcha
source: PR #97 (X-117, 2026-12-24); PR #114 (2026-12-24); PR #132 (2026-12-28); apps/desktop/src/acceptance/harness.tsx::afterTurns
verified: 2026-12-28
volatility: high
---

Full frontend runs have failed while other work loaded the Mac: 6 failures in PR #114, in suites it
didn't touch, and 30 in PR #132. Both passed in a later run. One known cause: `findBy*` and `waitFor`
race the app against a 1 s wall clock, which a stalled test worker loses (X-117, PR #97).

**Symptom:** several unrelated UI tests fail in a full run while other builds or suites run.
**Avoid by:** run the suite again with nothing else heavy running before treating it as red. For one
test that loses to the clock, wait with `afterTurns` (`apps/desktop/src/acceptance/harness.tsx`),
which counts event-loop turns; first rule out a real race, as X-114 was (PR #97).

> unverified (2026-12-28): the cause in PR #114 and PR #132; the failing tests' errors would settle it.
