//! REQ-805 and REQ-813: two Macs are paired and unpaired by commands. One test per
//! criterion of the brief, by its number; the 26th runs two devservers and is in
//! `apps/devserver/tests`.
//!
//! Everything goes through the service's one entry, by command name and JSON. What `mrk-net` plays
//! here is always the other Mac: a stranger, one that vanishes, or the paired one that dials,
//! which the app itself doesn't do yet. Nothing leaves this machine: every socket is on 127.0.0.1,
//! on the ports 8230 to 8236 or a free one. The keys are kept in memory: no test touches a
//! Keychain. Every name is invented.

mod abuse;
mod air;
mod broken;
mod keys;
mod mac;
mod pairing;
mod peer;
mod privacy;
mod restored;

/// Each test takes one for itself.
const PORTS: std::ops::RangeInclusive<u16> = 8230..=8236;
