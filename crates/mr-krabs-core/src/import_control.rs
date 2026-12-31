//! Progress and cancel of the running import (N-502). A long import holds the app, so the shells
//! keep this handle beside their `Mutex<App>` and answer `import_progress` and `import_cancel`
//! from it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::api::{ImportProgressDto, ImportStep};
use crate::{ApiError, ErrorCode};

type Listener = Arc<dyn Fn(Option<ImportProgressDto>) + Send + Sync>;

#[derive(Default)]
struct Shared {
    runs: AtomicU64,
    running: Mutex<Option<Running>>,
    listener: Mutex<Option<Listener>>,
}

struct Running {
    id: u64,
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
    /// more; after `true`, the import writes nothing and ends with `IMPORT_CANCELLED`: its next
    /// step says so, [`ImportRun::finish`] included. Only a refusal already under way, such as a
    /// file that can't be read, is answered instead.
    pub fn cancel(&self) -> bool {
        match lock(&self.0.running).as_mut() {
            Some(r) if r.progress.cancellable => {
                r.cancelled = true;
                true
            }
            _ => false,
        }
    }

    /// Calls `f` on each step, about every hundredth of one (every 100 rows when the total is not
    /// known), when it can no longer be cancelled, and with `None` at the end.
    /// Replaces the previous listener. `f` runs on the import's thread, so it must be quick.
    pub fn on_progress(&self, f: impl Fn(Option<ImportProgressDto>) + Send + Sync + 'static) {
        *lock(&self.0.listener) = Some(Arc::new(f));
    }

    /// Starts reporting an import, until the returned run is dropped. It takes the place of an
    /// earlier one, whose cancel does not reach it.
    pub fn begin(&self, step: ImportStep, total: Option<u32>) -> ImportRun {
        let progress = at(step, total);
        let id = self.0.runs.fetch_add(1, Ordering::Relaxed);
        *lock(&self.0.running) = Some(Running {
            id,
            progress,
            cancelled: false,
        });
        self.tell(Some(progress));
        ImportRun {
            control: self.clone(),
            id,
        }
    }

    fn tell(&self, progress: Option<ImportProgressDto>) {
        // Called without the lock, so a listener may replace itself.
        let listener = lock(&self.0.listener).clone();
        if let Some(f) = listener {
            f(progress);
        }
    }
}

/// The running import's side of [`ImportControl`].
pub struct ImportRun {
    control: ImportControl,
    id: u64,
}

impl ImportRun {
    /// Moves to `step`, or fails with `IMPORT_CANCELLED` if it was asked to stop. Once this
    /// answers `Ok` for `Saving`, a cancel is refused from then on: the two never both succeed.
    pub fn step(&self, step: ImportStep, total: Option<u32>) -> Result<(), ApiError> {
        self.update(|p| *p = at(step, total))
    }

    /// Reports `done` of the step's total, or fails with `IMPORT_CANCELLED`.
    pub fn advance(&self, done: u32) -> Result<(), ApiError> {
        self.update(|p| p.done = done)
    }

    /// The last check of what never reaches `Saving`, right before it commits or answers: fails
    /// with `IMPORT_CANCELLED`, or a cancel is refused from here on. The import still shows as
    /// running until this is dropped, after the commit.
    pub fn finish(&self) -> Result<(), ApiError> {
        self.update(|p| p.cancellable = false)
    }

    fn update(&self, change: impl FnOnce(&mut ImportProgressDto)) -> Result<(), ApiError> {
        let (before, now) = {
            let mut guard = lock(&self.control.0.running);
            let running = guard
                .as_mut()
                // One that was replaced must stop as well.
                .filter(|r| r.id == self.id && !r.cancelled)
                .ok_or_else(|| {
                    ApiError::new(ErrorCode::ImportCancelled, "the import was cancelled")
                })?;
            let before = running.progress;
            change(&mut running.progress);
            // What began to be saved can't be cancelled at a later step.
            running.progress.cancellable &= before.cancellable;
            (before, running.progress)
        };
        if before.step != now.step
            || before.total != now.total
            || before.cancellable != now.cancellable
            || hundredth(before) != hundredth(now)
        {
            self.control.tell(Some(now));
        }
        Ok(())
    }
}

