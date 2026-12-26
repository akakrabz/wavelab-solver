//! Triangles from STL, OBJ and PLY files, text or binary. The files are in millimetres.

use crate::V3;
use std::collections::HashMap;
use std::path::Path;

const MM: f64 = 1e-3;

/// Three corners, metres. Nothing is known about how triangles hang together.
pub type Triangle = [V3; 3];

/// Reads a file by its ending.
pub fn triangles(path: &Path) -> Result<Vec<Triangle>, String> {
    let say = |e: String| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| say(e.to_string()))?;
    let end = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let found = match &end[..] {
        "stl" => stl(&bytes),
        "obj" => obj(&String::from_utf8_lossy(&bytes)),
        "ply" => ply(&bytes),
        _ => Err("only .stl, .obj and .ply hold triangles".into()),
    };
    let mut out = found.map_err(say)?;
    let before = out.len();
    out.retain(|t| t.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e6));
    if out.is_empty() {
        return Err(say(match before {
            0 => "no triangles in it".into(),
            _ => "none of its triangles has usable numbers".into(),
        }));
    }
    for v in out.iter_mut().flatten().flatten() {
        *v *= MM;
    }
    Ok(out)
}

fn stl(b: &[u8]) -> Result<Vec<Triangle>, String> {
    let u32_at = |i: usize| {
        b.get(i..i + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let told = u32_at(80).map(|n| n as usize);
    // a text file starts with "solid", but so do some binary ones: the length decides
    let fits = told.is_some_and(|n| n.checked_mul(50).is_some_and(|m| b.len() == m + 84));
    let start = b[..b.len().min(2000)].to_ascii_lowercase();
    let text = start.trim_ascii_start().starts_with(b"solid")
        && (b.len() < 84 || start.windows(5).any(|w| w == b"facet"));
    if text && !fits {
        return stl_text(&String::from_utf8_lossy(b));
    }
    let Some(told) = told else {
        return Err("too short for an STL file".into());
    };
    let there = (b.len() - 84) / 50;
    if there < told {
        return Err(format!(
            "it is cut off or damaged: {told} triangles announced, {there} there"
        ));
    }
    let real = |i: usize| f64::from(f32::from_bits(u32_at(i).unwrap_or(0)));
    let point = |i: usize| [real(i), real(i + 4), real(i + 8)];
    Ok((0..told)
        .map(|t| [0, 1, 2].map(|k| point(84 + 50 * t + 12 + 12 * k)))
        .collect())
}

fn stl_text(t: &str) -> Result<Vec<Triangle>, String> {
    let mut out = Vec::new();
    let mut corners: Vec<V3> = Vec::new();
    for (n, line) in t.lines().enumerate() {
        let mut w = line.split_whitespace();
        match w.next().map(str::to_lowercase).as_deref() {
            Some("vertex") => {
                let v: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
                let [x, y, z] = v[..] else {
                    return Err(format!("line {}: a corner needs three numbers", n + 1));
                };
                corners.push([x, y, z]);
            }
            Some("endfacet") => {
                if let [a, b, c] = corners[..] {
                    out.push([a, b, c]);
                }
                corners.clear();
            }
            _ => {}
        }
    }
    Ok(out)
}

fn obj(t: &str) -> Result<Vec<Triangle>, String> {
    let mut points: Vec<V3> = Vec::new();
    let mut out = Vec::new();
    for (n, line) in t.lines().enumerate() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let v: Vec<f64> = w.map_while(|x| x.parse().ok()).collect();
                let [x, y, z, ..] = v[..] else {
                    return Err(format!("line {}: a point needs three numbers", n + 1));
                };
                points.push([x, y, z]);
            }
            Some("f") => {
                // `3`, `3/1`, `3/1/2`; negative numbers count from the end
                let one = |x: &str| {
                    let i: i64 = x.split('/').next()?.parse().ok()?;
                    let i = if i < 0 {
                        points.len() as i64 + i
                    } else {
                        i - 1
                    };
                    points.get(usize::try_from(i).ok()?).copied()
                };
                let face: Option<Vec<V3>> = w.map(one).collect();
                let face = face.ok_or(format!(
                    "line {}: a face names a point that is not there",
                    n + 1
                ))?;
                out.extend(fan(&face));
            }
            _ => {}
        }
    }
    Ok(out)
}

