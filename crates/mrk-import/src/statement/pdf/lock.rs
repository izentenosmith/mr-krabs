//! The two locks of a PDF that are known: the oldest, V1 R2 (RC4 with 40 bits), and the newest,
//! V5 R6 (AES with 256 bits). A password opens the file and is then forgotten.

use aes::cipher::{Array, BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use aes::{Aes128, Aes256};
use cbc::{Decryptor, Encryptor};
use md5::Md5;
use sha2::{Digest, Sha256, Sha384, Sha512};

use super::super::Refusal;
use super::Password;
use super::objects::{Dict, Object};

/// What the oldest lock completes a short password with.
const PADDING: [u8; 32] = *b"\x28\xBF\x4E\x5E\x4E\x75\x8A\x41\x64\x00\x4E\x56\xFF\xFA\x01\x08\
                             \x2E\x2E\x00\xB6\xD0\x68\x3E\x80\x2F\x0C\xA9\xFE\x64\x53\x69\x7A";
/// Most bytes of a password that the newest lock looks at.
const MAX_PASSWORD_BYTES: usize = 127;
/// Fewest rounds that mix a password, and the one that ends them whatever the file says: the last
/// byte that decides it is at most 255.
const MIN_ROUNDS: u32 = 64;
const MAX_ROUNDS: u32 = 255 + 32;

type Block = [u8; 16];

/// What a file's streams are locked with. It can't be printed.
pub(super) enum Key {
    Rc4([u8; 5]),
    Aes256([u8; 32]),
}

impl Key {
    /// The key that `password` gives, by what the file says of its lock. Its first `ID` is only
    /// looked for when the lock uses it.
    pub(super) fn of<'a>(
        lock: &Dict,
        id: impl FnOnce() -> Result<&'a [u8], Refusal>,
        password: Option<&Password>,
    ) -> Result<Self, Refusal> {
        if !lock.get("Filter").is_name("Standard") {
            return Err(Refusal::LockUnsupported);
        }
        let typed = password.map_or("", |p| p.0.as_str());
        let key = match (lock.get("V").whole(), lock.get("R").whole()) {
            (Some(1), Some(2)) => rc4_key(lock, id()?, typed)?,
            (Some(5), Some(6)) if locks_streams_with_aes256(lock) => aes256_key(lock, typed)?,
            _ => return Err(Refusal::LockUnsupported),
        };
        key.ok_or(match password {
            None => Refusal::PasswordNeeded,
            Some(_) => Refusal::PasswordWrong,
        })
    }

    /// What a stream of the object `id` holds.
    pub(super) fn unlocked(
        &self,
        id: u32,
        generation: u16,
        raw: &[u8],
    ) -> Result<Vec<u8>, Refusal> {
        match self {
            Self::Rc4(key) => {
                let own = Md5::new()
                    .chain_update(key)
                    .chain_update(&id.to_le_bytes()[..3])
                    .chain_update(generation.to_le_bytes())
                    .finalize();
                Ok(rc4(&own[..10], raw))
            }
            Self::Aes256(key) => {
                let (start, content) = raw.split_first_chunk().ok_or(Refusal::Damaged)?;
                let mut content = decrypted(key, start, content)?;
                // It ends in as many equal bytes as it was completed with, which they tell.
                let added = content.last().map_or(0, |last| usize::from(*last));
                let end = content.len().checked_sub(added).ok_or(Refusal::Damaged)?;
                let is_whole = (1..=16).contains(&added)
                    && content[end..].iter().all(|b| usize::from(*b) == added);
                if !is_whole {
                    return Err(Refusal::Damaged);
                }
                content.truncate(end);
                Ok(content)
            }
        }
    }
}

