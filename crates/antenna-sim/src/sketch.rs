//! Small drawing of the element or array.

use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use lab_ui::plot::arrow;
use lab_ui::{fmt, Palette};
use rf_core::{ArrayAxis, Element, LinearArray};
use std::f64::consts::{PI, TAU};

use crate::jpole::{beside_wire, hook};
use crate::state::{AntennaState, Solved};

/// Colour of a phase angle.
fn phase_color(phase: f64, pal: &Palette) -> Color32 {
    let hue = (phase.rem_euclid(TAU) / TAU) as f32;
    let (s, v) = if pal.dark { (0.62, 0.98) } else { (0.85, 0.72) };
    egui::ecolor::Hsva::new(hue, s, v, 1.0).into()
}

/// The element with its current, or the array with its phases.
pub fn draw(ui: &Ui, st: &AntennaState, sol: &Solved, rect: Rect) {
    let pal = Palette::of(ui);
    let p = ui.painter_at(rect);
    lab_ui::render::plate(&p, rect, 2.0, &pal);
    let edge = Stroke::new(1.0, pal.frame);
    p.rect_stroke(rect, 2.0, edge, StrokeKind::Inside);
    if sol.ant.array.n == 1 {
        single(&p, st, sol, rect, &pal);
    } else {
        array(&p, st, sol, rect, &pal);
    }
}

/// Two lines of a caption, from the bottom.
const CAPTION: f32 = 32.0;

/// The first of two lines if it fits, else the second.
fn fitting(p: &Painter, rect: Rect, texts: [&str; 2]) -> String {
    let font = FontId::proportional(11.0);
    let long = p.layout_no_wrap(texts[0].to_owned(), font, Color32::WHITE);
    let fits = long.size().x <= rect.width() - 12.0;
    texts[usize::from(!fits)].to_owned()
}

