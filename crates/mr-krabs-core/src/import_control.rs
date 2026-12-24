//! Progress and cancel of the running import (N-502). A long import holds the app, so the shells
//! keep this handle beside their `Mutex<App>` and answer `import_progress` and `import_cancel`
//! from it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::api::{ImportProgressDto, ImportStep};
use crate::{ApiError, ErrorCode};

type Listener = Box<dyn Fn(Option<ImportProgressDto>) + Send + Sync>;

#[derive(Default)]
struct Shared {
    running: Mutex<Option<Running>>,
    listener: Mutex<Option<Listener>>,
}

struct Running {
    progress: ImportProgressDto,
    cancelled: bool,
}

/// Cheap to clone; every clone sees the same import.
#[derive(Clone, Default)]
pub struct ImportControl(Arc<Shared>);

impl ImportControl {
    /// Where the running import is; `None` when nothing runs.
    pub fn progress(&self) -> Option<ImportProgressDto> {
        lock(&self.0.running).as_ref().map(|r| r.progress)
    }

    /// Asks the running import to stop. `false` when nothing runs or it can't be stopped any
    /// more; after `true`, the import ends with `IMPORT_CANCELLED` and has written nothing.
    pub fn cancel(&self) -> bool {
        match lock(&self.0.running).as_mut() {
            Some(r) if r.progress.cancellable => {
                r.cancelled = true;
                true
            }
            _ => false,
        }
    }

    /// Calls `f` on each step, about every hundredth of one, and with `None` at the end.
    /// Replaces the previous listener. `f` runs on the import's thread, so it must be quick.
    pub fn on_progress(&self, f: impl Fn(Option<ImportProgressDto>) + Send + Sync + 'static) {
        *lock(&self.0.listener) = Some(Box::new(f));
    }

    /// Starts reporting an import, until the returned run is dropped. A cancel asked of an
    /// earlier one does not reach it.
    pub fn begin(&self, step: ImportStep, total: Option<u32>) -> ImportRun {
        let progress = at(step, total);
        *lock(&self.0.running) = Some(Running {
            progress,
            cancelled: false,
        });
        self.tell(Some(progress));
        ImportRun(self.clone())
    }

    fn tell(&self, progress: Option<ImportProgressDto>) {
        if let Some(f) = lock(&self.0.listener).as_ref() {
            f(progress);
        }
    }
}

/// The running import's side of [`ImportControl`].
pub struct ImportRun(ImportControl);

impl ImportRun {
    /// Moves to `step`, or fails with `IMPORT_CANCELLED` if it was asked to stop. Once this
    /// answers `Ok` for `Saving`, a cancel is refused: the two never both succeed.
    pub fn step(&self, step: ImportStep, total: Option<u32>) -> Result<(), ApiError> {
        self.update(|p| *p = at(step, total)).map(|_| ())
    }

    /// Reports `done` of the step's total, or fails with `IMPORT_CANCELLED`.
    pub fn advance(&self, done: u32) -> Result<(), ApiError> {
        self.update(|p| p.done = done).map(|_| ())
    }

    fn update(&self, change: impl FnOnce(&mut ImportProgressDto)) -> Result<(), ApiError> {
        let (before, now) = {
            let mut guard = lock(&self.0.0.running);
            let running = guard
                .as_mut()
                .ok_or_else(|| ApiError::internal("no import is running"))?;
            if running.cancelled {
                return Err(ApiError::new(
                    ErrorCode::ImportCancelled,
                    "the import was cancelled",
                ));
            }
            let before = running.progress;
            change(&mut running.progress);
            (before, running.progress)
        };
        if before.step != now.step || hundredth(before) != hundredth(now) {
            self.0.tell(Some(now));
        }
        Ok(())
    }
}

impl Drop for ImportRun {
    fn drop(&mut self) {
        *lock(&self.0.0.running) = None;
        self.0.tell(None);
    }
}

fn at(step: ImportStep, total: Option<u32>) -> ImportProgressDto {
    ImportProgressDto {
        step,
        done: 0,
        total,
        cancellable: !matches!(step, ImportStep::Saving | ImportStep::Undoing),
    }
}

/// How many hundredths of the step are done (of its rows' hundreds when the total is unknown).
fn hundredth(p: ImportProgressDto) -> u32 {
    p.done / p.total.map_or(100, |t| t.div_ceil(100).max(1))
}

/// Nothing here can be left half-written, so a panic elsewhere does not matter.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_is_refused_when_nothing_runs() {
        let control = ImportControl::default();
        assert!(!control.cancel());
        assert_eq!(control.progress(), None);
    }

    #[test]
    fn a_cancelled_import_stops_at_its_next_step_or_row() {
        let control = ImportControl::default();
        let run = control.begin(ImportStep::Reading, Some(10));
        run.advance(4).unwrap();
        assert_eq!(
            control.progress(),
            Some(ImportProgressDto {
                step: ImportStep::Reading,
                done: 4,
                total: Some(10),
                cancellable: true
            })
        );
        assert!(control.cancel());
        for r in [run.advance(5), run.step(ImportStep::Saving, None)] {
            assert_eq!(r.unwrap_err().code, ErrorCode::ImportCancelled);
        }
    }

    #[test]
    fn cancel_is_refused_once_saving_or_undoing_starts() {
        let control = ImportControl::default();
        let run = control.begin(ImportStep::Preparing, None);
        run.step(ImportStep::Saving, Some(3)).unwrap();
        assert!(!control.cancel());
        run.advance(3).unwrap();
        drop(run);
        let undo = control.begin(ImportStep::Undoing, None);
        assert!(!control.cancel());
        undo.advance(1).unwrap();
    }

    #[test]
    fn a_cancel_does_not_stop_the_next_import() {
        let control = ImportControl::default();
        let first = control.begin(ImportStep::Reading, None);
        assert!(control.cancel());
        drop(first);
        assert_eq!(control.progress(), None);
        assert!(!control.cancel());
        let next = control.begin(ImportStep::Reading, None);
        next.advance(1).unwrap();
    }

    #[test]
    fn the_listener_hears_steps_hundredths_and_the_end() {
        let control = ImportControl::default();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = heard.clone();
        control.on_progress(move |p| sink.lock().unwrap().push(p.map(|p| (p.step, p.done))));
        let run = control.begin(ImportStep::Matching, Some(20_000));
        for row in 1..=20_000 {
            run.advance(row).unwrap();
        }
        run.step(ImportStep::Preparing, None).unwrap();
        drop(run);
        let heard = heard.lock().unwrap();
        assert_eq!(heard[0], Some((ImportStep::Matching, 0)));
        assert_eq!(heard[1], Some((ImportStep::Matching, 200)));
        assert_eq!(heard.len(), 1 + 100 + 1 + 1);
        assert_eq!(heard[101], Some((ImportStep::Preparing, 0)));
        assert_eq!(heard[102], None);
    }
}
