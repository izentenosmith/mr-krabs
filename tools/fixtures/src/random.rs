//! SplitMix64: a few lines of integer arithmetic that will give the same numbers forever, which
//! no random-number crate promises for its ranges.

pub(crate) struct Random(u64);

impl Random {
    /// `purpose` keeps two uses of one seed from drawing the same numbers.
    pub(crate) fn new(seed: u64, purpose: &str) -> Self {
        let start = purpose.bytes().fold(seed, |state, byte| {
            Self(state ^ u64::from(byte)).next_number()
        });
        Self(start)
    }

    fn next_number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number from `low` to `high`, both included. The slight bias does not matter here.
    pub(crate) fn between(&mut self, low: i64, high: i64) -> i64 {
        let span = high.abs_diff(low) + 1;
        low.wrapping_add_unsigned(self.next_number() % span)
    }
}
