//! The 3-D view: box, emitter, layers.

use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect, Sense, Ui};
use lab_ui::render::{backdrop, sky, Fog};
use lab_ui::scene3d::{
    arrow, colour_bar_on, gizmo, ground_grid, mouse_help, rod, sphere, wire_box, BoxStyle,
    ColourBar, Scene, V3,
};
use lab_ui::{fmt, Palette};
use rf_core::{ArrayAxis, Element};

use crate::model::{ElementGeom, Shape as Kind};
use crate::state::FieldState;

/// Draw the view into remaining space.
pub fn show(ui: &mut Ui, st: &mut FieldState) {
    let pal = Palette::of(ui);
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    st.camera.set_viewport(rect);
    if st.camera.interact(&resp, ui) {
        ui.ctx().request_repaint();
    }
    st.clock.tick(ui);
    let t = st.clock.t;
    let busy = ui.input(|i| i.pointer.any_down());
    let ctx = st.ctx(pal, busy);
    st.layers.update(ui, &ctx, t);

    let cam = st.camera;
    let mut scene = st.scene.take().unwrap_or_else(|| Scene::new(cam));
    scene.clear(cam);
    let h = st.half as f32;
    scene.sun = pal.look.sun;
    scene.fog = Fog::new(&pal, cam.distance, 1.4 * h);
    let step = if h > 6.5 { 2.0 } else { 1.0 };
    if st.show.floor {
        let c = Palette::fade(pal.frame, if pal.dark { 0.28 } else { 0.35 });
        ground_grid(&mut scene, -h, [-h, -h], [h, h], step, c);
        shadows(&mut scene, &ctx.source.elements, -h, &pal);
    }
    if st.show.frame {
        let style = BoxStyle {
            edge: Palette::fade(pal.frame, 0.85),
            width: 1.2,
            ink: pal.weak,
            halo: None,
            step,
            names: ["x / λ".into(), "y / λ".into(), "z / λ".into()],
            label_size: 11.0,
            labels_on_top: true,
        };
        wire_box(&mut scene, V3::ONE * -h, V3::ONE * h, &style);
    }
    st.layers.draw(&mut scene, &ctx, t);
    // emitter wins ties with coplanar slices
    scene.depth_bias = 0.3;
    if st.show.emitter {
        for g in &ctx.source.elements {
            element(&mut scene, g, &pal, wire_radius(h));
        }
    }
    if st.show.arrows {
        arrows(&mut scene, st, &pal, ctx.beam);
    }
    scene.depth_bias = 0.0;

    let painter = ui.painter_at(rect);
    backdrop(&painter, rect, &pal, sky(&pal));
    scene.paint(&painter);
    st.layers.overlay(&painter, &ctx);
    let bars = st.layers.colour_bars();
    if !pal.look.quiet {
        // the title wraps clear of the colour bars
        let side = if bars.is_empty() { 20.0 } else { 110.0 };
        captions(&painter, rect, st, &pal, rect.width() - side);
    }
    side_marks(&painter, rect, st, &pal, &bars);
    st.scene = Some(scene);
}

fn copper(pal: &Palette) -> Color32 {
    pal.tint(if pal.dark {
        Color32::from_rgb(222, 172, 98)
    } else {
        Color32::from_rgb(176, 120, 52)
    })
}

/// Drawn wire radius, visible in any box.
fn wire_radius(half: f32) -> f32 {
    (0.0075 * half).max(0.022)
}

/// One radiator, wires to scale.
fn element(scene: &mut Scene, g: &ElementGeom, pal: &Palette, wire_r: f32) {
    let c = V3::from_f64(g.centre);
    let a = V3::from_f64(g.axis);
    match g.shape {
        Kind::Point => {
            scene.point(c, 16.0, Palette::fade(pal.mark, 0.18));
            sphere(scene, c, 0.07, pal.mark);
        }
        Kind::Short | Kind::Wire => {
            let half = if g.shape == Kind::Wire {
                g.half_len as f32
            } else {
                // not to scale: ideal element
                0.06
            };
            let gap = (0.025f32).min(0.3 * half);
            let ink = copper(pal);
            rod(scene, c + a * gap, c + a * half, wire_r, ink);
            rod(scene, c - a * gap, c - a * half, wire_r, ink);
            if let Some(path) = g.hook_path() {
                // one wire up to the tip, bent under it; fed near the bottom
                rod(scene, c - a * gap, c + a * gap, wire_r, ink);
                hook(scene, path.map(V3::from_f64), wire_r, pal);
            } else {
                sphere(scene, c, 1.6 * wire_r, pal.mark);
            }
        }
    }
}

