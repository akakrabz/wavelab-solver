//! Animation time that can pause.

use std::ops::RangeInclusive;

use crate::settings::{Fields, Flag, Num};

/// Time that goes on from frame to frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub playing: bool,
    /// Units of `t` per real second.
    pub speed: f64,
    pub t: f64,
}

impl Clock {
    /// What the speed slider allows.
    pub const SPEED: RangeInclusive<f64> = 0.02..=3.0;

    pub fn new(speed: f64) -> Self {
        Self {
            playing: true,
            speed,
            t: 0.0,
        }
    }

    /// Advance and ask for another frame.
    pub fn tick(&mut self, ui: &egui::Ui) {
        if self.playing {
            let dt = ui.input(|i| i.stable_dt).min(0.1) as f64;
            self.t += self.speed * dt;
            ui.ctx().request_repaint();
        }
    }

    /// Wrap `t` into `[0, period)` as it runs; a time on hold stays as set.
    pub fn wrap(&mut self, period: f64) {
        if !self.playing && self.t.is_finite() {
            return;
        }
        if period > 0.0 && self.t.is_finite() {
            self.t = self.t.rem_euclid(period);
        } else {
            self.t = 0.0;
        }
    }

    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        Self {
            playing: s.get("playing", self.playing, Flag),
            speed: s.get("speed", self.speed, Num(Self::SPEED, "")),
            // ten years at full speed
            t: s.get("t", self.t, Num(0.0..=1e9, "")),
        }
    }
}
