//! One wave crest per element, with delays.

use egui::Color32;
use lab_ui::scene3d::V3;
use lab_ui::Palette;
use sonic_core::{norm, sub, Law, V3 as M3};
use std::f64::consts::TAU;

use super::bounds::Bounds;
use super::slices::ink;
use super::stage::Stage;

/// Head start and heading of one element.
struct Crest {
    /// Unwrapped drive phase over k, metres.
    lead: f64,
    toward: V3,
}

fn crests(law: &Law, els: &[M3], phase: &[f64], wave: f64) -> Vec<Crest> {
    let one = |((p, path), phase): ((&M3, f64), &f64)| {
        // turns the law adds to the path, −¼ to ¾
        let extra = (phase / TAU - path / wave + 0.25).rem_euclid(1.0) - 0.25;
        let toward = match *law {
            Law::TwoFoci { a, b } if path != norm(sub(a, *p)) => sub(b, *p),
            _ => law.target().map_or(law.direction(), |at| sub(at, *p)),
        };
        Crest {
            lead: path + extra * wave,
            toward: V3::from_f64(toward).norm(),
        }
    };
    els.iter().zip(law.paths(els)).zip(phase).map(one).collect()
}

pub(super) struct Fronts<'a> {
    pub law: &'a Law,
    pub els: &'a [M3],
    pub amp: &'a [f64],
    pub phase: &'a [f64],
    pub wave: f64,
    /// Wave periods elapsed.
    pub turns: f64,
    /// Periods between shown crests.
    pub gap: f64,
}

impl Fronts<'_> {
    pub fn draw(&self, stage: &mut Stage, b: &Bounds, pal: &Palette) {
        let crests = crests(self.law, self.els, self.phase, self.wave);
        let leads = crests.iter().map(|c| c.lead);
        let most = leads.clone().fold(f64::NEG_INFINITY, f64::max);
        let least = leads.fold(f64::INFINITY, f64::min);
        let n = self.els.len();
        // crests end past the target
        let there = if b.aimed { norm(b.cut) } else { f64::INFINITY };
        let end = if b.aimed {
            0.3 * there
        } else {
            0.9 * b.top - least
        };
        let gap = self.gap * self.wave;
        // short waves over a long way: draw every so many crests
        let most_crests = (6000.0 / n as f64).max(8.0);
        let gap = gap * ((end + most) / gap / most_crests).ceil().max(1.0);
        let mut path = (self.turns * self.wave).rem_euclid(gap);
        while path - gap > -most {
            path -= gap;
        }
        let sides = match n {
            0..=80 => 9,
            81..=160 => 7,
            _ => 5,
        };
        let color = if pal.dark {
            Color32::from_rgb(190, 235, 255)
        } else {
            Color32::from_rgb(20, 60, 110)
        };
        let far = self.els.iter().map(|e| norm(*e)).fold(0.0, f64::max);
        while path < end {
            // caps pile up near the focus
            let own = 0.13 * (path + most).max(0.0);
            let bowl = own + far * (path / there).abs().min(1.0);
            let pile = (n as f64 * (own / bowl.max(1e-9)).powi(2)).max(1.0) as f32;
            let alpha = (1.0 - 0.3f32.powf(1.0 / pile)).min(0.42);
            // appear at emission, fade past the target
            let out = ((end - path) / (0.8 * end + 1e-9)).clamp(0.0, 1.0) as f32;
            for ((e, amp), crest) in self.els.iter().zip(self.amp).zip(&crests) {
                let r = path + crest.lead;
                if r < 0.3 * self.wave || r > 1.5 * b.top {
                    continue;
                }
                let on = ((r / self.wave - 0.3) as f32).min(1.0);
                let a = alpha * *amp as f32 * on * out;
                if a > 0.004 {
                    let rim = ink(color, a, pal.dark);
                    cap(stage, b.world(*e), crest.toward, b.scale(r), sides, rim);
                }
            }
            path += gap;
        }
    }
}

/// Patch of a sphere of radius `r` about `c`.
fn cap(stage: &mut Stage, c: V3, toward: V3, r: f32, sides: usize, rim: Color32) {
    let u = toward.any_perp();
    let v = toward.cross(u);
    let at = |tilt: f32, k: usize| {
        let (s, q) = (std::f32::consts::TAU * k as f32 / sides as f32).sin_cos();
        let (st, ct) = tilt.sin_cos();
        c + (toward * ct + (u * q + v * s) * st) * r
    };
    let mid = rim.gamma_multiply(0.45);
    let clear = Color32::TRANSPARENT;
    let tip = c + toward * r;
    let z = stage.zone(tip);
    // brighter ring reads as a wavefront
    for k in 0..sides {
        let (p0, p1) = (at(0.1, k), at(0.1, k + 1));
        let (q0, q1) = (at(0.15, k), at(0.15, k + 1));
        z.triangle([tip, p0, p1], [mid, rim, rim]);
        z.quad([p0, q0, q1, p1], [rim, clear, clear, rim]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonic_core::ArraySpec;

    const WAVE: f64 = 8.6e-3;
    const AT: M3 = [0.01, -0.02, 0.09];
    const PAIR: Law = Law::TwoFoci {
        a: AT,
        b: [0.0, 0.0, 0.1],
    };

    /// Path lead is the unwrapped drive phase.
    #[test]
    fn leads_match_the_drive() {
        let els = ArraySpec::default().positions();
        let k = TAU / WAVE;
        for law in [
            Law::Flat,
            Law::Steer {
                theta: 0.4,
                phi: 1.1,
            },
            Law::Focus { at: AT },
            Law::Twin { at: AT },
            Law::Vortex { at: AT, charge: 2 },
            Law::Bottle { at: AT },
            PAIR,
        ] {
            let phase = law.drive(&els, k).phase;
            for (c, p) in crests(&law, &els, &phase, WAVE).iter().zip(&phase) {
                let d = (k * c.lead - p).rem_euclid(TAU);
                assert!(d.min(TAU - d) < 1e-6, "{law:?}: {d}");
            }
        }
        // plain focus: the lead is the distance
        let law = Law::Focus { at: AT };
        let phase = law.drive(&els, k).phase;
        for (c, e) in crests(&law, &els, &phase, WAVE).iter().zip(&els) {
            assert!((c.lead - norm(sub(AT, *e))).abs() < 1e-9);
        }
    }

    /// Rounded phases do not send a crest to the other focus.
    #[test]
    fn each_element_keeps_its_focus() {
        let els = ArraySpec::default().positions();
        let phase = PAIR.drive(&els, TAU / WAVE).quantized(4).phase;
        let crests = crests(&PAIR, &els, &phase, WAVE);
        for (c, path) in crests.iter().zip(PAIR.paths(&els)) {
            let off = (c.lead - path).abs() / WAVE;
            assert!(off < 0.126, "{off} wavelengths from its path");
        }
    }
}
