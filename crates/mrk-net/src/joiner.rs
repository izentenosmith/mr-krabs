//! The new Mac: its person types the code that the first one shows.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Weak};
use std::time::Duration;

use tracing::info;

use crate::calls::Calls;
use crate::code::TRIES;
use crate::decision::Decision;
use crate::{Closer, Code, Limits, OtherMac, PairingError, ThisMac, proof};

/// Keep one for as long as its person is trying to pair: it counts how often it proved each code,
/// and a new one starts counting again.
pub struct Joiner {
    this_mac: ThisMac,
    limits: Limits,
    calls: Arc<Calls>,
    /// The codes typed, and how often each was proved.
    tried: Vec<(Code, u8)>,
}

impl Joiner {
    pub fn new(this_mac: &ThisMac, limits: Limits) -> Result<Self, PairingError> {
        this_mac.check()?;
        Ok(Self {
            this_mac: this_mac.clone(),
            limits,
            calls: Arc::default(),
            tried: Vec::new(),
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
        let known = |(one, _): &(Code, u8)| is_same(one, code);
        let at = self.tried.iter().position(known).unwrap_or_else(|| {
            self.tried.push((code.clone(), 0));
            self.tried.len() - 1
        });
        if self.tried[at].1 >= TRIES {
            return Err(PairingError::CodeGone);
        }
        let stream = self.calls.connect(address, self.limits.connect)?;
        let proofs = &mut self.tried[at].1;
        let guessed = || *proofs += 1;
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
        let known = self.tried.iter().find(|(one, _)| is_same(one, code));
        TRIES.saturating_sub(known.map_or(0, |(_, proofs)| *proofs))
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

fn is_same(one: &Code, other: &Code) -> bool {
    one.as_bytes() == other.as_bytes()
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
