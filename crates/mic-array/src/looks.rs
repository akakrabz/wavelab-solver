//! Directions as an array sees them, and the directions a beamformer looks in.

use parts::{add, cross, dot, norm, scale, sub, Scene, Shape, V3};
use std::f64::consts::{FRAC_PI_2, PI};

/// The array's own directions: `axis` along the line of microphones, `front` straight ahead.
///
/// A line hears only the angle to its axis, so directions are given as `angle` from straight ahead
/// along the line, −90° to 90°, and `tilt` about the line: d = axis·sin(angle) +
/// (front·cos(tilt) + side·sin(tilt))·cos(angle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub axis: V3,
    pub front: V3,
    pub side: V3,
    /// All microphones stand in one line.
    pub line: bool,
    pub centre: V3,
}

/// A microphone further off the line than this share of its length makes the array a plane.
const OFF_LINE: f64 = 0.05;

impl Frame {
    pub fn of(places: &[V3]) -> Self {
        let n = places.len().max(1) as f64;
        let centre = scale(places.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / n);
        let far = |from: V3| {
            let far = places
                .iter()
                .copied()
                .max_by(|a, b| norm(sub(*a, from)).total_cmp(&norm(sub(*b, from))));
            far.unwrap_or(from)
        };
        let one = far(centre);
        let along = sub(far(one), one);
        let length = norm(along);
        let mut axis = [1.0, 0.0, 0.0];
        let mut line = true;
        if length > 0.0 {
            let a = scale(along, 1.0 / length);
            let off = |p: &V3| norm(cross(sub(*p, one), a));
            line = places.iter().map(off).fold(0.0, f64::max) <= OFF_LINE * length;
            if line {
                let big = (0..3)
                    .max_by(|&i, &j| a[i].abs().total_cmp(&a[j].abs()))
                    .unwrap_or(0);
                axis = scale(a, a[big].signum());
            }
        }
        // ports on the lower face lie below z = 0 and look down
        let mut up = [0.0, 0.0, if centre[2] < -1e-6 { -1.0 } else { 1.0 }];
        if axis[2].abs() > 0.9 {
            up = [1.0, 0.0, 0.0];
        }
        let front = sub(up, scale(axis, dot(up, axis)));
        let front = scale(front, 1.0 / norm(front));
        Self {
            axis,
            front,
            side: cross(front, axis),
            line,
            centre,
        }
    }

    pub fn toward(&self, angle: f64, tilt: f64) -> V3 {
        let across = add(scale(self.front, tilt.cos()), scale(self.side, tilt.sin()));
        add(scale(self.axis, angle.sin()), scale(across, angle.cos()))
    }

    /// `(angle, tilt)` of a unit vector.
    pub(crate) fn angles(&self, d: V3) -> (f64, f64) {
        let angle = dot(d, self.axis).clamp(-1.0, 1.0).asin();
        (angle, dot(d, self.side).atan2(dot(d, self.front)))
    }
}

/// The angle at which each part stands as seen from the middle of the array, board left out. What a
/// small part scatters looks like a second echo from about there, wherever the true one is.
pub fn bearings(scene: &Scene) -> Vec<(String, f64)> {
    let places: Vec<V3> = scene.ports.iter().map(|p| scene.place(p).0).collect();
    let frame = Frame::of(&places);
    let parts = scene.parts.iter().filter(|p| p.on);
    parts
        .filter(|p| !matches!(p.shape, Shape::Board { .. }))
        .map(|p| {
            let to = sub([p.x, p.y, frame.centre[2]], frame.centre);
            let there = scale(to, 1.0 / norm(to).max(1e-9));
            (p.name.clone(), frame.angles(there).0)
        })
        .collect()
}

