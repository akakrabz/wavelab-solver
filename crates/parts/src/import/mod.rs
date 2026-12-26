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

pub use stl::{triangles, Triangle};
pub use wrap::Wrap;

use crate::{Mesh, Part, Scene, Shape, V3};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What to do with a board file.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Parts lower than this are in the scene but off, metres.
    pub low: f64,
    /// Folders with KiCad's 3-D models, tried before the usual ones.
    pub models: Vec<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            low: 1e-3,
            models: Vec::new(),
        }
    }
}

/// Reads a `.kicad_pcb` of KiCad 5 to 11: the board, a body for every part, a port for every
/// microphone. The board's centre is (0, 0), y points up on the screen, F.Cu is the upper face.
///
/// The second value tells the user what was found, left out and guessed, a sentence each.
pub fn kicad(path: &Path) -> Result<(Scene, Vec<String>), String> {
    kicad_with(path, &Options::default())
}

pub fn kicad_with(path: &Path, options: &Options) -> Result<(Scene, Vec<String>), String> {
    kicad::read_board(path, options).map(|f| (f.scene, f.notes))
}

/// Edges of a wrapped surface if nobody says so: a sixth of the wavelength at 40 kHz.
pub const SIZE: f64 = 1.5e-3;

/// Opens any file this module knows by its ending: a board as [`kicad`] does, everything else as
/// one body with edges of about [`SIZE`].
pub fn load(path: &Path) -> Result<(Scene, Vec<String>), String> {
    match ending(path).as_str() {
        "kicad_pcb" => kicad(path),
        _ => body(path, SIZE),
    }
}

fn ending(path: &Path) -> String {
    let end = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    end.unwrap_or_default()
}

/// A model file as one solid part, wrapped: centred in x and y, its lowest point at z = 0.
pub fn body(path: &Path, size: f64) -> Result<(Scene, Vec<String>), String> {
    let found = match ending(path).as_str() {
        "stl" | "obj" | "ply" => triangles(path)?,
        "step" | "stp" => step(path)?,
        "kicad_pcb" => return from_kicad_cli(path, size),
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
    let mut mesh = wrap(&found, size).map_err(|e| format!("{}: {e}", path.display()))?;
    let (lo, hi) = span(&mesh.nodes);
    let shift = [-0.5 * (lo[0] + hi[0]), -0.5 * (lo[1] + hi[1]), -lo[2]];
    for p in &mut mesh.nodes {
        *p = crate::add(*p, shift);
    }
    let mut notes = vec![seen(&mesh, found.len(), size)];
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

fn span(p: &[V3]) -> (V3, V3) {
    let low = |k: usize| p.iter().map(|q| q[k]).fold(f64::MAX, f64::min);
    let high = |k: usize| p.iter().map(|q| q[k]).fold(f64::MIN, f64::max);
    ([0, 1, 2].map(low), [0, 1, 2].map(high))
}

fn seen(mesh: &Mesh, from: usize, size: f64) -> String {
    let (lo, hi) = span(&mesh.nodes);
    let s = [0, 1, 2].map(|k| format!("{:.1}", (hi[k] - lo[k]) * 1e3));
    format!(
        "{from} triangles wrapped into one closed surface, {} mm: {} triangles with edges of about \
         {:.1} mm. Gaps narrower than {:.1} mm are closed.",
        s.join(" x "),
        mesh.triangles.len(),
        size * 1e3,
        Wrap::new(size).gap * 1e3
    )
}

/// The triangles of a STEP file, with the help of gmsh or FreeCAD.
pub fn step(path: &Path) -> Result<Vec<Triangle>, String> {
    tools::step(path)
}

/// The board as KiCad itself draws it, with every 3-D model, wrapped into one body: calls
/// `kicad-cli`. The microphones are ports as in [`kicad`]; parts cannot be moved on their own.
///
/// If all ports open on the lower face, z = 0 is that face, otherwise it is the upper one.
pub fn from_kicad_cli(path: &Path, size: f64) -> Result<(Scene, Vec<String>), String> {
    let board = kicad::read_board(path, &Options::default())?;
    let found = tools::kicad_stl(path, board.centre)?;
    let below = board.scene.ports.iter().filter(|p| p.bottom).count();
    let ports = board.scene.ports.len();
    let down = below > 0 && below == ports;
    let z = face(&found, down).ok_or("the STL file from kicad-cli holds no flat board")?;
    let shifted: Vec<Triangle> = found
        .iter()
        .map(|t| t.map(|p| [p[0], p[1], p[2] - z]))
        .collect();
    let mesh = wrap(&shifted, size).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut notes = vec![seen(&mesh, found.len(), size)];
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

/// Reads the triangles of a text or binary `.stl` in millimetres. [`triangles`] also takes `.obj`
/// and `.ply`.
pub fn stl(path: &Path) -> Result<Vec<Triangle>, String> {
    triangles(path)
}

/// A closed surface with even triangles, edges about `size` metres long, round any triangles: they
/// may be open, overlap or face any way. Gaps narrower than 0.75 `size` close.
pub fn wrap(triangles: &[Triangle], size: f64) -> Result<Mesh, String> {
    wrap::wrap(triangles, &Wrap::new(size))
}

pub fn wrap_with(triangles: &[Triangle], how: &Wrap) -> Result<Mesh, String> {
    wrap::wrap(triangles, how)
}
