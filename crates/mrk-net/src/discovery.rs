//! Declared only: nothing is announced or found yet.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use crate::{Limits, NetError};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacId([u8; 16]);
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CodeMark([u8; 4]);
#[derive(Clone, PartialEq, Eq)]
pub struct ReadableName(String);
#[derive(Clone, PartialEq, Eq)]
pub struct ShownCode {
    pub name: ReadableName,
    pub mark: CodeMark,
}
#[derive(Clone, PartialEq, Eq)]
pub struct FoundMac {
    pub id: MacId,
    pub addresses: Vec<SocketAddr>,
    pub code: Option<ShownCode>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Unknown,
    Working,
    Blocked,
    NoNetwork,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Nearby {
    pub macs: Vec<FoundMac>,
    pub network: Network,
}
#[derive(Clone)]
pub struct Announcement;
pub struct Announcing;
pub struct Searching;
pub struct Discovery;

#[derive(Clone, PartialEq, Eq)]
pub struct Interface {
    pub name: String,
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub is_up: bool,
    pub is_point_to_point: bool,
}
pub type Interfaces = Arc<dyn Fn() -> Vec<Interface> + Send + Sync>;

pub fn choose(_all: Vec<Interface>) -> Vec<Interface> {
    Vec::new()
}

impl MacId {
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl ReadableName {
    pub fn new(_text: &str) -> Option<Self> {
        None
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Announcement {
    pub fn paired(_port: u16) -> Self {
        Self
    }
    pub fn showing_code(_port: u16, _name: ReadableName) -> Self {
        Self
    }
}

impl Discovery {
    pub fn new(_limits: Limits) -> Result<Self, NetError> {
        Ok(Self)
    }
    pub fn on(_port: u16, _interfaces: Interfaces, _limits: Limits) -> Result<Self, NetError> {
        Ok(Self)
    }
    pub fn announce(&self, _announcement: Announcement) -> Result<Announcing, NetError> {
        Ok(Announcing)
    }
    pub fn search(&self) -> Result<Searching, NetError> {
        Ok(Searching)
    }
    pub fn next(&self, wait: Duration) -> Result<Option<Nearby>, NetError> {
        std::thread::sleep(wait);
        Ok(None)
    }
    pub fn close(&self) {}
}

macro_rules! hides {
    ($($name:ident),*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), " { .. }"))
            }
        }
    )*};
}
hides!(
    MacId,
    CodeMark,
    ReadableName,
    ShownCode,
    FoundMac,
    Nearby,
    Announcement,
    Announcing
);
hides!(Searching, Discovery, Interface);
