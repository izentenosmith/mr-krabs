//! A port open on every address serves the home network only: whoever comes by a VPN, or by any
//! other interface, is hung up on (docs/05). Loopback plays each of them here.

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};

use mrk_net::discovery::{Interface, Interfaces};
use mrk_net::*;
use pretty_assertions::assert_eq;

use crate::pairing::macs::{event, join, mac, typed};
use crate::support::*;

/// A port of every address, reached by loopback's.
const EVERYWHERE: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

fn wifi(address: [u8; 4], mask: [u8; 4]) -> Interface {
    Interface {
        name: "en-prueba".to_owned(),
        address: address.into(),
        mask: mask.into(),
        is_up: true,
        is_point_to_point: false,
    }
}

/// This Mac's interfaces, which the test changes while the port is open.
#[derive(Clone, Default)]
struct Wires(Arc<Mutex<Vec<Interface>>>);

impl Wires {
    fn are(&self, now: &[Interface]) {
        *self.0.lock().unwrap() = now.to_vec();
    }
    fn read(&self) -> Interfaces {
        let wires = self.clone();
        Arc::new(move || wires.0.lock().unwrap().clone())
    }
}

/// With loopback as the home network, everybody here is at home.
fn at_home() -> [Interface; 1] {
    [wifi([127, 0, 0, 1], [255, 0, 0, 0])]
}

/// Each way of coming from outside.
fn outside() -> [(&'static str, Vec<Interface>); 3] {
    [
        ("with no home network", Vec::new()),
        // As when the tunnel's network is within that of home: only this end tells.
        (
            "by another interface",
            vec![wifi([127, 0, 0, 2], [255, 0, 0, 0])],
        ),
        // By the tunnel, to the address that this Mac has at home: only the other end tells.
        (
            "from another network, to the home address",
            vec![wifi([127, 0, 0, 1], [255, 255, 255, 255])],
        ),
    ]
}

fn reached(address: SocketAddr) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], address.port()))
}

fn assert_hung_up(mut stream: TcpStream, how: &str) {
    stream.set_read_timeout(Some(ms(1_000))).unwrap();
    match stream.read(&mut [0]) {
        Ok(0) => {}
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
        other => panic!("{how}: served, {other:?}"),
    }
}

#[test]
fn a_code_is_tried_from_the_home_network_only() {
    let wires = Wires::default();
    let host =
        PairingHost::start_among(wires.read(), EVERYWHERE, &mac(1), Limits::default()).unwrap();
    let address = reached(host.local_address());
    for (how, interfaces) in outside() {
        wires.are(&interfaces);
        assert_hung_up(TcpStream::connect(address).unwrap(), how);
        // Not even with the right code.
        let joined = join(address, &typed(&host), Limits::default());
        assert!(joined.is_err(), "{how}: it proved the code");
        assert_eq!(host.tries_left(), 3, "{how}");
        assert!(host.next(ms(100)).unwrap().is_none(), "{how}: it was told");
    }
    // The network of home comes while the port is open.
    wires.are(&at_home());
    let _joined = join(address, &typed(&host), Limits::default()).unwrap();
    assert!(matches!(event(&host), HostEvent::Proved(_)));
}

#[test]
fn a_session_begins_from_the_home_network_only_and_outsiders_take_no_place() {
    let wires = Wires::default();
    let (mine, trust) = (key(1), trusts(&key(2)));
    let limits = Limits::default();
    let listener =
        Listener::start_among(Some(wires.read()), EVERYWHERE, &mine, trust, limits.clone())
            .unwrap();
    let address = reached(listener.local_address());
    for (how, interfaces) in outside() {
        wires.are(&interfaces);
        assert_hung_up(TcpStream::connect(address).unwrap(), how);
        assert!(dial(address, limits.clone()).is_err(), "{how}");
        assert!(listener.next(ms(100)).unwrap().is_none(), "{how}");
    }
    wires.are(&[]);
    // More than there are places for, and none of them leaves.
    let outsiders: Vec<_> = (0..limits.handshakes_per_address + 1)
        .map(|_| TcpStream::connect(address).unwrap())
        .collect();
    for outsider in &outsiders {
        assert_hung_up(outsider.try_clone().unwrap(), "waiting");
    }
    wires.are(&at_home());
    let _dialled = dial(address, limits).unwrap();
    drop(taken(&listener));
}

/// What the app starts, with the interfaces that this Mac really has.
#[test]
fn loopback_is_not_the_home_network() {
    let host = PairingHost::start(EVERYWHERE, &mac(1), Limits::default()).unwrap();
    let address = reached(host.local_address());
    assert_hung_up(TcpStream::connect(address).unwrap(), "a code");
    assert_eq!(host.tries_left(), 3);
    let trust = trusts(&key(2));
    let listener = Listener::start(EVERYWHERE, &key(1), trust, Limits::default()).unwrap();
    let address = reached(listener.local_address());
    assert_hung_up(TcpStream::connect(address).unwrap(), "a session");
}
