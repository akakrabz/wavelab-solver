//! The points of a part's 3-D model, STEP or VRML: enough to know how high it is. Not a CAD kernel.

use crate::{add, cross, dot, norm, scale, sub, V3};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};
use std::io::Read;
use std::path::Path;

/// Larger models are not read.
const MOST: u64 = 100 << 20;

/// Rows of a rotation, then a shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub turn: [V3; 3],
    pub shift: V3,
}

impl Move {
    pub const NONE: Move = Move {
        turn: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        shift: [0.0; 3],
    };

    pub fn apply(&self, p: V3) -> V3 {
        add(self.turn.map(|r| dot(r, p)), self.shift)
    }

    /// First `other`, then this.
    pub fn after(&self, other: &Move) -> Move {
        let col = |k: usize| other.turn.map(|r| r[k]);
        Move {
            turn: self.turn.map(|r| [0, 1, 2].map(|k| dot(r, col(k)))),
            shift: self.apply(other.shift),
        }
    }

    /// Right-handed about `axis`, radians.
    pub fn about(axis: V3, angle: f64) -> Move {
        let n = norm(axis);
        if n < 1e-12 {
            return Move::NONE;
        }
        let [x, y, z] = scale(axis, 1.0 / n);
        let (s, c) = angle.sin_cos();
        let d = 1.0 - c;
        Move {
            turn: [
                [c + x * x * d, x * y * d - z * s, x * z * d + y * s],
                [y * x * d + z * s, c + y * y * d, y * z * d - x * s],
                [z * x * d - y * s, z * y * d + x * s, c + z * z * d],
            ],
            shift: [0.0; 3],
        }
    }
}

/// Reads a model file by its ending; `.gz`, `.stpz` and `.wrz` are unpacked. Millimetres.
pub fn read(path: &Path) -> Result<Vec<V3>, String> {
    let say = |e: std::io::Error| format!("{}: {e}", path.display());
    let meta = std::fs::metadata(path).map_err(say)?;
    if !meta.is_file() || meta.len() > MOST {
        return Err(format!(
            "{}: not a file, or larger than 100 MB",
            path.display()
        ));
    }
    let bytes = std::fs::read(path).map_err(say)?;
    let name = path.to_string_lossy().to_lowercase();
    points(&name, &bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The points of a model by its name's ending.
pub fn points(name: &str, bytes: &[u8]) -> Result<Vec<V3>, String> {
    let name = name.to_lowercase();
    let mut plain = Vec::new();
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        let packed = flate2::read::GzDecoder::new(bytes);
        let read = packed.take(MOST).read_to_end(&mut plain);
        read.map_err(|e| format!("cannot unpack it: {e}"))?;
        &plain
    } else {
        bytes
    };
    let text = String::from_utf8_lossy(bytes);
    let found = if text.trim_start().starts_with("ISO-10303") {
        step(&text)
    } else if name.contains(".wr") || text.starts_with("#VRML") {
        vrml(&text)
    } else {
        return Err("neither STEP nor VRML".into());
    };
    if found.is_empty() {
        return Err("no points in it".into());
    }
    Ok(found)
}

/// Splits the numbers of `(1.,2.E-3,…)`.
fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)))
        .filter_map(|w| w.parse().ok())
        .filter(|v: &f64| v.is_finite())
        .collect()
}

/// The entities of a STEP file: number to text. Comments and strings may hold any sign.
fn entities(text: &str) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let mut one = String::new();
    let mut quoted = false;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\'' => {
                quoted = !quoted;
                one.push(c);
            }
            _ if quoted => {}
            '/' if it.peek() == Some(&'*') => {
                it.next();
                let mut last = ' ';
                for c in it.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            ';' => {
                if let Some((id, body)) = one.strip_prefix('#').and_then(|s| s.split_once('=')) {
                    if let Ok(id) = id.parse() {
                        out.insert(id, body.to_string());
                    }
                }
                one.clear();
            }
            c if c.is_whitespace() => {}
            c => one.push(c),
        }
    }
    out
}

fn refs(body: &str) -> impl Iterator<Item = u32> + '_ {
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    body.split('#')
        .skip(1)
        .filter_map(move |s| s[..digits(s)].parse().ok())
}

/// Entities that are looked at, over all shapes: a file may have every shape lead to all others.
const VISITS: usize = 20_000_000;
/// Points of all shapes in all their places.
const POINTS: usize = 2_000_000;
/// Places of one shape.
const PLACES: usize = 20_000;

