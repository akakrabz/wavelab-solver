//! Controls and readout shared by the views.

use std::f64::consts::{PI, TAU};
use std::mem::discriminant;
use std::ops::RangeInclusive;

use egui::{RichText, Ui};
use lab_ui::knobs::Slider;
use lab_ui::{fmt, NumberBox, Reads};
use sonic_core::{norm, piston, spl_db, Law, Layout, Medium, Scan, SPIRAL_GAP, V3};

use crate::settings::hold;
use crate::setup::{Config, Setup};

fn rows(ui: &mut Ui, id: &str, rows: &[(String, String)]) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([8.0, 3.0])
        .show(ui, |ui| {
            for (k, v) in rows {
                let row = ui.weak(k) | ui.monospace(v);
                if let Some(text) = meaning(k) {
                    row.on_hover_text(text);
                }
                ui.end_row();
            }
        });
}

/// What a row of the readout says, where its name is too short for it.
fn meaning(row: &str) -> Option<&'static str> {
    Some(match row {
        "Lobe 6 dB down at" => {
            "Steering angle at which the strongest grating lobe, a copy of the beam, \
             has half the pressure of the beam"
        }
        "Lobe = beam at" => {
            "Steering angle at which the strongest grating lobe is as strong as the beam; \
             steered further, it is the stronger one"
        }
        "Judged at range" => {
            "There is no focus, so the level is taken at this distance: \
             the near-field length, but not under 3 λ or over 60 λ"
        }
        _ => return None,
    })
}

/// Elements of a line, a spiral, and of a side of a grid.
pub(crate) const LINE: RangeInclusive<usize> = 1..=128;
pub(crate) const SPIRAL: RangeInclusive<usize> = 1..=256;
pub(crate) const SIDE: RangeInclusive<usize> = 1..=20;
pub(crate) const RINGS: RangeInclusive<usize> = 0..=10;
pub(crate) const FREQUENCY: RangeInclusive<f64> = 20e3..=1e9;
pub(crate) const AIR_C: RangeInclusive<f64> = -20.0..=50.0;
pub(crate) const WATER_C: RangeInclusive<f64> = 0.0..=60.0;
pub(crate) const HUMIDITY: RangeInclusive<f64> = 0.0..=1.0;
pub(crate) const TURNS: RangeInclusive<i32> = -4..=4;
pub(crate) const PHASE_STEPS: RangeInclusive<usize> = 0..=64;
/// Half a sector scan, radians.
pub(crate) const HALF_ANGLE: RangeInclusive<f64> = 0.02..=80.0 * PI / 180.0;
pub(crate) const SCAN_LINES: RangeInclusive<usize> = 1..=40;
/// Seconds of animation per scan pass.
pub(crate) const PASS_S: RangeInclusive<f64> = 1.0..=30.0;

// ---- units ----

/// Hardware length: always millimetres below 1 m.
pub(crate) fn mm(m: f64) -> String {
    if m.abs() >= 1.0 {
        format!("{} m", fmt::sig(m, 3))
    } else if m.abs() < 1e-4 && m != 0.0 {
        format!("{} µm", fmt::sig(m * 1e6, 3))
    } else {
        fmt::millimetres(m, 3)
    }
}

/// Pressure amplitude as a level.
///
/// dB SPL; outside air re 1 µPa.
pub(crate) fn level_db(medium: &Medium, pa: f64) -> f64 {
    match medium {
        Medium::Air { .. } => spl_db(pa),
        // 20 µPa → 1 µPa reference
        _ => spl_db(pa) + 20.0 * 20f64.log10(),
    }
}

pub(crate) fn level_unit(medium: &Medium) -> &'static str {
    match medium {
        Medium::Air { .. } => "dB SPL",
        _ => "dB re 1 µPa",
    }
}

/// The range with room for the value.
fn around(v: f64, lo: f64, hi: f64) -> RangeInclusive<f64> {
    lo.min(v)..=hi.max(v)
}

/// A whole number or a plain one, with the word after the slider as its unit.
pub(crate) fn plain<'a, T: egui::emath::Numeric>(
    v: &'a mut T,
    range: RangeInclusive<T>,
    unit: &'static str,
) -> Slider<'a> {
    Slider::new(v, range.clone()).text(unit).unit(unit, range)
}

/// An angle in radians that the box shows in degrees.
pub(crate) fn degrees<'a>(range: RangeInclusive<f64>) -> Reads<'a> {
    Reads::new("°", range).per(1f64.to_radians())
}

fn length<'a>(v: &'a mut f64, lo: f64, hi: f64, text: &str) -> Slider<'a> {
    let range = around(*v, lo, hi);
    let how = Reads::new("m", range.clone()).shown(|v| fmt::automatic(|| mm(v)));
    Slider::new(v, range).text(text).reads(how)
}

fn angle<'a>(v: &'a mut f64, lo: f64, hi: f64, text: &str) -> Slider<'a> {
    let range = around(*v, lo, hi);
    let how = degrees(range.clone()).shown(|v| format!("{}°", fmt::fixed(v.to_degrees(), 1)));
    Slider::new(v, range).text(text).reads(how)
}

// ---- grating lobes ----

/// One extra beam of a regular layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lobe {
    /// Direction cosines with x and y.
    pub u: [f64; 2],
}

/// Reciprocal lattice, cycles per metre.
fn lattice(layout: &Layout, pitch: f64) -> [Option<[f64; 2]>; 2] {
    let g = 1.0 / pitch;
    match *layout {
        Layout::Line { n } => [(n > 1).then_some([g, 0.0]), None],
        Layout::Grid { nx, ny } => [(nx > 1).then_some([g, 0.0]), (ny > 1).then_some([0.0, g])],
        Layout::Hex { rings } if rings > 0 => {
            let s = 1.0 / 3f64.sqrt();
            [Some([g, -g * s]), Some([0.0, 2.0 * g * s])]
        }
        _ => [None, None],
    }
}

