//! How syncing goes with the paired Mac: what the screens show of it (MASTER §5.6).

use mrk_net::Stop;

use crate::api::{SyncProblem, TooLargeDto};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Apart,
    Busy,
    UpToDate,
}

/// A problem holds until what failed works, also while the two are apart.
#[derive(Default)]
pub(super) struct Health {
    pub phase: Phase,
    /// Of what this Mac takes, wherever it failed.
    taking: Option<SyncProblem>,
    /// Of what it sends.
    sending: Option<SyncProblem>,
    /// Of the connection as a whole.
    whole: Option<SyncProblem>,
    pub too_large: Option<TooLargeDto>,
}

impl Health {
    /// The one to show.
    pub fn problem(&self) -> Option<SyncProblem> {
        let all = [self.taking, self.sending, self.whole];
        all.into_iter().flatten().min()
    }

    pub fn failed(&mut self, what: Stop, problem: SyncProblem) {
        *self.of(what) = Some(problem);
    }

    pub fn failed_whole(&mut self, problem: SyncProblem) {
        self.whole = Some(problem);
    }

    pub fn went_well(&mut self, what: Stop) {
        *self.of(what) = None;
        if self.sending != Some(SyncProblem::TooLarge) {
            self.too_large = None;
        }
    }

    /// Something got through. Less isn't enough: the hellos alone always do, and the problem would
    /// come and go with each connection.
    pub fn got_through(&mut self) {
        self.whole = None;
    }

    fn of(&mut self, what: Stop) -> &mut Option<SyncProblem> {
        match what {
            Stop::Taking => &mut self.taking,
            Stop::Sending => &mut self.sending,
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_first_problem_shows_and_each_goes_with_what_failed() {
        let mut health = Health::default();
        health.failed(Stop::Taking, SyncProblem::ThisMacsData);
        health.failed(Stop::Sending, SyncProblem::ClocksApart);
        health.failed_whole(SyncProblem::UnpairedByOther);
        assert_eq!(health.problem(), Some(SyncProblem::UnpairedByOther));
        health.got_through();
        assert_eq!(health.problem(), Some(SyncProblem::ClocksApart));
        health.went_well(Stop::Taking);
        assert_eq!(health.problem(), Some(SyncProblem::ClocksApart));
        health.went_well(Stop::Sending);
        assert_eq!(health.problem(), None);
    }
}
