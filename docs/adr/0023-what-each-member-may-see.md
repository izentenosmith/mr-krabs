# ADR-0023 · What each member may see is one rule, and the rest goes as a hidden part

**Status:** Accepted (M7/DEC-704, DEC-739, DEC-741 to DEC-744, DEC-746 to DEC-748, DEC-758, DEC-759, DEC-761 to DEC-773). Amends [ADR-0012](0012-sync-visibility-decided-at-send-time.md), [ADR-0016](0016-shared-and-settlement-entries-are-household-data.md) and [ADR-0021](0021-what-the-exchange-sends.md)

## Context
ADR-0012 decides what goes when it is sent, and ADR-0016 says that shared expenses and payments between members are household data whatever their accounts. The first exchange (ADR-0021) could do neither: it sent an entry only when both members could see every account in it. Nor did it ask who was getting it, so a private account that one member had entered for the other never reached its owner.

## Decision
- **One rule, written once** (`Account::is_whole_for` in `mrk-store`). A household account is whole for both members. A personal one is whole for its owner, and for the other member only when it is "Completa". A "Por cobrar" is its owner's only.
- **It is asked about a member.** The sender asks what the other Mac's member may see, the receiver what its own may. The member comes from this Mac's list of devices, never from the bytes.
- **An entry goes when its reader sees one of its accounts whole, or when it is household data:** it has shares, it is a payment between members, or it is a friend's reimbursement.
- **An account the reader may not see goes as a hidden part.** It says the amount and the currency. That there is an account, which one and its status go empty and **without a stamp**, so they never win over the owner's real ones, and moving an entry between two private accounts sends nothing. **One exception (DEC-758):** when the money left an account or a category that the reader sees, the account goes empty with the stamp of that change, so that it leaves there too. Its status goes and comes with it, without a stamp of its own. It is taken only for a hidden account of the other member's, never off an account of one's own; the Mac that would make such a move refuses it (DEC-764).
- **A deleted hidden part says only that it is deleted**, with that stamp (N-718). After a batch cut short this Mac can't tell whether the other one has the part. One that has it knows its amount and deletes it; one that hasn't ignores it, and with it an entry it never had that comes deleted. What is restored comes whole.
- **A friend goes only with something that names them.** Their name is taken from either Mac: who has their id was sent it (N-723). Their deletion never is: no command deletes one.
- **A card's link to a section the reader may not see looks like no link** (DEC-742), while it is there and once it ended. One they saw is told to have ended, with the stamp of that change, as DEC-758 does for money (N-727). The other member may still make a household card another kind of account; the hidden link then ends here. A link they give a card replaces a hidden one, whichever was made last (DEC-793, DEC-1700): keeping the hidden one would tell them that it is there.
- **The money of an entry is changed by the Mac that has its account** (DEC-706). From the other one only the words, its own side's confirmation, and the deletion of a payment or of a transfer between their two private accounts (DEC-768) are taken. What it changed before the account was hidden, be it the amount, the split, the account or a deletion, waits for a conflict (DEC-765, DEC-770), and so will the words of an entry it no longer sees (DEC-773, part 2): that date is written by the other Mac, so nothing is decided by it. The rest is left out without a refusal, because two answers would tell what is behind the hidden part.
- **Who sees a personal account, whose it is and its type are its owner's to change**, once their Mac has joined, and also after it is gone (DEC-739, DEC-747). A change that arrives anyway is not taken: the owner's Mac stamps its own values again, so that both end with them while the account is one both see, and the rest of the batch applies. A forged copy of an account already private goes with part 2 (DEC-761). What is on the other member's private account is theirs to correct (DEC-759), but for the words of an entry one still sees (DEC-706, N-725).
- **Only who created an account of the household can make it somebody's** (DEC-766), of either person (N-726). The account keeps who created it, written once. With one person who can, there are no two claims to compare.
- **No account changes its currency once both Macs are paired** (DEC-767). Its entries, its limit and its opening balance depend on it.
- **The other Mac hears one word for every refusal that private data could cause, and a restored database is told only from what was sent** (DEC-772). The latest change sent is on the disk before the bytes leave.
- **No amount is over 10^15 minor units** (DEC-771), for what is typed, imported or received. A larger one is refused by itself, so that no answer depends on what a hidden account holds.
- **No date decides who may change something.** A batch can say that any device, even an invented one, made a change at any time, and without signatures nothing proves otherwise. What is hidden is not compared with what arrives, so no answer says when it changed. A batch may name at most 200 devices in all.

## Alternatives
- **Leave the account's part out.** The entry would not balance, and ADR-0016 forbids it.
- **Send the hidden part with its stamps.** The other Mac's copy could then win over the real account, and each move between private accounts would show. Rejected.
- **Refuse a batch that changes what only the owner may.** One crafted or old change would stop that direction for good. Rejected.
- **The first of two claims keeps the account, and a change made before the hiding counts** (DEC-757 and DEC-749, as first built). Both compared dates that the other Mac writes, and each needed more exceptions. Replaced by DEC-766 and DEC-765.
- **Take changes only from devices in this Mac's list.** A Mac that joins gets honest changes of devices it never knew, and any list the other passes on can hold an invented one. Rejected.

## Consequences
- ✅ Both Macs work out the same settle-up, household budget and spending, and an account that both see has the same balance on both.
- ✅ Words changed on the Mac without the account go back like any other.
- ❌ An amount changed there stays different on the two Macs until conflicts exist (slice 6).
- ❌ The person who didn't create an account of the household has to ask, or open a new one.
- ❌ The partner sees that a hidden account exists behind an entry, its amount, and when the money left an account they could see.
- ❌ An entry from before the limit of an amount stays on its Mac, and no screen says so.
- ❌ Who made a change can be made up. Nothing is decided by it, and no screen should say it from a device's id alone.
- ❌ Until the next parts of slice 5, narrowing an account removes nothing from the other Mac, widening it sends no history, and "Resumen compartido" sends nothing.
- ❌ An entry with a hidden part for an account of this Mac's own member that this Mac doesn't have is left out, with a line in the log: only a lost or restored database gets one (slice 11).
