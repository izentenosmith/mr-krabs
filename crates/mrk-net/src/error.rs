use std::io;

use thiserror::Error;

/// Why a connection was not made, or ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NetError {
    #[error("no Mac answers at that address")]
    Unreachable,
    #[error("the other Mac took too long")]
    TimedOut,
    #[error("closed on this Mac")]
    Closed,
    #[error("the connection was lost")]
    Disconnected,
    #[error("the other Mac is not paired with this one")]
    UnknownPeer,
    #[error("the other Mac says this one is not paired")]
    RefusedByPeer,
    /// The transport versions differ; the lower one has to update.
    #[error("the two Macs run different versions")]
    UpdateNeeded { this_mac: bool },
    #[error("a message is larger than allowed")]
    TooLarge,
    #[error("a message can't be read")]
    Malformed,
    /// Forged, altered, repeated or out of order.
    #[error("a message fails its authentication")]
    BadCrypto,
    #[error("network error: {0}")]
    Io(io::ErrorKind),
}

impl NetError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "UNREACHABLE",
            Self::TimedOut => "TIMED_OUT",
            Self::Closed => "CLOSED",
            Self::Disconnected => "DISCONNECTED",
            Self::UnknownPeer => "UNKNOWN_PEER",
            Self::RefusedByPeer => "REFUSED_BY_PEER",
            Self::UpdateNeeded { .. } => "UPDATE_NEEDED",
            Self::TooLarge => "TOO_LARGE",
            Self::Malformed => "MALFORMED",
            Self::BadCrypto => "BAD_CRYPTO",
            Self::Io(_) => "IO",
        }
    }
}

impl From<io::Error> for NetError {
    fn from(error: io::Error) -> Self {
        use io::ErrorKind as Kind;
        match error.kind() {
            Kind::TimedOut | Kind::WouldBlock => Self::TimedOut,
            Kind::UnexpectedEof
            | Kind::ConnectionReset
            | Kind::ConnectionAborted
            | Kind::BrokenPipe
            | Kind::NotConnected => Self::Disconnected,
            other => Self::Io(other),
        }
    }
}

/// `snow` says why in terms that mean nothing to a caller.
impl From<snow::Error> for NetError {
    fn from(_: snow::Error) -> Self {
        Self::BadCrypto
    }
}
