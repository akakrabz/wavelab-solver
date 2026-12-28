//! What one microphone hears from every direction.

use egui::{vec2, Align2, Color32, FontId, Painter, Rect, Sense, Shape, Stroke, Ui};
use lab_ui::plot::Legend;
use lab_ui::polar::{corner, Polar, Zero};
use lab_ui::render::{backdrop, plate, sky};
use lab_ui::scene3d::{gizmo, v3, Light, Scene as Pieces, V3};
use lab_ui::{fmt, Palette, Plot};
use mic_array::{Frame, Hears, Patterns, C64};
use parts::{add, scale};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use crate::setup::{board, Setup};

/// Level on an endless rigid plate, dB over open air: the wall doubles the pressure.
const PLATE_DB: f64 = 6.020_599_913;
/// Between points of a cut, degrees.
const FINE_DEG: usize = 1;
/// Between lines of the balloon, degrees.
const MESH_DEG: usize = 4;

/// Curves of one microphone and of all, worked out when the choice changes.
struct Curves {
    of: (usize, usize),
    /// dB over open air for each degree from straight up, in the plane of the line and across it.
    cuts: [Vec<f64>; 2],
    /// `[theta][phi]` of the balloon, dB.
    ball: Vec<Vec<f64>>,
    /// Each microphone for −90° to 90° along the line: dB, and degrees against open air.
    level: Vec<Vec<f64>>,
    phase: Vec<Vec<f64>>,
    peak: f64,
}

#[derive(Default)]
pub struct PatternView {
    curves: Option<Curves>,
    pieces: Option<Pieces>,
}

fn db(x: C64) -> f64 {
    20.0 * x.norm().max(1e-6).log10()
}

fn curves(p: &Patterns, mic: usize, of: (usize, usize)) -> Result<Curves, String> {
    let frame = Frame::of(&p.places);
    let mics = p.places.len();
    let hear = |to: &[parts::V3]| p.hear(0, to);
    let around = |side: parts::V3| -> Result<Vec<f64>, String> {
        let at = |i: usize| {
            let a = (i * FINE_DEG) as f64 * PI / 180.0;
            add(scale(side, a.sin()), scale(frame.front, a.cos()))
        };
        let to: Vec<_> = (0..=360 / FINE_DEG).map(at).collect();
        let all = hear(&to)?;
        Ok(all.iter().skip(mic).step_by(mics).map(|v| db(*v)).collect())
    };
    let cuts = [around(frame.axis)?, around(frame.side)?];
    let ring = |t: usize| -> Result<Vec<f64>, String> {
        let t = (t * MESH_DEG) as f64 * PI / 180.0;
        let at = |i: usize| {
            let f = (i * MESH_DEG) as f64 * PI / 180.0;
            [t.sin() * f.cos(), t.sin() * f.sin(), t.cos()]
        };
        let to: Vec<_> = (0..=360 / MESH_DEG).map(at).collect();
        let all = hear(&to)?;
        Ok(all.iter().skip(mic).step_by(mics).map(|v| db(*v)).collect())
    };
    let ball = (0..=180 / MESH_DEG)
        .map(ring)
        .collect::<Result<Vec<_>, _>>()?;
    let to: Vec<_> = (0..=180 / FINE_DEG)
        .map(|i| frame.toward((i * FINE_DEG) as f64 * PI / 180.0 - PI / 2.0, 0.0))
        .collect();
    let all = hear(&to)?;
    let k = TAU * p.frequencies[0] / p.c;
    let phase = |m: usize| {
        let of = all.iter().skip(m).step_by(mics).zip(&to);
        let one = |(v, d): (&C64, &parts::V3)| {
            (v * C64::from_polar(1.0, -k * parts::dot(*d, p.places[m]))).arg() * 180.0 / PI
        };
        parted(of.map(one).collect())
    };
    let level = |m: usize| all.iter().skip(m).step_by(mics).map(|v| db(*v)).collect();
    let peak = ball.iter().flatten().copied().fold(f64::MIN, f64::max);
    Ok(Curves {
        of,
        cuts,
        ball,
        level: (0..mics).map(level).collect(),
        phase: (0..mics).map(phase).collect(),
        peak,
    })
}

/// A gap where the phase jumps over half a turn.
fn parted(mut v: Vec<f64>) -> Vec<f64> {
    for i in 1..v.len() {
        if (v[i] - v[i - 1]).abs() > 180.0 {
            v[i] = f64::NAN;
        }
    }
    v
}

