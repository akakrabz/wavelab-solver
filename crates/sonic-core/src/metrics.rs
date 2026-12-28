//! Side lobes, measured on the computed field.

use std::collections::BinaryHeap;
use std::f64::consts::FRAC_PI_2;

use crate::{db, Beam, Propagator, C64, V3};

/// Highest point of `f` between `a` and `b`, and its value; by golden sections.
pub fn top_between(f: &impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> (f64, f64) {
    const G: f64 = 0.618_033_988_749_895;
    let (mut x, mut y) = (b - G * (b - a), a + G * (b - a));
    let (mut fx, mut fy) = (f(x), f(y));
    for _ in 0..24 {
        if fx > fy {
            (b, y, fy) = (y, x, fx);
            x = b - G * (b - a);
            fx = f(x);
        } else {
            (a, x, fx) = (x, y, fy);
            y = a + G * (b - a);
            fy = f(y);
        }
    }
    if fx > fy {
        (x, fx)
    } else {
        (y, fy)
    }
}

/// Level towards `u`, arc or far.
fn towards(beam: &Beam, u: V3, range: Option<f64>) -> f64 {
    let u = [u[0], u[1], u[2].max(0.0)];
    match range {
        Some(r) => beam.pressure(u.map(|x| x * r)).norm(),
        None => beam.far(u).norm(),
    }
}

/// Largest angle from the axis that is looked at.
///
/// Arcs stop λ/2 above the array.
fn cut_end(beam: &Beam, range: Option<f64>) -> f64 {
    match range {
        Some(r) => (0.5 * beam.wavelength() / r).min(1.0).acos(),
        None => FRAC_PI_2,
    }
}

/// A dip this deep parts two lobes, 0.5 dB.
const DIP: f32 = 0.944;

/// Loudest lobe but the main one, in any direction.
///
/// Whole hemisphere: direction and dB re the main lobe. That is the lobe on which `wanted`
/// lies. A row of elements has a cone for a beam: all of it is main lobe.
pub fn loudest_side_lobe(beam: &Beam, range: Option<f64>, wanted: V3) -> Option<(V3, f64)> {
    let lam = beam.wavelength();
    // side lobes are λ/D wide, D the size along x or y: three points each
    let size = |c: usize| {
        let at = || beam.elements.iter().map(|e| e[c]);
        at().fold(f64::MIN, f64::max) - at().fold(f64::MAX, f64::min) + 2.0 * beam.radius()
    };
    let wide = size(0).max(size(1));
    let n = ((6.0 * wide / lam) as usize).clamp(31, 241) | 1;
    let end = cut_end(beam, range).sin();
    // direction cosines on a square grid
    let axis = |i: usize| end * (2.0 * i as f64 / (n - 1) as f64 - 1.0);
    let lift = |u: f64, v: f64| {
        let inside = u.hypot(v) <= end + 1e-12;
        inside.then(|| [u, v, (1.0 - u * u - v * v).max(0.0).sqrt()])
    };
    let map = match range {
        Some(r) => on_dome(beam, r, n * n, |i| lift(axis(i % n), axis(i / n))),
        None => far_away(beam, n, axis),
    };
    let cell = 2.0 * end / (n - 1) as f64;
    let refine = |i: usize| top_of_lobe(beam, range, [axis(i % n), axis(i / n)], cell);
    let top = |i: &usize| map[*i] > 0.0 && around(*i, n).all(|j| map[j] <= map[*i]);
    let mut peaks: Vec<usize> = (0..n * n).filter(top).collect();
    // even ridges have many: from steps of ½ dB the one next to the x–z plane first
    peaks.sort_by_cached_key(|i| {
        let step = (40.0 * map[*i].log10()).round() as i32;
        (-step, (i / n).abs_diff(n / 2), *i)
    });
    let index = |c: f64| ((c / end + 1.0) * 0.5 * (n - 1) as f64).round().max(0.0) as usize;
    let mut main = index(wanted[1]).min(n - 1) * n + index(wanted[0]).min(n - 1);
    let higher = |at: usize| {
        let up = around(at, n).max_by(|a, b| map[*a].total_cmp(&map[*b]));
        up.filter(|up| map[*up] > map[at])
    };
    while let Some(up) = higher(main) {
        main = up;
    }
    let loud = refine(main).1;
    if loud <= 0.0 {
        return None;
    }

    // refining can swap near-equal lobes
    let others = behind_a_dip(&map, n, main, &peaks, 12);
    let found: Vec<([f64; 2], f64)> = others.into_iter().map(refine).collect();
    // of equal ones, one in the plane of an axis is told more easily
    let top = found.iter().map(|f| f.1).fold(0.0, f64::max);
    let order = |c: &[f64; 2]| match c.map(f64::abs) {
        [_, v] if v < cell => 2.0 + c[0],
        [u, _] if u < cell => c[1],
        _ => -2.0 + 0.1 * c[1],
    };
    let (c, a) = found
        .into_iter()
        .filter(|f| f.1 > 0.995 * top)
        .max_by(|a, b| order(&a.0).total_cmp(&order(&b.0)))?;
    Some((lift(c[0], c[1])?, db(a / loud)))
}

/// A cell of an n × n map and the cells round it.
fn around(i: usize, n: usize) -> impl Iterator<Item = usize> {
    let near = |c: usize| c.saturating_sub(1)..=(c + 1).min(n - 1);
    let (across, down) = (near(i % n), near(i / n));
    down.flat_map(move |b| across.clone().map(move |a| b * n + a))
}

/// The first `most` of `peaks`, sorted from high to low, that a dip parts from the main lobe.
///
/// A flood from the main lobe downwards: what is still dry lies behind a dip.
fn behind_a_dip(map: &[f32], n: usize, main: usize, peaks: &[usize], most: usize) -> Vec<usize> {
    let mut wet = vec![false; map.len()];
    let mut shore = BinaryHeap::from([(Level(map[main]), main)]);
    wet[main] = true;
    let mut low = map[main];
    let mut found = Vec::new();
    for &p in peaks {
        while !wet[p] && low >= DIP * map[p] {
            let Some((Level(level), i)) = shore.pop() else {
                break;
            };
            low = low.min(level);
            if low < DIP * map[p] {
                // not yet: a lower lobe may want it
                shore.push((Level(level), i));
                break;
            }
            for j in around(i, n) {
                if !std::mem::replace(&mut wet[j], true) {
                    shore.push((Level(map[j]), j));
                }
            }
        }
        if !wet[p] {
            found.push(p);
            if found.len() == most {
                break;
            }
        }
    }
    found
}

/// Highest point within about `cell` of a direction: cosines along x and y, and the level.
pub fn top_of_lobe(beam: &Beam, range: Option<f64>, from: [f64; 2], cell: f64) -> ([f64; 2], f64) {
    let end = cut_end(beam, range).sin();
    let look = |[u, v]: [f64; 2]| {
        let s = u.hypot(v);
        if s > end + 1e-12 {
            return 0.0;
        }
        towards(beam, [u, v, (1.0 - s * s).max(0.0).sqrt()], range)
    };
    let (mut c, mut best) = (from, look(from));
    for d in [0, 1, 0, 1] {
        let moved = |s: f64| {
            let mut q = c;
            q[d] += s;
            q
        };
        let (s, a) = top_between(&|s| look(moved(s)), -cell, cell);
        if a > best {
            (c, best) = (moved(s), a);
        }
    }
    (c, best)
}

/// Orders the cells of a flood.
#[derive(PartialEq)]
struct Level(f32);

impl Eq for Level {}

impl PartialOrd for Level {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Level {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Levels at distance `r` in `count` directions; 0 where there is none.
fn on_dome(beam: &Beam, r: f64, count: usize, dir: impl Fn(usize) -> Option<V3>) -> Vec<f32> {
    let (cells, points): (Vec<usize>, Vec<V3>) = (0..count)
        .filter_map(|i| Some((i, dir(i)?.map(|x| x * r))))
        .unzip();
    let mut map = vec![0.0; count];
    let (mut prop, mut out) = (Propagator::default(), Vec::new());
    // small batches bound the memory
    for (cells, points) in cells.chunks(4096).zip(points.chunks(4096)) {
        prop.set_points(beam, points);
        prop.sum(&beam.weights, &mut out);
        for (i, p) in cells.iter().zip(&out) {
            map[*i] = p.norm();
        }
    }
    map
}

/// Far-field strengths at n × n direction cosines, as `Beam::far`; 0 where there is none.
///
/// Σ w·e^{jk(xu + yv)} splits into e^{jkyv}·Σ w·e^{jkxu} for elements of one y.
fn far_away(beam: &Beam, n: usize, axis: impl Fn(usize) -> f64) -> Vec<f32> {
    let turn = |x: f64| C64::from_polar(1.0, beam.k * x);
    let mut rows: Vec<(f64, Vec<C64>)> = Vec::new();
    for (e, w) in beam.elements.iter().zip(&beam.weights) {
        if w.norm_sqr() == 0.0 {
            continue;
        }
        if rows.last().is_none_or(|r| r.0 != e[1]) {
            rows.push((e[1], vec![C64::new(0.0, 0.0); n]));
        }
        let (_, sums) = rows.last_mut().expect("just made");
        for (i, s) in sums.iter_mut().enumerate() {
            *s += w * turn(e[0] * axis(i));
        }
    }
    let rows: Vec<(f64, Vec<[f32; 2]>)> = rows
        .into_iter()
        .map(|(y, sums)| (y, sums.iter().map(|c| [c.re as f32, c.im as f32]).collect()))
        .collect();
    let mut map = vec![0.0f32; n * n];
    let mut sum = vec![[0.0f32; 2]; n];
    for (j, line) in map.chunks_exact_mut(n).enumerate() {
        let v = axis(j);
        sum.fill([0.0; 2]);
        for (y, part) in &rows {
            let t = turn(y * v);
            let (c, s) = (t.re as f32, t.im as f32);
            for (o, p) in sum.iter_mut().zip(part) {
                o[0] += p[0] * c - p[1] * s;
                o[1] += p[0] * s + p[1] * c;
            }
        }
        for (i, (m, a)) in line.iter_mut().zip(&sum).enumerate() {
            let side = axis(i).hypot(v);
            if side <= 1.0 + 1e-12 {
                *m = a[0].hypot(a[1]) * crate::piston(beam.ka * side).abs() as f32;
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{unit, ArraySpec, Law, Layout, Medium};

    fn beam(spec: &ArraySpec, medium: Medium, law: Law) -> Beam {
        let k = std::f64::consts::TAU / medium.wavelength(spec.freq_hz);
        Beam::new(spec, &medium, &law.drive(&spec.positions(), k))
    }

    /// Six lobes round a focus in tissue: 331 parts of 3.8 mm, 4 mm apart, 1 MHz, 80 mm deep.
    ///
    /// Sum of the 331 waves apart from this crate, 80 mm from the middle of the board: −8.12 dB at
    /// 26.07° in the y–z plane and 60° on. In the x–z plane nothing is above −23 dB.
    #[test]
    fn a_hexagon_has_its_worst_lobes_off_the_x_z_plane() {
        let spec = ArraySpec {
            layout: Layout::Hex { rings: 10 },
            pitch: 4e-3,
            radius: 1.9e-3,
            freq_hz: 1e6,
            ..Default::default()
        };
        let at = [0.0, 0.0, 0.08];
        let b = beam(&spec, Medium::Tissue, Law::Focus { at });
        let (u, level) = loudest_side_lobe(&b, Some(0.08), [0.0, 0.0, 1.0]).unwrap();
        assert!(u[0].abs() < 0.02 && u[1].abs() > 0.3, "{u:?}");
        assert!((level + 8.12).abs() < 0.1, "{level}");
        assert!(
            (u[1].abs().asin().to_degrees() - 26.07).abs() < 0.2,
            "{u:?}"
        );
        // sixty degrees on there is another, in no plane of its own
        let turned = towards(&b, [u[1] * 0.75f64.sqrt(), 0.5 * u[1], u[2]], Some(0.08));
        assert!((db(turned / b.pressure(at).norm()) - level).abs() < 0.3);
    }

    #[test]
    fn lobes_are_judged_against_the_beam_that_was_asked_for() {
        // 1.16 λ apart, 35°: the grating lobe wins, 3.2 dB in the x–z cut
        for turn in [0.0, 90.0] {
            let law = Law::Steer {
                theta: 35f64.to_radians(),
                phi: f64::to_radians(turn),
            };
            let b = beam(&ArraySpec::default(), Medium::default(), law);
            let (u, level) = loudest_side_lobe(&b, None, law.direction()).unwrap();
            assert!((level - 3.2).abs() < 0.1, "{turn}: {level}");
            let along = if turn == 0.0 { u[0] } else { u[1] };
            assert!(
                (along.asin().to_degrees() + 16.0).abs() < 1.0,
                "{turn}: {u:?}"
            );
            let (_, below) = loudest_side_lobe(&b, None, u).unwrap();
            assert!((below + level).abs() < 0.01, "{below}");
        }
    }

    /// Along the cone of a row the level is even: that is beam, not lobe.
    #[test]
    fn the_cone_of_a_row_is_no_side_lobe() {
        for steer in [0.0, 30.0, 60.0] {
            let spec = ArraySpec {
                layout: Layout::Line { n: 16 },
                pitch: 4.29e-3,
                radius: 1.3e-3,
                ..Default::default()
            };
            let law = Law::Steer {
                theta: f64::to_radians(steer),
                phi: 0.0,
            };
            let b = beam(&spec, Medium::default(), law);
            // the second peak of the x–z cut
            let angle = |i: i32| 1e-4 * f64::from(i);
            let at = |i: i32| b.far(unit(angle(i), 0.0)).norm();
            let mut peaks: Vec<i32> = (-15_707..=15_707)
                .filter(|&i| at(i) >= at(i - 1) && at(i) > at(i + 1))
                .collect();
            peaks.sort_by(|a, b| at(*b).total_cmp(&at(*a)));
            let (theta, want) = (angle(peaks[1]), db(at(peaks[1]) / at(peaks[0])));
            let (u, level) = loudest_side_lobe(&b, None, law.direction()).unwrap();
            assert!((level - want).abs() < 0.05, "{steer}: {level} {want}");
            // straight ahead both sides are equal
            let theta = if steer == 0.0 {
                theta.abs().copysign(u[0])
            } else {
                theta
            };
            assert!((u[0].asin() - theta).abs() < 0.01, "{steer}: {u:?}");
            assert!(u[1].abs() < 0.02, "{steer}: {u:?}");
        }
    }
}
