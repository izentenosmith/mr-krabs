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
            | Kind::NotConnected
            | Kind::HostUnreachable
            | Kind::NetworkDown
            | Kind::NetworkUnreachable => Self::Disconnected,
            other => Self::Io(other),
        }
    }
}

impl NetError {
    /// Why a thread did not start. The system calls it `WouldBlock`, which elsewhere is a timeout.
    pub(crate) fn no_thread(error: io::Error) -> Self {
        Self::Io(error.kind())
    }

    /// Why a connection was not made.
    pub(crate) fn no_connection(error: &io::Error) -> Self {
        // `ENFILE` and `EMFILE`: this Mac has no descriptor left.
        if matches!(error.raw_os_error(), Some(23 | 24)) {
            Self::Io(error.kind())
        } else if error.kind() == io::ErrorKind::TimedOut {
            Self::TimedOut
        } else {
            Self::Unreachable
        }
    }
}

/// `snow` says why in terms that mean nothing to a caller.
impl From<snow::Error> for NetError {
    fn from(error: snow::Error) -> Self {
        match error {
            snow::Error::Rng => Self::Io(io::ErrorKind::Other),
            _ => Self::BadCrypto,
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_fault_of_this_mac_is_not_the_other_ones() {
        // The codes are the same on macOS and Linux.
        let (interrupted, no_descriptors) = (4, 24);
        let os = io::Error::from_raw_os_error;
        assert_eq!(
            NetError::no_thread(io::ErrorKind::WouldBlock.into()).code(),
            "IO"
        );
        assert_eq!(NetError::no_connection(&os(no_descriptors)).code(), "IO");
        assert_eq!(
            NetError::no_connection(&os(interrupted)),
            NetError::Unreachable
        );
        let late = io::ErrorKind::TimedOut.into();
        assert_eq!(NetError::no_connection(&late), NetError::TimedOut);
        assert_eq!(NetError::from(snow::Error::Rng).code(), "IO");
        assert_eq!(NetError::from(snow::Error::Decrypt), NetError::BadCrypto);
    }

    #[test]
    fn losing_the_network_is_a_lost_connection() {
        use io::ErrorKind as Kind;
        for kind in [
            Kind::NetworkDown,
            Kind::NetworkUnreachable,
            Kind::HostUnreachable,
        ] {
            assert_eq!(
                NetError::from(io::Error::from(kind)),
                NetError::Disconnected
            );
        }
    }
}
