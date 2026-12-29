//! Which interfaces it uses, and what it says when none works (X-803).

use std::time::Instant;

use mrk_net::discovery::{Interface, choose};
use mrk_net::*;
use pretty_assertions::{assert_eq, assert_ne};

use super::air::*;
use crate::support::*;

/// An address that no machine has: it is kept for documentation.
const ABSENT: [u8; 4] = [192, 0, 2, 1];

#[test]
fn ac10_only_wifi_and_cable_at_home_are_chosen_and_without_them_it_says_so() {
    let tunnel = |name, address| Interface {
        is_point_to_point: true,
        ..interface(name, address)
    };
    let down = Interface {
        is_up: false,
        ..interface("en7", [192, 168, 1, 7])
    };
    let chosen = choose(vec![
        interface("lo0", [127, 0, 0, 1]),
        tunnel("utun4", [10, 8, 0, 2]),
        tunnel("en8", [10, 8, 0, 3]),
        interface("utun5", [192, 168, 9, 2]),
        interface("awdl0", [169, 254, 7, 7]),
        interface("bridge100", [192, 168, 64, 1]),
        interface("en0", [192, 168, 1, 5]),
        interface("en5", [172, 16, 0, 5]),
        interface("en6", [8, 8, 4, 4]),
        interface("en9", [100, 64, 0, 9]),
        down,
    ]);
    let names: Vec<_> = chosen.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["en0", "en5"]);

    let air = Air::new();
    let (_list, none) = changing(Vec::new());
    let mac = Discovery::on(air.port, none, quick()).unwrap();
    let _searching = mac.search().unwrap();
    let _announcing = mac.announce(Announcement::paired(40_016)).unwrap();
    until("no network", &mac, |n| n.network == Network::NoNetwork);
    assert_eq!(air.said_in(ms(500)), Vec::<Vec<u8>>::new());
}

#[test]
fn ac11_a_network_that_takes_nothing_is_blocked_until_it_does() {
    let air = Air::new();
    let (list, interfaces) = changing(vec![interface("en-1", ABSENT)]);
    let mac = Discovery::on(air.port, interfaces, quick()).unwrap();
    let start = Instant::now();
    let _searching = mac.search().unwrap();
    until("blocked", &mac, |n| {
        assert_ne!(n.network, Network::Working);
        n.network == Network::Blocked
    });
    assert!(start.elapsed() >= quick().blocked_after);
    *list.lock().unwrap() = vec![loopback()];
    until("working by itself", &mac, |n| {
        assert_ne!(n.network, Network::NoNetwork);
        n.network == Network::Working
    });

    // One that works is enough.
    *list.lock().unwrap() = vec![interface("en-1", ABSENT), loopback()];
    let start = Instant::now();
    while start.elapsed() < quick().blocked_after * 3 {
        if let Some(nearby) = mac.next(ms(100)).unwrap() {
            assert_eq!(nearby.network, Network::Working);
        }
    }
}

#[test]
fn ac12_an_interface_that_comes_or_goes_is_noticed_without_a_call() {
    let air = Air::new();
    let (list, interfaces) = changing(Vec::new());
    let mac = Discovery::on(air.port, interfaces, quick()).unwrap();
    let _searching = mac.search().unwrap();
    let _announcing = mac.announce(Announcement::paired(40_017)).unwrap();
    until("no network", &mac, |n| n.network == Network::NoNetwork);

    *list.lock().unwrap() = vec![loopback()];
    let start = Instant::now();
    air.first_announced();
    assert!(start.elapsed() < ms(2_000), "{:?}", start.elapsed());
    soon("a question", || air.count(&question()) > 0);
    air.say(&Said::paired(&id(1), 40_018).packet());
    until("a Mac there", &mac, |n| n.macs.len() == 1);

    list.lock().unwrap().clear();
    until("no network again", &mac, |n| {
        n.network == Network::NoNetwork
    });
    air.said_in(ms(200));
    assert_eq!(air.said_in(ms(600)), Vec::<Vec<u8>>::new());
    assert_eq!(Limits::default().look_every.as_secs(), 5);
}
