//! The new Mac: its person types the code that the first one shows.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use tracing::info;

use crate::calls::Calls;
use crate::code::{Moment, TRIES};
use crate::decision::Decision;
use crate::{Closer, Code, Limits, OtherMac, PairingError, ThisMac, lock, proof};

/// It counts how often it proved each code, and a new one starts counting again, unless it goes on
/// counting in the same [`Tries`]: keep those for as long as the app is open.
pub struct Joiner {
    this_mac: ThisMac,
    limits: Limits,
    calls: Arc<Calls>,
    tries: Tries,
}

/// How often each code was proved, for as long as it can be good. A copy counts in the same place.
#[derive(Clone, Default)]
pub struct Tries(Arc<Mutex<Vec<Tried>>>);

struct Tried {
    code: Code,
    proofs: u8,
    /// When it was first proved. The code was made before that, so it ends before `code_life` has
    /// passed since.
    since: Moment,
}

impl Tries {
    fn left(&self, code: &Code, code_life: Duration) -> u8 {
        let all = lock(&self.0);
        let known = all.iter().find(|one| one.is_of(code, code_life));
        TRIES.saturating_sub(known.map_or(0, |one| one.proofs))
    }

    fn count(&self, code: &Code, code_life: Duration) {
        let mut all = lock(&self.0);
        all.retain(|one| one.can_be_good(code_life));
        if let Some(known) = all.iter_mut().find(|one| one.is_of(code, code_life)) {
            known.proofs += 1;
            return;
        }
        all.push(Tried {
            code: code.clone(),
            proofs: 1,
            since: Moment::now(),
        });
    }
}

impl Tried {
    fn can_be_good(&self, code_life: Duration) -> bool {
        Moment::now().since(self.since) < code_life
    }

    fn is_of(&self, code: &Code, code_life: Duration) -> bool {
        self.code.as_bytes() == code.as_bytes() && self.can_be_good(code_life)
    }
}

impl Joiner {
    pub fn new(this_mac: &ThisMac, limits: Limits) -> Result<Self, PairingError> {
        Self::counting_in(&Tries::default(), this_mac, limits)
    }

    /// Goes on counting where the joiners before it stopped, if they counted in the same `tries`.
    pub fn counting_in(
        tries: &Tries,
        this_mac: &ThisMac,
        limits: Limits,
    ) -> Result<Self, PairingError> {
        this_mac.check()?;
        Ok(Self {
            this_mac: this_mac.clone(),
            limits,
            calls: Arc::default(),
            tries: tries.clone(),
        })
    }

    /// Tries this code once, without waiting: a person types it each time. Proving it gives whoever
    /// is at that address one guess at the code, so after three proofs of the same one, whatever came
    /// of them, it is refused with [`PairingError::CodeGone`] and nobody is dialled.
    pub fn next(
        &mut self,
        address: SocketAddr,
        code: &Code,
    ) -> Result<JoinerPairing, PairingError> {
        let pairing = self.attempt(address, code);
        match &pairing {
            Ok(_) => info!("pairing code proved"),
            Err(e) => info!(code = e.code(), "pairing attempt failed"),
        }
        self.calls.finish()?;
        pairing
    }

    fn attempt(&mut self, address: SocketAddr, code: &Code) -> Result<JoinerPairing, PairingError> {
        if self.tries_left(code) == 0 {
            return Err(PairingError::CodeGone);
        }
        let stream = self.calls.connect(address, self.limits.connect)?;
        let guessed = || self.tries.count(code, self.limits.code_life);
        let limit = self.limits.join;
        let (other_mac, noise) = proof::join(&stream, &self.this_mac, code, limit, guessed)?;
        Ok(JoinerPairing {
            other_mac,
            decision: Arc::new(Decision::of_joiner(stream, noise, &self.limits)?),
        })
    }

    /// How often this code can still be proved. After [`PairingError::WrongCode`] it is what the
    /// person has left; an attempt that ended before a proof costs nothing.
    pub fn tries_left(&self, code: &Code) -> u8 {
        self.tries.left(code, self.limits.code_life)
    }

    /// Lets it dial again after its [`Closer`] was used, as when a person cancels and tries once
    /// more. The attempts stay counted; closers taken before no longer do anything.
    pub fn reopen(&mut self) {
        self.calls = Arc::default();
    }

    /// Ends the attempt in progress and refuses the next ones, until [`reopen`](Self::reopen). A pairing already given goes on.
    pub fn closer(&self) -> Closer {
        Closer::of_calls(&self.calls)
    }
}

/// The first Mac, which proved the code too, waiting for this one's person. Nothing counts yet.
/// Dropping it ends it.
pub struct JoinerPairing {
    other_mac: OtherMac,
    decision: Arc<Decision>,
}

impl JoinerPairing {
    pub fn other_mac(&self) -> &OtherMac {
        &self.other_mac
    }

    /// Waits up to `wait` for the other Mac to end it, which is the error.
    pub fn check(&self, wait: Duration) -> Result<(), PairingError> {
        self.decision.check(wait)
    }

    /// Confirms, and waits for the first Mac to accept. Save it first, and undo it if this fails.
    /// After [`PairingError::NoAnswer`] the first Mac may count the two as paired. To cancel
    /// meanwhile, take a [`refuser`](Self::refuser) first.
    pub fn confirm(self) -> Result<OtherMac, PairingError> {
        self.decision.confirm()?;
        Ok(self.other_mac)
    }

    /// The reason is the caller's, or [`CANCELLED`](crate::CANCELLED). Returns once the other Mac
    /// has it, or shortly after.
    pub fn refuse(self, reason: u8) {
        self.decision.refuse(reason);
    }

    pub fn refuser(&self) -> Refuser {
        Refuser(Arc::downgrade(&self.decision))
    }

    pub fn closer(&self) -> Closer {
        self.decision.closer()
    }
}

/// Refuses from another thread while [`JoinerPairing::confirm`] waits. It doesn't keep the pairing
/// open.
#[derive(Clone)]
pub struct Refuser(Weak<Decision>);

impl Refuser {
    /// As [`JoinerPairing::refuse`]. It comes too late if the first Mac has accepted: what `confirm`
    /// returns is what counts.
    pub fn refuse(&self, reason: u8) {
        if let Some(decision) = self.0.upgrade() {
            decision.refuse(reason);
        }
    }
}

impl fmt::Debug for Refuser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Refuser { .. }")
    }
}

impl fmt::Debug for Joiner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Joiner { .. }")
    }
}

impl fmt::Debug for JoinerPairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JoinerPairing { .. }")
    }
}
