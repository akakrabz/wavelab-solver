//! What the tab holds: the scene, the air, how to solve it and what to look at.

use lab_ui::scene3d::{Camera, CameraPreset, V3};
use lab_ui::Clock;
use mic_array::Echoes;
use parts::{Detail, Part, Port, Scene, Shape};
use sound_solver::{Air, Method};
use std::cmp::Ordering;

use crate::study_view::Study;

/// One view of the tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Scene,
    Pattern,
    Array,
    Study,
}

impl View {
    pub const WORDS: [(View, &'static str); 4] = [
        (View::Scene, "scene"),
        (View::Pattern, "pattern"),
        (View::Array, "array"),
        (View::Study, "study"),
    ];

    pub fn title(self) -> &'static str {
        match self {
            View::Scene => "Scene",
            View::Pattern => "Pattern",
            View::Array => "Array",
            View::Study => "Study",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            View::Scene => "The board with its parts, and the sound on and around it",
            View::Pattern => "What one microphone hears from every direction",
            View::Array => "What all microphones together make of one echo",
            View::Study => "What becomes of the array as sizes change",
        }
    }
}

/// How fine the mesh is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fineness {
    Coarse,
    #[default]
    Medium,
    Fine,
    /// As fine as so many unknowns allow.
    Limit,
}

impl Fineness {
    pub const WORDS: [(Fineness, &'static str); 4] = [
        (Fineness::Coarse, "coarse"),
        (Fineness::Medium, "medium"),
        (Fineness::Fine, "fine"),
        (Fineness::Limit, "limit"),
    ];

    /// Edges per wavelength.
    pub fn per_wave(self) -> f64 {
        match self {
            Fineness::Coarse => 4.0,
            Fineness::Medium | Fineness::Limit => 6.0,
            Fineness::Fine => 8.0,
        }
    }
}

/// Whose sound is on show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    /// The chosen microphone sends.
    #[default]
    One,
    /// All of them, steered.
    Array,
}

impl Sound {
    pub const WORDS: [(Sound, &'static str); 2] =
        [(Sound::One, "microphone"), (Sound::Array, "array")];
}

/// What the colours on the surface and in the slice say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colours {
    /// How loud, in dB.
    #[default]
    Level,
    /// The wave itself, moving.
    Wave,
}

impl Colours {
    pub const WORDS: [(Colours, &'static str); 2] =
        [(Colours::Level, "level"), (Colours::Wave, "wave")];
}

/// What the scene view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Show {
    /// Pressure on the surface.
    pub surface: bool,
    pub colours: Colours,
    pub range_db: f64,
    pub mesh: bool,
    pub names: bool,
}

impl Default for Show {
    fn default() -> Self {
        Self {
            surface: true,
            colours: Colours::Level,
            range_db: 40.0,
            mesh: false,
            names: true,
        }
    }
}

/// Direction that a slice stands across.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Across {
    X,
    #[default]
    Y,
    Z,
}

impl Across {
    pub const WORDS: [(Across, &'static str); 3] =
        [(Across::X, "y-z"), (Across::Y, "x-z"), (Across::Z, "x-y")];
}

/// The slice through the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub on: bool,
    pub across: Across,
    /// Place of the plane, metres.
    pub at: f64,
    /// How far it reaches past the board, metres.
    pub reach: f64,
    /// Borders of the tiles it is made of.
    pub tiles: bool,
}

impl Default for Slice {
    fn default() -> Self {
        Self {
            on: true,
            across: Across::Y,
            at: 0.03,
            reach: 0.04,
            tiles: false,
        }
    }
}

/// What the pattern view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatternLook {
    /// A balloon, or a map over direction.
    pub balloon: bool,
    pub range_db: f64,
    /// Beside the same microphone on a large plate.
    pub plate: bool,
}

impl Default for PatternLook {
    fn default() -> Self {
        Self {
            balloon: true,
            range_db: 30.0,
            plate: true,
        }
    }
}

/// Weights over the array for the plain and the calibrated sum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weights {
    Even,
    Hann,
    Hamming,
    /// All side lobes 30 dB down.
    #[default]
    Chebyshev,
}

