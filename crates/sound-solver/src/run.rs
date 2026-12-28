//! Watching and stopping a long run.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

/// Ask a run to end early; it then returns the error [`Stop::WORDS`].
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub const WORDS: &'static str = "stopped";

    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<(), String> {
        if self.stopped() {
            Err(Self::WORDS.into())
        } else {
            Ok(())
        }
    }

    /// Waits until nobody else holds `one`.
    pub(crate) fn turn<'a>(&self, one: &'a Mutex<()>) -> Result<MutexGuard<'a, ()>, String> {
        loop {
            self.check()?;
            match one.try_lock() {
                Ok(mine) => return Ok(mine),
                Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Mesh,
    Matrix,
    Factor,
    Solve,
}

/// How far one step is, 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub step: Step,
    pub done: f32,
}
