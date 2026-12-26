//! Views of the array; one file each.

pub mod beam;
pub mod image;
pub mod pulse;
pub mod space;

use egui::Ui;
use lab_ui::settings::{Fields, OneOf};
use lab_ui::Palette;

use crate::setup::{Config, Solved};

/// A finite number.
pub(crate) fn num(s: &str) -> Option<f64> {
    s.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

/// `on` or `off`.
pub(crate) fn on(s: &str) -> Option<bool> {
    match s.trim() {
        "on" | "1" | "true" | "yes" => Some(true),
        "off" | "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Pressure below which a reading is only rounding noise, Pa.
pub(crate) const SILENT: f64 = 1e-12;

/// What a view may read.
pub struct ViewCtx<'a> {
    pub cfg: &'a Config,
    pub solved: &'a Solved,
    /// Geometry, frequency or medium changed.
    pub geometry_gen: u64,
    /// Drive changed; also every scan step.
    pub drive_gen: u64,
    /// Animation seconds.
    pub t: f64,
    pub playing: bool,
    pub scan_phase: f64,
    pub pal: Palette,
    /// A pointer is down: prefer speed.
    pub interacting: bool,
}

/// One way to look at the array.
pub trait View {
    fn title(&self) -> &'static str;

    /// Hover text of the view button.
    fn about(&self) -> &'static str;

    /// One word for its settings.
    fn key(&self) -> &'static str;

    /// List its settings for this array; returns a view as read.
    fn settings(&self, s: &mut Fields, cfg: &Config) -> Box<dyn View>;

    /// Choose now what it would choose when first drawn for this array.
    ///
    /// Before settings come in, and while another view is on show.
    fn settle(&mut self, _cfg: &Config) {}

    /// Carry on with what `old` has worked out, where it still holds.
    fn succeed(&mut self, _old: &mut dyn View) {}

    /// Work out the readout without drawing.
    fn work_out(&mut self, _ctx: &ViewCtx) {}

    /// Change a setting by name, as `--set` does.
    ///
    /// Unknown names and values are ignored.
    fn set(&mut self, _key: &str, _value: &str) {}

    /// Own controls in the left panel.
    fn controls(&mut self, ui: &mut Ui, ctx: &ViewCtx);

    /// Fill the central area.
    fn show(&mut self, ui: &mut Ui, ctx: &ViewCtx);

    /// Extra readout rows.
    fn readout(&self, _ctx: &ViewCtx) -> Vec<(String, String)> {
        Vec::new()
    }

    /// For presets that tune one view.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

pub struct Views {
    list: Vec<Box<dyn View>>,
    pub active: usize,
}

/// Views as read, and which of them the table changes.
pub struct GivenViews {
    list: Vec<(bool, Box<dyn View>)>,
    active: usize,
}

impl Default for Views {
    fn default() -> Self {
        Self {
            list: vec![
                Box::new(beam::BeamView::default()),
                Box::new(space::SpaceView::default()),
                Box::new(pulse::PulseView::default()),
                Box::new(image::ImageView::default()),
            ],
            active: 0,
        }
    }
}

impl Views {
    /// List the settings of every view; returns them as read.
    pub fn settings(&self, s: &mut Fields, cfg: &Config) -> GivenViews {
        let words = [(0, "beam"), (1, "3-d"), (2, "time-domain"), (3, "imaging")];
        let active = s.get("view", self.active, OneOf(&words));
        let mut view = |v: &dyn View| {
            let given = s.has(v.key());
            let new = s.group(v.key(), |s| v.settings(s, cfg));
            (!given || s.is_new(v.key()), new)
        };
        GivenViews {
            list: self.list.iter().map(|v| view(v.as_ref())).collect(),
            active,
        }
    }

    /// Before the array changes: what suits the old one stays.
    pub fn settle(&mut self, cfg: &Config) {
        self.list.iter_mut().for_each(|v| v.settle(cfg));
    }

    /// Views out of sight follow the array too.
    pub fn rest(&mut self, cfg: &Config) {
        let hidden = |(i, v)| (i != self.active).then_some(v);
        let hidden = self.list.iter_mut().enumerate().filter_map(hidden);
        hidden.for_each(|v| v.settle(cfg));
    }

    /// Take over the views the table changes, keep the rest.
    ///
    /// On the same array they go on from where they were.
    pub fn take(&mut self, new: GivenViews, same_array: bool) {
        self.active = new.active;
        for (old, (changed, mut new)) in self.list.iter_mut().zip(new.list) {
            if changed {
                if same_array {
                    new.succeed(old.as_mut());
                }
                *old = new;
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn View> {
        self.list.iter().map(|v| v.as_ref())
    }

    pub fn current(&mut self) -> &mut dyn View {
        self.list[self.active].as_mut()
    }

    /// Activate by title prefix, any case.
    pub fn pick(&mut self, name: &str) {
        let name = name.to_lowercase();
        if let Some(i) = self
            .list
            .iter()
            .position(|v| v.title().to_lowercase().starts_with(&name))
        {
            self.active = i;
        }
    }

    /// Pass a named setting to the active view.
    pub fn set(&mut self, key: &str, value: &str) {
        self.current().set(key, value);
    }

    /// The view of type `T`.
    pub fn find_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.list
            .iter_mut()
            .find_map(|v| v.as_any_mut().downcast_mut::<T>())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::setup::Setup;

    /// The words of a view in a window of this size after a few frames, with their places.
    pub(crate) fn words(
        view: &mut dyn View,
        setup: &mut Setup,
        size: [f32; 2],
    ) -> Vec<(String, egui::Rect)> {
        fn gather(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(t) => {
                    let r = t.visual_bounding_rect();
                    if clip.intersects(r) && !t.galley.text().is_empty() {
                        out.push((t.galley.text().to_owned(), r));
                    }
                }
                egui::Shape::Vec(list) => list.iter().for_each(|s| gather(s, clip, out)),
                _ => {}
            }
        }
        setup.solve();
        let egui = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
        let mut out = Vec::new();
        for i in 0..5 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(i as f64 / 60.0),
                ..Default::default()
            };
            let frame = egui.run_ui(input, |ui| {
                let ctx = ViewCtx {
                    cfg: &setup.cfg,
                    solved: setup.solved(),
                    geometry_gen: setup.geometry_gen,
                    drive_gen: setup.drive_gen,
                    t: setup.clock.t,
                    playing: false,
                    scan_phase: 0.0,
                    pal: Palette::of(ui),
                    interacting: false,
                };
                view.show(ui, &ctx);
            });
            out.clear();
            for s in &frame.shapes {
                gather(&s.shape, s.clip_rect, &mut out);
            }
            frame.drop_without_applying_deltas();
        }
        out
    }

    /// Pairs of words that lie on each other.
    pub(crate) fn collisions(words: &[(String, egui::Rect)]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (i, (a, r)) in words.iter().enumerate() {
            for (b, q) in &words[i + 1..] {
                if r.shrink(0.5).intersects(q.shrink(0.5)) {
                    out.push((a.clone(), b.clone()));
                }
            }
        }
        out
    }

    /// A report asked for in the console must not wait for the next picture.
    #[test]
    fn reports_follow_a_changed_array() {
        fn rows(setup: &mut Setup, view: &mut dyn View) -> Vec<(String, String)> {
            setup.solve();
            let ctx = ViewCtx {
                cfg: &setup.cfg,
                solved: setup.solved(),
                geometry_gen: setup.geometry_gen,
                drive_gen: setup.drive_gen,
                t: 0.0,
                playing: false,
                scan_phase: 0.0,
                pal: Palette::new(false),
                interacting: false,
            };
            view.work_out(&ctx);
            view.readout(&ctx)
        }
        for i in 0..Views::default().list.len() {
            let mut setup = Setup::default();
            let mut old = Views::default().list.swap_remove(i);
            let before = rows(&mut setup, old.as_mut());
            setup.cfg.spec.layout = sonic_core::Layout::Grid { nx: 4, ny: 8 };
            setup.cfg.spec.freq_hz = 50e3;
            let after = rows(&mut setup, old.as_mut());
            assert_ne!(before, after, "view {i}");
            if old.as_any_mut().is::<image::ImageView>() {
                // λ/D = 6.877 mm / 40 mm
                let of = |name: &str| {
                    let row = after.iter().find(|r| r.0.contains(name)).unwrap();
                    let (number, unit) = row.1.split_once(' ').unwrap();
                    (number.parse::<f64>().unwrap(), unit.to_owned())
                };
                let ((width, a), (range, b)) = (of("λR/D"), of("Point at"));
                assert_eq!(a, b);
                assert!((width / range - 0.1719).abs() < 1e-3, "{width} at {range}");
            } else {
                let mut fresh = Views::default().list.swap_remove(i);
                assert_eq!(after, rows(&mut setup, fresh.as_mut()), "view {i}");
            }
        }
    }
}
