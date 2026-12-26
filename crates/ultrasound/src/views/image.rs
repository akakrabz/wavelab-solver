//! Pulse-echo imaging by scanning.
//!
//! Aims the array itself, line by line.

use std::collections::VecDeque;
use std::ops::RangeInclusive;

use egui::{
    pos2, vec2, Align2, Color32, ColorImage, FontId, Mesh, Painter, PointerButton, Pos2, Rect,
    Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui,
};
use lab_ui::drag::Scale;
use lab_ui::knobs::under;
use lab_ui::plot::{tick_label, MARGIN_BOTTOM, MARGIN_LEFT, MARGIN_TOP};
use lab_ui::render::Scheme;
use lab_ui::settings::{at_least, at_most, Degrees, Each, Fields, Flag, List, Num, OneOf, Or};
use lab_ui::theme::mix;
use lab_ui::{fmt, NumberBox, Palette, Plot, Reads};
use sonic_core::echo::{ghosts, Burst, Imager, Lone, Method, Plan, Probe, Scatterer, Window, C32};
use sonic_core::{norm, Layout, Scan, V3};

use super::{num, on, View, ViewCtx};
use crate::panels::{note, slider, warn};
use crate::setup::Config;

/// Gap of a pair, in λR/D.
const GAP: RangeInclusive<f64> = 0.2..=5.0;
/// Tilt of the plate, radians.
const TILT: RangeInclusive<f64> = -0.7..=0.7;
/// Echo strength, dB.
const ECHO_DB: RangeInclusive<f64> = -40.0..=20.0;
/// Range and slice depth, wavelengths.
const RANGE_WL: RangeInclusive<f64> = 12.0..=400.0;
const DEPTH_WL: RangeInclusive<f64> = 8.0..=400.0;
/// Farthest scatterer, wavelengths: the range before the last retuning.
const FAR_WL: RangeInclusive<f64> = 4.0..=1200.0;
/// Longest length in a file, metres.
const AFAR: f64 = 1e4;
/// Send focus over range; from the top on it is a plane wave.
const FOCUS: RangeInclusive<f64> = 0.05..=4.0;
/// Half the view, radians.
const HALF_ANGLE: RangeInclusive<f64> = 0.1..=1.3;
const LINES: RangeInclusive<usize> = 9..=241;
const PLANES: RangeInclusive<usize> = 1..=31;
const SIDE: RangeInclusive<usize> = 11..=81;
const CYCLES: RangeInclusive<f64> = 1.0..=64.0;
/// Bandwidth over the carrier.
const BAND: RangeInclusive<f64> = 0.01..=1.0;
const SNR_DB: RangeInclusive<f64> = -20.0..=NO_NOISE;
const RANGE_DB: RangeInclusive<f64> = 10.0..=80.0;
/// Seconds per image.
const SWEEP: RangeInclusive<f64> = 0.5..=20.0;
/// Most scatterers a file may hold.
const DOTS: usize = 2000;

/// Most samples of echoes, about 270 MB.
const SAMPLES: f64 = (1 << 25) as f64;
/// Operations per frame, about 5 ms.
const BUDGET: i64 = 2_000_000;
/// Most elements for total focusing.
const TOTAL_MAX: usize = 128;
/// Not scanned yet.
const EMPTY: Color32 = Color32::from_rgb(30, 32, 38);
const TRUTH: Color32 = Color32::from_rgb(96, 208, 240);
const GHOST: Color32 = Color32::from_rgb(245, 245, 245);
const BEAM: Color32 = Color32::from_rgb(120, 235, 160);

/// Colours of the marks over the image.
#[derive(Clone, Copy)]
struct Marks {
    truth: Color32,
    ghost: Color32,
    beam: Color32,
    halo: Color32,
}

impl Marks {
    /// Bright on the dark image, else inked.
    fn of(pal: &Palette) -> Self {
        if pal.dark || !pal.look.restyled() {
            Self {
                truth: TRUTH,
                ghost: GHOST,
                beam: BEAM,
                halo: Color32::BLACK,
            }
        } else {
            Self {
                truth: pal.e,
                ghost: pal.weak,
                beam: pal.fwd,
                halo: pal.bg,
            }
        }
    }
}
const NO_NOISE: f64 = 81.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Point,
    /// Two points a chosen gap apart.
    Pair,
    /// Column and widening row of points.
    Phantom,
    /// Flat reflector made of points.
    Plate,
    /// Pipe outline made of points.
    Circle,
    /// Two rods, 10° either side.
    Rods,
    /// Edited by hand.
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Map {
    Heat,
    Grey,
}

/// A scatterer in the image plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    /// Depth; for slices, y plus `base`.
    pub v: f64,
    pub db: f64,
    /// Dots that move together.
    pub group: usize,
}

/// What forces a new image.
#[derive(Clone, PartialEq)]
struct Key {
    geometry: u64,
    dead: Vec<usize>,
    phase_steps: usize,
    plan: Plan,
    /// Only for summed methods.
    scene: u64,
}

/// Resolution and ghosts of one scatterer.
#[derive(Default)]
struct Facts {
    key: Option<(Key, V3)>,
    lone: Option<Lone>,
    at: V3,
    lateral: Option<f64>,
    axial: Option<f64>,
    /// Strongest ghost: place, level in dB.
    ghost: Option<(V3, f64)>,
    done: bool,
}

/// The image as painted.
#[derive(Default)]
struct Shown {
    w: usize,
    h: usize,
    /// dB, depth gain included.
    level: Vec<f32>,
    gain: Vec<f32>,
    got: Vec<bool>,
    /// Level painted as 0 dB.
    zero: f32,
    tex: Option<TextureHandle>,
    paint: Option<Look>,
}

/// Map, range, depth gain, palette.
type Look = (Map, f64, bool, u64);

pub struct ImageView {
    pub scene: Scene,
    pub method: Method,
    /// Deepest range, metres.
    pub reach: f64,
    pub half_angle: f64,
    /// Sector lines.
    pub lines: usize,
    pub planes: usize,
    /// Slice points per side.
    pub side: usize,
    /// Transmit focus range; infinite = plane.
    pub focus: f64,
    /// Slice depth, metres.
    pub depth: f64,
    pub burst: Burst,
    pub snr_db: f64,
    pub window: Window,
    pub true_delay: bool,
    /// Pair gap in units of λR/D.
    pub gap: f64,
    /// Pair along the beam instead.
    pub along: bool,
    /// Plate tilt, radians.
    pub tilt: f64,
    pub range_db: f64,
    pub map: Map,
    pub depth_gain: bool,
    pub truth: bool,
    pub show_ghosts: bool,
    /// Seconds per image on screen.
    pub sweep: f64,
    /// Image alone, no echo plot.
    pub solo: bool,
    /// Named settings waiting for `tune`.
    wanted: Vec<(String, String)>,
    /// Range and chosen dot for the scene to be made, from settings.
    laid: Option<(f64, usize)>,
    dots: Vec<Dot>,
    base: f64,
    selected: usize,
    /// No more scatterers would fit in a file.
    full: bool,
    scene_gen: u64,
    dirty_scene: bool,
    /// Wavelength the lengths were chosen for.
    tuned: f64,
    live: Option<(Key, Imager)>,
    next: Option<(Key, Imager)>,
    stale: Vec<bool>,
    queue: VecDeque<usize>,
    /// Finish as fast as possible.
    rush: bool,
    complete: bool,
    /// Sweep position in [0, 1).
    phase: f64,
    last_t: f64,
    last_line: usize,
    shown: Shown,
    /// Colours of this frame.
    pal: Palette,
    facts: Facts,
    drag: Option<usize>,
}

impl Default for ImageView {
    fn default() -> Self {
        Self {
            scene: Scene::Phantom,
            method: Method::Sector,
            reach: 1.0,
            half_angle: 0.79,
            lines: 101,
            planes: 11,
            side: 41,
            focus: 0.5,
            depth: 0.5,
            burst: Burst {
                cycles: 8.0,
                band: 0.05,
            },
            snr_db: 40.0,
            window: Window::None,
            true_delay: true,
            gap: 1.5,
            along: false,
            tilt: 0.0,
            range_db: 40.0,
            map: Map::Heat,
            depth_gain: true,
            truth: true,
            show_ghosts: true,
            sweep: 2.5,
            solo: false,
            wanted: Vec::new(),
            laid: None,
            dots: Vec::new(),
            base: 0.5,
            selected: 0,
            full: false,
            scene_gen: 0,
            dirty_scene: true,
            tuned: 0.0,
            live: None,
            next: None,
            stale: Vec::new(),
            queue: VecDeque::new(),
            rush: false,
            complete: false,
            phase: 0.0,
            last_t: 0.0,
            last_line: usize::MAX,
            shown: Shown::default(),
            pal: Palette::new(true),
            facts: Facts::default(),
            drag: None,
        }
    }
}

/// Metres to the axis unit.
fn unit(reach: f64) -> (f64, &'static str) {
    if reach >= 0.5 {
        (1.0, "m")
    } else {
        (1e3, "mm")
    }
}

fn degrees(a: f64) -> String {
    format!("{}°", fmt::fixed(a.to_degrees(), 0))
}

impl ImageView {
    /// Pick a scene and method; restarts.
    pub fn choose(&mut self, scene: Scene, method: Method) {
        self.scene = scene;
        self.method = method;
        self.dirty_scene = true;
        self.live = None;
    }

    /// Lengths and pulse for this wavelength.
    fn tune(&mut self, cfg: &Config) {
        let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
        let ratio = lam / self.tuned.max(1e-12);
        if (0.33..=3.0).contains(&ratio) {
            return;
        }
        self.tuned = lam;
        self.reach = 120.0 * lam;
        self.focus = 60.0 * lam;
        self.depth = 60.0 * lam;
        // resonant airborne parts ring long
        let (cycles, band, snr) = if cfg.spec.freq_hz < 200e3 {
            (8.0, 0.05, 40.0)
        } else {
            (2.0, 0.6, 60.0)
        };
        self.burst = Burst { cycles, band };
        self.snr_db = snr;
        self.dirty_scene = true;
        self.laid = None;
        self.live = None;
    }

    /// Lengths, waiting settings and colours.
    fn ready(&mut self, ctx: &ViewCtx) {
        self.pal = ctx.pal;
        self.ready_for(ctx.cfg);
    }

