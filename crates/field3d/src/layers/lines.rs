//! Lines of the electric field, as Hertz drew them in 1889.
//!
//! An emitter that looks the same from every side has H in circles round its axis. Then E follows
//! the level lines of ρ·Hφ, a quarter period late, for Maxwell says ∇×H = ε ∂E/∂t.

use egui::{RichText, Ui};
use lab_ui::knobs::Slider;
use lab_ui::scene3d::{Scene, V3};
use lab_ui::settings::{Fields, Num};
use lab_ui::theme::mix;
use lab_ui::Palette;
use rf_core::C64;
use std::f64::consts::{PI, TAU};
use std::ops::RangeInclusive;

use super::flow::smooth;
use super::{Layer, LayerCtx, Rows};

const LOOPS: RangeInclusive<usize> = 2..=16;
const PLANES: RangeInclusive<usize> = 1..=12;

/// Closest to the middle that lines go, wavelengths.
const NEAREST: f64 = 0.02;
/// Radii per wavelength.
const RADII: f64 = 60.0;
/// Angles from the upper end of the axis to the lower.
const ANGLES: usize = 360;
/// Close to a short dipole there is no end of lines: how far above the outer ones they go.
const HIGHEST: f32 = 3.0;
/// Points of a line that the scene sorts as one.
const PIECE: usize = 9;

/// Distance from the axis and height, wavelengths from the middle.
type Spot = [f32; 2];

pub struct Lines {
    /// Between two moments without field.
    loops: usize,
    planes: usize,
    flux: Flux,
    /// Lines at the time of `drawn`, in the direction of E.
    lines: Vec<Vec<Spot>>,
    drawn: Option<f64>,
}

impl Default for Lines {
    fn default() -> Self {
        Self {
            loops: 6,
            planes: 1,
            flux: Flux::default(),
            lines: Vec::new(),
            drawn: None,
        }
    }
}

/// ρ·Hφ on a half plane, by distance and angle from the middle.
#[derive(Default)]
struct Flux {
    radii: Vec<f32>,
    /// Sine and cosine of every angle.
    angles: Vec<[f32; 2]>,
    /// Phasors, one radius after another, 1 far out.
    at: Vec<[f32; 2]>,
    /// Values at one moment.
    now: Vec<f32>,
    /// By edge: the last line that crossed it.
    used: Vec<u32>,
}

/// From a point of the grid outward if even, to the next angle if odd.
type Edge = usize;

impl Flux {
    fn new(ctx: &LayerCtx) -> Self {
        let src = &ctx.source;
        if !src.is_round() {
            return Self::default();
        }
        let steps = ((ctx.half - NEAREST) * RADII).ceil();
        let radius = |i: usize| NEAREST + (ctx.half - NEAREST) * i as f64 / steps;
        let radii: Vec<f64> = (0..=steps as usize).map(radius).collect();
        let angles: Vec<[f64; 2]> = (0..=ANGLES)
            .map(|j| (PI * j as f64 / ANGLES as f64).sin_cos().into())
            .collect();
        let mut at = Vec::with_capacity(radii.len() * angles.len());
        for r in &radii {
            // E lags by a quarter period
            at.extend(angles.iter().map(|[s, c]| src.flux(r * s, r * c) * -C64::I));
        }
        ctx.spend(at.len());
        let outer = &at[at.len() * 3 / 4..];
        let most = outer.iter().map(|x| x.norm()).fold(1e-300, f64::max);
        Self {
            radii: radii.iter().map(|r| *r as f32).collect(),
            angles: angles.iter().map(|a| a.map(|x| x as f32)).collect(),
            now: vec![0.0; at.len()],
            used: vec![0; 2 * at.len()],
            at: at
                .iter()
                .map(|x| [(x.re / most) as f32, (x.im / most) as f32])
                .collect(),
        }
    }

