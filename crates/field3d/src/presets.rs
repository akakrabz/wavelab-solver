//! Ready-made scenes for the Field 3-D tab.

use lab_ui::{Clock, Preset};
use rf_core::{Antenna, ArrayAxis, Element, LinearArray, Taper};

use crate::layers::glyphs::{Glyphs, Lattice};
use crate::layers::slices::{Normal, Slices};
use crate::model::Pose;
use crate::state::{default_camera, FieldState};

fn half_wave() -> Antenna {
    Antenna::single(Element::Dipole { len_wl: 0.5 })
}

/// Half-wave dipoles in a row along x′.
pub(crate) fn row(n: usize, spacing_wl: f64, phase_deg: f64) -> Antenna {
    Antenna {
        element: Element::Dipole { len_wl: 0.5 },
        array: LinearArray {
            n,
            spacing_wl,
            phase: phase_deg.to_radians(),
            axis: ArrayAxis::X,
            taper: Taper::Uniform,
        },
    }
}

/// Slice plane through the emitter, and the arrows on it.
fn slice(st: &mut FieldState, normal: Normal) {
    if let Some(s) = st.layers.find_mut::<Slices>() {
        s.normal = normal;
    }
    if let Some(g) = st.layers.find_mut::<Glyphs>() {
        g.lattice = Lattice::Plane(normal);
    }
}

/// Pose and box; an emitter of its own, or that of the Antennas tab.
///
/// All the rest as new, so that an example always looks the same. Only the
/// speed of the clock and whether it runs are left as they are.
fn scene(st: &mut FieldState, ant: Option<Antenna>, pose: Pose, half: f64) {
    let mut new = FieldState {
        linked: ant.is_none(),
        pose,
        half,
        camera: default_camera(half),
        clock: Clock { t: 0.0, ..st.clock },
        from_antennas: st.from_antennas,
        generation: st.generation + 1,
        ..FieldState::default()
    };
    match ant {
        Some(a) => new.antenna = a,
        None => new.set_linked(true),
    }
    *st = new;
}

/// Switch on exactly the named layers.
fn only(st: &mut FieldState, names: &[&str]) {
    for i in 0..st.layers.len() {
        let on = names.contains(&st.layers.get(i).name());
        st.layers.get_mut(i).set_enabled(on);
    }
}

pub const PRESETS: &[Preset<FieldState>] = &[
    Preset {
        title: "Antennas-tab emitter, centred",
        about: "Whatever the Antennas tab is set to, at the centre of a ±4 λ box.",
        apply: |s| scene(s, None, Pose::default(), 4.0),
    },
    Preset {
        title: "Half-wave dipole, centred",
        about: "Vertical λ/2 dipole: Ez in the x–z plane shows the doughnut forming within a wavelength.",
        apply: |s| scene(s, Some(half_wave()), Pose::default(), 4.0),
    },
    Preset {
        title: "Dipole tilted 45°",
        about: "Same dipole leaned 45° toward +x: the nulls follow the wire axis.",
        apply: |s| {
            let pose = Pose {
                tilt_deg: 45.0,
                ..Default::default()
            };
            scene(s, Some(half_wave()), pose, 4.0);
        },
    },
    Preset {
        title: "8 dipoles, steered 30°",
        about: "Antennas-tab example: d = λ/2, α = −90°; the beam leaves 30° off broadside.",
        apply: |s| {
            scene(s, Some(row(8, 0.5, -90.0)), Pose::default(), 5.0);
            slice(s, Normal::Z);
        },
    },
    Preset {
        title: "Two-element cardioid",
        about: "Two half-wave dipoles λ/4 apart, fed 90° apart: waves add toward +x, cancel toward −x.",
        apply: |s| {
            scene(s, Some(row(2, 0.25, -90.0)), Pose::default(), 3.0);
            slice(s, Normal::Z);
        },
    },
    Preset {
        title: "Emitter in a corner",
        about: "The Antennas-tab emitter near a corner of a ±4 λ box: free space, no walls.",
        apply: |s| {
            let pose = Pose {
                position: [-2.5, -2.5, -2.0],
                ..Default::default()
            };
            scene(s, None, pose, 4.0);
        },
    },
    Preset {
        title: "Steered beam: power flow",
        about: "8 dipoles steered 30°: energy packets ride the Poynting streamlines into the two beams.",
        apply: |s| {
            scene(s, Some(row(8, 0.5, -90.0)), Pose::default(), 5.0);
            slice(s, Normal::Z);
            only(s, &["Field slice", "Power flow"]);
        },
    },
    Preset {
        title: "Dipole: E arrows on the slice",
        about: "E loops around the wire in the near field and lies along θ̂ farther out.",
        apply: |s| {
            scene(s, Some(half_wave()), Pose::default(), 3.0);
            only(s, &["Field slice", "Vector glyphs"]);
        },
    },
    Preset {
        title: "Cardioid: wavefront shells",
        about: "Shells are bright toward +x and vanish toward the null at −x.",
        apply: |s| {
            scene(s, Some(row(2, 0.25, -90.0)), Pose::default(), 4.0);
            only(s, &["Wavefront shells", "Power flow"]);
        },
    },
    Preset {
        title: "Probe the near field",
        about: "Move the probe to the dipole: |E|/|H| falls far below 377 Ω, but broadside E and H stay in phase.",
        apply: |s| {
            scene(s, Some(half_wave()), Pose::default(), 3.0);
            only(s, &["Field slice", "Probe"]);
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::HALF_RANGE;
    use lab_ui::Palette;

    /// Broadside of a half-wave dipole |E|/|H| = η₀·ρ/√(ρ² + λ²/16) and E, H are in phase:
    /// the waves of the two ends arrive together, and the middle of the wire sends none.
    #[test]
    fn the_text_about_the_near_field_is_true() {
        let p = PRESETS.last().unwrap();
        assert!(p.title.contains("near field") && p.about.contains("stay in phase"));
        let mut st = FieldState::default();
        (p.apply)(&mut st);
        let src = st.ctx(Palette::new(true), false).source;
        for r in [0.03f64, 0.1, 0.5, 2.0] {
            let [e, h] = src.eh([r, 0.0, 0.0]).unwrap();
            let (e, h) = (e[2], h[1]);
            let want = r / r.hypot(0.25);
            assert!((e.norm() / h.norm() - want).abs() < 1e-6, "{r}");
            // E along −z with H along +y: outward flow
            let phase = (-e / h).arg().to_degrees();
            assert!(phase.abs() < 1e-3, "{r}: {phase}");
        }
    }

    #[test]
    fn presets_fit_their_box() {
        for p in PRESETS {
            let mut st = FieldState::default();
            (p.apply)(&mut st);
            let inside = st.pose.position.iter().all(|c| c.abs() <= st.half);
            assert!(inside && HALF_RANGE.contains(&st.half), "{}", p.title);
        }
        let mut st = FieldState::default();
        (PRESETS[3].apply)(&mut st);
        assert!(!st.linked);
        assert_eq!(st.antenna.array.n, 8);
        assert_eq!(st.layers.find_mut::<Slices>().unwrap().normal, Normal::Z);
        (PRESETS[0].apply)(&mut st);
        assert!(st.linked);
    }
}
