# ADR-0022 · Two Macs are paired by a typed 6-digit code, through SPAKE2 and Noise XXpsk0

**Status:** Accepted (M8/DEC-806, DEC-829). Amends [ADR-0004](0004-noise-protocol-for-lan.md)

## Context
ADR-0004 chose a 6-digit code and SPAKE2 for the pairing, and Noise for the sessions. It left open how the long-term keys travel once the code is proved, what a wrong code costs, and when a pairing counts. docs/05 also offered a QR.

Six digits are a million values, so everything depends on nobody being able to try many of them, neither against a Mac nor at home against a recording.

## Decision
- **A typed code, no QR.** Six digits from the system's random source, every one as likely. Valid for 2 minutes, the time asleep included, for 3 started attempts and for one use. An attempt counts from its first whole message, before the answer, whatever follows. The new Mac counts too, and never proves the same code a fourth time, whatever came of the others and also after a cancel (M8/N-804). It counts in however many windows, for the 2 minutes after the code was first proved, when it has ended by itself.
- **SPAKE2 (`spake2` 0.4) makes a key, and Noise takes it.** The 32 bytes that SPAKE2 yields are, unchanged, the pre-shared key of `Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s` (`snow`). Both libraries are used as documented. No hash, key derivation or comparison is ours.
- **The key goes in position 0.** The joiner's first Noise message proves the code to the host, and the host's answer proves it to the joiner. Only then does each say its public key, device id and card. With `XXpsk3`, the usual one for XX, both would have said it before the code was checked.
- **What is bound:** the two roles into SPAKE2; the purpose, both long-term keys, the version, the device ids and the cards into Noise.
- **A public key of low order is refused** wherever a key enters, sessions included: anyone can agree with one without a private key. So is one with the bit that X25519 ignores set, or one Mac could look like two.
- **Nothing counts until both have said yes.** The joiner confirms, the host accepts. Each saves first and undoes it if its call fails.

## Alternatives
- A QR: a Mac has no comfortable way of scanning another's screen, and the code has to exist anyway.
- Our own confirmation messages over SPAKE2's key, as RFC 9382 describes: more code of ours in the most delicate place. Noise's authentication does the same job.
- A longer code: safer, and worse to type. The attempts already keep the odds at 6 in 1,000,000 or less.
- Hearing several first messages at once, so that silent connections can't queue: more state around the count, for nothing gained, since whoever is on the network can always use up the three attempts.

## Consequences
- ✅ A recording of a pairing gives nothing to test codes against, and shows no key, id or card.
- ✅ A stranger gets at most 6 guesses in 1,000,000 for each code: 3 against the first Mac, and one each time the person types it at a false Mac, up to 3 in the 2 minutes after it was first proved, in however many windows.
- ❌ Anyone on the network can prevent a pairing: by using up a code's attempts, or with silent connections, which are served one at a time and cost up to 2 seconds each. Five in a row outlast the joiner's 10 seconds. They gain nothing else.
- ❌ If the Mac sleeps and its clock is then set back by about as long, both clocks count too little and the code outlives its 2 minutes. The three attempts still hold.
- ❌ If the host's last word is lost, the host alone counts the two as paired. It says no such word when 10 seconds have passed since it heard the confirmation. No protocol avoids it: whoever speaks last never knows if it was heard. It is safe, since the host trusts only the key that proved the code, and the joiner tells the person.
- ❌ The joiner saves before it confirms, so if its app closes or fails in the up to 10 seconds of confirming, it opens again with the first Mac in its list, though that one may have saved nothing. Unpairing it mends that. Marking the pairing as unfinished would only move the fault: failing after the host accepted would leave the host alone. It ends when the two Macs settle whose data stays, since one that never did won't count as paired. Until then the rule that keeps it harmless is that a `device` row with `paired_at` empty is never enough to send or accept data.
- ❌ `spake2` 0.4 has had no audit, says that it is probably not constant-time, and doesn't refuse points of low order as RFC 9382 asks. Each secret number it uses serves one attempt, and a code allows three.
- ❌ The first four messages, the fifth's encryption and size limit, and the version's place can't change without two versions failing to tell each other apart. `mrk-net`'s documentation lists what is frozen.
