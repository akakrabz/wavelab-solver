//! Sizes that hold in a window of any size.

use egui::{Rect, Vec2};

/// `x` from `least` to `most`; `most` wins where there is no room for `least`.
///
/// `f32::clamp` panics there.
pub fn fit(x: f32, least: f32, most: f32) -> f32 {
    x.max(least).min(most)
}

/// The rectangle, a point wide and high at least.
///
/// Margins can use up a small view, and a plot divides by its size.
pub fn solid(r: Rect) -> Rect {
    Rect::from_min_max(r.min, r.max.max(r.min + Vec2::splat(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn crossed_limits_are_no_panic() {
        assert_eq!(fit(5.0, 1.0, 9.0), 5.0);
        assert_eq!(fit(0.0, 1.0, 9.0), 1.0);
        assert_eq!(fit(10.0, 1.0, 9.0), 9.0);
        assert_eq!(fit(200.0, 120.0, 56.0), 56.0);
        assert_eq!(fit(0.0, 24.0, -66.0), -66.0);
    }

    #[test]
    fn rectangles_keep_a_size() {
        let r = Rect::from_min_size(pos2(3.0, 4.0), vec2(50.0, 20.0));
        assert_eq!(solid(r), r);
        for r in [r.shrink(12.0), r.shrink(400.0)] {
            let s = solid(r).size();
            assert!(s.x >= 1.0 && s.y >= 1.0, "{r:?}");
        }
        assert_eq!(solid(r.shrink(12.0)).size(), vec2(26.0, 1.0));
    }
}