fn caption(p: &Painter, rect: Rect, pal: &Palette, title: &str, lines: &[String]) {
    p.text(
        rect.left_top() + vec2(6.0, 4.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(12.0),
        pal.ink,
    );
    let font = FontId::proportional(11.0);
    for (i, line) in lines.iter().rev().enumerate() {
        p.text(
            rect.left_bottom() + vec2(6.0, -4.0 - 14.0 * i as f32),
            Align2::LEFT_BOTTOM,
            line,
            font.clone(),
            pal.weak,
        );
    }
}

/// One element with its current.
fn single(p: &Painter, st: &AntennaState, sol: &Solved, rect: Rect, pal: &Palette) {
    let room = (rect.height() - 84.0).max(20.0);
    let mid = rect.center() + vec2(0.0, 2.0);
    // beside it the current
    let wire = mid - vec2(14.0, 0.0);
    let size = |name: &str, len_wl: f64| {
        let metres = fmt::metres(len_wl * st.wavelength());
        format!("{name} = {} λ = {metres}", fmt::sig(len_wl, 3))
    };
    let (title, about, size) = match sol.ant.element {
        Element::Isotropic => {
            for r in [10.0, 18.0, 26.0] {
                p.circle_stroke(mid, r, Stroke::new(1.0, pal.grid));
            }
            p.circle_filled(mid, 3.5, pal.ink);
            let about = [
                "equal in every direction: an idealisation",
                "equal in every direction",
            ];
            ("Isotropic source", about, None)
        }
        Element::Hertzian => {
            let half = 0.16 * room;
            // uniform current: a rectangle
            let [a, b] = [-half, half].map(|y| wire + vec2(0.0, y));
            let out = vec2(26.0, 0.0);
            let area = Rect::from_min_max(a, b + out);
            p.rect_filled(area, 0.0, Palette::fade(pal.h, 0.25));
            p.line_segment([a + out, b + out], Stroke::new(1.6, pal.h));
            fed_wire(p, wire, half, pal);
            let about = [
                "uniform current, ℓ much shorter than λ",
                "uniform current, ℓ ≪ λ",
            ];
            ("Hertzian dipole", about, Some(size("ℓ", st.short_wl)))
        }
        Element::Dipole { len_wl } => {
            let half = 0.5 * room;
            sine_current(p, wire, half, len_wl, (0.3 * rect.width()).min(54.0), pal);
            fed_wire(p, wire, half, pal);
            let about = [
                "assumed I(z) = I·sin k(L/2 − |z|)",
                "I(z) = I·sin k(L/2 − |z|)",
            ];
            ("Dipole and its current", about, Some(size("L", len_wl)))
        }
        Element::JPole { .. } => {
            j_pole(p, st, rect, room, wire.x, pal);
            let about = [
                "λ/2 wire fed at its end; only it radiates here",
                "λ/2 wire fed at its end",
            ];
            let long = st.j.radiator_wl + st.j.section_wl;
            let metres = fmt::metres(long * st.wavelength());
            let size = format!("long wire {} λ = {metres}", fmt::sig(long, 3));
            ("J-pole and its current", about, Some(size))
        }
    };
    let mut lines = vec![fitting(p, rect, about)];
    lines.extend(size);
    caption(p, rect, pal, title, &lines);
}

/// A vertical wire fed in the middle.
fn fed_wire(p: &Painter, c: Pos2, half: f32, pal: &Palette) {
    let ends = [c - vec2(0.0, half), c + vec2(0.0, half)];
    p.line_segment(ends, Stroke::new(2.2, pal.ink));
    p.circle_filled(c, 4.0, pal.bg);
    p.circle_stroke(c, 4.0, Stroke::new(1.4, pal.ink));
    z_arrow(p, ends[0], pal);
}

/// I(z) = sin k(L/2 − |z|) beside a wire, `amp` at its largest.
fn sine_current(p: &Painter, c: Pos2, half: f32, len_wl: f64, amp: f32, pal: &Palette) {
    let n = 120;
    let at: Vec<(f64, f64)> = (0..=n)
        .map(|k| 2.0 * k as f64 / n as f64 - 1.0)
        .map(|u| (u, (PI * len_wl * (1.0 - u.abs())).sin()))
        .collect();
    let top = at.iter().map(|a| a.1.abs()).fold(1e-9, f64::max);
    let at = at
        .iter()
        .map(|(u, i)| c + vec2(amp * (i / top) as f32, -half * *u as f32));
    beside_wire(p, c.x, at.collect(), pal.h, 0.25, 1.6);
}

/// Half-wave wire with its current, section and tap.
fn j_pole(p: &Painter, st: &AntennaState, rect: Rect, room: f32, x: f32, pal: &Palette) {
    let (section, tap) = (st.j.section_wl as f32, st.j.tap_wl as f32);
    let scale = room / (0.5 + section);
    let half = 0.25 * scale;
    let c = pos2(x, rect.center().y + 2.0 - 0.5 * room + half);
    let amp = (0.3 * rect.width()).min(54.0);
    let n = 48;
    let curve: Vec<Pos2> = (0..=n)
        .map(|k| {
            let u = 2.0 * k as f32 / n as f32 - 1.0;
            let i = (0.5 * std::f32::consts::PI * u).cos();
            c + vec2(amp * i, -half * u)
        })
        .collect();
    p.add(Shape::convex_polygon(
        curve.clone(),
        Palette::fade(pal.h, 0.25),
        Stroke::NONE,
    ));
    p.line(curve, Stroke::new(1.6, pal.h));
    let gap = (scale * (st.j.spacing / st.wavelength()) as f32).clamp(6.0, 40.0);
    let wire = Stroke::new(2.2, pal.ink);
    hook(p, c, half, scale * section, gap, wire);
    let y = c.y + half + scale * (section - tap);
    let core = Stroke::new(1.4, pal.mark);
    p.line_segment([pos2(x, y), pos2(x + gap + 14.0, y)], core);
    for x in [x, x + gap] {
        p.circle_filled(pos2(x, y), 3.0, pal.mark);
    }
    z_arrow(p, pos2(x, c.y - half), pal);
}

/// Little z arrow above a wire.
fn z_arrow(p: &Painter, top: Pos2, pal: &Palette) {
    let from = top - vec2(0.0, 4.0);
    let to = top - vec2(0.0, 20.0);
    arrow(p, from, to, Stroke::new(1.0, pal.frame));
    p.text(
        to + vec2(6.0, 2.0),
        Align2::LEFT_CENTER,
        "z",
        FontId::proportional(12.0),
        pal.ink,
    );
}

/// An array to scale on the screen.
struct Row {
    along_z: bool,
    /// Its middle, and one pixel along it.
    mid: Pos2,
    unit: Vec2,
    /// Pixels per wavelength.
    scale: f32,
    /// Between neighbours.
    gap: f32,
    /// Half a wire, and the section under it.
    half_wire: f32,
    section: f32,
}

impl Row {
    fn new(arr: &LinearArray, element: Element, rect: Rect) -> Self {
        let len_wl = element.wire_wl().unwrap_or(0.0);
        let section_wl = match element {
            Element::JPole { section_wl, .. } => section_wl,
            _ => 0.0,
        };
        let tall = len_wl + section_wl;
        let aperture = (arr.n - 1) as f64 * arr.spacing_wl;
        let along_z = arr.axis == ArrayAxis::Z;
        // drawing area between the captions
        let area = Rect::from_min_max(rect.min + vec2(12.0, 38.0), rect.max - vec2(12.0, 36.0));
        let (room, extent) = if along_z {
            (area.height() - 44.0, aperture + tall.max(0.2))
        } else {
            (area.width() - 34.0, aperture + 0.3)
        };
        let mut scale = (room as f64 / extent).min(170.0);
        if !along_z && tall > 0.0 {
            // under a section the mark of d needs its own place
            let mark = if section_wl > 0.0 { 24.0 } else { 0.0 };
            scale = scale.min((area.height() - 30.0 - mark) as f64 / tall);
        }
        let scale = scale.max(1.0) as f32;
        let section = scale * section_wl as f32;
        let (shift, unit) = if along_z {
            (vec2(-16.0, 8.0), vec2(0.0, -1.0))
        } else {
            (vec2(-8.0, 10.0), vec2(1.0, 0.0))
        };
        let least = if element == Element::Isotropic {
            0.0
        } else {
            3.0
        };
        Self {
            along_z,
            mid: area.center() - vec2(0.0, 0.5 * section) + shift,
            unit,
            scale,
            gap: scale * arr.spacing_wl as f32,
            half_wire: (0.5 * scale * len_wl as f32).max(least),
            section,
        }
    }

    /// `pos` wavelengths from the middle.
    fn at(&self, pos: f64) -> Pos2 {
        self.mid + self.unit * (self.scale * pos as f32)
    }
}

/// Elements in a row with phase dials.
fn array(p: &Painter, st: &AntennaState, sol: &Solved, rect: Rect, pal: &Palette) {
    let arr = &sol.ant.array;
    let element = sol.ant.element;
    let row = Row::new(arr, element, rect);
    let aperture = (arr.n - 1) as f64 * arr.spacing_wl;

    // the array axis
    let ends = if row.along_z {
        row.half_wire + row.section
    } else {
        0.0
    };
    let reach = 0.5 * row.scale * aperture as f32 + ends + 16.0;
    let (from, to) = (
        row.mid - row.unit * (reach - 6.0),
        row.mid + row.unit * reach,
    );
    arrow(p, from, to, Stroke::new(1.0, pal.frame));
    let name = if row.along_z { "z" } else { "x" };
    let at = row.mid + row.unit * (reach + 8.0);
    let font = FontId::proportional(12.0);
    p.text(at, Align2::CENTER_CENTER, name, font, pal.ink);

    let dial = (0.42 * row.gap).clamp(0.0, 10.0);
    let dials = dial >= 3.5;
    let weights = arr.weights();
    let top = weights.iter().copied().fold(0.0, f64::max);
    for (i, (pos, w)) in arr.positions().zip(&weights).enumerate() {
        let c = row.at(pos);
        let phase = i as f64 * arr.phase;
        let color = phase_color(phase, pal);
        if let Element::JPole { gap_wl, .. } = element {
            let side = (row.scale * gap_wl as f32).max(4.0).min(0.4 * row.gap);
            let wire = Stroke::new(2.0, color);
            hook(p, c, row.half_wire, row.section, side, wire);
        } else if row.half_wire > 0.0 {
            let d = vec2(0.0, row.half_wire);
            p.line_segment([c - d, c + d], Stroke::new(2.4, color));
        } else {
            p.circle_filled(c, 3.2, color);
        }
        if dials {
            // phasor dial beside the element
            let o = if row.along_z {
                c + vec2(20.0 + dial, 0.0)
            } else {
                c - vec2(0.0, row.half_wire + 8.0 + dial)
            };
            p.circle_stroke(o, dial, Stroke::new(1.0, pal.frame));
            let len = dial * (w / top).max(0.12) as f32;
            let tip = o + vec2(phase.cos() as f32, -(phase.sin() as f32)) * len;
            p.line_segment([o, tip], Stroke::new(1.8, color));
        }
    }
    if row.gap >= 24.0 {
        spacing_mark(p, &row, row.at(-0.5 * aperture), rect, pal);
    }

    let how = if dials {
        "dial: phase nα;  hand: amplitude"
    } else {
        "colour: phase nα"
    };
    let at = rect.left_top() + vec2(6.0, 20.0);
    let font = FontId::proportional(11.0);
    p.text(at, Align2::LEFT_TOP, how, font, pal.weak);
    let title = match element {
        Element::Isotropic => "isotropic sources",
        Element::Hertzian => "short dipoles",
        Element::Dipole { .. } => "dipoles",
        Element::JPole { .. } => "J-poles",
    };
    let title = format!("{} {title}", arr.n);
    let wl = st.wavelength();
    let size = |d: f64| format!("{} λ = {}", fmt::sig(d, 3), fmt::metres(d * wl));
    let length = format!("(N−1)d = {}", size(aperture));
    let length = fitting(p, rect, [&format!("length {length}"), &length]);
    let d = format!("d = {}", size(arr.spacing_wl));
    caption(p, rect, pal, &title, &[d, length]);
}

/// Bracket at the first pair, or its name alone where that has no room.
fn spacing_mark(p: &Painter, row: &Row, first: Pos2, rect: Rect, pal: &Palette) {
    let font = FontId::proportional(11.5);
    let mid = first + row.unit * (0.5 * row.gap);
    let below = row.half_wire + row.section;
    if !row.along_z && row.mid.y + below + 26.0 > rect.bottom() - CAPTION {
        let at = mid + vec2(0.0, 2.0);
        p.text(at, Align2::CENTER_TOP, "d", font, pal.ink);
        return;
    }
    let (off, tick, to_name, anchor) = if row.along_z {
        let to_name = vec2(-4.0, 0.0);
        let tick = vec2(3.0, 0.0);
        (vec2(-12.0, 0.0), tick, to_name, Align2::RIGHT_CENTER)
    } else {
        let to_name = vec2(0.0, 3.0);
        let tick = vec2(0.0, 3.0);
        (vec2(0.0, below + 9.0), tick, to_name, Align2::CENTER_TOP)
    };
    let s = Stroke::new(1.0, pal.weak);
    let ends = [first + off, first + row.unit * row.gap + off];
    p.line_segment(ends, s);
    for q in ends {
        p.line_segment([q - tick, q + tick], s);
    }
    p.text(mid + off + to_name, anchor, "d", font, pal.ink);
}
