//! The J-pole: its sizes, its numbers, and the view of how it is matched.

use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui,
};
use lab_ui::drag::Scale;
use lab_ui::knobs::Track;
use lab_ui::plot::{arrow, dashes, tick_label};
use lab_ui::settings::{Fields, Num};
use lab_ui::{fmt, solid, Labels, Palette, Plot};
use rf_core::{JPole, C0, C64};
use std::ops::RangeInclusive;

use crate::state::{AntennaState, View};

/// Wires and spacing, metres.
pub(crate) const DIAMETER: RangeInclusive<f64> = 1e-4..=0.1;
pub(crate) const SPACING: RangeInclusive<f64> = 1e-3..=0.5;
pub(crate) const VELOCITY: RangeInclusive<f64> = 0.5..=1.0;
/// Free-space wavelengths.
pub(crate) const RADIATOR_WL: RangeInclusive<f64> = 0.4..=0.6;
pub(crate) const SECTION_WL: RangeInclusive<f64> = 0.05..=0.4;
pub(crate) const TAP_WL: RangeInclusive<f64> = 0.001..=0.4;
pub(crate) const FEEDER: RangeInclusive<f64> = 10.0..=1000.0;

/// Least spacing over the diameter: the wires must not touch.
const APART: f64 = 1.1;

/// SWR that counts as usable.
const LIMIT: f64 = 2.0;

/// Sizes as they are set: thickness in metres, lengths in wavelengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct JSize {
    pub diameter: f64,
    /// Between the centres of the section's wires.
    pub spacing: f64,
    /// Of waves on the section.
    pub velocity_factor: f64,
    pub radiator_wl: f64,
    pub section_wl: f64,
    /// Height of the feed point over the short.
    pub tap_wl: f64,
    /// Impedance of the feeder, ohms.
    pub feeder: f64,
}

impl Default for JSize {
    /// Matched at the tab's 300 MHz.
    fn default() -> Self {
        Self {
            diameter: 6e-3,
            spacing: 24e-3,
            velocity_factor: 1.0,
            radiator_wl: 0.4722,
            section_wl: 0.2529,
            tap_wl: 0.0191,
            feeder: 50.0,
        }
    }
}

impl JSize {
    /// List every setting; returns them as read.
    pub(crate) fn settings(&self, s: &mut Fields) -> Self {
        let waves = "wavelengths";
        let mut out = Self {
            diameter: s.get("wire_diameter", self.diameter, Num(DIAMETER, "m")),
            spacing: s.get("spacing", self.spacing, Num(SPACING, "m")),
            velocity_factor: s.get("velocity_factor", self.velocity_factor, Num(VELOCITY, "")),
            radiator_wl: s.get("radiator_wl", self.radiator_wl, Num(RADIATOR_WL, waves)),
            section_wl: s.get("section_wl", self.section_wl, Num(SECTION_WL, waves)),
            tap_wl: s.get("tap_wl", self.tap_wl, Num(TAP_WL, waves)),
            feeder: s.get("feeder_z0", self.feeder, Num(FEEDER, "ohm")),
        };
        if s.reading() {
            let (gap, wire) = (s.is_new("spacing"), s.is_new("wire_diameter"));
            let (tap, top) = (s.is_new("tap_wl"), s.is_new("section_wl"));
            out.agree(gap && !wire, tap && !top);
        }
        out
    }

    /// Wires that do not touch, a tap on the section.
    ///
    /// What was set last stays, the other of the pair follows.
    pub(crate) fn agree(&mut self, by_spacing: bool, by_tap: bool) {
        // not for a rounding error
        if self.spacing < APART * self.diameter * (1.0 - 1e-9) {
            if by_spacing {
                self.diameter = (self.spacing / APART).max(*DIAMETER.start());
            } else {
                self.spacing = APART * self.diameter;
            }
        }
        if self.tap_wl > self.section_wl {
            if by_tap {
                self.section_wl = self.tap_wl.max(*SECTION_WL.start());
            } else {
                self.tap_wl = self.section_wl;
            }
        }
    }

    /// In metres, at this frequency.
    pub fn at(&self, freq_hz: f64) -> JPole {
        let wl = C0 / freq_hz;
        JPole {
            diameter: self.diameter,
            spacing: self.spacing,
            velocity_factor: self.velocity_factor,
            radiator: self.radiator_wl * wl,
            section: self.section_wl * wl,
            tap: self.tap_wl * wl,
        }
    }

    /// Radiator as long as its resonance wants it.
    pub fn resonate(&mut self, freq_hz: f64) {
        let l = self.at(freq_hz).resonant_radiator(freq_hz);
        self.radiator_wl = inside(l * freq_hz / C0, RADIATOR_WL);
    }

