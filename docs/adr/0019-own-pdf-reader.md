# ADR-0019 · Bank PDFs are read by a small reader of our own

**Status:** Accepted (DEC-548, DEC-549, DEC-550) · amended 2026-12-28 (DEC-559), see [Amendment](#amendment-2026-12-28)

## Context
The household's banks give some statements only as PDFs (REQ-521), one of them locked with a
password. A PDF has no rows or columns, only letters at places on a page. The libraries tried
either lost where the letters are, or brought many packages and didn't count what a hostile file
makes them do, which every other imported file is held to (DEC-504).

## Decision
- **Our own reader**, in `mrk-import` (`statement/pdf`), of only what the four known layouts use:
  the file's index, `FlateDecode` streams, the oldest lock (RC4 with 40 bits), the letters of a
  page with their places, and two kinds of fonts. `md-5` is the only package it adds.
- **An unusual PDF is refused**, with its reason, until it is added. It is never read in part.
- **What a file asks for is counted before it is given:** pages, objects, values, depth, bytes
  gone through, bytes unpacked, letters, texts in a line and rows. Nothing in a file is run,
  opened or fetched.
- **The layouts are data and rules in `layouts.rs`**, described without naming a bank. Tests draw
  their own files with `mrk-fixtures`; no real one is in the repository.
- **The file's own sums are compared** with the movements read. A difference is a warning and
  blocks nothing (DEC-548).
- **The password** is used to open the file and is never saved, logged or repeated.

## Consequences
- A bank that changes its layout, its fonts or its lock gives a refusal, or a sum that differs,
  until the reader is changed. A fifth layout needs code, and a try on a real file by its owner.
- We own about 2,500 lines that a library would otherwise hold, attacks on them included.
- The lock is weak and is the bank's choice. The reader opens such files; it never writes one.

## Amendment (2026-12-28)
One of the banks now locks its statements with the newest lock, V5 R6 (AES with 256 bits), and the reader refused them (DEC-559).

The reader opens this lock too, with the user's password or the owner's. Its AES comes from `aes` and `cbc`, and its sums from `sha2`, all of the RustCrypto family that `md-5` is from. How the password is mixed into a key is our own code, since no package here does it. The reader is now about 3,000 lines, its unit tests included. Every other lock is still refused.

- ✅ What the lock makes the reader do is bounded: a password is mixed in at most 287 rounds, three times for a file, and what is unlocked counts in the bytes gone through.
- ❌ Five more entries in `Cargo.lock`, two of them second versions of what `age` already brings (`cipher`, `inout`).
- ❌ The password is used as it is typed, without the format's preparation of its text (SASLprep). One that needs it is told that it's wrong, and so is one of more than 127 characters.