/// Corner points of all edges, and the extremes of whole circles, each where the assembly puts it.
fn step(text: &str) -> Vec<V3> {
    let file = Step(entities(text));
    let unit = file.unit();
    let assembly = Assembly::new(&file);
    let mut out = Vec::new();
    let mut visits = VISITS;
    let is_shape = |b: &str| {
        b.contains("SHAPE_REPRESENTATION(")
            && !b.contains("REPRESENTATION_RELATIONSHIP(")
            && !b.starts_with("SHAPE_DEFINITION")
    };
    for id in file.numbers(is_shape) {
        let own = file.corners(id, &mut visits);
        if own.is_empty() {
            continue;
        }
        for m in assembly.places(id) {
            if out.len() + own.len() > POINTS {
                return out;
            }
            out.extend(own.iter().map(|&p| scale(m.apply(p), unit)));
        }
    }
    if out.is_empty() {
        // no shapes named: every corner as it stands
        let all = file.numbers(|b| b.starts_with("VERTEX_POINT("));
        let at = all.into_iter().filter_map(|id| file.corner(id));
        out.extend(at.map(|p| scale(p, unit)));
    }
    out
}

/// Origin and axes x, y and z.
type Axes = (V3, V3, V3, V3);

/// A STEP file: the text of every entity by its number.
struct Step(HashMap<u32, String>);

impl Step {
    fn text(&self, id: u32) -> &str {
        self.0.get(&id).map_or("", String::as_str)
    }

    /// The entities whose text is wanted, in the order of the file.
    fn numbers(&self, wanted: impl Fn(&str) -> bool) -> Vec<u32> {
        let all = self.0.iter().filter(|(_, b)| wanted(b));
        let mut out: Vec<u32> = all.map(|(id, _)| *id).collect();
        out.sort_unstable();
        out
    }

    /// Millimetres in the file's unit of length.
    fn unit(&self) -> f64 {
        // an inch is written as a conversion with the millimetre as its base
        let converted =
            |b: &String| b.contains("CONVERSION_BASED_UNIT") && b.contains("LENGTH_UNIT");
        let inch = |b: &String| b.contains("LENGTH_MEASURE(25.4");
        if self.0.values().any(converted) && self.0.values().any(inch) {
            return 25.4;
        }
        let units = self.numbers(|b| b.contains("LENGTH_UNIT") && b.contains("SI_UNIT("));
        match units.first().map(|id| self.text(*id)) {
            None => 1.0,
            Some(b) if b.contains(".MILLI.") => 1.0,
            Some(b) if b.contains(".CENTI.") => 10.0,
            Some(b) if b.contains(".MICRO.") => 1e-3,
            Some(_) => 1e3,
        }
    }

    fn point(&self, id: u32) -> Option<V3> {
        match numbers(self.text(id))[..] {
            [x, y, z] => Some([x, y, z]),
            _ => None,
        }
    }

    /// The point of a `VERTEX_POINT`.
    fn corner(&self, id: u32) -> Option<V3> {
        self.point(refs(self.text(id)).next()?)
    }

    fn axes(&self, id: u32) -> Option<Axes> {
        let r: Vec<u32> = refs(self.text(id)).collect();
        let direction = |k: usize| r.get(k).and_then(|&i| self.point(i));
        let at = direction(0)?;
        let z = direction(1).filter(|z| norm(*z) >= 1e-9);
        let z = z.map_or([0.0, 0.0, 1.0], |z| scale(z, 1.0 / norm(z)));
        let guess = if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let x = direction(2).unwrap_or(guess);
        let x = sub(x, scale(z, dot(x, z)));
        let x = if norm(x) < 1e-9 { cross(guess, z) } else { x };
        let x = scale(x, 1.0 / norm(x));
        Some((at, x, cross(z, x), z))
    }

    /// From the axes that an `ITEM_DEFINED_TRANSFORMATION` names first to the second ones.
    fn between(&self, id: u32) -> Option<Move> {
        let mut r = refs(self.text(id));
        let (a, ax, ay, az) = self.axes(r.next()?)?;
        let (b, bx, by, bz) = self.axes(r.next()?)?;
        // the rows of a turn are the axes that it brings to x, y and z
        let into = Move {
            turn: [ax, ay, az],
            shift: [-dot(ax, a), -dot(ay, a), -dot(az, a)],
        };
        let out = Move {
            turn: [0, 1, 2].map(|k| [bx[k], by[k], bz[k]]),
            shift: b,
        };
        Some(out.after(&into))
    }

