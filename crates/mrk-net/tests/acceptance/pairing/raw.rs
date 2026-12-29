//! A Mac written here on `spake2` and `snow` alone, one message at a time, to be hostile or of
//! another version, and to check the format from outside.

use std::net::{SocketAddr, TcpStream};

use mrk_net::StaticKey;
use mrk_net::wire::{Message, encode};
use snow::params::{CipherChoice, DHChoice, HashChoice};
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::{Cipher, Dh, Hash, Random};
use snow::{HandshakeState, TransportState};
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::support::*;

pub const PAIRING: u8 = 2;
pub const GOES_ON: u8 = 1;
pub const WRONG_CODE: u8 = 2;
pub const CODE_GONE: u8 = 3;

/// Version, device id and card, as they travel.
pub type Said = (u16, [u8; 16], Vec<u8>);

pub struct RawMac {
    pub raw: Raw,
    is_joiner: bool,
    key: StaticKey,
    /// Shown instead of its public key.
    low_order: Option<[u8; 32]>,
    spake: Option<Spake2<Ed25519Group>>,
    noise: Option<HandshakeState>,
    pub sealed: Option<TransportState>,
    /// Flips one bit of the next record: which byte, and which of its bits.
    pub flip: Option<(usize, u8)>,
}

impl RawMac {
    fn on(raw: Raw, is_joiner: bool, key: StaticKey) -> Self {
        Self {
            raw,
            is_joiner,
            key,
            low_order: None,
            spake: None,
            noise: None,
            sealed: None,
            flip: None,
        }
    }

    pub fn joiner(address: SocketAddr, key: StaticKey) -> Self {
        Self::on(Raw::connect(address), true, key)
    }

    pub fn host(stream: TcpStream, key: StaticKey) -> Self {
        Self::on(Raw::on(stream), false, key)
    }

    pub fn with_low_order(mut self, public: [u8; 32]) -> Self {
        self.low_order = Some(public);
        self
    }

    fn send(&mut self, body: &[u8]) {
        let mut record = record(PAIRING, body);
        if let Some((at, bit)) = self.flip.take() {
            let at = at % record.len();
            record[at] ^= 1 << (bit % 8);
        }
        self.raw.write(&record);
    }

    fn start(&mut self, code: &str) -> Vec<u8> {
        let password = Password::new(code);
        let joiner = Identity::new(b"mr-krabs/lan/pairing/joiner");
        let host = Identity::new(b"mr-krabs/lan/pairing/host");
        let (spake, message) = if self.is_joiner {
            Spake2::start_a(&password, &joiner, &host)
        } else {
            Spake2::start_b(&password, &joiner, &host)
        };
        self.spake = Some(spake);
        message
    }

    fn agree(&mut self, theirs: &[u8]) {
        let shared = self.spake.take().unwrap().finish(theirs).unwrap();
        let psk: [u8; 32] = shared.try_into().unwrap();
        self.noise = Some(handshake(
            "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s",
            b"mr-krabs/lan/pairing",
            &self.key,
            self.is_joiner,
            Some(&psk),
            self.low_order,
        ));
    }

    /// Message 1.
    pub fn begin(&mut self, code: &str) {
        let message = self.start(code);
        assert_eq!(message.len(), 33);
        self.send(&message);
    }

    /// Message 2, at the joiner: its first byte, and nothing after it unless the host goes on.
    pub fn hear_key(&mut self) -> u8 {
        let (kind, body) = self.raw.read().unwrap();
        assert_eq!(kind, PAIRING);
        if body[0] == GOES_ON {
            assert_eq!(body.len(), 34);
            self.agree(&body[1..]);
        } else {
            assert_eq!(body.len(), 1);
        }
        body[0]
    }

    /// Message 3.
    pub fn prove(&mut self) {
        let message = self.noise_message(b"");
        assert_eq!(message.len(), 48);
        self.send(&message);
    }

    /// Message 4, at the joiner.
    pub fn hear_host(&mut self) -> Result<Said, u8> {
        let (kind, body) = self.raw.read().unwrap();
        assert_eq!(kind, PAIRING);
        if body[0] == GOES_ON {
            Ok(self.hear_said(&body[1..]))
        } else {
            assert_eq!(body.len(), 1);
            Err(body[0])
        }
    }

    /// Message 5, or 4 with its first byte.
    pub fn introduce(&mut self, (version, id, card): (u16, [u8; 16], &[u8])) {
        self.introduce_as(&[&version.to_be_bytes()[..], &id, card].concat());
    }

    /// The same, saying just this.
    pub fn introduce_as(&mut self, said: &[u8]) {
        let mut message = self.noise_message(said);
        if !self.is_joiner {
            message.insert(0, GOES_ON);
        }
        self.send(&message);
        self.end_if_done();
    }

    /// Messages 1 and 2, at the host.
    pub fn answer(&mut self, code: &str) {
        let (kind, theirs) = self.raw.read().unwrap();
        assert_eq!((kind, theirs.len()), (PAIRING, 33));
        let mine = self.start(code);
        self.agree(&theirs);
        self.send(&[&[GOES_ON], &mine[..]].concat());
    }

    /// Message 3, at the host: whether the joiner's code is this one.
    pub fn hear_proof(&mut self) -> bool {
        let (kind, body) = self.raw.read().unwrap();
        assert_eq!((kind, body.len()), (PAIRING, 48));
        let mut nothing = [0; 48];
        let noise = self.noise.as_mut().unwrap();
        noise.read_message(&body, &mut nothing).is_ok()
    }

