//! J-pole: a half-wave wire fed at its end through a shorted section.
//!
//! The section is two round wires side by side, a quarter wave long, shorted
//! at the bottom. The feeder taps it a little above the short. The section is
//! treated with the exact equations of a lossless line; the radiator is an
//! approximation, see [`JPole::end_impedance`].
//!
//! Heights are measured from the bar that shorts the section. By symmetry the
//! voltage is zero in the middle of that bar, so half the spacing counts as
//! line below height 0. NEC-2 agrees: what the bar adds grows as half its
//! length.

use crate::{swr, z_to_gamma, C0, C64, ETA0};
use std::f64::consts::{PI, TAU};

/// Impedance of a half-wave sinusoidal current at its maximum, ohms.
///
/// `(η₀/4π)·[Cin(2π) + j·Si(2π)]`; the real part is the 73 Ω of the dipole.
pub const HALF_WAVE_Z: C64 = C64::new(73.07901, 42.515115);

const J: C64 = C64::new(0.0, 1.0);

/// Characteristic impedance of two equal round wires side by side.
///
/// `(η₀/π)·acosh(s/2a)`, times the velocity factor of what is around them.
/// `spacing` is from centre to centre.
pub fn two_wire_impedance(diameter: f64, spacing: f64, velocity_factor: f64) -> f64 {
    ETA0 / PI * (spacing / diameter).max(1.0).acosh() * velocity_factor
}

/// Dimensions of a J-pole, all in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JPole {
    /// Of both wires.
    pub diameter: f64,
    /// Between the centres of the section's wires.
    pub spacing: f64,
    /// Of waves on the section.
    pub velocity_factor: f64,
    /// Wire above the section.
    pub radiator: f64,
    /// Bar to the open top.
    pub section: f64,
    /// Bar to the feed point.
    pub tap: f64,
}

/// Voltage and current at one place, peak phasors.
///
/// V is between the section's wires, or that of the radiator. I flows up the
/// long wire; the short wire carries −I.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    pub v: C64,
    pub i: C64,
}

/// Section and tap that match, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JMatch {
    pub section: f64,
    pub tap: f64,
}

impl JPole {
    /// Characteristic impedance of the section.
    pub fn section_z(&self) -> f64 {
        two_wire_impedance(self.diameter, self.spacing, self.velocity_factor).max(1e-3)
    }

    /// `ln(l/a)`, kept where the thin-wire formulas make sense.
    fn thinness(&self) -> f64 {
        (2.0 * self.radiator / self.diameter).ln().max(1.75)
    }

    /// Voltage at the open end over the current in the middle, ohms.
    ///
    /// A single thin wire of length `l` and radius `a` has the average
    /// characteristic impedance `60·(ln(2l/a) − 1)`, half of Schelkunoff's
    /// value for a dipole with such arms. That would be the answer if the
    /// short wire stayed at zero volts. If the two wires of the section
    /// carried opposite voltages it would be twice that. Real J-poles are in
    /// between: 21 models in NEC-2 gave 1.37 to 1.61 times, 1.48 on average.
    pub fn end_reference(&self) -> f64 {
        90.0 * (self.thinness() + 2f64.ln() - 1.0)
    }

    /// The radiator's phase beyond its length, radians.
    ///
    /// Charge at the ends makes a wire resonate a little short of λ/2:
    /// `2X/Zₐ` with `X` = 42.5 Ω and `Zₐ = 120·(ln(l/a) − 1)` of a dipole.
    fn end_effect(&self) -> f64 {
        2.0 * HALF_WAVE_Z.im / (120.0 * (self.thinness() - 1.0))
    }

    /// Length at which the radiator's end impedance is a pure resistance.
    pub fn resonant_radiator(&self, freq_hz: f64) -> f64 {
        let half = 0.5 * C0 / freq_hz;
        // the end effect depends on the length, a little
        let mut out = *self;
        out.radiator = half;
        for _ in 0..20 {
            out.radiator = half * (1.0 - out.end_effect() / PI);
        }
        out.radiator
    }

