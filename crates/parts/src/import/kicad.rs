//! A KiCad board file as a scene.

use super::apart;
use super::heights::{self, Source};
use super::model::{self, Move};
use super::outline::{self, bounds, Curve};
use super::sexpr::{Node, Reader};
use crate::curve::{area, inside, Loop};
use crate::plane::{away, P2};
use crate::{Part, Port, Scene, Shape, V3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const MM: f64 = 1e-3;
/// Boards have nothing further out than 10 m.
const WORLD: f64 = 1e4;
/// The outline follows the drawn one within this, if that takes no more than `CORNERS`.
const COARSE: f64 = 0.05;
const CORNERS: usize = 3000;
/// Most points of all lines on Edge.Cuts. Joining lines takes longer than drawing them, so each
/// counts for `PIECE` at least.
const POINTS: usize = 1_000_000;
const PIECE: usize = 10;
/// Parts lower than this are in the scene but off, metres.
const LOW: f64 = 1e-3;
/// Points of 3-D models that are kept.
const MODELS: usize = 20_000_000;

/// Turns counter-clockwise by degrees; exact for quarter turns.
fn turned(p: P2, degrees: f64) -> P2 {
    let (s, c) = match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        d => d.to_radians().sin_cos(),
    };
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

fn sane(p: P2) -> Option<P2> {
    (p[0].abs() < WORLD && p[1].abs() < WORLD).then_some(p)
}

/// A point of the file, with y turned up.
fn point(n: &Node, head: &str) -> Option<P2> {
    n.point(head).and_then(|p| sane([p[0], -p[1]]))
}

fn scalar(n: &Node, head: &str) -> Option<f64> {
    n.find(head)?.numbers().first().copied()
}

/// `yes`, or the bare word of older files.
fn flag(n: &Node, word: &str) -> bool {
    let told = n.value(word).is_some_and(|v| v == "yes" || v == "true");
    told || n.list().iter().skip(1).any(|c| c.text() == Some(word))
}

/// One `gr_…` or `fp_…` drawing.
fn drawing(n: &Node) -> Option<Curve> {
    let (_, kind) = n.head().split_once('_')?;
    let start = || point(n, "start");
    let end = || point(n, "end");
    Some(match kind {
        "line" => Curve::open(vec![start()?, end()?]),
        "arc" => match (point(n, "mid"), scalar(n, "angle")) {
            (Some(mid), _) => Curve::arc(start()?, mid, end()?),
            // until KiCad 5: centre, start and an angle, clockwise on the screen
            (None, Some(a)) => Curve::sweep(start()?, end()?, -a.to_radians(), None),
            _ => return None,
        },
        "circle" => {
            let c = point(n, "center")?;
            Curve::circle(c, away(c, end()?))
        }
        "rect" => rectangle(start()?, end()?, scalar(n, "radius").unwrap_or(0.0)),
        "poly" => Curve::loops(points(n.find("pts")?)),
        "curve" => match points(n.find("pts")?)[..] {
            [a, b, c, d] => Curve::bezier([a, b, c, d]),
            _ => return None,
        },
        "ellipse" | "ellipse_arc" => {
            let c = point(n, "center")?;
            let (a, b) = (scalar(n, "major_radius")?, scalar(n, "minor_radius")?);
            let lean = scalar(n, "rotation_angle").unwrap_or(0.0);
            let whole = kind == "ellipse";
            let from = scalar(n, "start_angle").unwrap_or(0.0);
            let to = scalar(n, "end_angle").unwrap_or(360.0);
            let sweep = if whole {
                360.0
            } else {
                (to - from).rem_euclid(360.0)
            };
            let steps = if whole { 71 } else { 72 };
            let at = |i: i32| {
                let t = (from + sweep * f64::from(i) / 72.0).to_radians();
                // angles run clockwise on the screen
                let p = turned([a * t.cos(), -b * t.sin()], -lean);
                sane([c[0] + p[0], c[1] + p[1]])
            };
            let p: Option<Vec<P2>> = (0..=steps).map(at).collect();
            Curve {
                points: p?,
                closed: whole,
                circle: None,
            }
        }
        _ => return None,
    })
}

fn rectangle(a: P2, b: P2, r: f64) -> Curve {
    let (lo, hi) = (
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    );
    let r = r.clamp(0.0, 0.5 * (hi[0] - lo[0]).min(hi[1] - lo[1]));
    let corners = [
        (hi[0], lo[1]),
        (hi[0], hi[1]),
        (lo[0], hi[1]),
        (lo[0], lo[1]),
    ];
    if r < 1e-3 {
        return Curve::loops(corners.map(|(x, y)| [x, y]).to_vec());
    }
    let signs = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
    let mut out = Vec::new();
    for (k, ((x, y), (sx, sy))) in corners.into_iter().zip(signs).enumerate() {
        let c = [x - sx * r, y - sy * r];
        let from = turned([r, 0.0], 90.0 * (k as f64 - 1.0));
        let arc = Curve::sweep(c, [c[0] + from[0], c[1] + from[1]], 0.5 * PI, None);
        out.extend(arc.points);
    }
    Curve::loops(out)
}

/// `(pts (xy 1 2) (arc (start …) (mid …) (end …)) …)`
fn points(pts: &Node) -> Vec<P2> {
    let mut out = Vec::new();
    for n in pts.list() {
        if out.len() > POINTS {
            break;
        }
        match n.head() {
            "xy" => {
                if let [x, y, ..] = n.numbers()[..] {
                    out.extend(sane([x, -y]));
                }
            }
            "arc" => {
                let p = [point(n, "start"), point(n, "mid"), point(n, "end")];
                if let [Some(a), Some(m), Some(b)] = p {
                    out.extend(Curve::arc(a, m, b).points);
                }
            }
            _ => {}
        }
    }
    out
}

struct Pad {
    /// In the footprint's own frame, as everything here.
    at: P2,
    size: P2,
    /// Degrees against the footprint.
    angle: f64,
    drill: f64,
    plated: bool,
    /// Centre and inner radius of a ring drawn as a pad.
    ring: Option<(P2, f64)>,
}

struct Model<'a> {
    path: String,
    offset: V3,
    scale: V3,
    rotate: V3,
    inner: Option<&'a Node<'a>>,
}

/// What a layer shows of a part: how far its lines reach, and the largest circle.
#[derive(Default)]
struct Layer {
    span: Option<(P2, P2)>,
    circle: Option<(P2, f64)>,
}

impl Layer {
    fn add(&mut self, c: &Curve) {
        let ends = self.span.iter().flat_map(|(lo, hi)| [lo, hi]);
        self.span = bounds(ends.chain(&c.points));
        let larger = |c: &(P2, f64)| self.circle.is_none_or(|old| c.1 >= old.1);
        self.circle = c.circle.filter(larger).or(self.circle);
    }

    fn is_empty(&self) -> bool {
        self.span.is_none()
    }

    /// Middle, width and depth.
    fn extent(&self) -> Option<(P2, f64, f64)> {
        let (a, b) = self.span?;
        let (w, d) = (b[0] - a[0], b[1] - a[1]);
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        (w > 0.2 && d > 0.2).then_some((mid, w, d))
    }
}

struct Foot<'a> {
    reference: String,
    value: String,
    /// Library and name, `Capacitor_THT:CP_Radial_D12.5mm_P5.00mm`.
    library: String,
    about: String,
    at: P2,
    angle: f64,
    bottom: bool,
    fitted: bool,
    /// Not in the list of parts to place, or on the board only.
    no_part: bool,
    fab: Layer,
    yard: Layer,
    silk: Layer,
    /// Its lines on Edge.Cuts.
    cuts: Vec<&'a Node<'a>>,
    pads: Vec<Pad>,
    models: Vec<Model<'a>>,
    said: Option<f64>,
}

