//! How far a drag moves a number: slow is fine, fast and far from the press is
//! coarse, and round values hold it a little.
//!
//! No egui here: pixels and seconds in, numbers out.

/// Pointer speeds, points per second, between which the gain grows.
///
/// An unhurried hand makes 500 to 1000 on a large screen, a quick one 2000.
const SPEEDS: (f64, f64) = (40.0, 1800.0);
/// The same for a handle in a picture, which should stay under the pointer.
const HANDLE_SPEEDS: (f64, f64) = (15.0, 300.0);
/// Next to the press a drag has this part of its full gain…
const START: f64 = 0.35;
/// …and all of it this many points away.
const FAR_PX: f64 = 300.0;
/// Seconds over which the speed is averaged.
const SMOOTH_S: f64 = 0.06;
/// Points of travel for one finest step at low speed.
const FINE_PX: f64 = 5.0;
/// Most points for one step of a number that has only a few.
const FEW_PX: f64 = 16.0;
/// Least points for a decade.
const DECADE_PX: f64 = 200.0;
/// Least points of travel between two values shown.
const GRID_PX: f64 = 4.0;
/// Points for which a special value holds.
const HOLD_PX: f64 = 5.0;
/// Points around a special value that count as it, under a pointer that the
/// handle does not leave.
const NEAR_PX: f64 = 4.0;
/// Special values closer than this do not hold.
const APART_PX: f64 = 40.0;
/// Finest step of a logarithmic number, in units of its first digit.
const FINE_LOG: f64 = 1e-3;

/// Modifier keys held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pace {
    /// By the speed.
    Free,
    /// Shift: fine, and nothing holds.
    Fine,
    /// Ctrl.
    Coarse,
}

/// What a control knows about its number, in the unit it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub lo: f64,
    pub hi: f64,
    /// Equal ratios take equal travel.
    log: bool,
    /// Finest step; a logarithmic number may take a coarser one.
    pub(crate) fine: f64,
    /// Part of the finest step that Shift takes.
    pub(crate) finer: f64,
    /// Values that hold, besides 0.
    marks: &'static [f64],
    /// Multiples of this hold too.
    every: Option<f64>,
    /// Coarse steps that suit the unit in place of 10, 20, 50…
    steps: &'static [f64],
    /// Allowed values, counted from `lo`.
    pub(crate) only: Option<f64>,
    /// Change per point at full speed; in decades if logarithmic.
    pub(crate) rate: f64,
}

/// Degrees: 5, 15, 45, 90.
const TURN: &[f64] = &[0.1, 0.2, 0.5, 1.0, 5.0, 15.0, 45.0, 90.0, 180.0];
/// Wavelengths: quarters and halves.
const WAVE: &[f64] = &[0.01, 0.02, 0.05, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0];

impl Scale {
    /// `points`: the travel that crosses the range at full speed.
    pub fn new(lo: f64, hi: f64, log: bool, fine: f64, points: f64) -> Self {
        let log = log && lo > 0.0 && hi > lo;
        let span = if log { (hi / lo).log10() } else { hi - lo };
        Self {
            lo,
            hi,
            log,
            fine,
            finer: 1.0,
            marks: &[],
            every: None,
            steps: &[],
            only: None,
            rate: span / points.max(1.0),
        }
    }

    /// Special values and steps that go with a unit.
    pub fn unit(mut self, unit: &str) -> Self {
        match unit {
            "°" => (self.every, self.steps) = (Some(90.0), TURN),
            "λ" => (self.every, self.steps) = (Some(0.25), WAVE),
            "Ω" => self.marks = &[50.0, 75.0],
            _ => {}
        }
        self
    }

    /// The same number on a rail `points` long.
    pub(crate) fn over(&self, points: f64) -> Self {
        Self {
            rate: Self::new(self.lo, self.hi, self.log, self.fine, points).rate,
            ..self.clone()
        }
    }

