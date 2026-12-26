//! What a beamformer makes of one echo, and the false copies it shows.

use crate::methods::{along, correct, even_line, pursue, weights, Capon};
use crate::{percentile, Echoes, Frame, Free, Hears, Looks, Taper, C64};
use parts::{add, scale, sub, V3};
use serde::{Deserialize, Serialize};
use sound_solver::Stop;
use std::sync::Arc;

/// How the microphones are put together.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Delay and sum.
    Sum(Taper),
    /// Delay and sum after a matrix that turns what the microphones hear into what they would hear
    /// without the bodies: the best fit over all looks at one tilt, from calibrated steering. With
    /// ideal steering it does nothing.
    Corrected(Taper),
    /// Capon's method (minimum variance), with noise added on the diagonal `loading` dB below the
    /// echo's power at one microphone. `smooth`: average over subarrays of so many microphones,
    /// which takes apart copies that arrive together with the echo; 0 for none.
    Sharp { loading: f64, smooth: usize },
    /// The fewest directions that explain what is heard, at most `most` (orthogonal matching
    /// pursuit).
    Sparse { most: usize },
}

impl Default for Mode {
    fn default() -> Self {
        Self::Sum(Taper::Even)
    }
}

/// Levels never go below this, dB.
pub(crate) const FLOOR: f64 = -120.0;

fn db(power: f64) -> f64 {
    (10.0 * power.log10()).max(FLOOR)
}

/// A peak in the output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FalseCopy {
    pub to: V3,
    /// As in [`Frame`].
    pub angle: f64,
    pub tilt: f64,
    /// Against the true echo's peak, dB.
    pub level: f64,
}

/// The beamformer's picture of one echo.
///
/// Peaks inside the main lobe do not count as copies: the looks around the echo down to the first
/// minimum of the same array without bodies (even weights for the sharp and sparse modes).
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// Where the echo comes from.
    pub angle: f64,
    pub tilt: f64,
    pub looks: Looks,
    /// What the beamformer shows, dB under its peak at the echo.
    pub level: Vec<f64>,
    /// What it would show if there were no bodies: the array's own side and grating lobes.
    pub own: Vec<f64>,
    /// What the bodies add, dB under the echo's peak. For a sum: the output of the difference
    /// between the two pressures, so side lobes and copies are parted before they interfere. For
    /// the other modes: the difference of the two powers.
    pub added: Vec<f64>,
    /// Strongest first.
    pub copies: Vec<FalseCopy>,
    pub own_copies: Vec<FalseCopy>,
    pub added_copies: Vec<FalseCopy>,
    /// Mean of `added` over all looks outside the main lobe (mean power), dB.
    pub floor: f64,
    /// The echo's own peak and how far it points off, radians (signed along a line).
    pub peak: FalseCopy,
    pub off: f64,
    /// Sum of the microphones towards the echo against one microphone in open air, dB: 0 without
    /// bodies, 6 on a large plate.
    pub gain: f64,
    /// Width of the echo's peak 3 dB down, radians. Only for a line.
    pub width: Option<f64>,
}

