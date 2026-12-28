//! Probe: field numbers at one point.
//!
//! Phasors cached on rebuild; frames
//! only rotate them by e^{jωt}.

use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui,
};
use lab_ui::scene3d::{arrow, seg_line, sphere, Scene, V3};
use lab_ui::settings::{Each, Fields, Flag, Num, Or};
use lab_ui::widgets::line;
use lab_ui::{fmt, Palette};
use rf_core::{ellipse, instant, magnitude, CVec3, C64, ETA0};
use std::f64::consts::TAU;

use super::{Layer, LayerCtx, Rows, OFFSET_WL};
use crate::model::short;
use crate::source::FieldSource;
use crate::vec3::{across, cross, dot, exit_distance, len, scale, step, sub, unit, P3};

/// Unit vector of `a`, unless there is hardly any.
fn direction(a: P3) -> Option<P3> {
    (len(a) > 1e-12).then(|| unit(a))
}

/// Reactive limit: max(λ/2π, 0.62√(D³/λ)).
pub fn reactive_limit(d: f64) -> f64 {
    (1.0 / TAU).max(0.62 * (d * d * d).sqrt())
}

/// Fraunhofer distance 2D²/λ.
pub fn fraunhofer(d: f64) -> f64 {
    2.0 * d * d
}

/// Field region of a place at `r`, for an emitter of size `d`.
fn region(r: f64, d: f64) -> &'static str {
    if r < reactive_limit(d) {
        "reactive near field"
    } else if r < fraunhofer(d) {
        "radiating near field (Fresnel)"
    } else if TAU * r < 10.0 {
        "far field by 2D²/λ, but kr < 10"
    } else {
        "far field"
    }
}

/// Polarisation of a phasor vector.
#[derive(Clone, Copy, Debug)]
struct Polar {
    /// Major over minor; infinite if linear.
    ar: f64,
    /// Major axis from the reference direction, 0–90°.
    tilt_deg: f64,
    /// Turning about `k`: +1 right-hand, −1 left-hand, 0 if `k` lies in its plane.
    sense: f64,
}

impl Polar {
    fn of(v: &CVec3, k: P3, reference: P3) -> Self {
        let axes = ellipse(v);
        let (major, minor) = (len(axes.major), len(axes.minor));
        let ar = if minor > 1e-12 * major {
            major / minor
        } else {
            f64::INFINITY
        };
        let tilt = |u: P3| dot(u, reference).abs().min(1.0).acos().to_degrees();
        // IEEE: (Im×Re)·k > 0 is right-hand
        let axis = direction(cross(v.map(|c| c.im), v.map(|c| c.re)));
        Self {
            ar,
            tilt_deg: direction(axes.major).map_or(0.0, tilt),
            sense: axis.map_or(0.0, |axis| dot(axis, k)),
        }
    }

    /// Close to a wire E also turns in planes that hold `k`: neither right nor left.
    fn hand(&self) -> Option<&'static str> {
        match self.sense {
            s if s > 0.5 => Some("RH"),
            s if s < -0.5 => Some("LH"),
            _ => None,
        }
    }

    fn ar_db(&self) -> f64 {
        20.0 * self.ar.log10()
    }

    fn words(&self) -> String {
        let db = self.ar_db();
        let tilt = format!("tilt {}°", fmt::fixed(self.tilt_deg, 0));
        let hand = self.hand().map_or(String::new(), |h| format!(" {h}"));
        if db > 40.0 {
            format!("linear, AR > 40 dB, {tilt}")
        } else if db < 0.5 {
            format!("circular{hand}, AR {} dB", fmt::fixed(db, 2))
        } else {
            format!("elliptical{hand}, AR {} dB, {tilt}", fmt::fixed(db, 1))
        }
    }
}

/// Derived from E, ηH at one point.
#[derive(Clone, Copy, Debug)]
struct Analysis {
    e_mag: f64,
    h_mag: f64,
    /// |E|/|H| in ohms.
    z_ohm: f64,
    /// Angle between E and H, 0–90°.
    angle_eh_deg: f64,
    /// Angle of E×H*, 0–90°.
    phase_deg: f64,
    polar: Polar,
    /// Part across r̂ only.
    polar_t: Polar,
    /// η₀·<S> = ½Re{E×(ηH)*}.
    s: P3,
    /// <S> from r̂, degrees.
    off_radial_deg: f64,
}

impl Analysis {
    /// `rhat` outward, `axis` along the wire.
    fn new(e: &CVec3, h: &CVec3, rhat: P3, axis: P3) -> Self {
        let (e_mag, h_mag) = (magnitude(e), magnitude(h));
        let hc = h.map(|c| c.conj());
        // complex Poynting, times η₀
        let sc = [
            0.5 * (e[1] * hc[2] - e[2] * hc[1]),
            0.5 * (e[2] * hc[0] - e[0] * hc[2]),
            0.5 * (e[0] * hc[1] - e[1] * hc[0]),
        ];
        let (s, q) = (sc.map(|c| c.re), sc.map(|c| c.im));
        let eh: C64 = (0..3).map(|k| e[k] * hc[k]).sum();
        let angle_eh_deg = if e_mag * h_mag > 0.0 {
            (eh.norm() / (e_mag * h_mag)).min(1.0).acos().to_degrees()
        } else {
            0.0
        };
        let flow = direction(s);
        let off = |u: P3| dot(u, rhat).clamp(-1.0, 1.0).acos().to_degrees();
        // wire axis seen across the ray
        let reference = direction(across(axis, rhat)).unwrap_or([0.0, 0.0, 1.0]);
        let radial: C64 = (0..3).map(|k| e[k] * rhat[k]).sum();
        let e_t = [0, 1, 2].map(|k| e[k] - radial * rhat[k]);
        Self {
            e_mag,
            h_mag,
            z_ohm: ohms(e_mag, h_mag),
            angle_eh_deg,
            phase_deg: len(q).atan2(len(s)).to_degrees(),
            polar: Polar::of(e, flow.unwrap_or(rhat), reference),
            polar_t: Polar::of(&e_t, rhat, reference),
            s,
            off_radial_deg: flow.map_or(0.0, off),
        }
    }

