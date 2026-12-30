//! A pairing as its person sees it: what a command changes and reads, while a thread does the
//! waiting ([`super::run`]).

use std::net::SocketAddr;
use std::sync::Arc;
use std::thread;

use mrk_net::{CANCELLED, Closer, Code, FoundMac, MacId, Nearby, Network, PairingHost, Refuser};

use crate::api::{
    CodeGoneWhy, JoinCodeInput, LastTry, NearbyMacDto, NetworkState, PairingDto, PairingEnd,
};
use crate::peers::conflict;
use crate::support::Fields;
use crate::{ApiError, FieldReason};

/// Macs in the list, gone or not.
const MOST_LISTED: usize = 32;

pub(super) struct Window {
    pub ticket: u64,
    pub is_cancelled: bool,
    pub step: Step,
}

pub(super) enum Step {
    Preparing,
    Showing {
        host: Arc<PairingHost>,
        has_failed_try: bool,
    },
    CodeGone(CodeGoneWhy),
    WaitingForOther,
    Searching(Search),
    Confirm {
        name: String,
    },
    /// Without a refuser the other Mac has not been told yet.
    Confirming(Option<Refuser>),
    Paired {
        name: String,
    },
    Ended(PairingEnd),
}

impl Window {
    pub fn new(ticket: u64) -> Self {
        Self {
            ticket,
            is_cancelled: false,
            step: Step::Preparing,
        }
    }

    pub fn has_ended(&self) -> bool {
        matches!(self.step, Step::Paired { .. } | Step::Ended(_))
    }

    /// What its person's "Cancelar" does: a code being tried is given up and the search goes on, with
    /// its tries counted; at any other step it is the end.
    pub fn cancel(&mut self) {
        match &mut self.step {
            Step::Searching(search) if search.is_checking => search.give_up(),
            _ => self.end(),
        }
    }

    pub fn end(&mut self) {
        self.is_cancelled = true;
        match &mut self.step {
            // Its thread may be waiting for the key store, and that one for a person.
            Step::Preparing => self.step = Step::Ended(PairingEnd::Cancelled),
            Step::Searching(search) => search.give_up(),
            Step::Confirming(Some(refuser)) => {
                let refuser = refuser.clone();
                // It waits for the other Mac to hear it. With no thread for it, the answer to the
                // confirmation decides.
                let _ = thread::Builder::new().spawn(move || refuser.refuse(CANCELLED));
            }
            _ => {}
        }
    }

    pub fn dto(&self, this_mac: &str, network: Network) -> PairingDto {
        match &self.step {
            Step::Preparing => PairingDto::Preparing,
            Step::Showing {
                host,
                has_failed_try,
            } => {
                let left = host.time_left();
                let started = u64::from(left.subsec_nanos() > 0);
                PairingDto::ShowingCode {
                    code: host.code().digits().to_owned(),
                    seconds_left: u32::try_from(left.as_secs() + started).unwrap_or(u32::MAX),
                    tries_left: host.tries_left(),
                    has_failed_try: *has_failed_try,
                    computer_name: this_mac.to_owned(),
                    network: network_dto(network),
                }
            }
            Step::CodeGone(why) => PairingDto::CodeGone { why: *why },
            Step::WaitingForOther => PairingDto::WaitingForOther,
            Step::Searching(search) => PairingDto::Searching {
                macs: search.macs.iter().map(Listed::dto).collect(),
                network: network_dto(network),
                is_checking: search.is_checking,
                last_try: search.last_try,
            },
            Step::Confirm { name } => PairingDto::Confirm {
                computer_name: name.clone(),
            },
            Step::Confirming(_) => PairingDto::Confirming,
            Step::Paired { name } => PairingDto::Paired {
                computer_name: name.clone(),
            },
            Step::Ended(why) => PairingDto::Ended { why: *why },
        }
    }
}

fn network_dto(network: Network) -> NetworkState {
    match network {
        Network::Unknown => NetworkState::Unknown,
        Network::Working => NetworkState::Working,
        Network::Blocked => NetworkState::Blocked,
        Network::NoNetwork => NetworkState::NoNetwork,
    }
}

/// The new Mac's list, and the code its person typed.
pub(super) struct Search {
    macs: Vec<Listed>,
    /// Not taken by the thread yet.
    typed: Option<Press>,
    is_checking: bool,
    is_given_up: bool,
    last_try: Option<LastTry>,
    /// Of the attempt in progress, or the next.
    closer: Closer,
}

/// One press of "Continuar".
pub(super) struct Press {
    pub mac: MacId,
    pub code: Code,
    /// Where to try it, in this order.
    pub addresses: Vec<SocketAddr>,
}

struct Listed {
    id: MacId,
    name: String,
    addresses: Vec<SocketAddr>,
    is_there: bool,
    /// The address that cost the last try: it may be a stranger's, so the next press starts after it.
    spent_at: Option<SocketAddr>,
}

impl Search {
    pub fn new(closer: Closer) -> Self {
        Self {
            macs: Vec::new(),
            typed: None,
            is_checking: false,
            is_given_up: false,
            last_try: None,
            closer,
        }
    }

    pub fn hear(&mut self, nearby: &Nearby) {
        for mac in &mut self.macs {
            mac.is_there = false;
        }
        for found in &nearby.macs {
            self.list(found);
        }
    }

    /// Each keeps its place. One paired already isn't shown.
    fn list(&mut self, found: &FoundMac) {
        let Some(code) = &found.code else {
            return;
        };
        let name = code.name.as_str().to_owned();
        if let Some(mac) = self.macs.iter_mut().find(|mac| mac.id == found.id) {
            mac.name = name;
            mac.addresses.clone_from(&found.addresses);
            mac.is_there = true;
            return;
        }
        if self.macs.len() == MOST_LISTED {
            let Some(gone) = self.macs.iter().position(|mac| !mac.is_there) else {
                return;
            };
            self.macs.remove(gone);
        }
        self.macs.push(Listed {
            id: found.id,
            name,
            addresses: found.addresses.clone(),
            is_there: true,
            spent_at: None,
        });
    }

