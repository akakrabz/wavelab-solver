//! Vector glyphs: arrows, polarisation ellipses, ⟨S⟩.
//!
//! Phasors cached per rebuild; frames
//! only rotate them by e^{jωt}.

use egui::{Color32, RichText, Ui};
use lab_ui::scene3d::{ColourBar, Scene, V3};
use lab_ui::settings::{Fields, Flag, Num, OneOf};
use lab_ui::theme::mix;
use lab_ui::Palette;
use rf_core::{poynting, CVec3, C64};
use std::f32::consts::{PI, TAU};

use super::slices::{self, Normal};
use super::{Layer, LayerCtx, Rows, OFFSET_WL};
use crate::vec3::P3;

/// What each glyph shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Instantaneous field arrows.
    Arrows,
    /// Ellipse traced over one cycle.
    Ellipse,
    /// Time-average Poynting vector.
    Poynting,
}

/// Which field the glyphs follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Show {
    E,
    H,
    Both,
}

/// Where the glyphs sit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lattice {
    Plane(Normal),
    Volume,
}

/// Glyph length versus field strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scaling {
    /// Proportional to magnitude.
    True,
    /// Times r (r² for ⟨S⟩).
    Spread,
    /// Logarithmic, fixed decades.
    Log,
}

/// Glyph colouring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tint {
    Magnitude,
    Phase,
}

const MODES: [(Mode, &str); 3] = [
    (Mode::Arrows, "arrows"),
    (Mode::Ellipse, "ellipses"),
    (Mode::Poynting, "power-flow"),
];
const FIELDS: [(Show, &str); 3] = [(Show::E, "e"), (Show::H, "h"), (Show::Both, "both")];
const PLACES: [(Lattice, &str); 4] = [
    (Lattice::Plane(Normal::X), "y-z"),
    (Lattice::Plane(Normal::Y), "x-z"),
    (Lattice::Plane(Normal::Z), "x-y"),
    (Lattice::Volume, "3-d"),
];
const DENSITY: [(usize, &str); 3] = [(0, "sparse"), (1, "mid"), (2, "dense")];
const LENGTHS: [(Scaling, &str); 3] = [
    (Scaling::True, "true"),
    (Scaling::Spread, "times-r"),
    (Scaling::Log, "log"),
];
const TINTS: [(Tint, &str); 2] = [(Tint::Magnitude, "magnitude"), (Tint::Phase, "phase")];

/// Decades shown in log mode.
const DECADES: f32 = 2.5;

/// Segments per ellipse.
const RING: usize = 24;

/// Below this axial ratio: linear.
const LINEAR_AR: f32 = 0.03;

/// One lattice point, cached.
#[derive(Clone, Copy, Debug)]
struct Pt {
    p: V3,
    /// [E, ηH] as [Re, Im].
    f: [[V3; 2]; 2],
    /// Time-average η·S.
    s: V3,
    /// Distance weight for scaling.
    w: [f32; 2],
    /// [E, ηH] polarisation.
    pol: [Pol; 2],
}

/// Polarisation ellipse of one phasor.
#[derive(Clone, Copy, Debug)]
struct Pol {
    /// Semi-major axis (peak magnitude).
    major: f32,
    /// ωt of peak, in [0, π).
    when: f32,
    /// Minor/major, + right, − left.
    ar: f32,
    /// Cosine, spin axis to propagation.
    spin: f32,
}

/// Sense of rotation of the field tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hand {
    Linear,
    Right,
    Left,
    /// Rotation plane contains the flow.
    Cartwheel,
}

impl Pol {
    fn hand(&self) -> Hand {
        if self.ar.abs() < LINEAR_AR {
            Hand::Linear
        } else if self.spin > 0.5 {
            Hand::Right
        } else if self.spin < -0.5 {
            Hand::Left
        } else {
            Hand::Cartwheel
        }
    }
}

