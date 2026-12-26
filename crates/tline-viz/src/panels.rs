//! Side-panel controls and readouts.

use std::ops::RangeInclusive;

use egui::{pos2, vec2, Align2, FontId, RichText, Sense, Shape, SliderClamping, Stroke, Ui};
use lab_ui::knobs::{DragValue, Slider};
use lab_ui::plot::arrow;
use lab_ui::widgets::{joined, si_slider, table};
use lab_ui::{fmt, NumberBox, Palette, Reads};
use rf_core::{
    dist_to_vmax, dist_to_vmin, mismatch_loss_db, return_loss_db, swr, Bounce, LineSolution,
    Source, C64,
};

use crate::state::{LineState, LoadKind, Mode};
use crate::transient::volts;

pub(crate) const Z0: RangeInclusive<f64> = 1.0..=1000.0;
pub(crate) const LENGTH_WL: RangeInclusive<f64> = 0.05..=3.0;
/// One-way loss, dB.
pub(crate) const LOSS_DB: RangeInclusive<f64> = 0.0..=12.0;
pub(crate) const FREQUENCY: RangeInclusive<f64> = 1e3..=1e11;
/// Velocity over c.
pub(crate) const VELOCITY: RangeInclusive<f64> = 0.2..=1.0;
pub(crate) const VOLT: RangeInclusive<f64> = 0.01..=1000.0;
pub(crate) const OHM: RangeInclusive<f64> = 0.0..=10_000.0;
pub(crate) const REACTANCE: RangeInclusive<f64> = -10_000.0..=10_000.0;
/// Sliders of the transient resistors.
const RESISTOR: RangeInclusive<f64> = 0.0..=500.0;
/// Pulse width, one-way delays.
pub(crate) const WIDTH: RangeInclusive<f64> = 0.05..=3.0;
/// Length of the transient line, metres.
pub(crate) const LENGTH: RangeInclusive<f64> = 0.001..=100_000.0;
/// Delays shown.
pub(crate) const DELAYS: RangeInclusive<f64> = 3.0..=24.0;

/// Slider that leaves its value alone.
///
/// egui's default rounds and clamps it on every draw.
fn slider(v: &mut f64, range: RangeInclusive<f64>) -> Slider<'_> {
    Slider::new(v, range).clamping(SliderClamping::Edits)
}

/// Steady state or transient.
pub fn mode(ui: &mut Ui, st: &mut LineState) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.mode, Mode::Steady, "Sinusoidal")
            .on_hover_text("Steady state: standing waves, impedance along the line");
        ui.selectable_value(&mut st.mode, Mode::Transient, "Transient")
            .on_hover_text("Step or pulse: reflections and the bounce diagram");
    });
}

fn ohms(ui: &mut Ui, label: &str, value: &mut f64, range: RangeInclusive<f64>) {
    ui.label(label);
    ui.add(
        DragValue::new(value)
            .speed(0.5)
            .max_decimals(2)
            .suffix(" Ω")
            .unit("Ω", range),
    );
}

fn volts_peak(ui: &mut Ui, st: &mut LineState, tip: &str) {
    ui.label("Vg").on_hover_text(tip);
    let field = DragValue::new(&mut st.vg).unit("V", VOLT).speed(0.05);
    ui.add(field.max_decimals(2).suffix(" V peak"))
        .on_hover_text(tip);
}

/// Line and generator, steady state.
pub fn line(ui: &mut Ui, st: &mut LineState) {
    ui.horizontal(|ui| {
        ohms(ui, "Z₀", &mut st.z0, Z0);
    });
    ui.add(
        slider(&mut st.len_wl, LENGTH_WL)
            .text("λ long")
            .reads(Reads::new("λ", LENGTH_WL).fixed(3)),
    );
    ui.add(
        slider(&mut st.loss_db, LOSS_DB)
            .text("dB loss")
            .reads(Reads::new("dB", LOSS_DB).fixed(1)),
    )
    .on_hover_text("One-way attenuation over the whole line");
    ui.horizontal(|ui| {
        ui.label("f");
        si_slider(ui, &mut st.freq_hz, FREQUENCY, "Hz");
    });
    velocity(ui, st);
    ui.label(
        RichText::new(format!(
            "λ = {},  line = {}",
            fmt::si(st.wavelength(), "m"),
            fmt::si(st.wavelength() * st.len_wl, "m")
        ))
        .small()
        .weak(),
    );
}

