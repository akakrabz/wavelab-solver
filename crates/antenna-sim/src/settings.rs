//! What the antenna lab saves, and what the console can set.

use lab_ui::settings::{Degrees, Fields, Flag, Num, OneOf};
use rf_core::{ArrayAxis, Taper};
use std::f32::consts::TAU;

use crate::panels::{
    CUT_DEG, ELEMENTS, FLOOR_DB, FREQUENCY, LENGTH_WL, PHASE_DEG, SHORT_WL, SPACING_WL, STEER_DEG,
};
use crate::solid::PITCH;
use crate::state::{AntennaState, ElementKind, Plane, Scale, Show, View, Which};

impl AntennaState {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let kinds = [
            (ElementKind::Isotropic, "isotropic"),
            (ElementKind::Hertzian, "hertzian"),
            (ElementKind::Dipole, "dipole"),
            (ElementKind::JPole, "j-pole"),
        ];
        let views = [
            (View::Cuts, "cuts"),
            (View::Solid, "3-d"),
            (View::Wave, "wave"),
            (View::Match, "match"),
        ];
        let scales = [
            (Scale::Field, "field"),
            (Scale::Power, "power"),
            (Scale::Db, "db"),
        ];
        let which = [(Which::Elevation, "elevation"), (Which::Azimuth, "azimuth")];
        let planes = [(Plane::Xy, "x-y"), (Plane::Xz, "x-z")];
        let round = || Num(0.0..=360.0, "degrees");
        let waves = "wavelengths";
        // turned many times over: same view
        let yaw = if self.yaw.abs() > TAU {
            self.yaw % TAU
        } else {
            self.yaw
        };
        let mut kind = s.get("element", self.kind, OneOf(&kinds));
        let n = s.get("elements", self.n, Num(ELEMENTS, ""));
        let array = (n > 1, "elements above 1");
        let axis = s.counts(array, |s| {
            s.get("axis", self.axis, OneOf(&ArrayAxis::WORDS))
        });
        let row = (axis == ArrayAxis::X, "axis = side-by-side");
        let mut view = s.get("view", self.view, OneOf(&views));
        if view == View::Match && kind != ElementKind::JPole {
            // the one that was set last stays
            if s.is_new("view") && !s.is_new("element") {
                kind = ElementKind::JPole;
            } else {
                view = View::Cuts;
            }
        }
        let solid = (view == View::Solid, "view = 3-d");
        let wave = (view == View::Wave, "view = wave");
        let scale = s.get("scale", self.scale, OneOf(&scales));
        let mut out = Self {
            kind,
            len_wl: s.counts((kind == ElementKind::Dipole, "element = dipole"), |s| {
                s.get("length_wl", self.len_wl, Num(LENGTH_WL, waves))
            }),
            short_wl: s.counts((kind == ElementKind::Hertzian, "element = hertzian"), |s| {
                s.get("hertzian_length_wl", self.short_wl, Num(SHORT_WL, waves))
            }),
            j: s.counts((kind == ElementKind::JPole, "element = j-pole"), |s| {
                s.group("j_pole", |s| self.j.settings(s))
            }),
            freq_hz: s.get("frequency", self.freq_hz, Num(FREQUENCY, "Hz")),
            n,
            spacing_wl: s.counts(array, |s| {
                s.get("spacing_wl", self.spacing_wl, Num(SPACING_WL, waves))
            }),
            phase_deg: s.counts(array, |s| {
                s.get("phase_deg", self.phase_deg, Num(PHASE_DEG, "degrees"))
            }),
            steer_deg: self.steer_deg,
            axis,
            taper: s.counts(array, |s| s.get("taper", self.taper, OneOf(&Taper::WORDS))),
            view,
            scale,
            floor_db: s.counts((scale == Scale::Db, "scale = db"), |s| {
                s.get("floor_db", self.floor_db, Num(FLOOR_DB, "dB"))
            }),
            cut_phi_deg: s.get("cut_phi_deg", self.cut_phi_deg, Num(CUT_DEG, "degrees")),
            cursor_el: s.get("elevation_cursor_deg", self.cursor_el, round()),
            cursor_az: s.get("azimuth_cursor_deg", self.cursor_az, round()),
            active: s.get("active_cursor", self.active, OneOf(&which)),
            plane: s.counts(wave, |s| {
                s.counts(array, |s| {
                    s.counts(row, |s| s.get("wave_plane", self.plane, OneOf(&planes)))
                })
            }),
            yaw: s.counts(solid, |s| s.get("yaw_deg", yaw, Degrees(-TAU..=TAU))),
            pitch: s.counts(solid, |s| s.get("pitch_deg", self.pitch, Degrees(PITCH))),
            clock: s.counts(wave, |s| s.group("clock", |s| self.clock.settings(s))),
            show: s.group("show", |s| show(&self.show, view, wave, s)),
            solved: None,
            surface: None,
            wave: None,
            shade: Default::default(),
        };
        let steer = s.counts(array, |s| {
            s.ask("steer_deg", &self.steer_deg, Num(STEER_DEG, "degrees"))
        });
        out.steer_deg = steer.unwrap_or(self.steer_deg);
        if s.reading() {
            out.agree(s.is_new("steer_deg") && !s.is_new("phase_deg"));
        }
        out
    }
}

impl AntennaState {
    /// Phase step and beam angle belong together, as in the panel.
    fn agree(&mut self, steered: bool) {
        let wanted = self.steer_deg;
        self.sync_steer();
        if (self.steer_deg - wanted).abs() < 1e-3 {
            // they did: not even a rounding error
            self.steer_deg = wanted;
        } else if steered {
            self.steer_deg = wanted;
            self.apply_steer();
        }
    }
}

fn show(o: &Show, view: View, wave: (bool, &str), s: &mut Fields) -> Show {
    let beside = matches!(view, View::Solid | View::Wave);
    let beside = (beside, "view = 3-d or wave");
    let pattern = (view != View::Match, "view = cuts, 3-d or wave");
    Show {
        factor: s.counts(pattern, |s| s.get("pattern_plot", o.factor, Flag)),
        sketch: s.counts(pattern, |s| s.get("sketch", o.sketch, Flag)),
        side_cuts: s.counts(beside, |s| s.get("side_cuts", o.side_cuts, Flag)),
        marks: s.counts(pattern, |s| s.get("marks", o.marks, Flag)),
        compensate: s.counts(wave, |s| s.get("times_r", o.compensate, Flag)),
    }
}