/// Where the beamformer looks: along a line of angles, or over the half space in front.
#[derive(Clone, Debug, PartialEq)]
pub struct Looks {
    /// Unit vectors; zero where a corner of the square grid is no direction.
    pub to: Vec<V3>,
    /// `Looks::line`: the angle of each look, radians, rising. Empty for a plane.
    pub angles: Vec<f64>,
    /// Points per row: all of them for a line. A plane has as many rows, over the direction cosines
    /// along `axis` (columns) and `side` (rows), −1 to 1.
    pub columns: usize,
}

impl Looks {
    /// −90° to 90° along the line, at one tilt.
    pub(crate) fn line(frame: &Frame, tilt: f64, count: usize) -> Self {
        let count = count.max(3);
        let angles: Vec<f64> = (0..count)
            .map(|i| PI * i as f64 / (count - 1) as f64 - FRAC_PI_2)
            .collect();
        Self {
            to: angles.iter().map(|a| frame.toward(*a, tilt)).collect(),
            columns: count,
            angles,
        }
    }

    pub(crate) fn plane(frame: &Frame, columns: usize) -> Self {
        let columns = columns.max(3);
        let at = |i: usize| 2.0 * i as f64 / (columns - 1) as f64 - 1.0;
        let mut to = Vec::with_capacity(columns * columns);
        for v in (0..columns).map(at) {
            for u in (0..columns).map(at) {
                let w = 1.0 - u * u - v * v;
                to.push(if w < 0.0 {
                    [0.0; 3]
                } else {
                    let flat = add(scale(frame.axis, u), scale(frame.side, v));
                    add(flat, scale(frame.front, w.sqrt()))
                });
            }
        }
        Self {
            to,
            angles: Vec::new(),
            columns,
        }
    }

    pub(crate) fn is_line(&self) -> bool {
        !self.angles.is_empty()
    }

    pub(crate) fn is_real(&self, i: usize) -> bool {
        self.to[i] != [0.0; 3]
    }

    /// The looks next to look `i`.
    pub(crate) fn around(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let (row, column) = ((i / self.columns) as i64, (i % self.columns) as i64);
        let rows = (self.to.len() / self.columns) as i64;
        let columns = self.columns as i64;
        (-1..=1i64)
            .flat_map(move |dr| (-1..=1i64).map(move |dc| (row + dr, column + dc)))
            .filter(move |&(r, c)| {
                (r, c) != (row, column) && r >= 0 && c >= 0 && r < rows && c < columns
            })
            .map(move |(r, c)| (r * columns + c) as usize)
            .filter(move |&j| self.is_real(j))
    }

    /// The look closest to a direction.
    pub(crate) fn nearest(&self, d: V3) -> usize {
        let closer = |i: &usize, j: &usize| dot(self.to[*i], d).total_cmp(&dot(self.to[*j], d));
        (0..self.to.len()).max_by(closer).unwrap_or(0)
    }
}

/// The echo directions a survey goes through: every angle at every tilt.
#[derive(Clone, Debug, PartialEq)]
pub struct Echoes {
    pub angles: Vec<f64>,
    pub tilts: Vec<f64>,
}

impl Default for Echoes {
    /// ±50° along the line in steps of 2.5°, tilted by −30° to 30° in steps of 15°.
    ///
    /// Not up to 90°: with half a wavelength between microphones the array repeats itself, and an
    /// echo beyond 61° (even weights; 56° for Chebyshev weights of 30 dB) already shows at the other
    /// end as well, bodies or not.
    fn default() -> Self {
        Self {
            angles: steps(-50.0, 50.0, 41),
            tilts: steps(-30.0, 30.0, 5),
        }
    }
}

impl Echoes {
    /// Echoes that come along the board: ±50° along the line, tilted by 75° to 90° towards the edge
    /// that the microphones are nearest to. There the parts behind them do the most harm.
    pub fn along_board(scene: &Scene) -> Self {
        let places: Vec<V3> = scene.ports.iter().map(|p| scene.place(p).0).collect();
        let frame = Frame::of(&places);
        let board = scene
            .parts
            .iter()
            .find(|p| matches!(p.shape, Shape::Board { .. }));
        let middle = board.map_or([0.0; 3], |p| [p.x, p.y, frame.centre[2]]);
        let off = dot(sub(frame.centre, middle), frame.side);
        let to = if off < 0.0 { -1.0 } else { 1.0 };
        Self {
            angles: steps(-50.0, 50.0, 41),
            tilts: steps(75.0 * to, 90.0 * to, 3),
        }
    }

