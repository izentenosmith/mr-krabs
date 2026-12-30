//! Who seals a secret so that only this Mac opens it: its security chip (REQ-804, ADR-0023). The
//! chip's own way in is the shell's, as only macOS has one.

use std::fmt;
use std::time::Duration;

use thiserror::Error;
use zeroize::Zeroizing;

/// Bytes that are wiped when dropped. They can't be printed or cloned.
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// What a sealer gives. Its first byte says which one.
#[derive(Clone, PartialEq, Eq)]
pub struct Sealed(Vec<u8>);

impl Sealed {
    /// The chip, asking nobody.
    pub const BY_CHIP: u8 = 1;

    /// `None` when there is nothing in it, as in a file that was emptied.
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        (!bytes.is_empty()).then_some(Self(bytes))
    }

    pub fn sealer(&self) -> u8 {
        self.0[0]
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sealed {{ by: {}, .. }}", self.sealer())
    }
}

/// What a secret is for. Sealed for one, it doesn't open for another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    DeviceKey,
}

impl Purpose {
    pub fn name(self) -> &'static str {
        match self {
            Self::DeviceKey => "device-key",
        }
    }
}

/// It touches no file, so whatever it answers, it deletes nothing.
pub trait Chip: Send + Sync {
    /// With a new key of the chip for each call.
    fn seal(&self, purpose: Purpose, secret: &Secret, limit: Duration)
    -> Result<Sealed, ChipError>;
    fn open(&self, purpose: Purpose, sealed: &Sealed, limit: Duration)
    -> Result<Secret, ChipError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ChipError {
    #[error("this Mac has no security chip")]
    NoChip,
    /// Also any failure that isn't identified: the next try may work.
    #[error("the security chip did not answer")]
    NotNow,
    /// Said only when it is certain: damaged, cut short, or sealed for another purpose.
    #[error("what was sealed can't be opened")]
    CannotOpen,
    /// A newer app's. It isn't damaged.
    #[error("it was sealed in a way that this version does not know")]
    UnknownFormat,
}
