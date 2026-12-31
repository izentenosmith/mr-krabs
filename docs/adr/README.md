# Architecture Decision Records

| ADR | Title | Status |
|---|---|---|
| [0001](0001-local-first-no-servers.md) | Local-first, zero infrastructure | Accepted |
| [0002](0002-logic-in-rust-sqlite-as-storage.md) | All logic in Rust; SQLite as storage only | Accepted |
| [0003](0003-double-entry-integer-minor-units.md) | Double-entry ledger with integer minor units | Accepted; amended (2026-12-28) |
| [0004](0004-noise-protocol-for-lan.md) | Noise XX + SPAKE2 pairing for LAN sync | Accepted; amended (0022) |
| [0005](0005-hlc-per-field-lww.md) | HLC + per-field LWW change log | Accepted; amended (2026-12-27; 0024) |
| [0006](0006-ai-optional-extractor-only.md) | AI is optional and only proposes | Accepted; amended (2026-12-28) |
| [0007](0007-devserver-http-shell.md) | Dev-only HTTP shell for Docker development | Accepted; amended (2026-12-28) |
| [0008](0008-deterministic-ids-for-seeded-rows.md) | Deterministic ids for seeded rows | Accepted; amended (2026-12-28; M7/DEC-725: a Mac that joins seeds none) |
| [0009](0009-posting-legs-and-per-leg-status.md) | Posting legs and per-leg status | Accepted; amended (M5/DEC-501, 2026-12-28) |
| [0010](0010-change-log-from-m1.md) | Change log written from M1 | Accepted; amended (2026-12-28) |
| [0011](0011-opening-balance-fx-leg.md) | Opening balances balance against an FX-trading leg | Accepted; amended (2026-12-28) |
| [0012](0012-sync-visibility-decided-at-send-time.md) | Sync visibility is decided at send time | Accepted; amended (0016, 0023, M5/DEC-513) |
| [0013](0013-installment-purchase-one-entry.md) | An installment purchase is one entry; budget mode attributes at report time | Accepted; amended (2026-12-28) |
| [0014](0014-fx-conversion-per-posting.md) | Reports convert each posting at the latest rate on or before its date, then sum | Accepted |
| [0015](0015-one-household-create-per-household.md) | One `household_create` per household; later devices join and link to an existing member | Accepted (DEC-200, DEC-219) |
| [0016](0016-shared-and-settlement-entries-are-household-data.md) | Shared and settlement entries are household data for sync; account leg only if `shared_full` (amends 0012) | Accepted (DEC-202, DEC-219); amended (0023: hidden leg) |
| [0017](0017-backup-file-format.md) | Backup file format v1: age/scrypt passphrase stream behind a versioned header, read forever | Accepted (M9/DEC-901 to 903, DEC-907, DEC-920, DEC-922; Design/DEC-1014); amended (M9/DEC-925, 2026-12-28; M9/DEC-964: fixed scrypt cost) |
| [0018](0018-release-signing.md) | Releases are ad-hoc signed until Developer ID secrets exist; tagged from `main`; no updater | Accepted (DEC-901, DEC-902, DEC-904, DEC-916, DEC-944) |
| [0019](0019-own-pdf-reader.md) | Bank PDFs are read by a small reader of our own | Accepted (DEC-548, DEC-549, DEC-550); amended (DEC-559) |
| [0020](0020-por-cobrar-system-account.md) | What friends owe sits in a system account, "Por cobrar" | Accepted (M3/DEC-201, DEC-210, DEC-211; Design/DEC-1014, DEC-1022) |
| [0021](0021-what-the-exchange-sends.md) | The exchange sends current values with their stamps; a Mac that joins seeds nothing (amends 0008) | Accepted (M7/DEC-703, DEC-718, DEC-724, DEC-725) |
| [0022](0022-pairing-with-a-typed-code.md) | Two Macs are paired by a typed 6-digit code, through SPAKE2 and Noise XXpsk0 (amends 0004) | Accepted (M8/DEC-806, DEC-829) |
| [0023](0023-what-each-member-may-see.md) | What each member may see is one rule, and the rest goes as a hidden part (amends 0012, 0016, 0021) | Accepted (M7/DEC-704, DEC-739, DEC-741 to 744, DEC-746 to 748) |
| [0024](0024-the-money-of-an-entry-is-one-value.md) | The money of an entry is one value, and the version that lost is kept in a conflict (amends 0005) | Accepted (M7/DEC-704, DEC-706, DEC-714, DEC-745, DEC-755, DEC-756, DEC-765, DEC-770, DEC-774 to DEC-776) |

Template: Context → Decision → Consequences.
