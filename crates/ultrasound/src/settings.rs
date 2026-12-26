//! What the ultrasound tab saves, and what the console can set.
//!
//! Views list their own settings, next to their panels.

use lab_ui::settings::{Degrees, Each, Fields, List, Num, OneOf, Rule, Value};
use lab_ui::Clock;
use sonic_core::{ArraySpec, Law, Layout, Medium, Scan, V3};
use std::f64::consts::{FRAC_PI_2, PI};
use std::mem::discriminant;
use std::ops::RangeInclusive;

use crate::panels::{
    laws, layouts, scans, set_medium, AIR_C, FREQUENCY, HALF_ANGLE, HUMIDITY, LINE, MEDIA, PASS_S,
    PHASE_STEPS, RINGS, SCAN_LINES, SIDE, SPIRAL, TURNS, WATER_C,
};
use crate::setup::{Config, Setup};

// The length sliders follow the wavelength and the array. These hold
// whatever they can reach in any medium.
const PITCH: RangeInclusive<f64> = 1e-6..=2.0;
const DIAMETER: RangeInclusive<f64> = 1e-8..=3.0;
/// One element at 1 m, Pa.
const OUTPUT: RangeInclusive<f64> = 1e-6..=1e7;
const ASIDE: RangeInclusive<f64> = -1000.0..=1000.0;
const HEIGHT: RangeInclusive<f64> = 1e-6..=1000.0;
const SCAN_SIZE: RangeInclusive<f64> = 0.0..=1000.0;
/// Most elements of any layout.
const MOST: usize = 400;

/// Keep what clicks and changes of medium lead to where a file can hold it.
pub(crate) fn hold(c: &mut Config) {
    let within = |x: f64, r: RangeInclusive<f64>| x.clamp(*r.start(), *r.end());
    let s = &mut c.spec;
    s.pitch = within(s.pitch, PITCH);
    s.radius = 0.5 * within(2.0 * s.radius, DIAMETER);
    s.source_pa_m = within(s.source_pa_m, OUTPUT);
    let point = |p: &mut V3| {
        *p = [
            within(p[0], ASIDE),
            within(p[1], ASIDE),
            within(p[2], HEIGHT),
        ];
    };
    match &mut c.law {
        Law::Flat | Law::Steer { .. } => {}
        Law::Focus { at } | Law::Twin { at } | Law::Bottle { at } | Law::Vortex { at, .. } => {
            point(at);
        }
        Law::TwoFoci { a, b } => {
            point(a);
            point(b);
        }
    }
    match &mut c.scan {
        Scan::Off | Scan::Sector { .. } => {}
        Scan::Circle { radius } => *radius = within(*radius, SCAN_SIZE),
        Scan::Raster { width, height, .. } => {
            *width = within(*width, SCAN_SIZE);
            *height = within(*height, SCAN_SIZE);
        }
    }
}

/// Array, medium, drive, scan and clock as read.
pub struct Given {
    cfg: Config,
    clock: Clock,
    scan_time: f64,
}

impl Setup {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Given {
        let c = &self.cfg;
        let (medium, picked) = s.group("medium", |s| medium(&c.medium, s));
        let (spec, dead) = s.group("array", |s| array(&c.spec, &c.dead, s));
        let mut cfg = Config {
            spec,
            medium,
            law: c.law,
            scan: Scan::Off,
            phase_steps: 0,
            dead,
        };
        (cfg.law, cfg.phase_steps) = s.group("drive", |s| {
            let steps = s.get("phase_steps", c.phase_steps, Num(PHASE_STEPS, ""));
            // one step means no phasing
            (law(&cfg, s), if steps == 1 { 0 } else { steps })
        });
        let (scan, scan_time) = s.group("scan", |s| {
            let pass = s.get("pass_seconds", self.scan_time, Num(PASS_S, "s"));
            (scan(&c.scan, cfg.spec.aperture(), s), pass)
        });
        cfg.scan = scan;
        if let Some(new) = picked {
            set_medium(&mut cfg, new);
        }
        Given {
            cfg,
            clock: s.group("clock", |s| self.clock.settings(s)),
            scan_time,
        }
    }

    /// Take settings over; `solve` redoes what they change.
    pub fn take(&mut self, new: Given) {
        self.cfg = new.cfg;
        self.clock = new.clock;
        self.scan_time = new.scan_time;
    }
}

impl Given {
    pub fn cfg(&self) -> &Config {
        &self.cfg
    }
}

/// Place of `now` among its kinds.
fn place<T>(now: &T, kinds: impl IntoIterator<Item = T>) -> usize {
    let at = kinds
        .into_iter()
        .position(|k| discriminant(&k) == discriminant(now));
    at.unwrap_or(0)
}

