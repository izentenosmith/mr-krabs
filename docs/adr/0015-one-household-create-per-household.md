# ADR-0015 · One `household_create` per household; later devices join and link to an existing member

**Status:** Proposed (2026-12-21, owner decision DEC-200 Q1 during M3; written by the M3 docs
slice D0, *(proposed, DEC-203)* until the owner approves the docs PR).

## Context
M3 adds the second member of a household (FR-HH-01, FR-HH-02) before devices can pair (M7 sync,
M8 pairing). Today `household_create` inserts the household, the first member ("me") and links
this device to that member; `app_bootstrap` returns `members` and `me`. The partner has to exist
on my Mac to share expenses with, be named on settle-up and own personal accounts (DEC-201 Q4),
long before their own Mac can join. Two ways were open: the partner is a member added on my
device with no device of their own, or each Mac creates its own household and the two are merged
at pairing.

## Decision
- A household is created **once**, by the first device's `household_create`. Every later device
  **joins** that household (at M8 pairing) and **links itself to an existing member**; it never
  calls `household_create`.
- On one Mac, the partner is added with `member_add {displayName, color}` while the household has
  one member: exactly two members, no device linked to the second until M8. A third member is
  `CONFLICT` (DEC-203 Q11.5). Names and colours are editable (`member_update`); members are not
  deleted in M3.
- "Me" on a device is the member that device is linked to (`device.member_id`). Personal budget
  lines, the Mío lens and "(tú)" in the UI follow it.
- Member colours are the two design-system tokens `member-a` / `member-b` (`member_a` /
  `member_b` on the wire), never stored hex.

## Alternatives
- **Per-device households merged at pairing.** Each Mac starts its own household and M7/M8 merge
  two household ids, member rows and every row that references them. Rejected: the merge is the
  most expensive and error-prone part of sync to build, and it buys nothing a single household id
  doesn't.
- **No partner member before M8.** Rejected: M3's sharing, settle-up and the partner's personal
  accounts all need the partner as a member now.

## Consequences
- ✅ One household id for life: M7 replicates rows; it never merges households.
- ✅ M3 can share, settle and attribute with a partner who has no Mac yet.
- ❌ M8 pairing must offer "join this household as {member}" and refuse a device that already
  created its own household with data (or offer to discard it) — deferred behind
  `device.member_id`, forced by M8.
- ❌ Until M8, the partner's personal accounts on my Mac are entered by me (DEC-201 Q4); privacy is
  what leaves a device (FR-PV-02, ADR-0016), not who may type on it.
- What would change our mind: a requirement for a member to exist in two households.
