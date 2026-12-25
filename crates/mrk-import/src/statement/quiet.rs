//! The spreadsheet libraries say what they read in logs and in panic messages. Here neither gets
//! out, and a panic is a damaged file.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

use tracing::subscriber::{NoSubscriber, with_default};

use super::Refusal;

thread_local! {
    static IS_READING: Cell<bool> = const { Cell::new(false) };
}
static HOOK: Once = Once::new();

/// Only this thread is silent, and only until `read` ends: any other panic goes to the hook that
/// was there before (N-533, condition 2).
pub(super) fn while_reading<T>(read: impl FnOnce() -> Result<T, Refusal>) -> Result<T, Refusal> {
    HOOK.call_once(|| {
        let usual = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            // Not set either while the thread ends.
            if !IS_READING.try_with(Cell::get).unwrap_or(false) {
                usual(info);
            }
        }));
    });
    IS_READING.set(true);
    let read = || with_default(NoSubscriber::default(), read);
    let result = panic::catch_unwind(AssertUnwindSafe(read));
    IS_READING.set(false);
    result.unwrap_or(Err(Refusal::Damaged))
}