    fn ready_for(&mut self, cfg: &Config) {
        self.tune(cfg);
        for (key, value) in std::mem::take(&mut self.wanted) {
            self.adjust(&key, &value);
        }
        // near wavelengths share one tuning
        let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
        let within = |r: RangeInclusive<f64>, x: f64| x.clamp(r.start() * lam, r.end() * lam);
        self.set_reach(within(RANGE_WL, self.reach));
        self.depth = within(DEPTH_WL, self.depth);
    }

    /// Another range; the send focus stays where its slider can go.
    fn set_reach(&mut self, reach: f64) {
        let plane = self.sends_plane();
        self.reach = reach;
        let (near, far) = (FOCUS.start() * reach, FOCUS.end() * reach);
        self.focus = if plane {
            far
        } else {
            self.focus.clamp(near, far)
        };
    }

    /// Focused so far out that it makes no difference.
    fn sends_plane(&self) -> bool {
        self.focus > 3.99 * self.reach
    }

    /// Settings alone, as the panel will show them for this array.
    fn settled(&self, cfg: &Config) -> Self {
        let mut me = Self {
            scene: self.scene,
            method: self.method,
            reach: self.reach,
            half_angle: self.half_angle,
            lines: self.lines,
            planes: self.planes,
            side: self.side,
            focus: self.focus,
            depth: self.depth,
            burst: self.burst,
            snr_db: self.snr_db,
            window: self.window,
            true_delay: self.true_delay,
            gap: self.gap,
            along: self.along,
            tilt: self.tilt,
            range_db: self.range_db,
            map: self.map,
            depth_gain: self.depth_gain,
            truth: self.truth,
            show_ghosts: self.show_ghosts,
            sweep: self.sweep,
            solo: self.solo,
            wanted: self.wanted.clone(),
            laid: self.laid,
            dots: self.dots.clone(),
            base: self.base,
            selected: self.selected,
            dirty_scene: self.dirty_scene,
            tuned: self.tuned,
            ..Self::default()
        };
        me.ready_for(cfg);
        me
    }

    /// The method this array can do.
    fn method_for(&self, cfg: &Config) -> Method {
        match self.method {
            Method::Slice if matches!(cfg.spec.layout, Layout::Line { .. }) => Method::Sector,
            Method::Total if cfg.spec.layout.len() > TOTAL_MAX => Method::Sector,
            m => m,
        }
    }

    /// Why the image is not made the way that was chosen, if so.
    pub fn fallback(&self, cfg: &Config) -> Option<String> {
        if self.method_for(cfg) == self.method {
            return None;
        }
        Some(match self.method {
            Method::Slice => "an x–y slice needs a 2-D array".into(),
            _ => {
                let n = cfg.spec.layout.len();
                format!("total focus takes up to {TOTAL_MAX} elements, not {n}")
            }
        })
    }

    /// Half the view as the Scan panel sets it, if it does.
    pub fn follows_scan(&self, cfg: &Config) -> Option<f64> {
        match cfg.scan {
            Scan::Sector { half_angle } if self.method_for(cfg) == Method::Sector => {
                Some(half_angle.clamp(0.05, 1.3))
            }
            _ => None,
        }
    }

    fn plan(&self, cfg: &Config) -> Plan {
        let method = self.method_for(cfg);
        Plan {
            method,
            reach: self.reach,
            half_angle: match method {
                Method::Slice => self.half_angle.min(1.05),
                _ => self.follows_scan(cfg).unwrap_or(self.half_angle),
            },
            lines: match method {
                Method::Planes => self.planes,
                Method::Slice => self.side,
                _ => self.lines,
            },
            focus: if self.sends_plane() {
                f64::INFINITY
            } else {
                self.focus
            },
            depth: self.depth,
            burst: self.burst,
            snr_db: if self.snr_db >= NO_NOISE {
                f64::INFINITY
            } else {
                self.snr_db
            },
            window: self.window,
            true_delay: self.true_delay,
        }
    }

    /// λR/D at range `r`.
    fn beam_width(probe: &Probe, r: f64) -> f64 {
        probe.wavelength() * r / probe.width(0)
    }

    fn make_scene(&mut self, probe: &Probe) {
        self.dirty_scene = false;
        self.scene_gen += 1;
        let (r, selected) = self.laid.take().unwrap_or((self.reach, 0));
        self.selected = selected;
        if self.scene == Scene::Custom {
            return;
        }
        self.base = 0.5 * r;
        let mid = self.base;
        // well below the λ/2 Bragg spacing
        let step = 0.3 * probe.wavelength();
        let one = |x: f64, v: f64, group: usize| Dot {
            x,
            v,
            db: 0.0,
            group,
        };
        self.dots = match self.scene {
            Scene::Point | Scene::Custom => vec![one(0.12 * r, mid, 0)],
            Scene::Pair => {
                let g = 0.5 * self.gap * Self::beam_width(probe, mid);
                if self.along {
                    vec![one(0.0, mid - g, 0), one(0.0, mid + g, 1)]
                } else {
                    vec![one(-g, mid, 0), one(g, mid, 1)]
                }
            }
            Scene::Phantom => {
                let mut list: Vec<Dot> = [0.5, 0.2, 0.35, 0.7, 0.88]
                    .iter()
                    .enumerate()
                    .map(|(i, z)| one(0.0, z * r, i))
                    .collect();
                // gaps grow by half a width
                let (mut x, mut k) = (0.0, 1.0);
                while k < 4.0 {
                    x += k * Self::beam_width(probe, mid);
                    if x > 0.42 * r {
                        break;
                    }
                    list.push(one(x, mid, list.len()));
                    k += 0.5;
                }
                list.push(one(-0.3 * r, 0.62 * r, list.len()));
                list
            }
            Scene::Plate => {
                let n = (0.25 * r / step) as i32 / 2;
                let (s, c) = self.tilt.sin_cos();
                (-n..=n)
                    .map(|i| i as f64 * step)
                    .map(|t| one(t * c, mid + t * s, 0))
                    .collect()
            }
            Scene::Rods => {
                let (s, c) = (0.75 * r * 0.1736, 0.75 * r * 0.9848);
                vec![one(-s, c, 0), one(s, c, 1)]
            }
            Scene::Circle => {
                let a = 0.07 * r;
                let n = (std::f64::consts::TAU * a / step).ceil();
                (0..n as usize)
                    .map(|i| (i as f64 / n * std::f64::consts::TAU).sin_cos())
                    .map(|(s, c)| one(a * s, mid - a * c, 0))
                    .collect()
            }
        };
        self.selected = selected.min(self.dots.len().saturating_sub(1));
    }

    fn world(&self, d: &Dot, plan: &Plan) -> V3 {
        if plan.method == Method::Slice {
            [d.x, d.v - self.base, plan.depth]
        } else {
            [d.x, 0.0, d.v]
        }
    }

    fn scatterers(&self, plan: &Plan) -> Vec<Scatterer> {
        self.dots
            .iter()
            .map(|d| Scatterer {
                at: self.world(d, plan),
                strength: 10f64.powf(d.db / 20.0),
            })
            .collect()
    }

    fn edited(&mut self) {
        self.scene_gen += 1;
        self.scene = Scene::Custom;
    }

    /// More echoes than fit in memory; drops what there is.
    fn too_large(&mut self, cfg: &Config) -> bool {
        let probe = Probe::new(&cfg.spec, &cfg.medium, &[], 0);
        let large = Imager::samples(&probe, &self.plan(cfg), self.dots.len()) > SAMPLES;
        if large {
            (self.live, self.next) = (None, None);
        }
        large
    }

    fn key_of(&self, ctx: &ViewCtx, plan: Plan) -> Key {
        let summed = matches!(plan.method, Method::Planes | Method::Total | Method::One);
        Key {
            geometry: ctx.geometry_gen,
            dead: ctx.cfg.dead.clone(),
            phase_steps: ctx.cfg.phase_steps,
            plan,
            scene: if summed { self.scene_gen } else { 0 },
        }
    }

    /// First shots into a blank image.
    fn begin(&mut self, key: Key, im: Imager) {
        self.next = None;
        self.adopt(key, im);
        self.complete = false;
        self.rush = false;
        self.phase = 0.0;
        self.last_line = usize::MAX;
    }

    /// Advance the scan within the budget.
    fn work(&mut self, ui: &Ui, ctx: &ViewCtx, plan: Plan) {
        let key = self.key_of(ctx, plan);
        let c = ctx.cfg;
        let probe = || Probe::new(&c.spec, &c.medium, &c.dead, c.phase_steps);
        let dots = self.scatterers(&plan);
        let mut budget = BUDGET;
        if self.live.is_none() {
            let im = Imager::new(probe(), plan, &dots);
            self.begin(key.clone(), im);
        }
        let (now, live) = self.live.as_mut().expect("just made");
        if *now != key {
            // a finished build beats a fresh start
            let drop = |n: &(Key, Imager)| n.0 != key && !ctx.interacting;
            if self.next.as_ref().is_some_and(drop) {
                self.next = None;
            }
            if self.next.is_none() {
                let only_scene = Key {
                    scene: now.scene,
                    ..key.clone()
                } == *now;
                let im = if only_scene {
                    live.restarted(&dots)
                } else {
                    Imager::new(probe(), plan, &dots)
                };
                self.next = Some((key, im));
            }
        } else {
            self.next = None;
            if live.scene != dots {
                live.set_scene(&dots);
                self.stale.fill(true);
                self.rush |= self.complete || ctx.interacting;
            }
        }
        if let Some((_, im)) = &mut self.next {
            while budget > 0 && im.taken < im.shots() {
                if !im.busy() {
                    im.begin(im.taken);
                }
                im.run(&mut budget);
            }
            if im.taken == im.shots() {
                let (key, im) = self.next.take().expect("present");
                self.adopt(key, im);
                self.stale.fill(false);
                self.complete = true;
                self.rush = false;
                self.shown.got.fill(true);
                self.refresh(ui, None);
            }
            ui.ctx().request_repaint();
            return;
        }
        self.scan(ui, ctx, budget);
    }

    fn adopt(&mut self, key: Key, im: Imager) {
        self.shown.fit(&im, self.depth_gain);
        self.stale = vec![true; im.shots()];
        self.queue.clear();
        self.live = Some((key, im));
    }

