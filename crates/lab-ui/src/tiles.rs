//! A complex field on a rectangle in space, computed finely only where much happens.
//!
//! The rectangle is a tree of tiles with 9 × 9 samples each. A tile splits while its polynomial
//! misses fresh samples by more than one step of the colour scale, the most visible error first,
//! until the samples are as dense as the screen. Threads do this; [`Tiles::update`] and
//! [`Tiles::paint`] never wait. The samples are phasors, so a moving wave needs no new ones.
//!
//! ```no_run
//! # use lab_ui::tiles::*; use num_complex::Complex64;
//! # fn show(ui: &egui::Ui, tiles: &mut Tiles, scene: &mut lab_ui::scene3d::Scene, solution: u64,
//! #   lut: &[egui::Color32], phase: f64) {
//! let patch = Patch { origin: [-0.1, -0.1, 0.0], across: [0.2, 0.0, 0.0], up: [0.0, 0.2, 0.0] };
//! tiles.set(ui.ctx(), solution, patch, || {
//!     Field::new(|p| p.iter().map(|_| Complex64::new(1.0, 0.0)).collect()).wavelength(8.6e-3)
//! });
//! tiles.update(ui.ctx(), tiles.in_space(ui, scene.camera()), Scale::Linear { top: 1.0 });
//! tiles.paint(ui.ctx(), &Tone::Wave { lut, top: 1.0, phase });
//! tiles.draw_part(scene, 18, [0.0, 0.0, 1.0, 1.0]);
//! # }
//! ```

mod canvas;
mod cheb;
mod work;

use egui::Color32;
use num_complex::Complex64 as C64;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::scene3d::{Camera, Scene, V3};
use crate::{fmt, Palette};
use canvas::Canvas;
pub use canvas::Tone;
use cheb::{cheb, value, P};
use work::{along, facing, slot, Carrier, Cover, Inside, Key, Shared, Sheet, Tree, Work};
pub use work::{Counts, Field, Patch, Scale, View};

/// An old picture is faded after this time.
const PATIENCE: Duration = Duration::from_millis(150);

/// One slice of a field.
pub struct Tiles {
    name: String,
    shared: Arc<Shared>,
    threads: usize,
    asked: Option<(u64, Patch)>,
    /// Since when a new picture is awaited.
    since: Option<Instant>,
    /// Requests dropped before they gave a picture.
    dropped: usize,
    /// Next request, once the first picture of the present one is there.
    next: Option<(Patch, Field)>,
    show: Option<Shown>,
    canvas: Canvas,
}

/// The tree on show.
struct Shown {
    epoch: u64,
    patch: Patch,
    tree: Tree,
    inside: Option<Arc<Inside>>,
    carrier: Option<Carrier>,
    /// Values with the edges of larger neighbours: no seams.
    joined: HashMap<Key, Vec<Sheet>>,
    limit: Scale,
}

impl Default for Tiles {
    fn default() -> Self {
        Self::new("tiles")
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

impl Tiles {
    /// `name`: of the texture.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            shared: Arc::default(),
            threads: 0,
            asked: None,
            since: None,
            dropped: 0,
            next: None,
            show: None,
            canvas: Canvas::default(),
        }
    }

    /// The field and the rectangle; costs nothing while `key` and `patch` stay the same.
    ///
    /// `key` must change with the field. The old picture stays until the new one is there.
    pub fn set(
        &mut self,
        ctx: &egui::Context,
        key: u64,
        patch: Patch,
        field: impl FnOnce() -> Field,
    ) {
        if self.asked == Some((key, patch)) {
            return;
        }
        self.asked = Some((key, patch));
        let field = field();
        let w = self.shared.lock();
        // someone drags: let every second request give a first picture
        let hurry = w.busy() && w.waiting > 0 && self.dropped > 0;
        if hurry {
            self.next = Some((patch, field));
            return;
        }
        self.dropped = usize::from(w.waiting > 0);
        drop(w);
        self.next = None;
        self.start(ctx, patch, field);
    }

    fn start(&mut self, ctx: &egui::Context, patch: Patch, field: Field) {
        self.since.get_or_insert_with(Instant::now);
        let threads = field.threads.max(1);
        self.shared.lock().start(ctx, patch, field);
        while self.threads < threads {
            let (shared, me) = (self.shared.clone(), self.threads);
            let named = std::thread::Builder::new().name(format!("tiles {me}"));
            if named.spawn(move || shared.run(me)).is_err() {
                break;
            }
            self.threads += 1;
        }
        self.shared.wake();
    }

