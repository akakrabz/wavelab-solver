//! Adaptive Smith-chart grid, no GUI types.
//!
//! Lines stay where neighbours are `MIN_PX` apart:
//! |dΓ/dz| = 2 / ((1+r)² + x²).

use rf_core::{gamma_to_z, wrap_pi, z_to_gamma, C64};
use std::f64::consts::{PI, TAU};

/// Circular arc: `center + radius·e^{jθ}`.
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub center: C64,
    pub radius: f64,
    pub start: f64,
    /// Signed sweep in radians.
    pub sweep: f64,
}

impl Arc {
    pub fn full(center: C64, radius: f64) -> Self {
        Self {
            center,
            radius,
            start: 0.0,
            sweep: TAU,
        }
    }

    /// Point at parameter `t` in 0..=1.
    pub fn at(&self, t: f64) -> C64 {
        self.center + C64::from_polar(self.radius, self.start + self.sweep * t)
    }

    /// Image under Γ → −Γ (admittance chart).
    pub fn mirrored(&self) -> Self {
        Self {
            center: -self.center,
            start: self.start + PI,
            ..*self
        }
    }

    /// Circle about the origin: constant |Γ|.
    pub fn swr_circle(mag: f64) -> Self {
        Self::full(C64::new(0.0, 0.0), mag)
    }
}

/// Whole constant-resistance circle.
pub fn r_circle(r: f64) -> Arc {
    Arc::full(C64::new(r / (1.0 + r), 0.0), 1.0 / (1.0 + r))
}

/// Constant-resistance circle for |x| ≤ `x_max`.
fn r_arc(r: f64, x_max: f64) -> Arc {
    let c = C64::new(r / (1.0 + r), 0.0);
    let end = z_to_gamma(C64::new(r, x_max)) - c;
    let phi = end.arg();
    Arc {
        center: c,
        radius: 1.0 / (1.0 + r),
        start: phi,
        sweep: TAU - 2.0 * phi,
    }
}

