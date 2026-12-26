//! The board in 3-D with its parts, and the sound on and around it.

use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Painter, PointerButton};
use egui::{Rect, Sense, Shape as Drawn, Stroke, Ui};
use lab_ui::render::{backdrop, Fog};
use lab_ui::scene3d::{colour_bar, gizmo, v3, ColourBar, Light, Scene as Pieces, V3};
use lab_ui::theme::mix;
use lab_ui::tiles::{Scale, Tiles};
use lab_ui::{fmt, Palette};
use parts::Scene;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::face::Face;
use crate::setup::{seen, Across, Colours, Setup, Sound, VIEW};
use crate::solid::{self, hit, on_board, Hit, Paints, Ray};
use crate::sound::{field, mix as mixed, Pane, Skin, Tone};
use crate::stage::{Plane, Stage};
use crate::work::Solved;

/// A part on its way over the board.
struct Grab {
    name: String,
    /// Height at which it was taken, and from there to its place.
    z: f32,
    off: [f32; 2],
}

/// What the view keeps between frames.
pub struct SceneView {
    pieces: Option<Pieces>,
    faces: [Face; 2],
    skin: Option<Arc<Skin>>,
    /// Tells one skin from the next.
    version: u64,
    slice: Tiles,
    grab: Option<Grab>,
    /// Chosen part, by name.
    pub chosen: Option<String>,
}

impl Default for SceneView {
    fn default() -> Self {
        Self {
            pieces: None,
            faces: Default::default(),
            skin: None,
            version: 0,
            slice: Tiles::new("acoustics slice"),
            grab: None,
            chosen: None,
        }
    }
}

/// Longest wait of a picture for its slice.
const PATIENCE: Duration = Duration::from_secs(120);

/// One line about the results, for the corner of a view.
pub struct News {
    pub text: String,
    /// It wants to be seen.
    pub strong: bool,
    /// How far a run is.
    pub done: Option<f32>,
}

impl SceneView {
    /// Forget results.
    pub fn clear(&mut self) {
        if self.skin.take().is_some() {
            self.slice.clear();
        }
    }

