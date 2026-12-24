//! Why a field was refused: the only way an i18n key gets into `ApiError.fields`
//! (DEC-903 Q9, N-905). Every reason here must have copy under `errors.field` in both
//! catalogues; `tests/i1_i18n_keys_acceptance.rs` checks it.

use serde::{Deserialize, Serialize};

/// A field refusal's reason. On the wire it is the i18n key `errors.field.<reason>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldReason {}

impl FieldReason {
    /// Every reason the core can emit.
    pub const ALL: &'static [FieldReason] = &[];

    /// The i18n key the UI looks up, `errors.field.<reason>`.
    pub fn key(self) -> String {
        match self {}
    }
}
