# ADR-0004 · Noise XX + SPAKE2 pairing for LAN sync

**Status:** Accepted; the pairing is detailed and amended by [ADR-0022](0022-pairing-with-a-typed-code.md)

## Context
Two devices need mutual authentication and encryption on a home LAN without a CA, servers, or accounts.

## Decision
- Pair once with a short-lived 6-digit code via SPAKE2 (password-authenticated key exchange), exchanging long-term X25519 public keys.
- All sessions use Noise `XX_25519_ChaChaPoly_BLAKE2s` (`snow`) with pinned peer keys. Discovery via mDNS (first `mdns-sd`; since M8/DEC-832 a small module of ours, see docs/05).

## Alternatives
- TLS with self-signed certs + pinning: workable but heavier (cert generation/rotation, rustls config) for no extra benefit.
- libp2p: powerful but large dependency surface for a two-peer LAN use case.

## Consequences
- ✅ Small, auditable crypto surface; no certificates; MITM resistant from first contact.
- ❌ Custom framing/protocol code → fuzz tests required.
