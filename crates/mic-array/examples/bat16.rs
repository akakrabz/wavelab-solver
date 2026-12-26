//! False copies of the bat16 receiver, with every way of steering.
//!
//! `cargo run -p mic-array --example bat16 -- [edge in mm] [frequency in kHz] [mm the cans stand nearer]`
//!
//! The places and heights of the cans are guesses (see `Scene::bat16`).

use mic_array::{
    air, bearings, fine, Ask, Beam, Echoes, Free, Hears, Listed, Mode, Solver, Survey, Taper,
};
use parts::{Detail, Scene};
use sound_solver::Stop;
use std::sync::Arc;
use std::time::Instant;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<f64>());
    let mut next = |or: f64| args.next().and_then(Result::ok).unwrap_or(or);
    let (edge, f) = (1e-3 * next(2.2), 1e3 * next(40.0));
    let nearer = 1e-3 * next(0.0);
    let (mut scene, echoes, stop) = (Scene::bat16(), Echoes::default(), Stop::default());
    for can in ["c1.y", "c2.y", "c3.y"] {
        let was = scene.get(can).unwrap_or(0.0);
        scene.set(can, was + nearer);
    }
    let detail = Detail {
        size: edge,
        ..fine(&scene, air(20.0).c, f, 6.0)
    };
    let places: Vec<_> = scene.ports.iter().map(|p| scene.place(p).0).collect();
    let (mut to, looks) = Beam::asks(&places, &echoes, None);
    to.extend(looks);

    let heard = |scene: &Scene, celsius: f64| -> Result<Arc<Listed>, String> {
        let start = Instant::now();
        let ask = Ask {
            scene,
            detail: &detail,
            air: air(celsius),
            frequencies: &[f],
            to: &to,
            stop: &stop,
        };
        let l = Solver::default().listen(&ask, &|_| {})?;
        eprintln!("solved in {:.0} s", start.elapsed().as_secs_f64());
        Ok(Arc::new(l))
    };
    let nodes = parts::mesh(&scene, &detail)?.nodes.len();
    println!(
        "edges up to {:.1} mm: {nodes} unknowns, {} kHz, cans {:.0} mm nearer than guessed",
        1e3 * edge,
        f / 1e3,
        1e3 * nearer
    );
    let drawn = heard(&scene, 20.0)?;
    let free = |h: &Listed| -> Arc<dyn Hears> { Arc::new(Free::of(h)) };

    let modes = [
        ("sum, even weights", Mode::Sum(Taper::Even)),
        ("sum, Chebyshev 30 dB", Mode::Sum(Taper::Chebyshev(30.0))),
        (
            "corrected, Chebyshev 30 dB",
            Mode::Corrected(Taper::Chebyshev(30.0)),
        ),
        (
            "sharp, loading 20 dB",
            Mode::Sharp {
                loading: 20.0,
                smooth: 0,
            },
        ),
        ("sparse, 4 directions", Mode::Sparse { most: 4 }),
    ];
    let line = |name: &str, s: &Survey| {
        println!(
            "{name:<46} {:6.1} {:6.1}   {:6.1} {:6.1}   {:6.1} {:6.1}   {:5.2}",
            s.heard.typical,
            s.heard.worst,
            s.own.typical,
            s.own.worst,
            s.added.typical,
            s.added.worst,
            s.worst_off().to_degrees()
        );
    };
    let title = |t: &str| {
        println!("\n{t:<46} as shown (typical, worst)  array alone  bodies only  off by °")
    };
    title("the board as drawn");
    for (name, mode) in modes {
        for (how, known) in [("ideal", free(&drawn)), ("calibrated", drawn.clone() as _)] {
            let s = Beam::new(drawn.clone(), known, mode)?.survey(&echoes, &stop)?;
            line(&format!("{name}, {how}"), &s);
        }
    }

    println!("\nstrongest copy that the bodies add, sum with Chebyshev 30 dB, ideal steering");
    for (name, angle) in bearings(&scene) {
        println!("  {name} stands at {:.0}°", angle.to_degrees());
    }
    let beam = Beam::new(drawn.clone(), free(&drawn), modes[1].1)?;
    for echo in [-40.0f64, -20.0, 0.0, 20.0, 40.0] {
        let o = beam.echo(echo.to_radians(), 0.0)?;
        let some = o.added_copies.iter().take(3);
        let words = some.map(|c| format!("{:.1} dB at {:.0}°", c.level, c.angle.to_degrees()));
        println!(
            "  echo from {echo:.0}°: {}",
            words.collect::<Vec<_>>().join(", ")
        );
    }

    let mut moved = scene.clone();
    for (name, by) in [("c1.x", 0.3e-3), ("c2.x", -0.3e-3), ("c3.y", 0.3e-3)] {
        let was = moved.get(name).unwrap_or(0.0);
        moved.set(name, was + by);
    }
    for (what, scene, celsius) in [
        ("calibrated at 20 °C, used at 30 °C", &scene, 30.0),
        ("each can 0.3 mm from where it was drawn", &moved, 20.0),
    ] {
        let real = heard(scene, celsius)?;
        title(what);
        for (name, mode) in modes {
            for (how, known) in [("ideal", free(&drawn)), ("calibrated", drawn.clone() as _)] {
                let s = Beam::new(real.clone(), known, mode)?.survey(&echoes, &stop)?;
                line(&format!("{name}, {how}"), &s);
            }
        }
    }
    Ok(())
}
