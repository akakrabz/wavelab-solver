//! From a scene to what its microphones hear.

use crate::{Listed, C64};
use parts::{Detail, Part, Scene, V3};
use sound_solver::{memory, Air, Options, Source, Stop, System};
use std::f64::consts::PI;
use std::sync::{Arc, Mutex};

/// Dry air at one atmosphere: c grows with the root of the absolute temperature, 343.2 m/s at 20 °C.
pub fn air(celsius: f64) -> Air {
    let base = Air::default();
    let ratio = (celsius + 273.15) / 293.15;
    Air {
        c: base.c * ratio.sqrt(),
        rho: base.rho / ratio,
    }
}

/// Edges of a wavelength over `per_wave` at the highest frequency, finer round every port.
///
/// On a small plate at 40 kHz the far field was right to 1.4 % with 4 edges per wavelength and to 0.7 %
/// with 6 (measured by `sound-solver` against a much finer mesh).
pub fn fine(scene: &Scene, c: f64, highest: f64, per_wave: f64) -> Detail {
    let size = c / highest / per_wave.max(2.0);
    let small = scene.ports.iter().map(|p| p.radius).fold(size, f64::min);
    Detail::even(size).at_ports(scene, small)
}

/// Volume velocity of the sending microphones, m³/s; it cancels.
const FLOW: C64 = C64::new(1e-6, 0.0);

/// What each microphone hears towards `to`, `[microphone][direction]`. It sends instead: by reciprocity a
/// source of volume velocity Q at the microphone with far field F gives the response F·4π/(jωρQ).
fn heard(system: &System, scene: &Scene, to: &[V3], stop: &Stop) -> Result<Vec<Vec<C64>>, String> {
    let piston = |p: &parts::Port| {
        let (at, facing) = scene.place(p);
        Source::Piston {
            at,
            facing,
            radius: p.radius,
            velocity: FLOW / (PI * p.radius * p.radius),
        }
    };
    let sources: Vec<Source> = scene.ports.iter().map(piston).collect();
    let sent = system.solve(&sources, stop)?;
    let sent: Vec<_> = sent.iter().collect();
    let unit = 4.0 * PI / (C64::new(0.0, 2.0 * PI * system.frequency * system.air.rho) * FLOW);
    let mut out = vec![Vec::with_capacity(to.len()); sent.len()];
    for some in to.chunks(512) {
        stop.check()?;
        for (row, far) in out.iter_mut().zip(system.far_many(&sent, some)) {
            row.extend(far.into_iter().map(|v| v * unit));
        }
    }
    Ok(out)
}

/// Solves scenes one after another and keeps the last factorised matrices: when only microphones
/// move, the next scene needs no new ones.
pub(crate) struct Solver {
    options: Options,
    kept: Mutex<Option<Kept>>,
}

struct Kept {
    parts: Vec<Part>,
    detail: Detail,
    air: Air,
    frequencies: Vec<f64>,
    systems: Arc<Vec<System>>,
}

impl Solver {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            kept: Mutex::default(),
        }
    }

    /// Towards a list of directions only: far cheaper than a whole dome when a beamformer needs a
    /// few hundred of them. One mesh serves all frequencies.
    pub fn listen(&self, what: &Ask) -> Result<Listed, String> {
        let Ask {
            scene,
            detail,
            air,
            frequencies,
            to,
            stop,
        } = *what;
        let mut response = Vec::with_capacity(frequencies.len() * to.len() * scene.ports.len());
        let mut add = |system: &System| -> Result<(), String> {
            let by_mic = heard(system, scene, to, stop)?;
            response.extend((0..to.len()).flat_map(|d| by_mic.iter().map(move |m| m[d])));
            Ok(())
        };
        let found = self.kept.lock().ok().and_then(|mut kept| {
            let same = kept.as_ref().is_some_and(|k| {
                k.parts == scene.parts
                    && k.detail == *detail
                    && k.air == air
                    && k.frequencies == frequencies
            });
            if !same {
                // frees its memory before the next matrix is made
                *kept = None;
            }
            kept.as_ref().map(|k| k.systems.clone())
        });
        if let Some(systems) = found {
            systems.iter().try_for_each(add)?;
        } else {
            let mesh = Arc::new(parts::mesh(scene, detail)?);
            let whole = memory(mesh.nodes.len()) as f64 * frequencies.len() as f64;
            let keep = whole < 0.3 * free_memory();
            let mut systems = Vec::new();
            for &f in frequencies {
                let system = System::build(mesh.clone(), air, f, &self.options, &|_| {}, stop)?;
                add(&system)?;
                if keep {
                    systems.push(system);
                }
            }
            if let (true, Ok(mut kept)) = (keep, self.kept.lock()) {
                *kept = Some(Kept {
                    parts: scene.parts.clone(),
                    detail: detail.clone(),
                    air,
                    frequencies: frequencies.to_vec(),
                    systems: Arc::new(systems),
                });
            }
        }
        let places = scene.ports.iter().map(|p| scene.place(p).0).collect();
        Listed::new(places, air.c, frequencies.to_vec(), to, response)
    }
}

