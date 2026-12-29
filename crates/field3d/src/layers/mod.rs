//! Visual layers drawn inside the box.
//!
//! One file per layer; register in [`Layers::default`].

pub mod flow;
pub mod glyphs;
pub mod lines;
pub mod probe;
pub mod shells;
pub mod slices;
pub mod swing;

use egui::Ui;
use lab_ui::scene3d::{Camera, ColourBar, Scene};
use lab_ui::settings::{save, Fields, Flag};
use lab_ui::Palette;
use std::any::Any;
use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use crate::source::FieldSource;
use crate::vec3::P3;

/// Offset of a plane or probe, in the largest box.
const OFFSET_WL: RangeInclusive<f64> = -24.0..=24.0;

/// Everything a layer may read.
pub struct LayerCtx {
    pub source: Rc<FieldSource>,
    /// Changes whenever the field may.
    pub generation: u64,
    /// Box half size, wavelengths; its centre is the origin.
    pub half: f64,
    /// Free-space wavelength, metres.
    pub wavelength_m: f64,
    pub pal: Palette,
    pub camera: Camera,
    /// Emitter centre, wavelengths.
    pub emitter: P3,
    /// Largest emitter dimension D, wavelengths.
    pub size_wl: f64,
    /// Main beam direction.
    pub beam: P3,
    /// A pointer is down: prefer speed.
    pub interacting: bool,
    /// Element sums left this frame.
    pub budget: Cell<usize>,
}

impl LayerCtx {
    /// Element sums per frame, all layers.
    ///
    /// One point costs one per element.
    pub const BUDGET: usize = 200_000;

    fn cost(&self) -> usize {
        self.source.elements.len().max(1)
    }

    /// Field points a whole frame affords.
    pub fn points_per_frame(&self) -> usize {
        Self::BUDGET / self.cost()
    }

    /// Field points still affordable now.
    ///
    /// Heavy work above this waits.
    pub fn points_left(&self) -> usize {
        self.budget.get() / self.cost()
    }

    /// Book `points` field evaluations.
    pub fn spend(&self, points: usize) {
        let left = self.budget.get().saturating_sub(points * self.cost());
        self.budget.set(left);
    }
}

/// Names and values of a readout.
pub(crate) type Rows = Vec<(&'static str, String)>;

/// One visual of the field.
///
/// Time `t` in periods: ωt = 2πt.
trait Layer: Any {
    fn name(&self) -> &'static str;

    /// One word for its settings.
    fn key(&self) -> &'static str;

    /// List its settings; returns a layer as read.
    fn settings(&self, s: &mut Fields) -> Box<dyn Layer>;

    /// Own controls; true means rebuild.
    fn controls(&mut self, ui: &mut Ui, ctx: &LayerCtx) -> bool;

    /// Recompute caches after input changes.
    fn rebuild(&mut self, ctx: &LayerCtx);

    /// Per-frame work needing egui, e.g. textures.
    fn frame(&mut self, _ui: &Ui, _ctx: &LayerCtx, _t: f64) {}

    fn draw(&self, scene: &mut Scene, ctx: &LayerCtx, t: f64);

    /// Flat drawing on top of the scene.
    fn overlay(&self, _painter: &egui::Painter, _ctx: &LayerCtx) {}

    fn colour_bar(&self) -> Option<ColourBar> {
        None
    }

    /// Extra readout rows.
    fn readout(&self, ctx: &LayerCtx) -> Rows;

    /// Short caption for the view title.
    fn caption(&self) -> Option<String>;
}

/// A layer and its switch.
pub struct Slot {
    layer: Box<dyn Layer>,
    on: bool,
    /// Generation of the last rebuild; `None` if stale.
    built: Option<u64>,
}

impl Slot {
    fn new(layer: Box<dyn Layer>, on: bool) -> Self {
        let built = None;
        Self { layer, on, built }
    }

    pub fn name(&self) -> &'static str {
        self.layer.name()
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.on = on;
    }

    fn settings(&self, s: &mut Fields) -> Self {
        let on = s.get("on", self.on, Flag);
        Self::new(self.layer.settings(s), on)
    }
}