/// `None` when `typed` doesn't open the file.
fn rc4_key(lock: &Dict, id: &[u8], typed: &str) -> Result<Option<Key>, Refusal> {
    let (Object::Text(owner), Object::Text(user)) = (lock.get("O"), lock.get("U")) else {
        return Err(Refusal::Damaged);
    };
    // Written with its sign or without it.
    let permissions = lock.get("P").whole().ok_or(Refusal::Damaged)?;
    // One with a letter that the format can't write opens nothing.
    let typed: Result<Vec<u8>, _> = typed.chars().map(u8::try_from).collect();
    let Ok(typed) = typed else {
        return Ok(None);
    };
    let padded = typed.into_iter().chain(PADDING).take(PADDING.len());
    let sum = Md5::new()
        .chain_update(padded.collect::<Vec<u8>>())
        .chain_update(owner)
        .chain_update(&permissions.to_le_bytes()[..4])
        .chain_update(id)
        .finalize();
    let mut key = [0; 5];
    key.copy_from_slice(&sum[..5]);
    Ok((rc4(&key, &PADDING)[..] == **user).then_some(Key::Rc4(key)))
}

/// Whether the streams use a method of the file's list, and it is AES with 256 bits. Texts have
/// their own, which isn't looked at: none outside a stream is used.
fn locks_streams_with_aes256(lock: &Dict) -> bool {
    let (Object::Dict(methods), Object::Name(name)) = (lock.get("CF"), lock.get("StmF")) else {
        return false;
    };
    // The format's name for no lock at all, which the list can't change.
    if **name == *b"Identity" {
        return false;
    }
    matches!(methods.at(name), Object::Dict(method) if method.get("CFM").is_name("AESV3"))
}

/// `None` when `typed` doesn't open the file, neither as its user nor as its owner.
fn aes256_key(lock: &Dict, typed: &str) -> Result<Option<Key>, Refusal> {
    let typed = typed.as_bytes();
    let typed = &typed[..typed.len().min(MAX_PASSWORD_BYTES)];
    // Some programs write more than the format asks for.
    let user: &[u8; 48] = first_bytes(lock.get("U"))?;
    let owner: &[u8; 48] = first_bytes(lock.get("O"))?;
    let user_key: &[u8; 32] = first_bytes(lock.get("UE"))?;
    let owner_key: &[u8; 32] = first_bytes(lock.get("OE"))?;
    for (entry, locked_key, with) in [(user, user_key, &[][..]), (owner, owner_key, user)] {
        let (sum, salts) = entry.split_at(32);
        let (check_salt, key_salt) = salts.split_at(8);
        if mixed(typed, check_salt, with)[..] == *sum {
            let own_key = mixed(typed, key_salt, with);
            let key = decrypted(&own_key, &[0; 16], locked_key)?;
            let key = key.try_into().map_err(|_| Refusal::Damaged)?;
            return Ok(Some(Key::Aes256(key)));
        }
    }
    Ok(None)
}

fn first_bytes<const N: usize>(object: &Object) -> Result<&[u8; N], Refusal> {
    match object {
        Object::Text(bytes) => bytes.first_chunk().ok_or(Refusal::Damaged),
        _ => Err(Refusal::Damaged),
    }
}

/// A password mixed with a salt, and with the user's entry when it is the owner's (ISO 32000-2,
/// algorithm 2.B).
fn mixed(password: &[u8], salt: &[u8], user: &[u8]) -> [u8; 32] {
    let mut sum = [0; 64];
    let first = Sha256::digest([password, salt, user].concat());
    sum[..32].copy_from_slice(&first);
    let mut length = 32;
    for round in 1..=MAX_ROUNDS {
        let mut text = [password, &sum[..length], user].concat().repeat(64);
        let (blocks, _) = text.as_chunks_mut::<16>();
        let (mut key, mut start) = ([0; 16], [0; 16]);
        key.copy_from_slice(&sum[..16]);
        start.copy_from_slice(&sum[16..32]);
        Encryptor::<Aes128>::new(&key.into(), &start.into())
            .encrypt_blocks(Array::cast_slice_from_core_mut(blocks));
        // The first block as one number, whose rest by 3 is that of the sum of its bytes.
        let rest = text[..16].iter().map(|b| u32::from(*b)).sum::<u32>() % 3;
        length = match rest {
            0 => put(&mut sum, &Sha256::digest(&text)),
            1 => put(&mut sum, &Sha384::digest(&text)),
            _ => put(&mut sum, &Sha512::digest(&text)),
        };
        if is_last(round, text.last().copied().unwrap_or(0)) {
            break;
        }
    }
    let mut key = [0; 32];
    key.copy_from_slice(&sum[..32]);
    key
}

