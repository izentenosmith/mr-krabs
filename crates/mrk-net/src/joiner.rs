//! The new Mac: its person types the code that the first one shows.

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tracing::info;

use crate::calls::Calls;
use crate::code::TRIES;
use crate::decision::Decision;
use crate::{Closer, Code, Limits, OtherMac, PairingError, ThisMac, proof};

/// Keep one for as long as its person is trying to pair: it counts the attempts, and a new one starts
/// counting again.
pub struct Joiner {
    this_mac: ThisMac,
    limits: Limits,
    calls: Arc<Calls>,
    /// The codes typed, and the attempts started with each.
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

    /// Tries this code once, without waiting: a person types it each time. An attempt gives whoever
    /// is at that address one guess at the code, so after three with the same one, whatever came of
    /// them, it is refused with [`PairingError::CodeGone`] and nobody is dialled.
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
        let known = |(one, _): &(Code, u8)| one.as_bytes() == code.as_bytes();
        let at = self.tried.iter().position(known).unwrap_or_else(|| {
            self.tried.push((code.clone(), 0));
            self.tried.len() - 1
        });
        if self.tried[at].1 >= TRIES {
            return Err(PairingError::CodeGone);
        }
        let stream = self.calls.connect(address, self.limits.connect)?;
        // Someone is there. Counted before anything is said, as the host does.
        self.tried[at].1 += 1;
        let (other_mac, noise) = proof::join(&stream, &self.this_mac, code, self.limits.join)?;
        Ok(JoinerPairing {
            other_mac,
            decision: Decision::of_joiner(stream, noise, &self.limits)?,
            answer: self.limits.answer,
        })
    }

    /// Ends the attempt in progress and refuses the next ones. A pairing already given goes on.
    pub fn closer(&self) -> Closer {
        Closer::of_calls(&self.calls)
    }
}

/// The first Mac, which proved the code too, waiting for this one's person. Nothing counts yet.
/// Dropping it ends it.
pub struct JoinerPairing {
    other_mac: OtherMac,
    decision: Decision,
    answer: Duration,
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
    /// After [`PairingError::NoAnswer`] the first Mac may count the two as paired.
    pub fn confirm(self) -> Result<OtherMac, PairingError> {
        self.decision.confirm(self.answer)?;
        Ok(self.other_mac)
    }

    /// The reason is the caller's, or [`CANCELLED`](crate::CANCELLED). Returns once the other Mac
    /// has it, or shortly after.
    pub fn refuse(self, reason: u8) {
        self.decision.refuse(reason);
    }

    pub fn closer(&self) -> Closer {
        self.decision.closer()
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