    /// All corner points a representation leads to. `visits`: how many entities it may still look
    /// at.
    fn corners(&self, root: u32, visits: &mut usize) -> Vec<V3> {
        let mut out = Vec::new();
        let mut seen = HashSet::from([root]);
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            let Some(body) = self.0.get(&id) else {
                continue;
            };
            if *visits == 0 {
                break;
            }
            *visits -= 1;
            if id != root && body.contains("REPRESENTATION(") {
                continue;
            }
            if body.starts_with("VERTEX_POINT(") {
                out.extend(self.corner(id));
                continue;
            }
            if body.starts_with("CARTESIAN_POINT(") || body.starts_with("DIRECTION(") {
                continue;
            }
            if body.starts_with("POLY_LOOP(") {
                out.extend(refs(body).filter_map(|id| self.point(id)));
                continue;
            }
            if body.starts_with("EDGE_CURVE(") {
                out.extend(self.extremes(body).into_iter().flatten());
            }
            todo.extend(refs(body).filter(|i| seen.insert(*i)));
        }
        out
    }

    /// A round edge reaches further than its ends: its extremes along x, y and z.
    fn extremes(&self, edge: &str) -> Option<Vec<V3>> {
        let mut r = refs(edge);
        let (a, b, curve) = (r.next()?, r.next()?, self.text(r.next()?));
        if !curve.starts_with("CIRCLE(") {
            return None;
        }
        let radius = numbers(curve.rsplit(',').next()?).pop()?;
        let (c, x, y, _) = self.axes(refs(curve).next()?)?;
        let (mut from, mut to) = (self.corner(a)?, self.corner(b)?);
        if !edge.contains(".T.") {
            (from, to) = (to, from);
        }
        let angle = |p: V3| dot(sub(p, c), y).atan2(dot(sub(p, c), x));
        let turn = |w: f64| (w - angle(from)).rem_euclid(TAU);
        let mut out = Vec::new();
        for k in 0..3 {
            let w = y[k].atan2(x[k]);
            for w in [w, w + PI] {
                if a == b || turn(w) <= turn(angle(to)) {
                    let d = add(scale(x, w.cos()), scale(y, w.sin()));
                    out.push(add(c, scale(d, radius)));
                }
            }
        }
        Some(out)
    }
}

/// How the representations of a file are put together.
struct Assembly {
    /// Representations of one thing share a number.
    thing: HashMap<u32, u32>,
    /// Where a thing is put: into which representation, and how it is moved there.
    up: HashMap<u32, Vec<(u32, Move)>>,
}

impl Assembly {
    fn new(file: &Step) -> Self {
        let mut same: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut moved = Vec::new();
        for id in file.numbers(|b| b.contains("REPRESENTATION_RELATIONSHIP(")) {
            let body = file.text(id);
            let inner = body.split("REPRESENTATION_RELATIONSHIP(").nth(1);
            let mut r = refs(inner.unwrap_or(""));
            let (Some(a), Some(b)) = (r.next(), r.next()) else {
                continue;
            };
            let how = body.split("WITH_TRANSFORMATION(").nth(1);
            match how.and_then(|s| file.between(refs(s).next()?)) {
                Some(m) => moved.push((a, b, m)),
                None => {
                    same.entry(a).or_default().push(b);
                    same.entry(b).or_default().push(a);
                }
            }
        }
        let mut thing: HashMap<u32, u32> = HashMap::new();
        for &first in same.keys() {
            let mut todo = vec![first];
            while let Some(id) = todo.pop() {
                if let Entry::Vacant(e) = thing.entry(id) {
                    e.insert(first);
                    todo.extend(&same[&id]);
                }
            }
        }
        let mut up: HashMap<u32, Vec<(u32, Move)>> = HashMap::new();
        for (a, b, m) in moved {
            up.entry(*thing.get(&a).unwrap_or(&a))
                .or_default()
                .push((b, m));
        }
        Self { thing, up }
    }

    /// Everywhere the assembly puts a representation.
    fn places(&self, root: u32) -> Vec<Move> {
        let mut out = Vec::new();
        let mut todo = vec![(root, Move::NONE, 0)];
        while let Some((id, m, depth)) = todo.pop() {
            if out.len() + todo.len() > PLACES || depth > 30 {
                break;
            }
            match self.up.get(self.thing.get(&id).unwrap_or(&id)) {
                None => out.push(m),
                Some(ways) => {
                    let ways = ways.iter().take(PLACES);
                    todo.extend(ways.map(|(p, t)| (*p, t.after(&m), depth + 1)));
                }
            }
        }
        out
    }
}

