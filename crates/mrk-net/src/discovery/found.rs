//! The Macs found. Whatever is announced, they are few, in the order found, and forgotten in time.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use super::packet::Said;
use super::{FoundMac, MacId};
use crate::code::Moment;

const MOST_MACS: usize = 16;
/// From one address, so that one device can't take all the places.
const MOST_MACS_THERE: usize = 2;
const MOST_ADDRESSES: usize = 4;

#[derive(Default)]
pub(super) struct Found(Vec<Mac>);

struct Mac {
    id: MacId,
    /// Never empty. The first one rules the name and the code.
    places: Vec<Place>,
}

struct Place {
    address: Ipv4Addr,
    said: Said,
    heard: Moment,
    life: Duration,
}

impl Found {
    /// `from` is where the packet came from, not what it says.
    pub(super) fn hear(&mut self, said: Said, from: Ipv4Addr, life: Duration, now: Moment) {
        self.forget(now);
        let id = said.id;
        let place = Place {
            address: from,
            said,
            heard: now,
            life,
        };
        let there = self.0.iter().filter(|mac| mac.is_at(from)).count();
        let Some(mac) = self.0.iter_mut().find(|mac| mac.id == id) else {
            if self.0.len() < MOST_MACS && there < MOST_MACS_THERE {
                let places = vec![place];
                self.0.push(Mac { id, places });
            }
            return;
        };
        match mac.places.iter().position(|known| known.address == from) {
            Some(n) => mac.places[n] = place,
            None if mac.places.len() < MOST_ADDRESSES && there < MOST_MACS_THERE => {
                mac.places.push(place);
            }
            None => {}
        }
    }

    /// Whether a Mac in the list has this address.
    pub(super) fn is_there(&self, address: Ipv4Addr) -> bool {
        self.0.iter().any(|mac| mac.is_at(address))
    }

    pub(super) fn goodbye(&mut self, id: MacId, from: Ipv4Addr) {
        self.keep(|place| place.said.id != id || place.address != from);
    }

    pub(super) fn forget(&mut self, now: Moment) {
        self.keep(|place| now.since(place.heard) < place.life);
    }

    /// Forgets those at the addresses that this Mac no longer reaches.
    pub(super) fn keep_at(&mut self, is_reached: impl Fn(Ipv4Addr) -> bool) {
        self.keep(|place| is_reached(place.address));
    }

    fn keep(&mut self, is_kept: impl Fn(&Place) -> bool) {
        for mac in &mut self.0 {
            mac.places.retain(&is_kept);
        }
        self.0.retain(|mac| !mac.places.is_empty());
    }

    pub(super) fn macs(&self) -> Vec<FoundMac> {
        let shown = |mac: &Mac| FoundMac {
            id: mac.id,
            addresses: mac.places.iter().map(Place::to_dial).collect(),
            code: mac.places[0].said.code.clone(),
        };
        self.0.iter().map(shown).collect()
    }
}

impl Mac {
    fn is_at(&self, address: Ipv4Addr) -> bool {
        self.places.iter().any(|place| place.address == address)
    }
}

impl Place {
    fn to_dial(&self) -> SocketAddr {
        (self.address, self.said.port).into()
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    use super::super::{CodeMark, ReadableName, ShownCode};
    use super::*;

    const LIFE: Duration = Duration::from_secs(120);

    fn at(n: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 168, 1, n)
    }

    fn said(id: u8, port: u16, name: &str) -> Said {
        let code = ReadableName::new(name).map(|name| ShownCode {
            name,
            mark: CodeMark([id; 4]),
        });
        let id = MacId([id; 16]);
        Said { id, port, code }
    }

    /// Each Mac's number, its addresses' last numbers and its name.
    fn seen(found: &Found) -> Vec<(u8, Vec<u8>, String)> {
        let last = |a: &SocketAddr| match a {
            SocketAddr::V4(a) => a.ip().octets()[3],
            SocketAddr::V6(_) => panic!("IPv6"),
        };
        let name = |mac: &FoundMac| mac.code.as_ref().map(|c| c.name.as_str().to_owned());
        let macs = found.macs().into_iter();
        macs.map(|mac| {
            let addresses = mac.addresses.iter().map(last).collect();
            (mac.id.0[0], addresses, name(&mac).unwrap_or_default())
        })
        .collect()
    }

