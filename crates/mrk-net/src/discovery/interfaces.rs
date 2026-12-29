//! Which of this Mac's interfaces are the home network. The default route is never asked: with a
//! VPN it is the tunnel (X-803).

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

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
    /// Whether `other` is an address of its network.
    pub(super) fn reaches(&self, other: Ipv4Addr) -> bool {
        let network = |address: Ipv4Addr| address.to_bits() & self.mask.to_bits();
        network(other) == network(self.address)
    }
}

/// Where the interfaces to use come from: asked every few seconds.
pub type Interfaces = Arc<dyn Fn() -> Vec<Interface> + Send + Sync>;

/// Those of this Mac. None if the system doesn't say.
pub(super) fn of_this_mac() -> Vec<Interface> {
    let all = if_addrs::get_if_addrs().unwrap_or_default().into_iter();
    let ipv4 = all.filter_map(|one| {
        let (IpAddr::V4(address), if_addrs::IfAddr::V4(v4)) = (one.ip(), &one.addr) else {
            return None;
        };
        Some(Interface {
            address,
            mask: v4.netmask,
            is_up: one.is_oper_up(),
            is_point_to_point: one.is_p2p(),
            name: one.name,
        })
    });
    choose(ipv4.collect())
}

/// The Wi-Fi and cable ones, with an address of a private network.
pub fn choose(mut all: Vec<Interface>) -> Vec<Interface> {
    all.retain(|one| {
        one.is_up
            && !one.is_point_to_point
            && HOME.iter().any(|start| one.name.starts_with(start))
            && (one.address.is_private() || one.address.is_link_local())
    });
    all.truncate(MOST);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_reaches_as_far_as_its_mask() {
        let wifi = Interface {
            name: "en0".to_owned(),
            address: Ipv4Addr::new(192, 168, 1, 5),
            mask: Ipv4Addr::new(255, 255, 254, 0),
            is_up: true,
            is_point_to_point: false,
        };
        assert!(wifi.reaches(Ipv4Addr::new(192, 168, 0, 9)));
        assert!(!wifi.reaches(Ipv4Addr::new(192, 168, 2, 9)));
        assert!(!wifi.reaches(Ipv4Addr::new(10, 0, 0, 1)));

        let many = choose(vec![wifi; 20]);
        assert_eq!(many.len(), MOST);
    }

    /// Asks the system and sends nothing. What it has is not said if this fails.
    #[test]
    fn those_of_this_mac_are_private_and_not_loopback() {
        let all = of_this_mac();
        assert!(all.len() <= MOST);
        let is_fit = |one: &Interface| !one.address.is_loopback() && !one.mask.is_unspecified();
        assert!(all.iter().all(is_fit));
    }
}
