//! Small helpers the modules share that belong to none of them.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// The mutex's value, also when a thread panicked holding it (the values guarded in this crate stay usable).
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