/// Real grating lobes for one beam direction.
pub(crate) fn lobes(layout: &Layout, pitch: f64, lambda: f64, u0: [f64; 2]) -> Vec<Lobe> {
    let [a, b] = lattice(layout, pitch);
    let most = |g: Option<[f64; 2]>| {
        g.map_or(0, |g| {
            let step = lambda * g[0].hypot(g[1]);
            // ×1.2: hex axes are skew
            ((2.4 / step) as i32).min(12)
        })
    };
    let (ma, mb) = (most(a), most(b));
    let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
    let mut out = Vec::new();
    for m in -ma..=ma {
        for n in -mb..=mb {
            let (fm, fn_) = (m as f64 * lambda, n as f64 * lambda);
            let u = [
                u0[0] + fm * a[0] + fn_ * b[0],
                u0[1] + fm * a[1] + fn_ * b[1],
            ];
            if (m, n) != (0, 0) && u[0].hypot(u[1]) < 1.0 {
                out.push(Lobe { u });
            }
        }
    }
    out
}

/// Direction cosines of the law's beam.
pub(crate) fn heading(law: &Law) -> [f64; 2] {
    let [x, y, _] = law.direction();
    [x, y]
}

/// The law at moments all through a scan; without one, the law.
pub(crate) fn laws_met(c: &Config) -> impl Iterator<Item = Law> + '_ {
    let n = if c.scan == Scan::Off { 1 } else { 48 };
    (0..n).map(move |i| c.law_at(i as f64 / n as f64))
}

/// Strongest grating lobe over the scan.
struct Worst {
    aim: [f64; 2],
    lobe: Lobe,
    /// Against the main beam.
    db: f64,
}

fn worst_lobe(c: &Config) -> Option<Worst> {
    let lambda = c.medium.wavelength(c.spec.freq_hz);
    let ka = TAU / lambda * c.spec.radius;
    let shape = |u: [f64; 2]| piston(ka * u[0].hypot(u[1])).abs().max(1e-6);
    let mut best: Option<Worst> = None;
    for aim in laws_met(c).map(|law| heading(&law)) {
        // nearest to broadside radiates most
        let near = lobes(&c.spec.layout, live_pitch(c), lambda, aim)
            .into_iter()
            .min_by(|a, b| a.u[0].hypot(a.u[1]).total_cmp(&b.u[0].hypot(b.u[1])));
        if let Some(lobe) = near {
            let db = 20.0 * (shape(lobe.u) / shape(aim)).log10();
            if best.as_ref().is_none_or(|w| db > w.db + 1e-9) {
                best = Some(Worst { aim, lobe, db });
            }
        }
    }
    best
}

