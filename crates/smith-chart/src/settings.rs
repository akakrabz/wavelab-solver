//! What the chart saves, and what the console can set.

use lab_ui::settings::{Colour, Each, Fields, Flag, List, Num, OneOf, Or, Rule, Text, Value};
use rf_core::{quarter_wave, single_stub, z_to_gamma, Medium, StubKind, C64};

use crate::panels::{FREQUENCY, LOSS_DB, STUBS, TRAVEL_WL, VELOCITY, Z0};
use crate::state::{
    load_of, Marker, Options, Overlay, SmithState, Tool, CIRCLE, FIRST_COLOUR, MOST_OHMS,
};
use crate::view::{View, MAX_ZOOM, MIN_ZOOM};

/// Most points and circles a file may hold.
const POINTS: usize = 1000;
const CIRCLES: usize = 100;

/// Γ on or inside the unit circle, as `[re, im]`.
struct Disc;

/// What rounding may add to |Γ| = 1.
const RIM: f64 = 1.0 + 1e-9;

/// What it may add to a Γ on the rim that was typed with four digits.
const TYPED: f64 = 1.0 + 1e-4;

/// A place on the rim turned by some angle can come out as 1.0000000000000002.
fn on_chart(g: C64) -> C64 {
    C64::new(g.re.clamp(-1.0, 1.0), g.im.clamp(-1.0, 1.0))
}

impl Rule<C64> for Disc {
    fn write(&self, g: &C64) -> Value {
        let g = on_chart(match g.norm() {
            m if m <= RIM => *g,
            m if m.is_finite() => g / m,
            _ => C64::new(1.0, 0.0),
        });
        Value::Array(vec![Value::Float(g.re), Value::Float(g.im)])
    }

    fn read(&self, given: &Value) -> Option<C64> {
        // older files hold the rounding
        let [re, im] = Each(Num(-RIM..=RIM, "")).read(given)?;
        let g = C64::new(re, im);
        match g.norm() {
            m if m <= RIM => Some(on_chart(g)),
            m if m <= TYPED => Some(on_chart(g / m)),
            _ => None,
        }
    }

    fn allowed(&self) -> String {
        "[real, imaginary] part of Γ, with |Γ| at most 1".into()
    }
}

/// A load as `[R, X]` in ohms.
struct Load;

impl Rule<C64> for Load {
    fn write(&self, z: &C64) -> Value {
        Value::Array(vec![Value::Float(z.re), Value::Float(z.im)])
    }

    fn read(&self, given: &Value) -> Option<C64> {
        let [r, x] = Each(Num(-MOST_OHMS..=MOST_OHMS, "")).read(given)?;
        load_of(C64::new(r, x))
    }

    fn allowed(&self) -> String {
        "[R, X] in ohm, with R at least 0".into()
    }
}

/// Which of two solutions, by the shorter way first.
struct Nth;

const NTH: [(usize, &str); 2] = [(0, "first"), (1, "second")];

impl Rule<usize> for Nth {
    fn write(&self, now: &usize) -> Value {
        OneOf(&NTH).write(now)
    }

    fn read(&self, given: &Value) -> Option<usize> {
        // older files have 1 or 2
        let number = Num(1..=2, "").read(given).map(|n: usize| n - 1);
        number.or_else(|| OneOf(&NTH).read(given))
    }

    fn allowed(&self) -> String {
        OneOf(&NTH).allowed()
    }
}

const TOOLS: [(Tool, &str); 5] = [
    (Tool::Pointer, "pointer"),
    (Tool::Add, "add-point"),
    (Tool::Compass, "compass"),
    (Tool::Travel, "move-on-line"),
    (Tool::Ruler, "ruler"),
];

