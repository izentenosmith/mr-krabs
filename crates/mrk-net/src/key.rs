use std::fmt;

use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::Dh;
use zeroize::Zeroizing;

use crate::NetError;

/// ADR-0004: both identities travel encrypted, and are checked against the pinned one.
pub(crate) const NOISE: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";

/// Who a Mac is. Its `Debug` hides it: the key identifies the Mac wherever it goes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl TryFrom<&[u8]> for PublicKey {
    type Error = NetError;

    /// Exactly 32 bytes that are not a point of low order, with which anyone could agree without
    /// a private key (X-805), and whose last bit, which the algorithm ignores, isn't set, or one Mac
    /// could look like two; otherwise [`NetError::Malformed`].
    fn try_from(bytes: &[u8]) -> Result<Self, NetError> {
        let bytes: [u8; 32] = bytes.try_into().map_err(|_| NetError::Malformed)?;
        // RFC 7748, section 6.1: with one of those, and only then, any private key gives zeros.
        let mut agreed = [0; 32];
        x25519(&[1; 32])?.dh(&bytes, &mut agreed)?;
        if agreed == [0; 32] || bytes[31] & 128 != 0 {
            return Err(NetError::Malformed);
        }
        Ok(Self(bytes))
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PublicKey { .. }")
    }
}

/// This Mac's identity. Wiped from memory when dropped, but not the copies that `snow` makes, here
/// and in each handshake, nor the bytes the caller made it from.
#[derive(Clone)]
pub struct StaticKey {
    private: Zeroizing<[u8; 32]>,
    public: PublicKey,
}

impl StaticKey {
    pub fn generate() -> Result<Self, NetError> {
        let made = snow::Builder::new(NOISE.parse()?).generate_keypair()?;
        let made = Zeroizing::new(made.private);
        let mut private = Zeroizing::new([0; 32]);
        private.copy_from_slice(&made);
        Self::from_private(private)
    }

    pub fn from_bytes(private: [u8; 32]) -> Result<Self, NetError> {
        Self::from_private(Zeroizing::new(private))
    }

    /// The public half comes from `snow` too, by its own X25519.
    fn from_private(private: Zeroizing<[u8; 32]>) -> Result<Self, NetError> {
        let public = PublicKey::try_from(x25519(&private)?.pubkey())?;
        Ok(Self { private, public })
    }

    /// The private half, for the caller's key store.
    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        self.private.clone()
    }

    pub fn public(&self) -> PublicKey {
        self.public
    }
}

impl fmt::Debug for StaticKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StaticKey { .. }")
    }
}

/// `snow`'s own X25519, with this private key.
fn x25519(private: &[u8; 32]) -> Result<Box<dyn Dh>, NetError> {
    let dh = DefaultResolver.resolve_dh(&DHChoice::Curve25519);
    let mut dh = dh.ok_or(NetError::BadCrypto)?;
    dh.set(private);
    Ok(dh)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn hex(text: &str) -> [u8; 32] {
        std::array::from_fn(|n| u8::from_str_radix(&text[2 * n..2 * n + 2], 16).unwrap())
    }

    /// RFC 7748, section 6.1: Alice's keys.
    #[test]
    fn the_public_half_is_the_standard_one() {
        let private = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        let public = hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
        let key = StaticKey::from_bytes(private).unwrap();
        assert_eq!(key.public().as_bytes(), &public);
    }

    #[test]
    fn a_generated_key_is_new_each_time_and_comes_back_from_its_bytes() {
        let (one, other) = (
            StaticKey::generate().unwrap(),
            StaticKey::generate().unwrap(),
        );
        assert_ne!(one.public(), other.public());
        let again = StaticKey::from_bytes(*one.to_bytes()).unwrap();
        assert_eq!(again.public(), one.public());
    }

    /// The algorithm ignores the last bit, so with it set the same Mac would look like another.
    #[test]
    fn a_key_with_its_ignored_bit_set_is_refused() {
        let key = StaticKey::generate().unwrap().public();
        let mut other = *key.as_bytes();
        other[31] ^= 128;
        assert_eq!(PublicKey::try_from(&other[..]), Err(NetError::Malformed));
    }

    #[test]
    fn a_public_key_is_exactly_32_bytes() {
        assert!(PublicKey::try_from(&[7; 32][..]).is_ok());
        for len in [0, 31, 33] {
            let short = PublicKey::try_from(&vec![7; len][..]);
            assert_eq!(short, Err(NetError::Malformed));
        }
    }
}