    /// In the plane of the line and straight ahead only.
    pub(crate) fn flat(within: f64, count: usize) -> Self {
        Self {
            angles: steps(-within.to_degrees(), within.to_degrees(), count),
            tilts: vec![0.0],
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.angles.len() * self.tilts.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `count` even steps in degrees, as radians.
fn steps(from: f64, to: f64, count: usize) -> Vec<f64> {
    let last = count.max(2) as f64 - 1.0;
    (0..count.max(1))
        .map(|i| (from + (to - from) * i as f64 / last).to_radians())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hears::tests::{Bodies, Body};
    use crate::{Beam, Free, Mode, Taper};
    use std::sync::Arc;

    /// Towards the edge beside the microphones, on whichever side of the board they are.
    #[test]
    fn echoes_along_the_board_come_over_the_near_edge() {
        let mut scene = Scene::bat16();
        for sign in [1.0, -1.0] {
            for port in &mut scene.ports {
                port.y = 0.03 * sign;
            }
            let places: Vec<V3> = scene.ports.iter().map(|p| scene.place(p).0).collect();
            let frame = Frame::of(&places);
            let e = Echoes::along_board(&scene);
            assert_eq!(e.len(), 123);
            for tilt in e.tilts {
                let d = frame.toward(0.0, tilt);
                assert!(d[1] * sign > 0.96 && d[2] >= -1e-12, "{d:?}");
            }
        }
    }

    /// Three cans as small scatterers: whatever the echo, the copies stand where the cans do.
    #[test]
    fn cans_make_copies_at_their_own_bearing() {
        let scene = Scene::bat16();
        let at = bearings(&scene);
        assert_eq!(at.len(), 3);
        // c1 is 30 mm to the left and 42 mm behind the middle of the line
        assert!((at[0].1 + (30.0f64 / 42.0).atan()).abs() < 1e-9);
        let free = Free {
            places: scene.ports.iter().map(|p| scene.place(p).0).collect(),
            ..Free::line(16, 4.29e-3, 343.2, 40e3)
        };
        for (name, bearing) in &at {
            let can = scene.parts.iter().find(|p| p.name == *name).unwrap();
            let body = Body::Dot {
                at: [can.x, can.y, 0.0],
                size: 5e-3,
            };
            let bodies = vec![body];
            let heard = Bodies {
                free: free.clone(),
                bodies,
            };
            let mode = Mode::Sum(Taper::Chebyshev(30.0));
            let beam = Beam::new(Arc::new(heard), Arc::new(free.clone()), mode).unwrap();
            for angle in [-0.1, 0.1] {
                // the wave front from so near is bent, so the copy is wide and a little off
                let c = beam.echo(angle, 0.0).unwrap().added_copies[0];
                assert!(
                    (c.angle - bearing).abs() < 0.12,
                    "{name} {bearing:.2}: {c:?}"
                );
            }
        }
    }

    #[test]
    fn angles_and_directions_agree() {
        let f = Frame::of(&[[-0.03, 0.03, 0.0], [0.0, 0.0301, 0.0], [0.03, 0.03, 0.0]]);
        assert!(f.line);
        assert!((f.axis[0] - 1.0).abs() < 1e-5 && (f.side[1] - 1.0).abs() < 1e-5);
        let d = f.toward(0.4, -0.7);
        assert!((norm(d) - 1.0).abs() < 1e-12);
        let (a, t) = f.angles(d);
        assert!((a - 0.4).abs() < 1e-12 && (t + 0.7).abs() < 1e-12);
        assert!(!Frame::of(&[[0.0; 3], [0.01, 0.0, 0.0], [0.0, 0.01, 0.0]]).line);
    }
}
