//! Boards at 40 kHz: no exact answer, so energy, finer meshes and swapped ends.

use parts::{Detail, Part, Port, Scene, Shape, V3};
use sound_solver::{Air, Options, Source, Stop, Surface, System, C64};
use std::f64::consts::PI;
use std::sync::Arc;

const MM: f64 = 1e-3;

/// A small plate of the board's thickness, one port near its edge.
fn plate(width: f64, depth: f64) -> Scene {
    let board = Shape::Board {
        width,
        depth,
        thickness: 1.6 * MM,
        corner: 1.0 * MM,
        outline: Vec::new(),
    };
    Scene {
        parts: vec![Part::new("board", board, 0.0, 0.0)],
        ports: vec![Port {
            name: "m1".into(),
            x: 1.0 * MM,
            y: 0.5 * depth - 3.0 * MM,
            radius: 0.5 * MM,
            bottom: false,
        }],
    }
}

fn build(scene: &Scene, detail: &Detail) -> System {
    let mesh = Arc::new(parts::mesh(scene, detail).unwrap());
    System::build(
        mesh,
        Air::default(),
        40e3,
        &Options::default(),
        &|_| {},
        &Stop::default(),
    )
    .unwrap()
}

fn piston(scene: &Scene, port: usize) -> Source {
    let p = &scene.ports[port];
    let (at, facing) = scene.place(p);
    Source::Piston {
        at,
        facing,
        radius: p.radius,
        velocity: C64::new(1e-6 / (PI * p.radius * p.radius), 0.0),
    }
}

fn one(s: &System, source: Source) -> Surface {
    s.solve(&[source], &Stop::default()).unwrap().remove(0)
}

/// Evenly over the sphere (Fibonacci).
fn directions(n: usize) -> Vec<V3> {
    (0..n)
        .map(|i| {
            let z = 1.0 - (2.0 * i as f64 + 1.0) / n as f64;
            let a = i as f64 * 2.399963229728653;
            let r = (1.0 - z * z).sqrt();
            [r * a.cos(), r * a.sin(), z]
        })
        .collect()
}

fn rms(a: &[C64], b: &[C64]) -> f64 {
    let off: f64 = a.iter().zip(b).map(|(a, b)| (a - b).norm_sqr()).sum();
    (off / b.iter().map(|b| b.norm_sqr()).sum::<f64>()).sqrt()
}

fn power_far(s: &System, on: &Surface) -> f64 {
    let to = directions(2000);
    let sum: f64 = s.far(on, &to).iter().map(|f| f.norm_sqr()).sum();
    sum / 2000.0 * 4.0 * PI / (2.0 * s.air.rho * s.air.c)
}

/// The faces are a fifth of a wavelength apart and must not see through each other.
#[test]
fn a_thin_plate_against_finer_meshes() {
    let scene = plate(17.0 * MM, 13.0 * MM);
    let fine = Detail {
        edges: Some(0.45 * MM),
        ..Detail::even(0.9 * MM)
    };
    let best = build(&scene, &fine);
    let on = one(&best, piston(&scene, 0));
    let to = directions(300);
    let want = best.far(&on, &to);
    let loud = want.iter().map(|v| v.norm()).fold(0.0, f64::max);
    println!("{} points as the reference", best.mesh.nodes.len());
    for (size, edges, goal) in [(2.1, 2.1, 0.05), (1.4, 1.4, 0.025), (1.4, 0.7, 0.015)] {
        let d = Detail {
            edges: Some(edges * MM),
            ..Detail::even(size * MM)
        };
        let s = build(&scene, &d);
        let on = one(&s, piston(&scene, 0));
        let far = s.far(&on, &to);
        let off = rms(&far, &want);
        let down: Vec<usize> = (0..to.len()).filter(|&i| to[i][2] < -0.3).collect();
        let pick = |v: &[C64]| -> Vec<C64> { down.iter().map(|&i| v[i]).collect() };
        let below = rms(&pick(&far), &pick(&want));
        let worst = (0..to.len())
            .filter(|&i| want[i].norm() > 0.1 * loud)
            .map(|i| (20.0 * (far[i].norm() / want[i].norm()).log10()).abs())
            .fold(0.0, f64::max);
        let (sent, gone) = (s.power(&on), power_far(&s, &on));
        println!(
            "size {size} edges {edges} mm, {} points: far field {off:.2e}, below the board {below:.2e}, \
             worst direction within 20 dB of the loudest {worst:.2} dB, power {:.2e} off",
            s.mesh.nodes.len(),
            sent / gone - 1.0
        );
        assert!(off < goal && (sent / gone - 1.0).abs() < 2.0 * goal);
    }
}

