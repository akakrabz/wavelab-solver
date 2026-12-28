//! Polar cuts of the pattern.

use egui::{vec2, Align2, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Ui};
use lab_ui::drag;
use lab_ui::knobs::under;
use lab_ui::polar::{corner, Polar, Zero};
use lab_ui::{fmt, Palette};
use rf_core::{Cut, CutReport, Direction};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

use crate::state::{db_text, AntennaState, Scale, Solved, Which};

/// Degrees in 0…360, one decimal.
pub fn deg(x: f64) -> String {
    let d = x.to_degrees().rem_euclid(360.0);
    // 359.96 would print as 360.0
    let d = if d >= 359.95 { 0.0 } else { d };
    format!("{}°", fmt::fixed(d, 1))
}

/// A cut angle as θ or φ.
pub fn angle_text(cut: &Cut, t: f64) -> String {
    let d = cut.direction(t.rem_euclid(TAU));
    match cut {
        Cut::Elevation { phi } => {
            // the poles belong to both sides
            let far = (d.phi - phi).abs() > 1.0 && d.theta.sin() > 1e-4;
            let side = if far { ", far side" } else { "" };
            format!("θ = {}{side}", deg(d.theta))
        }
        Cut::Conical { .. } => format!("φ = {}", deg(d.phi)),
    }
}

/// True if the cut is a circle.
pub fn flat(rep: &CutReport) -> bool {
    let low = rep.values.iter().copied().fold(f64::INFINITY, f64::min);
    rep.peak - low <= 1e-6 * rep.peak
}

/// Short name of the half-plane at φ.
fn side_name(phi_deg: f64) -> Option<&'static str> {
    let p = phi_deg.rem_euclid(360.0);
    [(0.0, "x"), (90.0, "y"), (180.0, "−x"), (270.0, "−y")]
        .iter()
        .find(|(a, _)| (p - a).abs() < 0.05)
        .map(|(_, n)| *n)
}

/// Title of a cut.
fn title(st: &AntennaState, which: Which, short: bool) -> String {
    match which {
        Which::Elevation => {
            let phi = fmt::fixed(st.cut_phi_deg, 0);
            if short {
                format!("Elevation, φ = {phi}°")
            } else {
                format!("Elevation cut  ·  plane φ = {phi}°")
            }
        }
        Which::Azimuth if short => "Azimuth, θ = 90°".into(),
        Which::Azimuth => "Azimuth cut  ·  θ = 90°  (x–y plane)".into(),
    }
}

/// Grid radii and their labels.
fn rings(scale: Scale, floor_db: f64) -> Vec<(f64, String)> {
    match scale {
        Scale::Field | Scale::Power => [0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|r| (*r, fmt::fixed(*r, 2)))
            .collect(),
        Scale::Db => {
            let step = if floor_db < -45.0 { 20.0 } else { 10.0 };
            let mut out = Vec::new();
            let mut db = 0.0;
            while db > floor_db + 0.5 * step {
                out.push((1.0 - db / floor_db, fmt::fixed(db, 0)));
                db -= step;
            }
            out
        }
    }
}

