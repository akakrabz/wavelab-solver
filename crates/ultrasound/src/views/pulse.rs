//! Pulses on a grid, with obstacles.
//!
//! Solver: `sonic_core::fdtd`, x–z slice.
//! Array at the left, z rightwards.

use std::f64::consts::{PI, TAU};
use std::ops::{Range, RangeInclusive};

use egui::{
    pos2, vec2, Align2, Color32, ColorImage, FontId, Painter, Pos2, Rect, Sense, Shape as Mark,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
};
use lab_ui::knobs::Slider;
use lab_ui::plot::{nice_ticks, tick_label};
use lab_ui::settings::{Degrees, Each, Fields, Flag, List, Num, OneOf, Or, Rule, Text, Value};
use lab_ui::theme::mix;
use lab_ui::{fmt, NumberBox, Palette, Plot, Reads};
use sonic_core::fdtd::{Fdtd, Fill, GridSpec, Pulse, Shape, Shot, Strip, LAYER};
use sonic_core::{norm, ArraySpec, Drive, Law, Medium, Scan, C64, V3};

use super::{num, on, within, View, ViewCtx};
use crate::panels::{degrees, laws_met, note, plain, warn};
use crate::setup::{Config, Solved};

/// Clock seconds for sound to cross.
const CROSSING: f64 = 2.2;
/// Cell updates per frame, at most.
const WORK: f64 = 1.6e6;
/// Cell updates up to a clock at rest, at most: some seconds.
const PATIENCE: f64 = 1.0e10;
/// Cells per wavelength, worst and best.
const COARSE: f64 = 10.0;
const FINE: f64 = 20.0;
/// Range of the dB scale.
const DB_RANGE: f32 = 40.0;
/// Hold setting that means forever.
const FOREVER: f64 = 30.0;

const GAIN: RangeInclusive<f32> = 0.3..=30.0;
/// Peak hold, crossings.
const HOLD: RangeInclusive<f64> = 0.3..=FOREVER;
const CYCLES: RangeInclusive<f64> = 1.5..=20.0;
/// Chirp span over carrier.
const SPAN: RangeInclusive<f64> = 0.0..=0.6;
const Q: RangeInclusive<f64> = 1.0..=40.0;
/// Time between shots, two-way trips.
const TRIPS: RangeInclusive<f64> = 0.1..=2.0;
/// Turn of an obstacle, radians.
const TURN: RangeInclusive<f64> = -0.8..=0.8;
/// Brush radius, wavelengths.
const BRUSH: RangeInclusive<f64> = 0.2..=4.0;
/// Paint: where, and how large in any medium at any frequency, metres.
const ASIDE: RangeInclusive<f64> = -100.0..=100.0;
/// Where an obstacle can be, metres: as far as any target.
const PLACE: RangeInclusive<f64> = -1000.0..=1000.0;
const RADIUS: RangeInclusive<f64> = 1e-7..=2.0;
/// Most dabs of paint a file may hold.
const DABS: usize = 5000;
const TOOLS: [(Tool, &str); 3] = [
    (Tool::Look, "read"),
    (Tool::Draw, "draw"),
    (Tool::Erase, "erase"),
];
const GRIDS: [(usize, &str); 3] = [(0, "fast"), (1, "normal"), (2, "fine")];

/// What the map shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quantity {
    /// Pressure over its own glow.
    Trail,
    Pressure,
    Peak,
    PeakDb,
}

/// What the elements play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    Continuous,
    Burst,
    Chirp,
    /// Burst into a resonant transducer.
    Ringing,
}

/// Ready-made obstacles, placed at the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Obstacle {
    Wall,
    Cylinder,
    Corner,
    Slit,
    Pair,
    /// Two 25 mm rods, fixed size and places.
    Rods,
    Layer,
}

/// Rod radius, metres.
const ROD: f64 = 12.5e-3;
/// Rod faces about the target: z, x.
const RODS: [(f64, f64); 2] = [(0.0, -55e-3), (45e-3, 65e-3)];

impl Obstacle {
    const ALL: [(Obstacle, &'static str, &'static str); 7] = [
        (Obstacle::Wall, "wall", "Flat reflector behind the target"),
        (Obstacle::Cylinder, "cylinder", "Front face at the target"),
        (
            Obstacle::Corner,
            "corner",
            "Sends echoes back whence they came",
        ),
        (Obstacle::Slit, "slit", "Plate with a gap, halfway"),
        (
            Obstacle::Pair,
            "two targets",
            "Can the array tell them apart?",
        ),
        (
            Obstacle::Rods,
            "two rods",
            "25 mm across, 45 mm apart in range",
        ),
        (Obstacle::Layer, "layer", "Another medium bends the beam"),
    ];

    /// Farthest z and |x| beyond the target.
    fn extra(self) -> (f64, f64) {
        match self {
            Obstacle::Rods => (RODS[1].0 + 2.0 * ROD, RODS[1].1 + 1.6 * ROD),
            _ => (0.0, 0.0),
        }
    }

    /// Shapes about target (z0, x0).
    fn shapes(self, z0: f64, x0: f64, lam: f64, array: f64) -> Vec<Shape> {
        let bar = |z, x, hz, hx, turn| Shape::Bar { z, x, hz, hx, turn };
        let long = 1e3 * lam;
        match self {
            Obstacle::Wall => {
                let half = array.max(3.0 * lam);
                vec![bar(1.1 * z0 + 0.6 * lam, x0, 0.6 * lam, half, 0.0)]
            }
            Obstacle::Cylinder => vec![Shape::Disc {
                z: z0 + 1.5 * lam,
                x: x0,
                r: 1.5 * lam,
            }],
            Obstacle::Corner => {
                let half = 2.6 * lam;
                let (apex, reach) = (z0 + 3.0 * lam, half / 2f64.sqrt());
                [1.0, -1.0]
                    .map(|s| bar(apex - reach, x0 + s * reach, 0.35 * lam, half, s * PI / 4.0))
                    .to_vec()
            }
            Obstacle::Slit => {
                let gap = 1.2 * lam;
                [1.0, -1.0]
                    .map(|s| bar(0.5 * z0, 0.5 * x0 + s * (gap + long), 0.35 * lam, long, 0.0))
                    .to_vec()
            }
            Obstacle::Pair => vec![
                Shape::Disc {
                    z: z0,
                    x: x0 - 2.0 * lam,
                    r: 0.5 * lam,
                },
                Shape::Disc {
                    z: z0 + 2.5 * lam,
                    x: x0 + 2.0 * lam,
                    r: 0.5 * lam,
                },
            ],
            Obstacle::Rods => RODS
                .map(|(z, x)| Shape::Disc {
                    z: z0 + z + ROD,
                    x: x0 + x,
                    r: ROD,
                })
                .to_vec(),
            Obstacle::Layer => vec![bar(0.5 * z0, x0, 0.14 * z0, long, 0.0)],
        }
    }
}

/// Paint materials; index 0 is background.
fn materials(m: &Medium, freq_hz: f64) -> Vec<(&'static str, Fill)> {
    let (c, rho) = (m.c(), m.rho());
    let soak = Fill::Matter {
        c,
        rho,
        alpha: 0.8 * freq_hz / c,
    };
    let mut out = vec![
        (
            m.name(),
            Fill::Matter {
                c,
                rho,
                alpha: m.alpha_np(freq_hz),
            },
        ),
        ("rigid", Fill::Rigid),
        ("absorber", soak),
    ];
    let more: &[(&'static str, Fill)] = match m {
        Medium::Air { .. } => &[
            ("CO₂", Fill::lossless(267.0, 1.84)),
            ("helium", Fill::lossless(1007.0, 0.166)),
        ],
        Medium::Water { .. } | Medium::Tissue => &[
            ("acrylic", Fill::lossless(2730.0, 1190.0)),
            ("bone", Fill::lossless(3515.0, 1908.0)),
            ("fat", Fill::lossless(1450.0, 950.0)),
            ("steel", Fill::lossless(5900.0, 7850.0)),
            ("gas", Fill::Soft),
        ],
        _ => &[
            ("copper", Fill::lossless(4700.0, 8930.0)),
            ("aluminium", Fill::lossless(6320.0, 2700.0)),
            ("steel", Fill::lossless(5900.0, 7850.0)),
            ("crack", Fill::Soft),
        ],
    };
    out.extend(more.iter().filter(|(n, _)| *n != m.name()));
    out
}

/// Elements sharing one x, merged.
#[derive(Clone, Debug, PartialEq)]
struct Column {
    x: f64,
    members: Vec<usize>,
}

fn columns(spec: &ArraySpec) -> Vec<Column> {
    let at = spec.positions();
    let mut order: Vec<usize> = (0..at.len()).collect();
    order.sort_by(|a, b| at[*a][0].total_cmp(&at[*b][0]));
    let mut out: Vec<Column> = Vec::new();
    for i in order {
        let x = at[i][0];
        match out.last_mut() {
            Some(c) if (x - c.x).abs() < 1e-3 * spec.pitch => c.members.push(i),
            _ => out.push(Column {
                x,
                members: vec![i],
            }),
        }
    }
    out
}

/// Half the array's extent along x.
fn half_width(spec: &ArraySpec) -> f64 {
    let at = spec.positions();
    at.iter().map(|p| p[0].abs()).fold(0.0, f64::max) + spec.radius
}

/// The law moved into the slice.
fn flat_law(law: Law) -> Law {
    let drop = |p: V3| [p[0], 0.0, p[2]];
    match law {
        Law::TwoFoci { a, b } => Law::TwoFoci {
            a: drop(a),
            b: drop(b),
        },
        Law::Steer { theta, phi } => Law::Steer {
            theta: (theta.sin() * phi.cos()).asin(),
            phi: 0.0,
        },
        _ => law.target().map_or(law, |t| law.aimed_at(drop(t))),
    }
}

/// How the columns fire and listen.
#[derive(Clone, Debug, Default, PartialEq)]
struct Aim {
    delay: Vec<f64>,
    weight: Vec<C64>,
    /// Extra listening delay, seconds.
    shift: Vec<f64>,
    /// Firing time of the array centre.
    lead: f64,
    /// Beam direction from the normal.
    angle: f64,
}

fn aim(cfg: &Config, law: Law, drive: &Drive, cols: &[Column], true_delay: bool) -> Aim {
    let c = cfg.medium.c();
    let k = TAU * cfg.spec.freq_hz / c;
    let law = flat_law(law);
    let at: Vec<V3> = cols.iter().map(|c| [c.x, 0.0, 0.0]).collect();
    let q = TAU / cfg.phase_steps.max(1) as f64;
    let snap = |ph: f64| {
        if cfg.phase_steps > 0 {
            (ph / q).round() * q
        } else {
            ph
        }
    };
    let paths = law.paths(&at);
    let mut phase = law.drive(&at, k).phase;
    let centre = law.target().map_or(0.0, norm);
    let (mut delay, mut lead) = (vec![0.0; cols.len()], 0.0);
    if true_delay {
        let steps: Vec<f64> = paths.iter().map(|r| snap(k * r) / k).collect();
        let far = steps.iter().copied().fold(f64::MIN, f64::max);
        lead = (far - centre) / c;
        delay = steps.iter().map(|r| (far - r) / c).collect();
        // whatever the path does not explain
        for (ph, r) in phase.iter_mut().zip(&paths) {
            *ph -= k * r;
        }
    }
    let own = |col: &Column| {
        let sum: f64 = col.members.iter().filter_map(|&e| drive.amp.get(e)).sum();
        sum / col.members.len() as f64
    };
    let weight = cols.iter().zip(phase);
    Aim {
        delay,
        weight: weight
            .map(|(col, ph)| C64::from_polar(own(col), snap(ph)))
            .collect(),
        shift: paths.iter().map(|r| (r - centre) / c).collect(),
        lead,
        angle: match law {
            Law::Steer { theta, .. } => theta,
            _ => law.target().map_or(0.0, |t| t[0].atan2(t[2])),
        },
    }
}

/// Region to simulate, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    z: f64,
    /// Half width along x.
    x: f64,
    /// Cells per shortest wavelength.
    per_lambda: f64,
    dx: f64,
    /// Farthest target, z and |x|.
    reach: (f64, f64),
    /// Smaller than it should be.
    limited: bool,
}

/// Farthest depth and offset aimed at.
///
/// `extra`: what obstacles add.
fn reach(cfg: &Config, lam: f64, extra: (f64, f64)) -> (f64, f64) {
    let open = (2.2 * half_width(&cfg.spec)).max(14.0 * lam);
    let (mut z, mut x) = (0.0f64, 0.0f64);
    let mut add = |p: V3| {
        z = z.max(p[2]);
        x = x.max(p[0].abs());
    };
    for law in laws_met(cfg) {
        match flat_law(law) {
            Law::Steer { theta, .. } => add([0.7 * open * theta.tan().clamp(-1.4, 1.4), 0.0, open]),
            Law::TwoFoci { a, b } => {
                add(a);
                add(b);
            }
            other => add(other.target().unwrap_or([0.0, 0.0, open])),
        }
    }
    (z + extra.0, x + extra.1)
}

/// Cells wanted and allowed, per quality.
const CELLS: [(f64, f64); 3] = [(1.0e5, 1.5e5), (2.5e5, 4.5e5), (6.0e5, 1.0e6)];

