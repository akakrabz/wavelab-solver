//! A beam that swings from side to side, with the delay of light.
//!
//! Every wire is fed with cos(ωt + φ(t)), its φ set for where the beam should point at that moment.
//! A wave keeps the phase it left with, so the beam bends like the jet of a garden hose.

use egui::{Align2, Color32, ColorImage, RichText, TextureHandle, Ui};
use lab_ui::knobs::Slider;
use lab_ui::scene3d::{seg_line, Scene, V3};
use lab_ui::settings::{Fields, Num, OneOf};
use lab_ui::{fmt, Palette};
use rf_core::{Antenna, ArrayAxis, C64};
use std::f64::consts::TAU;
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::slices::{show_image, soft, wave_colours, LUT};
use super::{Layer, LayerCtx, Rows};
use crate::model::Pose;
use crate::source::FieldSource;
use crate::vec3::{dot, exit_distance, len, step, sub, P3};

const DEGREES: RangeInclusive<f64> = 5.0..=75.0;
const PERIODS: RangeInclusive<f64> = 20.0..=1000.0;
/// Pixels per side.
const DETAIL: [(usize, &str); 3] = [(200, "low"), (320, "mid"), (480, "high")];

/// Moments between now and the oldest wave in the box.
const MOMENTS: usize = 2048;

pub struct Swing {
    /// To either side.
    degrees: f64,
    /// There and back, periods of the wave.
    periods: f64,
    res: usize,
    waves: Vec<Wire>,
    /// The longest way in the box, wavelengths: also periods.
    longest: f64,
    /// Along the array, and where the beam points at rest.
    axes: [P3; 2],
    colours: Vec<Color32>,
    texture: Option<TextureHandle>,
    drawn: Option<f64>,
}

/// What one wire sends to every pixel.
struct Wire {
    /// Place along the array, wavelengths.
    at: f64,
    /// Phasors for a steady current, times the distance from the middle.
    re: Vec<f32>,
    im: Vec<f32>,
    /// Which of the [`MOMENTS`] each wave left at.
    late: Vec<u16>,
}

impl Default for Swing {
    fn default() -> Self {
        Self {
            degrees: 45.0,
            periods: 100.0,
            res: 320,
            waves: Vec::new(),
            longest: 1.0,
            axes: [[0.0; 3]; 2],
            colours: Vec::new(),
            texture: None,
            drawn: None,
        }
    }
}

impl Swing {
    /// Direction of the beam at time `t`, radians from straight ahead, and its change per period.
    fn beam(&self, t: f64) -> (f64, f64) {
        let (most, turn) = (self.degrees.to_radians(), TAU / self.periods);
        let (s, c) = (turn * t).sin_cos();
        (most * s, most * turn * c)
    }

    /// Phase of a wire at time `t`, as a factor.
    ///
    /// The field of a wire goes with the change of its current, which is faster while φ grows.
    fn phase(&self, at: f64, t: f64) -> C64 {
        let (angle, speed) = self.beam(t);
        let faster = 1.0 - at * angle.cos() * speed;
        C64::from_polar(faster, -TAU * at * angle.sin())
    }

    /// The field on the plane at time `t`, 1 in the middle of a beam.
    fn field(&self, t: f64) -> Vec<f32> {
        let mut out = vec![0.0f32; self.waves.first().map_or(0, |w| w.re.len())];
        for w in &self.waves {
            let moment = |k: usize| {
                let ago = self.longest * k as f64 / (MOMENTS - 1) as f64;
                let now = self.phase(w.at, t - ago) * C64::from_polar(1.0, TAU * t.rem_euclid(1.0));
                [now.re as f32, now.im as f32]
            };
            let past: Vec<[f32; 2]> = (0..MOMENTS).map(moment).collect();
            let parts = w.re.iter().zip(&w.im).zip(&w.late);
            for (out, ((re, im), late)) in out.iter_mut().zip(parts) {
                let [c, s] = past[usize::from(*late) % MOMENTS];
                *out += re * c - im * s;
            }
        }
        out
    }

