use std::fmt;
use std::sync::{Arc, Weak};

use crate::calls::Calls;
use crate::session::Link;

/// Ends what it came from at once, from any thread, with [`NetError::Closed`](crate::NetError).
/// It doesn't keep a connection open. Whoever dials refuses its next calls too, but what it has
/// already given goes on: that has a closer of its own.
#[derive(Clone)]
pub struct Closer(Closes);

#[derive(Clone)]
enum Closes {
    Connection(Weak<Link>),
    Calls(Arc<Calls>),
}

impl Closer {
    pub(crate) fn of_connection(link: &Arc<Link>) -> Self {
        Self(Closes::Connection(Arc::downgrade(link)))
    }

    pub(crate) fn of_calls(calls: &Arc<Calls>) -> Self {
        Self(Closes::Calls(calls.clone()))
    }

    pub fn close(&self) {
        match &self.0 {
            Closes::Connection(link) => {
                if let Some(link) = link.upgrade() {
                    link.close();
                }
            }
            Closes::Calls(calls) => calls.close(),
        }
    }
}

impl fmt::Debug for Closer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Closer { .. }")
    }
}