/// Domain and resolution for this setup.
fn plan(cfg: &Config, finest: f64, quality: usize, aspect: f64, extra: (f64, f64)) -> Plan {
    let (cosy, cap) = CELLS[quality];
    let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
    let half = half_width(&cfg.spec);
    let reach = reach(cfg, lam, extra);
    // echoes return over the slant range
    let slant = reach.0.hypot(reach.1);
    let (mut z, mut x) = (
        (1.35 * reach.0).max(1.1 * slant).max(8.0 * lam),
        1.12 * half.max(reach.1) + 1.5 * lam,
    );
    // fill the view, within reason
    let (z0, x0) = (z, x);
    z = z.max((2.0 * x * aspect).min(1.7 * z));
    x = x.max((0.5 * z / aspect).min(1.7 * x));
    let cells = |z: f64, x: f64| 2.0 * z * x / (finest * finest);
    let area = cap / (COARSE * COARSE);
    let mut limited = false;
    if cells(z, x) > area {
        // shortest side for a given other
        let fit = |other: f64| area * finest * finest / (2.0 * other);
        // first give up the extra room
        x = fit(z).clamp(x0, x);
        z = fit(x).clamp(z0, z);
        // then depth beyond the target
        let least = (1.12 * reach.0).max(1.05 * slant);
        z = fit(x).clamp(least.min(z), z);
        if cells(z, x) > area {
            let k = (area / cells(z, x)).sqrt();
            (z, x) = (k * z, k * x);
        }
        limited = z < 1.02 * reach.0 || x < half || x < reach.1;
    }
    let per_lambda = (cosy / cells(z, x)).sqrt().clamp(COARSE, FINE);
    Plan {
        z,
        x,
        per_lambda,
        dx: finest / per_lambda,
        reach,
        limited,
    }
}

/// Everything heard after one shot.
#[derive(Clone, Debug, Default)]
struct Trace {
    /// Time of the first sample.
    first: f64,
    start: f64,
    dt: f64,
    aim: Aim,
    /// Samples × columns.
    raw: Vec<f32>,
    /// Matched filter, every other sample.
    probe: Vec<C64>,
    /// Pulse speed on this grid, m/s.
    speed: f64,
    /// No clean echoes before this.
    blind: f64,
    listen: Option<usize>,
    /// Chosen signal, aligned on the target.
    sum: Vec<f32>,
    /// Echo strength per filter position.
    level: Vec<f32>,
}

/// Samples between filter positions.
const STRIDE: usize = 2;

impl Trace {
    /// Nothing heard yet of the pulse that `aim` sends at `start`.
    fn new(pulse: Pulse, start: f64, aim: &Aim, cols: &[Column], grid: &Fdtd, freq: f64) -> Self {
        let len = pulse.length(freq);
        let (c, dt) = (grid.c0, grid.dt);
        let mut probe = Vec::new();
        if len.is_finite() {
            let step = STRIDE as f64 * dt;
            probe = (0..(len / step) as usize + 1)
                .map(|m| {
                    let t = (m as f64 + 0.5) * step;
                    pulse.envelope(freq, t) * C64::from_polar(1.0, TAU * freq * t)
                })
                .collect();
        }
        // last direct sound between elements
        let mut late = 0.0f64;
        for (n, d) in aim.delay.iter().enumerate() {
            for (m, s) in aim.shift.iter().enumerate() {
                late = late.max(d + (cols[n].x - cols[m].x).abs() / c - s);
            }
        }
        Self {
            first: grid.t + dt,
            start,
            dt,
            aim: aim.clone(),
            probe,
            // undo the grid's known lag
            speed: c * grid.pulse_speed(freq, aim.angle.abs()),
            blind: if len.is_finite() { late + len } else { 0.0 },
            ..Default::default()
        }
    }

    /// Process new samples for one listener.
    fn update(&mut self, listen: Option<usize>) {
        let n = self.aim.shift.len();
        if n == 0 {
            return;
        }
        if listen != self.listen {
            self.listen = listen;
            self.sum.clear();
            self.level.clear();
        }
        let have = self.raw.len() / n;
        let heard = |m: usize, at: f64| {
            if at < 0.0 {
                return 0.0;
            }
            let i = at as usize;
            let f = (at - i as f64) as f32;
            let (a, b) = (self.raw[i * n + m], self.raw[(i + 1) * n + m]);
            a + (b - a) * f
        };
        let one = listen.filter(|m| *m < n);
        let late = match one {
            Some(_) => 0.0,
            None => self.aim.shift.iter().copied().fold(0.0, f64::max) / self.dt,
        };
        while (self.sum.len() as f64 + late + 2.0) < have as f64 {
            let k = self.sum.len() as f64;
            let v = match one {
                Some(m) => heard(m, k),
                None => {
                    let all = self.aim.shift.iter().enumerate();
                    all.map(|(m, s)| heard(m, k + s / self.dt)).sum::<f32>() / n as f32
                }
            };
            self.sum.push(v);
        }
        if self.probe.is_empty() {
            return;
        }
        let whole = 0.5 * self.probe.iter().map(|a| a.norm_sqr()).sum::<f64>();
        while self.level.len() * STRIDE + self.probe.len() * STRIDE < self.sum.len() {
            let from = self.level.len() * STRIDE;
            let hit: C64 = self
                .probe
                .iter()
                .zip(self.sum[from..].iter().step_by(STRIDE))
                .map(|(a, s)| a.conj() * *s as f64)
                .sum();
            self.level.push((hit.norm() / whole) as f32);
        }
    }

    /// Seconds after the shot started.
    fn since(&self, k: f64) -> f64 {
        self.first + k * self.dt - self.start
    }

    /// Two-way distance over two.
    fn range(&self, since: f64) -> f64 {
        0.5 * self.speed * (since - self.aim.lead)
    }

    /// Strongest echo past the blind zone.
    ///
    /// Time and strength.
    fn echo(&self) -> Option<(f64, f32)> {
        let time = |i: f64| self.since(i * STRIDE as f64);
        let from = (0..self.level.len()).find(|i| time(*i as f64) > self.blind)?;
        let (best, top) = self.level[from..]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, v)| (i + from, *v))?;
        // a rising edge is no peak
        if best == from || best + 3 > self.level.len() || top < 0.001 {
            return None;
        }
        let (l, r) = (self.level[best - 1], self.level[best + 1]);
        let bend = (0.5 * (l - r) / (l - 2.0 * top + r).min(-1e-9)) as f64;
        Some((time(best as f64 + bend.clamp(-0.5, 0.5)), top))
    }

    /// Largest value once the burst fades.
    ///
    /// `soon`: count from here at latest.
    fn loudest(&self, soon: f64) -> f32 {
        let blind = self.blind.min(soon);
        self.sum
            .iter()
            .enumerate()
            .filter(|(k, _)| self.since(*k as f64) > blind)
            .fold(0.0, |m, (_, v)| m.max(v.abs()))
    }
}

/// What forces a fresh grid.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    spec: ArraySpec,
    medium: Medium,
    finest: f64,
    quality: usize,
    board: bool,
}

struct Sim {
    grid: Fdtd,
    key: Key,
    plan: Plan,
    cols: Vec<Column>,
    /// What the numbers in the cells stand for.
    fills: Vec<Fill>,
    /// Visible rows of the grid.
    shown: Range<usize>,
    shots: Vec<Shot>,
    /// When to fire next.
    next: f64,
    aim: Aim,
    trace: Trace,
    ghost: Option<Trace>,
    /// Loudest expected, relative to p₀.
    top: f64,
    /// The aim is new and not in force yet.
    pending: bool,
    /// Obstacle colours, RGBA, top row first.
    cover: Vec<[u8; 4]>,
}

impl Sim {
    fn new(key: Key, plan: Plan, cfg: &Config) -> Self {
        let m = &cfg.medium;
        let spec = GridSpec {
            nz: (plan.z / plan.dx).ceil() as usize,
            nx: 2 * (plan.x / plan.dx).ceil() as usize,
            dx: plan.dx,
            layer_z: LAYER,
            layer_x: LAYER,
            open_back: !key.board,
        };
        let mut grid = Fdtd::new(spec, m.c(), m.rho(), m.alpha_np(cfg.spec.freq_hz));
        let fills = materials(m, cfg.spec.freq_hz);
        let fills: Vec<Fill> = fills.iter().map(|f| f.1).collect();
        grid.set_fills(&fills);
        let cols = columns(&cfg.spec);
        let strips: Vec<Strip> = cols
            .iter()
            .map(|c| Strip {
                x: c.x,
                radius: cfg.spec.radius,
                count: c.members.len() as f64,
            })
            .collect();
        grid.set_strips(&strips);
        Self {
            shown: LAYER..LAYER + spec.nx,
            grid,
            key,
            plan,
            cols,
            fills,
            shots: Vec::new(),
            next: 0.0,
            aim: Aim::default(),
            trace: Trace::default(),
            ghost: None,
            top: 1.0,
            pending: true,
            cover: Vec::new(),
        }
    }

    /// Cells computed per step.
    fn size(&self) -> usize {
        self.grid.rows * self.grid.cols
    }

    /// Seconds simulated per second of the clock.
    fn rate(&self) -> f64 {
        self.plan.z / self.grid.c0 / CROSSING
    }

    fn restart(&mut self) {
        self.grid.reset();
        self.shots.clear();
        self.next = 0.0;
        self.trace = Trace::default();
        self.ghost = None;
    }

    /// Loudest steady value on the beam.
    fn predict(&mut self, k: f64, alpha: f64) {
        let c = self.grid.c0;
        let drive: Vec<C64> = self
            .aim
            .weight
            .iter()
            .zip(&self.aim.delay)
            .map(|(w, d)| w * C64::from_polar(1.0, -k * c * d))
            .collect();
        let (s, co) = self.aim.angle.sin_cos();
        let far = self.plan.reach.0.min(self.plan.z) / co.max(0.2);
        self.top = (4..=24)
            .map(|i| {
                let r = far * i as f64 / 20.0;
                self.grid.steady(&drive, k, alpha, r * co, r * s).norm()
            })
            .fold(0.5, f64::max);
    }

    fn fire(&mut self, pulse: Pulse, period: f64) {
        let freq = self.key.spec.freq_hz;
        let start = self.next;
        self.next += period;
        let steady = pulse == Pulse::Cw;
        // continuous: only the record restarts
        if self.shots.is_empty() || !steady {
            let turn = C64::from_polar(1.0, if steady { TAU * freq * start } else { 0.0 });
            self.shots.push(Shot {
                start,
                stop: f64::INFINITY,
                pulse,
                delay: self.aim.delay.clone(),
                weight: self.aim.weight.iter().map(|w| w * turn).collect(),
            });
        }
        let new = Trace::new(pulse, start, &self.aim, &self.cols, &self.grid, freq);
        let mut old = std::mem::replace(&mut self.trace, new);
        if !old.sum.is_empty() {
            old.raw = Vec::new();
            self.ghost = Some(old);
        }
    }

    /// Blend a tone into the new law; false while the last change goes on.
    fn retune(&mut self) -> bool {
        let freq = self.key.spec.freq_hz;
        let t = self.grid.t;
        let Some(last) = self.shots.last_mut() else {
            return true;
        };
        if t < last.start + 2.0 / freq {
            return false;
        }
        last.stop = t;
        let turn = C64::from_polar(1.0, TAU * freq * t);
        let late = self.aim.delay.iter().zip(&self.aim.weight);
        let weight = late
            .map(|(d, w)| w * turn * C64::from_polar(1.0, -TAU * freq * d))
            .collect();
        self.shots.push(Shot {
            start: t,
            stop: f64::INFINITY,
            pulse: Pulse::Cw,
            delay: vec![0.0; self.cols.len()],
            weight,
        });
        true
    }

    fn advance(&mut self, mut steps: usize, pulse: Pulse, period: f64) {
        let freq = self.key.spec.freq_hz;
        while steps > 0 {
            let (t, dt) = (self.grid.t, self.grid.dt);
            if t + 0.5 * dt >= self.next {
                self.fire(pulse, period);
            }
            let left = ((self.next - t) / dt).ceil().max(1.0);
            let n = (steps as f64).min(left) as usize;
            let shots = &self.shots;
            let heard = self.grid.run(n, |t, out| {
                out.fill(0.0);
                for s in shots {
                    s.play(freq, t, out);
                }
            });
            self.trace.raw.extend_from_slice(heard);
            steps -= n;
            let t = self.grid.t;
            self.shots.retain(|s| s.end(freq) > t);
        }
    }

    /// Strip velocities at this instant.
    fn drive_now(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.cols.len()];
        for s in &self.shots {
            s.play(self.key.spec.freq_hz, self.grid.t, &mut out);
        }
        out
    }

    /// Recolour obstacles in some grid rows.
    fn paint_cover(&mut self, rows: Range<usize>, pal: &Palette) {
        let g = &self.grid;
        let (w, h) = (g.spec.nz, g.spec.nx);
        self.cover.resize(w * h, [0; 4]);
        let cells = g.cells();
        let id = |j: usize, i: usize| cells[j * g.cols + i];
        let line = mix(pal.bg, pal.ink, 0.85);
        let from = rows.start.max(self.shown.start);
        for j in from..rows.end.min(self.shown.end) {
            let row = self.shown.end - 1 - j;
            let out = &mut self.cover[row * w..][..w];
            for (col, out) in out.iter_mut().enumerate() {
                let i = g.left + col;
                let me = id(j, i);
                if me == 0 {
                    *out = [0; 4];
                    continue;
                }
                let edge = id(j - 1, i) != me
                    || id(j + 1, i) != me
                    || id(j, i + 1) != me
                    || (i > 0 && id(j, i - 1) != me);
                let stripe = (i + j) % 7 < 2;
                let (c, a) = match self.fills.get(me as usize) {
                    Some(Fill::Rigid) | None if edge => (line, 255),
                    Some(Fill::Rigid) | None => {
                        (mix(pal.bg, pal.ink, if stripe { 0.42 } else { 0.27 }), 255)
                    }
                    Some(Fill::Soft) if edge => (pal.bwd, 255),
                    Some(Fill::Soft) => (mix(pal.bg, pal.bwd, 0.15), 255),
                    // absorber: same speed, lossy
                    Some(Fill::Matter { .. }) if me == 2 => {
                        let dots = i % 5 < 2 && j % 5 < 2;
                        let a = match (edge, dots) {
                            (true, _) => 230,
                            (_, true) => 170,
                            _ => 60,
                        };
                        (mix(pal.bg, pal.ink, 0.5), a)
                    }
                    Some(Fill::Matter { .. }) => (pal.fwd, if edge { 235 } else { 46 }),
                };
                *out = [c.r(), c.g(), c.b(), a];
            }
        }
    }
}

