//! Patterns in files that other programs read: `.npz` for NumPy, `.csv` for everything else.

use crate::{Directions, Patterns, C64};
use parts::V3;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// What the numbers mean, word for word in both files.
pub const README: &str = "\
Wavelab Solver: what each microphone of an array hears from each direction.
response[f, m, t, p] = P / P0. P is the sound pressure at the port of microphone m (mean over the port) \
with all bodies there, for a plane wave of one frequency; P0 is the pressure the same wave would have at \
the origin of the coordinates with nothing there.
The wave arrives FROM the direction d = (sin theta cos phi, sin theta sin phi, cos theta): theta counts \
from +z, which points away from the top face of the board, phi from +x towards +y.
Phasors turn as e^(+jwt), as in an FFT of a recorded signal: in open air response = exp(+j k d.x) with \
k = 2 pi frequency / c and x the place of the microphone. A program that uses e^(-jwt) must take the \
complex conjugate.
Size: 1 (0 dB) in open air, 2 (6 dB) on a large rigid plate.
Found by reciprocity: the microphone sends with volume velocity Q, its far field is p = F e^(-jkr)/r, and \
response = 4 pi F / (j w rho Q).
Use: a = response[f, :, t, p] is the steering vector of a calibrated beamformer; the sum for measured \
phasors x is conj(a).x / |a|.";

