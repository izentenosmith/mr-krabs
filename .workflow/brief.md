# Build Plan: conflicts listed and resolved through commands (M7 slice 7)

**Status:** approved — the owner, DEC-798
**Design:** .workflow/designs/20261230-2039-conflict-commands.md
**Category:** enhancement
**Summary:** Two commands list the open conflicts ready to show and resolve one or several, and a resolution reaches the other Mac (REQ-715). The Conflictos page and the conflicts of slices 8 and 10 build on them.

**Current behavior:**
With slice 6, core finds the open conflicts of entries and answers one, but gives raw versions: ids, amounts in minor units, a device and a time. No command exposes them. An answer isn't told what the person saw, and every refusal is the same `CONFLICT`.

**Desired behavior:**
`sync_conflicts` answers the conflicts this Mac lists, in the page's order, and their count. Each has an id, a token of what is shown, its two choices and a content typed by kind. The two kinds here are the money of an entry, and an entry edited on one Mac and deleted on the other (either side may be the deletion).

The content says, for each version, whose it is, the day and the hour, and the rows to compare. Every row has its values ready to show and whether they differ; the ones that differ come first. A row that a version doesn't have is empty there. Against a deletion no row differs.

The choices are `keep` (what holds now stays) and `change` (the other version). `keep` is always possible. `change` is possible, or only the other member can make it, or a friend's repayment stops it.

Not listed and not counted: a conflict whose two versions show no difference on this Mac, and one whose other version can be used on no Mac (N-738). It stays open in the data and is listed again if that changes.

`sync_conflict_resolve` takes a list of id, token and choice. In the order given, each one is read again and then resolved, or left alone and counted: already resolved, changed since it was shown, or not possible. An answer is an ordinary change, so it reaches the other Mac at the next exchange. Of two different answers the later one holds.

Security trigger: fired. The rows come from another Mac, and some accounts are private. Its criteria are marked below.

**Key interfaces (test seams):**
- `sync_conflicts` `{}` → the count and the list. The names of the fields are settled here and in docs/04, for slice 9.
- `sync_conflict_resolve` `{ input: { answers: [{ id, token, choice }] } }` → four counts: `resolved`, `alreadyResolved`, `changed`, `notPossible`. Unknown keys are refused.
- The conflict on the wire: the same outside for every kind, and a content that is a tagged union. Slices 8 and 10 add a variant, never a command or a field outside it (N-737).
- The state of a choice, tagged: `available`; `onlyOther` with the member; `repaidByFriend` with the friend's name.
- A row: which field it is (type, amount, account, from, to, shares, category, date, description, note, installments), the value in each version, and whether they differ. Values are typed: money as `MoneyDto`; an account by name, or hidden with its member; a share with its person, amount and whether it was repaid.
- Existing seams it stands on: slice 6's open conflicts and its answer, and what X-756 adds there (why a version can't be used, without writing; who made the version in force, and when). This slice changes none of them.
- `packages/api-client` — both methods and their types; the desktop shell and the devserver expose the same names.

