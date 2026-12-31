//! Pairing with the household's other Mac (docs/04, REQ-805, REQ-813).
//!
//! The types that hold a code or a computer's name have no `Debug`, so that none is logged.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Whether this Mac is paired, and what stops it from syncing.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusDto {
    pub paired_mac: Option<PairedMacDto>,
    /// `None` when there is nothing to say of syncing: this Mac isn't paired.
    pub state: Option<SyncState>,
    /// The first in the order of the list. It holds until what failed works.
    pub problem: Option<SyncProblem>,
    /// Goes with the problem `tooLarge`, when it is a transaction.
    pub too_large: Option<TooLargeDto>,
    /// When the two were last brought up to date, in UTC. `None` until the first time.
    pub last_sync_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    /// Connected, and neither Mac has anything left to send.
    UpToDate,
    Syncing,
    /// Not connected with the other Mac.
    Unreachable,
    /// Something waits for a person: see `problem`.
    NeedsYou,
}

/// A transaction of this Mac that can't be sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TooLargeDto {
    /// Or its category's name, when it has none.
    pub description: String,
    pub date: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PairedMacDto {
    pub computer_name: String,
}

/// In the order in which they are shown when there are several.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SyncProblem {
    /// A backup was restored, the database came from another Mac, or it went back to an earlier
    /// copy. Only in the last case is there still a paired Mac.
    PairAgain,
    UnpairedByOther,
    UpdateThisMac,
    UpdateOtherMac,
    OtherHousehold,
    OtherMustPairAgain,
    /// The other Mac's changes are dated over a day ahead of this Mac's clock.
    ClocksApart,
    TooLarge,
    /// What the other Mac sent, or its answers didn't move.
    Unreadable,
    /// It couldn't be read or saved, or the two Macs' changes can't be merged yet.
    ThisMacsData,
    /// On the other Mac, which knows why.
    StoppedThere,
    /// The key store didn't give the key.
    KeyRefused,
    /// The key store has no key, or an entry that isn't one; or the other Mac's saved key can't be
    /// read.
    KeyMissing,
    /// The key store hasn't answered yet: it may be asking the person.
    ReadingKey,
}

/// One of the partner's accounts that shows less here once each has their own Mac.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountChangeDto {
    pub id: String,
    pub name: String,
    pub stays: WhatStays,
    /// `false` for "Por cobrar", whose visibility nobody chooses.
    pub can_change: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum WhatStays {
    Balance,
    Nothing,
}

#[derive(Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JoinCodeInput {
    /// From the list of `searching`.
    pub mac_id: String,
    /// As typed: six digits, with or without spaces.
    pub code: String,
}

/// How far the pairing is. The first Mac shows a code and the new one types it.
#[derive(Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "step",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PairingDto {
    /// Keeping a new key, before anything else.
    Preparing,
    ShowingCode {
        code: String,
        seconds_left: u32,
        tries_left: u8,
        has_failed_try: bool,
        /// This Mac's name, by which the other finds it.
        computer_name: String,
        network: NetworkState,
    },
    CodeGone {
        why: CodeGoneWhy,
    },
    /// The code was right; the other Mac's person has to confirm.
    WaitingForOther,
    Searching {
        macs: Vec<NearbyMacDto>,
        network: NetworkState,
        /// A code is being tried.
        is_checking: bool,
        last_try: Option<LastTry>,
    },
    /// The code was right; this Mac's person has to confirm.
    Confirm {
        computer_name: String,
    },
    Confirming,
    Paired {
        computer_name: String,
    },
    /// Nothing was paired. Only after `noAnswer` may the other Mac list this one.
    Ended {
        why: PairingEnd,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NearbyMacDto {
    pub id: String,
    pub name: String,
    /// Whether it still shows a code. One that doesn't keeps its place in the list.
    pub is_there: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NetworkState {
    Unknown,
    Working,
    /// macOS hasn't allowed it, or a VPN prevents it.
    Blocked,
    NoNetwork,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CodeGoneWhy {
    Expired,
    UsedUp,
}

/// How the last code typed went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LastTry {
    WrongCode { tries_left: u8 },
    CodeGone,
    ConnectionLost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PairingEnd {
    Cancelled,
    CancelledThere,
    ConnectionLost,
    NoAnswer,
    UpdateHere,
    UpdateThere,
    KeyRefused,
    /// The database can't be written, as with a full disk.
    NotSavedHere,
    NotSavedThere,
    /// Both have the same device id: the data of one was copied from the other.
    SameMac,
    Refused,
    /// Also when another Mac was paired meanwhile, or a restore changed this one.
    Failed,
}
