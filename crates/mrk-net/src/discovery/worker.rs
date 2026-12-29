//! The one thread: it does what is ordered, on time, and listens in between.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use tracing::debug;

use super::found::Found;
use super::link::Link;
use super::packet::{self, Heard, LARGEST, Said};
use super::{MacId, Nearby, Network, Shared, Ticket, interfaces};
use crate::code::Moment;
use crate::lock;

/// Between looks at the sockets when nothing comes. An order cuts it short.
const REST: Duration = Duration::from_millis(100);
const TELL_EVERY: Duration = Duration::from_millis(250);
const GOODBYE_AGAIN: Duration = Duration::from_millis(250);
/// Packets looked at in a second: from one address, and in all. The rest are dropped unread.
const FROM_ONE: u32 = 20;
const FROM_ALL: u32 = 200;

pub(super) struct Worker {
    id: MacId,
    shared: Arc<Shared>,
    links: Vec<Link>,
    found: Found,
    budget: Budget,
    announcing: Option<(Ticket, Said)>,
    is_searching: bool,
    /// The goodbye to say once more, and when.
    farewell: Option<(Said, Instant)>,
    announce: Timer,
    ask: Timer,
    look: Instant,
    tell: Instant,
    network: Network,
}

/// When to do something next, and how long to wait after that.
struct Timer {
    at: Instant,
    wait: Duration,
}

impl Timer {
    /// Whether it is time; if so, `then` gives the wait after the coming one.
    fn rings(&mut self, now: Instant, then: impl FnOnce(Duration) -> Duration) -> bool {
        let rings = now >= self.at;
        if rings {
            self.at = now + self.wait;
            self.wait = then(self.wait);
        }
        rings
    }
}

impl Worker {
    pub(super) fn new(id: MacId, shared: Arc<Shared>) -> Self {
        let now = Instant::now();
        let limits = &shared.limits;
        let timer = |wait| Timer { at: now, wait };
        Self {
            id,
            links: Vec::new(),
            found: Found::default(),
            budget: Budget::new(now),
            announcing: None,
            is_searching: false,
            farewell: None,
            announce: timer(limits.announce_again),
            ask: timer(limits.first_ask),
            look: now,
            tell: now,
            network: Network::Unknown,
            shared,
        }
    }

    pub(super) fn run(&mut self) {
        let mut buffer = [0; LARGEST + 1];
        while !self.is_over() {
            let now = Instant::now();
            self.obey(now);
            self.look_at_interfaces(now);
            self.speak(now);
            self.tell(now);
            if !self.listen(&mut buffer, now) {
                self.rest();
            }
        }
    }

    /// Nothing is ordered and nothing is left to say. Then it leaves all as if it had never been,
    /// under the lock, so that whoever orders next starts another.
    fn is_over(&mut self) -> bool {
        let mut state = lock(&self.shared.state);
        let is_over = state.is_idle() && self.announcing.is_none() && self.farewell.is_none();
        if is_over {
            self.links.clear();
            state.nearby = Nearby::NOTHING;
            state.has_thread = false;
            self.shared.told.notify_all();
        }
        is_over
    }

    fn obey(&mut self, now: Instant) {
        let state = lock(&self.shared.state);
        let (announcing, is_searching) = (state.announcing.clone(), state.searching.is_some());
        drop(state);
        let ticket = |order: &Option<(Ticket, Said)>| order.as_ref().map(|(ticket, _)| *ticket);
        if ticket(&announcing) != ticket(&self.announcing) {
            let before = std::mem::replace(&mut self.announcing, announcing);
            if self.announcing.is_some() {
                debug!("announcing");
                self.farewell = None;
                self.restart_announcing(now);
            } else if let Some((_, said)) = before {
                self.say_goodbye(&said, now);
                self.farewell = Some((said, now + GOODBYE_AGAIN));
            }
        }
        if is_searching != self.is_searching {
            self.is_searching = is_searching;
            if is_searching {
                debug!("searching");
                self.restart_asking(now);
            } else {
                self.found = Found::default();
            }
        }
    }

    fn restart_announcing(&mut self, now: Instant) {
        let wait = self.shared.limits.announce_again;
        self.announce = Timer { at: now, wait };
    }

    fn restart_asking(&mut self, now: Instant) {
        let wait = self.shared.limits.first_ask;
        self.ask = Timer { at: now, wait };
    }