    /// Without E or without H nothing flows, and there is no phase between them.
    fn is_still(&self) -> bool {
        self.e_mag.min(self.h_mag) <= 1e-9 * self.e_mag.max(self.h_mag)
    }
}

/// Wave impedance; infinite where H = 0.
fn ohms(e: f64, h: f64) -> f64 {
    if h > 0.0 {
        ETA0 * e / h
    } else {
        f64::INFINITY
    }
}

/// Far-field |E|·r toward unit `u`.
///
/// Far beyond 2D²/λ of the largest array, 7700 λ; the phase still has 7 digits there.
fn far_amp(src: &FieldSource, c: P3, u: P3) -> f64 {
    const R: f64 = 1e8;
    src.scalar(step(c, u, R)).norm() * R
}

/// Unit vector across the wire, beamward.
fn broadside(ctx: &LayerCtx) -> P3 {
    let axis = ctx.source.axis;
    direction(across(ctx.beam, axis))
        .or_else(|| direction(cross(axis, [0.0, 0.0, 1.0])))
        .or_else(|| direction(cross(axis, [1.0, 0.0, 0.0])))
        .unwrap_or([1.0, 0.0, 0.0])
}

/// Close to the middle element, from the emitter centre.
fn beside_wire(ctx: &LayerCtx) -> P3 {
    let from_centre = ctx
        .source
        .elements
        .iter()
        .map(|g| sub(g.centre, ctx.emitter));
    let middle = from_centre.min_by(|a, b| len(*a).total_cmp(&len(*b)));
    step(middle.unwrap_or_default(), broadside(ctx), 0.1)
}

/// One sample along the ray.
#[derive(Clone, Copy, Debug)]
struct Sample {
    r: f64,
    /// |E|·r over beam far value.
    er: f64,
    /// Wave impedance, ohms; infinite where H = 0, NaN if scalar.
    z: f64,
}

/// Cached reading at the probe.
#[derive(Clone, Copy, Debug)]
enum Reading {
    None,
    /// On a conductor: undefined.
    Wire,
    Scalar(C64),
    Vector {
        e: CVec3,
        h: CVec3,
        a: Analysis,
    },
}

/// Inset size in pixels.
const INSET: [f32; 2] = [262.0, 190.0];

pub struct Probe {
    /// From the emitter centre, wavelengths.
    offset: Option<P3>,
    inset: bool,
    // caches below
    /// Where it should be, if that is outside the box; from the emitter.
    held: Option<P3>,
    at: P3,
    centre: P3,
    r: f64,
    rhat: P3,
    reading: Reading,
    /// Far |E|·r of the beam, and toward the probe.
    beam_amp: f64,
    dir_amp: f64,
    profile: Vec<Sample>,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            offset: None,
            inset: true,
            held: None,
            at: [0.0; 3],
            centre: [0.0; 3],
            r: 0.0,
            rhat: [1.0, 0.0, 0.0],
            reading: Reading::None,
            beam_amp: 1.0,
            dir_amp: 1.0,
            profile: Vec::new(),
        }
    }
}

impl Probe {
    /// Where it is put; until it is moved, 1.5 λ out on the beam.
    fn offset(&self, ctx: &LayerCtx) -> P3 {
        self.offset.unwrap_or_else(|| scale(ctx.beam, 1.5))
    }

    fn build_profile(&mut self, ctx: &LayerCtx) {
        self.profile.clear();
        let end = exit_distance(self.centre, self.rhat, ctx.half);
        let start = 0.05;
        if end < 2.0 * start {
            return;
        }
        let n = if ctx.interacting { 48 } else { 120 };
        let (l0, l1) = (f64::ln(start), end.ln());
        for i in 0..n {
            let r = (l0 + (l1 - l0) * i as f64 / (n - 1) as f64).exp();
            let p = step(self.centre, self.rhat, r);
            if ctx.source.near_wire(p, 0.01) {
                continue;
            }
            let (e, z) = match ctx.source.eh(p) {
                Some([e, h]) => {
                    let (e, h) = (magnitude(&e), magnitude(&h));
                    (e, ohms(e, if h > 1e-9 * e { h } else { 0.0 }))
                }
                None => (ctx.source.scalar(p).norm(), f64::NAN),
            };
            let er = e * r / self.beam_amp;
            if er.is_finite() && er > 0.0 {
                self.profile.push(Sample { r, er, z });
            }
        }
    }

    fn polar_rows(a: &Analysis, rows: &mut Rows) {
        rows.push(("Polarisation", a.polar.words()));
        if a.polar.ar_db() <= 40.0 && a.polar.hand().is_none() {
            let of = if a.is_still() { "the ray" } else { "<S>" };
            rows.push(("", format!("turns in a plane with {of}, so no hand")));
        }
        let (full, across) = (a.polar.ar_db() > 40.0, a.polar_t.ar_db() > 40.0);
        if full != across {
            rows.push(("  across r̂ only", a.polar_t.words()));
        }
    }