**Acceptance criteria** (ordered — first is the tracer-bullet candidate, each one a single red→green slice):
- [ ] Tracer bullet (REQ-715): an amount changed on both Macs is listed on both with the two versions; `change` on one, and after an exchange the list is empty on both and every replicated table is equal
- [ ] `keep` on a money conflict changes no value of the entry, and after an exchange it is closed on both copies
- [ ] An entry deleted on one Mac and edited on the other is listed as deleted in force; `change` brings it back with that edit on both Macs, and `keep` leaves it deleted on both
- [ ] A deletion that lost to a restore is listed with the entry in force and the deletion as the other version; `change` deletes the entry on both Macs
- [ ] Each version says which member made it, and the day and hour in this Mac's time zone, across a change of day and of summer time
- [ ] Every amount is a `MoneyDto` with the sign the transaction list gives it, and each row says whether it differs, those that differ first
- [ ] Two versions of different types list the type first and the rows of both; one that a version doesn't have is empty there, and the category is a row only when the two types don't use the same categories
- [ ] The shares are a row only when a version is shared, with one value per person, friends included, and which ones a friend has repaid
- [ ] The list has the money of entries first and then edited against deleted, the newest first in each, and the count is the length of the list
- [ ] Each person's lost version is a conflict of its own; answering one leaves the other listed, against what is then in force
- [ ] One call resolves several and answers how many it resolved, how many were already resolved, how many had changed and how many weren't possible; the ones it leaves alone write nothing
- [ ] Different answers on the two Macs before an exchange end with the later one on both, and the list empty on both
- [ ] Edge case: anything the list showed of a conflict that has changed since, its description or the amount in force included, counts it as changed and writes nothing; the next list has a new token
- [ ] Edge case: a change to the entry that its conflict doesn't show leaves the token as it was, and the answer is accepted
- [ ] Edge case: two conflicts of one entry answered in one call: the first is resolved and the second counts as changed
- [ ] Edge case: a conflict answered on the other Mac, or an id that never existed, counts as already resolved
- [ ] Edge case: an empty list of answers, the same id twice, an id that isn't a UUID, a choice that doesn't exist or an unknown key is `VALIDATION`, and nothing is written
- [ ] Edge case: a version stopped by a friend's repayment is listed with that friend's name and only `keep`; once the repayment is deleted, `change` is possible
- [ ] Edge case: a version whose account is gone, or now has another owner or currency, is in no list and no count while it can't be used, and is listed again when it can (N-738)
- [ ] Edge case: a change made by a device this Mac doesn't know has no member, only its day and hour
- [ ] Edge case: with no conflicts, and before the household exists, the list is empty and the count is 0
- [ ] Edge case: a storage failure halfway through several answers leaves the earlier ones resolved, the failing one untouched, and the error is `INTERNAL`
- [ ] Authorisation: `change` — allowed on a Mac that sees every account of both versions; on one that doesn't, the list says that only the other member can, and resolving it anyway counts it as not possible and writes nothing. `keep` is allowed on both, and closes it on both (X-755)
- [ ] Abuse case: a private account is never named: where this Mac can't see it, the row says only whose it is, two of them count as equal, and a conflict with no other difference is in no list and no count
- [ ] Abuse case: a conflict in which each member moved the entry to a private account of their own is in no list and no count, on either Mac
- [ ] Abuse case: resolving by id a conflict that this Mac doesn't list answers exactly as an id that never existed
- [ ] Abuse case: no name, description or amount of a conflict appears in a log line at info or above, or in an error message
- [ ] The wire form of each kind and of the four counts is fixed by snapshots, both commands dispatch, and the generated bindings are current

**Test seams & prior art:**
- `App` through two file-backed databases, as `crates/mr-krabs-core/tests/entry_merge.rs` and `tests/sync_exchange/mac.rs` (`couple`, `sync`, `offer`); its log capture for the log criterion.
- `dispatch` for the wire form: the catalogue tests in `commands.rs`, `tests/hidden_accounts.rs` for hidden accounts.
- `import_undo` and `rules_apply` for a token of what was shown, and for the counts of what was left alone.
- `packages/api-client/src/commands.test.ts` for the client's calls.

**Parallel tracks:** none — both commands build on one reading of a conflict, and every criterion goes through it.

**Deferred by design** (constraints, not work — carried from architect-deep-dive):
- The kinds of slices 8 (names, loops) and 10 (duplicates) — deferred behind the typed content and the two choices; forced by those slices. They also prove REQ-715 for their own kinds.
- The page's texts for a deletion that lost, a friend's share, a repayment and cuotas — deferred behind typed fields; forced by slice 9.

**Decisions on record** (the ADRs architect-deep-dive wrote or cited — omit when there are none):
- docs/adr/0024-the-money-of-an-entry-is-one-value.md — only an answer closes a conflict, and the later of two holds; binding on this build. It comes with slice 6
- docs/adr/0002-logic-in-rust-sqlite-as-storage.md — the page compares, adds and decides nothing
- docs/adr/0016-shared-and-settlement-entries-are-household-data.md — what each person may see of a shared entry

**Out of scope:**
- The Conflictos page, the sidebar item, any text in the catalogues and any event that tells of a new conflict (slice 9, M8)
- Raising conflicts, merging, and what is sent to whom (slices 5 and 6); any change to `crates/mrk-sync/src/engine.rs`
- A conflict for a rule, a saved format or a recurring item edited on one Mac and deleted on the other (Q-conflict-commands-1)
- The words of an entry the partner no longer sees (DEC-773): their conflict isn't built yet
- Undoing an answer (DEC-714)

