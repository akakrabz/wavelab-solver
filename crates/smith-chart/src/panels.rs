//! Side-panel controls for a chart.
//!
//! Independent functions; place them anywhere.

use std::ops::RangeInclusive;

use egui::color_picker::{color_edit_button_srgba, Alpha};
use egui::{Grid, RichText, Ui};
use lab_ui::knobs::DragValue;
use lab_ui::settings::{Each, Fields, Num, OneOf};
use lab_ui::widgets::{joined, table};
use lab_ui::{fmt, NumberBox};
use rf_core::{
    gamma_polar, gamma_to_y, gamma_to_z, quarter_wave, rotate, single_stub, y_to_gamma, z_to_gamma,
    QuarterWave, Readout, StubKind, StubSolution, C64,
};

use crate::state::{load_of, Overlay, SmithState, MOST_OHMS};

/// Reference impedance, ohms.
pub(crate) const Z0: RangeInclusive<f64> = 0.1..=10_000.0;
/// Frequency, hertz.
pub(crate) const FREQUENCY: RangeInclusive<f64> = 1e3..=1e12;
pub(crate) const VELOCITY: RangeInclusive<f64> = 0.01..=1.0;
/// Either part of a point typed in.
const ENTRY: RangeInclusive<f64> = -1e12..=1e12;
/// Longest move along the line, wavelengths.
pub(crate) const TRAVEL_WL: RangeInclusive<f64> = 0.0..=5.0;
/// Most a wave can lose on a move, dB.
pub(crate) const LOSS_DB: RangeInclusive<f64> = 0.0..=100.0;

pub(crate) const STUBS: [(StubKind, &str); 2] =
    [(StubKind::Shunt, "shunt"), (StubKind::Series, "series")];

/// How a typed-in point is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryMode {
    Ohms,
    Normalized,
    Polar,
    AdmittanceMs,
    AdmittanceNorm,
}

/// The ways, as settings call them.
const FORMS: [(EntryMode, &str); 5] = [
    (EntryMode::Ohms, "impedance-ohm"),
    (EntryMode::Normalized, "impedance"),
    (EntryMode::Polar, "gamma"),
    (EntryMode::AdmittanceMs, "admittance-ms"),
    (EntryMode::AdmittanceNorm, "admittance"),
];

impl EntryMode {
    fn label(self) -> &'static str {
        match self {
            EntryMode::Ohms => "Z = R + jX  (Ω)",
            EntryMode::Normalized => "z = r + jx",
            EntryMode::Polar => "Γ = |Γ| ∠ θ",
            EntryMode::AdmittanceMs => "Y = G + jB  (mS)",
            EntryMode::AdmittanceNorm => "y = g + jb",
        }
    }

    /// Name, unit and drag speed of the two numbers.
    fn parts(self) -> [(&'static str, &'static str, f64); 2] {
        match self {
            EntryMode::Ohms => [("R", "Ω", 0.5), ("X", "Ω", 0.5)],
            EntryMode::Normalized => [("r", "", 0.01), ("x", "", 0.01)],
            EntryMode::Polar => [("|Γ|", "", 0.01), ("θ°", "°", 1.0)],
            EntryMode::AdmittanceMs => [("G", "mS", 0.5), ("B", "mS", 0.5)],
            EntryMode::AdmittanceNorm => [("g", "", 0.01), ("b", "", 0.01)],
        }
    }
}

/// Scratch values of the input widgets.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    mode: EntryMode,
    a: f64,
    b: f64,
    travel: f64,
    toward_generator: bool,
    stub: StubKind,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            mode: EntryMode::Ohms,
            a: 100.0,
            b: 50.0,
            travel: 0.125,
            toward_generator: true,
            stub: StubKind::Shunt,
        }
    }
}