impl Weights {
    pub const WORDS: [(Weights, &'static str); 4] = [
        (Weights::Even, "even"),
        (Weights::Hann, "hann"),
        (Weights::Hamming, "hamming"),
        (Weights::Chebyshev, "chebyshev"),
    ];
}

/// Where the echoes come from that a survey goes through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whence {
    /// Whence in front of the board.
    #[default]
    Front,
    /// Almost in its plane, over the edge beside the microphones.
    Along,
}

impl Whence {
    pub const WORDS: [(Whence, &'static str); 2] = [
        (Whence::Front, "in-front"),
        (Whence::Along, "along-the-board"),
    ];

    pub fn echoes(self, scene: &Scene) -> Echoes {
        match self {
            Whence::Front => Echoes::default(),
            Whence::Along => Echoes::along_board(scene),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Whence::Front => "from in front",
            Whence::Along => "along the board",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Whence::Front => "±50° along the line, tilted up to 30° either way",
            Whence::Along => {
                "±50° along the line, tilted 75° to 90° over the edge beside the microphones"
            }
        }
    }
}

/// What the array view shows, and where the echo comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrayLook {
    /// Along the line of microphones, from straight ahead, radians.
    pub angle: f64,
    /// About that line, radians.
    pub tilt: f64,
    pub plain: bool,
    pub calibrated: bool,
    pub sharp: bool,
    /// The same without anything around the microphones.
    pub ideal: bool,
    /// Echoes of the survey, and of a study.
    pub echoes: Whence,
    pub weights: Weights,
    /// Noise that the sharp way reckons with, dB below the echo at one microphone.
    pub loading: f64,
    pub range_db: f64,
}

impl Default for ArrayLook {
    fn default() -> Self {
        Self {
            angle: 20f64.to_radians(),
            tilt: 0.0,
            plain: true,
            calibrated: true,
            sharp: true,
            ideal: true,
            echoes: Whence::default(),
            weights: Weights::default(),
            loading: 20.0,
            range_db: 40.0,
        }
    }
}

/// Everything a person sets.
#[derive(Clone, Debug)]
pub struct Setup {
    pub scene: Scene,
    pub frequency: f64,
    /// Degrees Celsius.
    pub temperature: f64,
    /// Speed of sound if it does not follow the temperature.
    pub speed: Option<f64>,
    pub fineness: Fineness,
    /// Most unknowns, for [`Fineness::Limit`].
    pub unknowns: usize,
    pub method: Method,
    pub view: View,
    pub sound: Sound,
    /// Name of the chosen microphone; empty if there is none.
    pub mic: String,
    pub show: Show,
    pub slice: Slice,
    pub pattern: PatternLook,
    pub array: ArrayLook,
    pub study: Study,
    pub camera: Camera,
    /// Camera of the balloon.
    pub turntable: Camera,
    /// In periods.
    pub clock: Clock,
}

/// Units of the 3-D view per metre: it counts in millimetres.
pub const VIEW: f32 = 1e3;

/// A point of the scene in the 3-D view.
pub fn seen(p: parts::V3) -> V3 {
    V3::from_f64(p.map(|x| x * f64::from(VIEW)))
}

/// The balloon's camera, for a unit sphere.
pub fn turntable() -> Camera {
    let mut c = Camera::new(V3::Z * 0.22, -1.05, 0.42, 3.7);
    (c.min_distance, c.max_distance) = (1.0, 40.0);
    c
}

/// Sees all of the board.
pub fn camera(scene: &Scene) -> Camera {
    let (yaw, pitch) = CameraPreset::Iso.angles();
    let [w, d] = ground(scene).map_or([0.1, 0.1], |b| b.1);
    let far = (1.55 * w.hypot(d)).clamp(0.02, 3.0) as f32 * VIEW;
    let mut c = Camera::new(V3::Z * (0.045 * far), yaw - 1.75, pitch, far);
    (c.min_distance, c.max_distance) = (NEAREST, FARTHEST);
    c.set_home();
    c
}