impl Patterns {
    /// `.npz` or `.csv`, by the ending. The npz keeps every bit; the csv keeps the values and
    /// gives angles in degrees.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.check()?;
        let bytes = match ending(path).as_str() {
            "npz" => self.npz()?,
            "csv" => self.csv()?.into_bytes(),
            _ => {
                return Err(format!(
                    "{}: the name must end in .npz or .csv",
                    path.display()
                ))
            }
        };
        // a full disk must not leave half a file under the real name
        let part = path.with_extension("part");
        std::fs::write(&part, bytes)
            .and_then(|()| std::fs::rename(&part, path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&part);
                format!("{} could not be written: {e}", path.display())
            })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let failed = |e: String| format!("{}: {e}", path.display());
        let bytes = std::fs::read(path)
            .map_err(|e| format!("{} could not be read: {e}", path.display()))?;
        match ending(path).as_str() {
            "npz" => Self::from_npz(&bytes).map_err(failed),
            "csv" => {
                let text = String::from_utf8(bytes)
                    .map_err(|_| failed("this is not a text file".into()))?;
                Self::from_csv(&text).map_err(failed)
            }
            _ => Err(failed("the name must end in .npz or .csv".into())),
        }
    }

    fn check(&self) -> Result<(), String> {
        let mics = self.names.len();
        let expected = self.frequencies.len() * mics * self.directions.count();
        if self.places.len() != mics || self.response.len() != expected || expected == 0 {
            return Err(format!(
                "the patterns do not fit together: {mics} names, {} places, {} values where {expected} \
                 belong",
                self.places.len(),
                self.response.len()
            ));
        }
        Ok(())
    }

    fn npz(&self) -> Result<Vec<u8>, String> {
        let (f, m) = (self.frequencies.len(), self.names.len());
        let (t, p) = (self.directions.theta.len(), self.directions.phi.len());
        let reals = |v: &[f64]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let places: Vec<f64> = self.places.iter().flatten().copied().collect();
        let values: Vec<f64> = self.response.iter().flat_map(|v| [v.re, v.im]).collect();
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let (width, letters) = wide(&names);
        let (readme_width, readme) = wide(&[README]);
        let entries = [
            (
                "response",
                "<c16".to_string(),
                vec![f, m, t, p],
                reals(&values),
            ),
            (
                "frequencies",
                "<f8".into(),
                vec![f],
                reals(&self.frequencies),
            ),
            (
                "theta",
                "<f8".into(),
                vec![t],
                reals(&self.directions.theta),
            ),
            ("phi", "<f8".into(), vec![p], reals(&self.directions.phi)),
            ("names", format!("<U{width}"), vec![m], letters),
            ("places", "<f8".into(), vec![m, 3], reals(&places)),
            ("c", "<f8".into(), vec![], reals(&[self.c])),
            ("readme", format!("<U{readme_width}"), vec![], readme),
        ];
        let files: Vec<(String, Vec<u8>)> = entries
            .into_iter()
            .map(|(name, kind, shape, data)| (format!("{name}.npy"), npy(&kind, &shape, &data)))
            .collect();
        zip(&files)
    }

    fn from_npz(bytes: &[u8]) -> Result<Self, String> {
        let files = unzip(bytes)?;
        let get = |name: &str| -> Result<Array, String> {
            let data = files
                .get(format!("{name}.npy").as_str())
                .ok_or_else(|| format!("there is no array called {name}"))?;
            Array::read(data).map_err(|e| format!("array {name}: {e}"))
        };
        let places = get("places")?;
        let names = get("names")?.words()?;
        if places.shape != [names.len(), 3] {
            return Err(format!(
                "places has the shape {:?}, not [microphones, 3]",
                places.shape
            ));
        }
        let response = get("response")?;
        let directions = Directions {
            theta: get("theta")?.reals()?,
            phi: get("phi")?.reals()?,
        };
        let frequencies = get("frequencies")?.reals()?;
        let expected = [
            frequencies.len(),
            names.len(),
            directions.theta.len(),
            directions.phi.len(),
        ];
        if response.shape != expected {
            return Err(format!(
                "response has the shape {:?}, but frequencies, names, theta and phi ask for {expected:?}",
                response.shape
            ));
        }
        let c = get("c")?.reals()?.first().copied().unwrap_or(0.0);
        let out = Self {
            names,
            places: places
                .reals()?
                .chunks(3)
                .map(|v| [v[0], v[1], v[2]])
                .collect(),
            frequencies,
            directions,
            c,
            response: response.complex()?,
        };
        out.sane()
    }

    fn sane(self) -> Result<Self, String> {
        self.check()?;
        if !(self.c > 0.0 && self.c.is_finite())
            || self.frequencies.iter().any(|f| f.is_nan() || *f <= 0.0)
        {
            return Err("the speed of sound and the frequencies must be above 0".into());
        }
        Ok(self)
    }

    fn csv(&self) -> Result<String, String> {
        if let Some(bad) = self.names.iter().find(|n| n.contains([',', '\n', '"'])) {
            return Err(format!(
                "the microphone name {bad} does not fit into a table; rename it"
            ));
        }
        let mut out = String::with_capacity(100 * self.response.len() + 4000);
        for line in README.lines() {
            let _ = writeln!(out, "# {line}");
        }
        let _ = writeln!(out, "# speed of sound (m/s),{}", self.c);
        for (name, p) in self.names.iter().zip(&self.places) {
            let _ = writeln!(out, "# place (m),{name},{},{},{}", p[0], p[1], p[2]);
        }
        out.push_str(HEAD);
        out.push('\n');
        let mut values = self.response.iter();
        for f in &self.frequencies {
            for name in &self.names {
                for t in &self.directions.theta {
                    let t = t.to_degrees();
                    for (p, v) in self.directions.phi.iter().zip(&mut values) {
                        let _ = writeln!(
                            out,
                            "{f},{name},{t},{},{},{},{:.4},{:.4}",
                            p.to_degrees(),
                            v.re,
                            v.im,
                            20.0 * v.norm().log10(),
                            v.arg().to_degrees()
                        );
                    }
                }
            }
        }
        Ok(out)
    }

    fn from_csv(text: &str) -> Result<Self, String> {
        let mut c = None;
        let mut places: HashMap<&str, V3> = HashMap::new();
        // values of each column in the order they first come, and their numbers
        let mut seen: [(Vec<&str>, HashMap<&str, usize>); 4] = Default::default();
        let mut rows: Vec<([usize; 4], C64)> = Vec::new();
        let mut head = false;
        for (i, line) in text.lines().enumerate() {
            let bad = |what: &str| format!("line {}: {what}", i + 1);
            let line = line.trim();
            if let Some(note) = line.strip_prefix('#') {
                let cells: Vec<&str> = note.trim().split(',').map(str::trim).collect();
                let number = |k: usize| cells[k].parse::<f64>().map_err(|_| bad("no number"));
                match (cells[0], cells.len()) {
                    ("speed of sound (m/s)", 2) => c = Some(number(1)?),
                    ("place (m)", 5) => {
                        places.insert(cells[1], [number(2)?, number(3)?, number(4)?]);
                    }
                    _ => {}
                }
                continue;
            }
            if line.is_empty() {
                continue;
            }
            if !head {
                if line != HEAD {
                    return Err(bad(&format!("expected the header {HEAD}")));
                }
                head = true;
                continue;
            }
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            if cells.len() != 8 {
                return Err(bad("expected 8 columns"));
            }
            let mut at = [0; 4];
            for k in 0..4 {
                let (order, index) = &mut seen[k];
                at[k] = *index.entry(cells[k]).or_insert_with(|| {
                    order.push(cells[k]);
                    order.len() - 1
                });
            }
            let number = |k: usize| cells[k].parse::<f64>().map_err(|_| bad("no number"));
            rows.push((at, C64::new(number(4)?, number(5)?)));
        }
        let [frequencies, names, theta, phi] = seen.map(|(order, _)| order);
        let size = [frequencies.len(), names.len(), theta.len(), phi.len()];
        let expected: usize = size.iter().product();
        if rows.len() != expected || expected == 0 {
            return Err(format!(
                "{} rows, but every frequency, microphone and direction together make {expected}",
                rows.len()
            ));
        }
        let mut response = vec![C64::new(f64::NAN, 0.0); expected];
        for ([f, m, t, p], v) in rows {
            response[((f * size[1] + m) * size[2] + t) * size[3] + p] = v;
        }
        if response.iter().any(|v| v.re.is_nan()) {
            return Err(
                "some rows are there twice and others are missing, or a value is not a number"
                    .into(),
            );
        }
        let numbers = |v: Vec<&str>| -> Result<Vec<f64>, String> {
            let one = |s: &str| s.parse().map_err(|_| format!("{s} is no number"));
            v.into_iter().map(one).collect()
        };
        let radians =
            |v: Vec<&str>| Ok::<_, String>(numbers(v)?.into_iter().map(f64::to_radians).collect());
        let place = |n: &&str| {
            let found = places.get(n).copied();
            found.ok_or_else(|| format!("the line \"# place (m),{n},x,y,z\" is missing"))
        };
        Self {
            places: names.iter().map(place).collect::<Result<_, _>>()?,
            names: names.into_iter().map(String::from).collect(),
            frequencies: numbers(frequencies)?,
            directions: Directions {
                theta: radians(theta)?,
                phi: radians(phi)?,
            },
            c: c.ok_or("the line \"# speed of sound (m/s),…\" is missing")?,
            response,
        }
        .sane()
    }
}