    /// The lines at time `t` in periods, `loops` levels on either side of zero.
    fn lines(&mut self, t: f64, loops: usize) -> Vec<Vec<Spot>> {
        let (s, c) = (TAU * t.rem_euclid(1.0)).sin_cos();
        let (s, c) = (s as f32, c as f32);
        for (now, [re, im]) in self.now.iter_mut().zip(&self.at) {
            *now = re * c - im * s;
        }
        // level k is at (k + ½) / loops: never zero, which also holds all along the axis
        let count = (HIGHEST * loops as f32) as isize;
        let mut crossed: Vec<Vec<Edge>> = vec![Vec::new(); 2 * count as usize];
        for edge in 0..self.used.len() {
            let Some([a, b]) = self.ends(edge) else {
                continue;
            };
            let below = |v: f32| (v * loops as f32 + 0.5).floor() as isize;
            let (a, b) = (below(self.now[a]), below(self.now[b]));
            for k in a.min(b).max(-count)..a.max(b).min(count) {
                crossed[(k + count) as usize].push(edge);
            }
        }
        self.used.fill(0);
        let mut out = Vec::new();
        for (k, edges) in crossed.iter().enumerate() {
            let level = (k as f32 - count as f32 + 0.5) / loops as f32;
            let mark = k as u32 + 1;
            // those that end first, so that the rest are closed
            let (ends, inner): (Vec<Edge>, Vec<Edge>) =
                edges.iter().partition(|e| self.cells(**e).len() == 1);
            for edge in ends.into_iter().chain(inner) {
                if self.used[edge] != mark {
                    let mut line = self.follow(edge, level, mark);
                    if self.against(&line, edge) {
                        line.reverse();
                    }
                    out.push(line);
                }
            }
        }
        out
    }

    /// Both ends of an edge, if it lies in the grid.
    fn ends(&self, edge: Edge) -> Option<[usize; 2]> {
        let width = self.angles.len();
        let a = edge / 2;
        if edge.is_multiple_of(2) {
            (a + width < self.now.len()).then_some([a, a + width])
        } else {
            (a % width + 1 < width).then_some([a, a + 1])
        }
    }

    /// The cells on both sides of an edge, by their first corner.
    fn cells(&self, edge: Edge) -> Vec<usize> {
        let width = self.angles.len();
        let (a, last) = (edge / 2, self.now.len() - width);
        let (before, after) = if edge.is_multiple_of(2) {
            (a % width > 0, a % width + 1 < width)
        } else {
            (a >= width, a < last)
        };
        let step = if edge.is_multiple_of(2) { 1 } else { width };
        let before = before.then(|| a - step);
        before.into_iter().chain(after.then_some(a)).collect()
    }

    /// Where a line that enters a cell leaves it.
    fn across(&self, cell: usize, from: Edge, level: f32) -> Option<Edge> {
        let width = self.angles.len();
        let corners = [cell, cell + 1, cell + width + 1, cell + width];
        let above = corners.map(|i| self.now[i] > level);
        // each from its corner to the next
        let edges = [2 * cell + 1, 2 * cell + 2, 2 * (cell + width) + 1, 2 * cell];
        let i = edges.iter().position(|e| *e == from)?;
        let crossed = |i: usize| above[i % 4] != above[(i + 1) % 4];
        if (0..4).all(crossed) {
            // a saddle: the line stays on its side of the middle
            let middle = corners.iter().map(|i| self.now[*i]).sum::<f32>() > 4.0 * level;
            return Some(edges[(i + if above[i] == middle { 1 } else { 3 }) % 4]);
        }
        (1..4)
            .map(|k| i + k)
            .find(|k| crossed(*k))
            .map(|k| edges[k % 4])
    }

    /// Walk along a line from an edge that it crosses.
    fn follow(&mut self, start: Edge, level: f32, mark: u32) -> Vec<Spot> {
        let mut line = vec![self.spot(start, level)];
        let (mut edge, mut behind) = (start, None);
        self.used[start] = mark;
        loop {
            let next = self.cells(edge).into_iter().find(|c| Some(*c) != behind);
            let Some(leaves) = next.and_then(|cell| self.across(cell, edge, level)) else {
                return line;
            };
            line.push(self.spot(leaves, level));
            if self.used[leaves] == mark {
                return line;
            }
            self.used[leaves] = mark;
            (edge, behind) = (leaves, next);
        }
    }

    /// Does a line that begins on this edge run against E, which has the higher flux on its right?
    fn against(&self, line: &[Spot], edge: Edge) -> bool {
        let [a, b] = self.ends(edge).unwrap_or_default();
        let (p, q) = (self.place(a), self.place(b));
        let up = if self.now[b] > self.now[a] { 1.0 } else { -1.0 };
        let next = line[1.min(line.len() - 1)];
        let along = [next[0] - line[0][0], next[1] - line[0][1]];
        up * (along[0] * (q[1] - p[1]) - along[1] * (q[0] - p[0])) > 0.0
    }