fn array(a: &ArraySpec, dead: &[usize], s: &mut Fields) -> (ArraySpec, Vec<usize>) {
    let spec = ArraySpec {
        layout: layout(&a.layout, s),
        pitch: s.get("pitch", a.pitch, Num(PITCH, "m")),
        radius: 0.5 * s.get("diameter", 2.0 * a.radius, Num(DIAMETER, "m")),
        freq_hz: s.get("frequency", a.freq_hz, Num(FREQUENCY, "Hz")),
        source_pa_m: s.get("output", a.source_pa_m, Num(OUTPUT, "Pa")),
    };
    let n = spec.layout.len();
    let every = List(Num(0..=MOST - 1, ""), MOST);
    let mut dead = s.get("dead_elements", dead.to_vec(), every);
    if s.is_new("dead_elements") {
        if dead.iter().any(|i| *i >= n) {
            let e = format!("must name elements of this array, 0 to {}", n - 1);
            s.refuse("dead_elements", &e);
        }
    } else if ["layout", "elements", "columns", "rows", "rings"]
        .iter()
        .any(|key| s.is_alone(key))
    {
        // old numbers mean other elements now
        dead.clear();
    }
    dead.retain(|i| *i < n);
    dead.sort_unstable();
    dead.dedup();
    (spec, dead)
}

fn layout(now: &Layout, s: &mut Fields) -> Layout {
    let words = [(0, "line"), (1, "grid"), (2, "hex"), (3, "spiral")];
    let of = |l: &Layout| place(l, layouts(l).map(|k| k.2));
    let kind = s.get("layout", of(now), OneOf(&words));
    let (mut count, mut sides, mut rings) = (8, [8, 8], 4);
    match *now {
        Layout::Line { n } | Layout::Spiral { n } => count = n,
        Layout::Grid { nx, ny } => sides = [nx, ny],
        Layout::Hex { rings: r } => rings = r,
    }
    let n = s.only(kind == 0 || kind == 3, "layout = line or spiral", |s| {
        s.ask("elements", &count, Num(SPIRAL, ""))
    });
    let [nx, ny] = s.only(kind == 1, "layout = grid", |s| {
        [
            s.ask("columns", &sides[0], Num(SIDE, "")),
            s.ask("rows", &sides[1], Num(SIDE, "")),
        ]
    });
    let r = s.only(kind == 2, "layout = hex", |s| {
        s.ask("rings", &rings, Num(RINGS, ""))
    });
    // numbers of another layout say how many elements there were
    let old = match (n, nx, ny, r) {
        (Some(n), ..) => Layout::Line { n },
        (_, None, None, Some(rings)) => Layout::Hex { rings },
        (_, None, None, None) => *now,
        _ => Layout::Grid {
            nx: nx.unwrap_or(8),
            ny: ny.unwrap_or(8),
        },
    };
    let made = if kind == of(&old) {
        old
    } else {
        layouts(&old)[kind].2
    };
    match made {
        Layout::Line { n } if n > *LINE.end() => {
            if s.is_new("elements") {
                s.refuse("elements", &format!("of a line are at most {}", LINE.end()));
            }
            Layout::Line { n: *LINE.end() }
        }
        other => other,
    }
}

/// The medium, and the one its button was meant for if only the name changes.
fn medium(now: &Medium, s: &mut Fields) -> (Medium, Option<Medium>) {
    let words = [
        (0, "air"),
        (1, "water"),
        (2, "soft-tissue"),
        (3, "steel"),
        (4, "aluminium"),
    ];
    let mut kind = s.get("name", place(now, MEDIA), OneOf(&words));
    let picked = s.is_alone("name").then_some(MEDIA[kind]);
    if picked.is_some() {
        // the rest is still about the old one
        let was = s.was_word("name");
        let old = words.iter().find(|w| Some(w.1) == was);
        kind = old.map_or(kind, |w| w.0);
    }
    let (mut temp, mut wet) = (20.0, 0.5);
    match *now {
        Medium::Air { temp_c, humidity } => (temp, wet) = (temp_c, humidity),
        Medium::Water { temp_c } => temp = temp_c,
        _ => {}
    }
    let range = if kind == 1 { WATER_C } else { AIR_C };
    let temp = s.only(kind < 2, "name = air or water", |s| {
        // a medium takes over the temperature of the last one
        let both = *AIR_C.start()..=*WATER_C.end();
        let t = s.get("temperature_c", temp, Num(both, "°C"));
        if s.is_new("temperature_c") && !range.contains(&t) {
            let (lo, hi) = range.clone().into_inner();
            s.refuse(
                "temperature_c",
                &format!("must be between {lo} and {hi} °C"),
            );
        }
        t.clamp(*range.start(), *range.end())
    });
    let wet = s.only(kind == 0, "name = air", |s| {
        s.get("humidity", wet, Num(HUMIDITY, ""))
    });
    let medium = match MEDIA[kind] {
        Medium::Air { .. } => Medium::Air {
            temp_c: temp,
            humidity: wet,
        },
        Medium::Water { .. } => Medium::Water { temp_c: temp },
        other => other,
    };
    (medium, picked)
}

