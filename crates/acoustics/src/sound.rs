//! The sound of one microphone, or of all steered, on the surface and in a slice.

use egui::Color32;
use lab_ui::tiles::{Field, Patch};
use lab_ui::Palette;
use mic_array::{Frame, C64};
use parts::{sub, Mesh, Port, Scene, Shape, V3};
use sound_solver::Surface;
use std::f64::consts::TAU;
use std::sync::Arc;

use crate::setup::{board, ground, Across, Colours, Setup, Slice, Sound, VIEW};
use crate::work::Solved;

/// Amplitudes with which the microphones send.
pub type Mix = Vec<(usize, C64)>;

/// Direction `angle` along the line of microphones from straight ahead and `tilt` about it.
pub fn direction(scene: &Scene, angle: f64, tilt: f64) -> V3 {
    let places: Vec<V3> = scene.ports.iter().map(|p| scene.place(p).0).collect();
    Frame::of(&places).toward(angle, tilt)
}

/// Who sends as `setup` says.
pub fn mix(setup: &Setup) -> Mix {
    let ports = &setup.scene.ports;
    match setup.sound {
        Sound::One => setup
            .chosen()
            .map(|i| (i, C64::new(1.0, 0.0)))
            .into_iter()
            .collect(),
        Sound::Array => {
            let d = direction(&setup.scene, setup.array.angle, setup.array.tilt);
            let k = TAU / setup.wavelength();
            let of = |p: &Port| C64::from_polar(1.0, -k * parts::dot(d, setup.scene.place(p).0));
            ports.iter().map(of).enumerate().collect()
        }
    }
}

/// Pressure on every node, and the level that counts as 0 dB.
pub struct Skin {
    pub solved: Arc<Solved>,
    pub mix: Mix,
    /// Real and imaginary part over the reference.
    pub nodes: Vec<[f32; 2]>,
    /// Pascal: 99 % of the surface is quieter.
    pub reference: f64,
    /// Upper and lower face of the board.
    pub faces: [FaceMap; 2],
}

impl Skin {
    pub fn new(solved: Arc<Solved>, mix: Mix) -> Self {
        let mesh = &solved.mesh;
        let mut p = vec![C64::new(0.0, 0.0); mesh.nodes.len()];
        for (i, w) in &mix {
            for (sum, x) in p.iter_mut().zip(&solved.surfaces[*i].p) {
                *sum += w * x;
            }
        }
        let reference = loud(mesh, &p).max(1e-30);
        let one = |c: &C64| [(c.re / reference) as f32, (c.im / reference) as f32];
        let nodes: Vec<[f32; 2]> = p.iter().map(one).collect();
        let bottom = -solved.inputs.scene.thickness();
        let faces = [0.0, bottom].map(|z| FaceMap::new(&solved.inputs.scene, mesh, &nodes, z));
        Self {
            solved,
            mix,
            nodes,
            reference,
            faces,
        }
    }

    pub fn is(&self, solved: &Arc<Solved>, mix: &Mix) -> bool {
        Arc::ptr_eq(&self.solved, solved) && self.mix == *mix
    }
}

