//! What the line tab saves, and what the console can set.

use lab_ui::settings::{Fields, Flag, Num, OneOf};

use crate::panels::{
    DELAYS, FREQUENCY, LENGTH, LENGTH_WL, LOSS_DB, OHM, REACTANCE, VELOCITY, VOLT, WIDTH, Z0,
};
use crate::state::{LineState, LoadKind, Mode, Show};

impl LineState {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let modes = [(Mode::Steady, "sinusoidal"), (Mode::Transient, "transient")];
        let loads = [
            (LoadKind::Matched, "matched"),
            (LoadKind::Short, "short"),
            (LoadKind::Open, "open"),
            (LoadKind::Custom, "custom"),
        ];
        let ohm = || Num(OHM, "ohm");
        let reactance = || Num(REACTANCE, "ohm");
        // the buttons set these to Z₀, beyond their sliders
        let resistance = || Num(0.0..=*Z0.end(), "ohm");
        let mode = s.get("mode", self.mode, OneOf(&modes));
        let sine = (mode == Mode::Steady, "mode = sinusoidal");
        let step = (mode == Mode::Transient, "mode = transient");
        let mut out = Self {
            mode,
            z0: s.get("z0", self.z0, Num(Z0, "ohm")),
            vg: s.get("generator_voltage", self.vg, Num(VOLT, "V peak")),
            vf: s.get("velocity_factor", self.vf, Num(VELOCITY, "")),
            show: s.group("show", |s| show(&self.show, sine, s)),
            probe: s.get("probe", self.probe, Num(0.0..=1.0, "(1 is the load)")),
            ..*self
        };
        s.counts(sine, |s| {
            out.freq_hz = s.get("frequency", self.freq_hz, Num(FREQUENCY, "Hz"));
            out.len_wl = s.get("length_wl", self.len_wl, Num(LENGTH_WL, "wavelengths"));
            out.loss_db = s.get("loss_db", self.loss_db, Num(LOSS_DB, "dB"));
            out.rg = s.get("generator_r", self.rg, ohm());
            out.xg = s.get("generator_x", self.xg, reactance());
            out.load_kind = s.get("load", self.load_kind, OneOf(&loads));
            s.counts((out.load_kind == LoadKind::Custom, "load = custom"), |s| {
                out.rl = s.get("load_r", self.rl, ohm());
                out.xl = s.get("load_x", self.xl, reactance());
            });
            out.clock = s.group("clock", |s| self.clock.settings(s));
        });
        s.counts(step, |s| {
            out.t_rg = s.get("transient_generator_r", self.t_rg, resistance());
            out.t_open = s.get("transient_load_open", self.t_open, Flag);
            s.counts((!out.t_open, "transient_load_open = false"), |s| {
                out.t_rl = s.get("transient_load_r", self.t_rl, resistance());
            });
            out.pulse = s.get("pulse", self.pulse, Flag);
            s.counts((out.pulse, "pulse = true"), |s| {
                out.width = s.get("pulse_width_delays", self.width, Num(WIDTH, "delays"));
            });
            out.t_max = s.get("shown_delays", self.t_max, Num(DELAYS, "delays"));
            out.len_m = s.get("transient_length", self.len_m, Num(LENGTH, "m"));
            out.tclock = s.group("transient_clock", |s| self.tclock.settings(s));
        });
        out
    }
}

fn show(o: &Show, sine: (bool, &str), s: &mut Fields) -> Show {
    Show {
        parts: s.get("parts", o.parts, Flag),
        current: s.get("current", o.current, Flag),
        envelope: s.counts(sine, |s| s.get("envelope", o.envelope, Flag)),
        impedance: s.counts(sine, |s| s.get("impedance", o.impedance, Flag)),
    }
}
