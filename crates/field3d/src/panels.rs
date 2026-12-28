//! Side-panel controls, readout and status.

use egui::{RichText, Ui};
use lab_ui::knobs::Slider;
use lab_ui::scene3d::{CameraPreset, Projection};
use lab_ui::widgets::{joined, line, si_slider, table};
use lab_ui::{fmt, NumberBox, Palette};
use rf_core::{ArrayAxis, Element, Taper};
use std::ops::RangeInclusive;

use crate::layers::probe::{fraunhofer, reactive_limit};
use crate::layers::Rows;
use crate::model::describe;
use crate::state::{FieldState, HALF_RANGE};
use crate::vec3::len;

pub(crate) const FREQUENCY: RangeInclusive<f64> = 1e6..=1e11;
/// Dipole length, wavelengths.
pub(crate) const LENGTH_WL: RangeInclusive<f64> = 0.05..=3.0;
pub(crate) const SPACING_WL: RangeInclusive<f64> = 0.05..=2.0;
/// Section of a J-pole: its length and the space between its wires.
pub(crate) const SECTION_WL: RangeInclusive<f64> = 0.05..=0.4;
pub(crate) const GAP_WL: RangeInclusive<f64> = 1e-6..=0.5;
pub(crate) const TILT_DEG: RangeInclusive<f64> = 0.0..=180.0;
pub(crate) const AZIMUTH_DEG: RangeInclusive<f64> = -180.0..=180.0;
pub(crate) const ROLL_DEG: RangeInclusive<f64> = -180.0..=180.0;

/// Most elements of a local copy.
const ELEMENTS: RangeInclusive<usize> = 1..=16;
const PHASE_DEG: RangeInclusive<f64> = -180.0..=180.0;

/// Requests from the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenAntennas,
}

/// Link toggle, summary, local editor.
pub fn emitter(ui: &mut Ui, st: &mut FieldState) -> Option<Action> {
    let mut linked = st.linked;
    if ui
        .checkbox(&mut linked, "Linked to Antennas tab")
        .on_hover_text("Follow the element and array set in the Antennas tab")
        .changed()
    {
        st.set_linked(linked);
    }
    ui.label(RichText::new(describe(&st.antenna)).strong());
    let open = ui.button("Open Antennas tab").clicked();
    if st.linked {
        let how = "Unlink to edit a local copy here.";
        ui.label(RichText::new(how).weak().small());
    } else {
        local_editor(ui, st);
    }
    open.then_some(Action::OpenAntennas)
}

/// Section length and gap of a J-pole, usual ones for the rest.
pub(crate) fn section_of(e: &Element) -> (f64, f64) {
    match *e {
        Element::JPole { section_wl, gap_wl } => (section_wl, gap_wl),
        _ => (0.25, 0.015),
    }
}

/// Edit the unlinked copy.
fn local_editor(ui: &mut Ui, st: &mut FieldState) {
    let ant = &mut st.antenna;
    let len = ant.element.wire_wl().unwrap_or(0.5);
    ui.horizontal_wrapped(|ui| {
        let e = &mut ant.element;
        ui.selectable_value(e, Element::Isotropic, "Isotropic");
        ui.selectable_value(e, Element::Hertzian, "Hertzian");
        let is_dipole = matches!(e, Element::Dipole { .. });
        if ui.selectable_label(is_dipole, "Dipole").clicked() {
            *e = Element::Dipole { len_wl: len };
        }
        let is_j = matches!(e, Element::JPole { .. });
        if ui.selectable_label(is_j, "J-pole").clicked() && !is_j {
            let (section_wl, gap_wl) = section_of(e);
            *e = Element::JPole { section_wl, gap_wl };
        }
    });
    if let Element::Dipole { len_wl } = &mut ant.element {
        line(ui, "L", len_wl, LENGTH_WL, "λ", 2);
    }
    let arr = &mut ant.array;
    ui.horizontal(|ui| {
        ui.label("N");
        ui.add(Slider::new(&mut arr.n, ELEMENTS).unit("", ELEMENTS));
    });
    if arr.n > 1 {
        line(ui, "d", &mut arr.spacing_wl, SPACING_WL, "λ", 2);
        let mut deg = arr.phase.to_degrees();
        if line(ui, "α", &mut deg, PHASE_DEG, "°", 0).inner.changed() {
            arr.phase = deg.to_radians();
        }
        ui.horizontal(|ui| {
            ui.label("axis");
            ui.selectable_value(&mut arr.axis, ArrayAxis::X, "x' (side by side)");
            ui.selectable_value(&mut arr.axis, ArrayAxis::Z, "z' (collinear)");
        });
        ui.horizontal(|ui| {
            ui.label("taper");
            ui.selectable_value(&mut arr.taper, Taper::Uniform, "uniform");
            ui.selectable_value(&mut arr.taper, Taper::Binomial, "binomial")
                .on_hover_text("Amplitudes from Pascal's triangle");
        });
    }
    ui.horizontal(|ui| {
        ui.label("f");
        si_slider(ui, &mut st.freq_hz, FREQUENCY, "Hz");
    });
}

/// Emitter centre sliders.
pub fn position(ui: &mut Ui, st: &mut FieldState) {
    let h = st.half;
    for (x, name) in st.pose.position.iter_mut().zip(["x", "y", "z"]) {
        line(ui, name, x, -h..=h, "λ", 2);
    }
    if ui.button("Centre").clicked() {
        st.pose.position = [0.0; 3];
    }
}

