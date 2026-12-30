# ADR-0024 · The money of an entry is one value, and the version that lost is kept

**Status:** Accepted (M7/DEC-704, DEC-706, DEC-714, DEC-745). Amends [ADR-0005](0005-hlc-per-field-lww.md) for entries

## Context
ADR-0005 merges every row field by field. An entry can't be merged that way: the amount of one Mac with the split of the other doesn't add up, or adds up to something nobody entered. ADR-0005 left such an entry unbalanced, with a conflict and out of the reports until somebody chose. Until now the exchange refused it, which stopped that direction until the data changed.

An entry deleted on one Mac and changed on the other has the same problem: whichever wins in silence, somebody's work is lost.

## Decision
- **The money of an entry is one value:** its type, who paid, who it is for, its live parts (account, amount, currency) and its shares. It is taken whole from one Mac, with the stamps its author gave it.
- **One order for every pair of versions.** The one deleted or restored last holds; when that is the same change, the one whose money changed last. A delete therefore stands against an edit made at any time, and only a restore undoes it.
- **The other fields go one by one**, the later value wins and there is no conflict: date, description, notes, category and status. The category and the status go with the money when the two versions are of different types, because a transfer has no category.
- **The version that lost is kept in a conflict** when the Mac of the one that holds hadn't seen it. Against a delete, a change of any field counts. A delete that loses to a restore made without knowing it is kept too. There is no conflict when both say the same, when both deleted the entry, or when what lost was itself an answer.
- **A conflict is a row that travels with its entry.** Its id comes from the entry and the change that lost, so two Macs that find it separately make the same one. It goes to the other Mac only if that person may see every account in the version it keeps. Otherwise the entry goes without it, and nothing says so.
- **"Open" is worked out, never stored:** the conflict was raised after the last change of the money in force, and that change isn't its answer. Editing the money, deleting or restoring closes it on both Macs with no code in those commands. An entry shows one at most, the one that lost last.
- **Answering is an ordinary change.** Keeping what is in force writes it again with a new stamp; using the other version writes that one. Of two different answers the later one holds, with no new conflict.
- **Each Mac notes the last change it has known of each entry**, per device, in `entry_seen`, which is never sent. The log lacks the changes that arrived and lost, and without them a later edit would look as if it had been made without knowing.

## Alternatives
- **Field by field, and an unbalanced entry when it goes wrong** (ADR-0005). The books would be wrong until somebody answers. Replaced.
- **Refuse the batch**, as until now. One entry stops everything else. Replaced.
- **Judge a delete against an edit by which came later.** A delete beats an edit, a restore beats the delete, and the edit can beat the restore: with no first place, the result depends on the order of arrival.
- **Ask before merging.** Both Macs would hold different books until somebody answers.
- **Store whether a conflict is open.** Every command that changes an entry would have to close it, and two Macs could disagree.

## Consequences
- ✅ An entry always balances, after every batch and in any order.
- ✅ Nothing is lost without a word: what doesn't hold is in a conflict that either person can choose, unless their Mac may not see it.
- ❌ An edit made long after a delete still loses to it, until somebody answers.
- ❌ The date, description, notes, category and status that lose are not kept anywhere the app shows.
- ❌ The shares that only the losing version had are removed from the table for good, so that both Macs hold the same rows. The conflict keeps what they said.
- ❌ A version that can't be written today, because its account is gone or has changed owner or currency, can't be chosen. The conflict stays open until the money is changed or the one in force is kept.
- ❌ With a third Mac, a type changed on one and a category on another may not end the same on all. It is listed in [docs/05](../05-sync.md#not-refused-and-not-handled-either) and has to be closed before a third Mac is allowed (DEC-730).
- **Not in use yet:** a version whose account arrives hidden is filled in with the owner's real account, and never replaces it. One made before the account was hidden counts as any other. One made after it, without knowing, loses to the owner's and is kept (DEC-749). `mrk_sync::entry` decides it already, and nothing calls it until slice 5 sends such entries.
