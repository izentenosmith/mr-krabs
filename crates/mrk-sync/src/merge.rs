//! What another Mac's rows change in this one's (docs/05 "Merge rules").

use crate::hlc::MAX_DRIFT_MS;
use crate::wire::Row;
use crate::{Position, Stamp, SyncError};

/// One of these stamps is further ahead of this Mac's clock than two clocks may be.
pub fn is_clock_ahead<'a>(stamps: impl IntoIterator<Item = &'a Stamp>, now_ms: u64) -> bool {
    let most = now_ms.saturating_add(MAX_DRIFT_MS);
    stamps.into_iter().any(|s| s.hlc.millis() > most)
}

/// The fields of `theirs` that replace this Mac's: those with the later stamp, or all of them when
/// this Mac lacks the row. `me` is this Mac's device and `now_ms` its clock.
///
/// A change of this very Mac never replaces what it has, with no word about it: this Mac has its own
/// changes, so a later one there was made up, and a refusal would say when the real one was made.
pub fn winners<'a>(
    mine: Option<&Row>,
    theirs: &'a Row,
    me: &str,
    now_ms: u64,
) -> Result<Vec<&'a str>, SyncError> {
    let mut won = Vec::new();
    for (name, their) in &theirs.fields {
        let my = mine.and_then(|r| r.fields.get(name));
        // No stamp is before every stamp.
        let is_from_here = their.stamp.as_ref().is_some_and(|s| s.device == me);
        let is_later = my.is_none_or(|my| their.stamp > my.stamp && !is_from_here);
        if is_clock_ahead(&their.stamp, now_ms) {
            return Err(SyncError::ClockAhead);
        }
        if is_later {
            won.push(name.as_str());
        }
    }
    Ok(won)
}

/// Both Macs changed the same thing, neither knowing the other's change. `mine` and `theirs` are
/// the stamps of that thing on each, `my_seen` and `their_seen` what each knew of the group.
pub fn is_concurrent<'a>(
    mine: impl IntoIterator<Item = &'a Stamp>,
    their_seen: &Position,
    theirs: impl IntoIterator<Item = &'a Stamp>,
    my_seen: &Position,
) -> bool {
    mine.into_iter().any(|s| !their_seen.holds(s)) && theirs.into_iter().any(|s| !my_seen.holds(s))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::Hlc;
    use crate::wire::{Field, Value};

    const ME: &str = "b";
    const NOW: u64 = 1_000;

    fn stamp(millis: u64, device: &str) -> Stamp {
        Stamp {
            hlc: Hlc::new(millis, 0),
            device: device.into(),
        }
    }
    fn row(fields: &[(&str, i64, Option<Stamp>)]) -> Row {
        Row {
            table: "category".into(),
            id: "c1".into(),
            fields: fields
                .iter()
                .map(|(name, value, stamp)| {
                    let field = Field {
                        value: Value::Int(*value),
                        stamp: stamp.clone(),
                    };
                    (name.to_string(), field)
                })
                .collect(),
        }
    }

    #[test]
    fn each_field_goes_to_the_later_stamp_and_then_to_the_higher_device() {
        let mine = row(&[
            ("a_later", 1, Some(stamp(6, "b"))),
            ("b_earlier", 1, Some(stamp(4, "b"))),
            ("c_tie_won", 1, Some(stamp(5, "b"))),
            ("d_tie_lost", 1, Some(stamp(5, "b"))),
            ("e_same", 1, Some(stamp(5, "a"))),
            ("f_never_here", 1, None),
            ("g_never_there", 1, Some(stamp(5, "b"))),
            ("h_never", 1, None),
        ]);
        let theirs = row(&[
            ("a_later", 2, Some(stamp(5, "a"))),
            ("b_earlier", 2, Some(stamp(5, "a"))),
            ("c_tie_won", 2, Some(stamp(5, "c"))),
            ("d_tie_lost", 2, Some(stamp(5, "a"))),
            ("e_same", 1, Some(stamp(5, "a"))),
            ("f_never_here", 2, Some(stamp(1, "a"))),
            ("g_never_there", 2, None),
            ("h_never", 2, None),
        ]);
        assert_eq!(
            winners(Some(&mine), &theirs, ME, NOW),
            Ok(vec!["b_earlier", "c_tie_won", "f_never_here"])
        );
    }

    #[test]
    fn a_row_this_mac_lacks_is_taken_whole() {
        let theirs = row(&[("icon", 2, None), ("name", 2, Some(stamp(5, "a")))]);
        assert_eq!(winners(None, &theirs, ME, NOW), Ok(vec!["icon", "name"]));
    }

    #[test]
    fn a_change_of_this_mac_never_replaces_what_it_has() {
        let theirs = row(&[("name", 2, Some(stamp(5, ME)))]);
        // Made up, known, and replaced here since: they still have the old one.
        for mine in [stamp(4, ME), stamp(4, "a"), stamp(5, ME), stamp(6, "a")] {
            let mine = row(&[("name", 1, Some(mine))]);
            assert_eq!(winners(Some(&mine), &theirs, ME, NOW), Ok(vec![]));
        }
        assert_eq!(winners(None, &theirs, ME, NOW), Ok(vec!["name"]));
    }

    #[test]
    fn a_stamp_over_24_hours_ahead_is_refused_and_one_at_24_hours_is_not() {
        for (ahead, answer) in [
            (MAX_DRIFT_MS, Ok(vec!["name"])),
            (MAX_DRIFT_MS + 1, Err(SyncError::ClockAhead)),
        ] {
            let theirs = row(&[("name", 2, Some(stamp(NOW + ahead, "a")))]);
            assert_eq!(winners(None, &theirs, ME, NOW), answer);
        }
    }

    #[test]
    fn changes_are_concurrent_only_when_neither_mac_knew_the_others() {
        let seen = |of: &[(&str, u64)]| {
            let mut p = Position::default();
            for (device, millis) in of {
                p.raise(device, Hlc::new(*millis, 0));
            }
            p
        };
        let (mine, theirs) = (stamp(6, "b"), stamp(5, "a"));
        for (their_seen, my_seen, concurrent) in [
            (seen(&[("a", 5)]), seen(&[("b", 6)]), true),
            (seen(&[("a", 5), ("b", 6)]), seen(&[("b", 6)]), false),
            (seen(&[("a", 5)]), seen(&[("a", 5), ("b", 6)]), false),
            (
                seen(&[("a", 5), ("b", 3)]),
                seen(&[("a", 2), ("b", 6)]),
                true,
            ),
        ] {
            let answer = is_concurrent([&mine], &their_seen, [&theirs], &my_seen);
            assert_eq!(answer, concurrent, "{their_seen:?} {my_seen:?}");
        }
        // Only one of them changed it.
        assert!(!is_concurrent([], &seen(&[]), [&theirs], &seen(&[])));
        assert!(!is_concurrent([&mine], &seen(&[]), [], &seen(&[])));
    }
}