/// The amplitude that 99 % of the area stays under.
fn loud(mesh: &Mesh, p: &[C64]) -> f64 {
    let mut all: Vec<(f64, f64)> = (0..mesh.triangles.len())
        .map(|t| {
            let mean = mesh.triangles[t].iter().map(|i| p[*i as usize].norm());
            (mean.sum::<f64>() / 3.0, mesh.area(t))
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top = 0.01 * all.iter().map(|a| a.1).sum::<f64>();
    let mut sum = 0.0;
    for (level, area) in all {
        sum += area;
        if sum >= top {
            return level;
        }
    }
    0.0
}

/// Pressure on one face of the board, as a picture.
#[derive(Clone, Default)]
pub struct FaceMap {
    pub n: [usize; 2],
    /// NaN where there is no face.
    pub p: Vec<[f32; 2]>,
}

/// Pixels per millimetre and the picture's size for a board.
pub fn pixels(size: [f64; 2]) -> [usize; 2] {
    let per = (5e3f64).min(1000.0 / size[0].max(size[1]).max(1e-6));
    size.map(|x| ((x * per).round() as usize).clamp(8, 1024))
}

impl FaceMap {
    fn new(scene: &Scene, mesh: &Mesh, nodes: &[[f32; 2]], z: f64) -> Self {
        let Some((part, size)) = board(scene) else {
            return Self::default();
        };
        let n = pixels(size);
        let mut p = vec![[f32::NAN; 2]; n[0] * n[1]];
        let lo = [part.x - 0.5 * size[0], part.y - 0.5 * size[1]];
        for t in &mesh.triangles {
            let t = t.map(|i| i as usize);
            if t.iter().any(|i| (mesh.nodes[*i][2] - z).abs() > 1e-7) {
                continue;
            }
            let at = t.map(|i| {
                let q = mesh.nodes[i];
                [0, 1].map(|k| (q[k] - lo[k]) / size[k] * n[k] as f64 - 0.5)
            });
            fill(&mut p, n, at, t.map(|i| nodes[i]));
        }
        Self { n, p }
    }
}

/// One triangle, its corners' values spread between them.
fn fill(out: &mut [[f32; 2]], n: [usize; 2], at: [[f64; 2]; 3], v: [[f32; 2]; 3]) {
    let [a, b, c] = at;
    let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    if det.abs() < 1e-12 {
        return;
    }
    let ends = |k: usize| {
        let lo = a[k].min(b[k]).min(c[k]).floor().max(0.0) as usize;
        let hi = a[k].max(b[k]).max(c[k]).ceil().max(0.0) as usize;
        lo..(hi + 1).min(n[k])
    };
    for j in ends(1) {
        for i in ends(0) {
            let (x, y) = (i as f64 - a[0], j as f64 - a[1]);
            let s = (x * (c[1] - a[1]) - (c[0] - a[0]) * y) / det;
            let t = ((b[0] - a[0]) * y - x * (b[1] - a[1])) / det;
            let r = 1.0 - s - t;
            // a little over the edge: no gaps between neighbours
            if s.min(t).min(r) < -0.02 {
                continue;
            }
            let w = [r, s, t].map(|x| x as f32);
            out[j * n[0] + i] = [0, 1].map(|k| w[0] * v[0][k] + w[1] * v[1][k] + w[2] * v[2][k]);
        }
    }
}

/// Colours for a pressure over the reference.
pub struct Tone {
    kind: Colours,
    range: f32,
    turn: [f32; 2],
    table: Vec<Color32>,
}

const SHADES: usize = 1024;

impl Tone {
    /// `t` in periods; `glass`: weak sound is clear.
    pub fn new(kind: Colours, range_db: f64, t: f64, glass: bool, pal: &Palette) -> Self {
        let (s, c) = (TAU * t).sin_cos();
        let table = (0..SHADES).map(|i| {
            let x = i as f32 / (SHADES - 1) as f32;
            let (color, alpha) = match kind {
                Colours::Level => (pal.level(x), 0.9 * x.powf(0.6)),
                // its size under a root, so that weak waves show too
                Colours::Wave => {
                    let v = (2.0 * x - 1.0).abs().sqrt();
                    (
                        pal.diverging((v * 1.1).copysign(x - 0.5)),
                        0.92 * v.powf(0.7),
                    )
                }
            };
            if glass {
                color.gamma_multiply(alpha)
            } else {
                color
            }
        });
        Self {
            kind,
            range: range_db as f32,
            turn: [c as f32, s as f32],
            table: table.collect(),
        }
    }

    pub fn of(&self, p: [f32; 2]) -> Color32 {
        let size = p[0] * p[0] + p[1] * p[1];
        let x = match self.kind {
            // 10 log10 of the square
            Colours::Level => 1.0 + 4.342_945 * size.max(1e-30).ln() / self.range,
            // Re(p e^jωt)
            Colours::Wave => 0.5 + 0.5 * (p[0] * self.turn[0] - p[1] * self.turn[1]),
        };
        self.table[(x.clamp(0.0, 1.0) * (SHADES - 1) as f32 + 0.5) as usize]
    }

    /// For a picture made of tiles, whose pressures are over the reference.
    pub fn tiles(&self, t: f64) -> lab_ui::tiles::Tone<'_> {
        let lut = &self.table;
        match self.kind {
            Colours::Level => lab_ui::tiles::Tone::Level {
                lut,
                top: 1.0,
                range: self.range.into(),
            },
            Colours::Wave => lab_ui::tiles::Tone::Wave {
                lut,
                top: 1.0,
                phase: TAU * t,
            },
        }
    }

    /// From weakest to strongest, for a colour bar.
    pub fn stops(&self) -> Vec<Color32> {
        // the bar runs with the root of a wave's size
        let at = |i: usize| match self.kind {
            Colours::Level => i as f32 / 16.0,
            Colours::Wave => {
                let v = i as f32 / 8.0 - 1.0;
                0.5 + 0.5 * v * v.abs()
            }
        };
        let of = |i| self.table[(at(i) * (SHADES - 1) as f32 + 0.5) as usize].to_opaque();
        (0..=16).map(of).collect()
    }
}

/// The rectangle of a slice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub across: Across,
    pub at: f64,
    /// Lowest and highest place along its two axes, metres.
    pub lo: [f64; 2],
    pub hi: [f64; 2],
}

