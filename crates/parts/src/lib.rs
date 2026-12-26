//! Solid parts with named sizes, and the surface mesh of a board with parts on it. No GUI.
//!
//! Metres. The top face of the board is z = 0 and its body lies below; +z points up, away from it.

mod clash;
mod curve;
pub mod import;
mod mesh;
mod mesher;
mod plane;
mod refine;
mod scene;
mod size;

pub use mesh::Mesh;
pub use mesher::{mesh, Detail, Spot, LIMIT};
pub use refine::{refine, refine_from};
pub use scene::{Part, Port, Scene, Shape};

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