fn fan(p: &[V3]) -> impl Iterator<Item = Triangle> + '_ {
    (2..p.len()).map(|i| [p[0], p[i - 1], p[i]])
}

/// Bytes of a PLY number type.
fn width(kind: &str) -> Option<usize> {
    Some(match kind {
        "char" | "uchar" | "int8" | "uint8" => 1,
        "short" | "ushort" | "int16" | "uint16" => 2,
        "int" | "uint" | "float" | "int32" | "uint32" | "float32" => 4,
        "double" | "float64" => 8,
        _ => return None,
    })
}

enum Numbers<'a> {
    Text(std::str::SplitAsciiWhitespace<'a>),
    Binary { bytes: &'a [u8], little: bool },
}

impl Numbers<'_> {
    fn next(&mut self, kind: &str) -> Option<f64> {
        match self {
            Numbers::Text(w) => w.next()?.parse().ok(),
            Numbers::Binary { bytes, little } => {
                let (a, rest) = bytes.split_at_checked(width(kind)?)?;
                *bytes = rest;
                let mut b = [0u8; 8];
                b[..a.len()].copy_from_slice(a);
                if !*little {
                    b[..a.len()].reverse();
                }
                let [b0, b1, b2, b3, ..] = b;
                let four = [b0, b1, b2, b3];
                Some(match kind {
                    "char" | "int8" => f64::from(b0 as i8),
                    "uchar" | "uint8" => f64::from(b0),
                    "short" | "int16" => f64::from(i16::from_le_bytes([b0, b1])),
                    "ushort" | "uint16" => f64::from(u16::from_le_bytes([b0, b1])),
                    "int" | "int32" => f64::from(i32::from_le_bytes(four)),
                    "uint" | "uint32" => f64::from(u32::from_le_bytes(four)),
                    "float" | "float32" => f64::from(f32::from_le_bytes(four)),
                    _ => f64::from_le_bytes(b),
                })
            }
        }
    }
}

struct Element {
    name: String,
    count: usize,
    /// Type and name, and for a list the type of its length.
    fields: Vec<(String, String, Option<String>)>,
}

