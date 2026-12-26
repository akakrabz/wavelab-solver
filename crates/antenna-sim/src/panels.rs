//! Side-panel controls and readouts.

use std::ops::RangeInclusive;

use egui::{RichText, SliderClamping, Ui};
use lab_ui::knobs::Slider;
use lab_ui::widgets::{joined, si_slider, table};
use lab_ui::{fmt, NumberBox, Palette, Reads};
use rf_core::{
    hertzian_resistance, spacing_limit, ArrayAxis, CutReport, Direction, Element, Symmetry, Taper,
};
use std::f64::consts::{FRAC_PI_2, PI};

use crate::cuts::{angle_text, deg, direction_text, flat};
use crate::jpole::{DIAMETER, FEEDER, RADIATOR_WL, SECTION_WL, SPACING, TAP_WL, VELOCITY};
use crate::state::{db_text, AntennaState, ElementKind, Plane, Scale, Solved, View, Which};

/// Dipole length, wavelengths.
pub(crate) const LENGTH_WL: RangeInclusive<f64> = 0.05..=3.0;
/// Hertzian length, wavelengths.
pub(crate) const SHORT_WL: RangeInclusive<f64> = 0.005..=0.1;
pub(crate) const FREQUENCY: RangeInclusive<f64> = 1e6..=1e11;
pub(crate) const ELEMENTS: RangeInclusive<usize> = 1..=32;
pub(crate) const SPACING_WL: RangeInclusive<f64> = 0.05..=2.0;
pub(crate) const PHASE_DEG: RangeInclusive<f64> = -180.0..=180.0;
pub(crate) const STEER_DEG: RangeInclusive<f64> = 0.0..=180.0;
pub(crate) const FLOOR_DB: RangeInclusive<f64> = -60.0..=-10.0;
pub(crate) const CUT_DEG: RangeInclusive<f64> = 0.0..=180.0;

/// Slider that leaves its value alone.
///
/// egui's default rounds it on every draw,
/// which would move a steered beam.
fn slider<T: egui::emath::Numeric>(v: &mut T, range: RangeInclusive<T>) -> Slider<'_> {
    Slider::new(v, range).clamping(SliderClamping::Edits)
}

/// View buttons for the top bar.
pub fn mode(ui: &mut Ui, st: &mut AntennaState) {
    ui.selectable_value(&mut st.view, View::Cuts, "Cuts")
        .on_hover_text("Polar cuts of the pattern");
    ui.selectable_value(&mut st.view, View::Solid, "3-D")
        .on_hover_text("The pattern as a surface; drag to rotate");
    ui.selectable_value(&mut st.view, View::Wave, "Wave")
        .on_hover_text("Animated waves leaving the elements");
    if st.kind == ElementKind::JPole {
        ui.selectable_value(&mut st.view, View::Match, "Match")
            .on_hover_text("The J with its standing waves, and what the feeder sees at the tap");
    }
}

/// Element type, length and frequency.
pub fn element(ui: &mut Ui, st: &mut AntennaState) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut st.kind, ElementKind::Isotropic, "Isotropic")
            .on_hover_text("Equal in all directions; shows the array factor alone");
        ui.selectable_value(&mut st.kind, ElementKind::Hertzian, "Hertzian")
            .on_hover_text("Short dipole along z: sin θ");
        ui.selectable_value(&mut st.kind, ElementKind::Dipole, "Dipole")
            .on_hover_text("Thin centre-fed dipole along z, sinusoidal current");
        ui.selectable_value(&mut st.kind, ElementKind::JPole, "J-pole")
            .on_hover_text("Half-wave wire fed at its end by a shorted quarter-wave section");
    });
    st.fit_view();
    let wl = st.wavelength();
    match st.kind {
        ElementKind::Dipole => {
            ui.horizontal(|ui| {
                ui.label("L");
                ui.add(
                    slider(&mut st.len_wl, LENGTH_WL)
                        .suffix(" λ")
                        .reads(Reads::new("λ", LENGTH_WL).fixed(2)),
                );
            });
            ui.label(RichText::new(format!("= {}", fmt::metres(st.len_wl * wl))).weak());
        }
        ElementKind::Hertzian => {
            ui.horizontal(|ui| {
                ui.label("ℓ");
                ui.add(
                    slider(&mut st.short_wl, SHORT_WL)
                        .logarithmic(true)
                        .suffix(" λ")
                        .reads(Reads::new("λ", SHORT_WL).fixed(3)),
                );
            })
            .response
            .on_hover_text("Changes only the radiation resistance");
        }
        ElementKind::Isotropic => {
            ui.label(RichText::new("An idealisation: no real antenna is isotropic.").weak());
        }
        ElementKind::JPole => j_pole(ui, st),
    }
    ui.horizontal(|ui| {
        ui.label("f");
        si_slider(ui, &mut st.freq_hz, FREQUENCY, "Hz");
    })
    .response
    .on_hover_text(if st.kind == ElementKind::JPole {
        "The lengths keep their part of λ; the wires keep their thickness"
    } else {
        "Only sets λ and the sizes in metres"
    });
    ui.label(RichText::new(format!("λ = {}", fmt::metres(wl))).weak());
}

