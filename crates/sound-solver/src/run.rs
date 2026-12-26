//! Watching and stopping a long run.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Mesh,
    Matrix,
    Factor,
    Solve,
    Refine,
}

/// How far one step is, 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub step: Step,
    pub done: f32,
}
