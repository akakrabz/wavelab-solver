//! A rigid sphere against its exact series.

use parts::{norm, scale, Mesh, V3};
use sound_solver::{Air, Options, Source, Stop, System, C64};
use std::f64::consts::PI;
use std::sync::Arc;

/// A subdivided icosahedron of radius `a`.
fn sphere(a: f64, halvings: usize) -> Mesh {
    let g = (1.0 + 5f64.sqrt()) / 2.0;
    let mut nodes: Vec<V3> = vec![];
    for s in [-1.0, 1.0] {
        for t in [-g, g] {
            nodes.extend([[0.0, s, t], [s, t, 0.0], [t, 0.0, s]]);
        }
    }
    let mut triangles: Vec<[u32; 3]> = vec![];
    let far = |i: usize, j: usize| norm(parts::sub(nodes[i], nodes[j]));
    for i in 0..12 {
        for j in i + 1..12 {
            for l in j + 1..12 {
                if far(i, j) < 2.1 && far(j, l) < 2.1 && far(i, l) < 2.1 {
                    let out = parts::dot(nodes[i], parts::cross(nodes[j], nodes[l])) > 0.0;
                    let (j, l) = if out { (j, l) } else { (l, j) };
                    triangles.push([i as u32, j as u32, l as u32]);
                }
            }
        }
    }
    assert_eq!(triangles.len(), 20);
    for _ in 0..halvings {
        let mut middle = std::collections::HashMap::new();
        let mut next = vec![];
        for [i, j, l] in triangles {
            let mut mid = |a: u32, b: u32| {
                *middle.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    nodes.push(scale(parts::add(nodes[a as usize], nodes[b as usize]), 0.5));
                    let last = nodes.len() - 1;
                    nodes[last] = scale(nodes[last], (1.0 + g * g).sqrt() / norm(nodes[last]));
                    last as u32
                })
            };
            let (x, y, z) = (mid(i, j), mid(j, l), mid(l, i));
            next.extend([[i, x, z], [x, j, y], [z, y, l], [x, y, z]]);
        }
        triangles = next;
    }
    let nodes = nodes.iter().map(|&q| scale(q, a / norm(q))).collect();
    let part = vec![0; triangles.len()];
    Mesh {
        nodes,
        triangles,
        part,
    }
}

/// Spherical Hankel functions of the second kind h₀ … h_n and their slopes, upwards recursion for y
/// and downwards for j (Abramowitz and Stegun, 10.1).
fn hankel(x: f64, n: usize) -> (Vec<C64>, Vec<C64>) {
    let mut y = vec![-x.cos() / x, -x.cos() / (x * x) - x.sin() / x];
    for i in 1..n {
        y.push((2 * i + 1) as f64 / x * y[i] - y[i - 1]);
    }
    let top = n + 30 + x as usize;
    let mut j = vec![0.0; top + 2];
    j[top] = 1e-250;
    for i in (1..=top).rev() {
        j[i - 1] = (2 * i + 1) as f64 / x * j[i] - j[i + 1];
        if j[i - 1].abs() > 1e200 {
            j.iter_mut().for_each(|v| *v *= 1e-250);
        }
    }
    let one = if x.sin().abs() > 0.1 {
        x.sin() / x / j[0]
    } else {
        (x.sin() / (x * x) - x.cos() / x) / j[1]
    };
    let h: Vec<C64> = (0..=n).map(|i| C64::new(j[i] * one, -y[i])).collect();
    let slope = (0..=n)
        .map(|i| match i {
            0 => -h[1],
            _ => h[i - 1] - (i + 1) as f64 / x * h[i],
        })
        .collect();
    (h, slope)
}

/// P₀ … P_n.
fn legendre(c: f64, n: usize) -> Vec<f64> {
    let mut p = vec![1.0, c];
    for i in 1..n {
        let m = i as f64;
        p.push(((2.0 * m + 1.0) * c * p[i] - m * p[i - 1]) / (m + 1.0));
    }
    p
}

const TERMS: usize = 40;

/// Pressure on a rigid sphere for a unit plane wave; `c` is the cosine to where it comes from. With
/// the Wronskian: p = −j/(ka)² Σ (2n + 1) jⁿ Pₙ/h′ₙ(ka) (Morse and Ingard, Theoretical Acoustics, 8.2).
fn on_sphere(ka: f64, c: f64) -> C64 {
    let (_, slope) = hankel(ka, TERMS);
    let p = legendre(c, TERMS);
    let j = C64::new(0.0, 1.0);
    let sum: C64 = (0..TERMS)
        .map(|n| (2 * n + 1) as f64 * j.powu(n as u32) * p[n] / slope[n])
        .sum();
    -j / (ka * ka) * sum
}

