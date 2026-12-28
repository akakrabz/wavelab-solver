//! Box around array, target and scan.

use egui::{Align2, Pos2};
use lab_ui::scene3d::{v3, Camera, V3};
use lab_ui::{fmt, Palette};
use sonic_core::{Law, Scan, V3 as M3};

use super::stage::{get, Stage};
use super::sum::P;
use crate::setup::Config;

/// What the view is built around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bounds {
    /// World unit and its name.
    pub per_m: f64,
    pub unit: &'static str,
    /// Tick spacing, world units.
    pub step: f32,
    /// Half widths in x, y; metres.
    half: [f64; 2],
    /// Height, metres.
    pub top: f64,
    /// Where the slices cross, metres.
    pub cut: M3,
    /// Reach of the scan about `cut`.
    pub sweep: [f64; 3],
    /// The law has a target point.
    pub aimed: bool,
    /// Distance shown for a mere direction.
    ray: f64,
}

/// Round number at or below `x`.
fn nice(x: f64) -> f64 {
    let p = 10f64.powf(x.log10().floor());
    let m = x / p;
    p * if m >= 4.999 {
        5.0
    } else if m >= 1.999 {
        2.0
    } else {
        1.0
    }
}

/// Largest distance from the middle along one axis.
pub(super) fn farthest(points: &[M3], axis: usize) -> f64 {
    points.iter().map(|p| p[axis].abs()).fold(0.0, f64::max)
}

/// Corner of a box; bits of `i`: x, y, z from `hi`.
pub(super) fn corner(lo: V3, hi: V3, i: usize) -> V3 {
    let pick = |a: usize| get(if i >> a & 1 == 0 { lo } else { hi }, a);
    v3(pick(0), pick(1), pick(2))
}

/// The scan does something to this law.
pub(super) fn scanned(cfg: &Config) -> bool {
    cfg.scan != Scan::Off && cfg.law != Law::Flat
}

/// Aim point at scan phase `s`; none: the scan stands still.
///
/// Steering only has a direction: `ray` out.
fn spot(cfg: &Config, ray: f64, s: Option<f64>) -> M3 {
    let law = s.map_or(cfg.law, |s| cfg.law_at(s));
    let ahead = || law.direction().map(|x| x * ray);
    law.target().unwrap_or_else(ahead)
}

impl Bounds {
    pub fn new(cfg: &Config, wavelength: f64) -> Self {
        let els = cfg.spec.positions();
        let edge = [0, 1].map(|a| farthest(&els, a) + cfg.spec.radius);
        let outer = edge[0].max(edge[1]);
        // beams part beyond the near field
        let wide = 2.0 * outer;
        let reach = (0.375 * wide * wide / wavelength)
            .min(5.0 * wide)
            .max(1.6 * wide)
            .max(16.0 * wavelength);
        let aimed = cfg.law.target().is_some();
        let ray = 0.6 * reach;
        let cut = spot(cfg, ray, None);
        let mut pts = vec![cut];
        if scanned(cfg) {
            pts.extend((0..64).map(|i| spot(cfg, ray, Some(i as f64 / 64.0))));
        } else if let Law::TwoFoci { b, .. } = cfg.law {
            pts.push(b);
        }
        let off: Vec<M3> = pts.iter().map(|p| sonic_core::sub(*p, cut)).collect();
        let top = if aimed {
            1.5 * farthest(&pts, 2)
        } else {
            reach
        };
        let top = top.max(0.8 * outer).max(4.0 * wavelength);
        let tick = nice(top / 5.0);
        // whole ticks high, half ticks wide
        let up = |x: f64, q: f64| (x / q - 1e-6).ceil() * q;
        let half = [0, 1].map(|a| {
            let least = (1.1 * edge[a]).max(1.18 * farthest(&pts, a));
            up(least.max(0.36 * top), 0.5 * tick)
        });
        let (per_m, unit) = if tick >= 0.1999 {
            (1.0, "m")
        } else if tick >= 0.00999 {
            (1e2, "cm")
        } else {
            (1e3, "mm")
        };
        Self {
            per_m,
            unit,
            step: (tick * per_m) as f32,
            half,
            top: up(top, tick),
            cut,
            sweep: [0, 1, 2].map(|a| farthest(&off, a)),
            aimed,
            ray,
        }
    }

    /// Aim point at scan phase `s`, metres.
    pub fn spot(&self, cfg: &Config, s: f64) -> M3 {
        spot(cfg, self.ray, Some(s))
    }

    /// Metres to world.
    pub fn world(&self, p: M3) -> V3 {
        V3::from_f64(p.map(|x| x * self.per_m))
    }

    /// Metres to world, for a computed point.
    pub fn place(&self, p: P) -> V3 {
        self.world(p.map(f64::from))
    }

    pub fn scale(&self, m: f64) -> f32 {
        (m * self.per_m) as f32
    }

    /// Box corners, metres.
    pub fn lo(&self) -> M3 {
        [-self.half[0], -self.half[1], 0.0]
    }

    pub fn hi(&self) -> M3 {
        [self.half[0], self.half[1], self.top]
    }

    /// Middle and radius, world units.
    pub fn ball(&self) -> (V3, f32) {
        let half = self.world([self.half[0], self.half[1], 0.5 * self.top]);
        (v3(0.0, 0.0, half.z), half.len())
    }

