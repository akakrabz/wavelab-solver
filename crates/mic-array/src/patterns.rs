//! One complex number per frequency, microphone and direction.

use crate::solve::{hear_refined, hear_with};
use crate::{Hears, C64};
use parts::{Detail, Scene, V3};
use sound_solver::{Air, Ended, Goal, Options, Progress, Round, Step, Stop, System};
use std::f64::consts::PI;
use std::sync::Arc;

/// Directions on a grid: `theta` from +z, `phi` from +x towards +y, radians.
#[derive(Clone, Debug, PartialEq)]
pub struct Directions {
    pub theta: Vec<f64>,
    pub phi: Vec<f64>,
}

impl Directions {
    /// The half space above the board, `step` radians or a little less apart.
    ///
    /// 1° is right for a board of 130 mm at 40 kHz if other directions are to be read between them.
    pub fn dome(step: f64) -> Self {
        let rings = (PI / 2.0 / step).ceil().max(1.0);
        let round = (2.0 * PI / step).ceil().max(4.0);
        Self {
            theta: (0..=rings as usize)
                .map(|i| PI / 2.0 * i as f64 / rings)
                .collect(),
            phi: (0..round as usize)
                .map(|i| 2.0 * PI * i as f64 / round)
                .collect(),
        }
    }

    /// Through +z in the plane of x and z: theta from −90° (−x) to 90° (+x), phi = 0.
    pub fn cut(step: f64) -> Self {
        let half = (PI / 2.0 / step).ceil().max(1.0) as i32;
        Self {
            theta: (-half..=half)
                .map(|i| PI / 2.0 * f64::from(i) / f64::from(half))
                .collect(),
            phi: vec![0.0],
        }
    }

    pub fn count(&self) -> usize {
        self.theta.len() * self.phi.len()
    }

    /// Unit vectors, `phi` running fastest.
    pub fn list(&self) -> Vec<V3> {
        let mut out = Vec::with_capacity(self.theta.len() * self.phi.len());
        for t in &self.theta {
            for p in &self.phi {
                out.push([t.sin() * p.cos(), t.sin() * p.sin(), t.cos()]);
            }
        }
        out
    }
}

/// Pressure at each microphone for a plane wave that arrives from each direction, over the pressure
/// the wave would have at the origin with nothing there. 1 in free air, 2 on a large flat plate.
#[derive(Clone, Debug, PartialEq)]
pub struct Patterns {
    pub names: Vec<String>,
    pub places: Vec<V3>,
    pub frequencies: Vec<f64>,
    pub directions: Directions,
    /// Speed of sound of the solve, m/s; ideal steering needs it.
    pub c: f64,
    /// `[frequency][microphone][direction]`, flat.
    pub response: Vec<C64>,
}

impl Patterns {
    pub fn at(&self, frequency: usize, mic: usize) -> &[C64] {
        let n = self.directions.count();
        let start = (frequency * self.names.len() + mic) * n;
        &self.response[start..start + n]
    }

    /// Read any other knowledge of the microphones at a grid of directions.
    pub fn sample(from: &(impl Hears + ?Sized), directions: &Directions) -> Result<Self, String> {
        let (mics, to) = (from.places().len(), directions.list());
        let mut response = Vec::with_capacity(from.frequencies().len() * mics * to.len());
        for f in 0..from.frequencies().len() {
            let rows = from.hear(f, &to)?;
            response.extend((0..mics).flat_map(|m| rows.iter().skip(m).step_by(mics)));
        }
        Ok(Self {
            names: (1..=mics).map(|i| format!("m{i}")).collect(),
            places: from.places().to_vec(),
            frequencies: from.frequencies().to_vec(),
            directions: directions.clone(),
            c: from.c(),
            response,
        })
    }

