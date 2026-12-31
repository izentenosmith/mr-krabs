//! REQ-807, REQ-808 and their part of REQ-811 and REQ-813: what the Mac that is dialled does in a
//! sync session. One test or more per criterion of the brief's first PR.
//!
//! The engine is a fake one: rows are bytes. The other Mac is played by `mrk-net` step by step, or
//! is a second service with a bridge between the two, since the app itself doesn't dial yet.
//! Nothing leaves this machine, on the ports 8240 to 8248 or a free one. Every name is invented.

mod abuse;
#[allow(dead_code)]
#[path = "../pairing_acceptance/air.rs"]
mod air;
mod exchange;
mod fake;
mod joining;
#[allow(dead_code)]
#[path = "../pairing_acceptance/keys.rs"]
mod keys;
mod mac;
mod privacy;
mod refusals;
mod unpairing;
mod wire;

/// Each test takes one for itself.
const PORTS: std::ops::RangeInclusive<u16> = 8240..=8248;