impl Entry {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let [a, b] = s.get("point", [self.a, self.b], Each(Num(ENTRY, "")));
        Self {
            mode: s.get("point_as", self.mode, OneOf(&FORMS)),
            a,
            b,
            travel: s.get("move_wl", self.travel, Num(TRAVEL_WL, "wavelengths")),
            toward_generator: s.get(
                "move_toward",
                self.toward_generator,
                OneOf(&[(true, "generator"), (false, "load")]),
            ),
            stub: s.get("stub", self.stub, OneOf(&STUBS)),
        }
    }

    /// The load in ohms, if that is how the point is given.
    fn load(&self) -> Option<C64> {
        let v = C64::new(self.a, self.b);
        match self.mode {
            EntryMode::Ohms => load_of(v),
            EntryMode::AdmittanceMs => load_of(1e3 / v),
            _ => None,
        }
    }

    fn gamma(&self, z0: f64) -> C64 {
        let v = C64::new(self.a, self.b);
        match self.mode {
            EntryMode::Ohms => z_to_gamma(v / z0),
            EntryMode::Normalized => z_to_gamma(v),
            EntryMode::Polar => gamma_polar(self.a, self.b),
            EntryMode::AdmittanceMs => y_to_gamma(v * 1e-3 * z0),
            EntryMode::AdmittanceNorm => y_to_gamma(v),
        }
    }
}

/// Grid, rim and helper toggles.
pub fn display(ui: &mut Ui, st: &mut SmithState) {
    let o = &mut st.opts;
    Grid::new("smith_display").num_columns(2).show(ui, |ui| {
        ui.checkbox(&mut o.z_grid, "Impedance grid");
        ui.checkbox(&mut o.y_grid, "Admittance grid");
        ui.end_row();
        ui.checkbox(&mut o.labels, "Grid labels");
        ui.checkbox(&mut o.rim, "Rim scales");
        ui.end_row();
        ui.checkbox(&mut o.snap, "Snap");
        ui.checkbox(&mut o.hover_readout, "Cursor readout");
        ui.end_row();
    });
    ui.label(RichText::new("For the selected point").weak().small());
    Grid::new("smith_helpers").num_columns(2).show(ui, |ui| {
        ui.checkbox(&mut o.swr_circle, "SWR circle");
        ui.checkbox(&mut o.extrema, "V max / V min");
        ui.end_row();
        ui.checkbox(&mut o.radial, "Radial to rim");
        ui.checkbox(&mut o.rx_curves, "r and x curves");
        ui.end_row();
        ui.checkbox(&mut o.admittance_twin, "Admittance twin");
        ui.end_row();
    });
    ui.label(RichText::new(format!("zoom ×{}", fmt::capped(st.view.zoom as f64, 3, 3))).weak());
}

/// Reference impedance, frequency, velocity factor.
pub fn line_setup(ui: &mut Ui, st: &mut SmithState) {
    Grid::new("smith_line").num_columns(2).show(ui, |ui| {
        ui.label("Z₀");
        let mut z0 = st.z0;
        let tip = "Points given in ohms or mS stay that load and move on the chart. \
                   All others stay where they are.";
        let field = DragValue::new(&mut z0).unit("Ω", Z0).speed(0.5);
        if ui.add(field.suffix(" Ω")).on_hover_text(tip).changed() {
            st.set_z0(z0);
        }
        ui.end_row();
        ui.label("Lengths");
        ui.checkbox(&mut st.physical_lengths, "also in metres");
        ui.end_row();
        if st.physical_lengths {
            let mut mhz = st.medium.freq_hz / 1e6;
            ui.label("Frequency");
            let range = FREQUENCY.start() / 1e6..=FREQUENCY.end() / 1e6;
            let field = DragValue::new(&mut mhz).unit("MHz", range).speed(1.0);
            if ui.add(field.suffix(" MHz")).changed() {
                st.medium.freq_hz = mhz * 1e6;
            }
            ui.end_row();
            ui.label("Velocity factor");
            let field = DragValue::new(&mut st.medium.velocity_factor);
            ui.add(field.unit("", VELOCITY).speed(0.005));
            ui.end_row();
            ui.label("λ on the line");
            ui.label(fmt::metres(st.medium.wavelength()));
            ui.end_row();
        }
    });
}

