//! The one thread: it does what is ordered, on time, and listens in between.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use tracing::debug;

use super::found::Found;
use super::link::Link;
use super::packet::{self, Heard, LARGEST, Said};
use super::{MacId, Nearby, Network, Order, Shared, Ticket, interfaces};
use crate::code::Moment;
use crate::lock;

/// Between looks at the sockets when nothing comes. An order cuts it short.
const REST: Duration = Duration::from_millis(100);
const TELL_EVERY: Duration = Duration::from_millis(250);
const GOODBYE_AGAIN: Duration = Duration::from_millis(250);
/// Packets looked at in a second: from one address, and in all. The rest are dropped unread.
const FROM_ONE: u32 = 20;
const FROM_ALL: u32 = 200;
/// The first ones from the address of each Mac in the list are looked at besides those, or many
/// devices that flood would make it expire. The list is short, so this is too.
const FROM_LISTED: u32 = 2;
/// Packets read from one interface before doing anything else.
const AT_ONCE: usize = 64;
/// The thread never stops for this long unless the Mac sleeps.
const ASLEEP: Duration = Duration::from_secs(10);

pub(super) struct Worker {
    id: MacId,
    shared: Arc<Shared>,
    links: Vec<Link>,
    found: Found,
    budget: Budget,
    announcing: Option<Order>,
    /// The age of its code, if it shows one, added up turn by turn. A clock set back takes
    /// something off only in the same turn as a sleep, or before the order comes. Then a name may
    /// outlive its code, at most by as much as the clock was set back.
    announced_for: Duration,
    searching: Option<Ticket>,
    /// The goodbye to say once more, and when.
    farewell: Option<(Said, Instant)>,
    announce: Timer,
    ask: Timer,
    look: Instant,
    tell: Instant,
    /// When it last was awake.
    awake: Moment,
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
            announced_for: Duration::ZERO,
            searching: None,
            farewell: None,
            announce: timer(limits.announce_again),
            ask: timer(limits.first_ask),
            look: now,
            tell: now,
            awake: Moment::now(),
            network: Network::Unknown,
            shared,
        }
    }

    pub(super) fn run(&mut self) {
        let mut buffer = [0; LARGEST + 1];
        while !self.is_over() {
            let now = Instant::now();
            self.act(now, Moment::now());
            if !self.listen(&mut buffer, now) {
                self.rest();
            }
        }
    }

    /// All but listening. The order matters: whoever wakes in another place first forgets the last
    /// one, then the orders that ended meanwhile, and only then opens a socket and says something.
    fn act(&mut self, now: Instant, moment: Moment) {
        self.notice_sleep(now, moment);
        self.obey(now, moment);
        self.look_at_interfaces(now);
        self.speak(now);
        self.tell(now);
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

    /// The timers stop while the Mac sleeps, and it may wake in another place. So it begins again,
    /// with new sockets.
    fn notice_sleep(&mut self, now: Instant, moment: Moment) {
        let passed = moment.since(self.awake);
        let has_slept = passed >= ASLEEP;
        self.awake = moment;
        self.announced_for += passed;
        if has_slept {
            self.links.clear();
            self.found = Found::default();
            // It may be in another place, where nobody knew of it.
            self.farewell = None;
            self.look = now;
        }
    }

    /// Before anything is said: a name whose code has ended isn't said again.
    fn obey(&mut self, now: Instant, moment: Moment) {
        let code_life = self.shared.limits.code_life;
        let mut state = lock(&self.shared.state);
        let ticket = |order: &Option<Order>| order.as_ref().map(|order| order.ticket);
        let is_new = ticket(&state.announcing) != ticket(&self.announcing);
        if let Some(order) = state.announcing.as_ref().filter(|_| is_new) {
            self.announced_for = moment.since(order.made);
        }
        let is_over = self.announced_for >= code_life;
        state
            .announcing
            .take_if(|order| order.said.code.is_some() && is_over);
        let (announcing, searching) = (state.announcing.clone(), state.searching);
        drop(state);
        if ticket(&announcing) != ticket(&self.announcing) {
            let before = std::mem::replace(&mut self.announcing, announcing);
            if self.announcing.is_some() {
                debug!("announcing");
                self.farewell = None;
                self.restart_announcing(now);
            } else if let Some(Order { said, .. }) = before {
                self.say_goodbye(&said, now);
                if self.links.iter().any(|link| link.has_announced) {
                    self.farewell = Some((said, now + GOODBYE_AGAIN));
                }
            }
        }
        if searching != self.searching {
            self.searching = searching;
            self.found = Found::default();
            if searching.is_some() {
                debug!("searching");
                self.restart_asking(now);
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
        if self.links.is_empty() {
            self.network = Network::Unknown; // All new: nothing is proved.
        }
        let (port, limits) = (self.shared.port, &self.shared.limits);
        self.links
            .extend(there.into_iter().map(|one| Link::new(one, port, limits)));
        let links = &self.links;
        self.found.keep_at(|from| {
            !is_mine(links, from) && links.iter().any(|link| link.interface.reaches(from))
        });
        self.restart_announcing(now);
        self.restart_asking(now);
    }

    fn speak(&mut self, now: Instant) {
        let limits = &self.shared.limits;
        let every = limits.announce_every;
        let is_time = self.announcing.is_some() && self.announce.rings(now, |_| every);
        let longest = limits.longest_ask;
        let is_to_ask =
            self.searching.is_some() && self.ask.rings(now, |wait| (wait * 2).min(longest));
        // The Mac may have slept since the turn began. The next one finds out what to do.
        let (awake, age) = (self.awake, self.announced_for);
        let may_be_named = || {
            let passed = Moment::now().since(awake);
            passed < ASLEEP && age + passed < limits.code_life
        };
        for link in &mut self.links {
            let retries = link.is_to_retry(now);
            if let Some(Order { said, .. }) = &self.announcing {
                let may_answer = |at| now - at >= limits.answer_every;
                let answers = link.is_asked && link.answered_at.is_none_or(may_answer);
                if answers {
                    link.is_asked = false;
                    link.answered_at = Some(now);
                }
                let is_due = is_time || retries || answers;
                if is_due && (said.code.is_none() || may_be_named()) {
                    link.has_announced |= link.say(&said.announcement(link.interface.address), now);
                }
            }
            if self.searching.is_some() && (is_to_ask || retries) {
                link.say(&packet::question(), now);
            }
        }
        if let Some((said, _)) = self.farewell.take_if(|(_, at)| now >= *at) {
            self.say_goodbye(&said, now);
        }
    }

    /// Only where it was announced: the others have nothing to forget.
    fn say_goodbye(&mut self, said: &Said, now: Instant) {
        for link in self.links.iter_mut().filter(|link| link.has_announced) {
            link.say(&said.goodbye(link.interface.address), now);
        }
    }

    fn tell(&mut self, now: Instant) {
        if now < self.tell {
            return;
        }
        self.tell = now + TELL_EVERY;
        self.found.forget(Moment::now());
        let network = self.network();
        if network != self.network {
            self.network = network;
            match network {
                Network::Unknown => {}
                Network::Working => debug!("the network works"),
                Network::Blocked => debug!("the network is blocked"),
                Network::NoNetwork => debug!("there is no network"),
            }
        }
        let nearby = Nearby {
            macs: self.found.macs(),
            network,
        };
        let mut state = lock(&self.shared.state);
        // What was found by a search that has ended is nobody's.
        if state.nearby == nearby || state.searching != self.searching {
            return;
        }
        let (before, macs) = (state.nearby.macs.len(), nearby.macs.len());
        state.nearby = nearby;
        self.shared.told.notify_all();
        drop(state);
        if macs != before {
            debug!(macs, "found");
        }
    }

    fn network(&self) -> Network {
        let blocked_after = self.shared.limits.blocked_after;
        let mut links = self.links.iter();
        if self.links.is_empty() {
            Network::NoNetwork
        } else if self.links.iter().any(|link| link.works) {
            Network::Working
        } else if links.all(|link| link.has_failed_for(blocked_after)) {
            Network::Blocked
        } else {
            self.network
        }
    }

    /// A few packets from each interface, so that a flood never keeps the rest waiting. Whether
    /// there was any.
    fn listen(&mut self, buffer: &mut [u8], now: Instant) -> bool {
        let mut is_any = false;
        for n in 0..self.links.len() {
            for _ in 0..AT_ONCE {
                let Some((len, from)) = self.links[n].hear(buffer, now) else {
                    break;
                };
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
            || is_mine(&self.links, address)
            || !self.links[n].interface.reaches(address)
            || !self
                .budget
                .allows(address, now, self.found.is_there(address))
        {
            return;
        }
        match packet::read(packet) {
            Some(Heard::Question) => self.links[n].is_asked = self.announcing.is_some(),
            Some(Heard::Announcement(said, life))
                if self.searching.is_some() && said.id != self.id =>
            {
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

/// Whether it is an address of this Mac, which nobody else on the network has. Loopback, which only
/// the tests use, is one address for all.
fn is_mine(links: &[Link], address: Ipv4Addr) -> bool {
    !address.is_loopback() && links.iter().any(|link| link.interface.address == address)
}

/// How many packets of this second were looked at.
struct Budget {
    since: Instant,
    all: u32,
    of: HashMap<Ipv4Addr, u32>,
    dropped: u32,
}

impl Budget {
    fn new(since: Instant) -> Self {
        Self {
            since,
            all: 0,
            of: HashMap::new(),
            dropped: 0,
        }
    }

    fn allows(&mut self, from: Ipv4Addr, now: Instant, is_listed: bool) -> bool {
        if now - self.since >= Duration::from_secs(1) {
            if self.dropped > 0 {
                debug!(self.dropped, "packets dropped");
            }
            (self.since, self.all, self.dropped) = (now, 0, 0);
            self.of.clear();
        }
        let before = self.of.get(&from).copied().unwrap_or(0);
        let is_besides = is_listed && before < FROM_LISTED;
        let is_allowed = before < FROM_ONE && (is_besides || self.all < FROM_ALL);
        if is_allowed {
            // Only those allowed are counted, so the map stays small.
            self.of.insert(from, before + 1);
            self.all += u32::from(!is_besides);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
        is_allowed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use pretty_assertions::assert_eq;

    use super::super::link::tests::{ABSENT, alone, link};
    use super::super::{CodeMark, Discovery, Interface, Interfaces, ReadableName, ShownCode};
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
        with(Arc::new(there))
    }

    fn with(interfaces: Interfaces) -> Worker {
        let mac = Discovery::on(1, interfaces, Limits::default()).unwrap();
        let mut worker = Worker::new(mac.id, mac.shared.clone());
        worker.look_at_interfaces(worker.look);
        worker.searching = Some(1);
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

    /// Nor below the socket can loopback have more than one address, so this is under it.
    #[test]
    fn many_devices_that_flood_do_not_make_a_listed_mac_expire() {
        let (mut mac, now) = (searching(), Instant::now());
        let says = |n, port| {
            let (id, code) = (MacId([n; 16]), None);
            Said { id, port, code }.announcement(at(1, n))
        };
        let port = |mac: &Worker| mac.found.macs()[0].addresses[0].port();
        mac.hears(at(1, 9), &says(9, 5_000), now);
        let next = now + Duration::from_secs(1);
        for from in 20..60 {
            for _ in 0..100 {
                mac.hears(at(1, from), b"ruido", next);
            }
        }
        mac.hears(at(1, 9), &says(9, 5_001), next);
        assert_eq!(port(&mac), 5_001, "it is heard again");
        mac.hears(at(1, 10), &says(10, 5_000), next);
        assert_eq!(mac.found.macs().len(), 1, "the second is full for the rest");
        // Its own packets have a limit too.
        mac.hears(at(1, 9), &says(9, 5_002), next);
        mac.hears(at(1, 9), &says(9, 5_003), next);
        assert_eq!(port(&mac), 5_002);
    }

    #[test]
    fn addresses_that_can_not_be_another_mac_are_not_heard() {
        let one = |n| Interface {
            address: at(1, n),
            mask: Ipv4Addr::new(255, 255, 255, 0),
            ..link(ABSENT).interface
        };
        // Wi-Fi and cable of one network.
        let mut mac = with(Arc::new(move || vec![one(5), one(6)]));
        let (now, packet) = (Instant::now(), said(MacId([1; 16])));
        for (n, whose) in [
            (5, "its own"),
            (6, "its other one"),
            (0, "the network's"),
            (255, "all"),
        ] {
            mac.hears(at(1, n), &packet, now);
            assert_eq!(mac.found.macs().len(), 0, "{whose}");
        }
        mac.hears(at(1, 254), &packet, now);
        assert_eq!(mac.found.macs().len(), 1);
    }

    /// One that shows a code since `made`, at an address that no machine has: it sends nothing.
    fn showing(made: Moment) -> Worker {
        let mut mac = with(Arc::new(|| vec![link(ABSENT).interface]));
        let code = Some(ShownCode {
            name: ReadableName::new("Mac de Ana").unwrap(),
            mark: CodeMark([1; 4]),
        });
        let (id, port, ticket) = (mac.id, 5_000, 1);
        let said = Said { id, port, code };
        lock(&mac.shared.state).announcing = Some(Order { ticket, said, made });
        mac.obey(Instant::now(), made);
        mac.links[0].has_announced = true;
        mac
    }

    /// The same on loopback, and a link that hears all that is said there.
    fn showing_aloud(made: Moment, port: u16) -> (Worker, Link) {
        let mut mac = showing(made);
        let loopback = || link(Ipv4Addr::LOCALHOST).interface;
        let there = Discovery::on(port, Arc::new(move || vec![loopback()]), Limits::default());
        let shared = there.unwrap().shared.clone();
        lock(&shared.state).announcing = lock(&mac.shared.state).announcing.clone();
        mac = Worker::new(mac.id, shared);
        mac.awake = made;
        let mut ear = Link::new(loopback(), port, &Limits::default());
        ear.say(b"hola", Instant::now());
        assert_eq!(heard(&mut ear), 1);
        (mac, ear)
    }

    /// How many packets came since the last time.
    fn heard(ear: &mut Link) -> usize {
        std::thread::sleep(REST);
        let mut buffer = [0; LARGEST + 1];
        std::iter::from_fn(|| ear.hear(&mut buffer, Instant::now())).count()
    }

    #[test]
    fn on_waking_after_the_code_nothing_at_all_is_said() {
        let made = Moment::now();
        let (mut mac, mut ear) = showing_aloud(made, 8_226);
        mac.act(Instant::now(), made);
        assert_eq!(heard(&mut ear), 1, "awake, it is announced");
        mac.act(Instant::now(), made.later(300));
        assert_eq!(heard(&mut ear), 0);
        assert!(!mac.links[0].has_announced && !mac.links[0].is_open());
    }

    #[test]
    fn a_code_made_long_before_is_as_old_when_its_order_comes() {
        let made = Moment::now();
        let (mut mac, mut ear) = showing_aloud(made, 8_223);
        mac.awake = made.later(115);
        mac.act(Instant::now(), made.later(115));
        assert_eq!(heard(&mut ear), 1);
        mac.act(Instant::now(), made.later(120));
        assert!(mac.announcing.is_none(), "it had five seconds left");
        assert_eq!(heard(&mut ear), 1, "goodbye");

        let (mut mac, mut ear) = showing_aloud(made, 8_223);
        mac.awake = made.later(130);
        mac.act(Instant::now(), made.later(130));
        assert_eq!(heard(&mut ear), 0);
    }

    /// The Mac may sleep, or the code end, after the turn's clocks were read.
    #[test]
    fn a_name_is_not_said_if_its_time_went_during_the_turn() {
        for (age, ago, said) in [(0, 0, 1), (0, 5, 1), (0, 11, 0), (110, 0, 1), (118, 3, 0)] {
            let made = Moment::now();
            let (mut mac, mut ear) = showing_aloud(made, 8_222);
            mac.obey(Instant::now(), made);
            mac.look_at_interfaces(Instant::now());
            mac.announced_for = Duration::from_secs(age);
            mac.awake = Moment::now().wall_moved(-ago);
            mac.speak(Instant::now());
            assert_eq!(heard(&mut ear), said, "{age} {ago}");
        }
        // Whoever is paired says no name.
        let (mut mac, mut ear) = showing_aloud(Moment::now(), 8_222);
        mac.obey(Instant::now(), Moment::now());
        mac.look_at_interfaces(Instant::now());
        mac.announcing.as_mut().unwrap().said.code = None;
        mac.awake = mac.awake.wall_moved(-11);
        mac.speak(Instant::now());
        assert_eq!(heard(&mut ear), 1);
    }

    #[test]
    fn a_goodbye_is_not_said_where_it_was_not_announced() {
        let made = Moment::now();
        for (has_announced, goodbyes) in [(false, 0), (true, 1)] {
            let (mut mac, mut ear) = showing_aloud(made, 8_225);
            mac.obey(Instant::now(), made);
            mac.look_at_interfaces(Instant::now());
            mac.links[0].has_announced = has_announced;
            lock(&mac.shared.state).announcing = None;
            mac.obey(Instant::now(), made);
            assert_eq!(heard(&mut ear), goodbyes);
        }
    }

    /// It says something at 3 s only to learn whether it works, and once it knows, no more.
    #[test]
    fn one_that_only_announces_learns_in_three_seconds_that_it_works() {
        let made = Moment::now();
        let (mut mac, mut ear) = showing_aloud(made, 8_224);
        let start = Instant::now();
        let mut said = Vec::new();
        for ms in [0, 1_000, 2_999, 3_000, 4_000, 40_000, 41_000] {
            mac.act(start + Duration::from_millis(ms), made);
            let works = mac.network() == Network::Working;
            said.push((ms, heard(&mut ear), works));
        }
        let expected = [
            (0, 1, false),
            (1_000, 1, false),
            (2_999, 0, false),
            (3_000, 1, true),
            (4_000, 0, true),
            (40_000, 0, true),
            (41_000, 1, true),
        ];
        assert_eq!(said, expected);
    }

    #[test]
    fn a_search_that_fails_tries_again_before_its_next_question() {
        let (mut mac, start) = (searching(), Instant::now());
        mac.links = vec![link(ABSENT)];
        mac.look = start + Duration::from_secs(1_000);
        mac.restart_asking(start);
        for second in [0, 1, 3] {
            mac.speak(start + Duration::from_secs(second));
        }
        assert!(mac.network() == Network::Blocked);
        // The next question is at 7 s.
        let goes_out = |mac: &mut Worker, second| {
            mac.links[0].interface.address = Ipv4Addr::LOCALHOST;
            mac.speak(start + Duration::from_secs(second));
            mac.links[0].is_open()
        };
        assert!(!goes_out(&mut mac, 4));
        assert!(goes_out(&mut mac, 5));
    }

    #[test]
    fn new_sockets_have_to_prove_again_that_the_network_works() {
        let (mut mac, now, awake) = (searching(), Instant::now(), Moment::now());
        mac.awake = awake;
        let works = |mac: &mut Worker| {
            mac.links[0].works = true;
            mac.network = mac.network();
            mac.links[0].say(b"hola", now); // It fails: no machine has that address.
            assert!(!mac.links[0].works);
            mac.network() == Network::Working
        };
        assert!(works(&mut mac), "one failure says nothing yet");
        mac.notice_sleep(now, awake.later(10));
        mac.look_at_interfaces(now);
        assert!(mac.network() == Network::Unknown);
    }

    #[test]
    fn a_clock_set_back_does_not_give_a_name_more_time() {
        let (now, made) = (Instant::now(), Moment::now());
        let mut mac = showing(made);
        mac.awake = made;
        let mut passes = |moment| {
            mac.notice_sleep(now, moment);
            mac.obey(now, moment);
            mac.announcing.is_some()
        };
        // An hour back, and then 40 minutes asleep.
        let set_back = made.later(5).wall_moved(-3_600);
        assert!(passes(set_back));
        assert!(!passes(set_back.wall_moved(2_400)));

        // The next one has all its time.
        let made = Moment::now();
        let order = |ticket| {
            let (id, port) = (MacId([1; 16]), 5_000);
            let code = Some(ShownCode {
                name: ReadableName::new("Mac de Ana").unwrap(),
                mark: CodeMark([1; 4]),
            });
            let said = Said { id, port, code };
            Order { ticket, said, made }
        };
        mac.awake = made;
        for (ticket, second) in [(2, 0), (2, 119), (3, 119)] {
            lock(&mac.shared.state).announcing = Some(order(ticket));
            mac.notice_sleep(now, made.later(second));
            mac.obey(now, made.later(second));
            assert!(mac.announcing.is_some(), "{ticket}, {second}");
        }
    }

    #[test]
    fn a_shown_name_ends_with_its_code_whoever_forgets_it() {
        let (now, made) = (Instant::now(), Moment::now());
        let mut mac = showing(made);
        mac.awake = made;
        let mut second = |n| {
            mac.notice_sleep(now, made.later(n));
            mac.obey(now, made.later(n));
            mac.announcing.is_some() && mac.farewell.is_none()
        };
        assert!((0..120).all(&mut second));
        assert!(!second(120));
        assert!(mac.announcing.is_none() && mac.farewell.is_some());
        assert!(lock(&mac.shared.state).announcing.is_none());
    }

    #[test]
    fn a_name_whose_code_ended_while_asleep_is_not_said_on_waking() {
        let (now, made) = (Instant::now(), Moment::now());
        let mut mac = showing(made);
        let awake = made.later(300);
        mac.notice_sleep(now, awake);
        mac.obey(now, awake);
        assert!(
            mac.announcing.is_none(),
            "it would be said in another place"
        );
        assert!(mac.farewell.is_none(), "nobody there knows of it");
    }

    #[test]
    fn a_goodbye_goes_only_where_it_was_announced_and_not_after_sleeping() {
        let (now, made) = (Instant::now(), Moment::now());
        let ends = |mac: &mut Worker| {
            lock(&mac.shared.state).announcing = None;
            mac.obey(now, made);
        };
        let mut mac = showing(made);
        ends(&mut mac);
        assert!(mac.farewell.is_some());
        mac.notice_sleep(now, made.later(60));
        assert!(mac.farewell.is_none());

        let mut mac = showing(made);
        mac.links[0].has_announced = false;
        ends(&mut mac);
        assert!(mac.farewell.is_none(), "nobody heard of it");
    }

    #[test]
    fn it_is_blocked_only_when_no_interface_works() {
        let (mut mac, start) = (searching(), Instant::now());
        mac.links = vec![link(ABSENT), link(ABSENT)];
        let late = start + mac.shared.limits.blocked_after;
        let say = |link: &mut Link, at| link.say(b"hola", at);
        for at in [start, late] {
            say(&mut mac.links[0], at);
        }
        assert!(mac.network() == Network::Unknown, "the other hasn't failed");
        say(&mut mac.links[1], start);
        say(&mut mac.links[1], late - Duration::from_millis(1));
        assert!(mac.network() == Network::Unknown);
        say(&mut mac.links[1], late);
        assert!(mac.network() == Network::Blocked);
        mac.links[1] = link(Ipv4Addr::LOCALHOST);
        for at in [start, late] {
            say(&mut mac.links[1], at);
        }
        assert!(mac.network() == Network::Working);
    }

    #[test]
    fn it_reads_sixty_four_packets_before_anything_else() {
        let mut mac = searching();
        mac.links = vec![alone()];
        let now = Instant::now();
        let mut buffer = [0; LARGEST + 1];
        for (packets, expected) in [(64, [true, false, false]), (65, [true, true, false])] {
            for _ in 0..packets {
                mac.links[0].say(b"hola", now);
            }
            std::thread::sleep(REST);
            let turns = [(); 3].map(|()| mac.listen(&mut buffer, now));
            assert_eq!(turns, expected, "{packets}");
        }
    }

    /// The seconds at which it rings, until `end`.
    fn rings(end: u64, mut rings: impl FnMut(Instant) -> bool, start: Instant) -> Vec<u64> {
        let at = |second: &u64| rings(start + Duration::from_secs(*second));
        (0..end).filter(at).collect()
    }

    #[test]
    fn it_asks_less_and_less_and_announces_every_forty_seconds() {
        let mut mac = searching();
        // Without interfaces nothing is said, but the times are the same.
        mac.links.clear();
        let start = Instant::now();
        mac.look = start + Duration::from_secs(1_000);
        mac.restart_asking(start);
        let asks = |now| {
            let before = mac.ask.at;
            mac.speak(now);
            mac.ask.at != before
        };
        assert_eq!(
            rings(250, asks, start),
            [0, 1, 3, 7, 15, 31, 63, 123, 183, 243]
        );

        let said = Said {
            id: mac.id,
            port: 5_000,
            code: None,
        };
        let made = Moment::now();
        mac.announcing = Some(Order {
            ticket: 1,
            said,
            made,
        });
        mac.restart_announcing(start);
        let announces = |now| {
            let before = mac.announce.at;
            mac.speak(now);
            mac.announce.at != before
        };
        assert_eq!(rings(130, announces, start), [0, 1, 41, 81, 121]);
    }

    #[test]
    fn changes_are_told_four_times_a_second_at_most() {
        let mut mac = searching();
        lock(&mac.shared.state).searching = mac.searching;
        let start = Instant::now();
        let told = |mac: &Worker| lock(&mac.shared.state).nearby.macs.len();
        mac.hears(at(1, 9), &said(MacId([1; 16])), start);
        mac.tell(start);
        assert_eq!(told(&mac), 1);
        mac.hears(at(1, 10), &said(MacId([2; 16])), start);
        mac.tell(start + Duration::from_millis(249));
        assert_eq!(told(&mac), 1);
        mac.tell(start + Duration::from_millis(250));
        assert_eq!(told(&mac), 2);
        // Nor is what a search found told once it has ended.
        lock(&mac.shared.state).searching = Some(2);
        mac.found = Found::default();
        mac.tell(start + Duration::from_secs(1));
        assert_eq!(told(&mac), 2);
    }

    #[test]
    fn an_interface_with_another_address_is_another_one() {
        let one = |n| {
            vec![Interface {
                address: at(1, n),
                ..link(ABSENT).interface
            }]
        };
        let now_there = Arc::new(Mutex::new(one(5)));
        let read = now_there.clone();
        let mut mac = with(Arc::new(move || lock(&read).clone()));
        let every = mac.shared.limits.look_every;
        mac.searching = Some(1);
        mac.hears(at(1, 6), &said(MacId([1; 16])), Instant::now());
        assert_eq!(mac.found.macs().len(), 1);
        mac.links[0].works = true;
        mac.look_at_interfaces(mac.look);
        assert!(mac.links[0].works, "it is the same");
        *lock(&now_there) = one(6);
        mac.ask.at += every * 9;
        let look = mac.look;
        mac.look_at_interfaces(look - Duration::from_millis(1));
        assert!(mac.links[0].works, "too soon to look");
        mac.look_at_interfaces(look);
        assert!(!mac.links[0].works && mac.links[0].interface.address == at(1, 6));
        assert_eq!(mac.found.macs().len(), 0, "that address is this Mac's now");
        assert!(
            mac.ask.at == look && mac.announce.at == look,
            "it begins again"
        );
    }

    #[test]
    fn after_sleeping_it_begins_again_with_new_sockets() {
        let (mut mac, now, awake) = (searching(), Instant::now(), Moment::now());
        mac.awake = awake;
        mac.links[0].works = true;
        mac.hears(at(1, 9), &said(MacId([1; 16])), now);
        mac.look = now + Duration::from_secs(4);
        mac.ask.at = now + Duration::from_secs(50);
        mac.notice_sleep(now, awake.later(9));
        mac.look_at_interfaces(now);
        assert!(mac.links[0].works && mac.ask.at > now, "awake");
        assert_eq!(mac.found.macs().len(), 1);
        mac.notice_sleep(now, awake.later(9 + 10));
        mac.look_at_interfaces(now);
        assert!(!mac.links[0].works && mac.links.len() == 2);
        assert_eq!(mac.found.macs().len(), 0, "it may be in another place");
        assert!(mac.ask.at == now && mac.announce.at == now);
    }

    #[test]
    fn a_second_has_its_share_and_no_more() {
        let start = Instant::now();
        let mut budget = Budget::new(start);
        let mut allowed = |from: u8, tries: u32, now| {
            (0..tries)
                .filter(|_| budget.allows(at(1, from), now, false))
                .count()
        };
        assert_eq!(allowed(0, 100, start), 20);
        assert_eq!(
            (1..=250).map(|n| allowed(n, 100, start)).sum::<usize>(),
            180
        );
        let mut budget = Budget::new(start);
        let listed = (0..100).filter(|_| budget.allows(at(1, 0), start, true));
        assert_eq!(listed.count(), 20);
        let mut others = 0;
        for n in 1..=250 {
            others += u32::from(budget.allows(at(1, n), start, false));
        }
        assert_eq!(others, 200 - 18, "the first two are besides the 200");
        let mut budget = Budget::new(start);
        let mut allowed = |from: u8, tries: u32, now| {
            (0..tries)
                .filter(|_| budget.allows(at(1, from), now, false))
                .count()
        };
        assert_eq!(
            (0..=250).map(|n| allowed(n, 100, start)).sum::<usize>(),
            200
        );
        let later = start + Duration::from_secs(1);
        assert_eq!(allowed(0, 100, later - Duration::from_millis(1)), 0);
        assert_eq!(allowed(0, 100, later), 20);
        assert!(budget.of.len() <= 200);
        assert_eq!(budget.dropped, 80, "of this second");
    }
}