    /// Section and tap for SWR 1; where that cannot be, the best tap.
    pub fn tune(&mut self, freq_hz: f64) {
        let j = self.at(freq_hz);
        let per = freq_hz / C0;
        let exact = j.exact_match(freq_hz, self.feeder);
        let exact = exact
            .filter(|m| SECTION_WL.contains(&(m.section * per)) && TAP_WL.contains(&(m.tap * per)));
        match exact {
            Some(m) => (self.section_wl, self.tap_wl) = (m.section * per, m.tap * per),
            None => self.tap_only(freq_hz),
        }
    }

    /// The best tap for the section as it is.
    pub fn tap_only(&mut self, freq_hz: f64) {
        let tap = self.at(freq_hz).best_tap(freq_hz, self.feeder) * freq_hz / C0;
        self.set_tap(tap);
    }

    fn set_tap(&mut self, tap_wl: f64) {
        self.tap_wl = inside(tap_wl, TAP_WL).min(self.section_wl);
    }

    /// Wires so thick or far apart that the formulas are only a guide.
    pub fn rough(&self, freq_hz: f64) -> bool {
        let wl = C0 / freq_hz;
        self.diameter > 0.02 * wl || self.spacing > 0.06 * wl
    }
}

/// Where the tap may go, wavelengths.
fn tap_scale(j: &JSize) -> Scale {
    let top = TAP_WL.end().min(j.section_wl);
    Scale::new(*TAP_WL.start(), top, false, 1e-4, 100.0).unit("λ")
}

fn inside(x: f64, range: RangeInclusive<f64>) -> f64 {
    x.clamp(*range.start(), *range.end())
}

/// `1.470 m = 0.7159 λ`.
fn both(metres: f64, wl: f64) -> String {
    format!("{} = {}", fmt::metres(metres), fmt::lambda(metres / wl))
}

/// `146.0 MHz` or `143.7 … 149.2 MHz`.
fn mega(from: f64, to: Option<f64>) -> String {
    let (f, p) = fmt::si_scale(from);
    let one = |x: f64| fmt::sig(x / f, 4);
    match to {
        None => format!("{} {p}Hz", one(from)),
        Some(to) => format!("{} … {} {p}Hz", one(from), one(to)),
    }
}

/// `1.88 at 152.5 MHz`: the best this antenna does on the feeder.
fn dip(j: &JPole, freq_hz: f64, feeder: f64) -> Option<String> {
    let best = j.best_frequency(freq_hz, feeder)?;
    let low = fmt::sig(j.swr(best, feeder), 3);
    Some(format!("{low} at {}", mega(best, None)))
}

/// The numbers of the readout and of `report`.
pub fn rows(st: &AntennaState) -> Vec<(&'static str, String)> {
    let (f, wl, j) = (st.freq_hz, st.wavelength(), st.j_pole());
    let feeder = st.j.feeder;
    let ohms = |z| format!("{} Ω", fmt::complex(z, 4));
    let mut rows = vec![
        ("long wire", both(j.section + j.radiator, wl)),
        ("short wire", both(j.section, wl)),
        ("tap height", both(j.tap, wl)),
        ("Z of the section", fmt::si(j.section_z(), "Ω")),
        ("end impedance", ohms(j.end_impedance(f))),
        ("input impedance", ohms(j.input_impedance(f))),
        ("SWR", fmt::sig(j.swr(f, feeder), 3)),
    ];
    let band = match j.band(f, feeder, LIMIT) {
        Some((lo, hi)) => {
            rows.push(("SWR below 2", mega(lo, Some(hi))));
            format!(
                "{} = {}",
                fmt::si(hi - lo, "Hz"),
                fmt::percent((hi - lo) / f)
            )
        }
        None => "none, SWR over 2".into(),
    };
    rows.push(("bandwidth", band));
    let best = dip(&j, f, feeder).unwrap_or_else(|| "no dip within 20 %".into());
    rows.push(("lowest SWR", best));
    let top = j.standing(f, 1.0, j.section).v.norm();
    rows.push((
        "V at the top for 1 W",
        format!("{} peak", fmt::si(top, "V")),
    ));
    rows
}

/// Tiles of the view: the antenna, and the plots beside it if there is room.
fn tiles(outer: Rect) -> (Rect, Vec<Rect>) {
    const GAP: f32 = 6.0;
    let (w, h) = (outer.width(), outer.height());
    if w < 560.0 || h < 200.0 {
        return (outer, Vec::new());
    }
    let x = outer.left() + (0.44 * w).clamp(270.0, 660.0);
    let left = Rect::from_min_max(outer.min, pos2(x - GAP / 2.0, outer.bottom()));
    let right = Rect::from_min_max(pos2(x + GAP / 2.0, outer.top()), outer.max);
    if h < 330.0 {
        return (solid(left), vec![solid(right)]);
    }
    let y = right.center().y;
    let up = Rect::from_min_max(right.min, pos2(right.right(), y - GAP / 2.0));
    let low = Rect::from_min_max(pos2(right.left(), y + GAP / 2.0), right.max);
    (solid(left), vec![solid(up), solid(low)])
}

