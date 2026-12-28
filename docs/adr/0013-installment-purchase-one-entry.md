# ADR-0013 · An installment purchase is one entry; budget mode attributes at report time

**Status:** Accepted (2026-12-06, owner decisions DEC-100 Q2 and DEC-102 Q5 during M4) · amended 2026-12-28, see [Amendment](#amendment-2026-12-28)

## Context
Chilean cards sell in *cuotas*: a purchase of 600.000 in 6 installments of 104.500. The bank owes
the store the full price on the purchase day, and the card's statement shows one installment per
month, sometimes with interest (n × installment > price). The household budgets either way: some
months they want the whole purchase in the month it was made, other plans spread it across the
installments. Schema v3 already has `installment_plan` (with its own `budget_mode`),
`installment` rows and the entry kind `installment_purchase`.

## Decision
- An installment purchase is **one** journal entry, `kind = installment_purchase`, linked to its
  `installment_plan`:
  - the card leg owes the full amount to be paid: −(n × installment);
  - the purchase category leg carries the price: +price;
  - when n × installment > price, a second category leg — a user-picked interest category,
    defaulting to the last one used — carries the interest: +(n × installment − price), which is
    never negative.
- The installment amount is typed from the bank's statement and the `installment` rows are that
  amount n times (DEC-102 Q5). `interest_rate` is display only. (How a bank's unequal
  installments — a rounding remainder on the first or last — are recorded is open with the M4
  nexus; until it is ruled, n × the typed amount is the rule.)
- The plan's own `budget_mode` (preset from the household's setting when the plan is created)
  decides how **reports** attribute the category legs: `at_purchase` on the purchase date;
  `per_installment` to each installment's due month, both legs spread over the installments (how
  each month's amount splits between the price leg and the interest leg is defined and tested in
  `report::flows` by the budget-mode slice, B1), the calendar on the purchase's day of the month
  clamped to the month. Calendar month totals equal matrix
  actuals in both modes. This is computed in `report::flows` (Rust); the ledger never changes
  with the mode.
- No migration.

## Alternatives
- **One entry per installment.** Each month's entry would match a statement line, but the card
  balance would not match the bank's (the bank owes the whole price on day one), and switching
  the budget mode would rewrite entries. Rejected.
- **Interest folded into the purchase category.** One leg fewer, but interest would be invisible
  in reports. Rejected.
- **Monthly interest entries.** Contradicts one entry per purchase. Rejected.

## Consequences
- ✅ The card's balance and "used" limit match the bank's from the purchase day; the ledger is the
  bank's truth and reports are the household's view of it.
- ✅ Changing the household default never touches existing plans or entries.
- ❌ Reports must look through `installment_plan` to place category amounts; every month-based
  report (matrix, cash flow, spending, calendar) goes through the same `report::flows` function.
- ❌ An installment purchase has no update path in M4; the UI opens it read-only and offers
  delete (undoable) and record again (DEC-109).
- What would change our mind: statement import (M5) needs per-installment ledger lines to
  reconcile, or the household asks to change a plan's mode after the fact (then a plan-level
  command, still not an entry rewrite).

## Amendment (2026-12-28)
- **Installments of different amounts** (Design/DEC-1015). This closes the question left open above: every installment stays at the typed amount. When the bank's first or last one differs by a rounding remainder, the plan's total differs from the bank's by that much. This is a known limit.
- **Statement import** (M5/DEC-502 Q6). It did not need ledger lines per installment. A statement line that is an installment of a recorded purchase is recognised and writes nothing, so one entry per purchase stands. The first installment of a purchase that isn't recorded creates that purchase, as one entry. For a later installment of one, the user chooses: record the installments that are left, or nothing, because the opening balance already has them.