/// Pitch of a line's working elements.
///
/// Wider when silence is regular, e.g. every other.
pub(crate) fn live_pitch(cfg: &Config) -> f64 {
    let s = &cfg.spec;
    let Layout::Line { n } = s.layout else {
        return s.spacing();
    };
    let live: Vec<usize> = (0..n).filter(|i| !cfg.dead.contains(i)).collect();
    let gcd = |mut a: usize, mut b: usize| {
        while b > 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let gap = live.windows(2).fold(0, |g, w| gcd(g, w[1] - w[0]));
    s.spacing() * gap.max(1) as f64
}

/// Shortest lattice step, as sin θ.
fn lobe_step(c: &Config, lambda: f64) -> Option<f64> {
    lattice(&c.spec.layout, live_pitch(c))
        .iter()
        .flatten()
        .map(|g| lambda * g[0].hypot(g[1]))
        .min_by(f64::total_cmp)
}

/// Steering angle where a lobe reaches `db`.
///
/// Against the beam, worst azimuth, one way.
fn lobe_limit(c: &Config, db: f64) -> Option<f64> {
    let lambda = c.medium.wavelength(c.spec.freq_hz);
    let step = lobe_step(c, lambda)?;
    let ka = TAU / lambda * c.spec.radius;
    // beam at s puts lobe at λg−s
    let over = |s: f64| {
        let lobe = step - s;
        let level = piston(ka * lobe.min(1.0)).abs() / piston(ka * s).abs().max(1e-9);
        lobe < 1.0 && level >= 10f64.powf(db / 20.0)
    };
    // equal strength at s = λg/2
    let (mut lo, mut hi) = (0.0, 0.5 * step);
    if hi >= 1.0 {
        return None;
    }
    if over(lo) {
        return Some(0.0);
    }
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if over(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some(hi.asin())
}

/// Smallest centre distance between elements.
fn spacing(layout: &Layout, pitch: f64) -> f64 {
    match layout {
        Layout::Spiral { .. } => {
            let p = layout.positions(pitch);
            let mut least = f64::INFINITY;
            for (i, a) in p.iter().enumerate() {
                for b in &p[..i] {
                    least = least.min((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2));
                }
            }
            least.sqrt()
        }
        _ if layout.len() < 2 => f64::INFINITY,
        _ => pitch,
    }
}

// ---- array size ----

/// Extent along x and y, metres.
pub(crate) fn board(c: &Config) -> [f64; 2] {
    // N·d for a row; one element alone is as wide as itself
    let side = |n: usize| match n {
        0 | 1 => 2.0 * c.spec.radius,
        _ => n as f64 * c.spec.spacing(),
    };
    match c.spec.layout {
        Layout::Line { n } => [side(n), side(1)],
        Layout::Grid { nx, ny } => [side(nx), side(ny)],
        _ => [c.spec.aperture(); 2],
    }
}

/// Last on-axis maximum when undelayed.
///
/// a²/λ, round boards as a disc of the same area; squares reach 1.36 times further.
pub(crate) fn near_field(c: &Config) -> f64 {
    let (n, pitch) = (c.spec.layout.len(), c.spec.spacing());
    // a² of a disc = area/π
    let radius2 = match c.spec.layout {
        _ if n < 2 => c.spec.radius.powi(2),
        Layout::Hex { .. } => n as f64 * 0.75f64.sqrt() * pitch.powi(2) / PI,
        Layout::Spiral { .. } => n as f64 * (pitch / SPIRAL_GAP).powi(2),
        Layout::Line { .. } | Layout::Grid { .. } => {
            let [x, y] = board(c);
            let (long, short) = (x.max(y), x.min(y));
            let square = (2.0 * short / long - 1.0).max(0.0);
            0.25 * long * long * (1.0 + 0.36 * square * square)
        }
    };
    radius2 / c.medium.wavelength(c.spec.freq_hz)
}

// ---- keeping a set-up usable ----

/// Scale target and scan by `s`.
fn stretch(c: &mut Config, s: f64) {
    let by = |p: V3| p.map(|v| v * s);
    c.law = match c.law {
        Law::TwoFoci { a, b } => Law::TwoFoci { a: by(a), b: by(b) },
        law => law.target().map_or(law, |at| law.aimed_at(by(at))),
    };
    c.scan = match c.scan {
        Scan::Circle { radius } => Scan::Circle { radius: radius * s },
        Scan::Raster {
            width,
            height,
            lines,
        } => Scan::Raster {
            width: width * s,
            height: height * s,
            lines,
        },
        other => other,
    };
}

/// Bring the array down to half a wavelength of pitch, target and all.
pub(crate) fn shrink(c: &mut Config) {
    let s = 0.5 * c.medium.wavelength(c.spec.freq_hz) / c.spec.spacing();
    c.spec.pitch = c.spec.spacing() * s;
    c.spec.radius *= s;
    // the same pressure at the face
    c.spec.source_pa_m *= s * s;
    stretch(c, s);
    hold(c);
}

/// Gas, liquid or solid.
fn class(m: &Medium) -> u8 {
    match m {
        Medium::Air { .. } => 0,
        Medium::Water { .. } | Medium::Tissue => 1,
        Medium::Steel | Medium::Aluminium => 2,
    }
}

/// Change medium; keep sizes in wavelengths.
///
/// Within a class only the medium changes.
pub fn set_medium(c: &mut Config, m: Medium) {
    let old = c.medium.wavelength(c.spec.freq_hz);
    let moved = class(&m) != class(&c.medium);
    c.medium = m;
    if !moved {
        return;
    }
    c.spec.freq_hz = match m {
        Medium::Air { .. } => 40e3,
        Medium::Water { .. } => 1e6,
        Medium::Tissue => 3e6,
        _ => 5e6,
    };
    let lambda = m.wavelength(c.spec.freq_hz);
    let s = lambda / old;
    c.spec.pitch *= s;
    c.spec.radius *= s;
    stretch(c, s);
    // usual surface pressure p₀: p·r = p₀·ka·a/2
    let p0 = if class(&m) == 0 { 360.0 } else { 0.5e6 };
    let a = c.spec.radius;
    let source = p0 * TAU / lambda * a * a / 2.0;
    let digit = 10f64.powf(source.log10().floor() - 1.0);
    c.spec.source_pa_m = (source / digit).round() * digit;
    hold(c);
}

/// Output of common 10 mm parts.
///
/// Peak Pa·m per volt peak-to-peak, square drive.
/// Published values span 0.16 to 0.4.
const PA_M_PER_VPP: f64 = 0.17;

/// A transducer one can buy or build.
pub(crate) struct Part {
    name: &'static str,
    about: &'static str,
    freq_hz: f64,
    radius: f64,
    pitch: f64,
    source_pa_m: f64,
    medium: Medium,
    /// Smallest pitch the case allows.
    least_pitch: f64,
    /// Peak Pa·m per Vpp, if known.
    per_volt: Option<f64>,
}

const ROOM_AIR: Medium = Medium::Air {
    temp_c: 20.0,
    humidity: 0.5,
};

pub(crate) const PARTS: &[Part] = &[
    Part {
        name: "10 mm, 40 kHz (MA40S4S type)",
        about: "Case 9.9 ± 0.3 mm, so 10.5 mm pitch. \
                0.17 Pa·m per Vpp, typical of published arrays; \
                single parts can read twice that.",
        freq_hz: 40e3,
        radius: 4.5e-3,
        pitch: 10.5e-3,
        // 16 V peak to peak
        source_pa_m: 16.0 * PA_M_PER_VPP,
        medium: ROOM_AIR,
        least_pitch: 10.2e-3,
        per_volt: Some(PA_M_PER_VPP),
    },
    Part {
        name: "16 mm, 40 kHz",
        about: "About 117 dB SPL at 30 cm at full drive. Narrower beam, \
                but the wide pitch brings strong grating lobes in.",
        freq_hz: 40e3,
        radius: 7e-3,
        pitch: 16.5e-3,
        source_pa_m: 6.0,
        medium: ROOM_AIR,
        least_pitch: 16.2e-3,
        per_volt: None,
    },
    Part {
        name: "3 MHz probe element",
        about: "Half-wave pitch in soft tissue, as in sector scanners. \
                Output is a round number, about 0.5 MPa at the face.",
        freq_hz: 3e6,
        radius: 0.12e-3,
        pitch: 0.256e-3,
        source_pa_m: 50.0,
        medium: Medium::Tissue,
        least_pitch: 0.0,
        per_volt: None,
    },
    Part {
        name: "5 MHz NDT element",
        about: "Half-wave pitch for longitudinal waves in steel. \
                Output is a round number, about 0.5 MPa at the face.",
        freq_hz: 5e6,
        radius: 0.27e-3,
        pitch: 0.59e-3,
        source_pa_m: 100.0,
        medium: Medium::Steel,
        least_pitch: 0.0,
        per_volt: None,
    },
];

impl Part {
    /// Build the array from this transducer.
    pub(crate) fn fit(&self, c: &mut Config) {
        let s = self.pitch / c.spec.pitch;
        c.spec.freq_hz = self.freq_hz;
        c.spec.radius = self.radius;
        c.spec.pitch = self.pitch;
        c.spec.source_pa_m = self.source_pa_m;
        if self.medium.name() != c.medium.name() {
            c.medium = self.medium;
        }
        stretch(c, s);
        hold(c);
    }

    fn fits(&self, c: &Config) -> bool {
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 1e-3;
        near(c.spec.freq_hz, self.freq_hz)
            && near(c.spec.radius, self.radius)
            && class(&c.medium) == class(&self.medium)
    }
}

// ---- panels ----

pub(crate) fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(11.0).weak());
}

pub(crate) fn warn(ui: &mut Ui, text: String) {
    let c = ui.visuals().warn_fg_color;
    ui.label(RichText::new(text).size(11.0).color(c));
}