    pub fn type_code(&mut self, input: &JoinCodeInput) -> Result<(), ApiError> {
        if self.is_checking {
            return Err(conflict("a code is being tried"));
        }
        let mut fields = Fields::default();
        let code = Code::parse(&input.code).ok();
        if code.is_none() {
            fields.add("code", FieldReason::Invalid);
        }
        let is_it = |mac: &&Listed| mac.is_there && id_text(&mac.id) == input.mac_id;
        let mac = self.macs.iter().find(is_it);
        if mac.is_none() {
            fields.add("macId", FieldReason::NotFound);
        }
        fields.finish()?;
        self.typed = mac.zip(code).map(|(mac, code)| Press {
            mac: mac.id,
            code,
            addresses: after(&mac.addresses, mac.spent_at),
        });
        self.is_checking = true;
        self.is_given_up = false;
        self.last_try = None;
        Ok(())
    }

    pub fn take_press(&mut self) -> Option<Press> {
        self.typed.take()
    }

    fn give_up(&mut self) {
        self.is_given_up = true;
        self.closer.close();
    }

    pub fn is_given_up(&self) -> bool {
        self.is_given_up
    }

    /// A press ended with nothing. `closer` is the next one's.
    pub fn failed(
        &mut self,
        mac: MacId,
        why: LastTry,
        spent_at: Option<SocketAddr>,
        closer: Closer,
    ) {
        self.is_checking = false;
        self.last_try = (!self.is_given_up).then_some(why);
        self.closer = closer;
        if let Some(listed) = self.macs.iter_mut().find(|listed| listed.id == mac)
            && spent_at.is_some()
        {
            listed.spent_at = spent_at;
        }
    }
}

impl Listed {
    fn dto(&self) -> NearbyMacDto {
        NearbyMacDto {
            id: id_text(&self.id),
            name: self.name.clone(),
            is_there: self.is_there,
        }
    }
}

fn id_text(id: &MacId) -> String {
    let hex = id.as_bytes().iter().map(|byte| format!("{byte:02x}"));
    hex.collect()
}

/// All of them, from the one after `last` on.
fn after(addresses: &[SocketAddr], last: Option<SocketAddr>) -> Vec<SocketAddr> {
    let mut all = addresses.to_vec();
    if let Some(at) = all.iter().position(|one| Some(*one) == last) {
        all.rotate_left(at + 1);
    }
    all
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use mrk_net::{Announcement, Joiner, Limits, ReadableName, StaticKey, ThisMac};
    use pretty_assertions::assert_eq;

    use super::super::SyncNetwork;
    use super::*;

    fn mac(n: u8) -> ThisMac {
        ThisMac {
            key: StaticKey::from_bytes([n; 32]).unwrap(),
            device_id: [n; 16],
            card: Vec::new(),
        }
    }

    /// Only the network gives a Mac's random name.
    pub fn found() -> FoundMac {
        let anywhere = SocketAddr::from(([127, 0, 0, 1], 0));
        let host = PairingHost::start(anywhere, &mac(1), Limits::default()).unwrap();
        let network = || SyncNetwork::loopback(8_238).discovery().unwrap();
        let (one, other) = (network(), network());
        let _searching = one.search().unwrap();
        let name = ReadableName::new("Mac Ajeno").unwrap();
        let _announcing = other.announce(Announcement::showing_code(&host, name));
        for _ in 0..200 {
            let nearby = one.next(Duration::from_millis(100)).unwrap();
            if let Some(mac) = nearby.and_then(|nearby| nearby.macs.into_iter().next()) {
                return mac;
            }
        }
        panic!("it was never found");
    }

    /// A stranger that copies a Mac's name may be heard first, and must not get every press.
    #[test]
    fn the_press_after_a_failed_one_begins_past_the_address_that_cost_a_try() {
        let at = |port: u16| SocketAddr::from(([127, 0, 0, 1], port));
        let mac_found = FoundMac {
            addresses: vec![at(1), at(2)],
            ..found()
        };
        let id = mac_found.id;
        let joiner = Joiner::new(&mac(2), Limits::default()).unwrap();
        let mut search = Search::new(joiner.closer());
        search.hear(&Nearby {
            macs: vec![mac_found],
            network: Network::Working,
        });
        let typed = JoinCodeInput {
            mac_id: id_text(&id),
            code: "123456".into(),
        };
        search.type_code(&typed).unwrap();
        assert!(search.type_code(&typed).is_err(), "two presses at once");
        assert_eq!(search.take_press().unwrap().addresses, [at(1), at(2)]);
        let why = LastTry::WrongCode { tries_left: 2 };
        search.failed(id, why, Some(at(1)), joiner.closer());
        search.type_code(&typed).unwrap();
        assert_eq!(search.take_press().unwrap().addresses, [at(2), at(1)]);
    }

    /// The first press may go to a stranger who was heard first; the second goes past them.
    #[test]
    fn a_press_starts_after_the_address_that_cost_the_last_try() {
        let at = |port: u16| SocketAddr::from(([127, 0, 0, 1], port));
        let all = [at(1), at(2), at(3)];
        assert_eq!(after(&all, None), all);
        assert_eq!(after(&all, Some(at(1))), [at(2), at(3), at(1)]);
        assert_eq!(after(&all, Some(at(3))), all);
        // It is no longer announced.
        assert_eq!(after(&all, Some(at(9))), all);
        assert!(after(&[], Some(at(1))).is_empty());
    }
}