/// The antenna with its standing waves, and what the feeder sees.
pub fn draw(ui: &mut Ui, st: &mut AntennaState, outer: Rect) {
    let (main, plots) = tiles(outer);
    antenna(ui, st, main);
    if let Some(r) = plots.first() {
        against_height(ui, st, *r);
    }
    if let Some(r) = plots.get(1) {
        against_frequency(ui, st, *r);
    }
}

/// Where heights and amplitudes go on the screen.
struct Frame {
    /// Screen x of the long wire and of the short one.
    long: f32,
    short: f32,
    /// Screen y of the bar at the bottom.
    bottom: f32,
    /// Points per metre.
    scale: f64,
    /// Width of a wire on the screen.
    wire: f32,
    /// Largest deflection of the curves; 0 for none.
    amp: f32,
}

impl Frame {
    fn new(rect: Rect, j: &JPole) -> Self {
        let all = j.section + j.radiator;
        let (head, foot) = if rect.height() > 260.0 {
            (52.0, 48.0)
        } else {
            (8.0, 8.0)
        };
        let room = (rect.height() - head - foot).max(4.0);
        let scale = f64::from(room) / all;
        let wire = ((scale * j.diameter) as f32).clamp(2.0, 0.05 * rect.width() + 2.0);
        // a gap that can be seen
        let least = (wire + 6.0).min(0.2 * rect.width());
        let gap = ((scale * j.spacing) as f32).clamp(least, 0.2 * rect.width() + least);
        let left = if rect.width() > 260.0 { 0.40 } else { 0.35 };
        let long = rect.left() + left * rect.width() + 0.5 * gap;
        let amp = rect.right() - long - 74.0;
        Self {
            long,
            short: long - gap,
            bottom: rect.bottom() - foot,
            scale,
            wire,
            amp: if amp > 24.0 { amp } else { 0.0 },
        }
    }

    fn y(&self, height: f64) -> f32 {
        self.bottom - (self.scale * height) as f32
    }

    /// The gap is drawn wider than it is.
    fn widened(&self, j: &JPole) -> bool {
        f64::from(self.long - self.short) > 1.05 * self.scale * j.spacing
    }
}

/// Voltage and current along the long wire, from the bar to the tip.
struct Along {
    /// Height, |V|, |I|.
    at: Vec<(f64, f64, f64)>,
    v: f64,
    i: f64,
}

fn along(j: &JPole, freq_hz: f64) -> Along {
    const N: usize = 160;
    let mut at = Vec::with_capacity(3 * N + 3);
    let all = j.section + j.radiator;
    // the current jumps at the tap
    let below = j.tap * (1.0 - 1e-9);
    for (lo, hi) in [(0.0, below), (j.tap, j.section), (j.section, all)] {
        for k in 0..=N {
            let z = lo + (hi - lo) * k as f64 / N as f64;
            let s = j.standing(freq_hz, 1.0, z);
            at.push((z, s.v.norm(), s.i.norm()));
        }
    }
    let top = |f: fn(&(f64, f64, f64)) -> f64| at.iter().map(f).fold(1e-30, f64::max);
    Along {
        v: top(|a| a.1),
        i: top(|a| a.2),
        at,
    }
}

/// `50`, `72.5`.
fn plain(x: f64) -> String {
    if x.fract() == 0.0 {
        fmt::fixed(x, 0)
    } else {
        fmt::sig(x, 3)
    }
}

/// `49.8 − j0.4 Ω`: both parts with the same decimals.
fn short(z: C64) -> String {
    let places = usize::from(z.norm() < 1000.0);
    let im = fmt::fixed(z.im.abs(), places);
    let sign = if z.im < 0.0 { "−" } else { "+" };
    format!("{} {sign} j{im} Ω", fmt::fixed(z.re, places))
}

fn text(p: &Painter, at: Pos2, anchor: Align2, text: &str, size: f32, color: Color32) -> Rect {
    p.text(at, anchor, text, FontId::proportional(size), color)
}