**Ship checklist** (what no acceptance test can prove — rollout, compatibility, observability; tdd ticks what the build delivers, tyr-verdict reports what is still open):
- [ ] Rollout: product code starts only when sync-visibility's PR 1 and slice 6's part A, with X-755 and X-756, are on dev. No migration
- [ ] Rollback: revert the PR; it stores nothing of its own
- [ ] Shared files: `api.rs`, `commands.rs`, `bindings.ts` and the desktop shell's `lib.rs` only gain lines; the nexus is told before the PR
- [ ] Docs: docs/04's row for the two commands, with the counts, the choices and the token

**Base:** — (filled in by tdd before its first slice: the commit the change is measured against)

**Acceptance tests** (stage 3 — tdd is done when these pass):
- **Command:** `cargo test -p mr-krabs-core --test conflict_commands --locked`
- [ ] Tracer bullet (REQ-715): an amount changed on both Macs is listed on both with the two versions; `change` on one, and after an exchange the list is empty on both and every replicated table is equal → `conflict_commands::an_amount_changed_on_both_is_listed_and_resolved_on_both_macs`
- [ ] `keep` on a money conflict changes no value of the entry, and after an exchange it is closed on both copies → `conflict_commands::keeping_the_money_in_force_changes_no_value_and_closes_it_on_both`
- [ ] An entry deleted on one Mac and edited on the other is listed as deleted in force; `change` brings it back with that edit on both Macs, and `keep` leaves it deleted on both → `conflict_commands::an_edit_against_a_deletion_can_come_back_or_stay_deleted_on_both`
- [ ] A deletion that lost to a restore is listed with the entry in force and the deletion as the other version; `change` deletes the entry on both Macs → `conflict_commands::a_deletion_that_lost_to_a_restore_can_be_chosen`
- [ ] Each version says which member made it, and the day and hour in this Mac's time zone, across a change of day and of summer time → `conflict_commands::each_version_says_who_made_it_and_when_in_this_macs_time`
- [ ] Every amount is a `MoneyDto` with the sign the transaction list gives it, and each row says whether it differs, those that differ first → `conflict_commands::amounts_are_signed_as_in_the_list_and_what_differs_comes_first`
- [ ] Two versions of different types list the type first and the rows of both; one that a version doesn't have is empty there, and the category is a row only when the two types don't use the same categories → `conflict_commands::two_types_list_the_type_first_and_the_category_only_when_they_share_none`
- [ ] The shares are a row only when a version is shared, with one value per person, friends included, and which ones a friend has repaid → `conflict_commands::shares_are_shown_by_person_with_the_friends_who_paid_back`
- [ ] The list has the money of entries first and then edited against deleted, the newest first in each, and the count is the length of the list → `conflict_commands::money_comes_before_deletions_and_the_newest_first`
- [ ] Each person's lost version is a conflict of its own; answering one leaves the other listed, against what is then in force → `conflict_commands::each_persons_lost_version_is_a_conflict_of_its_own`
- [ ] One call resolves several and answers how many it resolved, how many were already resolved, how many had changed and how many weren't possible; the ones it leaves alone write nothing → `conflict_commands::one_call_resolves_several_and_counts_what_it_leaves_alone`
- [ ] Different answers on the two Macs before an exchange end with the later one on both, and the list empty on both → `conflict_commands::of_two_different_answers_the_later_one_holds_on_both`
- [ ] Edge case: anything the list showed of a conflict that has changed since, its description or the amount in force included, counts it as changed and writes nothing; the next list has a new token → `conflict_commands::an_answer_about_something_that_changed_since_is_counted_and_writes_nothing`
- [ ] Edge case: a change to the entry that its conflict doesn't show leaves the token as it was, and the answer is accepted → `conflict_commands::a_change_that_the_conflict_does_not_show_leaves_the_answer_good`
- [ ] Edge case: two conflicts of one entry answered in one call: the first is resolved and the second counts as changed → `conflict_commands::the_second_conflict_of_one_entry_in_a_call_has_changed`
- [ ] Edge case: a conflict answered on the other Mac, or an id that never existed, counts as already resolved → `conflict_commands::one_answered_on_the_other_mac_or_that_never_existed_was_already_resolved`
- [ ] Edge case: an empty list of answers, the same id twice, an id that isn't a UUID, a choice that doesn't exist or an unknown key is `VALIDATION`, and nothing is written → `conflict_commands::a_malformed_call_is_validation_and_writes_nothing`
- [ ] Edge case: a version stopped by a friend's repayment is listed with that friend's name and only `keep`; once the repayment is deleted, `change` is possible → `conflict_commands::a_friends_repayment_stops_the_other_version_until_it_is_deleted`
- [ ] Edge case: a version whose account is gone, or now has another owner or currency, is in no list and no count while it can't be used, and is listed again when it can (N-738) → `conflict_commands::a_version_that_no_mac_can_use_is_not_listed_until_it_can_be`
- [ ] Edge case: a change made by a device this Mac doesn't know has no member, only its day and hour → `conflict_commands::a_change_by_a_device_this_mac_does_not_know_has_no_member`
- [ ] Edge case: with no conflicts, and before the household exists, the list is empty and the count is 0 → `conflict_commands::there_are_none_without_conflicts_nor_before_the_household`
- [ ] Edge case: a storage failure halfway through several answers leaves the earlier ones resolved, the failing one untouched, and the error is `INTERNAL` → `conflict_commands::a_storage_failure_halfway_leaves_the_earlier_ones_resolved`
- [ ] Authorisation: `change` — allowed on a Mac that sees every account of both versions; on one that doesn't, the list says that only the other member can, and resolving it anyway counts it as not possible and writes nothing. `keep` is allowed on both, and closes it on both (X-755) → `conflict_commands::only_the_mac_with_the_account_changes_and_both_may_keep`
- [ ] Abuse case: a private account is never named: where this Mac can't see it, the row says only whose it is, two of them count as equal, and a conflict with no other difference is in no list and no count → `conflict_commands::a_private_account_is_never_named_and_two_hidden_ones_are_equal`
- [ ] Abuse case: a conflict in which each member moved the entry to a private account of their own is in no list and no count, on either Mac → `conflict_commands::an_entry_that_each_moved_to_a_private_account_is_listed_on_neither`
- [ ] Abuse case: resolving by id a conflict that this Mac doesn't list answers exactly as an id that never existed → `conflict_commands::a_conflict_this_mac_does_not_list_answers_as_one_that_never_existed`
- [ ] Abuse case: no name, description or amount of a conflict appears in a log line at info or above, or in an error message → `conflict_commands::nothing_of_a_conflict_reaches_a_log_or_an_error`
- [ ] The wire form of each kind and of the four counts is fixed by snapshots, both commands dispatch, and the generated bindings are current → `conflict_commands::the_wire_form_of_each_kind_and_of_the_counts_is_fixed`