    /// Solve the scene, one mesh for all frequencies. Each microphone sends instead of hearing: by
    /// reciprocity, a source of volume velocity Q at the microphone with far field F gives the
    /// response F·4π/(jωρQ).
    #[allow(clippy::too_many_arguments)]
    pub fn solve(
        scene: &Scene,
        detail: &Detail,
        air: Air,
        frequencies: &[f64],
        directions: &Directions,
        options: &Options,
        progress: &(dyn Fn(Progress) + Sync),
        stop: &Stop,
    ) -> Result<Self, String> {
        progress(Progress {
            step: Step::Mesh,
            done: 0.0,
        });
        let mesh = Arc::new(parts::mesh(scene, detail)?);
        let to = directions.list();
        let mut response = Vec::new();
        for &f in frequencies {
            let system = System::build(mesh.clone(), air, f, options, progress, stop)?;
            response.extend(hear_with(&system, scene, &to, stop)?.into_iter().flatten());
        }
        Ok(Self {
            names: scene.ports.iter().map(|p| p.name.clone()).collect(),
            places: scene.ports.iter().map(|p| scene.place(p).0).collect(),
            frequencies: frequencies.to_vec(),
            directions: directions.clone(),
            c: air.c,
            response,
        })
    }

    /// As [`Patterns::solve`], on a mesh that starts with `detail` and is refined where it counts
    /// until the patterns at the highest frequency change by no more than the goal. The other
    /// frequencies use the same mesh. `each` hears of every round; the rounds and why they ended come
    /// with the patterns.
    #[allow(clippy::too_many_arguments)]
    pub fn solve_refined(
        scene: &Scene,
        detail: &Detail,
        air: Air,
        frequencies: &[f64],
        directions: &Directions,
        goal: &Goal,
        options: &Options,
        progress: &(dyn Fn(Progress) + Sync),
        each: &mut dyn FnMut(&Round),
        stop: &Stop,
    ) -> Result<(Self, Vec<Round>, Ended), String> {
        let to = directions.list();
        let highest = (0..frequencies.len())
            .max_by(|i, j| frequencies[*i].total_cmp(&frequencies[*j]))
            .ok_or("there is no frequency to solve for")?;
        let (first, mesh, rounds, ended) = hear_refined(
            scene,
            detail,
            air,
            frequencies[highest],
            &to,
            goal,
            options,
            progress,
            each,
            stop,
        )?;
        let mut first = Some(first);
        let mut response = Vec::new();
        for (i, &f) in frequencies.iter().enumerate() {
            let done = if i == highest { first.take() } else { None };
            let rows = match done {
                Some(rows) => rows,
                None => {
                    let system = System::build(mesh.clone(), air, f, options, progress, stop)?;
                    hear_with(&system, scene, &to, stop)?
                }
            };
            response.extend(rows.into_iter().flatten());
        }
        let patterns = Self {
            names: scene.ports.iter().map(|p| p.name.clone()).collect(),
            places: scene.ports.iter().map(|p| scene.place(p).0).collect(),
            frequencies: frequencies.to_vec(),
            directions: directions.clone(),
            c: air.c,
            response,
        };
        Ok((patterns, rounds, ended))
    }
}

/// Points of a grid axis and their weights around one value.
type Stencil = Vec<(usize, f64)>;

/// Lagrange weights of the four grid points around `x` (fewer on a short axis). `turn` lets an axis
/// that goes full circle wrap round.
fn stencil(grid: &[f64], x: f64, turn: bool) -> Option<Stencil> {
    const NEAR: f64 = 1e-6;
    let (n, whole) = (grid.len(), 2.0 * PI);
    let (first, last) = (*grid.first()?, *grid.last()?);
    if n == 1 {
        let off = if turn {
            (x - first + PI).rem_euclid(whole) - PI
        } else {
            x - first
        };
        return (off.abs() < NEAR).then(|| vec![(0, 1.0)]);
    }
    let step = (last - first) / (n - 1) as f64;
    let closed = turn && (last + step - first - whole).abs() < 1e-3 * step;
    let x = if turn && !(first - NEAR..=last + NEAR).contains(&x) {
        first + (x - first).rem_euclid(whole)
    } else {
        x
    };
    if !closed && !(first - NEAR..=last + NEAR).contains(&x) {
        return None;
    }
    let count = n.min(4) as i64;
    let below = grid.partition_point(|g| *g <= x) as i64 - 1;
    let mut start = below - (count - 1) / 2;
    if !closed {
        start = start.clamp(0, n as i64 - count);
    }
    // index and value of a grid point, going round if the axis does
    let point = |i: i64| {
        let (round, i) = (i.div_euclid(n as i64), i.rem_euclid(n as i64) as usize);
        (i, grid[i] + whole * round as f64)
    };
    let points: Vec<(usize, f64)> = (start..start + count).map(point).collect();
    let weight = |i: usize| {
        let others = points.iter().enumerate().filter(|(j, _)| *j != i);
        others.fold(1.0, |w, (_, p)| w * (x - p.1) / (points[i].1 - p.1))
    };
    Some(
        (0..points.len())
            .map(|i| (points[i].0, weight(i)))
            .collect(),
    )
}