/// Type in a point.
pub fn add_point(ui: &mut Ui, st: &mut SmithState) {
    egui::ComboBox::from_id_salt("smith_entry_mode")
        .selected_text(st.entry.mode.label())
        .show_ui(ui, |ui| {
            for (m, _) in FORMS {
                ui.selectable_value(&mut st.entry.mode, m, m.label());
            }
        });
    let parts = st.entry.mode.parts();
    ui.horizontal(|ui| {
        for (v, (name, unit, speed)) in [&mut st.entry.a, &mut st.entry.b].into_iter().zip(parts) {
            ui.label(name);
            ui.add(DragValue::new(v).speed(speed).unit(unit, ENTRY));
        }
    })
    .response
    .on_hover_text("Where the new point goes");
    let g = st.entry.gamma(st.z0);
    let ok = g.re.is_finite() && g.im.is_finite() && g.norm() <= 1.0 + 1e-9;
    ui.horizontal(|ui| {
        if ui.add_enabled(ok, egui::Button::new("Add point")).clicked() {
            let i = st.add_marker(g, "entered");
            if let Some(z) = st.entry.load() {
                st.hold(i, z);
            }
        }
        if ok {
            ui.label(RichText::new(format!("z = {}", fmt::complex(gamma_to_z(g), 3))).weak());
        } else {
            ui.colored_label(ui.visuals().warn_fg_color, "outside the chart");
        }
    });
}

/// The list of points.
pub fn point_list(ui: &mut Ui, st: &mut SmithState) {
    if st.markers.is_empty() {
        ui.label(RichText::new("No points yet.").weak());
        return;
    }
    let mut remove = None;
    for i in 0..st.markers.len() {
        ui.horizontal(|ui| {
            // the button turns a colour into hue and back on every draw
            let mut color = st.markers[i].color;
            if color_edit_button_srgba(ui, &mut color, Alpha::OnlyBlend).changed() {
                st.markers[i].color = color;
            }
            let selected = st.selected == Some(i);
            let text = format!(
                "{}   {}",
                st.markers[i].name,
                fmt::complex(gamma_to_z(st.markers[i].gamma), 3)
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✖").on_hover_text("Delete").clicked() {
                    remove = Some(i);
                }
                ui.checkbox(&mut st.markers[i].visible, "")
                    .on_hover_text("Show");
                // long numbers wrap in what is left
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::selectable(selected, text).wrap())
                        .on_hover_text(st.markers[i].note.clone())
                        .clicked()
                    {
                        st.selected = if selected { None } else { Some(i) };
                    }
                });
            });
        });
    }
    if let Some(i) = remove {
        st.remove_marker(i);
    }
    ui.horizontal(|ui| {
        if ui.button("Clear all").clicked() {
            st.clear();
        }
        if !st.swr_circles.is_empty() && ui.button("Clear circles").clicked() {
            st.swr_circles.clear();
        }
        if st.overlay.is_some() && ui.button("Clear construction").clicked() {
            st.overlay = None;
        }
    });
}

/// Rename and reposition the selection.
pub fn edit_selected(ui: &mut Ui, st: &mut SmithState) {
    let Some(i) = st.selected.filter(|&i| i < st.markers.len()) else {
        return;
    };
    let z0 = st.z0;
    let m = &mut st.markers[i];
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(90.0));
    });
    let z = m.load.unwrap_or_else(|| gamma_to_z(m.gamma) * z0);
    if z.re.is_finite() && z.im.is_finite() {
        // a place on the rim has an R of ±1e-14 or so
        let dust = |v: f64| if v.abs() < 1e-9 * z.norm() { 0.0 } else { v };
        let (mut r, mut x) = (dust(z.re), dust(z.im));
        ui.horizontal(|ui| {
            ui.label("R");
            let field = DragValue::new(&mut r).unit("Ω", 0.0..=MOST_OHMS);
            let a = ui.add(field.speed(0.5).suffix(" Ω")).changed();
            ui.label("X");
            let field = DragValue::new(&mut x).unit("Ω", -MOST_OHMS..=MOST_OHMS);
            let b = ui.add(field.speed(0.5).suffix(" Ω")).changed();
            if a || b {
                st.hold(i, C64::new(r, x));
            }
        })
        .response
        .on_hover_text("Impedance R + jX of the selected point");
    }
}

