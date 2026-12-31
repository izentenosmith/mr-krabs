# ADR-0017 · Backup file format v1: an age/scrypt passphrase stream behind a versioned header, read forever

**Status:** Accepted (M9/DEC-901 Q1, DEC-902 Q4, DEC-903 Q7, DEC-907, DEC-920, DEC-922; Design/DEC-1014) · amended (M9/DEC-925), 2026-12-28, see [Amendment](#amendment-2026-12-28), and 2026-12-30 (M9/DEC-964: the scrypt cost)

## Context
The household's ledger is one SQLite file. M9 needs a backup the owner can keep in a folder of
their choice (for example iCloud Drive, FR-DM-01) and restore later (FR-DM-02), on this Mac or a
new one. A backup must survive the loss of the Mac and its Keychain, so it can't depend on
either, and the schema keeps changing (M3, M5, M7). A file in iCloud is a file someone else could
read, so it has to be useless without a secret the owner holds.

## Decision
- **One file per backup**, named `mrkrabs-<YYYYMMDD-HHMMSS>[-n].mrkbackup` (local time) in the
  folder the user picks. An existing file is never replaced: the finished file is hard-linked
  under the first free name, so a partial file never carries a final name.
- **Layout v1** (bytes):
  1. the magic line `mrkrabs-backup\n`;
  2. one JSON header line, `{"format":1,"schemaVersion":N,"appVersion":"x.y.z"}\n`;
  3. an [age](https://age-encryption.org/v1) stream (binary, not armored) with a single **scrypt
     passphrase** recipient, whose plaintext is a whole-database SQLite snapshot (`VACUUM INTO`:
     consistent, WAL included, single file).
- **The passphrase** is typed at every backup and every restore and is never stored: no
  Keychain, no setting, no log line (DEC-902 Q4). A backup passphrase has at least 8 Unicode
  scalar values (DEC-907). A forgotten passphrase is unrecoverable, and the UI says so.
- **The header is not trusted.** It only lets a too-new file be refused before any scrypt work.
  After decryption the database's own `user_version` decides, and a header that disagrees with
  it makes the backup invalid.
- **Restore** (DEC-903 Q7), owned by core, one command:
  1. read the header;
  2. decrypt into a temp file in the data dir;
  3. check, in order: SQLite magic, `user_version` ≤ the latest, header agreement,
     `integrity_check`, `foreign_key_check`, no triggers or views, and (DEC-925, M9 B2) a
     schema that is exactly what the first `user_version` migrations build: the same tables and
     indexes with the same normalized definitions, so the same columns, types and constraints.
     SQLite's own tables count too: the app never runs ANALYZE, so `sqlite_stat*` is refused
     (N-904). `integrity_check` validates rows only against the copy's own constraints, so this
     is what makes them the app's;
  4. migrate the copy forward;
  5. then copy the live database to `mrkrabs.pre-restore-<UTC timestamp with ms>Z.sqlite`
     (newest 3 kept), close it, remove its `-wal`/`-shm`, rename the copy over it atomically,
     and reopen.

  Every refusal happens before the rename, and the live file stays byte-identical.
- **Error codes:**
  - `BACKUP_INVALID`: no magic or an unreadable header; a decrypted payload that is not SQLite or
    fails a check (a schema that is not the app's included); a header that disagrees with its
    database; a migration that fails.
  - `BACKUP_TOO_NEW`: `format` > 1, or a newer schema in the header or in the database.
  - `BACKUP_PASSPHRASE`: a valid header that does not decrypt. A wrong passphrase, a truncated
    stream and a tampered one are indistinguishable by design.
- **Read forever:** every later app reads format 1, migrating older schemas forward. A change to
  the layout is a new `format`, never an edit of this one.

## Consequences
- **Recovery without the app.** Strip the first two lines and decrypt the rest with any age
  implementation and the passphrase: `tail -n +3 file.mrkbackup | age -d > mrkrabs.sqlite`.
- **Undoing a wrong restore** is manual: with the app closed, copy
  `mrkrabs.pre-restore-<ts>.sqlite` from the data dir (`~/Library/Application
  Support/cl.mrkrabs.app/`) over `mrkrabs.sqlite`.
- **Plain files until S1.** The decrypted temp copy and the pre-restore copies are plain SQLite
  files in the data dir, like the live database itself. FileVault protects them (owner check,
  DEC-901 Q3).
- **Cost.** age brings its crate tree (scrypt, ChaCha20-Poly1305, X25519, i18n-embed) into
  `Cargo.lock`. A backup is always written with scrypt cost 2^18, which takes about half a second
  and 256 MiB, and a restore accepts up to 2^22 (4 GiB). A file over that is refused as
  `BACKUP_PASSPHRASE`, before any scrypt work. Both costs are fixed (M9/DEC-964). Until
  2026-12-30 age picked them from one timing of about 1 ms, so a busy Mac could refuse a good
  backup, or write one that is cheaper to guess. The costs measured then went from 2^13 to 2^20,
  and files at all of them open. A new backup takes up to 4 times less work to guess than an old
  one at 2^20, and up to 32 times more than one at 2^13. The Tauri commands run off the main
  thread.
- **Sync.** A restore on a paired device rolls back that device's HLC and change log (X-901). M7
  decides the rule, behind the same single `backup_restore` command.

## Alternatives
- **Keychain-held key.** Dies with the Mac, which is when a backup is needed. Rejected (DEC-902 Q4).
- **Header inside the encryption.** Hides the schema version but costs a full scrypt before a
  too-new file can be refused. Since the decrypted database is authoritative anyway, a plaintext
  header leaks only a version number. Rejected.
- **A homegrown scrypt + AEAD format.** Rejected: age is a specified, audited format with
  independent implementations, which is what "read forever" needs.

## Amendment (2026-12-28)
The finished file is not hard-linked into place, because exFAT and FAT drives have no hard links. The app first creates an empty file under the first free name, which fails if the name is taken, and then renames the finished file over it. An existing backup is still never replaced, and a half-written one never has a final name. If the app stops between the two steps, an empty file keeps the name; restoring it is refused (`BACKUP_INVALID`).