fn velocity(ui: &mut Ui, st: &mut LineState) {
    let how = Reads::new("", VELOCITY).fixed(2);
    ui.add(slider(&mut st.vf, VELOCITY).text("v / c").reads(how))
        .on_hover_text("Velocity factor: 1/√εr of the insulation");
}

pub fn generator(ui: &mut Ui, st: &mut LineState) {
    ui.horizontal(|ui| {
        volts_peak(
            ui,
            st,
            "Open-circuit voltage, peak value: 1 V behind 50 Ω can deliver 2.5 mW",
        );
    });
    ui.horizontal(|ui| {
        ohms(ui, "Rg", &mut st.rg, OHM);
        ohms(ui, "Xg", &mut st.xg, REACTANCE);
    });
}

pub fn load(ui: &mut Ui, st: &mut LineState) {
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in [
            (LoadKind::Matched, "Matched"),
            (LoadKind::Short, "Short"),
            (LoadKind::Open, "Open"),
            (LoadKind::Custom, "R + jX"),
        ] {
            ui.selectable_value(&mut st.load_kind, kind, name);
        }
    });
    if st.load_kind == LoadKind::Custom {
        ui.horizontal(|ui| {
            ohms(ui, "R", &mut st.rl, OHM);
            ohms(ui, "X", &mut st.xl, REACTANCE);
        });
    }
}

