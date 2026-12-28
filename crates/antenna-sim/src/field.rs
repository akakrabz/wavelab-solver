//! Animated wave map near the array.
//!
//! Scalar model: a spherical wave per element.

use egui::{
    pos2, vec2, Align2, Color32, ColorImage, Rect, Shape, Stroke, TextureId, TextureOptions, Ui,
};
use lab_ui::plot::tick_label;
use lab_ui::{fmt, Palette, Plot};
use rf_core::{Antenna, ArrayAxis, Element};
use std::f64::consts::TAU;

use crate::jpole::hook;
use crate::state::{AntennaState, Plane, Solved};

/// Texture side in pixels.
const SIDE: usize = 256;

/// Phasors on the map grid.
pub(crate) struct Wave {
    ant: Antenna,
    plane: Plane,
    /// Half width of the map, wavelengths.
    half: f64,
    re: Vec<f32>,
    im: Vec<f32>,
    /// Distance from the origin, wavelengths.
    r: Vec<f32>,
    texture: Option<egui::TextureHandle>,
    /// What the texture currently shows.
    painted: Option<(u64, bool, u64)>,
}

/// Half width that holds the array.
fn half_span(ant: &Antenna) -> f64 {
    let aperture = (ant.array.n - 1) as f64 * ant.array.spacing_wl;
    // whole wavelengths: no zoom jitter
    (0.5 * aperture + 3.5).ceil().clamp(4.0, 22.0)
}

/// Map point of a pixel centre.
fn point(plane: Plane, half: f64, col: usize, row: usize) -> [f64; 3] {
    let step = 2.0 * half / SIDE as f64;
    let h = -half + (col as f64 + 0.5) * step;
    // row 0 is the top
    let v = half - (row as f64 + 0.5) * step;
    match plane {
        Plane::Xz => [h, 0.0, v],
        Plane::Xy => [h, v, 0.0],
    }
}

impl Wave {
    fn new(ant: Antenna, plane: Plane) -> Self {
        let n = SIDE * SIDE;
        let mut w = Self {
            ant,
            plane,
            half: 0.0,
            re: vec![0.0; n],
            im: vec![0.0; n],
            r: vec![0.0; n],
            texture: None,
            painted: None,
        };
        w.fill(ant, plane);
        w
    }

    /// Recompute in place.
    fn fill(&mut self, ant: Antenna, plane: Plane) {
        let half = half_span(&ant);
        if self.half != half {
            for (i, r) in self.r.iter_mut().enumerate() {
                let p = point(plane, half, i % SIDE, i / SIDE);
                *r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() as f32;
            }
        }
        (self.ant, self.plane, self.half) = (ant, plane, half);
        self.painted = None;
        // mirror about the array: half the work
        let upright = ant.array.n > 1 && ant.array.axis == ArrayAxis::Z;
        let (rows, cols) = if upright {
            (SIDE, SIDE / 2)
        } else {
            (SIDE / 2, SIDE)
        };
        let src = ant.sources();
        let step = [2.0 * half / SIDE as f64, 0.0, 0.0];
        for row in 0..rows {
            let cells = row * SIDE..row * SIDE + cols;
            let (re, im) = (&mut self.re[cells.clone()], &mut self.im[cells]);
            src.fill_row(point(plane, half, 0, row), step, re, im);
        }
        for map in [&mut self.re, &mut self.im] {
            if upright {
                for line in map.chunks_mut(SIDE) {
                    let (left, right) = line.split_at_mut(cols);
                    right.copy_from_slice(left);
                    right.reverse();
                }
            } else {
                let (top, low) = map.split_at_mut(rows * SIDE);
                for (a, b) in top.chunks(SIDE).zip(low.chunks_mut(SIDE).rev()) {
                    b.copy_from_slice(a);
                }
            }
        }
    }

    /// Instantaneous field as colours.
    fn image(&self, phase: f64, gain: f32, compensate: bool, lut: &[Color32]) -> ColorImage {
        let (s, c) = (phase.sin() as f32 * gain, phase.cos() as f32 * gain);
        let half = 0.5 * (lut.len() - 1) as f32;
        // Re{S·e^{jωt}}, then the nearest colour
        let colour = |re: f32, im: f32, k: f32| {
            let v = (re * c - im * s) * k;
            lut[(half + half * v.clamp(-1.0, 1.0) + 0.5) as usize]
        };
        let cells = self.re.iter().zip(&self.im);
        let pixels = if compensate {
            let cells = cells.zip(&self.r);
            cells.map(|((re, im), r)| colour(*re, *im, *r)).collect()
        } else {
            cells.map(|(re, im)| colour(*re, *im, 1.0)).collect()
        };
        ColorImage::new([SIDE, SIDE], pixels)
    }

