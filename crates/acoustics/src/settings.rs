//! What the tab saves, and what the console can set. Parts and microphones go by their names.

use lab_ui::scene3d::{v3, Camera, Projection};
use lab_ui::settings::{
    load, save, Degrees, Each, Fields, Flag, List, Num, OneOf, Or, Table, Text,
};
use parts::{Part, Port, Scene, Shape};
use sound_solver::Method;
use std::f64::consts::PI;
use std::ops::RangeInclusive;

use crate::array_view::Way;
use crate::bodies;
use crate::setup::{
    Across, ArrayLook, Colours, Fineness, PatternLook, Setup, Show, Slice, Sound, View, Weights,
    Whence, FARTHEST, NEAREST, VIEW,
};
use crate::study_view::{span, unit, Change, Figure, Study};

pub const PLACE: RangeInclusive<f64> = -0.5..=0.5;
pub const LENGTH: RangeInclusive<f64> = 0.5e-3..=0.5;
pub const THICKNESS: RangeInclusive<f64> = 0.2e-3..=0.02;
pub const CORNER: RangeInclusive<f64> = 0.0..=0.05;
pub const DIAMETER: RangeInclusive<f64> = 0.5e-3..=0.1;
pub const HEIGHT: RangeInclusive<f64> = 0.2e-3..=0.1;
pub const RADIUS: RangeInclusive<f64> = 0.05e-3..=0.05;
pub const LIFT: RangeInclusive<f64> = 0.0..=0.05;
pub const SCALE: RangeInclusive<f64> = 1e-6..=1e3;
pub const FREQUENCY: RangeInclusive<f64> = 100.0..=250e3;
pub const TEMPERATURE: RangeInclusive<f64> = -40.0..=85.0;
pub const SPEED: RangeInclusive<f64> = 100.0..=7000.0;
pub const UNKNOWNS: RangeInclusive<usize> = 500..=40_000;
pub const RANGE_DB: RangeInclusive<f64> = 10.0..=80.0;
pub const LOADING: RangeInclusive<f64> = 3.0..=60.0;
pub const REACH: RangeInclusive<f64> = 0.0..=0.2;
pub const TILT: RangeInclusive<f64> = -PI / 2.0..=PI / 2.0;

/// Parts and microphones that a scene may have.
pub const MOST: usize = 600;
/// Corners of a board's outline.
const CORNERS: usize = 4000;

pub const METHODS: [(Method, &str); 3] = [
    (Method::Auto, "auto"),
    (Method::Processor, "processor"),
    (Method::Card, "card"),
];

/// What a part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Board,
    Block,
    Can,
    Body,
    Mic,
}

impl Kind {
    pub const WORDS: [(Kind, &'static str); 5] = [
        (Kind::Board, "board"),
        (Kind::Block, "block"),
        (Kind::Can, "can"),
        (Kind::Body, "body"),
        (Kind::Mic, "microphone"),
    ];

    pub fn of(shape: &Shape) -> Self {
        match shape {
            Shape::Board { .. } => Kind::Board,
            Shape::Block { .. } => Kind::Block,
            Shape::Can { .. } => Kind::Can,
            Shape::Body { .. } => Kind::Body,
        }
    }
}

/// A part or a microphone, with every size any of them has.
#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    x: f64,
    y: f64,
    turn: f64,
    lift: f64,
    bottom: bool,
    on: bool,
    width: f64,
    depth: f64,
    height: f64,
    thickness: f64,
    corner: f64,
    outline: Vec<[f64; 2]>,
    diameter: f64,
    radius: f64,
    file: String,
    scale: f64,
}

impl Item {
    /// Sizes for what a table leaves out.
    fn new(kind: Kind) -> Self {
        let board = kind == Kind::Board;
        Self {
            kind,
            x: 0.0,
            y: 0.0,
            turn: 0.0,
            lift: 0.0,
            bottom: false,
            on: true,
            width: if board { 0.13 } else { 0.01 },
            depth: if board { 0.085 } else { 0.01 },
            height: if kind == Kind::Can { 0.02 } else { 0.005 },
            thickness: 1.6e-3,
            corner: 0.0,
            outline: Vec::new(),
            diameter: 0.0125,
            radius: 0.5e-3,
            file: String::new(),
            scale: 1.0,
        }
    }