const HEAD: &str = "frequency (Hz),microphone,theta (deg),phi (deg),re,im,level (dB),phase (deg)";

fn ending(path: &Path) -> String {
    let end = path.extension().and_then(|e| e.to_str());
    end.unwrap_or("").to_ascii_lowercase()
}

/// NumPy's fixed-width text: UTF-32, zeros at the end.
fn wide(words: &[&str]) -> (usize, Vec<u8>) {
    let width = words
        .iter()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(0)
        .max(1);
    let mut out = Vec::with_capacity(4 * width * words.len());
    for w in words {
        let letters = w.chars().map(u32::from).chain(std::iter::repeat(0));
        out.extend(letters.take(width).flat_map(u32::to_le_bytes));
    }
    (width, out)
}

/// NumPy's array file, version 1.0: magic, length of the header, header padded to 64 bytes, data.
fn npy(kind: &str, shape: &[usize], data: &[u8]) -> Vec<u8> {
    let sizes: String = shape.iter().map(|n| format!("{n},")).collect();
    let mut head = format!("{{'descr': '{kind}', 'fortran_order': False, 'shape': ({sizes}), }}");
    while (10 + head.len() + 1) % 64 != 0 {
        head.push(' ');
    }
    head.push('\n');
    let mut out = b"\x93NUMPY\x01\x00".to_vec();
    out.extend((head.len() as u16).to_le_bytes());
    out.extend(head.as_bytes());
    out.extend(data);
    out
}