/// Draw one cut; drags move its cursor.
pub fn draw(
    ui: &mut Ui,
    st: &mut AntennaState,
    sol: &Solved,
    rect: Rect,
    which: Which,
    compact: bool,
) {
    let pal = Palette::of(ui);
    let painter = ui.painter_at(rect);
    lab_ui::render::plate(&painter, rect, 2.0, &pal);
    let (cut, rep) = sol.cut(which);
    let zero = match which {
        Which::Elevation => Zero::Top,
        Which::Azimuth => Zero::Right,
    };
    // the rim labels, then title and cursor above, the summary below
    let (pad, head, foot) = if compact {
        (vec2(30.0, 17.0), 15.0, 0.0)
    } else {
        (vec2(36.0, 19.0), 32.0, 16.0)
    };
    let area = Rect::from_min_max(
        rect.min + vec2(pad.x, pad.y + head),
        rect.max - vec2(pad.x, pad.y + foot),
    );
    let polar = Polar::new(ui, area, zero);
    follow(ui, st, &polar, rect, which);

    let grid = rings(st.scale, st.floor_db);
    let radii: Vec<f64> = grid.iter().map(|g| g.0).collect();
    polar.rings(&radii);
    polar.spokes(30.0);
    polar.border();
    rim(&polar, st.cut_phi_deg, which, compact);

    let peak = sol.rad.peak;
    let map = |v: f64| st.scale.map(v / peak, st.floor_db);
    let dead = rep.peak <= 1e-7 * peak;
    let mut width = None;
    if !dead {
        let m = rep.values.len() as f64;
        let pts = || {
            let values = rep.values.iter().enumerate();
            values.map(|(k, v)| (TAU * k as f64 / m, map(*v)))
        };
        polar.fill(pts(), Palette::fade(pal.e, 0.14));
        polar.curve(pts(), Stroke::new(1.8, pal.e));
        if st.show.marks {
            width = marks(&polar, rep, &map);
        }
    }

    // cursor
    let t = match which {
        Which::Elevation => st.cursor_el,
        Which::Azimuth => st.cursor_az,
    }
    .to_radians();
    let value = sol.level(cut.direction(t));
    let ink = if st.active == which {
        pal.mark
    } else {
        Palette::fade(pal.mark, 0.55)
    };
    polar.ray(t, 0.0, 1.0, Stroke::new(1.3, ink));
    polar.dot(t, st.scale.map(value, st.floor_db), 3.5, pal.mark);
    // texts, after the curve and the cursor
    if dead {
        // where the cursor does not point
        let away = if polar.dir(t).y < 0.0 { 1.0 } else { -1.0 };
        let at = polar.center + vec2(0.0, away * (0.38 * polar.radius).max(14.0));
        let text = "this whole cut is a null";
        polar.boxed_text(at, Align2::CENTER_CENTER, text, pal.weak, 12.0);
    } else if !compact {
        let inner: Vec<_> = grid.into_iter().filter(|g| g.0 < 0.999).collect();
        polar.ring_labels(-98.0, &inner);
        if let Some((at, text)) = width {
            polar.boxed_text(at, Align2::CENTER_CENTER, &text, pal.ink, 11.0);
        }
    }

    let text = |anchor: Align2, down: f32, text: String, size: f32, color| {
        let at = corner(rect, anchor) + vec2(0.0, down);
        painter.text(at, anchor, text, FontId::proportional(size), color);
    };
    let size = if compact { 11.0 } else { 12.0 };
    text(
        Align2::LEFT_TOP,
        0.0,
        title(st, which, compact),
        size,
        pal.ink,
    );
    if compact {
        return;
    }
    let scale = match st.scale {
        Scale::Db => format!("dB, floor {}", fmt::fixed(st.floor_db, 0)),
        s => s.name().to_owned(),
    };
    text(Align2::RIGHT_TOP, 0.0, scale, 11.0, pal.weak);
    let value = cursor_value(st.scale, value);
    let at_cursor = format!("cursor  {}:  {value}", angle_text(&cut, t));
    text(Align2::LEFT_TOP, 16.0, at_cursor, 11.0, pal.mark);
    if !dead {
        let (left, right) = summary(sol, which);
        text(Align2::LEFT_BOTTOM, 0.0, left, 11.0, pal.ink);
        text(Align2::RIGHT_BOTTOM, 0.0, right, 11.0, pal.ink);
    }
}

/// Turn the cursor of this cut with the pointer.
fn follow(ui: &Ui, st: &mut AntennaState, polar: &Polar, rect: Rect, which: Which) {
    let id = ui.scope_id().with(("antenna_cut", which == Which::Azimuth));
    let resp = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if !(resp.dragged() || resp.clicked()) {
        return;
    }
    let Some(p) = resp.interact_pointer_pos() else {
        return;
    };
    let away = f64::from(p.distance(polar.center)).max(1.0);
    let turn = drag::Scale::new(0.0, 360.0, false, 0.1, 360.0).unit("°");
    let a = polar.angle_at(p).to_degrees().rem_euclid(360.0);
    let a = under(ui, &resp, "angle", a, (1.0 / away).to_degrees(), &turn);
    match which {
        Which::Elevation => st.cursor_el = a % 360.0,
        Which::Azimuth => st.cursor_az = a % 360.0,
    }
    st.active = which;
}

