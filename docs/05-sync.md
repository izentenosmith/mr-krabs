# 05 · Peer-to-Peer LAN Sync

Two Mr Krabs instances in the same household converge over the home LAN — no server, no cloud relay.

**What exists today:** the clock (`mrk-sync`), and the change log with its per-field clocks (`mrk-store`), written since M1 ([ADR-0010](adr/0010-change-log-from-m1.md)). `mrk-net` can find, pair and connect two Macs, but the app doesn't use it yet. Everything else here is design: merging and conflicts are M7; discovery, pairing and transport in the app are M8.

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
    Pair --> KC[(Keychain:<br/>device static key,<br/>peer pubkeys in DB)]
    HLC --> CL
    HLC --> Merge
```

## Identity & keys
- At pairing (M8) each device generates a **static X25519 keypair** (Noise) stored in the **macOS Keychain**; the public key goes in `device.public_key`, which is empty until then ([ADR-0010](adr/0010-change-log-from-m1.md)).
- Device ID = UUIDv7, given at first launch; the household ID is created by the first device and adopted by the second during pairing.

## Discovery (mDNS / Bonjour)
- Service type `_mrkrabs._tcp.local`, random high TCP port.
- The announcement is anonymous (M8/DEC-811): it says only that a Mr Krabs is here, under a random name for each launch. The key check decides who the peer is. A readable name shows only while the pairing window is open.
- `mrk-net` speaks the little of multicast DNS that this needs itself, on `socket2` and `if-addrs` (M8/DEC-832): `mdns-sd` can't say that nothing goes out, nor bound what strangers make it hold.
- A Mac announces itself only while paired with the app open, or while it shows a code; one that searches asks and says nothing of itself. An announcement lasts 120 s, and a goodbye ends it.
- Only Wi-Fi and cable with a private or link-local IPv4 address, never the default route, which with a VPN is the tunnel. The caller learns whether the network works, is blocked (macOS or a VPN) or isn't there.
- What is heard is a hint: the address used is the one the packet came from, and the lists and rates are bounded.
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

- SPAKE2 prevents an active attacker on the Wi-Fi from MITM-ing the key exchange without knowing the code. A code allows 3 started attempts on the first Mac, right or wrong, and is used once; the new Mac proves it 3 times at most ([ADR-0022](adr/0022-pairing-with-a-typed-code.md)).
- The code lasts 2 minutes, the time the Mac sleeps included.
- The card is what each Mac says about its household and its member. `mrk-net` carries it without reading it.
- Each Mac undoes what it stored if its last call fails. If "accepted" is lost, A alone counts them as paired: B says so, and A is unpaired there.
- `sync_unpair` sets `revoked_at`; the revoked key is rejected at handshake.

## Transport
- **Noise_XX_25519_ChaChaPoly_BLAKE2s** (`snow` crate) over TCP; after the handshake each side checks the peer static key against its trust store.
- Framing: length-prefixed messages, **CBOR** (`ciborium`) payloads, `zstd` for batches > 4 KB.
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

`fields_json` holds only the fields that changed, each with its old and new value.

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

## Sync protocol

```mermaid
sequenceDiagram
    participant A
    participant B
    A->>B: Hello { schema_version, device_id, version_vector: {A: hlcA, B: hlcB_seenByA} }
    B-->>A: Hello { schema_version, device_id, version_vector }
    Note over A,B: abort if schema versions differ (prompt to update)
    A->>B: Changes { origin=A, from=B.vv[A], batch ≤ 1000 }
    B-->>A: Changes { origin=B, from=A.vv[B], batch ≤ 1000 }
    B-->>A: Ack { origin=A, up_to_hlc }
    A->>B: Ack { origin=B, up_to_hlc }
    Note over A,B: repeat until both send an empty batch, then idle with keepalive<br/>and push new changes live while connected