    /// Forget the field and the picture; work stops.
    pub fn clear(&mut self) {
        self.shared.lock().forget();
        (self.asked, self.next, self.since) = (None, None, None);
        self.show = None;
        self.canvas = Canvas::default();
    }

    /// View for [`Tiles::update`] in a 3-D scene.
    pub fn in_space(&self, ui: &egui::Ui, cam: &Camera) -> View {
        View {
            lens: cam.lens(),
            clip: cam.viewport().intersect(ui.clip_rect()),
            dense: density(ui),
        }
    }

    /// Take what the threads have finished; tell them what is seen now.
    pub fn update(&mut self, ctx: &egui::Context, view: View, scale: Scale) {
        profiling::scope!("tiles: choose");
        let mut w = self.shared.lock();
        w.look(view, scale);
        let news = std::mem::take(&mut w.news);
        let (mut changed, mut next) = (Vec::new(), None);
        if let Some(s) = self.show.as_mut().filter(|s| s.epoch == w.epoch) {
            changed = s.grow(&news, &w.tree);
        } else if let Some(new) = Shown::of(&w, scale) {
            changed.extend(new.tree.leaves());
            self.show = Some(new);
            self.canvas.stale();
            (self.since, self.dropped) = (None, 0);
            next = self.next.take();
        }
        let busy = w.busy();
        drop(w);
        if let Some((patch, field)) = next {
            self.start(ctx, patch, field);
        }
        if busy {
            // the view may have put new tiles on the list
            self.shared.wake();
            ctx.request_repaint_after(Duration::from_millis(8));
        }
        let Some(s) = &mut self.show else {
            return;
        };
        s.limit = scale;
        let whole = self.canvas.fit(&view, &s.patch, most_side(ctx));
        let mut dirty = s.join(changed);
        if whole {
            dirty = s.tree.leaves().collect();
        }
        for k in dirty {
            s.draw(k, &mut self.canvas);
        }
    }

    /// Wait until nothing is left to compute, for pictures and tests.
    ///
    /// True if finished within `limit`. Call [`Tiles::update`] before and after.
    pub fn finish(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        while self.shared.lock().busy() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            self.shared.wait(left.min(Duration::from_millis(20)));
        }
        true
    }

    /// Bring the texture to this phase; nothing happens if it is there already.
    pub fn paint(&mut self, ctx: &egui::Context, tone: &Tone) {
        if self.show.is_some() {
            self.canvas.paint(ctx, &self.name, tone);
        }
    }

    /// Put the part u0, v0, u1, v1 into a scene; `cells` a side bend it in perspective.
    ///
    /// Planes that cross are cut along the lines where they meet. A picture of an earlier field or
    /// place is faded once one would miss the new one.
    pub fn draw_part(&self, scene: &mut Scene, cells: usize, part: [f64; 4]) {
        let (Some(s), Some(tex)) = (&self.show, self.canvas.texture()) else {
            return;
        };
        let Some((r, uv)) = self.canvas.part(part) else {
            return;
        };
        let corner = |u: f64, v: f64| V3::from_f64(s.patch.at(u, v));
        let p = [
            corner(r[0], r[1]),
            corner(r[2], r[1]),
            corner(r[2], r[3]),
            corner(r[0], r[3]),
        ];
        let old = self.since.is_some_and(|t| t.elapsed() > PATIENCE);
        let tint = Color32::from_white_alpha(if old { 120 } else { 255 });
        scene.textured_part(tex, p, uv, tint, cells);
    }

    /// The texture, for drawing it some other way; see [`Tiles::texture_place`].
    pub fn texture(&self) -> Option<egui::TextureId> {
        self.show.as_ref()?;
        self.canvas.texture()
    }

    /// Where u, v lies in the texture. Beyond 0…1 is out of sight.
    pub fn texture_place(&self, u: f32, v: f32) -> [f32; 2] {
        self.canvas.place(u, v)
    }

    /// Width and height of the texture.
    pub fn texture_size(&self) -> [usize; 2] {
        self.canvas.size()
    }

    /// Borders of the tiles in a scene: where the detail went.
    pub fn borders(&self, scene: &mut Scene, color: Color32) {
        let Some(s) = &self.show else {
            return;
        };
        let at = |(u, v)| V3::from_f64(s.patch.at(u, v));
        s.edges(|a, b| scene.line(at(a), at(b), 1.0, color));
    }

    /// The field at u, v from the tiles on show; none inside bodies or without a picture.
    pub fn probe(&self, u: f64, v: f64) -> Option<C64> {
        self.show.as_ref()?.probe(u, v)
    }

    pub fn counts(&self) -> Counts {
        let w = self.shared.lock();
        Counts {
            points: w.points,
            tiles: self.show.as_ref().map_or(0, |s| s.tree.leaves().count()),
            busy: w.busy(),
            old: self.show.is_some() && self.since.is_some(),
        }
    }

    /// One line for the person, such as "3,120 points in 84 tiles".
    pub fn words(&self) -> String {
        let c = self.counts();
        let end = if c.busy { ", still refining" } else { "" };
        format!(
            "{} points in {} tiles{end}",
            fmt::thousands(c.points),
            fmt::thousands(c.tiles)
        )
    }

    /// Quiet colour for the borders.
    pub fn border_colour(pal: &Palette) -> Color32 {
        Palette::fade(pal.ink, if pal.dark { 0.28 } else { 0.35 })
    }
}