/// All layers, in drawing order.
pub struct Layers {
    slots: Vec<Slot>,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            slots: vec![
                Slot::new(Box::new(slices::Slices::default()), true),
                Slot::new(Box::new(swing::Swing::default()), false),
                Slot::new(Box::new(glyphs::Glyphs::default()), false),
                Slot::new(Box::new(lines::Lines::default()), false),
                Slot::new(Box::new(flow::Flow::default()), false),
                Slot::new(Box::new(shells::Shells::default()), false),
                Slot::new(Box::new(probe::Probe::default()), false),
            ],
        }
    }
}

impl Layers {
    /// A group of settings per layer.
    pub(crate) fn settings(&self, s: &mut Fields) -> Self {
        let read = |slot: &Slot| s.group(slot.layer.key(), |s| slot.settings(s));
        Self {
            slots: self.slots.iter().map(read).collect(),
        }
    }

    /// Take the layers whose settings differ, keep the rest.
    pub(crate) fn take(&mut self, new: Self) {
        for (old, new) in self.slots.iter_mut().zip(new.slots) {
            let table = |slot: &Slot| save("", |s| slot.settings(s));
            if table(old) != table(&new) {
                *old = new;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn get(&self, i: usize) -> &Slot {
        &self.slots[i]
    }

    pub fn get_mut(&mut self, i: usize) -> &mut Slot {
        &mut self.slots[i]
    }

    /// Layer of type `T`, marked stale.
    pub(crate) fn find_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.slots.iter_mut().find_map(|s| {
            let layer: &mut dyn Any = s.layer.as_mut();
            let found = layer.downcast_mut()?;
            s.built = None;
            Some(found)
        })
    }

    /// The probe, if it is on.
    pub(crate) fn probe(&self) -> Option<&probe::Probe> {
        self.enabled().find_map(|l| {
            let layer: &dyn Any = l;
            layer.downcast_ref()
        })
    }

    /// Every layer's checkbox and controls.
    pub(crate) fn ui(&mut self, ui: &mut Ui, ctx: &LayerCtx) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            ui.checkbox(&mut slot.on, slot.layer.name());
            if slot.on {
                ui.indent(("field3d_layer", i), |ui| {
                    if slot.layer.controls(ui, ctx) {
                        slot.built = None;
                    }
                });
            }
        }
    }

    /// Rebuild stale layers, run frame hooks.
    pub(crate) fn update(&mut self, ui: &Ui, ctx: &LayerCtx, t: f64) {
        for s in self.slots.iter_mut().filter(|s| s.on) {
            if s.built != Some(ctx.generation) {
                s.layer.rebuild(ctx);
                s.built = Some(ctx.generation);
            }
            s.layer.frame(ui, ctx, t);
        }
    }

    /// Rebuild for the readout alone; the next frame does it again.
    pub(crate) fn work_out(&mut self, ctx: &LayerCtx) {
        for s in self.slots.iter_mut().filter(|s| s.on) {
            if s.built != Some(ctx.generation) {
                s.layer.rebuild(ctx);
                s.built = None;
            }
        }
    }

    pub(crate) fn draw(&self, scene: &mut Scene, ctx: &LayerCtx, t: f64) {
        for l in self.enabled() {
            l.draw(scene, ctx, t);
        }
    }

    pub(crate) fn overlay(&self, painter: &egui::Painter, ctx: &LayerCtx) {
        for l in self.enabled() {
            l.overlay(painter, ctx);
        }
    }

    /// Colour bars of the enabled layers.
    pub(crate) fn colour_bars(&self) -> Vec<ColourBar> {
        self.enabled().filter_map(|l| l.colour_bar()).collect()
    }

    pub(crate) fn captions(&self) -> Vec<String> {
        self.enabled().filter_map(|l| l.caption()).collect()
    }

    pub(crate) fn readout(&self, ctx: &LayerCtx) -> Rows {
        self.enabled().flat_map(|l| l.readout(ctx)).collect()
    }

    fn enabled(&self) -> impl Iterator<Item = &(dyn Layer + 'static)> {
        let on = self.slots.iter().filter(|s| s.on);
        on.map(|s| s.layer.as_ref())
    }
}

/// What the layers see of this antenna, upright in the middle of a box.
#[cfg(test)]
fn ctx_for(antenna: rf_core::Antenna, half: f64) -> LayerCtx {
    let mut st = crate::FieldState {
        antenna,
        half,
        ..Default::default()
    };
    st.ctx(Palette::new(true), false)
}
