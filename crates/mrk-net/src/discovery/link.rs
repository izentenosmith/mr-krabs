//! The sockets of one interface, and whether they work.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use socket2::{Domain, Socket, Type};

use super::interfaces::Interface;

/// Of multicast DNS.
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// Shows that a packet wasn't routed (RFC 6762, section 11).
const TTL: u32 = 255;

pub(super) struct Link {
    pub(super) interface: Interface,
    port: u16,
    sockets: Option<Sockets>,
    /// The last thing said went out, and it wasn't the first.
    pub(super) works: bool,
    fails_since: Option<Instant>,
    failed_at: Option<Instant>,
    /// Somebody asked and nobody has answered.
    pub(super) is_asked: bool,
    pub(super) answered_at: Option<Instant>,
}

/// Two, because the system's own Bonjour has the port too: bound to the group, the one that
/// listens takes nothing that is meant for it alone, and the one that speaks has another port.
struct Sockets {
    ear: UdpSocket,
    mouth: UdpSocket,
    /// The first packet of a new socket always seems to go out, allowed or not (X-803).
    has_spoken: bool,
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
        Ok(Self {
            ear: ear.into(),
            mouth: mouth.into(),
            has_spoken: false,
        })
    }
}

impl Link {
    pub(super) fn new(interface: Interface, port: u16) -> Self {
        Self {
            interface,
            port,
            sockets: None,
            works: false,
            fails_since: None,
            failed_at: None,
            is_asked: false,
            answered_at: None,
        }
    }

    /// Opens the sockets if they aren't, and says it to the whole group.
    pub(super) fn say(&mut self, packet: &[u8], now: Instant) {
        match self.try_to_say(packet) {
            Ok(true) => {
                self.works = true;
                self.fails_since = None;
                self.failed_at = None;
            }
            Ok(false) => {
                // It says nothing yet: one that was failing tries again as if it still did.
                self.failed_at = self.fails_since.map(|_| now);
            }
            Err(_) => self.fail(now),
        }
    }

    /// Whether its going out means anything.
    fn try_to_say(&mut self, packet: &[u8]) -> io::Result<bool> {
        let sockets = match &mut self.sockets {
            Some(open) => open,
            none => none.insert(Sockets::open(self.interface.address, self.port)?),
        };
        sockets.mouth.send_to(packet, (GROUP, self.port))?;
        Ok(std::mem::replace(&mut sockets.has_spoken, true))
    }

    fn fail(&mut self, now: Instant) {
        self.sockets = None;
        self.works = false;
        self.fails_since.get_or_insert(now);
        self.failed_at = Some(now);
    }

    pub(super) fn is_to_retry(&self, now: Instant, every: Duration) -> bool {
        self.failed_at.is_some_and(|at| now - at >= every)
    }

    pub(super) fn has_failed_for(&self, time: Duration, now: Instant) -> bool {
        self.fails_since.is_some_and(|since| now - since >= time)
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
                    self.fail(now);
                }
                None
            }
        }
    }

    pub(super) fn is_own(&self, from: SocketAddrV4) -> bool {
        let mouth = self.sockets.as_ref().map(|open| open.mouth.local_addr());
        matches!(mouth, Some(Ok(own)) if own == SocketAddr::V4(from))
    }
}
