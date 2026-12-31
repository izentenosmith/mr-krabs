# Design: conflicts listed and resolved through commands

**Status:** resolved
**Solving:** A sync keeps the version that lost in a conflict, but no command shows it or lets a person choose. Core has `open_conflicts` and `answer_conflict` for entries only, with raw versions and nothing ready to show.
**Why now:** The Conflictos page (slice 9) and the kinds of slices 8 and 10 build on these commands.
**Done looks like:** Each kind of conflict that exists is listed ready to show and resolved by one call; after an exchange it is closed on both copies and both are equal (REQ-715).
**Calibration:** medium — two commands inside the existing command structure, but a contract that three slices read, and money behind it
**Questions:** ~10 to resolve (scope, contract, failure modes, security, data model) — 10 resolved (two of them unconfirmed), 2 deferred. One more than estimated: a choice that only looks possible from the other Mac

## Decisions
- **Contract — which commands:** `sync_conflicts` and `sync_conflict_resolve`, one or several per call — conflictos.md "Data", docs/04. [inferred]
- **Contract — order and count:** Rust orders the list (money, edited and deleted, duplicates, names, loops; newest first in each) and counts it — conflictos.md, DEC-714. [inferred]
- **Failure — answered about something that changed:** each answer carries an opaque token of what the list showed; when it differs now, that one is left alone and counted — conflictos.md, N-730, and the token `import_undo_preview` already uses. Rejected: the stamp of the version in force, which misses a new description. [inferred]
- **Failure — both Macs answer apart:** the later answer holds, with no new conflict — DEC-714, ADR 0024. [inferred]
- **Data model — nothing new stored:** slice 6's table holds it all; no migration, no ADR so far. [inferred]
- **Security — who may choose:** a Mac that doesn't see an account of either version may only keep what is in force — DEC-706 Q8, DEC-717. Core enforces it, in the list and again on resolving. [inferred]
- **Contract — its shape:** the same outside for every kind, a typed content per kind, and two choices, `keep` and `change` — N-737. Rejected: generic rows for all (duplicates and loops don't fit); two commands per kind (the page would order and count).
- **Scope — a version that no Mac can use:** not listed and not counted; open in the data, listed again if it can be used — N-738 (DEC-717). One stopped by a friend's repayment stays listed. Rejected: a card with one button.
- **Scope — a rule, saved format or recurring item edited and deleted (X-709):** no kind for it — Q-conflict-commands-1, option A, unconfirmed. Rejected: a new kind.
- **Failure — the other Mac can't use it either, and this one can't know:** listed with "only {member}" and `keep` — Q-conflict-commands-4, option A, unconfirmed.
- **Contract — the count:** comes with the list, no command of its own — one source for page and sidebar. [default] — unconfirmed (D1)
- **Failure — several answers:** each is its own transaction — answering is repeatable and each stands alone. [default] — unconfirmed (D2)
- **Contract — when:** day and hour in this Mac's zone, the month's name from the page — N-737 (D3).
- **Failure — a change by a device this Mac doesn't know:** no name — [default] — unconfirmed (D4)
- **Contract — cuotas and repaid shares:** sent as data now, though their texts are still with the owner — [default] — unconfirmed (D5)

## Security
- A conflict is listed only when this Mac may have everything it shows; otherwise it is in no list and no count, and resolving it by id answers the same as an id that doesn't exist.
- A hidden account is only "of {member}"; two hidden accounts are equal, and a conflict with no other difference isn't listed (DEC-719).
- Amounts, names and descriptions reach no log at info or above, and no error message.
- A choice that can't be made is refused by core whatever the page sends: fails closed.

## Operability
- Backwards-compatibility: two new commands, added only. Migration and rollout: none.
- Observability: the usual command line, with the number of rows written.

## Decomposition
- N/A — one increment

## Deferred
- The kinds of slices 8 and 10 — behind the contract of Q-conflict-commands-3; forced by those slices
- The texts for a deletion that lost, a friend's share and cuotas — with the owner (Q-entry-merge-3); they change the page, not these fields

## N/A
- Scale — a handful of conflicts of entries; slice 10's pairs are to be measured there

## Records
- none: the contract is recorded in docs/04, and N-737 and N-738 give the reasons