impl Pane {
    pub fn new(scene: &Scene, slice: &Slice) -> Self {
        let (mut lo, mut hi) = ([-0.02; 3], [0.02; 3]);
        if let Some((mid, size)) = ground(scene) {
            for (k, at) in mid.into_iter().enumerate() {
                (lo[k], hi[k]) = (at - 0.5 * size[k], at + 0.5 * size[k]);
            }
        }
        (lo[2], hi[2]) = (-scene.thickness(), 0.0);
        for p in scene.parts.iter().filter(|p| p.on) {
            let height = match &p.shape {
                Shape::Block { height, .. } | Shape::Can { height, .. } => *height,
                _ => continue,
            };
            if p.bottom {
                lo[2] = lo[2].min(-scene.thickness() - p.lift - height);
            } else {
                hi[2] = hi[2].max(p.lift + height);
            }
        }
        // sound goes up, not down
        let up = [1.0, 1.0, 1.4];
        for k in 0..3 {
            lo[k] -= slice.reach * if k == 2 { 0.4 } else { 1.0 } + 1e-3;
            hi[k] += slice.reach * up[k] + 1e-3;
        }
        let (a, b) = Self::axes(slice.across);
        Self {
            across: slice.across,
            at: slice.at,
            lo: [lo[a], lo[b]],
            hi: [hi[a], hi[b]],
        }
    }

    fn axes(across: Across) -> (usize, usize) {
        match across {
            Across::X => (1, 2),
            Across::Y => (0, 2),
            Across::Z => (0, 1),
        }
    }

    /// The same in the 3-D view.
    pub fn patch(&self) -> Patch {
        let at = |u: f64, v: f64| self.point(u, v).map(|x| x * f64::from(VIEW));
        let (origin, a, b) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
        Patch {
            origin,
            across: sub(a, origin),
            up: sub(b, origin),
        }
    }

    /// `u` and `v` from 0 to 1.
    pub fn point(&self, u: f64, v: f64) -> V3 {
        let (a, b) = Self::axes(self.across);
        let mut p = [self.at; 3];
        p[a] = self.lo[0] + (self.hi[0] - self.lo[0]) * u;
        p[b] = self.lo[1] + (self.hi[1] - self.lo[1]) * v;
        p
    }
}