    /// Unit vector `angle` radians from straight ahead.
    fn toward(&self, angle: f64) -> P3 {
        let [along, ahead] = self.axes;
        step(ahead.map(|x| x * angle.cos()), along, angle.sin())
    }

    /// Fastest the lit spot moves at distance `r`, times c.
    fn spot_speed(&self, r: f64) -> f64 {
        self.beam(0.0).1 * r
    }

    fn at(&self, ctx: &LayerCtx, i: usize) -> P3 {
        let step = 2.0 * ctx.half / self.res as f64;
        let (col, row) = (i % self.res, i / self.res);
        let x = |k: usize| (k as f64 + 0.5) * step - ctx.half;
        [x(col), -x(row), ctx.emitter[2]]
    }
}

/// The parts of a row whose beam can swing in the plane: wires side by side, and that upright.
fn row_of(src: &FieldSource) -> Option<Vec<f64>> {
    let (antenna, _) = src.made_of();
    let level = src.axis[2].abs() > 0.999;
    let row = antenna.array.axis == ArrayAxis::X && antenna.array.n > 1;
    (level && row).then(|| antenna.array.positions().collect())
}

impl Layer for Swing {
    fn name(&self) -> &'static str {
        "Swinging beam"
    }

    fn key(&self) -> &'static str {
        "swing"
    }

    fn settings(&self, s: &mut Fields) -> Box<dyn Layer> {
        Box::new(Self {
            degrees: s.get("degrees", self.degrees, Num(DEGREES, "degrees")),
            periods: s.get("periods", self.periods, Num(PERIODS, "periods")),
            res: s.get("detail", self.res, OneOf(&DETAIL)),
            ..Self::default()
        })
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &LayerCtx) -> bool {
        if row_of(&ctx.source).is_none() {
            let why = "Only for upright wires side by side, two or more.";
            ui.label(RichText::new(why).weak().small());
            return false;
        }
        let before = (self.degrees, self.periods, self.res);
        ui.add(Slider::new(&mut self.degrees, DEGREES).text("degrees to either side"));
        let time = Slider::new(&mut self.periods, PERIODS).text("periods there and back");
        ui.add(time.logarithmic(true));
        ui.horizontal(|ui| {
            ui.label("detail");
            for (r, label) in DETAIL {
                ui.selectable_value(&mut self.res, r, label);
            }
        });
        let what = "Ez × r on the plane of the row. The grey line shows where the row points now, \
                    the bright one where its beam has got to. The phase step is not used.";
        ui.label(RichText::new(what).weak().small());
        if before != (self.degrees, self.periods, self.res) {
            self.drawn = None;
        }
        before.2 != self.res
    }

    fn rebuild(&mut self, ctx: &LayerCtx) {
        (self.waves, self.drawn) = (Vec::new(), None);
        self.colours = wave_colours(&ctx.pal, false, 1.0, true);
        let src = &ctx.source;
        let Some(places) = row_of(src) else {
            return;
        };
        let (antenna, pose) = src.made_of();
        self.axes = [src.turned([1.0, 0.0, 0.0]), src.turned([0.0, 1.0, 0.0])];
        let pixels: Vec<P3> = (0..self.res * self.res).map(|i| self.at(ctx, i)).collect();
        let far: Vec<f64> = pixels.iter().map(|p| len(sub(*p, ctx.emitter))).collect();
        let reach = 0.5 * (places[places.len() - 1] - places[0]);
        self.longest = far.iter().copied().fold(0.0, f64::max) + reach;
        let weights = antenna.array.weights();
        for ((at, weight), g) in places.into_iter().zip(weights).zip(&src.elements) {
            let place = Pose {
                position: g.centre,
                ..pose
            };
            let one = FieldSource::new(&Antenna::single(antenna.element), &place);
            let mut e = vec![[C64::ZERO; 3]; pixels.len()];
            let vector = one.fill_e(&pixels, &mut e);
            let sent = |i: usize| {
                if src.near_wire(pixels[i], 0.05) {
                    return C64::ZERO;
                }
                let v = if vector {
                    e[i][2]
                } else {
                    one.scalar(pixels[i])
                };
                v * far[i] * weight
            };
            let sent: Vec<C64> = (0..pixels.len()).map(sent).collect();
            let moment = (MOMENTS - 1) as f64 / self.longest;
            let late = |p: &P3| (len(sub(*p, g.centre)) * moment).round() as u16;
            self.waves.push(Wire {
                at,
                re: sent.iter().map(|v| v.re as f32).collect(),
                im: sent.iter().map(|v| v.im as f32).collect(),
                late: pixels.iter().map(late).collect(),
            });
        }
        ctx.spend(pixels.len());
    }

    fn frame(&mut self, ui: &Ui, _ctx: &LayerCtx, t: f64) {
        if self.waves.is_empty() || self.drawn == Some(t) {
            return;
        }
        let top = (LUT - 1) as f32;
        let ink = |v: f32| self.colours[((0.5 + 0.5 * soft(2.0 * v)) * top) as usize];
        let pixels = self.field(t).into_iter().map(ink).collect();
        let image = Arc::new(ColorImage::new([self.res, self.res], pixels));
        show_image(ui, "field3d_swing", &mut self.texture, image);
        self.drawn = Some(t);
    }

    fn draw(&self, scene: &mut Scene, ctx: &LayerCtx, t: f64) {
        let Some(texture) = self.texture.as_ref().filter(|_| !self.waves.is_empty()) else {
            return;
        };
        let (half, z) = (ctx.half as f32, ctx.emitter[2] as f32);
        let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
        let c = corners.map(|(x, y)| V3 {
            x: x * half,
            y: y * half,
            z,
        });
        scene.textured_quad(texture.id(), c, Color32::WHITE, 18);
        let edge = Palette::fade(ctx.pal.weak, 0.6);
        for i in 0..4 {
            seg_line(scene, c[i], c[(i + 1) % 4], 0.5, 1.0, edge);
        }
        // over the plane, where both can be seen
        let lift = [0.0, 0.0, 0.02 * ctx.half];
        let start = step(ctx.emitter, lift, 1.0);
        for ahead in [1.0, -1.0] {
            // the same angle in front and behind
            let toward = |angle: f64| {
                let u = self.toward(angle);
                let [_, front] = self.axes;
                step(u, front, (ahead - 1.0) * dot(u, front))
            };
            let now = toward(self.beam(t).0);
            let reach = exit_distance(ctx.emitter, now, ctx.half);
            if reach < 2.0 {
                continue;
            }
            let [from, to] = [1.0, reach].map(|r| V3::from_f64(step(start, now, r)));
            seg_line(scene, from, to, 0.5, 1.4, Palette::fade(ctx.pal.ink, 0.55));
            let bend = (0..)
                .map(|k| 1.0 + 0.25 * k as f64)
                .map(|r| step(start, toward(self.beam(t - r).0), r))
                .take_while(|p| p[0].abs().max(p[1].abs()) <= ctx.half);
            let bend: Vec<V3> = bend.map(V3::from_f64).collect();
            scene.polyline(&bend, 3.0, ctx.pal.mark);
            if ahead > 0.0 && !ctx.pal.look.quiet {
                let mut name = |at: V3, text: &str, ink| {
                    let place = Align2::CENTER_BOTTOM;
                    scene.label_ex(at, text.into(), 12.0, ink, place, None, true);
                };
                name(to, "points here now", ctx.pal.ink);
                if let Some(end) = bend.last() {
                    name(*end, "has got here", ctx.pal.mark);
                }
            }
        }
    }

    fn readout(&self, ctx: &LayerCtx) -> Rows {
        if self.waves.is_empty() {
            return vec![(
                "Swinging beam",
                "only for upright wires side by side".into(),
            )];
        }
        let straight = |ahead: P3| exit_distance(ctx.emitter, ahead, ctx.half);
        let reach = straight(self.axes[1]).max(straight(self.axes[1].map(|x| -x)));
        let speed = fmt::fixed(self.spot_speed(reach), 2);
        vec![
            (
                "Beam swings",
                format!("±{}° in {} T", self.degrees, self.periods),
            ),
            ("Spot on the far wall", format!("{speed} c at most")),
        ]
    }

    fn caption(&self) -> Option<String> {
        Some("beam that swings, Ez × r".into())
    }
}

