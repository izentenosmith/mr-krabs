//! REQ-811: nothing of the household in the log, whatever happens in a session.

use std::io::Write;
use std::sync::{Arc, Mutex};

use mrk_net::{Frame, Stop};
use mrk_sync::SyncError;

use crate::fake::{APPLY, HELLO, NEXT, holds};
use crate::mac::{Net, device, key, name};
use crate::wire::batch;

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

/// The ways these bytes could be written.
fn forms(bytes: &[u8]) -> [String; 3] {
    let list = format!("{bytes:?}");
    [
        bytes.iter().map(|b| format!("{b:02x}")).collect(),
        list.trim_matches(['[', ']']).to_owned(),
        String::from_utf8_lossy(bytes).into_owned(),
    ]
}

#[test]
fn no_name_description_amount_id_or_key_is_logged() {
    let sink = Sink::default();
    let writer = sink.clone();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    // Keys and ids that no other test uses: the log is the whole process's.
    let (own, other) = (77, 88);
    let net = Net::new("privacy");
    let mac = net.mac_with(own, other, |setup| {
        setup.renews_after = std::time::Duration::from_secs(2);
    });
    let id = mac.spends("Descripcion Inconfundible", "98.765.432");
    // Writing an entry logs its id at `debug`. This is about the sessions.
    sink.0.lock().unwrap().clear();
    let row = b"fila-irrepetible";
    mac.engine.add(row);
    let mut peer = mac.peer();
    peer.greets(0);
    assert_eq!(peer.next(), batch(0, row));
    peer.send(Frame::Receipt(holds(1)));
    peer.gets(&Frame::NothingMore);
    peer.send(batch(0, row));
    peer.gets(&Frame::Receipt(holds(1)));
    peer.send(Frame::NothingMore);
    mac.is_up_to_date();
    drop(peer);

    let too_large = SyncError::TooLarge {
        id: id.clone(),
        bytes: 5_000_000,
    };
    for call in [HELLO, NEXT, APPLY] {
        for error in [
            SyncError::UpdateNeeded { this_mac: true },
            SyncError::UpdateNeeded { this_mac: false },
            SyncError::UnknownPeer,
            SyncError::OtherHousehold,
            SyncError::IdentityReset,
            SyncError::ClockAhead,
            SyncError::Malformed,
            SyncError::Storage,
            too_large.clone(),
        ] {
            mac.engine.work();
            mac.engine.fail(call, error);
            let mut peer = mac.peer();
            peer.send(Frame::Hello(holds(1)));
            if call == APPLY {
                assert!(matches!(peer.next(), Frame::Hello(_)));
                peer.gets(&Frame::NothingMore);
                peer.send(batch(1, row));
            }
            peer.end();
        }
    }
    mac.engine.work();
    // What ended a whole connection shows until something gets through.
    let mut peer = mac.peer();
    peer.greets(1);
    peer.gets(&Frame::NothingMore);
    peer.send(Frame::NothingMore);
    mac.is_up_to_date();
    drop(peer);
    // The Mac still names it to its own person.
    mac.engine.fail(NEXT, too_large);
    let mut peer = mac.peer();
    peer.greets(1);
    peer.gets(&Frame::Stopped(Stop::Sending));
    mac.has_problem("tooLarge");
    drop(peer);
    mac.ok("sync_unpair", serde_json::json!({}));

    let log = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    // Something was logged: the search below isn't of an empty text.
    for said in [
        "exchange ended",
        "syncing stopped",
        "unpaired",
        "taken=1 sent=1",
    ] {
        assert!(log.contains(said), "{said:?} was not logged");
    }
    let me = mac.text("SELECT id FROM device WHERE is_local = 1");
    let texts = [
        "Descripcion Inconfundible".to_owned(),
        "98765432".to_owned(),
        "98.765.432".to_owned(),
        "Persona Inventada".to_owned(),
        "Hogar Inventado".to_owned(),
        "Cuenta Inventada".to_owned(),
        name(own),
        name(other),
        device(other),
        id,
        me,
    ];
    for text in texts {
        assert!(!log.contains(&text), "{text:?} was logged");
    }
    let (public, others) = (key(own).public(), key(other).public());
    let secrets = [&[own; 32][..], public.as_bytes(), others.as_bytes(), row];
    for form in secrets.into_iter().flat_map(forms) {
        assert!(!log.contains(&form), "bytes were logged as {form:?}");
    }
}