/// The shorted section of a J-pole, its wires far enough apart to be two.
fn hook(scene: &mut Scene, path: [V3; 4], wire_r: f32, pal: &Palette) {
    let [top, low, mut corner, mut open] = path;
    let (gap, least) = ((corner - low).len(), 3.0 * wire_r);
    if gap < least {
        let out = (corner - low) * (least / gap.max(1e-6) - 1.0);
        (corner, open) = (corner + out, open + out);
    }
    for (p, q) in [(top, low), (low, corner), (corner, open)] {
        rod(scene, p, q, wire_r, copper(pal));
    }
    for v in [low, corner] {
        sphere(scene, v, wire_r, copper(pal));
    }
    // the tap, a tenth of the way up
    for (p, q) in [(low, top), (corner, open)] {
        sphere(scene, p + (q - p) * 0.1, 1.5 * wire_r, pal.mark);
    }
}

/// Wire shadows on the floor.
///
/// Straight down, or away from a fixed sun.
fn shadows(scene: &mut Scene, els: &[ElementGeom], z: f32, pal: &Palette) {
    let sun = pal.look.sun;
    let (slope, near) = if sun.follow {
        (V3::ZERO, f32::INFINITY)
    } else if sun.elevation > 3.0 {
        let d = sun.dir();
        (d * (-1.0 / d.z), -z + 1e-3)
    } else {
        return;
    };
    let ink = if pal.dark {
        Color32::from_black_alpha(150)
    } else {
        Color32::from_black_alpha(60)
    };
    for g in els {
        let c = V3::from_f64(g.centre);
        let a = V3::from_f64(g.axis) * (g.half_len.max(0.05) as f32);
        let mut parts = vec![(c - a, c + a)];
        if let Some(path) = g.hook_path() {
            let path = path.map(V3::from_f64);
            parts.extend(path.windows(2).map(|w| (w[0], w[1])));
        }
        let flat = |v: V3| {
            let q = v + slope * (v.z - z);
            V3 { z, ..q }
        };
        // evening shadows may miss the floor
        let off = |v: V3| flat(v).x.abs().max(flat(v).y.abs()) > near;
        if parts.iter().any(|(p, q)| off(*p) || off(*q)) {
            continue;
        }
        for (k, (p, q)) in parts.into_iter().enumerate() {
            if (flat(p) - flat(q)).len() >= 0.05 {
                scene.line(flat(p), flat(q), 3.0, ink);
            } else if k == 0 {
                scene.point(flat(c), 4.0, ink);
            }
        }
    }
}

/// Small name, never hidden by the field.
fn name(scene: &mut Scene, at: V3, text: &str, size: f32, c: Color32) {
    let mid = Align2::CENTER_CENTER;
    scene.label_ex(at, text.into(), size, c, mid, None, true);
}

/// Array axis, local z′ and beam arrows.
fn arrows(scene: &mut Scene, st: &FieldState, pal: &Palette, beam: [f64; 3]) {
    let pose = st.pose;
    let centre = V3::from_f64(pose.position);
    let ant = &st.antenna;
    let wire_wl = ant.element.wire_wl();
    let z_len = wire_wl.map_or(0.7, |len| 0.5 * len as f32 + 0.45);
    let zdir = V3::from_f64(pose.dir([0.0, 0.0, 1.0]));
    let tip = centre + zdir * z_len;
    arrow(scene, centre + zdir * (z_len - 0.3), tip, 0.008, pal.weak);
    name(scene, tip + zdir * 0.15, "z'", 12.0, pal.weak);
    if ant.array.n > 1 {
        array_arrow(scene, st, pal, centre);
        let b = V3::from_f64(beam);
        let len = (0.35 * st.half as f32).clamp(1.0, 3.0);
        arrow(scene, centre, centre + b * len, 0.02, pal.mark);
        name(scene, centre + b * (len + 0.3), "beam", 12.0, pal.mark);
    }
}

