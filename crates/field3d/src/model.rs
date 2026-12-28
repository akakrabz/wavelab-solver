//! Where the emitter is, and its shape for drawing.

use lab_ui::fmt;
use rf_core::{Antenna, ArrayAxis, Element, Taper};

use crate::vec3::{step, P3};

/// Emitter position and orientation.
///
/// Local frame: Antennas tab (dipoles along z′).
/// Applied in order: roll about z′, tilt
/// toward +x about y, azimuth about z.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// Centre in wavelengths.
    pub position: P3,
    pub tilt_deg: f64,
    pub azimuth_deg: f64,
    pub roll_deg: f64,
}

impl Pose {
    pub(crate) fn frame(&self) -> rf_core::Pose {
        rf_core::Pose::from_angles(
            self.position,
            self.tilt_deg.to_radians(),
            self.azimuth_deg.to_radians(),
            self.roll_deg.to_radians(),
        )
    }

    /// Local direction to world.
    pub(crate) fn dir(&self, d: P3) -> P3 {
        self.frame().dir_to_world(d)
    }
}

/// Shape of one radiator, for drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Isotropic point source.
    Point,
    /// Infinitesimal current element.
    Short,
    /// Thin wire of finite length.
    Wire,
}

/// One element in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementGeom {
    pub centre: P3,
    /// Unit vector along the wire.
    pub axis: P3,
    /// Half length, wavelengths; 0 for points.
    pub half_len: f64,
    pub shape: Shape,
    /// What hangs under a J-pole; drawn, without a field.
    pub hook: Option<Hook>,
}

/// Shorted section below the lower end of a wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hook {
    pub length: f64,
    pub gap: f64,
    /// Unit vector from the long wire to the short one.
    pub side: P3,
}

impl ElementGeom {
    /// Both ends of the radiator, the lower first.
    pub fn ends(&self) -> [P3; 2] {
        [-1.0, 1.0].map(|s| step(self.centre, self.axis, s * self.half_len))
    }

    /// Corners of the section, from the radiator's end to the open top.
    pub fn hook_path(&self) -> Option<[P3; 4]> {
        let h = self.hook?;
        let top = self.ends()[0];
        let low = step(top, self.axis, -h.length);
        Some([top, low, step(low, h.side, h.gap), step(top, h.side, h.gap)])
    }
}

/// Antenna elements placed by a pose.
pub fn place(ant: &Antenna, pose: &Pose) -> Vec<ElementGeom> {
    let frame = pose.frame();
    let shape = match ant.element {
        Element::Isotropic => Shape::Point,
        Element::Hertzian => Shape::Short,
        Element::Dipole { .. } | Element::JPole { .. } => Shape::Wire,
    };
    let hook = match ant.element {
        Element::JPole { section_wl, gap_wl } => Some(Hook {
            length: section_wl,
            gap: gap_wl,
            side: frame.dir_to_world([1.0, 0.0, 0.0]),
        }),
        _ => None,
    };
    (ant.array.positions())
        .map(|p| ElementGeom {
            centre: frame.to_world(ant.array.axis.along(p)),
            axis: frame.dir_to_world([0.0, 0.0, 1.0]),
            half_len: 0.5 * ant.element.wire_wl().unwrap_or(0.0),
            shape,
            hook,
        })
        .collect()
}

/// Plain words for an antenna.
///
/// E.g. "8 half-wave dipoles, …".
pub fn describe(ant: &Antenna) -> String {
    let n = ant.array.n;
    let plural = if n > 1 { "s" } else { "" };
    let element = match ant.element {
        Element::Isotropic => format!("isotropic source{plural}"),
        Element::Hertzian => format!("Hertzian dipole{plural}"),
        Element::Dipole { len_wl } if (len_wl - 0.5).abs() < 1e-9 => {
            format!("half-wave dipole{plural}")
        }
        Element::Dipole { len_wl } if (len_wl - 1.0).abs() < 1e-9 => {
            format!("full-wave dipole{plural}")
        }
        Element::Dipole { len_wl } => format!("{} λ dipole{plural}", short(len_wl, 2)),
        Element::JPole { .. } => format!("J-pole{plural}"),
    };
    if n == 1 {
        let mut s = element;
        if let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        return s;
    }
    let arr = &ant.array;
    let mut s = format!(
        "{n} {element}, d = {} λ, α = {}°",
        short(arr.spacing_wl, 3),
        short(arr.phase.to_degrees(), 1)
    );
    if arr.axis == ArrayAxis::Z {
        s.push_str(", collinear");
    }
    if arr.taper == Taper::Binomial {
        s.push_str(", binomial");
    }
    s
}

/// Few decimals, no trailing zeros.
pub(crate) fn short(x: f64, decimals: usize) -> String {
    let s = fmt::fixed(x, decimals);
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::row;

    fn close(a: P3, b: P3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12)
    }

    #[test]
    fn pose_convention() {
        let mut p = Pose::default();
        assert!(close(p.dir([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));
        // tilt leans z′ toward +x
        p.tilt_deg = 90.0;
        assert!(close(p.dir([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]));
        // azimuth then swings it to +y
        p.azimuth_deg = 90.0;
        assert!(close(p.dir([0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]));
        // roll spins x′ about z′ first
        let q = Pose {
            roll_deg: 90.0,
            ..Default::default()
        };
        assert!(close(q.dir([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn placed_elements() {
        let pose = Pose {
            position: [1.0, 2.0, 3.0],
            azimuth_deg: 90.0,
            ..Default::default()
        };
        let e = place(&row(3, 0.5, -90.0), &pose);
        assert_eq!(e.len(), 3);
        assert!(close(e[0].centre, [1.0, 1.5, 3.0]));
        assert!(close(e[0].ends()[1], [1.0, 1.5, 3.25]));
        let j = Element::JPole {
            section_wl: 0.25,
            gap_wl: 0.02,
        };
        let hook = place(&Antenna::single(j), &pose)[0].hook_path().unwrap();
        // under the wire, then beside it along x′
        assert!(close(hook[1], [1.0, 2.0, 2.5]));
        assert!(close(hook[3], [1.0, 2.02, 2.75]));
    }

    #[test]
    fn words() {
        let half_wave = Antenna::single(Element::Dipole { len_wl: 0.5 });
        assert_eq!(describe(&half_wave), "Half-wave dipole");
        let mut ant = row(8, 0.5, -90.0);
        assert_eq!(describe(&ant), "8 half-wave dipoles, d = 0.5 λ, α = −90°");
        ant.element = Element::Dipole { len_wl: 0.75 };
        assert!(describe(&ant).starts_with("8 0.75 λ dipoles"));
        assert_eq!(
            describe(&Antenna::single(Element::Isotropic)),
            "Isotropic source"
        );
    }
}
