# ADR-0016 · Shared and settlement entries are household data for sync

**Status:** Proposed (2026-12-21, owner decision DEC-202 Q9 during M3; written by the M3 docs
slice D0, *(proposed, DEC-203)* until the owner approves the docs PR). Amends
[ADR-0012](0012-sync-visibility-decided-at-send-time.md) for shared and settlement entries.

## Context
ADR-0012 has the M7 sender re-derive visibility at send time and never send postings or entries
of `private` or `shared_summary` accounts. M3 lets an expense paid from a **personal** account be
shared with the partner (DEC-200 Q2), and records settlements between the two members' personal
accounts (DEC-201 Q4). Under ADR-0012 alone a shared expense paid from a private card would never
reach the partner's device, so the partner's Mío and Hogar totals and settle-up would differ from
mine. Refusing to share from private or summary accounts was the other option; it pushes users to
over-share whole accounts to split one dinner.

## Decision
- A **shared entry** (an expense with `entry_share` rows) and a **settlement** (`kind =
  settlement`) are **household data**: the M7 sender sends the entry, its category legs and its
  shares (members and external participants) whatever the paying account's visibility.
- The **account leg** is sent only when its account is `shared_full`. Otherwise the partner's
  device receives the entry without that leg and shows "Pagó {A}" with no account — the payer is
  `journal_entry.payer_member_id`, not the account.
- **A settlement's amount and direction reach the partner** whatever the two accounts'
  visibility: without them the partner's settle-up balance could never move. How M7 carries them
  when neither account is `shared_full` is M7's decision (an entry-level amount with the two
  members; never a leg with its account withheld, which the posting CHECK forbids), but this
  invariant binds it
  *(proposed, DEC-203; DEC-201 Q4 left the mechanism to M7)*.
- Participant rows travel with the shared entries that reference them: the receiver needs them
  for the shares' foreign keys, so a friend's name (`external_participant.name`) reaches the
  partner's device. The payee row a household entry references is sent with it, so
  `journal_entry.payee_id` resolves on the receiver (foreign keys are on) *(proposed, DEC-203)*.
- A reimbursement's **entry row** is household data and is sent, so the `settled_entry_id` of the
  shares it closes resolves; its legs follow the same rule as any entry ("Por cobrar" is always
  `private`, docs/03, so that leg never leaves; the receiving account's leg only when
  `shared_full`) *(proposed, DEC-203)*.
- ADR-0012 still holds for every other row. Visibility is still decided at send time.
- No check between members on one Mac (DEC-201 Q4): privacy is what leaves a device (FR-PV-02).
- Amounts, descriptions, member and participant names are **never logged at `info`** or any
  level above `debug`; errors carry member ids and participant ids, never names, and since an
  error message may carry an amount it is never logged at `info` or above either (DEC-202 Q9, docs/03) *(proposed, DEC-203)*.
- M7 builds this; M3 only records it.

## Alternatives
- **Refuse sharing from `private` / `shared_summary` accounts.** Simple for sync, but a user who
  wants to split one restaurant bill must expose the whole card. Rejected.
- **Send the whole entry, account leg included.** Leaks a private account's id, name and balance
  trail to the partner. Rejected (FR-PV-02).

## Consequences
- ✅ Both devices compute the same shares and lenses from the same shared entries, and the same
  settle-up once M7 carries each settlement's amount and direction (Decision above).
- ✅ A private card stays private: the partner sees the shared expense, never the card.
- ❌ An entry may arrive on the partner's device unbalanced by design (its account leg withheld);
  M7's receiver and every report must accept "account leg absent, payer known" for shared and
  settlement entries — M7 must specify how such entries are stored (deferred, forced when M7
  builds sending).
- ❌ Changing a shared entry's account between visibilities changes what was sent; the sender
  re-derives at send time (ADR-0012), so no earlier leg leaks, but the receiver may hold a leg it
  would no longer get. M7 decides whether to retract it.
- ❌ An account I enter for my partner on my Mac (DEC-201 Q4) is mine to send: its history
  stays on my Mac unless it is `shared_full`, so when the partner's Mac joins as that member (M8) it does not
  receive the history of "its own" account. M8 decides whether a joining member may claim the
  accounts it owns (forced when M8 builds joining).
- What would change our mind: a sync design in which the receiver filters (it must not).