impl<'a> Foot<'a> {
    fn new(n: &'a Node<'a>, version: f64) -> Option<Self> {
        let place = n.find("transform");
        let at = match place {
            Some(t) => point(t, "translate")?,
            None => point(n, "at")?,
        };
        let angle = match place {
            Some(t) => scalar(t, "rotate").unwrap_or(0.0),
            None => n.find("at")?.numbers().get(2).copied().unwrap_or(0.0),
        };
        let field = |name: &str| {
            let new = n.all("property").find(|p| p.word() == Some(name));
            let low = name.to_lowercase();
            let old = n.all("fp_text").find(|t| t.word() == Some(&low));
            let text = new.or(old).and_then(|p| p.list().get(2)?.text());
            text.unwrap_or("").trim().to_string()
        };
        let attr = |w: &str| {
            n.all("attr")
                .any(|a| a.list().iter().any(|x| x.text() == Some(w)))
        };
        let mut out = Foot {
            reference: field("Reference"),
            value: field("Value"),
            library: n.word().unwrap_or("").to_string(),
            about: format!(
                "{} {}",
                n.value("descr").unwrap_or(""),
                n.value("tags").unwrap_or("")
            ),
            at,
            angle: if angle.abs() < 1e6 { angle } else { 0.0 },
            bottom: n.value("layer") == Some("B.Cu"),
            fitted: !attr("dnp") && !flag(n, "dnp"),
            no_part: attr("exclude_from_pos_files") || attr("board_only"),
            fab: Layer::default(),
            yard: Layer::default(),
            silk: Layer::default(),
            cuts: Vec::new(),
            pads: Vec::new(),
            models: Vec::new(),
            said: scalar(n, "height"),
        };
        for name in ["Height", "HEIGHT", "height"] {
            let digits = field(name);
            let digits = digits.trim_end_matches("mm").trim();
            out.said = out.said.or(digits.parse().ok());
        }
        for c in n.list() {
            let head = c.head();
            if head.starts_with("fp_") && !head.contains("text") {
                let layers = c.find("layer").or(c.find("layers"));
                let layer = layers.and_then(Node::word).unwrap_or("");
                let place = match layer {
                    "Edge.Cuts" => {
                        out.cuts.push(c);
                        continue;
                    }
                    l if l.ends_with(".Fab") => &mut out.fab,
                    l if l.ends_with(".CrtYd") || l.ends_with(".Courtyard") => &mut out.yard,
                    l if l.ends_with(".SilkS") || l.ends_with(".Silkscreen") => &mut out.silk,
                    _ => continue,
                };
                if let Some(curve) = drawing(c) {
                    place.add(&curve);
                }
            } else if head == "pad" {
                out.pads.extend(pad(c, out.angle, version));
            } else if head == "model" {
                out.model(c, n);
            }
        }
        out.said = out.said.filter(|h| (0.01..=200.0).contains(h));
        Some(out)
    }

    fn model(&mut self, c: &'a Node<'a>, n: &'a Node<'a>) {
        if flag(c, "hide") {
            return;
        }
        let xyz = |head: &str, or: f64| {
            let inner = c.find(head).and_then(|h| h.find("xyz"));
            match inner.map(Node::numbers).unwrap_or_default()[..] {
                [x, y, z] => [x, y, z],
                _ => [or; 3],
            }
        };
        // KiCad 11 can draw a body itself
        if c.value("type") == Some("extruded") {
            self.said = self.said.or(scalar(c, "overall_height"));
            return;
        }
        // until KiCad 5 the shift was in inches and called `at`
        let old = xyz("at", 0.0).map(|v| v * 25.4);
        let offset = match c.find("offset") {
            Some(_) => xyz("offset", 0.0),
            None => old,
        };
        self.models.extend(c.word().map(|path| Model {
            path: path.to_string(),
            offset,
            scale: xyz("scale", 1.0),
            rotate: xyz("rotate", 0.0),
            inner: n.find("embedded_files"),
        }));
    }

    /// From the footprint's frame to the board's.
    fn place(&self, p: P2) -> P2 {
        let q = turned(p, self.angle);
        [self.at[0] + q[0], self.at[1] + q[1]]
    }

    fn name(&self) -> &str {
        self.library.rsplit(':').next().unwrap_or("")
    }

    /// Holes, marks and texts drawn as footprints.
    fn is_nothing(&self) -> bool {
        const NOT: [&str; 14] = [
            "MountingHole",
            "Fiducial",
            "TestPoint",
            "TestPad",
            "NetTie",
            "Net-Tie",
            "SolderJumper",
            "SolderWirePad",
            "Symbol:",
            "Logo",
            "LOGO",
            "logo",
            "kibuzzard",
            "Connector_PCBEdge",
        ];
        let bare = self.models.is_empty() && self.fab.is_empty() && self.said.is_none();
        // copper alone, such as a filter or an antenna drawn as a footprint
        let copper = self.yard.is_empty() && self.silk.is_empty();
        NOT.iter().any(|w| self.library.contains(w))
            || bare && (self.no_part || self.pads.is_empty() || copper)
    }

    fn is_microphone(&self) -> bool {
        const NAMES: [&str; 19] = [
            "SPH0", "SPU0", "SPK0", "SPM0", "SPW0", "SPV0", "SPG0", "ICS-4", "ICS4", "IM6", "IM7",
            "INMP", "ADMP", "MP34D", "MP23", "IMP34D", "T3902", "T5838", "VM30",
        ];
        let r = self.reference.to_uppercase();
        let letters: String = r.chars().take_while(char::is_ascii_alphabetic).collect();
        if matches!(&letters[..], "MK" | "MIC") {
            return true;
        }
        if !matches!(
            &letters[..],
            "" | "M" | "U" | "IC" | "A" | "S" | "X" | "MEMS"
        ) {
            return false;
        }
        let value = self.value.to_uppercase();
        let name = self.name().to_uppercase();
        let part = |s: &str| NAMES.iter().any(|n| s.starts_with(n));
        let word = |s: &str| {
            let s = s.to_lowercase();
            s.contains("microphone") && !s.contains("preamp") && !s.contains("amplifier")
        };
        part(&value)
            || name.split(['_', '-']).any(part)
            || self.library.starts_with("Sensor_Audio:")
            || word(&self.value)
            || word(&self.library)
            || word(&self.about)
    }
}

fn pad(n: &Node, turn: f64, version: f64) -> Option<Pad> {
    let at = n.find("at")?.numbers();
    let (x, y) = (*at.first()?, *at.get(1)?);
    let size = n.point("size").and_then(sane)?;
    // from KiCad 11 on the angle is the pad's own, before it includes the footprint's
    let own = at.get(2).copied().unwrap_or(0.0);
    let angle = if version >= 20_260_616.0 {
        own
    } else {
        own - turn
    };
    let at = sane([x, -y])?;
    let mut ring = None;
    for p in n.find("primitives").map_or(&[][..], Node::list) {
        if p.head() == "gr_circle" && p.value("fill").is_none_or(|f| f == "no" || f == "none") {
            if let Some(Curve {
                circle: Some((c, r)),
                ..
            }) = drawing(p)
            {
                let c = turned(c, angle);
                let wide = scalar(p, "width").unwrap_or(0.0);
                ring = Some(([at[0] + c[0], at[1] + c[1]], (r - 0.5 * wide).max(0.1)));
            }
        }
    }
    Some(Pad {
        at,
        size,
        angle,
        drill: scalar(n, "drill").unwrap_or(0.0).clamp(0.0, 100.0),
        plated: !n.list().iter().any(|c| c.text() == Some("np_thru_hole")),
        ring,
    })
}

enum Body {
    Can { at: P2, d: f64 },
    Block { at: P2, w: f64, d: f64 },
}