    fn part(p: &Part) -> Self {
        let mut out = Self {
            x: p.x,
            y: p.y,
            turn: p.turn,
            lift: p.lift,
            bottom: p.bottom,
            on: p.on,
            ..Self::new(Kind::of(&p.shape))
        };
        match &p.shape {
            Shape::Board {
                width,
                depth,
                thickness,
                corner,
                outline,
            } => {
                (out.width, out.depth) = (*width, *depth);
                (out.thickness, out.corner) = (*thickness, *corner);
                out.outline.clone_from(outline);
            }
            Shape::Block {
                width,
                depth,
                height,
            } => (out.width, out.depth, out.height) = (*width, *depth, *height),
            Shape::Can { diameter, height } => (out.diameter, out.height) = (*diameter, *height),
            Shape::Body { file, scale, .. } => {
                out.file.clone_from(file);
                out.scale = *scale;
            }
        }
        out
    }

    fn port(p: &Port) -> Self {
        Self {
            x: p.x,
            y: p.y,
            radius: p.radius,
            bottom: p.bottom,
            ..Self::new(Kind::Mic)
        }
    }

    fn walk(&self, s: &mut Fields) -> Self {
        let kind = s.get("kind", self.kind, OneOf(&Kind::WORDS));
        let of = if kind == self.kind {
            self.clone()
        } else {
            Self::new(kind)
        };
        let any = |list: &[Kind]| list.contains(&kind);
        let mut out = of.clone();
        out.x = s.get("x", of.x, Num(PLACE, "m"));
        out.y = s.get("y", of.y, Num(PLACE, "m"));
        let on = any(&[Kind::Board, Kind::Block]);
        (out.width, out.depth) = s.only(on, "kind = board or block", |s| {
            (
                s.get("width", of.width, Num(LENGTH, "m")),
                s.get("depth", of.depth, Num(LENGTH, "m")),
            )
        });
        s.only(kind == Kind::Board, "kind = board", |s| {
            out.thickness = s.get("thickness", of.thickness, Num(THICKNESS, "m"));
            out.corner = s.get("corner", of.corner, Num(CORNER, "m"));
            let rule = List(Each(Num(-0.5..=0.5, "")), CORNERS);
            out.outline = s.get("outline", of.outline, rule);
        });
        s.only(kind == Kind::Can, "kind = can", |s| {
            out.diameter = s.get("diameter", of.diameter, Num(DIAMETER, "m"));
        });
        let on = any(&[Kind::Block, Kind::Can]);
        s.only(on, "kind = block or can", |s| {
            out.height = s.get("height", of.height, Num(HEIGHT, "m"));
        });
        s.only(kind == Kind::Body, "kind = body", |s| {
            out.file = s.get("file", of.file, Text(1000));
            out.scale = s.get("scale", of.scale, Num(SCALE, ""));
        });
        s.only(kind == Kind::Mic, "kind = microphone", |s| {
            out.radius = s.get("radius", of.radius, Num(RADIUS, "m"));
        });
        let on = any(&[Kind::Block, Kind::Body]);
        s.only(on, "kind = block or body", |s| {
            out.turn = s.get("turn_deg", of.turn, Degrees(-PI..=PI));
        });
        let on = any(&[Kind::Block, Kind::Can, Kind::Body]);
        s.only(on, "kind = block, can or body", |s| {
            out.lift = s.get("lift", of.lift, Num(LIFT, "m"));
            out.on = s.get("on", of.on, Flag);
        });
        s.only(kind != Kind::Board, "a kind other than board", |s| {
            let sides = [(false, "top"), (true, "bottom")];
            out.bottom = s.get("side", of.bottom, OneOf(&sides));
        });
        out
    }

    fn put(self, name: String, scene: &mut Scene) {
        let shape = match self.kind {
            Kind::Board => Shape::Board {
                width: self.width,
                depth: self.depth,
                thickness: self.thickness,
                corner: self.corner,
                outline: self.outline,
            },
            Kind::Block => Shape::Block {
                width: self.width,
                depth: self.depth,
                height: self.height,
            },
            Kind::Can => Shape::Can {
                diameter: self.diameter,
                height: self.height,
            },
            Kind::Body => Shape::Body {
                surface: bodies::surface(&self.file),
                file: self.file,
                scale: self.scale,
            },
            Kind::Mic => {
                scene.ports.push(Port {
                    name,
                    x: self.x,
                    y: self.y,
                    radius: self.radius,
                    bottom: self.bottom,
                });
                return;
            }
        };
        scene.parts.push(Part {
            name,
            shape,
            x: self.x,
            y: self.y,
            turn: self.turn,
            lift: self.lift,
            bottom: self.bottom,
            on: self.on,
        });
    }
}

/// Usable in commands and files: letters, digits, `-` and `_`, a letter first.
pub fn fits(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.len() <= 40
        && name.chars().all(plain)
}