impl PatternView {
    /// Of one microphone, for the console: level straight up, and the loudest.
    pub fn rows(&mut self, st: &Setup, p: &Arc<Patterns>) -> Vec<(&'static str, String)> {
        let Some(c) = self.fit(st, p) else {
            return Vec::new();
        };
        let up = c.cuts[0][0];
        let dip = c
            .ball
            .iter()
            .take(90 / MESH_DEG)
            .flatten()
            .copied()
            .fold(f64::MAX, f64::min);
        let below = c
            .ball
            .iter()
            .skip(90 / MESH_DEG + 1)
            .flatten()
            .copied()
            .fold(f64::MIN, f64::max);
        let say = |x: f64| format!("{} dB", signed(x));
        vec![
            ("Microphone", st.mic.clone()),
            ("Straight up", say(up)),
            ("Loudest", say(c.peak)),
            ("Deepest dip above", say(dip)),
            ("Loudest from below", say(below)),
        ]
    }

    fn fit(&mut self, st: &Setup, p: &Arc<Patterns>) -> Option<&Curves> {
        let mic = p.names.iter().position(|n| *n == st.mic)?;
        let of = (Arc::as_ptr(p) as usize, mic);
        if self.curves.as_ref().is_none_or(|c| c.of != of) {
            self.curves = curves(p, mic, of).ok();
        }
        self.curves.as_ref()
    }

    /// `fresh`: the patterns belong to what is set now.
    pub fn show(&mut self, ui: &mut Ui, st: &mut Setup, p: &Arc<Patterns>, fresh: bool) {
        if self.fit(st, p).is_none() {
            ui.centered_and_justified(|ui| {
                ui.label("The microphone was not there in the last solve.")
            });
            return;
        }
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let pal = Palette::of(ui);
        let wide = rect.width() > 520.0;
        let low = match rect.height() {
            h if wide && h > 420.0 => 0.36 * h,
            h if !wide && h > 300.0 => 0.44 * h,
            _ => 0.0,
        };
        let (upper, lower) = rect.split_top_bottom_at_y(rect.bottom() - low);
        let (left, right) = if wide {
            let at = upper.left() + (upper.width() * 0.56).min(upper.width() - 170.0);
            upper.split_left_right_at_x(at)
        } else {
            (upper, Rect::NOTHING)
        };
        self.ball(ui, st, left.shrink(3.0), &pal, fresh);
        let Some(c) = &self.curves else { return };
        if wide {
            let mid = right.center().y;
            let (a, b) = right.split_top_bottom_at_y(mid);
            for (k, rect) in [a, b].into_iter().enumerate() {
                cut(ui, st, c, k, rect.shrink(3.0), &pal, fresh);
            }
        }
        if low > 0.0 && !wide {
            // no room beside the balloon: the cuts go below it
            let (a, b) = lower.split_left_right_at_fraction(0.5);
            for (k, rect) in [a, b].into_iter().enumerate() {
                cut(ui, st, c, k, rect.shrink(2.0), &pal, fresh);
            }
        } else if low > 0.0 {
            let (a, b) = if rect.width() > 640.0 {
                lower.split_left_right_at_fraction(0.5)
            } else {
                (lower, Rect::NOTHING)
            };
            let mic = p.names.iter().position(|n| *n == st.mic).unwrap_or(0);
            lines(ui, c, mic, false, a, fresh);
            if b.is_positive() {
                lines(ui, c, mic, true, b, fresh);
            }
        }
    }

