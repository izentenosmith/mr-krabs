# 05 · Peer-to-Peer LAN Sync

Two Mr Krabs instances in the same household converge over the home LAN — no server, no cloud relay.

**What exists today:** the clock (`mrk-sync`), and the change log with its per-field clocks (`mrk-store`), written since M1 ([ADR-0010](adr/0010-change-log-from-m1.md)); the exchange between two databases ([ADR-0021](adr/0021-what-the-exchange-sends.md)), which no screen or network uses yet; `mrk-net`, which finds, pairs and connects two Macs, and has the messages of a session with the rules on their order, which nothing uses yet; and pairing by commands ([04](04-command-boundary.md#pairing-m8)), which no screen uses yet. Edits to one entry merge, and the version that lost is kept in a conflict ([ADR-0024](adr/0024-the-money-of-an-entry-is-one-value.md)), which no screen shows yet. Everything else here is design: the rest of merging are later slices of M7; exchanging anything between paired Macs is M8.

## Goals & non-goals
- ✅ Offline-first: each device is fully functional alone; sync is opportunistic.
- ✅ Deterministic convergence: same set of changes ⇒ same state on both devices, regardless of order.
- ✅ Authenticated, encrypted, explicitly paired devices only.
- ✅ Private data never leaves its owner's device.
- ❌ Internet/WAN sync, NAT traversal, relays (future: optional user-owned folder transport, see end).

## Components

```mermaid
flowchart TB
    subgraph mrk-sync
      HLC[HLC clock]
      Proto[Protocol<br/>version vectors + batches]
      Merge[Merger<br/>per-field LWW + invariants]
    end
    subgraph mrk-net
      Disc[Discovery<br/>mDNS, _mrkrabs._tcp]
      Pair[Pairing<br/>SPAKE2 + key exchange]
      Tr[Transport<br/>Noise XX over TCP]
    end
    subgraph mrk-store
      CL[Change-log writer<br/>same SQL tx as mutation]
    end
    Svc[core services] --> CL --> DB[(SQLite)]
    Disc --> Tr --> Proto --> Merge --> DB
    Pair --> KC[("The shell's key store:<br/>device static key,<br/>peer pubkeys in DB")]
    HLC --> CL
    HLC --> Merge
```

## Identity & keys
- For each pairing window the device generates a new **static X25519 keypair** (Noise) and saves it, before a code can be seen or typed, in the shell's key store (the devserver's is in memory; the app has none yet, so it can't pair); the public key goes in `device.public_key`, which is empty until then ([ADR-0010](adr/0010-change-log-from-m1.md)).
- Device ID = UUIDv7, given at first launch; the household ID is created by the first device and adopted by the second during pairing.

## Discovery (mDNS / Bonjour)
- Service type `_mrkrabs._tcp.local`, random high TCP port.
- The announcement is anonymous (M8/DEC-811): it says only that a Mr Krabs is here, under a random name for each launch. The key check decides who the peer is. A readable name is said only with a code: it ends by itself 120 s after the code was made, the time asleep included (a clock set back may add as much as it was set back); if the code is used before, the caller ends it, and the goodbye doesn't repeat it.
- `mrk-net` speaks the little of multicast DNS that this needs itself, on `socket2` and `if-addrs` (M8/DEC-832): `mdns-sd` can't say that nothing goes out, nor bound what strangers make it hold.
- A Mac announces itself only while paired with the app open, or while it shows a code; one that searches asks and says nothing of itself. `mrk-net` doesn't know whether a Mac is paired: announcing one that isn't is for the caller to avoid. An announcement lasts 120 s, and a goodbye ends it.
- Only Wi-Fi and cable with a private or link-local IPv4 address, never the default route, which with a VPN is the tunnel. Connections follow the same rule: one that didn't come in by the address of such an interface, or from a device of its network, is hung up on before it costs a try or takes a place. The interfaces are read at each connection. From a VPN the port can still be seen, and nobody is served there. The caller learns whether the network works, is blocked (macOS or a VPN) or isn't there.
- What is heard is a hint: the address used is the one the packet came from, and the lists and rates are bounded. A device of the same network can forge its address: it can put any neighbour in the list, or change a listed Mac's name, code mark and port until that Mac speaks again, which a flood in its name can prevent. It gets no further than the code or the key.
- There is no connecting by typed address (M8/DEC-812): when the Macs don't find each other, the app says what to check.

## Pairing (explicit, one time)

```mermaid
sequenceDiagram
    participant A as Device A (has household)
    participant B as Device B (new)
    A->>A: user clicks "Pair new device" → 6-digit code, valid 2 min
    B->>B: user picks A from discovered list, types the code
    B->>A: TCP connect
    B->>A: SPAKE2 with the code
    A-->>B: SPAKE2, or "no longer valid"
    B->>A: Noise XXpsk0 under SPAKE2's key: proves the code
    A-->>B: proves it too, and says version, public key, device id and card, or "wrong code"
    B->>A: version, public key, device id and card
    Note over A,B: The person on B decides, with no time limit
    B->>B: store A's public key
    B->>A: confirmed
    A->>A: store B's public key
    A-->>B: accepted
    Note over A,B: Pairing done. All later sessions use Noise XX with pinned keys.
```

- SPAKE2 prevents an active attacker on the Wi-Fi from MITM-ing the key exchange without knowing the code. A code allows 3 started attempts on the first Mac, right or wrong, and is used once; the new Mac proves it 3 times at most, in however many windows, for as long as it can be good ([ADR-0022](adr/0022-pairing-with-a-typed-code.md)).
- The code lasts 2 minutes, the time the Mac sleeps included.
- The card is what each Mac says about its household and its member. `mrk-net` carries it without reading it.
- An entry of the key store is 49 bytes: a 1, the private key and the device id it belongs to. It exists only while the Mac is paired or a window is open: a restore deletes it too. If it can't be deleted it is tried again while the app is open. What is left when it closes, or by a crash in the middle of a window, stays until the next window, which begins by deleting it. It is read once, when a paired app opens; an app that isn't paired touches neither the key store nor the network. If it belongs to another device, or isn't the key the Mac paired with, the Mac must be paired again.
- Each Mac undoes what it stored if its last call fails. If that fails too, it deletes its key: it lists the other Mac and can't connect to it. If "accepted" is lost, A alone counts them as paired: B says so, and A is unpaired there.
- `sync_unpair` cuts the connection first, then sets `revoked_at` and deletes the key; the revoked key is rejected at handshake. A Mac whose saved key can't be read, as in a damaged database, stays listed with `keyMissing` and isn't trusted; unpairing it is the way out.
- After a restore no Mac is trusted: if the backup or the replaced database had one, it is revoked before the restored one goes live, and the app says to pair again (REQ-813).
- `device.paired_at` and `member_id` stay empty: they are set once the two Macs settle whose data stays, and until then nothing is exchanged. The Mac that keeps its data has to set the other's `member_id` before its first batch: without it, the partner's private accounts would go without their opening balances, which their Mac doesn't take later. A session that the other Mac opens is held, and ends at its first frame.

## Transport
- **Noise_XX_25519_ChaChaPoly_BLAKE2s** (`snow` crate) over TCP; after the handshake each side checks the peer static key against its trust store.
- Framing: length-prefixed messages, whose bytes are the engine's. Nothing is compressed (M8/DEC-814).
- Rationale vs. TLS: no certificates or CA to manage; pinned raw keys fit a two-device trust model (see [ADR-0004](adr/0004-noise-protocol-for-lan.md)).

## Clocks: Hybrid Logical Clock
- `hlc: u64 = (physical_ms << 16) | counter` with `device_id` as final tiebreaker → total order `(hlc, device_id)`.
- Send/local event: `l' = max(l, now_ms)`; counter increments if `l'` unchanged.
- Receive: `l' = max(l, remote.l, now_ms)`, counter per HLC rules.
- A full counter goes on in the next millisecond, so stamps may run slightly ahead of the clock ([ADR-0005](adr/0005-hlc-per-field-lww.md), amended).
- Reject remote HLCs more than 24 h in the future (clock-skew guard); surface a warning.

## Change log
Every local mutation, **in the same SQLite transaction**, appends one row per entity to `change_log`:

```json
{ "change_id": "0193…", "hlc": 113553309184000017, "device_id": "A",
  "entity": "posting", "entity_id": "0193…", "op": "upsert",
  "fields_json": { "amount_minor": { "old": -40000, "new": -45000 },
                   "category_id": { "old": null, "new": "0192…" } },
  "visibility": "household" }
```

`fields_json` holds the fields that changed, each with its old and new value. A field that means nothing without another is logged with it, even when only one of the two changed: an account's scope with its owner, a category's name with its key, a rate with its source.

The same write updates `field_clock(entity, entity_id, field) = (hlc, device)` for each changed field. `journal_entry.recurring_date` (DEC-525) is logged like any other field, in the same change as the link when the two change together, with the entry's visibility; it says nothing without `recurring_rule_id`, so M7 sends or withholds both together (ADR-0016). Deletes are `op = "delete"` and set the tombstone `deleted = 1` (rows are never hard-deleted while any peer may still need them; compaction after all paired peers acknowledge).

### Visibility filtering
`visibility = "private"` is assigned by core for: entities of accounts with `visibility = private` (their entries, postings and reconciliations). An import's record has its own rule, under "Amended for M5" below. Local-only tables, such as `device` and the rows of an import under review, never enter the change log. For `shared_summary` accounts, the partner gets **balance snapshots** instead of the underlying postings. Snapshots do not exist yet: M7 designs them, and `change_log.op` only allows `upsert` and `delete` today. Private changes are **never sent**.

**The stored label is a write-time hint, not the rule** ([ADR-0012](adr/0012-sync-visibility-decided-at-send-time.md)). An account's visibility can change after its rows were logged, so the sender re-derives every change's visibility when it sends, from the row's **current** account and scope: postings, entries and reconciliations of `private` and `shared_summary` accounts never leave the device (a `shared_summary` account sends only balance snapshots), and `scope = personal` budget lines follow their member's account visibility. From M1, the change-log writer labels rows of private accounts `private` and everything else `household`. From M5, rules and import formats have a scope of their own (DEC-504): one with `scope = device`, and its conditions, actions and remembered names, which have no scope column and follow it, are labelled `private` and never leave this Mac. An import's record is labelled `private` too, unless the account it was made for and every account it wrote to are `shared_full`; and also when one of its lines was merged with a recorded transfer to or from a `private` account.

**Amended for M5** *(DEC-513)*: a rule or import profile with `scope = device` ("Solo en este Mac", DEC-504 Q11), its conditions, actions and remembered categories are labelled `private` and never sent, whatever accounts they name. A `household` profile never stores a name from an import whose account is not `shared_full`; a `device` one may, and changing it to "Hogar" warns whenever it remembers any name (DEC-509). Names are remembered at Commit, by the account the import has then. Changed to "Hogar", the whole rule or profile is sent as it is then. What the other Mac keeps when one goes back from "Hogar" to "Solo en este Mac", and what it does with a "Hogar" one that names an account it cannot see, is M7's to decide. An import's record (`import_batch`) enters the change log whole at Commit, never while under review or when discarded (N-500; the one exception to ADR-0010's rule). It is sent only when the account it was made for and every account it wrote to are `shared_full`, because it carries the file's name and counts; one that wrote nothing is judged by the account it was made for, and a workbook's personal budgets count by the visibility their lines have. Its undo logs only `status` and `reverted_at`: `household` when the record was and the account it was made for still is `shared_full`, wherever its transactions were moved since, and otherwise `private`. Otherwise it stays, and any of its entries that are sent, such as a shared one, go without their import reference. A record that is sent leaves out its format when that format is `device` *(DEC-513)*.

`account.usual_split_json` *(DEC-550)* is a field of the account, logged with the account's label. The partner sees only the balance of a `shared_summary` account, so the sender leaves this field out of it; M7 decides how. It can name a friend by id: the sender has to send that `external_participant` too, or the other Mac's purchases arrive unshared until it has it.

**Amended for M3 by [ADR-0016](adr/0016-shared-and-settlement-entries-are-household-data.md)** *(approved, DEC-219)*: shared and settlement entries are household data and are sent whatever the accounts' visibility — the entry, its category legs, its shares and the participant rows they reference; the account leg's account reaches the partner only when it is `shared_full`, and the entry never arrives without a leg. "Por cobrar" accounts are `shared_summary` (DEC-211). Reimbursements and an entry's other references are M7's design, bound by ADR-0016's invariant: the receiving device never gets an unbalanced or dangling entry (DEC-212).

**An entry with a hidden account** *(M7, DEC-704 Q4, DEC-706 Q8, DEC-712)*: the leg of an account the receiver may not have arrives as `hidden` ([data model](03-data-model.md)). On the Mac without the account:

- **Changing it:** only the date, description, note and category of a shared expense, with `tx_edit_details`. Everything else (`tx_update`, a recurring link, restoring it) is `CONFLICT` and writes nothing. It is the same when only the friends' part is hidden. No rule changes such an expense. A bank import may still confirm the side whose account is here, as in a payment between members (DEC-727).
- **Purchases in *cuotas* and reimbursements** are read-only, and are deleted on the Mac that has the account. A friend's share of the partner's expense is reimbursed there too.
- **A payment between members** may be deleted on either Mac that has one of its two accounts. It is recorded again, never restored.
- **An import** whose transaction now has a hidden account can't be undone. Merging categories still moves these entries.

## The messages of a session
Two paired Macs exchange these once the handshake is done. `mrk-net` has them (`Frame`) and judges what may come when (`Talk`). What a Mac does with each is the core's, and isn't built yet: what is said of it here is the agreed design (M8, REQ-807).

| Kind | Message | Body | Largest | When | Answered by |
|---|---|---|---|---|---|
| 1 | **Hello** | the engine's | 64 KiB | the Mac that dialled says it first. One each, and nothing of the exchange before both | the other's hello |
| 2 | **Batch**, and how many rows are left | the engine's | 4 MiB | after both hellos. One unanswered at a time each way | a receipt, or "stopped" |
| 3 | **Receipt** | the engine's | 64 KiB | once the batch is on the disk | — |
| 4 | Ping | — | 0 | after 15 s of saying nothing | — |
| 8 | **Nothing more to send** | — | 0 | when the engine has nothing for what the other said last that it holds. Never twice in a row | — |
| 9 | **Stopped** | 1 byte | 1 | 1, "I don't take what you send", in the place of a receipt, or before its own hello; 2, "I can't go on sending", with no batch of its own unanswered. Each once | — |
| 10 | **Closing** | 1 byte | 1 | the last message: 1, no longer paired; 2, you have to update; 3, I have to update; 4, another household; 5, I went back to an earlier copy and must pair again | the other closes |
| 11 | **Word about joining** | 1 byte | 1 | at any time, also before the hello. One each: 1, "I have everything and I'm staying"; 2, "I'm not joining after all" | "heard" |
| 12 | **Heard** | the same byte | 1 | once what the word says is stored | — |

Kinds 5 to 7 are pairing's and never come here.

- **Up to date** is both having said "nothing more to send", with no batch in hand. A later batch takes it back, and so do "I can't go on sending" and "I'm not joining".
- **A change that the other Mac may not see sends nothing at all**, so it can't tell that there was one.
- **"Stopped" is for one direction** and lasts until the next connection, whatever changes meanwhile. The Mac closes such a connection after 15 minutes, to try again. The other direction goes on. It never says why, and its two values are as long as any other one-byte message.
- **After "I'm not joining"** its sender says nothing but "heard" and "closing".
- **What breaks the rules ends the connection**, with no word: a message over its limit, by the length it claims; an unknown kind or byte; one out of turn. So this Mac never keeps two equal ones waiting, whatever the other sends, nor more than one batch besides the one it is reading. Which Mac greets first is not judged: nothing depends on it.
- **What this Mac may not say** isn't sent, and ends the connection too: it would be a fault here.
- **The last message** waits for a ping being sent, is written, and waits for the other Mac to close, each for 1 s at most. Closing at once could destroy it on its way. A slow network may lose it all the same, and then the other Mac only sees that the connection dropped.
- **A word, or its "heard", that came before the other Mac closed or the connection dropped** is still seen to. When this Mac ends it, or the other broke the rules, what waits is dropped.

## Sync protocol

Built in M7 as `mrk_sync::SyncEngine` ([ADR-0021](adr/0021-what-the-exchange-sends.md)); the network around it is M8's. Its hello, batches and receipts are JSON, and the transport carries them as bytes.

```mermaid
sequenceDiagram
    participant A
    participant B
    A->>B: Hello { format, schema, household, position: {A: hlcA, B: last of B seen by A} }
    B-->>A: Hello { format, schema, household, position }
    Note over A,B: refuse if the versions differ (say which Mac to update) or the households do
    A->>B: Batch { from, to, held, catalogue, groups } (at most 1,000 rows and 4 MiB)
    B-->>A: Receipt = B's position now
    B->>A: Batch { from, to, held, catalogue, groups }
    A-->>B: Receipt = A's position now
    Note over A,B: repeat until neither has anything to send, then idle with keepalive<br/>and push new changes live while connected
```

- **Position** = `peer_state(origin_device_id → max_hlc)` and this Mac's own last change: "the highest change I have from each origin".
- **`held`** is what the sender holds of the other devices' changes, as in its hello. With it the receiver can tell a change of its own that the sender didn't know of.
- **A batch holds rows as they are now**, each field with its value and stamp, never log entries or old values:
  - **Catalogue:** every household, member, category and account row with something the peer lacks, in every batch and never cut. A peer with no household yet gets every row of it that is shared.
  - **Groups:** an entry with its postings, shares, plan and conflicts, a budget line, or a rate, oldest change first. Each says the last change of its rows that the sender knew, per device. The friends it names go in the catalogue with it, those that only a conflict names too. A group is never split. One that passes a cap by itself is `TooLarge` and named; so is the household when it is the catalogue.
- Changes are relayed by origin, with their author's stamps, so a third Mac can get a change from either of two. Not all of it works yet: see "Only with a third Mac" below.
- **Repeats and gaps:** a batch applied twice changes nothing. One that starts past what the receiver holds changes nothing either, and the receipt repeats the receiver's position. Nothing says that a private change was left out. An entry of an older batch that comes late is skipped when all of it is known, also when this Mac doesn't have it: what was deleted before it got here would come back to life.
- **Refused whole, nothing written:** another version, another household, a stamp over 24 hours ahead, a stamp of this Mac newer than its own record (it was restored; neither stamp is looked at in what this Mac keeps private), and `Malformed`: what this Mac would not have sent, a change of something it keeps private, or a value no command writes. Every refusal leaves a line in the log, with no names or amounts.

### What is sent today
| Rows | Sent when |
|---|---|
| `household`, `member`, `category`, `fx_rate` | always |
| `account` | the other member may see it whole ([ADR-0023](adr/0023-what-each-member-may-see.md)): the household's, their own, or one that is `shared_full`; never the "Por cobrar" of the other. Its link to a card's section goes only when they may see both. One to a section they may not see, there or ended, looks like none; one they saw ends there with the stamp of when it did. A link that the partner gives a card replaces one they aren't told of, also a later one, and takes the date of theirs: nothing they hear or read afterwards says that there was one (DEC-793, DEC-1700). The card's owner sees the new link and can put theirs back |
| `journal_entry` with its `posting`, `entry_share` and, in *cuotas*, `installment_plan` and `installment` | they may see one of its accounts whole, or it has shares, is a payment between members or a friend's reimbursement; nothing is reconciled, and no live amount is over the limit |
| `external_participant` | an entry or a usual split that is sent names that friend. A new name is taken from either Mac that has them (N-723). Nothing deletes a friend, so one that comes deleted is `Malformed` |
| `sync_conflict` | with its entry. The accounts the other member may not see are left out of the version it keeps, and their owner's Mac puts them back. When they would see nothing of it, the entry goes without the conflict, and nothing says so |
| `budget_line` | `scope = household`, or it is that member's own |

"The other member" is the one the paired device belongs to in this Mac's own list. One that belongs to nobody yet gets only what both may see. The other tables, and references to them, wait for the next parts of slice 5.

**An account they may not see goes as a `hidden` part:** the posting's id, amount and currency. Its account and status go empty and without a stamp, so they never replace the real ones, and a change of nothing else is not mentioned. **When the money left an account or a category that the other member sees**, the account goes empty with the stamp of that change, and the other Mac takes the money off that account (DEC-758). A later move between two hidden accounts says nothing, also not in what the batch says its sender has seen. When that account is opened later, the part goes with the same stamp and its account, and the other Mac takes it. A `hidden` part with any other stamp there is `Malformed`. One that would take money off an account of this Mac's own member is left out, with the rest of that entry's money; `tx_update` answers `CONFLICT` to such a move, so an honest Mac never sends one (DEC-764). The Mac without the account may change the date, description, note and category, confirm its own side, and delete a payment between the two; those go back like any other change. **The amount, the account, the split and any other deletion belong to the Mac that has the account** (DEC-706). If they arrive anyway they aren't applied, and the answer is the one of any other change, so that nothing about the hidden account can be told from it. They wait in a conflict that the owner can use, and the owner's Mac stamps its own money again, so that both end with it. A category or a note changed there later still arrives, unless the entry changes its type.

**A deleted `hidden` part** goes as its id, its entry and its deletion, without the amount: the other Mac may never have had it. A Mac that has it deletes it, and one that hasn't ignores it, unless it went with an entry that this Mac has: then it keeps the part, hidden and deleted, with the amount that the entry lacks to add up. So both say the same, and only the Mac with the account restores the entry (DEC-790). An entry it never had that comes deleted with one is ignored whole. What is restored arrives whole again.

**A friend's share that is reimbursed** goes in the same batch as its reimbursement, which may go again with a later expense that it closed too. When both don't fit in a batch of their own, the share goes as still open and the next batch closes it, but only if this Mac's member sees whole every account the expense is on. On the other person's account nothing would close it later, so that direction stops with `TooLarge`. **The opening balance** of an account entered for the other person goes in the same batch as the account. One removed before their Mac took its first batch isn't sent; later its deletion is.

**Only the owner changes** who sees a personal account, whose it is and its type, once their Mac has joined (DEC-739, DEC-747). `account_update` answers `CONFLICT`. A change that arrives anyway is not taken: the owner's Mac stamps its own values again. An account never becomes a "Por cobrar"; a new one for this Mac's member is taken (N-721).

**No account changes its currency once both Macs are paired** (DEC-767): not its owner's either. If it is wrong, a new account. One that arrives changed was forged: a personal account's owner stamps theirs again, and one of the household is `Malformed`.

**Only who created an account of the household can make it somebody's**, their own or the other person's (DEC-766, N-726). The default accounts are of whoever set up the household. The account keeps its creator in `created_by_member_id`, written once; a row that names another is `Malformed`. The other Mac answers `CONFLICT`, and a claim that arrives anyway is not taken: this Mac stamps the household's values again.

**The partner's private account, or one of which this member sees only the balance:** once their Mac has joined, what is on it is theirs to correct. Deleting or restoring an entry there, changing its money, and changing or archiving the account answer `CONFLICT` (DEC-759); so does changing its words when this member no longer sees the entry. One they still see, because it is shared or touches an account they see whole, keeps its date, description, note and category open to them (DEC-706, N-725). New entries still go in and arrive (DEC-765). **Money the other member changed there before it was hidden is left out too** (DEC-765), and so are a split, a move to another account and a deletion (DEC-770): when it was changed is a date their Mac writes. It waits in a conflict that the owner can use ([ADR-0024](adr/0024-the-money-of-an-entry-is-one-value.md)). The words of an entry they no longer see are to wait the same way (DEC-773); until part 2 they are refused. **An expense with a friend's share counts as one of these, also on a "Completa" account,** because the friend's part is on the owner's "Por cobrar", which the other member never sees: their changes to its money are left out (DEC-775). They wait for the owner in a conflict.

**A transfer between the two people's private accounts** can be deleted from either Mac, as a payment between them, and recorded again. Its amount isn't edited, and neither side alone restores it (DEC-768).

**A personal budget of this Mac's own member** that comes from the other member's Mac is left out, with a line in the log (DEC-762).

**No amount is over 10^15 minor units** (DEC-771): the app refuses a larger one when it is typed, and when it adds one up for a new purchase in cuotas, a friend's reimbursement or the budgets of two categories that are merged. An entry from before that limit goes on working on its Mac and isn't sent while it is live, with a line in the log; the rest goes, and so does that one once it is corrected or deleted. An entry or a budget line that the merge would leave live and over it is `Malformed` if the merge changed an amount of it, its account or whether it is deleted, whatever account it is on, and so is a card's limit over it. It is judged on what would be left here, not on what the bytes say, because a field in them may lose to the one here. A version that would wait in a conflict has the same limit. One that was over it here already takes the other changes, such as a category: its sender was never told. Near the edge of what a balance can hold, one answer or the other would tell how much is on a hidden account. With the limit it takes over 9,000 entries on it to get there. That is harder, not impossible: a modified app can send them in about 30 batches as payments between the two, and delete them afterwards. Only deleted entries are left to show it (F138).

**A deletion always says when**: one without a stamp is `Malformed`. **An entry never changes its kind** (ordinary, opening balance, payment between members, reimbursement), and a card never links to itself or to an account that is neither here nor in the batch. Those two are `Malformed` as well. An entry that the bytes call an opening balance of an account hidden from its sender is left out instead, as any other is.

**The other Mac hears one word, "refused",** for `ClockAhead`, `Malformed` and `Storage` (DEC-772), and that direction stops until the next connection. The kind stays on this Mac. Two answers that differ would tell what is private.

**The latest change of its own that a Mac ever sent** is kept in `local_setting`, under its device id. A later one that comes back, in a hello, a receipt or a row, was sent by a database this Mac no longer has: `IdentityReset`. It is compared with nothing else, so no answer says when a private change was made. It is on the disk before the bytes leave, as what a receipt says and the final mark of a join are before they are answered (N-728, DEC-1704): `fullfsync` is on during every call of the engine, and `checkpoint_fullfsync` always. On a disk that doesn't support the full sync SQLite does the ordinary one without a word. All this was checked on SQLite 3.50.2 and 3.55.0, in their source and by a test of the settings; a newer version has to be checked again.

**Which part of a hidden account is whose.** A `hidden` part that comes for an account of this Mac's own member takes its account from this Mac's copy, and never replaces it. One that is hidden here too, or never was here, is the other member's and merges as usual (DEC-774). One that is hidden here and comes with its account was opened since, and is taken whichever version holds. Which version is later goes by what the other Mac was told: a move between two accounts it doesn't see doesn't count.

**`mark_join_final`** records that the other Mac can no longer cancel its first sync. It is this Mac's own note and is never sent.

### What is refused for now
Each stops that direction until the data changes and the two Macs connect again, and both copies stay as they were. The answer is `Storage`, or `Malformed` for a change of something the other Mac no longer shares; neither is solved by trying again. The slices are those of M7: 5 is what each person may see, 6 conflicts (its first part, the edits to one entry, is built), 8 names, categories and budgets, 10 imports, 11 restoring a backup, and 12 speed. 14 is the changes of private data, which nobody may count. M8 must not use the exchange for real before slices 5, 6, 8, 11 and 14 are merged (DEC-731, DEC-783).

**At most two Macs may be paired.** With a third one, an entry can go missing without a word, or a right change be refused. The cases are under "Only with a third Mac" below, and all of them must be closed first.

- Two live rows with one name or one natural key, and category loops (slice 8: rules 8, 9 and 12).
- An opening balance entered for the same account on both Macs (slice 8). It stops both directions. **The way out:** one of the two people removes theirs from the account, and both Macs go on with the other one. The app only allows that where the account has no other transaction. When it has some on both Macs, nothing releases them until slice 8. Afterwards the account's opening balance can't be changed on either Mac, because the removed one still counts as a transaction.
- Two categories each merged into the other, one on each Mac: none would be left (slice 8). It stops both directions. **The way out:** on either Mac, merge the one that is left into a third category.
- An account handed to the other person or to the household on one Mac, while the other records on it a shared expense or a payment between the two: who paid would no longer own it (slice 6, second part). It stops both directions. **The way out:** delete that expense or payment, or undo its split, on the Mac that recorded it, or hand the account back. In one rare case the first batch is refused over an expense both knew: the Mac that hands the account over got that expense in a batch cut short and never got the rest, and has over 1,000 rows waiting. It passes once the other direction has finished.
- A partner added on both Macs before they synced: the household would have three members. Pairing (M8) is to prevent it, and this refusal is the safety net. When the two Macs have different households, the one that joins gets its data replaced, members included (M8/DEC-805, DEC-823). When they have the same one, because a backup from before the partner was added was restored and the partner was added again, pairing is refused and nothing changes on either Mac. **The way out:** restore the backup again, and pair without adding anyone; what was entered since the restore is lost (M8/DEC-825).
- A change by the Mac that still has the copy of an account or an entry that has stopped being shared (slice 5): an edit, even one that had already arrived and lost to a later one, or an edit or a deletion of what this Mac records there afterwards (the new entry itself arrives); or merging two categories when a hidden entry uses one. A first join also stops when the person who joins makes an account private before its entries have arrived. Deleting the new entry doesn't help. **The way out:** its owner shares it again.
- A change that rows or columns the other Mac was never sent don't allow, such as an account's type (slice 5, and slice 6's second part).
- Over 239 accounts entered for the other person since the last exchange, each with an opening balance (240 when nothing else waits): they go with the categories and the other accounts, which have to fit in one batch of 1,000 rows. With 239, five rows are left for anything else, so an entry that needs more stops it as well, such as an expense split with a friend or a purchase in cuotas. The answer is `TooLarge` and nothing is lost. **The way out:** remove some of those opening balances; the other person enters them on their own Mac. On their "Completa" accounts that can be done at any time before their Mac takes its first batch. On the others this Mac's member can't change it while the two are paired: while that Mac has never finished joining, unpair it, remove them and pair again. Between two Macs that have joined there is none.
- An expense on the other person's account that a friend has paid back, when it doesn't fit in one batch with its reimbursements beside what is never cut (see above). The answer is `TooLarge`. It takes over 230 of those opening balances, or an expense closed by hundreds of rows. **The way out** is the same: fewer opening balances. For the second there is none.
- A card's limit over 10^15 from before there was a limit: that direction stops until it is lowered.
- A budget line deleted, and its category and month given to an older line, when the deletion goes in a later batch than that line. One person alone can cause it, by merging categories with over 1,000 rows waiting (slice 8).

### Not refused, and not handled either
- A category deleted on one Mac while an entry of the other uses it, or while the other undoes an import that converted that entry (slice 8: rule 10). The same happens to what this Mac never sends, such as private entries, personal budgets, recurring items and rules, when the other Mac merges the category they use.
- A budget changed on one Mac while the other merges its category into another one and adds the two budgets up: one of the changes is lost (slice 8).
- An opening balance the partner gives an account that its owner has just made private, corrects or removes there, or moves to one from an account both see (slice 5). The owner's Mac always leaves that out, whether or not the account has one (one for an account it doesn't have yet comes in the same batch as the account, and is taken), and the rest of what the partner sends still arrives. The partner's Mac keeps showing the account with that balance until part 2 removes its copy. If the owner shares the account again first, the partner's Mac still shows it and the owner's doesn't, until the partner changes or removes it. If the account has an opening balance of its own, the partner's Mac then has two and refuses what the owner's sends. **The way out:** the partner removes theirs.
- An account entered for the other person whose opening balance is over 10^15, from before there was a limit, or holds a change of a third Mac that the batch can't claim: the account arrives without it, and their Mac takes none for it later.
- A private account entered for the other person while this Mac doesn't know whose the other Mac is: the account isn't sent, and its opening balance and entries aren't either (part 2 of slice 5). Pairing is to say whose it is before the first batch.
- A modified app can count how many changes this Mac made between two of its questions, private ones included, for a day at a time; never what they were (its own change, before anything syncs for real).
- What a friend owed for an expense that one person recorded on the other's account: once it is collected, the Mac that recorded it still shows the debt on a "Por cobrar" of its own (part 3 of slice 5, DEC-1702).
- By crafted bytes only: a household card linked to a private account whose id the other Mac knows. It is shown on the owner's Mac, with that account's debt added to the card, and the other Mac learns nothing (F136, part 2 of slice 5).
- By crafted bytes only: a household budget line in another currency. It stops counting in the total until the budget is set again (F135, part 2 of slice 5).
- By crafted bytes only, and in the moment between deleting an entry and undoing it: an amount over the limit that comes with the deleted entry is live once it is restored, because restoring doesn't ask for the limit (F137, part 2 of slice 5). It isn't sent.
- Nothing in the app marks an entry as reconciled yet. Before something does: a change of the words of an entry whose hidden side is reconciled gets another answer than one that isn't, which would tell it (F140).
- A transfer between two private accounts that was an expense before, once one side moves to an account both see: the bytes say when it changed, not what it was (part 2 of slice 5).
- An amount from before the limit that closed a friend's shares, when each of them is under it: what this Mac sends stops there, until that payment is corrected or deleted.
- A backup from before the partner's join was final: until the Macs are paired again, the restored one lets its person change the partner's private accounts (slice 11).
- An expense moved to another account while its own was private: once that one is shared again, the other Mac still shows the expense on it, and the two balances differ (part 2 of slice 5).
- An expense under an income category, by crafted bytes only: it is shown there until somebody changes its category (slice 8).
- When money moved between two accounts while both were private, if the first is opened later: the bytes say when, not where to, and no screen shows it (slice 5).
- Categories nested without limit, by crafted bytes only: the category screen could close the app, and each change of a category take long (slice 8).
- An account's scope, owner or kind changed although entries that were never sent forbid it on the other Mac (slice 5).
- An entry that pays a recurring item here and is turned into something else on the other Mac: it still counts as the payment (slice 5).
- A split undone on a private account: the other Mac keeps the expense and the debt until part 2 (slice 5, DEC-763).
- A shared expense moved to a private account and deleted before the next exchange: the other person can still restore it on their Mac, and the two then differ, until part 2 (slice 5, DEC-769).
- A shared expense deleted, or a friend taken out of a split, before the other Mac had it: its words, amounts and friends still go, marked as deleted, until part 2 (slice 5, DEC-763).
- What was held back while the other Mac's member wasn't known, and a card's link whose section is opened later: neither is sent until part 2 (slice 5, DEC-763).
- A modified partner that opens an account already private keeps its forged copy until part 2 removes it. The owner's Mac keeps the right values (slice 5, DEC-761).
- An entry deleted after it moved to an account that isn't shared: the other Mac keeps the copy it had (slice 5). It also keeps it, on the old account, when the entry only moved; and if that account is then handed over, the copy says that somebody paid who no longer owns it.
- An account changed on one Mac while the other has an import for it under review (slice 5).
- A modified partner that guesses the exact instant of a change can have it confirmed by this Mac, private or not (slice 5). It can't search for it: what is hidden gets one answer, whatever it is compared with.
- The same payment between the two people recorded on both Macs (slice 10).
- Undoing an import says nothing about lines of the other Mac's imports that were joined to it, and its preview can miss an edit made with a slower clock (slice 10).
- A backup from before a Mac was revoked brings that Mac back (slice 11).
- A backup restored after an exchange was cut short: the other Mac may hold a change that the backup lacks, and nothing says so (slice 11).
- What the owner changed after the backup in an account's visibility or type comes back through the partner's Mac. If the restored Mac gets a new device id, it would take that for the partner's own change and keep the backup's old value (slice 11).
- A clock that was once years ahead: a restore keeps its last stamp, so the other Mac refuses every change made after it (slice 11).
- A backup restored on a new Mac: it never had the last stamps the old one gave, and may give them again (slice 11).
- A backup restored with a new device id, when the partner's Mac ignored the deletion of an expense it never had: the restored Mac keeps the expense, and isn't told (part 2 of slice 5, before slice 11; DEC-778). Today's restore doesn't get there: it ends the pairing, and paired again under the backup's own id, the Mac stops with `IdentityReset`.

**Only with a third Mac:**
- What the Mac in the middle keeps to itself never reaches the third one from its author either, because the batch claims it (before a third Mac is allowed, DEC-730).
- A Mac passes on what its author has made private since (before a third Mac is allowed, DEC-730).
- A shared expense that one person pays from a private account, passed on by the partner's Mac to that person's other one: it comes with a `hidden` part for an account of their own, so that Mac takes it for one it lost and leaves it out, and never gets it from the first (before a third Mac is allowed, DEC-730).
- A deleted `hidden` part is ignored by a Mac that never had it, so that Mac doesn't pass the deletion on: the third one keeps the part, and refuses the entry until it hears from its author (before a third Mac is allowed, DEC-730; the three-copy simulation leaves it out, DEC-754).
- An expense that has or had a friend's part comes deleted to a Mac that never had it. That Mac ignores it, and its next batch claims the deletion all the same, so the third one keeps the expense alive (part 2 of slice 5 of M7, before a third Mac is allowed or a Mac is replaced; the three-copy simulation leaves it out, DEC-778).
- Two Macs of one person don't know they are one person's: when the type of one of that person's accounts changes on one of them, each keeps its own value and the exchange never ends (before a third Mac is allowed, DEC-730; the three-copy simulation leaves it out, DEC-754).
- The type of an entry changed on one Mac and its category on another: the three may not end the same (before a third Mac is allowed, DEC-730).
- A card's link that one person's two Macs see and the partner doesn't: a link the partner gives it at an earlier date replaces it on the Mac that got it from the partner, and not on the other one, so the two may differ (before a third Mac is allowed, DEC-730).
- A database put back is not noticed when a change relayed by another Mac hides the gap (slice 11).

## Merge rules (deterministic, in Rust)

1. **Per-field last-writer-wins**: incoming field wins iff `(hlc, device_id) > field_clock` for that field. Edits to different fields of the same row both survive, except fields that mean nothing apart, which are logged as one change: a category's name and its key, a rate and its source, an account's scope and owner. In an entry the date, description, notes, category and status go field by field, and the rest is rule 3's. The category and the status go with the money when the two versions are of different types.
2. **A deleted entry stays deleted** against an edit on the other Mac, whichever came later and whatever field it changed. If the Mac that deleted it hadn't seen the edit, `sync_conflict(kind = edit_vs_delete)` keeps it, and can bring the entry back with it. Only a restore undoes a delete: of the two, the later one holds. A delete that loses to a restore made without knowing it raises the same conflict, which can delete the entry again. Deleted on both Macs is no conflict.
3. **Entries are atomic for invariants**: a journal entry and its postings are sent in the same batch, as one group (ADR-0021); after applying, core re-validates the entry (balanced per currency). **The money of an entry is one value** ([ADR-0024](adr/0024-the-money-of-an-entry-is-one-value.md)): its type, who paid, who it is for, its live parts and its shares are taken whole from the version that changed last, never part by part, so a merge can't unbalance it.
    - **The other version** goes to `sync_conflict(kind = entry_money)` when the Mac of the one that holds hadn't seen it. The same values on both, or an answer to an earlier conflict that loses, raise none.
    - **Only an answer closes it**, on either Mac, unless its version ends up the same as the one in force (DEC-776). An edit, a deletion or a restore leaves it open. Each Mac's last lost version has its own conflict, so an entry can have two, and an answer closes only the one it is about.
    - **The answer** is an ordinary change: `App::answer_conflict` writes again what is in force, or writes the version that lost. Of two different answers the later one holds. A version that can't be written today, because its account is gone or has changed owner or currency, is refused with `CONFLICT`, and nothing is written.
    - **What each Mac has seen** of an entry comes from its log and from `entry_seen`, which is never sent.
    - **A change dated by this Mac that its log doesn't have** was made up. In the money it leaves the entry out, with no word. In a field that goes by itself only that field is left out, and the rest arrives.
    - **What the other person isn't told** of a hidden part is never compared with a date of theirs: the answer would tell when it changed.
    - **A restore with another amount** under the change that gave the amount here is refused: a change has one value.
4. **Reconciled entries are protected**: a reconciled entry isn't sent, and a remote edit of one is refused. There is no conflict for it. Nothing in the app reconciles yet, and what a merge does then is decided with it.
5. **Semantic duplicates**: two devices importing the same bank statement produce different IDs; after merge, core looks for duplicates by DEC-501's rule ([docs/06](06-statement-ingestion.md#matching)) and raises `possible_duplicate` conflicts — or, if both rows came from imports of the same `file_sha256`, merges automatically keeping the lower UUID. M7 must settle what undoing an import does after such a merge: an import is undone only on the Mac that made it, and nothing merges unseen while importing (DEC-501, DEC-504).
6. **Derived data is never synced.** Balances and reports are recomputed locally, so they cannot conflict.
7. **Constraints during apply**: a batch is applied in one transaction with `PRAGMA defer_foreign_keys = ON`, so parents and children may arrive in any order; foreign keys are checked at commit. Rows, field clocks and log are written with their authors' stamps, one log row for each.
8. **Duplicate names**: a remote row that breaks a name key (live sibling categories with the same `name_key`; tags, payees or import profiles with the same name) is still applied. The row with the **higher id** is renamed `"<name> (2)"` (then 3, …) by a local write, and `sync_conflict(kind = duplicate_name)` lets the user merge them. Both devices pick the same row.
9. **Category cycles**: concurrent moves can form a cycle no single device wrote. After a batch, the merger walks the `parent_id` chain of every category whose parent changed. On a cycle, it makes the member with the highest `parent_id` field clock `(hlc, device)` a root of its kind, and raises `sync_conflict(kind = tree_cycle)`. Both devices hold the same field clocks, so they detach the same node. The table accepts this kind, and slice 8 raises it.
10. **Merged categories**: a row that arrives referencing a category deleted by merge (`merged_into_id` set) is re-pointed, by a local write, to the end of the `merged_into_id` chain. A chain ending in a category deleted without a merge raises a conflict. Slice 8 says of which kind: `edit_vs_delete` now has to keep a version that lost, and here there is none.
11. **Seeded rows are not changes**: rows written by the seeder (`hlc = 0`, `hlc_device = 'seed'`, [ADR-0008](adr/0008-deterministic-ids-for-seeded-rows.md)) are never in `change_log`. The Mac that creates the household seeds them. One that joins seeds nothing: its first batch brings them as the household has them, without a stamp when nobody changed them (DEC-725). A default account made private before that is simply not there.
12. **Rows with a natural key** (X-104): `fx_rate` (base, quote, date) and `budget_line` (period, category, scope, member) allow one live row per key, so two devices that each create the same rate or budget line hold two ids for one fact. The merger looks for the key before it writes, never relying on the index's error, and treats those ids as one **group**:
    - **Survivor:** the lowest id in the group. The other rows are stored as tombstones.
    - **Values:** rule 1 across the whole group: the survivor takes each value from the id with the highest `(hlc, device)` for it, **and that clock**. A later edit made to another id of the group therefore reaches the survivor. Values that mean nothing apart move together, by the highest clock among them: `amount_minor` with `currency_code`, `rate` with `source`.
    - **Deletes:** a delete the user makes applies to every id its device has in the group, one logged change per id. An id with such a delete leaves its group; a group with none left is deleted. So a delete does not remove the row of a device it had not synced with, and a rate deleted and entered again (a new id) is not revived as the old one.
    - **Not a change:** the survivor's merged values and the other rows' tombstones are derived. They are never logged, so both devices compute them from the same changes, in any order, and get the same row. No conflict is raised, as in rule 1.
    - **Open for M7:** two budget lines can also meet when rule 10 re-points one to a merged category. Merging categories on one device sums such lines; whether sync does too is not decided. This rule does not cover it.

## Open for M7
- **Restoring a backup on a paired Mac** takes that Mac's clock and change log back to the backup's, and ends the pairing (REQ-813). The restored database keeps the last stamp that Mac gave, so none is given twice. Once they are paired again, if the other Mac holds a change of this one later than the last that the backup says was sent, the exchange stops with `IdentityReset` (DEC-1704). The backup may have that change all the same: one made before the backup and sent after it. What the user does then is still to decide (slice 11, [ADR-0017](adr/0017-backup-file-format.md#consequences)). Copying a database file back by hand, with the app closed, keeps nothing: a stamp may be given twice, and that goes unnoticed.
- **Two "Por cobrar" for one owner and currency**, when each Mac made one before they synced. Their ids are random and rule 12 doesn't cover them ([ADR-0020](adr/0020-por-cobrar-system-account.md#consequences)).
- The points marked M7 above: snapshots, and budget lines that meet through rule 10.

## Speed
One call holds the app while it works, so its time is the longest the app can wait. **The limits** (DEC-732): 0.5 s in normal use, and 2 s while a Mac joins. Measured in a release build with 20,000 transactions: at most 0.46 s in normal use and 0.57 s joining, 2,000 hidden parts included (2026-12-31, three runs). On a busy Mac, one call in normal use took 0.53 s, over its limit. `crates/mr-krabs-core/tests/sync_exchange/measure.rs` measures it. Each batch reads every balance again, so the whole time of a first join grows faster than the ledger (slice 12).

## Testing strategy
- Property tests: random interleavings of operations on 2–3 simulated peers with random partitions ⇒ all peers converge to identical tables (excluding local-only) with the same open conflicts, and every entry is balanced. The exchange's simulation repeats, delays, reorders, drops and cuts batches between 2 and 3 copies; what is refused for now is left out of it by name.
- Rule 12: both devices create the same key, then edit and delete either id, delivered in every order and batch split ⇒ one identical live row, or none.
- Fuzz the frame decoder.
- Integration test: two app instances on loopback with real mDNS disabled (direct connect).

## Future (not v1)
- Optional **folder transport**: encrypted change batches written to a user-chosen synced folder (e.g. iCloud Drive) for when partners aren't on the same LAN — still $0 and serverless.
