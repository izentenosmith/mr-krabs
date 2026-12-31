//! What two Macs tell each other of the exchange itself, one byte each (docs/05).

use crate::NetError;

/// Goes no further until the next connection. The cause stays on the Mac that says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// It doesn't take what the other Mac sends.
    Taking = 1,
    /// It can't go on sending.
    Sending = 2,
}

/// Why the one that says it closes the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Farewell {
    /// It is no longer paired with the other Mac.
    Unpaired = 1,
    /// The other Mac has to update.
    UpdateYours = 2,
    /// The one that says it has to update.
    UpdateMine = 3,
    OtherHousehold = 4,
    /// The one that says it went back to an earlier copy, and has to pair again.
    PairAgain = 5,
}

/// About joining the household.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinWord {
    /// It has everything it lacked, and can no longer cancel.
    Staying = 1,
    /// It isn't joining after all.
    Leaving = 2,
}

/// The byte in a frame's body that may only be one of these.
fn known<T: Copy>(all: &[(u8, T)], body: &[u8]) -> Result<T, NetError> {
    let found = all.iter().find(|(byte, _)| body == [*byte]);
    found.map(|(_, it)| *it).ok_or(NetError::Malformed)
}

impl Stop {
    pub(crate) fn read(body: &[u8]) -> Result<Self, NetError> {
        known(
            &[Self::Taking, Self::Sending].map(|it| (it as u8, it)),
            body,
        )
    }
}

impl Farewell {
    pub(crate) fn read(body: &[u8]) -> Result<Self, NetError> {
        let all = [
            Self::Unpaired,
            Self::UpdateYours,
            Self::UpdateMine,
            Self::OtherHousehold,
            Self::PairAgain,
        ];
        known(&all.map(|it| (it as u8, it)), body)
    }
}

impl JoinWord {
    pub(crate) fn read(body: &[u8]) -> Result<Self, NetError> {
        known(
            &[Self::Staying, Self::Leaving].map(|it| (it as u8, it)),
            body,
        )
    }
}
