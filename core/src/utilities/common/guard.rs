//! A programming mistake in one job must not end CopyHare, and with it every other copy.

use crate::errors::{AppError, AppResult};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Runs `work`; a panic in it becomes `INTERNAL_ERROR`. What it was is in the log (`logging::init`).
/// Every lock of the core takes over data another thread left behind, so nothing stays blocked.
pub fn no_panic<T>(what: &str, work: impl FnOnce() -> T) -> AppResult<T> {
    catch_unwind(AssertUnwindSafe(work))
        .map_err(|_| AppError::internal(format!("{what} stopped by a mistake in CopyHare")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::codes;

    #[test]
    fn a_panic_becomes_an_error() {
        assert_eq!(no_panic("the test", || 7).unwrap(), 7);
        let error = no_panic("the test", || -> () { panic!("on purpose") }).unwrap_err();
        assert_eq!(error.code, codes::INTERNAL_ERROR);
    }
}
