//! The first Mac, as its own process, for the acceptance tests: it prints its address and its
//! code, pairs with the Mac that types it, prints who that is, and then listens for a session with
//! it, whose address it prints and whose frames it sends back.

use std::sync::Arc;
use std::time::Duration;

use mrk_net::{HostEvent, Limits, Listener, PairingError, PairingHost, StaticKey, ThisMac};

const PATIENCE: Duration = Duration::from_secs(60);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() -> Result<(), PairingError> {
    let this_mac = ThisMac {
        key: StaticKey::from_bytes([1; 32])?,
        device_id: [1; 16],
        card: b"Mac de la entrada".to_vec(),
    };
    let anywhere = "127.0.0.1:0".parse().expect("an address");
    let host = PairingHost::start(anywhere, &this_mac, Limits::default())?;
    println!("{}", host.local_address());
    println!("{}", host.code().digits());
    let pairing = loop {
        match host.next(PATIENCE)? {
            Some(HostEvent::Proved(pairing)) => break pairing,
            other => eprintln!("{other:?}"),
        }
    };
    let confirmed = pairing.next(PATIENCE)?.expect("nobody confirmed");
    // Kept first, as the crate asks.
    let paired = pairing.other_mac().clone();
    confirmed.accept()?;
    println!(
        "{} {} {}",
        hex(paired.key.as_bytes()),
        hex(&paired.device_id),
        hex(&paired.card)
    );

    let trust = Arc::new(move |peer: &mrk_net::PublicKey| *peer == paired.key);
    let listener = Listener::start(anywhere, &this_mac.key, trust, Limits::default())?;
    println!("{}", listener.local_address());
    let session = listener.next(PATIENCE)?.expect("nobody dialled");
    let (mut sender, mut receiver) = session.split();
    while let Ok(frame) = receiver.recv() {
        sender.send(frame)?;
    }
    Ok(())
}