/// The J to scale, its tap, and the waves on it.
fn antenna(ui: &mut Ui, st: &mut AntennaState, rect: Rect) {
    let pal = Palette::of(ui);
    let wl = st.wavelength();
    let frame = Frame::new(rect, &st.j_pole());
    // the lower part is for the tap
    let top = frame.y(st.j_pole().section);
    let zone = Rect::from_min_max(pos2(rect.left(), top.min(rect.bottom() - 1.0)), rect.max);
    let id = ui.scope_id().with("j_pole_tap");
    let hand = ui
        .interact(zone, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeVertical);
    let scale = tap_scale(&st.j);
    let track = Track::upright(frame.y(scale.lo * wl), frame.y(scale.hi * wl));
    if let Some(tap) = track.follow(ui, &hand, st.j.tap_wl, &scale) {
        st.j.set_tap(tap);
    }
    let held = hand.hovered() || hand.dragged();

    let j = st.j_pole();
    let f = st.freq_hz;
    let p = ui.painter_at(rect);
    lab_ui::render::plate(&p, rect, 2.0, &pal);
    let edge = Stroke::new(1.0, pal.frame);
    p.rect_stroke(rect, 2.0, edge, StrokeKind::Inside);
    let waves = along(&j, f);
    let words = rect.width() > 260.0 && rect.height() > 260.0;

    guides(&p, &frame, &j, rect, &pal);
    if frame.amp > 0.0 {
        let out = |z: f64, part: f64| pos2(frame.long + frame.amp * part as f32, frame.y(z));
        let i = waves.at.iter().map(|a| out(a.0, a.2 / waves.i));
        beside_wire(&p, frame.long, i.collect(), pal.h, 0.13, 1.9);
        let v = waves.at.iter().map(|a| out(a.0, a.1 / waves.v));
        beside_wire(&p, frame.long, v.collect(), pal.e, 0.13, 1.9);
    }
    if words {
        dimensions(&p, &frame, &j, wl, rect, &pal);
    }
    wires(&p, &frame, &j, st.j.feeder, words, held, &pal);
    if words {
        currents(&p, &frame, &j, f, &pal);
        if frame.amp > 0.0 {
            peaks(&p, &frame, &j, f, &waves, rect, &pal);
        }
        heading(&p, st, &j, &frame, rect, &pal);
    }
}

/// Faint lines at the heights that matter.
fn guides(p: &Painter, frame: &Frame, j: &JPole, rect: Rect, pal: &Palette) {
    let right = if frame.amp > 0.0 {
        frame.long + frame.amp + 6.0
    } else {
        rect.right() - 8.0
    };
    let line = Stroke::new(1.0, Palette::fade(pal.frame, 0.7));
    for z in [
        0.0,
        j.section,
        j.section + 0.5 * j.radiator,
        j.section + j.radiator,
    ] {
        let y = frame.y(z);
        let path = [pos2(frame.long + 6.0, y), pos2(right, y)];
        p.extend(dashes(&path, line, 3.0, 4.0));
    }
}

/// The bent wire, the coax and the tap.
fn wires(
    p: &Painter,
    frame: &Frame,
    j: &JPole,
    feeder: f64,
    words: bool,
    held: bool,
    pal: &Palette,
) {
    let (long, short) = (frame.long, frame.short);
    let (y0, tap) = (frame.y(0.0), frame.y(j.tap));
    // coax: up beside the short wire, then across
    let x = short - 0.5 * frame.wire - 15.0;
    let end = y0 + if words { 26.0 } else { 6.0 };
    let r = 7.0f32.min((end - tap).max(0.0));
    let mut bend = vec![pos2(x, end)];
    for k in 0..=8 {
        let (sin, cos) = (k as f32 / 8.0 * std::f32::consts::FRAC_PI_2).sin_cos();
        bend.push(pos2(x + r * (1.0 - cos), tap + r * (1.0 - sin)));
    }
    let shield = pos2(short - 0.5 * frame.wire, tap);
    bend.push(shield);
    p.line(bend.clone(), Stroke::new(7.0, pal.weak));
    p.line(bend, Stroke::new(4.0, pal.bg));
    let core = Stroke::new(1.6, pal.mark);
    p.line_segment([pos2(x + r, tap), pos2(long, tap)], core);
    p.line_segment([pos2(x, end), pos2(x, tap + r)], core);

    let wire = Stroke::new(frame.wire, pal.ink);
    let half = 0.5 * frame.wire;
    let (top, tip) = (frame.y(j.section), frame.y(j.section + j.radiator));
    p.line_segment([pos2(short, top), pos2(short, y0 + half)], wire);
    p.line_segment([pos2(long, tip), pos2(long, y0 + half)], wire);
    p.line_segment([pos2(short, y0), pos2(long, y0)], wire);

    let size = if held { 6.0 } else { 4.6 };
    for x in [short, long] {
        p.circle_filled(pos2(x, tap), size, pal.bg);
        p.circle_filled(pos2(x, tap), size - 1.4, pal.mark);
    }
    if words {
        let at = pos2(x - 9.0, end - 1.0);
        let name = format!("{} Ω feeder", plain(feeder));
        text(p, at, Align2::RIGHT_BOTTOM, &name, 11.5, pal.ink);
    }
}