/// The strongest false copy of each echo, over all echo directions.
#[derive(Clone, Debug, PartialEq)]
pub struct Tally {
    /// Median over the echo directions, dB.
    pub typical: f64,
    pub worst: f64,
    /// `(angle, tilt)` of the echo with the worst copy, and that copy.
    pub echo: (f64, f64),
    pub copy: Option<FalseCopy>,
    /// `[tilt][angle]`, flat, dB; −120 where there is none.
    pub strongest: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Survey {
    pub echoes: Echoes,
    /// As the beamformer shows it.
    pub heard: Tally,
    /// The array without bodies.
    pub own: Tally,
    /// What the bodies add.
    pub added: Tally,
    /// Pointing error and gain for each echo, `[tilt][angle]`.
    pub off: Vec<f64>,
    pub gain: Vec<f64>,
}

impl Survey {
    /// The largest pointing error, without its sign.
    pub fn worst_off(&self) -> f64 {
        self.off.iter().fold(0.0, |m, v| m.max(v.abs()))
    }
}

/// A beamformer listening to an array: `heard` is what the microphones really pick up, `known` what
/// the beamformer believes, its steering vectors. [`Free`] for ideal steering, solved patterns for a
/// calibrated one.
#[derive(Clone)]
pub struct Beam {
    heard: Arc<dyn Hears>,
    known: Arc<dyn Hears>,
    mode: Mode,
    /// They add up to 1.
    weights: Vec<f64>,
    frame: Frame,
    frequencies: Vec<usize>,
    looks: usize,
    tilt: Option<f64>,
}

/// Steering vectors for one set of looks and one frequency.
pub(crate) struct Steering {
    /// `[look][microphone]`, scaled to Σ weight·|a|² = 1 and turned to match `free`. For the
    /// corrected mode: what to take the weighted inner product with instead.
    pub known: Vec<C64>,
    /// The same without bodies.
    pub free: Vec<C64>,
}

struct Prepared {
    looks: Looks,
    steering: Vec<Steering>,
}

/// One echo at one frequency.
struct Ear {
    /// What the microphones hear, without their common factor, and what they would without bodies.
    x: Vec<C64>,
    x0: Vec<C64>,
    /// Sharp mode: with and without bodies.
    capon: Option<[Capon; 2]>,
}

/// Output powers: with the bodies, without them, and what they add.
type Powers = [f64; 3];
const ALL: usize = 0;
const OWN: usize = 1;
const ADDED: usize = 2;

impl Beam {
    pub fn new(heard: Arc<dyn Hears>, known: Arc<dyn Hears>, mode: Mode) -> Result<Self, String> {
        let mics = known.places().len();
        if mics < 2 {
            return Err("a beam needs at least two microphones".into());
        }
        if heard.places().len() != mics {
            return Err(format!(
                "the steering is for {mics} microphones, but {} are there",
                heard.places().len()
            ));
        }
        let same = |(a, b): (&f64, &f64)| (a - b).abs() <= 1e-9 * a.abs();
        if heard.frequencies().len() != known.frequencies().len()
            || !heard
                .frequencies()
                .iter()
                .zip(known.frequencies())
                .all(same)
        {
            return Err("the steering is for other frequencies than what is heard".into());
        }
        if heard.frequencies().is_empty() {
            return Err("there is no frequency in these patterns".into());
        }
        let frame = Frame::of(known.places());
        let taper = match mode {
            Mode::Sum(taper) | Mode::Corrected(taper) => taper,
            _ => Taper::Even,
        };
        if let Mode::Sharp { smooth, .. } = mode {
            if smooth > 0 {
                if !known.is_ideal() {
                    return Err(
                        "averaging over subarrays needs ideal steering, because solved \
                                patterns differ from place to place; set it to 0"
                            .into(),
                    );
                }
                even_line(known.places(), &frame)
                    .map_err(|e| format!("averaging over subarrays {e}"))?;
                if smooth < 2 || smooth > mics {
                    return Err(format!("a subarray has 2 to {mics} microphones"));
                }
            }
        }
        Ok(Self {
            weights: weights(taper, known.places(), &frame)?,
            frequencies: (0..heard.frequencies().len()).collect(),
            looks: if frame.line { 361 } else { 121 },
            tilt: None,
            heard,
            known,
            mode,
            frame,
        })
    }

    /// Use one frequency only. Otherwise the output powers of all of them are averaged.
    pub fn at(mut self, frequency: usize) -> Result<Self, String> {
        if frequency >= self.heard.frequencies().len() {
            return Err("there is no such frequency in these patterns".into());
        }
        self.frequencies = vec![frequency];
        Ok(self)
    }

    /// Number of looks from −90° to 90° (a line: 361) or per side of the square (a plane: 121).
    pub fn looking(mut self, count: usize) -> Self {
        self.looks = count.max(5);
        self
    }

