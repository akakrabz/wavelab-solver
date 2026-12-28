//! All persistent state of one chart.

use egui::Color32;
use lab_ui::fmt;
use rf_core::{
    quarter_wave, rotate, rotate_lossy, single_stub, z_to_gamma, Medium, QuarterWave, StubSolution,
    C64,
};

use crate::view::View;

/// What the primary mouse button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Select, drag points, pan.
    Pointer,
    /// Click to drop a point.
    Add,
    /// Draw constant-|Γ| (SWR) circles.
    Compass,
    /// Drag a point along its SWR circle.
    Travel,
    /// Measure between two places.
    Ruler,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Pointer,
        Tool::Add,
        Tool::Compass,
        Tool::Travel,
        Tool::Ruler,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Pointer => "Pointer",
            Tool::Add => "Add point",
            Tool::Compass => "Compass",
            Tool::Travel => "Move on line",
            Tool::Ruler => "Ruler",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Tool::Pointer => "Click a point to select it, drag it to move it, drag the background to pan. Double-click adds a point.",
            Tool::Add => "Click anywhere inside the chart to add a point.",
            Tool::Compass => "Click or drag to draw a constant-|Γ| circle and read its SWR. It snaps to nearby points.",
            Tool::Travel => "Drag from a point around its SWR circle: clockwise moves toward the generator. Releasing adds the new point.",
            Tool::Ruler => "Drag between two places to compare them: angle between radials and the line length it stands for.",
        }
    }
}

/// A named point on the chart.
#[derive(Clone, Debug)]
pub struct Marker {
    pub name: String,
    pub gamma: C64,
    /// The load in ohms it was given as: then `gamma` follows Z0.
    ///
    /// `None` if its place on the chart is what counts.
    pub load: Option<C64>,
    pub color: Color32,
    pub visible: bool,
    /// How it was made, shown in lists.
    pub note: String,
}

impl Marker {
    /// Put it at a place, whatever it was.
    pub(crate) fn place(&mut self, gamma: C64) {
        (self.gamma, self.load) = (gamma, None);
    }
}

/// A load in ohms, unless it is as good as open.
pub(crate) fn load_of(z_ohm: C64) -> Option<C64> {
    Some(z_ohm).filter(|z| z.re >= 0.0 && z.norm() <= MOST_OHMS)
}

/// Display switches.
#[derive(Clone, Debug)]
pub struct Options {
    pub z_grid: bool,
    pub y_grid: bool,
    pub labels: bool,
    pub rim: bool,
    /// SWR circle of the selected point.
    pub swr_circle: bool,
    /// Radial line out to the rim scales.
    pub radial: bool,
    /// Constant-r and constant-x through the selection.
    pub rx_curves: bool,
    /// The diametrically opposite admittance point.
    pub admittance_twin: bool,
    /// Voltage maximum and minimum marks.
    pub extrema: bool,
    pub snap: bool,
    pub hover_readout: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            z_grid: true,
            y_grid: false,
            labels: true,
            rim: true,
            swr_circle: true,
            radial: true,
            rx_curves: false,
            admittance_twin: false,
            extrema: true,
            snap: true,
            hover_readout: true,
        }
    }
}

/// A construction drawn over the chart.
#[derive(Clone, Debug)]
pub enum Overlay {
    /// Travel along a line from `from`, losing `loss_db` one way.
    Travel { from: C64, d: f64, loss_db: f64 },
    /// Straight comparison of two places.
    Ruler { a: C64, b: C64 },
    /// Single-stub tuner for a load.
    Stub { load: C64, sol: StubSolution },
    /// Quarter-wave transformer for a load.
    QuarterWave { load: C64, sol: QuarterWave },
}

/// The way a wave goes for a length with this sign.
pub(crate) fn toward(d: f64) -> &'static str {
    if d >= 0.0 {
        "toward generator"
    } else {
        "toward load"
    }
}

impl Overlay {
    /// Travel on a line without loss.
    pub(crate) fn lossless(from: C64, d: f64) -> Self {
        let loss_db = 0.0;
        Self::Travel { from, d, loss_db }
    }

    /// Where a travel ends.
    pub fn end(&self) -> Option<C64> {
        match *self {
            Self::Travel { from, d, loss_db } => Some(rotate_lossy(from, d, loss_db)),
            _ => None,
        }
    }