/// VRML 2 with its transforms. KiCad reads 1 unit as 0.1 inch.
fn vrml(text: &str) -> Vec<V3> {
    let mut words = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let mut start = 0;
        for (i, c) in line.char_indices() {
            let sign = "{}[]".contains(c);
            if sign || c.is_whitespace() || c == ',' {
                if start < i {
                    words.push(&line[start..i]);
                }
                start = i + c.len_utf8();
                if sign {
                    words.push(&line[i..start]);
                }
            }
        }
        words.push(&line[start..]);
    }
    words.retain(|w| !w.is_empty());
    let mut reader = Vrml {
        words,
        at: 0,
        named: HashMap::new(),
        budget: 5_000_000,
    };
    let mut out = Vec::new();
    while reader.at < reader.words.len() {
        out.extend(reader.block(false, 0));
    }
    out.iter().map(|&p| scale(p, 2.54)).collect()
}

struct Vrml<'a> {
    words: Vec<&'a str>,
    at: usize,
    named: HashMap<&'a str, Vec<V3>>,
    /// Points that may still be copied: `USE` of a `USE` could make any number, and so could
    /// `DEF` in a `DEF`.
    budget: usize,
}

impl Vrml<'_> {
    fn take(&mut self, n: usize) -> Vec<f64> {
        let part = self.words.iter().skip(self.at).take(n);
        let out: Vec<f64> = part.map_while(|w| w.parse().ok()).collect();
        self.at += out.len();
        out
    }

    /// The points of one `{ … }`, moved as its own fields say.
    fn block(&mut self, moves: bool, depth: usize) -> Vec<V3> {
        let mut out: Vec<V3> = Vec::new();
        let (mut shift, mut turn, mut size) = ([0.0; 3], Move::NONE, [1.0; 3]);
        while let Some(&w) = self.words.get(self.at) {
            self.at += 1;
            match w {
                "}" => break,
                "{" if depth < 200 => {
                    let mine = self.words.get(self.at.wrapping_sub(2)) == Some(&"Transform");
                    let def = self.at.checked_sub(4).and_then(|k| {
                        let is = self.words.get(k) == Some(&"DEF");
                        is.then(|| self.words[k + 1])
                    });
                    let inner = self.block(mine, depth + 1);
                    if let Some(name) = def.filter(|_| inner.len() <= self.budget) {
                        self.budget -= inner.len();
                        self.named.insert(name, inner.clone());
                    }
                    out.extend(inner);
                }
                "USE" => {
                    let known = self.words.get(self.at).and_then(|n| self.named.get(n));
                    if let Some(p) = known.filter(|p| p.len() <= self.budget) {
                        self.budget -= p.len();
                        out.extend(p);
                    }
                    self.at += 1;
                }
                "point" => {
                    if self.words.get(self.at) == Some(&"[") {
                        self.at += 1;
                        let v = self.take(usize::MAX);
                        out.extend(v.as_chunks::<3>().0);
                    }
                }
                "translation" if moves => {
                    if let [x, y, z] = self.take(3)[..] {
                        shift = [x, y, z];
                    }
                }
                "scale" if moves => {
                    if let [x, y, z] = self.take(3)[..] {
                        size = [x, y, z];
                    }
                }
                "rotation" if moves => {
                    if let [x, y, z, a] = self.take(4)[..] {
                        turn = Move::about([x, y, z], a);
                    }
                }
                _ => {}
            }
        }
        if moves {
            for p in &mut out {
                *p = add(turn.apply([0, 1, 2].map(|k| p[k] * size[k])), shift);
            }
        }
        out.retain(|p| p.iter().all(|v| v.is_finite()));
        out
    }
}

