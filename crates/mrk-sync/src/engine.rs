//! The boundary between the sync engine and the network that carries its bytes.
//!
//! The network authenticates the other Mac and checks that it is paired, then runs this loop
//! against [`SyncEngine`]:
//!
//! 1. The Mac that opened the connection sends its [`hello`](SyncEngine::hello); the other
//!    answers with its own. The hello received is the first `peer_state`.
//! 2. Each side sends what [`next_batch`](SyncEngine::next_batch) gives for that `peer_state`,
//!    and answers each batch it receives with the receipt from [`apply`](SyncEngine::apply).
//! 3. The receipt received replaces `peer_state`. Each direction has at most one batch waiting
//!    for its receipt.
//! 4. `None` means there is nothing more to send, until [`position`](SyncEngine::position) moves.
//!
//! The same receipt followed by a batch with the same bytes means no progress: the network stops
//! with an error. After a dropped connection both sides start again at `hello`.
//!
//! **What the other Mac hears of a refusal.** `ClockAhead`, `Malformed` and `Storage` reach it as
//! one word, "refused", with nothing that tells them apart: not the kind, not the id, not a pause
//! of another length. A modified Mac sends one batch after another and compares the answers, and
//! two different ones would tell it what this Mac keeps private. The kind stays on this Mac, for
//! its log and its screen. `UpdateNeeded`, `OtherHousehold` and `IdentityReset` keep a word of
//! their own: the people have to do something about them, and none depends on private data.
//!
//! **After a refusal the network does the same for every kind:** that direction stops until the
//! next connection. It never tries the same batch again on this one, not even for `Storage`.
//!
//! All the bytes are opaque to the network, which frames, tags and encrypts them.
//! They hold private household data: never log them.

use std::fmt;

/// Most rows in a batch.
pub const MAX_BATCH_ROWS: usize = 1_000;
/// Most bytes in a batch.
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
/// Most bytes in a hello.
pub const MAX_HELLO_BYTES: usize = 64 * 1024;
/// Most bytes in a receipt.
pub const MAX_RECEIPT_BYTES: usize = 64 * 1024;

/// The other Mac: the `device.id` the network authenticated, never one read from the bytes.
///
/// ```
/// let device_id = "0193a000-0000-7000-8000-000000000001";
/// let peer: mrk_sync::PeerId = mrk_sync::PeerId::from_device_id(device_id);
/// ```
///
/// Ids are plain strings elsewhere, so nothing converts into one by itself: whoever builds it says
/// that the text is a device's id, not a member's.
///
/// ```compile_fail
/// let member_id = "0193a000-0000-7000-8000-000000000001";
/// let peer: mrk_sync::PeerId = member_id.into();
/// ```
///
/// ```compile_fail
/// let member_id = String::from("0193a000-0000-7000-8000-000000000001");
/// let peer: mrk_sync::PeerId = member_id.into();
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeerId(String);

impl PeerId {
    /// Any text is accepted: [`next_batch`](SyncEngine::next_batch) and
    /// [`apply`](SyncEngine::apply) answer [`SyncError::UnknownPeer`] to an id that is not paired.
    pub fn from_device_id(id: impl Into<String>) -> Self {
        Self(id.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Rows the other Mac lacks and may see. An entry and its parts are never split between two
/// batches.
///
/// `Debug` shows the size of the bytes, not the bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Batch {
    pub bytes: Vec<u8>,
    /// Rows still to send after this batch. The bytes don't tell the other Mac: the network sends
    /// it beside them.
    pub remaining: u64,
}

/// What applying a batch did.
///
/// `Debug` shows the size of the receipt, not its bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Applied {
    /// The `peer_state` for the sender's next batch.
    pub receipt: Vec<u8>,
    /// Rows this Mac changed.
    pub changed: u64,
    /// Conflicts left for the user to resolve.
    pub conflicts: u64,
}

impl fmt::Debug for Batch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Batch")
            .field("bytes", &self.bytes.len())
            .field("remaining", &self.remaining)
            .finish()
    }
}

impl fmt::Debug for Applied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Applied")
            .field("receipt", &self.receipt.len())
            .field("changed", &self.changed)
            .field("conflicts", &self.conflicts)
            .finish()
    }
}