/// What to solve for.
#[derive(Clone, Copy)]
pub(crate) struct Ask<'a> {
    pub scene: &'a Scene,
    pub detail: &'a Detail,
    pub air: Air,
    pub frequencies: &'a [f64],
    pub to: &'a [V3],
    pub stop: &'a Stop,
}

/// What the machine can still give, bytes; 2 GB where it does not say.
pub(crate) fn free_memory() -> f64 {
    sound_solver::free_memory().map_or(2e9, |b| b as f64)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Hears;
    use parts::{Port, Shape};

    /// Largest difference.
    fn far(a: &[C64], b: &[C64]) -> f64 {
        let one = |(a, b): (&C64, &C64)| (a - b).norm();
        a.iter().zip(b).map(one).fold(0.0, f64::max)
    }

    /// 30 × 22 mm with one can and two microphones: small enough to solve in a moment.
    pub fn small() -> Scene {
        let mm = 1e-3;
        let board = Shape::Board {
            width: 30.0 * mm,
            depth: 22.0 * mm,
            thickness: 1.6 * mm,
            corner: 0.0,
            outline: Vec::new(),
        };
        let can = Shape::Can {
            diameter: 8.0 * mm,
            height: 7.0 * mm,
        };
        let port = |name: &str, x: f64| Port {
            name: name.into(),
            x,
            y: 5.0 * mm,
            radius: 0.5 * mm,
            bottom: false,
        };
        Scene {
            parts: vec![
                Part::new("board", board, 0.0, 0.0),
                Part::new("c1", can, 6.0 * mm, -4.0 * mm),
            ],
            ports: vec![port("m1", -6.0 * mm), port("m2", 3.0 * mm)],
        }
    }

    /// Moving a microphone reuses the matrix and gives what a new start gives.
    #[test]
    fn kept_matrices_give_the_same_answer() {
        let (drawn, detail, stop) = (small(), Detail::even(3.5e-3), Stop::default());
        let mut moved = drawn.clone();
        moved.ports[0].x += 0.4e-3;
        let to = [[0.0, 0.0, 1.0], [0.6, 0.0, 0.8]];
        let hear = |solver: &Solver, scene: &Scene| {
            let ask = Ask {
                scene,
                detail: &detail,
                air: Air::default(),
                frequencies: &[25e3],
                to: &to,
                stop: &stop,
            };
            let heard = solver.listen(&ask).unwrap().hear(0, &to).unwrap();
            let kept = solver.kept.lock().unwrap();
            (heard, kept.as_ref().unwrap().systems.clone())
        };
        let one = Solver::new(Options::default());
        let (before, first) = hear(&one, &drawn);
        let (after, second) = hear(&one, &moved);
        assert!(Arc::ptr_eq(&first, &second));
        let fresh = hear(&Solver::new(Options::default()), &moved).0;
        assert!(far(&after, &fresh) < 1e-5 && far(&before, &after) > 1e-2);
    }

    /// The other way round: a plane wave arrives and the pressure is read at the port. Nothing of
    /// the reciprocity formula is in it.
    #[test]
    fn sending_and_hearing_agree() {
        let (scene, stop) = (small(), Stop::default());
        let to = [
            [0.0, 0.0, 1.0],
            [0.6, 0.0, 0.8],
            [0.3, -0.9, 0.3],
            [-0.8, 0.6, 0.0],
        ];
        let to = to.map(|d| parts::scale(d, 1.0 / parts::norm(d)));
        let waves = to.map(|from| Source::Plane {
            from,
            pressure: C64::new(1.0, 0.0),
        });
        // largest difference over the pressure of the wave
        let differ = |size: f64| {
            let mesh = Arc::new(parts::mesh(&scene, &Detail::even(size)).unwrap());
            let options = Options::default();
            let system =
                System::build(mesh, Air::default(), 25e3, &options, &|_| {}, &stop).unwrap();
            let sent = heard(&system, &scene, &to, &stop).unwrap();
            let on = system.solve(&waves, &stop).unwrap();
            // just above the port: the pressure has no slope there
            let worst = |(p, sent): (&Port, &Vec<C64>)| {
                let at = [[p.x, p.y, 5e-5]];
                let read: Vec<C64> = on.iter().map(|s| system.field(s, &at)[0]).collect();
                far(&read, sent)
            };
            let worst = scene.ports.iter().zip(&sent).map(worst);
            worst.fold(0.0, f64::max)
        };
        let (coarse, fine) = (differ(3e-3), differ(1.7e-3));
        assert!(fine < 0.02 && fine < 0.5 * coarse, "{coarse} {fine}");
    }

    #[test]
    fn warm_air_is_faster_and_thinner() {
        assert_eq!(air(20.0), Air::default());
        // 0.6 m/s per degree, the usual rule near 20 °C
        assert!((air(30.0).c - air(20.0).c - 5.8).abs() < 0.1);
        assert!((air(0.0).rho - 1.292).abs() < 1e-3);
    }
}
