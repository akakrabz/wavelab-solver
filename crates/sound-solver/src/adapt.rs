//! Solve, find the triangles that matter most, split them, solve again.

use crate::system::{free_memory, memory};
use crate::{Air, Options, Progress, Source, Step, Stop, Surface, System, C64};
use parts::{Detail, Mesh, Scene, V3};
use std::sync::Arc;
use std::time::Instant;

/// When to be content.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    /// The far field of no source changes by more than this from one round to the next, in any
    /// direction that is at most 20 dB below the loudest.
    pub db: f64,
    /// Never more points than this. `None`: what the free memory allows.
    pub points: Option<usize>,
    pub rounds: usize,
    /// Where the far field counts, as unit vectors. Empty: everywhere.
    pub to: Vec<V3>,
}

impl Default for Goal {
    fn default() -> Self {
        Self {
            db: 0.2,
            points: None,
            rounds: 8,
            to: Vec::new(),
        }
    }
}

/// One solve on the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub points: usize,
    pub triangles: usize,
    /// Largest change of the far field since the round before, see [`Goal::db`].
    pub change: Option<f64>,
    /// Which source changed most.
    pub source: usize,
    pub seconds: f64,
}

/// Cuts the marked triangles of a mesh.
pub type Split<'a> = dyn Fn(&Mesh, &[bool]) -> Result<Mesh, String> + 'a;

/// Why the refining ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Reached,
    /// The next mesh would have more points than allowed, or than the memory has room for.
    Points,
    Rounds,
}

pub struct Adapted {
    pub system: System,
    pub on: Vec<Surface>,
    pub rounds: Vec<Round>,
    pub ended: Ended,
}

/// Share of the estimated error that the split triangles carry.
const SHARE: f64 = 0.6;
/// The finest mesh is at most this much larger than the one before, so that most of the time goes into
/// the last solve.
const GROWTH: f64 = 2.2;
/// Edges longer than a wavelength over this are split before the first solve: the estimate cannot see
/// waves that the mesh does not carry.
const START: f64 = 3.0;

/// Mesh the scene and refine it for all sources together. `each` hears of every round.
#[allow(clippy::too_many_arguments)]
pub fn adapt_scene(
    scene: &Scene,
    detail: &Detail,
    air: Air,
    frequency: f64,
    sources: &[Source],
    goal: &Goal,
    options: &Options,
    progress: &(dyn Fn(Progress) + Sync),
    each: &mut dyn FnMut(&Round),
    stop: &Stop,
) -> Result<Adapted, String> {
    let mesh = parts::mesh(scene, detail)?;
    let split = |mesh: &Mesh, marks: &[bool]| parts::refine(scene, mesh, marks);
    adapt(
        mesh, &split, air, frequency, sources, goal, options, progress, each, stop,
    )
}

/// The same from any mesh; `split` cuts the marked triangles.
///
/// The error of the far field in a direction is at most Σ e(t)·z(t) over the triangles: e the error of
/// the sound of the source and z that of the sound that comes from this direction (Galerkin
/// orthogonality and reciprocity; the idea is Becker and Rannacher's, Acta Numerica 10, 2001). So
/// triangles are split where both are large, not where a detail never reaches a listener.
#[allow(clippy::too_many_arguments)]
pub fn adapt(
    mut mesh: Mesh,
    split: &Split,
    air: Air,
    frequency: f64,
    sources: &[Source],
    goal: &Goal,
    options: &Options,
    progress: &(dyn Fn(Progress) + Sync),
    each: &mut dyn FnMut(&Round),
    stop: &Stop,
) -> Result<Adapted, String> {
    if sources.is_empty() {
        return Err("refining needs at least one source".into());
    }
    let limit = goal.points.unwrap_or(usize::MAX).min(room());
    let wave = air.c / frequency;
    for _ in 0..30 {
        let long: Vec<bool> = (0..mesh.triangles.len())
            .map(|t| longest(&mesh, t) > wave / START)
            .collect();
        if !long.contains(&true) {
            break;
        }
        stop.check()?;
        let next = split(&mesh, &long)?;
        if next.nodes.len() > limit {
            return Err(format!(
                "a third of a wavelength per triangle already needs {} points, more than the {limit} \
                 allowed",
                next.nodes.len()
            ));
        }
        mesh = next;
    }
    let to = if goal.to.is_empty() {
        everywhere(400)
    } else {
        goal.to.clone()
    };
    // a few directions stand for all of them
    let few: Vec<Source> = to
        .iter()
        .step_by(to.len().div_ceil(WAVES))
        .map(|&from| Source::Plane {
            from,
            pressure: C64::new(1.0, 0.0),
        })
        .collect();
    let all: Vec<Source> = sources.iter().chain(&few).copied().collect();

    let mut mesh = Arc::new(mesh);
    let mut rounds: Vec<Round> = Vec::new();
    let mut before: Option<Vec<Vec<C64>>> = None;
    loop {
        let clock = Instant::now();
        let system = System::build(mesh.clone(), air, frequency, options, progress, stop)?;
        let mut on = system.solve(&all, stop)?;
        let waves = on.split_off(sources.len());
        let far = system.far_many(&on.iter().collect::<Vec<_>>(), &to);
        let change = before.as_ref().map(|b| largest(b, &far));
        rounds.push(Round {
            points: mesh.nodes.len(),
            triangles: mesh.triangles.len(),
            change: change.map(|c| c.0),
            source: change.map_or(0, |c| c.1),
            seconds: clock.elapsed().as_secs_f64(),
        });
        each(&rounds[rounds.len() - 1]);
        before = Some(far);
        let ended = if change.is_some_and(|c| c.0 <= goal.db) {
            Some(Ended::Reached)
        } else if rounds.len() >= goal.rounds.max(1) {
            Some(Ended::Rounds)
        } else {
            None
        };
        let next = match ended {
            Some(_) => None,
            None => {
                progress(Progress {
                    step: Step::Refine,
                    done: 0.0,
                });
                let doubt: Vec<f64> = system
                    .doubt(&on)
                    .iter()
                    .zip(system.doubt(&waves))
                    .map(|(a, b)| a * b)
                    .collect();
                finer(&mesh, split, &doubt, limit, stop)?
            }
        };
        match next {
            Some(next) => {
                // free this matrix before the next one is made
                drop(system);
                mesh = Arc::new(next);
            }
            None => {
                return Ok(Adapted {
                    system,
                    on,
                    rounds,
                    ended: ended.unwrap_or(Ended::Points),
                })
            }
        }
    }
}

