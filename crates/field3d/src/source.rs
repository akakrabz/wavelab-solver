//! The field behind the tab: closed forms from `rf_core::nearfield`.

use rf_core::{Antenna, CVec3, Element, Emitter, NearField, Sources, C0, C64, ETA0};
use std::f64::consts::TAU;

use crate::model::{place, ElementGeom, Pose};
use crate::vec3::{dot, step, P3};

/// Everything that radiates into the box.
///
/// Points in wavelengths, `e^{jωt}` phasors.
/// Far `|E|·r` equals the Antennas-tab pattern.
pub struct FieldSource {
    antenna: Antenna,
    placed: Pose,
    /// Radiators, for drawing.
    pub elements: Vec<ElementGeom>,
    /// Unit vector along every wire.
    pub axis: P3,
    field: NearField,
    waves: Sources,
    pose: rf_core::Pose,
    /// Unit vector along the array, local.
    along: P3,
}

impl FieldSource {
    pub fn new(ant: &Antenna, pose: &Pose) -> Self {
        // λ = 1 m: metres are wavelengths
        let short_len_wl = 0.01;
        let amps = match ant.element {
            // far |E|·r = 1 broadside
            Element::Hertzian => 2.0 / (ETA0 * short_len_wl),
            // far |E|·r = F(θ)
            _ => TAU / ETA0,
        };
        let frame = pose.frame();
        Self {
            antenna: *ant,
            placed: *pose,
            elements: place(ant, pose),
            axis: pose.dir([0.0, 0.0, 1.0]),
            field: NearField::new(&Emitter {
                antenna: *ant,
                current: C64::new(amps, 0.0),
                short_len_wl,
                freq_hz: C0,
                pose: frame,
            }),
            waves: ant.sources(),
            pose: frame,
            along: ant.array.axis.along(1.0),
        }
    }

    /// False for isotropic sources: scalar waves only.
    pub fn has_vectors(&self) -> bool {
        self.field.has_vectors()
    }

    /// E and η·H at a point.
    ///
    /// `None` for a scalar-only emitter.
    pub fn eh(&self, p: P3) -> Option<[CVec3; 2]> {
        let (e, h) = self.field.eh(p)?;
        Some([e, h.map(|c| c * ETA0)])
    }

    /// Scalar wave amplitude at a point.
    pub fn scalar(&self, p: P3) -> C64 {
        self.waves.phasor(self.pose.to_local(p))
    }

    /// E at many points, no H.
    ///
    /// False, untouched, for a scalar-only emitter.
    pub fn fill_e(&self, p: &[P3], e: &mut [CVec3]) -> bool {
        self.field.fill(p, e, None)
    }

    /// E and η·H at many points.
    ///
    /// False, untouched, for a scalar-only emitter.
    pub fn fill_eh(&self, p: &[P3], e: &mut [CVec3], h: &mut [CVec3]) -> bool {
        let ok = self.field.fill(p, e, Some(h));
        if ok {
            h.iter_mut().flatten().for_each(|c| *c *= ETA0);
        }
        ok
    }

    /// The antenna, and how it stands.
    pub fn made_of(&self) -> (Antenna, Pose) {
        (self.antenna, self.placed)
    }

    /// Does the field look the same from every side of the wires?
    pub fn is_round(&self) -> bool {
        self.has_vectors() && (self.elements.len() == 1 || self.along[2] == 1.0)
    }

    /// ρ·ηHφ of such a field, `rho` from the axis and `z` above the middle.
    pub fn flux(&self, rho: f64, z: f64) -> C64 {
        // on the wire H has no end, but the product has
        let rho = rho.max(1e-5);
        let [_, h] = self
            .eh(self.pose.to_world([rho, 0.0, z]))
            .unwrap_or_default();
        let round = self.turned([0.0, 1.0, 0.0]);
        (h[0] * round[0] + h[1] * round[1] + h[2] * round[2]) * rho
    }

    /// A direction of the emitter, in the box.
    pub fn turned(&self, local: P3) -> P3 {
        self.pose.dir_to_world(local)
    }