/// Paint of this material erases.
const NOTHING: &str = "none";

/// One dab of paint.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dab {
    shape: Shape,
    /// Name of its material: numbers mean others in another medium.
    of: &'static str,
}

/// An automatic obstacle whose target was moved away by hand.
#[derive(Clone, Copy, Debug)]
struct Left {
    /// The array it holds for.
    spec: ArraySpec,
    medium: Medium,
    at: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Look,
    Draw,
    Erase,
}

const WAVE_STEPS: usize = 512;
const GLOW_STEPS: usize = 64;

/// Colour tables for one theme.
#[derive(Default)]
struct Tables {
    made: Option<u64>,
    /// Glow rows of wave colours.
    wave: Vec<Color32>,
    level: Vec<Color32>,
    db: Vec<Color32>,
}

impl Tables {
    /// True when the colours changed.
    fn update(&mut self, pal: &Palette) -> bool {
        if self.made == Some(pal.key()) {
            return false;
        }
        self.made = Some(pal.key());
        let white = if pal.dark {
            Color32::from_rgb(255, 250, 235)
        } else {
            Color32::from_rgb(24, 20, 40)
        };
        let glow = mix(pal.e, pal.bwd, 0.6);
        // silence is the page, no middle entry
        let still = if pal.look.restyled() {
            1.5 / WAVE_STEPS as f32
        } else {
            0.0
        };
        self.wave = (0..GLOW_STEPS * WAVE_STEPS)
            .map(|n| {
                let g = (n / WAVE_STEPS) as f32 / (GLOW_STEPS - 1) as f32;
                let v = 2.0 * (n % WAVE_STEPS) as f32 / (WAVE_STEPS - 1) as f32 - 1.0;
                let base = mix(pal.bg, glow, 0.7 * g.powf(0.85));
                // weak echoes stay visible
                let m = (2.2 * (v.abs() - still).max(0.0)).tanh().powf(0.58);
                let c = mix(base, if v < 0.0 { pal.e } else { pal.h }, m);
                mix(c, white, 0.55 * ((m - 0.8) / 0.2).clamp(0.0, 1.0))
            })
            .collect();
        let ramp = |t: f32| mix(pal.bg, pal.level(t), (6.0 * t).min(1.0));
        self.level = (0..256).map(|i| ramp(i as f32 / 255.0)).collect();
        self.db = (0..256)
            .map(|i| ramp(1.0 - 20.0 * unlog(i).log10().abs() / DB_RANGE))
            .collect();
        true
    }
}

/// Value ≤ 1 for a log index.
fn unlog(i: usize) -> f32 {
    f32::from_bits(((127 << 4) - i as u32) << 19)
}

/// Sixteenths of an octave below one.
fn log_index(v: f32) -> usize {
    ((127i32 << 4) - (v.max(1e-9).to_bits() >> 19) as i32).clamp(0, 255) as usize
}

pub struct PulseView {
    pub(crate) quantity: Quantity,
    pub(crate) signal: Signal,
    cycles: f64,
    /// Chirp span over carrier.
    sweep: f64,
    /// Transducer quality factor.
    q: f64,
    /// True delays, else wrapped phases.
    true_delay: bool,
    /// Rigid board, else absorbing.
    board: bool,
    gain: f32,
    /// Peak-hold time in crossings.
    hold: f64,
    /// Time between shots, two-way trips.
    every: Option<f64>,
    /// Name in the material list.
    material: &'static str,
    /// Column listened to; none: all.
    listen: Option<usize>,
    /// The map alone, no echo trace.
    solo: bool,
    obstacle: Option<Obstacle>,
    turn: f64,
    /// Where the obstacle was put, z and x; none: at the target.
    placed: Option<(f64, f64)>,
    /// Its place in the settings is another than before.
    moved: bool,
    left: Option<Left>,
    dabs: Vec<Dab>,
    /// No more dabs would fit in a file.
    full: bool,
    tool: Tool,
    /// Brush radius, wavelengths.
    brush: f64,
    quality: usize,
    /// What went with the last medium.
    note: Option<String>,
    told: bool,
    /// Achieved share of the asked speed.
    pace: f64,
    /// Width over height of the map when last drawn.
    aspect: f64,
    y_top: f32,
    run: Run,
}

/// The simulation going on and what it has shown.
#[derive(Default)]
struct Run {
    sim: Option<Sim>,
    /// Simulated seconds a frozen view starts at.
    start: Option<f64>,
    tables: Tables,
    texture: Option<TextureHandle>,
    /// Set-up of the last frame, unless settings came in between.
    seen: Option<(ArraySpec, Medium, Law)>,
    /// Array and medium that paint and receiver were checked for.
    suited: Option<(ArraySpec, Medium)>,
    /// Where the obstacle is on the grid.
    stands: Option<(f64, f64)>,
    /// Obstacles need drawing afresh.
    stale: bool,
    restart: bool,
    /// Steps asked for by hand.
    single: usize,
    last_t: Option<f64>,
    /// Simulated seconds still to run.
    owed: f64,
    catching_up: bool,
    /// Measured slow motion, natural log.
    slow: f64,
    /// Last pointer position while painting.
    stroke_at: Option<(f64, f64)>,
    /// Step and look that the texture shows.
    painted: Option<(u64, u64)>,
    /// Bumped when colours must change.
    look: u64,
    geometry_gen: u64,
}

impl Run {
    /// Whether to begin again, and the simulated seconds from there to clock time `t`.
    fn to_go(&self, t: f64) -> (bool, f64) {
        let Some(sim) = &self.sim else {
            return (false, 0.0);
        };
        match (self.last_t, self.start) {
            (Some(last), _) if last <= t && sim.grid.t > 0.0 => {
                (false, self.owed + (t - last) * sim.rate())
            }
            (None, Some(start)) => (true, start),
            _ => (true, t * sim.rate()),
        }
    }
}

impl Default for PulseView {
    fn default() -> Self {
        Self {
            quantity: Quantity::Trail,
            signal: Signal::Burst,
            cycles: 4.0,
            sweep: 0.3,
            q: 12.0,
            true_delay: true,
            board: true,
            gain: 1.0,
            hold: 2.5,
            every: None,
            material: "rigid",
            listen: None,
            solo: false,
            obstacle: Some(Obstacle::Cylinder),
            turn: 0.0,
            placed: None,
            moved: false,
            left: None,
            dabs: Vec::new(),
            full: false,
            tool: Tool::Look,
            brush: 0.8,
            quality: 1,
            note: None,
            told: true,
            pace: 1.0,
            aspect: 1.4,
            y_top: 0.05,
            run: Run::default(),
        }
    }
}

/// Name of a material as typed: `co2`.
fn typed(name: &str) -> String {
    name.to_lowercase().replace('₂', "2")
}

