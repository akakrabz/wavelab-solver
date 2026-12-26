//! Times and results for the bat16 board (places of the cans are guesses):
//! `board [size in mm] [size at sharp edges in mm] [kHz] [parts] [rounds of refining] [most points]`.

use parts::{Detail, Scene};
use sound_solver::{adapt_scene, Air, Goal, Options, Round, Source, Step, Stop, System, C64};
use std::sync::{Arc, Mutex};

/// Processor time of all threads so far, seconds: the machine may be busy with other things.
fn spent() -> f64 {
    // WALL=1: by the clock on the wall instead
    if std::env::var_os("WALL").is_some() {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        return START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64();
    }
    let text = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after: Vec<&str> = text
        .rsplit(')')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect();
    let ticks = |i: usize| {
        after
            .get(i)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    (ticks(11) + ticks(12)) / 100.0
}

fn main() -> Result<(), String> {
    println!("times are processor seconds, all threads together");
    let arg = |i: usize, or: f64| {
        std::env::args()
            .nth(i)
            .and_then(|a| a.parse().ok())
            .unwrap_or(or)
    };
    let (size, edges, f) = (arg(1, 6.0) * 1e-3, arg(2, 6.0) * 1e-3, arg(3, 40.0) * 1e3);
    let rounds = arg(5, 0.0) as usize;
    let mut scene = Scene::bat16();
    scene.parts.truncate(arg(4, 4.0) as usize);
    let clock = spent();
    let detail = Detail {
        edges: Some(edges),
        ..Detail::even(size)
    };
    let mesh = Arc::new(parts::mesh(&scene, &detail)?);
    println!(
        "mesh: {} points, {} triangles, {:.2} s",
        mesh.nodes.len(),
        mesh.triangles.len(),
        (spent() - clock)
    );
    let sources: Vec<Source> = scene
        .ports
        .iter()
        .map(|p| {
            let (at, facing) = scene.place(p);
            Source::Piston {
                at,
                facing,
                radius: p.radius,
                velocity: C64::new(1.0, 0.0),
            }
        })
        .collect();
    if rounds > 0 {
        let goal = Goal {
            rounds,
            points: Some(arg(6, 1e6) as usize),
            ..Goal::default()
        };
        let mut before = spent();
        let mut each = |r: &Round| {
            let now = spent();
            println!(
                "{} points: change {:?} dB (source {}), {:.1} s",
                r.points,
                r.change,
                r.source + 1,
                now - before
            );
            before = now;
        };
        let (options, stop) = (Options::default(), Stop::default());
        let a = adapt_scene(
            &scene,
            &detail,
            Air::default(),
            f,
            &sources,
            &goal,
            &options,
            &|_| {},
            &mut each,
            &stop,
        )?;
        println!("ended: {:?}", a.ended);
        return Ok(());
    }
    let clock = spent();
    let filled = Mutex::new(0.0);
    let watch = |p: sound_solver::Progress| {
        if p.step == Step::Matrix && p.done >= 1.0 {
            *filled.lock().unwrap() = spent() - clock;
        }
    };
    let s = System::build(
        mesh,
        Air::default(),
        f,
        &Options::default(),
        &watch,
        &Stop::default(),
    )?;
    let all = spent() - clock;
    let filled = *filled.lock().unwrap();
    println!("matrix {filled:.2} s, factor {:.2} s", all - filled);
    println!("{:.2?}", s.times());
    if let Some(note) = s.note() {
        println!("{note}");
    }
    let clock = spent();
    let on = s.solve(&sources, &Stop::default())?;
    println!("solve {} sources {:.2} s", on.len(), (spent() - clock));
    let clock = spent();
    let to: Vec<[f64; 3]> = (0..400)
        .map(|i| {
            // evenly over the sphere (Fibonacci)
            let z: f64 = 1.0 - (2.0 * f64::from(i) + 1.0) / 400.0;
            let a = f64::from(i) * 2.399963229728653;
            let r = (1.0 - z * z).sqrt();
            [r * a.cos(), r * a.sin(), z]
        })
        .collect();
    let far = s.far(&on[0], &to);
    println!("far, 400 directions {:.2} s", (spent() - clock));
    let zc = s.air.rho * s.air.c;
    let sum: f64 = far.iter().map(|v| v.norm_sqr()).sum();
    let out = sum / 400.0 * 4.0 * std::f64::consts::PI / (2.0 * zc);
    let clock = spent();
    println!(
        "power far away {out:.4e} W, at the source {:.4e} W, {:.2} s",
        s.power(&on[0]),
        (spent() - clock)
    );
    let clock = spent();
    let points: Vec<[f64; 3]> = (0..2000)
        .map(|i| {
            [
                -0.05 + 0.002 * f64::from(i % 50),
                0.0,
                0.001 + 0.001 * f64::from(i / 50),
            ]
        })
        .collect();
    s.field(&on[0], &points);
    println!("field, {} points {:.2} s", points.len(), spent() - clock);
    let clock = spent();
    let all: Vec<_> = on.iter().collect();
    s.far_many(&all, &to);
    println!("far, 400 directions, all sources {:.2} s", spent() - clock);
    let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = text.lines().find(|l| l.starts_with("VmHWM")).unwrap_or("");
    println!(
        "most memory {}, matrix {:.2} GB",
        peak.trim_start_matches("VmHWM:").trim(),
        8e-9 * (s.mesh.nodes.len() as f64).powi(2)
    );
    Ok(())
}