/// What a port sends in a direction is what it hears from there.
#[test]
fn a_port_hears_as_it_sends() {
    let mut scene = plate(20.0 * MM, 16.0 * MM);
    let can = Shape::Can {
        diameter: 6.0 * MM,
        height: 5.0 * MM,
    };
    scene.parts.push(Part::new("c1", can, 2.0 * MM, -3.0 * MM));
    let d = Detail::even(1.4 * MM).at_ports(&scene, 0.5 * MM);
    let s = build(&scene, &d);
    let source = piston(&scene, 0);
    let to = directions(12);
    let sent = one(&s, source);
    let far = s.far(&sent, &to);
    let waves: Vec<Source> = to
        .iter()
        .map(|&from| Source::Plane {
            from,
            pressure: C64::new(1.0, 0.0),
        })
        .collect();
    let heard = s.solve(&waves, &Stop::default()).unwrap();
    let wrho = 2.0 * PI * 40e3 * s.air.rho;
    // F·4π/(jωρQ), Q = 1e-6 m³/s
    let unit = 4.0 * PI / (C64::new(0.0, wrho) * 1e-6);
    let (at, _) = scene.place(&scene.ports[0]);
    // the port hears the mean over its opening: four points give it exactly for cubics
    let r = scene.ports[0].radius / 2f64.sqrt();
    let spots: Vec<V3> = [[r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r]]
        .iter()
        .map(|d| [at[0] + d[0], at[1] + d[1], at[2]])
        .collect();
    let mut off = 0.0f64;
    for (f, on) in far.iter().zip(&heard) {
        let p = s.field(on, &spots).iter().sum::<C64>() / 4.0;
        let e = (f * unit - p).norm();
        println!("sends {:.4} hears {:.4}", (f * unit).norm(), p.norm());
        off = off.max(e);
    }
    println!("{} points, worst difference {off:.1e}", s.mesh.nodes.len());
    assert!(off < 0.02, "{off}");
}

/// Refined until the far field settles: then it is right, and it says why it ended.
#[test]
fn refining_until_the_far_field_settles() {
    use sound_solver::{adapt_scene, Adapted, Ended, Goal};
    let scene = plate(10.0 * MM, 8.0 * MM);
    let source = piston(&scene, 0);
    let to = directions(400);
    let run = |goal: Goal, stop: &Stop, each: &mut dyn FnMut(usize)| -> Result<Adapted, String> {
        adapt_scene(
            &scene,
            &Detail::even(2.8 * MM),
            Air::default(),
            40e3,
            &[source],
            &goal,
            &Options::default(),
            &|_| {},
            &mut |r| each(r.points),
            stop,
        )
    };
    let fine = Detail {
        edges: Some(0.35 * MM),
        ..Detail::even(0.9 * MM)
    };
    let s = build(&scene, &fine);
    let want = s.far(&one(&s, source), &to);
    let goal = Goal {
        db: 0.15,
        ..Goal::default()
    };
    let a = run(goal, &Stop::default(), &mut |_| {}).unwrap();
    for r in &a.rounds {
        println!("{} points, change {:?} dB", r.points, r.change);
    }
    let off = rms(&a.system.far(&a.on[0], &to), &want);
    println!(
        "{:?}: {off:.1e} from a mesh of {} points",
        a.ended,
        s.mesh.nodes.len()
    );
    assert_eq!(a.ended, Ended::Reached);
    assert!(a.rounds.len() > 1 && off < 0.005, "{off}");
    assert_eq!(a.on.len(), 1);

    let few = Goal {
        db: 0.0,
        points: Some(500),
        ..Goal::default()
    };
    let a = run(few, &Stop::default(), &mut |n| assert!(n <= 500)).unwrap();
    assert_eq!(a.ended, Ended::Points);

    let stop = Stop::default();
    let halt = run(Goal::default(), &stop, &mut |_| stop.stop());
    assert_eq!(halt.err().as_deref(), Some(Stop::WORDS));
}