/// Ellipse of `Re{(a + jb)e^{jωt}}`.
///
/// `dir`: propagation, for handedness (IEEE).
fn polarisation(a: V3, b: V3, dir: V3) -> Pol {
    let (aa, bb, ab) = (a.dot(a), b.dot(b), a.dot(b));
    let sum = aa + bb;
    // V·V = |a|²−|b|² + 2j·a·b
    let (vr, vi) = (aa - bb, 2.0 * ab);
    let vv = vr.hypot(vi);
    let major = (0.5 * (sum + vv)).max(0.0).sqrt();
    let minor = (0.5 * (sum - vv)).max(0.0).sqrt();
    let when = (-0.5 * vi.atan2(vr)).rem_euclid(PI);
    let axis = b.cross(a);
    let spin = axis.dot(dir) / (axis.len() * dir.len()).max(1e-30);
    let ar = if major > 0.0 { minor / major } else { 0.0 };
    Pol {
        major,
        when,
        ar: if spin < 0.0 { -ar } else { ar },
        spin,
    }
}

/// Smooth clip of 0…∞ to 0…1.
fn soft(x: f32) -> f32 {
    x / (1.0 + x.powi(4)).powf(0.25)
}

/// Glyph length as share of a cell.
///
/// `m` weighted magnitude, `reference` its scale.
fn length_frac(scaling: Scaling, m: f32, reference: f32) -> f32 {
    let x = m / reference.max(1e-30);
    match scaling {
        Scaling::True | Scaling::Spread => soft(x),
        Scaling::Log => (1.0 + x.max(1e-12).log10() / DECADES).clamp(0.0, 1.0),
    }
}

/// q-quantile, NaN-safe; 1 when empty.
fn quantile(v: &mut [f32], q: f32) -> f32 {
    if v.is_empty() {
        return 1.0;
    }
    let at = ((q * (v.len() - 1) as f32) as usize).min(v.len() - 1);
    *v.select_nth_unstable_by(at, f32::total_cmp).1
}

/// Real and imaginary part.
fn split(v: &CVec3) -> [V3; 2] {
    [v.map(|c| c.re), v.map(|c| c.im)].map(V3::from_f64)
}

pub struct Glyphs {
    mode: Mode,
    show: Show,
    pub lattice: Lattice,
    /// Offset from the emitter, wavelengths.
    offset: f64,
    /// 0 sparse … 2 dense.
    density: usize,
    scaling: Scaling,
    tint: Tint,
    /// Dark rim for contrast.
    outline: bool,
    // caches below
    pts: Vec<Pt>,
    /// Lattice spacing, wavelengths.
    step: f32,
    /// Scale of [E/H, S].
    reference: [f32; 2],
    vector: bool,
    /// Plane coordinate along the normal.
    at: f64,
    pal: Palette,
}

impl Default for Glyphs {
    fn default() -> Self {
        Self {
            mode: Mode::Arrows,
            show: Show::E,
            lattice: Lattice::Plane(Normal::Y),
            offset: 0.0,
            density: 1,
            scaling: Scaling::Spread,
            tint: Tint::Magnitude,
            outline: true,
            pts: Vec::new(),
            step: 1.0,
            reference: [1.0; 2],
            vector: true,
            at: 0.0,
            pal: Palette::new(true),
        }
    }
}

/// Points per side for a density.
///
/// Ellipses cost more: fewer of them.
fn per_side(lattice: Lattice, density: usize, mode: Mode) -> usize {
    match (lattice, mode) {
        (Lattice::Plane(_), Mode::Ellipse) => [9, 13, 17][density],
        (Lattice::Plane(_), _) => [11, 17, 25][density],
        (Lattice::Volume, Mode::Ellipse) => [4, 5, 7][density],
        (Lattice::Volume, _) => [5, 7, 9][density],
    }
}

/// Hue for ωt of peak.
fn hue(when: f32, dark: bool) -> Color32 {
    let v = if dark { 0.95 } else { 0.72 };
    egui::ecolor::Hsva::new(when / PI, 0.78, v, 1.0).into()
}

/// Sequential colour, kept off the background.
fn ramp(pal: &Palette, x: f32) -> Color32 {
    let lo = if pal.dark { 0.18 } else { 0.32 };
    pal.level(lo + (1.0 - lo) * x.clamp(0.0, 1.0))
}

impl Glyphs {
    fn weight(&self, r: f32, power: bool) -> f32 {
        match self.scaling {
            Scaling::Spread if power => r * r,
            Scaling::Spread => r,
            _ => 1.0,
        }
    }