    /// Readout rows for a vector field.
    fn vector_rows(&self, a: &Analysis, rows: &mut Rows) {
        let far = self.beam_amp / self.r.max(1e-9);
        let size = |x: f64| {
            let clean = if x > 1e-9 * far { x } else { 0.0 };
            format!("{} · {}", fmt::sig(clean, 3), db(x / far))
        };
        rows.push(("|E|", size(a.e_mag) + " re beam far field"));
        rows.push(("|η₀H|", size(a.h_mag)));
        let lean = if a.z_ohm > 1.05 * ETA0 {
            " · E-dominated"
        } else if a.z_ohm < 0.95 * ETA0 {
            " · H-dominated"
        } else {
            ""
        };
        let ohms = fmt::sig(a.z_ohm, 4);
        rows.push(("|E|/|H|", format!("{ohms} Ω (η₀ = 376.73){lean}")));
        if a.is_still() {
            let none = if a.h_mag < a.e_mag { "H" } else { "E" };
            rows.push(("E–H phase", format!("none: {none} = 0, no power flows")));
            Self::polar_rows(a, rows);
            rows.push(("η₀|<S>|", "0".into()));
            return;
        }
        let angle = fmt::fixed(a.angle_eh_deg, 1);
        rows.push(("E–H angle", format!("{angle}°")));
        let what = if a.phase_deg < 10.0 {
            "power flows"
        } else if a.phase_deg > 60.0 {
            "energy mostly sloshes"
        } else {
            "part flows, part sloshes"
        };
        let phase = fmt::fixed(a.phase_deg, 1);
        rows.push(("E–H phase", format!("{phase}° · {what}")));
        Self::polar_rows(a, rows);
        let (s, off) = (fmt::sig(len(a.s), 3), fmt::fixed(a.off_radial_deg, 1));
        rows.push(("η₀|<S>|", format!("{s} · {off}° off radial")));
        let sr2 = if self.dir_amp > 1e-3 * self.beam_amp {
            let far = 0.5 * self.dir_amp * self.dir_amp;
            let part = fmt::sig(len(a.s) * self.r * self.r / far, 3);
            format!("{part} × far value here")
        } else {
            "far-field null this way".into()
        };
        rows.push(("|<S>|·r²", sr2));
    }
}

fn db(x: f64) -> String {
    // below −180 dB is numerical dust
    if x > 1e-9 {
        format!("{} dB", fmt::fixed(20.0 * x.log10(), 1))
    } else {
        "−∞ dB".into()
    }
}

fn text(p: &Painter, at: Pos2, s: &str, size: f32, c: Color32, anchor: Align2) {
    p.text(at, anchor, s, FontId::proportional(size), c);
}

/// Short dashes between two points.
fn dashed(p: &Painter, a: Pos2, b: Pos2, c: Color32) {
    let n = ((b - a).length() / 5.0).max(1.0) as usize;
    for i in (0..n).step_by(2) {
        let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        p.line_segment([a + (b - a) * t0, a + (b - a) * t1], Stroke::new(1.0, c));
    }
}

/// Grow a range to at least `span`.
fn pad_range(lo: f64, hi: f64, span: f64) -> (f64, f64) {
    let (lo, hi) = if lo.is_finite() && hi.is_finite() && hi >= lo {
        (lo, hi)
    } else {
        (0.0, span)
    };
    let pad = (0.5 * (span - (hi - lo))).max(0.0);
    let pad = if pad > 0.0 { pad } else { 0.05 * (hi - lo) };
    (lo - pad, hi + pad)
}

/// One of the plots in the inset, with log x.
struct Axes<'a> {
    p: &'a Painter,
    pal: &'a Palette,
    rect: Rect,
    /// Nearest and farthest sample, λ.
    ends: (f64, f64),
    y: (f64, f64),
}

