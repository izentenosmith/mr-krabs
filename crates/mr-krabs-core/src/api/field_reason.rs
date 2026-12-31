//! Why a field was refused: the only way an `errors.field.*` i18n key gets into
//! `ApiError.fields` (DEC-903 Q9, N-905). Every reason here must have copy under
//! `errors.field` in both UI catalogues; `tests/i1_i18n_keys_acceptance.rs` checks it.

macro_rules! field_reasons {
    ($($(#[$doc:meta])* $variant:ident => $wire:literal,)*) => {
        /// A field refusal's reason. On the wire it is the i18n key `errors.field.<reason>`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum FieldReason {
            $($(#[$doc])* $variant,)*
        }

        impl FieldReason {
            /// Every reason the core can emit.
            pub const ALL: &'static [FieldReason] = &[$(FieldReason::$variant,)*];

            /// The reason as the catalogue names it (`required`).
            pub fn as_str(self) -> &'static str {
                match self {
                    $(FieldReason::$variant => $wire,)*
                }
            }
        }
    };
}

field_reasons! {
    Required => "required",
    TooLong => "tooLong",
    TooMany => "tooMany",
    Invalid => "invalid",
    InvalidAmount => "invalidAmount",
    InvalidDate => "invalidDate",
    InvalidName => "invalidName",
    InvalidRange => "invalidRange",
    OutOfRange => "outOfRange",
    RangeOrder => "rangeOrder",
    UnsupportedCurrency => "unsupportedCurrency",
    CurrencyMismatch => "currencyMismatch",
    SameCurrency => "sameCurrency",
    SameAccount => "sameAccount",
    NotFound => "notFound",
    Archived => "archived",
    /// Only its owner corrects what is on the account (DEC-593).
    OwnerOnly => "ownerOnly",
    NotAllowed => "notAllowed",
    WrongKind => "wrongKind",
    Mismatch => "mismatch",
    Duplicate => "duplicate",
    MergeRequired => "mergeRequired",
    Cycle => "cycle",
    FullNumber => "fullNumber",
    LockedByPostings => "lockedByPostings",
    UnderReview => "underReview",
    NotEditable => "notEditable",
    HouseholdAccount => "householdAccount",
    NotAnExpense => "notAnExpense",
    UnknownMember => "unknownMember",
    ExternalZero => "externalZero",
    PassphraseTooShort => "passphraseTooShort",
    NotActionable => "notActionable",
    NotOccurrence => "notOccurrence",
    NoLaterOccurrence => "noLaterOccurrence",
    NotCandidate => "notCandidate",
    NotTemplate => "notTemplate",
    AlreadyLinked => "alreadyLinked",
    /// A card linked to itself.
    SelfLink => "self",
    NotACard => "notACard",
    Chained => "chained",
    /// The UI's generic "check this field" copy.
    Unknown => "unknown",
    HasInstallments => "hasInstallments",
    LinkedSection => "linkedSection",
    BeforePurchase => "beforePurchase",
    InvalidRate => "invalidRate",
    Taken => "taken",
    NotPending => "notPending",
    NotWithSplit => "notWithSplit",
    BelowPrice => "belowPrice",
    InvalidMonth => "invalidMonth",
    NotPersonal => "notPersonal",
    SameMember => "sameMember",
    NoHouseholdPart => "noHouseholdPart",
    UnknownParticipant => "unknownParticipant",
    InvalidPart => "invalidPart",
    InvalidPercent => "invalidPercent",
    ValueRequired => "valueRequired",
    Negative => "negative",
    NotPositive => "notPositive",
    Empty => "empty",
    NoSecondPerson => "noSecondPerson",
    NoMember => "noMember",
    PercentNotHundred => "percentNotHundred",
    Missing => "missing",
    Over => "over",
    FixedNotAllowed => "fixedNotAllowed",
    Mixed => "mixed",
    NotWithInstallments => "notWithInstallments",
}

impl FieldReason {
    /// The i18n key the UI looks up, `errors.field.<reason>`.
    pub fn key(self) -> String {
        format!("errors.field.{}", self.as_str())
    }
}