/// A button for each kind; returns the one that is clicked, unless it is on already.
///
/// `list`: name, about, and what the button makes.
pub(crate) fn choose<T>(
    ui: &mut Ui,
    now: &T,
    list: impl IntoIterator<Item = (&'static str, &'static str, T)>,
) -> Option<T> {
    let mut new = None;
    ui.horizontal_wrapped(|ui| {
        for (name, about, kind) in list {
            let on = discriminant(&kind) == discriminant(now);
            if ui.selectable_label(on, name).on_hover_text(about).clicked() && !on {
                new = Some(kind);
            }
        }
    });
    new
}

/// Layout, pitch, element size, frequency.
pub fn array(ui: &mut Ui, c: &mut Config) {
    transducer(ui, c);
    layout(ui, c);
    sizes(ui, c);
    output(ui, c);
    faults(ui, c);
    fmt::automatic(|| {
        too_wide(ui, c);
        warnings(ui, c);
    });
}

fn transducer(ui: &mut Ui, c: &mut Config) {
    let part = PARTS.iter().find(|p| p.fits(c));
    egui::ComboBox::from_id_salt("ultrasound_part")
        .selected_text(part.map_or("Own transducer", |p| p.name))
        .width(ui.available_width().min(236.0))
        .show_ui(ui, |ui| {
            for p in PARTS {
                let on = part.is_some_and(|q| q.name == p.name);
                if ui
                    .selectable_label(on, p.name)
                    .on_hover_text(p.about)
                    .clicked()
                {
                    p.fit(c);
                }
            }
        })
        .response
        .on_hover_text("Sets frequency, size, pitch, output and medium");
}

/// Frequency, pitch and diameter.
fn sizes(ui: &mut Ui, c: &mut Config) {
    let lambda = c.medium.wavelength(c.spec.freq_hz);
    let s = &mut c.spec;
    let range = around(s.freq_hz, *FREQUENCY.start(), *FREQUENCY.end());
    ui.add(
        Slider::new(&mut s.freq_hz, range.clone())
            .logarithmic(true)
            .text("freq.")
            .reads(lab_ui::boxes::si("Hz", range)),
    );
    let gap = s.pitch - 2.0 * s.radius;
    if ui
        .add(length(&mut s.pitch, 0.1 * lambda, 5.0 * lambda, "pitch").logarithmic(true))
        .on_hover_text("Centre-to-centre distance")
        .changed()
        && gap >= 0.0
    {
        // cans cannot overlap by a pitch change
        s.radius = s.radius.min(0.5 * s.pitch);
    }
    let mut across = 2.0 * s.radius;
    if ui
        .add(length(
            &mut across,
            0.05 * s.pitch,
            1.5 * s.pitch,
            "diameter",
        ))
        .on_hover_text("Radiating face, a little less than the can")
        .changed()
    {
        s.radius = 0.5 * across;
    }
}

/// Drive voltage where it is known what it does, else the output.
fn output(ui: &mut Ui, c: &mut Config) {
    let part = PARTS.iter().find(|p| p.fits(c));
    let s = &mut c.spec;
    if let Some(per) = part.and_then(|p| p.per_volt) {
        let mut volts = s.source_pa_m / per;
        let range = around(volts, 1.0, 20.0);
        let set = ui
            .add(
                Slider::new(&mut volts, range.clone())
                    .suffix(" Vpp")
                    .text("drive")
                    .reads(Reads::new("Vpp", range).most(1)),
            )
            .on_hover_text(
                "Square wave, peak to peak; 20 Vpp is the usual limit. \
                 0.17 Pa·m per volt: published parts span 0.16 to 0.4.",
            );
        if set.changed() {
            s.source_pa_m = volts * per;
        }
    } else {
        let range = around(s.source_pa_m, 0.1, 1e4);
        ui.add(
            Slider::new(&mut s.source_pa_m, range.clone())
                .logarithmic(true)
                .text("output at 1 m")
                .reads(lab_ui::boxes::si("Pa", range)),
        )
        .on_hover_text("One element on its axis, amplitude, absorption left out");
    }
    if let Medium::Air { .. } = c.medium {
        let db = fmt::fixed(spl_db(s.source_pa_m / 0.3), 0);
        note(ui, format!("One element: {db} dB SPL at 30 cm"));
    }
    if let Some(p) = part.filter(|p| s.pitch < p.least_pitch * 0.9999) {
        let least = fmt::automatic(|| mm(p.least_pitch));
        note(
            ui,
            format!("Case tolerance: below {least} pitch some may not fit."),
        );
    }
}

/// How many elements are off, and buttons to change it.
fn faults(ui: &mut Ui, c: &mut Config) {
    let n = c.spec.layout.len();
    c.dead.retain(|i| *i < n);
    ui.horizontal(|ui| {
        ui.weak(format!("{} of {n} off", c.dead.len()));
        if ui
            .small_button("Break some")
            .on_hover_text("Switch off about 5 % more, spread out")
            .clicked()
        {
            break_some(&mut c.dead, n);
        }
        if ui
            .add_enabled(!c.dead.is_empty(), egui::Button::new("All on").small())
            .clicked()
        {
            c.dead.clear();
        }
    });
}

/// Elements that hardly steer, and a button against it.
fn too_wide(ui: &mut Ui, c: &mut Config) {
    let lambda = c.medium.wavelength(c.spec.freq_hz);
    let wide = 2.0 * c.spec.radius / lambda;
    if wide <= 2.0 {
        return;
    }
    let text = format!(
        "Each element is {} λ wide: it sends straight ahead, {}, and hardly \
         steers or focuses.",
        fmt::sig(wide, 2),
        element_angle(c, lambda),
    );
    warn(ui, text);
    if ui
        .small_button("Shrink to λ/2 pitch")
        .on_hover_text("Keeps the frequency; target and scan shrink with the array")
        .clicked()
    {
        shrink(c);
    }
}

/// Name, about, and the layout with about as many elements.
pub(crate) fn layouts(l: &Layout) -> [(&'static str, &'static str, Layout); 4] {
    let n = l.len();
    let side = (n as f64).sqrt().round() as usize;
    let side = side.clamp(2, *SIDE.end());
    // 1 + 3r(r+1) nearest to n
    let rings = (((n as f64 - 1.0) / 3.0 + 0.25).sqrt() - 0.5).round() as usize;
    let rings = rings.clamp(1, *RINGS.end());
    [
        (
            "line",
            "One row along x",
            Layout::Line {
                n: n.min(*LINE.end()),
            },
        ),
        (
            "grid",
            "Rows and columns",
            Layout::Grid { nx: side, ny: side },
        ),
        ("hex", "Densest packing", Layout::Hex { rings }),
        (
            "spiral",
            "Sunflower: trades grating lobes for a raised side-lobe floor",
            Layout::Spiral {
                n: n.min(*SPIRAL.end()),
            },
        ),
    ]
}

