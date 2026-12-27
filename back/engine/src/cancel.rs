//! Cancelling a blocking call. Java cancels by interrupting the calling thread; here the caller hands a `Cancel` to
//! every call that runs a tool and calls `cancel()` on a clone of it from anywhere. The waiting side wakes at once
//! (no polling).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

#[derive(Clone, Default, Debug)]
pub struct Cancel(Arc<State>);

#[derive(Default, Debug)]
struct State {
    cancelled: Mutex<bool>,
    changed: Condvar,
}

/// What a call that was cancelled returns where Java throws `InterruptedException`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// Why a watched wait ended early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Cancelled,
    TimedOut,
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// Asks the call holding this token (or a clone) to stop.
    pub fn cancel(&self) {
        *self.lock() = true;
        self.0.changed.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        *self.lock()
    }

    /// Clears the request (`fetch::run` does it when it returns CANCELLED: the request has been carried out, as Java
    /// clears the thread's interrupt status).
    pub fn reset(&self) {
        *self.lock() = false;
    }

    fn lock(&self) -> MutexGuard<'_, bool> {
        lock(&self.0.cancelled)
    }

    /// Wakes the waiters so they look at their `done` condition again (it is no cancel request).
    pub(crate) fn wake(&self) {
        let _guard = self.lock();
        self.0.changed.notify_all();
    }

    /// Waits until cancelled (Some(Cancelled)), past the deadline (Some(TimedOut)) or `done()` (None). Whoever makes
    /// `done()` true calls `wake()` afterwards.
    pub(crate) fn wait_until(&self, deadline: Option<Instant>, done: impl Fn() -> bool) -> Option<Stop> {
        let mut g = self.lock();
        loop {
            if *g {
                return Some(Stop::Cancelled);
            }
            if done() {
                return None;
            }
            match deadline {
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        return Some(Stop::TimedOut);
                    }
                    g = self.0.changed.wait_timeout(g, d - now).unwrap_or_else(PoisonError::into_inner).0;
                }
                None => g = self.0.changed.wait(g).unwrap_or_else(PoisonError::into_inner),
            }
        }
    }
}

/// The mutex's value, also when a thread panicked holding it (the values guarded in this crate stay usable).
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