/// The material of this name; the background is none.
fn number_of(list: &[(&'static str, Fill)], name: &str) -> Option<usize> {
    let known = |m: &(&'static str, Fill)| typed(m.0) == typed(name);
    list.iter().skip(1).position(known).map(|i| i + 1)
}

/// Where the law aims in the slice: at a point, or at an angle.
fn aimed(law: &Law) -> (Option<[f64; 2]>, f64) {
    let angle = match flat_law(*law) {
        Law::Steer { theta, .. } => theta,
        _ => 0.0,
    };
    (law.target().map(|t| [t[0], t[2]]), angle)
}

/// Dabs as `[x, z, radius, material]`, with the names of this medium.
struct Paint(Vec<&'static str>);

impl Paint {
    /// A material that this medium does not go with.
    const STRANGE: &'static str = "";

    fn new(cfg: &Config) -> Self {
        let list = materials(&cfg.medium, cfg.spec.freq_hz);
        let names = list.iter().skip(1).map(|m| m.0);
        Self(std::iter::once(NOTHING).chain(names).collect())
    }

    fn knows(&self, d: &Dab) -> bool {
        self.0.contains(&d.of)
    }

    fn list(&self) -> String {
        let names: Vec<String> = self.0.iter().map(|n| typed(n)).collect();
        names.join(", ")
    }
}

impl Rule<Dab> for Paint {
    fn write(&self, d: &Dab) -> Value {
        let (Shape::Disc { z, x, r } | Shape::Bar { z, x, hz: r, .. }) = d.shape;
        let at = |v: f64| Num(ASIDE, "").write(&v);
        let radius = Num(RADIUS, "").write(&r);
        Value::Array(vec![at(x), at(z), radius, typed(d.of).into()])
    }

    fn read(&self, given: &Value) -> Option<Dab> {
        let [x, z, r, of] = given.as_array()?.as_slice() else {
            return None;
        };
        let at = |v: &Value| Num(ASIDE, "").read(v);
        let of = match of {
            Value::String(name) => self.0.iter().find(|n| typed(n) == typed(name)),
            // files once held the number
            of => self.0.get(Num(0..=254_usize, "").read(of)?),
        };
        let shape = Shape::Disc {
            z: at(z)?,
            x: at(x)?,
            r: Num(RADIUS, "").read(r)?,
        };
        let of = of.copied().unwrap_or(Self::STRANGE);
        Some(Dab { shape, of })
    }

    fn allowed(&self) -> String {
        let (far, names) = (RADIUS.end(), self.list());
        format!("[x, z, radius up to {far} m, material], with a material of {names}")
    }
}

impl PulseView {
    /// For an obstacle whose material this medium does not have.
    fn other_material(&self, list: &[(&'static str, Fill)]) -> &'static str {
        // a layer must let sound in
        let i = if self.obstacle == Some(Obstacle::Layer) {
            3
        } else {
            1
        };
        list.get(i).or(list.last()).map_or("rigid", |m| m.0)
    }

    fn material_named(&self, cfg: &Config, s: &mut Fields) -> &'static str {
        let list = materials(&cfg.medium, cfg.spec.freq_hz);
        let other = self.other_material(&list);
        let known = |name: &str| number_of(&list, name).map(|i| list[i].0);
        let now = known(self.material).unwrap_or(other);
        let word = s.get("obstacle_material", typed(now), Text(40));
        known(&word).unwrap_or_else(|| {
            // the medium before had others
            if s.is_new("obstacle_material") {
                let names: Vec<String> = list.iter().skip(1).map(|m| typed(m.0)).collect();
                let e = format!("must be one of {}; got \"{word}\"", names.join(", "));
                s.refuse("obstacle_material", &e);
            }
            other
        })
    }

    /// Paint for this medium.
    fn painted_by_hand(&self, cfg: &Config, s: &mut Fields) -> Vec<Dab> {
        // the medium before had other materials
        let rule = Paint::new(cfg);
        let mut dabs = self.dabs.clone();
        dabs.retain(|d| rule.knows(d));
        let mut dabs = s.get("paint", dabs, List(Paint::new(cfg), DABS));
        if s.is_new("paint") && dabs.iter().any(|d| d.of == Paint::STRANGE) {
            let e = format!("has a material that is none of {}", rule.list());
            s.refuse("paint", &e);
        }
        dabs.retain(|d| rule.knows(d));
        dabs
    }

    /// Leave out what this array and medium do not have, and say so.
    fn suit(&mut self, cfg: &Config) {
        let now = (cfg.spec, cfg.medium);
        if self.run.suited == Some(now) {
            return;
        }
        let columns = columns(&cfg.spec).len();
        self.listen = self.listen.filter(|m| *m < columns);
        let other = |old: (ArraySpec, Medium)| old.1.name() != cfg.medium.name();
        if self.run.suited.is_none_or(other) {
            self.note = None;
        }
        self.run.suited = Some(now);
        let list = materials(&cfg.medium, cfg.spec.freq_hz);
        let known = |name: &str| name == NOTHING || number_of(&list, name).is_some();
        let (mut names, mut news) = (Vec::new(), Vec::new());
        if !known(self.material) {
            let other = self.other_material(&list);
            if self.obstacle.is_some() {
                names.push(self.material);
                news.push(format!("the obstacle is {other} now"));
            }
            self.material = other;
        }
        let before = self.dabs.len();
        for d in self.dabs.iter().filter(|d| !known(d.of)) {
            if !names.contains(&d.of) {
                names.push(d.of);
            }
        }
        self.dabs.retain(|d| known(d.of));
        match before - self.dabs.len() {
            0 => {}
            1 => news.push("1 dab of paint is gone".into()),
            n => news.push(format!("{n} dabs of paint are gone")),
        }
        if !news.is_empty() {
            let medium = cfg.medium.name();
            let (names, news) = (names.join(" or "), news.join(" and "));
            self.note = Some(format!("{medium} has no {names}: {news}."));
            (self.told, self.full, self.run.stale) = (false, false, true);
        }
    }

    /// What went with the last medium, once.
    pub fn news(&mut self) -> Option<String> {
        let told = std::mem::replace(&mut self.told, true);
        self.note.clone().filter(|_| !told)
    }

    /// Where the obstacle was when its target was moved by hand.
    fn left(&self, cfg: &Config) -> Option<(f64, f64)> {
        let left = self.left.as_ref();
        let left = left.filter(|l| l.spec == cfg.spec && l.medium == cfg.medium);
        left.map(|l| l.at)
    }

    /// Where the obstacle belongs, z and x.
    fn place(&self, cfg: &Config, plan: &Plan) -> (f64, f64) {
        let fixed = self.placed.or_else(|| self.left(cfg));
        fixed.unwrap_or_else(|| match aimed(&cfg.law) {
            (Some([x, z]), _) => (z, x),
            (None, angle) => {
                let r = 0.6 * plan.z;
                let (s, c) = angle.sin_cos();
                (r * c, r * s)
            }
        })
    }

    /// Aiming by hand in this view leaves an obstacle where it is.
    fn aim_past(&mut self, cfg: &Config) {
        let now = (cfg.spec, cfg.medium, cfg.law);
        let Some((spec, medium, law)) = self.run.seen.replace(now) else {
            return;
        };
        let automatic = self.placed.is_none() && self.left(cfg).is_none();
        let same = (spec, medium) == (cfg.spec, cfg.medium);
        if !same || !automatic || self.obstacle.is_none() || aimed(&law) == aimed(&cfg.law) {
            return;
        }
        self.left = self.run.stands.map(|at| Left { spec, medium, at });
    }

    /// Choose an obstacle and, of the materials, one that suits it.
    fn pick(&mut self, o: Option<Obstacle>, list: &[(&'static str, Fill)]) {
        let was_layer = self.obstacle == Some(Obstacle::Layer);
        self.set_obstacle(o);
        let solid = number_of(list, self.material).is_none_or(|i| i < 3);
        if o == Some(Obstacle::Layer) && solid || o.is_some() && was_layer {
            self.material = self.other_material(list);
        }
    }

    /// Replace all obstacles by this one.
    pub(crate) fn set_obstacle(&mut self, o: Option<Obstacle>) {
        self.obstacle = o;
        (self.placed, self.left, self.run.stands) = (None, None, None);
        self.turn = 0.0;
        self.dabs.clear();
        (self.note, self.full) = (None, false);
        self.run.stale = true;
        self.run.restart = true;
    }

    /// What is sent, and how: another one starts anew.
    fn sending(&self) -> (Pulse, bool, bool, Option<f64>) {
        (self.pulse(), self.true_delay, self.board, self.every)
    }

    /// What stands in the way.
    fn drawn(&self) -> (Option<Obstacle>, &str, &[Dab]) {
        (self.obstacle, self.material, &self.dabs)
    }

    fn pulse(&self) -> Pulse {
        let cycles = self.cycles;
        match self.signal {
            Signal::Continuous => Pulse::Cw,
            Signal::Burst => Pulse::Burst { cycles },
            Signal::Chirp => Pulse::Chirp {
                cycles: 2.0 * cycles,
                sweep: self.sweep,
            },
            Signal::Ringing => Pulse::Ring { cycles, q: self.q },
        }
    }

    /// Materials now in use.
    fn used(&self) -> impl Iterator<Item = &'static str> + '_ {
        let set = self.obstacle.map(|_| self.material);
        set.into_iter().chain(self.dabs.iter().map(|d| d.of))
    }

    fn key(&self, cfg: &Config) -> Key {
        let c0 = cfg.medium.c();
        let fills = materials(&cfg.medium, cfg.spec.freq_hz);
        let slowest = self
            .used()
            .filter_map(|name| match fills.get(number_of(&fills, name)?) {
                Some((_, Fill::Matter { c, .. })) => Some(*c),
                _ => None,
            })
            .fold(c0, f64::min);
        let top = match self.signal {
            Signal::Chirp => 1.0 + 0.5 * self.sweep,
            _ => 1.0,
        };
        Key {
            spec: cfg.spec,
            medium: cfg.medium,
            finest: slowest / (cfg.spec.freq_hz * top),
            quality: self.quality,
            board: self.board,
        }
    }

    /// Two-way trip to the far edge.
    fn window(&self, sim: &Sim) -> f64 {
        let own = self.pulse().length(sim.key.spec.freq_hz);
        let own = if own.is_finite() { own } else { 0.0 };
        2.0 * sim.plan.z / sim.grid.c0 + sim.aim.lead + own
    }

    /// Seconds from shot to shot; a scan does not wait for the echoes.
    fn period(&self, sim: &Sim, scan: Scan) -> f64 {
        let auto = if scan == Scan::Off { 1.0 } else { 0.22 };
        let trips = match self.signal {
            Signal::Continuous => 1.0,
            _ => self.every.unwrap_or(auto),
        };
        trips * self.window(sim)
    }

    /// Build, move or keep the grid.
    fn prepare(&mut self, ctx: &ViewCtx, aspect: f64) {
        let cfg = ctx.cfg;
        self.suit(cfg);
        self.aim_past(cfg);
        let key = self.key(cfg);
        if ctx.geometry_gen != self.run.geometry_gen {
            self.run.geometry_gen = ctx.geometry_gen;
            self.run.stale |= self.run.sim.as_ref().is_some_and(|s| s.key != key);
        }
        let extra = self.obstacle.map_or((0.0, 0.0), Obstacle::extra);
        let want = plan(cfg, key.finest, key.quality, aspect, extra);
        let painting = self.run.stroke_at.is_some();
        let keep = self.run.sim.as_ref().is_some_and(|s| {
            // a stroke in progress keeps its grid
            if painting || (s.key == key && s.plan == want) {
                return true;
            }
            let (z, x) = want.reach;
            let shape = ((want.z / want.x) / (s.plan.z / s.plan.x)).ln().abs();
            let fits = s.plan.limited || (z < 0.95 * s.plan.z && x < 0.95 * s.plan.x);
            let snug = want.z * want.x > 0.45 * s.plan.z * s.plan.x;
            let calm = ctx.interacting || shape < 0.3;
            s.key == key && fits && snug && calm && want.limited == s.plan.limited
        });
        if !keep {
            self.run.sim = Some(Sim::new(key, want, cfg));
            self.run.stale = true;
            self.run.restart = true;
        }
        let (pulse, true_delay) = (self.pulse(), self.true_delay);
        let Some(sim) = &mut self.run.sim else { return };
        let Solved { law, drive, .. } = ctx.solved;
        let new = aim(cfg, *law, drive, &sim.cols, true_delay);
        if new != sim.aim {
            sim.aim = new;
            let k = TAU / ctx.solved.wavelength;
            sim.predict(k, cfg.medium.alpha_np(cfg.spec.freq_hz));
            sim.pending = true;
        }
        if sim.pending {
            if pulse == Pulse::Cw {
                sim.pending = !sim.retune();
            } else if cfg.scan != Scan::Off {
                // the next shot will use it
                sim.pending = false;
            } else if !ctx.interacting {
                self.run.restart = true;
                sim.pending = false;
            }
        }
        if self.obstacle.is_some() {
            let plan = sim.plan;
            let at = Some(self.place(cfg, &plan));
            if self.run.stands != at {
                self.run.stands = at;
                (self.run.stale, self.run.restart) = (true, true);
            }
        }
        if self.run.stale {
            self.lay_obstacles(ctx);
        }
        if self.run.restart {
            self.run.restart = false;
            self.run.owed = 0.0;
            if let Some(s) = &mut self.run.sim {
                s.restart();
            }
            self.run.look += 1;
        }
    }

    /// Redraw every obstacle on the grid.
    fn lay_obstacles(&mut self, ctx: &ViewCtx) {
        self.run.stale = false;
        let Some(sim) = &mut self.run.sim else { return };
        sim.grid.cells_mut().fill(0);
        let list = materials(&ctx.cfg.medium, ctx.cfg.spec.freq_hz);
        if let (Some(o), Some((z0, x0))) = (self.obstacle, self.run.stands) {
            let lam = ctx.solved.wavelength;
            let id = number_of(&list, self.material).unwrap_or(1) as u8;
            for s in o.shapes(z0, x0, lam, half_width(&ctx.cfg.spec)) {
                let s = s.turned((z0, x0), self.turn);
                sim.grid.stamp(&s, id);
            }
        }
        for d in &self.dabs {
            let id = number_of(&list, d.of).unwrap_or(0) as u8;
            sim.grid.stamp(&d.shape, id);
        }
        sim.grid.refresh();
        sim.paint_cover(0..sim.grid.rows, &ctx.pal);
        self.run.look += 1;
    }

    /// Paint from the last point to here.
    fn dab(&mut self, ctx: &ViewCtx, z: f64, x: f64) {
        let r = self.brush * ctx.solved.wavelength;
        let list = materials(&ctx.cfg.medium, ctx.cfg.spec.freq_hz);
        let of = match self.tool {
            Tool::Draw => self.material,
            _ => NOTHING,
        };
        let id = number_of(&list, of).unwrap_or(0) as u8;
        let Some(sim) = &mut self.run.sim else { return };
        let from = self.run.stroke_at.unwrap_or((z, x));
        let far = (z - from.0).hypot(x - from.1);
        if self.run.stroke_at.is_some() && far < 0.25 * r {
            return;
        }
        let n = (far / (0.4 * r)).ceil().max(1.0) as usize;
        let (mut a, mut b) = (usize::MAX, 0);
        for i in 1..=n {
            self.full = self.dabs.len() >= DABS;
            if self.full {
                break;
            }
            let u = i as f64 / n as f64;
            let shape = Shape::Disc {
                z: from.0 + u * (z - from.0),
                x: from.1 + u * (x - from.1),
                r,
            };
            let rows = sim.grid.stamp(&shape, id);
            (a, b) = (a.min(rows.0), b.max(rows.1));
            self.dabs.push(Dab { shape, of });
        }
        self.run.stroke_at = Some((z, x));
        if a < b {
            sim.grid.refresh_rows(a, b);
            sim.paint_cover(a.saturating_sub(1)..b + 1, &ctx.pal);
        }
        self.run.look += 1;
    }

    /// Follow the tab's clock.
    fn follow(&mut self, ui: &Ui, ctx: &ViewCtx) {
        let set = !ctx.playing && self.run.last_t != Some(ctx.t);
        let (again, to_go) = self.run.to_go(ctx.t);
        let Some(sim) = &mut self.run.sim else { return };
        let rate = sim.rate();
        let (dt, size) = (sim.grid.dt, sim.size() as f64);
        match self.run.last_t {
            _ if set => {
                // a clock at rest shows the moment it is set to, over many frames if need be
                if again {
                    sim.restart();
                    self.run.look += 1;
                }
                self.run.owed = to_go.min(PATIENCE / size * dt);
                self.run.catching_up = true;
            }
            Some(t) if ctx.t < t => {
                sim.restart();
                self.run.look += 1;
            }
            Some(t) => self.run.owed += (ctx.t - t) * rate,
            None => {}
        }
        self.run.last_t = Some(ctx.t);
        // slow drawing leaves room for more
        let frame = ui.input(|i| i.stable_dt) as f64;
        let share = (60.0 * frame).clamp(0.7, 2.0);
        let most = if self.run.catching_up { 4.0 } else { share };
        let most = (most * WORK / size).ceil();
        let asked = (self.run.owed / dt).floor();
        let steps = asked.min(most);
        self.run.owed -= steps * dt;
        if self.run.catching_up {
            self.run.catching_up = asked > most;
            ui.ctx().request_repaint();
        } else {
            if asked > 0.0 {
                self.pace += 0.05 * (steps / asked - self.pace);
            }
            self.run.owed = self.run.owed.min(most * dt);
        }
        let steps = steps as usize + std::mem::take(&mut self.run.single);
        if ctx.playing && steps > 0 && frame > 0.0 {
            // seconds shown per second simulated
            let slow = (frame / (steps as f64 * dt)).ln();
            let mix = if self.run.slow == 0.0 { 1.0 } else { 0.03 };
            self.run.slow += mix * (slow - self.run.slow);
        }
        self.step(steps, ctx.cfg.scan);
    }

    /// Take steps, firing and listening.
    fn step(&mut self, steps: usize, scan: Scan) {
        let Some(sim) = &self.run.sim else { return };
        let period = self.period(sim, scan);
        let fade = fading(self.hold, sim.grid.dt, sim.rate());
        let (pulse, listen) = (self.pulse(), self.listen);
        let Some(sim) = &mut self.run.sim else { return };
        sim.grid.fade = fade;
        sim.advance(steps, pulse, period);
        sim.trace.update(listen);
    }

    /// All steps up to a clock at rest, which `follow` spreads over frames.
    fn reach_now(&mut self, ctx: &ViewCtx) {
        let (again, owed) = self.run.to_go(ctx.t);
        let Some(sim) = &mut self.run.sim else { return };
        let steps = (owed / sim.grid.dt).floor();
        // too long a wait for a few numbers: they stay as they are
        if steps < 1.0 || steps * sim.size() as f64 > PATIENCE {
            return;
        }
        self.run.owed = owed - steps * sim.grid.dt;
        if again {
            sim.restart();
        }
        self.step(steps as usize, ctx.cfg.scan);
        self.run.last_t = Some(ctx.t);
        self.run.look += 1;
    }

    /// Pressure that saturates the colours.
    fn scale(&self, sim: &Sim) -> f32 {
        (sim.top / self.gain as f64) as f32
    }

    /// Fields to pixels, only when changed.
    fn draw_texture(&mut self, ui: &Ui, pal: &Palette) {
        if self.run.tables.update(pal) {
            self.run.look += 1;
            if let Some(sim) = &mut self.run.sim {
                sim.paint_cover(0..sim.grid.rows, pal);
            }
        }
        let Some(sim) = &self.run.sim else { return };
        let stamp = (sim.grid.steps, self.run.look);
        if self.run.painted == Some(stamp) && self.run.texture.is_some() {
            return;
        }
        self.run.painted = Some(stamp);
        let g = &sim.grid;
        let (w, h) = (g.spec.nz, g.spec.nx);
        let inv = 1.0 / self.scale(sim);
        let mid = 0.5 * (WAVE_STEPS - 1) as f32;
        let wave = |p: f32| (mid + mid * (p * inv).clamp(-1.0, 1.0)) as usize;
        let glow_top = (GLOW_STEPS - 1) as f32;
        // a long thin grid leaves out what no texture can hold
        let most = ui.input(|i| i.max_texture_side).max(1);
        let (skip_w, skip_h) = (w.div_ceil(most), h.div_ceil(most));
        let mut pixels = Vec::with_capacity(w * h.div_ceil(skip_h));
        for row in (0..h).step_by(skip_h) {
            let from = pixels.len();
            let at = (sim.shown.end - 1 - row) * g.cols + g.left;
            let (p, m) = (&g.pressure()[at..at + w], &g.peak()[at..at + w]);
            let t = &self.run.tables;
            match self.quantity {
                Quantity::Trail => pixels.extend(p.iter().zip(m).map(|(p, m)| {
                    let glow = ((m * inv).min(1.0) * glow_top) as usize;
                    t.wave[glow * WAVE_STEPS + wave(*p)]
                })),
                Quantity::Pressure => pixels.extend(p.iter().map(|p| t.wave[wave(*p)])),
                Quantity::Peak => pixels.extend(
                    m.iter()
                        .map(|m| t.level[((m * inv).min(1.0) * 255.0) as usize]),
                ),
                Quantity::PeakDb => pixels.extend(m.iter().map(|m| t.db[log_index(m * inv)])),
            }
            let cover = &sim.cover[row * w..][..w];
            for (px, c) in pixels[from..].iter_mut().zip(cover) {
                if c[3] != 0 {
                    let a = c[3] as u32;
                    let f = |x: u8, y: u8| ((x as u32 * (255 - a) + y as u32 * a) / 255) as u8;
                    *px = Color32::from_rgb(f(px.r(), c[0]), f(px.g(), c[1]), f(px.b(), c[2]));
                }
            }
        }
        if skip_w > 1 {
            let mut i = 0..;
            pixels.retain(|_| i.next().is_some_and(|i| i % w % skip_w == 0));
        }
        let size = [w.div_ceil(skip_w), h.div_ceil(skip_h)];
        let image = ColorImage::new(size, pixels);
        match &mut self.run.texture {
            Some(t) => t.set(image, TextureOptions::LINEAR),
            None => {
                self.run.texture = Some(ui.ctx().load_texture(
                    "pulse_map",
                    image,
                    TextureOptions::LINEAR,
                ));
            }
        }
    }

    /// The field, array, axes and pointer.
    fn draw_map(&mut self, ui: &mut Ui, ctx: &ViewCtx, frame: Rect, key_above: bool) {
        let pal = ctx.pal;
        let hit = ui.allocate_rect(frame, Sense::click_and_drag());
        let Some(plan) = self.run.sim.as_ref().map(|s| s.plan) else {
            return;
        };
        let map = Map {
            frame,
            z: plan.z,
            x: plan.x,
        };
        if self.tool == Tool::Look {
            self.run.stroke_at = None;
        } else if let Some(p) = hit
            .interact_pointer_pos()
            .filter(|_| ui.input(|i| i.pointer.primary_down()))
        {
            let (z, x) = map.at(p);
            self.dab(ctx, z, x);
        } else if self.run.stroke_at.take().is_some() {
            // the grid may refine now
            ui.ctx().request_repaint();
        }
        self.draw_texture(ui, &pal);
        let Some(sim) = &self.run.sim else { return };
        let painter = ui.painter().clone();
        let clip = painter.with_clip_rect(frame.intersect(painter.clip_rect()));
        if let Some(t) = &self.run.texture {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            clip.image(t.id(), frame, uv, Color32::WHITE);
        }
        painter.rect_stroke(frame, 0.0, Stroke::new(1.0, pal.frame), StrokeKind::Outside);
        map.axes(&painter, &pal);
        self.draw_array(&painter, sim, &map, &pal);
        if !pal.look.quiet {
            self.draw_aim(&clip, ctx, sim, &map);
        }
        // time and slow motion
        let mut text = format!("t = {}", fmt::si(sim.grid.t, "s"));
        if ctx.playing && self.run.slow > 0.0 {
            // two digits: it wobbles
            let slow = self.run.slow.exp();
            let unit = 10f64.powf(slow.log10().floor() - 1.0);
            let slow = (slow / unit).round() * unit;
            text += &if slow < 1e6 {
                format!("   slowed {slow:.0}×")
            } else {
                format!("   slowed {:.1} million ×", slow / 1e6)
            };
        }
        if pal.look.quiet {
            // pictures keep the map clear
            let text = format!("t = {}", fmt::si_digits(sim.grid.t, "s", 3));
            let at = frame.left_top() + vec2(0.0, -4.0);
            let font = FontId::proportional(11.5);
            painter.text(at, Align2::LEFT_BOTTOM, text, font, pal.ink);
        } else {
            label(
                &clip,
                frame.left_top() + vec2(8.0, 6.0),
                &text,
                pal.ink,
                &pal,
            );
        }
        self.draw_scale(&painter, sim, frame, key_above, &pal);
        if let Some(p) = hit.hover_pos() {
            self.draw_pointer(&clip, ctx, sim, &map, p);
        }
        if self.full && self.tool != Tool::Look {
            let at = frame.left_bottom() + vec2(8.0, -26.0);
            let text = format!("No more paint: {DABS} dabs are all a project holds");
            label(&clip, at, &text, pal.ink, &pal);
        }
    }

    /// Elements beside the map, coloured by drive.
    fn draw_array(&self, painter: &Painter, sim: &Sim, map: &Map, pal: &Palette) {
        let left = map.frame.left();
        let edge = pos2(left - 2.0, map.frame.top())..=pos2(left - 2.0, map.frame.bottom());
        if self.board {
            painter.line_segment([*edge.start(), *edge.end()], Stroke::new(2.0, pal.frame));
        }
        let half = map.length(sim.key.spec.radius).max(1.2);
        for ((c, v), w) in sim.cols.iter().zip(sim.drive_now()).zip(&sim.aim.weight) {
            if c.x.abs() > map.x {
                continue;
            }
            let y = map.pos(0.0, c.x).y;
            let r = Rect::from_x_y_ranges(left - 13.0..=left - 4.0, y - half..=y + half);
            if w.norm() < 1e-6 {
                painter.rect_stroke(r, 1.0, Stroke::new(1.0, pal.weak), StrokeKind::Inside);
                painter.line_segment([r.left_top(), r.right_bottom()], Stroke::new(1.0, pal.weak));
                continue;
            }
            let hue = if v < 0.0 { pal.e } else { pal.h };
            let c = mix(mix(pal.bg, pal.ink, 0.3), hue, v.abs().min(1.0).sqrt());
            painter.rect_filled(r, 1.5, c);
        }
    }

    /// Target, beam axis, detected echo.
    fn draw_aim(&self, clip: &Painter, ctx: &ViewCtx, sim: &Sim, map: &Map) {
        let pal = ctx.pal;
        let ring = |p: Pos2| {
            // halo keeps it visible on any colour
            for (w, hue) in [(4.0, Palette::fade(pal.bg, 0.7)), (1.5, pal.mark)] {
                clip.circle_stroke(p, 6.0, Stroke::new(w, hue));
                for d in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
                    for s in [-1.0, 1.0] {
                        clip.line_segment([p + s * 4.0 * d, p + s * 10.0 * d], (w, hue));
                    }
                }
            }
        };
        match flat_law(ctx.solved.law) {
            Law::Steer { theta, .. } => {
                let end = map.pos(2.0 * map.z * theta.cos(), 2.0 * map.z * theta.sin());
                let line = [map.pos(0.0, 0.0), end];
                let faint = Stroke::new(1.0, Palette::fade(pal.mark, 0.6));
                clip.extend(Mark::dashed_line(&line, faint, 6.0, 6.0));
            }
            Law::TwoFoci { a, b } => {
                ring(map.pos(a[2], a[0]));
                ring(map.pos(b[2], b[0]));
            }
            law => {
                if let Some(t) = law.target() {
                    ring(map.pos(t[2], t[0]));
                }
            }
        }
        if let Some((t, _)) = self.echo(sim) {
            let r = sim.trace.range(t);
            // arc of equal range across the beam
            let arc: Vec<Pos2> = (-12..=12)
                .map(|i| {
                    let a = sim.trace.aim.angle + 0.02 * i as f64;
                    map.pos(r * a.cos(), r * a.sin())
                })
                .collect();
            clip.line(arc, Stroke::new(2.0, pal.mark));
        }
    }

    fn echo(&self, sim: &Sim) -> Option<(f64, f32)> {
        if self.signal == Signal::Continuous {
            return None;
        }
        sim.trace.echo()
    }

    /// Colour key in the top-right corner, or above the map.
    fn draw_scale(&self, clip: &Painter, sim: &Sim, frame: Rect, above: bool, pal: &Palette) {
        let top = self.scale(sim);
        let h = 7.0;
        let (w, at) = if above {
            let w = 110f32.min(0.4 * frame.width());
            (w, pos2(frame.right() - w, frame.top() - 13.0))
        } else {
            (110.0, pos2(frame.right() - 122.0, frame.top() + 24.0))
        };
        let bar = Rect::from_min_size(at, vec2(w, h));
        if !above {
            let back = Rect::from_min_max(bar.min - vec2(34.0, 21.0), bar.max + vec2(8.0, 6.0));
            clip.rect_filled(back, 3.0, Palette::fade(pal.bg, 0.8));
        }
        let n = if above { 220 } else { 44 };
        let t = &self.run.tables;
        for i in 0..n {
            let u = (i as f32 + 0.5) / n as f32;
            let c = match self.quantity {
                Quantity::Trail | Quantity::Pressure => {
                    t.wave[(u * (WAVE_STEPS - 1) as f32) as usize]
                }
                Quantity::Peak => t.level[(u * 255.0) as usize],
                Quantity::PeakDb => t.db[log_index(10f32.powf((u - 1.0) * DB_RANGE / 20.0))],
            };
            let x = bar.left() + w * i as f32 / n as f32;
            let r = Rect::from_min_size(pos2(x, bar.top()), vec2(w / n as f32 + 0.5, h));
            clip.rect_filled(r, 0.0, c);
        }
        let top = fmt::automatic(|| fmt::sig(top as f64, 2));
        let (what, lo) = match self.quantity {
            Quantity::Trail | Quantity::Pressure => (format!("pressure  ±{top} p₀"), ""),
            Quantity::Peak => (format!("peak so far  0…{top} p₀"), ""),
            Quantity::PeakDb => (format!("peak, dB re {top} p₀"), "−40"),
        };
        let font = FontId::proportional(11.0);
        if above {
            let at = pos2(bar.left() - 6.0, bar.center().y);
            clip.text(at, Align2::RIGHT_CENTER, what, font, pal.ink);
            return;
        }
        let at = pos2(bar.right(), bar.top() - 4.0);
        clip.text(at, Align2::RIGHT_BOTTOM, what, font.clone(), pal.ink);
        let at = pos2(bar.left() - 4.0, bar.center().y);
        clip.text(at, Align2::RIGHT_CENTER, lo, font, pal.weak);
    }

    /// Values under the pointer, or the brush.
    fn draw_pointer(&self, clip: &Painter, ctx: &ViewCtx, sim: &Sim, map: &Map, p: Pos2) {
        let pal = ctx.pal;
        if self.tool != Tool::Look {
            let r = map.length(self.brush * ctx.solved.wavelength);
            let c = if self.tool == Tool::Erase {
                pal.weak
            } else {
                pal.mark
            };
            clip.circle_stroke(p, r, Stroke::new(1.5, c));
            return;
        }
        let (z, x) = map.at(p);
        let Some(i) = sim.grid.index(z, x) else {
            return;
        };
        let text = format!(
            "z {}, x {} mm   p {}   peak {} p₀",
            fmt::fixed(z * 1e3, 1),
            fmt::fixed(x * 1e3, 1),
            fmt::fixed(sim.grid.pressure()[i] as f64, 2),
            fmt::fixed(sim.grid.peak()[i] as f64, 2),
        );
        let right = p.x > map.frame.center().x;
        let at = p + if right {
            vec2(-230.0, 14.0)
        } else {
            vec2(12.0, 14.0)
        };
        let low = map.frame.bottom() - 22.0;
        label(clip, pos2(at.x, at.y.min(low)), &text, pal.ink, &pal);
    }

    /// What the elements hear, by range.
    fn draw_trace(&mut self, ui: &Ui, ctx: &ViewCtx, frame: Rect) {
        let pal = ctx.pal;
        let Some(sim) = &self.run.sim else { return };
        let c = sim.grid.c0;
        let tone = self.signal == Signal::Continuous;
        let frame = self.caption_trace(ui.painter(), frame, tone, &pal);
        // same horizontal scale as the map
        let mm = (0.0, sim.plan.z * 1e3);
        let tr = &sim.trace;
        let ghost = sim.ghost.as_ref();
        // long ringing must not clip echoes
        let soon = 1.5 * sim.plan.reach.0 / c;
        let past = ghost.map_or(0.0, |g| g.loudest(soon));
        let want = (1.25 * tr.loudest(soon).max(past)).max(0.01);
        // grow at once, shrink slowly
        self.y_top = if want > self.y_top {
            want
        } else {
            self.y_top + 0.04 * (want - self.y_top)
        };
        let top = self.y_top as f64;
        let plot = Plot::new(ui, frame, mm, (-top, top));
        plot.background();
        let range = |t: &Trace, k: usize, per: usize| 1e3 * t.range(t.since((k * per) as f64));
        if !tone && !tr.sum.is_empty() {
            let edge = 1e3 * tr.range(tr.blind);
            plot.shade(mm.0, edge.min(mm.1), Palette::fade(pal.reference, 0.16));
        }
        plot.y_axis("");
        plot.zero_line();
        let line = |t: &Trace, w: f32, hue: Color32| {
            let pts = t.sum.iter().enumerate();
            plot.line(
                pts.map(|(k, v)| (range(t, k, 1), *v as f64)),
                Stroke::new(w, hue),
            );
        };
        if let Some(g) = ghost {
            line(g, 1.0, Palette::fade(pal.weak, 0.45));
        }
        line(tr, 1.3, pal.e);
        if !tone {
            let pts = tr.level.iter().enumerate();
            plot.line(
                pts.map(|(k, v)| (range(tr, k, STRIDE), *v as f64)),
                Stroke::new(1.6, pal.h),
            );
        }
        if let Some((t, v)) = self.echo(sim) {
            let at = 1e3 * tr.range(t);
            plot.vline_dashed(at, Stroke::new(1.0, pal.mark));
            plot.dot(at, v as f64, 3.5, pal.mark);
            // time without the grid's lag
            let t = 2e-3 * at / c + tr.aim.lead;
            let text = format!("echo {} = {} mm", fmt::si(t, "s"), fmt::place(at, 4));
            let left = at > 0.62 * mm.1;
            let to = pos2(
                plot.x_px(at) + if left { -8.0 } else { 8.0 },
                frame.top() + 5.0,
            );
            let side = if left {
                Align2::RIGHT_TOP
            } else {
                Align2::LEFT_TOP
            };
            plot.boxed_text(to, side, &text, pal.mark);
        }
        let edge = 1e3 * tr.range(tr.blind);
        if !tone && plot.x_px(edge) - frame.left() > 120.0 {
            let at = frame.left_bottom() + vec2(6.0, -4.0);
            plot.boxed_text(at, Align2::LEFT_BOTTOM, "blind: own burst", pal.weak);
        }
        let trip = 2.0 * sim.plan.reach.0 / c;
        let period = self.period(sim, ctx.cfg.scan);
        if !tone && !sim.plan.limited && period < trip + tr.aim.lead {
            let at = frame.center() + vec2(0.15 * frame.width(), 0.0);
            let what = "next shot fires before echoes return";
            plot.boxed_text(at, Align2::CENTER_CENTER, what, pal.weak);
        }
        plot.border();
    }

    /// Whose trace it is, and which line is what, in one row below it or in two.
    ///
    /// Returns what that leaves of the trace.
    fn caption_trace(&self, p: &Painter, mut frame: Rect, tone: bool, pal: &Palette) -> Rect {
        let who = match self.listen {
            Some(m) => format!("heard by column {m}"),
            None => "heard by all, delayed and summed".to_owned(),
        };
        let what = if tone {
            format!("{who}, p₀")
        } else {
            format!("{who}, p₀; range = c·t/2")
        };
        let font = FontId::proportional(11.0);
        let what = p.layout_no_wrap(what, font.clone(), pal.weak);
        // the names of the lines are 145 wide
        let one = tone || what.size().x + 150.0 < frame.width();
        let row = if one { 0.0 } else { 13.0 };
        frame.max.y -= row;
        let at = frame.right_bottom() + vec2(-what.size().x, 3.0 + row);
        p.galley(at, what, pal.weak);
        if !tone {
            let y = frame.bottom() + 9.5;
            let mut x = frame.left();
            for (name, hue) in [("signal", pal.e), ("matched filter", pal.h)] {
                let a = pos2(x, y);
                p.line_segment([a, a + vec2(14.0, 0.0)], Stroke::new(2.0, hue));
                let r = p.text(
                    a + vec2(18.0, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    font.clone(),
                    pal.ink,
                );
                x = r.right() + 12.0;
            }
        }
        frame
    }

    fn signal_controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let s = &mut self.signal;
            ui.selectable_value(s, Signal::Burst, "burst")
                .on_hover_text("Hann-windowed tone, ideal elements");
            ui.selectable_value(s, Signal::Ringing, "transducer")
                .on_hover_text("Plain burst; resonance rings on");
            ui.selectable_value(s, Signal::Chirp, "chirp")
                .on_hover_text("Swept tone, compressed on receive");
            ui.selectable_value(s, Signal::Continuous, "continuous");
        });
        if self.signal != Signal::Continuous {
            ui.add(plain(&mut self.cycles, CYCLES, "cycles"));
        }
        if self.signal == Signal::Chirp {
            ui.weak("twice as long, swept");
            ui.add(
                Slider::new(&mut self.sweep, SPAN)
                    .text("span / f")
                    .unit("", SPAN),
            );
        }
        if self.signal == Signal::Ringing {
            ui.add(Slider::new(&mut self.q, Q).text("Q").unit("", Q))
                .on_hover_text("Transmit only; receivers are ideal");
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.true_delay, true, "true delays")
                .on_hover_text("Each element starts late as needed");
            ui.selectable_value(&mut self.true_delay, false, "phase only")
                .on_hover_text("All start together, phases wrapped");
        });
        if self.signal != Signal::Continuous {
            let mut own = self.every.is_some();
            ui.horizontal(|ui| {
                ui.checkbox(&mut own, "set shot spacing");
                self.every = own.then(|| self.every.unwrap_or(0.5));
            });
            if let Some(e) = &mut self.every {
                ui.add(plain(e, TRIPS, "two-way trips"));
            }
        }
        ui.checkbox(&mut self.board, "board reflects")
            .on_hover_text("Rigid plane between the elements");
    }

    fn obstacle_controls(&mut self, ui: &mut Ui, cfg: &Config) {
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.obstacle.is_none(), "none")
                .clicked()
            {
                pick = Some(None);
            }
            for (o, name, tip) in Obstacle::ALL {
                let on = self.obstacle == Some(o);
                if ui.selectable_label(on, name).on_hover_text(tip).clicked() {
                    pick = Some(Some(o));
                }
            }
        });
        let list = materials(&cfg.medium, cfg.spec.freq_hz);
        if let Some(o) = pick {
            self.pick(o, &list);
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak("made of");
            for (i, (name, fill)) in list.iter().enumerate().skip(1) {
                let tip = match fill {
                    Fill::Rigid => "Any solid, seen from a gas".to_owned(),
                    Fill::Soft => "Pressure release: echo inverted".to_owned(),
                    Fill::Matter { .. } if i == 2 => "Ideal: matched and lossy".to_owned(),
                    Fill::Matter { c, rho, .. } => format!("{c:.0} m/s, {rho} kg/m³"),
                };
                let on = self.material == *name;
                if ui.selectable_label(on, *name).on_hover_text(tip).clicked() && !on {
                    self.material = name;
                    self.note = None;
                    self.run.stale |= self.obstacle.is_some();
                    self.run.restart |= self.obstacle.is_some();
                }
            }
        });
        if let Some(text) = &self.note {
            note(ui, text);
        }
        if self.obstacle.is_some() {
            let turn = Slider::new(&mut self.turn, TURN)
                .text("turn")
                .reads(degrees(TURN).shown(|v| format!("{:.0}°", v.to_degrees())));
            if ui.add(turn).changed() {
                self.run.stale = true;
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak("mouse");
            for (tool, name) in TOOLS {
                ui.selectable_value(&mut self.tool, tool, name);
            }
            if ui.button("Clear all").clicked() {
                self.set_obstacle(None);
            }
        });
        if self.tool != Tool::Look {
            ui.add(
                Slider::new(&mut self.brush, BRUSH)
                    .logarithmic(true)
                    .text("brush, λ")
                    .unit("λ", BRUSH),
            );
        }
        if self.full {
            let text = format!(
                "A project holds {DABS} dabs of paint and this one is full. \
                 Clear all, then paint with a larger brush."
            );
            warn(ui, text);
        }
    }

    /// `count`: columns that can listen.
    fn receiver_controls(&mut self, ui: &mut Ui, count: usize) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.listen.is_none(), "all, summed")
                .on_hover_text("Delays of the transmit law, reused")
                .clicked()
            {
                self.listen = None;
            }
            if ui
                .selectable_label(self.listen.is_some(), "one column")
                .clicked()
                && self.listen.is_none()
            {
                self.listen = Some(count / 2);
            }
        });
        if let Some(m) = &mut self.listen {
            let last = count.saturating_sub(1);
            *m = (*m).min(last);
            ui.add(Slider::new(m, 0..=last).text("column").unit("", 0..=last));
        }
    }
}

