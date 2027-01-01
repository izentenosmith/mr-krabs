//! What two Macs send each other, as JSON: whole numbers and text only, in a fixed order, so the
//! same content always gives the same bytes. The bytes hold private data: never log them.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Hlc, MAX_BATCH_BYTES, MAX_BATCH_ROWS, MAX_HELLO_BYTES, Position, Stamp, SyncError};

/// Grows when these shapes change without a migration.
pub const FORMAT: u32 = 3;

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
    /// The latest change of the receiver's that ever came here, also one past the position: a batch
    /// that is cut short brings more than it claims.
    pub yours: Option<Hlc>,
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
    /// What the sender holds of other devices' changes, as in its hello: a change of the receiver
    /// past this is one the sender didn't know of.
    pub held: Position,
    /// As in the sender's hello.
    pub yours: Option<Hlc>,
    /// The household, members, accounts and categories the receiver lacks, all of them.
    pub catalogue: Vec<Row>,
    pub groups: Vec<Group>,
}

impl State {
    pub fn encode(&self) -> Result<Vec<u8>, SyncError> {
        encode(self, MAX_HELLO_BYTES)
    }
    /// Reads the other Mac's state; `schema` is this Mac's.
    pub fn decode(bytes: &[u8], schema: u32) -> Result<Self, SyncError> {
        decode(bytes, schema, MAX_HELLO_BYTES)
    }
}

impl Payload {
    pub fn encode(&self) -> Result<Vec<u8>, SyncError> {
        encode(self, MAX_BATCH_BYTES)
    }

    /// Reads the other Mac's batch; `schema` is this Mac's.
    pub fn decode(bytes: &[u8], schema: u32) -> Result<Self, SyncError> {
        let payload: Self = decode(bytes, schema, MAX_BATCH_BYTES)?;
        if payload.is_consistent() {
            Ok(payload)
        } else {
            Err(SyncError::Malformed)
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.catalogue
            .iter()
            .chain(self.groups.iter().flat_map(|g| &g.rows))
    }

    /// No more rows than the cap, none twice, and no claim of a change that isn't here.
    fn is_consistent(&self) -> bool {
        let mut ids = HashSet::new();
        let carried: HashSet<(&str, Hlc)> = self
            .rows()
            .flat_map(Row::stamps)
            .map(|s| (s.device.as_str(), s.hlc))
            .collect();
        self.rows().count() <= MAX_BATCH_ROWS
            && self.rows().all(|r| ids.insert((&r.table, &r.id)))
            && self.to.iter().all(|claim| carried.contains(&claim))
    }
}

impl Row {
    pub fn stamps(&self) -> impl Iterator<Item = &Stamp> {
        self.fields.values().filter_map(|f| f.stamp.as_ref())
    }
}

fn encode(content: &impl Serialize, cap: usize) -> Result<Vec<u8>, SyncError> {
    let bytes = serde_json::to_vec(content).map_err(|_| SyncError::Storage)?;
    if bytes.len() > cap {
        return Err(SyncError::Storage);
    }
    Ok(bytes)
}

/// Compares the versions first: the rest of another version may have another shape.
fn decode<T: DeserializeOwned>(bytes: &[u8], schema: u32, cap: usize) -> Result<T, SyncError> {
    #[derive(Deserialize)]
    struct Version {
        format: u32,
        schema: u32,
    }
    if bytes.len() > cap {
        return Err(SyncError::Malformed);
    }
    let theirs: Version = serde_json::from_slice(bytes).map_err(|_| SyncError::Malformed)?;
    match (theirs.format, theirs.schema).cmp(&(FORMAT, schema)) {
        Ordering::Equal => serde_json::from_slice(bytes).map_err(|_| SyncError::Malformed),
        order => Err(SyncError::UpdateNeeded {
            this_mac: order.is_gt(),
        }),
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
            Changed(Value, Hlc, String),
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

    const SCHEMA: u32 = 11;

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
            held: position("b", 3),
            yours: Some(Hlc::from_u64(4)),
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
            r#"{"format":FORMAT,"schema":11,"household":"h1","from":{"a":5},"to":{"a":7},"held":{"b":3},"yours":4,"catalogue":[],"groups":[{"seen":{"a":7},"rows":[{"table":"posting","id":"p1","fields":{"account_id":[null,7,"a"],"amount_minor":[-1000,7,"a"],"leg":["hidden",7,"a"],"memo":[null]}}]}]}"#
                .replace("FORMAT", &FORMAT.to_string())
        );
    }

    fn state() -> State {
        State {
            format: FORMAT,
            schema: SCHEMA,
            household: None,
            position: position("a", 5),
            yours: None,
        }
    }