/// Angles round the rim, with the names of the axes.
fn rim(polar: &Polar, phi_deg: f64, which: Which, compact: bool) {
    let (side, far) = (side_name(phi_deg), side_name(phi_deg + 180.0));
    let step = if compact { 90.0 } else { 30.0 };
    polar.rim_labels(step, |d| {
        let d = d.round() as i32;
        match (which, d) {
            (Which::Elevation, 0) => "z  0°".into(),
            (Which::Elevation, 90) => side.map_or("90°".into(), |s| format!("90° {s}")),
            (Which::Elevation, 270) => far.map_or("90°".into(), |s| format!("{s} 90°")),
            (Which::Elevation, d) if d > 180 => format!("{}°", 360 - d),
            (Which::Azimuth, 0) => "0° x".into(),
            (Which::Azimuth, 90) => "y  90°".into(),
            (_, d) => format!("{d}°"),
        }
    });
}

/// Value under the cursor, two ways.
fn cursor_value(scale: Scale, v: f64) -> String {
    match scale {
        Scale::Db => db_text(v),
        _ => format!("{}  ({})", scale.text(v), db_text(v)),
    }
}

/// Main beam, half-power points, nulls; returns the beam width and its place.
fn marks(polar: &Polar, rep: &CutReport, map: &dyn Fn(f64) -> f64) -> Option<(Pos2, String)> {
    let pal = polar.pal;
    let beam = Stroke::new(1.4, pal.fwd);
    if flat(rep) {
        // no direction stands out
        return None;
    }
    let mut width = None;
    polar.ray(rep.peak_angle, 0.0, 1.0, beam);
    if let Some((lo, hi)) = rep.half_power {
        let r = map(rep.peak * FRAC_1_SQRT_2);
        let thin = Stroke::new(1.0, pal.fwd);
        for a in [lo, hi] {
            polar.ray_dashed(a, 0.0, 1.0, thin);
            polar.dot(a, r, 3.0, pal.fwd);
        }
        // width arc near the centre
        let arc = 0.3;
        polar.arc(lo, hi, arc, beam);
        let text = format!("{}°", fmt::fixed((hi - lo).to_degrees(), 1));
        let at = polar.pos(rep.peak_angle, arc) + polar.dir(rep.peak_angle) * 11.0;
        width = Some((at, text));
    }
    polar.dot(rep.peak_angle, map(rep.peak), 3.0, pal.fwd);
    // null ticks on the rim
    let tick = Stroke::new(1.6, pal.bwd);
    for a in &rep.nulls {
        polar.ray(*a, 0.93, 1.0, tick);
    }
    width
}

/// Bottom-corner lines of a cut.
fn summary(sol: &Solved, which: Which) -> (String, String) {
    let (cut, rep) = sol.cut(which);
    let mut left = format!("peak {}", angle_text(&cut, rep.peak_angle));
    match rep.hpbw() {
        Some(w) => left += &format!("  ·  HPBW {}°", fmt::fixed(w.to_degrees(), 1)),
        None if flat(rep) => left = "omnidirectional in this cut".into(),
        None => left += "  ·  never 3 dB down",
    }
    let right = match rep.side_lobe_db() {
        Some(db) => format!("first side lobe {} dB", fmt::fixed(db, 1)),
        None if rep.nulls.is_empty() => "no nulls".into(),
        None => "no side lobes".into(),
    };
    (left, right)
}

/// Direction as θ and φ, in words.
pub fn direction_text(d: Direction) -> String {
    format!("θ = {}, φ = {}", deg(d.theta), deg(d.phi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_read_well() {
        assert_eq!(deg(1.0f64.to_radians()), "1.0°");
        assert_eq!(deg(-1e-9), "0.0°");
        assert_eq!(deg(TAU - 1e-6), "0.0°");
        let el = Cut::Elevation { phi: 0.0 };
        assert_eq!(angle_text(&el, 60f64.to_radians()), "θ = 60.0°");
        assert_eq!(angle_text(&el, 300f64.to_radians()), "θ = 60.0°, far side");
        assert_eq!(angle_text(&el, -1e-9), "θ = 0.0°");
        assert_eq!(angle_text(&el, 0.5 * TAU + 1e-9), "θ = 180.0°");
        assert_eq!(angle_text(&Cut::AZIMUTH, -0.5 * TAU), "φ = 180.0°");
        assert_eq!(side_name(90.0), Some("y"));
        assert_eq!(side_name(180.0), Some("−x"));
        assert_eq!(side_name(30.0), None);
    }

    #[test]
    fn ring_steps() {
        let r = rings(Scale::Db, -30.0);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1].1, "−10");
        assert!((r[1].0 - 2.0 / 3.0).abs() < 1e-12);
        assert_eq!(rings(Scale::Db, -60.0).len(), 3);
        assert_eq!(rings(Scale::Field, -30.0).len(), 4);
    }
}
