//! Boards at 40 kHz: no exact answer, so energy, finer meshes and swapped ends.

mod common;

use common::{directions, far, one, power_far, rms};
use parts::{Detail, Part, Port, Scene, Shape, V3};
use sound_solver::{Air, Options, Source, Stop, System, C64};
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
    let want = far(&best, &on, &to);
    for (size, edges, goal) in [(2.1, 2.1, 0.05), (1.4, 1.4, 0.025), (1.4, 0.7, 0.015)] {
        let d = Detail {
            edges: Some(edges * MM),
            ..Detail::even(size * MM)
        };
        let s = build(&scene, &d);
        let on = one(&s, piston(&scene, 0));
        let off = rms(&far(&s, &on, &to), &want);
        let balance = s.power(&on) / power_far(&s, &on) - 1.0;
        println!("size {size} edges {edges} mm: far field {off:.2e}, power {balance:.2e} off");
        assert!(off < goal && balance.abs() < 2.0 * goal);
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
    let far = far(&s, &sent, &to);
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
        off = off.max((f * unit - p).norm());
    }
    assert!(off < 0.02, "{off}");
}

/// Bodies from files keep 0.1 mm of air under them, with triangles much longer than the gap. The mesh
/// copes with that.
#[test]
fn a_block_on_a_hair_of_air() {
    let mut scene = plate(13.0 * MM, 13.0 * MM);
    let block = Shape::Block {
        width: 5.0 * MM,
        depth: 4.0 * MM,
        height: 3.0 * MM,
    };
    let mut part = Part::new("u1", block, 0.0, -2.0 * MM);
    part.lift = 0.1 * MM;
    scene.parts.push(part);
    let to = directions(300);
    let solve = |size: f64| {
        let s = build(&scene, &Detail::even(size * MM));
        far(&s, &one(&s, piston(&scene, 0)), &to)
    };
    let off = rms(&solve(1.4), &solve(0.9));
    println!("coarse against fine: {off:.1e}");
    assert!(off < 0.03);
}

/// A piston wider than the board is thick, 8 and 16 mm across: its power leaves, and a finer mesh gives the
/// same.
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
            let on = one(&s, source);
            let far = far(&s, &on, &to);
            let balance = s.power(&on) / power_far(&s, &on) - 1.0;
            println!("radius {radius} m, size {size} mm: power {balance:.1e} off");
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