    /// The same construction with its places where `new` puts them.
    ///
    /// `None` if it has no solution there.
    fn carried(self, new: impl Fn(C64) -> C64) -> Option<Self> {
        Some(match self {
            Self::Travel { from, d, loss_db } => Self::Travel {
                from: new(from),
                d,
                loss_db,
            },
            Self::Ruler { a, b } => Self::Ruler {
                a: new(a),
                b: new(b),
            },
            Self::Stub { load, sol } => {
                let load = new(load);
                let all = single_stub(load, sol.kind);
                let same = all.into_iter().find(|s| (s.imm < 0.0) == (sol.imm < 0.0))?;
                Self::Stub { load, sol: same }
            }
            Self::QuarterWave { load, sol } => {
                let load = new(load);
                let all = quarter_wave(load);
                let same = all.into_iter().find(|q| q.at_vmax == sol.at_vmax)?;
                Self::QuarterWave { load, sol: same }
            }
        })
    }
}

/// In-progress mouse gesture.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum Drag {
    #[default]
    None,
    Pan,
    Marker(usize),
    Compass {
        mag: f64,
    },
    Travel {
        from: C64,
        turned: f64,
        last: f64,
        d: f64,
    },
    Ruler {
        a: C64,
        b: C64,
    },
}

/// Everything one Smith chart remembers.
#[derive(Clone, Debug)]
pub struct SmithState {
    /// Reference impedance in ohms.
    pub(crate) z0: f64,
    pub medium: Medium,
    /// Show metres next to wavelengths.
    pub physical_lengths: bool,
    pub(crate) view: View,
    pub opts: Options,
    pub markers: Vec<Marker>,
    pub selected: Option<usize>,
    pub tool: Tool,
    /// Persistent compass circles, as |Γ|.
    pub(crate) swr_circles: Vec<f64>,
    pub overlay: Option<Overlay>,
    /// Γ under the cursor last frame.
    pub(crate) hover: Option<C64>,
    pub(crate) drag: Drag,
    pub(crate) menu_at: Option<C64>,
    pub(crate) entry: crate::panels::Entry,
    pub(crate) names_used: usize,
}

impl Default for SmithState {
    fn default() -> Self {
        Self {
            z0: 50.0,
            medium: Medium::default(),
            physical_lengths: false,
            view: View::default(),
            opts: Options::default(),
            markers: Vec::new(),
            selected: None,
            tool: Tool::Pointer,
            swr_circles: Vec::new(),
            overlay: None,
            hover: None,
            drag: Drag::None,
            menu_at: None,
            entry: Default::default(),
            names_used: 0,
        }
    }
}

/// |Γ| of a compass circle.
pub(crate) const CIRCLE: std::ops::RangeInclusive<f64> = 1e-6..=1.0;

/// Beyond this a load is an open circuit.
pub(crate) const MOST_OHMS: f64 = 1e12;

/// Colour-blind-safe marker colours.
const PALETTE: [Color32; 7] = [
    Color32::from_rgb(230, 159, 0),
    Color32::from_rgb(86, 180, 233),
    Color32::from_rgb(0, 158, 115),
    Color32::from_rgb(213, 94, 0),
    Color32::from_rgb(204, 121, 167),
    Color32::from_rgb(240, 228, 66),
    Color32::from_rgb(0, 114, 178),
];

pub(crate) const FIRST_COLOUR: Color32 = PALETTE[0];

/// A, B, …, then A1, B1, …
fn auto_name(n: usize) -> String {
    let letter = (b'A' + (n % 26) as u8) as char;
    if n < 26 {
        letter.to_string()
    } else {
        format!("{letter}{}", n / 26)
    }
}

impl SmithState {
    /// Change the reference impedance.
    ///
    /// Loads given in ohms move on the chart, all else stays.
    pub fn set_z0(&mut self, z0: f64) {
        self.z0 = z0;
        self.settle();
    }

    /// Make a point stand for a load in ohms.
    pub(crate) fn hold(&mut self, i: usize, z_ohm: C64) {
        let place = z_to_gamma(z_ohm / self.z0);
        let Some(m) = self.markers.get_mut(i) else {
            return;
        };
        match load_of(z_ohm) {
            Some(z) => {
                m.load = Some(z);
                self.settle();
            }
            None => m.place(place),
        }
    }