impl SmithState {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let z0 = s.get("z0", self.z0, Num(Z0, "ohm"));
        let metres = s.get("lengths_in_metres", self.physical_lengths, Flag);
        let mut out = Self {
            z0,
            physical_lengths: metres,
            medium: s.counts((metres, "lengths_in_metres = true"), |s| {
                medium(&self.medium, s)
            }),
            view: s.group("view", |s| view(&self.view, s)),
            opts: s.group("show", |s| show(&self.opts, s)),
            markers: s.list("points", &self.markers, POINTS, &blank(), |m, s| {
                point(m, z0, s)
            }),
            tool: s.get("tool", self.tool, OneOf(&TOOLS)),
            swr_circles: s.get(
                "compass_circles",
                self.swr_circles.clone(),
                List(Num(CIRCLE, ""), CIRCLES),
            ),
            entry: s.group("input", |s| self.entry.settings(s)),
            ..Self::default()
        };
        let last = out.markers.len().checked_sub(1);
        let chosen = self.selected.filter(|i| *i < self.markers.len());
        let chosen = s.get("selected", chosen, Or("none", Num(0..=POINTS - 1, "")));
        if s.is_alone("selected") && chosen > last {
            let points = last.map_or("; there are no points".into(), |n| {
                format!(" or a point, 0 to {n}")
            });
            s.refuse("selected", &format!("must be \"none\"{points}"));
        }
        // older files counted from 1
        out.selected = chosen.and_then(|i| last.map(|n| i.min(n)));
        // a construction starts at the chosen point
        let load = out.selected_marker().or(out.markers.first());
        let load = load.map_or(C64::new(0.2, 0.0), |m| m.gamma);
        out.overlay = s.group("construction", |s| overlay(self.overlay.as_ref(), load, s));
        // the places read are those for the Z0 before
        out.settle();
        out.reuse_names();
        out
    }
}

fn medium(m: &Medium, s: &mut Fields) -> Medium {
    Medium {
        freq_hz: s.get("frequency", m.freq_hz, Num(FREQUENCY, "Hz")),
        velocity_factor: s.get("velocity_factor", m.velocity_factor, Num(VELOCITY, "")),
    }
}

fn view(v: &View, s: &mut Fields) -> View {
    // farther out there is nothing to see
    let center = Each(Num(-10.0..=10.0, ""));
    let [re, im] = s.get("center", [v.center.re, v.center.im], center);
    View {
        center: C64::new(re, im),
        zoom: s.get("zoom", v.zoom, Num(MIN_ZOOM..=MAX_ZOOM, "")),
    }
}

fn show(o: &Options, s: &mut Fields) -> Options {
    Options {
        z_grid: s.get("impedance_grid", o.z_grid, Flag),
        y_grid: s.get("admittance_grid", o.y_grid, Flag),
        labels: s.get("grid_labels", o.labels, Flag),
        rim: s.get("rim", o.rim, Flag),
        swr_circle: s.get("swr_circle", o.swr_circle, Flag),
        radial: s.get("radial", o.radial, Flag),
        rx_curves: s.get("rx_curves", o.rx_curves, Flag),
        admittance_twin: s.get("admittance_twin", o.admittance_twin, Flag),
        extrema: s.get("extrema", o.extrema, Flag),
        snap: s.get("snap", o.snap, Flag),
        hover_readout: s.get("cursor_readout", o.hover_readout, Flag),
    }
}

fn blank() -> Marker {
    Marker {
        name: String::new(),
        gamma: C64::new(0.0, 0.0),
        load: None,
        color: FIRST_COLOUR,
        visible: true,
        note: String::new(),
    }
}