/// The body's plan and the layer it was read from.
fn body(f: &Foot) -> Option<(Body, &'static str)> {
    let pads = || {
        let corners = f.pads.iter().flat_map(|p| {
            [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(i, j)| {
                let q = turned([0.5 * i * p.size[0], 0.5 * j * p.size[1]], p.angle);
                [p.at[0] + q[0], p.at[1] + q[1]]
            })
        });
        let mut all = Layer::default();
        all.add(&Curve::open(corners.collect()));
        all.extent()
    };
    // the yard keeps 0.25 mm clear of the body on every side as a rule
    let yard = || {
        let (c, w, d) = f.yard.extent()?;
        Some((c, (w - 0.5).max(0.3), (d - 0.5).max(0.3)))
    };
    let ((at, w, d), from) = (f.fab.extent().map(|e| (e, "drawing")))
        .or_else(|| yard().map(|e| (e, "courtyard")))
        .or_else(|| pads().map(|e| (e, "pads")))
        .or_else(|| f.silk.extent().map(|e| (e, "silk screen")))?;

    // the drawing of a lying round part has its wires on it
    let lying = f.name().contains("Axial") && f.name().contains("Horizontal");
    let sizes = [heights::after(f.name(), "L"), heights::after(f.name(), "D")];
    let (w, d) = match sizes {
        [Some(long), Some(thick)] if lying => (w.min(long), d.min(thick)),
        _ => (w, d),
    };

    let round = |l: &Layer| l.circle.map(|(c, r)| (c, 2.0 * r));
    let name = f.name();
    let named = heights::named_can(name);
    let wide = w.max(d);
    let fits = |c: &(P2, f64)| c.1 >= 0.85 * wide && c.1 <= 1.2 * wide;
    let circle = round(&f.fab).filter(fits).or_else(|| {
        let silk = round(&f.silk).filter(fits);
        silk.filter(|_| named || f.fab.is_empty())
    });
    let written = heights::named_diameter(name).filter(|_| named);
    match (circle, written) {
        // the name is exact, silk goes round the body
        (Some((c, drawn)), Some(d)) if (d / drawn - 1.0).abs() < 0.15 => {
            Some((Body::Can { at: c, d }, from))
        }
        (Some((c, d)), _) => Some((Body::Can { at: c, d }, from)),
        (None, Some(d)) => Some((Body::Can { at, d }, "name")),
        _ => Some((Body::Block { at, w, d }, from)),
    }
}

/// Finds and reads 3-D models, each once.
struct Models<'a> {
    folder: PathBuf,
    libraries: Vec<PathBuf>,
    named: HashMap<String, String>,
    board: Option<&'a Node<'a>>,
    read: HashMap<String, Option<Rc<Vec<V3>>>>,
    /// Points in `read`.
    kept: usize,
    found: usize,
    missing: usize,
}

impl<'a> Models<'a> {
    fn new(path: &Path, board: Option<&'a Node<'a>>) -> Self {
        let fixed = [
            "/usr/share/kicad/3dmodels",
            "/usr/local/share/kicad/3dmodels",
            "/var/lib/flatpak/runtime/org.kicad.KiCad.Library.Packages3D/x86_64/stable/active/files",
            "/usr/share/kicad/modules/packages3d",
            "/Applications/KiCad/KiCad.app/Contents/SharedSupport/3dmodels",
        ];
        // a board of KiCad 6 names KICAD6_3DMODEL_DIR; the library of any later one will do
        let named = super::tools::kicad_paths();
        let env = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v)));
        let told = named.iter().map(|(k, v)| (k.clone(), v.into()));
        let ours = env.chain(told).filter(|(k, _)| k.ends_with("_3DMODEL_DIR"));
        let ours: Vec<PathBuf> = ours.map(|(_, v)| PathBuf::from(v)).collect();
        Self {
            folder: path.parent().map(Path::to_path_buf).unwrap_or_default(),
            libraries: ours.into_iter().chain(fixed.map(PathBuf::from)).collect(),
            named,
            board,
            read: HashMap::new(),
            kept: 0,
            found: 0,
            missing: 0,
        }
    }

    /// Where a model may lie, best first.
    fn places(&self, path: &str) -> Vec<PathBuf> {
        let path = path.replace('\\', "/");
        let (name, rest) = match path.strip_prefix("${").and_then(|p| p.split_once('}')) {
            Some((name, rest)) => (Some(name), rest.trim_start_matches('/').to_string()),
            None => (None, path),
        };
        let mut out = Vec::new();
        match name {
            Some("KIPRJMOD") => out.push(self.folder.join(&rest)),
            Some(name) => {
                let told = std::env::var(name).ok();
                let told = told.or_else(|| self.named.get(name).cloned());
                out.extend(told.map(|t| Path::new(&t).join(&rest)));
            }
            None => out.push(PathBuf::from(&rest)),
        }
        if name != Some("KIPRJMOD") && !Path::new(&rest).is_absolute() {
            out.extend(self.libraries.iter().map(|l| l.join(&rest)));
        }
        // KiCad 10's own library has STEP files only, older boards ask for .wrl
        let endings = ["step", "stp", "wrl", "stpz", "step.gz", "STEP"];
        let with = |p: &PathBuf| {
            let same = std::iter::once(p.clone());
            same.chain(endings.map(|e| p.with_extension(e)))
                .collect::<Vec<_>>()
        };
        out.iter().flat_map(with).collect()
    }

    /// A file kept in the footprint or in the board, by its name.
    fn embedded(&self, m: &Model<'a>, name: &str) -> Option<&'a Node<'a>> {
        let files = [m.inner, self.board].into_iter().flatten();
        // the footprint often names the file only, the board holds it
        files
            .flat_map(|f| f.all("file"))
            .find(|f| f.value("name") == Some(name) && f.find("data").is_some())
    }

    fn points(&mut self, m: &Model<'a>) -> Option<Rc<Vec<V3>>> {
        let inner = m.path.strip_prefix("kicad-embed://");
        let file = inner.map(|name| self.embedded(m, name));
        let sum = file.flatten().and_then(|f| f.value("checksum"));
        let key = format!("{} {}", m.path, sum.unwrap_or(""));
        if let Some(known) = self.read.get(&key) {
            return known.clone();
        }
        let found = match (inner, file) {
            _ if self.kept > MODELS => None,
            (Some(name), Some(file)) => file.and_then(|f| {
                // the data may be one word or one per line
                let data = f.find("data")?.list().iter().skip(1);
                let data: String = data.filter_map(Node::text).collect();
                model::points(name, &model::embedded(&data).ok()?).ok()
            }),
            _ => {
                let file = self.places(&m.path).into_iter().find(|p| p.is_file());
                file.and_then(|f| model::read(&f).ok())
            }
        };
        self.kept += found.as_ref().map_or(0, Vec::len);
        let found = found.map(Rc::new);
        self.read.insert(key, found.clone());
        found
    }

    /// The highest point of a footprint's models above its face of the board, millimetres.
    fn top(&mut self, f: &Foot<'a>) -> Option<f64> {
        let mut top: Option<f64> = None;
        for m in &f.models {
            let Some(p) = self.points(m) else {
                self.missing += 1;
                continue;
            };
            self.found += 1;
            // KiCad's viewer: size, then turns about x, y and z against the sign, then the shift
            let [x, y, z] = m.rotate.map(|d| -d.to_radians());
            let about = |k: usize, a: f64| {
                let mut axis = [0.0; 3];
                axis[k] = 1.0;
                Move::about(axis, a)
            };
            let turn = about(2, z).after(&about(1, y)).after(&about(0, x));
            let high = |p: &V3| turn.apply([0, 1, 2].map(|k| p[k] * m.scale[k]))[2] + m.offset[2];
            let best = p.iter().map(high).fold(f64::MIN, f64::max);
            top = Some(top.map_or(best, |t| t.max(best)));
        }
        top.filter(|t| (0.05..=200.0).contains(t))
    }
}

/// Everything of the file that matters here; tracks, vias and copper areas are passed over.
struct File<'a> {
    version: f64,
    items: Vec<Node<'a>>,
}

fn read(text: &str) -> Result<File<'_>, String> {
    let mut r = Reader::new(text);
    let head = r.enter()?;
    if head != "kicad_pcb" {
        return Err(match &head[..] {
            "footprint" | "module" => "this is one footprint, not a board".into(),
            "kicad_sch" => "this is a schematic: choose the board, .kicad_pcb".into(),
            _ => "this is not a KiCad board (.kicad_pcb)".to_string(),
        });
    }
    let mut out = File {
        version: 0.0,
        items: Vec::new(),
    };
    while let Some(head) = r.next_head()? {
        let wanted = matches!(
            &head[..],
            "version" | "general" | "setup" | "footprint" | "module" | "embedded_files"
        ) || head.starts_with("gr_") && !head.contains("text");
        if !wanted {
            r.skip()?;
            continue;
        }
        let n = r.node()?;
        if head == "version" {
            out.version = n.numbers().first().copied().unwrap_or(0.0);
        }
        out.items.push(n);
    }
    Ok(out)
}

/// `12.5`, `1.6`, `4.29`: at most two places, no zeros at the end.
fn short(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn count(n: usize, one: &str, many: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        _ => format!("{n} {many}"),
    }
}