fn layout(ui: &mut Ui, c: &mut Config) {
    let before = c.spec.layout;
    let l = &mut c.spec.layout;
    if let Some(new) = choose(ui, l, layouts(l)) {
        *l = new;
    }
    match l {
        Layout::Line { n } => {
            ui.add(plain(n, LINE, "elements"));
        }
        Layout::Grid { nx, ny } => {
            ui.add(Slider::new(nx, SIDE).text("columns (x)").unit("", SIDE));
            ui.add(Slider::new(ny, SIDE).text("rows (y)").unit("", SIDE));
        }
        Layout::Hex { rings } => {
            ui.add(plain(rings, RINGS, "rings"));
        }
        Layout::Spiral { n } => {
            ui.add(plain(n, SPIRAL, "elements"));
        }
    }
    if c.spec.layout != before {
        // old numbers mean other elements now
        c.dead.clear();
    }
}

/// Disable some more, spread evenly.
fn break_some(dead: &mut Vec<usize>, n: usize) {
    let more = (n / 20).max(1);
    let mut added = 0;
    let mut u = 0.31;
    for _ in 0..8 * n {
        // golden-ratio steps cover evenly
        u = (u + 0.618_034f64).fract();
        let i = ((u * n as f64) as usize).min(n.saturating_sub(1));
        if added < more && i < n && !dead.contains(&i) {
            dead.push(i);
            added += 1;
        }
    }
    dead.sort_unstable();
}

/// Plain-words trouble with this array.
fn warnings(ui: &mut Ui, c: &Config) {
    let s = &c.spec;
    let across = 2.0 * s.radius;
    let room = spacing(&s.layout, s.pitch);
    if across > room * 1.001 {
        warn(
            ui,
            format!(
                "Elements overlap: {} across, but only {} apart. Not buildable.",
                mm(across),
                mm(room)
            ),
        );
    }
    if let Some((text, strong)) = lobe_text(c) {
        if strong {
            warn(ui, text);
        } else {
            note(ui, text);
        }
    }
    if let Some(at) = c.law.target() {
        let lost = c.medium.alpha_db(s.freq_hz) * norm(at);
        if lost > 20.0 {
            warn(
                ui,
                format!(
                    "{} dB is absorbed on the way to the target: lower the frequency.",
                    fmt::fixed(lost, 0)
                ),
            );
        }
    }
}

/// The worst grating lobe in words, and whether it is worth a warning.
fn lobe_text(c: &Config) -> Option<(String, bool)> {
    let w = worst_lobe(c)?;
    let tilt = |u: [f64; 2]| u[0].hypot(u[1]).min(1.0).asin().to_degrees();
    let deg = |a: Option<f64>| a.map_or(90.0, f64::to_degrees);
    let when = if c.scan == Scan::Off {
        "Aimed"
    } else {
        "Scanned"
    };
    let how = if w.db > 1.0 {
        format!("{} dB stronger than the beam", fmt::fixed(w.db, 0))
    } else if w.db > -1.0 {
        "as strong as the beam".to_owned()
    } else {
        format!("{} dB below the beam", fmt::fixed(-w.db, 0))
    };
    let mut text = format!(
        "{when} {:.0}° off axis, a grating lobe appears at {:.0}°, {how}.",
        tilt(w.aim),
        tilt(w.lobe.u),
    );
    let (six, same) = (deg(lobe_limit(c, -6.0)), deg(lobe_limit(c, 0.0)));
    text += &if six > 0.5 {
        format!(" It is 6 dB down at {six:.0}° of steering and matches the beam at {same:.0}°.")
    } else {
        format!(" It matches the beam at {same:.0}° of steering.")
    };
    let whole = match c.spec.layout {
        // hex rows are √3/2 apart
        Layout::Hex { .. } => 2.0 / 3f64.sqrt(),
        _ => 1.0,
    };
    let sin = w.aim[0].hypot(w.aim[1]);
    text += &format!(
        " Pitch under {} avoids it.",
        mm(whole * c.medium.wavelength(c.spec.freq_hz) / (1.0 + sin))
    );
    Some((text, w.db > -10.0))
}

pub(crate) const MEDIA: [Medium; 5] = [
    ROOM_AIR,
    Medium::Water { temp_c: 20.0 },
    Medium::Tissue,
    Medium::Steel,
    Medium::Aluminium,
];

/// Medium choice and its conditions.
pub fn medium(ui: &mut Ui, c: &mut Config) {
    let hint = |m: &Medium| {
        if class(m) == class(&c.medium) {
            "Only the medium changes"
        } else {
            "Moves to a usual frequency and rescales the array, \
             so it stays the same in wavelengths"
        }
    };
    let list = MEDIA.map(|m| (m.name(), hint(&m), m));
    if let Some(m) = choose(ui, &c.medium, list) {
        set_medium(c, m);
    }
    match &mut c.medium {
        Medium::Air { temp_c, humidity } => {
            ui.add(plain(temp_c, AIR_C, "°C"));
            ui.add(
                Slider::new(humidity, HUMIDITY).text("humidity").reads(
                    Reads::new("%", HUMIDITY)
                        .per(0.01)
                        .shown(|v| format!("{:.0} %", 100.0 * v)),
                ),
            );
        }
        Medium::Water { temp_c } => {
            ui.add(plain(temp_c, WATER_C, "°C"));
        }
        Medium::Tissue => {}
        Medium::Steel | Medium::Aluminium => {
            note(ui, "Longitudinal waves only; shear waves left out.");
        }
    }
}

