//! REQ-805 and REQ-813: two Macs are paired and unpaired by commands. One test per
//! criterion of the brief, by its number; the 26th runs two devservers and is in
//! `apps/devserver/tests`.
//!
//! Everything goes through the service's one entry, by command name and JSON. What `mrk-net` plays
//! here is always the other Mac: a stranger, one that vanishes, or the paired one that dials,
//! which the app itself doesn't do yet. Nothing leaves this machine: every socket is on 127.0.0.1,
//! on the ports 8230 to 8236 or a free one. Every name is invented.
//!
//! The tests `key_…` are of REQ-804: the key sealed in its file. The chip is a fake one and the file
//! is real, in a folder of the test. No test touches a Keychain or a real chip.

mod abuse;
mod air;
mod broken;
mod chip;
#[cfg(target_os = "macos")]
mod disk;
mod keys;
mod mac;
mod pairing;
mod peer;
mod privacy;
mod restored;
mod sealed;
