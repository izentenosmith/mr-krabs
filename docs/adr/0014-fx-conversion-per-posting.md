# ADR-0014 · Reports convert each posting at the latest rate on or before its date, then sum

**Status:** Accepted (2026-12-06, owner decision DEC-100 Q3 during M4). Supersedes M2/DEC-29 Q8
from M4 on.

## Context
M2 reports total the household's base currency only; postings in other currencies are left out
and counted per currency in `excluded` ("N movimientos en USD sin convertir"), DEC-29 Q8. M4 adds
exchange rates (`fx_rate`, manual and CSV) and must convert. Two questions decide every number:
*what* is converted (each posting, or period totals) and *with which rate* (the exact date, or the
latest known). USD has no rates on weekends and holidays; UF has one every day.

## Decision
- Every report converts **each posting once**, with the **latest rate on or before the posting's
  date** for its pair (the inverse pair if that is all there is), and rounds **half to even** to
  the base currency's minor units; then it sums as in M2. Roll-ups (FR-BU-08) and drill-downs stay
  exact: a parent is the sum of its converted children.
- `excluded` keeps its shape and now means **no rate on or before the date**; report DTOs gain
  `converted: {currency, count}[]` for the postings that were converted. The UI shows both
  (`pages/budget.md`, "Other currencies").
- Net worth converts each **balance** at its point's date with the same rule (DEC-103 Q9).
- A rate is "1 base = rate quote", a `rust_decimal` in `mrk-money` (ADR-0003); `convert` takes the
  rounding mode as a parameter, fixed to half-even in M4 (no setting).
- Budgets stay in the base currency.

## Alternatives
- **Convert period totals.** Fewer conversions, but a parent would no longer equal the sum of its
  children and drill-downs would not add up. Rejected.
- **Exact-date rates only.** Leaves every weekend USD purchase out. Rejected.
- **Today's rate for everything.** Restates the past every day. Rejected.

## Consequences
- ✅ Every M2 report includes other currencies, with exact roll-ups and a visible count of what
  was converted or left out.
- ✅ Adding a missing rate later changes only the postings on and after it.
- ❌ Report numbers change when F2 lands (converted instead of excluded): called out in its PR and
  the release notes.
- ❌ Per-posting conversion costs one rate lookup per non-base posting; rates are loaded once per
  report and searched in Rust (no SQL aggregation, ADR-0002).
- What would change our mind: a bank's statement rounding that differs from half-even (then the
  `RoundingMode` parameter becomes a setting, FR-CU-03), or a need for realised FX gains (then the
  FX legs of ADR-0011 need the `equity` split).