/// Sizes of the J-pole and its two tunings.
fn j_pole(ui: &mut Ui, st: &mut AntennaState) {
    let f = st.freq_hz;
    let j = &mut st.j;
    let before = *j;
    let part = |ui: &mut Ui, name: &str, v: &mut f64, range: RangeInclusive<f64>, tip: &str| {
        ui.horizontal(|ui| {
            ui.label(name);
            let how = Reads::new("λ", range.clone()).fixed(4);
            ui.add(slider(v, range).suffix(" λ").reads(how));
        })
        .response
        .on_hover_text(tip);
    };
    part(
        ui,
        "radiator",
        &mut j.radiator_wl,
        RADIATOR_WL,
        "Wire above the section; resonant a little under λ/2",
    );
    part(
        ui,
        "section",
        &mut j.section_wl,
        SECTION_WL,
        "Two wires side by side, shorted at the bottom",
    );
    let section = j.section_wl;
    part(
        ui,
        "tap",
        &mut j.tap_wl,
        *TAP_WL.start()..=section,
        "Height of the feed point over the short",
    );
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Tap for a match")
            .on_hover_text("Tap and length of the section for SWR 1")
            .clicked()
        {
            j.tune(f);
        }
        if ui
            .button("Tap only")
            .on_hover_text("Lowest SWR that the section allows as it is")
            .clicked()
        {
            j.tap_only(f);
        }
        if ui
            .button("Resonant radiator")
            .on_hover_text("Length at which the end impedance is a pure resistance")
            .clicked()
        {
            j.resonate(f);
        }
    });
    let mut size = |name: &str, v: &mut f64, range: RangeInclusive<f64>, unit, tip: &str| {
        ui.horizontal(|ui| {
            ui.label(name);
            si_slider(ui, v, range, unit);
        })
        .response
        .on_hover_text(tip);
    };
    size(
        "wire",
        &mut j.diameter,
        DIAMETER,
        "m",
        "Diameter of both wires",
    );
    size(
        "spacing",
        &mut j.spacing,
        SPACING,
        "m",
        "Between the centres of the section's wires",
    );
    size("feeder", &mut j.feeder, FEEDER, "Ω", "Z₀ of the coax");
    ui.horizontal(|ui| {
        ui.label("v / c");
        let how = Reads::new("", VELOCITY).fixed(2);
        ui.add(slider(&mut j.velocity_factor, VELOCITY).reads(how));
    })
    .response
    .on_hover_text("Velocity factor of the section: under 1 with insulation between its wires");
    j.agree(j.spacing != before.spacing, j.tap_wl != before.tap_wl);
    if j.rough(f) {
        let note = "Thick or far apart against λ: the numbers are only a guide.";
        ui.label(RichText::new(note).small().weak());
    }
}

/// How the J-pole is matched, in numbers.
pub fn match_readout(ui: &mut Ui, st: &AntennaState) {
    table(ui, "antenna_match", &crate::jpole::rows(st));
    let notes = [
        "The section is an exact lossless line. The end impedance is an approximation, \
         good to about 20 %.",
        "The section's own field is left out: its two currents are opposite and close together.",
    ];
    for note in notes {
        ui.label(RichText::new(note).small().weak());
    }
}