type Rows = Vec<(&'static str, String)>;

/// Every number for one Γ.
fn readings(st: &SmithState, g: C64) -> Rows {
    let r = Readout::new(g);
    let z0 = st.z0;
    // Γ = 0 has no angle, and a flat line no maximum
    let angled = r.mag >= 1e-9;
    let rim = |d: f64| if angled { fmt::lambda(d) } else { "–".into() };
    let extreme = |d: f64| match angled {
        true => st.length_text(d),
        false => "none, no reflection".into(),
    };
    vec![
        ("Γ", fmt::gamma(g, 4)),
        ("", fmt::complex(g, 4)),
        ("z", fmt::complex(r.z, 4)),
        ("Z", format!("{} Ω", fmt::complex(r.z * z0, 4))),
        ("y", fmt::complex(r.y, 4)),
        ("Y", format!("{} mS", fmt::complex(r.y / z0 * 1e3, 4))),
        ("SWR", fmt::sig(r.swr, 4)),
        (
            "Return loss",
            format!("{} dB", fmt::capped(r.return_loss_db, 4, 4)),
        ),
        (
            "Mismatch loss",
            format!("{} dB", fmt::capped(r.mismatch_loss_db, 3, 4)),
        ),
        (
            "Power reflected",
            format!("{} %", fmt::capped(r.reflected_power * 100.0, 3, 4)),
        ),
        ("Toward generator", rim(r.wtg)),
        ("Toward load", rim(r.wtl)),
        ("To V max", extreme(r.d_vmax)),
        ("To V min", extreme(r.d_vmin)),
    ]
}

/// Readout of the selection, else the cursor.
pub fn readout(ui: &mut Ui, st: &SmithState) {
    if let Some(m) = st.selected_marker() {
        ui.label(RichText::new(format!("Point {}", m.name)).strong());
        if !m.note.is_empty() {
            ui.label(RichText::new(&m.note).weak().small());
        }
        table(ui, "smith_readout", &readings(st, m.gamma));
    } else if let Some(g) = st.hover.filter(|g| g.norm() <= 1.0) {
        ui.label(RichText::new("Under the cursor").strong());
        table(ui, "smith_readout", &readings(st, g));
    } else {
        ui.label(RichText::new("Select a point or hover over the chart.").weak());
    }
}

/// Γ after the move asked for, and how far it is.
fn moved(st: &SmithState, from: C64) -> (C64, f64) {
    let d = if st.entry.toward_generator {
        st.entry.travel
    } else {
        -st.entry.travel
    };
    (rotate(from, d), d)
}

fn moved_rows(st: &SmithState, g: C64) -> Rows {
    let z = gamma_to_z(g);
    vec![
        ("z", fmt::complex(z, 4)),
        ("Z", format!("{} Ω", fmt::complex(z * st.z0, 4))),
        ("y", fmt::complex(gamma_to_y(g), 4)),
    ]
}

/// Move the selection along the line.
pub fn travel(ui: &mut Ui, st: &mut SmithState) {
    let Some(src) = st.selected_marker().cloned() else {
        ui.label(RichText::new("Select a point first.").weak());
        return;
    };
    ui.horizontal(|ui| {
        ui.label("d");
        ui.add(
            DragValue::new(&mut st.entry.travel)
                .unit("λ", TRAVEL_WL)
                .speed(0.001)
                .suffix(" λ")
                .max_decimals(4),
        );
        ui.selectable_value(&mut st.entry.toward_generator, true, "to generator");
        ui.selectable_value(&mut st.entry.toward_generator, false, "to load");
    });
    let (g, d) = moved(st, src.gamma);
    for (name, value) in moved_rows(st, g) {
        ui.monospace(format!("{name} = {value}"));
    }
    if st.physical_lengths {
        ui.label(RichText::new(fmt::metres(st.medium.to_metres(st.entry.travel))).weak());
    }
    ui.horizontal(|ui| {
        if ui.button("Show").clicked() {
            st.overlay = Some(Overlay::lossless(src.gamma, d));
        }
        if ui.button("Add as point").clicked() {
            st.add_moved(&src.name, src.gamma, d);
        }
    });
}

fn stub_rows(st: &SmithState, sol: &StubSolution) -> Rows {
    vec![
        ("d =", st.length_text(sol.d)),
        ("short stub", st.length_text(sol.len_short)),
        ("open stub ", st.length_text(sol.len_open)),
    ]
}

fn section_rows(st: &SmithState, q: &QuarterWave) -> Rows {
    let place = if q.at_vmax { "V max" } else { "V min" };
    vec![
        ("d =", format!("{}  ({place})", st.length_text(q.d))),
        ("section Z₀ =", format!("{} Ω", fmt::sig(q.z0t * st.z0, 4))),
    ]
}

/// The numbers of the readout for the selected point.
pub fn report(st: &SmithState) -> Vec<(String, String)> {
    let Some(m) = st.selected_marker() else {
        return vec![("Point".into(), "none selected".into())];
    };
    let name = match m.name.trim() {
        "" => "unnamed",
        name => name,
    };
    let mut out = vec![("Point".to_owned(), name.to_owned())];
    out.extend(joined("", readings(st, m.gamma)));
    let way = if st.entry.toward_generator {
        "generator"
    } else {
        "load"
    };
    let place = format!("{} toward {way}, ", fmt::lambda(st.entry.travel));
    out.extend(joined(&place, moved_rows(st, moved(st, m.gamma).0)));
    // as the setting `construction.solution` calls them
    let nth = ["First", "Second"];
    for (nth, sol) in nth.iter().zip(&single_stub(m.gamma, st.entry.stub)) {
        out.extend(joined(&format!("{nth} stub, "), stub_rows(st, sol)));
    }
    for (nth, q) in nth.iter().zip(&quarter_wave(m.gamma)) {
        out.extend(joined(
            &format!("{nth} quarter wave, "),
            section_rows(st, q),
        ));
    }
    out
}

/// The numbers of solution `i` beside its button; true when that is clicked.
fn solution(ui: &mut Ui, name: &str, i: usize, rows: &[(&str, String)]) -> bool {
    ui.horizontal(|ui| {
        let show = ui
            .button(format!("{name} {}", i + 1))
            .on_hover_text("Show it on the chart")
            .clicked();
        ui.vertical(|ui| {
            for (name, value) in rows {
                ui.monospace(format!("{name} {value}"));
            }
        });
        show
    })
    .inner
}

/// Single-stub and quarter-wave matching.
pub fn matching(ui: &mut Ui, st: &mut SmithState) {
    let Some(load) = st.selected_marker().map(|m| m.gamma) else {
        ui.label(RichText::new("Select the load point first.").weak());
        return;
    };
    ui.horizontal(|ui| {
        ui.label("Single stub");
        for (kind, name) in STUBS {
            ui.selectable_value(&mut st.entry.stub, kind, name);
        }
    });
    let sols = single_stub(load, st.entry.stub);
    if sols.is_empty() {
        ui.label(RichText::new("No stub match: the load is matched or lossless.").weak());
    }
    for (i, sol) in sols.iter().enumerate() {
        let mut rows = stub_rows(st, sol);
        if st.physical_lengths {
            // the metres need the room
            (rows[1].0, rows[2].0) = ("short", "open ");
        }
        if solution(ui, "Stub", i, &rows) {
            st.overlay = Some(Overlay::Stub { load, sol: *sol });
        }
    }
    ui.separator();
    ui.label("Quarter-wave transformer");
    let sols = quarter_wave(load);
    if sols.is_empty() {
        ui.label(RichText::new("None needed or possible: the load is matched or lossless.").weak());
    }
    for (i, q) in sols.iter().enumerate() {
        let mut rows = section_rows(st, q);
        if st.physical_lengths {
            rows[0].0 = "d";
        }
        if solution(ui, "Section", i, &rows) {
            st.overlay = Some(Overlay::QuarterWave { load, sol: *q });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(st: &SmithState, name: &str) -> Option<String> {
        report(st).into_iter().find(|r| r.0 == name).map(|r| r.1)
    }

    /// No angle, no maximum, nothing to match.
    #[test]
    fn a_matched_point_claims_no_places() {
        let mut st = SmithState::default();
        st.add_impedance("L", C64::new(50.0, 0.0));
        assert_eq!(row(&st, "SWR").unwrap(), "1.000");
        assert_eq!(row(&st, "Return loss").unwrap(), "∞ dB");
        for name in ["To V max", "To V min"] {
            assert_eq!(row(&st, name).unwrap(), "none, no reflection");
        }
        assert_eq!(row(&st, "Toward generator").unwrap(), "–");
        let names = report(&st);
        assert!(!names
            .iter()
            .any(|r| r.0.contains("stub") || r.0.contains("quarter")));
        st.set_z0(75.0);
        assert_eq!(row(&st, "To V min").unwrap(), "0.0000 λ");
        assert_eq!(
            row(&st, "First quarter wave, section Z₀").unwrap(),
            "61.24 Ω"
        );
    }

    /// λ/8 from 100 + j50 Ω on 50 Ω: z = 1 − j1, so y = 1/z = 0.5 + j0.5.
    #[test]
    fn a_move_tells_the_admittance() {
        let mut st = SmithState::default();
        st.add_impedance("L", C64::new(100.0, 50.0));
        let y = row(&st, "0.1250 λ toward generator, y").unwrap();
        assert_eq!(y, "0.5000 + j0.5000");
    }

    #[test]
    fn stubs_have_metres_too() {
        let mut st = SmithState::default();
        st.add_impedance("L", C64::new(25.0, -50.0));
        assert_eq!(row(&st, "First stub, short stub").unwrap(), "0.0898 λ");
        st.physical_lengths = true;
        st.medium.freq_hz = 2.4e9;
        for name in ["d", "short stub", "open stub"] {
            let text = row(&st, &format!("First stub, {name}")).unwrap();
            assert!(
                text.contains(" λ  (") && text.ends_with("m)"),
                "{name}: {text}"
            );
        }
    }

    #[test]
    fn typed_points_know_what_they_are() {
        let load = |mode, a, b| {
            let e = Entry {
                mode,
                a,
                b,
                ..Default::default()
            };
            (e.gamma(50.0), e.load())
        };
        let z = C64::new(100.0, 50.0);
        let g = z_to_gamma(z / 50.0);
        assert_eq!(load(EntryMode::Ohms, 100.0, 50.0), (g, Some(z)));
        // 1 / (100 + j50) = 8 − j4 mS
        let (same, held) = load(EntryMode::AdmittanceMs, 8.0, -4.0);
        assert!((same - g).norm() < 1e-12 && (held.unwrap() - z).norm() < 1e-9);
        for (mode, a, b) in [
            (EntryMode::Normalized, 2.0, 1.0),
            (EntryMode::Polar, g.norm(), g.arg().to_degrees()),
            (EntryMode::AdmittanceNorm, 0.4, -0.2),
        ] {
            let (same, held) = load(mode, a, b);
            assert!((same - g).norm() < 1e-12 && held.is_none(), "{mode:?}");
        }
        // an open end is a place
        let open = C64::new(1.0, 0.0);
        assert_eq!(load(EntryMode::AdmittanceMs, 0.0, 0.0), (open, None));
        assert_eq!(load(EntryMode::Ohms, 1e300, 0.0), (open, None));
        assert!(load(EntryMode::Ohms, -10.0, 0.0).0.norm() > 1.0);
    }

    /// The pointer makes a load a place; what is typed makes it one again.
    #[test]
    fn the_last_hand_on_a_point_decides() {
        let mut st = SmithState::default();
        let i = st.add_impedance("L", C64::new(100.0, 50.0));
        let place = C64::new(0.1, -0.3);
        st.markers[i].place(place);
        st.set_z0(75.0);
        assert_eq!(st.markers[i].gamma, place);
        st.hold(i, C64::new(75.0, 0.0));
        assert_eq!(st.markers[i].gamma, C64::new(0.0, 0.0));
        st.set_z0(50.0);
        assert!((st.markers[i].gamma.re - 0.2).abs() < 1e-12);
    }
}