    /// Message 5, at the host.
    pub fn hear_joiner(&mut self) -> Said {
        let (kind, body) = self.raw.read().unwrap();
        assert_eq!(kind, PAIRING);
        let said = self.hear_said(&body);
        self.end_if_done();
        said
    }

    /// All of the joiner's part, with the right code.
    pub fn join(&mut self, code: &str, said: (u16, [u8; 16], &[u8])) -> Said {
        self.begin(code);
        assert_eq!(self.hear_key(), GOES_ON);
        self.prove();
        let host = self.hear_host().unwrap();
        self.introduce(said);
        host
    }

    /// All of the host's.
    pub fn receive(&mut self, code: &str, said: (u16, [u8; 16], &[u8])) -> Said {
        self.answer(code);
        assert!(self.hear_proof());
        self.introduce(said);
        self.hear_joiner()
    }

    /// Once both have introduced themselves.
    pub fn say_sealed(&mut self, message: &Message) {
        for plaintext in encode(message) {
            let mut sealed = vec![0; plaintext.len() + 16];
            let noise = self.sealed.as_mut().unwrap();
            noise.write_message(&plaintext, &mut sealed).unwrap();
            self.send(&sealed);
        }
    }

    /// The next one, when it is a refusal or a word of one record.
    pub fn hear_sealed(&mut self) -> Option<Message> {
        let (kind, sealed) = self.raw.read().ok()?;
        assert_eq!(kind, PAIRING);
        let mut plaintext = vec![0; sealed.len()];
        let noise = self.sealed.as_mut().unwrap();
        let len = noise.read_message(&sealed, &mut plaintext).unwrap();
        plaintext.truncate(len);
        let refused = (0..=255).map(Message::Refused);
        let mut all = refused.chain([Message::Ping, Message::Confirmed, Message::Accepted]);
        all.find(|message| encode(message) == [plaintext.clone()])
    }

    fn noise_message(&mut self, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0; 65_535];
        let noise = self.noise.as_mut().unwrap();
        let len = noise.write_message(payload, &mut out).unwrap();
        out.truncate(len);
        out
    }

    fn hear_said(&mut self, message: &[u8]) -> Said {
        let mut out = vec![0; message.len()];
        let noise = self.noise.as_mut().unwrap();
        let len = noise.read_message(message, &mut out).unwrap();
        let version = u16::from_be_bytes([out[0], out[1]]);
        (
            version,
            out[2..18].try_into().unwrap(),
            out[18..len].to_vec(),
        )
    }

    fn end_if_done(&mut self) {
        if self.noise.as_ref().unwrap().is_handshake_finished() {
            let noise = self.noise.take().unwrap();
            self.sealed = Some(noise.into_transport_mode().unwrap());
        }
    }
}

pub fn handshake(
    pattern: &str,
    prologue: &[u8],
    key: &StaticKey,
    is_initiator: bool,
    psk: Option<&[u8; 32]>,
    low_order: Option<[u8; 32]>,
) -> HandshakeState {
    let private = key.to_bytes();
    let resolver = Box::new(Showing(low_order));
    let mut builder = snow::Builder::with_resolver(pattern.parse().unwrap(), resolver)
        .prologue(prologue)
        .unwrap()
        .local_private_key(&private[..])
        .unwrap();
    if let Some(psk) = psk {
        builder = builder.psk(0, psk).unwrap();
    }
    if is_initiator {
        builder.build_initiator().unwrap()
    } else {
        builder.build_responder().unwrap()
    }
}

/// `snow`'s own algorithms, but a long-term key that shows this public half, if any. All it agrees
/// on is zeros, as the other side finds with a key of low order.
struct Showing(Option<[u8; 32]>);

impl CryptoResolver for Showing {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        DefaultResolver.resolve_rng()
    }
    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        let real = DefaultResolver.resolve_dh(choice)?;
        Some(Box::new(Shown {
            real,
            public: self.0,
            is_long_term: false,
        }))
    }
    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }
    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        DefaultResolver.resolve_cipher(choice)
    }
}

struct Shown {
    real: Box<dyn Dh>,
    public: Option<[u8; 32]>,
    /// Only a long-term key is set; the other is generated.
    is_long_term: bool,
}

impl Shown {
    fn shown(&self) -> Option<&[u8; 32]> {
        self.public.as_ref().filter(|_| self.is_long_term)
    }
}

impl Dh for Shown {
    fn name(&self) -> &'static str {
        self.real.name()
    }
    fn pub_len(&self) -> usize {
        self.real.pub_len()
    }
    fn priv_len(&self) -> usize {
        self.real.priv_len()
    }
    fn set(&mut self, private: &[u8]) {
        self.is_long_term = true;
        self.real.set(private);
    }
    fn generate(&mut self, rng: &mut dyn Random) -> Result<(), snow::Error> {
        self.real.generate(rng)
    }
    fn pubkey(&self) -> &[u8] {
        self.shown().map_or(self.real.pubkey(), |public| public)
    }
    fn privkey(&self) -> &[u8] {
        self.real.privkey()
    }
    fn dh(&self, public: &[u8], out: &mut [u8]) -> Result<(), snow::Error> {
        self.real.dh(public, out)?;
        if self.shown().is_some() {
            out[..32].fill(0);
        }
        Ok(())
    }
}
