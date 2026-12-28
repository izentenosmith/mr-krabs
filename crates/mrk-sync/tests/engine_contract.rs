//! The contract between the sync engine and the network, through `mrk-sync`'s public API only.
//! The rows are synthetic: one byte each.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use mrk_sync::{
    Applied, Batch, MAX_BATCH_BYTES, MAX_BATCH_ROWS, MAX_HELLO_BYTES, MAX_RECEIPT_BYTES, PeerId,
    SyncEngine, SyncError,
};

/// Sends its own rows one by one. Its hello and its receipts are the number of rows it holds from
/// the partner; a batch is a row's index and the row.
struct FakeMac {
    partner: &'static str,
    own: Vec<u8>,
    received: Mutex<Vec<u8>>,
}

impl FakeMac {
    fn new(partner: &'static str, own: &[u8]) -> Self {
        Self {
            partner,
            own: own.to_vec(),
            received: Mutex::default(),
        }
    }

    fn received(&self) -> Vec<u8> {
        self.received.lock().unwrap().clone()
    }

    fn check(&self, peer: &PeerId) -> Result<(), SyncError> {
        if peer.as_str() == self.partner {
            Ok(())
        } else {
            Err(SyncError::UnknownPeer)
        }
    }
}

impl SyncEngine for FakeMac {
    fn hello(&self, peer: &PeerId) -> Result<Vec<u8>, SyncError> {
        self.check(peer)?;
        Ok(vec![self.received().len() as u8])
    }

    fn next_batch(&self, peer: &PeerId, peer_state: &[u8]) -> Result<Option<Batch>, SyncError> {
        self.check(peer)?;
        let &[held] = peer_state else {
            return Err(SyncError::Malformed);
        };
        let left = self.own.get(usize::from(held)..).unwrap_or_default();
        Ok(left.split_first().map(|(row, after)| Batch {
            bytes: vec![held, *row],
            remaining: after.len() as u64,
        }))
    }

    fn apply(&self, peer: &PeerId, batch: &[u8]) -> Result<Applied, SyncError> {
        self.check(peer)?;
        let &[index, row] = batch else {
            return Err(SyncError::Malformed);
        };
        let mut received = self.received.lock().unwrap();
        let is_next = received.len() == usize::from(index);
        if is_next {
            received.push(row);
        }
        Ok(Applied {
            receipt: vec![received.len() as u8],
            changed: u64::from(is_next),
            conflicts: 0,
        })
    }

    fn position(&self) -> u64 {
        (self.own.len() + self.received().len()) as u64
    }
}

/// One end of a connection: what the other Mac sends, `None` where it has nothing more.
struct Wire {
    to: Sender<Option<Vec<u8>>>,
    from: Receiver<Option<Vec<u8>>>,
}

impl Wire {
    fn pair() -> (Self, Self) {
        let ((to_b, from_a), (to_a, from_b)) = (channel(), channel());
        let a = Self {
            to: to_b,
            from: from_b,
        };
        let b = Self {
            to: to_a,
            from: from_a,
        };
        (a, b)
    }

    fn send(&self, bytes: Option<Vec<u8>>) {
        self.to.send(bytes).unwrap();
    }

    fn receive(&self) -> Option<Vec<u8>> {
        self.from.recv().unwrap()
    }
}

/// Runs one Mac's side until neither has anything to send. Returns each `remaining` it was given.
fn exchange(mac: &dyn SyncEngine, partner: &str, opener: bool, wire: &Wire) -> Vec<u64> {
    let peer = PeerId::from_device_id(partner);
    let hello = Some(mac.hello(&peer).unwrap());
    let mut peer_state = if opener {
        wire.send(hello);
        wire.receive().unwrap()
    } else {
        let theirs = wire.receive().unwrap();
        wire.send(hello);
        theirs
    };

    let mut remaining = Vec::new();
    loop {
        let batch = mac.next_batch(&peer, &peer_state).unwrap();
        let sent = batch.is_some();
        remaining.extend(batch.as_ref().map(|b| b.remaining));
        wire.send(batch.map(|b| b.bytes));

        let theirs = wire.receive();
        let received = theirs.is_some();
        if let Some(bytes) = theirs {
            wire.send(Some(mac.apply(&peer, &bytes).unwrap().receipt));
        }
        if sent {
            peer_state = wire.receive().unwrap();
        }
        if !sent && !received {
            return remaining;
        }
    }
}