fn scene(now: &Scene, s: &mut Fields) -> Scene {
    let parts = now.parts.iter().map(|p| (p.name.clone(), Item::part(p)));
    let ports = now.ports.iter().map(|p| (p.name.clone(), Item::port(p)));
    let now: Vec<(String, Item)> = parts.chain(ports).collect();
    let items = s.named(&now, MOST, &Item::new(Kind::Can), Item::walk);
    let mut out = Scene::default();
    let mut boards = 0;
    for (name, item) in items {
        if !fits(&name) {
            let e = "is no name for a part: letters, digits, - and _ only, a letter first";
            s.refuse(&name, e);
        }
        boards += usize::from(item.kind == Kind::Board);
        if boards > 1 && item.kind == Kind::Board {
            s.refuse(
                &format!("{name}.kind"),
                "must be another than board; there is one already",
            );
        }
        item.put(name, &mut out);
    }
    // a body may be the whole board
    let bodies = out
        .parts
        .iter()
        .any(|p| matches!(p.shape, Shape::Body { .. }));
    if boards == 0 && !bodies && s.reading() {
        if crate::scene_view::there(&out, "board") {
            s.refuse("board.kind", "must be board: everything stands on it");
        } else {
            Item::new(Kind::Board).put("board".into(), &mut out);
        }
    }
    out
}

/// The scene with every size within the range of its setting, as a project would keep it.
pub fn held(it: &Scene) -> Result<Scene, String> {
    let table = save("scene", |s| scene(it, s));
    let blank = Scene::default();
    load("scene", Table::new(), |s| scene(&blank, s), table, false)
}

impl Setup {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let view = s.get("view", self.view, OneOf(&View::WORDS));
        let frequency = s.get("frequency", self.frequency, Num(FREQUENCY, "Hz"));
        let speed = s.get("speed_of_sound", self.speed, Or("auto", Num(SPEED, "m/s")));
        let temperature = s.get("temperature", self.temperature, Num(TEMPERATURE, "°C"));
        let fineness = s.get("detail", self.fineness, OneOf(&Fineness::WORDS));
        let counts = (fineness == Fineness::Limit, "detail = limit");
        let unknowns = s.counts(counts, |s| {
            s.get("unknowns", self.unknowns, Num(UNKNOWNS, ""))
        });
        let method = s.get("solve_on", self.method, OneOf(&METHODS));
        let sound = s.get("sound", self.sound, OneOf(&Sound::WORDS));
        let mic = s.get("microphone", self.mic.clone(), Text(40));
        let mut turned = false;
        let mut out = Self {
            view,
            frequency,
            temperature,
            speed,
            fineness,
            unknowns,
            method,
            sound,
            mic,
            show: s.group("show", |s| show(&self.show, s)),
            slice: s.group("slice", |s| {
                turned = s.is_alone("plane");
                slice(&self.slice, s)
            }),
            pattern: s.group("pattern", |s| pattern(&self.pattern, s)),
            array: s.group("array", |s| array(&self.array, s)),
            study: s.group("study", |s| study(&self.study, s)),
            clock: s.group("clock", |s| self.clock.settings(s)),
            camera: s.group("camera", |s| camera(&self.camera, s)),
            turntable: s.group("turntable", |s| turntable(&self.turntable, s)),
            scene: scene(&self.scene, s),
        };
        if out.chosen().is_none() && !out.mic.is_empty() && s.is_new("microphone") {
            let names = out.scene.ports.iter().take(20).map(|p| p.name.as_str());
            let names: Vec<_> = names.collect();
            let e = if names.is_empty() {
                "has none to choose from".to_owned()
            } else {
                format!("must be one of {}", names.join(", "))
            };
            s.refuse("microphone", &e);
        }
        out.settle();
        if turned {
            // as the buttons for the plane do
            out.slice.at = out.slice_through_mic();
        }
        out
    }
}

fn show(o: &Show, s: &mut Fields) -> Show {
    Show {
        surface: s.get("surface", o.surface, Flag),
        colours: s.get("colours", o.colours, OneOf(&Colours::WORDS)),
        range_db: s.get("range_db", o.range_db, Num(RANGE_DB, "dB")),
        mesh: s.get("mesh", o.mesh, Flag),
        names: s.get("names", o.names, Flag),
    }
}

fn slice(o: &Slice, s: &mut Fields) -> Slice {
    Slice {
        on: s.get("on", o.on, Flag),
        across: s.get("plane", o.across, OneOf(&Across::WORDS)),
        at: s.get("at", o.at, Num(PLACE, "m")),
        reach: s.get("reach", o.reach, Num(REACH, "m")),
        tiles: s.get("tiles", o.tiles, Flag),
    }
}