    /// Within `tol` wavelengths of a conductor.
    pub fn near_wire(&self, p: P3, tol: f64) -> bool {
        let Some(first) = self.elements.first() else {
            return false;
        };
        let q = self.pose.to_local(p);
        // elements sit evenly about the centre: only the nearest can count
        let mid = 0.5 * (self.elements.len() - 1) as f64;
        let i = (dot(q, self.along) / self.antenna.array.spacing_wl + mid + 0.5)
            .clamp(0.0, 2.0 * mid + 0.5);
        let d = step(
            q,
            self.along,
            -(i.trunc() - mid) * self.antenna.array.spacing_wl,
        );
        // past the wire's end, if so
        let dz = (d[2].abs() - first.half_len).max(0.0);
        d[0] * d[0] + d[1] * d[1] + dz * dz < tol * tol
    }

    /// Few words on the field model.
    pub fn model(&self) -> &'static str {
        match self.antenna.element {
            Element::Isotropic => "scalar spherical waves (no vector field)",
            Element::Hertzian => "exact Hertzian dipole fields",
            Element::Dipole { .. } => "exact fields of the assumed sinusoidal current",
            Element::JPole { .. } => {
                "exact fields of the half-wave radiator; the section's own field is left out"
            }
        }
    }
}

/// Independent answer: Hertzian segments, summed.
#[cfg(test)]
mod segments {
    use super::*;
    use crate::model::Shape;
    use crate::vec3::{across, cross, len, sub};
    use std::f64::consts::PI;

    /// Short current element with its weight.
    struct Seg {
        at: P3,
        dir: P3,
        /// Includes (k/2)·I·Δℓ and the feed.
        amp: C64,
    }

    pub struct Segments(Vec<Seg>);

    impl Segments {
        pub fn new(ant: &Antenna, pose: &Pose) -> Self {
            let mut segs = Vec::new();
            let weights = ant.array.weights();
            for ((i, g), w) in place(ant, pose).iter().enumerate().zip(weights) {
                let feed = C64::from_polar(w, i as f64 * ant.array.phase);
                if g.shape != Shape::Wire {
                    // unit far field broadside
                    segs.push(Seg {
                        at: g.centre,
                        dir: g.axis,
                        amp: feed,
                    });
                    continue;
                }
                let len = 2.0 * g.half_len;
                let m = ((len / 0.04).ceil() as usize).clamp(6, 80);
                let dl = len / m as f64;
                for s in 0..m {
                    let z = -g.half_len + (s as f64 + 0.5) * dl;
                    // I(z) = sin k(L/2 − |z|)
                    let i = (TAU * (g.half_len - z.abs())).sin();
                    segs.push(Seg {
                        at: step(g.centre, g.axis, z),
                        dir: g.axis,
                        amp: feed * (PI * i * dl),
                    });
                }
            }
            Self(segs)
        }

        /// E and η·H.
        pub fn eh(&self, p: P3) -> [CVec3; 2] {
            let mut out = [[C64::ZERO; 3]; 2];
            for s in &self.0 {
                s.add(p, &mut out);
            }
            out
        }
    }

