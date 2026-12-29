# ADR-0023 · What each member may see is one rule, and the rest goes as a hidden part

**Status:** Accepted (M7/DEC-704, DEC-739, DEC-741 to DEC-744, DEC-746 to DEC-748). Amends [ADR-0012](0012-sync-visibility-decided-at-send-time.md), [ADR-0016](0016-shared-and-settlement-entries-are-household-data.md) and [ADR-0021](0021-what-the-exchange-sends.md)

## Context
ADR-0012 decides what goes when it is sent, and ADR-0016 says that shared expenses and payments between members are household data whatever their accounts. The first exchange (ADR-0021) could do neither: it sent an entry only when both members could see every account in it. Nor did it ask who was getting it, so a private account that one member had entered for the other never reached its owner.

## Decision
- **One rule, written once** (`Account::is_whole_for` in `mrk-store`). A household account is whole for both members. A personal one is whole for its owner, and for the other member only when it is "Completa". A "Por cobrar" is its owner's only.
- **It is asked about a member.** The sender asks what the other Mac's member may see, the receiver what its own may. The member comes from this Mac's list of devices, never from the bytes.
- **An entry goes when its reader sees one of its accounts whole, or when it is household data:** it has shares, it is a payment between members, or it is a friend's reimbursement.
- **An account the reader may not see goes as a hidden part.** It says the amount and the currency. That there is an account, which one and its status go empty and **without a stamp**, so they never win over the owner's real ones, and moving an entry between two private accounts sends nothing. A hidden part that does carry one of those stamps is `Malformed`.
- **A deleted hidden part says only that it is deleted**, with that stamp (N-718). After a batch cut short this Mac can't tell whether the other one has the part. One that has it knows its amount and deletes it; one that hasn't ignores it, and with it an entry it never had that comes deleted. What is restored comes whole.
- **A friend goes only with something that names them.**
- **Who sees a personal account, whose it is, its currency and its type are its owner's to change**, once their Mac has joined, and also after it is gone (DEC-739, DEC-747). A change that arrives anyway is not taken: the owner's Mac stamps its own values again, so that both end with them, and the rest of the batch applies.

## Alternatives
- **Leave the account's part out.** The entry would not balance, and ADR-0016 forbids it.
- **Send the hidden part with its stamps.** The other Mac's copy could then win over the real account, and each move between private accounts would show. Rejected.
- **Refuse a batch that changes what only the owner may.** One crafted or old change would stop that direction for good. Rejected.

## Consequences
- ✅ Both Macs work out the same settle-up, household budget and spending, and an account that both see has the same balance on both.
- ✅ A change made on the Mac without the account goes back like any other.
- ❌ The partner sees that a hidden account exists behind an entry, and its amount.
- ❌ Until the next parts of slice 5, narrowing an account removes nothing from the other Mac, widening it sends no history, and "Resumen compartido" sends nothing.
- ❌ An entry with a hidden part for an account of this Mac's own member that this Mac doesn't have is left out, with a line in the log: only a lost or restored database gets one (slice 11).