    /// Edges and ticks of the box.
    pub fn draw(&self, stage: &mut Stage, pal: &Palette) {
        let (lo, hi) = (self.world(self.lo()), self.world(self.hi()));
        let eye = stage.camera().eye();
        // walls facing us are in front
        let faces_eye = |a: usize, high: bool| {
            if high {
                get(eye, a) > get(hi, a)
            } else {
                get(eye, a) < get(lo, a)
            }
        };
        let edge = Palette::fade(pal.frame, if pal.dark { 0.8 } else { 0.9 });
        for a in 0..3 {
            for i in (0..8).filter(|i| i >> a & 1 == 0) {
                let near = (0..3).any(|b| b != a && faces_eye(b, i >> b & 1 == 1));
                let scene = if near {
                    &mut stage.front
                } else {
                    &mut stage.back
                };
                scene.line(corner(lo, hi, i), corner(lo, hi, i | 1 << a), 1.1, edge);
            }
        }
        self.ticks(stage, pal, lo, hi);
    }

    fn ticks(&self, stage: &mut Stage, pal: &Palette, lo: V3, hi: V3) {
        let cam = *stage.camera();
        let gap = 13.0 / cam.scale_at_target();
        let decimals = usize::from(self.step < 0.999);
        let mut taken: Vec<Pos2> = Vec::new();
        for (a, dir) in [V3::X, V3::Y, V3::Z].into_iter().enumerate() {
            let Some((p, q)) = outer_edge(&cam, lo, hi, a) else {
                continue;
            };
            let (Some((sp, _)), Some((sq, _))) = (cam.project(p), cam.project(q)) else {
                continue;
            };
            // skip an axis seen end-on
            let long = (sp - sq).length();
            if long < 40.0 || cam.forward().dot(dir).abs() > 0.94 {
                continue;
            }
            let off = (p + q) * 0.5 - (lo + hi) * 0.5;
            let out = (off - dir * off.dot(dir)).norm();
            let (from, to) = (get(lo, a), get(hi, a));
            // labels at least 26 px apart
            let n = ((to - from) / self.step).max(1.0);
            let every = (26.0 * n / long).ceil().max(1.0) as i32;
            let first = (from / self.step - 1e-3).ceil() as i32;
            let last = (to / self.step + 1e-3).floor() as i32;
            for i in first..=last {
                let t = i as f32 * self.step;
                let at = p + dir * (t - from);
                stage.front.line(at, at + out * (0.35 * gap), 1.0, pal.weak);
                let label = at + out * gap;
                let Some((s, _)) = cam.project(label).filter(|_| i % every == 0) else {
                    continue;
                };
                if taken.iter().any(|o| (s - *o).length() <= 24.0) {
                    continue;
                }
                taken.push(s);
                let text = fmt::fixed(t as f64, decimals);
                let anchor = Align2::CENTER_CENTER;
                stage
                    .labels
                    .label_ex(label, text, 11.0, pal.weak, anchor, None, true);
            }
            let (away, anchor) = if a == 2 {
                (2.0, Align2::RIGHT_CENTER)
            } else {
                (3.0, Align2::CENTER_CENTER)
            };
            let at = (p + q) * 0.5 + out * (away * gap) + dir * (0.5 * self.step);
            let name = format!("{} / {}", ["x", "y", "z"][a], self.unit);
            stage
                .labels
                .label_ex(at, name, 12.0, pal.weak, anchor, None, true);
        }
    }
}

/// The edge along axis `a` that is outermost on screen.
fn outer_edge(cam: &Camera, lo: V3, hi: V3, a: usize) -> Option<(V3, V3)> {
    let (b, c) = (1 << ((a + 1) % 3), 1 << ((a + 2) % 3));
    let edges = [0, b, c, b | c].into_iter().filter_map(|i| {
        let (p, q) = (corner(lo, hi, i), corner(lo, hi, i | 1 << a));
        let (s, _) = cam.project((p + q) * 0.5)?;
        Some((if a == 2 { -s.x } else { s.y }, p, q))
    });
    let (_, p, q) = edges.reduce(|best, e| if e.0 > best.0 { e } else { best })?;
    Some((p, q))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonic_core::Layout;

    #[test]
    fn box_holds_array_target_and_scan() {
        let mut cfg = Config::default();
        let b = Bounds::new(&cfg, 8.6e-3);
        assert_eq!((b.unit, b.step), ("cm", 2.0));
        assert!(b.top >= 0.12 && b.top <= 0.2, "{}", b.top);
        assert!(b.half[0] > 0.04);
        cfg.scan = Scan::Sector { half_angle: 0.6 };
        let b = Bounds::new(&cfg, 8.6e-3);
        assert!(b.half[0] > 0.0565 && b.sweep[0] > 0.05);
        // tiny medical line, millimetres
        cfg.scan = Scan::Off;
        cfg.spec.layout = Layout::Line { n: 64 };
        cfg.spec.pitch = 0.25e-3;
        cfg.spec.radius = 0.12e-3;
        cfg.law = Law::Focus {
            at: [0.0, 0.0, 0.01],
        };
        let b = Bounds::new(&cfg, 0.5e-3);
        assert_eq!(b.unit, "mm");
        assert!(b.half[0] > 0.008 && b.top > 0.012);
    }

    #[test]
    fn nice_steps() {
        for (x, want) in [(0.03, 0.02), (0.05, 0.05), (1.9, 1.0), (7.0, 5.0)] {
            assert!((nice(x) / want - 1.0).abs() < 1e-9, "{x}");
        }
    }
}