```

- Version vector = `peer_state(origin_device_id → max_hlc)` — "highest change I have from each origin".
- Changes are relayed by origin, so the design generalizes to N devices (A↔B↔C) without changes.
- Idempotent: applying a `change_id` already in `change_log` is a no-op.

## Merge rules (deterministic, in Rust)

1. **Per-field last-writer-wins**: incoming field wins iff `(hlc, device_id) > field_clock` for that field. Edits to different fields of the same row both survive.
2. **Tombstones win over older edits**; an edit with higher HLC than the delete **does not resurrect** silently — it creates a `sync_conflict(kind = edit_vs_delete)` for the user.
3. **Entries are atomic for invariants**: a journal entry and its postings are sent in the same batch, marked as one group (M7 decides how: `change_log` has no column for it); after applying, core re-validates the entry (balanced per currency). If merging produced an unbalanced entry (concurrent edits of different legs), core keeps the LWW result **and** raises `sync_conflict(kind = unbalanced_entry)`; reports exclude it until resolved.
4. **Reconciled entries are protected**: a remote edit of an entry that is `reconciled` locally produces a conflict instead of applying silently.
5. **Semantic duplicates**: two devices importing the same bank statement produce different IDs; after merge, core looks for duplicates by DEC-501's rule ([docs/06](06-statement-ingestion.md#matching)) and raises `possible_duplicate` conflicts — or, if both rows came from imports of the same `file_sha256`, merges automatically keeping the lower UUID. M7 must settle what undoing an import does after such a merge: an import is undone only on the Mac that made it, and nothing merges unseen while importing (DEC-501, DEC-504).
6. **Derived data is never synced.** Balances and reports are recomputed locally, so they cannot conflict.
7. **Constraints during apply**: a batch is applied in one transaction with `PRAGMA defer_foreign_keys = ON`, so parents and children may arrive in any order; foreign keys are checked at commit.
8. **Duplicate names**: a remote row that breaks a name key (live sibling categories with the same `name_key`; tags, payees or import profiles with the same name) is still applied. The row with the **higher id** is renamed `"<name> (2)"` (then 3, …) by a local write, and `sync_conflict(kind = duplicate_name)` lets the user merge them. Both devices pick the same row.
9. **Category cycles**: concurrent moves can form a cycle no single device wrote. After a batch, the merger walks the `parent_id` chain of every category whose parent changed. On a cycle, it makes the member with the highest `parent_id` field clock `(hlc, device)` a root of its kind, and raises `sync_conflict(kind = tree_cycle)`. Both devices hold the same field clocks, so they detach the same node. The table does not accept this kind yet: M7 needs a migration that adds `tree_cycle` to the `CHECK` of `sync_conflict.kind`.
10. **Merged categories**: a row that arrives referencing a category deleted by merge (`merged_into_id` set) is re-pointed, by a local write, to the end of the `merged_into_id` chain. A chain ending in a category deleted without a merge raises `edit_vs_delete`.
11. **Seeded rows are not changes**: rows written by the seeder (`hlc = 0`, `hlc_device = 'seed'`, [ADR-0008](adr/0008-deterministic-ids-for-seeded-rows.md)) are never in `change_log`. Each device seeds them itself, with identical ids.
12. **Rows with a natural key** (X-104): `fx_rate` (base, quote, date) and `budget_line` (period, category, scope, member) allow one live row per key, so two devices that each create the same rate or budget line hold two ids for one fact. The merger looks for the key before it writes, never relying on the index's error, and treats those ids as one **group**:
    - **Survivor:** the lowest id in the group. The other rows are stored as tombstones.
    - **Values:** rule 1 across the whole group: the survivor takes each value from the id with the highest `(hlc, device)` for it, **and that clock**. A later edit made to another id of the group therefore reaches the survivor. Values that mean nothing apart move together, by the highest clock among them: `amount_minor` with `currency_code`, `rate` with `source`.
    - **Deletes:** a delete the user makes applies to every id its device has in the group, one logged change per id. An id with such a delete leaves its group; a group with none left is deleted. So a delete does not remove the row of a device it had not synced with, and a rate deleted and entered again (a new id) is not revived as the old one.
    - **Not a change:** the survivor's merged values and the other rows' tombstones are derived. They are never logged, so both devices compute them from the same changes, in any order, and get the same row. No conflict is raised, as in rule 1.
    - **Open for M7:** two budget lines can also meet when rule 10 re-points one to a merged category. Merging categories on one device sums such lines; whether sync does too is not decided. This rule does not cover it.

## Open for M7
- **Restoring a backup on a paired Mac** takes that Mac's clock and change log back to the backup's. Changes made afterwards could reuse stamps the other Mac already has, and be lost. M7 decides the rule ([ADR-0017](adr/0017-backup-file-format.md#consequences)).
- **Two "Por cobrar" for one owner and currency**, when each Mac made one before they synced. Their ids are random and rule 12 doesn't cover them ([ADR-0020](adr/0020-por-cobrar-system-account.md#consequences)).
- The points marked M7 above: snapshots, groups, `tree_cycle`, and budget lines that meet through rule 10.

## Testing strategy
- Property tests: random interleavings of operations on 2–3 simulated peers with random partitions ⇒ all peers converge to identical tables (excluding local-only), and every non-conflicted entry is balanced.
- Rule 12: both devices create the same key, then edit and delete either id, delivered in every order and batch split ⇒ one identical live row, or none.
- Fuzz the frame decoder.
- Integration test: two app instances on loopback with real mDNS disabled (direct connect).

## Future (not v1)
- Optional **folder transport**: encrypted change batches written to a user-chosen synced folder (e.g. iCloud Drive) for when partners aren't on the same LAN — still $0 and serverless.
