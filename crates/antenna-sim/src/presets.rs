//! Ready-made antennas and arrays.

use lab_ui::Preset;
use rf_core::{ArrayAxis, Taper};

use crate::jpole::JSize;
use crate::state::{AntennaState, ElementKind, View};

/// The same antenna and layers whatever was open.
///
/// Cuts, 3-D or wave, from where and how fast is the choice of whoever watches.
fn start(st: &mut AntennaState) {
    let mut clock = st.clock;
    clock.t = 0.0;
    *st = AntennaState {
        view: match st.view {
            View::Match => View::Cuts,
            view => view,
        },
        yaw: st.yaw,
        pitch: st.pitch,
        clock,
        ..AntennaState::default()
    };
}

/// One element at the origin.
fn single(st: &mut AntennaState, kind: ElementKind) {
    start(st);
    st.kind = kind;
}

/// A J-pole for 146 MHz.
fn j_pole(st: &mut AntennaState, size: JSize) {
    single(st, ElementKind::JPole);
    st.freq_hz = 146e6;
    st.j = size;
    st.view = View::Match;
}

/// 3/8 inch rods, tuned with this tap.
const RODS: JSize = JSize {
    diameter: 9.5e-3,
    spacing: 30e-3,
    velocity_factor: 1.0,
    radiator_wl: 0.4739,
    section_wl: 0.2516,
    tap_wl: 0.0189,
    feeder: 50.0,
};

/// Elements side by side along x.
fn row(st: &mut AntennaState, kind: ElementKind, n: usize, spacing_wl: f64, phase_deg: f64) {
    single(st, kind);
    st.n = n;
    st.spacing_wl = spacing_wl;
    st.phase_deg = phase_deg;
    // the lobe nearest broadside
    st.sync_steer();
}

