//! Transducers standing on their board.

use egui::Color32;
use lab_ui::scene3d::{v3, Light, Shadow, V3};
use lab_ui::theme::{mix, shade};
use lab_ui::Palette;
use sonic_core::V3 as M3;

use super::bounds::{corner, farthest, Bounds};
use super::stage::Stage;

/// Hue wheel of even brightness, turns 0…1.
///
/// OKLCH, so no phase looks brighter.
pub(super) fn cycle(dark: bool) -> Vec<Color32> {
    let (l, c) = if dark { (0.74, 0.135) } else { (0.62, 0.14) };
    (0..96)
        .map(|i| {
            let h = std::f32::consts::TAU * (i as f32 / 96.0 + 0.08);
            let (a, b) = (c * h.cos(), c * h.sin());
            let x = (l + 0.396_337_8 * a + 0.215_803_76 * b).powi(3);
            let y = (l - 0.105_561_35 * a - 0.063_854_17 * b).powi(3);
            let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
            let out = |v: f32| {
                let v = v.clamp(0.0, 1.0);
                let s = if v <= 0.003_130_8 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                };
                (255.0 * s).round() as u8
            };
            Color32::from_rgb(
                out(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z),
                out(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z),
                out(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z),
            )
        })
        .collect()
}

/// Colour of a phase in turns.
pub(super) fn hue(cycle: &[Color32], turns: f64) -> Color32 {
    let i = (turns.rem_euclid(1.0) * cycle.len() as f64) as usize;
    // just below zero rounds to a full turn
    cycle[i % cycle.len()]
}

/// The array as it is driven now.
pub(super) struct Board<'a> {
    pub els: &'a [M3],
    /// Face radius, metres.
    pub radius: f64,
    pub phase: &'a [f64],
    pub amp: &'a [f64],
    /// Wave periods elapsed.
    pub turns: f64,
    pub cycle: &'a [Color32],
}

/// Rim direction `k` of a polygon.
fn ring(k: usize, sides: usize) -> V3 {
    let (s, c) = (std::f32::consts::TAU * (k as f32 + 0.5) / sides as f32).sin_cos();
    v3(c, s, 0.0)
}

/// Puts the board behind or before.
const LAYER: f32 = 1e6;

/// Normals of the slab, and which of its corners each face has.
const FACES: [(V3, [usize; 4]); 6] = [
    (V3::Z, [0, 1, 3, 2]),
    (v3(0.0, 0.0, -1.0), [4, 5, 7, 6]),
    (V3::X, [1, 3, 7, 5]),
    (v3(-1.0, 0.0, 0.0), [0, 2, 6, 4]),
    (V3::Y, [2, 3, 7, 6]),
    (v3(0.0, -1.0, 0.0), [0, 1, 5, 4]),
];

