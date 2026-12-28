//! Real boards and models from files.

mod apart;
mod heights;
mod kicad;
mod model;
mod outline;
mod remesh;
mod sexpr;
mod stl;
mod tools;
mod wrap;

use crate::{Mesh, Part, Scene, Shape, V3};
use std::path::Path;
use std::sync::Arc;
use stl::{triangles, Triangle};
use wrap::wrap;

/// Edges of a wrapped surface, metres: a sixth of the wavelength at 40 kHz.
const SIZE: f64 = 1.5e-3;

/// Opens a model or a board by the file's ending. What was found, left out and guessed comes as a
/// sentence each.
///
/// A `.kicad_pcb` of KiCad 5 to 11 gives the board, a body for every part and a port for every
/// microphone: the board's centre is (0, 0), y points up on the screen, F.Cu is the upper face.
/// Everything else is as [`body`] reads it.
pub fn load(path: &Path) -> Result<(Scene, Vec<String>), String> {
    if ending(path) == "kicad_pcb" {
        kicad::read_board(path).map(|f| (f.scene, f.notes))
    } else {
        body(path)
    }
}

fn ending(path: &Path) -> String {
    let end = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    end.unwrap_or_default()
}

/// A model file as one solid part, wrapped: centred in x and y, its lowest point at z = 0. A
/// `.kicad_pcb` as KiCad itself draws it.
pub fn body(path: &Path) -> Result<(Scene, Vec<String>), String> {
    let found = match ending(path).as_str() {
        "stl" | "obj" | "ply" => triangles(path)?,
        "step" | "stp" => tools::step(path)?,
        "kicad_pcb" => return whole_board(path),
        "kicad_pro" | "kicad_sch" => {
            return Err(format!("{}: open the .kicad_pcb file", path.display()))
        }
        _ => {
            return Err(format!(
                "{}: not a file this can read. Boards: .kicad_pcb. Models: .stl, .obj, .ply, .step",
                path.display()
            ))
        }
    };
    let mut mesh = wrap(&found, SIZE).map_err(|e| format!("{}: {e}", path.display()))?;
    let (lo, hi) = span(mesh.nodes.iter());
    let shift = [-0.5 * (lo[0] + hi[0]), -0.5 * (lo[1] + hi[1]), -lo[2]];
    for p in &mut mesh.nodes {
        *p = crate::add(*p, shift);
    }
    let mut notes = vec![seen(&mesh, found.len())];
    notes.push("The file is taken to be in millimetres. No microphones in it: add ports.".into());
    let name = path.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    let mut name: String = name.unwrap_or_default();
    name.retain(|c| c.is_ascii_alphanumeric());
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name.insert_str(0, "body");
    }
    let scene = Scene {
        parts: vec![solid(&name, mesh, path)],
        ports: Vec::new(),
    };
    Ok((scene, notes))
}

fn solid(name: &str, mesh: Mesh, path: &Path) -> Part {
    let shape = Shape::Body {
        surface: Arc::new(mesh),
        file: path.to_string_lossy().into_owned(),
        scale: 1.0,
    };
    Part::new(name, shape, 0.0, 0.0)
}

/// Smallest and largest x, y and z.
fn span<'a>(points: impl Iterator<Item = &'a V3>) -> (V3, V3) {
    points.fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), p| {
        let k = [0, 1, 2];
        (k.map(|k| lo[k].min(p[k])), k.map(|k| hi[k].max(p[k])))
    })
}

fn seen(mesh: &Mesh, from: usize) -> String {
    let (lo, hi) = span(mesh.nodes.iter());
    let s = [0, 1, 2].map(|k| format!("{:.1}", (hi[k] - lo[k]) * 1e3));
    format!(
        "{from} triangles wrapped into one closed surface, {} mm: {} triangles with edges of about \
         {:.1} mm. Gaps narrower than {:.1} mm are closed.",
        s.join(" x "),
        mesh.triangles.len(),
        SIZE * 1e3,
        wrap::GAP * SIZE * 1e3
    )
}

/// The board as KiCad itself draws it, with every 3-D model, wrapped into one body: calls
/// `kicad-cli`. The microphones are ports as in [`load`]; parts cannot be moved on their own.
///
/// If all ports open on the lower face, z = 0 is that face, otherwise it is the upper one.
fn whole_board(path: &Path) -> Result<(Scene, Vec<String>), String> {
    let board = kicad::read_board(path)?;
    let found = tools::kicad_stl(path, board.centre)?;
    let below = board.scene.ports.iter().filter(|p| p.bottom).count();
    let ports = board.scene.ports.len();
    let down = below > 0 && below == ports;
    let z = face(&found, down).ok_or("the STL file from kicad-cli holds no flat board")?;
    let shifted: Vec<Triangle> = found
        .iter()
        .map(|t| t.map(|p| [p[0], p[1], p[2] - z]))
        .collect();
    let mesh = wrap(&shifted, SIZE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut notes = vec![seen(&mesh, found.len())];
    if below > 0 && !down {
        notes.push(format!(
            "{below} ports open on the lower face. A body has no thickness to go by, so they lie on \
             the upper face here: use the board with parts instead."
        ));
    }
    let of_use = ["microphone", "stand-in", "No sound hole"];
    let more = board.notes.into_iter();
    notes.extend(more.filter(|n| of_use.iter().any(|w| n.contains(w))));
    let scene = Scene {
        parts: vec![solid("board", mesh, path)],
        ports: board.scene.ports,
    };
    Ok((scene, notes))
}

/// The height of the largest flat face that looks up (or down): the board's.
fn face(t: &[Triangle], down: bool) -> Option<f64> {
    let mut area: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
    for t in t {
        let n = crate::cross(crate::sub(t[1], t[0]), crate::sub(t[2], t[0]));
        let long = crate::norm(n);
        let up = if down { -n[2] } else { n[2] };
        if long > 0.0 && up > 0.999 * long {
            // to 2 µm
            *area.entry((t[0][2] * 5e5).round() as i64).or_default() += long;
        }
    }
    let most = area.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(most.0 as f64 / 5e5)
}
