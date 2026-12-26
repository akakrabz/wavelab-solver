//! The upper and lower face of the board as pictures.

use egui::{pos2, Color32, ColorImage, Painter, TextureHandle, TextureOptions, Ui};
use lab_ui::scene3d::{Camera, V3};
use lab_ui::theme::mix;
use parts::{Scene, Shape};

use crate::setup::{board, seen};
use crate::solid::{outline, Paints};
use crate::sound::{inside, pixels, FaceMap, Tone};
use crate::stage::picture;

/// Shade beside a part, millimetres wide.
const SHADE_MM: f32 = 2.6;

/// One face, painted again when something on it changes.
#[derive(Default)]
pub struct Face {
    tex: Option<TextureHandle>,
    /// Shape of the board that `cover` was made for.
    shape: Option<Shape>,
    n: [usize; 2],
    /// Share of each pixel that is board, and how far it is from the edge, millimetres.
    cover: Vec<(f32, f32)>,
    /// What stands on it, for `plain`.
    stands: Vec<Stand>,
    paint: Option<[Color32; 3]>,
    plain: Vec<Color32>,
    /// The picture is the plain one.
    is_plain: bool,
}

/// Footprint of a part.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stand {
    at: [f32; 2],
    turn: f32,
    half: [f32; 2],
    round: bool,
}

impl Stand {
    /// Millimetres outside of it, negative inside.
    fn off(&self, p: [f32; 2]) -> f32 {
        let d = [p[0] - self.at[0], p[1] - self.at[1]];
        if self.round {
            return d[0].hypot(d[1]) - self.half[0];
        }
        let (s, c) = self.turn.sin_cos();
        let q = [d[0] * c + d[1] * s, d[1] * c - d[0] * s];
        let out = [0, 1].map(|k| q[k].abs() - self.half[k]);
        out[0].max(0.0).hypot(out[1].max(0.0)) + out[0].max(out[1]).min(0.0)
    }
}

fn stands(scene: &Scene, bottom: bool) -> Vec<Stand> {
    let mut out = Vec::new();
    for p in scene.parts.iter().filter(|p| p.on && p.bottom == bottom) {
        let mm = |x: f64| x as f32 * 1e3;
        // a part high above throws no shade
        if p.lift > 3e-3 {
            continue;
        }
        let (half, round) = match &p.shape {
            Shape::Can { diameter, .. } => ([mm(0.5 * diameter); 2], true),
            Shape::Block { width, depth, .. } => ([mm(0.5 * width), mm(0.5 * depth)], false),
            _ => continue,
        };
        out.push(Stand {
            at: [mm(p.x), mm(p.y)],
            turn: p.turn as f32,
            half,
            round,
        });
    }
    out
}