/// Field of a skin at points in millimetres, over its reference.
pub fn field(skin: &Arc<Skin>) -> Option<Field> {
    let s = skin.solved.clone();
    let on: Vec<(C64, &Surface)> = skin
        .mix
        .iter()
        .map(|(i, w)| (w / skin.reference, &s.surfaces[*i]))
        .collect();
    let blend = s.system.blend(&on)?;
    let wave = s.inputs.air.c / s.inputs.frequency;
    let scene = s.inputs.scene.clone();
    let metres = |p: &V3| p.map(|x| x / f64::from(VIEW));
    let card = s.system.on_card();
    let eval = move |p: &[V3]| {
        let p: Vec<V3> = p.iter().map(metres).collect();
        s.system.field_of(&blend, &p)
    };
    let field = if card {
        Field::card(eval)
    } else {
        Field::new(eval)
    };
    let solids = Solids::new(scene);
    let inside = move |p: V3| solids.hold(metres(&p));
    Some(field.wavelength(wave * f64::from(VIEW)).inside(inside))
}

/// Tells what is inside a part.
struct Solids(Scene, f64);

impl Solids {
    fn new(scene: Scene) -> Self {
        let thickness = scene.thickness();
        Self(scene, thickness)
    }

    fn hold(&self, p: V3) -> bool {
        self.0.parts.iter().filter(|q| q.on).any(|q| {
            let d = sub(p, [q.x, q.y, 0.0]);
            let up = if q.bottom { -self.1 - p[2] } else { p[2] } - q.lift;
            let (s, c) = q.turn.sin_cos();
            let turned = [d[0] * c + d[1] * s, d[1] * c - d[0] * s];
            let within = |w: f64, d: f64| turned[0].abs() <= 0.5 * w && turned[1].abs() <= 0.5 * d;
            match &q.shape {
                Shape::Board {
                    width,
                    depth,
                    outline,
                    ..
                } => {
                    let flat = p[2] <= 0.0 && p[2] >= -self.1;
                    let unit = [d[0] / width, d[1] / depth];
                    flat && within(*width, *depth) && (outline.is_empty() || inside(outline, unit))
                }
                Shape::Block {
                    width,
                    depth,
                    height,
                } => up >= 0.0 && up <= *height && within(*width, *depth),
                Shape::Can { diameter, height } => {
                    up >= 0.0 && up <= *height && d[0].hypot(d[1]) <= 0.5 * diameter
                }
                Shape::Body { .. } => false,
            }
        })
    }
}

/// Even-odd rule.
pub fn inside(outline: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    let mut b = *outline.last().unwrap_or(&[0.0; 2]);
    for &a in outline {
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            odd ^= p[0] < x;
        }
        b = a;
    }
    odd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn directions_follow_the_line() {
        let scene = Scene::bat16();
        let near = |a: V3, b: V3| assert!(parts::norm(sub(a, b)) < 1e-12, "{a:?} {b:?}");
        near(direction(&scene, 0.0, 0.0), [0.0, 0.0, 1.0]);
        near(direction(&scene, PI / 2.0, 0.3), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_triangle_fills_its_pixels() {
        let n = [20, 10];
        let mut p = vec![[f32::NAN; 2]; 200];
        // x of each pixel as its value
        let v = |x: f32| [x, 0.0];
        let (a, b, c, d) = ([0.0, 0.0], [19.0, 0.0], [19.0, 9.0], [0.0, 9.0]);
        fill(&mut p, n, [a, b, c], [v(0.0), v(19.0), v(19.0)]);
        fill(&mut p, n, [a, c, d], [v(0.0), v(19.0), v(0.0)]);
        for (i, x) in p.iter().enumerate() {
            assert!((x[0] - (i % 20) as f32).abs() < 1e-4, "{i}: {x:?}");
        }
    }

    #[test]
    fn points_in_parts_are_left_out() {
        let scene = Scene::bat16();
        let s = Solids::new(scene);
        assert!(s.hold([-0.03, -0.012, 0.01]) && s.hold([0.0, 0.0, -1e-3]));
        assert!(!s.hold([-0.03, -0.012, 0.021]) && !s.hold([0.0, 0.0, 1e-3]));
    }
}