    /// Loss and phase of the radiator, seen as an open line.
    fn radiator_gl(&self, freq_hz: f64) -> C64 {
        let phase = TAU * freq_hz / C0 * self.radiator + self.end_effect();
        C64::new(HALF_WAVE_Z.re / self.end_reference(), phase)
    }

    /// Impedance of the radiator at its lower end.
    ///
    /// The wire as an open line that loses what it radiates:
    /// `Zₐ·coth(R/Zₐ + jβl)` with `R` = 73.1 Ω, so close to `Zₐ²/R` at
    /// resonance. An approximation: against NEC-2 the resistance is right
    /// within about 20 %, 2 to 7 kΩ for the usual wires.
    pub fn end_impedance(&self, freq_hz: f64) -> C64 {
        self.end_reference() / self.radiator_gl(freq_hz).tanh()
    }

    /// Phase constant of the section.
    fn beta(&self, freq_hz: f64) -> f64 {
        TAU * freq_hz / (C0 * self.velocity_factor)
    }

    /// Line from the middle of the bar to one of its ends.
    pub fn half_bar(&self) -> f64 {
        0.5 * self.spacing
    }

    /// Phase of the section from the point of no voltage up to `height`.
    fn phase(&self, freq_hz: f64, height: f64) -> f64 {
        self.beta(freq_hz) * (height + self.half_bar())
    }

    /// What the radiator looks like from `d` below the top of the section.
    fn down_from_top(&self, freq_hz: f64, d: f64) -> C64 {
        let (z, load) = (self.section_z(), self.end_impedance(freq_hz));
        let (sin, cos) = (self.beta(freq_hz) * d).sin_cos();
        z * (load * cos + J * z * sin) / (z * cos + J * load * sin)
    }

    /// Impedance between the wires at the tap.
    ///
    /// The shorted piece below it, in parallel with the rest.
    pub fn input_impedance(&self, freq_hz: f64) -> C64 {
        let above = self.down_from_top(freq_hz, self.section - self.tap);
        let (sin, cos) = self.phase(freq_hz, self.tap).sin_cos();
        // jZ·tan βd ∥ above, without the tangent's pole
        let short = J * self.section_z() * sin;
        above * short / (above * cos + short)
    }

    /// Standing-wave ratio on a feeder.
    pub fn swr(&self, freq_hz: f64, feeder: f64) -> f64 {
        swr(z_to_gamma(self.input_impedance(freq_hz) / feeder).norm())
    }

    /// Section and tap that match the feeder exactly; `None` if none do.
    ///
    /// The load moves down the section until its conductance is the feeder's.
    /// The shorted piece below then takes away the rest, as a stub does. Of
    /// all solutions the one with the lowest tap, if the bar leaves room for it.
    pub fn exact_match(&self, freq_hz: f64, feeder: f64) -> Option<JMatch> {
        let z = self.section_z();
        let gamma = z_to_gamma(self.end_impedance(freq_hz) / z);
        let (m, g) = (gamma.norm(), z / feeder);
        // Re y = (1 − m²)/(1 + m² + 2m·cos φ) = g
        let c = ((1.0 - m * m) / g - 1.0 - m * m) / (2.0 * m);
        if !(-1.0..=1.0).contains(&c) {
            return None;
        }
        let beta = self.beta(freq_hz);
        let solve = |phi: f64| {
            let down = (gamma.arg() - phi).rem_euclid(TAU) / (2.0 * beta);
            let here = C64::from_polar(m, phi);
            let y = (1.0 - here) / (1.0 + here);
            let tap = 1f64.atan2(y.im) / beta - self.half_bar();
            JMatch {
                section: down + tap,
                tap,
            }
        };
        let (a, b) = (solve(c.acos()), solve(-c.acos()));
        let m = if a.tap < b.tap { a } else { b };
        (m.tap > 0.0).then_some(m)
    }