    /// No faster than a hand can follow, and no slower than is useful.
    pub(crate) fn geared(mut self) -> Self {
        self.rate = if self.log {
            self.rate.min(1.0 / DECADE_PX)
        } else {
            self.rate.max(self.fine / FEW_PX)
        };
        self
    }

    /// The round value for a pointer at `x`, a point of which is `per_px`.
    ///
    /// `k`: 0 for a slow pointer, 1 for a fast one.
    pub(crate) fn near(&self, x: f64, per_px: f64, k: f64, pace: Pace) -> f64 {
        let x = x.clamp(self.lo, self.hi);
        let least = self.least(x);
        if pace == Pace::Fine {
            return self.round(x, self.level_at(x, (0.3 * per_px).max(least)));
        }
        let want = (per_px * (1.0 + (GRID_PX - 1.0) * k)).max(least);
        self.mark_within(x, NEAR_PX * per_px, per_px)
            .unwrap_or_else(|| self.round(x, self.level_at(x, want)))
    }

    /// Change per point here, at full speed.
    fn full(&self, x: f64) -> f64 {
        if self.log {
            self.rate * std::f64::consts::LN_10 * x
        } else {
            self.rate
        }
    }

    /// Finest step here.
    pub(crate) fn least(&self, x: f64) -> f64 {
        if self.log {
            self.fine.max(FINE_LOG * decade(x))
        } else {
            self.fine
        }
    }

    /// `x` after `px` points at `rate` per point here.
    fn moved(&self, x: f64, rate: f64, px: f64) -> f64 {
        if self.log {
            x * (rate / x * px).exp()
        } else {
            x + rate * px
        }
    }

    /// Points from `x` to `to`.
    fn travel(&self, x: f64, rate: f64, to: f64) -> f64 {
        if self.log {
            (to / x).ln() * x / rate
        } else {
            (to - x) / rate
        }
    }