#[cfg(test)]
mod tests {
    use super::super::ctx_for;
    use super::*;
    use rf_core::{Element, LinearArray};

    fn row(phase: f64) -> Antenna {
        let one = Antenna::single(Element::Dipole { len_wl: 0.5 });
        let array = LinearArray {
            n: 8,
            spacing_wl: 0.5,
            phase,
            axis: ArrayAxis::X,
            ..one.array
        };
        Antenna { array, ..one }
    }

    fn built(swing: Swing) -> (Swing, LayerCtx) {
        let ctx = ctx_for(row(0.0), 12.0);
        let mut swing = Swing { res: 60, ..swing };
        swing.rebuild(&ctx);
        (swing, ctx)
    }

    /// Currents in time, each wave a while later, without a phasor.
    #[test]
    fn the_same_as_currents_in_time() {
        let (swing, ctx) = built(Swing::default());
        let t = 137.3;
        let field = swing.field(t);
        let (mut most, mut wrong) = (0.0f64, 0.0f64);
        for (i, got) in field.iter().enumerate() {
            let p = swing.at(&ctx, i);
            let mut sum = 0.0;
            for g in &ctx.source.elements {
                let x = g.centre[0];
                let r = len(sub(p, g.centre));
                let current = |t: f64| (TAU * t - TAU * x * swing.beam(t).0.sin()).cos();
                // far from a wire E goes with the change of the current
                let change = (current(t - r + 1e-4) - current(t - r - 1e-4)) / 2e-4 / TAU;
                sum -= change / r / 8.0;
            }
            let far = len(sub(p, ctx.emitter));
            if far > 6.0 {
                most = most.max(sum.abs() * far);
                wrong = wrong.max((sum * far - f64::from(*got)).abs());
            }
        }
        assert!(most > 0.7 && wrong < 0.04, "{wrong} of {most}");
    }

