//! Another Mac, as its own process, for the acceptance tests: it shows a code on loopback, on the
//! multicast port it is given, and searches too. It prints the port it listens on, and then what
//! it knows of the first Mac that it finds.

use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use mrk_net::discovery::Interface;
use mrk_net::{Announcement, Discovery, Limits, ReadableName};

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
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    println!("{port}");
    let name = ReadableName::new("MacBook Air de Ana").ok_or("no name")?;
    let _announcing = discovery.announce(Announcement::showing_code(port, name))?;
    let _searching = discovery.search()?;
    loop {
        let nearby = discovery.next(Duration::from_secs(60))?;
        if let Some(mac) = nearby.and_then(|n| n.macs.into_iter().next()) {
            println!("{} {}", mac.addresses[0], mac.code.is_none());
            break;
        }
    }
    listener.accept()?;
    Ok(())
}