/// Which way the current flows at one moment.
fn currents(p: &Painter, frame: &Frame, j: &JPole, f: f64, pal: &Palette) {
    let mid = j.standing(f, 1.0, j.section + 0.5 * j.radiator).i;
    let half = 0.5 * frame.wire + 6.0;
    let s = Stroke::new(1.6, pal.h);
    let one = |x: f32, z: f64, up: bool, len: f32| {
        let d = vec2(0.0, if up { -0.5 * len } else { 0.5 * len });
        let c = pos2(x, frame.y(z));
        arrow(p, c - d, c + d, s);
    };
    one(frame.long - half, j.section + 0.5 * j.radiator, true, 44.0);
    // opposite ways in the two wires of the section
    let z = 0.5 * (j.tap + j.section);
    let up = (j.standing(f, 1.0, z).i * mid.conj()).re > 0.0;
    let len = (0.45 * (frame.scale * (j.section - j.tap)) as f32).min(30.0);
    if len > 12.0 {
        one(frame.long + half, z, up, len);
        one(frame.short - half, z, !up, len);
    }
}

/// Lengths of the parts, left of the wires.
fn dimensions(p: &Painter, frame: &Frame, j: &JPole, wl: f64, rect: Rect, pal: &Palette) {
    let x = frame.short - 0.5 * frame.wire - 34.0;
    let s = Stroke::new(1.0, pal.frame);
    let marks = [0.0, j.section, j.section + j.radiator];
    p.line_segment([pos2(x, frame.y(0.0)), pos2(x, frame.y(marks[2]))], s);
    for z in marks {
        let y = frame.y(z);
        p.line_segment([pos2(x - 4.0, y), pos2(x + 4.0, y)], s);
    }
    let tap = frame.y(j.tap);
    p.line_segment(
        [pos2(x - 4.0, tap), pos2(x + 4.0, tap)],
        Stroke::new(1.6, pal.mark),
    );
    let mut labels = Labels::default();
    let mut label = |y: f32, lines: &[String], color: Color32| {
        let font = FontId::proportional(11.5);
        let g = p.layout(lines.join("\n"), font, color, f32::INFINITY);
        let at = pos2(x - 8.0, y);
        // first where it belongs, then a little up
        let tries = (0..12).map(|k| (at - vec2(0.0, 4.0 * k as f32), Align2::RIGHT_CENTER));
        if let Some(r) = labels.place(rect.shrink(4.0), g.size(), tries) {
            p.galley(r.min, g, color);
        }
    };
    let size = |m: f64| [fmt::metres(m), fmt::lambda(m / wl)];
    let tap_text = format!("tap {}", fmt::metres(j.tap));
    label(tap, &[tap_text], pal.mark);
    let [a, b] = size(j.section);
    let middle = frame.y(0.5 * j.section + 0.12 * j.section);
    label(middle, &["section".into(), a, b], pal.ink);
    let [a, b] = size(j.radiator);
    let middle = frame.y(j.section + 0.5 * j.radiator);
    label(middle, &["radiator".into(), a, b], pal.ink);
}

/// Values where the curves are highest.
fn peaks(p: &Painter, frame: &Frame, j: &JPole, f: f64, waves: &Along, rect: Rect, pal: &Palette) {
    let mut labels = Labels::default();
    let mut note = |z: f64, current: bool| {
        let s = j.standing(f, 1.0, z);
        let (x, top, unit, color) = if current {
            (s.i.norm(), waves.i, "A", pal.h)
        } else {
            (s.v.norm(), waves.v, "V", pal.e)
        };
        let q = pos2(frame.long + frame.amp * (x / top) as f32, frame.y(z));
        p.circle_filled(q, 4.2, pal.bg);
        p.circle_filled(q, 3.0, color);
        let g = p.layout_no_wrap(
            fmt::si_digits(x, unit, 3),
            FontId::proportional(11.5),
            color,
        );
        let tries = [0.0, -12.0, 12.0, -22.0].map(|d| (q + vec2(9.0, d), Align2::LEFT_CENTER));
        if let Some(r) = labels.place(rect.shrink(3.0), g.size(), tries) {
            p.rect_filled(r.expand2(vec2(3.0, 0.0)), 2.0, pal.bg);
            p.galley(r.min, g, color);
        }
    };
    note(j.section + j.radiator, false);
    note(j.section + 0.5 * j.radiator, true);
    note(j.section, false);
    note(j.tap, true);
    note(0.0, true);
}