fn pattern(o: &PatternLook, s: &mut Fields) -> PatternLook {
    let looks = [(true, "balloon"), (false, "map")];
    PatternLook {
        balloon: s.get("look", o.balloon, OneOf(&looks)),
        range_db: s.get("range_db", o.range_db, Num(RANGE_DB, "dB")),
        plate: s.get("plate", o.plate, Flag),
    }
}

fn array(o: &ArrayLook, s: &mut Fields) -> ArrayLook {
    ArrayLook {
        angle: s.get("echo_deg", o.angle, Degrees(TILT)),
        tilt: s.get("tilt_deg", o.tilt, Degrees(TILT)),
        plain: s.get("plain", o.plain, Flag),
        calibrated: s.get("calibrated", o.calibrated, Flag),
        sharp: s.get("sharp", o.sharp, Flag),
        ideal: s.get("ideal", o.ideal, Flag),
        echoes: s.get("echoes", o.echoes, OneOf(&Whence::WORDS)),
        weights: s.get("weights", o.weights, OneOf(&Weights::WORDS)),
        loading: s.get("noise_db", o.loading, Num(LOADING, "dB")),
        range_db: s.get("range_db", o.range_db, Num(RANGE_DB, "dB")),
    }
}

/// Sizes that one study changes.
pub const CHANGES: usize = 12;
pub const RUNS: RangeInclusive<usize> = 1..=20_000;
pub const COUNT: RangeInclusive<usize> = 2..=200;

fn study(o: &Study, s: &mut Fields) -> Study {
    let kinds = [(false, "sweep"), (true, "random")];
    let random = s.get("kind", o.random, OneOf(&kinds));
    let counts = (random, "kind = random");
    let (runs, seed) = s.counts(counts, |s| {
        (
            s.get("runs", o.runs, Num(RUNS, "")),
            s.get("seed", o.seed, Num(0..=1_000_000, "")),
        )
    });
    let way = s.get("method", o.way, OneOf(&Way::WORDS));
    let calibration = [(false, "drawing"), (true, "each-board")];
    let counts = (way != Way::Plain, "method = calibrated or sharp");
    let each = s.counts(counts, |s| {
        s.get("calibrated_on", o.each, OneOf(&calibration))
    });
    let blank = Study::default().sizes.remove(0);
    Study {
        random,
        runs,
        seed,
        way,
        each,
        figure: s.get("figure", o.figure, OneOf(&Figure::WORDS)),
        sizes: s.list("sizes", &o.sizes, CHANGES, &blank, change),
    }
}

fn change(o: &Change, s: &mut Fields) -> Change {
    let name = s.get("name", o.name.clone(), Text(60));
    let (own, _, _) = unit(&name);
    let was = s.was_word("name").map(|n| unit(n).0);
    // another kind of size by name alone: its numbers start anew
    let anew = was.is_some_and(|w| w != own);
    let near = Change::near(&name, None);
    let of = if own == unit(&o.name).0 { o } else { &near };
    let mut get = |key: &str, now: f64, new: f64, range: RangeInclusive<f64>| {
        if anew && !s.is_new(key) {
            s.get(key, now, Num(f64::MIN..=f64::MAX, ""));
            return new;
        }
        s.get(key, now, Num(range, own))
    };
    let all = span(&name);
    Change {
        from: get("from", of.from, near.from, all.clone()),
        to: get("to", of.to, near.to, all.clone()),
        spread: get("spread", of.spread, near.spread, 0.0..=*all.end()),
        count: s.get("count", o.count, Num(COUNT, "")),
        name,
    }
}

fn angles(c: &Camera, s: &mut Fields) -> Camera {
    let mut out = *c;
    let turn = std::f32::consts::TAU;
    let pitch = Degrees(-Camera::PITCH_MAX..=Camera::PITCH_MAX);
    out.yaw = s.get("yaw_deg", c.plain_yaw(), Degrees(-turn..=turn));
    out.pitch = s.get("pitch_deg", c.pitch, pitch);
    out
}

fn turntable(c: &Camera, s: &mut Fields) -> Camera {
    let mut out = angles(c, s);
    let range = Num(c.min_distance..=c.max_distance, "");
    out.distance = s.get("distance", c.distance, range);
    let near = Each(Num(-50.0..=50.0, ""));
    let [x, y, z] = s.get("target", [c.target.x, c.target.y, c.target.z], near);
    out.target = v3(x, y, z);
    out
}

