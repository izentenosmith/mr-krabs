//! The typed code: its form, its drawing, and the rule that says when it is valid.

use std::fmt;
use std::time::{Duration, Instant, SystemTime};

use zeroize::Zeroizing;

use crate::{Gone, NetError, PairingError};

const DIGITS: usize = 6;
/// The largest multiple of 1,000,000 in a `u32`. From here up, some codes would come out more often.
const FAIR: u32 = 4_294_000_000;
/// Started attempts that a code allows at the host, and proofs of it that a joiner gives.
pub(crate) const TRIES: u8 = 3;

/// The six digits one Mac shows and a person types on the other. Wiped when dropped, but not the
/// copies that `spake2` makes. In a `Vec`, so that moving the code leaves no copy behind.
#[derive(Clone)]
pub struct Code(Zeroizing<Vec<u8>>);

impl Code {
    /// Exactly six ASCII digits, with spaces anywhere; otherwise [`PairingError::NotACode`].
    pub fn parse(text: &str) -> Result<Self, PairingError> {
        let mut digits = Zeroizing::new(vec![0; DIGITS]);
        let mut typed = text.bytes().filter(|byte| *byte != b' ');
        for digit in digits.iter_mut() {
            let next = typed.next().filter(u8::is_ascii_digit);
            *digit = next.ok_or(PairingError::NotACode)?;
        }
        match typed.next() {
            None => Ok(Self(digits)),
            Some(_) => Err(PairingError::NotACode),
        }
    }

    pub(crate) fn random() -> Result<Self, NetError> {
        Self::draw(|| getrandom::u32().map_err(|_| NetError::Io(std::io::ErrorKind::Other)))
    }

    fn draw(mut random: impl FnMut() -> Result<u32, NetError>) -> Result<Self, NetError> {
        let mut left = loop {
            let drawn = Zeroizing::new(random()?);
            if *drawn < FAIR {
                break drawn;
            }
        };
        let mut digits = Zeroizing::new(vec![0; DIGITS]);
        for digit in digits.iter_mut().rev() {
            *digit = b'0' + (*left % 10) as u8;
            *left /= 10;
        }
        Ok(Self(digits))
    }

    /// For the screen only.
    pub fn digits(&self) -> &str {
        std::str::from_utf8(self.as_bytes()).unwrap_or_default()
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.0[..]
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Code { .. }")
    }
}

/// The present, by two clocks. On macOS `Instant` stops while the Mac sleeps, and the wall clock
/// can be set back.
#[derive(Clone, Copy)]
pub(crate) struct Moment {
    steady: Instant,
    wall: SystemTime,
}