/// Scattered far field over the radius.
fn scattered(ka: f64, c: f64) -> C64 {
    let (_, slope) = hankel(ka, TERMS);
    let p = legendre(c, TERMS);
    let j = C64::new(0.0, 1.0);
    // −Σ (2n+1) jⁿ j′ₙ/h′ₙ hₙ(kr) Pₙ, and hₙ(kr) → jⁿ⁺¹ e^(−jkr)/(kr)
    let sum: C64 = (0..TERMS)
        .map(|n| (2 * n + 1) as f64 * j.powu(2 * n as u32 + 1) * p[n] * slope[n].re / slope[n])
        .sum();
    -sum / ka
}

fn directions() -> Vec<V3> {
    let mut out = vec![];
    for i in 0..19 {
        for l in 0..8 {
            let (t, p) = (PI * i as f64 / 18.0, PI * l as f64 / 4.0 + 0.1);
            out.push([t.sin() * p.cos(), t.sin() * p.sin(), t.cos()]);
        }
    }
    out
}

fn rms(got: &[C64], want: &[C64]) -> f64 {
    let off: f64 = got.iter().zip(want).map(|(a, b)| (a - b).norm_sqr()).sum();
    let all: f64 = want.iter().map(|b| b.norm_sqr()).sum();
    (off / all).sqrt()
}

fn build(mesh: Mesh, ka: f64, a: f64) -> System {
    let air = Air::default();
    let f = ka / a * air.c / (2.0 * PI);
    System::build(
        Arc::new(mesh),
        air,
        f,
        &Options::default(),
        &|_| {},
        &Stop::default(),
    )
    .unwrap()
}

/// The radius of the ball with the volume of the mesh: flat triangles lie inside the round surface.
fn even(mesh: &Mesh) -> f64 {
    (3.0 * mesh.volume() / (4.0 * PI)).cbrt()
}

/// Errors on the surface and far away, and nodes per wavelength.
fn plane_error(ka: f64, halvings: usize) -> (f64, f64, f64) {
    let mesh = sphere(0.01, halvings);
    let a = even(&mesh);
    let s = build(mesh, ka, a);
    let from = [0.48, 0.6, 0.64];
    let source = Source::Plane {
        from,
        pressure: C64::new(1.0, 0.0),
    };
    let on = s.solve(&[source], &Stop::default()).unwrap().remove(0);
    let want: Vec<C64> = s
        .mesh
        .nodes
        .iter()
        .map(|&x| on_sphere(ka, parts::dot(x, from) / norm(x)))
        .collect();
    let to = directions();
    let far = s.far(&on, &to);
    let far_want: Vec<C64> = to
        .iter()
        .map(|&d| a * scattered(ka, parts::dot(d, from)))
        .collect();
    let edge = (s.mesh.whole_area() / s.mesh.triangles.len() as f64 * 4.0 / 3f64.sqrt()).sqrt();
    let per_wave = 2.0 * PI * a / ka / edge;
    (rms(&on.p, &want), rms(&far, &far_want), per_wave)
}

/// Rigid sphere in a plane wave, also at the resonances of a hollow sphere: ka = π, 4.493 and 2π,
/// zeros of j₀ and j₁. Second order: a quarter of the error for half the edge.
#[test]
fn plane_wave_on_a_sphere() {
    for (ka, near_goal, far_goal) in [
        (0.1, 4e-4, 0.002),
        (1.0, 0.003, 0.002),
        (2.0, 0.008, 0.004),
        (PI, 0.016, 0.006),
        (4.493409, 0.03, 0.012),
        (2.0 * PI, 0.055, 0.02),
    ] {
        let (coarse, coarse_far, _) = plane_error(ka, 2);
        let (near, far, waves) = plane_error(ka, 3);
        println!("ka {ka:.3}, {waves:.1} points per wavelength: surface {near:.2e} ({:.1} times less) far {far:.2e} ({:.1})", coarse / near, coarse_far / far);
        assert!(
            near < near_goal && far < far_goal,
            "ka {ka}: {near:.2e} {far:.2e}"
        );
        assert!(coarse / near > 3.4 && coarse_far / far > 3.4, "ka {ka}");
    }
}

