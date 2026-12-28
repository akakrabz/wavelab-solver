//! Everything the Field 3-D tab remembers.

use lab_ui::scene3d::{Camera, CameraPreset, Scene, V3};
use lab_ui::{Clock, Palette};
use rf_core::{Antenna, ArrayAxis, Element, Radiation, C0};
use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use crate::layers::{LayerCtx, Layers};
use crate::model::Pose;
use crate::source::FieldSource;

/// Scene furniture to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Show {
    pub frame: bool,
    pub floor: bool,
    pub emitter: bool,
    pub gizmo: bool,
    /// Array and z′ arrows.
    pub arrows: bool,
}

impl Default for Show {
    fn default() -> Self {
        Self {
            frame: true,
            floor: true,
            emitter: true,
            gizmo: true,
            arrows: true,
        }
    }
}

/// Box half size limits, wavelengths.
pub const HALF_RANGE: RangeInclusive<f64> = 1.0..=12.0;

pub struct FieldState {
    /// Emitter being simulated.
    pub antenna: Antenna,
    pub freq_hz: f64,
    /// Follow the Antennas tab.
    pub(crate) linked: bool,
    /// Last configuration the Antennas tab sent.
    pub(crate) from_antennas: Option<(Antenna, f64)>,
    pub(crate) pose: Pose,
    /// Box half size, wavelengths.
    pub(crate) half: f64,
    pub camera: Camera,
    /// Time in periods.
    pub clock: Clock,
    pub layers: Layers,
    pub(crate) show: Show,
    pub(crate) source: Option<(Antenna, Pose, Rc<FieldSource>)>,
    pub(crate) generation: u64,
    pub(crate) radiation: Option<(Antenna, Radiation)>,
    pub(crate) scene: Option<Scene>,
}

impl Default for FieldState {
    fn default() -> Self {
        let half = 4.0;
        Self {
            antenna: Antenna::single(Element::Dipole { len_wl: 0.5 }),
            freq_hz: 300e6,
            linked: true,
            from_antennas: None,
            pose: Pose::default(),
            half,
            camera: default_camera(half),
            clock: Clock::new(0.4),
            layers: Layers::default(),
            show: Show::default(),
            source: None,
            generation: 0,
            radiation: None,
            scene: None,
        }
    }
}

/// Iso view framing a box.
pub fn default_camera(half: f64) -> Camera {
    let (yaw, pitch) = CameraPreset::Iso.angles();
    let mut c = Camera::new(V3::ZERO, yaw, pitch, 4.6 * half as f32);
    c.min_distance = 0.3;
    c.max_distance = 200.0;
    c
}

impl FieldState {
    /// Antennas tab sent its configuration.
    pub fn receive(&mut self, antenna: Antenna, freq_hz: f64) {
        self.from_antennas = Some((antenna, freq_hz));
        if self.linked {
            self.antenna = antenna;
            self.freq_hz = freq_hz;
        }
    }

    /// Turn the link on or off.
    pub(crate) fn set_linked(&mut self, on: bool) {
        self.linked = on;
        if let (true, Some((a, f))) = (on, self.from_antennas) {
            self.antenna = a;
            self.freq_hz = f;
        }
    }

    /// Free-space wavelength, metres.
    pub(crate) fn wavelength(&self) -> f64 {
        C0 / self.freq_hz
    }

    /// Resize the box, keeping the framing.
    pub(crate) fn set_half(&mut self, half: f64) {
        let half = half.clamp(*HALF_RANGE.start(), *HALF_RANGE.end());
        let k = (half / self.half) as f32;
        let old = std::mem::replace(&mut self.camera, default_camera(half));
        self.camera.target = old.target * k;
        self.camera.distance = old.distance * k;
        (self.camera.yaw, self.camera.pitch) = (old.yaw, old.pitch);
        self.camera.projection = old.projection;
        self.half = half;
        self.generation += 1;
        // the emitter stays inside
        self.pose.position = self.pose.position.map(|x| x.clamp(-half, half));
    }

    /// Field source and its generation, rebuilt on change.
    pub(crate) fn source(&mut self) -> (Rc<FieldSource>, u64) {
        match &self.source {
            Some((a, p, s)) if *a == self.antenna && *p == self.pose => {
                (s.clone(), self.generation)
            }
            _ => {
                let s = Rc::new(FieldSource::new(&self.antenna, &self.pose));
                self.source = Some((self.antenna, self.pose, s.clone()));
                self.generation += 1;
                (s, self.generation)
            }
        }
    }

