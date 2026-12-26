//! What the Field 3-D tab saves, and what the console can set.

use lab_ui::scene3d::{v3, Camera, Projection};
use lab_ui::settings::{Degrees, Each, Fields, Flag, Num, OneOf};
use rf_core::{Antenna, ArrayAxis, Element, LinearArray, Taper};
use std::f32::consts::TAU;
use std::f64::consts::PI;

use crate::model::Pose;
use crate::panels::{
    section_of, AZIMUTH_DEG, FREQUENCY, GAP_WL, LENGTH_WL, ROLL_DEG, SECTION_WL, SPACING_WL,
    TILT_DEG,
};
use crate::state::{default_camera, FieldState, Show, HALF_RANGE};

/// A linked array may have more than the slider here allows.
const MOST: usize = 32;

const WAVES: &str = "wavelengths";

impl FieldState {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let linked = s.get("linked", self.linked, Flag);
        let (antenna, freq_hz) = s.only(!linked, "linked = false", |s| {
            let f = s.get("frequency", self.freq_hz, Num(FREQUENCY, "Hz"));
            (emitter(&self.antenna, s), f)
        });
        let half = s.get("box_half_wl", self.half, Num(HALF_RANGE, WAVES));
        let show = s.group("show", |s| show(&self.show, s));
        let clock = s.group("clock", |s| self.clock.settings(s));
        Self {
            antenna,
            freq_hz,
            linked,
            pose: pose(&self.pose, half, s),
            half,
            camera: self.framed(half, s),
            clock,
            show,
            layers: self.layers.settings(s),
            ..Self::default()
        }
    }
}

impl FieldState {
    /// Defaults for settings left out.
    ///
    /// The emitter stays, as when it is unlinked by hand.
    pub fn blank(&self) -> Self {
        let mut out = Self::default();
        if self.linked {
            (out.antenna, out.freq_hz) = (self.antenna, self.freq_hz);
        }
        out
    }

    /// Take settings over as if made in the panels.
    pub fn take(&mut self, new: Self) {
        if new.half != self.half {
            self.touch();
        }
        self.set_linked(new.linked);
        if !new.linked {
            (self.antenna, self.freq_hz) = (new.antenna, new.freq_hz);
        }
        (self.pose, self.half, self.camera) = (new.pose, new.half, new.camera);
        (self.clock, self.show) = (new.clock, new.show);
        self.layers.take(new.layers);
    }

    fn framed(&self, half: f64, s: &mut Fields) -> Camera {
        // left out: the whole box in view
        let from = if s.reading() {
            default_camera(half)
        } else {
            self.camera
        };
        let mut cam = s.group("camera", |s| camera(&from, s));
        let resized = s.is_alone("box_half_wl");
        if let Some(old) = s.was::<f64>("box_half_wl").filter(|_| resized) {
            // as its slider does
            let k = (half / old) as f32;
            cam.distance = (cam.distance * k).clamp(cam.min_distance, cam.max_distance);
            cam.target = cam.target * k;
        }
        cam
    }
}

fn emitter(a: &Antenna, s: &mut Fields) -> Antenna {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Isotropic,
        Hertzian,
        Dipole,
        JPole,
    }
    let kind = match a.element {
        Element::Isotropic => Kind::Isotropic,
        Element::Hertzian => Kind::Hertzian,
        Element::Dipole { .. } => Kind::Dipole,
        Element::JPole { .. } => Kind::JPole,
    };
    let len_wl = a.element.wire_wl().unwrap_or(0.5);
    let (section_wl, gap_wl) = section_of(&a.element);
    let kinds = [
        (Kind::Isotropic, "isotropic"),
        (Kind::Hertzian, "hertzian"),
        (Kind::Dipole, "dipole"),
        (Kind::JPole, "j-pole"),
    ];
    let kind = s.get("element", kind, OneOf(&kinds));
    let len_wl = s.only(kind == Kind::Dipole, "element = dipole", |s| {
        s.get("length_wl", len_wl, Num(LENGTH_WL, WAVES))
    });
    let (section_wl, gap_wl) = s.only(kind == Kind::JPole, "element = j-pole", |s| {
        (
            s.get("section_wl", section_wl, Num(SECTION_WL, WAVES)),
            s.get("section_gap_wl", gap_wl, Num(GAP_WL, WAVES)),
        )
    });
    let arr = &a.array;
    Antenna {
        element: match kind {
            Kind::Isotropic => Element::Isotropic,
            Kind::Hertzian => Element::Hertzian,
            Kind::Dipole => Element::Dipole { len_wl },
            Kind::JPole => Element::JPole { section_wl, gap_wl },
        },
        array: LinearArray {
            n: s.get("elements", arr.n, Num(1..=MOST, "")),
            spacing_wl: s.get("spacing_wl", arr.spacing_wl, Num(SPACING_WL, WAVES)),
            phase: s.get("phase_deg", arr.phase, Degrees(-PI..=PI)),
            axis: s.get("axis", arr.axis, OneOf(&ArrayAxis::WORDS)),
            taper: s.get("taper", arr.taper, OneOf(&Taper::WORDS)),
        },
    }
}

fn pose(p: &Pose, half: f64, s: &mut Fields) -> Pose {
    let most = *HALF_RANGE.end();
    let mut position = s.get("position", p.position, Each(Num(-most..=most, WAVES)));
    if position.iter().any(|x| x.abs() > half) {
        if s.is_new("position") {
            s.refuse("position", &format!("must stay in the box, ±{half}"));
        }
        // the box shrank
        position = position.map(|x| x.clamp(-half, half));
    }
    let angle = |range| Num(range, "degrees");
    Pose {
        position,
        tilt_deg: s.get("tilt_deg", p.tilt_deg, angle(TILT_DEG)),
        azimuth_deg: s.get("azimuth_deg", p.azimuth_deg, angle(AZIMUTH_DEG)),
        roll_deg: s.get("roll_deg", p.roll_deg, angle(ROLL_DEG)),
    }
}

fn camera(c: &Camera, s: &mut Fields) -> Camera {
    let pitch = Degrees(-Camera::PITCH_MAX..=Camera::PITCH_MAX);
    let target = Each(Num(-100.0..=100.0, WAVES));
    let distance = Num(c.min_distance..=c.max_distance, WAVES);
    let mut out = *c;
    let [x, y, z] = s.get("target_wl", [c.target.x, c.target.y, c.target.z], target);
    out.target = v3(x, y, z);
    out.yaw = s.get("yaw_deg", c.plain_yaw(), Degrees(-TAU..=TAU));
    out.pitch = s.get("pitch_deg", c.pitch, pitch);
    out.distance = s.get("distance_wl", c.distance, distance);
    out.projection = s.get("projection", c.projection, OneOf(&Projection::WORDS));
    out
}

fn show(o: &Show, s: &mut Fields) -> Show {
    Show {
        frame: s.get("box", o.frame, Flag),
        floor: s.get("floor", o.floor, Flag),
        emitter: s.get("emitter", o.emitter, Flag),
        gizmo: s.get("gizmo", o.gizmo, Flag),
        arrows: s.get("arrows", o.arrows, Flag),
    }
}