/// Number, spacing, phase, axis, taper.
pub fn array(ui: &mut Ui, st: &mut AntennaState) {
    ui.horizontal(|ui| {
        ui.label("N");
        ui.add(slider(&mut st.n, ELEMENTS).unit("", ELEMENTS));
    })
    .response
    .on_hover_text("Number of elements");
    if st.n <= 1 {
        ui.label(RichText::new("One element: raise N to build an array.").weak());
        return;
    }
    let before = (st.phase_deg, st.spacing_wl);
    ui.horizontal(|ui| {
        ui.label("d");
        ui.add(
            slider(&mut st.spacing_wl, SPACING_WL)
                .suffix(" λ")
                .reads(Reads::new("λ", SPACING_WL).fixed(2)),
        );
    })
    .response
    .on_hover_text("Spacing between neighbours");
    ui.horizontal(|ui| {
        ui.label("α");
        ui.add(
            slider(&mut st.phase_deg, PHASE_DEG)
                .suffix("°")
                .reads(Reads::new("°", PHASE_DEG).fixed(0)),
        );
    })
    .response
    .on_hover_text("Phase step from one element to the next");
    if (st.phase_deg, st.spacing_wl) != before {
        st.sync_steer();
    }
    ui.horizontal(|ui| {
        ui.label("steer γ₀");
        let r = ui.add(
            slider(&mut st.steer_deg, STEER_DEG)
                .suffix("°")
                .reads(Reads::new("°", STEER_DEG).fixed(0)),
        );
        if r.changed() {
            st.apply_steer();
        }
    })
    .response
    .on_hover_text("Beam angle from the array axis: sets α = −kd·cos γ₀, wrapped to ±180°");
    ui.horizontal(|ui| {
        if ui.button("Broadside").clicked() {
            st.steer_deg = 90.0;
            st.apply_steer();
        }
        if ui.button("End-fire").clicked() {
            st.steer_deg = 0.0;
            st.apply_steer();
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Axis");
        ui.selectable_value(&mut st.axis, ArrayAxis::X, "Side by side (x)")
            .on_hover_text("Elements along x, dipoles parallel to z");
        ui.selectable_value(&mut st.axis, ArrayAxis::Z, "Collinear (z)")
            .on_hover_text("Elements along z, end to end");
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Taper");
        ui.selectable_value(&mut st.taper, Taper::Uniform, "Uniform");
        ui.selectable_value(&mut st.taper, Taper::Binomial, "Binomial")
            .on_hover_text("Amplitudes from Pascal's triangle");
    });
}

/// Scale and which views to show.
pub fn display(ui: &mut Ui, st: &mut AntennaState) {
    ui.horizontal(|ui| {
        ui.label("Scale");
        ui.selectable_value(&mut st.scale, Scale::Field, "Field");
        ui.selectable_value(&mut st.scale, Scale::Power, "Power");
        ui.selectable_value(&mut st.scale, Scale::Db, "dB");
    });
    if st.scale == Scale::Db {
        ui.horizontal(|ui| {
            ui.label("floor");
            ui.add(
                slider(&mut st.floor_db, FLOOR_DB)
                    .suffix(" dB")
                    .reads(Reads::new("dB", FLOOR_DB).step(5.0).fixed(0)),
            );
        });
    }
    let lone = st.n <= 1;
    if !lone && st.axis == ArrayAxis::X {
        ui.horizontal(|ui| {
            ui.label("cut φ");
            ui.add(
                slider(&mut st.cut_phi_deg, CUT_DEG)
                    .suffix("°")
                    .reads(Reads::new("°", CUT_DEG).step(5.0).fixed(0)),
            );
        })
        .response
        .on_hover_text("Plane of the elevation cut");
    }
    ui.checkbox(&mut st.show.marks, "Beam, half-power and null marks");
    let plot = if lone {
        "Pattern against θ"
    } else {
        "Array factor against ψ"
    };
    ui.checkbox(&mut st.show.factor, plot);
    ui.checkbox(&mut st.show.sketch, "Sketch of the antenna");
    if st.view != View::Cuts {
        ui.checkbox(&mut st.show.side_cuts, "Cuts beside the view");
    }
    if st.view == View::Wave {
        ui.separator();
        if !lone && st.axis == ArrayAxis::X {
            ui.horizontal(|ui| {
                ui.label("Plane");
                ui.selectable_value(&mut st.plane, Plane::Xy, "x–y")
                    .on_hover_text("Across the dipoles: the array factor alone");
                ui.selectable_value(&mut st.plane, Plane::Xz, "x–z")
                    .on_hover_text("Contains the dipoles: their nulls show");
            });
        }
        ui.checkbox(&mut st.show.compensate, "Multiply by r")
            .on_hover_text("Undo the 1/r decay so the beams stay visible");
    }
}

/// Up to four angles, then an ellipsis.
fn list(mut degs: Vec<f64>) -> String {
    degs.sort_by(f64::total_cmp);
    degs.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    let mut parts: Vec<String> = degs
        .iter()
        .take(4)
        .map(|d| format!("{}°", fmt::fixed(*d, 1)))
        .collect();
    if degs.len() > 4 {
        parts.push("…".into());
    }
    parts.join(", ")
}

/// Where the main beam points, in words.
pub fn beam_text(sol: &Solved) -> String {
    let ant = &sol.ant;
    let beam = sol.rad.beam;
    let top = sol.rad.peak * (1.0 - 1e-6);
    let same = |d: &Direction| ant.pattern(*d) >= top;
    let lobes = if ant.array.n > 1 {
        ant.array.twins(ant.cos_gamma(beam))
    } else {
        Vec::new()
    };
    match ant.symmetry() {
        Symmetry::Sphere => "every direction".into(),
        Symmetry::AboutZ => {
            let mut all = vec![beam.theta, PI - beam.theta];
            all.extend(lobes.iter().map(|c| c.acos()));
            all.retain(|t| same(&Direction::new(*t, 0.0)));
            format!(
                "θ = {},  all φ",
                list(all.iter().map(|t| t.to_degrees()).collect())
            )
        }
        Symmetry::AboutX => {
            let mut all = vec![ant.cos_gamma(beam).clamp(-1.0, 1.0).acos()];
            all.extend(lobes.iter().map(|c| c.acos()));
            all.retain(|g| same(&Direction::new(FRAC_PI_2, *g)));
            format!(
                "γ = {} from x,  a cone",
                list(all.iter().map(|g| g.to_degrees()).collect())
            )
        }
        Symmetry::None => {
            // mirror images and the other lobes
            let mut all = Vec::new();
            for theta in [beam.theta, PI - beam.theta] {
                all.push(Direction::new(theta, beam.phi));
                all.push(Direction::new(theta, -beam.phi));
                for c in &lobes {
                    let x = c / theta.sin();
                    if x.abs() <= 1.0 {
                        all.push(Direction::new(theta, x.acos()));
                    }
                }
            }
            all.retain(same);
            let thetas = list(all.iter().map(|d| d.theta.to_degrees()).collect());
            // fold φ onto 0…180°
            let fold = |p: f64| {
                let p = p.to_degrees().rem_euclid(360.0);
                if p > 180.0 {
                    360.0 - p
                } else {
                    p
                }
            };
            let phis: Vec<f64> = all.iter().map(|d| fold(d.phi)).collect();
            let both = phis.iter().any(|p| *p > 0.05 && *p < 179.95);
            let sign = if both { "±" } else { "" };
            format!("θ = {},  φ = {sign}{}", thetas, list(phis))
        }
    }
}

type Rows = Vec<(&'static str, String)>;

/// Directivity, area and beam direction.
pub fn pattern_readout(ui: &mut Ui, st: &mut AntennaState) {
    table(ui, "antenna_pattern", &pattern_rows(st));
    ui.label(
        RichText::new("Ideal currents: no loss, no mutual coupling, so gain = D.")
            .small()
            .weak(),
    );
}

fn pattern_rows(st: &mut AntennaState) -> Rows {
    let sol = st.solved();
    let wl = st.wavelength();
    let d = sol.rad.directivity();
    let area = sol.rad.area_wl2();
    vec![
        (
            "directivity D",
            format!("{}  ({} dBi)", fmt::sig(d, 4), fmt::fixed(sol.rad.dbi(), 2)),
        ),
        ("A_e = λ²D/4π", format!("{} λ²", fmt::sig(area, 4))),
        ("", format!("= {}", fmt::area(area * wl * wl))),
        ("main beam", beam_text(&sol)),
    ]
}

fn nulls_text(st: &AntennaState, sol: &Solved, which: Which, rep: &CutReport) -> String {
    let (cut, _) = sol.cut(which);
    match rep.nulls.len() {
        0 => "none".into(),
        n if n > 4 => format!("{n} in this cut"),
        _ => {
            let parts: Vec<String> = rep
                .nulls
                .iter()
                .map(|t| {
                    let d = cut.direction(*t);
                    match which {
                        Which::Elevation => {
                            let far = (d.phi - st.cut_phi_deg.to_radians()).abs() > 1.0
                                && d.theta.sin() > 1e-4;
                            format!("{}{}", deg(d.theta), if far { " far" } else { "" })
                        }
                        Which::Azimuth => deg(d.phi),
                    }
                })
                .collect();
            parts.join(", ")
        }
    }
}

/// Peak, beamwidth, side lobe, nulls.
pub fn cut_readout(ui: &mut Ui, st: &mut AntennaState, which: Which) {
    let Some(rows) = cut_rows(st, which) else {
        ui.label(RichText::new(DEAD).weak());
        return;
    };
    let id = match which {
        Which::Elevation => "antenna_elev",
        Which::Azimuth => "antenna_azim",
    };
    table(ui, id, &rows);
    let sol = st.solved();
    let (_, rep) = sol.cut(which);
    let far = rep.nulls.len() <= 4 && which == Which::Elevation;
    if far && (rep.side_lobe.is_some() || !rep.nulls.is_empty()) {
        ui.label(
            RichText::new("far = other side of z, at φ + 180°")
                .small()
                .weak(),
        );
    }
}

const DEAD: &str = "The whole cut is a null.";

/// `None` if the whole cut is a null.
fn cut_rows(st: &mut AntennaState, which: Which) -> Option<Rows> {
    let sol = st.solved();
    let (cut, rep) = sol.cut(which);
    if rep.peak <= 1e-7 * sol.rad.peak {
        return None;
    }
    let below = rep.peak / sol.rad.peak;
    let mut peak = angle_text(&cut, rep.peak_angle);
    if flat(rep) {
        peak = "the same all round".into();
    }
    if below < 1.0 - 1e-6 {
        peak += &format!("  ({})", db_text(below));
    }
    let hpbw = match rep.hpbw() {
        Some(w) => format!("{}°", fmt::fixed(w.to_degrees(), 1)),
        None => "none: never 3 dB down".into(),
    };
    let side = match rep.side_lobe {
        Some(s) => format!(
            "{} at {}",
            db_text(s.level),
            angle_text(&cut, s.angle).replace(", far side", " far")
        ),
        None => "none".into(),
    };
    Some(vec![
        ("peak", peak),
        ("HPBW", hpbw),
        ("first side lobe", side),
        ("nulls", nulls_text(st, &sol, which, rep)),
    ])
}

/// kd, α, visible region, steering.
pub fn array_readout(ui: &mut Ui, st: &mut AntennaState) {
    let pal = Palette::of(ui);
    table(ui, "antenna_array", &array_rows(st));
    let arr = st.array();
    let steered = st.steered_lobe();
    if let Some((m, _)) = steered.filter(|l| l.0 != 0) {
        let note = format!("α is wrapped to ±180°, so the steered beam is the lobe m = {m}.");
        ui.label(RichText::new(note.replace('-', "−")).small().weak());
    }
    if arr.has_grating_lobes() {
        let tip = match steered {
            Some((_, c)) => format!(
                "  Keep d < {} λ at this steering angle.",
                fmt::sig(spacing_limit(c), 3)
            ),
            None => String::new(),
        };
        ui.label(
            RichText::new(format!(
                "Grating lobes: {} full-height beams of the array factor are visible.{tip}",
                arr.lobes().len()
            ))
            .small()
            .color(pal.h),
        );
    }
    let (len, what) = match st.kind {
        ElementKind::Dipole => (st.len_wl, "Collinear dipoles longer than d would overlap."),
        ElementKind::JPole => (
            0.5 + st.j.section_wl,
            "Collinear J-poles longer than d would overlap.",
        ),
        _ => (0.0, ""),
    };
    if st.axis == ArrayAxis::Z && len > st.spacing_wl + 1e-9 {
        ui.label(RichText::new(what).small().color(pal.h));
    }
}

fn array_rows(st: &AntennaState) -> Rows {
    let arr = st.array();
    let wl = st.wavelength();
    let (lo, hi) = arr.visible();
    let d0 = |x: f64| fmt::fixed(x.to_degrees(), 1);
    let steered = st.steered_lobe();
    let steer = match steered {
        Some((_, c)) => {
            let g = c.acos().to_degrees();
            format!(
                "γ₀ = {}°  ({}° off broadside)",
                fmt::fixed(g, 1),
                fmt::fixed((90.0 - g).abs(), 1)
            )
        }
        None => "no real angle: |α| > kd".into(),
    };
    let lobes = arr.lobes();
    let lobe_text = if lobes.is_empty() {
        "none in the visible region".to_owned()
    } else {
        format!(
            "γ = {}",
            list(lobes.iter().map(|l| l.1.acos().to_degrees()).collect())
        )
    };
    let aperture = (arr.n - 1) as f64 * arr.spacing_wl;
    vec![
        (
            "kd",
            format!("{}°  ({} rad)", d0(arr.kd()), fmt::sig(arr.kd(), 4)),
        ),
        ("α", format!("{}°", d0(arr.phase))),
        ("visible ψ", format!("{}° … {}°", d0(lo), d0(hi))),
        (
            match steered {
                Some((m, _)) if m != 0 => "cos γ₀ = (2πm − α)/kd",
                _ => "cos γ₀ = −α/kd",
            },
            steer,
        ),
        ("lobes at ψ = 2πm", lobe_text),
        (
            "length (N−1)d",
            format!(
                "{} λ = {}",
                fmt::sig(aperture, 4),
                fmt::metres(aperture * wl)
            ),
        ),
    ]
}

/// Radiation resistance of one element.
pub fn element_readout(ui: &mut Ui, st: &mut AntennaState) {
    if st.n > 1 {
        ui.label(
            RichText::new(
                "Radiation resistance is given for a single element only: \
                 in an array it changes with mutual coupling, which is not modelled.",
            )
            .small()
            .weak(),
        );
        return;
    }
    let rows = element_rows(st);
    if !rows.is_empty() {
        table(ui, "antenna_element", &rows);
    }
    match st.element() {
        Element::Isotropic => {
            ui.label(RichText::new("No current model: no resistance to give.").weak());
        }
        Element::Hertzian => {}
        Element::JPole { .. } => {
            let note = "The feed is not in the middle: what the feeder sees is under Match.";
            ui.label(RichText::new(note).small().weak());
        }
        e @ Element::Dipole { len_wl } => {
            let Some(res) = e.resistance() else { return };
            let note = if res.at_feed.is_none() {
                "The feed is at a current null: the sinusoidal-current model \
                 gives no finite value there (real thin dipoles: order of kΩ)."
            } else if len_wl < 0.5 {
                "L < λ/2: the sinusoid's maximum is not reached on the wire; \
                 the feed value is the useful one."
            } else {
                "R(feed) = R(max) / sin²(kL/2), each from P = |I|²R/2."
            };
            ui.label(RichText::new(note).small().weak());
        }
    }
}

fn element_rows(st: &AntennaState) -> Rows {
    let wl = st.wavelength();
    let element = st.element();
    match (element, element.resistance()) {
        (Element::Hertzian, _) => vec![
            ("length ℓ", fmt::metres(st.short_wl * wl)),
            (
                "R ≈ 80π²(ℓ/λ)²",
                fmt::si(hertzian_resistance(st.short_wl), "Ω"),
            ),
        ],
        (Element::Dipole { len_wl }, Some(res)) => vec![
            ("length L", fmt::metres(len_wl * wl)),
            ("R at current max", fmt::si(res.at_max, "Ω")),
            (
                "R at the feed",
                res.at_feed.map_or("→ ∞".into(), |r| fmt::si(r, "Ω")),
            ),
        ],
        (Element::JPole { .. }, Some(res)) => vec![("R at current max", fmt::si(res.at_max, "Ω"))],
        _ => Vec::new(),
    }
}

/// Values under both cursors.
pub fn cursor_readout(ui: &mut Ui, st: &mut AntennaState) {
    table(ui, "antenna_cursor", &cursor_rows(st));
    ui.label(
        RichText::new("Drag on a polar cut to move its cursor.")
            .small()
            .weak(),
    );
}

fn cursor_rows(st: &mut AntennaState) -> Rows {
    let sol = st.solved();
    let mut rows = Vec::new();
    for (which, name) in [(Which::Elevation, "elevation"), (Which::Azimuth, "azimuth")] {
        let d = st.cursor(which);
        let v = sol.level(d);
        let gain = sol.rad.gain(v * sol.rad.peak);
        rows.push((name, direction_text(d)));
        rows.push(("", format!("{}  ({})", fmt::fixed(v, 3), db_text(v))));
        let dbi = if v >= 1e-9 {
            format!("{} dBi", fmt::fixed(10.0 * gain.log10(), 2))
        } else {
            "−∞ dBi".into()
        };
        rows.push(("", format!("D(θ, φ) = {dbi}")));
    }
    rows
}

/// The numbers of the readout panel.
pub fn report(st: &mut AntennaState) -> Vec<(String, String)> {
    let mut out = joined("", pattern_rows(st));
    if st.kind == ElementKind::JPole {
        out.extend(joined("J-pole, ", crate::jpole::rows(st)));
    }
    for (which, name) in [
        (Which::Elevation, "Elevation cut"),
        (Which::Azimuth, "Azimuth cut"),
    ] {
        match cut_rows(st, which) {
            Some(rows) => out.extend(joined(&format!("{name}, "), rows)),
            None => out.push((name.into(), DEAD.into())),
        }
    }
    if st.n > 1 {
        out.extend(joined("Array, ", array_rows(st)));
    } else {
        out.extend(joined("Element, ", element_rows(st)));
    }
    out.extend(joined("Cursor, ", cursor_rows(st)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PRESETS;

    fn beam(i: usize) -> String {
        let mut st = AntennaState::default();
        (PRESETS[i].apply)(&mut st);
        beam_text(&st.solved())
    }

    #[test]
    fn drawing_the_controls_changes_nothing() {
        let ctx = egui::Context::default();
        for d in [0.5, 0.803] {
            let mut st = AntennaState {
                n: 8,
                spacing_wl: d,
                steer_deg: 45.0,
                ..Default::default()
            };
            st.apply_steer();
            let (alpha, len) = (st.phase_deg, st.len_wl);
            for _ in 0..3 {
                let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    element(ui, &mut st);
                    array(ui, &mut st);
                    display(ui, &mut st);
                });
                out.drop_without_applying_deltas();
            }
            // 0.803 λ must not become 0.80 λ
            assert_eq!((st.phase_deg, st.spacing_wl), (alpha, d));
            assert_eq!((st.steer_deg, st.len_wl), (45.0, len));
        }
    }

    #[test]
    fn beams_in_words() {
        assert_eq!(beam(0), "θ = 90.0°,  all φ");
        assert_eq!(beam(3), "θ = 42.6°, 137.4°,  all φ");
        assert_eq!(beam(7), "γ = 90.0° from x,  a cone");
        assert_eq!(beam(8), "γ = 0.0°, 180.0° from x,  a cone");
        assert_eq!(beam(9), "γ = 0.0° from x,  a cone");
        assert_eq!(beam(10), "θ = 90.0°,  φ = ±90.0°");
        assert_eq!(beam(11), "θ = 90.0°,  φ = ±60.0°");
        assert_eq!(beam(12), "γ = 48.2°, 90.0°, 131.8° from x,  a cone");
        assert_eq!(beam(14), "θ = 90.0°,  all φ");
    }

    /// ψ = 0 out of sight: two side lobes tie for the main beam.
    ///
    /// |AF| = |sin 3ψ / (6 sin ψ/2)| peaks at ψ = ±86.67° besides 0; cos γ = (ψ + 360°m − α)/108°.
    #[test]
    fn equal_beams_are_all_named() {
        let mut st = AntennaState::default();
        (PRESETS[7].apply)(&mut st);
        (st.n, st.spacing_wl, st.phase_deg) = (6, 0.3, 180.0);
        assert_eq!(beam_text(&st.solved()), "γ = 30.2°, 149.8° from x,  a cone");
        st.kind = ElementKind::Dipole;
        st.phase_deg = 170.0;
        assert_eq!(beam_text(&st.solved()), "θ = 90.0°,  φ = ±16.9°, 140.5°");
    }

    #[test]
    fn lists_are_short() {
        assert_eq!(list(vec![3.0, 1.0, 1.01, 2.0]), "1.0°, 2.0°, 3.0°");
        assert_eq!(
            list(vec![1.0, 2.0, 3.0, 4.0, 5.0]),
            "1.0°, 2.0°, 3.0°, 4.0°, …"
        );
    }
}