    /// The tap with the lowest SWR for this section.
    ///
    /// SWR 1 only if the section has the right length for it too.
    pub fn best_tap(&self, freq_hz: f64, feeder: f64) -> f64 {
        let at = |tap: f64| {
            let z = JPole { tap, ..*self }.input_impedance(freq_hz);
            z_to_gamma(z / feeder).norm()
        };
        const N: usize = 400;
        let step = self.section / N as f64;
        let k = (1..=N)
            .min_by(|a, b| at(*a as f64 * step).total_cmp(&at(*b as f64 * step)))
            .unwrap_or(1) as f64;
        let (lo, hi) = ((k - 1.0) * step, ((k + 1.0) * step).min(self.section));
        lowest(lo, hi, at)
    }

    /// Frequency within 20 % of `freq_hz` where the SWR has its lowest dip.
    ///
    /// `None` if it only falls toward one end.
    pub fn best_frequency(&self, freq_hz: f64, feeder: f64) -> Option<f64> {
        const N: i32 = 200;
        let at = |k: i32| freq_hz * (1.0 + 0.2 * f64::from(k) / f64::from(N));
        let k = (-N..=N)
            .min_by(|a, b| {
                self.swr(at(*a), feeder)
                    .total_cmp(&self.swr(at(*b), feeder))
            })
            .filter(|k| k.abs() < N)?;
        Some(lowest(at(k - 1), at(k + 1), |f| self.swr(f, feeder)))
    }

    /// Frequencies around `freq_hz` between which the SWR stays below `limit`.
    pub fn band(&self, freq_hz: f64, feeder: f64, limit: f64) -> Option<(f64, f64)> {
        let good = |f: f64| self.swr(f, feeder) <= limit;
        if !good(freq_hz) {
            return None;
        }
        let edge = |way: f64| {
            let step = 1e-3 * freq_hz;
            let far = (1..=900).find(|k| !good(freq_hz + way * f64::from(*k) * step))?;
            let (mut a, mut b) = (f64::from(far - 1), f64::from(far));
            for _ in 0..40 {
                let mid = 0.5 * (a + b);
                *(if good(freq_hz + way * mid * step) {
                    &mut a
                } else {
                    &mut b
                }) = mid;
            }
            Some(freq_hz + way * a * step)
        };
        Some((edge(-1.0)?, edge(1.0)?))
    }

    /// Voltage and current at height `z` over the bar, for `watts` radiated.
    ///
    /// Both are continuous where the section ends and the radiator begins. At
    /// the tap the current jumps by the feeder's.
    pub fn standing(&self, freq_hz: f64, watts: f64, z: f64) -> Standing {
        let load = self.end_impedance(freq_hz);
        let zs = self.section_z();
        // P = ½|V|²·Re(1/Z)
        let top = (2.0 * watts / load.inv().re).sqrt();
        let down = |z: f64| {
            let (sin, cos) = (self.beta(freq_hz) * (self.section - z)).sin_cos();
            Standing {
                v: top * (cos + J * zs / load * sin),
                i: top * (cos / load + J / zs * sin),
            }
        };
        if z > self.section {
            let gl = self.radiator_gl(freq_hz);
            let left = ((self.section + self.radiator - z) / self.radiator).clamp(0.0, 1.0);
            let all = gl.cosh();
            return Standing {
                v: top * (gl * left).cosh() / all,
                i: top / self.end_reference() * (gl * left).sinh() / all,
            };
        }
        if z >= self.tap {
            return down(z);
        }
        let v = down(self.tap).v;
        let (sin, cos) = self.phase(freq_hz, z).sin_cos();
        let whole = self.phase(freq_hz, self.tap).sin();
        // a tap λ/2 up sees the short: no finite answer
        let whole = if whole.abs() < 1e-9 { 1e-9 } else { whole };
        Standing {
            v: v * sin / whole,
            i: v * cos / whole * J / zs,
        }
    }
}

