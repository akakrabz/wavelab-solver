//! Meshes bat16 and saves it as an STL file and as a picture (PPM).
//!
//! `cargo run -p parts --example look -- FOLDER [edge mm] [edge at ports mm] [x y width mm] [below]`

use parts::{dot, mesh, Detail, Mesh, Scene, V3};
use std::io::Write;

const WIDE: usize = 1400;
const HIGH: usize = 1000;

/// Seen from the front and above, `width` metres wide round x, y. `below`: from underneath.
fn picture(m: &Mesh, x: f64, y: f64, width: f64, below: bool) -> Vec<u8> {
    let tilt: f64 = if below { -0.9 } else { 0.9 };
    let right = [1.0, 0.0, 0.0];
    let up = [0.0, tilt.sin().abs(), tilt.cos() * tilt.signum()];
    let to = [0.0, -tilt.cos(), tilt.sin()];
    let step = width / WIDE as f64;
    let mut depth = vec![f64::NEG_INFINITY; WIDE * HIGH];
    let mut out = vec![255u8; 3 * WIDE * HIGH];
    let centre = [x, y, 0.0];
    let flat = |p: V3| {
        let p = parts::sub(p, centre);
        [
            dot(p, right) / step + WIDE as f64 / 2.0,
            HIGH as f64 / 2.0 - dot(p, up) / step,
            dot(p, to) / step,
        ]
    };
    let side =
        |a: V3, b: V3, x: f64, y: f64| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    for t in 0..m.triangles.len() {
        let light = dot(m.normal(t), to);
        if light <= 0.0 {
            continue;
        }
        let c = m.corners(t).map(flat);
        let whole = side(c[0], c[1], c[2][0], c[2][1]);
        let span = |k: usize, most: usize| {
            let low = c.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
            let high = c.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
            (low.max(0.0) as usize)..((high.max(0.0) as usize + 1).min(most))
        };
        let shade = [[90.0, 160.0, 110.0], [150.0, 165.0, 200.0]][usize::from(m.part[t] > 0)];
        for j in span(1, HIGH) {
            for i in span(0, WIDE) {
                let (px, py) = (i as f64 + 0.5, j as f64 + 0.5);
                let w = [1, 2, 0].map(|k| side(c[k], c[(k + 1) % 3], px, py) / whole);
                if w.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let z = w[0] * c[0][2] + w[1] * c[1][2] + w[2] * c[2][2];
                if z <= depth[j * WIDE + i] {
                    continue;
                }
                depth[j * WIDE + i] = z;
                let near = (0..3).any(|k| {
                    let (a, b) = (c[k], c[(k + 1) % 3]);
                    side(a, b, px, py).abs() / (b[0] - a[0]).hypot(b[1] - a[1]) < 0.6
                });
                for k in 0..3 {
                    let f = if near { 0.35 } else { 0.5 + 0.5 * light };
                    out[3 * (j * WIDE + i) + k] = (f * shade[k]) as u8;
                }
            }
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = args.first().ok_or("give a folder to save in")?;
    let number = |i: usize, or: f64| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let scene = Scene::bat16();
    let mut detail = Detail::even(number(1, 2.0) * 1e-3).at_ports(&scene, number(2, 0.25) * 1e-3);
    detail.edges = Some(0.6 * detail.size);
    let start = std::time::Instant::now();
    let m = mesh(&scene, &detail)?;
    println!(
        "{} triangles, {} nodes, {:?}",
        m.triangles.len(),
        m.nodes.len(),
        start.elapsed()
    );
    std::fs::write(format!("{folder}/bat16.stl"), m.stl())?;
    let below = args.last().is_some_and(|a| a == "below");
    let (x, y, width) = (number(3, 0.0), number(4, 0.0), number(5, 145.0));
    let mut file = std::fs::File::create(format!("{folder}/bat16.ppm"))?;
    writeln!(file, "P6 {WIDE} {HIGH} 255")?;
    file.write_all(&picture(&m, x * 1e-3, y * 1e-3, width * 1e-3, below))?;
    Ok(())
}
