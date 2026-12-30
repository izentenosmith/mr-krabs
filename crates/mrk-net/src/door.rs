//! Who may connect to an open port (docs/05): with a VPN, or a public address, a port of every
//! address is open to more than the home network.

use std::net::{SocketAddr, TcpStream};

use crate::discovery::{Interface, Interfaces};

/// Looks at a connection before it costs anything.
pub(crate) enum Door {
    /// The port is of one address, and whoever chose it knows who gets there.
    Open,
    /// The port is of every address, and only the home network is served.
    Home(Interfaces),
}

impl Door {
    pub(crate) fn of(address: SocketAddr, interfaces: Interfaces) -> Self {
        if address.ip().is_unspecified() {
            Self::Home(interfaces)
        } else {
            Self::Open
        }
    }

    /// Both ends count: through a tunnel anyone can reach the address this Mac has at home. The
    /// interfaces are read each time, since the Mac may be in another place by now.
    pub(crate) fn admits(&self, stream: &TcpStream) -> bool {
        let Self::Home(interfaces) = self else {
            return true;
        };
        let (Ok(SocketAddr::V4(here)), Ok(SocketAddr::V4(there))) =
            (stream.local_addr(), stream.peer_addr())
        else {
            return false;
        };
        let is_home = |one: &Interface| one.address == *here.ip() && one.reaches(*there.ip());
        interfaces().iter().any(is_home)
    }
}