    #[test]
    fn the_first_address_of_a_mac_rules_its_name_and_code() {
        let (mut found, now) = (Found::default(), Moment::now());
        found.hear(said(1, 5_000, "Mac de Ana"), at(5), LIFE, now);
        for _ in 0..2 {
            found.hear(said(1, 6_000, "Impostor"), at(66), LIFE, now);
        }
        assert_eq!(seen(&found), [(1, vec![5, 66], "Mac de Ana".to_owned())]);
        assert_eq!(found.macs()[0].addresses[1].port(), 6_000);

        // Nor can it say goodbye for the first.
        found.goodbye(MacId([1; 16]), at(66));
        assert_eq!(seen(&found), [(1, vec![5], "Mac de Ana".to_owned())]);
        // Once the first is gone, what the next said itself counts.
        found.hear(said(1, 6_000, "Nuevo nombre"), at(66), LIFE, now);
        found.goodbye(MacId([1; 16]), at(5));
        assert_eq!(seen(&found), [(1, vec![66], "Nuevo nombre".to_owned())]);
    }

    #[test]
    fn each_address_is_forgotten_at_its_own_time() {
        let (mut found, start) = (Found::default(), Moment::now());
        found.hear(said(1, 5_000, "Mac de Ana"), at(5), LIFE, start);
        found.hear(said(1, 5_000, "Mac de Ana"), at(6), LIFE, start.later(60));
        found.forget(start.later(119));
        assert_eq!(seen(&found)[0].1, [5, 6]);
        found.forget(start.later(120));
        assert_eq!(seen(&found)[0].1, [6]);
        // Heard again, it lives again, and the other rules now.
        found.hear(said(1, 5_000, "Otro"), at(5), LIFE, start.later(121));
        assert_eq!(seen(&found), [(1, vec![6, 5], "Mac de Ana".to_owned())]);
        found.forget(start.later(180));
        assert_eq!(seen(&found)[0].1, [5]);
        found.keep_at(|address| address != at(5));
        assert_eq!(seen(&found), []);
    }

    #[test]
    fn one_device_takes_two_places_and_leaves_the_rest() {
        let (mut found, now) = (Found::default(), Moment::now());
        for id in 0..200 {
            found.hear(said(id, 5_000, "Falso"), at(66), LIFE, now);
        }
        found.hear(said(201, 5_000, "Mac de Ana"), at(5), LIFE, now);
        // Nor does it add itself to the others.
        found.hear(said(201, 5_000, "Mac de Ana"), at(66), LIFE, now);
        let ids: Vec<_> = seen(&found).into_iter().map(|mac| (mac.0, mac.1)).collect();
        assert_eq!(ids, [(0, vec![66]), (1, vec![66]), (201, vec![5])]);
    }

    proptest! {
        #[test]
        fn whatever_is_heard_the_list_keeps_its_limits_and_its_order(
            all in proptest::collection::vec((0..40u8, 0..30u8, 0..200u64, 0..8u8), 0..400)
        ) {
            let (mut found, start) = (Found::default(), Moment::now());
            let mut time = 0;
            let mut before = Vec::new();
            for (id, from, wait, what) in all {
                time += wait / 20;
                match what {
                    0 => found.goodbye(MacId([id; 16]), at(from)),
                    _ => found.hear(said(id, 5_000, "Mac"), at(from), LIFE, start.later(time)),
                }
                let macs = seen(&found);
                prop_assert!(macs.len() <= 16);
                prop_assert!(macs.iter().all(|m| (1..=4).contains(&m.1.len())));
                for from in 0..30 {
                    let there = macs.iter().filter(|m| m.1.contains(&from)).count();
                    prop_assert!(there <= 2);
                }
                let ids: Vec<u8> = macs.iter().map(|m| m.0).collect();
                let stayed: Vec<u8> = before.iter().copied().filter(|b| ids.contains(b)).collect();
                // One that left and came back at once is last, and can only be the one heard.
                let others = |all: &[u8]| all.iter().copied().filter(|b| *b != id).collect::<Vec<_>>();
                prop_assert_eq!(others(&stayed), others(&ids));
                before = ids;
            }
        }
    }
}