/// Up to ka = 10 on 2,562 nodes.
#[test]
#[ignore = "about a minute"]
fn plane_wave_on_a_finer_sphere() {
    for ka in [PI, 4.493409, 2.0 * PI, 10.0] {
        let (near, far, waves) = plane_error(ka, 4);
        println!("ka {ka:.3}, {waves:.1} points per wavelength: surface {near:.2e} far {far:.2e}");
        assert!(near < 0.035 && far < 0.01, "ka {ka}: {near:.2e} {far:.2e}");
    }
}

/// jωρQ·(−jk/4π) Σ (2n + 1) … Pₙ: a point source at r₀ ≥ a (Morse and Ingard, 7.2 and 8.2; G as a
/// sum of jₙ(kr₋)hₙ(kr₊)Pₙ). Pressure on the sphere, and far field.
fn from_point(k: f64, a: f64, r0: f64, c: f64, wrho: f64) -> (C64, C64) {
    let n = 60;
    let j = C64::new(0.0, 1.0);
    let (_, slope) = hankel(k * a, n);
    let (h0, _) = hankel(k * r0, n);
    let p = legendre(c, n);
    let front = j * wrho * -j * k / (4.0 * PI);
    // for many n the terms on the surface go to 2j/(ka)·(a/r₀)ⁿ⁺¹ Pₙ, whose sum is known (Legendre)
    let (t, tail) = (a / r0, 2.0 * j / (k * a));
    let mut near = tail * t / (1.0 - 2.0 * t * c + t * t).sqrt();
    let mut far = C64::new(0.0, 0.0);
    for i in 0..n {
        let m = (2 * i + 1) as f64 * p[i];
        near += m * -j / (k * a).powi(2) / slope[i] * h0[i] - tail * t.powi(i as i32 + 1) * p[i];
        let sent = if r0 > a {
            h0[i].re - slope[i].re / slope[i] * h0[i]
        } else {
            -j / (k * a).powi(2) / slope[i]
        };
        far += m * sent * j.powu(i as u32 + 1) / k;
    }
    (front * near, front * far)
}

#[test]
fn point_source_on_and_near_a_sphere() {
    let ka = 3.0;
    let mesh = sphere(0.01, 3);
    let a = even(&mesh);
    let top = scale(
        mesh.corners(77).into_iter().fold([0.0; 3], parts::add),
        1.0 / 3.0,
    );
    let out = scale(top, 1.0 / norm(top));
    let s = build(mesh, ka, a);
    let k = ka / a;
    let wrho = k * s.air.c * s.air.rho;
    let flow = C64::new(1.0, 0.0);
    for (gap, near_goal, far_goal) in [
        (0.0, 0.02, 0.002),
        (0.02, 0.02, 0.002),
        (0.3, 0.02, 0.002),
        (1.5, 0.02, 0.002),
    ] {
        let at = if gap == 0.0 {
            top
        } else {
            scale(out, a * (1.0 + gap))
        };
        let on = s
            .solve(&[Source::Point { at, flow }], &Stop::default())
            .unwrap()
            .remove(0);
        let r0 = a * (1.0 + gap);
        let cos = |x: V3| parts::dot(x, out) / norm(x);
        // where the series converges well
        let away: Vec<usize> = (0..s.mesh.nodes.len())
            .filter(|&i| cos(s.mesh.nodes[i]) < 0.9)
            .collect();
        let got: Vec<C64> = away.iter().map(|&i| on.p[i]).collect();
        let want: Vec<C64> = away
            .iter()
            .map(|&i| from_point(k, a, r0, cos(s.mesh.nodes[i]), wrho).0)
            .collect();
        let to = directions();
        let far_want: Vec<C64> = to
            .iter()
            .map(|&d| from_point(k, a, r0, cos(d), wrho).1)
            .collect();
        let far = s.far(&on, &to);
        let (near, off) = (rms(&got, &want), rms(&far, &far_want));
        println!("source {gap} radii above: surface {near:.2e} far {off:.2e}");
        assert!(
            near < near_goal && off < far_goal,
            "{gap}: {near:.2e} {off:.2e}"
        );

        // the power that leaves is the power that the source gives
        let (sent, gone) = (s.power(&on), power_far(&s, &on));
        println!("  power {sent:.4e} {gone:.4e}");
        assert!(
            (sent / gone - 1.0).abs() < 0.015,
            "{gap}: {sent:.4e} {gone:.4e}"
        );
    }
}