/// `mk1 to mk16` if the numbers run on, all names if not.
fn row(names: &[String]) -> String {
    let digits = |n: &String| n.len() - n.bytes().rev().take_while(u8::is_ascii_digit).count();
    let split = |n: &String| {
        let (word, number) = n.split_at(digits(n));
        number.parse::<u64>().ok().map(|v| (word.to_string(), v))
    };
    let runs = names
        .windows(2)
        .all(|w| match (split(&w[0]), split(&w[1])) {
            (Some(a), Some(b)) => a.0 == b.0 && Some(b.1) == a.1.checked_add(1),
            _ => false,
        });
    match names {
        [first, .., last] if runs && names.len() > 2 => format!("{first} to {last}"),
        _ => names.join(", "),
    }
}

/// Some names, then how many more.
fn some(names: &[String]) -> String {
    const MOST: usize = 12;
    let mut out = names[..names.len().min(MOST)].join(", ");
    if names.len() > MOST {
        out += &format!(" and {} more", names.len() - MOST);
    }
    out
}

/// What a board file gives.
pub struct Found {
    pub scene: Scene,
    pub notes: Vec<String>,
    /// The board's centre in the file, millimetres, y down.
    pub centre: P2,
}

pub fn read_board(path: &Path) -> Result<Found, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    from_text(&text, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn from_text(text: &str, path: &Path) -> Result<Found, String> {
    let file = read(text)?;
    let mut notes = Vec::new();
    let feet: Vec<Foot> = file
        .items
        .iter()
        .filter(|n| matches!(n.head(), "footprint" | "module"))
        .filter_map(|n| Foot::new(n, file.version))
        .collect();
    let (edge, holes) = edge(&file, &feet, &mut notes)?;
    let (board, mid) = board(&file, &edge, &mut notes)?;
    let mut scene = Scene {
        parts: vec![board],
        ports: Vec::new(),
    };

    let inner = file.items.iter().find(|n| n.head() == "embedded_files");
    let mut models = Models::new(path, inner);
    let mut all = Parts {
        taken: HashMap::from([("board".to_string(), 2)]),
        ..Parts::default()
    };
    let mut ears: Vec<Ear> = Vec::new();
    for f in &feet {
        let Some((plan, from)) = body(f).filter(|_| !f.is_nothing()) else {
            all.nothing += 1;
            continue;
        };
        let part = all.add(f, plan, from, mid, &mut models);
        if f.is_microphone() {
            ears.push(Ear::new(f, scene.parts.len(), &part, &holes, mid));
        }
        scene.parts.push(part);
        if scene.parts.len() > usize::from(u16::MAX) {
            return Err("the board has more than 65,535 parts".into());
        }
    }
    listen(&mut scene, ears, &mut notes);
    let changes = apart::make_room(&mut scene);
    all.tell(&scene, &models, &mut notes);
    room(&changes, &mut notes);
    over_the_edge(&scene, &edge, mid, &mut notes);
    cut_outs(&holes, &scene, mid, &mut notes);
    Ok(Found {
        scene,
        notes,
        centre: [mid[0], -mid[1]],
    })
}

/// The board as a part, and its middle in the file.
fn board(file: &File, edge: &[P2], notes: &mut Vec<String>) -> Result<(Part, P2), String> {
    let general = file.items.iter().find(|n| n.head() == "general");
    let thickness = general
        .and_then(|g| scalar(g, "thickness"))
        .filter(|t| (0.05..=20.0).contains(t));
    if thickness.is_none() {
        notes.insert(
            0,
            "The file does not say how thick the board is: 1.6 mm taken.".into(),
        );
    }
    let thick = thickness.unwrap_or(1.6);
    let (lo, hi) = bounds(edge).ok_or("the board has no size")?;
    let mid = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1])];
    let (width, depth) = (hi[0] - lo[0], hi[1] - lo[1]);
    if width < 1.0 || depth < 1.0 {
        return Err(format!(
            "the board edge is only {} x {} mm",
            short(width),
            short(depth)
        ));
    }
    let round = outline::rounded_rectangle(edge);
    let corner = round.unwrap_or(0.0);
    let mut outline = Vec::new();
    if round.is_none() {
        let one = |p: &P2| [(p[0] - mid[0]) / width, (p[1] - mid[1]) / depth];
        outline.extend(corners(edge).iter().map(one));
    }
    let shape = match (outline.len(), corner > 0.0) {
        (0, false) => "a rectangle".to_string(),
        (0, true) => format!("corners rounded by {} mm", short(corner)),
        (n, _) => format!("an outline of {n} points"),
    };
    let size = [width, depth, thick].map(short).join(" x ");
    notes.insert(0, format!("Board {size} mm, {shape}."));
    let shape = Shape::Board {
        width: width * MM,
        depth: depth * MM,
        thickness: thick * MM,
        corner: corner * MM,
        outline,
    };
    Ok((Part::new("board", shape, 0.0, 0.0), mid))
}

/// The corners of an outline that matter.
fn corners(edge: &[P2]) -> Vec<P2> {
    let mut off = COARSE;
    loop {
        let few = outline::simplify(edge, off);
        if few.len() <= CORNERS {
            return few;
        }
        off *= 2.0;
    }
}

/// All that is drawn on Edge.Cuts, on the board and in footprints.
fn cuts(file: &File, feet: &[Foot]) -> Result<Vec<Curve>, String> {
    let own = file.items.iter().map(|n| (n, None));
    let own =
        own.filter(|(n, _)| n.head().starts_with("gr_") && n.value("layer") == Some("Edge.Cuts"));
    let theirs = feet
        .iter()
        .flat_map(|f| f.cuts.iter().map(move |n| (*n, Some(f))));
    let mut out = Vec::new();
    let mut count = 0;
    for (n, foot) in own.chain(theirs) {
        let Some(mut c) = drawing(n) else { continue };
        if let Some(f) = foot {
            c.points.iter_mut().for_each(|p| *p = f.place(*p));
            c.circle = c.circle.map(|(c, r)| (f.place(c), r));
        }
        count += c.points.len().max(PIECE);
        if count > POINTS {
            return Err(
                "the board edge has too many lines to follow: more than 100,000, or \
                        1,000,000 points"
                    .into(),
            );
        }
        out.push(c);
    }
    Ok(out)
}

/// The board's edge, and the closed cuts inside it.
fn edge(
    file: &File,
    feet: &[Foot],
    notes: &mut Vec<String>,
) -> Result<(Vec<P2>, Vec<Curve>), String> {
    let cuts = cuts(file, feet)?;
    let drawn = bounds(cuts.iter().flat_map(|c| &c.points));
    let joined = outline::join(cuts);
    let mut loops = joined.loops.into_iter();
    let first = loops.next().map(|c| c.points);
    // a small closed cut beside a large open edge is a slot, not the board
    let whole = |p: &Vec<P2>| {
        let of = |b: Option<(P2, P2)>| b.map_or(0.0, |(a, b)| (b[0] - a[0]) * (b[1] - a[1]));
        of(bounds(p)) >= 0.3 * of(drawn)
    };
    let Some(edge) = first.filter(whole) else {
        let everything = || {
            let pads = feet
                .iter()
                .flat_map(|f| f.pads.iter().map(|p| f.place(p.at)));
            let all: Vec<P2> = pads.collect();
            bounds(&all).map(|(a, b)| ([a[0] - 2.0, a[1] - 2.0], [b[0] + 2.0, b[1] + 2.0]))
        };
        let (what, found) = match drawn {
            Some(b) => (
                "The board edge (Edge.Cuts) does not close: the rectangle round it is taken.",
                Some(b),
            ),
            None => (
                "The file has no board edge (Edge.Cuts): a rectangle 2 mm round all pads is taken.",
                everything(),
            ),
        };
        let (a, b) = found.ok_or("the file has neither a board edge nor parts")?;
        notes.push(what.into());
        return Ok((rectangle(a, b, 0.0).points, Vec::new()));
    };
    if joined.gap > 0.02 {
        notes.push(format!(
            "The board edge has gaps up to {} mm: closed.",
            short(joined.gap)
        ));
    }
    if !joined.loose.is_empty() {
        notes.push(format!(
            "{} on Edge.Cuts that belong to no closed edge are ignored.",
            count(joined.loose.len(), "line", "lines")
        ));
    }
    let (holes, others): (Vec<Curve>, Vec<Curve>) =
        loops.partition(|c| c.points.first().is_some_and(|&p| inside(&edge, p)));
    if !others.is_empty() {
        notes.push(format!(
            "The file holds {} more: only the largest is taken.",
            count(others.len(), "board outline", "board outlines")
        ));
    }
    // as the mesher will see it
    let sound = || Loop::free(&corners(&edge)).is_ok_and(|l| !l.tangled());
    if outline::rounded_rectangle(&edge).is_none() && !sound() {
        notes.push("The board edge crosses itself: the rectangle round it is taken.".into());
        let (a, b) = bounds(&edge).ok_or("the board has no size")?;
        return Ok((rectangle(a, b, 0.0).points, holes));
    }
    Ok((edge, holes))
}

