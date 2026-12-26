//! Times the card's work.
//!
//! Sound at many points: `lu waves POINTS [patches=N]`. The factorisation: `lu METHOD UNKNOWNS [block=N] [memory=MB] [threads=N] [kind=random|walls] [stop=SECONDS]`

use num_complex::{Complex32, Complex64};
use rayon::prelude::*;
use sound_solver::card::{waves, Patch};
use sound_solver::dense::{predict, Dense, Tuning};
use sound_solver::{Method, Options, Stop};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Column `j` of a matrix that need not be kept: any numbers in −1..1, or like a boundary element
/// matrix, with a strong diagonal.
fn column(j: usize, walls: bool, out: &mut [Complex32]) {
    let mut s = (j as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    };
    let n = out.len() as f32;
    for z in &mut *out {
        *z = Complex32::new(next(), next());
        if walls {
            *z /= n.sqrt() * 4.0;
        }
    }
    if walls {
        out[j].re += 0.5;
    }
}

/// Triangles on all sides of a board of 130 x 85 x 1.6 mm, about `count`, with a smooth pressure and
/// slope on them.
fn board(count: usize) -> Vec<Patch> {
    let half = [0.065, 0.0425, 0.0008];
    let step = (4.0 * half[0] * half[1] * 4.0 / count as f64).sqrt();
    let mut patches = Vec::new();
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let across = |i: usize| ((2.0 * half[i] / step).ceil() as usize).max(1);
        let (nu, nv) = (across(u), across(v));
        for side in [-1.0, 1.0] {
            let corner = |i: usize, j: usize| {
                let mut x = [0.0; 3];
                x[axis] = side * half[axis];
                x[u] = half[u] * (2.0 * i as f64 / nu as f64 - 1.0);
                x[v] = half[v] * (2.0 * j as f64 / nv as f64 - 1.0);
                x
            };
            let mut normal = [0.0; 3];
            normal[axis] = side;
            let area = 2.0 * half[u] * half[v] / (nu * nv) as f64;
            for (i, j) in (0..nu).flat_map(|i| (0..nv).map(move |j| (i, j))) {
                let [a, b, c, d] =
                    [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(p, q)| corner(i + p, j + q));
                patches.extend([[a, b, c], [a, c, d]].map(|t| patch(t, normal, area)));
            }
        }
    }
    patches
}

