//! What the wave simulator saves, and what the console can set.

use lab_ui::settings::{Fields, Flag, Num, Off, OneOf};
use rf_core::Material;

use crate::panels::{CYCLES, EPS_R, FREQUENCY, MU_R, SIGMA, WINDOW_WL};
use crate::state::{MediaState, Scene, Show, Signal, View};

impl MediaState {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let scenes = [
            (Scene::Single, "one-medium"),
            (Scene::Boundary, "two-media"),
        ];
        let signals = [(Signal::Sine, "sine"), (Signal::Pulse, "pulse")];
        let views = [(View::Graph, "graph"), (View::Oblique, "3-d")];
        let scene = s.get("scene", self.scene, OneOf(&scenes));
        let one = (scene == Scene::Single, "scene = one-medium");
        let two = (scene == Scene::Boundary, "scene = two-media");
        let (medium, sigma_memory) =
            s.group("medium", |s| material(&self.medium, self.sigma_memory, s));
        let (medium1, sigma_memory1) = s.counts(two, |s| {
            s.group("medium_1", |s| {
                material(&self.medium1, self.sigma_memory1, s)
            })
        });
        let signal = s.counts(one, |s| s.get("signal", self.signal, OneOf(&signals)));
        let cycles = s.counts(one, |s| {
            s.counts((signal == Signal::Pulse, "signal = pulse"), |s| {
                s.get("pulse_cycles", self.cycles, Num(CYCLES, "periods"))
            })
        });
        let auto_span = s.get("fit_window", self.auto_span, Flag);
        Self {
            scene,
            signal,
            view: s.counts(one, |s| s.get("view", self.view, OneOf(&views))),
            medium,
            medium1,
            sigma_memory,
            sigma_memory1,
            freq_hz: s.get("frequency", self.freq_hz, Num(FREQUENCY, "Hz")),
            cycles,
            auto_span,
            span_wl: s.counts((!auto_span, "fit_window = false"), |s| {
                s.get("window_wl", self.span_wl, Num(WINDOW_WL, "wavelengths"))
            }),
            clock: s.group("clock", |s| self.clock.settings(s)),
            show: s.group("show", |s| show(&self.show, one, two, s)),
            pulse: None,
        }
    }
}

/// A medium, and the σ that comes back when it is lossy again.
fn material(m: &Material, memory: f64, s: &mut Fields) -> (Material, f64) {
    let m = Material {
        eps_r: s.get("eps_r", m.eps_r, Num(EPS_R, "")),
        mu_r: s.get("mu_r", m.mu_r, Num(MU_R, "")),
        sigma: s.get("conductivity", m.sigma, Off(Num(SIGMA, "S/m"))),
    };
    let last = Off(Num(SIGMA, "S/m"));
    (m, s.get("last_conductivity", memory, last))
}

fn show(o: &Show, one: (bool, &str), two: (bool, &str), s: &mut Fields) -> Show {
    Show {
        e: s.get("e", o.e, Flag),
        h: s.get("h", o.h, Flag),
        envelope: s.get("envelope", o.envelope, Flag),
        reference: s.counts(one, |s| s.get("reference", o.reference, Flag)),
        markers: s.get("markers", o.markers, Flag),
        parts: s.counts(two, |s| s.get("parts", o.parts, Flag)),
        power: s.get("power", o.power, Flag),
    }
}