    /// Take the shots that are due.
    fn scan(&mut self, ui: &Ui, ctx: &ViewCtx, mut budget: i64) {
        // endless noisy scans must not starve it
        if self.complete && !ctx.interacting && self.measure() {
            ui.ctx().request_repaint();
            budget /= 4;
        }
        let paused = !ctx.playing;
        let dt = ctx.t - self.last_t;
        // running, the scan goes on where it was; set to a time, it goes there
        let dt = if paused { dt } else { dt.clamp(0.0, 0.2) };
        self.last_t = ctx.t;
        self.phase = (self.phase + dt / self.sweep.max(0.1)).max(0.0);
        let follow = self.follows_scan(ctx.cfg).is_some();
        let Some((_, im)) = &mut self.live else {
            return;
        };
        let n = im.shots();
        let noisy = im.plan.snr_db.is_finite();
        let line = if follow {
            // 0→1→0, like the tab's scan
            let tri = 1.0 - (2.0 * ctx.scan_phase - 1.0).abs();
            (tri * (n - 1) as f64).round() as usize
        } else if im.compounds() {
            // stops after one image
            ((self.phase * n as f64) as usize).min(n)
        } else {
            self.phase = self.phase.fract();
            ((self.phase * n as f64) as usize).min(n - 1)
        };
        let mut changed = Vec::new();
        if im.compounds() {
            let due = if self.rush || paused { n } else { line };
            while budget > 0 && im.taken < due {
                if !im.busy() {
                    im.begin(im.taken);
                }
                if im.run(&mut budget) {
                    changed.push(0);
                }
            }
            self.complete = im.taken == n;
            if self.complete {
                self.stale.fill(false);
            }
        } else {
            let from = self.last_line;
            let mut want = |i: usize| {
                if (self.stale[i] || noisy) && !self.queue.contains(&i) {
                    self.queue.push_back(i);
                }
            };
            if from == usize::MAX {
                want(line);
            } else if from != line {
                if from < line {
                    (from + 1..=line).for_each(&mut want);
                } else if follow {
                    (line..from).rev().for_each(&mut want);
                } else {
                    (from + 1..n).chain(0..=line).for_each(&mut want);
                }
            }
            self.last_line = line;
            if (self.rush || paused) && self.queue.is_empty() {
                let stale = self.stale.iter().enumerate();
                self.queue.extend(stale.filter(|s| *s.1).map(|s| s.0));
            }
            while budget > 0 {
                if !im.busy() {
                    let Some(i) = self.queue.pop_front() else {
                        break;
                    };
                    im.begin(i);
                }
                if im.run(&mut budget) {
                    let i = im.shot();
                    self.stale[i] = false;
                    self.shown.got[i] = true;
                    changed.push(i);
                }
            }
            if !self.stale.contains(&true) {
                self.complete = true;
                self.rush = false;
            }
        }
        if (self.rush || paused) && (im.busy() || self.stale.contains(&true)) {
            ui.ctx().request_repaint();
        }
        if !changed.is_empty() {
            self.refresh(ui, Some(changed));
        }
        // first pass: spare time only
        if !self.complete && budget > BUDGET / 2 && !ctx.interacting && self.measure() {
            ui.ctx().request_repaint();
        }
    }

    /// New pixels to levels to texture.
    fn refresh(&mut self, ui: &Ui, changed: Option<Vec<usize>>) {
        let Some((_, im)) = &self.live else {
            return;
        };
        let paint = self.painting();
        let s = &mut self.shown;
        let lines = im.plan.method == Method::Sector;
        match (&changed, im.plan.method) {
            (Some(cols), Method::Sector) => {
                for &c in cols {
                    for r in 0..s.h {
                        s.set(r * s.w + c, &im.iq);
                    }
                }
            }
            (Some(cells), Method::Slice) => cells.iter().for_each(|&i| s.set(i, &im.iq)),
            _ => {
                (0..s.level.len()).for_each(|i| s.set(i, &im.iq));
                s.got.fill(true);
            }
        }
        let peak = s.level.iter().copied().fold(f32::MIN, f32::max);
        let zero = if self.complete || im.compounds() {
            peak
        } else {
            // first pass: a focused echo's level
            let best = im.scene.iter().map(|d| {
                let r = norm(d.at);
                let gain = if self.depth_gain { im.gain_db(r) } else { 0.0 };
                20.0 * im.ideal(d).max(1e-12).log10() + gain
            });
            peak.max(best.fold(f64::MIN, f64::max) as f32 - 6.0)
        };
        let whole = !lines || s.paint != paint || (zero - s.zero).abs() > 0.1;
        match (&mut s.tex, changed) {
            (Some(tex), Some(cols)) if !whole => {
                let lut = lut(self.map, &self.pal);
                for c in cols {
                    let px = (0..s.h).map(|r| s.level[r * s.w + c]);
                    let px = px.map(|l| shade(&lut, l - s.zero, self.range_db)).collect();
                    let img = ColorImage::new([1, s.h], px);
                    tex.set_partial([c, 0], img, TextureOptions::LINEAR);
                }
            }
            _ => {
                s.zero = zero;
                s.repaint(ui, self.map, self.range_db, lines, &self.pal);
                s.paint = paint;
            }
        }
    }

    /// What the painted image depends on.
    fn painting(&self) -> Option<Look> {
        let key = self.pal.key();
        Some((self.map, self.range_db, self.depth_gain, key))
    }

    /// Dot whose resolution is reported.
    fn chosen(&self, plan: &Plan) -> Option<V3> {
        let d = self.dots.get(self.selected).or(self.dots.first())?;
        Some(self.world(d, plan))
    }

    /// One slice of the measurement per call.
    ///
    /// False when there is nothing left.
    fn measure(&mut self) -> bool {
        let Some((key, im)) = &self.live else {
            return false;
        };
        let Some(at) = self.chosen(&im.plan) else {
            self.facts = Facts::default();
            return false;
        };
        let f = &mut self.facts;
        let same = |k: &(Key, V3)| {
            let scene = key.scene;
            let old = Key {
                scene,
                ..k.0.clone()
            };
            old == *key && k.1 == at
        };
        if !f.key.as_ref().is_some_and(same) {
            *f = Facts {
                key: Some((key.clone(), at)),
                lone: Some(Lone::new(&im.probe, &im.plan, at)),
                at,
                ..Default::default()
            };
        } else if let Some(lone) = &mut f.lone {
            if f.lateral.is_none() {
                f.lateral = Some(lone.lateral());
            } else if f.axial.is_none() {
                f.axial = Some(lone.axial());
            } else {
                let own = lone.value(at).max(1e-300);
                let db = |v: f64| 20.0 * (v / own).max(1e-6).log10();
                f.ghost = ghosts(&im.probe, &im.plan, at)
                    .into_iter()
                    .map(|g| (g, db(lone.value(g))))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                f.lone = None;
                f.done = true;
            }
        } else {
            return false;
        }
        true
    }
}

impl Shown {
    /// Blank image shaped like `im`.
    fn fit(&mut self, im: &Imager, depth_gain: bool) {
        self.w = im.w;
        self.h = im.h;
        self.level = vec![f32::MIN; im.w * im.h];
        self.got = vec![false; im.shots().max(im.w)];
        self.paint = None;
        self.make_gain(im, depth_gain);
    }

    fn make_gain(&mut self, im: &Imager, on: bool) {
        let at = |col, row| {
            if on {
                im.gain_db(norm(im.place(col, row))) as f32
            } else {
                0.0
            }
        };
        self.gain.clear();
        for row in 0..im.h {
            if im.plan.method == Method::Sector {
                // one range per row
                let g = at(0, row);
                self.gain.extend(std::iter::repeat_n(g, im.w));
            } else {
                self.gain.extend((0..im.w).map(|col| at(col, row)));
            }
        }
    }

    fn set(&mut self, i: usize, iq: &[C32]) {
        self.level[i] = 10.0 * iq[i].norm_sqr().max(1e-34).log10() + self.gain[i];
    }

    fn repaint(&mut self, ui: &Ui, map: Map, range_db: f64, lines: bool, pal: &Palette) {
        let lut = lut(map, pal);
        let empty = if pal.look.restyled() {
            mix(pal.bg, pal.ink, 0.05)
        } else {
            EMPTY
        };
        let px = self.level.iter().enumerate().map(|(i, &l)| {
            let seen = if lines {
                self.got[i % self.w]
            } else {
                l > f32::MIN
            };
            if seen {
                shade(&lut, l - self.zero, range_db)
            } else {
                empty
            }
        });
        let img = ColorImage::new([self.w, self.h], px.collect());
        match &mut self.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => {
                let name = "ultrasound_image";
                self.tex = Some(ui.ctx().load_texture(name, img, TextureOptions::LINEAR));
            }
        }
    }
}

type Lut = [Color32; 256];

/// Zero is black, or a restyled background.
fn lut(map: Map, pal: &Palette) -> Lut {
    // inferno, eight stops
    const HEAT: [[u8; 3]; 8] = [
        [0, 0, 4],
        [40, 11, 84],
        [101, 21, 110],
        [159, 42, 99],
        [212, 72, 66],
        [245, 125, 21],
        [250, 193, 39],
        [252, 255, 164],
    ];
    if pal.look.restyled() {
        // floor clear, strong echoes darkest or brightest
        return std::array::from_fn(|i| {
            let x = i as f32 / 255.0;
            let end = match map {
                Map::Grey => pal.ink,
                Map::Heat if pal.look.look.scheme() != Scheme::Theme => pal.level(x),
                Map::Heat => {
                    let k = 7.0 * if pal.dark { x } else { 1.0 - x };
                    let j = (k as usize).min(6);
                    let c = |s: [u8; 3]| Color32::from_rgb(s[0], s[1], s[2]);
                    mix(c(HEAT[j]), c(HEAT[j + 1]), k - j as f32)
                }
            };
            let share = match map {
                Map::Grey => x,
                Map::Heat => (2.2 * x).min(1.0),
            };
            mix(pal.bg, end, share)
        });
    }
    std::array::from_fn(|i| match map {
        Map::Grey => Color32::from_gray(i as u8),
        Map::Heat => {
            let x = i as f32 / 255.0 * 7.0;
            let k = (x as usize).min(6);
            let c = |s: [u8; 3]| Color32::from_rgb(s[0], s[1], s[2]);
            mix(c(HEAT[k]), c(HEAT[k + 1]), x - k as f32)
        }
    })
}

fn shade(lut: &Lut, db: f32, range: f64) -> Color32 {
    lut[(255.0 * (1.0 + db / range as f32)).clamp(0.0, 255.0) as usize]
}