    fn fields(&self) -> &'static [usize] {
        match (self.mode, self.show) {
            (Mode::Poynting, _) => &[],
            (_, Show::E) => &[0],
            (_, Show::H) => &[1],
            (_, Show::Both) => &[0, 1],
        }
    }

    /// The points, and the space between them.
    fn lattice_points(&self, half: f64) -> (Vec<P3>, f64) {
        let n = per_side(self.lattice, self.density, self.mode);
        let step = 2.0 * half / n as f64;
        let at = |i: usize| (i as f64 + 0.5) * step - half;
        let points = match self.lattice {
            Lattice::Plane(normal) => {
                let (a, b) = normal.spans();
                let point = |i: usize| {
                    let mut p = [self.at; 3];
                    (p[a], p[b]) = (at(i % n), at(i / n));
                    p
                };
                (0..n * n).map(point).collect()
            }
            Lattice::Volume => (0..n * n * n)
                .map(|i| [at(i % n), at(i / n % n), at(i / (n * n))])
                .collect(),
        };
        (points, step)
    }

    /// Instantaneous field `f` at ωt.
    fn now(pt: &Pt, f: usize, wt: f32) -> V3 {
        let (s, c) = wt.sin_cos();
        pt.f[f][0] * c - pt.f[f][1] * s
    }

    /// Glyph colour for field `f`.
    fn colour(&self, pal: &Palette, pt: &Pt, f: usize, frac: f32) -> Color32 {
        if self.mode == Mode::Poynting {
            return ramp(pal, frac);
        }
        if self.show == Show::Both {
            let c = if f == 0 { pal.e } else { pal.h };
            return Palette::fade(c, 0.5 + 0.5 * frac);
        }
        if self.mode == Mode::Ellipse {
            let pol = pt.pol[f];
            let hand = match pol.hand() {
                Hand::Linear => return Palette::fade(pal.ink, 0.45 + 0.55 * frac),
                Hand::Right => pal.fwd,
                Hand::Left => pal.bwd,
                Hand::Cartwheel => pal.h,
            };
            return mix(pal.ink, hand, (0.4 + 2.0 * pol.ar.abs()).min(1.0));
        }
        match self.tint {
            Tint::Magnitude => ramp(pal, frac),
            Tint::Phase => hue(pt.pol[f].when, pal.dark),
        }
    }

    /// Shaft and billboard head, centred.
    fn arrow(&self, scene: &mut Scene, mid: V3, v: V3, width: f32, c: Color32, halo: Color32) {
        let len = v.len();
        if len < 0.04 * self.step {
            return;
        }
        let dir = v * (1.0 / len);
        let (tail, tip) = (mid - v * 0.5, mid + v * 0.5);
        let cap = if self.lattice == Lattice::Volume {
            0.2
        } else {
            0.3
        };
        let head = (0.36 * len).min(cap * self.step);
        let neck = tip - dir * head;
        let side = dir.cross(scene.camera().forward());
        let side = side * (0.38 * head / side.len().max(1e-6));
        let has_head = side.len() > 0.05 * head;
        if self.outline {
            scene.depth_bias += 0.004;
            scene.line(tail, neck, width + 2.2, halo);
            if has_head {
                let g = 1.45;
                let ctr = (tip + neck * 2.0) * (1.0 / 3.0);
                let grow = |p: V3| ctr + (p - ctr) * g;
                scene.triangle([grow(tip), grow(neck + side), grow(neck - side)], [halo; 3]);
            }
            scene.depth_bias += 0.004;
        }
        scene.line(tail, neck, width, c);
        if has_head {
            scene.triangle([tip, neck + side, neck - side], [c; 3]);
        } else {
            scene.line(neck, tip, width, c);
        }
        if self.outline {
            scene.depth_bias -= 0.008;
        }
    }

    /// Ellipse of field `f`, `k` times its size, dot at ωt; colours of line and halo.
    fn ellipse(&self, scene: &mut Scene, (pt, f): (&Pt, usize), k: f32, wt: f32, c: [Color32; 2]) {
        let at = |w: f32| pt.p + Self::now(pt, f, w) * k;
        let pol = pt.pol[f];
        let [c, halo] = c;
        if pol.major * k < 0.04 * self.step {
            return;
        }
        let linear = pol.ar.abs() < LINEAR_AR;
        // thin ellipses need fewer segments
        let ring = match (linear, pol.ar.abs() < 0.15) {
            (true, _) => 2,
            (_, true) => RING / 3,
            _ => RING,
        };
        let mut pts = [V3::ZERO; RING + 1];
        if linear {
            pts[0] = at(pol.when);
            pts[1] = at(pol.when + PI);
        } else {
            for (i, p) in pts[..=ring].iter_mut().enumerate() {
                *p = at(TAU * i as f32 / ring as f32);
            }
        }
        let pts = &pts[..if linear { 2 } else { ring + 1 }];
        if self.outline {
            scene.depth_bias += 0.004;
            scene.curve(pts, 3.4, halo);
            scene.depth_bias += 0.004;
        }
        scene.curve(pts, 1.3, c);
        scene.point(at(wt), 2.6, c);
        if self.outline {
            scene.depth_bias -= 0.008;
        }
    }

    fn mode_words(&self) -> &'static str {
        match self.mode {
            Mode::Arrows => "arrows",
            Mode::Ellipse => "polarisation ellipses",
            Mode::Poynting => "time-average S",
        }
    }

    fn field_words(&self) -> &'static str {
        match (self.mode, self.show) {
            (Mode::Poynting, _) => "<S> = ½Re(E×H*)",
            (_, Show::E) => "E",
            (_, Show::H) => "ηH",
            (_, Show::Both) => "E and ηH",
        }
    }

    fn scale_words(&self) -> String {
        let m = match (self.mode, self.show) {
            (Mode::Poynting, _) => "|S|",
            (_, Show::H) => "|ηH|",
            (_, Show::Both) => "(|E|, |ηH|)",
            _ => "|E|",
        };
        match (self.scaling, self.mode) {
            (Scaling::True, _) => format!("~ {m}"),
            (Scaling::Spread, Mode::Poynting) => format!("~ {m}·r²"),
            (Scaling::Spread, _) => format!("~ {m}·r"),
            (Scaling::Log, _) => format!("~ log {m}, 2.5 decades"),
        }
    }
}

