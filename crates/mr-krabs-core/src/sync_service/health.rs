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
        self.set(what, Some(problem));
        // It ended a connection before this one.
        self.whole = None;
    }

    pub fn failed_whole(&mut self, problem: SyncProblem) {
        self.whole = Some(problem);
    }

    pub fn went_well(&mut self, what: Stop) {
        self.set(what, None);
    }

    /// Something got through. Less isn't enough: the hellos alone always do, and the problem would
    /// come and go with each connection.
    pub fn got_through(&mut self) {
        self.whole = None;
    }

    fn set(&mut self, what: Stop, problem: Option<SyncProblem>) {
        match what {
            Stop::Taking => self.taking = problem,
            Stop::Sending => (self.sending, self.too_large) = (problem, None),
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

    /// Or the person would go on solving what is solved, and never learn what is not.
    #[test]
    fn what_fails_now_takes_the_place_of_what_ended_an_earlier_connection() {
        let mut health = Health::default();
        health.failed_whole(SyncProblem::UpdateOtherMac);
        health.failed(Stop::Sending, SyncProblem::TooLarge);
        assert_eq!(health.problem(), Some(SyncProblem::TooLarge));
    }

    #[test]
    fn what_was_too_large_goes_with_the_failure_it_was_named_for() {
        let named = Some(TooLargeDto {
            description: "Inventada".to_owned(),
            date: "2026-12-01".to_owned(),
        });
        let mut health = Health::default();
        health.failed(Stop::Sending, SyncProblem::TooLarge);
        health.too_large = named.clone();
        health.failed(Stop::Taking, SyncProblem::ThisMacsData);
        assert!(health.too_large == named);
        health.failed(Stop::Sending, SyncProblem::ThisMacsData);
        assert!(health.too_large.is_none());
    }
}