impl Moment {
    pub(crate) fn now() -> Self {
        Self {
            steady: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// The longer of what the two clocks say.
    pub(crate) fn since(self, earlier: Self) -> Duration {
        let steady = self.steady.saturating_duration_since(earlier.steady);
        let wall = self.wall.duration_since(earlier.wall).unwrap_or_default();
        steady.max(wall)
    }

    /// The clock on the wall alone goes on, as while the Mac sleeps, or is set back.
    #[cfg(test)]
    pub(crate) fn wall_moved(self, seconds: i64) -> Self {
        let by = Duration::from_secs(seconds.unsigned_abs());
        let wall = if seconds < 0 {
            self.wall - by
        } else {
            self.wall + by
        };
        Self { wall, ..self }
    }

    #[cfg(test)]
    pub(crate) fn later(self, seconds: u64) -> Self {
        let by = Duration::from_secs(seconds);
        Self {
            steady: self.steady + by,
            wall: self.wall + by,
        }
    }
}

/// Whether a code can start an attempt. It never can again once it couldn't.
pub(crate) struct Validity {
    made: Moment,
    life: Duration,
    tries_left: u8,
    /// Proved or closed, or its end already told.
    is_over: bool,
}

impl Validity {
    pub(crate) fn new(made: Moment, life: Duration) -> Self {
        Self {
            made,
            life,
            tries_left: TRIES,
            is_over: false,
        }
    }

    pub(crate) fn made(&self) -> Moment {
        self.made
    }

    /// Counts an attempt, if the code still allows one.
    pub(crate) fn start(&mut self, now: Moment) -> bool {
        let is_valid = !self.time_left(now).is_zero();
        if is_valid {
            self.tries_left -= 1;
        } else {
            self.life = Duration::ZERO;
        }
        is_valid
    }

    /// The code was proved, or its host closed.
    pub(crate) fn spend(&mut self) {
        self.is_over = true;
    }

    /// Why the code is no longer valid, the first time that is so. Not to be asked during an
    /// attempt, which may still prove it.
    pub(crate) fn gone(&mut self, now: Moment) -> Option<Gone> {
        if self.is_over {
            return None;
        }
        let gone = if self.tries_left == 0 {
            Gone::UsedUp
        } else if self.time_left(now).is_zero() {
            Gone::Expired
        } else {
            return None;
        };
        self.is_over = true;
        Some(gone)
    }

    pub(crate) fn time_left(&self, now: Moment) -> Duration {
        if self.is_over || self.tries_left == 0 {
            return Duration::ZERO;
        }
        self.life.saturating_sub(now.since(self.made))
    }

    pub(crate) fn tries_left(&self) -> u8 {
        if self.is_over { 0 } else { self.tries_left }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn drawn(values: &[u32]) -> String {
        let mut values = values.iter();
        let code = Code::draw(|| Ok(*values.next().unwrap())).unwrap();
        assert!(values.next().is_none(), "one was left undrawn");
        code.digits().to_owned()
    }

    #[test]
    fn every_code_comes_out_as_often_and_keeps_its_zeros() {
        for n in 0..1_000_000 {
            assert_eq!(drawn(&[n]), format!("{n:06}"));
        }
        assert_eq!(drawn(&[4_293_999_999]), "999999");
        assert_eq!(drawn(&[4_294_000_000, u32::MAX, 7]), "000007");
    }

    #[test]
    fn a_new_code_is_drawn_each_time() {
        let codes = [(); 4].map(|()| Code::random().unwrap().digits().to_owned());
        assert!(codes.iter().any(|code| *code != codes[0]), "{codes:?}");
    }

    #[test]
    fn no_random_source_gives_no_code() {
        let none = NetError::Io(std::io::ErrorKind::Other);
        assert_eq!(Code::draw(|| Err(none)).err(), Some(none));
    }

    const LIFE: Duration = Duration::from_secs(120);

    /// So long after `made` by each clock; the wall clock's may be negative.
    fn later(made: Moment, steady: u64, wall: i64) -> Moment {
        let by = Duration::from_millis(wall.unsigned_abs());
        Moment {
            steady: made.steady + Duration::from_millis(steady),
            wall: if wall < 0 {
                made.wall - by
            } else {
                made.wall + by
            },
        }
    }

    #[test]
    fn a_code_lasts_two_minutes_by_whichever_clock_ran_more() {
        for (steady, wall, is_valid) in [
            (119_999, 119_999, true),
            (120_000, 120_000, false),
            // Asleep: only the wall clock ran.
            (1_000, 120_000, false),
            // The wall clock was set back.
            (120_000, -3_600_000, false),
            (119_999, -3_600_000, true),
        ] {
            let made = Moment::now();
            let now = later(made, steady, wall);
            let case = format!("{steady} {wall}");
            let mut validity = Validity::new(made, LIFE);
            assert_eq!(validity.gone(now).is_none(), is_valid, "{case}");
            assert_eq!(validity.time_left(now).is_zero(), !is_valid, "{case}");
            assert_eq!(Validity::new(made, LIFE).start(now), is_valid, "{case}");
        }
    }

    #[test]
    fn a_code_that_was_seen_expired_stays_so() {
        let made = Moment::now();
        let mut validity = Validity::new(made, LIFE);
        assert_eq!(validity.gone(later(made, 0, 500_000)), Some(Gone::Expired));
        assert_eq!(validity.gone(later(made, 1, 1)), None, "told once");
        assert!(!validity.start(later(made, 1, 1)));
        assert_eq!(validity.tries_left(), 0);

        // Seen by whoever tried it, and the clock put right before anyone else looked.
        let mut validity = Validity::new(made, LIFE);
        assert!(!validity.start(later(made, 0, 500_000)));
        assert!(!validity.start(later(made, 1, 1)));
        assert_eq!(validity.gone(later(made, 1, 1)), Some(Gone::Expired));
    }

    #[test]
    fn three_attempts_use_it_up_and_a_proof_spends_it() {
        let now = Moment::now();
        let mut validity = Validity::new(now, LIFE);
        for left in [2, 1, 0] {
            assert_eq!(validity.gone(now), None);
            assert!(validity.start(now));
            assert_eq!(validity.tries_left(), left);
        }
        assert!(validity.time_left(now).is_zero(), "it can start no other");
        assert!(!validity.start(now));
        assert_eq!(validity.gone(now), Some(Gone::UsedUp));

        let mut validity = Validity::new(now, LIFE);
        assert!(validity.start(now));
        validity.spend();
        assert!(!validity.start(now));
        assert_eq!(validity.gone(now), None);
        assert!(validity.time_left(now).is_zero());
    }
}