    fn place(&self, i: usize) -> Spot {
        let width = self.angles.len();
        let (r, [s, c]) = (self.radii[i / width], self.angles[i % width]);
        [r * s, r * c]
    }

    /// Where the level lies on an edge.
    fn spot(&self, edge: Edge, level: f32) -> Spot {
        let [a, b] = self.ends(edge).unwrap_or_default();
        let part = (level - self.now[a]) / (self.now[b] - self.now[a]);
        let (a, b) = (self.place(a), self.place(b));
        [a[0] + part * (b[0] - a[0]), a[1] + part * (b[1] - a[1])]
    }
}

/// Drop points where a line is straight, and those too close together to be seen.
fn thin(line: &mut Vec<Spot>, half: f32) {
    let last = line.len() - 1;
    let mut kept = 0;
    let away = |p: Spot, q: Spot| [q[0] - p[0], q[1] - p[1]];
    for i in 1..=last {
        let (p, q) = (line[kept], line[i]);
        let [d, next] = [away(p, q), away(q, line[(i + 1).min(last)])];
        let (long, ahead) = (d[0].hypot(d[1]), next[0].hypot(next[1]));
        let turn = (d[0] * next[1] - d[1] * next[0]).abs() / (long * ahead).max(1e-12);
        let seen = long > 0.002 * half && (turn > 0.04 || long > 0.05 * half);
        if i == last || seen {
            kept += 1;
            line[kept] = q;
        }
    }
    line.truncate(kept + 1);
}

impl Layer for Lines {
    fn name(&self) -> &'static str {
        "Field lines"
    }

    fn key(&self) -> &'static str {
        "lines"
    }

    fn settings(&self, s: &mut Fields) -> Box<dyn Layer> {
        Box::new(Self {
            loops: s.get("loops", self.loops, Num(LOOPS, "")),
            planes: s.get("planes", self.planes, Num(PLANES, "")),
            ..Self::default()
        })
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &LayerCtx) -> bool {
        if !ctx.source.is_round() {
            let why = "Only for one wire, or several in one line: the field has to look the same \
                       from every side.";
            ui.label(RichText::new(why).weak().small());
            return false;
        }
        let before = (self.loops, self.planes);
        ui.add(Slider::new(&mut self.loops, LOOPS).text("loops per half wave"));
        ui.add(Slider::new(&mut self.planes, PLANES).text("planes"));
        let what = "Lines of E in planes through the wire. Between two neighbours is always the \
                    same flux.";
        ui.label(RichText::new(what).weak().small());
        if before.0 != self.loops {
            self.drawn = None;
        }
        false
    }

    fn rebuild(&mut self, ctx: &LayerCtx) {
        self.flux = Flux::new(ctx);
        self.drawn = None;
    }

    fn frame(&mut self, _ui: &Ui, ctx: &LayerCtx, t: f64) {
        if self.drawn != Some(t) {
            self.lines = self.flux.lines(t, self.loops);
            for line in &mut self.lines {
                thin(line, ctx.half as f32);
            }
            self.drawn = Some(t);
        }
    }

    fn draw(&self, scene: &mut Scene, ctx: &LayerCtx, _t: f64) {
        let half = ctx.half as f32;
        let turn = |d| V3::from_f64(ctx.source.turned(d));
        let (centre, up) = (V3::from_f64(ctx.emitter), turn([0.0, 0.0, 1.0]));
        let width = if self.planes > 3 { 1.2 } else { 1.7 };
        for side in 0..2 * self.planes {
            let (s, c) = (PI * side as f64 / self.planes as f64).sin_cos();
            let out = turn([c, s, 0.0]);
            for line in &self.lines {
                let mut from = 0;
                while from + 1 < line.len() {
                    let piece = &line[from..(from + PIECE).min(line.len())];
                    from += PIECE - 1;
                    let [rho, z] = piece[piece.len() / 2];
                    // blue down, orange up, as Ez in a slice
                    let [a, b] = [piece[0], piece[piece.len() - 1]];
                    let steep = (b[1] - a[1]) / (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
                    let ink = mix(ctx.pal.e, ctx.pal.h, 0.5 + 0.5 * steep);
                    // they leave the box without an edge
                    let seen = 1.0 - smooth(0.8 * half, 0.99 * half, rho.hypot(z));
                    let at = |p: &Spot| centre + out * p[0] + up * p[1];
                    let points: Vec<V3> = piece.iter().map(at).collect();
                    let inside = |p: &V3| p.x.abs().max(p.y.abs()).max(p.z.abs()) <= 1.001 * half;
                    if seen > 0.02 && points.iter().all(inside) {
                        if ctx.pal.dark {
                            scene.curve(&points, 4.0 * width, Palette::fade(ink, 0.13 * seen));
                        }
                        scene.curve(&points, width, Palette::fade(ink, seen));
                    }
                }
            }
        }
    }

    fn readout(&self, ctx: &LayerCtx) -> Rows {
        let text = if ctx.source.is_round() {
            format!("{} loops per half wave", self.loops)
        } else {
            "only for wires in one line".into()
        };
        vec![("Field lines", text)]
    }

    fn caption(&self) -> Option<String> {
        Some("lines of E".into())
    }
}