fn camera(c: &Camera, s: &mut Fields) -> Camera {
    let mut out = angles(c, s);
    let metres = |x: f32| f64::from(x) / f64::from(VIEW);
    let view = |x: f64| (x * f64::from(VIEW)) as f32;
    let range = Num(metres(NEAREST)..=metres(FARTHEST), "m");
    let target = [c.target.x, c.target.y, c.target.z].map(metres);
    let [x, y, z] = s.get("target", target, Each(Num(-10.0..=10.0, "m")));
    out.target = v3(view(x), view(y), view(z));
    out.distance = view(s.get("distance", metres(c.distance), range));
    out.projection = s.get("projection", c.projection, OneOf(&Projection::WORDS));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(m: &Setup) -> Table {
        save("acoustics", |s| m.settings(s))
    }

    fn read(m: &Setup, given: Table) -> Result<Setup, String> {
        let blank = Setup::default();
        load("acoustics", table(m), |s| blank.settings(s), given, false)
    }

    /// Any number of parts of every kind, out and in again.
    #[test]
    fn a_scene_survives_a_file() {
        let mut m = Setup::default();
        for i in (0..40).rev() {
            let name = format!("j{i}");
            let shape = Shape::Block {
                width: 0.01,
                depth: 0.002 * f64::from(i + 1),
                height: 0.004,
            };
            let mut p = Part::new(&name, shape, 0.001 * f64::from(i), 0.0);
            (p.turn, p.bottom, p.on) = (0.1 * f64::from(i % 5), i % 2 == 0, i % 3 == 0);
            m.scene.parts.push(p);
        }
        m.settle();
        let text = table(&m).to_string();
        let back = read(&Setup::default(), text.parse().unwrap()).unwrap();
        let near = |a: &Scene, b: &Scene| {
            assert_eq!(a.names(), b.names());
            for n in a.names() {
                let (x, y) = (a.get(&n).unwrap(), b.get(&n).unwrap());
                assert!((x - y).abs() < 1e-15, "{n}: {x} {y}");
            }
        };
        near(&back.scene, &m.scene);
        assert_eq!(table(&back), table(&m));
        // fewer than the default has
        let few = "[plate]\nkind = 'board'\nwidth = 0.02\n[p]\nkind = 'microphone'";
        let back = read(&m, few.parse().unwrap()).unwrap();
        assert_eq!((back.scene.parts.len(), back.scene.ports.len()), (1, 1));
        assert_eq!(back.mic, "p");
    }

    #[test]
    fn a_plane_set_by_hand_goes_through_the_microphone() {
        let blank = Setup::default();
        let set = |plane: &str, at: f64, by_hand: bool| {
            let mut t = table(&blank);
            let slice = t["slice"].as_table_mut().unwrap();
            slice.insert("plane".into(), plane.into());
            slice.insert("at".into(), at.into());
            let new = load(
                "acoustics",
                table(&blank),
                |s| blank.settings(s),
                t,
                by_hand,
            );
            new.unwrap().slice.at
        };
        let old = blank.slice.at;
        assert_eq!(set("x-y", old, true), 0.01, "over the board, not in it");
        assert_eq!(set("y-z", old, true), blank.scene.get("m8.x").unwrap());
        assert_eq!(set("x-y", old, false), old, "a file says where it is");
    }

    #[test]
    fn faults_go_by_the_name_of_the_part() {
        let m = Setup::default();
        let e = |text: &str| read(&m, text.parse().unwrap()).unwrap_err();
        let board = "[board]\nkind = 'board'\n";
        let said = e(&format!("{board}[c1]\nx = 3"));
        assert!(
            said.starts_with("acoustics.c1.x must be between -0.5 and 0.5 m"),
            "{said}"
        );
        let said = e(&format!("{board}[c1]\nkind = 'can'\nwidth = 0.01"));
        assert!(
            said.contains("only counts with kind = board or block"),
            "{said}"
        );
        let said = e(&format!("{board}[b]\nkind = 'board'"));
        assert!(said.contains("there is one already"), "{said}");
        let said = e("[board]\nkind = 'can'");
        assert!(
            said.contains("acoustics.board.kind must be board"),
            "{said}"
        );
        let bare = read(&m, "[c1]\nkind = 'can'".parse().unwrap()).unwrap();
        assert!(bare.scene.get("board.width").is_some(), "a new one");
        let said = e(&format!("{board}['a.b']\nkind = 'can'"));
        assert!(said.contains("is no name for a part"), "{said}");
        let said = e("microphone = 'm99'");
        assert!(said.contains("microphone must be one of m1, m2"), "{said}");
    }
}