pub const PRESETS: &[Preset<AntennaState>] = &[
    Preset {
        title: "Hertzian dipole",
        about: "Short dipole: sin θ doughnut, D = 1.5 (1.76 dBi), HPBW 90°.",
        apply: |s| single(s, ElementKind::Hertzian),
    },
    Preset {
        title: "Half-wave dipole",
        about: "D = 1.64 (2.15 dBi), HPBW 78°, R ≈ 73 Ω: barely sharper than the short dipole.",
        apply: |s| single(s, ElementKind::Dipole),
    },
    Preset {
        title: "Full-wave dipole",
        about: "D = 2.41, HPBW 48°; the feed sits at a current null, so R at the feed blows up.",
        apply: |s| {
            single(s, ElementKind::Dipole);
            s.len_wl = 1.0;
        },
    },
    Preset {
        title: "1.5 λ dipole (multi-lobe)",
        about:
            "Opposing current sections: the main lobes tilt to 42.6° and a lobe appears broadside.",
        apply: |s| {
            single(s, ElementKind::Dipole);
            s.len_wl = 1.5;
        },
    },
    Preset {
        title: "J-pole for 2 m (146 MHz)",
        about: "3/8 inch rods: the 2.8 kΩ at the end of the half-wave wire come down to 50 Ω \
                at a tap 3.9 cm over the short.",
        apply: |s| j_pole(s, RODS),
    },
    Preset {
        title: "J-pole, tap too high",
        about: "The same rods with the tap at 8 cm: R grows as sin² of the height, so the feeder \
                sees 150 Ω. Drag the tap down.",
        apply: |s| {
            let tap_wl = 0.039;
            j_pole(s, JSize { tap_wl, ..RODS });
        },
    },
    Preset {
        title: "J-pole of 28 mm tube",
        about: "Thick copper tube: a lower end impedance, a shorter radiator and a wider band \
                than with rods.",
        apply: |s| {
            let tube = JSize {
                diameter: 28e-3,
                spacing: 60e-3,
                radiator_wl: 0.4648,
                section_wl: 0.2475,
                tap_wl: 0.0194,
                ..RODS
            };
            j_pole(s, tube);
        },
    },
    Preset {
        title: "Two sources, λ/2, in phase",
        about:
            "Broadside figure of eight: the paths differ by λ/2 along the axis and cancel there.",
        apply: |s| row(s, ElementKind::Isotropic, 2, 0.5, 0.0),
    },
    Preset {
        title: "Two sources, λ/2, antiphase",
        about: "End-fire: the λ/2 path makes up the 180° along the axis; broadside cancels.",
        apply: |s| row(s, ElementKind::Isotropic, 2, 0.5, 180.0),
    },
    Preset {
        title: "Cardioid (λ/4, −90°)",
        about: "Quarter-wave spacing, quadrature feed: maximum toward +x, null toward −x.",
        apply: |s| row(s, ElementKind::Isotropic, 2, 0.25, -90.0),
    },
    Preset {
        title: "8 dipoles, broadside",
        about:
            "Half-wave dipoles λ/2 apart, in phase: 12.8° beam along ±y, side lobes at −12.8 dB.",
        apply: |s| {
            row(s, ElementKind::Dipole, 8, 0.5, 0.0);
            s.cut_phi_deg = 90.0;
        },
    },
    Preset {
        title: "8 dipoles, steered 30°",
        about: "α = −90° moves the beam 30° off broadside (γ₀ = 60°): cos γ₀ = −α/kd.",
        apply: |s| row(s, ElementKind::Dipole, 8, 0.5, -90.0),
    },
    Preset {
        title: "Grating lobes (d = 1.5 λ)",
        about: "Spacing over λ: ψ = ±2π enter the visible region, giving extra full-height beams.",
        apply: |s| row(s, ElementKind::Isotropic, 4, 1.5, 0.0),
    },
    Preset {
        title: "Binomial taper (no side lobes)",
        about: "Amplitudes 1-4-6-4-1 at λ/2: |AF| = cos⁴(ψ/2), a wider beam with no side lobes.",
        apply: |s| {
            row(s, ElementKind::Isotropic, 5, 0.5, 0.0);
            s.taper = Taper::Binomial;
        },
    },
    Preset {
        title: "Collinear dipoles (d = λ)",
        about: "Pattern multiplication: the grating lobes along z fall on the dipoles' nulls.",
        apply: |s| {
            row(s, ElementKind::Dipole, 4, 1.0, 0.0);
            s.axis = ArrayAxis::Z;
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use rf_core::Symmetry;

    fn load(i: usize) -> AntennaState {
        let mut st = AntennaState::default();
        (PRESETS[i].apply)(&mut st);
        st
    }

    #[test]
    fn every_preset_solves() {
        for (i, p) in PRESETS.iter().enumerate() {
            let mut st = load(i);
            let s = st.solved();
            assert!(s.rad.peak > 0.0, "{}", p.title);
            assert!(s.rad.directivity() >= 1.0 - 1e-9, "{}", p.title);
        }
    }

    #[test]
    fn j_poles_are_as_their_texts_say() {
        let ohms = |i: usize| {
            let st = load(i);
            assert_eq!(st.view, View::Match);
            let j = st.j_pole();
            let swr = j.swr(st.freq_hz, 50.0);
            (
                j.end_impedance(st.freq_hz),
                j.input_impedance(st.freq_hz),
                swr,
            )
        };
        let (end, z, swr) = ohms(4);
        assert!(
            (end.re - 2800.0).abs() < 50.0 && end.im.abs() < 50.0,
            "{end}"
        );
        assert!((z - 50.0).norm() < 1.0 && swr < 1.03, "{z}");
        assert!((load(4).j_pole().tap - 0.039).abs() < 5e-4);
        let (_, z, swr) = ohms(5);
        assert!((z.re - 150.0).abs() < 5.0 && swr > 3.0, "{z}");
        let (thick, _, swr) = ohms(6);
        assert!(thick.re < 0.65 * end.re && swr < 1.1, "{thick}");
        let band = |i: usize| {
            let (lo, hi) = load(i).j_pole().band(146e6, 50.0, 2.0).unwrap();
            hi - lo
        };
        assert!(band(6) > 1.25 * band(4));
        assert!(load(6).j.radiator_wl < load(4).j.radiator_wl);
        // the pattern is the half-wave dipole's
        assert!((load(4).solved().rad.directivity() - 1.641).abs() < 1e-3);
        // another example leaves the view that only a J-pole has
        let mut st = load(4);
        (PRESETS[0].apply)(&mut st);
        assert_eq!(st.view, View::Cuts);
    }

    #[test]
    fn about_lines_tell_the_truth() {
        let d = |i: usize| load(i).solved().rad.directivity();
        assert!((d(0) - 1.5).abs() < 1e-9);
        assert!((d(1) - 1.641).abs() < 1e-3);
        assert!((d(2) - 2.41).abs() < 5e-3);
        let hp = |i: usize| load(i).solved().elev.hpbw().unwrap().to_degrees();
        assert!((hp(0) - 90.0).abs() < 1e-6);
        assert!((hp(1) - 78.0).abs() < 0.5);
        assert!((hp(2) - 48.0).abs() < 0.5);
        // 1.5 λ: tilted main lobes
        let s = load(3).solved();
        assert!((s.rad.beam.theta.to_degrees() - 42.6).abs() < 0.1);
        // 8 broadside: beam and side lobes
        let s = load(10).solved();
        assert!((s.azim.hpbw().unwrap().to_degrees() - 12.8).abs() < 0.1);
        assert!((s.azim.side_lobe_db().unwrap() + 12.8).abs() < 0.1);
        // steered: γ₀ = 60°
        let st = load(11);
        assert!((st.steer_deg - 60.0).abs() < 1e-9);
        assert!(load(12).array().has_grating_lobes());
        assert!(load(13).solved().azim.side_lobe.is_none());
        let w = load(13).array().weights();
        assert!((w[2] / w[0] - 6.0).abs() < 1e-12);
        assert_eq!(load(14).antenna().symmetry(), Symmetry::AboutZ);
    }
}