pub(crate) const NEAREST: f32 = 5.0;
pub(crate) const FARTHEST: f32 = 5000.0;

/// Middle, width and depth of the board, or of the bodies if one of them is the board.
pub fn ground(scene: &Scene) -> Option<([f64; 2], [f64; 2])> {
    if let Some((b, size)) = board(scene) {
        return Some(([b.x, b.y], size));
    }
    let mut ends: Option<([f64; 2], [f64; 2])> = None;
    for p in &scene.parts {
        let Shape::Body { surface, scale, .. } = &p.shape else {
            continue;
        };
        for q in &surface.nodes {
            let (s, c) = p.turn.sin_cos();
            let [x, y] = [q[0] * scale, q[1] * scale];
            let at = [p.x + x * c - y * s, p.y + x * s + y * c];
            let (lo, hi) = ends.get_or_insert((at, at));
            for k in 0..2 {
                lo[k] = lo[k].min(at[k]);
                hi[k] = hi[k].max(at[k]);
            }
        }
    }
    let (lo, hi) = ends?;
    Some((
        [0, 1].map(|k| 0.5 * (lo[k] + hi[k])),
        [0, 1].map(|k| hi[k] - lo[k]),
    ))
}

/// The board and its width and depth.
pub fn board(scene: &Scene) -> Option<(&Part, [f64; 2])> {
    scene.parts.iter().find_map(|p| match p.shape {
        Shape::Board { width, depth, .. } => Some((p, [width, depth])),
        _ => None,
    })
}

impl Default for Setup {
    fn default() -> Self {
        let scene = Scene::bat16();
        Self {
            camera: camera(&scene),
            turntable: turntable(),
            scene,
            frequency: 40e3,
            temperature: 20.0,
            speed: None,
            fineness: Fineness::Medium,
            unknowns: 10_000,
            method: Method::Auto,
            view: View::Scene,
            sound: Sound::One,
            mic: "m8".into(),
            show: Show::default(),
            slice: Slice::default(),
            pattern: PatternLook::default(),
            array: ArrayLook::default(),
            study: Study::default(),
            clock: Clock::new(0.5),
        }
    }
}

pub use mic_array::air;

/// All that a solve depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct Inputs {
    pub scene: Scene,
    pub air: Air,
    pub frequency: f64,
    pub detail: Detail,
    pub method: Method,
}

impl Setup {
    pub fn air(&self) -> Air {
        let mut air = air(self.temperature);
        if let Some(c) = self.speed {
            air.c = c;
        }
        air
    }

    pub fn wavelength(&self) -> f64 {
        self.air().c / self.frequency
    }

    pub fn detail(&self) -> Detail {
        let per_wave = match self.fineness {
            Fineness::Limit => self.widest(),
            f => f.per_wave(),
        };
        self.detail_of(per_wave)
    }

    fn detail_of(&self, per_wave: f64) -> Detail {
        crate::work::detail(&self.scene, self.air().c, self.frequency, per_wave)
    }

