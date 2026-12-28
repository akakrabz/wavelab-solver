//! Runs the boundary-element solver on a job written by the referee and prints what it finds as JSON.
//!
//!     cargo run -p mic-array --example acoustic-cases -- JOB.json > RESULT.json
//!
//! The job:
//! - `scene` (as `parts::Scene`) with `size`, optional `edges` and `ports` (longest edge in general, at sharp edges, at
//!   the ports) and `spots` (x, y, z, radius, longest edge); or `mesh` with `nodes` and `triangles`
//! - `frequency`; `sources`, each with `plane`, `point` or `piston` and its numbers
//! - `far` directions; `field` points; `surface` true for the pressure at the nodes
//! - `first` N: field, power and surface for the first N sources only
//! - `echoes` true if the sources are the scene's ports, each with 1e-6 m³/s: also what they hear from the echo
//!   directions of `mic-array`, and the false copies it finds in a plain sum with ideal steering

use mic_array::{Beam, Echoes, Free, Listed, Mode};
use parts::{norm, sub, Detail, Mesh, Scene, Spot, V3};
use serde_json::{json, Value};
use sound_solver::{Air, Options, Source, Stop, Surface, System, C64};
use std::f64::consts::PI;
use std::sync::Arc;
use std::time::Instant;

type Bad = Box<dyn std::error::Error>;

fn three(v: &Value) -> Result<V3, Bad> {
    Ok(serde_json::from_value(v.clone())?)
}

fn list(v: &Value) -> Result<Vec<V3>, Bad> {
    if v.is_null() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_value(v.clone())?)
}

fn source(v: &Value) -> Result<Source, Bad> {
    let number = |name: &str| v[name].as_f64().ok_or(format!("a source needs {name}"));
    Ok(if v["plane"].is_array() {
        Source::Plane {
            from: three(&v["plane"])?,
            pressure: C64::new(1.0, 0.0),
        }
    } else if v["point"].is_array() {
        Source::Point {
            at: three(&v["point"])?,
            flow: C64::new(number("flow")?, 0.0),
        }
    } else {
        Source::Piston {
            at: three(&v["piston"])?,
            facing: three(&v["facing"])?,
            radius: number("radius")?,
            velocity: C64::new(number("velocity")?, 0.0),
        }
    })
}

fn longest_edge(mesh: &Mesh) -> f64 {
    let edges = |t: usize| {
        let [a, b, c] = mesh.corners(t);
        [sub(b, a), sub(c, b), sub(a, c)]
    };
    let all = (0..mesh.triangles.len()).flat_map(edges);
    all.map(norm).fold(0.0, f64::max)
}

fn flat(v: &[C64]) -> Vec<[f64; 2]> {
    v.iter().map(|c| [c.re, c.im]).collect()
}

/// Responses `[direction][microphone]` and the levels of the strongest copies, as shown, of the array alone, and added.
fn copies(system: &System, scene: &Scene, all: &[Surface], stop: &Stop) -> Result<Value, Bad> {
    let places: Vec<V3> = scene.ports.iter().map(|p| scene.place(p).0).collect();
    let echoes = Echoes::default();
    let (to, _) = Beam::asks(&places, &echoes);
    let unit = 4.0 * PI / (C64::new(0.0, 2.0 * PI * system.frequency * system.air.rho) * 1e-6);
    let far = system.far_many(&all.iter().collect::<Vec<_>>(), &to);
    let response: Vec<C64> = (0..to.len())
        .flat_map(|d| far.iter().map(move |m| m[d] * unit))
        .collect();
    let shown = flat(&response);
    let heard = Listed::new(places, system.air.c, vec![system.frequency], &to, response)?;
    let ideal = Free::of(&heard);
    let beam = Beam::new(Arc::new(heard), Arc::new(ideal), Mode::default())?;
    let s = beam.survey(&echoes, stop)?;
    Ok(json!({
        "to": to,
        "response": shown,
        "copies": [s.heard.strongest, s.own.strongest, s.added.strongest],
        "typical": [s.heard.typical, s.own.typical, s.added.typical],
        "worst": [s.heard.worst, s.own.worst, s.added.worst],
    }))
}

fn main() -> Result<(), Bad> {
    let path = std::env::args()
        .nth(1)
        .ok_or("use: acoustic-cases JOB.json")?;
    let job: Value = serde_json::from_reader(std::fs::File::open(path)?)?;
    let start = Instant::now();
    let mut scene = Scene::default();
    let mesh: Mesh = if job["mesh"].is_object() {
        let triangles: Vec<[u32; 3]> = serde_json::from_value(job["mesh"]["triangles"].clone())?;
        Mesh {
            nodes: list(&job["mesh"]["nodes"])?,
            part: vec![0; triangles.len()],
            triangles,
        }
    } else {
        scene = serde_json::from_value(job["scene"].clone())?;
        let mut detail = Detail::even(job["size"].as_f64().ok_or("the job needs size")?);
        detail.edges = job["edges"].as_f64();
        if let Some(size) = job["ports"].as_f64() {
            detail = detail.at_ports(&scene, size);
        }
        let spots: Vec<[f64; 5]> = serde_json::from_value(job["spots"].clone()).unwrap_or_default();
        detail.spots.extend(spots.iter().map(|s| Spot {
            at: [s[0], s[1], s[2]],
            radius: s[3],
            size: s[4],
        }));
        parts::mesh(&scene, &detail)?
    };
    let mesh = Arc::new(mesh);
    let meshed = start.elapsed().as_secs_f64();
    let sources = job["sources"].as_array().ok_or("the job needs sources")?;
    let sources: Vec<Source> = sources.iter().map(source).collect::<Result<_, _>>()?;
    let (far, field) = (list(&job["far"])?, list(&job["field"])?);
    let frequency = job["frequency"].as_f64().unwrap_or(40e3);
    let (options, stop) = (Options::default(), Stop::default());
    let system = System::build(
        mesh.clone(),
        Air::default(),
        frequency,
        &options,
        &|_| {},
        &stop,
    )?;
    let built = start.elapsed().as_secs_f64();
    let all = system.solve(&sources, &stop)?;
    let solved = start.elapsed().as_secs_f64();
    let every: Vec<&Surface> = all.iter().collect();
    let first = &all[..job["first"]
        .as_u64()
        .unwrap_or(u64::MAX)
        .min(all.len() as u64) as usize];
    let mut out = json!({
        "triangles": mesh.triangles.len(),
        "nodes": mesh.nodes.len(),
        "longest": longest_edge(&mesh),
        "seconds": [meshed, built - meshed, solved - built],
        "far": system.far_many(&every, &far).iter().map(|f| flat(f)).collect::<Vec<_>>(),
        "field": first.iter().map(|s| flat(&system.field(s, &field))).collect::<Vec<_>>(),
        "power": first.iter().map(|s| system.power(s)).collect::<Vec<_>>(),
    });
    if job["surface"].as_bool() == Some(true) {
        out["at"] = json!(mesh.nodes);
        out["surface"] = json!(first.iter().map(|s| flat(&s.p)).collect::<Vec<_>>());
    }
    if job["echoes"].as_bool() == Some(true) {
        out["beam"] = copies(&system, &scene, &all, &stop)?;
    }
    println!("{out}");
    Ok(())
}