struct Array<'a> {
    kind: String,
    shape: Vec<usize>,
    data: &'a [u8],
}

impl<'a> Array<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self, String> {
        const BROKEN: &str = "not a NumPy array";
        if bytes.len() < 12 || &bytes[..6] != b"\x93NUMPY" {
            return Err(BROKEN.into());
        }
        let (start, length) = if bytes[6] == 1 {
            (10, u16::from_le_bytes([bytes[8], bytes[9]]) as usize)
        } else {
            let n = [bytes[8], bytes[9], bytes[10], bytes[11]];
            (12, u32::from_le_bytes(n) as usize)
        };
        let end = start + length;
        let head = bytes.get(start..end).ok_or(BROKEN)?;
        let head = std::str::from_utf8(head).map_err(|_| BROKEN)?;
        let after = |key: &str| head.split_once(key).map(|(_, rest)| rest).ok_or(BROKEN);
        let kind = after("'descr':")?.split('\'').nth(1).ok_or(BROKEN)?;
        if after("'fortran_order':")?.trim_start().starts_with("True") {
            return Err("columns come first in memory; save numpy.ascontiguousarray of it".into());
        }
        let inside = after("'shape':")?.split(['(', ')']).nth(1).ok_or(BROKEN)?;
        let sizes = inside.split(',').map(str::trim).filter(|s| !s.is_empty());
        let shape: Vec<usize> = sizes
            .map(|s| s.parse().map_err(|_| BROKEN.to_string()))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            kind: kind.into(),
            shape,
            data: &bytes[end..],
        })
    }

    /// The bytes, if there are as many as the shape asks for.
    fn cells(&self, size: usize) -> Result<std::slice::ChunksExact<'a, u8>, String> {
        let count = self.shape.iter().try_fold(size, |n, s| n.checked_mul(*s));
        let data = count.and_then(|n| self.data.get(..n));
        Ok(data
            .ok_or("the file ends too early")?
            .chunks_exact(size.max(1)))
    }

    fn plain(&self, kind: &str, size: usize) -> Result<Vec<f64>, String> {
        let eight = |b: &[u8]| f64::from_le_bytes(b.try_into().unwrap_or_default());
        let four = |b: &[u8]| f64::from(f32::from_le_bytes(b.try_into().unwrap_or_default()));
        let parts = size
            / if kind.ends_with("c16") || kind.ends_with("f8") {
                8
            } else {
                4
            };
        let one = |cell: &[u8]| -> Vec<f64> {
            let width = cell.len() / parts;
            let read = |b: &[u8]| if width == 8 { eight(b) } else { four(b) };
            cell.chunks_exact(width).map(read).collect()
        };
        Ok(self.cells(size)?.flat_map(one).collect())
    }

    fn reals(&self) -> Result<Vec<f64>, String> {
        match self.kind.as_str() {
            "<f8" => self.plain("<f8", 8),
            "<f4" => self.plain("<f4", 4),
            k => Err(format!("the type is {k}; float64 is needed")),
        }
    }

    fn complex(&self) -> Result<Vec<C64>, String> {
        let flat = match self.kind.as_str() {
            "<c16" => self.plain("<c16", 16),
            "<c8" => self.plain("<c8", 8),
            k => Err(format!(
                "the type is {k}; complex64 or complex128 is needed"
            )),
        }?;
        Ok(flat
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| C64::new(v[0], v[1]))
            .collect())
    }

    fn words(&self) -> Result<Vec<String>, String> {
        let width = self
            .kind
            .strip_prefix("<U")
            .and_then(|n| n.parse::<usize>().ok());
        let width = width.ok_or_else(|| format!("the type is {}; text is needed", self.kind))?;
        let word = |cell: &[u8]| -> String {
            let codes = cell
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes(*b));
            codes
                .take_while(|c| *c != 0)
                .filter_map(char::from_u32)
                .collect()
        };
        Ok(self.cells(4 * width)?.map(word).collect())
    }
}