impl Face {
    /// Bring the picture up to date; `sound` colours what it covers.
    pub fn update(
        &mut self,
        ui: &Ui,
        scene: &Scene,
        bottom: bool,
        paints: &Paints,
        sound: Option<(&FaceMap, &Tone)>,
    ) {
        let Some((b, size)) = board(scene) else {
            self.tex = None;
            return;
        };
        let moved = self.shape.as_ref() != Some(&b.shape);
        if moved {
            self.shape = Some(b.shape.clone());
            self.n = pixels(size);
            self.cover = cover(&outline(b), [b.x, b.y], size, self.n);
        }
        let stands = stands(scene, bottom);
        let paint = [paints.mask, paints.silk, paints.edge];
        let fresh = moved || stands != self.stands || self.paint != Some(paint);
        if fresh {
            (self.stands, self.paint) = (stands, Some(paint));
            self.plain = self.painted([b.x, b.y], size, paints);
        }
        let sound = sound.filter(|(map, _)| map.n == self.n);
        if !fresh && sound.is_none() && self.is_plain && self.tex.is_some() {
            return;
        }
        self.is_plain = sound.is_none();
        let pixels = match sound {
            None => self.plain.clone(),
            Some((map, tone)) => {
                let one = |((plain, p), (share, _)): ((&Color32, &[f32; 2]), &(f32, f32))| {
                    if p[0].is_nan() {
                        *plain
                    } else {
                        tone.of(*p).gamma_multiply(*share)
                    }
                };
                self.plain
                    .iter()
                    .zip(&map.p)
                    .zip(&self.cover)
                    .map(one)
                    .collect()
            }
        };
        let img = ColorImage::new(self.n, pixels);
        match &mut self.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => {
                let name = if bottom { "board below" } else { "board above" };
                self.tex = Some(ui.ctx().load_texture(name, img, TextureOptions::LINEAR));
            }
        }
    }

    fn painted(&self, mid: [f64; 2], size: [f64; 2], paints: &Paints) -> Vec<Color32> {
        let mm = |x: f64| x as f32 * 1e3;
        let step = [0, 1].map(|k| mm(size[k]) / self.n[k] as f32);
        let lo = [0, 1].map(|k| mm(mid[k] - 0.5 * size[k]) + 0.5 * step[k]);
        let mut out: Vec<Color32> = Vec::with_capacity(self.cover.len());
        for (share, deep) in &self.cover {
            // copper stops short of the edge
            let own = if *deep < 0.5 {
                mix(paints.mask, paints.edge, 0.35)
            } else {
                paints.mask
            };
            out.push(own.gamma_multiply(*share));
        }
        for s in &self.stands {
            let far = s.half[0].hypot(s.half[1]) + SHADE_MM + 1.0;
            let span = |k: usize| {
                let at = |x: f32| ((x - lo[k]) / step[k]).clamp(0.0, self.n[k] as f32) as usize;
                at(s.at[k] - far)..at(s.at[k] + far)
            };
            for j in span(1) {
                for i in span(0) {
                    let off = s.off([lo[0] + i as f32 * step[0], lo[1] + j as f32 * step[1]]);
                    let c = &mut out[j * self.n[0] + i];
                    let a = f32::from(c.a()) / 255.0;
                    if a == 0.0 {
                        continue;
                    }
                    // a printed line around the part, then the shade it throws
                    let line = (1.0 - (off - 0.75).abs() / 0.14).clamp(0.0, 1.0);
                    let dark = 0.62 * (1.0 - off.max(0.0) / SHADE_MM).clamp(0.0, 1.0).powi(2);
                    let mut own = mix(c.to_opaque(), paints.silk, 0.8 * line);
                    own = mix(own, Color32::BLACK, dark);
                    *c = own.gamma_multiply(a);
                }
            }
        }
        out
    }

    /// Paint it at `z` millimetres.
    pub fn show(&self, painter: &Painter, cam: &Camera, scene: &Scene, z: f32, tint: Color32) {
        let (Some(tex), Some((b, size))) = (&self.tex, board(scene)) else {
            return;
        };
        let at = |u: f64, v: f64| V3 {
            z,
            ..seen([b.x + u * size[0], b.y + v * size[1], 0.0])
        };
        let p = [at(-0.5, -0.5), at(0.5, -0.5), at(0.5, 0.5), at(-0.5, 0.5)];
        let uv = [
            pos2(0.0, 0.0),
            pos2(1.0, 0.0),
            pos2(1.0, 1.0),
            pos2(0.0, 1.0),
        ];
        picture(painter, cam, (tex.id(), tint), p, uv, 24);
    }
}

/// How much of each pixel lies within the outline, and how deep.
fn cover(outline: &[[f64; 2]], mid: [f64; 2], size: [f64; 2], n: [usize; 2]) -> Vec<(f32, f32)> {
    let step = [0, 1].map(|k| size[k] / n[k] as f64);
    let lo = [0, 1].map(|k| mid[k] - 0.5 * size[k] + 0.5 * step[k]);
    let edge = 0.5 * (step[0] + step[1]);
    // only near the edge does the distance matter
    let reach = 1.2e-3;
    let mut far = vec![reach; n[0] * n[1]];
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = (d[0] * d[0] + d[1] * d[1]).max(1e-18);
        let span = |k: usize| {
            let at = |x: f64| (((x - lo[k]) / step[k]).max(0.0) as usize).min(n[k]);
            at(a[k].min(b[k]) - reach)..(at(a[k].max(b[k]) + reach) + 1).min(n[k])
        };
        for j in span(1) {
            for i in span(0) {
                let p = [lo[0] + i as f64 * step[0], lo[1] + j as f64 * step[1]];
                let q = [p[0] - a[0], p[1] - a[1]];
                let t = ((q[0] * d[0] + q[1] * d[1]) / len2).clamp(0.0, 1.0);
                let off = (q[0] - t * d[0]).hypot(q[1] - t * d[1]);
                let best = &mut far[j * n[0] + i];
                *best = best.min(off);
            }
        }
    }
    let mut out = Vec::with_capacity(far.len());
    for (k, off) in far.into_iter().enumerate() {
        let p = [
            lo[0] + (k % n[0]) as f64 * step[0],
            lo[1] + (k / n[0]) as f64 * step[1],
        ];
        let deep = if inside(outline, p) { off } else { -off };
        out.push((
            (0.5 + deep / edge).clamp(0.0, 1.0) as f32,
            deep as f32 * 1e3,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_has_the_area_of_the_board() {
        let scene = Scene::bat16();
        let (b, size) = board(&scene).unwrap();
        let n = pixels(size);
        let c = cover(&outline(b), [b.x, b.y], size, n);
        let share: f64 = c.iter().map(|c| f64::from(c.0)).sum::<f64>() / c.len() as f64;
        let area = share * size[0] * size[1];
        // four rounded corners of 2 mm are missing
        let want = size[0] * size[1] - (4.0 - std::f64::consts::PI) * 4e-6;
        assert!((area / want - 1.0).abs() < 2e-3, "{area} {want}");
    }
}