/// Why a call was refused. A call that fails writes nothing.
///
/// Errors carry ids and sizes, never names or amounts.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SyncError {
    /// The two databases have different schema versions, and `this_mac` says whether this Mac is
    /// the one to update. Retry after updating.
    #[error("{} needs an update before it can sync", if *this_mac { "this Mac" } else { "the other Mac" })]
    UpdateNeeded { this_mac: bool },
    /// The other Mac belongs to another household. A Mac with no household yet never gets this.
    /// Don't retry.
    #[error("the other Mac is in another household")]
    OtherHousehold,
    /// This Mac lacks changes of its own that the other Mac already holds: its database was put
    /// back outside the app's restore. It must take a new identity and pair again. Told from one
    /// number, the latest change of its own that this Mac ever sent in a row: a later one that
    /// comes back was sent by a database this Mac no longer has. Only this Mac can tell, so the
    /// network has to let the other one know. Don't retry.
    #[error("this Mac lacks changes of its own and must pair again")]
    IdentityReset,
    /// The other Mac was never paired or is revoked, which can happen while connected. Don't
    /// retry.
    #[error("the other Mac is not paired with this one")]
    UnknownPeer,
    /// The other Mac's stamps are more than [`MAX_DRIFT_MS`](crate::hlc::MAX_DRIFT_MS) ahead
    /// of this Mac's clock; either clock may be the wrong one. The other Mac hears "refused".
    /// Tried again at the next connection.
    #[error("the other Mac's changes are dated over 24 hours ahead of this Mac's clock")]
    ClockAhead,
    /// One group of rows this Mac has to send is over the caps by itself; `id` names it and
    /// `bytes` is its size, which is under the byte cap when the group has too many rows. It is
    /// never skipped, so the sync stops. Don't retry.
    #[error("{id} is too large to send: {bytes} bytes")]
    TooLarge { id: String, bytes: u64 },
    /// The bytes received can't be read, are over the caps, or hold what this Mac takes from
    /// nobody. That includes an honest change of something this Mac no longer shares (docs/05).
    /// The other Mac hears "refused". No retry solves it before the data changes; the next
    /// connection tries once.
    #[error("the bytes received can't be read or are too many")]
    Malformed,
    /// The database failed, a call panicked, or a panic left the app's lock poisoned. Also the
    /// answer to right changes of the two Macs that can't be merged yet (docs/05), which no retry
    /// solves until one of them changes something. The other Mac hears "refused". Tried again at
    /// the next connection, never on the same one.
    #[error("this Mac's data could not be used")]
    Storage,
}

// Proposed, for M8 and the owner to approve with slice 5's other changes of this contract, before
// their PR: "remembers two things", which was "one thing", the latest change ever sent.
/// What the network needs from the engine of one Mac.
///
/// Except for [`position`](Self::position), calls block, and each is one database transaction.
/// Any call may follow any other. The engine remembers two things between them, in the database: the
/// latest change of its own that it ever sent, for [`SyncError::IdentityReset`], and the ids of the
/// rows that it sent to each Mac. The second never changes what the same `peer_state` is given.
///
/// The other Mac is always the `peer` given. The engine trusts nothing the bytes say about who sent
/// them.
pub trait SyncEngine: Send + Sync {
    /// What this Mac already holds, for `peer`: only what [`apply`](Self::apply) left on the disk.
    /// Works before this Mac has a household.
    fn hello(&self, peer: &PeerId) -> Result<Vec<u8>, SyncError>;
    /// The next rows `peer` lacks and may see, or `None` when there are none. `peer_state` is its
    /// hello or its last receipt. A Mac with no household yet has nothing to send: `None`,
    /// unless one of the errors applies.
    ///
    /// While nothing changes on this Mac, the same `peer_state` gives the same bytes.
    ///
    /// It may write the latest change of this Mac that it sends, which doesn't move
    /// [`position`](Self::position). That is on the disk before the bytes are returned; when it
    /// can't be saved the answer is [`SyncError::Storage`], and there are no bytes.
    ///
    /// Checks in its own transaction that `peer` is still paired. A group of rows that fits in no
    /// batch is [`SyncError::TooLarge`].
    fn next_batch(&self, peer: &PeerId, peer_state: &[u8]) -> Result<Option<Batch>, SyncError>;
    /// Applies a batch from `peer`, whole or not at all.
    ///
    /// Batches may arrive twice, late or out of order. One that would leave a gap changes nothing,
    /// and its receipt says where to resume. One that leaves no gap and was not applied before
    /// always moves the receipt.
    ///
    /// Whether a batch is applied or refused, and what the receipt says, never depends on something
    /// `peer` may not see. Where this Mac leaves a change out, the call is `Ok` and the receipt is
    /// the one it would have been. `changed` does depend on it: it is for this Mac, never for
    /// `peer`.
    ///
    /// The receipt is returned only once what it says is on the disk, because `peer` may then remove
    /// or forget what this Mac says it holds. When that can't be done the answer is
    /// [`SyncError::Storage`], and there is no receipt.
    ///
    /// Checks in its own transaction that `peer` is still paired. Works before this Mac has a
    /// household: the first batch brings it, with its members.
    fn apply(&self, peer: &PeerId, batch: &[u8]) -> Result<Applied, SyncError>;
    /// A number that changes after every commit that logged a change; only whether it differs
    /// means something. Never waits for the lock that the app's commands and the other calls
    /// take.
    ///
    /// Read it before [`next_batch`](Self::next_batch), so a change made meanwhile is not missed.
    /// When it moves, `next_batch` may still give `None`: private changes move it too.
    fn position(&self) -> u64;
}
