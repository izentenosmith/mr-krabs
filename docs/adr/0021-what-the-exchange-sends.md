# ADR-0021 · The exchange sends current values with their stamps

**Status:** Accepted (2026-12-28, M7/DEC-703, DEC-718, DEC-724, DEC-725, DEC-729 to DEC-732). Amends [ADR-0008](0008-deterministic-ids-for-seeded-rows.md) for a Mac that joins.

## Context
Every change has been logged with its stamp since M1 ([ADR-0010](0010-change-log-from-m1.md)), and each field knows who set it last ([ADR-0005](0005-hlc-per-field-lww.md)). M7 had to decide what one Mac sends another. The log keeps old values, and rows that were private when they were logged or are private now, so sending it as it is would show what nobody meant to share. The other Mac's bytes can't be trusted either: a fault there must not damage the books here.

## Decision
- **Rows as they are now.** A batch carries every field with its value and the stamp that set it, or none when nobody ever changed it. Never a log entry, never an old value. It is JSON in a fixed order, whole numbers and text only, behind a format number.
- **A position is one stamp per device**: "I hold every change of that device up to here, or a later one of the same field". A hello and a receipt are a position. A batch says where it starts, how far it reaches, and what its sender holds. One that starts past what the receiver holds changes nothing, and the receipt asks again.
- **The catalogue goes whole, the rest in groups.** Every household, member, category and account row with something the peer lacks goes in every batch. Then come groups, oldest change first, up to 1,000 rows and 4 MiB: an entry with its postings and shares, a budget line, or a rate. A group is never split.
- **A Mac that joins gets the household's catalogue and seeds nothing** (DEC-725). Default rows have no logged change, so the first batch carries every catalogue row the household shares, changed or not.
- **Private changes are not mentioned**: not in the reach, not in what is left to send, not as a gap.
- **The sender decides what goes, and the receiver checks it again.** A batch that would change something this Mac keeps to itself, or that breaks a rule of the app, is refused whole and changes nothing. So is one from another schema version (it says which Mac to update), from another household, or with a stamp over 24 hours ahead. Ids of rows and devices are UUIDs.
- **What can't be merged yet is refused, never guessed.** The list is in [docs/05](../05-sync.md#what-is-refused-for-now).

## Alternatives
- **Send the log.** It carries old values and changes made while a row was private, and applying it needs every entry in order. Rejected.
- **Merge between schema versions.** Two people update two Macs; asking for the update is simpler than translating rows. Rejected.
- **Each Mac seeds the defaults when it joins** (ADR-0008). A default renamed before the join could hang from another parent on each Mac or stop the first batch, and an entry on a default account could not arrive. Replaced (DEC-725).

The design did not weigh this; it is written here for whoever reopens it:
- **Compare whole tables.** It needs no positions, but a deletion can't be told from a row that was never sent, and every exchange costs as much as the first.

## Consequences
- ✅ A batch can be repeated, late, lost or out of order, and two copies still end the same, except where docs/05 lists a case as refused or not handled yet. A third copy can get a change from either, once the cases listed in docs/05 under "Only with a third Mac" are closed. Until then at most two Macs may be paired.
- ✅ Nothing is sent because of what the log once said about it.
- ❌ **M8 must not use the exchange for real before slices 5, 6, 8 and 11 of M7 are merged** (DEC-731). Until then a refused batch stops that direction until the data changes.
- ❌ The partner can tell that a default account is missing, and so guess that it was made private before they joined (DEC-725).
- ❌ Shared and private changes take their stamps from one clock. When this Mac's clock runs ahead, the partner could work out how many private changes were made between two shared ones, never what they were (accepted, DEC-724).
- ❌ A paired Mac is trusted not to invent changes of a third one: a false stamp could tell that Mac that it lost changes and must pair again (accepted, DEC-724).
- ❌ One call may hold the app for up to 0.5 s in normal use, and up to 2 s while a Mac joins (accepted, DEC-732).
- What would change our mind: more than two Macs whose owners may see different things, or a household too large to read again for each batch.