## Revisions
- 2026-12-30 — agent-brief: no conflict for a rule, saved format or recurring item (Q-conflict-commands-1, option A) — unconfirmed
- 2026-12-30 — agent-brief: when the other version can't be used on the other Mac for a reason this one can't see, it is listed as "only the other member" (Q-conflict-commands-4, option A) — unconfirmed
- 2026-12-30 — agent-brief: defaults D1, D2, D4 and D5 of the design — unconfirmed
- 2026-12-30 — agent-brief: approved by the owner (DEC-798) at sha256 `1920a7cc169f`, with Q-conflict-commands-4 as option A and the defaults D1, D2, D4 and D5. Q-conflict-commands-1 is DEC-788. The three lines above marked unconfirmed are confirmed by them
- 2026-12-30 — acceptance-tests: Standard tier; 28 tests, one per criterion, in `crates/mr-krabs-core/tests/conflict_commands.rs`, and one of the client in `packages/api-client/src/conflicts.test.ts`. Written by reading, not compiled and never seen red: the baseline, the red run and redgreen.py wait for sync-visibility's PR 1 and slice 6's part A on dev, and a cargo turn. The wire criterion compares whole values instead of insta snapshots, which fixes the same form
- 2026-12-30 — acceptance-tests: two conflicts of one entry in one call: the second counts as changed after `change`; after `keep` nothing it shows has changed, so it is resolved too (N-751). A reading, no criterion changed; the test has both