/// Name, about, and the law aimed where this one is.
pub(crate) fn laws(c: &Config) -> [(&'static str, &'static str, Law); 7] {
    let size = c.spec.aperture();
    let lambda = c.medium.wavelength(c.spec.freq_hz);
    let at = c.law.target().unwrap_or_else(|| {
        // along the beam, one aperture out
        let [x, y, z] = c.law.direction();
        [x * size, y * size, z.max(0.05f64.sqrt()) * size]
    });
    let tilt = at[0].hypot(at[1]).atan2(at[2]);
    let steer = if tilt > 0.02 {
        Law::Steer {
            theta: tilt,
            phi: at[1].atan2(at[0]),
        }
    } else {
        Law::Steer {
            theta: 20f64.to_radians(),
            phi: 0.0,
        }
    };
    // clear of one beam width
    let half = (0.9 * lambda * norm(at) / size).max(0.15 * size);
    [
        ("flat", "All in phase", Law::Flat),
        ("steer", "Plane wave at an angle", steer),
        (
            "focus",
            "All arrive in phase at the target",
            Law::Focus { at },
        ),
        (
            "twin",
            "Halves in antiphase: two lobes that grip",
            Law::Twin { at },
        ),
        (
            "vortex",
            "Phase turns round the axis: a ring with a dark core",
            Law::Vortex { at, charge: 1 },
        ),
        (
            "bottle",
            "Centre in antiphase: dark spot closed all round",
            Law::Bottle { at },
        ),
        (
            "two foci",
            "Alternate elements serve two points",
            Law::TwoFoci {
                a: [at[0] - half, at[1], at[2]],
                b: [at[0] + half, at[1], at[2]],
            },
        ),
    ]
}

/// Drive law, target, phase resolution.
pub fn drive(ui: &mut Ui, c: &mut Config) {
    let size = c.spec.aperture();
    let lambda = c.medium.wavelength(c.spec.freq_hz);
    if let Some(law) = choose(ui, &c.law, laws(c)) {
        c.law = law;
    }
    let reach = (3.0 * size).max(12.0 * lambda);
    let point = |ui: &mut Ui, p: &mut V3| {
        for (v, name) in p.iter_mut().zip(["x", "y", "z"]) {
            let (lo, hi) = if name == "z" {
                (0.25 * lambda, reach)
            } else {
                (-0.5 * reach, 0.5 * reach)
            };
            ui.add(length(v, lo, hi, name));
        }
    };
    match &mut c.law {
        Law::Flat => {}
        Law::Steer { theta, phi } => {
            ui.add(angle(theta, 0.0, 80f64.to_radians(), "off axis"));
            ui.add(angle(phi, -PI, PI, "azimuth"));
        }
        Law::Focus { at } | Law::Twin { at } | Law::Bottle { at } => point(ui, at),
        Law::Vortex { at, charge } => {
            point(ui, at);
            ui.add(plain(charge, TURNS, "turns"));
        }
        Law::TwoFoci { a, b } => {
            ui.weak("first focus");
            ui.push_id("a", |ui| point(ui, a));
            ui.weak("second focus");
            ui.push_id("b", |ui| point(ui, b));
        }
    }
    let steps = ui
        .add(
            Slider::new(&mut c.phase_steps, PHASE_STEPS)
                .text("phase steps")
                .reads(
                    Reads::new("", PHASE_STEPS)
                        .word("exact", 0.0)
                        .shown(|v| match v < 2.0 {
                            true => "exact".into(),
                            false => format!("{v:.0}"),
                        }),
                ),
        )
        .on_hover_text("Phases per cycle the driver can make");
    if steps.changed() && c.phase_steps == 1 {
        // one step means no phasing
        c.phase_steps = 0;
    }
    if c.phase_steps > 1 {
        let n = c.phase_steps as f64;
        note(
            ui,
            format!(
                "One step = {}° = {}",
                fmt::capped(360.0 / n, 3, 3),
                fmt::si(1.0 / (n * c.spec.freq_hz), "s")
            ),
        );
    }
}

/// Name, about, and the scan for an array of this size.
pub(crate) fn scans(size: f64) -> [(&'static str, &'static str, Scan); 4] {
    [
        ("off", "Target stays put", Scan::Off),
        (
            "sector",
            "Sweep the angle in the x–z plane",
            Scan::Sector { half_angle: 0.6 },
        ),
        (
            "circle",
            "Circle round the target",
            Scan::Circle { radius: 0.3 * size },
        ),
        (
            "raster",
            "Lines along x, stepping in y",
            Scan::Raster {
                width: 0.8 * size,
                height: 0.8 * size,
                lines: 6,
            },
        ),
    ]
}

/// Automatic motion of the target.
pub fn scan(ui: &mut Ui, st: &mut Setup) {
    let size = st.cfg.spec.aperture();
    let c = &mut st.cfg;
    if let Some(scan) = choose(ui, &c.scan, scans(size)) {
        c.scan = scan;
    }
    match &mut c.scan {
        Scan::Off => return,
        Scan::Sector { half_angle } => {
            let (lo, hi) = (*HALF_ANGLE.start(), *HALF_ANGLE.end());
            ui.add(angle(half_angle, lo, hi, "half angle"));
        }
        Scan::Circle { radius } => {
            ui.add(length(radius, 0.0, 1.5 * size, "radius"));
        }
        Scan::Raster {
            width,
            height,
            lines,
        } => {
            ui.add(length(width, 0.0, 2.0 * size, "width"));
            ui.add(length(height, 0.0, 2.0 * size, "height"));
            ui.add(plain(lines, SCAN_LINES, "lines"));
        }
    }
    let time = Slider::new(&mut st.scan_time, PASS_S).text("s per pass");
    ui.add(time.unit("s", PASS_S))
        .on_hover_text("Slowed to watch; real scans are far faster");
    if st.cfg.law == Law::Flat {
        note(ui, "Flat drive has no target: pick steer or focus.");
    }
}

/// Numbers that hold for every view.
pub fn readout(ui: &mut Ui, st: &mut Setup) {
    rows(ui, "ultrasound_common", &common_rows(&st.cfg));
    exposure(ui, st);
}