    fn look_at_interfaces(&mut self, now: Instant) {
        if now < self.look {
            return;
        }
        self.look = now + self.shared.limits.look_every;
        let mut there = (self.shared.interfaces)();
        there.truncate(interfaces::MOST);
        let before = self.links.len();
        self.links.retain(|link| there.contains(&link.interface));
        there.retain(|one| !self.links.iter().any(|link| link.interface == *one));
        if self.links.len() == before && there.is_empty() {
            return;
        }
        let port = self.shared.port;
        self.links
            .extend(there.into_iter().map(|one| Link::new(one, port)));
        let links = &self.links;
        self.found
            .keep_at(|from| links.iter().any(|link| link.interface.reaches(from)));
        self.restart_announcing(now);
        self.restart_asking(now);
    }

    fn speak(&mut self, now: Instant) {
        let limits = &self.shared.limits;
        let every = limits.announce_every;
        let is_time = self.announcing.is_some() && self.announce.rings(now, |_| every);
        let longest = limits.longest_ask;
        let is_to_ask = self.is_searching && self.ask.rings(now, |wait| (wait * 2).min(longest));
        for link in &mut self.links {
            let retries = link.is_to_retry(now, limits.send_retry);
            if let Some((_, said)) = &self.announcing {
                let may_answer = |at| now - at >= limits.answer_every;
                let answers = link.is_asked && link.answered_at.is_none_or(may_answer);
                if answers {
                    link.is_asked = false;
                    link.answered_at = Some(now);
                }
                if is_time || retries || answers {
                    link.say(&said.announcement(link.interface.address), now);
                }
            }
            if self.is_searching && (is_to_ask || retries) {
                link.say(&packet::question(), now);
            }
        }
        if let Some((said, _)) = self.farewell.take_if(|(_, at)| now >= *at) {
            self.say_goodbye(&said, now);
        }
    }

    fn say_goodbye(&mut self, said: &Said, now: Instant) {
        for link in &mut self.links {
            link.say(&said.goodbye(link.interface.address), now);
        }
    }

    fn tell(&mut self, now: Instant) {
        if now < self.tell {
            return;
        }
        self.tell = now + TELL_EVERY;
        self.found.forget(Moment::now());
        let network = self.network(now);
        if network != self.network {
            self.network = network;
            match network {
                Network::Unknown => {}
                Network::Working => debug!("the network works"),
                Network::Blocked => debug!("the network is blocked"),
                Network::NoNetwork => debug!("there is no network"),
            }
        }
        let macs = self.found.macs();
        let mut state = lock(&self.shared.state);
        if state.nearby.macs.len() != macs.len() {
            debug!(macs = macs.len(), "found");
        }
        let nearby = Nearby { macs, network };
        if state.nearby != nearby {
            state.nearby = nearby;
            self.shared.told.notify_all();
        }
    }

    fn network(&self, now: Instant) -> Network {
        let blocked_after = self.shared.limits.blocked_after;
        if self.links.is_empty() {
            Network::NoNetwork
        } else if self.links.iter().any(|link| link.works) {
            Network::Working
        } else if self
            .links
            .iter()
            .all(|link| link.has_failed_for(blocked_after, now))
        {
            Network::Blocked
        } else if self.network == Network::NoNetwork {
            Network::Unknown
        } else {
            self.network
        }
    }

    /// One packet from each interface, so that a flood never keeps the rest waiting. Whether
    /// there was any.
    fn listen(&mut self, buffer: &mut [u8], now: Instant) -> bool {
        let mut is_any = false;
        for n in 0..self.links.len() {
            if let Some((len, from)) = self.links[n].hear(buffer, now) {
                is_any = true;
                self.hear(n, from, &buffer[..len], now);
            }
        }
        is_any
    }

    /// A packet that came to the nth interface.
    fn hear(&mut self, n: usize, from: SocketAddrV4, packet: &[u8], now: Instant) {
        let address = *from.ip();
        if self.links.iter().any(|link| link.is_own(from))
            || !self.links[n].interface.reaches(address)
            || !self.budget.allows(address, now)
        {
            return;
        }
        match packet::read(packet) {
            Some(Heard::Question) => self.links[n].is_asked = self.announcing.is_some(),
            Some(Heard::Announcement(said, life)) if self.is_searching && said.id != self.id => {
                let life = Duration::from_secs(life.into());
                let life = life.min(self.shared.limits.announced_life);
                self.found.hear(said, address, life, Moment::now());
            }
            Some(Heard::Goodbye(id)) => self.found.goodbye(id, address),
            _ => {}
        }
    }

    fn rest(&self) {
        let state = lock(&self.shared.state);
        let rested = self.shared.ordered.wait_timeout(state, REST);
        drop(rested.unwrap_or_else(PoisonError::into_inner));
    }
}

/// How many packets of this second were looked at.
struct Budget {
    since: Instant,
    all: u32,
    of: HashMap<Ipv4Addr, u32>,
}

