# ADR-0024 · The money of an entry is one value, and the version that lost is kept

**Status:** Accepted (M7/DEC-704, DEC-706, DEC-714, DEC-745, DEC-755, DEC-756, DEC-765, DEC-770, DEC-774 to DEC-776). Amends [ADR-0005](0005-hlc-per-field-lww.md) for entries

## Context
ADR-0005 merges every row field by field. An entry can't be merged that way: the amount of one Mac with the split of the other doesn't add up, or adds up to something nobody entered. ADR-0005 left such an entry unbalanced, with a conflict and out of the reports until somebody chose. Until now the exchange refused it, which stopped that direction until the data changed.

An entry deleted on one Mac and changed on the other has the same problem: whichever wins in silence, somebody's work is lost.

## Decision
- **The money of an entry is one value:** its type, who paid, who it is for, its live parts (account, amount, currency) and its shares, those of friends included. It is taken whole from one Mac, with the stamps its author gave it.
- **One order for every pair of versions**, in three steps, each only when the one before is equal:
  1. The later change of who reimbursed a friend's share. A version without any comes last.
  2. The later deletion or restore.
  3. The later change of the money.

  So a recorded reimbursement stands against an edit and against a deletion made at any time, as the app refuses both on one Mac. A delete stands against an edit made at any time, and only a restore undoes it.
- **Which version is later goes by what the other Mac was told.** A move between two accounts that only their owner sees has a date the other Mac never hears of. If it counted, a change made there would neither hold nor be answered, and the two would stay different.
- **The other fields go one by one**, the later value wins and there is no conflict: date, description, notes, category and status. The category and the status go with the money when the two versions are of different types, because a transfer has no category.
- **The version that lost is kept in a conflict** when the Mac of the one that holds hadn't seen it. Against a delete, a change of any field counts. A delete that loses to a restore made without knowing it is kept too. There is no conflict when both say the same, when both deleted the entry, or when what lost was itself an answer.
- **A conflict is a row that travels with its entry.** Its id comes from the entry and the change that lost, so two Macs that find it separately make the same one. It goes to the other Mac with the accounts that person may not see left out, and their owner's Mac puts them back. When that person would see nothing of the version it keeps, the entry goes without it, and nothing says so.
- **Only an answer closes a conflict** (DEC-776), on either Mac, unless what it keeps ends up the same as what is in force. An edit, a deletion or a restore changes what it is against, and those commands know nothing of conflicts. An answer that the Mac of a later edit hadn't heard of is cleared, and the conflict is open again.
- **Each Mac's lost version has its own conflict**, with the last one it lost. An entry has two at most with two Macs, and answering about one person's leaves the other's open.
- **Answering is an ordinary change.** Keeping what is in force writes it again with a new stamp; using the other version writes that one. Of two different answers the later one holds, with no new conflict.
- **Each Mac notes the last change it has known of each entry**, per device, in `entry_seen`, which is never sent. The log lacks the changes that arrived and lost, and without them a later edit would look as if it had been made without knowing.
- **Money on an account that only its owner sees is the owner's to change** (DEC-706, DEC-765, DEC-770, DEC-775). Whatever the other person changed in it, and whenever, waits in a conflict, and the owner's money is stamped again so that both Macs end with it. That goes before the three steps. The owner's "Por cobrar" is such an account, so nothing the other person changes lowers what a friend owes. Three things pass:
  - the same money stamped again, which is how the other person answers "keep this one";
  - the deletion of a payment between the two, or of a transfer between their private accounts, and nothing else of it (DEC-712, DEC-768);
  - the date, description, notes and category, while they see the entry.
- **A part whose account is hidden** is matched with what this Mac has of it:
  - on an account of its own member, or on one it still has a copy of, it keeps the account it has;
  - money that has just left an account both see goes, with its later date (DEC-758), unless it would leave an account of this Mac's own member;
  - hidden here too, or never here, it is the other person's: it stays hidden and merges as usual (DEC-774);
  - hidden here, and coming with its account, the account was opened since: it is taken, whichever version holds.
- **A change of this Mac that it never made** is left out with no word (DEC-772): a refusal would tell when something private changed.

## Alternatives
- **Field by field, and an unbalanced entry when it goes wrong** (ADR-0005). The books would be wrong until somebody answers. Replaced.
- **Refuse the batch**, as until now. One entry stops everything else. Replaced.
- **Judge a delete against an edit by which came later.** A delete beats an edit, a restore beats the delete, and the edit can beat the restore: with no first place, the result depends on the order of arrival.
- **A reimbursement stands against an edit, and the later one holds against a deletion** (DEC-755, replaced by DEC-756). It is shorter to say and has no order. One Mac records the reimbursement; the other, without knowing, deletes the expense and then undoes it. The deletion beats the reimbursement, the undo beats the deletion, and the reimbursement beats the expense that came back. A later deletion would also leave "Por cobrar" with a payment for a share that is gone.
- **Ask before merging.** Both Macs would hold different books until somebody answers.
- **Let an edit close the conflict**, as this was first written. It goes by what a Mac knows, not by what a person has seen: an edit made on one Mac could close, on both, a conflict that the other person never had open. Replaced (DEC-776).
- **One conflict per entry, and an answer closes all.** It could close one that keeps the other person's version without anybody having seen it.

## Consequences
- ✅ An entry always balances, after every batch and in any order.
- ✅ Nothing is lost without a word: what doesn't hold is in a conflict that either person can choose, unless their Mac may not see it.
- ❌ Whoever corrects an amount by hand still has to answer the conflict. An answer closes it for the other person too, who isn't told (DEC-714).
- ❌ An edit made long after a delete still loses to it, until somebody answers.
- ❌ A reimbursement recorded and deleted before the Macs sync still counts: what the other Mac deleted or edited meanwhile goes to a conflict, although no reimbursement exists any more. If it stopped counting, an old batch could bring it back.
- ❌ The date, description, notes, category and status that lose are not kept anywhere the app shows.
- ❌ The shares that only the losing version had are removed from the table for good, so that both Macs hold the same rows. The conflict keeps what they said.
- ❌ A version that can't be written today, because its account is gone or has changed owner or currency, can't be chosen. The conflict stays open until the one in force is kept.
- ❌ With a third Mac, a type changed on one and a category on another may not end the same on all. It is listed in [docs/05](../05-sync.md#not-refused-and-not-handled-either) and has to be closed before a third Mac is allowed (DEC-730).
- ❌ Whether a version can be used is found out by writing it and taking it all back, for each open conflict that is listed. What the list says is then what answering would do, and it costs a write each time.
- **Not built yet:** the words of an entry the other person no longer sees wait in a conflict as well (DEC-773). They come with the second part of slice 5, and a conflict has no place for them yet.
