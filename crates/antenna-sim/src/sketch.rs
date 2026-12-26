//! Small drawing of the element or array.

use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Ui};
use lab_ui::plot::arrow;
use lab_ui::{fmt, Palette};
use rf_core::{ArrayAxis, Element};
use std::f64::consts::{PI, TAU};

use crate::state::{AntennaState, Solved};

/// Colour of a phase angle.
fn phase_color(phase: f64, pal: &Palette) -> Color32 {
    let hue = (phase.rem_euclid(TAU) / TAU) as f32;
    let (s, v) = if pal.dark { (0.62, 0.98) } else { (0.85, 0.72) };
    egui::ecolor::Hsva::new(hue, s, v, 1.0).into()
}

pub fn draw(ui: &Ui, st: &AntennaState, sol: &Solved, rect: Rect) {
    let pal = Palette::of(ui);
    let p = ui.painter_at(rect);
    lab_ui::render::plate(&p, rect, 2.0, &pal);
    p.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, pal.frame),
        egui::StrokeKind::Inside,
    );
    if sol.ant.array.n <= 1 {
        single(&p, st, sol, rect, &pal);
    } else {
        array(&p, st, sol, rect, &pal);
    }
}

/// Two lines of a caption, from the bottom.
const CAPTION: f32 = 32.0;

/// Width of a line in a caption.
fn line_width(p: &Painter, text: &str) -> f32 {
    let font = FontId::proportional(11.0);
    let galley = p.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    galley.size().x
}

/// The first of two lines if it fits, else the second.
fn fitting(p: &Painter, rect: Rect, texts: [&str; 2]) -> String {
    let fits = line_width(p, texts[0]) <= rect.width() - 12.0;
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
    let wl = st.wavelength();
    let wire = Stroke::new(2.2, pal.ink);
    let mid = pos2(rect.center().x, rect.center().y + 2.0);
    let room = (rect.height() - 84.0).max(20.0);
    match sol.ant.element {
        Element::Isotropic => {
            for r in [10.0, 18.0, 26.0] {
                p.circle_stroke(mid, r, Stroke::new(1.0, pal.grid));
            }
            p.circle_filled(mid, 3.5, pal.ink);
            let about = [
                "equal in every direction: an idealisation",
                "equal in every direction",
            ];
            let about = fitting(p, rect, about);
            caption(p, rect, pal, "Isotropic source", &[about]);
        }
        Element::Hertzian => {
            let half = 0.16 * room;
            let x = mid.x - 14.0;
            let (a, b) = (pos2(x, mid.y - half), pos2(x, mid.y + half));
            // uniform current: a rectangle
            let amp = 26.0;
            p.rect_filled(
                Rect::from_min_max(a, b + vec2(amp, 0.0)),
                0.0,
                Palette::fade(pal.h, 0.25),
            );
            p.line_segment(
                [a + vec2(amp, 0.0), b + vec2(amp, 0.0)],
                Stroke::new(1.6, pal.h),
            );
            p.line_segment([a, b], wire);
            feed(p, pos2(x, mid.y), pal);
            z_arrow(p, pos2(x, a.y), pal);
            caption(
                p,
                rect,
                pal,
                "Hertzian dipole",
                &[
                    fitting(
                        p,
                        rect,
                        [
                            "uniform current, ℓ much shorter than λ",
                            "uniform current, ℓ ≪ λ",
                        ],
                    ),
                    format!(
                        "ℓ = {} λ = {}",
                        fmt::sig(st.short_wl, 3),
                        fmt::metres(st.short_wl * wl)
                    ),
                ],
            );
        }
        Element::JPole { .. } => j_pole(p, st, rect, room, mid.x - 14.0, pal),
        Element::Dipole { len_wl } => {
            let half = 0.5 * room;
            let x = mid.x - 14.0;
            let (a, b) = (pos2(x, mid.y - half), pos2(x, mid.y + half));
            // I(z) = sin k(L/2 − |z|)
            let n = 120;
            let current = |u: f64| (PI * len_wl * (1.0 - u.abs())).sin();
            let top = (0..=n)
                .map(|k| current(2.0 * k as f64 / n as f64 - 1.0).abs())
                .fold(0.0, f64::max)
                .max(1e-9);
            let amp = (0.3 * rect.width()).min(54.0);
            let curve: Vec<Pos2> = (0..=n)
                .map(|k| {
                    let u = 2.0 * k as f64 / n as f64 - 1.0;
                    pos2(x + amp * (current(u) / top) as f32, mid.y - half * u as f32)
                })
                .collect();
            let mut mesh = egui::Mesh::default();
            let tint = Palette::fade(pal.h, 0.25);
            for q in &curve {
                mesh.colored_vertex(pos2(x, q.y), tint);
                mesh.colored_vertex(*q, tint);
            }
            for i in 0..n as u32 {
                let k = 2 * i;
                mesh.add_triangle(k, k + 1, k + 2);
                mesh.add_triangle(k + 1, k + 3, k + 2);
            }
            p.add(Shape::mesh(mesh));
            p.line(curve, Stroke::new(1.6, pal.h));
            p.line_segment([a, b], wire);
            feed(p, pos2(x, mid.y), pal);
            z_arrow(p, pos2(x, a.y), pal);
            caption(
                p,
                rect,
                pal,
                "Dipole and its current",
                &[
                    fitting(
                        p,
                        rect,
                        [
                            "assumed I(z) = I·sin k(L/2 − |z|)",
                            "I(z) = I·sin k(L/2 − |z|)",
                        ],
                    ),
                    format!(
                        "L = {} λ = {}",
                        fmt::sig(len_wl, 3),
                        fmt::metres(len_wl * wl)
                    ),
                ],
            );
        }
    }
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
    crate::jpole::hook(p, c, half, scale * section, gap, wire);
    let y = c.y + half + scale * (section - tap);
    let core = Stroke::new(1.4, pal.mark);
    p.line_segment([pos2(x, y), pos2(x + gap + 14.0, y)], core);
    for x in [x, x + gap] {
        p.circle_filled(pos2(x, y), 3.0, pal.mark);
    }
    z_arrow(p, pos2(x, c.y - half), pal);
    let long = st.j.radiator_wl + st.j.section_wl;
    let size = fmt::metres(long * st.wavelength());
    caption(
        p,
        rect,
        pal,
        "J-pole and its current",
        &[
            fitting(
                p,
                rect,
                [
                    "λ/2 wire fed at its end; only it radiates here",
                    "λ/2 wire fed at its end",
                ],
            ),
            format!("long wire {} λ = {size}", fmt::sig(long, 3)),
        ],
    );
}