    /// Also when the rest can't be read by this version.
    #[test]
    fn another_version_says_which_mac_to_update_before_anything_else() {
        for (format, schema, this_mac) in [
            (FORMAT, SCHEMA + 1, true),
            (FORMAT, SCHEMA - 1, false),
            (FORMAT + 1, SCHEMA, true),
            (FORMAT + 1, SCHEMA - 1, true),
            (FORMAT - 1, SCHEMA + 1, false),
        ] {
            let bytes = format!(r#"{{"format":{format},"schema":{schema},"unknown":[1.5]}}"#);
            let refused = SyncError::UpdateNeeded { this_mac };
            assert_eq!(
                State::decode(bytes.as_bytes(), SCHEMA),
                Err(refused.clone())
            );
            assert_eq!(Payload::decode(bytes.as_bytes(), SCHEMA), Err(refused));
        }
    }

    #[test]
    fn bytes_that_are_not_a_whole_batch_are_malformed() {
        let good = String::from_utf8(payload().encode().unwrap()).unwrap();
        for (from, to) in [
            ("-1000", "-1000.0"),
            ("-1000", "true"),
            ("-1000", "[1]"),
            ("-1000", "9223372036854775808"),
            ("[null]", "[]"),
            ("[null]", "[null,7]"),
            ("[null]", "[null,7,\"a\",1]"),
            // A stamp SQLite can't hold, and one before all stamps.
            ("[-1000,7,", "[-1000,9223372036854775808,"),
            ("[-1000,7,", "[-1000,-7,"),
            ("\"catalogue\":[],", ""),
            ("\"catalogue\":[],", "\"catalogue\":[],\"extra\":1,"),
            ("\"id\":\"p1\",", "\"id\":\"p1\",\"extra\":1,"),
            ("}]}]}", "}]}]}x"),
        ] {
            assert!(good.contains(from), "{from}");
            let wrong = good.replace(from, to);
            let read = Payload::decode(wrong.as_bytes(), SCHEMA);
            assert_eq!(read, Err(SyncError::Malformed), "{from} -> {to}");
        }
    }

    #[test]
    fn a_batch_may_not_claim_a_change_it_does_not_carry_nor_a_row_twice() {
        let mut claims_more = payload();
        claims_more.to.raise("a", Hlc::from_u64(8));
        let mut twice = payload();
        twice.groups.push(twice.groups[0].clone());
        let mut in_both = payload();
        in_both.catalogue = in_both.groups[0].rows.clone();
        for wrong in [claims_more, twice, in_both] {
            let bytes = wrong.encode().unwrap();
            assert_eq!(Payload::decode(&bytes, SCHEMA), Err(SyncError::Malformed));
        }
    }

    #[test]
    fn a_batch_at_the_caps_is_read_and_one_past_them_is_not() {
        let mut row_by_row = payload();
        let row = row_by_row.groups[0].rows[0].clone();
        let with_rows = |p: &mut Payload, n: usize| {
            p.groups[0].rows = (0..n)
                .map(|i| Row {
                    id: format!("p{i}"),
                    ..row.clone()
                })
                .collect();
            p.encode().unwrap()
        };
        let bytes = with_rows(&mut row_by_row, MAX_BATCH_ROWS);
        assert!(Payload::decode(&bytes, SCHEMA).is_ok());
        let bytes = with_rows(&mut row_by_row, MAX_BATCH_ROWS + 1);
        assert_eq!(Payload::decode(&bytes, SCHEMA), Err(SyncError::Malformed));

        let padded = |mut bytes: Vec<u8>, size: usize| {
            bytes.resize(size, b' ');
            bytes
        };
        let batch = |size| Payload::decode(&padded(payload().encode().unwrap(), size), SCHEMA);
        assert_eq!(batch(MAX_BATCH_BYTES), Ok(payload()));
        assert_eq!(batch(MAX_BATCH_BYTES + 1), Err(SyncError::Malformed));
        let hello = |size| State::decode(&padded(state().encode().unwrap(), size), SCHEMA);
        assert_eq!(hello(MAX_HELLO_BYTES), Ok(state()));
        assert_eq!(hello(MAX_HELLO_BYTES + 1), Err(SyncError::Malformed));
    }

    #[test]
    fn a_state_over_its_cap_is_not_sent() {
        let mut wide = state();
        for i in 0..2_000 {
            wide.position
                .raise(&format!("0190d000-0000-7000-8000-{i:012}"), Hlc::new(1, 0));
        }
        assert_eq!(wide.encode(), Err(SyncError::Storage));
    }
}