#[cfg(test)]
mod tests {
    use super::super::ctx_for;
    use super::*;
    use rf_core::{Antenna, ArrayAxis, Element, LinearArray};

    fn row(element: Element, n: usize, axis: ArrayAxis) -> Antenna {
        let array = LinearArray {
            n,
            spacing_wl: 0.7,
            phase: 0.6,
            axis,
            ..Antenna::single(element).array
        };
        Antenna { element, array }
    }

    /// The field at every line, from the formulas of E itself.
    #[test]
    fn lines_run_along_e() {
        let half_wave = Element::Dipole { len_wl: 0.5 };
        for antenna in [
            Antenna::single(half_wave),
            Antenna::single(Element::Hertzian),
            row(Element::Dipole { len_wl: 0.6 }, 3, ArrayAxis::Z),
        ] {
            let ctx = ctx_for(antenna, 3.0);
            let mut flux = Flux::new(&ctx);
            for t in [0.0, 0.13, 0.4, 0.77] {
                let turn = C64::from_polar(1.0, TAU * t);
                let mut checked = 0;
                for line in flux.lines(t, 5) {
                    for w in line.windows(2) {
                        let mid = [0, 1].map(|k| f64::from(w[0][k] + w[1][k]) / 2.0);
                        let step = [0, 1].map(|k| f64::from(w[1][k] - w[0][k]));
                        let long = step[0].hypot(step[1]);
                        let [e, _] = ctx.source.eh([mid[0], 0.0, mid[1]]).unwrap();
                        let e = [(e[0] * turn).re, (e[2] * turn).re];
                        let size = e[0].hypot(e[1]);
                        // where E is weak it turns within one step
                        if long < 4e-3 || mid[0].hypot(mid[1]) < 0.5 || size * mid[0] < 0.25 {
                            continue;
                        }
                        let with = (step[0] * e[0] + step[1] * e[1]) / (long * size);
                        assert!(with > 0.99, "{with} at {mid:?}, t = {t}");
                        checked += 1;
                    }
                }
                assert!(checked > 300, "{checked}");
            }
        }
    }

    #[test]
    fn loops_close_or_end_on_the_wire() {
        let ctx = ctx_for(Antenna::single(Element::Dipole { len_wl: 0.5 }), 3.0);
        let mut flux = Flux::new(&ctx);
        let mut free = 0;
        for i in 0..20 {
            for line in flux.lines(i as f64 / 20.0, 6) {
                let (first, last) = (line[0], line[line.len() - 1]);
                let closed = (first[0] - last[0]).hypot(first[1] - last[1]) < 1e-6;
                free += usize::from(closed);
                for [rho, z] in [first, last] {
                    let on_wire = rho < 1e-3 && z.abs() <= 0.251;
                    let at_rim = rho.hypot(z) > 2.98 || rho.hypot(z) < 0.03;
                    assert!(closed || on_wire || at_rim, "ends at {rho} {z}");
                }
            }
        }
        assert!(free > 100, "{free}");
    }

    #[test]
    fn a_broad_row_has_none() {
        let ctx = ctx_for(row(Element::Hertzian, 2, ArrayAxis::X), 2.0);
        assert!(Flux::new(&ctx).lines(0.2, 4).is_empty());
        let ctx = ctx_for(Antenna::single(Element::Isotropic), 2.0);
        assert!(Flux::new(&ctx).lines(0.2, 4).is_empty());
    }
}