/// What is counted and guessed while parts are read.
#[derive(Default)]
struct Parts {
    /// Names in use, and the number that the next part of that name gets.
    taken: HashMap<String, u32>,
    nothing: usize,
    /// By package and height in µm: the parts whose height is a guess, and why.
    guessed: BTreeMap<(String, i64), Vec<String>>,
    table: Vec<String>,
    stand_in: Vec<String>,
    differ: Vec<String>,
    /// Cans whose height only the footprint's text gives.
    told: Vec<String>,
    low: Vec<String>,
    unfitted: Vec<String>,
    rough: Vec<String>,
    /// Electrolytic cans with a guessed height.
    tall: HashSet<String>,
}

impl Parts {
    fn name(&mut self, f: &Foot, ear: bool) -> String {
        let plain = |c: char| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        };
        let mut name: String = f.reference.chars().take(40).map(plain).collect();
        name = name.trim_matches('_').to_string();
        if name.is_empty() {
            name = "part".into();
        }
        if name.starts_with(|c: char| c.is_ascii_digit()) {
            name.insert(0, 'p');
        }
        // m1, m2 … are the microphones' ports
        let port = name[1..].parse::<u32>().is_ok() && name.starts_with('m');
        if port {
            name += if ear { "_body" } else { "_part" };
        }
        let mut free = name.clone();
        let mut k = self.taken.get(&name).copied().unwrap_or(2);
        while self.taken.contains_key(&free) {
            free = format!("{name}_{k}");
            k += 1;
        }
        self.taken.insert(name, k);
        self.taken.entry(free.clone()).or_insert(2);
        free
    }

    fn add<'a>(
        &mut self,
        f: &Foot<'a>,
        plan: Body,
        from: &str,
        mid: P2,
        models: &mut Models<'a>,
    ) -> Part {
        let ear = f.is_microphone();
        let name = self.name(f, ear);
        let (at, w, d, is_can) = match plan {
            Body::Can { at, d } => (at, d, d, true),
            Body::Block { at, w, d } => (at, w, d, false),
        };
        let (high, source) = self.height(f, &name, is_can, (w, d), models);
        let q = f.place(at);
        let quarter = f.angle.rem_euclid(180.0);
        let (w, d, turn) = match quarter {
            0.0 => (w, d, 0.0),
            90.0 => (d, w, 0.0),
            a if a > 90.0 => (w, d, (a - 180.0).to_radians()),
            a => (w, d, a.to_radians()),
        };
        let shape = if is_can {
            Shape::Can {
                diameter: w * MM,
                height: high * MM,
            }
        } else {
            Shape::Block {
                width: w * MM,
                depth: d * MM,
                height: high * MM,
            }
        };
        let mut part = Part::new(&name, shape, (q[0] - mid[0]) * MM, (q[1] - mid[1]) * MM);
        part.turn = if is_can { 0.0 } else { turn };
        part.bottom = f.bottom;
        part.on = f.fitted && high * MM >= LOW;
        if !f.fitted {
            self.unfitted.push(name.clone());
        } else if !part.on {
            self.low.push(name.clone());
        }
        if part.on {
            match source {
                Source::Guess => {
                    let key = (f.name().to_string(), (high * 1e3) as i64);
                    self.guessed.entry(key).or_default().push(name.clone());
                }
                Source::Table => self.table.push(name.clone()),
                Source::Known => {}
            }
            if from == "pads" || from == "silk screen" {
                self.rough.push(name);
            }
        }
        part
    }

    fn height<'a>(
        &mut self,
        f: &Foot<'a>,
        name: &str,
        can: bool,
        (w, d): (f64, f64),
        models: &mut Models<'a>,
    ) -> (f64, Source) {
        if let Some(h) = f.said {
            return (h, Source::Known);
        }
        let package = f.name();
        // KiCad 10 writes "diameter=12.5mm, height=20mm" into a footprint's text
        let from_text = heights::after(&f.about, "height=").filter(|h| *h <= 100.0);
        let in_name = heights::from_name(package, can);
        let named = in_name.or(from_text);
        if let Some(h) = models.top(f) {
            // the CP_Radial models of KiCad's library (seen up to 10.0.5) are all as high as wide
            let stand_in = can && package.starts_with("CP_Radial") && (h / w - 1.0).abs() < 0.02;
            if !stand_in {
                if let Some(n) = named.filter(|n| (n / h - 1.0).abs() > 0.25 && (n - h).abs() > 0.5)
                {
                    self.differ
                        .push(format!("{name} (model {}, name {})", short(h), short(n)));
                }
                return (h, Source::Known);
            }
            self.stand_in.push(name.to_string());
        }
        if let Some(h) = named {
            if in_name.is_none() && can {
                self.told.push(format!("{name} {}", short(h)));
            }
            return (h, Source::Known);
        }
        let electrolytic = package.contains("CP_") || heights::named_can(package);
        let tantalum = package.contains("Tantal");
        if can && !tantalum && (electrolytic || f.reference.starts_with(['C', 'c'])) {
            self.tall.insert(name.to_string());
            return (heights::can(w), Source::Guess);
        }
        let coil = || {
            let is = f.reference.starts_with(['L', 'l']);
            is.then(|| heights::coil(package, w, d)).flatten()
        };
        match heights::from_table(package).or_else(coil) {
            Some(h) => (h, Source::Table),
            None => (heights::from_area(w, d), Source::Guess),
        }
    }

    fn tell(&self, scene: &Scene, models: &Models, notes: &mut Vec<String>) {
        let parts = scene.parts.len() - 1;
        let on = scene.parts.iter().skip(1).filter(|p| p.on).count();
        let below = scene.parts.iter().filter(|p| p.on && p.bottom).count();
        let mut line = format!("{}, {on} of them on", count(parts, "part", "parts"));
        if below > 0 {
            line += &format!(" ({below} on the lower face)");
        }
        if self.nothing > 0 {
            let n = count(self.nothing, "footprint", "footprints");
            line += &format!("; {n} without a body left out (holes, marks, texts)");
        }
        notes.push(line + ".");
        let can = |p: &Part| {
            let Shape::Can { diameter, height } = p.shape else {
                return None;
            };
            let s = [diameter, height].map(|v| short(v / MM)).join(" x ");
            Some(format!("{} ({s})", p.name))
        };
        let cans: Vec<String> = scene.parts.iter().filter_map(can).collect();
        if !cans.is_empty() {
            notes.push(format!(
                "Round parts, diameter x height in mm: {}.",
                some(&cans)
            ));
        }
        let tall = |names: &[String]| self.tall.contains(&names[0]);
        for ((package, um), names) in self.guessed.iter().filter(|g| tall(g.1)) {
            notes.push(format!(
                "GUESS: height {} mm for {} ({package}), a usual size: neither a 3-D model nor the \
                 name says it. Measure it and set {}.height.",
                short(*um as f64 * 1e-3),
                names.join(", "),
                names[0]
            ));
        }
        let rest = self.guessed.iter().filter(|g| !tall(g.1));
        let rest: Vec<String> = rest
            .map(|((_, um), names)| format!("{} {}", names.join(", "), short(*um as f64 * 1e-3)))
            .collect();
        if !rest.is_empty() {
            notes.push(format!(
                "GUESS: heights in mm from the size on the board alone: {}.",
                rest.join("; ")
            ));
        }
        if !self.told.is_empty() {
            notes.push(format!(
                "Heights in mm as the footprint's text says: {}. Makers sell cans of one width in \
                 several heights: measure yours.",
                some(&self.told)
            ));
        }
        if !self.stand_in.is_empty() {
            notes.push(format!(
                "KiCad's 3-D models of {} are as high as they are wide: a stand-in, not used here. \
                 A STEP or STL file from KiCad shows these cans too low.",
                some(&self.stand_in)
            ));
        }
        if !self.table.is_empty() {
            notes.push(format!(
                "Heights usual for the package, not read from a model: {}.",
                some(&self.table)
            ));
        }
        if !self.differ.is_empty() {
            notes.push(format!(
                "3-D model and name do not agree, the model counts: {}.",
                some(&self.differ)
            ));
        }
        if models.missing > 0 {
            notes.push(format!(
                "{} not found or not readable ({} read). KiCad's library of 3-D models gives real \
                 heights: install it, or set KICAD10_3DMODEL_DIR to its folder.",
                count(models.missing, "3-D model", "3-D models"),
                models.found
            ));
        }
        if !self.rough.is_empty() {
            notes.push(format!(
                "Without a drawing of the body, taken as large as pads or silk screen: {}.",
                some(&self.rough)
            ));
        }
        if !self.low.is_empty() {
            notes.push(format!(
                "{} lower than {} mm switched off, sound at 40 kHz hardly sees them: {}.",
                count(self.low.len(), "part", "parts"),
                short(LOW / MM),
                some(&self.low)
            ));
        }
        if !self.unfitted.is_empty() {
            notes.push(format!(
                "Marked \"do not populate\", switched off: {}.",
                some(&self.unfitted)
            ));
        }
    }
}

