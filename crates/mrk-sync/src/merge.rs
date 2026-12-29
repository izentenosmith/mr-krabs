//! What another Mac's rows change in this one's (docs/05 "Merge rules").

use crate::hlc::MAX_DRIFT_MS;
use crate::wire::Row;
use crate::{Stamp, SyncError};

/// The fields of `theirs` that replace this Mac's: those with the later stamp, or all of them when
/// this Mac lacks the row. `me` is this Mac's device and `now_ms` its clock.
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
        let is_later = my.is_none_or(|my| their.stamp > my.stamp);
        if let Some(stamp) = &their.stamp {
            check_ahead(stamp, now_ms)?;
            if is_later && stamp.device == me {
                return Err(SyncError::IdentityReset);
            }
        }
        if is_later {
            won.push(name.as_str());
        }
    }
    Ok(won)
}

/// A change that this Mac's clock puts more than a day ahead is refused.
pub fn check_ahead(stamp: &Stamp, now_ms: u64) -> Result<(), SyncError> {
    if stamp.hlc.millis() > now_ms.saturating_add(MAX_DRIFT_MS) {
        return Err(SyncError::ClockAhead);
    }
    Ok(())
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
    fn a_change_of_this_mac_that_it_does_not_have_is_an_identity_reset() {
        let theirs = row(&[("name", 2, Some(stamp(5, ME)))]);
        let lost = Err(SyncError::IdentityReset);
        assert_eq!(winners(None, &theirs, ME, NOW), lost);
        for (mine, answer) in [
            (stamp(4, ME), lost),
            (stamp(5, ME), Ok(vec![])),
            // Replaced here since: they still have the old one.
            (stamp(6, "a"), Ok(vec![])),
        ] {
            let mine = row(&[("name", 1, Some(mine))]);
            assert_eq!(winners(Some(&mine), &theirs, ME, NOW), answer);
        }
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
}
