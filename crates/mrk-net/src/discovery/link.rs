//! The sockets of one interface, and whether they work.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use socket2::{Domain, Socket, Type};
use tracing::debug;

use super::interfaces::Interface;
use crate::Limits;

/// Of multicast DNS.
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// Shows that a packet wasn't routed (RFC 6762, section 11).
const TTL: u32 = 255;

pub(super) struct Link {
    pub(super) interface: Interface,
    port: u16,
    /// Before trying again after a failure.
    retry: Duration,
    /// Of a new socket, before what goes out proves anything.
    proved_after: Duration,
    sockets: Option<Sockets>,
    /// The last thing said went out, and that means something.
    pub(super) works: bool,
    fails: Option<Failing>,
    /// When to say something only to learn whether it works.
    retry_at: Option<Instant>,
    /// Somebody asked and nobody has answered.
    pub(super) is_asked: bool,
    pub(super) answered_at: Option<Instant>,
    /// The others there may know of this Mac.
    pub(super) has_announced: bool,
}

/// From the first failure until something that goes out means that it works.
struct Failing {
    since: Instant,
    last: Instant,
}

/// Two, because the system's own Bonjour has the port too: bound to the group, the one that
/// listens takes nothing that is meant for it alone, and the one that speaks has another port.
struct Sockets {
    ear: UdpSocket,
    mouth: UdpSocket,
    /// Where the mouth speaks from.
    own: SocketAddr,
    /// The first packet of a new socket always seems to go out, allowed or not, and the first
    /// refusal seen came 2 s later (X-803). So what goes out means nothing until after that.
    first_said: Option<Instant>,
}

impl Sockets {
    fn open(interface: Ipv4Addr, port: u16) -> io::Result<Self> {
        let new = || Socket::new(Domain::IPV4, Type::DGRAM, None);
        let ear = new()?;
        ear.set_reuse_address(true)?;
        ear.set_reuse_port(true)?;
        #[cfg(target_os = "linux")] // Or it would hear what comes to the other interfaces.
        ear.set_multicast_all_v4(false)?;
        ear.bind(&SocketAddrV4::new(GROUP, port).into())?;
        ear.join_multicast_v4(&GROUP, &interface)?;
        ear.set_nonblocking(true)?;

        let mouth = new()?;
        mouth.bind(&SocketAddrV4::new(interface, 0).into())?;
        mouth.set_multicast_if_v4(&interface)?;
        mouth.set_multicast_ttl_v4(TTL)?;
        mouth.set_nonblocking(true)?;
        let mouth = UdpSocket::from(mouth);
        Ok(Self {
            ear: ear.into(),
            own: mouth.local_addr()?,
            mouth,
            first_said: None,
        })
    }
}

impl Link {
    pub(super) fn new(interface: Interface, port: u16, limits: &Limits) -> Self {
        Self {
            interface,
            port,
            retry: limits.send_retry,
            proved_after: limits.proved_after,
            sockets: None,
            works: false,
            fails: None,
            retry_at: None,
            is_asked: false,
            answered_at: None,
            has_announced: false,
        }
    }

    /// Opens the sockets if they aren't, and says it to the whole group. Whether it seems to have
    /// gone out.
    pub(super) fn say(&mut self, packet: &[u8], now: Instant) -> bool {
        match self.try_to_say(packet, now) {
            Ok(proved_at) if now >= proved_at => {
                self.works = true;
                self.fails = None;
                self.retry_at = None;
                true
            }
            Ok(proved_at) => {
                self.retry_at = Some(proved_at);
                true
            }
            Err(e) => {
                self.fail(&e, now);
                false
            }
        }
    }

    /// From when its going out means anything.
    fn try_to_say(&mut self, packet: &[u8], now: Instant) -> io::Result<Instant> {
        let sockets = match &mut self.sockets {
            Some(open) => open,
            none => none.insert(Sockets::open(self.interface.address, self.port)?),
        };
        sockets.mouth.send_to(packet, (GROUP, self.port))?;
        let first = *sockets.first_said.get_or_insert(now);
        Ok(first + self.proved_after)
    }