/// A microphone before it has its number.
struct Ear {
    /// Its part, by number.
    body: usize,
    reference: String,
    at: P2,
    radius: f64,
    /// It opens on the lower face.
    bottom: bool,
    how: Hole,
}

#[derive(Clone, Copy, PartialEq)]
enum Hole {
    Drilled,
    /// A ring pad, but no hole found in it.
    Ring,
    /// Nothing: it listens through its own lid.
    Lid,
}

impl Ear {
    fn new(f: &Foot, body: usize, part: &Part, holes: &[Curve], mid: P2) -> Self {
        let centre = [part.x / MM + mid[0], part.y / MM + mid[1]];
        let (w, d) = match part.shape {
            Shape::Block { width, depth, .. } => (width / MM, depth / MM),
            Shape::Can { diameter, .. } => (diameter / MM, diameter / MM),
            _ => (0.0, 0.0),
        };
        let reach = 0.5 * w.hypot(d) + 0.3;
        // a ring with a pad in its middle is a contact, not a sound hole
        let solder = |c: P2, r: f64| f.pads.iter().any(|p| p.ring.is_none() && away(p.at, c) < r);
        let mut rings = f.pads.iter().filter_map(|p| p.ring);
        let ring = rings.find(|&(c, r)| !solder(c, r) || f.pads.iter().any(|p| p.drill > 0.0));
        let ring = ring.map(|(c, r)| (f.place(c), r));
        let aim = ring.map_or(centre, |r| r.0);
        let drilled = f.pads.iter().filter(|p| p.drill > 0.0);
        // pins of a microphone with wires are plated; so may be the hole of a ring
        let drilled = drilled.filter(|p| !p.plated || p.size[0].min(p.size[1]) >= 1.2 * p.drill);
        let bare = drilled.clone().any(|p| !p.plated);
        let own = drilled
            .filter(|p| !bare || !p.plated)
            .map(|p| (f.place(p.at), 0.5 * p.drill, p.plated));
        let cut = holes.iter().filter_map(|c| c.circle);
        let cut = cut.map(|(c, r)| (c, r, false));
        let near = |h: &(P2, f64, bool)| {
            away(h.0, centre) <= reach
                && h.1 <= 1.6
                && (!h.2 || ring.is_some_and(|r| away(r.0, h.0) < 0.3))
        };
        let best = own
            .chain(cut)
            .filter(near)
            .min_by(|a, b| away(a.0, aim).total_cmp(&away(b.0, aim)));
        let (at, radius, how) = match (best, ring) {
            (Some((c, r, _)), _) => (c, r, Hole::Drilled),
            (None, Some((c, r))) => (c, r.min(0.5), Hole::Ring),
            (None, None) => (centre, 0.25, Hole::Lid),
        };
        Ear {
            body,
            reference: f.reference.to_lowercase(),
            at: [at[0] - mid[0], at[1] - mid[1]],
            radius,
            bottom: part.bottom == (how == Hole::Lid),
            how,
        }
    }
}

/// Makes ports of the microphones, numbered along their line, or row by row.
fn listen(scene: &mut Scene, mut ears: Vec<Ear>, notes: &mut Vec<String>) {
    let n = ears.len();
    if n == 0 {
        notes.push("No microphones found: add ports by hand.".into());
        return;
    }
    let mean = [0, 1].map(|k| ears.iter().map(|e| e.at[k]).sum::<f64>() / n as f64);
    let sum = |i: usize, j: usize| -> f64 {
        let one = |e: &Ear| (e.at[i] - mean[i]) * (e.at[j] - mean[j]);
        ears.iter().map(one).sum()
    };
    let (xx, yy, xy) = (sum(0, 0), sum(1, 1), sum(0, 1));
    // main axis of the cloud of points
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    let mut u = [angle.cos(), angle.sin()];
    let slant = u[0].abs() < 0.01;
    // from left to right; an upright line from top to bottom
    if (slant && u[1] > 0.0) || (!slant && u[0] < 0.0) {
        u = [-u[0], -u[1]];
    }
    let along = |e: &Ear| (e.at[0] - mean[0]) * u[0] + (e.at[1] - mean[1]) * u[1];
    let across = |e: &Ear| (e.at[1] - mean[1]) * u[0] - (e.at[0] - mean[0]) * u[1];
    let wide = ears.iter().map(|e| across(e).abs()).fold(0.0, f64::max);
    let long = ears.iter().map(|e| along(e).abs()).fold(0.0, f64::max);
    let line = n < 3 || wide < 0.05 * long.max(1.0);
    let order = if line {
        ears.sort_by(|a, b| along(a).total_cmp(&along(b)));
        if slant {
            "from top to bottom"
        } else {
            "from left to right"
        }
    } else {
        // rows of half a millimetre
        let row = |e: &Ear| -(e.at[1] * 2.0).round();
        ears.sort_by(|a, b| row(a).total_cmp(&row(b)).then(a.at[0].total_cmp(&b.at[0])));
        "row by row from the top left"
    };
    for (i, e) in ears.iter().enumerate() {
        scene.ports.push(Port {
            name: format!("m{}", i + 1),
            x: e.at[0] * MM,
            y: e.at[1] * MM,
            radius: e.radius * MM,
            bottom: e.bottom,
        });
        // a body on top of its own port would stop it
        if e.how == Hole::Lid {
            scene.parts[e.body].on = false;
        }
    }
    let refs: Vec<String> = ears.iter().map(|e| e.reference.clone()).collect();
    let mut text = if n == 1 {
        format!("1 microphone: m1 is {}", refs[0])
    } else {
        format!("{n} microphones, {order}: m1 to m{n} are {}", row(&refs))
    };
    if line && n > 1 {
        let step: Vec<f64> = ears.windows(2).map(|w| away(w[0].at, w[1].at)).collect();
        let (lo, hi) = (
            step.iter().copied().fold(f64::MAX, f64::min),
            step.iter().copied().fold(0.0, f64::max),
        );
        text += &if hi - lo < 0.02 {
            format!(
                "; {} mm apart",
                short(away(ears[0].at, ears[n - 1].at) / (n - 1) as f64)
            )
        } else {
            format!("; {} to {} mm apart", short(lo), short(hi))
        };
    }
    notes.push(text + ".");
    let below = ears.iter().filter(|e| e.bottom).count();
    let holed = ears.iter().filter(|e| e.how != Hole::Lid).count();
    let face = match below {
        0 => "on the upper face".to_string(),
        b if b == n => "on the lower face".to_string(),
        b => format!("{b} on the lower face, {} on the upper", n - b),
    };
    if holed > 0 {
        notes.push(format!(
            "The microphones listen through a hole in the board, so they open on the face opposite \
             to their bodies: {face}."
        ));
    }
    let who = |how: Hole| -> Vec<String> {
        let all = ears.iter().enumerate().filter(|(_, e)| e.how == how);
        all.map(|(i, _)| format!("m{}", i + 1)).collect()
    };
    let rings = who(Hole::Ring);
    if !rings.is_empty() {
        notes.push(format!(
            "GUESS: {} have a ring pad but no hole in the file: the port is taken in the ring.",
            some(&rings)
        ));
    }
    let lids = who(Hole::Lid);
    if !lids.is_empty() {
        notes.push(format!(
            "No sound hole in the board for {}: taken as parts that open on their own lid. A port \
             can lie on a face of the board only, so it is put there, with the body switched off.",
            some(&lids)
        ));
    }
}

