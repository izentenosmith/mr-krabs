//! Another Mac, as its own process, for the acceptance tests: it shows a code on loopback, on the
//! multicast port it is given, and searches too. It prints the port it listens on, and then what
//! it knows of the first Mac that it finds. Then it waits for its input to end.

use std::io::Read;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use mrk_net::discovery::Interface;
use mrk_net::{Announcement, Discovery, Limits, PairingHost, ReadableName, StaticKey, ThisMac};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let multicast_port = std::env::args().nth(1).ok_or("the port, please")?.parse()?;
    let loopback = Interface {
        name: "lo".to_owned(),
        address: Ipv4Addr::LOCALHOST,
        mask: Ipv4Addr::new(255, 0, 0, 0),
        is_up: true,
        is_point_to_point: false,
    };
    let interfaces = Arc::new(move || vec![loopback.clone()]);
    let discovery = Discovery::on(multicast_port, interfaces, Limits::default())?;
    let this_mac = ThisMac {
        key: StaticKey::from_bytes([1; 32])?,
        device_id: [1; 16],
        card: b"Mac de la entrada".to_vec(),
    };
    let host = PairingHost::start("127.0.0.1:0".parse()?, &this_mac, Limits::default())?;
    println!("{}", host.local_address().port());
    let name = ReadableName::new("MacBook Air de Ana").ok_or("no name")?;
    let _announcing = discovery.announce(Announcement::showing_code(&host, name))?;
    let _searching = discovery.search()?;
    loop {
        let nearby = discovery.next(Duration::from_secs(60))?;
        if let Some(mac) = nearby.and_then(|n| n.macs.into_iter().next()) {
            println!("{} {}", mac.addresses[0], mac.code.is_none());
            break;
        }
    }
    std::io::stdin().read_to_end(&mut Vec::new())?;
    Ok(())
}