/// Metres to screen points and back.
struct Map {
    frame: Rect,
    z: f64,
    x: f64,
}

impl Map {
    fn pos(&self, z: f64, x: f64) -> Pos2 {
        pos2(
            self.frame.left() + self.frame.width() * (z / self.z) as f32,
            self.frame.center().y - 0.5 * self.frame.height() * (x / self.x) as f32,
        )
    }

    fn at(&self, p: Pos2) -> (f64, f64) {
        (
            ((p.x - self.frame.left()) / self.frame.width()) as f64 * self.z,
            ((self.frame.center().y - p.y) / self.frame.height()) as f64 * 2.0 * self.x,
        )
    }

    fn length(&self, m: f64) -> f32 {
        self.frame.width() * (m / self.z) as f32
    }

    /// Ticks in millimetres, clear of the array.
    fn axes(&self, painter: &Painter, pal: &Palette) {
        let font = FontId::proportional(11.0);
        let (z, x) = (self.z * 1e3, self.x * 1e3);
        let (ticks, step) = nice_ticks(0.0, z, (self.frame.width() / 90.0) as f64);
        for t in ticks {
            let p = pos2(self.pos(t / 1e3, 0.0).x, self.frame.bottom());
            painter.line_segment([p, p + vec2(0.0, 3.0)], Stroke::new(1.0, pal.frame));
            let mut text = tick_label(t, step);
            if t == 0.0 {
                text = "z, mm".into();
            }
            let to = p + vec2(0.0, 4.0);
            painter.text(to, Align2::CENTER_TOP, text, font.clone(), pal.weak);
        }
        let (ticks, step) = nice_ticks(-x, x, (self.frame.height() / 60.0) as f64);
        for t in ticks {
            let p = pos2(self.frame.left() - 18.0, self.pos(0.0, t / 1e3).y);
            // the name of the axis stands on the corner
            if p.y < self.frame.top() + 8.0 {
                continue;
            }
            let text = tick_label(t, step);
            painter.text(p, Align2::RIGHT_CENTER, text, font.clone(), pal.weak);
        }
        let p = self.frame.left_top() + vec2(-18.0, 1.0);
        painter.text(p, Align2::RIGHT_BOTTOM, "x, mm", font, pal.weak);
    }
}