    /// Sound of the current results, mixed as set.
    fn listen(&mut self, st: &Setup, solved: Option<&Arc<Solved>>) {
        let Some(solved) = solved else {
            self.clear();
            return;
        };
        let mix = mixed(st);
        if mix.is_empty() {
            self.clear();
        } else if self.skin.as_ref().is_none_or(|s| !s.is(solved, &mix)) {
            static COUNT: AtomicU64 = AtomicU64::new(1);
            self.skin = Some(Arc::new(Skin::new(solved.clone(), mix)));
            self.version = COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// How finely the slice is worked out, in words.
    pub fn told(&self) -> Option<String> {
        self.skin.as_ref()?;
        let c = self.slice.counts();
        (c.tiles > 0).then(|| self.slice.words())
    }

    /// Results for `st` are in `solved`, if there are any.
    pub fn show(&mut self, ui: &mut Ui, st: &mut Setup, solved: Option<&Arc<Solved>>, news: &News) {
        let pal = Palette::of(ui);
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        st.camera.set_viewport(rect);
        let over = self.mouse(ui, st, &resp);
        self.listen(st, solved);
        // levels stand still
        if self.skin.is_some() && st.show.colours == Colours::Wave {
            st.clock.tick(ui);
        }
        let pane = Pane::new(&st.scene, &st.slice);
        let wave = st.show.colours == Colours::Wave;
        let t = if wave {
            st.clock.t.rem_euclid(1.0)
        } else {
            0.0
        };
        let tone = Tone::new(st.show.colours, st.show.range_db, t, false, &pal);
        let glass = Tone::new(st.show.colours, st.show.range_db, t, true, &pal);
        let sliced = self.cut(ui, st, &pane);
        if sliced {
            self.slice.paint(ui.ctx(), &glass.tiles(t));
        }

        let cam = st.camera;
        let scene = &st.scene;
        let bottom = -(scene.thickness() as f32) * VIEW;
        let plane = sliced.then(|| {
            let n = match pane.across {
                Across::X => V3::X,
                Across::Y => V3::Y,
                Across::Z => V3::Z,
            };
            Plane {
                n,
                d: pane.at as f32 * VIEW,
            }
        });
        let mut stage = Stage::new(cam, bottom, plane);
        let paints = Paints::new(&pal);
        let light = Light::new(&cam, &pal.look.sun);
        let sound = self.skin.clone().filter(|_| st.show.surface);
        let above = stage.above;
        let face = &mut self.faces[usize::from(!above)];
        let map = sound
            .as_ref()
            .map(|s| (&s.faces[usize::from(!above)], &tone));
        face.update(ui, scene, !above, &paints, map);

        let hot = over.as_ref().map(|h| h.name.as_str());
        let grabbed = self.grab.as_ref().map(|g| g.name.as_str());
        let lit = |name: &str| {
            if self.chosen.as_deref() == Some(name) || grabbed == Some(name) {
                Some(pal.mark)
            } else {
                (hot == Some(name)).then(|| Palette::fade(pal.mark, 0.55))
            }
        };
        if let Some((b, _)) = crate::setup::board(scene) {
            if sound.is_none() {
                solid::rim(&mut stage, b, &paints, &light);
            }
        }
        match &sound {
            Some(skin) => {
                loud_parts(&mut stage, skin, &tone, &light);
                for p in scene.parts.iter().filter(|p| p.on) {
                    if let Some(c) = lit(&p.name) {
                        solid::outline_only(&mut stage, scene, p, c);
                    }
                }
            }
            None => {
                for p in scene.parts.iter().filter(|p| p.on) {
                    solid::part(&mut stage, scene, p, &paints, &light, lit(&p.name));
                }
            }
        }
        if let (true, Some(s)) = (st.show.mesh, solved) {
            mesh_lines(&mut stage, &s.mesh, &pal);
        }

        if sliced {
            let at = |u: f64, v: f64| seen(pane.point(u, v));
            let ring = [at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)];
            for (k, a) in ring.iter().enumerate() {
                let c = Palette::fade(pal.weak, 0.8);
                solid::pieces(&mut stage, *a, ring[(k + 1) % 4], 1.0, c);
            }
        }

        let painter = ui.painter_at(rect);
        let own = if pal.dark {
            [Color32::from_rgb(30, 35, 48), Color32::from_rgb(11, 12, 16)]
        } else {
            [
                Color32::from_rgb(252, 252, 250),
                Color32::from_rgb(226, 231, 238),
            ]
        };
        backdrop(&painter, rect, &pal, own);
        let mut pieces = self.pieces.take().unwrap_or_else(|| Pieces::new(cam));
        let fog = Fog::new(&pal, cam.distance, 0.4 * cam.distance);
        let up = if above { V3::Z } else { -V3::Z };
        let lit_face = light.shade(Color32::from_gray(238), up, 0.0);
        let tint = if sound.is_some() {
            mix(lit_face, Color32::WHITE, 0.7)
        } else {
            lit_face
        };
        let (faces, slice, tiles) = (&self.faces, &self.slice, st.slice.tiles);
        let level = if above { 0.0 } else { bottom };
        stage.paint(
            &painter,
            &mut pieces,
            (pal.look.sun, fog),
            |pieces, before| {
                if let Some(part) = part_of(&pane, (before, above, level)).filter(|_| sliced) {
                    slice.draw_part(pieces, 24, part);
                    if tiles && before {
                        slice.borders(pieces, Tiles::border_colour(&pal));
                    }
                }
            },
            |painter| {
                faces[usize::from(!above)].show(painter, &cam, scene, level, tint);
                ports(painter, st, above, &paints, (hot, &pal));
            },
        );
        self.pieces = Some(pieces);
        if st.show.names && !pal.look.quiet {
            names(&painter, st, grabbed.or(hot), self.chosen.as_deref(), &pal);
        }
        if let Some(name) = grabbed.or(hot) {
            told(&painter, st, name, &pal);
        }
        self.overlays(&painter, rect, st, &tone, &pal, news);
    }

    /// Choose, drag, turn the view; what the mouse is over.
    fn mouse(&mut self, ui: &Ui, st: &mut Setup, resp: &egui::Response) -> Option<Hit> {
        let at = resp.hover_pos().or(resp.interact_pointer_pos());
        let shift = ui.input(|i| i.modifiers.shift);
        let mine = |b| resp.dragged_by(b) && !shift;
        if resp.drag_started_by(PointerButton::Primary) && !shift {
            let from = ui.input(|i| i.pointer.press_origin()).or(at);
            let found = from.and_then(|p| hit(&st.scene, &st.camera, p));
            self.grab = found.map(|h| {
                let place = |k: &str| st.scene.get(&format!("{}.{k}", h.name)).unwrap_or(0.0);
                let [x, y] = ["x", "y"].map(|k| place(k) as f32 * VIEW);
                Grab {
                    z: h.at.z,
                    off: [x - h.at.x, y - h.at.y],
                    name: h.name,
                }
            });
            if let Some(g) = &self.grab {
                self.choose(st, &g.name.clone());
            }
        }
        if resp.clicked() {
            let found = at.and_then(|p| hit(&st.scene, &st.camera, p));
            match found {
                Some(h) => self.choose(st, &h.name),
                None => self.chosen = None,
            }
        }
        if let Some(g) = &self.grab {
            if !resp.dragged_by(PointerButton::Primary) {
                self.grab = None;
            } else if mine(PointerButton::Primary) {
                let to = at.and_then(|p| Ray::new(&st.camera, p).meets(g.z));
                if let Some(p) = to {
                    let raw = [p.x + g.off[0], p.y + g.off[1]].map(|x| f64::from(x / VIEW));
                    let [x, y] = on_board(&st.scene, raw);
                    st.scene.set(&format!("{}.x", g.name), x);
                    st.scene.set(&format!("{}.y", g.name), y);
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                return None;
            }
        }
        // a double click on a part is no wish for another view
        let over = resp.hover_pos().and_then(|p| hit(&st.scene, &st.camera, p));
        if !(resp.double_clicked() && over.is_some()) && st.camera.interact(resp, ui) {
            ui.ctx().request_repaint();
        }
        if over.is_some() && resp.hovered() && !ui.input(|i| i.pointer.any_down()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        over.filter(|_| !resp.dragged())
    }

    fn choose(&mut self, st: &mut Setup, name: &str) {
        if st.scene.ports.iter().any(|p| p.name == name) {
            st.mic = name.into();
        }
        self.chosen = Some(name.into());
    }

    /// Keep up with the slice that is wanted; true if there is one.
    fn cut(&mut self, ui: &Ui, st: &Setup, pane: &Pane) -> bool {
        let Some(skin) = self.skin.as_ref().filter(|_| st.slice.on) else {
            return false;
        };
        let ctx = ui.ctx();
        self.slice.set(ctx, self.version, pane.patch(), || {
            field(skin)
                .unwrap_or_else(|| lab_ui::tiles::Field::new(|p| vec![Default::default(); p.len()]))
        });
        let view = self.slice.in_space(ui, &st.camera);
        let scale = match st.show.colours {
            Colours::Level => Scale::Decibel {
                top: 1.0,
                range: st.show.range_db,
            },
            Colours::Wave => Scale::Linear { top: 0.5 },
        };
        self.slice.update(ctx, view, scale);
        if Palette::of(ui).look.bare {
            // a picture waits for all of it
            self.slice.finish(PATIENCE);
            self.slice.update(ctx, view, scale);
        }
        true
    }

    fn overlays(
        &self,
        painter: &Painter,
        rect: Rect,
        st: &Setup,
        tone: &Tone,
        pal: &Palette,
        news: &News,
    ) {
        let at = rect.left_top() + vec2(10.0, 8.0);
        let loud = self.skin.is_some() && (st.show.surface || st.slice.on);
        if !pal.look.quiet {
            let side = if loud { 110.0 } else { 20.0 };
            let width = (rect.width() - side).max(120.0);
            let who = match st.sound {
                Sound::One if st.mic.is_empty() => "no microphone".to_owned(),
                Sound::One => format!("{} sends", st.mic),
                Sound::Array => format!(
                    "all {} send, steered to {}°",
                    st.scene.ports.len(),
                    fmt::fixed(st.array.angle.to_degrees(), 1)
                ),
            };
            let line = format!("{who}   ·   λ = {}", fmt::metres(st.wavelength()));
            let font = FontId::proportional(13.0);
            let title = painter.layout(line, font, pal.ink, width);
            let color = if news.strong { pal.mark } else { pal.weak };
            let small = FontId::proportional(12.0);
            let text = painter.layout(news.text.clone(), small, color, width);
            let bar = if news.done.is_some() { 8.0 } else { 0.0 };
            let below = title.size().y + 2.0;
            let size = vec2(
                title.size().x.max(text.size().x).max(170.0),
                below + text.size().y + bar,
            );
            let plate = Rect::from_min_size(at, size).expand2(vec2(6.0, 4.0));
            painter.rect_filled(plate, 4.0, Palette::fade(pal.bg, 0.72));
            painter.galley(at, title, pal.ink);
            let y = below + text.size().y + 4.0;
            painter.galley(at + vec2(0.0, below), text, color);
            if let Some(done) = news.done {
                let whole = Rect::from_min_size(at + vec2(0.0, y), vec2(size.x, 4.0));
                painter.rect_filled(whole, 2.0, Palette::fade(pal.weak, 0.35));
                let part = Rect::from_min_size(whole.min, vec2(size.x * done.clamp(0.0, 1.0), 4.0));
                painter.rect_filled(part, 2.0, pal.mark);
            }
            let hint = if rect.width() > 640.0 {
                "drag a part: move  ·  drag beside: rotate  ·  right-drag: pan  ·  scroll: zoom  ·  double-click: reset"
            } else {
                "drag: move or rotate · right-drag pan · scroll zoom"
            };
            let galley = painter.layout_no_wrap(hint.into(), FontId::proportional(11.0), pal.weak);
            let at = rect.left_bottom() + vec2(10.0, -8.0 - galley.size().y);
            let back = Rect::from_min_size(at, galley.size()).expand2(vec2(6.0, 3.0));
            if rect.height() > 160.0 {
                painter.rect_filled(back, 4.0, Palette::fade(pal.bg, 0.8));
                painter.galley(at, galley, pal.weak);
            }
        }
        let centre = rect.right_bottom() + vec2(-46.0, -46.0);
        gizmo(
            painter,
            &st.camera,
            centre,
            28.0,
            pal.dark,
            pal.gizmo_plate(),
        );
        if loud {
            let bar = bar(st, tone);
            let tall = (rect.height() - 170.0).clamp(50.0, 190.0);
            let place = Rect::from_min_size(
                pos2(rect.right() - 26.0, rect.top() + 34.0),
                vec2(10.0, tall),
            );
            colour_bar(painter, place, &bar, pal.ink, pal.weak);
        }
    }
}

fn bar(st: &Setup, tone: &Tone) -> ColourBar {
    let (title, lo, hi, mid) = match st.show.colours {
        Colours::Level => {
            let lo = format!("−{}", fmt::fixed(st.show.range_db, 0));
            let mid = format!("−{}", fmt::fixed(0.5 * st.show.range_db, 0));
            ("level, dB", lo, "0".to_owned(), mid)
        }
        Colours::Wave => ("pressure", "−".into(), "+".into(), "0".into()),
    };
    ColourBar {
        title: title.into(),
        lo,
        hi,
        mid: Some(mid),
        stops: tone.stops(),
    }
}

/// Parts and the board's narrow sides in the colours of the sound.
fn loud_parts(stage: &mut Stage, skin: &Skin, tone: &Tone, light: &Light) {
    let mesh = &skin.solved.mesh;
    let low = -skin.solved.inputs.scene.thickness();
    let board = |t: usize| {
        let z = mesh.corners(t).map(|p| p[2]);
        let flat = |z: f64, at: f64| (z - at).abs() < 1e-7;
        z.iter().all(|z| flat(*z, 0.0)) || z.iter().all(|z| flat(*z, low))
    };
    for t in 0..mesh.triangles.len() {
        if board(t) {
            continue;
        }
        let q = mesh.corners(t).map(seen);
        let n = V3::from_f64(mesh.normal(t));
        if !stage.faces(q[0], n) {
            continue;
        }
        let shade = light.shade(Color32::from_gray(236), n, 0.05);
        let k = 0.45 + 0.55 * f32::from(shade.g()) / 236.0;
        let own =
            mesh.triangles[t].map(|i| lab_ui::theme::shade(tone.of(skin.nodes[i as usize]), k));
        stage.face(&q, &own);
    }
}

/// Edges of the triangles that one sees.
fn mesh_lines(stage: &mut Stage, mesh: &parts::Mesh, pal: &Palette) {
    let c = Palette::fade(pal.ink, if pal.dark { 0.34 } else { 0.42 });
    for t in 0..mesh.triangles.len() {
        let q = mesh.corners(t).map(seen);
        if !stage.faces(q[0], V3::from_f64(mesh.normal(t))) {
            continue;
        }
        let i = mesh.triangles[t];
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            // each edge once, where both its triangles are in view
            if i[a] < i[b] {
                stage.line(q[a], q[b], 0.8, c);
            }
        }
    }
}

/// The part of the slice beyond or before the face of the board: u0, v0, u1, v1.
fn part_of(pane: &Pane, (before, above, level): (bool, bool, f32)) -> Option<[f64; 4]> {
    if pane.across == Across::Z {
        let at = pane.at as f32 * VIEW;
        let over = if above { at >= level } else { at <= level };
        return (over == before).then_some([0.0, 0.0, 1.0, 1.0]);
    }
    // where it meets the face
    let cut = (f64::from(level / VIEW) - pane.lo[1]) / (pane.hi[1] - pane.lo[1]);
    let cut = cut.clamp(0.0, 1.0);
    let [v0, v1] = if before == above {
        [cut, 1.0]
    } else {
        [0.0, cut]
    };
    (v1 - v0 > 1e-6).then_some([0.0, v0, 1.0, v1])
}

/// Openings of the microphones on the face in view.
fn ports(
    painter: &Painter,
    st: &Setup,
    above: bool,
    paints: &Paints,
    (hot, pal): (Option<&str>, &Palette),
) {
    let ring = |at: V3, r: f32| -> Option<Vec<egui::Pos2>> {
        let spot = |i: usize| {
            let a = i as f32 / 20.0 * std::f32::consts::TAU;
            st.camera
                .project(at + v3(r * a.cos(), r * a.sin(), 0.0))
                .map(|p| p.0)
        };
        (0..20).map(spot).collect()
    };
    for p in st.scene.ports.iter().filter(|p| p.bottom != above) {
        let at = seen(st.scene.place(p).0);
        let r = p.radius as f32 * VIEW;
        let mine = p.name == st.mic || st.sound == Sound::Array;
        let rim = if mine { pal.mark } else { paints.gold };
        let wide = if hot == Some(p.name.as_str()) || p.name == st.mic {
            2.6
        } else {
            2.0
        };
        for (r, c) in [(r + (r * (wide - 1.0)).min(1.2), rim), (r, paints.hole)] {
            if let Some(q) = ring(at, r) {
                painter.add(Drawn::convex_polygon(q, c, Stroke::NONE));
            }
        }
    }
}

/// A text on a small plate.
fn plate(
    painter: &Painter,
    at: egui::Pos2,
    anchor: Align2,
    text: String,
    c: Color32,
    pal: &Palette,
) -> Rect {
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), c);
    let rect = anchor.anchor_size(at, galley.size());
    painter.rect_filled(
        rect.expand2(vec2(4.0, 1.5)),
        3.0,
        Palette::fade(pal.bg, 0.78),
    );
    painter.galley(rect.min, galley, c);
    rect
}

