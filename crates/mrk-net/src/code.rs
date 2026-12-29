use std::fmt;

use zeroize::Zeroizing;

use crate::PairingError;
use crate::host::todo;

/// The six digits one Mac shows and a person types on the other. Wiped when dropped.
#[derive(Clone)]
pub struct Code(Zeroizing<[u8; 6]>);

impl Code {
    pub fn parse(_text: &str) -> Result<Self, PairingError> {
        todo()
    }

    /// For the screen only.
    pub fn digits(&self) -> &str {
        std::str::from_utf8(&self.0[..]).unwrap_or_default()
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Code { .. }")
    }
}
