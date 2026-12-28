//! The newest password lock of a PDF, V5 R6: AES with 256 bits. Its salts, key and starting blocks
//! are fixed, so that a file is the same each time. It derives the key with its own code, so the
//! app's reader isn't checked against its own.

use aes::cipher::{Array, BlockModeEncrypt, KeyIvInit};
use aes::{Aes128, Aes256};
use cbc::Encryptor;
use sha2::{Digest, Sha256, Sha384, Sha512};

const FILE_KEY: [u8; 32] = *b"llave ficticia de treinta y dos.";
const USER_SALTS: [&[u8; 8]; 2] = [b"sal uno.", b"sal dos."];
const OWNER_SALTS: [&[u8; 8]; 2] = [b"sal tres", b"sal 4..."];

/// What the lock says of itself: `U`, `UE`, `O`, `OE` and `Perms`.
pub(crate) struct Entries {
    pub(crate) user: Vec<u8>,
    pub(crate) user_key: Vec<u8>,
    pub(crate) owner: Vec<u8>,
    pub(crate) owner_key: Vec<u8>,
    pub(crate) permissions: Vec<u8>,
}

pub(crate) fn entries(password: &str, owner_password: &str, permissions: i32) -> Entries {
    let (user, user_key) = entry(password, USER_SALTS, &[]);
    let (owner, owner_key) = entry(owner_password, OWNER_SALTS, &user);
    let mut allowed = permissions.to_le_bytes().to_vec();
    allowed.extend(b"\xFF\xFF\xFF\xFFTadbazar");
    Entries {
        user,
        user_key,
        owner,
        owner_key,
        // One block from zeros is the block alone.
        permissions: encrypted(&FILE_KEY, &[0; 16], &allowed),
    }
}

/// A password's sum with its two salts, and the file's key locked with it.
fn entry(password: &str, [check, key]: [&[u8; 8]; 2], user: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let password = &password.as_bytes()[..password.len().min(127)];
    let sum = hash(password, check, user);
    let own_key = hash(password, key, user);
    (
        [&sum[..], check, key].concat(),
        encrypted(&own_key, &[0; 16], &FILE_KEY),
    )
}

/// ISO 32000-2, algorithm 2.B.
fn hash(password: &[u8], salt: &[u8], user: &[u8]) -> Vec<u8> {
    let mut key = Sha256::digest([password, salt, user].concat()).to_vec();
    let mut round = 0_u32;
    loop {
        let repeated = [password, &key, user].concat().repeat(64);
        let mixed = encrypted(&key[..16], key[16..32].try_into().expect("16"), &repeated);
        let first = <[u8; 16]>::try_from(&mixed[..16]).expect("a block");
        key = match u128::from_be_bytes(first) % 3 {
            0 => Sha256::digest(&mixed).to_vec(),
            1 => Sha384::digest(&mixed).to_vec(),
            _ => Sha512::digest(&mixed).to_vec(),
        };
        round += 1;
        let last = u32::from(mixed[mixed.len() - 1]);
        if round >= 64 && last + 32 <= round {
            key.truncate(32);
            return key;
        }
    }
}

/// A text or a stream as the lock leaves it: its starting block, then what it says, completed to
/// whole blocks.
pub(crate) fn locked(number: usize, content: &[u8]) -> Vec<u8> {
    let start = [u8::try_from(number % 251).expect("small"); 16];
    let missing = 16 - content.len() % 16;
    let mut whole = content.to_vec();
    whole.resize(
        content.len() + missing,
        u8::try_from(missing).expect("small"),
    );
    [&start[..], &encrypted(&FILE_KEY, &start, &whole)].concat()
}

/// `content` is whole blocks.
fn encrypted(key: &[u8], start: &[u8; 16], content: &[u8]) -> Vec<u8> {
    let mut content = content.to_vec();
    let (blocks, rest) = content.as_chunks_mut::<16>();
    assert!(rest.is_empty(), "whole blocks");
    let blocks = Array::cast_slice_from_core_mut(blocks);
    let known = "a key and a start of their sizes";
    if key.len() == 16 {
        let mut lock = Encryptor::<Aes128>::new_from_slices(key, start).expect(known);
        lock.encrypt_blocks(blocks);
    } else {
        let mut lock = Encryptor::<Aes256>::new_from_slices(key, start).expect(known);
        lock.encrypt_blocks(blocks);
    }
    content
}