impl Budget {
    fn new(since: Instant) -> Self {
        let of = HashMap::new();
        Self { since, all: 0, of }
    }

    fn allows(&mut self, from: Ipv4Addr, now: Instant) -> bool {
        if now - self.since >= Duration::from_secs(1) {
            (self.since, self.all) = (now, 0);
            self.of.clear();
        }
        if self.all >= FROM_ALL {
            return false;
        }
        let one = self.of.entry(from).or_default();
        let is_allowed = *one < FROM_ONE;
        if is_allowed {
            *one += 1;
            self.all += 1;
        }
        is_allowed
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::super::link::tests::{ABSENT, link};
    use super::super::{Discovery, Interface};
    use super::*;
    use crate::Limits;

    fn at(network: u8, n: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 168, network, n)
    }

    /// One that searches on two networks, 1 and 2, with no socket open.
    fn searching() -> Worker {
        let there = || {
            let one = |network| Interface {
                name: format!("en{network}"),
                address: at(network, 5),
                mask: Ipv4Addr::new(255, 255, 255, 0),
                is_up: true,
                is_point_to_point: false,
            };
            vec![one(1), one(2)]
        };
        let mac = Discovery::on(1, Arc::new(there), Limits::default()).unwrap();
        let mut worker = Worker::new(mac.id, mac.shared.clone());
        worker.look_at_interfaces(worker.look);
        worker.is_searching = true;
        worker
    }

    fn said(id: MacId) -> Vec<u8> {
        let (port, code) = (5_000, None);
        Said { id, port, code }.announcement(at(1, 9))
    }

    impl Worker {
        /// Heard on network 1.
        fn hears(&mut self, from: Ipv4Addr, packet: &[u8], now: Instant) {
            self.hear(0, SocketAddrV4::new(from, 5_353), packet, now);
        }
    }

    #[test]
    fn what_comes_from_outside_the_network_is_not_heard() {
        let mut mac = searching();
        let (now, packet) = (Instant::now(), said(MacId([1; 16])));
        for outside in [Ipv4Addr::new(8, 8, 8, 8), at(3, 9), at(2, 9)] {
            mac.hears(outside, &packet, now);
        }
        assert_eq!(mac.found.macs().len(), 0);
        mac.hears(at(1, 9), &packet, now);
        assert_eq!(mac.found.macs()[0].addresses, [(at(1, 9), 5_000).into()]);
    }

    #[test]
    fn its_own_name_is_not_heard_from_anybody() {
        let mut mac = searching();
        let packet = said(mac.id);
        mac.hears(at(1, 9), &packet, Instant::now());
        assert_eq!(mac.found.macs().len(), 0);
    }

    #[test]
    fn a_device_that_floods_does_not_hide_a_mac() {
        let mut mac = searching();
        let now = Instant::now();
        for n in 0..1_000_000_u32 {
            mac.hears(at(1, 66), &n.to_be_bytes(), now);
        }
        mac.hears(at(1, 9), &said(MacId([1; 16])), now);
        assert_eq!(mac.found.macs().len(), 1);
    }

    #[test]
    fn it_is_blocked_only_when_no_interface_works() {
        let (mut mac, start) = (searching(), Instant::now());
        mac.links = vec![link(ABSENT), link(ABSENT)];
        let late = start + mac.shared.limits.blocked_after;
        let say = |link: &mut Link| link.say(b"hola", start);
        say(&mut mac.links[0]);
        assert!(
            mac.network(late) == Network::Unknown,
            "the other hasn't failed"
        );
        say(&mut mac.links[1]);
        assert!(mac.network(late - Duration::from_millis(1)) == Network::Unknown);
        assert!(mac.network(late) == Network::Blocked);
        mac.links[1] = link(Ipv4Addr::LOCALHOST);
        say(&mut mac.links[1]);
        say(&mut mac.links[1]);
        assert!(mac.network(late) == Network::Working);
    }

    #[test]
    fn a_second_has_its_share_and_no_more() {
        let start = Instant::now();
        let mut budget = Budget::new(start);
        let mut allowed = |from: u8, tries: u32, now| {
            (0..tries)
                .filter(|_| budget.allows(at(1, from), now))
                .count()
        };
        assert_eq!(allowed(0, 100, start), 20);
        assert_eq!(
            (1..=250).map(|n| allowed(n, 100, start)).sum::<usize>(),
            180
        );
        let later = start + Duration::from_secs(1);
        assert_eq!(allowed(0, 100, later - Duration::from_millis(1)), 0);
        assert_eq!(allowed(0, 100, later), 20);
        assert!(budget.of.len() <= 200);
    }
}