impl Hears for Patterns {
    fn places(&self) -> &[V3] {
        &self.places
    }
    fn frequencies(&self) -> &[f64] {
        &self.frequencies
    }
    fn c(&self) -> f64 {
        self.c
    }

    /// Between the grid's directions: cubic, after taking out the phase e^(jk d·x) that the
    /// microphone's place alone makes, so that only what the bodies do is interpolated.
    fn hear(&self, frequency: usize, to: &[V3]) -> Result<Vec<C64>, String> {
        let f = self.frequencies.get(frequency);
        let k = 2.0 * PI * f.ok_or("there is no such frequency in these patterns")? / self.c;
        let grid = &self.directions;
        let unit = self.directions.list();
        let mut out = Vec::with_capacity(to.len() * self.places.len());
        for d in to {
            let theta = d[2].clamp(-1.0, 1.0).acos();
            let phi = if theta.sin().abs() < 1e-9 {
                *grid
                    .phi
                    .first()
                    .ok_or("these patterns have no directions")?
            } else {
                d[1].atan2(d[0])
            };
            let find = |theta, phi| {
                let across = stencil(&grid.phi, phi, true)?;
                Some((stencil(&grid.theta, theta, false)?, across))
            };
            let (down, across) = find(theta, phi)
                .or_else(|| find(-theta, phi + PI))
                .ok_or_else(|| {
                    format!(
                        "these patterns hold nothing towards theta {:.1}°, phi {:.1}°; solve them over a dome",
                        theta.to_degrees(),
                        phi.to_degrees()
                    )
                })?;
            for (m, x) in self.places.iter().enumerate() {
                let row = self.at(frequency, m);
                let mut sum = C64::new(0.0, 0.0);
                for (i, wi) in &down {
                    for (j, wj) in &across {
                        let at = i * grid.phi.len() + j;
                        // the place's phase at the wanted direction over that at the grid's
                        let turn: f64 = (0..3).map(|a| (d[a] - unit[at][a]) * x[a]).sum();
                        sum += row[at] * C64::from_polar(wi * wj, k * turn);
                    }
                }
                out.push(sum);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::tests::small;
    use crate::{Bodies, Body, Free};
    use sound_solver::Source;

    fn solve(scene: &Scene, detail: &Detail, to: &Directions) -> Patterns {
        let (air, options) = (Air::default(), Options::default());
        Patterns::solve(
            scene,
            detail,
            air,
            &[25e3],
            to,
            &options,
            &|_| {},
            &Stop::default(),
        )
        .unwrap()
    }

    /// The other way round: a plane wave arrives and the pressure is read at the port. Nothing of
    /// the reciprocity formula is in it.
    #[test]
    fn sending_and_hearing_agree() {
        let scene = small();
        let to = Directions {
            theta: vec![0.0, 0.8, 1.5],
            phi: vec![0.3, 2.0, 4.0],
        };
        let waves: Vec<Source> = to
            .list()
            .into_iter()
            .map(|from| Source::Plane {
                from,
                pressure: C64::new(1.0, 0.0),
            })
            .collect();
        // largest difference over the pressure of the wave
        let differ = |size: f64| {
            let detail = Detail::even(size);
            let p = solve(&scene, &detail, &to);
            let mesh = Arc::new(parts::mesh(&scene, &detail).unwrap());
            let nodes = mesh.nodes.len();
            let (options, stop) = (Options::default(), Stop::default());
            let system =
                System::build(mesh, Air::default(), 25e3, &options, &|_| {}, &stop).unwrap();
            let mut worst: f64 = 0.0;
            for (d, s) in system.solve(&waves, &stop).unwrap().iter().enumerate() {
                for (m, port) in scene.ports.iter().enumerate() {
                    // just above the port: the pressure has no slope there
                    let at = [port.x, port.y, 0.05e-3];
                    let heard = system.field(s, &[at])[0];
                    worst = worst.max((heard - p.at(0, m)[d]).norm());
                }
            }
            println!("{nodes} nodes: largest difference {worst:.4}");
            worst
        };
        let (coarse, fine) = (differ(3e-3), differ(1.7e-3));

        assert!(fine < 0.02 && fine < 0.5 * coarse, "{coarse} {fine}");
    }

    #[test]
    fn a_port_on_a_large_plate_hears_double() {
        let mut scene = small();
        scene.parts.truncate(1);
        // 30 mm at 25 kHz is two wavelengths: near 2, not at 2
        let to = Directions {
            theta: vec![0.0],
            phi: vec![0.0],
        };
        let p = solve(&scene, &Detail::even(2.5e-3), &to);
        let level = p.at(0, 0)[0].norm();
        assert!((level - 2.0).abs() < 0.6, "{level}");
    }

    /// Refined for the highest frequency, against an even fine mesh, at both frequencies.
    #[test]
    fn a_refined_mesh_serves_all_frequencies() {
        let mut scene = small();
        scene.parts.truncate(1);
        let to = Directions::cut(0.3);
        let (air, options, stop) = (Air::default(), Options::default(), Stop::default());
        let all = [15e3, 25e3];
        let goal = Goal {
            db: 0.3,
            rounds: 3,
            points: Some(1200),
            ..Goal::default()
        };
        let mut heard = 0;
        let (p, rounds, _) = Patterns::solve_refined(
            &scene,
            &Detail::even(4.5e-3),
            air,
            &all,
            &to,
            &goal,
            &options,
            &|_| {},
            &mut |_| heard += 1,
            &stop,
        )
        .unwrap();
        assert_eq!(heard, rounds.len());
        let fine = Detail::even(1.8e-3);
        let q = Patterns::solve(&scene, &fine, air, &all, &to, &options, &|_| {}, &stop).unwrap();
        let far = |(a, b): (&C64, &C64)| (a - b).norm();
        let worst = p
            .response
            .iter()
            .zip(&q.response)
            .map(far)
            .fold(0.0, f64::max);
        let points: Vec<usize> = rounds.iter().map(|r| r.points).collect();
        println!("points {points:?}: largest difference {worst:.4}");
        assert!(worst < 0.06, "{worst}");
    }

    /// Between the grid's directions, with a body 35 to 60 mm away from the microphones.
    #[test]
    fn reading_between_the_directions() {
        let mut free = Free::line(16, 4.29e-3, 343.2, 40e3);
        free.places.iter_mut().for_each(|p| p[1] = 0.03);
        let at = [-0.01, -0.012, 0.01];
        let heard = Bodies {
            free,
            bodies: vec![Body::Dot { at, size: 6e-3 }],
        };
        let error = |step: f64| {
            let p = Patterns::sample(&heard, &Directions::dome(step.to_radians())).unwrap();
            let to: Vec<V3> = (0..300)
                .map(|i| {
                    let (t, p) = (0.005 * f64::from(i), 0.7 * f64::from(i));
                    [t.sin() * p.cos(), t.sin() * p.sin(), t.cos()]
                })
                .collect();
            let (a, b) = (p.hear(0, &to).unwrap(), heard.hear(0, &to).unwrap());
            a.iter()
                .zip(&b)
                .map(|(a, b)| (a - b).norm())
                .fold(0.0, f64::max)
        };
        let (coarse, fine) = (error(2.0), error(1.0));
        println!("largest error {coarse:.4} at 2°, {fine:.4} at 1°");
        assert!(fine < 3e-3 && coarse > 8.0 * fine);
        // on the grid it is exact, and a cut answers in its plane only
        let cut = Patterns::sample(&heard, &Directions::cut(0.1)).unwrap();
        let back = [(-0.3f64).sin(), 0.0, 0.3f64.cos()];
        assert!(cut.hear(0, &[back]).is_ok());
        assert!(cut
            .hear(0, &[[0.0, 1.0, 0.0]])
            .unwrap_err()
            .contains("dome"));
    }
}
