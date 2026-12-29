//! Two Macs of ours, and a wire between them that can spoil what passes.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use mrk_net::*;

use crate::support::*;

pub fn mac(seed: u8) -> ThisMac {
    ThisMac {
        key: key(seed),
        device_id: [seed; 16],
        card: format!("tarjeta del Mac {seed}").into_bytes(),
    }
}

/// How the other one sees this Mac.
pub fn seen(mac: &ThisMac) -> OtherMac {
    OtherMac {
        key: mac.key.public(),
        device_id: mac.device_id,
        card: mac.card.clone(),
    }
}

pub fn host(limits: Limits) -> PairingHost {
    PairingHost::start(local(), &mac(1), limits).unwrap()
}

/// As a person would, from the screen.
pub fn typed(host: &PairingHost) -> Code {
    Code::parse(host.code().digits()).unwrap()
}

pub fn wrong(host: &PairingHost) -> Code {
    let right: u32 = host.code().digits().parse().unwrap();
    Code::parse(&format!("{:06}", (right + 1) % 1_000_000)).unwrap()
}

pub fn join(
    address: SocketAddr,
    code: &Code,
    limits: Limits,
) -> Result<JoinerPairing, PairingError> {
    Joiner::new(&mac(2), limits).unwrap().next(address, code)
}

pub fn event(host: &PairingHost) -> HostEvent {
    host.next(PATIENCE).unwrap().expect("nothing happened")
}

pub fn assert_failed(host: &PairingHost, why: PairingError, tries_left: u8) {
    match event(host) {
        HostEvent::AttemptFailed {
            why: w,
            tries_left: t,
        } => assert_eq!((w, t), (why, tries_left)),
        other => panic!("{other:?}"),
    }
}

pub fn assert_ended(host: &PairingHost, why: PairingError) {
    match event(host) {
        HostEvent::Ended(w) => assert_eq!(w, why),
        other => panic!("{other:?}"),
    }
}

pub fn proved(host: &PairingHost) -> HostPairing {
    match event(host) {
        HostEvent::Proved(pairing) => pairing,
        other => panic!("{other:?}"),
    }
}

/// Both sides once the code is right, and nobody has confirmed.
pub fn undecided(limits: Limits) -> (PairingHost, HostPairing, JoinerPairing) {
    let host = host(limits.clone());
    let joined = join(host.local_address(), &typed(&host), limits).unwrap();
    let pairing = proved(&host);
    (host, pairing, joined)
}

pub fn confirmed(pairing: &HostPairing) -> Result<Confirmed, PairingError> {
    Ok(pairing.next(PATIENCE)?.expect("nobody confirmed"))
}

/// Confirms on one side and accepts on the other.
pub fn finish(pairing: &HostPairing, joined: JoinerPairing) {
    let joining = thread::spawn(move || joined.confirm());
    confirmed(pairing).unwrap().accept().unwrap();
    assert_eq!(joining.join().unwrap(), Ok(seen(&mac(1))));
    assert_eq!(pairing.other_mac(), &seen(&mac(2)));
}

/// Two people who agree to everything. What each Mac would keep, the host's first.
pub fn agree(
    host: &PairingHost,
    address: SocketAddr,
    limits: Limits,
) -> (
    Result<OtherMac, PairingError>,
    Result<OtherMac, PairingError>,
) {
    let code = typed(host);
    let joining = thread::spawn(move || join(address, &code, limits)?.confirm());
    let hosted = match event(host) {
        HostEvent::Proved(pairing) => confirmed(&pairing)
            .and_then(Confirmed::accept)
            .map(|()| pairing.other_mac().clone()),
        HostEvent::AttemptFailed { why, .. } | HostEvent::Ended(why) => Err(why),
        other => panic!("{other:?}"),
    };
    (hosted, joining.join().unwrap())
}

/// Times short enough to wait for.
pub fn quick() -> Limits {
    Limits {
        first_message: ms(700),
        attempt: ms(1_000),
        join: ms(1_500),
        answer: ms(1_000),
        ..Limits::default()
    }
}

// ---- The wire ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Joiner,
    Host,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spoil {
    Nothing,
    /// Flips a bit of this byte, counted from the end of the record.
    Alter(usize),
    Repeat,
    /// Sends it again once this side has hung up, which is after all was said.
    RepeatAtTheEnd,
    Drop,
    /// Cuts the connection instead of passing it.
    Cut,
}

/// Spoils the nth record from one side, and records what each side said.
pub struct Wire {
    pub address: SocketAddr,
    pub from_joiner: Arc<Mutex<Vec<u8>>>,
    pub from_host: Arc<Mutex<Vec<u8>>>,
}

impl Wire {
    pub fn to(host: SocketAddr, from: From, nth: usize, spoil: Spoil) -> Self {
        let (entry, address) = raw_listener();
        let wire = Self {
            address,
            from_joiner: Arc::default(),
            from_host: Arc::default(),
        };
        let (said, heard) = (wire.from_joiner.clone(), wire.from_host.clone());
        let on = move |side: From| {
            if side == from {
                (nth, spoil)
            } else {
                (0, Spoil::Nothing)
            }
        };
        thread::spawn(move || {
            let (joiner, _) = entry.accept().unwrap();
            let host = TcpStream::connect(host).unwrap();
            let back = (host.try_clone().unwrap(), joiner.try_clone().unwrap());
            thread::spawn(move || carry(back.0, back.1, &heard, on(From::Host)));
            carry(joiner, host, &said, on(From::Joiner));
        });
        wire
    }

    pub fn recorded(&self) -> (Vec<u8>, Vec<u8>) {
        let said = self.from_joiner.lock().unwrap().clone();
        (said, self.from_host.lock().unwrap().clone())
    }
}

fn carry(
    mut from: TcpStream,
    mut to: TcpStream,
    seen: &Mutex<Vec<u8>>,
    (nth, spoil): (usize, Spoil),
) {
    let mut again = vec![];
    for n in 0.. {
        let mut one = vec![0; 3];
        if from.read_exact(&mut one).is_err() {
            let _ = to.write_all(&again);
            // It has said its last word; the other side may still be speaking.
            let _ = to.shutdown(Shutdown::Write);
            return;
        }
        let len = usize::from(u16::from_be_bytes([one[1], one[2]]));
        one.resize(3 + len, 0);
        if from.read_exact(&mut one[3..]).is_err() {
            break;
        }
        seen.lock().unwrap().extend(&one);
        let passed = match spoil {
            _ if n != nth => one,
            Spoil::Nothing => one,
            Spoil::Alter(back) => {
                let at = one.len() - 1 - back;
                one[at] ^= 1;
                one
            }
            Spoil::Repeat => [one.clone(), one].concat(),
            Spoil::RepeatAtTheEnd => {
                again.clone_from(&one);
                one
            }
            Spoil::Drop => vec![],
            Spoil::Cut => break,
        };
        if to.write_all(&passed).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Both);
    let _ = from.shutdown(Shutdown::Both);
}
