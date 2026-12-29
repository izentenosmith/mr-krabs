//! REQ-803, over real multicast that never leaves this machine: every socket is tied to 127.0.0.1,
//! on the ports 8220 to 8229. What the packets hold is written here byte by byte, so that the
//! format is checked from outside.
//!
//! On loopback everybody has the same address. What depends on several is in `src/discovery`.

mod air;
mod finding;
mod hostile;
mod network;