/// Names of the parts, and of the first, the last and the chosen microphone.
fn names(painter: &Painter, st: &Setup, skip: Option<&str>, chosen: Option<&str>, pal: &Palette) {
    let scene = &st.scene;
    let mut taken: Vec<Rect> = Vec::new();
    let mut put = |at: V3, text: &str, c: Color32| {
        let Some((q, _)) = st.camera.project(at) else {
            return;
        };
        let size = vec2(7.0 * text.len() as f32 + 8.0, 16.0);
        let room = Rect::from_center_size(q - vec2(0.0, 12.0), size);
        if taken.iter().any(|r| r.intersects(room)) {
            return;
        }
        taken.push(room);
        plate(
            painter,
            q - vec2(0.0, 5.0),
            Align2::CENTER_BOTTOM,
            text.into(),
            c,
            pal,
        );
    };
    let ink = |name: &str| {
        if chosen == Some(name) {
            pal.mark
        } else {
            pal.ink
        }
    };
    let ports = &scene.ports;
    if let Some(i) = st.chosen().filter(|_| skip != Some(&st.mic)) {
        put(seen(scene.place(&ports[i]).0), &ports[i].name, pal.mark);
    }
    for p in scene
        .parts
        .iter()
        .filter(|p| p.on && !matches!(p.shape, parts::Shape::Board { .. }))
    {
        if skip != Some(p.name.as_str()) {
            let [lo, hi] = solid::heights(scene, p);
            let z = if p.bottom { lo } else { hi };
            put(
                V3 {
                    z,
                    ..seen([p.x, p.y, 0.0])
                },
                &p.name,
                ink(&p.name),
            );
        }
    }
    for p in ports.first().into_iter().chain(ports.last()) {
        if p.name != st.mic && skip != Some(p.name.as_str()) {
            put(seen(scene.place(p).0), &p.name, pal.weak);
        }
    }
}