/// Constant-reactance arc, r from 0 to `r_max`.
///
/// `None` runs to Γ = 1.
pub fn x_arc(x: f64, r_max: Option<f64>) -> Arc {
    let c = C64::new(1.0, 1.0 / x);
    let a0 = (z_to_gamma(C64::new(0.0, x)) - c).arg();
    let a1 = match r_max {
        Some(r) => (z_to_gamma(C64::new(r, x)) - c).arg(),
        None => -x.signum() * PI / 2.0,
    };
    Arc {
        center: c,
        radius: 1.0 / x.abs(),
        start: a0,
        sweep: wrap_pi(a1 - a0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Resistance,
    Reactance,
}

/// One grid line, ready to draw.
#[derive(Clone, Copy, Debug)]
pub struct GridLine {
    pub family: Family,
    /// r, or signed x.
    pub value: f64,
    pub arc: Arc,
    /// 0 just appearing, 1 established.
    pub strength: f32,
    /// Value step of this line's tier.
    pub step: f64,
    /// Natural label spot: axis or rim.
    pub anchor: C64,
    /// Neighbours at the anchor are far enough.
    pub label_at_anchor: bool,
}

impl GridLine {
    /// Pixels to the neighbours at `z`, for `scale` pixels per unit of Γ.
    pub fn spacing_at(&self, z: C64, scale: f64) -> f64 {
        spacing(self.step, z, scale)
    }
}

fn spacing(step: f64, z: C64, scale: f64) -> f64 {
    2.0 * step * scale / ((1.0 + z.re) * (1.0 + z.re) + z.im * z.im)
}

/// Least pixels between neighbours.
const MIN_PX: f64 = 26.0;
/// Pixels to the neighbours that a line needs to be labelled.
pub const LABEL_PX: f64 = 40.0;

/// Value steps; each divides the next.
const STEPS: [f64; 15] = [
    1e-4, 2e-4, 1e-3, 2e-3, 1e-2, 2e-2, 0.1, 0.2, 1.0, 2.0, 10.0, 20.0, 100.0, 200.0, 1000.0,
];

/// Build the impedance grid for one frame, with `scale` pixels per unit of Γ.
///
/// `window` holds the lower left and upper right corner of what is in view.
/// Excludes unit circle and real axis.
pub fn build(scale: f64, window: (C64, C64)) -> Vec<GridLine> {
    let mut out = Vec::new();
    let Some(seen) = Bounds::of(window) else {
        return out;
    };
    for (k, &step) in STEPS.iter().enumerate() {
        let next = STEPS.get(k + 1);
        let tier = Tier {
            step,
            per: next.map_or(5, |s| (s / step).round() as i64),
            scale,
            budget: 2.0 * step * scale / MIN_PX,
        };
        if tier.budget > 1.0 {
            tier.circles(&seen, &mut out);
            tier.arcs(&seen, &mut out);
        }
    }
    out
}

/// The lines of one step, without those of the next.
struct Tier {
    step: f64,
    /// Steps that make one of the next.
    per: i64,
    scale: f64,
    /// Neighbours are far enough apart where (1+r)² + x² is below this.
    budget: f64,
}

impl Tier {
    /// Constant-resistance circles.
    fn circles(&self, seen: &Bounds, out: &mut Vec<GridLine>) {
        let most = self.budget.sqrt() - 1.0;
        for r in self.values(seen.r.0, seen.r.1.min(most)) {
            let room = self.budget - (1.0 + r) * (1.0 + r);
            let x = self.extent(room.max(0.0).sqrt());
            if x > 0.0 && seen.x.0 <= x && seen.x.1 >= -x {
                out.push(self.line(Family::Resistance, r, r_arc(r, x)));
            }
        }
    }

    /// Constant-reactance arcs, both signs.
    fn arcs(&self, seen: &Bounds, out: &mut Vec<GridLine>) {
        let most = (self.budget - 1.0).sqrt();
        for x in self.values(seen.x.0.max(-most), seen.x.1.min(most)) {
            let room = self.budget - x * x;
            let r = self.extent(room.max(0.0).sqrt() - 1.0);
            if r > 0.0 && seen.r.0 <= r {
                out.push(self.line(Family::Reactance, x, x_arc(x, Some(r))));
            }
        }
    }

    fn values(&self, lo: f64, hi: f64) -> impl Iterator<Item = f64> {
        let (step, per) = (self.step, self.per);
        let (first, last) = ((lo / step).ceil() as i64, (hi / step).floor() as i64);
        (first..=last)
            .filter(move |n| n % per != 0)
            .map(move |n| n as f64 * step)
    }

    /// Round an extent down, to the next step if it reaches that far.
    fn extent(&self, m: f64) -> f64 {
        let up = self.step * self.per as f64;
        let to = |step: f64| (m / step).floor() * step;
        if m >= up {
            to(up)
        } else {
            to(self.step)
        }
    }

    fn line(&self, family: Family, value: f64, arc: Arc) -> GridLine {
        let z = match family {
            Family::Resistance => C64::new(value, 0.0),
            Family::Reactance => C64::new(0.0, value),
        };
        let spacing = spacing(self.step, z, self.scale);
        GridLine {
            family,
            value,
            arc,
            strength: ((spacing / MIN_PX - 1.0) / 2.0).clamp(0.0, 1.0) as f32,
            step: self.step,
            anchor: z_to_gamma(z),
            label_at_anchor: spacing >= LABEL_PX,
        }
    }
}

/// Ranges of r and x in view.
struct Bounds {
    r: (f64, f64),
    x: (f64, f64),
}

impl Bounds {
    /// `None` when the disk is offscreen.
    fn of((lo, hi): (C64, C64)) -> Option<Bounds> {
        let inside = |g: C64| g.re >= lo.re && g.re <= hi.re && g.im >= lo.im && g.im <= hi.im;
        if lo.re <= -1.0 && lo.im <= -1.0 && hi.re >= 1.0 && hi.im >= 1.0 {
            return Some(Bounds {
                r: (0.0, f64::INFINITY),
                x: (f64::NEG_INFINITY, f64::INFINITY),
            });
        }
        let mut b = Bounds {
            r: (f64::INFINITY, 0.0),
            x: (f64::INFINITY, f64::NEG_INFINITY),
        };
        let mut any = false;
        let mut take = |g: C64| {
            let z = gamma_to_z(g);
            if z.re.is_finite() && z.im.is_finite() {
                b.r = (b.r.0.min(z.re), b.r.1.max(z.re));
                b.x = (b.x.0.min(z.im), b.x.1.max(z.im));
                any = true;
            }
        };
        // harmonic: extremes sit on the boundary
        const N: usize = 96;
        for i in 0..=N {
            let t = i as f64 / N as f64;
            let xs = lo.re + (hi.re - lo.re) * t;
            let ys = lo.im + (hi.im - lo.im) * t;
            for g in [
                C64::new(xs, lo.im),
                C64::new(xs, hi.im),
                C64::new(lo.re, ys),
                C64::new(hi.re, ys),
            ] {
                if g.norm_sqr() < 1.0 {
                    take(g);
                }
            }
        }
        for i in 0..2880 {
            let g = C64::from_polar(1.0, TAU * i as f64 / 2880.0);
            if inside(g) {
                take(g * (1.0 - 1e-12));
            }
        }
        if !any {
            return None;
        }
        if inside(C64::new(1.0, 0.0)) {
            b.r.1 = f64::INFINITY;
            b.x = (f64::NEG_INFINITY, f64::INFINITY);
        }
        // sampling slack
        let (dr, dx) = ((b.r.1 - b.r.0) * 0.03, (b.x.1 - b.x.0) * 0.03);
        b.r = ((b.r.0 - dr).max(0.0), b.r.1 + dr);
        b.x = (b.x.0 - dx, b.x.1 + dx);
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_r(g: C64, r: f64) -> bool {
        (gamma_to_z(g).re - r).abs() < 1e-7 * (1.0 + r)
    }

    #[test]
    fn r_arc_stays_on_circle() {
        let a = r_arc(0.5, 2.0);
        for i in 0..=20 {
            assert!(on_r(a.at(i as f64 / 20.0), 0.5));
        }
        assert!((gamma_to_z(a.at(0.0)).im - 2.0).abs() < 1e-9);
        assert!((gamma_to_z(a.at(1.0)).im + 2.0).abs() < 1e-9);
        assert!(gamma_to_z(a.at(0.5)).im.abs() < 1e-9);
    }

    #[test]
    fn x_arc_stays_on_arc() {
        for &x in &[0.3, -0.3, 2.0, -5.0] {
            let a = x_arc(x, Some(3.0));
            for i in 0..=20 {
                let z = gamma_to_z(a.at(i as f64 / 20.0));
                assert!((z.im - x).abs() < 1e-7, "x = {x}");
                assert!(z.re > -1e-9 && z.re < 3.0 + 1e-7);
            }
            let whole = x_arc(x, None);
            assert!((whole.at(1.0) - C64::new(1.0, 0.0)).norm() < 1e-9);
            assert!(whole.at(0.5).norm() < 1.0);
        }
    }

    #[test]
    fn mirror_is_admittance() {
        let a = r_circle(1.0).mirrored();
        for i in 0..8 {
            let y = rf_core::gamma_to_y(a.at(i as f64 / 8.0 + 0.01));
            assert!((y.re - 1.0).abs() < 1e-7);
        }
    }

    /// A square of Γ from `lo` to `hi` in both directions.
    fn square(lo: f64, hi: f64) -> (C64, C64) {
        (C64::new(lo, lo), C64::new(hi, hi))
    }

    #[test]
    fn default_view_has_classic_lines() {
        let g = build(320.0, square(-1.2, 1.2));
        let has = |f: Family, v: f64| {
            g.iter()
                .any(|l| l.family == f && (l.value - v).abs() < 1e-9)
        };
        for v in [0.2, 0.4, 1.0, 2.0] {
            assert!(has(Family::Resistance, v), "r = {v}");
            assert!(
                has(Family::Reactance, v) && has(Family::Reactance, -v),
                "x = {v}"
            );
        }
        assert!(g.len() > 20 && g.len() < 200, "{} lines", g.len());
    }

    #[test]
    fn neighbours_keep_their_distance() {
        let scale = 700.0;
        let lines = build(scale, square(-1.2, 1.2));
        let mut circles: Vec<&GridLine> = lines
            .iter()
            .filter(|l| l.family == Family::Resistance)
            .collect();
        circles.sort_by(|a, b| a.value.total_cmp(&b.value));
        for w in circles.windows(2) {
            assert!(w[1].value - w[0].value > 1e-9, "{} twice", w[0].value);
            let gap = (w[1].anchor - w[0].anchor).norm() * scale;
            // the spacing is that at the line, not between the two
            assert!(gap > 0.7 * MIN_PX, "{} at {gap} px", w[1].value);
        }
    }

    #[test]
    fn zooming_refines_and_culls() {
        let g = build(30_000.0, square(-0.02, 0.02));
        assert!(!g.is_empty() && g.len() < 400, "{} lines", g.len());
        // every line passes near the window
        assert!(g
            .iter()
            .all(|l| l.family == Family::Reactance || (l.value - 1.0).abs() < 0.2));
        // window off the chart: nothing
        assert!(build(300.0, square(2.0, 3.0)).is_empty());
    }
}
