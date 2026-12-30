//! Which of this Mac's interfaces are the home network. The default route is never asked: with a
//! VPN it is the tunnel (X-803).

use std::net::Ipv4Addr;
use std::sync::Arc;

use if_addrs::IfAddr;

/// How many are used at once.
pub(super) const MOST: usize = 8;

/// How the names of Wi-Fi and cable begin.
const HOME: &[&str] = if cfg!(target_os = "macos") {
    &["en"]
} else {
    &["en", "eth", "wl"]
};

/// One address of one interface.
#[derive(Clone, PartialEq, Eq)]
pub struct Interface {
    pub name: String,
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub is_up: bool,
    pub is_point_to_point: bool,
}

impl Interface {
    /// Whether `other` can be a device of its network: neither the network's own address, the first
    /// one, nor the last, which is everybody's.
    pub(crate) fn reaches(&self, other: Ipv4Addr) -> bool {
        let mask = self.mask.to_bits();
        let network = |address: Ipv4Addr| address.to_bits() & mask;
        let device = other.to_bits() & !mask;
        network(other) == network(self.address) && device != 0 && device != !mask
    }
}

/// Where the interfaces to use come from: asked every few seconds.
pub type Interfaces = Arc<dyn Fn() -> Vec<Interface> + Send + Sync>;

/// Those of this Mac that are the home network, as they are at each call.
pub(crate) fn home_interfaces() -> Interfaces {
    Arc::new(of_this_mac)
}

/// None if the system doesn't say.
fn of_this_mac() -> Vec<Interface> {
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    choose(all.into_iter().filter_map(from_system).collect())
}

/// `None` for an IPv6 address.
fn from_system(one: if_addrs::Interface) -> Option<Interface> {
    let IfAddr::V4(v4) = &one.addr else {
        return None;
    };
    Some(Interface {
        address: v4.ip,
        mask: v4.netmask,
        is_up: one.is_oper_up(),
        is_point_to_point: one.is_p2p(),
        name: one.name,
    })
}

/// The Wi-Fi and cable ones, with a private address or one they gave themselves.
pub fn choose(mut all: Vec<Interface>) -> Vec<Interface> {
    all.retain(|one| {
        one.is_up
            && !one.is_point_to_point
            && HOME.iter().any(|start| one.name.starts_with(start))
            && !one.mask.is_unspecified() // Unknown: every address would be of its network.
            && (one.address.is_private() || one.address.is_link_local())
    });
    all.truncate(MOST);
    all
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use if_addrs::{IfOperStatus, Ifv4Addr, Ifv6Addr};
    use pretty_assertions::assert_eq;

    use super::*;

    fn wifi(address: [u8; 4], mask: [u8; 4]) -> Interface {
        Interface {
            name: "en0".to_owned(),
            address: address.into(),
            mask: mask.into(),
            is_up: true,
            is_point_to_point: false,
        }
    }

    #[test]
    fn a_network_reaches_as_far_as_its_mask() {
        let wifi = wifi([192, 168, 1, 5], [255, 255, 254, 0]);
        assert!(wifi.reaches(Ipv4Addr::new(192, 168, 0, 9)));
        assert!(!wifi.reaches(Ipv4Addr::new(192, 168, 2, 9)));
        assert!(!wifi.reaches(Ipv4Addr::new(10, 0, 0, 1)));
    }

    #[test]
    fn eight_at_most_and_none_without_a_mask() {
        let (fine, given_by_itself) = ([255, 255, 0, 0], [169, 254, 7, 7]);
        assert_eq!(choose(vec![wifi([10, 0, 0, 5], fine); 20]).len(), 8);
        assert_eq!(choose(vec![wifi(given_by_itself, fine)]).len(), 1);
        assert_eq!(choose(vec![wifi([10, 0, 0, 5], [0; 4])]).len(), 0);
    }

    /// Asks the system and sends nothing.
    #[test]
    fn those_of_this_machine_are_fit_to_use() {
        let all = of_this_mac();
        assert!(all.len() <= 8);
        assert!(all == choose(all.clone()));
        assert!(all.iter().all(|one| !one.address.is_loopback()));
    }

    #[test]
    fn what_the_system_says_of_an_interface_is_kept() {
        let of_system = |addr, oper_status, is_p2p| if_addrs::Interface {
            name: "en0".to_owned(),
            addr,
            index: Some(4),
            oper_status,
            is_p2p,
        };
        let v4 = || {
            IfAddr::V4(Ifv4Addr {
                ip: Ipv4Addr::new(192, 168, 1, 5),
                netmask: Ipv4Addr::new(255, 255, 255, 0),
                prefixlen: 24,
                broadcast: None,
            })
        };
        let up = from_system(of_system(v4(), IfOperStatus::Up, false));
        let expected = wifi([192, 168, 1, 5], [255, 255, 255, 0]);
        assert!(up.as_ref() == Some(&expected));
        assert_eq!(choose(up.into_iter().collect()).len(), 1);

        let down = from_system(of_system(v4(), IfOperStatus::Down, false)).unwrap();
        assert!(!down.is_up);
        let tunnel = from_system(of_system(v4(), IfOperStatus::Up, true)).unwrap();
        assert!(tunnel.is_point_to_point);
        let v6 = IfAddr::V6(Ifv6Addr {
            ip: Ipv6Addr::LOCALHOST,
            netmask: Ipv6Addr::UNSPECIFIED,
            prefixlen: 128,
            broadcast: None,
        });
        assert!(from_system(of_system(v6, IfOperStatus::Up, false)).is_none());
    }
}
