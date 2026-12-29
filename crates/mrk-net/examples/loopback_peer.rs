//! The other Mac, as its own process, for the acceptance tests: it listens, trusts one key and
//! sends back every frame it gets. What it logs goes to stderr.
//!
//! Usage: `loopback_peer <its private key> <the public key it trusts>`, both in hex.

use std::sync::Arc;
use std::time::Duration;

use mrk_net::{Limits, Listener, NetError, StaticKey};

fn key(text: &str) -> [u8; 32] {
    assert_eq!(text.len(), 64, "a key is 64 hex digits");
    std::array::from_fn(|n| u8::from_str_radix(&text[2 * n..2 * n + 2], 16).expect("hex"))
}

fn main() -> Result<(), NetError> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_ansi(false)
        .with_writer(std::io::stderr)
        .init();
    let given: Vec<String> = std::env::args().skip(1).collect();
    let (ours, trusted) = (StaticKey::from_bytes(key(&given[0]))?, key(&given[1]));
    let trust = Arc::new(move |peer: &mrk_net::PublicKey| *peer.as_bytes() == trusted);
    let anywhere = "127.0.0.1:0".parse().expect("an address");
    let listener = Listener::start(anywhere, &ours, trust, Limits::default())?;
    println!("{}", listener.local_address());
    loop {
        let Some(session) = listener.next(Duration::from_secs(1))? else {
            continue;
        };
        let (mut sender, mut receiver) = session.split();
        while let Ok(frame) = receiver.recv() {
            if sender.send(frame).is_err() {
                break;
            }
        }
    }
}