/// Power through a large sphere: ∫ |F|²/(2ρc) over all directions, exact for smooth F.
fn power_far(s: &System, on: &sound_solver::Surface) -> f64 {
    let n = 40;
    let mut sum = 0.0;
    let mut to = vec![];
    let mut w = vec![];
    for i in 0..n {
        for l in 0..2 * n {
            // equal steps in height carry equal areas
            let z: f64 = -1.0 + (2.0 * i as f64 + 1.0) / n as f64;
            let r = (1.0 - z * z).sqrt();
            let p = PI * l as f64 / n as f64;
            to.push([r * p.cos(), r * p.sin(), z]);
            w.push(4.0 * PI / (2 * n * n) as f64);
        }
    }
    for (f, w) in s.far(on, &to).iter().zip(w) {
        sum += w * f.norm_sqr();
    }
    sum / (2.0 * s.air.rho * s.air.c)
}

#[test]
fn near_far_inside_and_swapped() {
    let mesh = sphere(0.01, 2);
    let s = build(mesh, 2.0, 0.01);
    let flow = C64::new(1.0, 0.0);
    let (x, y) = ([0.004, 0.013, 0.002], [-0.012, 0.001, 0.009]);
    let sources = [Source::Point { at: x, flow }, Source::Point { at: y, flow }];
    let on = s.solve(&sources, &Stop::default()).unwrap();

    // swapped source and receiver
    let (a, b) = (s.field(&on[0], &[y])[0], s.field(&on[1], &[x])[0]);
    println!("swapped: {:.1e}", (a - b).norm() / a.norm());
    assert!((a - b).norm() < 0.01 * a.norm(), "{a} {b}");

    // the far field is the field far away
    let k = s.wavenumber();
    for d in directions().into_iter().step_by(7) {
        let r = 2000.0;
        let far = s.far(&on[0], &[d])[0] * C64::from_polar(1.0 / r, -k * r);
        let near = s.field(&on[0], &[scale(d, r)])[0];
        assert!(
            (far - near).norm() < 1e-3 * near.norm().max(1e-3 * far.norm()),
            "{far} {near}"
        );
    }

    // nothing inside, and the surface pressure on the surface
    let middle = |t: usize| {
        let [a, b, c] = s.mesh.corners(t);
        scale(parts::add(parts::add(a, b), c), 1.0 / 3.0)
    };
    assert_eq!(
        s.inside(&[[0.0; 3], x, [0.0, 0.0, 0.0105]]),
        [true, false, false]
    );
    assert_eq!(
        s.field(&on[0], &[[0.0; 3], [0.001, 0.002, -0.003]]),
        [C64::new(0.0, 0.0); 2]
    );
    let mut worst = 0.0f64;
    for t in (0..s.mesh.triangles.len()).step_by(17) {
        let on_it = s.mesh.triangles[t]
            .iter()
            .map(|&i| on[1].p[i as usize])
            .sum::<C64>()
            / 3.0;
        let just_above = scale(s.mesh.normal(t), 1e-7);
        for x in [middle(t), parts::add(middle(t), just_above)] {
            let f = s.field(&on[1], &[x])[0];
            worst = worst.max((f - on_it).norm() / on_it.norm());
        }
    }
    println!("on the surface: {worst:.1e}");
    assert!(worst < 0.05, "{worst}");
}

#[test]
fn stops_soon_and_says_what_is_wrong() {
    let stop = Stop::default();
    let mesh = Arc::new(sphere(0.01, 4));
    let clock = std::time::Instant::now();
    let halt = |p: sound_solver::Progress| {
        if p.done > 0.05 {
            stop.stop();
        }
    };
    let at = std::sync::Mutex::new(None);
    let watch = |p: sound_solver::Progress| {
        halt(p);
        if stop.stopped() {
            at.lock().unwrap().get_or_insert(std::time::Instant::now());
        }
    };
    let run = System::build(
        mesh,
        Air::default(),
        40e3,
        &Options::default(),
        &watch,
        &stop,
    );
    assert_eq!(run.err().as_deref(), Some(Stop::WORDS));
    let late = at.lock().unwrap().map(|t| t.elapsed().as_secs_f64());
    println!(
        "stopped after {late:?} s of {:.2} s",
        clock.elapsed().as_secs_f64()
    );
    assert!(late.is_some_and(|t| t < 0.5));

    let s = build(sphere(0.01, 1), 1.0, 0.01);
    let ask = |source| s.solve(&[source], &Stop::default()).unwrap_err();
    let flow = C64::new(1.0, 0.0);
    println!(
        "{}",
        ask(Source::Point {
            at: [0.001; 3],
            flow
        })
    );
    println!(
        "{}",
        ask(Source::Piston {
            at: [0.0, 0.0, 0.02],
            facing: [0.0, 0.0, 1.0],
            radius: 1e-3,
            velocity: flow
        })
    );
}