impl Axes<'_> {
    fn x(&self, r: f64) -> f32 {
        let (a, b) = (self.ends.0.log10(), self.ends.1.log10());
        let t = ((r.log10() - a) / (b - a)).clamp(0.0, 1.0) as f32;
        self.rect.left() + t * self.rect.width()
    }

    fn pos(&self, r: f64, y: f64) -> Pos2 {
        let (lo, hi) = self.y;
        let t = ((y - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
        pos2(self.x(r), self.rect.bottom() - t * self.rect.height())
    }

    fn level(&self, y: f64) -> f32 {
        self.pos(self.ends.0, y).y
    }

    /// The numbers at both ends of the y axis, but not within `crowd` of `near`.
    fn y_ends(&self, near: f32, crowd: f32, words: impl Fn(f64) -> String) {
        let ends = [
            (self.y.1, Align2::RIGHT_TOP),
            (self.y.0, Align2::RIGHT_BOTTOM),
        ];
        for (y, a) in ends {
            let at = pos2(self.rect.left() - 3.0, self.level(y));
            if (at.y - near).abs() > crowd {
                text(self.p, at, &words(y), 9.0, self.pal.weak, a);
            }
        }
    }

    /// Curve name away from its far end.
    fn name(&self, end_high: bool, s: &str, c: Color32) {
        let (y, a) = if end_high {
            (self.rect.bottom() - 1.0, Align2::RIGHT_BOTTOM)
        } else {
            (self.rect.top() + 1.0, Align2::RIGHT_TOP)
        };
        text(self.p, pos2(self.rect.right() - 2.0, y), s, 10.0, c, a);
    }
}

impl Probe {
    /// Inset: |E|·r and |E|/|H| along the ray.
    fn paint_inset(&self, p: &Painter, vp: Rect, pal: &Palette, size_wl: f64) {
        let [first, .., last] = &self.profile[..] else {
            return;
        };
        // narrow views: inset would hide the scene
        if self.profile.len() < 4 || vp.width() < 430.0 || vp.height() < 380.0 {
            return;
        }
        let ends = (first.r, last.r);
        let outer = inset_place(vp);
        let back = if pal.dark {
            Color32::from_rgb(16, 18, 24)
        } else {
            Color32::from_rgb(250, 250, 248)
        };
        let edge = Stroke::new(1.0, Palette::fade(pal.frame, 0.7));
        p.rect_filled(outer, 5.0, back);
        p.rect_stroke(outer, 5.0, edge, StrokeKind::Inside);
        let vector = self.profile.iter().any(|s| !s.z.is_nan());
        let whole = Rect::from_min_max(outer.min + vec2(34.0, 22.0), outer.max - vec2(9.0, 17.0));
        let mid = whole.center().y;
        let upper = if vector {
            whole.with_max_y(mid - 5.0)
        } else {
            whole
        };
        let lower = vector.then(|| whole.with_min_y(mid + 7.0));
        // the probe's name goes above the plot, the title where that leaves room
        let part = (self.r / ends.0).log10() / (ends.1 / ends.0).log10();
        let (at, a) = if (0.0..0.5).contains(&part) {
            (outer.right_top() + vec2(-7.0, 5.0), Align2::RIGHT_TOP)
        } else {
            (outer.left_top() + vec2(7.0, 5.0), Align2::LEFT_TOP)
        };
        text(p, at, "along the ray", 10.5, pal.weak, a);

        // top: |E|·r in dB re beam
        let dbs: Vec<f64> = self.profile.iter().map(|s| 20.0 * s.er.log10()).collect();
        let hi = dbs.iter().copied().fold(f64::MIN, f64::max).min(60.0);
        let lo = dbs.iter().copied().fold(f64::MAX, f64::min).max(hi - 60.0);
        let level = Axes {
            p,
            pal,
            rect: upper,
            ends,
            y: pad_range(lo, hi, 20.0),
        };
        paint_distances(&level, lower, size_wl);
        self.paint_level(&level, &dbs, vector);
        if let Some(rect) = lower {
            self.paint_impedance(p, pal, rect, ends);
        }
        // probe marker
        if self.r >= ends.0 && self.r <= ends.1 {
            let x = level.x(self.r);
            let line = [pos2(x, whole.top()), pos2(x, whole.bottom())];
            p.line_segment(line, Stroke::new(1.4, pal.mark));
            let at = pos2(x, whole.top() - 2.0);
            text(p, at, "probe", 9.5, pal.mark, Align2::CENTER_BOTTOM);
        }
    }

    /// The field times r, with the slopes it should have.
    fn paint_level(&self, plot: &Axes, dbs: &[f64], vector: bool) {
        let (p, pal, rect, (lo, hi)) = (plot.p, plot.pal, plot.rect, plot.y);
        plot.y_ends(f32::INFINITY, 0.0, |y| fmt::fixed(y, 0));
        let at = pos2(rect.left() - 3.0, rect.center().y);
        text(p, at, "dB", 9.0, pal.weak, Align2::RIGHT_CENTER);
        if lo < 0.0 && hi > 0.0 {
            let grid = Stroke::new(1.0, Palette::fade(pal.frame, 0.35));
            let y = plot.level(0.0);
            p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], grid);
        }
        let samples = self.profile.iter().zip(dbs);
        let pts = samples.map(|(s, db)| plot.pos(s.r, *db)).collect();
        p.add(Shape::line(pts, Stroke::new(1.6, pal.e)));
        let high = *dbs.last().unwrap_or(&0.0) > 0.5 * (lo + hi);
        plot.name(high, if vector { "|E|·r" } else { "|ψ|·r" }, pal.e);
        if !vector {
            return;
        }
        // slope guides: |E| ∝ 1/r³, 1/r², 1/r
        for (from, to, slope, name) in [
            (0.05, 0.09f64, -40.0, "1/r³"),
            (0.25, 0.5, -20.0, "1/r²"),
            (2.0, 6.0, 0.0, "1/r"),
        ] {
            let to = to.min(plot.ends.1);
            let mut samples = self.profile.iter().zip(dbs);
            let Some((start, db)) = samples.find(|(s, _)| s.r >= from) else {
                continue;
            };
            let r0 = start.r;
            if to < 1.6 * r0 {
                continue;
            }
            // above the curve, or below it where the frame ends
            let above = db + 0.12 * (hi - lo);
            let fits = plot.pos(r0, above).y - 11.0 > rect.top();
            let (base, side) = match fits {
                true => (above, Align2::LEFT_BOTTOM),
                false => (db - 0.2 * (hi - lo), Align2::RIGHT_TOP),
            };
            let end = base + slope * (to / r0).log10();
            let (pa, pb) = (plot.pos(r0, base), plot.pos(to, end));
            p.line_segment([pa, pb], Stroke::new(1.0, pal.weak));
            let at = if fits { pa } else { pa.lerp(pb, 0.5) };
            text(p, at, name, 9.0, pal.weak, side);
        }
    }

    /// The wave impedance, log scale.
    fn paint_impedance(&self, p: &Painter, pal: &Palette, rect: Rect, ends: (f64, f64)) {
        let shown = |s: &Sample| s.z.is_finite() && s.z > 0.0;
        let zs = self.profile.iter().filter(|s| shown(s)).map(|s| s.z);
        let (lo, hi) = zs.fold((ETA0, ETA0), |(a, b), z| (a.min(z), b.max(z)));
        let plot = Axes {
            p,
            pal,
            rect,
            ends,
            y: pad_range(lo.max(1.0).log10(), hi.min(1e5).log10(), 0.6),
        };
        let free = plot.level(ETA0.log10());
        let line = [pos2(rect.left(), free), pos2(rect.right(), free)];
        dashed(p, line[0], line[1], pal.weak);
        let at = pos2(rect.left() - 3.0, free);
        text(p, at, "η₀", 9.5, pal.weak, Align2::RIGHT_CENTER);
        plot.y_ends(free, 17.0, |y| {
            fmt::automatic(|| fmt::sig(10f64.powf(y), 2))
        });
        // gaps where H = 0
        for run in self.profile.split(|s| !shown(s)).filter(|r| !r.is_empty()) {
            let pts = run.iter().map(|s| plot.pos(s.r, s.z.log10())).collect();
            p.add(Shape::line(pts, Stroke::new(1.6, pal.h)));
        }
        if self.profile.iter().all(|s| s.z.is_infinite()) {
            let words = "no H along this ray";
            text(p, rect.center(), words, 9.5, pal.h, Align2::CENTER_CENTER);
        }
        plot.name(free < rect.center().y, "|E|/|H|, Ω", pal.h);
    }
}