fn ply(b: &[u8]) -> Result<Vec<Triangle>, String> {
    let mark = b"end_header";
    let head = b.windows(mark.len()).position(|w| w == mark);
    let head = head.filter(|_| b.starts_with(b"ply"));
    let head = head.ok_or("no PLY header in it")?;
    let line_end = b[head..].iter().position(|&c| c == b'\n');
    let body = &b[head + line_end.ok_or("nothing after the PLY header")? + 1..];
    let mut elements: Vec<Element> = Vec::new();
    let mut form = String::new();
    for line in String::from_utf8_lossy(&b[..head]).lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w[..] {
            ["format", f, ..] => form = f.into(),
            ["element", name, n] => elements.push(Element {
                name: name.into(),
                count: n.parse().map_err(|_| "a damaged PLY header")?,
                fields: Vec::new(),
            }),
            ["property", "list", n, kind, name] => {
                let e = elements.last_mut().ok_or("a damaged PLY header")?;
                e.fields.push((kind.into(), name.into(), Some(n.into())));
            }
            ["property", kind, name] => {
                let e = elements.last_mut().ok_or("a damaged PLY header")?;
                e.fields.push((kind.into(), name.into(), None));
            }
            _ => {}
        }
    }
    let text = String::from_utf8_lossy(if form == "ascii" { body } else { b"" });
    let mut read = match &form[..] {
        "ascii" => Numbers::Text(text.split_ascii_whitespace()),
        "binary_little_endian" | "binary_big_endian" => Numbers::Binary {
            bytes: body,
            little: form == "binary_little_endian",
        },
        _ => return Err(format!("PLY format \"{form}\" is not known")),
    };
    let cut = || "it is cut off or damaged".to_string();
    let mut points: Vec<V3> = Vec::new();
    let mut out = Vec::new();
    for e in &elements {
        if e.fields.is_empty() {
            continue;
        }
        for _ in 0..e.count {
            let mut one: HashMap<&str, f64> = HashMap::new();
            for (kind, name, list) in &e.fields {
                let Some(n) = list else {
                    let v = read.next(kind).ok_or_else(cut)?;
                    if e.name == "vertex" && matches!(&name[..], "x" | "y" | "z") {
                        one.insert(name, v);
                    }
                    continue;
                };
                let n = read.next(n).filter(|n| (0.0..1e6).contains(n));
                let mut face = Vec::new();
                for _ in 0..n.ok_or_else(cut)? as usize {
                    let i = read.next(kind).ok_or_else(cut)?;
                    face.extend(points.get(i as usize).copied());
                }
                if e.name == "face" && name.starts_with("vertex_ind") {
                    out.extend(fan(&face));
                }
            }
            if e.name == "vertex" {
                let at = |k: &str| one.get(k).copied().unwrap_or(0.0);
                points.push([at("x"), at("y"), at("z")]);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.5]];

    fn binary(n: u32) -> Vec<u8> {
        let mut b = b"solid but binary".to_vec();
        b.resize(80, 0);
        b.extend(n.to_le_bytes());
        b.extend([0; 12]);
        for v in ONE.iter().flatten() {
            b.extend((*v as f32).to_le_bytes());
        }
        b.extend([0; 2]);
        b
    }

    #[test]
    fn all_kinds_give_the_same_triangle() {
        assert_eq!(stl(&binary(1)).unwrap(), [ONE]);
        let t = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\n\
                 vertex 0 2e0 .5\nendloop\nendfacet\nendsolid";
        assert_eq!(stl(t.as_bytes()).unwrap(), [ONE]);
        let o = "# c\nv 0 0 0\nv 1 0 0\nv 0 2 0.5\nf 1/1 2/2/2 -1\n";
        assert_eq!(obj(o).unwrap(), [ONE]);
        let head = "ply\nformat FORM 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
                    property float z\nproperty uchar red\nelement face 1\n\
                    property list uchar int vertex_indices\nend_header\n";
        let a = head.replace("FORM", "ascii") + "0 0 0 9\n1 0 0 9\n0 2 0.5 9\n3 0 1 2\n";
        assert_eq!(ply(a.as_bytes()).unwrap(), [ONE]);
        for little in [true, false] {
            let form = ["binary_big_endian", "binary_little_endian"][usize::from(little)];
            let mut b = head.replace("FORM", form).into_bytes();
            let turned = |mut v: [u8; 4]| {
                if !little {
                    v.reverse();
                }
                v
            };
            for p in ONE {
                for v in p {
                    b.extend(turned((v as f32).to_le_bytes()));
                }
                b.push(9);
            }
            b.push(3);
            for i in 0..3i32 {
                b.extend(turned(i.to_le_bytes()));
            }
            assert_eq!(ply(&b).unwrap(), [ONE]);
            assert!(ply(&b[..b.len() - 1]).is_err());
        }
    }

    #[test]
    fn damaged_files_are_errors() {
        assert!(stl(&binary(2)).unwrap_err().contains("cut off"));
        assert!(stl(b"").is_err());
        assert!(obj("v 1 2\n").is_err());
        assert!(obj("f 1 2 3\n").is_err());
        assert!(ply(b"ply\nformat ascii 1.0\nelement vertex 9\nend_header\n").is_ok());
        assert!(ply(b"plyend_header").is_err());
        let b = binary(1);
        for n in 0..b.len() {
            let _ = stl(&b[..n]);
        }
    }
}