    /// Part of the range below `x`, along a rail.
    pub(crate) fn part(&self, x: f64) -> f64 {
        let t = if self.log {
            (x / self.lo).ln() / (self.hi / self.lo).ln()
        } else {
            (x - self.lo) / (self.hi - self.lo)
        };
        if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The reverse of [`Scale::part`].
    pub(crate) fn at(&self, part: f64) -> f64 {
        let t = part.clamp(0.0, 1.0);
        if t == 1.0 {
            self.hi
        } else if self.log {
            self.lo * (self.hi / self.lo).powf(t)
        } else {
            self.lo + t * (self.hi - self.lo)
        }
    }

    /// The special value next to `x` upward or downward.
    fn mark(&self, x: f64, up: bool, rate: f64) -> Option<f64> {
        let ahead = |m: f64| {
            let inside = m > self.lo && m < self.hi;
            inside && if up { m > x } else { m < x }
        };
        let apart = |w: &f64| *w >= APART_PX * rate;
        let next = self.every.filter(apart).map(|w| {
            // one that is `x` but for rounding is not ahead
            let n = x / w;
            w * if up {
                (n + 1e-9).floor() + 1.0
            } else {
                (n - 1e-9).ceil() - 1.0
            }
        });
        let all = self.marks.iter().copied().chain([0.0]).chain(next);
        let near = |a: &f64, b: &f64| (a - x).abs().total_cmp(&(b - x).abs());
        all.filter(|m| ahead(*m)).min_by(near)
    }

    /// The special value at most `far` from `x`.
    fn mark_within(&self, x: f64, far: f64, rate: f64) -> Option<f64> {
        [true, false]
            .into_iter()
            .filter_map(|up| self.mark(x, up, rate))
            .find(|m| (m - x).abs() <= far)
    }

    /// The round value next to `x`, with `level` as the step.
    fn round(&self, x: f64, level: i32) -> f64 {
        let step = self.step(x, level);
        let r = if self.log && step >= decade(x) {
            round_log(x, level)
        } else {
            tidy((x / step).round() * step)
        };
        self.allowed(r)
    }

    /// Inside the range, and one of the steps if only those are allowed.
    fn allowed(&self, x: f64) -> f64 {
        let x = match self.only {
            Some(s) => tidy(self.lo + ((x - self.lo) / s).round() * s),
            None => x,
        };
        x.clamp(self.lo, self.hi) + 0.0
    }

    /// Step of a level near `x`; for a logarithmic number the level counts
    /// from its first digit.
    fn step(&self, x: f64, level: i32) -> f64 {
        let s = nice(level);
        if self.log {
            return (s * decade(x)).max(self.fine);
        }
        let s = s.max(self.fine);
        // the unit's own steps, where they are no finer
        let own = self.steps.iter().find(|w| **w >= s * (1.0 - 1e-9));
        own.copied().filter(|w| *w >= self.fine).unwrap_or(s)
    }

    /// Level whose step is at least `want` near `x`.
    fn level(&self, x: f64, want: f64) -> i32 {
        let least = self.least(x);
        if self.log && want > 1.01 * least {
            // a first digit is 3 in the middle of its decade: one level for all
            level(3.0 * want / x).max(self.level_at(x, least))
        } else {
            self.level_at(x, want)
        }
    }

    /// One step of an arrow key or the wheel.
    ///
    /// `n` steps up, or down if negative; it stops at special values.
    pub(crate) fn stepped(&self, x: f64, n: i32, usual: f64, pace: Pace) -> f64 {
        let up = n > 0;
        let mut x = x.clamp(self.lo, self.hi);
        for _ in 0..n.unsigned_abs().min(100) {
            // from 1.0 down, the next is 0.99 and not 0.9
            let here = if self.log && !up { x * (1.0 - 1e-9) } else { x };
            let usual = if self.log { 0.1 * decade(here) } else { usual };
            let least = self.least(here);
            let step = match pace {
                Pace::Fine => least * self.finer,
                Pace::Free => self.step(here, self.level_at(here, usual.max(least))),
                Pace::Coarse => self.step(here, self.level_at(here, 10.0 * usual.max(least))),
            };
            let k = x / step;
            let k = if up {
                (k + 1e-6).floor() + 1.0
            } else {
                (k - 1e-6).ceil() - 1.0
            };
            let mut to = tidy(k * step);
            if self.log && to <= 0.0 {
                to = x / 2.0;
            }
            if let (Pace::Free, Some(m)) = (pace, self.mark(x, up, 0.0)) {
                if if up { m < to } else { m > to } {
                    to = m;
                }
            }
            if let Some(s) = self.only {
                let k = (x - self.lo) / s;
                to = self.lo + s * (k + if up { 1.0 } else { -1.0 }).round();
            }
            x = self.allowed(to);
        }
        x
    }

    fn level_at(&self, x: f64, step: f64) -> i32 {
        level(if self.log { step / decade(x) } else { step })
    }
}

/// 1, 2 or 5 times a power of ten: level 0 is 1, 1 is 2, 2 is 5, 3 is 10.
fn nice(level: i32) -> f64 {
    let digit = [1.0, 2.0, 5.0][level.rem_euclid(3) as usize];
    tidy(digit * 10f64.powi(level.div_euclid(3)))
}

/// Level of the first round step that is at least `want`.
fn level(want: f64) -> i32 {
    let want = want.clamp(1e-30, 1e30);
    let first = 3 * want.log10().floor() as i32;
    let fits = |l: &i32| nice(*l) >= want * (1.0 - 1e-9);
    (first..first + 4).find(fits).unwrap_or(first + 3)
}

/// 100 for 370.
pub(crate) fn decade(x: f64) -> f64 {
    let x = x.abs().max(1e-300);
    let d = 10f64.powf(x.log10().floor());
    // the logarithm of 1000 can be a little under 3
    if x >= 10.0 * d * (1.0 - 1e-12) {
        10.0 * d
    } else {
        d
    }
}

/// 1, 2, 5, 10… or, from level 2 up, 1, 10, 100.
fn round_log(x: f64, level: i32) -> f64 {
    let d = decade(x);
    let digits: &[f64] = if level < 2 {
        &[1.0, 2.0, 5.0, 10.0]
    } else {
        &[1.0, 10.0]
    };
    let far = |k: &f64| (x / (k * d)).ln().abs();
    let best = digits.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
    tidy(best.unwrap_or(&1.0) * d)
}

/// 0.3, not 0.30000000000000004.
pub(crate) fn tidy(x: f64) -> f64 {
    format!("{x:.11e}").parse().unwrap_or(x)
}

/// A drag under way.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drag {
    /// Where the travel has led, before rounding.
    exact: f64,
    shown: f64,
    /// Points per second.
    speed: f64,
    level: Option<i32>,
    /// A value that holds, and how far through its [`HOLD_PX`].
    held: Option<(f64, f64)>,
    /// Points from the press.
    far: f64,
    /// A handle in a picture: it goes with the pointer.
    handle: bool,
}

