//! The spreadsheet libraries say what they read in logs and in panic messages. Here neither gets
//! out, and a panic is a damaged file. One of this crate is a mistake of ours: where it is being
//! developed it still ends the test.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

use tracing::subscriber::{NoSubscriber, with_default};

use super::Refusal;

thread_local! {
    static IS_READING: Cell<bool> = const { Cell::new(false) };
    /// Whether the last silenced panic was in this crate's code.
    static IS_OURS: Cell<bool> = const { Cell::new(false) };
}
static HOOK: Once = Once::new();

/// Only this thread is silent, and only until `read` ends: any other panic goes to the hook that
/// was there before (N-533, condition 2).
pub(super) fn while_reading<T, E: From<Refusal>>(
    read: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    HOOK.call_once(|| {
        let usual = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            // Not set either while the thread ends.
            if !IS_READING.try_with(Cell::get).unwrap_or(false) {
                usual(info);
                return;
            }
            let ours = file!().trim_end_matches("statement/quiet.rs");
            let is_ours = info.location().is_some_and(|l| l.file().starts_with(ours));
            let _ = IS_OURS.try_with(|cell| cell.set(is_ours));
        }));
    });
    // One inside another leaves it silent.
    let was_reading = IS_READING.replace(true);
    let read = || with_default(NoSubscriber::default(), read);
    let result = panic::catch_unwind(AssertUnwindSafe(read));
    IS_READING.set(was_reading);
    match result {
        Ok(result) => result,
        Err(panic) if cfg!(debug_assertions) && IS_OURS.get() => panic::resume_unwind(panic),
        Err(_) => Err(Refusal::Damaged.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_of_this_crate_is_not_taken_for_a_damaged_file() {
        let ours = || while_reading(|| -> Result<(), Refusal> { panic!("a mistake") });
        assert_eq!(panic::catch_unwind(ours).is_err(), cfg!(debug_assertions));
        // The library's own is proved with a file, by criterion 23.
        assert_eq!(while_reading(|| Ok::<_, Refusal>(7)), Ok(7));
        let is_silent = while_reading(|| {
            while_reading(|| Ok::<_, Refusal>(()))?;
            Ok::<_, Refusal>(IS_READING.get())
        });
        assert_eq!((is_silent, IS_READING.get()), (Ok(true), false));
    }
}