fn patch(corners: [[f64; 3]; 3], normal: [f64; 3], area: f64) -> Patch {
    // Dunavant's rule of degree 4
    let (a, u) = (0.445948490915965, 0.223381589678011);
    let (b, v) = (0.091576213509771, 0.109951743655322);
    let place = |w: [f64; 3]| [0, 1, 2].map(|i| (0..3).map(|c| w[c] * corners[c][i]).sum::<f64>());
    let around = |s: f64| {
        let t = 1.0 - 2.0 * s;
        [[t, s, s], [s, t, s], [s, s, t]].map(place)
    };
    let ([a0, a1, a2], [b0, b1, b2]) = (around(a), around(b));
    let at = [a0, a1, a2, b0, b1, b2];
    let share = [u, u, u, v, v, v].map(|w| w * area);
    let centre = place([1.0 / 3.0; 3]);
    let away = |c: [f64; 3]| {
        (0..3)
            .map(|i| (c[i] - centre[i]).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let radius = corners.map(away).into_iter().fold(0.0, f64::max);
    let four_pi = 4.0 * std::f64::consts::PI;
    let wave = |x: [f64; 3], w: f64, s: f64| {
        let z = Complex64::from_polar(w / four_pi, s * (300.0 * x[0] + 500.0 * x[1]));
        Complex32::new(z.re as f32, z.im as f32)
    };
    Patch {
        centre,
        skip: 4.0 * radius,
        normal,
        at,
        share,
        double: std::array::from_fn(|q| wave(at[q], share[q], 1.0)),
        single: std::array::from_fn(|q| wave(at[q], 200.0 * share[q], -1.0)),
    }
}

/// The same sum in double precision, one point per task.
fn waves_here(k: f64, patches: &[Patch], points: &[[f64; 3]]) -> Vec<(Complex64, f64)> {
    let wide = |z: Complex32| Complex64::new(z.re as f64, z.im as f64);
    let one = |x: &[f64; 3]| {
        let (mut sum, mut angle) = (Complex64::default(), 0.0);
        let from = |y: &[f64; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        for p in patches {
            let d = from(&p.centre);
            if dot(d, d) < p.skip * p.skip {
                continue;
            }
            for q in 0..6 {
                let d = from(&p.at[q]);
                let r2 = dot(d, d);
                let r = r2.sqrt();
                let wave = Complex64::from_polar(1.0 / r, -k * r);
                let slope = dot(d, p.normal) / r2;
                let double = slope * Complex64::new(1.0, k * r);
                sum += wave * (wide(p.double[q]) * double - wide(p.single[q]));
                angle += p.share[q] * slope / r;
            }
        }
        (sum, angle)
    };
    points.par_iter().map(one).collect()
}

fn time_waves(count: usize, patches: usize) -> Result<(), String> {
    let patches = board(patches);
    let k = 2.0 * std::f64::consts::PI * 40_000.0 / 343.2;
    // a picture across the board, from below it to 80 mm above
    let wide = (count as f64).sqrt().ceil() as usize;
    let place = |i: usize| {
        let (u, v) = (
            (i % wide) as f64 / wide as f64,
            (i / wide) as f64 / wide as f64,
        );
        [0.2 * u - 0.1, 0.003, 0.1 * v - 0.02]
    };
    let points: Vec<_> = (0..count).map(place).collect();
    let options = Options::default();
    let mut found = Vec::new();
    for turn in ["first", "again"] {
        let clock = Instant::now();
        found = waves(&options, k, &patches, &points, &Stop::default())?;
        println!(
            "{count} points, {} patches on the card, {turn}: {:.3} s",
            patches.len(),
            clock.elapsed().as_secs_f64()
        );
    }
    // a part of the points spread over all of them
    let every = (count / 2000).max(1);
    let some: Vec<_> = points.iter().copied().step_by(every).collect();
    let clock = Instant::now();
    let right = waves_here(k, &patches, &some);
    let here = clock.elapsed().as_secs_f64() * count as f64 / some.len() as f64;
    let largest = right.iter().map(|r| r.0.norm()).fold(0.0, f64::max);
    let (mut off, mut turned) = (0.0f64, 0.0f64);
    for (a, b) in found.iter().step_by(every).zip(&right) {
        off = off.max((a.0 - b.0).norm());
        turned = turned.max((a.1 - b.1).abs());
    }
    println!(
        "{} threads here: {here:.2} s (from {} points); largest difference {:.1e} of the largest pressure, solid angle {turned:.1e}",
        rayon::current_num_threads(),
        some.len(),
        off / largest,
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let method = match words.first().map(String::as_str) {
        Some("card") => Method::Card,
        Some("processor") => Method::Processor,
        _ => Method::Auto,
    };
    let n: usize = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(2000);
    let set = |name: &str| {
        let mut found = words.iter().filter_map(|w| w.split_once('='));
        found.find(|w| w.0 == name).map(|w| w.1.to_owned())
    };
    let number = |name: &str| set(name).and_then(|v| v.parse::<f64>().ok());
    if words.first().is_some_and(|w| w == "waves") {
        return time_waves(n, number("patches").map_or(20_000, |v| v as usize));
    }
    let walls = set("kind").as_deref() == Some("walls");
    let tuning = Tuning {
        block: number("block").map(|v| v as usize),
        memory: number("memory").map(|v| (v * 1e6) as usize),
        threads: number("threads").map(|v| v as usize),
    };
    let mut a = vec![Complex32::default(); n * n];
    a.par_chunks_mut(n)
        .enumerate()
        .for_each(|(j, c)| column(j, walls, c));

    let options = Options { method, libs: None };
    if method == Method::Auto {
        let clock = Instant::now();
        println!(
            "predicted: {:.2?} ({:.2} s)",
            predict(n, &options),
            clock.elapsed().as_secs_f64()
        );
    }
    let stop = Stop::default();
    let asked = Mutex::new(None);
    let seen = Mutex::new((Instant::now(), 0.0f64, 0.0f32, 0.0f32));
    let watch = |p: sound_solver::Progress| {
        let mut s = seen.lock().unwrap();
        s.1 = s.1.max(s.0.elapsed().as_secs_f64());
        s.3 = s.3.max(p.done - s.2);
        (s.0, s.2) = (Instant::now(), p.done);
    };
    let clock = Instant::now();
    let result = std::thread::scope(|scope| {
        if let Some(after) = number("stop") {
            let (stop, asked) = (stop.clone(), &asked);
            scope.spawn(move || {
                std::thread::sleep(Duration::from_secs_f64(after));
                *asked.lock().unwrap() = Some(Instant::now());
                stop.stop();
            });
        }
        Dense { n, a }.factor_tuned(&tuning, &options, &watch, &stop)
    });
    let factor_s = clock.elapsed().as_secs_f64();
    if let Some(at) = *asked.lock().unwrap() {
        println!(
            "ended {:.3} s after stop: {:?}",
            at.elapsed().as_secs_f64(),
            result.err()
        );
        return Ok(());
    }
    let factor = result?;
    let columns = 16;
    let mut b = vec![Complex32::default(); n * columns];
    b.chunks_mut(n)
        .enumerate()
        .for_each(|(j, c)| column(n + 7 + j, false, c));
    let mut x = b.clone();
    let clock = Instant::now();
    factor.solve(&mut x[..n], 1);
    let one_s = clock.elapsed().as_secs_f64();
    x[..n].copy_from_slice(&b[..n]);
    let clock = Instant::now();
    factor.solve(&mut x, columns);
    let many_s = clock.elapsed().as_secs_f64();

    // ‖Ax − b‖ / ‖b‖ in double precision for the last right-hand side
    let wide = |z: Complex32| Complex64::new(z.re as f64, z.im as f64);
    let (x, b) = (&x[n * (columns - 1)..], &b[n * (columns - 1)..]);
    let zero = || vec![Complex64::default(); n];
    let ax = (0..n)
        .into_par_iter()
        .fold(zero, |mut sum, j| {
            let mut c = vec![Complex32::default(); n];
            column(j, walls, &mut c);
            sum.iter_mut()
                .zip(&c)
                .for_each(|(s, &c)| *s += wide(c) * wide(x[j]));
            sum
        })
        .reduce(zero, |mut a, b| {
            a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
            a
        });
    let norm = |v: &mut dyn Iterator<Item = Complex64>| v.map(|z| z.norm_sqr()).sum::<f64>().sqrt();
    let off = norm(&mut ax.iter().zip(b).map(|(a, &b)| a - wide(b)));
    let size = norm(&mut b.iter().map(|&b| wide(b)));
    let s = seen.lock().unwrap();
    println!(
        "{n} unknowns {}: factor {factor_s:.2} s ({:.0} billion/s), solve 1: {one_s:.2} s, {columns}: {many_s:.2} s, \
         residual {:.1e}, longest silence {:.2} s, largest step {:.1} %",
        if factor.on_card() { "on the card" } else { "on the processor" },
        8.0 / 3.0 * (n as f64).powi(3) / factor_s / 1e9,
        off / size,
        s.1,
        100.0 * s.3,
    );
    if let Some(note) = factor.note() {
        println!("  {note}");
    }
    if let Some(t) = factor.times() {
        println!("  {t:.2?}");
    }
    Ok(())
}