/// What a step of `dt` leaves of the glow; `hold` in crossings.
fn fading(hold: f64, dt: f64, rate: f64) -> f32 {
    if hold >= FOREVER {
        return 1.0;
    }
    (-dt / (hold * CROSSING * rate)).exp() as f32
}

/// Text on a soft background patch.
fn label(clip: &Painter, at: Pos2, text: &str, ink: Color32, pal: &Palette) {
    let g = clip.layout_no_wrap(text.to_owned(), FontId::proportional(12.0), ink);
    let r = Rect::from_min_size(at, g.size()).expand2(vec2(5.0, 2.0));
    clip.rect_filled(r, 3.0, Palette::fade(pal.bg, 0.8));
    clip.galley(at, g, ink);
}

impl View for PulseView {
    fn title(&self) -> &'static str {
        "Time domain"
    }

    fn about(&self) -> &'static str {
        "Real wave solver with obstacles"
    }

    fn key(&self) -> &'static str {
        "time"
    }

    fn settings(&self, s: &mut Fields, cfg: &Config) -> Box<dyn View> {
        let shows = [
            (Quantity::Trail, "wave-glow"),
            (Quantity::Pressure, "wave"),
            (Quantity::Peak, "peak"),
            (Quantity::PeakDb, "peak-db"),
        ];
        let signals = [
            (Signal::Burst, "burst"),
            (Signal::Ringing, "transducer"),
            (Signal::Chirp, "chirp"),
            (Signal::Continuous, "continuous"),
        ];
        let obstacles = Obstacle::ALL.map(|(o, name, _)| (o, name));
        let spacing = Or("auto", Num(TRIPS, "two-way trips"));
        let place = Or("target", Each(Num(PLACE, "m")));
        let target = cfg.law.target().map(|t| (t[2], t[0]));
        let left = self.left(cfg).filter(|at| target != Some(*at));
        let placed = self.placed.or(left).map(|(z, x)| [x, z]);
        let columns = columns(&cfg.spec).len();
        let last = columns.saturating_sub(1);
        let listen = self.listen.filter(|m| *m <= last);
        let listen = s.get("receiver", listen, Or("all", Num(0..=399, "")));
        if s.is_alone("receiver") && listen.is_some_and(|m| m > last) {
            let e = format!("must be \"all\" or a column, 0 to {last}");
            s.refuse("receiver", &e);
        }
        let obstacle = s.get("obstacle", self.obstacle, Or("none", OneOf(&obstacles)));
        let mut out = Self {
            quantity: s.get("show", self.quantity, OneOf(&shows)),
            signal: s.get("signal", self.signal, OneOf(&signals)),
            cycles: s.get("cycles", self.cycles, Num(CYCLES, "")),
            sweep: s.get("chirp_span", self.sweep, Num(SPAN, "")),
            q: s.get("q", self.q, Num(Q, "")),
            true_delay: s.get("true_delays", self.true_delay, Flag),
            board: s.get("board_reflects", self.board, Flag),
            gain: s.get("brightness", self.gain, Num(GAIN, "")),
            hold: s.get("hold_crossings", self.hold, Num(HOLD, "crossings")),
            every: s.get("shot_spacing_trips", self.every, spacing),
            material: self.material_named(cfg, s),
            // older files counted from 1
            listen: listen.map(|m| m.min(last)),
            solo: s.get("map_only", self.solo, Flag),
            obstacle,
            turn: s.get("obstacle_turn_deg", self.turn, Degrees(TURN)),
            placed: s
                .get("obstacle_at", placed, place)
                .map(|[x, z]: [f64; 2]| (z, x)),
            moved: s.is_new("obstacle_at"),
            dabs: self.painted_by_hand(cfg, s),
            tool: s.get("mouse", self.tool, OneOf(&TOOLS)),
            brush: s.get("brush_wl", self.brush, Num(BRUSH, "wavelengths")),
            quality: s.get("grid", self.quality, OneOf(&GRIDS)),
            ..Self::default()
        };
        if s.is_alone("obstacle") {
            let was_layer = s.was_word("obstacle") == Some("layer");
            out.obstacle = was_layer.then_some(Obstacle::Layer);
            out.pick(obstacle, &materials(&cfg.medium, cfg.spec.freq_hz));
        }
        Box::new(out)
    }

    fn succeed(&mut self, old: &mut dyn View) {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else {
            return;
        };
        if !self.moved && self.obstacle == old.obstacle {
            // a place that nobody chose is still none
            (self.placed, self.left) = (old.placed, old.left);
        }
        let redrawn = self.drawn() != old.drawn();
        let resent = self.sending() != old.sending();
        if (self.obstacle, self.material) == (old.obstacle, old.material) {
            (self.note, self.told) = (old.note.take(), old.told);
        }
        self.full = old.full && self.dabs.len() >= DABS;
        (self.pace, self.aspect, self.y_top) = (old.pace, old.aspect, old.y_top);
        self.run = std::mem::take(&mut old.run);
        self.run.stale |= redrawn || self.turn != old.turn;
        self.run.restart |= redrawn || resent;
        (self.run.seen, self.run.stroke_at) = (None, None);
        self.run.look += 1;
    }

    fn settle(&mut self, cfg: &Config) {
        self.suit(cfg);
        // whatever moves the target now is no hand in this view
        self.run.seen = None;
    }

    fn work_out(&mut self, ctx: &ViewCtx) {
        self.prepare(ctx, self.aspect);
        // a clock at rest shows one moment, and the numbers are of that moment
        if !ctx.playing {
            self.reach_now(ctx);
        }
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &ViewCtx) {
        ui.horizontal(|ui| {
            if ui.button("Restart").clicked() {
                self.run.restart = true;
            }
            let tip = "One solver step; pause first";
            if ui.button("Step").on_hover_text(tip).clicked() {
                self.run.single = 1;
                ui.ctx().request_repaint();
            }
            let tip = "Ten solver steps";
            if ui.button("Step 10").on_hover_text(tip).clicked() {
                self.run.single = 10;
                ui.ctx().request_repaint();
            }
        });
        ui.checkbox(&mut self.solo, "Map only");
        let look = (self.quantity, self.gain);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.quantity, Quantity::Trail, "wave + glow")
                .on_hover_text("Pressure over the fading peak");
            ui.selectable_value(&mut self.quantity, Quantity::Pressure, "wave");
            ui.selectable_value(&mut self.quantity, Quantity::Peak, "peak")
                .on_hover_text("Largest |p| so far: the beam");
            ui.selectable_value(&mut self.quantity, Quantity::PeakDb, "peak, dB");
        });
        ui.add(
            Slider::new(&mut self.gain, GAIN)
                .logarithmic(true)
                .text("brightness")
                .unit("", GAIN),
        );
        if look != (self.quantity, self.gain) {
            self.run.look += 1;
        }
        ui.add(
            Slider::new(&mut self.hold, HOLD)
                .logarithmic(true)
                .text("hold, crossings")
                .reads(
                    Reads::new("crossings", HOLD)
                        .word("forever", FOREVER)
                        .shown(|v| match v >= FOREVER {
                            true => "forever".into(),
                            false => format!("{v:.1}"),
                        }),
                ),
        );

        ui.separator();
        ui.strong("Signal");
        let before = self.sending();
        self.signal_controls(ui);
        self.run.restart |= before != self.sending();
        ui.separator();
        ui.strong("Obstacles");
        self.obstacle_controls(ui, ctx.cfg);
        ui.separator();
        ui.strong("Receiver");
        self.receiver_controls(ui, columns(&ctx.cfg.spec).len());
        ui.horizontal(|ui| {
            ui.weak("grid");
            for (i, name) in GRIDS {
                ui.selectable_value(&mut self.quality, i, name);
            }
        });
    }

    fn show(&mut self, ui: &mut Ui, ctx: &ViewCtx) {
        let area = ui.available_rect_before_wrap();
        // room for tick labels and the array
        let (left, right, mut head, foot) = (58.0, 12.0, 20.0, 22.0);
        let quiet = ctx.pal.look.quiet;
        // on a narrow map the colour key would cover the time and the target
        let narrow = area.width() < 400.0;
        if narrow && !quiet {
            head += 18.0;
        }
        // the map alone keeps its axis room
        let trace_h = if self.solo {
            -foot
        } else {
            (0.24 * area.height()).clamp(70.0, 170.0)
        };
        let room = Rect::from_min_max(
            pos2(area.left() + left, area.top() + head),
            pos2(area.right() - right, area.bottom() - trace_h - 2.0 * foot),
        );
        if room.width() < 60.0 || room.height() < 60.0 {
            return;
        }
        let aspect = (room.width() / room.height()) as f64;
        self.aspect = aspect.clamp(0.6, 2.6);
        self.prepare(ctx, self.aspect);
        self.follow(ui, ctx);
        let Some(plan) = self.run.sim.as_ref().map(|s| s.plan) else {
            return;
        };
        let scale = (room.width() / plan.z as f32).min(room.height() / (2.0 * plan.x) as f32);
        let size = vec2(plan.z as f32, 2.0 * plan.x as f32) * scale;
        let spare = room.width() - size.x;
        let frame = Rect::from_min_size(room.min + vec2(0.5 * spare, 0.0), size);
        // one line of honesty above
        let mut note = "2-D slice: elements act as long strips, p falls as 1/√r".to_owned();
        let mut hue = ctx.pal.weak;
        if plan.limited {
            let lam = ctx.solved.wavelength;
            note = format!(
                "Grid limited to {:.0} × {:.0} λ: target or array cut off",
                plan.z / lam,
                2.0 * plan.x / lam
            );
            hue = ctx.pal.h;
        }
        if matches!(ctx.cfg.medium, Medium::Steel | Medium::Aluminium) {
            note += "; longitudinal waves only";
        }
        let at = pos2(frame.right(), area.top() + 16.0);
        let font = FontId::proportional(11.0);
        if !quiet || plan.limited {
            ui.painter().text(at, Align2::RIGHT_BOTTOM, note, font, hue);
        }
        self.draw_map(ui, ctx, frame, quiet || narrow);
        if self.solo {
            return;
        }
        let y = frame.bottom() + foot;
        let trace = Rect::from_min_max(
            pos2(frame.left(), y),
            pos2(frame.right(), (area.bottom() - foot + 2.0).min(y + 340.0)),
        );
        self.draw_trace(ui, ctx, trace);
    }

    fn readout(&self, ctx: &ViewCtx) -> Vec<(String, String)> {
        let Some(sim) = &self.run.sim else {
            return Vec::new();
        };
        let g = &sim.grid;
        let c = g.c0;
        let spec = &ctx.cfg.spec;
        let k = TAU / ctx.solved.wavelength;
        // piston: p at 1 m is p₀·ka²/2
        let face = 2.0 * spec.source_pa_m / (k * spec.radius * spec.radius);
        let mut rows = vec![
            ("Face pressure p₀ = ρc·v".into(), fmt::si(face, "Pa")),
            (
                "Grid".into(),
                format!(
                    "{} × {}, {:.0} per λ",
                    g.spec.nz, g.spec.nx, sim.plan.per_lambda
                ),
            ),
            ("Time step".into(), fmt::si(g.dt, "s")),
            (
                "Loudest expected".into(),
                format!("{} p₀", fmt::sig(sim.top, 3)),
            ),
        ];
        if !ctx.playing && g.t > 0.0 {
            rows.push(("At the moment t".into(), fmt::si(g.t, "s")));
        }
        if let Some(t) = flat_law(ctx.solved.law).target() {
            // loudest within λ/3: targets may be solid
            let near = ctx.solved.wavelength / 3.0;
            let spots = (0..49).map(|n| ((n % 7) as f64 / 3.0 - 1.0, (n / 7) as f64 / 3.0 - 1.0));
            let v = spots
                .filter_map(|(a, b)| g.index(t[2] + a * near, t[0] + b * near))
                .fold(0.0, |m: f32, i| m.max(g.peak()[i])) as f64;
            if v > 1e-4 {
                rows.push(("Peak at target".into(), format!("{} p₀", fmt::sig(v, 3))));
            }
        }
        if self.signal != Signal::Continuous {
            let period = self.period(sim, ctx.cfg.scan);
            rows.push((
                "Shots every".into(),
                format!("{} ({})", fmt::si(period, "s"), fmt::si(1.0 / period, "Hz")),
            ));
            // known once the first shot is fired
            let blind = match sim.trace.blind > 0.0 {
                true => fmt::metres(sim.trace.range(sim.trace.blind).max(0.0)),
                false => "–".into(),
            };
            rows.push(("Blind to".into(), blind));
            let res = 0.5 * c * self.pulse().length(spec.freq_hz);
            rows.push(("Burst length c·T/2".into(), fmt::metres(res)));
            let echo = match self.echo(sim) {
                Some((t, v)) => format!(
                    "{}, {} p₀",
                    fmt::metres(sim.trace.range(t)),
                    fmt::sig(v as f64, 2)
                ),
                None => "–".into(),
            };
            rows.push(("Strongest echo".into(), echo));
        }
        if self.pace < 0.9 {
            rows.push((
                "Speed reached".into(),
                fmt::percent(self.pace.clamp(0.0, 1.0)),
            ));
        }
        rows
    }

    fn set(&mut self, key: &str, value: &str) {
        match (key, num(value), on(value)) {
            ("show", ..) => {
                self.quantity = match value {
                    "trail" => Quantity::Trail,
                    "wave" => Quantity::Pressure,
                    "peak" => Quantity::Peak,
                    "db" => Quantity::PeakDb,
                    _ => self.quantity,
                }
            }
            ("pane", ..) => self.solo = value == "map",
            // microseconds after the shot
            ("at", Some(v), _) if v >= 0.0 => self.run.start = Some(v * 1e-6),
            ("gain", Some(v), _) => self.gain = (v as f32).clamp(*GAIN.start(), *GAIN.end()),
            ("hold", Some(v), _) => self.hold = within(HOLD, v),
            ("cycles", Some(v), _) => self.cycles = within(CYCLES, v),
            ("board", _, Some(v)) => self.board = v,
            ("grid", ..) => {
                self.quality = GRIDS.iter().find(|g| g.1 == value).map_or(1, |g| g.0);
            }
            ("obstacle", ..) => {
                let found = Obstacle::ALL.iter().find(|o| o.1.contains(value));
                self.set_obstacle(found.map(|o| o.0).filter(|_| value != "none"));
            }
            _ => {}
        }
        self.run.look += 1;
        self.run.restart = true;
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::Setup;
    use crate::views::tests::{collisions, words};
    use sonic_core::Layout;

    fn medical() -> Config {
        Config {
            spec: ArraySpec {
                layout: Layout::Line { n: 64 },
                pitch: 0.2567e-3,
                radius: 0.12e-3,
                freq_hz: 3.0e6,
                source_pa_m: 50.0,
            },
            medium: Medium::Tissue,
            law: Law::Focus {
                at: [0.0, 0.0, 0.03],
            },
            ..Default::default()
        }
    }

    /// Run one shot at an obstacle.
    fn shoot(v: &PulseView, cfg: &Config, scene: &[(Shape, u8)], trips: f64) -> Sim {
        shoot_beside(v, cfg, scene, (0.0, 0.0), trips)
    }

    /// Same, with room beside the target.
    fn shoot_beside(
        v: &PulseView,
        cfg: &Config,
        scene: &[(Shape, u8)],
        extra: (f64, f64),
        trips: f64,
    ) -> Sim {
        let mut s = Setup::default();
        s.cfg = cfg.clone();
        let solved = s.solve();
        let key = v.key(cfg);
        let p = plan(cfg, key.finest, key.quality, 1.2, extra);
        let mut sim = Sim::new(key, p, cfg);
        sim.aim = aim(cfg, solved.law, &solved.drive, &sim.cols, v.true_delay);
        for (shape, id) in scene {
            sim.grid.stamp(shape, *id);
        }
        sim.grid.refresh();
        let steps = trips * 2.0 * p.z / sim.grid.c0 / sim.grid.dt;
        sim.advance(steps as usize, v.pulse(), 1.0);
        sim.trace.update(v.listen);
        sim
    }

    fn front(z: f64, x: f64, r: f64) -> [(Shape, u8); 1] {
        [(Shape::Disc { z: z + r, x, r }, 1)]
    }

    #[test]
    fn echo_time_gives_the_range() {
        let cfg = Config::default();
        let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
        let mut v = PulseView {
            quality: 0,
            ..Default::default()
        };
        for signal in [Signal::Burst, Signal::Chirp] {
            for true_delay in [true, false] {
                (v.signal, v.true_delay) = (signal, true_delay);
                let sim = shoot(&v, &cfg, &front(0.1, 0.0, 1.5 * lam), 1.2);
                let (t, _) = sim.trace.echo().expect("an echo");
                let r = sim.trace.range(t);
                // equal starts smear the arrival
                let slack = if true_delay { 0.1 } else { 0.25 };
                assert!((r - 0.1).abs() < slack * lam, "{signal:?} {r}");
            }
        }
    }

    /// The echo of a rod 10 cm away, without a frame drawn.
    #[test]
    fn a_report_at_rest_is_of_the_time_that_is_set() {
        let mut s = Setup::default();
        s.cfg.spec.layout = Layout::Line { n: 8 };
        (s.clock.t, s.clock.playing) = (4.4, false);
        s.solve();
        let mut v = PulseView {
            quality: 0,
            ..Default::default()
        };
        v.set_obstacle(Some(Obstacle::Cylinder));
        let rows = |v: &mut PulseView, s: &Setup, playing: bool| {
            let ctx = ViewCtx {
                playing,
                ..s.still()
            };
            v.work_out(&ctx);
            v.readout(&ctx)
        };
        let of = |rows: &[(String, String)], name: &str| {
            let row = rows.iter().find(|r| r.0 == name);
            row.map(|r| r.1.clone())
        };
        // a running clock has shown nothing yet
        let early = rows(&mut v, &s, true);
        assert_eq!(of(&early, "Strongest echo").as_deref(), Some("–"));
        let late = rows(&mut v, &s, false);
        let echo = of(&late, "Strongest echo").unwrap();
        let range: f64 = echo.split(' ').next().unwrap().parse().unwrap();
        assert!((range - 10.0).abs() < 0.2, "{echo}");
        assert_ne!(of(&late, "Blind to").as_deref(), Some("–"));
        let t = v.run.sim.as_ref().unwrap().grid.t;
        assert_eq!(of(&late, "At the moment t"), Some(fmt::si(t, "s")));
        // asked again, the same; set back, the earlier moment
        assert_eq!(rows(&mut v, &s, false), late);
        s.clock.t = 2.2;
        assert_eq!(of(&rows(&mut v, &s, false), "Strongest echo").unwrap(), "–");
        let half = v.run.sim.as_ref().unwrap().grid.t;
        assert!((half / t - 0.5).abs() < 0.01, "{half} {t}");
        s.clock.t = 4.4;
        let again = of(&rows(&mut v, &s, false), "Strongest echo");
        assert_eq!(again.unwrap(), echo);
    }

    /// In the window too, over some frames: a clock set on or back while it stands.
    #[test]
    fn a_window_at_rest_shows_the_time_that_is_set() {
        let mut s = Setup::default();
        s.cfg.spec.layout = Layout::Line { n: 8 };
        s.clock.playing = false;
        let new = || PulseView {
            quality: 0,
            ..Default::default()
        };
        let time = |v: &PulseView| v.run.sim.as_ref().unwrap().grid.t;
        let mut v = new();
        words(&mut v, &mut s, [800.0, 600.0]);
        for t in [2.2, 4.4, 1.1] {
            s.clock.t = t;
            for _ in 0..60 {
                words(&mut v, &mut s, [800.0, 600.0]);
            }
            let mut whole = new();
            whole.aspect = v.aspect;
            whole.work_out(&s.still());
            let (got, want) = (time(&v), time(&whole));
            let step = v.run.sim.as_ref().unwrap().grid.dt;
            assert!(
                want > 0.0 && (got - want).abs() < 1.5 * step,
                "{t}: {got} {want}"
            );
        }
    }

    #[test]
    fn the_name_of_an_axis_covers_no_number() {
        for n in [3, 4, 5, 6, 7, 8] {
            let mut s = Setup::default();
            s.cfg.spec.layout = Layout::Line { n };
            s.cfg.law = Law::Focus {
                at: [0.0, 0.0, 0.039],
            };
            let mut v = PulseView {
                quality: 0,
                solo: true,
                ..Default::default()
            };
            let words = words(&mut v, &mut s, [800.0, 533.0]);
            assert!(words.iter().any(|w| w.0 == "x, mm"), "{words:?}");
            let bad = collisions(&words);
            assert!(bad.is_empty(), "{n}: {bad:?}");
        }
    }

    /// The view of a window of 900x600 with both panels open.
    #[test]
    fn a_narrow_view_keeps_its_words_apart() {
        let mut s = Setup::default();
        s.cfg.law = Law::Focus {
            at: [0.0, 0.0, 0.15],
        };
        for quantity in [Quantity::Pressure, Quantity::Peak, Quantity::PeakDb] {
            let mut v = PulseView {
                quality: 0,
                quantity,
                ..Default::default()
            };
            let words = words(&mut v, &mut s, [290.0, 370.0]);
            assert!(words.iter().any(|w| w.0 == "matched filter"), "{words:?}");
            let bad = collisions(&words);
            assert!(bad.is_empty(), "{quantity:?}: {bad:?}");
            // the time is in the map, the colour key above it
            let place = |text: &str| words.iter().find(|w| w.0.starts_with(text)).unwrap().1;
            let key = place(if quantity == Quantity::Pressure {
                "pressure"
            } else {
                "peak"
            });
            assert!(key.bottom() < place("t = ").top());
        }
    }

    /// One small source, two rods, two echoes.
    #[test]
    fn rods_answer_in_order_of_range() {
        let cfg = Config {
            spec: ArraySpec {
                layout: Layout::Line { n: 1 },
                radius: 5e-3,
                ..ArraySpec::default()
            },
            law: Law::Focus {
                at: [0.0, 0.0, 0.15],
            },
            ..Config::default()
        };
        let v = PulseView::default();
        let scene: Vec<(Shape, u8)> = Obstacle::Rods
            .shapes(0.15, 0.0, 8.58e-3, 0.0)
            .into_iter()
            .map(|s| (s, 1))
            .collect();
        for (i, (z, x)) in RODS.iter().enumerate() {
            // nearest point of each rod, slant range
            let far = (0.15 + z + ROD).hypot(*x) - ROD;
            let one = shoot_beside(&v, &cfg, &scene[i..=i], Obstacle::Rods.extra(), 1.0);
            let (t, _) = one.trace.echo().expect("rod answers");
            let got = one.trace.range(t);
            assert!((got - far).abs() < 6e-3, "{got} {far}");
        }
    }

    #[test]
    fn echo_works_off_axis_and_in_tissue() {
        // target 20° off axis, in tissue
        let mut cfg = medical();
        let (z, x) = (0.02, 0.007);
        cfg.law = Law::Focus { at: [x, 0.0, z] };
        let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
        let v = PulseView {
            quality: 0,
            ..Default::default()
        };
        let shape = Shape::Disc { z, x, r: 0.4 * lam };
        let sim = shoot(&v, &cfg, &[(shape, 1)], 1.3);
        let (t, _) = sim.trace.echo().expect("an echo");
        let r = sim.trace.range(t);
        assert!((r - z.hypot(x) + 0.4 * lam).abs() < 0.3 * lam, "{r}");
    }

    #[test]
    fn empty_space_gives_no_echo() {
        for cfg in [Config::default(), medical()] {
            let v = PulseView {
                quality: 0,
                ..Default::default()
            };
            let sim = shoot(&v, &cfg, &[], 1.0);
            assert_eq!(sim.trace.echo(), None);
        }
    }

    #[test]
    fn grid_holds_the_target_or_says_so() {
        let mut cases = vec![Config::default(), medical()];
        for (medium, freq_hz, pitch, z) in [
            (Medium::Water { temp_c: 20.0 }, 1.0e6, 1.5e-3, 0.06),
            (Medium::Steel, 5.0e6, 0.6e-3, 0.04),
            (Medium::Tissue, 1.0e7, 1.0e-3, 0.3),
            (Medium::default(), 20.0e3, 10.0e-3, 0.02),
        ] {
            cases.push(Config {
                spec: ArraySpec {
                    layout: Layout::Line { n: 32 },
                    pitch,
                    radius: 0.45 * pitch,
                    freq_hz,
                    source_pa_m: 1.0,
                },
                medium,
                law: Law::Focus { at: [0.0, 0.0, z] },
                scan: Scan::Sector { half_angle: 0.4 },
                ..Default::default()
            });
        }
        for cfg in &cases {
            for (quality, (_, cap)) in CELLS.into_iter().enumerate() {
                for aspect in [0.6, 1.3, 2.6] {
                    let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
                    let p = plan(cfg, lam, quality, aspect, (0.0, 0.0));
                    let cells = 2.0 * p.z * p.x / (p.dx * p.dx);
                    assert!(cells <= 1.01 * cap, "{cells}");
                    assert!(p.per_lambda >= COARSE);
                    let whole = p.z > p.reach.0 && p.x >= half_width(&cfg.spec);
                    assert!(whole || p.limited, "{p:?}");
                }
            }
        }
        assert!(!plan(&cases[0], 8.6e-3, 0, 1.3, (0.0, 0.0)).limited);
        assert!(!plan(&cases[1], 0.5133e-3, 1, 1.3, (0.0, 0.0)).limited);
        assert!(plan(&cases[4], 0.154e-3, 2, 1.3, (0.0, 0.0)).limited);
    }

    /// A sector scan swings about the steered beam, here from 5° to 75°.
    #[test]
    fn a_steered_scan_stays_on_the_grid() {
        let mut s = Setup::default();
        s.cfg.law = Law::Steer {
            theta: 40f64.to_radians(),
            phi: 0.0,
        };
        s.cfg.scan = Scan::Sector {
            half_angle: 35f64.to_radians(),
        };
        let lam = s.cfg.medium.wavelength(s.cfg.spec.freq_hz);
        let scanned = reach(&s.cfg, lam, (0.0, 0.0)).1;
        // the clock's own law at every moment
        for i in 0..100 {
            s.clock.t = 0.01 * i as f64 * s.scan_time;
            let now = Config {
                law: s.solve().law,
                scan: Scan::Off,
                ..s.cfg.clone()
            };
            let x = reach(&now, lam, (0.0, 0.0)).1;
            assert!(x <= 1.001 * scanned, "{i}: {x} beyond {scanned}");
        }
    }

    #[test]
    fn firing_times_match_the_phases() {
        // delays and wrapped phases: same tone
        let mut cfg = Config::default();
        let k = TAU / cfg.medium.wavelength(cfg.spec.freq_hz);
        let c = cfg.medium.c();
        let at = [0.02, 0.0, 0.08];
        for law in [
            Law::Focus { at },
            Law::Twin { at },
            Law::Steer {
                theta: 0.4,
                phi: PI,
            },
            Law::TwoFoci {
                a: at,
                b: [-0.02, 0.0, 0.08],
            },
        ] {
            cfg.law = law;
            let mut s = Setup::default();
            s.cfg = cfg.clone();
            let solved = s.solve();
            let cols = columns(&cfg.spec);
            assert_eq!(cols.len(), 8);
            assert!(cols.iter().all(|c| c.members.len() == 8));
            let real = aim(&cfg, law, &solved.drive, &cols, true);
            let wrapped = aim(&cfg, law, &solved.drive, &cols, false);
            let tone = |a: &Aim, i: usize| a.weight[i] * C64::from_polar(1.0, -k * c * a.delay[i]);
            let turn = tone(&real, 0) / tone(&wrapped, 0);
            for i in 0..8 {
                assert!(real.delay[i] >= 0.0 && wrapped.delay[i] == 0.0);
                let gap = tone(&real, i) - turn * tone(&wrapped, i);
                assert!(gap.norm() < 1e-6, "{law:?} column {i}");
            }
        }
    }

    #[test]
    fn dead_elements_weaken_their_column() {
        let mut s = Setup::default();
        s.cfg.dead = vec![0, 8, 3];
        let cfg = s.cfg.clone();
        let solved = s.solve();
        let cols = columns(&cfg.spec);
        let a = aim(&cfg, solved.law, &solved.drive, &cols, true);
        assert!((a.weight[0].norm() - 0.75).abs() < 1e-9);
        assert!((a.weight[3].norm() - 0.875).abs() < 1e-9);
        assert!((a.weight[5].norm() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn log_index_follows_decibels() {
        assert_eq!(log_index(1.0), 0);
        assert_eq!(log_index(0.0), 255);
        for i in 0..200 {
            assert_eq!(log_index(unlog(i)), i);
        }
        // −20 dB is 3.3 octaves
        let db = 20.0 * unlog(log_index(0.1)).log10();
        assert!((db + 20.0).abs() < 0.6, "{db}");
    }
}