fn is_last(round: u32, last_byte: u8) -> bool {
    round >= MIN_ROUNDS && u32::from(last_byte) + 32 <= round
}

/// Puts `new` at the start of `sum`, and gives its length.
fn put(sum: &mut [u8; 64], new: &[u8]) -> usize {
    sum[..new.len()].copy_from_slice(new);
    new.len()
}

/// `content` must be whole blocks.
fn decrypted(key: &[u8; 32], start: &Block, content: &[u8]) -> Result<Vec<u8>, Refusal> {
    let mut content = content.to_vec();
    let (blocks, rest) = content.as_chunks_mut::<16>();
    if !rest.is_empty() {
        return Err(Refusal::Damaged);
    }
    Decryptor::<Aes256>::new(&(*key).into(), &(*start).into())
        .decrypt_blocks(Array::cast_slice_from_core_mut(blocks));
    Ok(content)
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut state: [u8; 256] = std::array::from_fn(|i| u8::try_from(i).unwrap_or(0));
    let mut j = 0_u8;
    for (i, key) in (0..256).zip(key.iter().cycle()) {
        j = j.wrapping_add(state[i]).wrapping_add(*key);
        state.swap(i, usize::from(j));
    }
    let (mut i, mut j) = (0_u8, 0_u8);
    let unlocked = data.iter().map(|byte| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(state[usize::from(i)]);
        state.swap(usize::from(i), usize::from(j));
        let at = state[usize::from(i)].wrapping_add(state[usize::from(j)]);
        byte ^ state[usize::from(at)]
    });
    unlocked.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc4_gives_a_known_text() {
        let known = [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3];
        assert_eq!(rc4(b"Key", b"Plaintext"), known);
    }

    /// Whatever the file holds, the rounds end: the last byte of each decides it.
    #[test]
    fn mixing_a_password_always_ends() {
        assert!(!is_last(63, 0));
        assert!(is_last(64, 32) && !is_last(64, 33));
        assert!(is_last(MAX_ROUNDS, 255) && !is_last(MAX_ROUNDS - 1, 255));
    }

    #[test]
    fn a_stream_gives_what_it_held_or_is_damaged() {
        let key = [7; 32];
        let lock = |content: &[u8]| {
            let mut content = content.to_vec();
            let (blocks, _) = content.as_chunks_mut::<16>();
            Encryptor::<Aes256>::new(&key.into(), &[9; 16].into())
                .encrypt_blocks(Array::cast_slice_from_core_mut(blocks));
            [&[9; 16][..], &content].concat()
        };
        let unlock = |raw: &[u8]| Key::Aes256(key).unlocked(1, 0, raw).ok();
        assert_eq!(unlock(&lock(&[16; 16])), Some(vec![]));
        let ends = |end: &[u8]| {
            let mut block = [b'x'; 16];
            block[16 - end.len()..].copy_from_slice(end);
            unlock(&lock(&block)).map(|content| content.len())
        };
        assert_eq!(ends(&[1]), Some(15));
        assert_eq!(ends(&[2, 2]), Some(14));
        assert_eq!(ends(&[3, 2]), None);
        assert_eq!(ends(&[0]), None);
        assert_eq!(ends(&[17; 16]), None);
        assert_eq!(unlock(&lock(&[17; 32])), None);
        assert_eq!(unlock(&[9; 16]), None);
        assert_eq!(unlock(&[9; 15]), None);
        assert_eq!(unlock(&[9; 33]), None);
    }
}