/// The array axis, in pieces between the elements and never over them.
fn array_arrow(scene: &mut Scene, st: &FieldState, pal: &Palette, centre: V3) {
    let arr = &st.antenna.array;
    let d = V3::from_f64(st.pose.dir(arr.axis.along(1.0)));
    let span = 0.5 * (arr.n - 1) as f32 * arr.spacing_wl as f32;
    let bead = 1.6 * wire_radius(st.half as f32) + 0.01;
    let clear = match (arr.axis, st.antenna.element) {
        // the section reaches down to the next one
        (ArrayAxis::Z, Element::JPole { section_wl, .. }) => {
            bead.max((0.25 + section_wl) as f32 + 0.01)
        }
        (ArrayAxis::Z, Element::Dipole { len_wl }) => bead.max(0.5 * len_wl as f32 + 0.01),
        _ => bead,
    };
    let step = arr.spacing_wl as f32;
    if step > 2.0 * clear {
        for i in 0..arr.n - 1 {
            let p = centre + d * (step * i as f32 - span);
            rod(scene, p + d * clear, p + d * (step - clear), 0.012, pal.fwd);
        }
    }
    let tip = centre + d * (span + 0.7);
    if clear < 0.6 {
        let first = centre - d * (span + clear);
        rod(scene, first - d * 0.25, first, 0.012, pal.fwd);
        arrow(scene, centre + d * (span + clear), tip, 0.012, pal.fwd);
    }
    name(scene, tip + d * 0.25, "array axis", 11.0, pal.fwd);
}

/// Title, not wider than `width`, time and hint.
fn captions(painter: &Painter, rect: Rect, st: &FieldState, pal: &Palette, width: f32) {
    let mut parts = vec!["Field 3-D".to_owned()];
    parts.extend(st.layers.captions());
    let at = rect.left_top() + vec2(10.0, 8.0);
    let font = FontId::proportional(13.0);
    let title = painter.layout(parts.join("  ·  "), font, pal.ink, width.max(120.0));
    let below = title.size().y + 2.0;
    // readable over a zoomed-in scene
    let plate = vec2(title.size().x.max(190.0), below + 14.0);
    let plate = Rect::from_min_size(at, plate).expand2(vec2(6.0, 4.0));
    painter.rect_filled(plate, 4.0, Palette::fade(pal.bg, 0.55));
    painter.galley(at, title, pal.ink);
    let time = format!(
        "t = {} T   ·   λ = {}",
        fmt::fixed(st.clock.t.rem_euclid(1000.0), 2),
        fmt::metres(st.wavelength())
    );
    painter.text(
        at + vec2(0.0, below),
        Align2::LEFT_TOP,
        time,
        FontId::monospace(11.0),
        pal.weak,
    );
    mouse_help(painter, rect, pal);
}

/// Gizmo and colour bars.
fn side_marks(painter: &Painter, rect: Rect, st: &FieldState, pal: &Palette, bars: &[ColourBar]) {
    if st.show.gizmo {
        let c = rect.right_bottom() + vec2(-46.0, -46.0);
        gizmo(painter, &st.camera, c, 28.0, pal.dark, pal.gizmo_plate());
    }
    // one bar per layer, stacked downward
    let n = bars.len().clamp(1, 3) as f32;
    let room = (rect.height() - 124.0).max(120.0);
    let hgt = ((room - (n - 1.0) * 44.0) / n).clamp(50.0, 190.0);
    for (i, bar) in bars.iter().take(3).enumerate() {
        let top = rect.top() + 34.0 + i as f32 * (hgt + 44.0);
        let r = Rect::from_min_size(pos2(rect.right() - 26.0, top), vec2(10.0, hgt));
        // zoomed in, the scene reaches behind it
        let patch = Palette::fade(pal.bg, 0.7);
        colour_bar_on(painter, r, bar, [pal.ink, pal.weak, patch]);
    }
}