#[test]
fn two_macs_on_two_threads_exchange_everything_through_the_trait() {
    let (mine, partners) = (
        FakeMac::new("mac-b", &[1, 2, 3]),
        FakeMac::new("mac-a", &[9]),
    );
    let (a, b): (&dyn SyncEngine, &dyn SyncEngine) = (&mine, &partners);
    let (wire_a, wire_b) = Wire::pair();

    let (remaining_a, remaining_b) = thread::scope(|s| {
        let a = s.spawn(move || exchange(a, "mac-b", true, &wire_a));
        let b = s.spawn(move || exchange(b, "mac-a", false, &wire_b));
        (a.join().unwrap(), b.join().unwrap())
    });

    assert_eq!(mine.received(), [9]);
    assert_eq!(partners.received(), [1, 2, 3]);
    assert_eq!(remaining_a, [2, 1, 0]);
    assert_eq!(remaining_b, [0]);
    assert_eq!((a.position(), b.position()), (4, 4));
}

#[test]
fn an_engine_can_be_moved_to_and_shared_between_threads() {
    fn moved_and_shared<T: Send + Sync + ?Sized>() {}
    moved_and_shared::<dyn SyncEngine>();
}

#[test]
fn the_caps_are_the_agreed_ones() {
    assert_eq!(MAX_BATCH_ROWS, 1_000);
    assert_eq!(MAX_BATCH_BYTES, 4_194_304);
    assert_eq!(MAX_HELLO_BYTES, 65_536);
    assert_eq!(MAX_RECEIPT_BYTES, 65_536);
}

#[test]
fn every_error_says_what_is_wrong_with_ids_and_sizes_only() {
    let cases = [
        (
            SyncError::UpdateNeeded { this_mac: true },
            "this Mac needs an update before it can sync",
        ),
        (
            SyncError::UpdateNeeded { this_mac: false },
            "the other Mac needs an update before it can sync",
        ),
        (
            SyncError::OtherHousehold,
            "the other Mac is in another household",
        ),
        (
            SyncError::IdentityReset,
            "this Mac lacks changes of its own and must pair again",
        ),
        (
            SyncError::UnknownPeer,
            "the other Mac is not paired with this one",
        ),
        (
            SyncError::ClockAhead,
            "the other Mac's changes are dated over 24 hours ahead of this Mac's clock",
        ),
        (
            SyncError::TooLarge {
                id: "0193a000-0000-7000-8000-000000000001".into(),
                bytes: 4_194_305,
            },
            "0193a000-0000-7000-8000-000000000001 is too large to send: 4194305 bytes",
        ),
        (
            SyncError::Malformed,
            "the bytes received can't be read or are too many",
        ),
        (SyncError::Storage, "this Mac's data could not be used"),
    ];
    for (error, message) in cases {
        let error: Box<dyn std::error::Error> = Box::new(error);
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn debug_output_shows_sizes_and_counts_and_never_the_bytes() {
    let batch = Batch {
        bytes: vec![211; 7],
        remaining: 5,
    };
    let applied = Applied {
        receipt: vec![211; 3],
        changed: 2,
        conflicts: 1,
    };
    assert_eq!(format!("{batch:?}"), "Batch { bytes: 7, remaining: 5 }");
    assert_eq!(
        format!("{applied:?}"),
        "Applied { receipt: 3, changed: 2, conflicts: 1 }"
    );
}
