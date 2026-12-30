//! A chip for the tests, behind the feature `fake-chip`: no app that is built has it. It seals with
//! a secret in memory, and fails in each way it is told to.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::chip::{Chip, ChipError, Purpose, Sealed, Secret};
use crate::support::lock;

const NONCE: usize = 16;
const TAG: usize = 32;

/// Each one is another Mac's: none opens what another sealed.
pub struct FakeChip {
    sealer: u8,
    mac: [u8; 32],
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    failure: Option<ChipError>,
    takes: Duration,
    /// The limit of each call.
    limits: Vec<Duration>,
}

impl Default for FakeChip {
    fn default() -> Self {
        Self::sealing_as(Sealed::BY_CHIP)
    }
}

impl FakeChip {
    /// Another way of sealing, by the first byte that it gives.
    pub fn sealing_as(sealer: u8) -> Self {
        Self {
            sealer,
            mac: Sha256::digest(Uuid::now_v7()).into(),
            state: Mutex::default(),
        }
    }

    /// Every call, until it is told `None`.
    pub fn fail(&self, failure: Option<ChipError>) {
        lock(&self.state).failure = failure;
    }

    /// How long each call takes. Beyond its limit, it is `NotNow`.
    pub fn take(&self, takes: Duration) {
        lock(&self.state).takes = takes;
    }

    /// The limit that each call was given, in order.
    pub fn limits(&self) -> Vec<Duration> {
        lock(&self.state).limits.clone()
    }

    /// As [`Chip::seal`], for any purpose.
    pub fn seal_for(&self, purpose: &str, secret: &[u8]) -> Sealed {
        let nonce = Sha256::digest(Uuid::now_v7());
        let mut out = vec![self.sealer];
        out.extend(&nonce[..NONCE]);
        let hidden = self.mask(&nonce[..NONCE], secret);
        out.extend(&hidden);
        out.extend(self.tag(purpose, &out));
        Sealed::new(out).expect("it has its first byte")
    }

    fn answer(&self, limit: Duration) -> Result<(), ChipError> {
        let mut state = lock(&self.state);
        state.limits.push(limit);
        let (failure, takes) = (state.failure, state.takes);
        drop(state);
        thread::sleep(takes.min(limit));
        if takes > limit {
            return Err(ChipError::NotNow);
        }
        failure.map_or(Ok(()), Err)
    }

    /// Hides `bytes`, or shows them again.
    fn mask(&self, nonce: &[u8], bytes: &[u8]) -> Vec<u8> {
        let blocks = bytes.chunks(32).zip(0_u32..);
        let masked = blocks.flat_map(|(block, n)| {
            let key = Sha256::new().chain_update(self.mac).chain_update(nonce);
            let key = key.chain_update(n.to_be_bytes()).finalize();
            let pairs = block.iter().zip(key).map(|(byte, key)| byte ^ key);
            pairs.collect::<Vec<_>>()
        });
        masked.collect()
    }

    fn tag(&self, purpose: &str, sealed: &[u8]) -> [u8; TAG] {
        let tag = Sha256::new().chain_update(sealed).chain_update(self.mac);
        tag.chain_update(purpose).finalize().into()
    }
}

impl Chip for FakeChip {
    fn seal(
        &self,
        purpose: Purpose,
        secret: &Secret,
        limit: Duration,
    ) -> Result<Sealed, ChipError> {
        self.answer(limit)?;
        Ok(self.seal_for(purpose.name(), secret.as_bytes()))
    }

    fn open(
        &self,
        purpose: Purpose,
        sealed: &Sealed,
        limit: Duration,
    ) -> Result<Secret, ChipError> {
        self.answer(limit)?;
        if sealed.sealer() != self.sealer {
            return Err(ChipError::UnknownFormat);
        }
        let (body, tag) = sealed
            .as_bytes()
            .split_last_chunk::<TAG>()
            .filter(|(body, _)| body.len() > NONCE)
            .ok_or(ChipError::CannotOpen)?;
        if self.tag(purpose.name(), body) != *tag {
            return Err(ChipError::CannotOpen);
        }
        let (nonce, hidden) = body[1..].split_at(NONCE);
        Ok(Secret::new(self.mask(nonce, hidden)))
    }
}