    fn fail(&mut self, error: &io::Error, now: Instant) {
        debug!(why = ?error.kind(), "an interface fails");
        self.sockets = None;
        self.works = false;
        self.fails = Some(Failing {
            since: self.fails.as_ref().map_or(now, |failing| failing.since),
            last: now,
        });
        self.retry_at = Some(now + self.retry);
    }

    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.sockets.is_some()
    }

    pub(super) fn is_to_retry(&self, now: Instant) -> bool {
        self.retry_at.is_some_and(|at| now >= at)
    }

    /// From its first failure to its last: what happened since the last isn't known.
    pub(super) fn has_failed_for(&self, time: Duration) -> bool {
        let failing = self.fails.as_ref();
        failing.is_some_and(|failing| failing.last - failing.since >= time)
    }

    /// The next packet, if one is waiting.
    pub(super) fn hear(
        &mut self,
        buffer: &mut [u8],
        now: Instant,
    ) -> Option<(usize, SocketAddrV4)> {
        match self.sockets.as_ref()?.ear.recv_from(buffer) {
            Ok((len, SocketAddr::V4(from))) => Some((len, from)),
            Ok((_, SocketAddr::V6(_))) => None,
            Err(e) => {
                let is_nothing = [io::ErrorKind::WouldBlock, io::ErrorKind::Interrupted];
                if !is_nothing.contains(&e.kind()) {
                    self.fail(&e, now);
                }
                None
            }
        }
    }

    pub(super) fn is_own(&self, from: SocketAddrV4) -> bool {
        self.sockets
            .as_ref()
            .is_some_and(|open| open.own == from.into())
    }
}

/// On loopback only, on the port 8228.
#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const RETRY: Duration = Duration::from_secs(2);
    const PROVED: Duration = Duration::from_secs(3);
    const A_LITTLE: Duration = Duration::from_millis(1);

    pub fn link(address: Ipv4Addr) -> Link {
        let interface = Interface {
            name: "en0".to_owned(),
            address,
            mask: Ipv4Addr::new(255, 0, 0, 0),
            is_up: true,
            is_point_to_point: false,
        };
        Link::new(interface, 8_228, &Limits::default())
    }

    /// The same on loopback, on a port that no other test uses.
    pub fn alone() -> Link {
        let interface = link(Ipv4Addr::LOCALHOST).interface;
        Link::new(interface, 8_227, &Limits::default())
    }

    /// An address for documentation, which no machine has.
    pub const ABSENT: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

    /// X-803: a Mac whose packets were refused first saw it 2 s after the first one.
    #[test]
    fn what_a_new_socket_says_in_its_first_three_seconds_proves_nothing() {
        let (mut link, start) = (link(Ipv4Addr::LOCALHOST), Instant::now());
        for at in [Duration::ZERO, Duration::from_secs(2), PROVED - A_LITTLE] {
            link.say(b"hola", start + at);
            assert!(!link.works && !link.has_failed_for(Duration::ZERO));
            assert!(!link.is_to_retry(start + PROVED - A_LITTLE));
        }
        // It says something again by itself, or it wouldn't know until the next time it has to.
        assert!(link.is_to_retry(start + PROVED));
        link.say(b"hola", start + PROVED);
        assert!(link.works && !link.is_to_retry(start + PROVED * 9));
    }

    #[test]
    fn one_that_failed_tries_until_what_it_says_proves_that_it_works() {
        let (mut link, start) = (link(ABSENT), Instant::now());
        link.say(b"hola", start);
        assert!(!link.is_to_retry(start + RETRY - A_LITTLE) && link.is_to_retry(start + RETRY));

        link.interface.address = Ipv4Addr::LOCALHOST;
        let then = start + RETRY;
        link.say(b"hola", then);
        let sure = then + PROVED;
        assert!(!link.works && !link.is_to_retry(sure - A_LITTLE) && link.is_to_retry(sure));
        assert!(!link.has_failed_for(A_LITTLE), "it failed only once");
        link.say(b"hola", sure);
        assert!(link.works && !link.is_to_retry(sure + RETRY * 9));
    }

    #[test]
    fn it_has_failed_from_the_first_failure_to_the_last() {
        let (mut link, start) = (link(ABSENT), Instant::now());
        link.say(b"hola", start);
        // It seems to go out in between, as a new socket's first does.
        link.interface.address = Ipv4Addr::LOCALHOST;
        link.say(b"hola", start + RETRY);
        assert!(!link.has_failed_for(RETRY));
        link.interface.address = ABSENT;
        link.sockets = None;
        link.say(b"hola", start + RETRY + PROVED);
        assert!(link.has_failed_for(RETRY + PROVED));
        assert!(!link.has_failed_for(RETRY + PROVED + A_LITTLE));
    }
}
