//! The other Mac when it isn't ours: `mrk-net` alone, driven step by step.

use std::time::Duration;

use mrk_net::{
    Code, HostEvent, HostPairing, Joiner, JoinerPairing, PairingHost, StaticKey, ThisMac,
};

use crate::air::{Air, port_in, quick, showing, soon};
use crate::mac::Mac;

/// Only catches a hang.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// The random name it is found by.
pub const ID: &str = "00000000000000000000000000000abc";

/// Always the same Mac for the same number.
pub fn peer(n: u8) -> ThisMac {
    ThisMac {
        key: StaticKey::from_bytes([n; 32]).unwrap(),
        device_id: [n; 16],
        card: card("Mac Ajeno"),
    }
}

/// A card as ours, filled up with spaces.
pub fn card(name: &str) -> Vec<u8> {
    let text = serde_json::json!({ "computerName": name }).to_string();
    let mut card = text.into_bytes();
    card.resize(4_096, b' ');
    card
}

/// Types the code that `mac` shows.
pub fn joins(this: &ThisMac, mac: &Mac, code: &str, air: &Air) -> JoinerPairing {
    let address = ([127, 0, 0, 1], port_in(&air.announced())).into();
    let mut joiner = Joiner::new(this, quick()).unwrap();
    let pairing = joiner.next(address, &Code::parse(code).unwrap()).unwrap();
    mac.at("waitingForOther");
    pairing
}

/// Shows a code to `mac`, whose person types it. Both are to confirm.
pub fn is_joined_by(this: &ThisMac, mac: &Mac, air: &Air) -> (PairingHost, HostPairing) {
    let host = shows_a_code(this);
    let id = finds(mac, &host, air);
    mac.types(&id, host.code().digits());
    let pairing = proved(&host);
    mac.at("confirm");
    (host, pairing)
}

pub fn shows_a_code(this: &ThisMac) -> PairingHost {
    PairingHost::start(([127, 0, 0, 1], 0).into(), this, quick()).unwrap()
}

pub fn finds(mac: &Mac, host: &PairingHost, air: &Air) -> String {
    mac.ok("sync_join_start", serde_json::json!({}));
    mac.at("searching");
    // It may not be listening yet.
    soon("the Mac in the list", || {
        is_said(host.local_address().port(), air);
        let now = mac.ok("sync_pairing", serde_json::json!({}));
        now["macs"][0]["isThere"] == true
    });
    mac.found("Mac Ajeno")
}

/// Announces that the Mac with [`ID`] listens at this port, in the place of what was said before.
pub fn is_said(port: u16, air: &Air) {
    air.say(&showing(ID, port, "Mac Ajeno", 120));
}

pub fn proved(host: &PairingHost) -> HostPairing {
    loop {
        match host.next(PATIENCE).unwrap().expect("nobody typed the code") {
            HostEvent::Proved(pairing) => return pairing,
            HostEvent::AttemptFailed { .. } => {}
            other => panic!("{other:?}"),
        }
    }
}
