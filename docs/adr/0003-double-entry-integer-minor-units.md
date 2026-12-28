# ADR-0003 · Double-entry ledger with integer minor units

**Status:** Accepted · amended 2026-12-28, see [Amendment](#amendment-2026-12-28)

## Context
Transfers must not double-count spending; credit-card payments, savings and settlements are movements, not expenses. Floating point is unacceptable for money.

## Decision
- Each transaction is a journal entry with postings that sum to zero per currency; categories are nominal accounts.
- Amounts are `i64` minor units with a currency code; currency metadata defines minor units (CLP 0, USD 2, CLF/UF 4). FX rates and interest use `rust_decimal` with explicit rounding.
- Splits and installment schedules use largest-remainder allocation so parts always sum exactly to the total.

## Consequences
- ✅ Transfers/settlements/savings are naturally excluded from expenses; balances are always explainable.
- ✅ Cross-currency movements record both sides explicitly.
- ❌ Slightly more complex writes; hidden behind `NewTxInput` variants (expense/income/transfer/split).

## Amendment (2026-12-28)
The variants of `NewTxInput` are now `expense`, `income`, `transfer`, `installment_purchase`, `fx_exchange` and `refund`. Sharing an expense is its `split` field, not a variant. An expense or an income has one category; splitting it across several is planned for after v1 (Design/DEC-1013).