    /// The map after `t` periods, painted again if something changed.
    fn texture(
        &mut self,
        ui: &Ui,
        pal: &Palette,
        t: f64,
        peak: f32,
        compensate: bool,
    ) -> TextureId {
        let key = (t.to_bits(), compensate, pal.key());
        if let Some(tex) = self.texture.as_ref().filter(|_| self.painted == Some(key)) {
            return tex.id();
        }
        self.painted = Some(key);
        let lut: Vec<Color32> = (0..=254)
            .map(|i| pal.diverging(i as f32 / 127.0 - 1.0))
            .collect();
        // raw: full colour at half/2
        let gain = if compensate {
            1.0 / peak
        } else {
            0.5 * self.half as f32 / peak
        };
        let image = self.image(TAU * t, gain, compensate, &lut);
        let options = TextureOptions::LINEAR;
        match &mut self.texture {
            Some(tex) => {
                tex.set(image, options);
                tex.id()
            }
            None => {
                let new = ui.ctx().load_texture("antenna_wave", image, options);
                self.texture.insert(new).id()
            }
        }
    }
}

impl AntennaState {
    /// Phasor grid, rebuilt on change.
    fn wave_for(&mut self, sol: &Solved) -> &mut Wave {
        let plane = self.wave_plane();
        let wave = self.wave.get_or_insert_with(|| Wave::new(sol.ant, plane));
        if wave.ant != sol.ant || wave.plane != plane {
            wave.fill(sol.ant, plane);
        }
        wave
    }
}

/// Draw the map into `outer`.
pub fn draw(ui: &mut Ui, st: &mut AntennaState, sol: &Solved, outer: Rect) {
    let inner = Plot::inner(outer);
    let side = inner.width().min(inner.height());
    let frame = Rect::from_center_size(inner.center(), vec2(side, side));
    let plane = st.wave_plane();
    let compensate = st.show.compensate;
    let marks = st.show.marks;
    let t = st.clock.t;
    let wave = st.wave_for(sol);
    let half = wave.half;
    let plot = Plot::new(ui, frame, (-half, half), (-half, half));
    let pal = plot.pal;
    let map = wave.texture(ui, &pal, t, sol.rad.peak as f32, compensate);

    plot.background();
    plot.x_axis("x / λ", tick_label);
    plot.y_axis(match plane {
        Plane::Xz => "z / λ",
        Plane::Xy => "y / λ",
    });
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    plot.clipped().image(map, frame, uv, Color32::WHITE);
    if marks && sol.ant.array.n > 1 {
        lobes(&plot, &sol.ant, 3.0 * half);
    }
    radiators(&plot, &sol.ant, plane, side / (2.0 * half as f32));

    plot.boxed_text(
        frame.right_top() + vec2(-6.0, 4.0),
        Align2::RIGHT_TOP,
        &format!("t = {} T", fmt::fixed(t.rem_euclid(1000.0), 2)),
        pal.ink,
    );
    if !pal.look.quiet {
        captions(&plot, compensate);
    }
    plot.border();
}

/// Directions of the full-height lobes in the plane of the map.
fn lobes(plot: &Plot, ant: &Antenna, reach: f64) {
    let stroke = Stroke::new(1.1, plot.pal.mark);
    for (_, c) in ant.array.lobes() {
        let s = (1.0 - c * c).max(0.0).sqrt();
        for s in [-s, s] {
            let (h, v) = match ant.array.axis {
                ArrayAxis::X => (c, s),
                ArrayAxis::Z => (s, c),
            };
            let path = [plot.pos(0.0, 0.0), plot.pos(reach * h, reach * v)];
            let dashes = Shape::dashed_line(&path, stroke, 5.0, 5.0);
            plot.clipped().extend(dashes);
        }
    }
}

/// The elements: wires to scale, or dots where they are seen end on.
fn radiators(plot: &Plot, ant: &Antenna, plane: Plane, px_per_wl: f32) {
    let (p, pal) = (plot.clipped(), &plot.pal);
    let outlined = [Stroke::new(4.0, pal.bg), Stroke::new(1.8, pal.ink)];
    let half = 0.5 * px_per_wl * ant.element.wire_wl().unwrap_or(0.0) as f32;
    let half = half.max(3.5);
    for q in ant.sources().positions() {
        match (plane, ant.element) {
            (Plane::Xy, _) | (_, Element::Isotropic) => {
                let c = plot.pos(q[0], if plane == Plane::Xy { q[1] } else { q[2] });
                p.circle_filled(c, 3.6, pal.bg);
                p.circle_filled(c, 2.3, pal.ink);
            }
            (Plane::Xz, Element::JPole { section_wl, gap_wl }) => {
                let c = plot.pos(q[0], q[2]);
                let gap = (px_per_wl * gap_wl as f32).max(4.0);
                for s in outlined {
                    hook(p, c, half, px_per_wl * section_wl as f32, gap, s);
                }
            }
            (Plane::Xz, _) => {
                let c = plot.pos(q[0], q[2]);
                for s in outlined {
                    p.line_segment([c - vec2(0.0, half), c + vec2(0.0, half)], s);
                }
            }
        }
    }
}