/// Name and place of what the mouse is over or moves.
fn told(painter: &Painter, st: &Setup, name: &str, pal: &Palette) {
    let scene = &st.scene;
    let part = scene.parts.iter().find(|p| p.name == name);
    let port = scene.ports.iter().find(|p| p.name == name);
    let (at, x, y) = match (part, port) {
        (Some(p), _) => {
            let [lo, hi] = solid::heights(scene, p);
            let z = if p.bottom { lo } else { hi };
            (
                V3 {
                    z,
                    ..seen([p.x, p.y, 0.0])
                },
                p.x,
                p.y,
            )
        }
        (_, Some(p)) => (seen(scene.place(p).0), p.x, p.y),
        _ => return,
    };
    let Some((q, _)) = st.camera.project(at) else {
        return;
    };
    let mm = |x: f64| fmt::fixed(x * 1e3, 1);
    let text = format!("{name}   x {}   y {} mm", mm(x), mm(y));
    plate(
        painter,
        q - vec2(0.0, 9.0),
        Align2::CENTER_BOTTOM,
        text,
        pal.mark,
        pal,
    );
}

/// The part under a name is still there.
pub fn there(scene: &Scene, name: &str) -> bool {
    scene.parts.iter().any(|p| p.name == name) || scene.ports.iter().any(|p| p.name == name)
}