    /// Edges per wavelength that the limit on unknowns allows.
    fn widest(&self) -> f64 {
        let (mut lo, mut hi) = (1.0, 30.0);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if crate::work::expected(&self.scene, &self.detail_of(mid)) > self.unknowns {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        // the same for a while as one drags a part
        (lo * 20.0).floor() / 20.0
    }

    pub fn inputs(&self) -> Inputs {
        // 9 mm typed and 9 mm worked out are the same: to a millionth of a millimetre
        let round = |x: &mut f64| *x = (*x * 1e9).round() / 1e9;
        let mut scene = self.scene.clone();
        for p in &mut scene.parts {
            p.sizes().into_iter().for_each(|(_, x)| round(x));
        }
        for p in &mut scene.ports {
            [&mut p.x, &mut p.y, &mut p.radius]
                .into_iter()
                .for_each(round);
        }
        let even = Self {
            scene,
            ..self.clone()
        };
        let detail = even.detail();
        Inputs {
            scene: even.scene,
            air: self.air(),
            frequency: self.frequency,
            detail,
            method: self.method,
        }
    }

    /// Index of the chosen microphone.
    pub fn chosen(&self) -> Option<usize> {
        self.scene.ports.iter().position(|p| p.name == self.mic)
    }

    /// Parts in the order of their names, and a microphone chosen if there is any.
    pub fn settle(&mut self) {
        let first = |p: &Part| !matches!(p.shape, Shape::Board { .. });
        let by = |a: &Part, b: &Part| first(a).cmp(&first(b)).then(natural(&a.name, &b.name));
        if !self.scene.parts.is_sorted_by(|a, b| by(a, b).is_le()) {
            self.scene.parts.sort_by(by);
        }
        let by = |a: &Port, b: &Port| natural(&a.name, &b.name);
        if !self.scene.ports.is_sorted_by(|a, b| by(a, b).is_le()) {
            self.scene.ports.sort_by(by);
        }
        if self.chosen().is_none() {
            let ports = &self.scene.ports;
            let middle = ports.get((ports.len().max(1) - 1) / 2);
            self.mic = middle.map(|p| p.name.clone()).unwrap_or_default();
        }
    }

    /// Another scene, seen whole.
    pub fn show_scene(&mut self, scene: Scene) {
        self.scene = scene;
        self.settle();
        let (flat, pose) = (self.camera.projection, (self.camera.yaw, self.camera.pitch));
        self.camera = camera(&self.scene);
        self.camera.projection = flat;
        (self.camera.yaw, self.camera.pitch) = pose;
        self.slice.at = self.slice_through_mic();
    }

    /// Where the slice cuts the chosen microphone.
    pub fn slice_through_mic(&self) -> f64 {
        let port = self.chosen().map(|i| &self.scene.ports[i]);
        match (self.slice.across, port) {
            (Across::X, Some(p)) => p.x,
            (Across::Y, Some(p)) => p.y,
            (Across::Z, _) => 0.01,
            _ => 0.0,
        }
    }
}

/// `c2` before `c10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    by_number(a, b).then_with(|| a.cmp(b))
}

fn by_number(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    let number = |s: &mut std::iter::Peekable<std::str::Chars>| {
        let mut n = 0u64;
        while let Some(d) = s.peek().and_then(|c| c.to_digit(10)) {
            n = n.saturating_mul(10).saturating_add(d.into());
            s.next();
        }
        n
    };
    loop {
        let order = match (a.peek(), b.peek()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                number(&mut a).cmp(&number(&mut b))
            }
            (Some(x), Some(y)) => {
                let order = x.cmp(y);
                a.next();
                b.next();
                order
            }
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_count() {
        let mut all = ["m10", "m2", "c1", "m1", "board", "m"];
        all.sort_by(|a, b| natural(a, b));
        assert_eq!(all, ["board", "c1", "m", "m1", "m2", "m10"]);
    }

    /// 343.2 m/s and 1.204 kg/m³ at 20 °C, 331.3 m/s and 1.293 at 0 °C, as in any table.
    #[test]
    fn air_at_two_temperatures() {
        let a = air(20.0);
        assert!(
            (a.c - 343.2).abs() < 0.1 && (a.rho - 1.204).abs() < 1e-3,
            "{a:?}"
        );
        let a = air(0.0);
        assert!(
            (a.c - 331.3).abs() < 0.05 && (a.rho - 1.292).abs() < 1e-3,
            "{a:?}"
        );
    }

    #[test]
    fn a_limit_on_unknowns_is_kept() {
        let mut s = Setup {
            fineness: Fineness::Limit,
            ..Setup::default()
        };
        // two edges per wavelength is the coarsest there is
        for limit in [5_000, 9_000, 25_000] {
            s.unknowns = limit;
            let n = crate::work::expected(&s.scene, &s.detail());
            assert!(n <= limit && n > limit * 9 / 10, "{n} of {limit}");
        }
    }
}