    /// The tilt the beamformer assumes. Otherwise it knows the echo's, which matters only for
    /// calibrated steering of a line.
    pub fn assuming(mut self, tilt: f64) -> Self {
        self.tilt = Some(tilt);
        self
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    fn looks_at(&self, tilt: f64) -> Looks {
        if self.frame.line {
            Looks::line(&self.frame, self.tilt.unwrap_or(tilt), self.looks)
        } else {
            Looks::plane(&self.frame, self.looks)
        }
    }

    /// Every direction a survey asks `heard` for, then every direction it asks `known` for. For
    /// solving beforehand; see [`crate::Solver`].
    pub fn asks(places: &[V3], echoes: &Echoes, looks: Option<usize>) -> (Vec<V3>, Vec<V3>) {
        let frame = Frame::of(places);
        let mut from = Vec::with_capacity(echoes.len());
        let mut to = Vec::new();
        for &tilt in &echoes.tilts {
            from.extend(echoes.angles.iter().map(|a| frame.toward(*a, tilt)));
            if frame.line {
                to.extend(Looks::line(&frame, tilt, looks.unwrap_or(361)).to);
            }
        }
        if !frame.line {
            let plane = Looks::plane(&frame, looks.unwrap_or(121)).to;
            to.extend(plane.into_iter().filter(|d| *d != [0.0; 3]));
        }
        (from, to)
    }

    /// Steering vectors towards `to`, `[direction][microphone]`.
    fn steer(&self, frequency: usize, to: &[V3]) -> Result<Steering, String> {
        let mics = self.weights.len();
        let free = Free::of(&*self.known).hear(frequency, to)?;
        let mut known = self.known.hear(frequency, to)?;
        for (a, a0) in known.chunks_mut(mics).zip(free.chunks(mics)) {
            let turn = self.inner(a0, a);
            let turn = turn / turn.norm().max(1e-300);
            let unit = turn.conj() / self.inner(a, a).re.sqrt().max(1e-300);
            a.iter_mut().for_each(|v| *v *= unit);
        }
        Ok(Steering { known, free })
    }

    fn prepare(&self, looks: Looks) -> Result<Prepared, String> {
        let real: Vec<V3> = looks
            .to
            .iter()
            .copied()
            .filter(|d| *d != [0.0; 3])
            .collect();
        let steering = self.frequencies.iter().map(|&f| {
            let mut s = self.steer(f, &real)?;
            if matches!(self.mode, Mode::Corrected(_)) && !self.known.is_ideal() {
                s.known = correct(&s, &self.weights)?;
            }
            Ok::<_, String>(s)
        });
        Ok(Prepared {
            steering: steering.collect::<Result<_, _>>()?,
            looks,
        })
    }

    /// Σ weight·conj(a)·b
    fn inner(&self, a: &[C64], b: &[C64]) -> C64 {
        let one = |((a, b), w): ((&C64, &C64), &f64)| a.conj() * b * *w;
        a.iter().zip(b).zip(&self.weights).map(one).sum()
    }

    /// One echo from `angle` along the line and `tilt` about it.
    pub fn echo(&self, angle: f64, tilt: f64) -> Result<Output, String> {
        let prepared = self.prepare(self.looks_at(tilt))?;
        self.one(&prepared, angle, tilt)
    }

    /// The false copies of echoes from many directions.
    pub fn survey(&self, echoes: &Echoes, stop: &Stop) -> Result<Survey, String> {
        if echoes.is_empty() {
            return Err("there are no echo directions to go through".into());
        }
        let mut all: Vec<Output> = Vec::with_capacity(echoes.len());
        let mut prepared = None;
        for &tilt in &echoes.tilts {
            // looks move only with the tilt of a line
            if prepared.is_none() || (self.frame.line && self.tilt.is_none()) {
                prepared = Some(self.prepare(self.looks_at(tilt))?);
            }
            let Some(p) = &prepared else { continue };
            for &angle in &echoes.angles {
                stop.check()?;
                let mut out = self.one(p, angle, tilt)?;
                // thousands of curves would be kept for nothing
                (out.level, out.own, out.added) = Default::default();
                out.looks.to = Vec::new();
                all.push(out);
            }
        }
        Ok(Survey {
            echoes: echoes.clone(),
            heard: tally(&all, |o| &o.copies),
            own: tally(&all, |o| &o.own_copies),
            added: tally(&all, |o| &o.added_copies),
            off: all.iter().map(|o| o.off).collect(),
            gain: all.iter().map(|o| o.gain).collect(),
        })
    }

    fn powers(&self, ear: &Ear, known: &[C64], free: &[C64]) -> Powers {
        if let Some([all, own]) = &ear.capon {
            return [all.power(known), own.power(free), 0.0];
        }
        let (v, v0) = (self.inner(known, &ear.x), self.inner(free, &ear.x0));
        [v.norm_sqr(), v0.norm_sqr(), (v - v0).norm_sqr()]
    }

    /// Mean over the frequencies towards the point `t` looks (−1 to 1) away from look `i` of a line.
    ///
    /// The steering between two looks: exact for the places, cubic for what the bodies change.
    fn between(&self, with: &Prepared, ears: &[Ear], i: usize, t: f64) -> (V3, Powers) {
        let (angles, mics) = (&with.looks.angles, self.weights.len());
        let step = angles[1] - angles[0];
        let tilt = self.frame.angles(with.looks.to[angles.len() / 2]).1;
        let d = self.frame.toward(angles[i] + t * step, tilt);
        let first = (i as i64 - 1 + t.floor() as i64).clamp(0, angles.len() as i64 - 4) as usize;
        let at = i as f64 + t - first as f64;
        let weight = |j: usize| {
            let others = (0..4).filter(|m| *m != j).map(|m| m as f64);
            others.fold(1.0, |w, m| w * (at - m) / (j as f64 - m))
        };
        let mut sum = [0.0; 3];
        for ((s, ear), &f) in with.steering.iter().zip(ears).zip(&self.frequencies) {
            let free = Free::of(&*self.known).hear(f, &[d]).unwrap_or_default();
            let mut known = vec![C64::new(0.0, 0.0); free.len()];
            for j in 0..4 {
                let row = (first + j) * mics..(first + j + 1) * mics;
                let near = s.known[row.clone()].iter().zip(&s.free[row]);
                for (v, (a, a0)) in known.iter_mut().zip(near) {
                    *v += a * a0.conj() * weight(j);
                }
            }
            known.iter_mut().zip(&free).for_each(|(v, a0)| *v *= a0);
            let p = self.powers(ear, &known, &free);
            (0..3).for_each(|k| sum[k] += p[k] / ears.len() as f64);
        }
        (d, sum)
    }

    /// The top of the peak at look `i`: its direction and its power.
    fn top(&self, with: &Prepared, ears: &[Ear], p: &[f64], which: usize, i: usize) -> (V3, f64) {
        let looks = &with.looks;
        let grid = (looks.to[i], p[i]);
        let corrected = matches!(self.mode, Mode::Corrected(_));
        if ears.is_empty() || (corrected && !looks.is_line()) {
            return grid;
        }
        if looks.is_line() {
            let low = if i == 0 { 0.0 } else { -1.0 };
            let high = if i + 1 == p.len() { 0.0 } else { 1.0 };
            let power = |t: f64| self.between(with, ears, i, t).1[which];
            let t = highest(low, high, power);
            let (d, found) = self.between(with, ears, i, t);
            return if found[which] > p[i] {
                (d, found[which])
            } else {
                grid
            };
        }
        // a plane: up in one direction cosine after the other, where the steering is known
        let step = 2.0 / (looks.columns - 1) as f64;
        let power = |d: V3| -> Option<f64> {
            let mut sum = 0.0;
            for (ear, &f) in ears.iter().zip(&self.frequencies) {
                let s = self.steer(f, &[d]).ok()?;
                sum += self.powers(ear, &s.known, &s.free)[which] / ears.len() as f64;
            }
            Some(sum)
        };
        let (mut best, mut most) = grid;
        for along in [
            self.frame.axis,
            self.frame.side,
            self.frame.axis,
            self.frame.side,
        ] {
            let moved = |t: f64| {
                let flat = add(best, scale(along, t * step));
                let up = parts::dot(flat, self.frame.front);
                let flat = sub(flat, scale(self.frame.front, up));
                let rest = (1.0 - parts::dot(flat, flat)).max(0.0);
                let d = add(flat, scale(self.frame.front, rest.sqrt()));
                scale(d, 1.0 / parts::norm(d))
            };
            let t = highest(-1.0, 1.0, |t| power(moved(t)).unwrap_or(0.0));
            let there = moved(t);
            match power(there) {
                Some(p) if p > most => (best, most) = (there, p),
                _ => {}
            }
        }
        (best, most)
    }

    fn one(&self, with: &Prepared, angle: f64, tilt: f64) -> Result<Output, String> {
        let from = self.frame.toward(angle, tilt);
        let looks = &with.looks;
        let open = Free::of(&*self.heard);
        let share = 1.0 / self.frequencies.len() as f64;
        let mics = self.weights.len();
        let mut sum: [Vec<f64>; 3] = std::array::from_fn(|_| vec![0.0; looks.to.len()]);
        // the plain beam without bodies tells where the main lobe ends
        let mut plain = vec![0.0; looks.to.len()];
        let mut gain = 0.0;
        let mut ears = Vec::with_capacity(self.frequencies.len());
        for (s, &f) in with.steering.iter().zip(&self.frequencies) {
            let x0 = open.hear(f, &[from])?;
            let mut x = self.heard.hear(f, &[from])?;
            // the common factor of all microphones is no error
            let common = self.inner(&x0, &x);
            if common.norm() < 1e-12 {
                return Err(format!(
                    "the microphones hear nothing from {:.1}°",
                    angle.to_degrees()
                ));
            }
            gain += share * common.norm_sqr();
            x.iter_mut().for_each(|v| *v /= common);
            let real = (0..looks.to.len()).filter(|i| looks.is_real(*i));
            for (i, a) in real.clone().zip(s.free.chunks(mics)) {
                plain[i] += share * self.inner(a, &x0).norm_sqr();
            }
            if let Mode::Sparse { most } = self.mode {
                let both = [pursue(&s.known, &x, most), pursue(&s.free, &x0, most)];
                for (n, i) in real.enumerate() {
                    sum[ALL][i] += share * both[ALL][n];
                    sum[OWN][i] += share * both[OWN][n];
                }
                continue;
            }
            let capon = match self.mode {
                Mode::Sharp { loading, smooth } => {
                    let order = along(self.known.places(), &self.frame);
                    let noise = 10f64.powf(-loading / 10.0);
                    let new = |x: &[C64]| Capon::new(x, noise, smooth, &order);
                    Some([new(&x)?, new(&x0)?])
                }
                _ => None,
            };
            let ear = Ear { x, x0, capon };
            for (i, (a, a0)) in real.zip(s.known.chunks(mics).zip(s.free.chunks(mics))) {
                let p = self.powers(&ear, a, a0);
                (0..3).for_each(|k| sum[k][i] += share * p[k]);
            }
            ears.push(ear);
        }
        let start = if looks.is_line() {
            let near = |i: &usize, j: &usize| {
                let off = |i: usize| (looks.angles[i] - angle).abs();
                off(*i).total_cmp(&off(*j))
            };
            (0..looks.angles.len()).min_by(near).unwrap_or(0)
        } else {
            looks.nearest(from)
        };
        let main = main_lobe(looks, &plain, start);
        let strongest = |p: &[f64]| {
            let inside = (0..p.len()).filter(|i| main[*i]);
            inside
                .max_by(|i, j| p[*i].total_cmp(&p[*j]))
                .unwrap_or(start)
        };
        let look = strongest(&sum[ALL]);
        let (peak_at, peak) = self.top(with, &ears, &sum[ALL], ALL, look);
        let own_peak = self
            .top(with, &ears, &sum[OWN], OWN, strongest(&sum[OWN]))
            .1;
        let plain_sum = matches!(self.mode, Mode::Sum(_) | Mode::Corrected(_));
        if !plain_sum {
            for i in 0..main.len() {
                sum[ADDED][i] = peak * (sum[ALL][i] / peak - sum[OWN][i] / own_peak).max(0.0);
            }
        }
        let copies = |which: usize, peak: f64| {
            let exact: &[Ear] = if which == ADDED && !plain_sum {
                &[]
            } else {
                &ears
            };
            self.peaks(with, exact, &sum[which], which, peak, &main)
        };
        let (angle_there, tilt_there) = self.frame.angles(peak_at);
        let off = if looks.is_line() {
            angle_there - angle
        } else {
            2.0 * (0.5 * parts::norm(sub(peak_at, from))).min(1.0).asin()
        };
        let against = |p: &[f64], peak: f64| p.iter().map(|v| db(v / peak)).collect();
        let level: Vec<f64> = against(&sum[ALL], peak);
        let outside = (0..main.len()).filter(|i| !main[*i] && looks.is_real(*i));
        let count = outside.clone().count().max(1) as f64;
        let floor = db(outside.map(|i| sum[ADDED][i]).sum::<f64>() / count / peak);
        Ok(Output {
            angle,
            tilt,
            own: against(&sum[OWN], own_peak),
            added: against(&sum[ADDED], peak),
            copies: copies(ALL, peak),
            own_copies: copies(OWN, own_peak),
            added_copies: copies(ADDED, peak),
            floor,
            peak: FalseCopy {
                to: peak_at,
                angle: angle_there,
                tilt: tilt_there,
                level: 0.0,
            },
            off,
            gain: db(gain),
            width: self.width(with, &ears, &level, peak, look),
            level,
            looks: looks.clone(),
        })
    }

    /// Distance between the two points with half the power of the peak at look `top`.
    fn width(
        &self,
        with: &Prepared,
        ears: &[Ear],
        level: &[f64],
        peak: f64,
        top: usize,
    ) -> Option<f64> {
        const HALF: f64 = -3.010_299_956_639_812;
        if !with.looks.is_line() || ears.is_empty() {
            return None;
        }
        // from look i, still above, a share of a step in the direction `way`
        let cross = |i: usize, way: f64| {
            let (mut above, mut below) = (0.0, 1.0);
            for _ in 0..30 {
                let t = 0.5 * (above + below);
                let p = self.between(with, ears, i, way * t).1[ALL];
                *(if p > 0.5 * peak {
                    &mut above
                } else {
                    &mut below
                }) = t;
            }
            i as f64 + way * above
        };
        let right = (top..level.len() - 1).find(|i| level[i + 1] < HALF)?;
        let left = (1..=top).rev().find(|i| level[i - 1] < HALF)?;
        let step = with.looks.angles[1] - with.looks.angles[0];
        Some((cross(right, 1.0) - cross(left, -1.0)) * step)
    }

    /// Peaks outside the main lobe, strongest first. The tops of the strongest are found exactly.
    fn peaks(
        &self,
        with: &Prepared,
        ears: &[Ear],
        p: &[f64],
        which: usize,
        peak: f64,
        main: &[bool],
    ) -> Vec<FalseCopy> {
        const EXACT: usize = 6;
        let looks = &with.looks;
        let mut found: Vec<usize> = (0..p.len())
            .filter(|&i| {
                // of two equal neighbours the first one counts
                let higher = |j: usize| p[i] > p[j] || (p[i] == p[j] && i < j);
                !main[i]
                    && db(p[i] / peak) > FLOOR
                    && looks.is_real(i)
                    && looks.around(i).all(higher)
            })
            .collect();
        found.sort_by(|i, j| p[*j].total_cmp(&p[*i]));
        let one = |(n, i): (usize, &usize)| {
            let ears = if n < EXACT { ears } else { &[] };
            let (to, power) = self.top(with, ears, p, which, *i);
            let (angle, tilt) = self.frame.angles(to);
            FalseCopy {
                to,
                angle,
                tilt,
                level: db(power / peak),
            }
        };
        let mut out: Vec<FalseCopy> = found.iter().enumerate().map(one).collect();
        out.sort_by(|a, b| b.level.total_cmp(&a.level));
        out
    }

    /// Level (dB) and phase (radians) of each microphone towards one direction, against what the
    /// beamformer believes, after taking out what all have in common.
    pub fn errors(&self, angle: f64, tilt: f64) -> Result<Vec<(f64, f64)>, String> {
        let f = self.frequencies[self.frequencies.len() / 2];
        let from = [self.frame.toward(angle, tilt)];
        let (x, a) = (self.heard.hear(f, &from)?, self.known.hear(f, &from)?);
        let common = self.inner(&a, &x) / self.inner(&a, &a).re.max(1e-300);
        let one = |(x, a): (&C64, &C64)| {
            let r = x / (a * common);
            (20.0 * r.norm().log10(), r.arg())
        };
        Ok(x.iter().zip(&a).map(one).collect())
    }
}

/// From the look at the echo up to the peak, then down on all sides as far as it falls.
fn main_lobe(looks: &Looks, p: &[f64], start: usize) -> Vec<bool> {
    let mut top = start;
    loop {
        let up = looks.around(top).max_by(|i, j| p[*i].total_cmp(&p[*j]));
        match up {
            Some(i) if p[i] > p[top] => top = i,
            _ => break,
        }
    }
    let mut inside = vec![false; p.len()];
    inside[top] = true;
    let mut open = vec![top];
    while let Some(i) = open.pop() {
        for j in looks.around(i) {
            if !inside[j] && p[j] <= p[i] {
                inside[j] = true;
                open.push(j);
            }
        }
    }
    inside
}

/// Where a function with one top between `low` and `high` is highest (golden section).
fn highest(mut low: f64, mut high: f64, f: impl Fn(f64) -> f64) -> f64 {
    const PART: f64 = 0.618_033_988_749_894_8;
    let (mut a, mut b) = (high - PART * (high - low), low + PART * (high - low));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..24 {
        if fa > fb {
            (high, b, fb) = (b, a, fa);
            a = high - PART * (high - low);
            fa = f(a);
        } else {
            (low, a, fa) = (a, b, fb);
            b = low + PART * (high - low);
            fb = f(b);
        }
    }
    0.5 * (low + high)
}

fn tally(all: &[Output], copies: impl Fn(&Output) -> &[FalseCopy]) -> Tally {
    let first = |o: &Output| copies(o).first().map_or(FLOOR, |c| c.level);
    let strongest: Vec<f64> = all.iter().map(first).collect();
    let worst = all.iter().max_by(|a, b| first(a).total_cmp(&first(b)));
    Tally {
        typical: percentile(&strongest, 50.0),
        worst: worst.map_or(FLOOR, first),
        echo: worst.map_or((0.0, 0.0), |o| (o.angle, o.tilt)),
        copy: worst.and_then(|o| copies(o).first().copied()),
        strongest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bodies, Body, Directions, Patterns, Random};
    use parts::dot;
    use std::f64::consts::PI;

    const C: f64 = 343.2;
    const F: f64 = 40e3;

    /// `count` microphones half a wavelength apart in open air.
    fn line(count: usize) -> Arc<Free> {
        Arc::new(Free::line(count, 0.5 * C / F, C, F))
    }

    fn ideal(heard: Arc<dyn Hears>, mode: Mode) -> Beam {
        let known = Arc::new(Free::of(&*heard));
        Beam::new(heard, known, mode).unwrap()
    }

    fn mirror(normal: V3, strength: f64) -> Arc<Bodies> {
        let at = [0.05, 0.0, 0.01];
        Arc::new(Bodies {
            free: Free::line(16, 0.5 * C / F, C, F),
            bodies: vec![Body::Mirror {
                at,
                normal,
                strength,
            }],
        })
    }

    /// First side lobe of n even weights: the top of sin(nx)/(n·sin x) between its first two zeros.
    fn first_lobe(n: f64) -> f64 {
        let top = (1000..2000).map(|i| {
            let x = PI / n * f64::from(i) * 1e-3;
            ((n * x).sin() / (n * x.sin())).abs()
        });
        20.0 * top.fold(0.0, f64::max).log10()
    }

    #[test]
    fn even_weights_have_the_textbook_side_lobes() {
        // −13.26 dB is the limit for many microphones; 16 of them have −13.15 dB
        assert!((first_lobe(1e4) + 13.26).abs() < 0.01);
        assert!((first_lobe(16.0) + 13.15).abs() < 0.01);
        for n in [16, 200] {
            let o = ideal(line(n), Mode::default())
                .looking(2001)
                .echo(0.0, 0.0)
                .unwrap();
            let first = o.copies[0];
            assert!(
                (first.level - first_lobe(n as f64)).abs() < 0.01,
                "{first:?}"
            );
            assert!(o.added.iter().all(|v| *v < -110.0) && o.off.abs() < 1e-9);
            assert!(o.gain.abs() < 1e-9);
        }
        // 0.886·λ/(n·d), the half-power width of an even line
        let o = ideal(line(16), Mode::default())
            .looking(2001)
            .echo(0.0, 0.0)
            .unwrap();
        assert!(
            (o.width.unwrap() - 0.886 / 8.0).abs() < 1e-3,
            "{:?}",
            o.width
        );
    }

    #[test]
    fn half_a_wavelength_has_no_grating_lobe_until_the_end() {
        let b = ideal(line(16), Mode::default());
        let s = b.survey(&Echoes::default(), &Stop::default()).unwrap();
        assert!(s.heard.worst < -12.9, "{:?}", s.heard.worst);
        // at 90° the wave runs along the line and cannot be told from one from the other end
        let end = b.echo(PI / 2.0, 0.0).unwrap();
        assert!(end.copies[0].level > -0.01 && end.copies[0].angle < -1.56);
        // with a whole wavelength between them it is there from the start
        let wide = Arc::new(Free::line(16, C / F, C, F));
        let o = ideal(wide, Mode::default()).echo(0.3, 0.0).unwrap();
        let expected = (0.3f64.sin() - 1.0).asin();
        assert!(o.copies[0].level > -0.05, "{:?}", o.copies[0]);
        assert!((o.copies[0].angle - expected).abs() < 2e-3);
    }

    #[test]
    fn chebyshev_side_lobes_are_all_alike() {
        let mode = Mode::Sum(Taper::Chebyshev(30.0));
        let o = ideal(line(16), mode).looking(4001).echo(0.0, 0.0).unwrap();
        assert!(o.copies.len() >= 12);
        for c in &o.copies {
            assert!((c.level + 30.0).abs() < 0.02, "{c:?}");
        }
    }

    /// A wall sends the echo again from the mirrored direction d − 2(d·n)n, times its strength.
    #[test]
    fn a_mirror_makes_a_copy_where_and_as_strong_as_theory_says() {
        let mode = Mode::Sum(Taper::Chebyshev(50.0));
        for (normal, angle) in [
            ([1.0, 0.0, 0.0], 0.5),
            ([1.0, 0.0, 1.0], 0.15),
            ([1.0, 0.0, 2.0], -0.4),
        ] {
            let b = ideal(mirror(normal, 0.2), mode).looking(1441);
            let o = b.echo(angle, 0.0).unwrap();
            let d = b.frame().toward(angle, 0.0);
            let n = parts::scale(normal, 1.0 / parts::norm(normal));
            // the wall may send it almost along the line, so compare sines
            let expected = d[0] - 2.0 * dot(d, n) * n[0];
            let c = o.copies[0];
            assert!((c.to[0] - expected).abs() < 5e-3, "{c:?} {expected}");
            assert!((c.level - 20.0 * 0.2f64.log10()).abs() < 0.1, "{c:?}");
            assert!((o.added_copies[0].level - c.level).abs() < 0.2);
        }
    }

    /// Even weights: the copy is weaker than the first side lobe, yet `added` still finds it.
    #[test]
    fn copies_are_parted_from_side_lobes() {
        let b = ideal(mirror([1.0, 0.0, 0.0], 0.15), Mode::default());
        let o = b.echo(0.45, 0.0).unwrap();
        let c = o.added_copies[0];
        assert!((c.angle + 0.45).abs() < 0.02, "{c:?}");
        assert!((c.level - 20.0 * 0.15f64.log10()).abs() < 0.4, "{c:?}");
        assert!((o.own_copies[0].level - first_lobe(16.0)).abs() < 0.3);
    }

    /// Two waves of a mirrored pair, 1 and r: the plain sum steered with the solved patterns takes
    /// each for the other and shows 2r/(1 + r²), more than the r of ideal steering.
    #[test]
    fn calibrating_a_plain_sum_makes_mirror_copies_worse() {
        let heard = mirror([1.0, 0.0, 0.0], 0.2);
        let solved = Arc::new(Patterns::sample(&*heard, &Directions::cut(0.01)).unwrap());
        let tapered = Mode::Sum(Taper::Chebyshev(50.0));
        let before = ideal(heard.clone(), tapered).echo(0.5, 0.0).unwrap();
        let after = Beam::new(heard, solved, tapered).unwrap();
        let after = after.echo(0.5, 0.0).unwrap();
        assert!((before.copies[0].level - 20.0 * 0.2f64.log10()).abs() < 0.2);
        let expected = 20.0 * (2.0 * 0.2 / (1.0 + 0.2 * 0.2f64)).log10();
        assert!((after.copies[0].level - expected).abs() < 0.1);
        assert!(after.off.abs() < 1e-3);
    }

    /// A small body beside the line, in reach of the microphones: the matrix takes it out, and so
    /// does the sharp mode with the right steering.
    #[test]
    fn a_correction_takes_out_what_a_body_adds() {
        let at = [0.006, -0.03, 0.01];
        let heard = Arc::new(Bodies {
            free: Free::line(16, 0.5 * C / F, C, F),
            bodies: vec![Body::Dot { at, size: 6e-3 }],
        });
        let solved = Arc::new(Patterns::sample(&*heard, &Directions::cut(0.01)).unwrap());
        let taper = Taper::Chebyshev(40.0);
        let see = |known: Arc<dyn Hears>, mode| {
            let b = Beam::new(heard.clone(), known, mode).unwrap();
            b.survey(&Echoes::flat(1.0, 9), &Stop::default()).unwrap()
        };
        let free: Arc<dyn Hears> = Arc::new(Free::of(&*heard));
        let before = see(free.clone(), Mode::Sum(taper)).added;
        let after = see(solved.clone(), Mode::Corrected(taper)).added;
        println!(
            "added: {:.1} dB, corrected {:.1} dB",
            before.typical, after.typical
        );
        assert!(before.typical > -23.0 && after.typical < before.typical - 12.0);
        let sharp = Mode::Sharp {
            loading: 20.0,
            smooth: 0,
        };
        let (blind, right) = (see(free, sharp).heard, see(solved, sharp).heard);
        println!(
            "sharp: ideal {:.1} dB, calibrated {:.1} dB",
            blind.typical, right.typical
        );
        assert!(right.worst < -28.0 && blind.typical > -20.0);
    }

    /// Capon's spectrum for one echo in closed form: δ/(1 − ρB) with B the even beam's power and
    /// ρ = n/(n + δ) (Sherman and Morrison).
    #[test]
    fn sharp_mode_matches_the_closed_form() {
        let sharp = Mode::Sharp {
            loading: 20.0,
            smooth: 0,
        };
        let o = ideal(line(16), sharp).echo(0.2, 0.0).unwrap();
        let sum = ideal(line(16), Mode::default()).echo(0.2, 0.0).unwrap();
        let rho = 16.0 / 16.01;
        for (p, b) in o.level.iter().zip(&sum.level) {
            let b = 10f64.powf(b / 10.0);
            let expected = 10.0 * ((1.0 - rho) / (1.0 - rho * b)).log10();
            assert!((p - expected).abs() < 0.01, "{p} {expected}");
        }
        assert!(o.width.unwrap() < 0.4 * sum.width.unwrap());
    }

    #[test]
    fn subarrays_and_the_sparse_mode_find_the_copy() {
        let heard = mirror([1.0, 0.0, 0.0], 0.2);
        let expected = 20.0 * 0.2f64.log10();
        let sharp = Mode::Sharp {
            loading: 30.0,
            smooth: 11,
        };
        let o = ideal(heard.clone(), sharp)
            .looking(721)
            .echo(0.35, 0.0)
            .unwrap();
        let c = o.copies[0];
        assert!(
            (c.angle + 0.35).abs() < 0.02 && (c.level - expected).abs() < 1.5,
            "{c:?}"
        );
        let at = 80f64.to_radians() / 4.0;
        let o = ideal(heard, Mode::Sparse { most: 2 })
            .echo(at, 0.0)
            .unwrap();
        assert_eq!(o.copies.len(), 1);
        let c = o.copies[0];
        assert!(
            (c.angle + at).abs() < 0.01 && (c.level - expected).abs() < 0.1,
            "{c:?}"
        );
    }

    /// Independent phase errors of variance σ² put a floor of (1 − e^(−σ²))/n under the peak's
    /// e^(−σ²) + (1 − e^(−σ²))/n: Van Trees, Optimum Array Processing, 2.6.3.
    #[test]
    fn phase_errors_raise_the_textbook_floor() {
        let (n, spread) = (16, 10f64.to_radians());
        let mut random = Random::new(3);
        let free = Free::line(n, 0.5 * C / F, C, F);
        let (from, to) = Beam::asks(&free.places, &Echoes::flat(0.0, 1), None);
        let answers = free.hear(0, &from).unwrap();
        assert_eq!(to.len(), 361);
        let runs = 300;
        let mut floor = 0.0;
        for _ in 0..runs {
            let gains: Vec<C64> = (0..n)
                .map(|_| C64::from_polar(1.0, spread * random.normal()))
                .collect();
            let (places, all) = (free.places.clone(), vec![F]);
            let heard = crate::Listed::new(places, C, all, &from, answers.clone()).unwrap();
            let o = ideal(Arc::new(heard.with_gains(&gains)), Mode::default());
            floor += 10f64.powf(o.echo(0.0, 0.0).unwrap().floor / 10.0) / f64::from(runs);
        }
        let lost = 1.0 - (-spread * spread).exp();
        let expected = 10.0 * (lost / n as f64 / (1.0 - lost + lost / n as f64)).log10();
        let floor = 10.0 * floor.log10();
        println!("floor {floor:.2} dB, textbook {expected:.2} dB");
        assert!((floor - expected).abs() < 0.3, "{floor} {expected}");
    }

    #[test]
    fn a_square_array_finds_the_direction_in_two_angles() {
        let places = (0..64)
            .map(|i| [f64::from(i % 8) * 4.29e-3, f64::from(i / 8) * 4.29e-3, 0.0])
            .collect();
        let free = Arc::new(Free {
            places,
            c: C,
            frequencies: vec![F],
        });
        let o = ideal(free, Mode::Sum(Taper::Hann)).echo(0.3, 0.4).unwrap();
        assert!(o.off < 0.02, "{}", o.off);
        assert!((o.peak.angle - 0.3).abs() < 0.02 && (o.peak.tilt - 0.4).abs() < 0.02);
        assert!(o.copies[0].level < -20.0, "{:?}", o.copies[0]);
    }

    #[test]
    fn wrong_requests_say_why() {
        let two: Arc<dyn Hears> = line(2);
        let e = Beam::new(line(16), two, Mode::default()).err().unwrap();
        assert!(e.contains("2 microphones"), "{e}");
        let five = Mode::Sum(Taper::Chebyshev(5.0));
        assert!(Beam::new(line(16), line(16), five).is_err());
    }
}