/// Says what was changed to leave air between parts.
fn room(c: &apart::Changes, notes: &mut Vec<String>) {
    let pairs = |p: &[(String, String)], word: &str| {
        let one = |(a, b): &(String, String)| format!("{a} ({word} {b})");
        some(&p.iter().map(one).collect::<Vec<_>>())
    };
    if !c.off.is_empty() {
        let list = pairs(&c.off, "in");
        notes.push(format!("Switched off, they overlap a larger part: {list}."));
    }
    if !c.over_port.is_empty() {
        let list = pairs(&c.over_port, "over");
        notes.push(format!("Switched off, they cover a sound hole: {list}."));
    }
    if !c.trimmed.is_empty() {
        notes.push(format!(
            "Made up to {} mm narrower, to leave 0.3 mm between neighbours: {}.",
            short(c.most / MM),
            some(&c.trimmed)
        ));
    }
}

/// Names the parts that stand out over the edge, such as connectors.
fn over_the_edge(scene: &Scene, edge: &[P2], mid: P2, notes: &mut Vec<String>) {
    let mut out = Vec::new();
    for p in scene.parts.iter().skip(1).filter(|p| p.on) {
        let (w, d) = match p.shape {
            Shape::Block { width, depth, .. } => (0.5 * width, 0.5 * depth),
            // the square inside the circle
            Shape::Can { diameter, .. } => (0.354 * diameter, 0.354 * diameter),
            _ => continue,
        };
        let corner = |(i, j): (f64, f64)| {
            let q = turned([i * w, j * d], p.turn.to_degrees());
            [(p.x + q[0]) / MM + mid[0], (p.y + q[1]) / MM + mid[1]]
        };
        let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
        if corners.into_iter().any(|c| !inside(edge, corner(c))) {
            out.push(p.name.clone());
        }
    }
    if !out.is_empty() {
        notes.push(format!("Over the edge of the board: {}.", some(&out)));
    }
}