/// Feed gap marker.
fn feed(p: &Painter, at: Pos2, pal: &Palette) {
    p.circle_filled(at, 4.0, pal.bg);
    p.circle_stroke(at, 4.0, Stroke::new(1.4, pal.ink));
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

/// Elements in a row with phase dials.
fn array(p: &Painter, st: &AntennaState, sol: &Solved, rect: Rect, pal: &Palette) {
    let arr = &sol.ant.array;
    let wl = st.wavelength();
    let n = arr.n;
    let len_wl = sol.ant.element.wire_wl().unwrap_or(0.0);
    let (section_wl, gap_wl) = match sol.ant.element {
        Element::JPole { section_wl, gap_wl } => (section_wl, gap_wl),
        _ => (0.0, 0.0),
    };
    let tall = len_wl + section_wl;
    let aperture = (n - 1) as f64 * arr.spacing_wl;
    let along_z = arr.axis == ArrayAxis::Z;
    // drawing area between the captions
    let area = Rect::from_min_max(rect.min + vec2(12.0, 38.0), rect.max - vec2(12.0, 36.0));
    let (room_along, room_across) = if along_z {
        (area.height() - 44.0, area.width())
    } else {
        (area.width() - 34.0, area.height() - 30.0)
    };
    let extent = aperture + if along_z { tall.max(0.2) } else { 0.3 };
    let mut scale = (room_along as f64 / extent).min(170.0);
    if !along_z && tall > 0.0 {
        // under a section the mark of d needs its own place
        let room = room_across - if section_wl > 0.0 { 24.0 } else { 0.0 };
        scale = scale.min(room as f64 / tall);
    }
    let scale = scale.max(1.0) as f32;
    let gap = scale * arr.spacing_wl as f32;
    let section = scale * section_wl as f32;
    let mid = area.center() - vec2(0.0, 0.5 * section)
        + if along_z {
            vec2(-16.0, 8.0)
        } else {
            vec2(-8.0, 10.0)
        };
    let unit = if along_z {
        vec2(0.0, -1.0)
    } else {
        vec2(1.0, 0.0)
    };
    let half_wire = (0.5 * scale * len_wl as f32).max(match sol.ant.element {
        Element::Isotropic => 0.0,
        _ => 3.0,
    });

    // the array axis
    let ends = if along_z { half_wire + section } else { 0.0 };
    let reach = 0.5 * scale * aperture as f32 + ends + 16.0;
    arrow(
        p,
        mid - unit * (reach - 6.0),
        mid + unit * reach,
        Stroke::new(1.0, pal.frame),
    );
    p.text(
        mid + unit * (reach + 8.0),
        Align2::CENTER_CENTER,
        if along_z { "z" } else { "x" },
        FontId::proportional(12.0),
        pal.ink,
    );

    let weights = arr.weights();
    let top = weights.iter().cloned().fold(0.0, f64::max);
    let dial = (0.42 * gap).clamp(0.0, 10.0);
    let dials = dial >= 3.5;
    for (i, (pos, w)) in arr.positions().zip(&weights).enumerate() {
        let c = mid + unit * (scale * pos as f32);
        let phase = i as f64 * arr.phase;
        let color = phase_color(phase, pal);
        if section > 0.0 {
            let side = (scale * gap_wl as f32).max(4.0).min(0.4 * gap);
            let wire = Stroke::new(2.0, color);
            crate::jpole::hook(p, c, half_wire, section, side, wire);
        } else if half_wire > 0.0 {
            let d = vec2(0.0, half_wire);
            p.line_segment([c - d, c + d], Stroke::new(2.4, color));
        } else {
            p.circle_filled(c, 3.2, color);
        }
        if dials {
            // phasor dial beside the element
            let o = if along_z {
                c + vec2(20.0 + dial, 0.0)
            } else {
                c - vec2(0.0, half_wire + 8.0 + dial)
            };
            p.circle_stroke(o, dial, Stroke::new(1.0, pal.frame));
            let len = dial * (w / top).max(0.12) as f32;
            let tip = o + vec2(phase.cos() as f32, -(phase.sin() as f32)) * len;
            p.line_segment([o, tip], Stroke::new(1.8, color));
        }
    }
    // spacing bracket under the first pair, or its name alone where that has no room
    let under = mid.y + half_wire + section + 26.0;
    if gap >= 24.0 && !along_z && under > rect.bottom() - CAPTION {
        let at = mid + unit * (scale * (-0.5 * aperture) as f32 + 0.5 * gap) + vec2(0.0, 2.0);
        let font = FontId::proportional(11.5);
        p.text(at, Align2::CENTER_TOP, "d", font, pal.ink);
    } else if gap >= 24.0 {
        let a = mid + unit * (scale * (-0.5 * aperture) as f32);
        let b = a + unit * gap;
        let off = if along_z {
            vec2(-12.0, 0.0)
        } else {
            vec2(0.0, half_wire + section + 9.0)
        };
        let s = Stroke::new(1.0, pal.weak);
        p.line_segment([a + off, b + off], s);
        let t = if along_z {
            vec2(3.0, 0.0)
        } else {
            vec2(0.0, 3.0)
        };
        for q in [a + off, b + off] {
            p.line_segment([q - t, q + t], s);
        }
        let (at, anchor) = if along_z {
            (
                (a + b.to_vec2()) * 0.5 + off - vec2(4.0, 0.0),
                Align2::RIGHT_CENTER,
            )
        } else {
            (
                (a + b.to_vec2()) * 0.5 + off + vec2(0.0, 3.0),
                Align2::CENTER_TOP,
            )
        };
        p.text(at, anchor, "d", FontId::proportional(11.5), pal.ink);
    }
    let how = if dials {
        "dial: phase nα;  hand: amplitude"
    } else {
        "colour: phase nα"
    };
    let title = format!(
        "{n} {}",
        match sol.ant.element {
            Element::Isotropic => "isotropic sources",
            Element::Hertzian => "short dipoles",
            Element::Dipole { .. } => "dipoles",
            Element::JPole { .. } => "J-poles",
        }
    );
    p.text(
        rect.left_top() + vec2(6.0, 20.0),
        Align2::LEFT_TOP,
        how,
        FontId::proportional(11.0),
        pal.weak,
    );
    let size = |d: f64| format!("{} λ = {}", fmt::sig(d, 3), fmt::metres(d * wl));
    let length = format!("(N−1)d = {}", size(aperture));
    let length = fitting(p, rect, [&format!("length {length}"), &length]);
    let d = format!("d = {}", size(arr.spacing_wl));
    caption(p, rect, pal, &title, &[d, length]);
}
