//! Pan/zoom state and Γ ↔ screen map.

use egui::{pos2, Pos2, Rect, Vec2};
use rf_core::C64;

use crate::state::SmithState;

pub const MIN_ZOOM: f32 = 0.4;
pub const MAX_ZOOM: f32 = 400.0;

/// Room around the unit circle, with scales on the rim and without.
const RIM_MARGIN: f32 = 92.0;
const PLAIN_MARGIN: f32 = 18.0;

/// Which part of the Γ plane shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Γ at the middle of the widget.
    pub center: C64,
    /// 1 fits the unit circle.
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: C64::new(0.0, 0.0),
            zoom: 1.0,
        }
    }
}

impl View {
    /// Zoom, keeping the Γ under `pos` fixed.
    pub fn zoom_about(&mut self, tf: &Transform, pos: Pos2, factor: f32) {
        let g = tf.to_gamma(pos);
        let new_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let k = (self.zoom / new_zoom) as f64;
        self.center = g - (g - self.center) * k;
        self.zoom = new_zoom;
    }

    /// Shift by a screen-space drag.
    pub fn pan(&mut self, tf: &Transform, delta: Vec2) {
        let s = tf.scale as f64;
        self.center -= C64::new(delta.x as f64 / s, -(delta.y as f64) / s);
    }
}

/// Per-frame Γ ↔ screen transform.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    /// Screen position of Γ = 0.
    pub origin: Pos2,
    /// Pixels per unit of Γ.
    pub scale: f32,
    pub rect: Rect,
    /// The rim scales are on, and there is room for them.
    pub rim: bool,
}

impl Transform {
    pub fn new(rect: Rect, st: &SmithState) -> Self {
        let (view, side) = (&st.view, rect.width().min(rect.height()));
        let rim = st.opts.rim && side >= 430.0;
        let margin = if rim { RIM_MARGIN } else { PLAIN_MARGIN };
        let base = (side * 0.5 - margin).max(24.0);
        let scale = base * view.zoom;
        let c = rect.center();
        let origin = pos2(
            c.x - (view.center.re * scale as f64) as f32,
            c.y + (view.center.im * scale as f64) as f32,
        );
        Self {
            origin,
            scale,
            rect,
            rim,
        }
    }

    pub fn to_screen(self, g: C64) -> Pos2 {
        pos2(
            self.origin.x + (g.re * self.scale as f64) as f32,
            self.origin.y - (g.im * self.scale as f64) as f32,
        )
    }

    pub fn to_gamma(self, p: Pos2) -> C64 {
        C64::new(
            ((p.x - self.origin.x) / self.scale) as f64,
            (-(p.y - self.origin.y) / self.scale) as f64,
        )
    }

    /// Visible Γ rectangle as (min, max).
    pub fn window(self) -> (C64, C64) {
        let corners = [self.rect.left_bottom(), self.rect.right_top()];
        corners.map(|p| self.to_gamma(p)).into()
    }
}