/// Unpacks a file kept inside a board: base64, then zstd.
pub fn embedded(data: &str) -> Result<Vec<u8>, String> {
    let mut packed = Vec::with_capacity(data.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0);
    for c in data.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = (bits << 6 | u32::from(v)) & 0xff_ffff;
        have += 6;
        if have >= 8 {
            have -= 8;
            packed.push((bits >> have) as u8);
        }
    }
    let mut out = Vec::new();
    let plain = ruzstd::decoding::StreamingDecoder::new(&packed[..])
        .map_err(|e| format!("cannot unpack it: {e}"))?;
    let read = plain.take(MOST).read_to_end(&mut out);
    read.map_err(|e| format!("cannot unpack it: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn high(p: &[V3]) -> f64 {
        p.iter().map(|p| p[2]).fold(f64::MIN, f64::max)
    }

    /// A post of radius 2 and height 5 whose rims are whole circles, put 3 higher by an assembly.
    const POST: &str = "ISO-10303-21;\nDATA;\n/* a ; #9=X */
#1=CARTESIAN_POINT('',(2.,0.,0.));#2=VERTEX_POINT('a;b',#1);
#3=CARTESIAN_POINT('',(2.,0.,5.));#4=VERTEX_POINT('',#3);
#5=CARTESIAN_POINT('',(0.,0.,5.));#6=DIRECTION('',(0.,0.,1.));#7=DIRECTION('',(1.,0.,0.));
#8=AXIS2_PLACEMENT3D('',#5,#6,#7);#9=CIRCLE('',#8,2.);#10=EDGE_CURVE('',#4,#4,#9,.T.);
#11=EDGE_CURVE('',#2,#4,#12,.T.);#12=LINE('',#1,#13);#13=VECTOR('',#6,1.);
#20=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#10,#11),#99);
#30=SHAPE_REPRESENTATION('',(#31),#99);#31=AXIS2_PLACEMENT3D('',#32,#6,#7);
#32=CARTESIAN_POINT('',(0.,0.,0.));#33=CARTESIAN_POINT('',(10.,0.,3.));
#34=AXIS2_PLACEMENT3D('',#33,#6,#7);#40=ITEM_DEFINED_TRANSFORMATION('','',#31,#34);
#41=(REPRESENTATION_RELATIONSHIP('','',#20,#30)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#40)SHAPE_REPRESENTATION_RELATIONSHIP());
#50=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\nENDSEC;";

    #[test]
    fn step_with_an_assembly() {
        let p = points("a.step", POST.as_bytes()).unwrap();
        assert!((high(&p) - 8.0).abs() < 1e-9);
        let west = p.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
        assert!((west - 8.0).abs() < 1e-9, "{west}");
    }

    #[test]
    fn vrml_with_transforms() {
        let t = "#VRML V2.0 utf8\nDEF A Transform { children [ Shape { geometry IndexedFaceSet {\n
            coord Coordinate { point [ 0 0 1, 1 0 2 ] } } } ] translation 0 0 3 scale 1 1 2 }
            Transform { rotation 1 0 0 3.14159265 children USE A }";
        let p = points("a.wrl", t.as_bytes()).unwrap();
        assert_eq!(p.len(), 4);
        assert!((high(&p) - 7.0 * 2.54).abs() < 1e-6);
    }

    /// KiCad's library holds most models twice. `PACKAGES3D` names a folder of it.
    #[test]
    #[ignore = "needs KiCad's 3-D models"]
    fn step_and_vrml_agree() {
        let root = std::env::var("PACKAGES3D").unwrap();
        let (mut same, mut all) = (0, 0);
        for folder in std::fs::read_dir(root).unwrap().flatten() {
            for f in std::fs::read_dir(folder.path()).into_iter().flatten() {
                let f = f.unwrap().path();
                if f.extension().is_none_or(|e| e != "wrl") {
                    continue;
                }
                let (Ok(a), Ok(b)) = (read(&f), read(&f.with_extension("step"))) else {
                    println!("not read: {}", f.display());
                    continue;
                };
                all += 1;
                if (high(&a) - high(&b)).abs() < 0.05 {
                    same += 1;
                } else {
                    println!("{:7.2} {:7.2} {}", high(&a), high(&b), f.display());
                }
            }
        }
        println!("{same} of {all} the same");
        assert!(all > 0 && same * 10 > all * 9);
    }

    #[test]
    fn damaged_models_do_no_harm() {
        for cut in 0..POST.len() {
            let _ = points("a.step", &POST.as_bytes()[..cut]);
        }
        let _ = points("a.wrl", "Transform { ".repeat(5000).as_bytes());
        assert!(points("a.wrl", b"").is_err());
        // a file whose shapes all lead to everything is given up at some point
        let file = Step(entities(POST));
        assert_eq!(file.corners(20, &mut 100).len(), 8);
        assert!(file.corners(20, &mut 1).is_empty());
        assert!(embedded("AAAA").is_err());
    }
}