impl Drag {
    pub fn new(x: f64) -> Self {
        Self {
            exact: x,
            shown: x,
            speed: 0.0,
            level: None,
            held: None,
            far: 0.0,
            handle: false,
        }
    }

    /// For a handle that should stay under the pointer.
    pub fn handle(x: f64) -> Self {
        Self {
            handle: true,
            ..Self::new(x)
        }
    }

    pub fn shown(&self) -> f64 {
        self.shown
    }

    /// Where the travel has led, before rounding.
    pub fn exact(&self) -> f64 {
        self.exact
    }

    /// 0 for a slow pointer, 1 for a fast one.
    pub fn haste(&self) -> f64 {
        haste(self.speed, if self.handle { HANDLE_SPEEDS } else { SPEEDS })
    }

    /// Part of the full gain at this distance from the press.
    fn reach(&self) -> f64 {
        if self.handle {
            return 1.0;
        }
        START + (1.0 - START) * smooth(self.far.abs() / FAR_PX)
    }

    /// Note how fast the pointer goes.
    pub fn hurry(&mut self, px: f64, dt: f64) {
        self.speed = averaged(self.speed, px, dt);
    }

    /// Start again at the round value next to `x`.
    pub fn jump(&mut self, s: &Scale, x: f64, pace: Pace) {
        let x = x.clamp(s.lo, s.hi);
        let want = GRID_PX * s.full(x);
        let level = s.level(x, want.max(s.least(x)));
        let to = match pace {
            Pace::Fine => s.round(x, s.level_at(x, s.least(x))),
            _ => s
                .mark_within(x, want, 0.0)
                .unwrap_or_else(|| s.round(x, level)),
        };
        *self = Self {
            level: Some(level),
            speed: self.speed,
            handle: self.handle,
            ..Self::new(to)
        };
    }

    /// Move by `px` points; the value to show.
    pub fn go(&mut self, s: &Scale, px: f64, pace: Pace) -> f64 {
        if px == 0.0 || !px.is_finite() || !self.exact.is_finite() {
            return self.shown;
        }
        self.exact = self.exact.clamp(s.lo, s.hi);
        let here = self.exact;
        let full = s.full(here);
        let least = match pace {
            Pace::Fine => s.least(here) * s.finer,
            _ => s.least(here),
        };
        // a short range on a long rail needs no gearing down
        let slow = (least / FINE_PX).min(full);
        // the middle of the way: out and back then cancel
        self.far += 0.5 * px;
        let full = match pace {
            Pace::Coarse => full,
            _ => (full * self.reach()).max(slow),
        };
        self.far += 0.5 * px;
        let k = match pace {
            Pace::Free => self.haste(),
            Pace::Fine => 0.0,
            Pace::Coarse => 1.0,
        };
        let rate = slow * (full / slow).powf(k);

        let far = if pace == Pace::Coarse { 3.0 } else { 1.0 };
        self.pick_level(s, (GRID_PX * rate * far).max(least), pace);
        self.travel(s, px, rate, pace);

        let end = |x: f64| x <= s.lo || x >= s.hi;
        let to = match self.held {
            Some((m, _)) => m,
            None if end(self.exact) => self.exact,
            None if pace == Pace::Fine => s.allowed(tidy((self.exact / least).round() * least)),
            None => s.round(self.exact, self.level.unwrap_or(0)),
        };
        // a coarser step may round back past what is shown
        let back = if px > 0.0 {
            to < self.shown
        } else {
            to > self.shown
        };
        if !back || self.held.is_some() {
            self.shown = to;
        }
        self.shown
    }