/// Picture elements per point: those of the screen, or of the picture being made.
fn density(ui: &egui::Ui) -> f32 {
    // pictures are drawn larger and averaged; more than two a point is only for them
    let detail = crate::RenderStyle::of(ui.ctx()).detail;
    ui.pixels_per_point().min(2.0).max(detail)
}

fn most_side(ctx: &egui::Context) -> usize {
    ctx.input(|i| i.max_texture_side).min(4096)
}

impl Shown {
    /// The first picture, once all of its tiles are there.
    fn of(w: &Work, limit: Scale) -> Option<Self> {
        let (field, patch) = w.first_picture()?;
        Some(Self {
            epoch: w.epoch,
            patch: *patch,
            inside: field.inside.clone(),
            carrier: field.carrier(),
            tree: w.tree.clone(),
            joined: HashMap::new(),
            limit,
        })
    }

    /// Take over the children of the tiles `news`; the tiles whose edges may be new.
    fn grow(&mut self, news: &[Key], from: &Tree) -> Vec<Key> {
        for parent in news {
            for k in parent.children() {
                if let Some(t) = from.tiles.get(&k) {
                    self.tree.tiles.insert(k, t.clone());
                }
            }
            self.tree.split.insert(*parent);
            self.joined.remove(parent);
        }
        let mut changed = Vec::new();
        for parent in news {
            changed.extend(parent.children());
            self.tree.finer_around(*parent, &mut changed);
        }
        changed
    }

    /// Values of a tile, its edges taken from larger neighbours.
    ///
    /// A polynomial of degree 8 on half an edge is the same polynomial: the fit is exact.
    fn fitted(&self, k: Key) -> Option<Vec<Sheet>> {
        let tile = self.tree.tiles.get(&k)?;
        let mut sheets = tile.sheets.clone();
        let mut big: Vec<(Key, usize)> = (0..4)
            .filter_map(|side| Some((self.tree.coarser(k, side)?, side)))
            .collect();
        // at a corner the largest decides
        big.sort_by_key(|(b, _)| std::cmp::Reverse(b.level));
        for (b, side) in big {
            let (Some(theirs), Some(other)) = (self.joined.get(&b), self.tree.tiles.get(&b)) else {
                continue;
            };
            // my near side meets its far side
            let far = side % 2 == 1;
            let along = along(k, b, side);
            for sheet in &mut sheets {
                let known = |n: usize| sheet.known >> slot(side, n, far) & 1 == 1;
                // the neighbour's sheet on this side of the bodies
                let Some(n) = (0..P).find(|n| known(*n)) else {
                    continue;
                };
                let [u, v] = facing(side, along[n]);
                let Some(his) = theirs.get(other.side(u, v)) else {
                    continue;
                };
                let new = along.map(|t| his.on_edge(side, t));
                // a true jump, or a neighbour far from done, stays apart
                let fits = (0..P).filter(|n| known(*n)).all(|n| {
                    let old = sheet.v[slot(side, n, far)];
                    (new[n] - old).norm() <= 4.0 * self.limit.step(old.norm())
                });
                if fits {
                    for (n, c) in new.into_iter().enumerate() {
                        sheet.v[slot(side, n, far)] = c;
                    }
                }
            }
        }
        Some(sheets)
    }