fn point(m: &Marker, z0: f64, s: &mut Fields) -> Marker {
    let placed = s.has("gamma");
    let mut gamma = s.get("gamma", m.gamma, Disc);
    // a file from before this was kept has places only
    let mut load = s.get("impedance", m.load, Or("none", Load));
    if s.is_alone("gamma") {
        load = None;
    }
    if let Some(z) = load.filter(|_| !placed) {
        gamma = z_to_gamma(z / z0);
    }
    Marker {
        name: s.get("name", m.name.clone(), Text(200)),
        gamma,
        load,
        color: s.get("colour", m.color, Colour),
        visible: s.get("visible", m.visible, Flag),
        note: s.get("note", m.note.clone(), Text(1000)),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    None,
    Travel,
    Ruler,
    Stub,
    QuarterWave,
}

const KINDS: [(Kind, &str); 5] = [
    (Kind::None, "none"),
    (Kind::Travel, "move"),
    (Kind::Ruler, "ruler"),
    (Kind::Stub, "single-stub"),
    (Kind::QuarterWave, "quarter-wave"),
];

/// Solutions are named by number and worked out again.
fn overlay(now: Option<&Overlay>, start: C64, s: &mut Fields) -> Option<Overlay> {
    let (mut from, mut to, mut load) = (start, C64::new(0.0, 0.0), start);
    let (mut d, mut loss_db) = (0.125, 0.0);
    let (mut stub, mut nth) = (StubKind::Shunt, 0);
    let kind = match now {
        None => Kind::None,
        Some(Overlay::Travel {
            from: f,
            d: x,
            loss_db: l,
        }) => {
            (from, d, loss_db) = (*f, *x, *l);
            Kind::Travel
        }
        Some(Overlay::Ruler { a, b }) => {
            (from, to) = (*a, *b);
            Kind::Ruler
        }
        Some(Overlay::Stub { load: l, sol }) => {
            let all = single_stub(*l, sol.kind);
            (load, stub) = (*l, sol.kind);
            nth = all.iter().position(|x| x.d == sol.d).unwrap_or(0);
            Kind::Stub
        }
        Some(Overlay::QuarterWave { load: l, sol }) => {
            load = *l;
            let all = quarter_wave(load);
            nth = all.iter().position(|x| x.d == sol.d).unwrap_or(0);
            Kind::QuarterWave
        }
    };
    let kind = s.get("kind", kind, OneOf(&KINDS));
    let line = matches!(kind, Kind::Travel | Kind::Ruler);
    from = s.only(line, "kind = move or ruler", |s| s.get("from", from, Disc));
    to = s.only(kind == Kind::Ruler, "kind = ruler", |s| {
        s.get("to", to, Disc)
    });
    d = s.only(kind == Kind::Travel, "kind = move", |s| {
        let far = *TRAVEL_WL.end();
        s.get("distance_wl", d, Num(-far..=far, "wavelengths"))
    });
    // toward the load it would grow, and leave the chart
    let lossy = kind == Kind::Travel && d > 0.0;
    loss_db = s.only(lossy, "kind = move and distance_wl above 0", |s| {
        s.get("loss_db", loss_db, Num(LOSS_DB, "dB"))
    });
    if !lossy {
        loss_db = 0.0;
    }
    let stubs = kind == Kind::Stub;
    stub = s.only(stubs, "kind = single-stub", |s| {
        s.get("stub", stub, OneOf(&STUBS))
    });
    let matching = stubs || kind == Kind::QuarterWave;
    (load, nth) = s.only(matching, "kind = single-stub or quarter-wave", |s| {
        let nth = s.get("solution", nth, Nth);
        (s.get("load", load, Disc), nth)
    });
    let none = "cannot be matched this way: it has no loss or no reflection";
    match kind {
        Kind::None => None,
        Kind::Travel => Some(Overlay::Travel { from, d, loss_db }),
        Kind::Ruler => Some(Overlay::Ruler { a: from, b: to }),
        Kind::Stub => {
            let sol = single_stub(load, stub).get(nth).copied();
            if sol.is_none() {
                s.refuse("load", none);
            }
            sol.map(|sol| Overlay::Stub { load, sol })
        }
        Kind::QuarterWave => {
            let sol = quarter_wave(load).get(nth).copied();
            if sol.is_none() {
                s.refuse("load", none);
            }
            sol.map(|sol| Overlay::QuarterWave { load, sol })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // the rounded digits are the point: this is what people type
    #[allow(clippy::approx_constant)]
    fn rounded_places_on_the_rim_are_taken() {
        let read = |re: f64, im: f64| Disc.read(&Value::Array(vec![re.into(), im.into()]));
        // 0.707107
        let half = (std::f64::consts::FRAC_1_SQRT_2 * 1e6).round() / 1e6;
        for (re, im) in [(half, -half), (half + 1e-4, half), (0.6, 0.8), (-1.0, 0.0)] {
            let g = read(re, im).expect("on the rim");
            assert!((g.norm() - 1.0).abs() < 1e-4 && g.norm() <= RIM, "{g}");
        }
        assert!(read(0.72, 0.72).is_none() && read(1.001, 0.0).is_none());
    }
}