    fn ball(&mut self, ui: &mut Ui, st: &mut Setup, rect: Rect, pal: &Palette, fresh: bool) {
        let Some(c) = &self.curves else { return };
        let painter = ui.painter_at(rect);
        let top = c.peak.max(PLATE_DB);
        let floor = top - st.pattern.range_db;
        let share = |x: f64| ((x - floor) / (top - floor)).clamp(0.0, 1.0) as f32;
        if st.pattern.balloon {
            let id = ui.scope_id().with("balloon");
            let resp = ui.interact(rect, id, Sense::click_and_drag());
            st.turntable.set_viewport(rect);
            if st.turntable.interact(&resp, ui) {
                ui.ctx().request_repaint();
            }
            let cam = st.turntable;
            backdrop(&painter, rect, pal, sky(pal));
            let mut pieces = self.pieces.take().unwrap_or_else(|| Pieces::new(cam));
            pieces.clear(cam);
            pieces.sun = pal.look.sun;
            if st.pattern.plate {
                let ink = Palette::fade(pal.weak, 0.55);
                endless_plate(share(PLATE_DB), |a, b| pieces.line(a, b, 1.0, ink));
            }
            balloon(&mut pieces, c, &share, pal, fresh);
            if let Some((_, [w, d])) = board(&st.scene) {
                // the board, not to scale, lies where the sound comes from
                let k = 0.34 / w.max(d) as f32;
                let (x, y) = (w as f32 * k, d as f32 * k);
                let q = [
                    v3(-x, -y, 0.0),
                    v3(x, -y, 0.0),
                    v3(x, y, 0.0),
                    v3(-x, y, 0.0),
                ];
                for i in 0..4 {
                    pieces.line(q[i], q[(i + 1) % 4], 1.6, pal.fwd);
                }
            }
            pieces.paint(&painter);
            self.pieces = Some(pieces);
            if st.pattern.plate {
                // where the balloon hides the near lines they shine through
                let ink = Stroke::new(1.0, Palette::fade(pal.bg, 0.22));
                endless_plate(share(PLATE_DB), |a, b| {
                    let near = a.dot(cam.eye() - a) > 0.0;
                    if let (true, Some(a), Some(b)) = (near, cam.project(a), cam.project(b)) {
                        painter.line_segment([a.0, b.0], ink);
                    }
                });
            }
            if rect.height() > 160.0 {
                let centre = rect.right_bottom() + vec2(-38.0, -38.0);
                gizmo(&painter, &cam, centre, 22.0, pal.dark, pal.gizmo_plate());
            }
        } else {
            plate(&painter, rect, 2.0, pal);
            maps(&painter, c, rect, &share, pal, fresh);
        }
        let title = format!("{} hears, dB over open air", st.mic);
        painter.text(
            corner(rect, Align2::LEFT_TOP),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(12.0),
            pal.ink,
        );
        let under = format!(
            "loudest {} dB · floor {} dB{}",
            signed(c.peak),
            signed(floor),
            if st.pattern.balloon && st.pattern.plate {
                " · lines: endless plate"
            } else {
                ""
            }
        );
        if rect.width() > 260.0 {
            painter.text(
                corner(rect, Align2::LEFT_BOTTOM),
                Align2::LEFT_BOTTOM,
                under,
                FontId::proportional(11.0),
                pal.weak,
            );
        }
    }
}

/// `+6.0`, `−12.3`.
pub fn signed(x: f64) -> String {
    let text = fmt::fixed(x, 1);
    if x > 0.0 && text != "0.0" {
        format!("+{text}")
    } else {
        text
    }
}

/// Colours of results that no longer hold are quiet.
pub fn aged(c: Color32, fresh: bool) -> Color32 {
    if fresh {
        return c;
    }
    let y = lab_ui::render::luma(c);
    let grey = Color32::from_gray((y * 255.0) as u8);
    lab_ui::theme::mix(c, grey, 0.75).gamma_multiply(0.7)
}

/// Lines on the half of a sphere: what a microphone on a plate without end hears.
fn endless_plate(r: f32, mut line: impl FnMut(V3, V3)) {
    let at = |t: f32, f: f32| v3(t.sin() * f.cos(), t.sin() * f.sin(), t.cos()) * r;
    let n = 72;
    let turn = |i: usize| i as f32 / n as f32 * std::f32::consts::TAU;
    for t in [30f32, 60.0, 90.0] {
        for i in 0..n {
            let t = t.to_radians();
            line(at(t, turn(i)), at(t, turn(i + 1)));
        }
    }
    for f in 0..8 {
        for i in 0..18 {
            let a = |i: usize| (i as f32 * 5.0).to_radians();
            line(at(a(i), turn(f * 9)), at(a(i + 1), turn(f * 9)));
        }
    }
}

fn balloon(
    pieces: &mut Pieces,
    c: &Curves,
    share: &dyn Fn(f64) -> f32,
    pal: &Palette,
    fresh: bool,
) {
    let light = Light::new(pieces.camera(), &pal.look.sun);
    let rows = c.ball.len();
    let columns = c.ball[0].len();
    let step = (MESH_DEG as f32).to_radians();
    let at = |i: usize, j: usize| {
        let (t, f) = (i as f32 * step, j as f32 * step);
        // never quite nothing: a dent stays a surface
        v3(t.sin() * f.cos(), t.sin() * f.sin(), t.cos()) * share(c.ball[i][j]).max(0.004)
    };
    let around = |j: usize, d: isize| (j as isize + d).rem_euclid(columns as isize - 1) as usize;
    let mut corners = Vec::with_capacity(rows * columns);
    for (i, row) in c.ball.iter().enumerate() {
        for (j, level) in row.iter().enumerate() {
            let across = at(i, around(j, 1)) - at(i, around(j, -1));
            let down = at((i + 1).min(rows - 1), j) - at(i.saturating_sub(1), j);
            let own = at(i, j).norm();
            let mut n = down.cross(across).norm();
            if n.len() < 0.5 {
                n = own;
            }
            if n.dot(own) < 0.0 {
                n = -n;
            }
            let color = aged(pal.level(share(*level)), fresh);
            corners.push(pieces.corner(at(i, j), light.shade(color, n, 0.12)));
        }
    }
    for i in 0..rows - 1 {
        for j in 0..columns - 1 {
            let k = i * columns + j;
            pieces.face(&[
                corners[k],
                corners[k + 1],
                corners[k + columns + 1],
                corners[k + columns],
            ]);
        }
    }
}