    fn pick_level(&mut self, s: &Scale, want: f64, pace: Pace) {
        let x = self.exact;
        let new = s.level(x, want);
        let Some(old) = self.level else {
            self.level = Some(new);
            return;
        };
        // no flicker between two steps
        if pace == Pace::Free && (s.level(x, 0.8 * want) == old || s.level(x, 1.25 * want) == old) {
            return;
        }
        self.level = Some(new);
        if new < old && self.held.is_none() {
            // slowing down goes on from the round value on show
            self.exact = self.shown;
            self.held = (pace == Pace::Free).then_some((self.shown, 0.5 * HOLD_PX));
        }
    }

    fn travel(&mut self, s: &Scale, mut px: f64, rate: f64, pace: Pace) {
        let up = px > 0.0;
        if pace == Pace::Fine {
            self.held = None;
        }
        // each turn uses up some of `px`
        for _ in 0..64 {
            if let Some((m, at)) = self.held {
                let at = at + px;
                if (0.0..=HOLD_PX).contains(&at) {
                    self.held = Some((m, at));
                    return;
                }
                self.held = None;
                px = if up { at - HOLD_PX } else { at };
            }
            let to = s.moved(self.exact, rate, px);
            let mark = s.mark(self.exact, up, rate).filter(|_| pace != Pace::Fine);
            let mark = mark.filter(|m| if up { *m <= to } else { *m >= to });
            let Some(m) = mark else {
                self.exact = to.clamp(s.lo, s.hi);
                return;
            };
            px -= s.travel(self.exact, rate, m);
            self.exact = m;
            self.held = Some((m, if up { 0.0 } else { HOLD_PX }));
        }
    }
}

fn averaged(speed: f64, px: f64, dt: f64) -> f64 {
    let dt = dt.clamp(1e-3, 10.0);
    speed + (px.abs() / dt - speed) * (1.0 - (-dt / SMOOTH_S).exp())
}