/// What the map shows, in the words that fit.
fn captions(plot: &Plot, compensate: bool) {
    let formula: &[&str] = if compensate {
        &[
            "Σ a·g(θ)·cos(ωt − kR + nα) / R,  one term for each element n,  × r",
            "Σ a·g(θ)·cos(ωt − kR + nα) / R,  × r",
            "Σ a·g·cos(ωt − kR + nα)·r/R",
        ]
    } else {
        &[
            "Σ a·g(θ)·cos(ωt − kR + nα) / R,  one term for each element n",
            "Σ a·g(θ)·cos(ωt − kR + nα) / R",
            "Σ a·g·cos(ωt − kR + nα)/R",
        ]
    };
    let model = [
        "scalar far-field-style model, not a near-field solution",
        "far-field model, not the near field",
        "far-field model",
    ];
    let base = plot.frame.left_bottom() + vec2(6.0, -5.0);
    let (above, pal) = (base - vec2(0.0, 16.0), &plot.pal);
    let at = Align2::LEFT_BOTTOM;
    plot.boxed_text(base, at, plot.fitting(&model), pal.weak);
    plot.boxed_text(above, at, plot.fitting(formula), pal.ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ElementKind;

    #[test]
    fn span_holds_the_array() {
        let mut st = AntennaState::default();
        assert_eq!(half_span(&st.antenna()), 4.0);
        st.n = 8;
        st.spacing_wl = 0.5;
        assert_eq!(half_span(&st.antenna()), 6.0);
        st.n = 32;
        st.spacing_wl = 2.0;
        assert_eq!(half_span(&st.antenna()), 22.0);
    }

    #[test]
    fn pixels_are_centred() {
        let a = point(Plane::Xz, 4.0, 0, 0);
        let b = point(Plane::Xz, 4.0, SIDE - 1, SIDE - 1);
        assert_eq!(a[1], 0.0);
        assert!((a[0] + b[0]).abs() < 1e-12 && (a[2] + b[2]).abs() < 1e-12);
        // top row is positive
        assert!(a[2] > 0.0 && a[0] < 0.0);
        assert!(point(Plane::Xy, 4.0, 0, 0)[1] > 0.0);
    }

    #[test]
    fn image_follows_the_phasor() {
        let mut st = AntennaState {
            kind: ElementKind::Isotropic,
            ..Default::default()
        };
        let sol = st.solved();
        let wave = st.wave_for(&sol);
        let lut = [Color32::BLUE, Color32::BLACK, Color32::RED];
        let row = SIDE / 2;
        // one source: cos(ωt − kR), times R/R
        for turn in [0.0, 0.25] {
            let img = wave.image(turn * TAU, 1.0, true, &lut);
            for col in [10, 60, 200] {
                let p = point(Plane::Xz, wave.half, col, row);
                let v = (TAU * (turn - p[0].hypot(p[2]))).cos();
                let want = if v > 0.5 {
                    Color32::RED
                } else if v < -0.5 {
                    Color32::BLUE
                } else {
                    Color32::BLACK
                };
                assert_eq!(img.pixels[row * SIDE + col], want, "{turn} {col}");
            }
        }
    }

    #[test]
    fn map_matches_the_scalar_model() {
        for (kind, axis, n, plane) in [
            (ElementKind::Dipole, ArrayAxis::X, 8, Plane::Xz),
            (ElementKind::Dipole, ArrayAxis::X, 5, Plane::Xy),
            (ElementKind::Dipole, ArrayAxis::Z, 4, Plane::Xz),
            (ElementKind::Hertzian, ArrayAxis::Z, 3, Plane::Xz),
            (ElementKind::Hertzian, ArrayAxis::X, 1, Plane::Xz),
            (ElementKind::Isotropic, ArrayAxis::X, 32, Plane::Xz),
        ] {
            let mut st = AntennaState {
                kind,
                axis,
                n,
                plane,
                len_wl: 1.3,
                spacing_wl: 0.7,
                phase_deg: 50.0,
                ..Default::default()
            };
            let sol = st.solved();
            let src = sol.ant.sources();
            let wave = st.wave_for(&sol);
            for i in (0..SIDE * SIDE).step_by(97) {
                let p = point(plane, wave.half, i % SIDE, i / SIDE);
                let s = src.phasor(p);
                let d = (s.re - wave.re[i] as f64).hypot(s.im - wave.im[i] as f64);
                // on the scale the map shows
                let r = wave.r[i] as f64;
                assert!(d * r < 1e-3 * sol.rad.peak, "{kind:?} {axis:?} {p:?}: {d}");
            }
        }
    }
}
