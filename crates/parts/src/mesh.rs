//! A closed surface of flat triangles.

use crate::{cross, dot, norm, scale, sub, V3};
use std::collections::HashMap;

/// Triangles run counter-clockwise seen from outside, so their normals point into the air.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub nodes: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    /// Index into `Scene::parts` for each triangle.
    pub part: Vec<u16>,
}

impl Mesh {
    pub fn corners(&self, t: usize) -> [V3; 3] {
        self.triangles[t].map(|i| self.nodes[i as usize])
    }

    /// Outward normal times twice the area.
    fn spin(&self, t: usize) -> V3 {
        let [a, b, c] = self.corners(t);
        cross(sub(b, a), sub(c, a))
    }

    pub fn normal(&self, t: usize) -> V3 {
        let n = self.spin(t);
        scale(n, 1.0 / norm(n))
    }

    pub fn area(&self, t: usize) -> f64 {
        0.5 * norm(self.spin(t))
    }

    pub fn whole_area(&self) -> f64 {
        (0..self.triangles.len()).map(|t| self.area(t)).sum()
    }

    /// Positive if the normals point outwards.
    pub fn volume(&self) -> f64 {
        let slice = |t| {
            let [a, b, c] = self.corners(t);
            dot(a, cross(b, c)) / 6.0
        };
        (0..self.triangles.len()).map(slice).sum()
    }

    /// Every edge must belong to exactly two triangles that run along it in opposite directions.
    pub fn check(&self) -> Result<(), String> {
        let mut seen: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                *seen.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        let open = seen
            .iter()
            .filter(|(&(a, b), &n)| n != 1 || seen.get(&(b, a)) != Some(&1))
            .count();
        if open > 0 {
            return Err(format!("the surface is not closed: {open} loose edges"));
        }
        if self.volume() <= 0.0 {
            return Err("the surface is inside out".into());
        }
        Ok(())
    }
}