/// Bodies from files keep 0.1 mm of air under them, with triangles much longer than the gap. The mesh
/// copes with that. The sound does change: under a block of about 5 mm and more the gap resonates.
#[test]
#[ignore = "25 s; prints how much a gap changes the sound"]
fn a_block_on_a_hair_of_air() {
    let scene = |lift: f64, side: f64| {
        let mut s = plate(13.0 * MM, 13.0 * MM);
        let block = Shape::Block {
            width: side * 5.0 * MM,
            depth: side * 4.0 * MM,
            height: 3.0 * MM,
        };
        let mut part = Part::new("u1", block, 0.0, -2.0 * MM);
        part.lift = lift;
        s.parts.push(part);
        s
    };
    let to = directions(300);
    let solve = |lift: f64, size: f64, side: f64| {
        let scene = scene(lift, side);
        let s = build(&scene, &Detail::even(size * MM));
        let on = one(&s, piston(&scene, 0));
        let far = s.far(&on, &to);
        let balance = s.power(&on) / power_far(&s, &on) - 1.0;
        // in the middle of the gap, or of the block's foot
        let under = s.field(&on, &[[0.0, -2.0 * MM, 0.5 * lift]])[0].norm();
        println!(
            "lift {:.2} mm, size {size} mm: {} points, power {balance:.1e} off, under the block {under:.3} Pa",
            lift / MM,
            s.mesh.nodes.len()
        );
        far
    };
    let standing = solve(0.0, 1.4, 1.0);
    let lifted = solve(0.1 * MM, 1.4, 1.0);
    let best = solve(0.1 * MM, 0.9, 1.0);
    let stands = solve(0.0, 0.9, 1.0);
    let line = |name: &str, a: &[C64], b: &[C64]| {
        let loud = b.iter().map(|v| v.norm()).fold(0.0, f64::max);
        let worst = (0..to.len())
            .filter(|&i| b[i].norm() > 0.1 * loud)
            .map(|i| (20.0 * (a[i].norm() / b[i].norm()).log10()).abs())
            .fold(0.0, f64::max);
        println!("{name}: {:.2e}, worst direction {worst:.2} dB", rms(a, b));
        rms(a, b)
    };
    line("lifted against standing, coarse", &lifted, &standing);
    line("lifted against standing, fine", &best, &stands);
    let mesh = line("lifted, coarse against fine", &lifted, &best);
    line("standing, coarse against fine", &standing, &stands);
    for side in [0.4, 0.7, 1.4] {
        let (low, high) = (solve(0.0, 1.4, side), solve(0.1 * MM, 1.4, side));
        line(
            &format!("block {:.1} mm wide, lifted against standing", 5.0 * side),
            &high,
            &low,
        );
    }
    assert!(mesh < 0.03);
}

/// A piston wider than the board is thick, 8 and 16 mm across: solved quickly, and with the power that a
/// finer mesh gives.
#[test]
fn a_wide_piston_on_a_thin_board() {
    let mut scene = plate(24.0 * MM, 20.0 * MM);
    scene.ports[0].y = 0.0;
    for (radius, sizes) in [(4.0 * MM, &[2.2][..]), (8.0 * MM, &[1.4, 2.2])] {
        scene.ports[0].radius = radius;
        let source = piston(&scene, 0);
        let to = directions(200);
        let mut last: Option<Vec<C64>> = None;
        for &size in sizes {
            let s = build(&scene, &Detail::even(size * MM));
            let clock = std::time::Instant::now();
            let on = one(&s, source);
            let took = clock.elapsed().as_secs_f64();
            let far = s.far(&on, &to);
            let balance = s.power(&on) / power_far(&s, &on) - 1.0;
            println!(
                "radius {:.0} mm, {} points: {took:.1} s, power {balance:.1e} off",
                radius / MM,
                s.mesh.nodes.len()
            );
            assert!(balance.abs() < 0.02, "{balance}");
            if let Some(fine) = &last {
                let off = rms(&far, fine);
                println!("  against the finer mesh {off:.1e}");
                assert!(off < 0.03, "{off}");
            }
            last = Some(far);
        }
    }
}
