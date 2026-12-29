//! REQ-800, REQ-801 and REQ-808's transport step, from outside: real sockets on loopback, and
//! peers written here on `snow` alone wherever the other Mac is hostile or of another version.
//!
//! The second process is the example `loopback_peer`. A run limited to `--test acceptance` doesn't
//! build it; `cargo test -p mrk-net -- ::ac` does, and runs only these.

mod hostile;
mod limits;
mod privacy;
mod redial;
mod refusals;
mod sessions;
mod support;
