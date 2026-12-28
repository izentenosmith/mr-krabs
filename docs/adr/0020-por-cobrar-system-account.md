# ADR-0020 · What friends owe sits in a system account, "Por cobrar"

**Status:** Accepted (2026-12-28, Design/DEC-1022). Built in M3 (M3/DEC-201 Q5, DEC-210, DEC-211) and written down afterwards (Design/DEC-1014).

## Context
A member can split an expense with a friend outside the household (FR-HH-08). The member's account pays the whole bill, but only the household's part is spending. The rest is money the friend owes the member until it is paid back. In double entry that part needs a leg, and the leg needs a target.

Two earlier ADRs rejected system accounts:
- [ADR-0009](0009-posting-legs-and-per-leg-status.md), for the two sides of a currency exchange;
- [ADR-0011](0011-opening-balance-fx-leg.md), for the other side of an opening balance.

Both gave the same reason: such an account shows up in account lists and net worth. In both cases its balance would only be bookkeeping. Nobody owns it and nobody would ever pay it, so it would need hiding everywhere.

What a friend owes is different. It is a real asset of one member, it belongs in their net worth, and it ends in a real payment. Showing up in lists, balances and net worth is what we want here.

## Decision
- **The account.** `account.system_role = 'receivable'` (migration `0004_account_system_role`) marks an `other_asset` account named "Por cobrar". There is one per owner and currency. Core creates it the first time a split needs it, with the paying account's scope, owner and currency.
- **The entry.** An expense of 15.000 split in three with a friend is `card −15 000` · `category +10 000` · `Por cobrar +5 000`. The friend's share is an `entry_share` row with a participant.
- **It belongs to the app.** It can't be created, edited or chosen by hand. A transaction the user enters can't name it (`VALIDATION`), and editing it is `CONFLICT`. It can be archived. A new split, an edit that changes what a friend owes, while one still does, a reimbursement, deleting one, or restoring a deleted shared expense brings it back. If a shared expense moves to the other member's account, the friend's part moves to that member's "Por cobrar", unless the friend has already paid it back (`CONFLICT`, DEC-210).
- **Net worth and reports.** Its balance counts in full in the net worth of Mío, for its owner, and of Todo. Its leg is never income or spending in any view, and it is never scaled to a member's share.
- **Settle-up.** It never enters the balance between the two members. The page lists what friends owe apart, by owner, friend and currency. A reimbursement is a transfer, `checking +x` · `Por cobrar −x`, that closes whole shares.
- **Refunds.** A refund can't be shared, so it never posts here. A shared expense that becomes a refund loses its shares and this leg, unless a friend has already paid their part back (`CONFLICT`, DEC-524).
- **Imports and rules.** No file can be imported into it. A purchase that arrives shared with a friend posts to it at Commit, as a split made by hand does. When a bank line is compared with what is recorded, this leg is skipped: the entry is seen by its other account, never as a transfer between two of the household's accounts. Rules skip it in the same way. An import with a share that a friend has paid back can't be undone (DEC-502).
- **Sync (M7).** It is always `shared_summary`, whatever the paying account's visibility, because it collects shares paid from accounts of any visibility (DEC-211). The partner's Mac gets its balance, never its postings. The shares behind it travel with their entries ([ADR-0016](0016-shared-and-settlement-entries-are-household-data.md)).

## Alternatives
- **An account the user picks for what friends owe.** The option M3 weighed. A wrong pick would mix what friends owe with other money. Rejected (M3/DEC-201 Q5).

The design did not weigh these; they are written here for whoever reopens this:
- **A leg with no account, like `fx`.** Net worth would have to add it as a special case, and a reimbursement would not be a transfer between accounts.
- **The whole bill as spending and the reimbursement as income.** Both totals would be wrong (FR-TX-02).
- **One account per friend.** The accounts list would grow with every friend, and the shares already say who owes what.

## Consequences
- ✅ Every entry still adds up to zero per currency, and spending, the bank's balance and net worth are all right on the same day.
- ✅ No new kind of leg: balances, archiving and net worth treat it as any other account.
- ❌ Every feature that offers, matches or writes accounts must decide what to do with it. The marker is `system_role`, never the name.
- ❌ Nothing in the database stops two of them for the same owner and currency; core looks for one before it creates another. Their ids are random, so two Macs that each create one before they sync will hold two. M7 must decide how they become one: `docs/05-sync.md` rule 12 covers rates and budget lines only.
- ❌ Part of a share can't be paid back; a reimbursement closes whole shares.
- This does not reopen ADR-0009 or ADR-0011: an account whose balance is only bookkeeping is still rejected.
- What would change our mind: debts that need more than an amount per friend, such as due dates or interest, or money the household owes to a friend.
