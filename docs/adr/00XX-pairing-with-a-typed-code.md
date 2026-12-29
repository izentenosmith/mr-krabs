# ADR-00XX · Two Macs are paired by a typed 6-digit code, through SPAKE2 and Noise XXpsk0

**Status:** Accepted (M8/DEC-806, DEC-829). Amends [ADR-0004](0004-noise-protocol-for-lan.md)

## Context
ADR-0004 chose a 6-digit code and SPAKE2 for the pairing, and Noise for the sessions. It left open how the long-term keys travel once the code is proved, what a wrong code costs, and when a pairing counts. docs/05 also offered a QR.

Six digits are a million values, so everything depends on nobody being able to try many of them, neither against a Mac nor at home against a recording.

## Decision
- **A typed code, no QR.** Six digits from the system's random source, every one as likely. Valid for 2 minutes, the time asleep included, for 3 started attempts and for one use. An attempt counts from its first whole message, before the answer, whatever follows.
- **SPAKE2 (`spake2` 0.4) makes a key, and Noise takes it.** The 32 bytes that SPAKE2 yields are, unchanged, the pre-shared key of `Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s` (`snow`). Both libraries are used as documented. No hash, key derivation or comparison is ours.
- **The key goes in position 0.** The joiner's first Noise message proves the code to the host, and the host's answer proves it to the joiner. Only then does each say its public key, device id and card. With `XXpsk3`, the usual one for XX, both would have said it before the code was checked.
- **What is bound:** the two roles into SPAKE2; the purpose, both long-term keys, the version, the device ids and the cards into Noise.
- **A public key of low order is refused** wherever a key enters, sessions included: anyone can agree with one without a private key.
- **Nothing counts until both have said yes.** The joiner confirms, the host accepts. Each saves first and undoes it if its call fails.

## Alternatives
- A QR: a Mac has no comfortable way of scanning another's screen, and the code has to exist anyway.
- Our own confirmation messages over SPAKE2's key, as RFC 9382 describes: more code of ours in the most delicate place. Noise's authentication does the same job.
- A longer code: safer, and worse to type. Three attempts already keep the odds at 3 in 1,000,000.

## Consequences
- ✅ A recording of a pairing gives nothing to test codes against, and shows no key, id or card.
- ✅ A stranger gets 3 guesses in 1,000,000 for each code. Each time a person types the code at a false Mac, that Mac gets one guess more.
- ❌ Anyone on the network can use up a code's attempts and so prevent a pairing. They gain nothing else.
- ❌ If the host's last word is lost, the host alone counts the two as paired. No protocol avoids it: whoever speaks last never knows if it was heard. It is safe, since the host trusts only the key that proved the code, and the joiner tells the person.
- ❌ `spake2` 0.4 has had no audit, says that it is probably not constant-time, and doesn't refuse points of low order as RFC 9382 asks. Each secret number it uses serves one attempt, and a code allows three.
- ❌ The first four messages and the version's place can't change without two versions failing to tell each other apart. `mrk-net`'s documentation lists what is frozen.