/// Tilt, azimuth, roll.
pub fn orientation(ui: &mut Ui, st: &mut FieldState) {
    let p = &mut st.pose;
    let tilt = line(ui, "tilt", &mut p.tilt_deg, TILT_DEG, "°", 0);
    tilt.inner.on_hover_text("Lean z' away from z, toward +x");
    let azimuth = line(ui, "azimuth", &mut p.azimuth_deg, AZIMUTH_DEG, "°", 0);
    azimuth.inner.on_hover_text("Then turn about world z");
    let roll = line(ui, "roll", &mut p.roll_deg, ROLL_DEG, "°", 0);
    roll.inner.on_hover_text("First spin about z'");
    if ui.button("Upright").clicked() {
        (p.tilt_deg, p.azimuth_deg, p.roll_deg) = (0.0, 0.0, 0.0);
    }
}

/// Box half size.
pub fn box_size(ui: &mut Ui, st: &mut FieldState) {
    let mut h = st.half;
    if line(ui, "±", &mut h, HALF_RANGE, "λ", 1).inner.changed() {
        st.set_half(h);
    }
    let edge = 2.0 * st.half * st.wavelength();
    ui.label(RichText::new(format!("edge = {}", fmt::metres(edge))).weak());
}

/// Every layer with its controls.
pub fn layers(ui: &mut Ui, st: &mut FieldState, pal: Palette) {
    let ctx = st.ctx(pal, false);
    st.layers.ui(ui, &ctx);
}

/// View presets and projection.
pub fn camera(ui: &mut Ui, st: &mut FieldState) {
    ui.horizontal_wrapped(|ui| {
        for p in CameraPreset::ALL {
            if ui.button(p.name()).clicked() {
                st.camera.look(p);
            }
        }
    });
    ui.horizontal(|ui| {
        let c = &mut st.camera;
        ui.selectable_value(&mut c.projection, Projection::Perspective, "Perspective");
        ui.selectable_value(&mut c.projection, Projection::Orthographic, "Orthographic");
    });
}

/// Furniture toggles.
pub fn display(ui: &mut Ui, st: &mut FieldState) {
    let s = &mut st.show;
    ui.checkbox(&mut s.frame, "Box with λ ticks");
    ui.checkbox(&mut s.floor, "Floor grid and shadows");
    ui.checkbox(&mut s.emitter, "Emitter");
    ui.checkbox(&mut s.arrows, "Axis and beam arrows");
    ui.checkbox(&mut s.gizmo, "Orientation gizmo");
}

/// Emitter, sizes and field regions.
pub fn readout(ui: &mut Ui, st: &mut FieldState, pal: Palette) {
    table(ui, "field3d_emitter", &emitter_rows(st));
    ui.separator();
    table(ui, "field3d_regions", &region_rows(st));
    ui.label(
        RichText::new(
            "Reactive: max(λ/2π, 0.62√(D³/λ)). Far field also needs r much larger than λ and D.",
        )
        .weak()
        .small(),
    );
    let ctx = st.ctx(pal, false);
    let extra = st.layers.readout(&ctx);
    if !extra.is_empty() {
        ui.separator();
        table(ui, "field3d_layers", &extra);
    }
}

fn emitter_rows(st: &mut FieldState) -> Rows {
    let rad = st.radiation();
    vec![
        ("Emitter", describe(&st.antenna)),
        ("Elements", st.antenna.array.n.to_string()),
        (
            "Directivity",
            format!(
                "{} ({} dBi)",
                fmt::fixed(rad.directivity(), 2),
                fmt::fixed(rad.dbi(), 2)
            ),
        ),
        ("f", fmt::si(st.freq_hz, "Hz")),
        ("λ", fmt::metres(st.wavelength())),
    ]
}

fn region_rows(st: &FieldState) -> Rows {
    let wl = st.wavelength();
    let d = st.size_wl();
    let (reactive, fraunhofer) = (reactive_limit(d), fraunhofer(d));
    let lam = |x: f64| format!("{} λ = {}", fmt::fixed(x, 2), fmt::metres(x * wl));
    // for a small emitter the formula ends inside its near field
    let far = if fraunhofer < reactive {
        format!("{} λ, so r ≫ λ decides", fmt::fixed(fraunhofer, 2))
    } else {
        lam(fraunhofer)
    };
    vec![
        (
            "Box",
            format!(
                "±{} λ = ±{}",
                fmt::fixed(st.half, 1),
                fmt::metres(st.half * wl)
            ),
        ),
        ("Emitter size D", lam(d)),
        ("Reactive near field", format!("r < {}", lam(reactive))),
        ("Far field 2D²/λ", far),
        ("Farthest corner", lam(far_corner(st))),
    ]
}

/// The numbers of the readout panel; needs no frame.
pub fn report(st: &mut FieldState) -> Vec<(String, String)> {
    let mut out = joined("", emitter_rows(st));
    out.extend(joined("", region_rows(st)));
    let ctx = st.ctx(Palette::new(true), false);
    st.layers.work_out(&ctx);
    out.extend(joined("", st.layers.readout(&ctx)));
    out
}

/// Emitter to the farthest box corner.
fn far_corner(st: &FieldState) -> f64 {
    len(st.pose.position.map(|x| x.abs() + st.half))
}

/// Two status lines: what and how.
pub fn status(st: &mut FieldState) -> (String, String) {
    let link = if st.linked {
        "linked to Antennas tab"
    } else {
        "local copy, unlinked"
    };
    let (src, _) = st.source();
    let what = format!(
        "Simulating: {} · {link} · f = {}",
        describe(&st.antenna),
        fmt::si(st.freq_hz, "Hz")
    );
    let how = format!(
        "Field model: {} · assumed currents, no coupling or loss · time slowed to watch",
        src.model()
    );
    (what, how)
}