/// Names the cut-outs, which `Shape::Board` cannot hold, but the sound holes.
fn cut_outs(holes: &[Curve], scene: &Scene, mid: P2, notes: &mut Vec<String>) {
    let port = |c: &Curve| {
        let at = |p: &Port| [p.x / MM + mid[0], p.y / MM + mid[1]];
        scene.ports.iter().any(|p| inside(&c.points, at(p)))
    };
    let one = |c: &Curve| {
        let (a, b) = bounds(&c.points)?;
        let (w, d) = (b[0] - a[0], b[1] - a[1]);
        let at = [0.5 * (a[0] + b[0]) - mid[0], 0.5 * (a[1] + b[1]) - mid[1]].map(short);
        Some(format!(
            "{} x {} mm at ({}, {})",
            short(w),
            short(d),
            at[0],
            at[1]
        ))
    };
    let real = holes.iter().filter(|c| !port(c) && area(&c.points) > 0.5);
    let all: Vec<String> = real.filter_map(one).collect();
    if !all.is_empty() {
        notes.push(format!(
            "{} in the board, taken as closed: {}.",
            count(all.len(), "cut-out", "cut-outs"),
            some(&all)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAT: &str = include_str!("../../../../examples/boards/bat16-like.kicad_pcb");

    fn board(inside: &str) -> String {
        format!(
            "(kicad_pcb (version 20241229) (generator \"pcbnew\")\n(general (thickness 1.2))\n\
             (gr_rect (start 100 50) (end 140 80) (layer \"Edge.Cuts\"))\n{inside}\n)"
        )
    }

    fn open(text: &str) -> Result<(Scene, Vec<String>), String> {
        from_text(text, Path::new("a.kicad_pcb")).map(|f| (f.scene, f.notes))
    }

    fn near(a: f64, mm: f64) -> bool {
        (a - mm * MM).abs() < 1e-7
    }

    #[test]
    fn the_made_up_board() {
        let (s, notes) = open(BAT).unwrap();
        let get = |n: &str| s.get(n).unwrap_or_else(|| panic!("{n}"));
        for (name, mm) in [
            ("board.width", 130.0),
            ("board.depth", 85.0),
            ("board.thickness", 1.6),
            ("board.corner", 2.0),
            ("c1.x", -30.0),
            ("c1.y", -12.0),
            ("c3.x", 32.0),
            ("c3.y", -20.0),
            ("c3.diameter", 12.5),
            ("j1.x", -61.8),
            ("j1.width", 7.35),
            ("j1.depth", 8.94),
            ("m1.x", -7.5 * 4.29),
            ("m16.x", 7.5 * 4.29),
            ("m8.y", 30.0),
            ("m8.radius", 0.25),
        ] {
            assert!(near(get(name), mm), "{name}: {}", get(name) / MM);
        }
        assert_eq!(s.ports.len(), 16);
        assert!(
            s.ports.iter().all(|p| !p.bottom),
            "bodies below, ports above"
        );
        let part = |n: &str| s.parts.iter().find(|p| p.name == n).unwrap();
        assert!(part("mk3").bottom && part("c1").on && !part("r1").on);
        assert!((part("r5").turn - PI / 4.0).abs() < 1e-9);
        let all = notes.join("\n");
        for word in [
            "mk1 to mk16",
            "4.29 mm apart",
            "GUESS: height 20 mm for c1, c2, c3",
        ] {
            assert!(all.contains(word), "{word} in\n{all}");
        }
        assert!(crate::mesh(&s, &crate::Detail::even(4e-3)).is_ok());
    }

    #[test]
    fn old_and_new_files() {
        // KiCad 5: `module`, no quotes, arcs by centre and angle, drawings of a can on both layers
        let five = "(kicad_pcb (version 20171130) (host pcbnew 5.1.5) (general (thickness 1.6))
            (gr_line (start 0 0) (end 40 0) (layer Edge.Cuts) (width 0.1))
            (gr_line (start 40 0) (end 40 20) (layer Edge.Cuts) (width 0.1))
            (gr_line (start 40 20) (end 0 20) (layer Edge.Cuts) (width 0.1))
            (gr_arc (start 0 10) (end 0 20) (angle 180) (layer Edge.Cuts) (width 0.1))
            (module Capacitor_THT:CP_Radial_D8.0mm_P3.50mm (layer F.Cu) (tedit 0) (at 20 10 90)
              (fp_text reference C7 (at 0 0) (layer F.SilkS))
              (fp_text value 10u (at 0 0) (layer F.Fab))
              (fp_circle (center 1.75 0) (end 5.75 0) (layer F.Fab) (width 0.1))))";
        let (s, _) = open(five).unwrap();
        // the half circle bulges to the left: 50 wide, centre at 15
        assert!(
            near(s.get("board.width").unwrap(), 50.0),
            "{:?}",
            s.get("board.width")
        );
        assert!(near(s.get("c7.x").unwrap(), 5.0) && near(s.get("c7.y").unwrap(), 1.75));
        assert!(near(s.get("c7.diameter").unwrap(), 8.0));

        // KiCad 11: place in `transform`, the height known
        let eleven = "(footprint \"x:y\" (layer \"B.Cu\") (height 7.5)
            (transform (translate 110 60) (rotate 90) (scale 1 1))
            (property \"Reference\" \"U1\") (property \"Value\" \"v\")
            (fp_rect (start 0 -1) (end 6 1) (layer \"B.Fab\")))";
        let (s, notes) = open(&board(eleven)).unwrap();
        assert!(near(s.get("u1.height").unwrap(), 7.5));
        assert!(near(s.get("u1.x").unwrap(), -10.0) && near(s.get("u1.y").unwrap(), 8.0));
        assert!(near(s.get("u1.width").unwrap(), 2.0) && s.parts[1].bottom);
        assert!(!notes.iter().any(|n| n.contains("GUESS")), "{notes:?}");
        // the user can say it, too
        let said = eleven.replace("(height 7.5)", "(property \"Height\" \"3.3mm\")");
        let (s, _) = open(&board(&said)).unwrap();
        assert!(near(s.get("u1.height").unwrap(), 3.3));
    }

    /// What is read can be meshed: a circle, whose corners are as round as they can be, and an edge
    /// that touches itself.
    #[test]
    fn strange_edges_make_boards() {
        let with = |edge: &str| {
            let edge = format!("(gr_{edge} (layer \"Edge.Cuts\"))");
            let text = format!("(kicad_pcb (version 1) (general (thickness 1.2)) {edge})");
            let (s, notes) = open(&text).unwrap();
            let volume = crate::mesh(&s, &crate::Detail::even(2e-3))
                .unwrap()
                .volume();
            (volume / MM.powi(3) / 1.2, notes.join("\n"))
        };
        for r in [15.0, 15.003, 15.0049] {
            let (area, notes) = with(&format!("circle (center 100 100) (end {} 100)", 100.0 + r));
            assert!((area / (PI * r * r) - 1.0).abs() < 5e-3, "{area}");
            assert!(notes.contains("corners rounded by 15"), "{notes}");
        }
        let (area, notes) = with("poly (pts (xy 0 0) (xy 20 0) (xy 20 20) (xy 10 0) (xy 0 5))");
        assert!((area - 400.0).abs() < 1e-6, "{area}");
        assert!(notes.contains("crosses itself"), "{notes}");
    }

    #[test]
    fn parts_of_one_name_are_told_apart() {
        let part = "(footprint \"a:b\" (layer \"F.Cu\") (at 120 60) (property \"Reference\" \"R\")
            (fp_rect (start -2 -2) (end 2 2) (layer \"F.Fab\")))";
        let (s, _) = open(&board(
            &[part; 3].join("\n").replacen("\"R\"", "\"R_3\"", 1),
        ))
        .unwrap();
        let names: Vec<&str> = s.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["board", "r_3", "r", "r_2"]);
        let (s, _) = open(&board(&[part; 3].join("\n"))).unwrap();
        let names: Vec<&str> = s.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["board", "r", "r_2", "r_3"]);
    }

    #[test]
    fn a_model_kept_in_the_board() {
        // zstd of a VRML file with one triangle up to 2 units (5.08 mm), one raw block
        let plain = b"#VRML V2.0 utf8\nShape { geometry IndexedFaceSet { coord Coordinate {\
                      point [ 0 0 0, 1 0 0, 0 1 2 ] } } }";
        let mut packed = vec![0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x58];
        let block = 1 | (plain.len() as u32) << 3;
        packed.extend(&block.to_le_bytes()[..3]);
        packed.extend(plain);
        const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for c in packed.chunks(3) {
            let v = c.iter().fold(0u32, |v, b| v << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            for k in 0..=c.len() {
                text.push(char::from(DIGITS[(v >> (18 - 6 * k) & 63) as usize]));
            }
        }
        let part = "(footprint \"a:b\" (layer \"F.Cu\") (at 120 60) (property \"Reference\" \"U1\")
            (fp_rect (start -2 -2) (end 2 2) (layer \"F.Fab\"))
            (embedded_files (file (name \"a.wrl\") (type model) (checksum \"1\")))
            (model \"kicad-embed://a.wrl\" (offset (xyz 0 0 0.5)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))))";
        let kept = format!("(embedded_files (file (name \"a.wrl\") (type model) (data |{text}|)))");
        let (s, notes) = open(&board(&format!("{part}\n{kept}"))).unwrap();
        assert!(near(s.get("u1.height").unwrap(), 5.58), "{notes:?}");
    }

    #[test]
    fn sound_holes() {
        let mic = |r: &str, x: f64, inside: &str| {
            format!(
                "(footprint \"a:b\" (layer \"F.Cu\") (at {x} 60) (property \"Reference\" \"{r}\")
                 (property \"Value\" \"SPH0641\")
                 (fp_rect (start -1.5 -2) (end 1.5 2) (layer \"F.Fab\")) {inside})"
            )
        };
        let hole = "(pad \"\" np_thru_hole circle (at 0 1) (size 0.6 0.6) (drill 0.6))";
        let ring = "(pad \"3\" smd custom (at 0 0) (size 0.3 0.3) (primitives
            (gr_circle (center 0 1) (end 0.6 1) (width 0.2) (fill no))))";
        let text = [
            mic("MK9", 120.0, hole),
            mic("U4", 110.0, ring),
            mic("MIC2", 130.0, ""),
            // drawn as a cut in the board
            "(gr_circle (center 110 61.05) (end 110.4 61.05) (layer \"Edge.Cuts\"))".into(),
        ];
        let (s, notes) = open(&board(&text.join("\n"))).unwrap();
        let p = |i: usize| (s.ports[i].x / MM, s.ports[i].y / MM, s.ports[i].radius / MM);
        let close = |a: (f64, f64, f64), b: (f64, f64, f64)| {
            (a.0 - b.0).abs() + (a.1 - b.1).abs() + (a.2 - b.2).abs() < 1e-6
        };
        // the board's middle is (120, 65) in the file
        assert!(close(p(0), (-10.0, 3.95, 0.4)), "{:?}", p(0));
        assert!(close(p(1), (0.0, 4.0, 0.3)), "{:?}", p(1));
        assert!(close(p(2), (10.0, 5.0, 0.25)), "{:?}", p(2));
        assert_eq!(
            s.ports.iter().map(|p| p.bottom).collect::<Vec<_>>(),
            [true, true, false]
        );
        let all = notes.join("\n");
        assert!(all.contains("m1 to m3 are u4, mk9, mic2"), "{all}");
        assert!(all.contains("No sound hole in the board for m3"), "{all}");
        assert!(!all.contains("cut-out"), "a sound hole is none: {all}");
    }

    #[test]
    fn cut_outs_and_strange_edges_are_told() {
        let (s, notes) = open(&board(
            "(gr_circle (center 120 60) (end 123 60) (layer \"Edge.Cuts\"))
             (gr_line (start 105 55) (end 106 57) (layer \"Edge.Cuts\"))
             (gr_rect (start 200 50) (end 210 80) (layer \"Edge.Cuts\"))",
        ))
        .unwrap();
        assert!(near(s.get("board.width").unwrap(), 40.0));
        let all = notes.join("\n");
        for word in [
            "1 cut-out",
            "6 x 6 mm at (0, 5)",
            "1 line on",
            "1 board outline more",
        ] {
            assert!(all.contains(word), "{word} in\n{all}");
        }
        let (s, notes) = open(
            "(kicad_pcb (version 1) (gr_line (start 0 0) (end 30 0) (layer \"Edge.Cuts\"))
             (gr_line (start 30 0) (end 30 20) (layer \"Edge.Cuts\")))",
        )
        .unwrap();
        assert!(near(s.get("board.depth").unwrap(), 20.0));
        assert!(
            notes.iter().any(|n| n.contains("does not close")),
            "{notes:?}"
        );
        assert!(open("(kicad_pcb (version 1))").is_err());
        assert!(open("(kicad_sch (version 1))")
            .unwrap_err()
            .contains("schematic"));
        assert!(open("hello").is_err());
    }

    /// Cut off, scrambled and with numbers out of this world: errors or odd scenes, no panic.
    #[test]
    fn damaged_boards_do_no_harm() {
        let b = BAT.as_bytes();
        for k in 1..60 {
            let cut = &b[..b.len() * k / 60];
            assert!(open(&String::from_utf8_lossy(cut)).is_err());
        }
        // a simple generator, the same on every run
        let mut seed = 16u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let words = [
            "1e308", "-1e308", "NaN", "inf", "0", "-7", "(", ")", "\"", "|", "é", "x",
        ];
        for _ in 0..150 {
            let mut t = b.to_vec();
            for _ in 0..1 + next(30) {
                match next(3) {
                    0 => {
                        let at = next(t.len());
                        t[at] = next(256) as u8;
                    }
                    1 => {
                        let (at, n) = (next(t.len()), next(400));
                        let end = (at + n).min(t.len());
                        t.drain(at..end);
                    }
                    _ => {
                        // a number becomes something else
                        let at = next(t.len());
                        let digit = |c: &u8| c.is_ascii_digit();
                        if let Some(i) = t[at..].iter().position(digit).map(|i| at + i) {
                            let more = t[i..]
                                .iter()
                                .take_while(|c| c.is_ascii_digit() || **c == b'.');
                            let end = i + more.count();
                            t.splice(i..end, words[next(words.len())].bytes());
                        }
                    }
                }
            }
            let _ = open(&String::from_utf8_lossy(&t));
        }
    }
}
