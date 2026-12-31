//! REQ-800, REQ-801 and REQ-808's transport step, from outside: real sockets on loopback, and
//! peers written here on `snow` alone wherever the other Mac is hostile or of another version.
//!
//! The second process is the example `loopback_peer`. A run limited to `--test acceptance` doesn't
//! build it; `cargo test -p mrk-net -- ::ac` does, and runs only these.
//!
//! `pairing` is REQ-802, the same way, with `spake2` too; its second process is `pairing_peer`.
//! `home` is who may connect to a port that is open on every address (X-829).
//! `words` is what the exchange adds to the messages (REQ-807).
//! `discovery` is REQ-803, and its second process is `discovery_peer`.

mod discovery;
mod home;
mod hostile;
mod limits;
mod pairing;
mod privacy;
mod redial;
mod refusals;
mod sessions;
mod support;
mod words;