/// A point in front of the array, metres.
fn point(key: &str, now: V3, s: &mut Fields) -> Option<V3> {
    struct Point;
    impl Rule<V3> for Point {
        fn write(&self, p: &V3) -> Value {
            let aside = |x: f64| Num(ASIDE, "").write(&x);
            let z = Num(HEIGHT, "").write(&p[2]);
            Value::Array(vec![aside(p[0]), aside(p[1]), z])
        }

        fn read(&self, given: &Value) -> Option<V3> {
            let any = Each(Num(-*HEIGHT.end()..=*HEIGHT.end(), ""));
            let p: V3 = any.read(given)?;
            let aside = p[..2].iter().all(|x| ASIDE.contains(x));
            (aside && HEIGHT.contains(&p[2])).then_some(p)
        }

        fn allowed(&self) -> String {
            let (x, z) = (ASIDE.end(), HEIGHT.end());
            format!("[x, y, z] in metres, with x and y up to ±{x} and z above 0, up to {z}")
        }
    }
    s.ask(key, &now, Point)
}

/// The law, with what the table leaves out derived as in the panel.
fn law(c: &Config, s: &mut Fields) -> Law {
    let words = [
        (0, "flat"),
        (1, "steer"),
        (2, "focus"),
        (3, "twin"),
        (4, "vortex"),
        (5, "bottle"),
        (6, "two-foci"),
    ];
    let of = |l: &Law| {
        let c = Config {
            law: *l,
            ..c.clone()
        };
        place(l, laws(&c).map(|k| k.2))
    };
    let kind = s.get("law", of(&c.law), OneOf(&words));
    let (mut to, mut to_2) = (c.law.target().unwrap_or_default(), [0.0; 3]);
    let (mut tilt, mut turn, mut twist) = (0.0, 0.0, 1);
    match c.law {
        Law::Steer { theta, phi } => (tilt, turn) = (theta, phi),
        Law::Vortex { charge, .. } => twist = charge,
        Law::TwoFoci { a, b } => (to, to_2) = (a, b),
        _ => {}
    }
    let at = s.only(kind > 1, "a law that has a target", |s| {
        point("target", to, s)
    });
    let b = s.only(kind == 6, "law = two-foci", |s| point("target_2", to_2, s));
    let (theta, phi) = s.only(kind == 1, "law = steer", |s| {
        let off = Degrees(-FRAC_PI_2..=FRAC_PI_2);
        (
            s.ask("off_axis_deg", &tilt, off),
            s.ask("azimuth_deg", &turn, Degrees(-PI..=PI)),
        )
    });
    let charge = s.only(kind == 4, "law = vortex", |s| {
        s.get("turns", twist, Num(TURNS, ""))
    });
    // where it aimed before says where another law aims
    let old = match (at, b) {
        (Some(a), Some(b)) => Law::TwoFoci { a, b },
        (Some(at), None) => Law::Focus { at },
        _ if theta.is_some() || phi.is_some() => Law::Steer {
            theta: theta.unwrap_or(20f64.to_radians()),
            phi: phi.unwrap_or(0.0),
        },
        // from no aim at all, as its button does
        _ if s.is_alone("law") && s.was_word("law") == Some("flat") => Law::Flat,
        _ => c.law,
    };
    if kind == of(&old) {
        return match old {
            Law::Vortex { at, .. } => Law::Vortex { at, charge },
            other => other,
        };
    }
    let c = Config {
        law: old,
        ..c.clone()
    };
    match laws(&c)[kind].2 {
        Law::Vortex { at, .. } => Law::Vortex { at, charge },
        other => other,
    }
}

fn scan(now: &Scan, size: f64, s: &mut Fields) -> Scan {
    let words = [(0, "off"), (1, "sector"), (2, "circle"), (3, "raster")];
    let list = scans(size).map(|k| k.2);
    let kind = s.get("path", place(now, list), OneOf(&words));
    // sizes left out suit the array
    let of = if kind == place(now, list) && !s.reading() {
        *now
    } else {
        list[kind]
    };
    let (mut open, mut round, mut box_, mut rows) = (0.6, 0.0, [0.0; 2], 6);
    match of {
        Scan::Off => {}
        Scan::Sector { half_angle } => open = half_angle,
        Scan::Circle { radius } => round = radius,
        Scan::Raster {
            width,
            height,
            lines,
        } => (box_, rows) = ([width, height], lines),
    }
    open = s.only(kind == 1, "path = sector", |s| {
        s.get("half_angle_deg", open, Degrees(HALF_ANGLE))
    });
    round = s.only(kind == 2, "path = circle", |s| {
        s.get("radius", round, Num(SCAN_SIZE, "m"))
    });
    let (width, height, lines) = s.only(kind == 3, "path = raster", |s| {
        (
            s.get("width", box_[0], Num(SCAN_SIZE, "m")),
            s.get("height", box_[1], Num(SCAN_SIZE, "m")),
            s.get("lines", rows, Num(SCAN_LINES, "")),
        )
    });
    match list[kind] {
        Scan::Off => Scan::Off,
        Scan::Sector { .. } => Scan::Sector { half_angle: open },
        Scan::Circle { .. } => Scan::Circle { radius: round },
        Scan::Raster { .. } => Scan::Raster {
            width,
            height,
            lines,
        },
    }
}