/// Title, and what the curves are.
fn heading(p: &Painter, st: &AntennaState, j: &JPole, frame: &Frame, rect: Rect, pal: &Palette) {
    let f = st.freq_hz;
    let z = short(j.input_impedance(f));
    let title = format!("J-pole at {}", mega(f, None));
    let at = rect.left_top() + vec2(8.0, 6.0);
    text(p, at, Align2::LEFT_TOP, &title, 13.0, pal.ink);
    let swr = fmt::sig(j.swr(f, st.j.feeder), 3);
    let line = format!("{z} at the tap,  SWR {swr}");
    let r = text(
        p,
        at + vec2(0.0, 17.0),
        Align2::LEFT_TOP,
        &line,
        11.5,
        pal.mark,
    );

    if frame.amp > 0.0 {
        let mut x = rect.right() - 8.0;
        let y = rect.top() + 14.0;
        for (name, color) in [("|I|", pal.h), ("|V|", pal.e)] {
            let t = text(p, pos2(x, y), Align2::RIGHT_CENTER, name, 12.0, pal.ink);
            let a = t.left() - 5.0;
            p.line_segment([pos2(a - 18.0, y), pos2(a, y)], Stroke::new(2.0, color));
            x = a - 18.0 - 12.0;
        }
        let at = pos2(rect.right() - 8.0, rect.top() + 23.0);
        if rect.width() - r.width() > 150.0 {
            text(p, at, Align2::RIGHT_TOP, "peak, for 1 W", 11.0, pal.weak);
        }
    }
    let mut parts = vec!["drag the tap"];
    if frame.widened(j) {
        parts.push("gap drawn wider");
    }
    parts.push(if st.n > 1 {
        "one of the antennas, alone"
    } else {
        "arrows: current at one moment"
    });
    let foot = |n: usize| parts[..n].join("  ·  ");
    let fits = |n: &usize| {
        let g = p.layout_no_wrap(foot(*n), FontId::proportional(11.0), pal.weak);
        g.size().x < rect.width() - 16.0
    };
    let foot = foot((1..=parts.len()).rev().find(fits).unwrap_or(1));
    let at = rect.right_bottom() + vec2(-8.0, -5.0);
    text(p, at, Align2::RIGHT_BOTTOM, &foot, 11.0, pal.weak);
}

