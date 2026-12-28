//! No key, payload or address reaches a log or a `Debug` text (T11). The logger is the whole
//! process's, so whatever the other tests make it say is searched too.

use std::io::Write;
use std::sync::{Arc, Mutex};

use mrk_net::*;

use crate::support::*;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The ways these bytes could be printed.
fn forms(bytes: &[u8]) -> Vec<String> {
    let list = format!("{bytes:?}");
    vec![
        String::from_utf8_lossy(bytes).into_owned(),
        bytes.iter().map(|b| format!("{b:02x}")).collect(),
        bytes.iter().map(|b| format!("{b:02X}")).collect(),
        list.trim_matches(['[', ']']).to_owned(),
    ]
}

#[test]
fn ac23_no_key_payload_or_address_is_logged_or_printed() {
    const MARK: &[u8] = b"arriendo de Pudahuel";
    let sink = Sink::default();
    let writer = sink.clone();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let (listener, accepted, dialled) = pair(Limits::default());
    let mut debugged = format!("{:?} {:?}", key(1), key(2).public());
    let address = listener.local_address();
    let (mut one, mut other) = (accepted.split(), dialled.split());
    for frame in [
        Frame::Hello(MARK.to_vec()),
        batch(MARK.to_vec(), 8),
        Frame::Receipt(MARK.to_vec()),
    ] {
        debugged += &format!("{frame:?}");
        one.0.send(frame.clone()).unwrap();
        assert_eq!(other.1.recv().unwrap(), frame);
    }
    let stranger = Dialer::new(&key(3), trusts(&key(1)), Limits::default()).next(address);
    assert_eq!(stranger.err(), Some(NetError::RefusedByPeer));
    let unknown = Dialer::new(&key(2), trusts_nobody(), Limits::default()).next(address);
    assert_eq!(unknown.err(), Some(NetError::UnknownPeer));
    let nobody = raw_listener().1;
    let failed = dial(nobody, Limits::default());
    assert_eq!(failed.err(), Some(NetError::Unreachable));
    drop(one);
    assert_eq!(other.1.recv(), Err(NetError::Disconnected));

    let logged = || String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    for code in [
        "REFUSED_BY_PEER",
        "UNKNOWN_PEER",
        "UNREACHABLE",
        "DISCONNECTED",
    ] {
        eventually(code, || logged().contains(code));
    }
    let all = logged() + &debugged;
    for n in 1..=3 {
        for secret in [&key(n).to_bytes()[..], key(n).public().as_bytes()] {
            for form in forms(secret) {
                assert!(!all.contains(&form), "a key is printed");
            }
        }
    }
    for form in forms(MARK) {
        assert!(!all.contains(&form), "a payload is printed");
    }
    for form in ["127.0.0.1".to_owned(), format!(":{}", address.port())] {
        assert!(!all.contains(&form), "an address is printed: {form}");
    }
}
