# ADR-0016 · Shared and settlement entries are household data for sync

**Status:** Accepted (2026-12-21, owner decision DEC-202 Q9 during M3; approved with
PR #79, DEC-219). Amends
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
- The **account leg's account** reaches the partner only when it is `shared_full`. A shared
  entry paid from a `private` or `shared_summary` account never arrives without a leg: how it
  arrives balanced with that account withheld is M7's design, bound by the invariant below. The
  partner shows "Pagó {A}" from `journal_entry.payer_member_id`, which needs no account.
- **A settlement's amount and direction reach the partner** whatever the two accounts'
  visibility: without them the partner's settle-up balance could never move. How M7 carries them
  when neither account is `shared_full` is M7's decision (an entry-level amount with the two
  members; never a leg with its account withheld, which the posting CHECK forbids), but this
  invariant binds it
  *(approved, DEC-219; DEC-201 Q4 left the mechanism to M7)*.
- Participant rows travel with the shared entries that reference them: the receiver needs them
  for the shares' foreign keys, so a friend's name (`external_participant.name`) reaches the
  partner's device *(approved, DEC-219)*.
- **Invariant (DEC-212): the receiving device never gets an unbalanced or dangling entry.** How M7
  meets it is M7's design: reimbursements (whose `settled_entry_id` the friends' shares
  reference), the legs of accounts that do not leave the device, and an entry's other references
  (`payee_id`, `recurring_rule_id`, `import_batch_id`, `installment_plan_id`, which may point at
  rows ADR-0012 keeps private) must each arrive whole, be summarised, or be withheld with what
  references them — never sent half, and never by leaking a private row. "Por cobrar" accounts
  are `shared_summary` (DEC-211): the partner gets their balance snapshots, never their
  postings.
- ADR-0012 still holds for every other row. Visibility is still decided at send time.
- No check between members on one Mac (DEC-201 Q4): privacy is what leaves a device (FR-PV-02).
- Amounts, descriptions, member and participant names are **never logged at `info`**, `warn` or
  `error` — only at `debug` or `trace`; errors carry member ids and participant ids, never names,
  and since an error message may carry an amount it is never logged at `info` or above either (DEC-202 Q9, docs/03) *(approved, DEC-219)*.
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
- ❌ A shared entry whose account leg is withheld cannot be stored as it is without breaking the
  invariant above: M7 must design a balanced representation on the receiver (a summary leg, or
  an entry-level amount with the payer) and every report must read it — deferred, forced when M7
  builds sending (DEC-212).
- ❌ Changing a shared entry's account between visibilities changes what was sent; the sender
  re-derives at send time (ADR-0012), so no earlier leg leaks, but the receiver may hold a leg it
  would no longer get. M7 decides whether to retract it.
- ❌ An account I enter for my partner on my Mac (DEC-201 Q4) is mine to send: its history
  stays on my Mac unless it is `shared_full`, so when the partner's Mac joins as that member (M8) it does not
  receive the history of "its own" account. M8 decides whether a joining member may claim the
  accounts it owns (forced when M8 builds joining).
- What would change our mind: a sync design in which the receiver filters (it must not).

## Amendment, 2026-12-28 (M7, DEC-704 Q4, DEC-712)
M7 settles what this ADR left open: how an entry arrives balanced with its account withheld.

- **A leg may travel with its account withheld.** It arrives as `leg = 'hidden'`: its amount and
  currency, no account, no status. This replaces "never a leg with its account withheld, which
  the posting CHECK forbids": the CHECK now allows that one form, and the entry-level amount is
  not needed. A settlement carries its amount and direction in its two legs, hidden or not.
- **Reimbursements and purchases in *cuotas*** arrive the same way; a plan arrives with no account.
- **The partner sees whose account it is** ("Cuenta de {nombre}"), never its id or name (DEC-713).
- **Who may change it:** `docs/05-sync.md`, "An entry with a hidden account".
- The invariant stands: the receiving device never gets an unbalanced or dangling entry.