/// Lowest point of a function with one valley between `lo` and `hi`.
fn lowest(mut lo: f64, mut hi: f64, f: impl Fn(f64) -> f64) -> f64 {
    let r = 0.5 * (5f64.sqrt() - 1.0);
    let (mut a, mut b) = (hi - r * (hi - lo), lo + r * (hi - lo));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..60 {
        if fa < fb {
            (hi, b, fb) = (b, a, fa);
            a = hi - r * (hi - lo);
            fa = f(a);
        } else {
            (lo, a, fa) = (a, b, fb);
            b = lo + r * (hi - lo);
            fb = f(b);
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input_impedance, Element};

    const F: f64 = 146e6;

    /// 3/8 inch rods, 1.2 inch apart, as L. B. Cebik's J-pole for 146 MHz.
    fn rods() -> JPole {
        let mut j = JPole {
            diameter: 9.525e-3,
            spacing: 30.48e-3,
            velocity_factor: 1.0,
            radiator: 1.0,
            section: 0.25 * C0 / F - 0.5 * 30.48e-3,
            tap: 0.04,
        };
        j.radiator = j.resonant_radiator(F);
        j
    }

    #[test]
    fn section_impedance() {
        // acosh 3.2 = ln(3.2 + √9.24) = 1.830939; × 119.9169
        assert!((rods().section_z() - 219.56).abs() < 0.01);
        // far apart: 120·ln(s/a), here s/a = 100
        let z = two_wire_impedance(2.0, 100.0, 1.0);
        assert!((z - 119.9169 * 100f64.ln()).abs() < 0.02);
        assert!((two_wire_impedance(2.0, 100.0, 0.8) / z - 0.8).abs() < 1e-12);
        // wires that touch
        assert_eq!(two_wire_impedance(2.0, 2.0, 1.0), 0.0);
        assert_eq!(two_wire_impedance(2.0, 1.0, 1.0), 0.0);
    }

    #[test]
    fn half_wave_resistance_is_the_dipoles() {
        let r = Element::Dipole { len_wl: 0.5 }.resistance().unwrap().at_max;
        assert!((r - HALF_WAVE_Z.re).abs() < 2e-3, "{r}");
    }

    #[test]
    fn end_impedance_at_resonance() {
        let j = rods();
        // l/a = 204.2: Zₐ = 90·(ln 408.4 − 1) = 451.1
        assert!((j.radiator / (C0 / F) - 0.4737).abs() < 2e-4);
        assert!((j.end_reference() - 451.1).abs() < 0.2);
        let z = j.end_impedance(F);
        // Zₐ²/R, times x·coth x with x = R/Zₐ = 0.162: +0.9 %
        assert!((z.re / (451.1f64.powi(2) / 73.079 * 1.00873) - 1.0).abs() < 2e-3);
        assert!(z.im.abs() < 1e-6 * z.re);
        // too long: like an open line past λ/2, capacitive
        assert!(j.end_impedance(1.02 * F).im < 0.0);
        assert!(j.end_impedance(0.98 * F).im > 0.0);
    }

    /// The tap is on the same line equations as the rest of the lab.
    #[test]
    fn tap_is_stub_and_line_in_parallel() {
        let j = JPole {
            velocity_factor: 0.9,
            ..rods()
        };
        for f in [0.93 * F, F, 1.04 * F] {
            let wl = 0.9 * C0 / f;
            let z = j.section_z();
            let above = input_impedance(j.end_impedance(f) / z, (j.section - j.tap) / wl);
            let below = input_impedance(C64::new(0.0, 0.0), (j.tap + 0.5 * j.spacing) / wl);
            let want = above * below / (above + below) * z;
            assert!((j.input_impedance(f) - want).norm() < 1e-8 * want.norm());
        }
    }

    /// λ/4 and a pure resistance: V along the section goes as sin βd, so the
    /// same power needs R·sin² βd.
    #[test]
    fn resistance_goes_with_the_sine_squared() {
        let mut j = rods();
        let r = j.end_impedance(F).re;
        for tap in [0.02, 0.04, 0.08, 0.2, 0.4] {
            j.tap = tap;
            let d = j.beta(F) * (tap + 0.5 * j.spacing);
            let want = r * d.sin().powi(2);
            // Re Y is exact; X makes the series resistance a little lower
            let y = j.input_impedance(F).inv();
            let x = (j.section_z() / r).powi(2) * d.tan().powi(-2);
            assert!((1.0 / y.re / want - 1.0).abs() < 1.1 * x + 1e-9, "{tap}");
        }
        // the ends: a short, and the whole load
        j.tap = -j.half_bar();
        assert_eq!(j.input_impedance(F).norm(), 0.0);
        j.tap = j.section;
        let z = j.input_impedance(F);
        assert!((z - j.end_impedance(F)).norm() < 1e-6 * r);
    }

    #[test]
    fn exact_match_matches() {
        for (scale, vf, feeder) in [
            (1.0, 1.0, 50.0),
            (0.96, 1.0, 50.0),
            (1.05, 0.82, 75.0),
            (1.0, 0.95, 300.0),
        ] {
            let mut j = rods();
            j.radiator *= scale;
            j.velocity_factor = vf;
            let m = j.exact_match(F, feeder).unwrap();
            (j.section, j.tap) = (m.section, m.tap);
            assert!(0.0 < m.tap && m.tap < m.section, "{m:?}");
            assert!((j.input_impedance(F) - feeder).norm() < 1e-6 * feeder);
            assert!((j.best_tap(F, feeder) - m.tap).abs() < 1e-5);
        }
        // no point of the section has so little resistance
        assert_eq!(rods().exact_match(F, 1e6), None);
    }

    /// By hand for 50 Ω: sin² βd = 50/2809 gives βd = 0.1338, 4.37 cm from
    /// the middle of the bar, 2.85 cm over it, with some reactance left.
    #[test]
    fn tap_for_two_metres() {
        let j = rods();
        let tap = j.best_tap(F, 50.0);
        assert!((tap - 0.0285).abs() < 5e-4, "{tap}");
        let j = JPole { tap, ..j };
        // λ/4 is a little too short with a tap: 50 + j29 Ω
        assert!((j.swr(F, 50.0) - 1.773).abs() < 2e-3);
        let m = j.exact_match(F, 50.0).unwrap();
        let j = JPole {
            section: m.section,
            tap: m.tap,
            ..j
        };
        let (lo, hi) = j.band(F, 50.0, 2.0).unwrap();
        assert!((j.swr(lo, 50.0) - 2.0).abs() < 1e-3);
        assert!((j.swr(hi, 50.0) - 2.0).abs() < 1e-3);
        let best = j.best_frequency(1.03 * F, 50.0).unwrap();
        assert!((best / F - 1.0).abs() < 1e-4);
        assert_eq!(j.best_frequency(1.3 * F, 50.0), None);
        assert_eq!(j.band(0.9 * F, 50.0, 2.0), None);
    }

    /// Section, tap and SWR 2 bandwidth that NEC-2 finds for 50 Ω at 146 MHz
    /// with the same wires and radiator, both feed leads and the bar included.
    ///
    /// L. B. Cebik's rods, from NEC-4: 49.5 cm, 3.6 cm, long wire 1.47 m.
    #[test]
    fn close_to_nec() {
        for (diameter, spacing, section, tap, band) in [
            (9.525e-3, 0.03048, 0.4973, 0.0370, 5.5e6),
            (15.9e-3, 0.045, 0.4911, 0.0437, 6.5e6),
            (2e-3, 0.02, 0.5150, 0.0316, 4.5e6),
            (12.7e-3, 0.04, 0.4937, 0.0406, 6.0e6),
        ] {
            let mut j = JPole {
                diameter,
                spacing,
                ..rods()
            };
            j.radiator = j.resonant_radiator(F);
            let m = j.exact_match(F, 50.0).unwrap();
            assert!((m.section / section - 1.0).abs() < 0.05, "{m:?}");
            assert!((m.tap / tap - 1.0).abs() < 0.23, "{m:?}");
            (j.section, j.tap) = (m.section, m.tap);
            let (lo, hi) = j.band(F, 50.0, 2.0).unwrap();
            assert!(((hi - lo) / band - 1.0).abs() < 0.05, "{}", hi - lo);
        }
    }

    #[test]
    fn standing_waves_join() {
        let mut j = rods();
        for scale in [0.96, 1.0, 1.05] {
            j.section = scale * 0.25 * C0 / F;
            j.tap = 0.05;
            let at = |z: f64| j.standing(F, 1.0, z);
            let near = |a: C64, b: C64, by: f64| (a - b).norm() < by;
            let (e, top) = (1e-9, j.section);
            assert!(near(at(top - e).v, at(top + e).v, 1e-5));
            assert!(near(at(top - e).i, at(top + e).i, 1e-7));
            assert!(near(at(j.tap - e).v, at(j.tap).v, 1e-5));
            // V = 0 in the bar, I = 0 at the tip
            assert_eq!(at(-j.half_bar()).v.norm(), 0.0);
            assert_eq!(at(top + j.radiator).i.norm(), 0.0);
            // the feeder brings the watt and the missing current
            let feed = at(j.tap).i - at(j.tap - e).i;
            let v = at(j.tap).v;
            assert!((0.5 * (v * feed.conj()).re - 1.0).abs() < 1e-6);
            assert!((v / feed - j.input_impedance(F)).norm() < 1e-4);
        }
    }

    /// The maximum of the current is in the middle of the radiator, with
    /// ½·|I|²·73 Ω = 1 W; the voltage has its maxima at both ends of it.
    #[test]
    fn where_the_maxima_are() {
        let j = rods();
        let at = |z: f64| j.standing(F, 1.0, z);
        let mid = at(j.section + 0.5 * j.radiator);
        assert!((mid.i.norm() / (2.0f64 / 73.079).sqrt() - 1.0).abs() < 0.01);
        assert!(mid.v.norm() < 0.1 * at(j.section).v.norm());
        assert!((at(j.section).v.norm() / (2.0 * 2809.0f64).sqrt() - 1.0).abs() < 5e-3);
        assert!(at(j.section).i.norm() < 0.2 * mid.i.norm());
        let tip = at(j.section + j.radiator).v.norm();
        assert!((tip / at(j.section).v.norm() - 1.0).abs() < 0.02);
        // opposite ways in the long wire of the section and the radiator
        assert!((at(0.0).i * mid.i.conj()).re < 0.0);
    }

    #[test]
    fn odd_sizes_give_numbers() {
        for diameter in [1e-4, 0.1] {
            for f in [1e6, F, 1e11] {
                let wl = C0 / f;
                for (section, tap) in [(0.1, 1e-3), (0.4, 0.4), (0.25, 0.25)] {
                    let j = JPole {
                        diameter,
                        spacing: 1.1 * diameter,
                        velocity_factor: 0.5,
                        radiator: 0.6 * wl,
                        section: section * wl,
                        tap: tap * wl,
                    };
                    let z = j.input_impedance(f);
                    assert!(z.re > -1e-9 && z.im.is_finite(), "{j:?}: {z}");
                    assert!(j.swr(f, 50.0) >= 1.0);
                    assert!(j.best_tap(f, 50.0) > 0.0);
                    if let Some(best) = j.best_frequency(f, 50.0) {
                        assert!((0.8..1.2).contains(&(best / f)), "{best}");
                    }
                    j.band(f, 50.0, 2.0);
                    for k in 0..=20 {
                        let s = j.standing(f, 1.0, (0.6 + section) * wl * f64::from(k) / 20.0);
                        assert!(s.v.is_finite() && s.i.is_finite(), "{j:?} {k}");
                    }
                }
            }
        }
    }
}