pub fn common_rows(c: &Config) -> Vec<(String, String)> {
    let lam = c.medium.wavelength(c.spec.freq_hz);
    let [x, y] = board(c);
    let n = c.spec.layout.len();
    let off = c.dead.iter().filter(|i| **i < n).count();
    let count = if off > 0 {
        format!("{n}, {off} off")
    } else {
        n.to_string()
    };
    let mut pitch = fmt::fixed(c.spec.spacing() / lam, 2);
    if c.spec.too_tight() {
        pitch += ", elements touch";
    }
    let live = live_pitch(c);
    if live > 1.001 * c.spec.spacing() {
        pitch += &format!(", {} between those on", fmt::fixed(live / lam, 2));
    }
    let mut list: Vec<(String, String)> = vec![
        ("Elements".into(), count),
        ("Array size".into(), size_text(x, y)),
        ("Sound speed".into(), format!("{:.1} m/s", c.medium.c())),
        ("Wavelength λ".into(), mm(lam)),
        ("Period".into(), fmt::si(1.0 / c.spec.freq_hz, "s")),
        ("Pitch / λ".into(), pitch),
        ("No grating lobe".into(), clean_range(c, lam)),
        ("Lobe 6 dB down at".into(), limit_text(c, -6.0)),
        ("Lobe = beam at".into(), limit_text(c, 0.0)),
        ("One element −6 dB".into(), element_angle(c, lam)),
        ("Near-field length".into(), mm(near_field(c))),
        (
            "Absorption".into(),
            format!("{} dB/m", fmt::sig(c.medium.alpha_db(c.spec.freq_hz), 3)),
        ),
    ];
    if let Some(at) = c.law.target() {
        let t = 2.0 * norm(at) / c.medium.c();
        list.push((
            "Echo from target".into(),
            format!("{} later", fmt::si(t, "s")),
        ));
    }
    list
}

/// Loud beams: say what the guideline allows.
fn exposure(ui: &mut Ui, st: &mut Setup) {
    let f = st.cfg.spec.freq_hz;
    if !matches!(st.cfg.medium, Medium::Air { .. }) || !(25e3..=100e3).contains(&f) {
        return;
    }
    let sol = st.solve();
    let level = |p: V3| spl_db(sol.beam.pressure(p).norm());
    let far = level(sol.law.direction());
    let near = sol.law.target().map(level);
    let most = near.unwrap_or(far).max(far);
    if most > 100.0 {
        let place = near.map_or(String::new(), |n| format!("{n:.0} dB SPL at the target, "));
        note(
            ui,
            format!(
                "Exposure: {place}{far:.0} dB SPL at 1 m in the beam. \
                 IRPA's 1984 interim guideline for 25–100 kHz is 100 dB for the public, \
                 110 dB at work. Stay out of the beam."
            ),
        );
    }
}

fn size_text(x: f64, y: f64) -> String {
    let (a, b) = (mm(x), mm(y));
    match (a.strip_suffix(" mm"), b.ends_with(" mm")) {
        (Some(a), true) => format!("{a} × {b}"),
        _ => format!("{a} × {b}"),
    }
}

/// Steering range free of grating lobes.
fn clean_range(c: &Config, lambda: f64) -> String {
    // lobes enter at sin θ = λg−1
    match lobe_step(c, lambda).map(|g| g - 1.0) {
        Some(s) if s <= 0.0 => "at no angle".into(),
        Some(s) if s < 1.0 => format!("up to {:.0}°", s.asin().to_degrees()),
        _ => "at any angle".into(),
    }
}

fn limit_text(c: &Config, db: f64) -> String {
    match lobe_limit(c, db) {
        Some(a) if a <= 0.0 => "no steering".into(),
        Some(a) => format!("{:.0}° steering", a.to_degrees()),
        None => "no angle".into(),
    }
}

/// Half-pressure angle of one transducer.
fn element_angle(c: &Config, lambda: f64) -> String {
    // 2J₁(x)/x = ½ at x = 2.2150
    let s = 2.2150 * lambda / (TAU * c.spec.radius);
    if s < 1.0 {
        format!("±{:.0}°", s.asin().to_degrees())
    } else {
        "wider than ±90°".into()
    }
}