/// Two discs: directions above the board and below it, the horizon at the rim.
fn maps(
    painter: &Painter,
    c: &Curves,
    rect: Rect,
    share: &dyn Fn(f64) -> f32,
    pal: &Palette,
    fresh: bool,
) {
    let area = Rect::from_min_max(rect.min + vec2(8.0, 24.0), rect.max - vec2(8.0, 34.0));
    if area.width() < 40.0 || area.height() < 30.0 {
        return;
    }
    let wide = area.width() > area.height();
    let (a, b) = if wide {
        area.split_left_right_at_fraction(0.5)
    } else {
        area.split_top_bottom_at_y(area.center().y)
    };
    let half = 90 / MESH_DEG;
    for (rect, below) in [(a, false), (b, true)] {
        let r = 0.5 * rect.width().min(rect.height()) - 14.0;
        if r < 8.0 {
            continue;
        }
        let mid = rect.center();
        let mut mesh = egui::Mesh::default();
        let columns = c.ball[0].len();
        // 90° is between two rows of the grid
        let rows: Vec<usize> = if below {
            (0..=half).map(|i| c.ball.len() - 1 - i).collect()
        } else {
            (0..=half).collect()
        };
        for (i, row) in rows.iter().enumerate() {
            for (j, level) in c.ball[*row].iter().enumerate() {
                let f = (j * MESH_DEG) as f32;
                let (s, k) = f.to_radians().sin_cos();
                let far = r * (i * MESH_DEG) as f32 / 90.0;
                // seen from above both times
                let p = mid + vec2(k, -s) * far;
                mesh.colored_vertex(p, aged(pal.level(share(*level)), fresh));
            }
        }
        for i in 0..rows.len() - 1 {
            for j in 0..columns - 1 {
                let k = (i * columns + j) as u32;
                let w = columns as u32;
                mesh.add_triangle(k, k + 1, k + w + 1);
                mesh.add_triangle(k, k + w + 1, k + w);
            }
        }
        painter.add(Shape::mesh(mesh));
        let ink = Stroke::new(1.0, Palette::fade(pal.ink, 0.35));
        for t in [30.0, 60.0, 90.0] {
            painter.circle_stroke(mid, r * t / 90.0, ink);
        }
        let small = FontId::proportional(11.0);
        let name = if below { "from below" } else { "from above" };
        painter.text(
            mid + vec2(0.0, r + 3.0),
            Align2::CENTER_TOP,
            name,
            small.clone(),
            pal.ink,
        );
        for (d, text) in [(vec2(1.0, 0.0), "x"), (vec2(0.0, -1.0), "y")] {
            painter.text(
                mid + d * (r + 8.0),
                Align2::CENTER_CENTER,
                text,
                small.clone(),
                pal.weak,
            );
        }
    }
}