/// Decades of the distance, and where the reactive field ends, in both plots.
fn paint_distances(plot: &Axes, lower: Option<Rect>, size_wl: f64) {
    let (p, pal, (first, last)) = (plot.p, plot.pal, plot.ends);
    let bottom = lower.unwrap_or(plot.rect).bottom();
    let lines = |x: f32| {
        let plots = [Some(plot.rect), lower].into_iter().flatten();
        plots.map(move |q| [pos2(x, q.top()), pos2(x, q.bottom())])
    };
    for dec in [0.1, 1.0, 10.0]
        .into_iter()
        .filter(|d| (first..=last).contains(d))
    {
        let x = plot.x(dec);
        for line in lines(x) {
            p.line_segment(line, Stroke::new(1.0, Palette::fade(pal.frame, 0.35)));
        }
        let s = format!("{} λ", fmt::automatic(|| fmt::sig(dec, 1)));
        let at = pos2(x, bottom + 2.0);
        text(p, at, &s, 9.5, pal.weak, Align2::CENTER_TOP);
    }
    let limit = reactive_limit(size_wl);
    if limit > first && limit < last {
        let x = plot.x(limit);
        for [a, b] in lines(x) {
            dashed(p, a, b, Palette::fade(pal.bwd, 0.7));
        }
        let s = if size_wl < 0.2 { "λ/2π" } else { "reactive" };
        // the curve climbs: free corner differs
        let (y, a) = if limit < 1.0 {
            (plot.rect.top() + 1.0, Align2::RIGHT_TOP)
        } else {
            (plot.rect.bottom() - 13.0, Align2::RIGHT_BOTTOM)
        };
        text(p, pos2(x - 2.0, y), s, 9.0, pal.bwd, a);
    }
}

/// Where the inset goes in the view.
fn inset_place(vp: Rect) -> Rect {
    let w = (0.42 * vp.width())
        .clamp(200.0, INSET[0])
        .min(vp.width() - 20.0);
    let h = (0.3 * vp.height()).clamp(150.0, INSET[1]);
    // lift above the gizmo if narrow
    let lift = if vp.left() + 10.0 + w > vp.right() - 92.0 {
        98.0
    } else {
        36.0
    };
    Rect::from_min_size(vp.left_bottom() + vec2(10.0, -lift - h), vec2(w, h))
}

impl Probe {
    fn draw_items(&self, scene: &mut Scene, ctx: &LayerCtx, t: f64) {
        let pal = &ctx.pal;
        let p = V3::from_f64(self.at);
        let c = V3::from_f64(self.centre);
        let halo = Some(Palette::fade(pal.bg, 0.75));
        seg_line(scene, c, p, 0.2, 1.3, Palette::fade(pal.mark, 0.8));
        if self.r > 0.15 {
            let text = format!("r = {} λ", fmt::fixed(self.r, 2));
            let mid = c.lerp(p, 0.5);
            scene.label_ex(mid, text, 11.0, pal.mark, Align2::LEFT_BOTTOM, halo, true);
        }
        scene.point(p, 9.0, Palette::fade(pal.mark, 0.25));
        sphere(scene, p, (0.006 * ctx.half).max(0.03) as f32, pal.mark);
        let Reading::Vector { e, h, a } = &self.reading else {
            return;
        };
        let peak = len(ellipse(e).major).max(len(ellipse(h).major));
        if peak <= 0.0 {
            return;
        }
        // of the longest arrow, λ
        let size = (0.3 * ctx.half).clamp(0.8, 2.0);
        let tip = |v: P3| V3::from_f64(step(self.at, v, size / peak));
        let width = (0.022 * size) as f32;
        // E ellipse over one period
        let pts: Vec<V3> = (0..=48)
            .map(|i| tip(instant(e, TAU * i as f64 / 48.0)))
            .collect();
        scene.polyline(&pts, 1.4, Palette::fade(pal.e, 0.75));
        let mid = Align2::CENTER_CENTER;
        for (v, col, name) in [(e, pal.e, "E"), (h, pal.h, "η₀H")] {
            let now = instant(v, TAU * t);
            let part = len(now) / peak;
            if part * size > 0.02 {
                arrow(scene, p, tip(now), width, col);
                let at = tip(scale(now, 1.0 + 0.12 / part));
                scene.label_ex(at, name.into(), 12.0, col, mid, halo, true);
            }
        }
        if let Some(u) = direction(a.s) {
            let at = |far: f64| V3::from_f64(step(self.at, u, far));
            arrow(scene, p, at(0.85 * size), 1.3 * width, pal.fwd);
            let at = at(0.85 * size + 0.18);
            scene.label_ex(at, "<S>".into(), 12.0, pal.fwd, mid, halo, true);
        }
    }

    /// What to say if a box of ±`half` holds back a probe that was put somewhere.
    pub fn trouble(&self, emitter: P3, half: f64) -> Option<String> {
        let off = self.offset?;
        let out = step(emitter, off, 1.0)
            .iter()
            .any(|x| x.abs() > half + 1e-9);
        out.then(|| {
            format!(
                "The probe is held at the wall: {} λ from the emitter is outside the box of ±{} λ. \
                 Raise box_half_wl to reach it.",
                place(off),
                fmt::fixed(half, 1)
            )
        })
    }
}

/// Three coordinates, as they are typed.
fn place(p: P3) -> String {
    format!("[{}]", p.map(|x| short(x, 3)).join(", "))
}