impl Board<'_> {
    pub fn draw(&self, stage: &mut Stage, b: &Bounds, pal: &Palette) {
        let cam = *stage.camera();
        let eye = cam.eye();
        let light = Light::new(&cam, &pal.look.sun);
        self.slab(stage, b, pal, &light);
        let scene = &mut stage.under;
        let r = b.scale(self.radius);
        let down = V3::Z * self.tall(b);
        let metal = pal.tint(if pal.dark {
            Color32::from_rgb(150, 156, 168)
        } else {
            Color32::from_rgb(168, 174, 184)
        });
        // walls repeat: light them once
        let walls = [6, 8, 12, 18].map(|sides| {
            (0..sides)
                .map(|k| {
                    let n = (ring(k, sides) + ring(k + 1, sides)).norm();
                    let foot = light.shade(shade(metal, 0.55), n, 0.1);
                    (n, light.shade(metal, n, 0.4), foot)
                })
                .collect::<Vec<_>>()
        });
        let bright = light.shade(metal, V3::Z, 0.3);
        let dull = shade(bright, 0.75);
        for ((e, amp), phase) in self.els.iter().zip(self.amp).zip(self.phase) {
            let c = b.world(*e);
            let Some((_, depth)) = cam.project(c) else {
                continue;
            };
            let px = r * cam.scale_at_target() * cam.distance / depth.max(1e-6);
            let walls = &walls[[5.0, 11.0, 22.0].iter().filter(|x| px >= **x).count()];
            let sides = walls.len();
            let rim = |k: usize| c + ring(k, sides) * r;
            for (k, (n, top, foot)) in walls.iter().enumerate() {
                // only walls that face the eye
                if n.dot(eye - (c + *n * r)) > 0.0 {
                    let (p, q) = (rim(k), rim(k + 1));
                    scene.quad([p, q, q - down, p - down], [*top, *top, *foot, *foot]);
                }
            }
            if eye.z <= 0.0 {
                continue;
            }
            let (hot, base) = self.face(*amp, *phase, pal);
            if sides > 8 {
                let lip = |k: usize| c + ring(k, sides) * (r * 0.84);
                for k in 0..sides {
                    let p = [lip(k), rim(k), rim(k + 1), lip(k + 1)];
                    scene.quad(p, [dull, bright, bright, dull]);
                    scene.triangle([c, p[0], p[3]], [hot, base, base]);
                }
            } else {
                // few pixels: flat polygon
                for k in (1..sides - 2).step_by(2) {
                    let p = [0, k, k + 1, k + 2].map(rim);
                    scene.quad(p, [mix(base, hot, 0.5); 4]);
                }
            }
            // ink would drown tiny elements
            if pal.look.edges > 0.0 && px > 6.0 * pal.look.edges {
                let (w, line) = (pal.look.edges, Palette::fade(pal.ink, 0.8));
                scene.depth_bias = 0.05 * r;
                for k in 0..sides {
                    scene.line(rim(k), rim(k + 1), w, line);
                }
                scene.depth_bias = 0.0;
            }
        }
    }

    /// Element height, world units.
    fn tall(&self, b: &Bounds) -> f32 {
        (1.3 * b.scale(self.radius)).max(0.004 * b.scale(b.top))
    }

    /// Half widths, top and foot of the slab.
    fn size(&self, b: &Bounds) -> (f32, f32, f32, f32) {
        let far = |a: usize| farthest(self.els, a) + 1.9 * self.radius;
        let tall = self.tall(b);
        let (x, y) = (b.scale(far(0)), b.scale(far(1).max(0.06 * far(0))));
        let foot = -tall - (0.35 * tall).max(0.006 * b.scale(b.top));
        (x, y, -tall, foot)
    }

    /// Ground the board lies on, world z.
    pub fn ground(&self, b: &Bounds) -> f32 {
        self.size(b).3
    }

    /// Slab corners, top then foot.
    pub fn corners(&self, b: &Bounds) -> [V3; 8] {
        let (x, y, top, foot) = self.size(b);
        std::array::from_fn(|i| corner(v3(-x, -y, top), v3(x, y, foot), i))
    }

    /// Slab and elements into a shadow.
    pub fn cast(&self, shadow: &mut Shadow, b: &Bounds) {
        let c = self.corners(b);
        for (_, face) in FACES {
            shadow.face(&face.map(|i| c[i]), 1.0);
        }
        let (r, down) = (b.scale(self.radius), V3::Z * self.tall(b));
        for e in self.els {
            let p = b.world(*e);
            let disc: [V3; 12] = std::array::from_fn(|k| p + ring(k, 12) * r);
            shadow.face(&disc, 1.0);
            for k in 0..12 {
                let (a, z) = (disc[k], disc[(k + 1) % 12]);
                shadow.face(&[a, z, z - down, a - down], 1.0);
            }
        }
    }

    /// Centre and edge colour of a face.
    fn face(&self, amp: f64, phase: f64, pal: &Palette) -> (Color32, Color32) {
        if amp <= 0.0 {
            let g = if pal.dark { 74 } else { 150 };
            return (Color32::from_gray(g), Color32::from_gray(g - 14));
        }
        let turn = phase / std::f64::consts::TAU;
        let hue = hue(self.cycle, turn);
        let now = ((self.turns + turn) * std::f64::consts::TAU).cos() as f32;
        // brightness follows the drive voltage
        let up = 0.5 + 0.5 * now * amp as f32;
        let (low, glow) = if pal.dark {
            (shade(hue, 0.42), mix(hue, Color32::WHITE, 0.45))
        } else {
            (mix(hue, Color32::BLACK, 0.3), mix(hue, Color32::WHITE, 0.6))
        };
        (mix(shade(hue, 0.75), glow, up), mix(low, hue, up))
    }

    fn slab(&self, stage: &mut Stage, b: &Bounds, pal: &Palette, light: &Light) {
        let color = pal.tint(if pal.dark {
            Color32::from_rgb(26, 62, 52)
        } else {
            Color32::from_rgb(120, 170, 148)
        });
        let ink = Palette::fade(pal.ink, 0.8);
        let (x, y, top, foot) = self.size(b);
        let corners = self.corners(b);
        let cam = stage.camera();
        let eye = cam.eye();
        // a thin slab takes thinner ink
        let thin = 0.25 * (top - foot) * cam.scale_at_target();
        let edge = pal.look.edges.min(thin);
        let layer = if eye.z > top { -LAYER } else { LAYER };
        let scene = &mut stage.under;
        for (n, face) in FACES {
            let p = face.map(|i| corners[i]);
            if n.dot(eye - (p[0] + p[2]) * 0.5) <= 0.0 {
                continue;
            }
            scene.depth_bias = layer;
            scene.quad(p, [light.shade(color, n, 0.15); 4]);
            if pal.look.edges > 0.0 {
                scene.depth_bias = layer + 4.0 * (x + y);
                for i in 0..4 {
                    scene.line(p[i], p[(i + 1) % 4], edge, ink);
                }
            }
        }
        scene.depth_bias = 0.0;
    }
}