/// 0 below the lower speed, 1 above the upper, smooth in between.
fn haste(speed: f64, (slow, fast): (f64, f64)) -> f64 {
    smooth((speed.max(1e-9) / slow).ln() / (fast / slow).ln())
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    /// Drag by `px` at `speed` points per second; every value on the way.
    fn drag(d: &mut Drag, s: &Scale, px: f64, speed: f64) -> Vec<f64> {
        let n = (px.abs() / speed / DT).round().max(1.0);
        let step = px / n;
        let mut seen = vec![d.shown()];
        for _ in 0..n as usize {
            d.hurry(step, DT);
            let x = d.go(s, step, Pace::Free);
            if seen.last() != Some(&x) {
                seen.push(x);
            }
        }
        seen
    }

    fn plain() -> Scale {
        Scale::new(-100.0, 100.0, false, 0.1, 300.0)
    }

    fn digits(x: f64) -> usize {
        let t = format!("{:e}", x.abs());
        let t = t.split('e').next().unwrap_or("").replace('.', "");
        t.trim_end_matches('0').len()
    }

    #[test]
    fn levels() {
        assert_eq!(
            [0, 1, 2, 3, -1, -2, -3].map(nice),
            [1.0, 2.0, 5.0, 10.0, 0.5, 0.2, 0.1]
        );
        for (want, l) in [(1.0, 0), (1.1, 1), (5.0, 2), (5.1, 3), (0.1, -3), (0.3, -1)] {
            assert_eq!(level(want), l, "{want}");
        }
        for (x, d) in [
            (1000.0, 1000.0),
            (999.0, 100.0),
            (1e-3, 1e-3),
            (9.99e9, 1e9),
        ] {
            assert!((decade(x) / d - 1.0).abs() < 1e-9, "{x}");
        }
    }

    #[test]
    fn slow_reaches_every_fine_value() {
        let s = plain();
        let mut d = Drag::new(-1.0);
        let seen = drag(&mut d, &s, 120.0, 8.0);
        let want: Vec<f64> = (-10..=10).map(|i| f64::from(i) / 10.0).collect();
        assert_eq!(seen[..want.len()], want);
    }

    #[test]
    fn fast_lands_on_round_values() {
        for speed in [400.0, 1000.0, 3000.0] {
            for px in [40.0, 97.0, -61.0] {
                let mut d = Drag::new(3.7);
                drag(&mut d, &plain(), px, speed);
                let x = d.shown();
                assert!((2.0 * x).fract() == 0.0, "{speed} {px}: {x}");
                // the hand slows down before it lets go
                drag(&mut d, &plain(), px.signum() * 2.0, 60.0);
                assert!((d.shown() - x).abs() <= 1.0);
            }
        }
    }

    #[test]
    fn a_hand_that_brakes_keeps_the_round_value() {
        let s = plain();
        let mut fine = 0;
        for tenth in 0..200 {
            let mut d = Drag::new(f64::from(tenth) / 10.0 - 50.0);
            drag(&mut d, &s, 60.0, 500.0);
            let mut speed = 500.0;
            while speed > 5.0 {
                d.hurry(speed * DT, DT);
                d.go(&s, speed * DT, Pace::Free);
                speed *= 0.7;
            }
            fine += i32::from((2.0 * d.shown()).fract() != 0.0);
        }
        assert!(fine <= 20, "{fine} of 200");
    }

    /// A movement of the hand by `px` in `seconds`, slow at both ends.
    fn stroke(from: f64, s: &Scale, px: f64, seconds: f64) -> f64 {
        let mut d = Drag::new(from);
        let n = (seconds / DT).round();
        let way = |i: f64| {
            let t = i / n;
            px * t * t * t * (10.0 - 15.0 * t + 6.0 * t * t)
        };
        for i in 0..n as usize {
            let step = way(i as f64 + 1.0) - way(i as f64);
            d.hurry(step, DT);
            d.go(s, step, Pace::Free);
        }
        d.shown()
    }

    /// Parts of the range that usual movements of a hand cover.
    #[test]
    fn a_nudge_is_small_and_a_long_drag_crosses() {
        // a box from -100 to 100
        let s = Scale::new(-100.0, 100.0, false, 0.1, 800.0).geared();
        for (px, seconds, least, most) in [
            (40.0, 0.35, 0.002, 0.03),
            (100.0, 0.3, 0.02, 0.08),
            (200.0, 0.45, 0.05, 0.20),
            (400.0, 0.55, 0.20, 0.45),
            (1200.0, 0.9, 0.85, 1.0),
        ] {
            let part = (stroke(-100.0, &s, px, seconds) + 100.0) / 200.0;
            assert!((least..=most).contains(&part), "{px} points: {part}");
        }
        // the same way at half the speed goes less far
        assert!(stroke(-100.0, &s, 300.0, 1.2) < stroke(-100.0, &s, 300.0, 0.4));
        // a number with few steps does not need the whole desk
        let few = Scale::new(1.0, 16.0, false, 1.0, 800.0).geared();
        assert!(stroke(1.0, &few, 160.0, 0.5) >= 8.0);
    }

    #[test]
    fn far_from_the_press_it_goes_faster() {
        let s = plain();
        let mut d = Drag::new(-100.0);
        drag(&mut d, &s, 50.0, 800.0);
        let near = d.exact() + 100.0;
        drag(&mut d, &s, 300.0, 800.0);
        let before = d.exact();
        drag(&mut d, &s, 50.0, 800.0);
        let far = d.exact() - before;
        assert!(far > 1.5 * near, "{near} then {far}");
    }

    #[test]
    fn back_and_forth_does_not_drift() {
        for speed in [6.0, 60.0, 150.0, 600.0, 2500.0] {
            let s = plain();
            let mut d = Drag::new(-31.0);
            // the speed settles first
            d.speed = speed;
            for _ in 0..50 {
                drag(&mut d, &s, 40.0, speed);
                drag(&mut d, &s, -40.0, speed);
            }
            let off = d.exact() + 31.0;
            assert!(off.abs() < 0.2, "{speed}: {off}");
        }
    }

    #[test]
    fn zero_is_caught_and_let_go() {
        let s = plain();
        for from in [-0.5, 0.5, -20.0, 20.0] {
            for speed in [8.0, 100.0] {
                let mut d = Drag::new(from);
                let mut at_zero = 0.0;
                let step = -from.signum() * speed * DT;
                for _ in 0..20_000 {
                    d.hurry(step, DT);
                    if d.go(&s, step, Pace::Free) == 0.0 {
                        at_zero += step.abs();
                    }
                }
                assert!(at_zero >= HOLD_PX, "{from} {speed}: {at_zero}");
                assert!(d.shown() * from < 0.0, "through it");
                assert!(d.shown().is_sign_negative() == (from > 0.0));
            }
        }
        // no value is −0
        let mut d = Drag::new(0.3);
        while d.go(&s, -0.5, Pace::Free) != 0.0 {}
        assert!(d.shown().is_sign_positive());
    }

    #[test]
    fn special_values_hold() {
        let ohm = Scale::new(1.0, 1000.0, false, 0.1, 300.0).unit("Ω");
        let seen = drag(&mut Drag::new(60.0), &ohm, 200.0, 200.0);
        assert!(seen.contains(&75.0), "{seen:?}");
        let turn = Scale::new(-180.0, 180.0, false, 1.0, 300.0).unit("°");
        let seen = drag(&mut Drag::handle(0.0), &turn, 170.0, 900.0);
        assert_eq!(seen.last(), Some(&180.0));
        assert!(
            seen.iter().filter(|x| **x % 5.0 != 0.0).count() < 5,
            "{seen:?}"
        );
        let wave = Scale::new(0.0, 2.0, false, 0.01, 100.0).unit("λ");
        let seen = drag(&mut Drag::handle(0.0), &wave, 90.0, 400.0);
        assert!(seen.contains(&0.5) && seen.contains(&1.0), "{seen:?}");
    }

    #[test]
    fn logarithmic() {
        let s = Scale::new(1e3, 1e11, true, 0.0, 300.0);
        let mut d = Drag::handle(1.234e6);
        let seen = drag(&mut d, &s, 150.0, 900.0);
        let last = *seen.last().unwrap();
        assert!((1e8..=1e11).contains(&last), "{last}");
        assert_eq!(digits(last), 1, "{seen:?}");
        assert!(matches!(
            format!("{last:e}").as_bytes()[0],
            b'1' | b'2' | b'5'
        ));
        // one step of the fourth digit at a time
        let seen = drag(&mut Drag::new(2.4e9), &s, 60.0, 6.0);
        assert!(seen.len() > 10);
        for w in seen.windows(2) {
            assert!((w[1] - w[0] - 1e6).abs() < 1.0, "{w:?}");
        }
        let mut d = Drag::new(1e4);
        drag(&mut d, &s, -900.0, 900.0);
        assert_eq!(d.shown(), 1e3);
        drag(&mut d, &s, 900.0, 900.0);
        assert_eq!(d.shown(), 1e11);
    }

    #[test]
    fn a_change_of_speed_makes_no_jump() {
        let s = plain();
        let mut d = Drag::new(-60.0);
        let mut last = d.shown();
        for i in 0..600 {
            // 5 to 600 points per second and back
            let speed = 5.0 * 120f64.powf(0.5 - 0.5 * (f64::from(i) / 40.0).cos());
            let px = speed * DT;
            d.hurry(px, DT);
            let x = d.go(&s, px, Pace::Free);
            assert!(x >= last, "{last} to {x}");
            // no more than the pointer went, and one step of rounding
            assert!(x - last <= px * s.rate + 5.0, "{last} to {x}");
            last = x;
        }
    }

    #[test]
    fn shift_is_fine_and_free() {
        let s = Scale {
            finer: 0.1,
            ..plain()
        };
        let mut d = Drag::new(-0.05);
        let mut seen = vec![];
        for _ in 0..50 {
            d.hurry(1.0, DT);
            seen.push(d.go(&s, 1.0, Pace::Fine));
        }
        assert_eq!(d.shown(), 0.05);
        assert!(seen.iter().filter(|x| **x == 0.0).count() <= 5);
        // Ctrl is coarse even when slow
        let mut d = Drag::new(3.7);
        let x = d.go(&s, 10.0, Pace::Coarse);
        assert_eq!(x, 10.0);
    }

    #[test]
    fn only_allowed_steps() {
        let mut s = Scale::new(-60.0, -10.0, false, 5.0, 100.0);
        s.only = Some(5.0);
        for speed in [5.0, 50.0, 500.0] {
            for x in drag(&mut Drag::new(-60.0), &s, 60.0, speed) {
                assert_eq!(x % 5.0, 0.0);
            }
        }
        let n = Scale::new(1.0, 16.0, false, 1.0, 100.0);
        let seen = drag(&mut Drag::new(1.0), &n, 60.0, 30.0);
        assert!(seen.iter().all(|x| x.fract() == 0.0));
        assert_eq!(n.stepped(3.0, 1, 0.15, Pace::Free), 4.0);
        assert_eq!(s.stepped(-40.0, -1, 0.5, Pace::Free), -45.0);
    }

    #[test]
    fn steps_of_a_key() {
        let s = plain();
        assert_eq!(s.stepped(3.7, 1, 1.0, Pace::Free), 4.0);
        assert_eq!(s.stepped(3.7, -1, 1.0, Pace::Free), 3.0);
        assert_eq!(s.stepped(3.7, 1, 1.0, Pace::Fine), 3.8);
        assert_eq!(s.stepped(3.7, 1, 1.0, Pace::Coarse), 10.0);
        assert_eq!(s.stepped(99.9, 3, 1.0, Pace::Free), 100.0);
        let ohm = Scale::new(0.0, 1e4, false, 0.1, 300.0).unit("Ω");
        assert_eq!(ohm.stepped(70.0, 1, 10.0, Pace::Free), 75.0);
        let f = Scale::new(1e3, 1e11, true, 0.0, 300.0);
        assert_eq!(f.stepped(2.4e9, 1, 0.0, Pace::Free), 2.5e9);
        assert_eq!(f.stepped(9.9e9, 1, 0.0, Pace::Free), 1e10);
        assert_eq!(f.stepped(1e9, -1, 0.0, Pace::Free), 9.9e8);
        assert_eq!(f.stepped(1e3, -1, 0.0, Pace::Free), 1e3);
    }

    #[test]
    fn a_press_goes_to_a_round_value() {
        let s = plain();
        let mut d = Drag::new(3.7);
        d.jump(&s, 41.3, Pace::Free);
        assert_eq!(d.shown(), 40.0);
        d.jump(&s, 1.2, Pace::Free);
        assert_eq!(d.shown(), 0.0);
        d.jump(&s, 41.33, Pace::Fine);
        assert_eq!(d.shown(), 41.3);
        for t in [0.0, 0.3, 1.0] {
            let f = Scale::new(1e3, 1e11, true, 0.0, 300.0);
            assert!((f.part(f.at(t)) - t).abs() < 1e-12);
        }
    }
}