impl Drop for ImportRun {
    fn drop(&mut self) {
        {
            let mut running = lock(&self.control.0.running);
            if running.as_ref().is_none_or(|r| r.id != self.id) {
                return; // another one took its place
            }
            *running = None;
        }
        self.control.tell(None);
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
    fn a_cancel_after_the_last_row_still_ends_the_import_cancelled() {
        let control = ImportControl::default();
        let run = control.begin(ImportStep::Reading, Some(1));
        run.advance(1).unwrap();
        assert!(control.cancel());
        assert_eq!(run.finish().unwrap_err().code, ErrorCode::ImportCancelled);

        drop(run);

        let run = control.begin(ImportStep::Reading, None);
        run.finish().unwrap();
        assert!(!control.cancel());
        assert!(control.progress().is_some());
        drop(run);
        assert_eq!(control.progress(), None);
    }

    #[test]
    fn nothing_is_cancelled_at_a_step_after_saving() {
        let control = ImportControl::default();
        let run = control.begin(ImportStep::Saving, None);
        run.step(ImportStep::Preparing, None).unwrap();
        assert!(!control.cancel());
        run.finish().unwrap();
    }

    #[test]
    fn dropping_an_earlier_run_leaves_the_one_that_replaced_it() {
        let control = ImportControl::default();
        let mut run = control.begin(ImportStep::Reading, None);
        run.advance(1).unwrap();
        run = control.begin(ImportStep::Matching, None);
        run.advance(1).unwrap();
        assert_eq!(control.progress().unwrap().step, ImportStep::Matching);
    }

    #[test]
    fn a_replaced_run_ends_cancelled_and_changes_nothing() {
        let control = ImportControl::default();
        let old = control.begin(ImportStep::Reading, Some(2));
        assert!(control.cancel());
        let _new = control.begin(ImportStep::Matching, Some(9));
        let before = control.progress();
        for r in [
            old.advance(1),
            old.step(ImportStep::Saving, None),
            old.finish(),
        ] {
            assert_eq!(r.unwrap_err().code, ErrorCode::ImportCancelled);
        }
        assert_eq!(control.progress(), before);
        assert!(control.cancel());
    }

    #[test]
    fn the_listener_hears_that_cancel_is_over_and_no_end_of_a_replaced_run() {
        let (control, heard) = (ImportControl::default(), Arc::new(Mutex::new(Vec::new())));
        let sink = heard.clone();
        control.on_progress(move |p| sink.lock().unwrap().push(p.map(|p| p.cancellable)));
        let old = control.begin(ImportStep::Reading, None);
        let new = control.begin(ImportStep::Reading, None);
        drop(old);
        new.finish().unwrap();
        new.finish().unwrap();
        drop(new);
        assert_eq!(
            *heard.lock().unwrap(),
            [Some(true), Some(true), Some(false), None]
        );
    }

    #[test]
    fn a_cancel_and_the_last_check_never_both_succeed() {
        let control = ImportControl::default();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let canceller = s.spawn(|| {
                let round = |_| {
                    start.wait();
                    let cancelled = control.cancel();
                    start.wait();
                    cancelled
                };
                (0..20_000).map(round).collect::<Vec<_>>()
            });
            let round = |_| {
                let run = control.begin(ImportStep::Reading, None);
                start.wait();
                let finished = run.finish().is_ok();
                start.wait();
                finished
            };
            let finished: Vec<_> = (0..20_000).map(round).collect();
            let cancelled = canceller.join().unwrap();
            assert!(finished.iter().zip(&cancelled).all(|(f, c)| f != c));
        });
    }

    #[test]
    fn a_listener_can_ask_and_hears_at_most_a_hundred_advances() {
        let control = ImportControl::default();
        let (handle, heard) = (control.clone(), Arc::new(Mutex::new(Vec::new())));
        let sink = heard.clone();
        control.on_progress(move |p| {
            assert_eq!(handle.progress(), p);
            sink.lock().unwrap().push(p.map(|p| p.done));
        });
        let run = control.begin(ImportStep::Reading, Some(250));
        for row in 1..=250 {
            run.advance(row).unwrap();
        }
        let advances = heard.lock().unwrap().len() - 1;
        assert!((80..=100).contains(&advances), "{advances}");
        run.step(ImportStep::Reading, None).unwrap();
        let before = heard.lock().unwrap().len();
        for row in 1..=250 {
            run.advance(row).unwrap();
        }
        assert_eq!(heard.lock().unwrap().len() - before, 2);
    }

    #[test]
    fn the_listener_hears_a_step_at_the_same_hundredth_and_a_total_learned_late() {
        let control = ImportControl::default();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = heard.clone();
        control.on_progress(move |p| sink.lock().unwrap().push(p.map(|p| (p.step, p.total))));
        let run = control.begin(ImportStep::Reading, None);
        run.step(ImportStep::Reading, Some(0)).unwrap();
        run.step(ImportStep::Matching, Some(0)).unwrap();
        drop(run);
        assert_eq!(
            *heard.lock().unwrap(),
            [
                Some((ImportStep::Reading, None)),
                Some((ImportStep::Reading, Some(0))),
                Some((ImportStep::Matching, Some(0))),
                None,
            ]
        );
    }

    #[test]
    fn a_listener_can_replace_itself() {
        let control = ImportControl::default();
        let (handle, heard) = (control.clone(), Arc::new(Mutex::new(0)));
        let sink = heard.clone();
        control.on_progress(move |_| {
            let sink = sink.clone();
            handle.on_progress(move |_| *sink.lock().unwrap() += 1);
        });
        drop(control.begin(ImportStep::Reading, None));
        assert_eq!(*heard.lock().unwrap(), 1);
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