pub fn extra_rows(ui: &mut Ui, list: &[(String, String)]) {
    rows(ui, "ultrasound_view_rows", list);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(layout: Layout, pitch: f64) -> Config {
        let mut c = Config::default();
        c.spec.layout = layout;
        c.spec.pitch = pitch;
        c
    }

    /// Research file, limits table.
    #[test]
    fn steering_limits_match_the_table() {
        let grid = Layout::Grid { nx: 8, ny: 8 };
        for (layout, pitch, six, same) in [
            (grid, 10.0e-3, 9.8, 25.4),
            (grid, 10.5e-3, 7.8, 24.1),
            (Layout::Hex { rings: 4 }, 10.0e-3, 16.1, 29.7),
        ] {
            let c = with(layout, pitch);
            let deg = |db| lobe_limit(&c, db).unwrap().to_degrees();
            assert!((deg(-6.0) - six).abs() < 0.2, "{layout:?} {}", deg(-6.0));
            assert!((deg(0.0) - same).abs() < 0.2, "{layout:?} {}", deg(0.0));
        }
        let mut fine = with(grid, 4.0e-3);
        fine.spec.radius = 1.8e-3;
        assert_eq!(lobe_limit(&fine, 0.0), None);
        assert_eq!(
            lobe_limit(&with(Layout::Spiral { n: 64 }, 10e-3), 0.0),
            None
        );
    }

    #[test]
    fn warnings_follow_the_scan() {
        let mut c = with(Layout::Grid { nx: 8, ny: 8 }, 6e-3);
        c.spec.radius = 2.5e-3;
        assert!(worst_lobe(&c).is_none(), "clean on axis");
        c.scan = Scan::Sector { half_angle: 0.6 };
        let w = worst_lobe(&c).unwrap();
        // sin θ = sin 34.4° − 1.43
        assert!((w.aim[0].abs() - 0.6f64.sin()).abs() < 0.01);
        assert!((w.lobe.u[0].abs() - 0.865).abs() < 0.02);
    }

    #[test]
    fn hexagonal_lobes_sit_on_their_lattice() {
        let lambda = 8.58e-3;
        let l = lobes(&Layout::Hex { rings: 3 }, 10e-3, lambda, [0.0; 2]);
        assert_eq!(l.len(), 6);
        for l in l {
            let r = l.u[0].hypot(l.u[1]);
            assert!((r.asin().to_degrees() - 82.2).abs() < 0.2);
        }
    }

    #[test]
    fn near_field_matches_summed_maxima() {
        // last axial maxima, summed numerically
        let c = with(Layout::Grid { nx: 8, ny: 8 }, 10e-3);
        assert!((near_field(&c) / 0.2501 - 1.0).abs() < 0.03);
        let c = with(Layout::Grid { nx: 16, ny: 8 }, 10e-3);
        assert!((near_field(&c) / 0.7525 - 1.0).abs() < 0.03);
    }

    /// The last maximum of the sum of e^(−jkR)/R over the elements, on the way in.
    #[test]
    fn round_boards_end_their_near_field_like_a_disc() {
        for (layout, slack) in [
            (Layout::Hex { rings: 3 }, 0.06),
            (Layout::Hex { rings: 5 }, 0.03),
            (Layout::Hex { rings: 10 }, 0.03),
            (Layout::Spiral { n: 16 }, 0.06),
            (Layout::Spiral { n: 64 }, 0.03),
            (Layout::Spiral { n: 256 }, 0.03),
        ] {
            let c = with(layout, 10e-3);
            let k = TAU / c.medium.wavelength(c.spec.freq_hz);
            let places = c.spec.positions();
            let level = |z: f64| {
                let waves = places.iter().map(|p| {
                    let r = p[0].hypot(p[1]).hypot(z);
                    [(k * r).cos() / r, (k * r).sin() / r]
                });
                let [re, im] = waves.fold([0.0; 2], |s, w| [s[0] + w[0], s[1] + w[1]]);
                re.hypot(im)
            };
            let mut z = 3.0 * near_field(&c);
            while level(0.998 * z) > level(z) {
                z *= 0.998;
            }
            let ratio = near_field(&c) / z;
            assert!((ratio - 1.0).abs() < slack, "{layout:?}: {ratio}");
        }
    }

    /// A pitch below the diameter is not what the beam is made of: 9 mm discs sit 9 mm apart.
    #[test]
    fn readouts_use_the_spacing_the_beam_has() {
        let mut c = with(Layout::Grid { nx: 8, ny: 8 }, 5e-3);
        c.spec.radius = 4.5e-3;
        let row = |c: &Config, name: &str| {
            let found = common_rows(c).into_iter().find(|r| r.0 == name);
            found.unwrap().1
        };
        assert_eq!(row(&c, "Array size"), "72.0 × 72.0 mm");
        // 9 mm / 8.6 mm
        assert_eq!(row(&c, "Pitch / λ"), "1.05, elements touch");
        assert_eq!(row(&c, "No grating lobe"), "at no angle");
        c.spec.radius = 2.5e-3;
        assert_eq!(row(&c, "Pitch / λ"), "0.58");
        // every second one off: 8.4 mm between the rest, lobe = beam at sin θ = λ/2d = 0.512
        c.spec.layout = Layout::Line { n: 16 };
        c.spec.pitch = 4.2e-3;
        c.spec.radius = 1.3e-3;
        assert_eq!(row(&c, "No grating lobe"), "at any angle");
        c.dead = (0..16).step_by(2).collect();
        assert_eq!(row(&c, "Pitch / λ"), "0.49, 0.98 between those on");
        assert_eq!(row(&c, "Lobe = beam at"), "31° steering");
    }

    /// D²/4λ of the disc itself; the pitch means nothing to one element.
    #[test]
    fn one_element_has_its_own_near_field() {
        for layout in [Layout::Line { n: 1 }, Layout::Grid { nx: 1, ny: 1 }] {
            let mut c = with(layout, 20e-3);
            c.spec.radius = 5e-3;
            let lambda = c.medium.wavelength(c.spec.freq_hz);
            let want = 10e-3 * 10e-3 / (4.0 * lambda);
            assert!((near_field(&c) / want - 1.0).abs() < 1e-12);
            assert_eq!(board(&c), [10e-3; 2]);
        }
    }

    #[test]
    fn medium_change_keeps_the_shape() {
        let mut c = Config {
            scan: Scan::Circle { radius: 0.02 },
            ..Default::default()
        };
        let shape = |c: &Config| {
            let l = c.medium.wavelength(c.spec.freq_hz);
            [
                c.spec.pitch / l,
                c.spec.radius / l,
                c.law.target().unwrap()[2] / l,
            ]
        };
        let before = shape(&c);
        for m in [
            Medium::Tissue,
            Medium::Steel,
            Medium::Water { temp_c: 20.0 },
            Medium::default(),
        ] {
            set_medium(&mut c, m);
            for (a, b) in shape(&c).iter().zip(before) {
                assert!((a / b - 1.0).abs() < 1e-9, "{}", m.name());
            }
        }
        assert_eq!(c.spec.freq_hz, 40e3);
        assert!((c.spec.source_pa_m / 2.7 - 1.0).abs() < 0.05);
        // same class: hardware stays
        set_medium(&mut c, Medium::Water { temp_c: 20.0 });
        let spec = c.spec;
        set_medium(&mut c, Medium::Tissue);
        assert_eq!(c.spec, spec);
    }

    #[test]
    fn parts_are_buildable_and_recognised() {
        for p in PARTS {
            let mut c = Config::default();
            p.fit(&mut c);
            assert!(p.fits(&c), "{}", p.name);
            assert!(2.0 * c.spec.radius <= c.spec.pitch && c.spec.pitch >= p.least_pitch);
            let r = norm(c.law.target().unwrap()) / c.spec.aperture();
            assert!((0.3..3.0).contains(&r), "{}: {r}", p.name);
        }
    }

    #[test]
    fn hardware_is_read_in_millimetres() {
        assert_eq!(mm(0.0105), "10.5 mm");
        assert_eq!(mm(0.2567e-3), "0.257 mm");
        assert_eq!(mm(45.6e-6), "45.6 µm");
        assert_eq!(mm(1.234), "1.23 m");
    }

    #[test]
    fn breaking_spreads_out() {
        let mut dead = Vec::new();
        break_some(&mut dead, 64);
        break_some(&mut dead, 64);
        assert_eq!(dead.len(), 6);
        assert!(dead.windows(2).all(|w| w[0] < w[1]) && dead[5] < 64);
        break_some(&mut Vec::new(), 1);
    }
}