impl Layer for Probe {
    fn name(&self) -> &'static str {
        "Probe"
    }

    fn key(&self) -> &'static str {
        "probe"
    }

    fn settings(&self, s: &mut Fields) -> Box<dyn Layer> {
        // 1.5 λ out on the beam, until it is moved
        let place = Or("beam", Each(Num(OFFSET_WL, "wavelengths")));
        Box::new(Self {
            offset: s.get("offset_wl", self.offset, place),
            inset: s.get("inset", self.inset, Flag),
            ..Self::default()
        })
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &LayerCtx) -> bool {
        let small = |s: &str| egui::RichText::new(s).weak().small();
        ui.label(small(
            "E, η₀H and mean power flow <S> at one point; numbers in the Readout.",
        ));
        let before = self.offset(ctx);
        let mut off = before;
        let h = 2.0 * ctx.half;
        for (x, name) in off.iter_mut().zip(["Δx", "Δy", "Δz"]) {
            line(ui, name, x, -h..=h, "λ", 2)
                .inner
                .on_hover_text("From the emitter centre");
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Beam, 3 λ")
                .on_hover_text("On the main beam, 3 λ out")
                .clicked()
            {
                off = scale(ctx.beam, 3.0);
            }
            if ui
                .button("Next to wire")
                .on_hover_text("0.1 λ beside the middle element")
                .clicked()
            {
                off = beside_wire(ctx);
            }
            if ui
                .button("1 λ broadside")
                .on_hover_text("1 λ out, across the wire")
                .clicked()
            {
                off = broadside(ctx);
            }
        });
        ui.checkbox(&mut self.inset, "Inset: along the ray")
            .on_hover_text("|E|·r and |E|/|H| from the emitter out; needs a wide view");
        if !ctx.source.has_vectors() {
            ui.label(small("Isotropic: scalar wave only, no E or H vectors."));
        }
        // untouched, it keeps following the beam
        if off != before {
            self.offset = Some(off);
        }
        off != before
    }

    fn rebuild(&mut self, ctx: &LayerCtx) {
        let (src, c) = (&ctx.source, ctx.emitter);
        let off = self.offset(ctx);
        let want = step(c, off, 1.0);
        let p = want.map(|x| x.clamp(-ctx.half, ctx.half));
        self.held = (len(sub(want, p)) > 1e-9).then_some(off);
        (self.at, self.centre) = (p, c);
        let d = sub(p, c);
        self.r = len(d);
        self.rhat = direction(d).unwrap_or(ctx.beam);
        self.beam_amp = far_amp(src, c, ctx.beam).max(1e-30);
        self.dir_amp = far_amp(src, c, self.rhat);
        self.reading = match src.eh(p) {
            _ if src.near_wire(p, 0.01) => Reading::Wire,
            Some([e, h]) => {
                let a = Analysis::new(&e, &h, self.rhat, src.axis);
                Reading::Vector { e, h, a }
            }
            None => Reading::Scalar(src.scalar(p)),
        };
        self.build_profile(ctx);
    }

    fn overlay(&self, painter: &Painter, ctx: &LayerCtx) {
        if self.inset && !matches!(self.reading, Reading::None) {
            let view = ctx.camera.viewport();
            self.paint_inset(painter, view, &ctx.pal, ctx.size_wl);
        }
    }

    fn draw(&self, scene: &mut Scene, ctx: &LayerCtx, t: f64) {
        if matches!(self.reading, Reading::None) {
            return;
        }
        // win ties with slices through the probe
        let bias = scene.depth_bias;
        scene.depth_bias = bias + 0.25;
        self.draw_items(scene, ctx, t);
        scene.depth_bias = bias;
    }

    fn readout(&self, ctx: &LayerCtx) -> Rows {
        let mut rows = Rows::new();
        if matches!(self.reading, Reading::None) {
            return rows;
        }
        let (r, kr) = (fmt::fixed(self.r, 3), fmt::fixed(TAU * self.r, 2));
        let metres = fmt::metres(self.r * ctx.wavelength_m);
        rows.push(("Probe r", format!("{r} λ = {metres} · kr = {kr}")));
        if let Some(off) = self.held {
            rows.push(("Probe", "held at the wall of the box".into()));
            rows.push(("", format!("asked for {} λ", place(off))));
        }
        rows.push(("Probe region", region(self.r, ctx.size_wl).into()));
        match &self.reading {
            Reading::None => {}
            Reading::Wire => rows.push(("Probe", "on a conductor: field undefined".into())),
            Reading::Scalar(psi) => {
                rows.push(("|ψ|", fmt::sig(psi.norm(), 4)));
                let angle = fmt::fixed(psi.arg().to_degrees(), 1);
                rows.push(("∠ψ", format!("{angle}°")));
                rows.push(("|ψ|·r", fmt::sig(psi.norm() * self.r, 4)));
                let why = "isotropic: scalar model, so no E, H, S";
                rows.push(("No vectors", why.into()));
            }
            Reading::Vector { a, .. } => self.vector_rows(a, &mut rows),
        }
        rows.push(("Probe units", "far field: |E|·r = F(θ), r in λ".into()));
        rows
    }

    fn caption(&self) -> Option<String> {
        match &self.reading {
            Reading::Vector { a, .. } => {
                Some(format!("probe |E|/|H| = {} Ω", fmt::fixed(a.z_ohm, 0)))
            }
            Reading::Scalar(_) => Some(format!("probe r = {} λ", fmt::fixed(self.r, 2))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ctx_for;
    use super::*;
    use crate::presets::row;
    use rf_core::{Antenna, Element};

    fn source(element: Element) -> FieldSource {
        FieldSource::new(&Antenna::single(element), &Default::default())
    }

    fn at(src: &FieldSource, p: P3) -> Analysis {
        let [e, h] = src.eh(p).unwrap();
        Analysis::new(&e, &h, unit(p), src.axis)
    }

    #[test]
    fn hertzian_kr_one_is_eta_over_root2() {
        let src = source(Element::Hertzian);
        let a = at(&src, [1.0 / TAU, 0.0, 0.0]);
        let want = ETA0 / 2f64.sqrt();
        assert!((a.z_ohm - want).abs() < 1e-6 * want, "{}", a.z_ohm);
        assert!((want - 266.4).abs() < 0.05);
        // E leads H by 45° there
        assert!((a.phase_deg - 45.0).abs() < 1e-6, "{}", a.phase_deg);
        assert!((a.angle_eh_deg - 90.0).abs() < 1e-6);
    }

    #[test]
    fn hertzian_far_field_is_plane_wave() {
        let src = source(Element::Hertzian);
        let t = 60f64.to_radians();
        let r = 200.0;
        let p = [r * t.sin(), 0.0, r * t.cos()];
        let a = at(&src, p);
        assert!((a.z_ohm - ETA0).abs() < 1e-3 * ETA0, "{}", a.z_ohm);
        assert!((a.angle_eh_deg - 90.0).abs() < 0.1);
        assert!(a.off_radial_deg < 0.1, "E×H outward");
        assert!(a.phase_deg < 0.5);
        assert!(a.polar.ar_db() > 40.0, "linear far out");
        let [e, _] = src.eh(p).unwrap();
        let radial = (0..3).map(|k| e[k] * unit(p)[k]).sum::<C64>();
        assert!(radial.norm() < 1e-2 * magnitude(&e), "E ⟂ r̂");
    }

    #[test]
    fn reactive_field_sloshes_and_is_e_dominated() {
        let src = source(Element::Hertzian);
        let a = at(&src, [0.1 / TAU, 0.0, 0.0]);
        assert!(a.phase_deg > 89.0, "{}", a.phase_deg);
        assert!(a.z_ohm > 5.0 * ETA0);
        // off broadside: E_r, E_θ in quadrature
        let b = at(&src, [0.15, 0.0, 0.15]);
        assert!(b.polar.ar_db() < 40.0, "elliptical near field");
    }

    #[test]
    fn half_wave_far_field_linear() {
        let src = source(Element::Dipole { len_wl: 0.5 });
        for th in [20f64, 50.0, 90.0, 130.0] {
            let t = th.to_radians();
            let a = at(&src, [80.0 * t.sin(), 30.0 * t.sin(), 80.0 * t.cos()]);
            assert!(a.polar_t.ar_db() > 40.0, "{th}");
            assert!(a.polar_t.tilt_deg < 0.5, "E along θ̂ at {th}");
        }
    }

    #[test]
    fn circular_sense_follows_ieee() {
        let one = C64::new(1.0, 0.0);
        let j = C64::new(0.0, 1.0);
        let z = C64::new(0.0, 0.0);
        // x̂ − jŷ toward +z: right-hand
        let p = Polar::of(&[one, -j, z], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert!(p.ar < 1.0001 && p.sense > 0.0);
        let p = Polar::of(&[one, j, z], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert!(p.sense < 0.0);
        let p = Polar::of(&[one * 2.0, j, z], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        assert!((p.ar - 2.0).abs() < 1e-9 && (p.tilt_deg - 90.0).abs() < 1e-9);
    }

    fn built(ant: Antenna, half: f64, offset: P3) -> (Probe, Rows) {
        let ctx = ctx_for(ant, half);
        let mut p = Probe {
            offset: Some(offset),
            ..Default::default()
        };
        p.rebuild(&ctx);
        let rows = p.readout(&ctx);
        (p, rows)
    }

    fn of<'a>(rows: &'a Rows, name: &str) -> &'a str {
        rows.iter().find(|r| r.0 == name).map_or("", |r| &r.1)
    }

    /// Beside its axis a short wire turns E in the plane of the ray: H stands across, so <S>
    /// lies in that plane too.
    #[test]
    fn e_that_turns_in_the_plane_of_the_flow_has_no_hand() {
        let (_, rows) = built(Antenna::single(Element::Hertzian), 4.0, [0.311, 0.0, 1.0]);
        let polar = of(&rows, "Polarisation");
        assert!(polar.starts_with("circular, AR"), "{polar}");
        assert!(rows.iter().any(|r| r.1.contains("no hand")), "{rows:?}");
        assert!(rows
            .iter()
            .all(|r| !r.1.contains("RH") && !r.1.contains("LH")));
    }

    #[test]
    fn nothing_flows_along_the_axis_of_a_wire() {
        for element in [Element::Hertzian, Element::Dipole { len_wl: 0.5 }] {
            let (p, rows) = built(Antenna::single(element), 4.0, [0.0, 0.0, 1.2]);
            assert!(
                of(&rows, "E–H phase").contains("no power flows"),
                "{rows:?}"
            );
            assert_eq!(of(&rows, "η₀|<S>|"), "0");
            assert_eq!(of(&rows, "E–H angle"), "");
            // still the plot of |E|, not of a scalar wave
            assert!(p.profile.iter().all(|s| s.z.is_infinite()));
            let words = plot_words(&p, 0.0);
            assert!(words.iter().any(|w| w.0 == "|E|·r"), "{words:?}");
            assert!(words.iter().any(|w| w.0.contains("no H")), "{words:?}");
        }
        let (_, rows) = built(Antenna::single(Element::Hertzian), 4.0, [1.2, 0.0, 0.0]);
        assert!(of(&rows, "E–H phase").contains("power flows"));
        assert!(!of(&rows, "E–H phase").contains("no power"));
    }

    #[test]
    fn a_probe_beyond_the_box_says_so() {
        let ant = Antenna::single(Element::Dipole { len_wl: 0.5 });
        let (p, rows) = built(ant, 4.0, [0.0, -20.0, 0.5]);
        assert_eq!(p.at, [0.0, -4.0, 0.5]);
        assert!(of(&rows, "Probe").contains("held at the wall"));
        assert!(
            rows.iter().any(|r| r.1 == "asked for [0, −20, 0.5] λ"),
            "{rows:?}"
        );
        let text = p.trouble([0.0; 3], 4.0).unwrap();
        assert!(
            text.contains("[0, −20, 0.5] λ") && text.contains("±4.0 λ"),
            "{text}"
        );
        assert_eq!(p.trouble([0.0; 3], 20.0), None);
        // the box may as well move away from under it
        let (p, rows) = built(ant, 4.0, [0.0, -4.0, 0.0]);
        assert_eq!((of(&rows, "Probe"), p.held), ("", None));
        assert_eq!(p.trouble([0.0; 3], 4.0), None);
        assert!(p.trouble([0.0, -1.0, 0.0], 4.0).is_some());
    }

    /// Words of the plot along the ray, with their places.
    fn plot_words(p: &Probe, size_wl: f64) -> Vec<(String, Rect)> {
        let egui = egui::Context::default();
        let view = Rect::from_min_size(Pos2::ZERO, vec2(667.0, 444.0));
        let input = egui::RawInput {
            screen_rect: Some(view),
            ..Default::default()
        };
        let out = egui.run_ui(input, |ui| {
            p.paint_inset(ui.painter(), view, &Palette::new(true), size_wl);
        });
        let shapes = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        });
        let words = shapes.collect();
        out.drop_without_applying_deltas();
        words
    }

    #[test]
    fn the_words_of_the_plot_keep_apart() {
        for element in [
            Element::Hertzian,
            Element::Dipole { len_wl: 0.5 },
            Element::Dipole { len_wl: 1.5 },
        ] {
            for (n, half) in [(1, 1.0), (1, 4.0), (12, 8.0)] {
                let mut ant = row(n, 0.5, 0.0);
                ant.element = element;
                let size_wl = ctx_for(ant, half).size_wl;
                for r in [0.07, 0.1, 0.159, 0.3, 0.6, 1.0, 3.0, 7.0] {
                    for u in [[0.0, -1.0, 0.0], [0.6, 0.0, 0.8]] {
                        let (p, _) = built(ant, half, scale(u, r));
                        let words = plot_words(&p, size_wl);
                        let frame = Rect::from_min_size(Pos2::ZERO, vec2(667.0, 444.0));
                        for (i, (a, q)) in words.iter().enumerate() {
                            assert!(frame.contains_rect(*q), "{a}");
                            for (b, w) in &words[i + 1..] {
                                let clear = !q.shrink(0.5).intersects(w.shrink(0.5));
                                assert!(clear, "{element:?} ×{n} at {r} {u:?}: {a} on {b}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn regions_by_size() {
        // Hertzian: D = 0
        assert_eq!(region(0.1, 0.0), "reactive near field");
        assert!(region(0.2, 0.0).ends_with("but kr < 10"));
        // 8 half-wave array: D ≈ 3.54 λ, limits 4.12 and 25 λ
        let d = 3.5f64.hypot(0.5);
        assert_eq!(region(4.1, d), "reactive near field");
        assert_eq!(region(4.2, d), "radiating near field (Fresnel)");
        assert_eq!(region(24.9, d), "radiating near field (Fresnel)");
        assert_eq!(region(25.1, d), "far field");
    }

    /// 62 λ long, 2D²/λ = 7688 λ: |E|·r = F(θ)·sin(Nψ/2)/(N sin ψ/2), ψ = kd·cos γ.
    #[test]
    fn far_value_of_the_longest_array() {
        let src = FieldSource::new(&row(32, 2.0, 0.0), &Default::default());
        let u = unit([0.5, 1.0, 0.5]);
        // cos γ = cos θ = 1/√6: ψ = 293.94°, |AF| = 0.02242, F = 0.8777
        let c = 1.0 / 6f64.sqrt();
        let half = TAU * c;
        let af = (32.0 * half).sin() / (32.0 * half.sin());
        let f = (0.25 * TAU * c).cos() / (1.0 - c * c).sqrt();
        let got = far_amp(&src, [0.0; 3], u);
        assert!((got / (af * f).abs() - 1.0).abs() < 1e-3, "{got}");
    }

    #[test]
    fn an_unmoved_probe_follows_the_beam() {
        let mut p = Probe::default();
        for beam in [[1.0, 0.0, 0.0], [0.0, 0.6, 0.8]] {
            let ctx = LayerCtx {
                beam,
                ..ctx_for(row(1, 0.5, 0.0), 4.0)
            };
            p.rebuild(&ctx);
            assert!((p.r - 1.5).abs() < 1e-9 && dot(p.rhat, beam) > 0.999_999);
        }
    }

    #[test]
    fn rebuild_readout_and_isotropic() {
        let ctx = ctx_for(Antenna::single(Element::Dipole { len_wl: 0.5 }), 4.0);
        let mut p = Probe::default();
        p.rebuild(&ctx);
        assert!(p.profile.len() > 100);
        assert_ne!(of(&p.readout(&ctx), "|E|/|H|"), "");
        // far along the ray: Z → η₀
        let last = p.profile.last().unwrap();
        assert!((last.z - ETA0).abs() < 0.05 * ETA0, "{}", last.z);
        let mut scene = Scene::new(ctx.camera);
        p.draw(&mut scene, &ctx, 0.2);
        assert!(!scene.is_empty());

        let ctx = ctx_for(Antenna::single(Element::Isotropic), 4.0);
        p.rebuild(&ctx);
        let rows = p.readout(&ctx);
        assert_eq!((of(&rows, "|E|/|H|"), of(&rows, "|ψ|·r")), ("", "1.000"));
    }

    #[test]
    fn next_to_the_wire_and_on_it() {
        let ctx = ctx_for(Antenna::single(Element::Dipole { len_wl: 0.5 }), 4.0);
        let beside = beside_wire(&ctx);
        assert!((len(beside) - 0.1).abs() < 1e-9);
        let mut p = Probe {
            offset: Some(beside),
            ..Default::default()
        };
        p.rebuild(&ctx);
        let Reading::Vector { a, .. } = p.reading else {
            panic!("vector expected")
        };
        assert!(a.z_ohm < ETA0, "H-dominated: {}", a.z_ohm);
        // inside the wire: no numbers
        p.offset = Some([0.0, 0.0, 0.1]);
        p.rebuild(&ctx);
        assert!(matches!(p.reading, Reading::Wire));
    }
}
