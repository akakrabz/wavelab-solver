//! What is there: a board, parts on it, and the small ports that hear or send.

use crate::Mesh;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Everything rigid in the scene, and its ports.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub parts: Vec<Part>,
    /// Microphones, or sources: by reciprocity they are the same problem.
    pub ports: Vec<Port>,
}

/// One solid. Its sizes have names, `c1.x` or `board.width`, for `set`, sweeps and files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// One word, unique in the scene.
    pub name: String,
    pub shape: Shape,
    /// Centre on the board.
    pub x: f64,
    pub y: f64,
    /// Turned about z, radians.
    #[serde(default)]
    pub turn: f64,
    /// Gap between the board's face and the part.
    #[serde(default)]
    pub lift: f64,
    /// On the lower face, upside down.
    #[serde(default)]
    pub bottom: bool,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    /// The plate, top face at z = 0. `outline` is in units of width and depth, from −0.5 to 0.5,
    /// counter-clockwise; empty for a rectangle with rounded corners of radius `corner`.
    Board {
        width: f64,
        depth: f64,
        thickness: f64,
        #[serde(default)]
        corner: f64,
        #[serde(default)]
        outline: Vec<[f64; 2]>,
    },
    /// Along x, y and z.
    Block { width: f64, depth: f64, height: f64 },
    /// An upright cylinder, such as an electrolytic capacitor.
    Can { diameter: f64, height: f64 },
    /// A closed surface from a file, relative to the part's centre, scaled by `scale`.
    Body {
        #[serde(skip)]
        surface: Arc<Mesh>,
        file: String,
        scale: f64,
    },
}

/// A round opening on a face of the board: a microphone port, or a small piston.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Port {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    /// Opens on the lower face.
    #[serde(default)]
    pub bottom: bool,
}

impl Part {
    pub fn new(name: &str, shape: Shape, x: f64, y: f64) -> Self {
        Self {
            name: name.into(),
            shape,
            x,
            y,
            turn: 0.0,
            lift: 0.0,
            bottom: false,
            on: true,
        }
    }

    /// The lengths and angles of this part by name.
    pub fn sizes(&mut self) -> Vec<(&'static str, &mut f64)> {
        let mut out = vec![("x", &mut self.x), ("y", &mut self.y)];
        match &mut self.shape {
            Shape::Board {
                width,
                depth,
                thickness,
                corner,
                ..
            } => out.extend([
                ("width", width),
                ("depth", depth),
                ("thickness", thickness),
                ("corner", corner),
            ]),
            Shape::Block {
                width,
                depth,
                height,
            } => out.extend([("width", width), ("depth", depth), ("height", height)]),
            Shape::Can { diameter, height } => {
                out.extend([("diameter", diameter), ("height", height)]);
            }
            Shape::Body { scale, .. } => out.push(("scale", scale)),
        }
        out.push(("turn", &mut self.turn));
        out.push(("lift", &mut self.lift));
        out
    }
}

impl Scene {
    /// Every name `get` and `set` know, in order.
    pub fn names(&self) -> Vec<String> {
        let mut copy = self.clone();
        copy.lengths().into_iter().map(|(name, _)| name).collect()
    }

    pub fn get(&self, name: &str) -> Option<f64> {
        let mut copy = self.clone();
        let found = copy.lengths().into_iter().find(|(n, _)| n == name);
        found.map(|(_, v)| *v)
    }

    /// Metres, or radians for `turn`. False if there is no such name.
    pub fn set(&mut self, name: &str, value: f64) -> bool {
        match self.lengths().into_iter().find(|(n, _)| n == name) {
            Some((_, v)) => {
                *v = value;
                true
            }
            None => false,
        }
    }

    fn lengths(&mut self) -> Vec<(String, &mut f64)> {
        let mut out = Vec::new();
        for part in &mut self.parts {
            let name = part.name.clone();
            out.extend(
                part.sizes()
                    .into_iter()
                    .map(|(n, v)| (format!("{name}.{n}"), v)),
            );
        }
        for port in &mut self.ports {
            let name = port.name.clone();
            for (n, v) in [
                ("x", &mut port.x),
                ("y", &mut port.y),
                ("radius", &mut port.radius),
            ] {
                out.push((format!("{name}.{n}"), v));
            }
        }
        out
    }

    /// The board's thickness, 0 without a board.
    pub fn thickness(&self) -> f64 {
        let board = self
            .parts
            .iter()
            .filter(|p| p.on)
            .find_map(|p| match p.shape {
                Shape::Board { thickness, .. } => Some(thickness),
                _ => None,
            });
        board.unwrap_or(0.0)
    }

    /// Where a port opens, and the direction it faces.
    pub fn place(&self, port: &Port) -> ([f64; 3], [f64; 3]) {
        if port.bottom {
            ([port.x, port.y, -self.thickness()], [0.0, 0.0, -1.0])
        } else {
            ([port.x, port.y, 0.0], [0.0, 0.0, 1.0])
        }
    }

    /// The bat16 receiver as far as it is known: 16 ports in a line, 4.29 mm apart, near one long
    /// edge of a 130 × 85 mm board, and three 12.5 mm cans.
    ///
    /// The places and heights of the cans are GUESSES until the board file is here.
    pub fn bat16() -> Self {
        let mm = 1e-3;
        let board = Shape::Board {
            width: 130.0 * mm,
            depth: 85.0 * mm,
            thickness: 1.6 * mm,
            corner: 2.0 * mm,
            outline: Vec::new(),
        };
        let can = || Shape::Can {
            diameter: 12.5 * mm,
            height: 20.0 * mm,
        };
        let mut parts = vec![Part::new("board", board, 0.0, 0.0)];
        for (i, (x, y)) in [(-30.0, -12.0), (-12.0, -12.0), (32.0, -20.0)]
            .into_iter()
            .enumerate()
        {
            parts.push(Part::new(&format!("c{}", i + 1), can(), x * mm, y * mm));
        }
        let ports = (0..16)
            .map(|i| Port {
                name: format!("m{}", i + 1),
                x: (f64::from(i) - 7.5) * 4.29 * mm,
                y: 30.0 * mm,
                radius: 0.5 * mm,
                bottom: false,
            })
            .collect();
        Self { parts, ports }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_go_by_name() {
        let mut s = Scene::bat16();
        assert!(s.names().iter().any(|n| n == "c2.height"));
        assert!(s.set("c2.x", 0.01));
        assert_eq!(s.get("c2.x"), Some(0.01));
        assert_eq!(s.get("board.width"), Some(0.13));
        assert!(!s.set("c9.x", 0.0));
    }
}