fn cut(ui: &Ui, st: &Setup, c: &Curves, k: usize, rect: Rect, pal: &Palette, fresh: bool) {
    let painter = ui.painter_at(rect);
    plate(&painter, rect, 2.0, pal);
    let pad = vec2(30.0, 20.0);
    let area = Rect::from_min_max(rect.min + pad + vec2(0.0, 10.0), rect.max - pad);
    if area.width() < 40.0 || area.height() < 40.0 {
        return;
    }
    let polar = Polar::new(ui, area, Zero::Top);
    let top = c.peak.max(PLATE_DB);
    let floor = top - st.pattern.range_db;
    let r = |x: f64| ((x - floor) / (top - floor)).clamp(0.0, 1.0);
    let step = if st.pattern.range_db > 45.0 {
        20.0
    } else {
        10.0
    };
    let first = (floor / step).ceil() as i32;
    let rings: Vec<(f64, String)> = (first..)
        .map(|i| f64::from(i) * step)
        .take_while(|x| *x <= top)
        .filter(|x| r(*x) > 0.05)
        .map(|x| (r(x), fmt::fixed(x, 0)))
        .collect();
    polar.rings(&rings.iter().map(|x| x.0).collect::<Vec<_>>());
    polar.spokes(30.0);
    polar.border();
    polar.rim_labels(90.0, |d| match d.round() as i32 {
        0 => "up".into(),
        180 => "down".into(),
        _ => "90°".into(),
    });
    if st.pattern.plate {
        let a = r(PLATE_DB);
        let at = |i: i32| f64::from(i) * PI / 180.0;
        for i in (-90..90).step_by(6) {
            polar.arc(at(i), at(i + 3), a, Stroke::new(1.3, pal.reference));
        }
    }
    let color = aged(pal.e, fresh);
    let pts = || {
        c.cuts[k]
            .iter()
            .enumerate()
            .map(|(i, x)| ((i * FINE_DEG) as f64 * PI / 180.0, r(*x)))
    };
    polar.fill(pts(), Palette::fade(color, 0.14));
    polar.curve(pts(), Stroke::new(1.7, color));
    polar.ring_labels(-60.0, &rings);
    // a single microphone makes no line: its frame has the axes of the board
    let names = if c.level.len() == 1 {
        ["along x", "along y"]
    } else {
        ["along the line", "across the line"]
    };
    painter.text(
        corner(rect, Align2::LEFT_TOP),
        Align2::LEFT_TOP,
        names[k],
        FontId::proportional(12.0),
        pal.ink,
    );
}

/// All microphones against direction, the chosen one on top.
fn lines(ui: &Ui, c: &Curves, mic: usize, phase: bool, rect: Rect, fresh: bool) {
    let frame = Plot::inner(rect);
    if frame.width() < 30.0 || frame.height() < 20.0 {
        return;
    }
    let all = if phase { &c.phase } else { &c.level };
    let y = if phase {
        let far = all.iter().flatten().filter(|v| v.is_finite());
        let far = far.fold(0.0f64, |m, v| m.max(v.abs()));
        let end = [30.0, 60.0, 90.0]
            .into_iter()
            .find(|e| far <= *e)
            .unwrap_or(180.0);
        (-end, end)
    } else {
        let peak = all.iter().flatten().copied().fold(f64::MIN, f64::max);
        let least = all.iter().flatten().copied().fold(f64::MAX, f64::min);
        let top = (peak.max(PLATE_DB) / 5.0).ceil() * 5.0;
        (
            ((least / 5.0).floor() * 5.0).clamp(top - 30.0, top - 10.0),
            top,
        )
    };
    let plot = Plot::new(ui, frame, (-90.0, 90.0), y);
    let pal = plot.pal;
    plot.background();
    let along = if all.len() == 1 {
        "direction along x, degrees"
    } else {
        "direction along the line, degrees"
    };
    plot.x_axis(along, lab_ui::plot::tick_label);
    plot.y_axis(if phase {
        "phase against open air, degrees"
    } else {
        "level, dB over open air"
    });
    let at = |i: usize| (i * FINE_DEG) as f64 - 90.0;
    let quiet = aged(Palette::fade(pal.weak, 0.5), fresh);
    for (m, v) in all.iter().enumerate() {
        if m != mic {
            plot.line(
                v.iter().enumerate().map(|(i, y)| (at(i), *y)),
                Stroke::new(0.9, quiet),
            );
        }
    }
    if !phase {
        plot.hline_dashed(PLATE_DB, Stroke::new(1.2, pal.reference));
    }
    if let Some(v) = all.get(mic) {
        let own = aged(pal.e, fresh);
        plot.line(
            v.iter().enumerate().map(|(i, y)| (at(i), *y)),
            Stroke::new(1.9, own),
        );
    }
    plot.border();
    let items = [
        Legend::solid("chosen", aged(pal.e, fresh)),
        Legend::solid("the others", quiet),
        Legend::dashed("endless plate", pal.reference),
    ];
    let n = if phase { 2 } else { 3 };
    if frame.width() > 330.0 {
        plot.legend_bottom(&items[..if all.len() > 1 { n } else { 1 }]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_in_open_air_hears_the_same_everywhere() {
        let free = mic_array::Free::line(4, 4.29e-3, 343.2, 40e3);
        let p = Patterns::sample(&free, &crate::work::sphere(3.0)).unwrap();
        let c = curves(&p, 1, (0, 1)).unwrap();
        for v in c.cuts.iter().chain(&c.ball).chain(&c.level).flatten() {
            assert!(v.abs() < 0.05, "{v} dB");
        }
        assert!(c.phase.iter().flatten().all(|v| v.abs() < 1.0));
        assert_eq!(
            (signed(6.02), signed(-3.0), signed(0.0)),
            ("+6.0".into(), "−3.0".into(), "0.0".into())
        );
    }
}
