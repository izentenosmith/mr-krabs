//! What two Macs send each other, as JSON: whole numbers and text only, in a fixed order, so the
//! same content always gives the same bytes. The bytes hold private data: never log them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Position, Stamp, SyncError};

/// Grows when these shapes change without a migration.
pub const FORMAT: u32 = 1;

/// A column's value, as SQLite stores it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Null,
    Int(i64),
    Text(String),
}

/// A column's value and the change that set it; `None` when nobody ever changed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub value: Value,
    pub stamp: Option<Stamp>,
}

/// A row as it is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub table: String,
    pub id: String,
    pub fields: BTreeMap<String, Field>,
}

/// Rows that are applied together: an entry with its parts, a budget line, or a rate.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// The last change of these rows that the sender knows, per device.
    pub seen: Position,
    pub rows: Vec<Row>,
}

/// What a Mac holds: its hello, and its receipts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub format: u32,
    pub schema: u32,
    /// `None` before the Mac has one.
    pub household: Option<String>,
    pub position: Position,
}

/// The content of a batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    pub format: u32,
    pub schema: u32,
    pub household: String,
    /// What the receiver held when this was made.
    pub from: Position,
    /// What the receiver holds after it.
    pub to: Position,
    /// The household, members, accounts and categories the receiver lacks, all of them.
    pub catalogue: Vec<Row>,
    pub groups: Vec<Group>,
}

impl State {
    pub fn encode(&self) -> Result<Vec<u8>, SyncError> {
        serde_json::to_vec(self).map_err(|_| SyncError::Storage)
    }
    /// Reads the other Mac's state; `schema` is this Mac's.
    pub fn decode(bytes: &[u8], _schema: u32) -> Result<Self, SyncError> {
        serde_json::from_slice(bytes).map_err(|_| SyncError::Malformed)
    }
}

impl Payload {
    pub fn encode(&self) -> Result<Vec<u8>, SyncError> {
        serde_json::to_vec(self).map_err(|_| SyncError::Storage)
    }
    /// Reads the other Mac's batch; `schema` is this Mac's.
    pub fn decode(bytes: &[u8], _schema: u32) -> Result<Self, SyncError> {
        serde_json::from_slice(bytes).map_err(|_| SyncError::Malformed)
    }
}

impl Serialize for Field {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.stamp {
            Some(stamp) => (&self.value, stamp.hlc, &stamp.device).serialize(s),
            None => (&self.value,).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Shape {
            Changed(Value, crate::Hlc, String),
            NeverChanged((Value,)),
        }
        Ok(match Shape::deserialize(d)? {
            Shape::Changed(value, hlc, device) => Self {
                value,
                stamp: Some(Stamp { hlc, device }),
            },
            Shape::NeverChanged((value,)) => Self { value, stamp: None },
        })
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::Hlc;

    const SCHEMA: u32 = 10;

    fn field(value: Value, stamp: Option<(u64, &str)>) -> Field {
        Field {
            value,
            stamp: stamp.map(|(hlc, device)| Stamp {
                hlc: Hlc::from_u64(hlc),
                device: device.into(),
            }),
        }
    }
    fn position(device: &str, hlc: u64) -> Position {
        let mut p = Position::default();
        p.raise(device, Hlc::from_u64(hlc));
        p
    }
    /// A posting whose account is the other member's (slice 2): it has no account.
    fn payload() -> Payload {
        let posting = Row {
            table: "posting".into(),
            id: "p1".into(),
            fields: [
                ("leg", field(Value::Text("hidden".into()), Some((7, "a")))),
                ("account_id", field(Value::Null, Some((7, "a")))),
                ("amount_minor", field(Value::Int(-1_000), Some((7, "a")))),
                ("memo", field(Value::Null, None)),
            ]
            .map(|(name, f)| (name.to_owned(), f))
            .into(),
        };
        Payload {
            format: FORMAT,
            schema: SCHEMA,
            household: "h1".into(),
            from: position("a", 5),
            to: position("a", 7),
            catalogue: vec![],
            groups: vec![Group {
                seen: position("a", 7),
                rows: vec![posting],
            }],
        }
    }

    #[test]
    fn a_posting_with_no_account_is_read_back_unchanged() {
        let bytes = payload().encode().unwrap();
        assert_eq!(Payload::decode(&bytes, SCHEMA), Ok(payload()));
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            r#"{"format":1,"schema":10,"household":"h1","from":{"a":5},"to":{"a":7},"catalogue":[],"groups":[{"seen":{"a":7},"rows":[{"table":"posting","id":"p1","fields":{"account_id":[null,7,"a"],"amount_minor":[-1000,7,"a"],"leg":["hidden",7,"a"],"memo":[null]}}]}]}"#
        );
    }
}