    /// Pattern numbers, cached.
    pub(crate) fn radiation(&mut self) -> Radiation {
        match &self.radiation {
            Some((a, r)) if *a == self.antenna => *r,
            _ => {
                let r = self.antenna.radiation();
                self.radiation = Some((self.antenna, r));
                r
            }
        }
    }

    /// Largest emitter dimension D, wavelengths.
    pub(crate) fn size_wl(&self) -> f64 {
        let arr = &self.antenna.array;
        let span = (arr.n - 1) as f64 * arr.spacing_wl;
        let len = self.antenna.element.wire_wl().unwrap_or(0.0);
        match arr.axis {
            ArrayAxis::Z => span + len,
            ArrayAxis::X => span.hypot(len),
        }
    }

    /// What to say if the probe cannot be where it was put.
    pub fn probe_trouble(&self) -> Option<String> {
        let probe = self.layers.probe()?;
        probe.trouble(self.pose.position, self.half)
    }

    /// What the layers need to know.
    pub(crate) fn ctx(&mut self, pal: Palette, interacting: bool) -> LayerCtx {
        let (source, generation) = self.source();
        let beam = self.radiation().beam.unit();
        LayerCtx {
            source,
            generation,
            half: self.half,
            wavelength_m: self.wavelength(),
            pal,
            camera: self.camera,
            emitter: self.pose.position,
            size_wl: self.size_wl(),
            beam: self.pose.dir(beam),
            interacting,
            budget: Cell::new(LayerCtx::BUDGET),
        }
    }

    /// `--view` camera presets.
    pub fn set_view(&mut self, name: &str) {
        if let Some(p) = CameraPreset::from_name(name) {
            self.camera.look(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{row, PRESETS};

    #[test]
    fn link_follows_and_unlinks() {
        let array = row(8, 0.5, -90.0);
        let mut st = FieldState::default();
        st.receive(array, 1e9);
        assert_eq!((st.antenna, st.freq_hz), (array, 1e9));
        st.set_linked(false);
        st.antenna = Antenna::single(Element::Isotropic);
        st.receive(Antenna::single(Element::Hertzian), 2e9);
        let kept = Antenna::single(Element::Isotropic);
        assert_eq!(st.antenna, kept, "local copy kept");
        st.set_linked(true);
        let sent = Antenna::single(Element::Hertzian);
        assert_eq!((st.antenna, st.freq_hz), (sent, 2e9));
    }

    #[test]
    fn source_cache_and_generation() {
        let mut st = FieldState::default();
        let (a, g1) = st.source();
        let (b, g2) = st.source();
        assert!(Rc::ptr_eq(&a, &b));
        assert_eq!(g1, g2);
        st.pose.tilt_deg = 45.0;
        let (_, g3) = st.source();
        assert!(g3 > g2);
        st.set_half(3.0);
        assert!(st.source().1 > g3);
    }

    #[test]
    fn box_resize_keeps_emitter_inside() {
        let mut st = FieldState::default();
        st.pose.position = [3.5, -3.5, 0.0];
        let d = st.camera.distance;
        st.set_half(2.0);
        assert_eq!(st.pose.position, [2.0, -2.0, 0.0]);
        assert!((st.camera.distance - d * 0.5).abs() < 1e-4);
        st.set_half(100.0);
        assert_eq!(st.half, 12.0);
    }

    #[test]
    fn sizes() {
        let mut st = FieldState::default();
        assert!((st.size_wl() - 0.5).abs() < 1e-12);
        st.antenna = row(8, 0.5, 0.0);
        assert!((st.size_wl() - 3.5f64.hypot(0.5)).abs() < 1e-12);
        st.antenna.array.axis = ArrayAxis::Z;
        assert!((st.size_wl() - 4.0).abs() < 1e-12);
    }

    /// The pattern solver against a scan of the scalar wave far out.
    #[test]
    fn known_beam_is_the_field_maximum() {
        for (i, p) in PRESETS.iter().enumerate() {
            let mut st = FieldState::default();
            (p.apply)(&mut st);
            st.pose.tilt_deg += 20.0;
            st.pose.azimuth_deg = 35.0;
            let ctx = st.ctx(Palette::new(true), false);
            let far = |u: [f64; 3]| {
                let at = crate::vec3::step(ctx.emitter, u, 1e4);
                ctx.source.scalar(at).norm() * 1e4
            };
            let mut best = 0.0f64;
            for a in 0..180 {
                for b in 0..360 {
                    let (th, ph) = ((a as f64).to_radians(), (b as f64).to_radians());
                    best = best.max(far([th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()]));
                }
            }
            let beam = far(ctx.beam);
            assert!(beam > 0.995 * best, "preset {i}: {beam} < {best}");
        }
    }
}
