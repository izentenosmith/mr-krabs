//! One version of an entry's money: what it is, who paid, its live parts and its shares.

use serde::{Deserialize, Serialize};

/// The money of an entry, whole. Its values only: who made it and when is told beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryVersion {
    pub kind: String,
    pub payer_member_id: Option<String>,
    pub attributed_member_id: Option<String>,
    pub parts: Vec<VersionPart>,
    pub shares: Vec<VersionShare>,
}

/// A live posting of a version, by the posting's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionPart {
    pub id: String,
    pub leg: String,
    pub account_id: Option<String>,
    pub category_id: Option<String>,
    pub amount_minor: i64,
    pub currency_code: String,
    pub status: Option<String>,
}

/// What one member holds of a version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionShare {
    pub member_id: String,
    pub amount_minor: i64,
    pub currency_code: String,
}