/// Plane waves that stand for the directions.
const WAVES: usize = 14;

/// The mesh with the most doubtful triangles split; `None` if no useful one fits into `limit`.
fn finer(
    mesh: &Mesh,
    split: &Split,
    doubt: &[f64],
    limit: usize,
    stop: &Stop,
) -> Result<Option<Mesh>, String> {
    let mut order: Vec<usize> = (0..doubt.len()).collect();
    order.sort_unstable_by(|&a, &b| doubt[b].total_cmp(&doubt[a]));
    let whole: f64 = doubt.iter().sum();
    let mut sum = 0.0;
    let mut count = order
        .iter()
        .take_while(|&&t| {
            let more = sum < SHARE * whole;
            sum += doubt[t];
            more
        })
        .count()
        .max(1);
    let most = (GROWTH * mesh.nodes.len() as f64) as usize;
    let most = most.min(limit);
    // less than a tenth more points would not tell much
    let least = mesh.nodes.len() + mesh.nodes.len() / 10;
    for _ in 0..12 {
        stop.check()?;
        let mut marks = vec![false; doubt.len()];
        order[..count].iter().for_each(|&t| marks[t] = true);
        let next = split(mesh, &marks)?;
        if next.nodes.len() <= most {
            return Ok((next.nodes.len() >= least || limit > most).then_some(next));
        }
        let too_many = (next.nodes.len() - mesh.nodes.len()) as f64;
        let share = (most.saturating_sub(mesh.nodes.len())) as f64 / too_many;
        count = (count as f64 * 0.95 * share) as usize;
        if count == 0 {
            break;
        }
    }
    Ok(None)
}

/// Most points that the free memory has room for.
fn room() -> usize {
    let Some(free) = free_memory() else {
        return usize::MAX;
    };
    // leave a tenth to everything else
    let free = free / 10 * 9;
    let (mut low, mut high) = (0, 1 << 20);
    while high - low > 1 {
        let n = (low + high) / 2;
        if memory(n) <= free {
            low = n;
        } else {
            high = n;
        }
    }
    low
}

fn longest(mesh: &Mesh, t: usize) -> f64 {
    let [a, b, c] = mesh.corners(t);
    let d = |p, q| parts::norm(parts::sub(p, q));
    d(a, b).max(d(b, c)).max(d(c, a))
}

/// Evenly over the sphere (Fibonacci).
fn everywhere(n: usize) -> Vec<V3> {
    let turn = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    (0..n)
        .map(|i| {
            let z = 1.0 - (2.0 * i as f64 + 1.0) / n as f64;
            let (s, c) = (i as f64 * turn).sin_cos();
            let r = (1.0 - z * z).sqrt();
            [r * c, r * s, z]
        })
        .collect()
}

/// Largest change in dB in a direction at most 20 dB below the loudest, and the source it belongs to.
fn largest(old: &[Vec<C64>], new: &[Vec<C64>]) -> (f64, usize) {
    let mut worst = (0.0, 0);
    for (s, (old, new)) in old.iter().zip(new).enumerate() {
        let loud = new.iter().map(|v| v.norm()).fold(0.0, f64::max);
        for (a, b) in old.iter().zip(new) {
            if b.norm() > 0.1 * loud {
                let db = (20.0 * (a.norm() / b.norm()).max(1e-6).log10()).abs();
                if db > worst.0 {
                    worst = (db, s);
                }
            }
        }
    }
    worst
}