/// CRC-32 of the zip format.
fn crc(data: &[u8]) -> u32 {
    let table: Vec<u32> = (0..256u32)
        .map(|i| (0..8).fold(i, |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())))
        .collect();
    let step = |c: u32, b: &u8| table[((c ^ u32::from(*b)) & 255) as usize] ^ (c >> 8);
    !data.iter().fold(!0, step)
}

/// A zip archive without compression, as numpy.savez writes it.
fn zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let too_big = "the patterns are above 4 GB; take fewer directions or frequencies";
        let size = u32::try_from(data.len()).map_err(|_| too_big)?;
        let start = u32::try_from(out.len()).map_err(|_| too_big)?;
        // needs version 2.0, no flags, stored, 1 January 1980
        let mut about = Vec::new();
        for v in [20u16, 0, 0, 0, 0x21] {
            about.extend(v.to_le_bytes());
        }
        for v in [crc(data), size, size] {
            about.extend(v.to_le_bytes());
        }
        about.extend((name.len() as u16).to_le_bytes());
        about.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let start = u32::try_from(out.len()).map_err(|_| "the patterns are above 4 GB")?;
    let count = files.len() as u16;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    Ok(out)
}

/// The files in a zip archive without compression, by name.
fn unzip(bytes: &[u8]) -> Result<HashMap<&str, &[u8]>, String> {
    const BROKEN: &str = "the archive is broken or not an npz file";
    let short = |at: usize| -> Result<usize, String> {
        let b = bytes.get(at..at + 2).ok_or(BROKEN)?;
        Ok(u16::from_le_bytes([b[0], b[1]]) as usize)
    };
    let long = |at: usize| -> Result<usize, String> {
        let b = bytes.get(at..at + 4).ok_or(BROKEN)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let end = bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or(BROKEN)?;
    let mut at = long(end + 16)?;
    let mut out = HashMap::new();
    for _ in 0..short(end + 10)? {
        if bytes.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(BROKEN.into());
        }
        let (way, sum, size) = (short(at + 10)?, long(at + 16)?, long(at + 20)?);
        let (name, extra, note) = (short(at + 28)?, short(at + 30)?, short(at + 32)?);
        let start = long(at + 42)?;
        let word = bytes.get(at + 46..at + 46 + name).ok_or(BROKEN)?;
        let word = std::str::from_utf8(word).map_err(|_| BROKEN)?;
        if way != 0 {
            return Err(format!("{word} is compressed; save it with numpy.savez"));
        }
        if size == u32::MAX as usize || start == u32::MAX as usize {
            return Err("archives above 4 GB are not read".into());
        }
        let data = start + 30 + short(start + 26)? + short(start + 28)?;
        let data = bytes.get(data..data + size).ok_or(BROKEN)?;
        if crc(data) as usize != sum {
            return Err(format!("{word} is damaged"));
        }
        out.insert(word, data);
        at += 46 + name + extra + note;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bodies, Body, Free};

    fn sample() -> Patterns {
        let free = Free {
            frequencies: vec![39e3, 41e3],
            ..Free::line(3, 4.29e-3, 343.2, 40e3)
        };
        let at = [0.01, -0.02, 0.005];
        let bodies = vec![Body::Dot { at, size: 3e-3 }];
        let mut p = Patterns::sample(&Bodies { free, bodies }, &Directions::dome(0.3)).unwrap();
        p.names[1] = "left µ".into();
        p
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let at = std::env::temp_dir().join(format!("mic-array-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    #[test]
    fn crc_of_the_check_string() {
        // the check value every CRC-32 is listed with
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn both_files_come_back() {
        let (at, p) = (folder("round"), sample());
        let npz = at.join("a.npz");
        p.save(&npz).unwrap();
        assert_eq!(Patterns::load(&npz).unwrap(), p);
        let csv = at.join("a.csv");
        p.save(&csv).unwrap();
        let q = Patterns::load(&csv).unwrap();
        assert_eq!(
            (&q.response, &q.names, &q.places),
            (&p.response, &p.names, &p.places)
        );
        for (a, b) in q.directions.phi.iter().zip(&p.directions.phi) {
            assert!((a - b).abs() < 1e-14);
        }
        std::fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn broken_files_say_so() {
        let mut bytes = sample().npz().unwrap();
        assert!(Patterns::from_npz(&bytes[..500]).is_err());
        bytes[400] ^= 1;
        let e = Patterns::from_npz(&bytes).unwrap_err();
        assert!(e.contains("damaged"), "{e}");
        assert!(Patterns::from_csv("a,b\n1,2\n")
            .unwrap_err()
            .contains("line 1"));
        let text = sample().csv().unwrap();
        let cut = &text[..text.trim_end().rfind('\n').unwrap()];
        assert!(Patterns::from_csv(cut).unwrap_err().contains("rows"));
    }

    /// NumPy itself reads what is written here, and what NumPy writes is read here.
    #[test]
    fn numpy_reads_and_writes_it() {
        let have = std::process::Command::new("python3")
            .args(["-c", "import numpy"])
            .status();
        if !have.is_ok_and(|s| s.success()) {
            eprintln!("skipped: no NumPy here");
            return;
        }
        let (at, p) = (folder("numpy"), sample());
        p.save(&at.join("a.npz")).unwrap();
        p.save(&at.join("a.csv")).unwrap();
        let script = r##"
import csv, sys, numpy as np
d = np.load("a.npz")
r = d["response"]
assert r.dtype == np.complex128 and r.shape == (2, 3, len(d["theta"]), len(d["phi"]))
assert list(d["names"]) == ["m1", "left µ", "m3"], d["names"]
assert "e^(+jwt)" in str(d["readme"])
# the definition, by an independent formula: free air plus the small body of the test
k = 2*np.pi*d["frequencies"]/float(d["c"])
t, p = np.meshgrid(d["theta"], d["phi"], indexing="ij")
u = np.stack([np.sin(t)*np.cos(p), np.sin(t)*np.sin(p), np.cos(t)], -1)
s = np.array([0.01, -0.02, 0.005])
dist = np.linalg.norm(d["places"] - s, axis=1)
want = np.exp(1j*np.einsum("f,tpx,mx->fmtp", k, u, d["places"])) \
     + np.exp(1j*np.einsum("f,tpx,x->ftp", k, u, s))[:, None] \
     * (3e-3/dist*np.exp(-1j*np.outer(k, dist)))[:, :, None, None]
assert abs(r - want).max() < 1e-12, abs(r - want).max()
rows = [x for x in csv.reader(open("a.csv", encoding="utf-8")) if not x[0].startswith("#")]
assert len(rows) == r.size + 1 and rows[0][2] == "theta (deg)"
v = np.array([complex(float(x[4]), float(x[5])) for x in rows[1:]]).reshape(r.shape)
assert (v == r).all()
level = np.array([float(x[6]) for x in rows[1:]]).reshape(r.shape)
assert abs(level - 20*np.log10(abs(r))).max() < 1e-4
np.savez("b.npz", **{n: d[n] for n in d.files if n != "response"}, response=r.astype(np.complex64))
"##;
        let out = std::process::Command::new("python3")
            .args(["-I", "-c", script])
            .current_dir(&at)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let q = Patterns::load(&at.join("b.npz")).unwrap();
        let far = |(a, b): (&C64, &C64)| (a - b).norm();
        let worst = q
            .response
            .iter()
            .zip(&p.response)
            .map(far)
            .fold(0.0, f64::max);
        assert!(worst < 1e-6 && q.names == p.names, "{worst}");
        std::fs::remove_dir_all(at).unwrap();
    }
}
