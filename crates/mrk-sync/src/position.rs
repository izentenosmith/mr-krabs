//! Who changed what when, and what a Mac already holds.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Hlc;

/// One change: when, and on which device. The order is the one that decides a field (ADR-0005).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    pub hlc: Hlc,
    pub device: String,
}

/// One stamp per device: "I hold every change of that device up to here that I may see, or a later
/// one of the same field". A device not named: nothing of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position(BTreeMap<String, Hlc>);

impl Position {
    pub fn get(&self, device: &str) -> Option<Hlc> {
        self.0.get(device).copied()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, Hlc)> {
        self.0.iter().map(|(device, hlc)| (device.as_str(), *hlc))
    }
    pub fn holds(&self, stamp: &Stamp) -> bool {
        self.get(&stamp.device) >= Some(stamp.hlc)
    }
    /// Moves up to `hlc` for `device`; never back.
    pub fn raise(&mut self, device: &str, hlc: Hlc) {
        let held = self.0.entry(device.to_owned()).or_default();
        *held = hlc.max(*held);
    }
    /// Moves up to each of these changes.
    pub fn raise_to(&mut self, stamps: &[Stamp]) {
        for s in stamps {
            self.raise(&s.device, s.hlc);
        }
    }
    /// Nothing `other` holds is missing here. A batch that starts at `other` leaves no gap.
    pub fn covers(&self, other: &Position) -> bool {
        other.iter().all(|(d, hlc)| self.get(d) >= Some(hlc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(hlc: u64, device: &str) -> Stamp {
        Stamp {
            hlc: Hlc::from_u64(hlc),
            device: device.into(),
        }
    }
    fn position(of: &[(&str, u64)]) -> Position {
        let mut p = Position::default();
        for (device, hlc) in of {
            p.raise(device, Hlc::from_u64(*hlc));
        }
        p
    }

    #[test]
    fn a_position_holds_each_device_up_to_its_own_stamp() {
        let p = position(&[("a", 5), ("b", 9), ("a", 3)]);
        assert_eq!(p.get("a"), Some(Hlc::from_u64(5)), "never back");
        for (hlc, device, held) in [
            (5, "a", true),
            (6, "a", false),
            (9, "b", true),
            (10, "b", false),
            (1, "c", false),
        ] {
            assert_eq!(p.holds(&stamp(hlc, device)), held, "{hlc} {device}");
        }
    }

    #[test]
    fn a_batch_leaves_a_gap_when_it_starts_past_what_is_held_of_any_device() {
        let mine = position(&[("a", 5), ("b", 9)]);
        for (from, covered) in [
            (position(&[]), true),
            (position(&[("a", 5)]), true),
            (position(&[("a", 4), ("b", 9)]), true),
            (position(&[("a", 6)]), false),
            (position(&[("a", 1), ("b", 10)]), false),
            (position(&[("c", 1)]), false),
        ] {
            assert_eq!(mine.covers(&from), covered, "{from:?}");
        }
    }

    #[test]
    fn time_decides_before_the_device() {
        assert!(stamp(2, "a") > stamp(1, "b"));
        assert!(stamp(1, "b") > stamp(1, "a"));
    }
}