    impl Seg {
        /// Exact fields of one Hertzian segment.
        ///
        /// Unit `amp`: far |E|·r = 1 broadside.
        fn add(&self, p: P3, [e, h]: &mut [CVec3; 2]) {
            let d = sub(p, self.at);
            let r = len(d).max(1e-6);
            let n = d.map(|x| x / r);
            let along = dot(n, self.dir);
            let kr = TAU * r;
            let inv = 1.0 / kr;
            // 1/(jkr) = −j/kr
            let a = C64::new(1.0 - inv * inv, -inv);
            let b = C64::new(-inv * inv, -inv) * 2.0;
            let c = C64::new(1.0, -inv);
            let g = self.amp * C64::from_polar(1.0 / r, -kr) * C64::I;
            let (perp, turn) = (across(self.dir, n), cross(self.dir, n));
            for k in 0..3 {
                e[k] -= g * (a * perp[k] - b * (n[k] * along));
                h[k] += g * c * turn[k];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::segments::Segments;
    use super::*;
    use crate::presets::row;
    use crate::vec3::segment_distance;
    use rf_core::{magnitude, poynting, ArrayAxis, LinearArray, Taper};

    const TURNED: Pose = Pose {
        position: [0.3, -0.2, 0.1],
        tilt_deg: 35.0,
        azimuth_deg: 110.0,
        roll_deg: 20.0,
    };

    /// What [`FieldSource`] is checked against below.
    #[test]
    fn a_segment_is_a_hertzian_dipole() {
        let s = Segments::new(&Antenna::single(Element::Hertzian), &Pose::default());
        let r = 40.0;
        let [e, h] = s.eh([r, 0.0, 0.0]);
        // |E|·r → 1 and η|H| = |E|
        assert!((magnitude(&e) * r - 1.0).abs() < 1e-3);
        assert!((magnitude(&h) - magnitude(&e)).abs() < 1e-3 * magnitude(&e));
        assert!(e[0].norm() < 1e-3 * magnitude(&e), "no radial part far out");
        assert!(poynting(&e, &h)[0] > 0.0, "outward");
        // on the axis: no far field
        assert!(magnitude(&s.eh([0.0, 0.0, r])[0]) * r < 1e-2);
        // r ≪ λ: quasi-static, on the axis twice what it is beside it
        let r = 0.01;
        let [ax, side] = [[0.0, 0.0, r], [r, 0.0, 0.0]].map(|p| magnitude(&s.eh(p)[0]));
        assert!((ax / side - 2.0).abs() < 1e-2, "{ax} {side}");
    }

    #[test]
    fn fields_are_those_of_segments() {
        let mut dipoles = row(4, 0.5, 0.0);
        dipoles.array.phase = -1.0;
        let dipole = Antenna::single(Element::Hertzian);
        for (ant, tol) in [(dipoles, 5e-3), (dipole, 1e-9)] {
            let src = FieldSource::new(&ant, &TURNED);
            let seg = Segments::new(&ant, &TURNED);
            for p in [[1.3, 0.4, -0.7], [-2.0, 1.5, 3.0], [0.6, 0.6, 0.6]] {
                let (got, want) = (src.eh(p).unwrap(), seg.eh(p));
                for (got, want) in got.iter().zip(&want) {
                    let off = [0, 1, 2].map(|k| got[k] - want[k]);
                    assert!(magnitude(&off) < tol * magnitude(want), "{ant:?} {p:?}");
                }
            }
        }
    }

    #[test]
    fn far_field_is_the_pattern() {
        let ant = Antenna::single(Element::Dipole { len_wl: 0.5 });
        let s = FieldSource::new(&ant, &Pose::default());
        let r = 60.0;
        for th in [30f64, 60.0, 90.0] {
            let t = th.to_radians();
            let p = [r * t.sin(), 0.0, r * t.cos()];
            let want = ant.element.field(t).abs();
            let [e, _] = s.eh(p).unwrap();
            assert!((magnitude(&e) * r - want).abs() < 0.01, "{th}: {want}");
            assert!((s.scalar(p).norm() * r - want).abs() < 0.01, "{th}: {want}");
        }
        let s = FieldSource::new(&Antenna::single(Element::Isotropic), &Pose::default());
        assert!(!s.has_vectors() && s.eh([1.0, 0.0, 0.0]).is_none());
        assert!((s.scalar([2.0, 0.0, 0.0]).norm() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn array_beam_follows_phase() {
        let s = FieldSource::new(&row(2, 0.25, -90.0), &Pose::default());
        // cardioid: beam +x, null −x
        let e = |x: f64| magnitude(&s.eh([x, 0.0, 0.0]).unwrap()[0]);
        assert!(e(-30.0) < 1e-2 * e(30.0));
        let wave = |x: f64| s.scalar([x, 0.0, 0.0]).norm();
        assert!(wave(-30.0) < 1e-2 * wave(30.0));
    }

    #[test]
    fn wire_test_matches_every_element() {
        for (axis, n, element) in [
            (ArrayAxis::X, 5, Element::Dipole { len_wl: 0.5 }),
            (ArrayAxis::Z, 4, Element::Dipole { len_wl: 0.9 }),
            (ArrayAxis::Z, 1, Element::Hertzian),
        ] {
            let array = LinearArray {
                n,
                spacing_wl: 0.4,
                phase: 0.0,
                axis,
                taper: Taper::Uniform,
            };
            let src = FieldSource::new(&Antenna { element, array }, &TURNED);
            let (mut near, mut far) = (0, 0);
            for i in 0..8000 {
                let at = |k: usize| ((i / k) % 20) as f64 * 0.13 - 1.24;
                let p = [at(1), at(20), at(400)];
                let want = src.elements.iter().any(|g| {
                    let [a, b] = g.ends();
                    segment_distance(p, a, b) < 0.15
                });
                assert_eq!(src.near_wire(p, 0.15), want, "{axis:?} {p:?}");
                *if want { &mut near } else { &mut far } += 1;
            }
            assert!(near > 5 && far > 5);
        }
    }
}