/// Plot whose axes share one scale.
fn equal_plot(ui: &Ui, frame: Rect, x: (f64, f64), y: (f64, f64)) -> Plot {
    let s = ((x.1 - x.0) / frame.width() as f64).max((y.1 - y.0).abs() / frame.height() as f64);
    let grow = |(a, b): (f64, f64), px: f32| {
        let (m, h) = (0.5 * (a + b), 0.5 * s * px as f64);
        if b > a {
            (m - h, m + h)
        } else {
            (m + h, m - h)
        }
    };
    Plot::new(ui, frame, grow(x, frame.width()), grow(y, frame.height()))
}

/// Ring with a halo.
fn ring(p: &Painter, at: Pos2, r: f32, ink: [Color32; 2], dashed: bool, width: f32) {
    let [color, halo] = ink;
    let halo = Stroke::new(width + 1.8, Palette::fade(halo, 130.0 / 255.0));
    let line = Stroke::new(width, color);
    if dashed {
        let pts: Vec<Pos2> = (0..=24)
            .map(|i| i as f32 / 24.0 * std::f32::consts::TAU)
            .map(|a| at + r * vec2(a.cos(), a.sin()))
            .collect();
        for s in [halo, line] {
            p.extend(Shape::dashed_line(&pts, s, 4.0, 3.0));
        }
    } else {
        p.circle_stroke(at, r, halo);
        p.circle_stroke(at, r, line);
    }
}

/// Text with a halo patch.
fn tag(p: &Painter, at: Pos2, anchor: Align2, text: &str, ink: [Color32; 2]) {
    let [color, halo] = ink;
    let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(11.0), color);
    let r = anchor.anchor_size(at, g.size());
    p.rect_filled(
        r.expand2(vec2(3.0, 1.0)),
        2.0,
        Palette::fade(halo, 150.0 / 255.0),
    );
    p.galley(r.min, g, color);
}