/// Source, line and load, transient.
pub fn transient(ui: &mut Ui, st: &mut LineState) {
    ui.horizontal(|ui| {
        ui.label("Source");
        ui.selectable_value(&mut st.pulse, false, "Step");
        ui.selectable_value(&mut st.pulse, true, "Pulse");
    });
    if st.pulse {
        ui.add(
            slider(&mut st.width, WIDTH)
                .text("T wide")
                .reads(Reads::new("T", WIDTH).fixed(2)),
        );
    }
    ui.horizontal(|ui| {
        volts_peak(ui, st, "Open-circuit voltage: height of the step or pulse");
        ohms(ui, "Z₀", &mut st.z0, Z0);
    });
    ui.add(
        slider(&mut st.t_rg, RESISTOR)
            .text("Ω  Rg")
            .reads(Reads::new("Ω", RESISTOR).most(2)),
    );
    ui.checkbox(&mut st.t_open, "Open-circuit load");
    if !st.t_open {
        ui.add(
            slider(&mut st.t_rl, RESISTOR)
                .text("Ω  R_L")
                .reads(Reads::new("Ω", RESISTOR).most(2)),
        );
    }
    ui.horizontal(|ui| {
        if ui.button("Rg = Z₀").clicked() {
            st.t_rg = st.z0;
        }
        if ui.button("R_L = Z₀").clicked() {
            st.t_open = false;
            st.t_rl = st.z0;
        }
        if ui.button("Short").clicked() {
            st.t_open = false;
            st.t_rl = 0.0;
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Length");
        ui.add(
            DragValue::new(&mut st.len_m)
                .speed(0.05)
                .max_decimals(3)
                .suffix(" m")
                .unit("m", LENGTH),
        );
    });
    velocity(ui, st);
}

pub fn display(ui: &mut Ui, st: &mut LineState) {
    ui.checkbox(&mut st.show.parts, "Forward and reflected waves");
    ui.checkbox(&mut st.show.current, "Current plot");
    match st.mode {
        Mode::Steady => {
            ui.checkbox(&mut st.show.envelope, "Envelope, V max and V min");
            ui.checkbox(&mut st.show.impedance, "Impedance plot");
        }
        Mode::Transient => {
            ui.add(
                slider(&mut st.t_max, DELAYS)
                    .text("T shown")
                    .reads(Reads::new("T", DELAYS).fixed(0)),
            );
        }
    }
}

/// Time scrubber for the transient.
pub fn time(ui: &mut Ui, st: &mut LineState) {
    let mut t = st.tclock.t.min(st.t_max);
    let r = ui.add(
        slider(&mut t, 0.0..=st.t_max)
            .text("t / T")
            .reads(Reads::new("T", 0.0..=st.t_max).fixed(2)),
    );
    if r.changed() {
        st.tclock.t = t;
        st.tclock.playing = false;
    }
}

/// Zero out rounding noise below `scale`.
fn tidy(z: C64, scale: f64) -> C64 {
    let snap = |x: f64| if x.abs() < 1e-9 * scale { 0.0 } else { x };
    C64::new(snap(z.re), snap(z.im))
}

/// Impedance text; huge values read as open.
fn impedance_text(z: C64, z0: f64) -> String {
    if !z.re.is_finite() || !z.im.is_finite() || z.norm() > 1e9 * z0 {
        "∞  (open)".into()
    } else {
        format!("{} Ω", fmt::complex(tidy(z, z0), 4))
    }
}

/// V and I of a generator without resistance on a line at resonance.
const RESONANT: &str = "none: resonance without loss";

type Rows = Vec<(&'static str, String)>;

/// Whole-circuit numbers, steady state.
pub fn steady_readout(ui: &mut Ui, st: &LineState) {
    table(ui, "tline_steady", &steady_rows(st));
}

fn steady_rows(st: &LineState) -> Rows {
    let sol = st.circuit().solve();
    let g = sol.gamma_load;
    let mag = g.norm();
    // loss makes the ratio smaller toward the generator
    let ratio = if sol.lossless() {
        "SWR"
    } else {
        "SWR at the load"
    };
    let mut rows = vec![
        ("Γ at the load", fmt::gamma(g, 4)),
        (ratio, fmt::sig(sol.swr(), 4)),
        (
            "return loss",
            format!("{} dB", fmt::capped(return_loss_db(mag), 4, 4)),
        ),
        (
            "mismatch loss",
            format!("{} dB", fmt::capped(mismatch_loss_db(mag), 3, 4)),
        ),
        ("Z in", impedance_text(sol.z_in(), sol.z0)),
    ];
    if !sol.lossless() {
        rows.push(("Γ at the input", fmt::gamma(sol.gamma_in, 4)));
        rows.push(("SWR at the input", fmt::sig(swr(sol.gamma_in.norm()), 4)));
    }
    let avail = sol.power_available();
    let (v_scale, i_scale) = (sol.vg, sol.vg / sol.z0);
    // noise floor for the power rows
    let p_scale = sol.vg * sol.vg / sol.z0;
    let watts = |p: f64| fmt::si(if p.abs() < 1e-9 * p_scale { 0.0 } else { p }, "W");
    let steady = |text: String| match sol.unbounded() {
        true => RESONANT.into(),
        false => text,
    };
    let volts = |s: f64| steady(fmt::polar_si(tidy(sol.v(s), v_scale), "V"));
    let amps = |s: f64| steady(fmt::polar_si(tidy(sol.i(s), i_scale), "A"));
    rows.extend([
        ("V at the input", volts(0.0)),
        ("V at the load", volts(1.0)),
        ("I at the load", amps(1.0)),
        ("power into line", steady(watts(sol.power(0.0)))),
        ("power in load", steady(watts(sol.power(1.0)))),
        ("available power", fmt::si(avail, "W")),
    ]);
    if avail.is_finite() && avail > 0.0 {
        rows.push((
            "delivered / available",
            fmt::percent(sol.power(1.0) / avail),
        ));
    }
    if mag > 1e-6 && sol.lossless() {
        let on_line = |d: f64| match d <= st.len_wl + 1e-9 {
            true => fmt::lambda(d),
            false => "none, the line is too short".into(),
        };
        rows.push(("first V max", on_line(dist_to_vmax(g))));
        rows.push(("first V min", on_line(dist_to_vmin(g))));
    }
    rows
}

/// Phasors at the probe.
pub fn probe_readout(ui: &mut Ui, st: &LineState) {
    let sol = st.circuit().solve();
    table(ui, "tline_probe", &probe_rows(st, &sol));
    crank(ui, &sol, st.probe);
}

fn probe_rows(st: &LineState, sol: &LineSolution) -> Rows {
    let s = st.probe;
    let steady = |text: String| match sol.unbounded() {
        true => RESONANT.into(),
        false => text,
    };
    vec![
        ("from the load", fmt::lambda(st.probe_d())),
        ("V", steady(fmt::polar_si(tidy(sol.v(s), sol.vg), "V"))),
        (
            "I",
            steady(fmt::polar_si(tidy(sol.i(s), sol.vg / sol.z0), "A")),
        ),
        ("Z = V/I", impedance_text(sol.z_at(s), sol.z0)),
        ("Γ(d)", fmt::gamma(sol.gamma_at(s), 4)),
    ]
}

/// Phasor sum V = V⁺(1+Γ(d)).
fn crank(ui: &mut Ui, sol: &LineSolution, s: f64) {
    let pal = Palette::of(ui);
    let size = vec2(ui.available_width().min(270.0), 150.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    lab_ui::render::inset(&p, rect, &pal);
    let scale = (rect.width() / 2.35).min(rect.height() / 2.25);
    let origin = pos2(rect.left() + 0.12 * scale + 4.0, rect.center().y);
    let at = |z: C64| origin + vec2(z.re as f32, -z.im as f32) * scale;
    let g = sol.gamma_at(s);
    let one = C64::new(1.0, 0.0);
    let circle = |radius: f64, stroke: Stroke| {
        let pts: Vec<_> = (0..=64)
            .map(|k| at(one + C64::from_polar(radius, std::f64::consts::TAU * k as f64 / 64.0)))
            .collect();
        p.add(Shape::line(pts, stroke));
    };
    circle(1.0, Stroke::new(1.0, pal.grid));
    // no circle through a single point
    if g.norm() > 1e-6 {
        circle(g.norm(), Stroke::new(1.0, pal.weak));
    }
    arrow(&p, origin, at(one), Stroke::new(2.0, pal.fwd));
    arrow(&p, at(one), at(one + g), Stroke::new(2.0, pal.bwd));
    arrow(&p, origin, at(one + g), Stroke::new(2.0, pal.e));
    let font = FontId::proportional(11.5);
    p.text(
        at(C64::new(0.5, 0.0)) + vec2(0.0, 3.0),
        Align2::CENTER_TOP,
        "1  (forward)",
        font.clone(),
        pal.ink,
    );
    p.text(
        at(one + g) + vec2(5.0, 0.0),
        Align2::LEFT_CENTER,
        "Γ(d)",
        font,
        pal.ink,
    );
    ui.label(
        RichText::new(format!(
            "|V| / |V⁺| = |1 + Γ(d)| = {}.  Moving the probe toward the generator turns Γ(d) clockwise.",
            fmt::reading((one + g).norm(), 3)
        ))
        .small(),
    );
}

/// Coefficients and the first bounces.
pub fn transient_readout(ui: &mut Ui, st: &LineState) {
    let b = st.bounce();
    table(ui, "tline_transient", &bounce_rows(st, &b));
    ui.add_space(4.0);
    ui.label(RichText::new("Waves, in launch order").strong());
    let rows = wave_rows(st, &b);
    let rows: Vec<(&str, String)> = rows.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    table(ui, "tline_legs", &rows);
    ui.add_space(4.0);
    ui.label(RichText::new(moment(st)).strong());
    table(ui, "tline_now", &moment_rows(st, &b));
}

fn bounce_rows(st: &LineState, b: &Bounce) -> Rows {
    let v = |x: f64| fmt::on_scale(x, volts(b), 4, "V");
    let mut rows = vec![
        ("Γg = (Rg−Z₀)/(Rg+Z₀)", fmt::fixed(b.gamma_g(), 4)),
        ("ΓL = (R_L−Z₀)/(R_L+Z₀)", fmt::fixed(b.gamma_l(), 4)),
        ("first wave  Vg·Z₀/(Rg+Z₀)", v(b.v_first())),
        ("one-way delay T", fmt::si(st.delay(), "s")),
    ];
    if b.source == Source::Step {
        let settled = |text: String| match b.settles() {
            true => text,
            false => "none, it never settles".into(),
        };
        rows.push(("final V = Vg·R_L/(Rg+R_L)", settled(v(b.v_final()))));
        rows.push(("final I", settled(fmt::si(b.i_final(), "A"))));
    }
    rows
}

fn wave_rows(st: &LineState, b: &Bounce) -> Vec<(String, String)> {
    b.legs(st.t_max.min(10.0))
        .iter()
        .map(|leg| {
            let dir = if leg.forward { "to load" } else { "back" };
            (
                format!("t = {} T, {dir}", fmt::fixed(leg.t_start, 0)),
                fmt::signed_on_scale(leg.amp, volts(b), 4, "V"),
            )
        })
        .collect()
}

/// The instant on show.
fn moment(st: &LineState) -> String {
    format!("At t = {} T", fmt::fixed(st.tclock.t.min(st.t_max), 2))
}

fn moment_rows(st: &LineState, b: &Bounce) -> Rows {
    let scale = volts(b);
    let v = |x: f64| fmt::on_scale(x, scale, 4, "V");
    let t = st.tclock.t.min(st.t_max);
    let i = b.i(st.probe, t);
    // rounding noise of settled waves
    let i = if i.abs() < 1e-9 * scale / b.z0 {
        0.0
    } else {
        i
    };
    vec![
        ("V generator end", v(b.v(0.0, t))),
        ("V at the probe", v(b.v(st.probe, t))),
        ("V load end", v(b.v(1.0, t))),
        ("I at the probe", fmt::si(i, "A")),
    ]
}

/// The numbers of the readout panel.
pub fn report(st: &LineState) -> Vec<(String, String)> {
    match st.mode {
        Mode::Steady => {
            let mut out = joined("", steady_rows(st));
            let sol = st.circuit().solve();
            out.extend(joined("At the probe, ", probe_rows(st, &sol)));
            out
        }
        Mode::Transient => {
            let b = st.bounce();
            let mut out = joined("", bounce_rows(st, &b));
            out.extend(joined("Wave at ", wave_rows(st, &b)));
            let now = format!("{}, ", moment(st));
            out.extend(joined(&now, moment_rows(st, &b)));
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(st: &LineState, name: &str) -> Option<String> {
        report(st).into_iter().find(|r| r.0 == name).map(|r| r.1)
    }

    /// Ends of the ranges, where a formula has nothing to say.
    #[test]
    fn readouts_at_the_edges() {
        let mut st = LineState {
            len_wl: 0.05,
            ..Default::default()
        };
        assert_eq!(row(&st, "first V max").unwrap(), "0.0369 λ");
        assert!(row(&st, "first V min").unwrap().starts_with("none"));
        st.len_wl = 0.3;
        assert_eq!(row(&st, "first V min").unwrap(), "0.2869 λ");

        // 12 dB one way: |Γ| falls by 24 dB
        (st.load_kind, st.loss_db, st.len_wl) = (LoadKind::Short, 12.0, 0.25);
        assert_eq!(row(&st, "SWR"), None);
        assert_eq!(row(&st, "SWR at the load").unwrap(), "∞");
        let g = 10f64.powf(-24.0 / 20.0);
        let want = fmt::sig((1.0 + g) / (1.0 - g), 4);
        assert_eq!(row(&st, "SWR at the input").unwrap(), want);
        assert_eq!(row(&st, "first V max"), None);

        let mut st = LineState {
            mode: Mode::Transient,
            t_rg: 0.0,
            t_rl: 0.0,
            ..Default::default()
        };
        let last = "final V = Vg·R_L/(Rg+R_L)";
        for open in [false, true] {
            st.t_open = open;
            for name in [last, "final I"] {
                let text = row(&st, name).unwrap();
                assert_eq!(text, "none, it never settles", "{open} {name}");
            }
        }
        st.t_rg = 50.0;
        assert_eq!(row(&st, last).unwrap(), "1.000 V");
        for (name, value) in report(&st) {
            assert!(!value.contains(['–', '∞']), "{name}: {value}");
        }
    }

    /// Zin = jZ0·tan βl = 0 for a shorted half wave, −jZ0·cot βl = 0 for an open quarter wave.
    #[test]
    fn a_lossless_resonance_has_no_voltage_to_give() {
        for (load_kind, len_wl, zg_x) in [
            (LoadKind::Open, 0.25, 0.0),
            (LoadKind::Short, 0.5, 0.0),
            // −j50 Ω cancels the j50 Ω of a shorted eighth wave
            (LoadKind::Short, 0.125, -50.0),
        ] {
            let mut st = LineState {
                load_kind,
                len_wl,
                ..Default::default()
            };
            (st.rg, st.xg) = (0.0, zg_x);
            for name in ["V at the load", "I at the load", "power into line"] {
                assert_eq!(row(&st, name).unwrap(), RESONANT, "{load_kind:?} {name}");
            }
            assert_eq!(row(&st, "At the probe, V").unwrap(), RESONANT);
            st.rg = 50.0;
            assert!(row(&st, "V at the load").unwrap().contains('∠'));
        }
    }

    #[test]
    fn transient_loops_with_the_scrubber_shown() {
        let ctx = egui::Context::default();
        let mut st = LineState {
            mode: Mode::Transient,
            t_max: 3.0,
            ..Default::default()
        };
        let (mut top, mut wrapped) = (0.0f64, false);
        for k in 0..600 {
            let input = egui::RawInput {
                time: Some(k as f64 / 60.0),
                ..Default::default()
            };
            let before = st.tclock.t;
            ctx.run_ui(input, |ui| {
                time(ui, &mut st);
                crate::show(ui, &mut st);
            })
            .drop_without_applying_deltas();
            top = top.max(st.tclock.t);
            wrapped |= st.tclock.t < before;
        }
        assert!(wrapped && top > 3.0, "reached {top}");
    }

    #[test]
    fn slow_clock_still_advances() {
        let ctx = egui::Context::default();
        let mut st = LineState {
            mode: Mode::Transient,
            ..Default::default()
        };
        st.tclock.speed = 0.02;
        for k in 0..240 {
            let input = egui::RawInput {
                time: Some(k as f64 / 240.0),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                time(ui, &mut st);
                crate::show(ui, &mut st);
            })
            .drop_without_applying_deltas();
        }
        assert!(st.tclock.t > 0.015, "t = {}", st.tclock.t);
    }

    #[test]
    fn matching_an_odd_line_stays_matched() {
        let ctx = egui::Context::default();
        let mut st = LineState {
            mode: Mode::Transient,
            z0: 612.5,
            t_rg: 612.5,
            t_rl: 612.5,
            ..Default::default()
        };
        for _ in 0..3 {
            ctx.run_ui(Default::default(), |ui| transient(ui, &mut st))
                .drop_without_applying_deltas();
        }
        let b = st.bounce();
        assert_eq!((b.gamma_g(), b.gamma_l()), (0.0, 0.0));
    }

    #[test]
    fn paused_time_survives_a_shorter_window() {
        let ctx = egui::Context::default();
        let mut st = LineState {
            mode: Mode::Transient,
            t_max: 3.0,
            ..Default::default()
        };
        st.tclock.t = 7.0;
        st.tclock.playing = false;
        ctx.run_ui(Default::default(), |ui| crate::show(ui, &mut st))
            .drop_without_applying_deltas();
        assert_eq!(st.tclock.t, 7.0);
    }
}