    /// Put loads in ohms where they belong for this Z0.
    ///
    /// A construction from one of them goes along, and so does the point
    /// it led to.
    pub(crate) fn settle(&mut self) {
        let mut moves = Vec::new();
        for m in &mut self.markers {
            let Some(z) = m.load else { continue };
            let now = z_to_gamma(z / self.z0);
            if now != m.gamma {
                moves.push((m.gamma, now));
                m.gamma = now;
            }
        }
        if moves.is_empty() {
            return;
        }
        let near = |a: C64, b: C64| (a - b).norm() < 1e-9;
        let new = |g: C64| moves.iter().find(|m| near(m.0, g)).map_or(g, |m| m.1);
        let Some(old) = self.overlay.take() else {
            return;
        };
        let end = old.end();
        self.overlay = old.carried(new);
        let ends = end.zip(self.overlay.as_ref().and_then(Overlay::end));
        let Some((was, now)) = ends.filter(|e| e.0 != e.1) else {
            return;
        };
        let mut placed = self.markers.iter_mut().rev().filter(|m| m.load.is_none());
        if let Some(m) = placed.find(|m| near(m.gamma, was)) {
            m.gamma = now;
        }
    }

    /// Start naming at the first name no point has.
    pub(crate) fn reuse_names(&mut self) {
        let taken = |n: &usize| {
            let name = auto_name(*n);
            self.markers.iter().any(|m| m.name == name)
        };
        self.names_used = (0..=self.markers.len()).find(|n| !taken(n)).unwrap_or(0);
    }

    /// Add a point and select it.
    pub(crate) fn add_marker(&mut self, gamma: C64, note: impl Into<String>) -> usize {
        self.names_used += 1;
        self.add_named(auto_name(self.names_used - 1), gamma, note)
    }

    /// Add the point `d` along the line from the one called `name`, and draw the way.
    pub(crate) fn add_moved(&mut self, name: &str, from: C64, d: f64) {
        let note = format!("{name} moved {} {}", fmt::lambda(d.abs()), toward(d));
        self.add_marker(rotate(from, d), note);
        self.overlay = Some(Overlay::lossless(from, d));
    }

    /// Add a point of this name and select it.
    pub fn add_named(
        &mut self,
        name: impl Into<String>,
        gamma: C64,
        note: impl Into<String>,
    ) -> usize {
        let color = PALETTE[self.markers.len() % PALETTE.len()];
        self.markers.push(Marker {
            name: name.into(),
            gamma,
            load: None,
            color,
            visible: true,
            note: note.into(),
        });
        let i = self.markers.len() - 1;
        self.selected = Some(i);
        i
    }

    /// Add a load in ohms.
    pub fn add_impedance(&mut self, name: impl Into<String>, z_ohm: C64) -> usize {
        let i = self.add_named(name, z_to_gamma(z_ohm / self.z0), "entered");
        self.markers[i].load = load_of(z_ohm);
        i
    }

    pub(crate) fn remove_marker(&mut self, i: usize) {
        if i >= self.markers.len() {
            return;
        }
        self.markers.remove(i);
        self.selected = match self.selected {
            Some(s) if s == i => None,
            Some(s) if s > i => Some(s - 1),
            other => other,
        };
        self.drag = Drag::None;
    }

    pub(crate) fn selected_marker(&self) -> Option<&Marker> {
        self.selected.and_then(|i| self.markers.get(i))
    }

    /// Remove points, circles and overlays.
    pub fn clear(&mut self) {
        self.markers.clear();
        self.selected = None;
        self.swr_circles.clear();
        self.overlay = None;
        self.drag = Drag::None;
        self.names_used = 0;
    }

    pub fn reset_view(&mut self) {
        self.view = View::default();
    }

    /// Remember a compass circle once.
    pub(crate) fn add_swr_circle(&mut self, mag: f64) {
        if mag > *CIRCLE.start() && !self.swr_circles.iter().any(|m| (m - mag).abs() < 1e-6) {
            self.swr_circles.push(mag);
        }
    }

    /// Wavelengths, and metres if enabled.
    pub(crate) fn length_text(&self, d_lambda: f64) -> String {
        let mut text = fmt::lambda(d_lambda);
        if self.physical_lengths {
            let metres = fmt::metres(self.medium.to_metres(d_lambda));
            text += &format!("  ({metres})");
        }
        text
    }
}