    /// Held at one side, the beam is that of a row with a phase step.
    #[test]
    fn at_rest_it_is_a_steered_row() {
        let (mut swing, ctx) = built(Swing {
            degrees: 30.0,
            ..Swing::default()
        });
        swing.periods = 1e6;
        let field = swing.field(0.25e6);
        let steered = ctx_for(row(-0.5 * TAU * 0.5), 12.0);
        for (i, got) in field.iter().enumerate() {
            let p = swing.at(&ctx, i);
            if !ctx.source.near_wire(p, 0.05) {
                let [e, _] = steered.source.eh(p).unwrap();
                // the middle of the row has phase 0 here, its first wire there
                let turn = C64::from_polar(1.0, 3.5 * 0.5 * TAU * 0.5);
                let want = (e[2] * turn).re * len(sub(p, ctx.emitter));
                assert!(
                    (want - f64::from(*got)).abs() < 0.02,
                    "{want} {got} at {p:?}"
                );
            }
        }
    }

    #[test]
    fn a_spot_can_outrun_light() {
        let (swing, _) = built(Swing::default());
        assert!(swing.spot_speed(23.0) > 1.0 && swing.spot_speed(10.0) < 1.0);
    }

    #[test]
    fn one_wire_cannot_steer() {
        let ctx = ctx_for(Antenna::single(Element::Hertzian), 3.0);
        let mut swing = Swing::default();
        swing.rebuild(&ctx);
        assert!(swing.waves.is_empty() && swing.field(1.0).is_empty());
    }
}