impl Layer for Glyphs {
    fn name(&self) -> &'static str {
        "Vector glyphs"
    }

    fn key(&self) -> &'static str {
        "glyphs"
    }

    fn settings(&self, s: &mut Fields) -> Box<dyn Layer> {
        Box::new(Self {
            mode: s.get("show", self.mode, OneOf(&MODES)),
            show: s.get("field", self.show, OneOf(&FIELDS)),
            lattice: s.get("where", self.lattice, OneOf(&PLACES)),
            offset: s.get("offset_wl", self.offset, Num(OFFSET_WL, "wavelengths")),
            density: s.get("density", self.density, OneOf(&DENSITY)),
            scaling: s.get("length", self.scaling, OneOf(&LENGTHS)),
            tint: s.get("colour", self.tint, OneOf(&TINTS)),
            outline: s.get("outline", self.outline, Flag),
            ..Self::default()
        })
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &LayerCtx) -> bool {
        if !ctx.source.has_vectors() {
            ui.label(
                RichText::new("Isotropic emitter: no vector field to draw.")
                    .weak()
                    .small(),
            );
            return false;
        }
        let before = (
            self.lattice,
            self.offset,
            self.density,
            self.scaling,
            self.mode,
        );
        ui.horizontal(|ui| {
            ui.label("show");
            ui.selectable_value(&mut self.mode, Mode::Arrows, "arrows")
                .on_hover_text("Instantaneous field, animated");
            ui.selectable_value(&mut self.mode, Mode::Ellipse, "ellipses")
                .on_hover_text("Path of the field tip over one cycle");
            ui.selectable_value(&mut self.mode, Mode::Poynting, "<S>")
                .on_hover_text("Time-average power flow ½Re(E×H*)");
        });
        if self.mode != Mode::Poynting {
            ui.horizontal(|ui| {
                ui.label("field");
                ui.selectable_value(&mut self.show, Show::E, "E");
                ui.selectable_value(&mut self.show, Show::H, "ηH");
                ui.selectable_value(&mut self.show, Show::Both, "both");
            });
        }
        ui.horizontal(|ui| {
            ui.label("where");
            for (n, _) in Normal::WORDS {
                let plane = Lattice::Plane(n);
                ui.selectable_value(&mut self.lattice, plane, n.plane_name());
            }
            ui.selectable_value(&mut self.lattice, Lattice::Volume, "3-D");
        });
        if matches!(self.lattice, Lattice::Plane(_)) {
            slices::offset(ui, &mut self.offset, ctx.half);
        }
        ui.horizontal(|ui| {
            ui.label("density");
            for (d, label) in DENSITY {
                ui.selectable_value(&mut self.density, d, label);
            }
        });
        ui.horizontal(|ui| {
            ui.label("length");
            let spread = if self.mode == Mode::Poynting {
                "×r²"
            } else {
                "×r"
            };
            ui.selectable_value(&mut self.scaling, Scaling::True, "true")
                .on_hover_text("Proportional to magnitude");
            ui.selectable_value(&mut self.scaling, Scaling::Spread, spread)
                .on_hover_text("Undo the spreading loss with distance");
            ui.selectable_value(&mut self.scaling, Scaling::Log, "log")
                .on_hover_text("Logarithmic, 2.5 decades");
        });
        let single = self.mode == Mode::Arrows && self.show != Show::Both;
        if single {
            ui.horizontal(|ui| {
                ui.label("colour");
                ui.selectable_value(&mut self.tint, Tint::Magnitude, "magnitude");
                ui.selectable_value(&mut self.tint, Tint::Phase, "phase")
                    .on_hover_text("Time of peak within a half cycle");
            });
        }
        ui.checkbox(&mut self.outline, "Outline glyphs");
        let note = match self.mode {
            Mode::Arrows if self.show == Show::Both => "Blue E, orange ηH: equal far out.",
            Mode::Arrows => "Length clamped to one cell.",
            Mode::Ellipse if self.show == Show::Both => "Blue E, orange ηH.",
            Mode::Ellipse => "Grey linear; green right-, pink left-handed about S; orange: S in the ellipse plane.",
            Mode::Poynting => "Static: averaged over a cycle.",
        };
        ui.label(RichText::new(note).weak().small());
        (
            self.lattice,
            self.offset,
            self.density,
            self.scaling,
            self.mode,
        ) != before
    }

    fn rebuild(&mut self, ctx: &LayerCtx) {
        self.pts.clear();
        self.pal = ctx.pal;
        self.vector = ctx.source.has_vectors();
        if let Lattice::Plane(n) = self.lattice {
            let k = n.index();
            self.at = (ctx.emitter[k] + self.offset).clamp(-ctx.half, ctx.half);
        }
        if !self.vector {
            return;
        }
        let (mut points, step) = self.lattice_points(ctx.half);
        self.step = step as f32;
        let tol = (0.45 * step).max(0.04);
        let centre = V3::from_f64(ctx.emitter);
        points.retain(|p| !ctx.source.near_wire(*p, tol));
        let zero = [C64::new(0.0, 0.0); 3];
        let (mut e, mut h) = (vec![zero; points.len()], vec![zero; points.len()]);
        if !ctx.source.fill_eh(&points, &mut e, &mut h) {
            return;
        }
        ctx.spend(points.len());
        for ((p, e), h) in points.into_iter().zip(&e).zip(&h) {
            let s = V3::from_f64(poynting(e, h));
            let (e, h) = (split(e), split(h));
            let pv = V3::from_f64(p);
            let rel = pv - centre;
            let r = rel.len().max(0.05);
            let dir = if s.len() > 1e-12 { s } else { rel };
            self.pts.push(Pt {
                p: pv,
                f: [e, h],
                s,
                w: [self.weight(r, false), self.weight(r, true)],
                pol: [polarisation(e[0], e[1], dir), polarisation(h[0], h[1], dir)],
            });
        }
        // ×r shows pattern: little clipping
        let q = match self.scaling {
            Scaling::True => 0.8,
            Scaling::Spread => 0.95,
            Scaling::Log => 0.98,
        };
        let mut m: Vec<f32> = self.pts.iter().map(|p| p.pol[0].major * p.w[0]).collect();
        let e_ref = quantile(&mut m, q);
        let mut m: Vec<f32> = self.pts.iter().map(|p| p.s.len() * p.w[1]).collect();
        let s_ref = quantile(&mut m, q);
        self.reference = [e_ref.max(1e-30), s_ref.max(1e-30)];
    }

    fn draw(&self, scene: &mut Scene, ctx: &LayerCtx, t: f64) {
        if !self.vector || self.pts.is_empty() {
            return;
        }
        let pal = &ctx.pal;
        let halo = if pal.dark {
            Color32::from_black_alpha(170)
        } else {
            Color32::from_white_alpha(210)
        };
        let full = 0.92 * self.step;
        let width = if self.lattice == Lattice::Volume {
            1.4
        } else {
            2.0
        };
        let wt = (std::f64::consts::TAU * t.rem_euclid(1.0)) as f32;
        let bias = scene.depth_bias;
        // glyphs win ties with the slice
        scene.depth_bias = bias + 0.06;
        for pt in &self.pts {
            if self.mode == Mode::Poynting {
                let m = pt.s.len() * pt.w[1];
                let frac = length_frac(self.scaling, m, self.reference[1]);
                let c = self.colour(pal, pt, 0, frac);
                let v = pt.s * (frac * full / pt.s.len().max(1e-30));
                self.arrow(scene, pt.p, v, width, c, halo);
                continue;
            }
            for &f in self.fields() {
                let peak = pt.pol[f].major;
                let pf = length_frac(self.scaling, peak * pt.w[0], self.reference[0]);
                let c = self.colour(pal, pt, f, pf);
                match self.mode {
                    Mode::Arrows => {
                        let v = Self::now(pt, f, wt);
                        let m = v.len();
                        let frac = length_frac(self.scaling, m * pt.w[0], self.reference[0]);
                        let v = v * (frac * full / m.max(1e-30));
                        self.arrow(scene, pt.p, v, width, c, halo);
                    }
                    _ => {
                        // semi-major spans half a cell
                        let k = 0.5 * pf * full / peak.max(1e-30);
                        self.ellipse(scene, (pt, f), k, wt, [c, halo]);
                    }
                }
            }
        }
        scene.depth_bias = bias;
    }

    fn colour_bar(&self) -> Option<ColourBar> {
        if !self.vector || self.pts.is_empty() {
            return None;
        }
        let pal = &self.pal;
        // else a colour names the field or the hand
        let one = self.mode == Mode::Arrows && self.show != Show::Both;
        if one && self.tint == Tint::Phase {
            return Some(ColourBar {
                title: format!("{} peak time", self.field_words()),
                lo: "0".into(),
                hi: "T/2".into(),
                mid: None,
                stops: (0..17)
                    .map(|i| hue(PI * i as f32 / 16.0, pal.dark))
                    .collect(),
            });
        }
        if !one && self.mode != Mode::Poynting {
            return None;
        }
        Some(ColourBar {
            title: match self.mode {
                Mode::Poynting => "<S> glyphs".into(),
                _ => format!("{} glyphs", self.field_words()),
            },
            lo: "weak".into(),
            hi: "strong".into(),
            mid: None,
            stops: (0..17).map(|i| ramp(pal, i as f32 / 16.0)).collect(),
        })
    }

    fn readout(&self, _ctx: &LayerCtx) -> Rows {
        if !self.vector {
            return vec![("Glyphs", "none: scalar emitter".into())];
        }
        let place = match self.lattice {
            Lattice::Plane(n) => format!("{} plane", n.plane_name()),
            Lattice::Volume => "3-D lattice".into(),
        };
        let (count, what) = (self.pts.len(), self.mode_words());
        let mut rows = vec![
            ("Glyphs", format!("{count} {what}, {place}")),
            ("Glyph length", self.scale_words() + ", ≤ 1 cell"),
        ];
        if self.mode == Mode::Ellipse {
            let f = usize::from(self.show == Show::H);
            let count = |hand| self.pts.iter().filter(|p| p.pol[f].hand() == hand).count();
            let [linear, right, left] = [Hand::Linear, Hand::Right, Hand::Left].map(count);
            let hands = format!("{linear} linear, {right} right, {left} left");
            rows.push(("Polarisation", hands));
            rows.push(("S in ellipse plane", count(Hand::Cartwheel).to_string()));
        }
        rows
    }

    fn caption(&self) -> Option<String> {
        if !self.vector {
            return None;
        }
        let what = match self.mode {
            Mode::Arrows => format!("{} arrows", self.field_words()),
            Mode::Ellipse => format!("{} polarisation", self.field_words()),
            Mode::Poynting => self.field_words().to_owned(),
        };
        Some(format!("{what}, length {}", self.scale_words()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ctx_for;
    use super::*;
    use crate::model::Pose;
    use crate::presets::row;
    use crate::source::FieldSource;
    use lab_ui::scene3d::v3;
    use rf_core::{Antenna, Element};

    #[test]
    fn length_scaling_is_bounded_and_monotonic() {
        for s in [Scaling::True, Scaling::Spread, Scaling::Log] {
            let mut last = -1.0;
            for i in 0..200 {
                let m = 10f32.powf(-4.0 + 0.04 * i as f32);
                let f = length_frac(s, m, 1.0);
                assert!((0.0..=1.0).contains(&f), "{s:?} {m} {f}");
                assert!(f >= last - 1e-6, "{s:?} not monotonic");
                last = f;
            }
        }
        // linear for small fields
        let f = length_frac(Scaling::True, 0.1, 1.0);
        assert!((f - 0.1).abs() < 1e-3);
        // log: reference full, 2.5 decades down zero
        assert!((length_frac(Scaling::Log, 1.0, 1.0) - 1.0).abs() < 1e-6);
        assert_eq!(length_frac(Scaling::Log, 1e-3, 1.0), 0.0);
        assert!((length_frac(Scaling::Log, 10f32.powf(-1.25), 1.0) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn ellipse_linear_and_circular() {
        // real phasor times e^{j0.7}: linear
        let d = v3(0.3, -0.5, 0.8);
        let (c, s) = (0.7f32.cos(), 0.7f32.sin());
        let p = polarisation(d * c, d * s, V3::Z);
        assert!(p.ar.abs() < 1e-4);
        assert!((p.major - d.len()).abs() < 1e-5);
        // peak when ωt = −0.7 mod π
        assert!((p.when - (PI - 0.7)).abs() < 1e-4, "{}", p.when);
        // x̂ − jŷ toward +z: right-hand
        let p = polarisation(V3::X, -V3::Y, V3::Z);
        assert!((p.ar - 1.0).abs() < 1e-5 && (p.major - 1.0).abs() < 1e-5);
        assert_eq!(p.hand(), Hand::Right);
        let p = polarisation(V3::X, V3::Y, V3::Z);
        assert!((p.ar + 1.0).abs() < 1e-5, "left-hand");
        assert_eq!(p.hand(), Hand::Left);
        // spinning in a plane holding S
        assert_eq!(polarisation(V3::X, V3::Z, V3::X).hand(), Hand::Cartwheel);
        assert_eq!(
            polarisation(V3::X, V3::X * 0.01, V3::Z).hand(),
            Hand::Linear
        );
        // 2:1 ellipse, axes x and y
        let p = polarisation(V3::X * 2.0, V3::Y, V3::Z);
        assert!((p.major - 2.0).abs() < 1e-5);
        assert!((p.ar.abs() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn quantile_picks_rank() {
        let mut v = vec![5.0, 1.0, 4.0, 2.0, 3.0];
        assert_eq!(quantile(&mut v, 0.5), 3.0);
        assert_eq!(quantile(&mut [], 0.5), 1.0);
    }

    #[test]
    fn dipole_field_directions() {
        let ctx = ctx_for(Antenna::single(Element::Dipole { len_wl: 0.5 }), 4.0);
        let mut g = Glyphs {
            lattice: Lattice::Plane(Normal::Y),
            density: 2,
            ..Default::default()
        };
        g.rebuild(&ctx);
        let n = per_side(g.lattice, 2, g.mode);
        assert!(g.pts.len() < n * n, "wire zone skipped");
        let mut far = 0;
        for pt in &g.pts {
            let r = pt.p.len();
            let rhat = pt.p * (1.0 / r);
            assert!(pt.p.y.abs() < 1e-6);
            // E lies in the wire plane
            let e = pt.f[0];
            assert!(e[0].y.abs() + e[1].y.abs() < 1e-3 * pt.pol[0].major + 1e-6);
            // H circles the wire: along ŷ here
            let h = pt.f[1];
            assert!(
                h[0].x.abs() + h[0].z.abs() + h[1].x.abs() + h[1].z.abs()
                    < 1e-3 * pt.pol[1].major + 1e-6
            );
            // off-axis: ⟨S⟩ points outward
            if rhat.z.abs() < 0.99 {
                assert!(pt.s.dot(rhat) > 0.0, "S inward at {:?}", pt.p);
            }
            if r > 3.0 && rhat.z.abs() < 0.9 {
                far += 1;
                // residual E_r/E_θ ≈ 2cotθ/kr
                let cot = rhat.z.abs() / (1.0 - rhat.z * rhat.z).sqrt();
                let tol = 1.3 * 2.0 * cot / (TAU * r) + 0.01;
                let pol = pt.pol[0];
                assert!(e[0].dot(rhat).abs() + e[1].dot(rhat).abs() < 2.0 * tol * pol.major);
                assert!(pol.ar.abs() < tol, "ar {} at r {r}", pol.ar);
                assert!((pt.pol[1].major / pol.major - 1.0).abs() < 0.12);
                // E along θ̂, sign alternates
                let th = v3(rhat.x * rhat.z, 0.0, -(1.0 - rhat.z * rhat.z))
                    * (1.0 / (1.0 - rhat.z * rhat.z).sqrt());
                // E at its peak, versus θ̂
                let peak = Glyphs::now(pt, 0, pol.when);
                let along = peak.dot(th).abs() / peak.len();
                assert!(along > 0.99, "{along}");
                // E × H outward at that instant
                let s = peak.cross(Glyphs::now(pt, 1, pol.when));
                assert!(s.dot(rhat) > 0.0);
            }
        }
        assert!(far > 20);
    }

    #[test]
    fn tilted_and_array_far_fields_are_linear() {
        let pose = Pose {
            tilt_deg: 45.0,
            ..Default::default()
        };
        let src = FieldSource::new(&row(4, 0.5, -70.0), &pose);
        for p in [[30.0, 5.0, 2.0], [-10.0, 25.0, 12.0], [3.0, -24.0, 18.0]] {
            // points away from pattern nulls
            let [e, h] = src.eh(p).unwrap();
            let s = V3::from_f64(poynting(&e, &h));
            let [re, im] = split(&e);
            let pol = polarisation(re, im, s);
            let at = V3::from_f64(p);
            assert!(pol.major * at.len() > 0.1, "{p:?} in a null");
            assert!(pol.ar.abs() < 0.03, "{p:?}: {}", pol.ar);
            assert!(s.dot(at) > 0.0);
        }
    }

    #[test]
    fn isotropic_draws_nothing() {
        let ctx = ctx_for(Antenna::single(Element::Isotropic), 2.0);
        let mut g = Glyphs::default();
        g.rebuild(&ctx);
        assert!(g.pts.is_empty() && g.caption().is_none());
        let mut scene = Scene::new(ctx.camera);
        g.draw(&mut scene, &ctx, 0.2);
        assert!(scene.is_empty());
    }

    #[test]
    fn volume_glyphs_fit_cells() {
        let ctx = ctx_for(row(8, 0.5, -90.0), 5.0);
        for mode in [Mode::Arrows, Mode::Ellipse, Mode::Poynting] {
            for scaling in [Scaling::True, Scaling::Spread, Scaling::Log] {
                let mut g = Glyphs {
                    lattice: Lattice::Volume,
                    density: 2,
                    mode,
                    scaling,
                    show: Show::Both,
                    ..Default::default()
                };
                g.rebuild(&ctx);
                assert!(!g.pts.is_empty());
                let mut scene = Scene::new(ctx.camera);
                g.draw(&mut scene, &ctx, 0.37);
                assert!(!scene.is_empty(), "{mode:?} {scaling:?}");
                // instantaneous lengths never exceed one cell
                for pt in &g.pts {
                    let v = Glyphs::now(pt, 0, 1.1);
                    let f = length_frac(scaling, v.len() * pt.w[0], g.reference[0]);
                    assert!(f * 0.92 * g.step <= g.step);
                }
            }
        }
    }
}