    /// Fit edges after a change; the tiles to draw again.
    fn join(&mut self, changed: Vec<Key>) -> Vec<Key> {
        // larger tiles first: smaller ones follow them
        let mut open: BTreeSet<Key> = changed.into_iter().filter(|k| self.tree.leaf(*k)).collect();
        let mut dirty = Vec::new();
        while let Some(k) = open.pop_first() {
            let Some(v) = self.fitted(k) else {
                continue;
            };
            if self.joined.get(&k) == Some(&v) {
                continue;
            }
            self.joined.insert(k, v);
            dirty.push(k);
            let mut more = Vec::new();
            self.tree.finer_around(k, &mut more);
            open.extend(more);
        }
        dirty
    }

    fn draw(&self, k: Key, canvas: &mut Canvas) {
        let (Some(tile), Some(sheets)) = (self.tree.tiles.get(&k), self.joined.get(&k)) else {
            return;
        };
        let span = k.span(self.tree.first);
        for (n, sheet) in sheets.iter().enumerate() {
            // the first everywhere, the others over it
            let on = (n > 0).then_some(|u: f64, v: f64| tile.side(u, v) == n);
            canvas.tile(span, &sheet.v, on);
        }
        if let Some(c) = &self.carrier {
            canvas.modulate(span, &self.patch, c);
        }
        match (tile.cover, &self.inside) {
            (Cover::Free, _) => canvas.clear_mask(span),
            (Cover::Hidden, _) => canvas.hide(span),
            (Cover::Cut, Some(f)) => {
                let patch = &self.patch;
                canvas.cut(span, |u, v| f(patch.at(u, v)));
            }
            (Cover::Cut, None) => {
                canvas.cut_by_points(span, sheets.first().map_or(0, |s| s.known));
            }
        }
    }

    fn edges(&self, mut line: impl FnMut((f64, f64), (f64, f64))) {
        for k in self.tree.leaves() {
            let [a, b, c, d] = k.span(self.tree.first);
            line((a, b), (c, b));
            line((a, b), (a, d));
            // the far sides of the rectangle
            if c > 1.0 - 1e-9 {
                line((c, b), (c, d));
            }
            if d > 1.0 - 1e-9 {
                line((a, d), (c, d));
            }
        }
    }

    fn probe(&self, u: f64, v: f64) -> Option<C64> {
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        if self.inside.as_ref().is_some_and(|f| f(self.patch.at(u, v))) {
            return None;
        }
        let at = |x: f64, n: f64| ((x * n) as u32).min(n as u32 - 1);
        let mut k = Key {
            level: 0,
            i: at(u, self.tree.first[0] as f64),
            j: at(v, self.tree.first[1] as f64),
        };
        while self.tree.split.contains(&k) {
            let [a, b, c, d] = k.span(self.tree.first);
            let right = usize::from(u >= 0.5 * (a + c));
            let high = usize::from(v >= 0.5 * (b + d));
            k = k.children()[right + 2 * high];
        }
        let tile = self.tree.tiles.get(&k)?;
        let [a, b, c, d] = k.span(self.tree.first);
        let (s, t) = ((u - a) / (c - a), (v - b) / (d - b));
        if tile.cover == Cover::Hidden {
            return None;
        }
        if tile.cover == Cover::Cut && self.inside.is_none() {
            // the nearest sample decides
            let near = |x: f64| {
                let far = |n: &usize| (cheb().t[*n] - x).abs();
                (0..P).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
            };
            if tile.sheets.first()?.known >> (near(t) * P + near(s)) & 1 == 0 {
                return None;
            }
        }
        let sheet = self.joined.get(&k)?.get(tile.side(s, t))?;
        let turn = self.carrier.map(|c| c.at(self.patch.at(u, v)));
        Some(value(&sheet.v, s, t) * turn.unwrap_or(C64::new(1.0, 0.0)))
    }
}

#[cfg(test)]
mod tests;