/// R and X between the wires, for every height of the tap.
fn against_height(ui: &mut Ui, st: &mut AntennaState, outer: Rect) {
    let (f, feeder, wl) = (st.freq_hz, st.j.feeder, st.wavelength());
    let j = st.j_pole();
    let best = j.best_tap(f, feeder);
    // room round the match and the tap
    let far = (2.2 * best).max(1.35 * j.tap).min(j.section);
    let (unit, name) = if far >= 1.0 {
        (1.0, "m")
    } else if far >= 0.01 {
        (0.01, "cm")
    } else {
        (0.001, "mm")
    };
    let at = |tap: f64| JPole { tap, ..j }.input_impedance(f);
    const N: usize = 300;
    let zs: Vec<_> = (0..=N)
        .map(|k| {
            let d = far * k as f64 / N as f64;
            (d / unit, at(d))
        })
        .collect();
    let now = at(j.tap);
    let most = zs.iter().map(|z| z.1.re.max(z.1.im)).fold(0.0, f64::max);
    // as far as the tap needs it, or a few times the feeder
    let hi = (1.15 * most).clamp(1.8 * feeder, (1.3 * now.re).max(5.0 * feeder));
    let low = zs.iter().map(|z| z.1.im).fold(0.0, f64::min);
    let lo = (1.2 * low).clamp((1.3 * now.im).min(-2.0 * feeder), -0.25 * feeder);
    let plot = Plot::new(ui, Plot::inner(outer), (0.0, far / unit), (lo, hi));

    let id = ui.scope_id().with("j_pole_height");
    let hand = ui
        .interact(plot.frame, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let scale = tap_scale(&st.j);
    let px = |tap: f64| plot.pos(tap * wl / unit, 0.0).x;
    let track = Track::across(px(scale.lo), px(scale.hi));
    if let Some(tap) = track.follow(ui, &hand, st.j.tap_wl, &scale) {
        st.j.set_tap(tap);
    }

    let pal = plot.pal;
    plot.background();
    plot.x_axis(
        &format!("height of the tap over the short  [{name}]"),
        tick_label,
    );
    plot.y_axis("impedance at the tap, Ω");
    plot.zero_line();
    plot.hline_dashed(feeder, Stroke::new(1.2, pal.weak));
    plot.line(zs.iter().map(|z| (z.0, z.1.im)), Stroke::new(1.8, pal.bwd));
    plot.line(zs.iter().map(|z| (z.0, z.1.re)), Stroke::new(2.0, pal.fwd));
    let x = j.tap / unit;
    plot.vline(x, Stroke::new(1.3, pal.mark));
    plot.dot(x, now.im, 3.5, pal.bwd);
    plot.dot(x, now.re, 4.0, pal.fwd);

    height_labels(&plot, &zs, (x, now), feeder);
    plot.border();
}

/// Feeder, reading at the tap and the names of R and X, where they cover no curve.
fn height_labels(plot: &Plot, zs: &[(f64, C64)], (x, now): (f64, C64), feeder: f64) {
    let (pal, frame) = (&plot.pal, plot.frame);
    let mut labels = Labels::default();
    labels.avoid(zs.iter().map(|z| plot.pos(z.0, z.1.re)).collect());
    labels.avoid(zs.iter().map(|z| plot.pos(z.0, z.1.im)).collect());
    let (right, y) = (frame.right() - 6.0, plot.y_px(feeder));
    let tries = [
        (pos2(right, y - 3.0), Align2::RIGHT_BOTTOM),
        (pos2(right, y + 3.0), Align2::RIGHT_TOP),
        (pos2(frame.left() + 6.0, y - 3.0), Align2::LEFT_BOTTOM),
    ];
    let name = format!("feeder {} Ω", plain(feeder));
    plot.placed_text(&mut labels, tries, &name);
    let here = plot.pos(x, now.re);
    let here = pos2(here.x, here.y.max(frame.top()));
    let tries = [
        (here + vec2(8.0, 14.0), Align2::LEFT_TOP),
        (here + vec2(-8.0, -14.0), Align2::RIGHT_BOTTOM),
        (here + vec2(-8.0, 14.0), Align2::RIGHT_TOP),
        (here + vec2(8.0, -14.0), Align2::LEFT_BOTTOM),
        (
            pos2(here.x + 8.0, frame.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
        ),
    ];
    plot.placed_text(&mut labels, tries, &short(now));
    // near the right end of each curve
    let Some(&(end, z)) = zs.iter().rev().nth(6) else {
        return;
    };
    for (name, y, other, color) in [("R", z.re, z.im, pal.fwd), ("X", z.im, z.re, pal.bwd)] {
        let q = plot.pos(end, y);
        let q = pos2(q.x, q.y.clamp(frame.top(), frame.bottom()));
        let up = if y > other { -1.0 } else { 1.0 };
        let steps = [16.0, 26.0, -20.0, -30.0, -44.0, 40.0];
        let tries = steps.map(|d| (q + vec2(-4.0, d * up), Align2::RIGHT_CENTER));
        if let Some(r) = labels.place(frame.shrink(2.0), vec2(10.0, 14.0), tries) {
            let (p, c) = (plot.clipped(), r.center());
            text(p, c, Align2::CENTER_CENTER, name, 13.0, color);
        }
    }
}

/// SWR on the feeder around the tab's frequency.
fn against_frequency(ui: &Ui, st: &AntennaState, outer: Rect) {
    let (f, feeder) = (st.freq_hz, st.j.feeder);
    let j = st.j_pole();
    let (unit, prefix) = fmt::si_scale(f);
    let span = 0.08;
    let (x0, x1) = (f * (1.0 - span) / unit, f * (1.0 + span) / unit);
    const N: usize = 400;
    let pts: Vec<_> = (0..=N)
        .map(|k| {
            let x = x0 + (x1 - x0) * k as f64 / N as f64;
            (x, j.swr(x * unit, feeder).min(1e4))
        })
        .collect();
    // a bad match still shows its curve
    let least = pts.iter().map(|p| p.1).fold(1e4, f64::min);
    let y = if least < 3.5 {
        (0.7, 5.3)
    } else {
        (0.0, 2.2 * least)
    };
    let plot = Plot::new(ui, Plot::inner(outer), (x0, x1), y);
    let pal = plot.pal;
    let band = j.band(f, feeder, LIMIT);
    let words = match band {
        Some((lo, hi)) => format!("below 2: {}", mega(lo, Some(hi))),
        None => match dip(&j, f, feeder) {
            Some(best) => format!("lowest {best}"),
            None => format!("{} here", fmt::sig(j.swr(f, feeder), 3)),
        },
    };
    let share = band.map(|(lo, hi)| format!(", {}", fmt::percent((hi - lo) / f)));
    let name = format!("SWR on {} Ω", plain(feeder));
    let short = format!("{name}   ·   {words}");
    let long = short.clone() + &share.unwrap_or_default();
    plot.background();
    if let Some((lo, hi)) = band {
        plot.shade(lo / unit, hi / unit, Palette::fade(pal.fwd, 0.13));
    }
    plot.x_axis(&format!("frequency  [{prefix}Hz]"), tick_label);
    plot.y_axis(plot.fitting(&[&long, &short, &name]));
    plot.hline_dashed(LIMIT, Stroke::new(1.2, pal.weak));
    plot.line(pts, Stroke::new(2.0, pal.e));
    plot.vline(f / unit, Stroke::new(1.3, pal.mark));
    plot.dot(f / unit, j.swr(f, feeder).min(1e4), 4.0, pal.mark);
    plot.border();
}

/// A curve beside the upright wire at `x`, with `tint` of its colour between them.
pub(crate) fn beside_wire(
    p: &Painter,
    x: f32,
    curve: Vec<Pos2>,
    color: Color32,
    tint: f32,
    width: f32,
) {
    let tint = Palette::fade(color, tint);
    let mut mesh = Mesh::default();
    for (k, q) in (0u32..).zip(&curve) {
        mesh.colored_vertex(pos2(x, q.y), tint);
        mesh.colored_vertex(*q, tint);
        if k > 0 {
            mesh.add_triangle(2 * k - 2, 2 * k - 1, 2 * k);
            mesh.add_triangle(2 * k - 1, 2 * k + 1, 2 * k);
        }
    }
    p.add(Shape::mesh(mesh));
    p.line(curve, Stroke::new(width, color));
}

/// The J in a small drawing: a wire of `half` above and below `c`, and the
/// section under it.
pub(crate) fn hook(p: &Painter, c: Pos2, half: f32, section: f32, gap: f32, stroke: Stroke) {
    let bottom = c.y + half + section;
    let r = 0.5 * stroke.width;
    p.line_segment([pos2(c.x, c.y - half), pos2(c.x, bottom + r)], stroke);
    p.line_segment([pos2(c.x, bottom), pos2(c.x + gap, bottom)], stroke);
    let x = c.x + gap;
    p.line_segment([pos2(x, bottom + r), pos2(x, bottom - section)], stroke);
}

impl AntennaState {
    /// The J-pole in metres.
    pub fn j_pole(&self) -> JPole {
        self.j.at(self.freq_hz)
    }

    /// Only the J-pole has a match to look at.
    pub(crate) fn fit_view(&mut self) {
        if self.view == View::Match && self.kind != crate::ElementKind::JPole {
            self.view = View::Cuts;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_matched() {
        let st = AntennaState::default();
        let mut j = st.j;
        j.resonate(st.freq_hz);
        assert!((j.radiator_wl - st.j.radiator_wl).abs() < 1e-4, "{j:?}");
        j.tune(st.freq_hz);
        assert!((j.section_wl - st.j.section_wl).abs() < 1e-4, "{j:?}");
        assert!((j.tap_wl - st.j.tap_wl).abs() < 1e-4, "{j:?}");
    }

    #[test]
    fn sizes_that_cannot_be_follow() {
        let mut j = JSize {
            diameter: 0.05,
            ..JSize::default()
        };
        j.agree(false, false);
        assert!((j.spacing - 0.055).abs() < 1e-12);
        j.spacing = 0.011;
        j.agree(true, false);
        assert!((j.diameter - 0.01).abs() < 1e-12);
        let before = j;
        j.agree(false, false);
        assert_eq!(j, before, "a rounding error is no reason");
        j.tap_wl = 0.3;
        j.agree(false, true);
        assert_eq!(j.section_wl, 0.3);
        j.section_wl = 0.2;
        j.agree(false, false);
        assert_eq!(j.tap_wl, 0.2);
    }

    #[test]
    fn tuning_stays_in_the_ranges() {
        for diameter in [1e-4, 6e-3, 0.09] {
            for f in [1e6, 1e8, 1e11] {
                for feeder in [10.0, 50.0, 1000.0] {
                    let mut j = JSize {
                        diameter,
                        spacing: 0.1,
                        feeder,
                        ..JSize::default()
                    };
                    let before = j.at(f).swr(f, feeder);
                    j.tune(f);
                    j.resonate(f);
                    assert!(SECTION_WL.contains(&j.section_wl), "{j:?}");
                    assert!(TAP_WL.contains(&j.tap_wl), "{j:?}");
                    assert!(j.tap_wl <= j.section_wl, "{j:?}");
                    assert!(RADIATOR_WL.contains(&j.radiator_wl), "{j:?}");
                    j = JSize {
                        diameter,
                        spacing: 0.1,
                        feeder,
                        ..JSize::default()
                    };
                    j.tap_only(f);
                    assert!(j.at(f).swr(f, feeder) <= before * 1.001, "{j:?}");
                }
            }
        }
    }

    #[test]
    fn tiles_fill_the_view() {
        for (w, h) in [(1.0, 1.0), (300.0, 900.0), (600.0, 210.0), (1600.0, 1000.0)] {
            let outer = Rect::from_min_size(pos2(3.0, 4.0), vec2(w, h));
            let (main, plots) = tiles(outer);
            for r in plots.iter().chain([&main]) {
                assert!(outer.expand(0.01).contains_rect(*r) && r.width() >= 0.99);
            }
            for r in &plots {
                assert!(!main.intersects(r.shrink(0.5)));
            }
        }
    }

    /// The curves run to the wire where they are zero and as wide as allowed.
    #[test]
    fn curves_have_their_ends() {
        let st = AntennaState::default();
        let j = st.j_pole();
        let w = along(&j, st.freq_hz);
        let (first, last) = (w.at[0], w.at[w.at.len() - 1]);
        // half the bar is line too
        assert!(first.1 < 0.1 * w.v && first.2 > 0.7 * w.i, "{first:?}");
        assert!(last.2 == 0.0 && last.1 > 0.95 * w.v, "{last:?}");
    }
}
