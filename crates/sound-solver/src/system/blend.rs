//! Solved sources that sound together, such as a steered array: one pass for all of them.

use super::{Surface, System, ZERO};
use crate::emit::{self, Sheet};
use crate::{card, Stop, C64};
use parts::{norm, V3};

/// A weighted sum of solved sources, ready for any number of points.
pub struct Blend(Sheet);

impl System {
    /// `None` without sources, or if one is not of this shape.
    pub fn blend(&self, mix: &[(C64, &Surface)]) -> Option<Blend> {
        if mix.is_empty() {
            return None;
        }
        let mut known = Vec::with_capacity(mix.len());
        let mut corners = vec![([ZERO; 3], [ZERO; 3]); self.mesh.triangles.len()];
        for (w, on) in mix {
            let (own, rest) = self.parted(on)?;
            for (sum, one) in corners.iter_mut().zip(&rest) {
                for i in 0..3 {
                    sum.0[i] += w * one.0[i];
                    sum.1[i] += w * one.1[i];
                }
            }
            known.push((*w, own));
        }
        Some(Blend(Sheet::new(&self.shape, known, corners)))
    }

    /// Total pressure in the air at `points`, 0 inside a body, on the calling thread. Many points
    /// go to the card if the matrix did.
    pub fn field_of(&self, on: &Blend, points: &[V3]) -> Vec<C64> {
        let (sheet, k) = (&on.0, self.wavenumber());
        let whole = |rest: Option<C64>, x: V3| match rest {
            Some(p) => p + sheet.known(x),
            None => ZERO,
        };
        let count = points.len().saturating_mul(self.shape.panels.len());
        // farther away the phase loses digits in single precision
        let close = points.iter().all(|&x| k * norm(x) < 2000.0);
        if self.on_card() && count > card::WAVES_FROM && close {
            let patches = emit::patches(&self.shape, sheet);
            let far = card::waves(&self.options, k, &patches, points, &Stop::default());
            if let Ok(far) = far {
                let one = |(&x, far)| whole(emit::complete(&self.shape, sheet, k, x, far), x);
                return points.iter().zip(far).map(one).collect();
            }
        }
        let one = |&x: &V3| whole(emit::at(&self.shape, sheet, k, x), x);
        points.iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Air, Options, Source};
    use parts::{Detail, Scene};
    use std::sync::Arc;

    /// The field of a sum is the sum of the fields.
    #[test]
    fn a_blend_is_the_weighted_sum() {
        let mut scene = Scene::bat16();
        scene.parts.truncate(2);
        // the sources below are points; the row of ports would hang over the small board
        scene.ports.clear();
        for (name, v) in [
            ("board.width", 0.05),
            ("board.depth", 0.04),
            ("board.corner", 0.0),
            ("c1.x", -0.01),
            ("c1.y", 0.0),
        ] {
            assert!(scene.set(name, v));
        }
        let mesh = Arc::new(parts::mesh(&scene, &Detail::even(5e-3)).unwrap());
        let (air, options, go) = (Air::default(), Options::default(), Stop::default());
        let s = System::build(mesh, air, 20e3, &options, &|_| {}, &go).unwrap();
        let point = |x: f64| Source::Point {
            at: [x, 0.012, 0.0],
            flow: C64::new(1e-6, 0.0),
        };
        let on = s.solve(&[point(0.0), point(0.008)], &go).unwrap();
        let w = [C64::new(0.3, -0.8), C64::new(-1.1, 0.2)];
        let blend = s.blend(&[(w[0], &on[0]), (w[1], &on[1])]).unwrap();
        let at = [
            [0.0, 0.0, 0.03],
            [0.02, 0.01, 0.004],
            [-0.01, 0.0, 0.01],
            [0.0, 0.03, -0.02],
        ];
        let (a, b) = (s.field(&on[0], &at), s.field(&on[1], &at));
        for (i, p) in s.field_of(&blend, &at).into_iter().enumerate() {
            let want = w[0] * a[i] + w[1] * b[i];
            assert!(
                (p - want).norm() <= 2e-5 * (want.norm() + 1e-3),
                "{i}: {p} {want}"
            );
        }
        assert!(s.blend(&[]).is_none());
    }
}