impl ImageView {
    /// Sector mesh; Cartesian images: one quad.
    fn paint_image(&self, plot: &Plot, im: &Imager, k: f64) {
        let Some(tex) = &self.shown.tex else {
            return;
        };
        let p = &im.plan;
        if p.method != Method::Sector {
            let half = p.half_width() * k;
            let (top, bottom) = match p.method {
                Method::Slice => (-half, half),
                _ => (0.0, p.reach * k),
            };
            let r = Rect::from_two_pos(plot.pos(-half, top), plot.pos(half, bottom));
            // y points up in slices
            let uv = if p.method == Method::Slice {
                Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.0))
            } else {
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
            };
            plot.clipped().image(tex.id(), r, uv, Color32::WHITE);
            return;
        }
        const RINGS: usize = 24;
        let mut mesh = Mesh::with_texture(tex.id());
        mesh.reserve_vertices(im.w * (RINGS + 1));
        mesh.reserve_triangles(2 * (im.w - 1) * RINGS);
        for i in 0..im.w {
            let (s, c) = p.line_angle(i).sin_cos();
            let (a, b) = (
                plot.pos(0.0, 0.0),
                plot.pos(p.reach * s * k, p.reach * c * k),
            );
            let u = (i as f32 + 0.5) / im.w as f32;
            for j in 0..=RINGS {
                let v = j as f32 / RINGS as f32;
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: a + (b - a) * v,
                    uv: pos2(u, v),
                    color: Color32::WHITE,
                });
            }
        }
        let row = (RINGS + 1) as u32;
        for i in 0..(im.w - 1) as u32 {
            for j in 0..RINGS as u32 {
                let a = i * row + j;
                mesh.add_triangle(a, a + 1, a + row);
                mesh.add_triangle(a + 1, a + row + 1, a + row);
            }
        }
        plot.clipped().add(Shape::mesh(mesh));
    }

    /// Elements, dead ones hollow.
    fn paint_array(&self, plot: &Plot, ctx: &ViewCtx, im: &Imager, k: f64) {
        let paint = plot.clipped();
        let slice = im.plan.method == Method::Slice;
        let firing = (im.plan.method == Method::Total && !self.complete)
            .then(|| im.probe.live().nth(im.taken))
            .flatten();
        let y0 = plot.y_px(0.0);
        for (i, e) in im.probe.elements.iter().enumerate() {
            let a = plot.x_px((e[0] - ctx.cfg.spec.radius) * k);
            let b = plot.x_px((e[0] + ctx.cfg.spec.radius) * k);
            let color = match (firing == Some(i), im.probe.on[i]) {
                (true, _) => ctx.pal.mark,
                (_, true) => ctx.pal.h,
                _ => ctx.pal.weak,
            };
            if slice {
                let c = plot.pos(e[0] * k, e[1] * k);
                let r = (0.5 * (b - a)).max(0.8);
                paint.circle_stroke(c, r, Stroke::new(0.8, Palette::fade(color, 0.4)));
            } else {
                let w = (b - a).max(1.0);
                let r = Rect::from_min_size(pos2(a, y0 - 6.0), vec2(w, 5.0));
                paint.rect_filled(r, 1.0, color);
            }
        }
    }

    /// Where the array is looking now.
    fn paint_beam(&self, plot: &Plot, im: &Imager, k: f64) {
        let p = &im.plan;
        let paint = plot.clipped();
        let beam = Marks::of(&plot.pal).beam;
        let line = Stroke::new(1.4, beam);
        match p.method {
            Method::Sector => {
                let i = self.last_line.min(im.w - 1);
                let (s, c) = p.line_angle(i).sin_cos();
                let end = plot.pos(p.reach * s * k, p.reach * c * k);
                paint.line_segment([plot.pos(0.0, 0.0), end], line);
                if p.focus <= p.reach {
                    let f = plot.pos(p.focus * s * k, p.focus * c * k);
                    paint.circle_filled(f, 3.0, beam);
                }
            }
            Method::Planes if !self.complete => {
                let a = p.plane_angle(im.taken.min(im.shots() - 1), &im.probe);
                let (s, c) = a.sin_cos();
                let half = 0.5 * im.probe.width(0);
                let d = p.reach * 0.12;
                for q in [0.5, 0.75, 1.0] {
                    let at = |t: f64| plot.pos((t * c + d * q * s) * k, (d * q * c - t * s) * k);
                    paint.line_segment([at(-half), at(half)], line);
                }
            }
            Method::Slice if self.last_line != usize::MAX => {
                let q = im.place(self.last_line % im.w, self.last_line / im.w);
                let c = plot.pos(q[0] * k, q[1] * k);
                for d in [vec2(9.0, 0.0), vec2(0.0, 9.0)] {
                    paint.line_segment([c - d, c + d], line);
                }
            }
            _ => {}
        }
    }

    /// Image-plane coordinates of a point.
    fn flat(p: V3, plan: &Plan) -> (f64, f64) {
        if plan.method == Method::Slice {
            (p[0], p[1])
        } else {
            (p[0], p[2])
        }
    }

    fn paint_marks(&self, plot: &Plot, im: &Imager, k: f64) {
        let paint = plot.clipped();
        let many = self.dots.len() > 24;
        let m = Marks::of(&plot.pal);
        let spot = |p: V3| {
            let (a, b) = Self::flat(p, &im.plan);
            plot.pos(a * k, b * k)
        };
        if self.show_ghosts {
            let mut named = false;
            for (i, d) in self.dots.iter().enumerate() {
                for g in ghosts(&im.probe, &im.plan, self.world(d, &im.plan)) {
                    let q = spot(g);
                    if !plot.frame.contains(q) {
                        continue;
                    }
                    if many {
                        if i % 4 == 0 {
                            paint.circle_filled(q, 1.0, m.ghost);
                        }
                    } else {
                        ring(paint, q, 8.0, [m.ghost, m.halo], true, 1.2);
                    }
                    if !named {
                        tag(
                            paint,
                            q + vec2(12.0, 0.0),
                            Align2::LEFT_CENTER,
                            "ghost",
                            [m.ghost, m.halo],
                        );
                        named = true;
                    }
                }
            }
        }
        if self.truth {
            for (i, d) in self.dots.iter().enumerate() {
                let q = spot(self.world(d, &im.plan));
                if many {
                    paint.circle_filled(q, 1.0, m.truth);
                } else {
                    let on = i == self.selected && !plot.pal.look.quiet;
                    let w = if on { 2.0 } else { 1.0 };
                    ring(paint, q, 6.0, [m.truth, m.halo], false, w);
                }
            }
        }
    }

    /// Colour bar in dB, right of `frame`.
    fn scale_bar(&self, ui: &Ui, frame: Rect, pal: &Palette) {
        let paint = ui.painter();
        let bar = Rect::from_min_max(
            pos2(frame.right() + 10.0, frame.top() + 16.0),
            pos2(frame.right() + 22.0, frame.bottom()),
        );
        let lut = lut(self.map, pal);
        let mut mesh = Mesh::default();
        for i in 0..=32u32 {
            let t = i as f32 / 32.0;
            let y = bar.bottom() - t * bar.height();
            let c = lut[(t * 255.0) as usize];
            mesh.colored_vertex(pos2(bar.left(), y), c);
            mesh.colored_vertex(pos2(bar.right(), y), c);
            if i > 0 {
                let a = 2 * (i - 1);
                mesh.add_triangle(a, a + 1, a + 2);
                mesh.add_triangle(a + 1, a + 3, a + 2);
            }
        }
        paint.add(Shape::mesh(mesh));
        let font = FontId::proportional(10.5);
        let step = if bar.height() < 180.0 { 20.0 } else { 10.0 };
        let mut db = 0.0;
        while db <= self.range_db + 1e-6 {
            let y = bar.top() + (db / self.range_db) as f32 * bar.height();
            let text = if db == 0.0 {
                "0".to_owned()
            } else {
                format!("−{db:.0}")
            };
            let at = pos2(bar.right() + 4.0, y);
            paint.text(at, Align2::LEFT_CENTER, text, font.clone(), pal.weak);
            db += step;
        }
        let at = pos2(bar.left(), frame.top());
        paint.text(at, Align2::LEFT_TOP, "dB", font, pal.ink);
    }

    /// Column (or slice row) to plot.
    fn a_line(&self, plot: &Plot, im: &Imager, k: f64, hover: Option<Pos2>) -> usize {
        let p = &im.plan;
        let slice = p.method == Method::Slice;
        let pick = |x: f64, y: f64| {
            let near = |u: f64, n: usize| (u * n as f64).clamp(0.0, n as f64 - 1.0) as usize;
            let w = 2.0 * p.half_width();
            match p.method {
                Method::Sector => {
                    let u = x.atan2(y) / (2.0 * p.half_angle) + 0.5;
                    (u * (im.w - 1) as f64)
                        .round()
                        .clamp(0.0, (im.w - 1) as f64) as usize
                }
                Method::Slice => near(y / w + 0.5, im.h),
                _ => near(x / w + 0.5, im.w),
            }
        };
        if let Some(q) = hover {
            return pick(plot.x_at(q.x) / k, plot.y_at(q.y) / k);
        }
        if p.method == Method::Sector && self.last_line < im.w {
            return self.last_line;
        }
        // may be left from an image with more points
        if slice && self.last_line < im.w * im.h {
            return self.last_line / im.w;
        }
        self.chosen(p).map_or(im.w / 2, |c| {
            let (a, b) = Self::flat(c, p);
            pick(a, b)
        })
    }

    fn paint_a_scan(&self, ui: &Ui, rect: Rect, im: &Imager, line: usize) {
        let p = &im.plan;
        let slice = p.method == Method::Slice;
        let (k, name) = unit(p.reach);
        let s = &self.shown;
        let half = p.half_width() * k;
        let x = if slice {
            (-half, half)
        } else {
            (0.0, p.reach * k)
        };
        let plot = Plot::new(ui, rect, x, (-self.range_db, 3.0));
        plot.background();
        let place = im.place(if slice { 0 } else { line }, if slice { line } else { 0 });
        let (label, what) = match p.method {
            Method::Sector => (
                format!("range, {name}"),
                format!("echo along the {} line, dB", degrees(p.line_angle(line))),
            ),
            Method::Slice => (
                format!("x, {name}"),
                format!("echo at y = {}, dB", fmt::metres(place[1])),
            ),
            _ => (
                format!("depth z, {name}"),
                format!("echo at x = {}, dB", fmt::metres(place[0])),
            ),
        };
        plot.x_axis(&label, tick_label);
        plot.y_axis(&what);
        if self.truth && self.dots.len() <= 24 {
            let across = |r: f64| 0.6 * Self::beam_width(&im.probe, r);
            for d in &self.dots {
                let w = self.world(d, p);
                let r = norm(w);
                let (off, at) = match p.method {
                    Method::Sector => (r * (w[0].atan2(w[2]) - p.line_angle(line)), r),
                    Method::Slice => (w[1] - place[1], w[0]),
                    _ => (w[0] - place[0], w[2]),
                };
                if off.abs() < across(r) {
                    let c = if plot.pal.dark { TRUTH } else { plot.pal.e };
                    plot.vline_dashed(at * k, Stroke::new(1.0, c));
                }
            }
        }
        let n = if slice { s.w } else { s.h };
        let seen = !matches!(p.method, Method::Sector) || s.got[line];
        if seen {
            let pts = (0..n).map(|i| {
                let at = if slice {
                    line * s.w + i
                } else {
                    i * s.w + line
                };
                let u = (i as f64 + 0.5) / n as f64;
                let db = (s.level[at] - s.zero) as f64;
                (x.0 + u * (x.1 - x.0), db.max(-self.range_db - 5.0))
            });
            plot.line(pts, Stroke::new(1.6, plot.pal.h));
        }
        plot.border();
    }

    /// Add, drag, select, remove.
    fn edit(&mut self, ui: &Ui, plot: &Plot, plan: &Plan, k: f64) -> Option<Pos2> {
        let id = ui.scope_id().with("ultrasound_image_area");
        let resp = ui.interact(plot.frame, id, Sense::click_and_drag());
        let at = |q: Pos2| (plot.x_at(q.x) / k, plot.y_at(q.y) / k);
        let slice = plan.method == Method::Slice;
        let near = |me: &Self, q: Pos2| {
            let far = |d: &Dot| {
                let (a, b) = Self::flat(me.world(d, plan), plan);
                plot.pos(a * k, b * k).distance(q)
            };
            (0..me.dots.len())
                .map(|i| (i, far(&me.dots[i])))
                .filter(|c| c.1 < 11.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|c| c.0)
        };
        if resp.drag_started_by(PointerButton::Primary) {
            let from = ui.input(|i| i.pointer.press_origin());
            self.drag = from.and_then(|q| near(self, q));
            if let Some(i) = self.drag {
                self.selected = i;
            }
        }
        if let (Some(i), Some(q)) = (self.drag, resp.interact_pointer_pos()) {
            if resp.dragged() {
                let (x, y) = at(q.clamp(plot.frame.min, plot.frame.max));
                let least = if slice { -100.0 } else { 0.02 * plan.reach };
                let v = if slice { y + self.base } else { y };
                let (one, zero) = (at(pos2(1.0, 1.0)), at(Pos2::ZERO));
                let round = |axis, x, per_px, least| {
                    let scale = Scale::new(least, 100.0, false, 1e-4, 100.0);
                    under(ui, &resp, axis, x, per_px, &scale)
                };
                let x = round("x", x, one.0 - zero.0, -100.0);
                let v = round("v", v, one.1 - zero.1, least);
                let d = self.dots[i];
                let (dx, dv) = (x - d.x, v - d.v);
                if dx != 0.0 || dv != 0.0 {
                    for o in self.dots.iter_mut().filter(|o| o.group == d.group) {
                        o.x += dx;
                        o.v += dv;
                    }
                    self.edited();
                }
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        if let Some(q) = resp.interact_pointer_pos() {
            let hit = near(self, q);
            if resp.clicked() {
                if let Some(i) = hit {
                    self.selected = i;
                } else {
                    let (x, y) = at(q);
                    let group = 1 + self.dots.iter().map(|d| d.group).max().unwrap_or(0);
                    self.full = self.dots.len() >= DOTS;
                    if !self.full && (slice || y > 0.0) {
                        self.dots.push(Dot {
                            x,
                            v: if slice { y + self.base } else { y },
                            db: 0.0,
                            group,
                        });
                        self.selected = self.dots.len() - 1;
                        self.edited();
                    }
                }
            } else if resp.secondary_clicked() {
                if let Some(i) = hit {
                    self.remove(i);
                }
            }
        }
        let q = resp.hover_pos();
        if let Some(q) = q {
            if near(self, q).is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        q
    }

    fn remove(&mut self, i: usize) {
        let group = self.dots[i].group;
        self.dots.retain(|d| d.group != group);
        (self.selected, self.full) = (0, false);
        self.edited();
    }
}

/// Scatterers as `[x, depth, echo dB, group]`.
fn dots(now: &[Dot], s: &mut Fields) -> Vec<Dot> {
    let now = now.iter().map(|d| [d.x, d.v, d.db, d.group as f64]);
    let rule = List(Each(Num(-1e6..=1e6, "")), DOTS);
    let list: Vec<[f64; 4]> = s.get("points", now.collect(), rule);
    let good = |d: &[f64; 4]| {
        let near = d[..2].iter().all(|x| x.abs() <= AFAR);
        near && ECHO_DB.contains(&d[2]) && d[3] >= 0.0 && d[3].fract() == 0.0
    };
    if s.is_new("points") && !list.iter().all(good) {
        let (lo, hi) = ECHO_DB.into_inner();
        let e =
            format!("holds [x, depth, echo dB, group], up to {AFAR} m away and {lo} to {hi} dB");
        s.refuse("points", &e);
    }
    let dot = |d: &[f64; 4]| Dot {
        x: d[0],
        v: d[1],
        db: d[2],
        group: d[3] as usize,
    };
    list.iter().filter(|d| good(d)).map(dot).collect()
}

fn chips<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, list: &[(T, &str, &str)]) -> bool {
    let mut hit = false;
    ui.horizontal_wrapped(|ui| {
        for &(v, name, about) in list {
            let r = ui.selectable_label(*now == v, name).on_hover_text(about);
            if r.clicked() && *now != v {
                *now = v;
                hit = true;
            }
        }
    });
    hit
}

/// `most`: a word for the top of the range.
fn length(
    ui: &mut Ui,
    v: &mut f64,
    range: (f64, f64),
    name: &str,
    most: Option<(&'static str, &'static str)>,
) {
    let (top, range) = (range.1, range.0..=range.1);
    let mut how = Reads::new("m", range.clone()).shown(move |v| match most {
        Some((m, _)) if v > 0.9975 * top => m.into(),
        _ => fmt::automatic(|| fmt::metres(v)),
    });
    if let Some((_, word)) = most {
        how = how.word(word, top);
    }
    ui.add(slider(v, range).logarithmic(true).text(name).reads(how));
}

impl View for ImageView {
    fn title(&self) -> &'static str {
        "Imaging"
    }

    fn about(&self) -> &'static str {
        "Scan, echoes, reconstructed image"
    }

    fn key(&self) -> &'static str {
        "imaging"
    }

    fn settings(&self, s: &mut Fields, cfg: &Config) -> Box<dyn View> {
        let scenes = [
            (Scene::Point, "point"),
            (Scene::Pair, "pair"),
            (Scene::Phantom, "phantom"),
            (Scene::Plate, "plate"),
            (Scene::Circle, "pipe"),
            (Scene::Rods, "rods"),
            (Scene::Custom, "custom"),
        ];
        let methods = [
            (Method::Sector, "sector"),
            (Method::Planes, "plane-waves"),
            (Method::Total, "total-focus"),
            (Method::One, "one-shot"),
            (Method::Slice, "x-y-slice"),
        ];
        let windows = [(Window::None, "none"), (Window::Hann, "hann")];
        let maps = [(Map::Heat, "heat"), (Map::Grey, "grey")];
        let ways = [(false, "across"), (true, "along")];
        // lengths left out suit the wavelength
        let now = self.settled(cfg);
        let lam = cfg.medium.wavelength(cfg.spec.freq_hz);
        let far = || Num(1e-7..=AFAR, "m");
        let length = |s: &mut Fields, key: &str, now: f64, range: RangeInclusive<f64>| {
            let x = s.get(key, now, far());
            let (lo, hi) = (range.start() * lam, range.end() * lam);
            if s.is_new(key) && !(lo..=hi).contains(&x) {
                let (lo, hi) = (at_least(lo), at_most(hi));
                let e = format!("must be between {lo} and {hi} m at this wavelength; got {x}");
                s.refuse(key, &e);
            }
            x
        };
        let reach = length(s, "range", now.reach, RANGE_WL);
        let depth = length(s, "slice_depth", now.depth, DEPTH_WL);
        let focus = (!now.sends_plane()).then_some(now.focus);
        let focus = s.get("send_focus", focus, Or("plane", far()));
        if let Some(f) = focus.filter(|f| *f < FOCUS.start() * reach && s.is_new("send_focus")) {
            let least = at_least(FOCUS.start() * reach);
            let e = format!("must be \"plane\" or at least {least} m; got {f}");
            s.refuse("send_focus", &e);
        }
        let quiet = Some(now.snr_db).filter(|x| *x < NO_NOISE);
        let snr = s.get("snr_db", quiet, Or("no-noise", Num(SNR_DB, "dB")));
        let scene = s.get("scene", now.scene, OneOf(&scenes));
        let made = scene != Scene::Custom;
        let at = if now.dirty_scene {
            now.laid.map_or(now.reach, |l| l.0)
        } else {
            2.0 * now.base
        };
        let fits = |x: f64| x.clamp(FAR_WL.start() * lam, FAR_WL.end() * lam);
        let at = fits(length(s, "scene_range", fits(at), FAR_WL));
        let chosen = match now.laid {
            Some((_, i)) if now.dirty_scene => i,
            _ => now.selected,
        };
        let chosen = s.get("chosen_point", chosen, Num(0..=DOTS - 1, ""));
        let dots = s.only(!made, "scene = custom", |s| dots(&now.dots, s));
        let last = dots.len().saturating_sub(1);
        if !made && s.is_alone("chosen_point") && chosen > last {
            s.refuse("chosen_point", &format!("must be a point, 0 to {last}"));
        }
        let mut out = Self {
            scene,
            method: s.get("method", now.method, OneOf(&methods)),
            reach,
            half_angle: s.get("half_angle_deg", now.half_angle, Degrees(HALF_ANGLE)),
            lines: s.get("lines", now.lines, Num(LINES, "")),
            planes: s.get("plane_waves", now.planes, Num(PLANES, "")),
            side: s.get("slice_points", now.side, Num(SIDE, "")),
            focus: focus
                .unwrap_or(FOCUS.end() * reach)
                .clamp(FOCUS.start() * reach, FOCUS.end() * reach),
            depth,
            burst: Burst {
                cycles: s.get("burst_cycles", now.burst.cycles, Num(CYCLES, "")),
                band: s.get("bandwidth", now.burst.band, Num(BAND, "")),
            },
            snr_db: snr.unwrap_or(NO_NOISE),
            window: s.get("receive_window", now.window, OneOf(&windows)),
            true_delay: s.get("true_delays", now.true_delay, Flag),
            gap: s.get("pair_gap", now.gap, Num(GAP, "")),
            along: s.get("pair", now.along, OneOf(&ways)),
            tilt: s.get("plate_tilt_deg", now.tilt, Degrees(TILT)),
            range_db: s.get("range_db", now.range_db, Num(RANGE_DB, "dB")),
            map: s.get("colours", now.map, OneOf(&maps)),
            depth_gain: s.get("depth_gain", now.depth_gain, Flag),
            truth: s.get("truth", now.truth, Flag),
            show_ghosts: s.get("ghosts", now.show_ghosts, Flag),
            sweep: s.get("image_seconds", now.sweep, Num(SWEEP, "s")),
            solo: s.get("map_only", now.solo, Flag),
            tuned: now.tuned,
            ..Self::default()
        };
        // a scene picked by hand is laid out for the range on show
        let picked = s.is_alone("scene");
        out.laid = Some(if picked { (reach, 0) } else { (at, chosen) });
        if !made {
            (out.dots, out.base, out.selected) = (dots, 0.5 * at, chosen.min(last));
            (out.dirty_scene, out.laid) = (false, None);
        }
        Box::new(out)
    }

    fn settle(&mut self, cfg: &Config) {
        self.ready_for(cfg);
    }

    fn succeed(&mut self, old: &mut dyn View) {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else {
            return;
        };
        let scene = |v: &Self| (v.scene, v.along, v.gap, v.tilt);
        let custom = self.scene == Scene::Custom;
        self.scene_gen = old.scene_gen;
        if !custom && !old.dirty_scene && scene(self) == scene(old) {
            let (range, chosen) = self.laid.take().unwrap_or((2.0 * old.base, old.selected));
            if range == 2.0 * old.base {
                self.dots = std::mem::take(&mut old.dots);
                let last = self.dots.len().saturating_sub(1);
                (self.base, self.selected) = (old.base, chosen.min(last));
                self.dirty_scene = false;
            } else {
                self.laid = Some((range, chosen));
            }
        }
        if custom && self.dots != old.dots {
            self.scene_gen += 1;
        }
        self.full = old.full && self.dots.len() >= DOTS;
        (self.live, self.next) = (old.live.take(), old.next.take());
        self.stale = std::mem::take(&mut old.stale);
        self.queue = std::mem::take(&mut old.queue);
        (self.rush, self.complete) = (old.rush, old.complete);
        (self.phase, self.last_t) = (old.phase, old.last_t);
        self.last_line = old.last_line;
        self.shown = std::mem::take(&mut old.shown);
        self.facts = std::mem::take(&mut old.facts);
    }

    fn work_out(&mut self, ctx: &ViewCtx) {
        self.ready(ctx);
        let c = ctx.cfg;
        if self.dirty_scene {
            self.make_scene(&Probe::new(&c.spec, &c.medium, &c.dead, 0));
        }
        if self.too_large(c) {
            return;
        }
        let plan = self.plan(c);
        let key = self.key_of(ctx, plan);
        // the image on show may still be of the array before
        if self.live.as_ref().is_none_or(|l| l.0 != key) {
            let probe = Probe::new(&c.spec, &c.medium, &c.dead, c.phase_steps);
            let im = Imager::new(probe, plan, &self.scatterers(&plan));
            self.begin(key, im);
        }
        // a handful of slices, one per frame when drawn
        for _ in 0..8 {
            if !self.measure() {
                break;
            }
        }
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &ViewCtx) {
        self.ready(ctx);
        let lam = ctx.solved.wavelength;
        let line_array = matches!(ctx.cfg.spec.layout, Layout::Line { .. });
        let small = ctx.cfg.spec.layout.len() <= TOTAL_MAX;
        ui.weak("Aims the array itself; the Drive target is not used.");
        ui.label("Scatterers");
        let mut scene = self.scene;
        let hit = chips(
            ui,
            &mut scene,
            &[
                (Scene::Point, "point", "One small reflector"),
                (Scene::Pair, "pair", "Can the array tell them apart?"),
                (Scene::Phantom, "phantom", "Points with widening gaps"),
                (Scene::Plate, "plate", "Flat reflector: a mirror for sound"),
                (Scene::Circle, "pipe", "Round outline"),
                (Scene::Rods, "rods", "Two targets 10° either side"),
            ],
        );
        let mut shape = hit;
        if scene == Scene::Pair {
            ui.horizontal(|ui| {
                shape |= ui
                    .selectable_value(&mut self.along, false, "across")
                    .changed();
                shape |= ui
                    .selectable_value(&mut self.along, true, "along")
                    .changed();
            });
            let s = slider(&mut self.gap, GAP).text("gap ÷ λR/D");
            shape |= ui.add(s.unit("", GAP)).changed();
        }
        if scene == Scene::Plate {
            let s = slider(&mut self.tilt, TILT)
                .text("tilt")
                .reads(crate::panels::degrees(TILT).shown(degrees));
            shape |= ui.add(s).changed();
        }
        if shape {
            self.scene = scene;
            self.dirty_scene = true;
            self.full = false;
        }
        ui.weak("Click adds, drag moves, right-click removes.");
        if self.full {
            warn(
                ui,
                format!("A project holds {DOTS} points and this one is full."),
            );
        }
        if let Some(d) = self.dots.get(self.selected).copied() {
            ui.horizontal(|ui| {
                let mut db = d.db;
                let s = slider(&mut db, ECHO_DB).suffix(" dB");
                if ui.add(s.text("echo").unit("dB", ECHO_DB)).changed() {
                    for o in self.dots.iter_mut().filter(|o| o.group == d.group) {
                        o.db = db;
                    }
                    self.edited();
                }
            });
        }
        ui.separator();
        ui.label("Method");
        ui.horizontal_wrapped(|ui| {
            let list = [
                (Method::Sector, "sector", true, "One focused shot per line"),
                (
                    Method::Planes,
                    "plane waves",
                    true,
                    "Few tilted shots, summed: fast",
                ),
                (
                    Method::Total,
                    "total focus",
                    small,
                    "Each element fires alone; sharp everywhere",
                ),
                (
                    Method::One,
                    "one shot",
                    true,
                    "Middle element fires, all listen: one-way beams",
                ),
                (
                    Method::Slice,
                    "x–y slice",
                    !line_array,
                    "C-scan: one shot per point",
                ),
            ];
            for (m, name, ok, about) in list {
                let r = ui.add_enabled(ok, egui::Button::selectable(self.method == m, name));
                let why = if m == Method::Total {
                    "Up to 128 elements"
                } else {
                    "Needs a 2-D array"
                };
                let r = r.on_hover_text(about).on_disabled_hover_text(why);
                if r.clicked() {
                    self.method = m;
                }
            }
        });
        if let Some(why) = self.fallback(ctx.cfg) {
            warn(ui, format!("Shown is a sector scan: {why}."));
        }
        let method = self.method_for(ctx.cfg);
        if method == Method::Slice {
            length(
                ui,
                &mut self.depth,
                (DEPTH_WL.start() * lam, DEPTH_WL.end() * lam),
                "slice depth",
                None,
            );
        } else {
            let mut reach = self.reach;
            length(
                ui,
                &mut reach,
                (RANGE_WL.start() * lam, RANGE_WL.end() * lam),
                "range",
                None,
            );
            self.set_reach(reach);
        }
        let follow = self.follows_scan(ctx.cfg);
        ui.add_enabled(
            follow.is_none(),
            slider(&mut self.half_angle, HALF_ANGLE)
                .text("view angle")
                .reads(
                    crate::panels::degrees(HALF_ANGLE)
                        .shown(|v| format!("±{:.0}°", v.to_degrees())),
                ),
        );
        if let Some(half) = follow {
            let text = format!(
                "Not used now: the view follows the scan, ±{}.",
                degrees(half)
            );
            note(ui, text);
        }
        match method {
            Method::Sector => {
                ui.add(crate::panels::plain(&mut self.lines, LINES, "lines"));
                let r = self.reach;
                length(
                    ui,
                    &mut self.focus,
                    (FOCUS.start() * r, FOCUS.end() * r),
                    "send focus",
                    Some(("∞ (plane)", "plane")),
                );
            }
            Method::Planes => {
                ui.add(crate::panels::plain(
                    &mut self.planes,
                    PLANES,
                    "plane waves",
                ));
            }
            Method::Slice => {
                ui.add(crate::panels::plain(
                    &mut self.side,
                    SIDE,
                    "points per side",
                ));
            }
            Method::Total | Method::One => {}
        }
        ui.separator();
        ui.label("Pulse");
        ui.add(
            slider(&mut self.burst.cycles, CYCLES)
                .logarithmic(true)
                .text("burst, cycles")
                .reads(Reads::new("cycles", CYCLES).fixed(1)),
        );
        ui.add(
            slider(&mut self.burst.band, BAND)
                .logarithmic(true)
                .text("bandwidth")
                .reads(Reads::new("%", BAND).per(0.01).shown(fmt::percent)),
        )
        .on_hover_text("Transducer, −6 dB, one way. 40 kHz parts: 3 to 5 %.");
        ui.checkbox(&mut self.true_delay, "true time delays")
            .on_hover_text("Off: phase shifts only, as with a shared burst gate.");
        ui.add(
            slider(&mut self.snr_db, SNR_DB).text("SNR").reads(
                Reads::new("dB", SNR_DB)
                    .word("no noise", NO_NOISE)
                    .shown(|v| match v >= NO_NOISE {
                        true => "no noise".into(),
                        false => format!("{v:.0} dB"),
                    }),
            ),
        )
        .on_hover_text("Strongest echo at one receiver, before summing.");
        ui.horizontal(|ui| {
            ui.label("Receive window");
            ui.selectable_value(&mut self.window, Window::None, "none");
            ui.selectable_value(&mut self.window, Window::Hann, "Hann");
        });
        ui.separator();
        ui.label("Display");
        let range = slider(&mut self.range_db, RANGE_DB).text("dynamic range, dB");
        ui.add(range.unit("dB", RANGE_DB));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.map, Map::Heat, "heat");
            ui.selectable_value(&mut self.map, Map::Grey, "grey");
            ui.checkbox(&mut self.depth_gain, "depth gain")
                .on_hover_text("Undo spreading and absorption, noise too.");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.truth, "truth");
            ui.checkbox(&mut self.show_ghosts, "ghosts")
                .on_hover_text("Grating-lobe copies, predicted from the pitch.");
        });
        if follow.is_none() {
            let sweep = slider(&mut self.sweep, SWEEP).text("s per image");
            ui.add(sweep.unit("s", SWEEP));
        }
    }

    fn show(&mut self, ui: &mut Ui, ctx: &ViewCtx) {
        self.ready(ctx);
        let mut plan = self.plan(ctx.cfg);
        if self.dirty_scene {
            let c = ctx.cfg;
            self.make_scene(&Probe::new(&c.spec, &c.medium, &c.dead, 0));
        }
        let outer = ui.available_rect_before_wrap();
        ui.allocate_rect(outer, Sense::hover());
        if self.too_large(ctx.cfg) {
            let font = FontId::proportional(14.0);
            let text = "The array is too many wavelengths wide to image.\n\
                        Lower the frequency or the pitch.";
            ui.painter().text(
                outer.center(),
                Align2::CENTER_CENTER,
                text,
                font,
                ctx.pal.ink,
            );
            return;
        }
        let low = if self.solo {
            // the gap below stays as margin
            -MARGIN_BOTTOM - 12.0
        } else {
            (0.2 * outer.height()).clamp(70.0, 150.0)
        };
        // pictures name the axis above the map
        let quiet = ctx.pal.look.quiet;
        let above = if quiet { 18.0 } else { MARGIN_TOP };
        let frame = Rect::from_min_max(
            pos2(outer.left() + MARGIN_LEFT, outer.top() + above),
            pos2(
                outer.right() - 50.0,
                outer.bottom() - low - 2.0 * MARGIN_BOTTOM - 12.0,
            ),
        );
        if frame.width() < 80.0 || frame.height() < 60.0 {
            return;
        }
        // the shown image may lag the controls
        let shown = self.live.as_ref().map_or(plan, |l| l.1.plan);
        let (k, name) = unit(shown.reach);
        let half = shown.half_width() * k;
        let slice = shown.method == Method::Slice;
        let plot = if slice {
            equal_plot(ui, frame, (-half, half), (-half, half))
        } else {
            let far = shown.reach * k;
            equal_plot(ui, frame, (-half, half), (far, -0.03 * far))
        };
        let hover = self.edit(ui, &plot, &shown, k);
        if self.live.is_none() {
            plan = self.plan(ctx.cfg);
        }
        self.work(ui, ctx, plan);
        let paint = self.painting();
        if self.shown.paint != paint {
            if let Some((_, im)) = &self.live {
                self.shown.make_gain(im, self.depth_gain);
                let fresh = self.shown.paint.is_none();
                self.restyle(ui, fresh);
            }
        }
        let Some((_, im)) = &self.live else {
            return;
        };
        plot.background();
        plot.x_axis(&format!("x, {name}"), tick_label);
        let upright = if slice {
            format!("y, {name}")
        } else {
            format!("depth z, {name}")
        };
        if quiet {
            plot.y_axis("");
            let at = frame.left_top() + vec2(-30.0, -4.0);
            let font = FontId::proportional(12.0);
            plot.painter()
                .text(at, Align2::LEFT_BOTTOM, upright, font, plot.pal.ink);
        } else {
            plot.y_axis(&upright);
        }
        if im.plan == shown {
            self.paint_image(&plot, im, k);
            self.paint_array(&plot, ctx, im, k);
            self.paint_beam(&plot, im, k);
            self.paint_marks(&plot, im, k);
        } else {
            // axes catch up next frame
            ui.ctx().request_repaint();
        }
        plot.border();
        if !quiet {
            plot.boxed_text(
                frame.left_bottom() + vec2(6.0, -4.0),
                Align2::LEFT_BOTTOM,
                "Point scatterers, single scattering",
                plot.pal.weak,
            );
        }
        if let Some((_, next)) = &self.next {
            let part = next.taken as f64 / next.shots() as f64;
            let text = format!("updating, {:.0} %", 100.0 * part);
            let at = pos2(frame.center().x, frame.top() + 4.0);
            plot.boxed_text(at, Align2::CENTER_TOP, &text, plot.pal.mark);
        }
        if let Some(q) = hover {
            let (x, y) = (plot.x_at(q.x) / k, plot.y_at(q.y) / k);
            let text = if slice {
                format!("x {}  y {}", fmt::metres(x), fmt::metres(y))
            } else {
                let r = x.hypot(y);
                format!("{} at {}", fmt::metres(r), degrees(x.atan2(y)))
            };
            let at = frame.right_top() + vec2(-6.0, 4.0);
            plot.boxed_text(at, Align2::RIGHT_TOP, &text, plot.pal.ink);
        }
        self.scale_bar(ui, frame, &plot.pal);
        if self.solo {
            return;
        }
        let line = self.a_line(&plot, im, k, hover);
        let below = Rect::from_min_max(
            pos2(frame.left(), outer.bottom() - low - MARGIN_BOTTOM),
            pos2(frame.right(), outer.bottom() - MARGIN_BOTTOM),
        );
        self.paint_a_scan(ui, below, im, line);
    }

    fn readout(&self, ctx: &ViewCtx) -> Vec<(String, String)> {
        let plan = self.plan(ctx.cfg);
        let Some((_, im)) = &self.live else {
            return Vec::new();
        };
        let probe = &im.probe;
        let mut out: Vec<(String, String)> = Vec::new();
        let mut row = |a: &str, b: String| out.push((a.into(), b));
        let method = match plan.method {
            Method::Sector => "sector",
            Method::Planes => "plane waves",
            Method::Total => "total focus",
            Method::One => "one shot",
            Method::Slice => "x–y slice",
        };
        let why = self.fallback(ctx.cfg);
        let why = why.map_or(String::new(), |why| format!(": {why}"));
        row("Method", format!("{method}{why}"));
        let by = match self.follows_scan(ctx.cfg) {
            Some(_) => ", from the scan",
            None => "",
        };
        row("View angle", format!("±{}{by}", degrees(plan.half_angle)));
        let f = &self.facts;
        let width = |w: Option<f64>| match w {
            Some(w) if w.is_finite() => fmt::metres(w),
            Some(_) => "not resolved".into(),
            None => "…".into(),
        };
        if !self.dots.is_empty() {
            let r = norm(f.at);
            row("Point at", fmt::metres(r));
            row("Lateral, −6 dB", width(f.lateral));
            row("  estimate λR/D", fmt::metres(Self::beam_width(probe, r)));
            row("Axial, −6 dB", width(f.axial));
        }
        let band = plan.burst.bandwidth(probe.freq);
        row("  estimate c/2B", fmt::metres(0.5 * probe.c / band));
        row("Echo bandwidth B", fmt::si(band, "Hz"));
        let listen = plan.listen(probe.c);
        let shots = plan.shots(probe);
        row("Listen per shot", fmt::si(listen, "s"));
        row("Shots per image", shots.to_string());
        row("Time per image", fmt::si(listen * shots as f64, "s"));
        row(
            "Fastest rate",
            format!("{} image/s", fmt::sig(1.0 / (listen * shots as f64), 3)),
        );
        row("Unambiguous to", fmt::metres(0.5 * probe.c * listen));
        // cannot hear while the pulse rings
        let blind = 0.5 * probe.c * plan.burst.duration(probe.freq);
        row("Blind below about", fmt::metres(blind));
        if plan.method == Method::Sector {
            // two-way aperture 2D sets the spacing
            let need = 4.0 * plan.half_angle.sin() * probe.width(0) / probe.wavelength();
            row("Lines needed", format!("{}", need.ceil() as usize + 1));
        }
        if let Some((g, db)) = f.ghost {
            let a = g[0].hypot(g[1]).atan2(g[2]).copysign(g[0]);
            row(
                "Its strongest ghost",
                format!("{} dB at {}", fmt::fixed(db, 0), degrees(a)),
            );
        } else if f.done {
            row("Its strongest ghost", "none in view".into());
        }
        out
    }

    fn set(&mut self, key: &str, value: &str) {
        // lengths follow the wavelength first
        self.wanted.push((key.into(), value.into()));
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl ImageView {
    /// One named setting.
    fn adjust(&mut self, key: &str, value: &str) {
        match (key, num(value), on(value)) {
            ("method", ..) => {
                self.method = match value {
                    "sector" => Method::Sector,
                    "planes" => Method::Planes,
                    "total" => Method::Total,
                    "one" => Method::One,
                    "slice" => Method::Slice,
                    _ => self.method,
                }
            }
            ("scene", ..) => {
                let scene = match value {
                    "point" => Scene::Point,
                    "pair" => Scene::Pair,
                    "phantom" => Scene::Phantom,
                    "plate" => Scene::Plate,
                    "pipe" => Scene::Circle,
                    "rods" => Scene::Rods,
                    _ => return,
                };
                self.choose(scene, self.method);
            }
            ("map", ..) => {
                self.map = if value == "grey" {
                    Map::Grey
                } else {
                    Map::Heat
                }
            }
            ("pane", ..) => self.solo = value == "map",
            ("range", Some(v), _) => self.range_db = v.clamp(10.0, 80.0),
            ("reach", Some(v), _) if v > 0.0 => {
                self.reach = v * 1e-3;
                self.focus = self.focus.min(self.reach);
                self.dirty_scene = true;
            }
            ("angle", Some(v), _) => self.half_angle = v.to_radians().clamp(0.1, 1.3),
            ("cycles", Some(v), _) => self.burst.cycles = v.clamp(1.0, 64.0),
            ("band", Some(v), _) => self.burst.band = v.clamp(0.01, 1.0),
            ("snr", Some(v), _) => self.snr_db = v,
            ("truth", _, Some(v)) => self.truth = v,
            ("ghosts", _, Some(v)) => self.show_ghosts = v,
            _ => {}
        }
    }

    /// Recolour what is already scanned.
    fn restyle(&mut self, ui: &Ui, fresh: bool) {
        let Some((_, im)) = &self.live else {
            return;
        };
        let lines = im.plan.method == Method::Sector;
        if fresh && !self.shown.got.contains(&true) {
            self.shown
                .repaint(ui, self.map, self.range_db, lines, &self.pal);
            self.shown.paint = self.painting();
            return;
        }
        let seen: Vec<usize> = (0..self.shown.got.len())
            .filter(|&i| self.shown.got[i])
            .collect();
        self.refresh(ui, if im.compounds() { None } else { Some(seen) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::Setup;

    struct Rig {
        egui: egui::Context,
        setup: Setup,
        view: ImageView,
        time: f64,
    }

    impl Rig {
        fn new(cfg: Config) -> Self {
            let mut setup = Setup::default();
            setup.cfg = cfg;
            Self {
                egui: egui::Context::default(),
                setup,
                view: ImageView::default(),
                time: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 1.0 / 60.0;
            self.setup.clock.t += 1.0 / 60.0;
            self.setup.solve();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 800.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (st, view) = (&self.setup, &mut self.view);
            let out = self.egui.run_ui(input, |ui| {
                let ctx = ViewCtx {
                    cfg: &st.cfg,
                    solved: st.solved(),
                    geometry_gen: st.geometry_gen,
                    drive_gen: st.drive_gen,
                    t: st.clock.t,
                    playing: st.clock.playing,
                    scan_phase: st.scan_phase(),
                    pal: Palette::of(ui),
                    interacting: ui.input(|i| i.pointer.any_down()),
                };
                egui::CentralPanel::default().show(ui, |ui| view.show(ui, &ctx));
            });
            out.drop_without_applying_deltas();
        }

        /// Frames until the image is current.
        fn settle(&mut self, most: usize) -> usize {
            for i in 0..most {
                self.frame(Vec::new());
                let v = &self.view;
                if v.complete && v.next.is_none() && v.facts.done && v.queue.is_empty() {
                    return i + 1;
                }
            }
            panic!("not done after {most} frames");
        }

        fn method(&self) -> Method {
            self.view.live.as_ref().unwrap().1.plan.method
        }
    }

    fn medical() -> Config {
        let mut setup = Setup::default();
        let mut views = crate::Views::default();
        (crate::PRESETS[2].apply)(&mut setup, &mut views);
        setup.cfg
    }

    /// Half of the 2.5 s of a sweep: the beam stands in the middle, as does the echo below.
    #[test]
    fn a_clock_at_rest_puts_the_line_in_its_place() {
        for (t, want) in [(0.0, 0), (1.25, 50), (2.4, 96), (3.75, 50)] {
            let mut r = Rig::new(medical());
            r.view.choose(Scene::Phantom, Method::Sector);
            r.setup.clock.playing = false;
            // the rig adds a frame's time
            r.setup.clock.t = t - 1.0 / 60.0;
            r.frame(Vec::new());
            assert!(
                r.view.last_line.abs_diff(want) <= 1,
                "{t}: {}",
                r.view.last_line
            );
        }
    }

    #[test]
    fn every_method_completes() {
        let slice = Method::Slice;
        for (cfg, last) in [(Config::default(), slice), (medical(), Method::Total)] {
            let mut rig = Rig::new(cfg);
            rig.view.snr_db = NO_NOISE;
            // paced: one image per sweep
            let first = rig.settle(400);
            assert!((60..=200).contains(&first), "{first}");
            for m in [Method::Planes, Method::Total, last, Method::Sector] {
                rig.view.method = m;
                rig.frame(Vec::new());
                let n = rig.settle(1500);
                println!("{m:?}: {n} frames");
                assert_eq!(rig.method(), m);
            }
        }
    }

    /// CPU milliseconds of this thread; Linux.
    fn cpu_ms() -> f64 {
        let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
        let ns: f64 = text.split_whitespace().next().unwrap().parse().unwrap();
        ns / 1e6
    }

    /// Mean CPU per frame while busy.
    #[test]
    #[ignore = "timing report, run by hand"]
    fn image_cost() {
        let mut big = Config::default();
        big.spec.layout = Layout::Grid { nx: 20, ny: 20 };
        let mut long = medical();
        long.spec.layout = Layout::Line { n: 128 };
        for (name, cfg, method, scene) in [
            (
                "air sector",
                Config::default(),
                Method::Sector,
                Scene::Phantom,
            ),
            (
                "air slice",
                Config::default(),
                Method::Slice,
                Scene::Phantom,
            ),
            ("400 sector pipe", big, Method::Sector, Scene::Circle),
            ("64 total", medical(), Method::Total, Scene::Phantom),
            ("128 planes", long.clone(), Method::Planes, Scene::Phantom),
            ("128 total", long, Method::Total, Scene::Circle),
        ] {
            let t = cpu_ms();
            for _ in 0..40 {
                let mut rig = Rig::new(cfg.clone());
                rig.view.choose(scene, method);
                rig.frame(Vec::new());
            }
            let start = (cpu_ms() - t) / 40.0;
            let mut rig = Rig::new(cfg);
            rig.view.choose(scene, method);
            rig.setup.clock.playing = false;
            let t = cpu_ms();
            let mut n = 0;
            while !rig.view.complete && n < 3000 {
                rig.frame(Vec::new());
                n += 1;
            }
            let busy = (cpu_ms() - t) / n as f64;
            println!("{name:<16} first {start:.1} ms, busy {busy:.1} ms × {n} frames");
        }
    }

    #[test]
    fn lengths_follow_the_wavelength() {
        let mut rig = Rig::new(Config::default());
        rig.frame(Vec::new());
        assert!((0.9..1.2).contains(&rig.view.reach));
        // user edits survive small changes
        rig.view.reach = 0.7;
        rig.setup.cfg.spec.freq_hz = 50e3;
        rig.frame(Vec::new());
        assert_eq!(rig.view.reach, 0.7);
        rig.setup.cfg = medical();
        rig.frame(Vec::new());
        assert!((0.05..0.08).contains(&rig.view.reach));
    }

    /// A pipe wall seen edge-on stays dark.
    #[test]
    fn pipe_shines_only_where_it_faces_the_array() {
        let mut rig = Rig::new(medical());
        rig.view.choose(Scene::Circle, Method::Sector);
        rig.view.snr_db = 60.0;
        for _ in 0..500 {
            rig.frame(Vec::new());
        }
        assert!(rig.view.complete && rig.view.facts.done);
        rig.view.snr_db = NO_NOISE;
        rig.frame(Vec::new());
        rig.settle(600);
        let v = &rig.view;
        let im = &v.live.as_ref().unwrap().1;
        let level = |x: f64, z: f64| {
            let near = |i: usize| {
                let p = im.place(i % im.w, i / im.w);
                (p[0] - x).hypot(p[2] - z) < 0.6e-3
            };
            let peak = (0..im.iq.len()).filter(|&i| near(i));
            peak.map(|i| v.shown.level[i]).fold(f32::MIN, f32::max)
        };
        let (a, mid) = (0.07 * v.reach, v.base);
        let (front, side) = (level(0.0, mid - a), level(a, mid));
        assert!(side < front - 10.0, "{side} vs {front}");
    }

    #[test]
    fn impossible_methods_fall_back() {
        let mut rig = Rig::new(medical());
        rig.view.method = Method::Slice;
        rig.frame(Vec::new());
        assert_eq!(rig.method(), Method::Sector);
        let mut cfg = Config::default();
        cfg.spec.layout = Layout::Grid { nx: 16, ny: 16 };
        let mut rig = Rig::new(cfg);
        rig.view.method = Method::Total;
        rig.frame(Vec::new());
        assert_eq!(rig.method(), Method::Sector);
    }

    #[test]
    fn click_adds_and_drag_moves() {
        let mut rig = Rig::new(Config::default());
        rig.view.scene = Scene::Point;
        rig.frame(Vec::new());
        let press = |at: Pos2, pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let at = pos2(300.0, 300.0);
        rig.frame(vec![egui::Event::PointerMoved(at)]);
        rig.frame(vec![press(at, true)]);
        rig.frame(vec![press(at, false)]);
        assert_eq!(rig.view.dots.len(), 2);
        let old = rig.view.dots[1];
        rig.time += 1.0;
        let to = at + vec2(60.0, 40.0);
        rig.frame(vec![press(at, true)]);
        rig.frame(vec![egui::Event::PointerMoved(at + vec2(20.0, 10.0))]);
        rig.frame(vec![egui::Event::PointerMoved(to)]);
        rig.frame(vec![press(to, false)]);
        let new = rig.view.dots[1];
        assert_eq!(rig.view.dots.len(), 2);
        assert!(new.x > old.x + 0.05 && new.v > old.v + 0.03, "{new:?}");
        assert_eq!(rig.view.scene, Scene::Custom);
    }
}
