//! Patterns in files that other programs read: `.npz` for NumPy, `.csv` for everything else.

use crate::Patterns;
use std::fmt::Write as _;
use std::path::Path;

/// What the numbers mean, word for word in both files.
const README: &str = "\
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
    let too_big = "the patterns are above 4 GB; take fewer directions or frequencies";
    for (name, data) in files {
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
    let start = u32::try_from(out.len()).map_err(|_| too_big)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hears::tests::{Bodies, Body};
    use crate::patterns::tests::dome;
    use crate::Free;

    fn sample() -> Patterns {
        let free = Free {
            frequencies: vec![39e3, 41e3],
            ..Free::line(3, 4.29e-3, 343.2, 40e3)
        };
        let at = [0.01, -0.02, 0.005];
        let bodies = vec![Body::Dot { at, size: 3e-3 }];
        let mut p = Patterns::sample(&Bodies { free, bodies }, &dome(0.3)).unwrap();
        p.names[1] = "left µ".into();
        p
    }

    #[test]
    fn crc_of_the_check_string() {
        // the check value every CRC-32 is listed with
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn a_table_has_a_row_for_every_number() {
        let p = sample();
        let text = p.csv().unwrap();
        let rows: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!((rows[0], rows.len()), (HEAD, p.response.len() + 1));
        for (row, v) in rows[1..].iter().zip(&p.response) {
            let cells: Vec<&str> = row.split(',').collect();
            assert_eq!((cells[4].parse(), cells[5].parse()), (Ok(v.re), Ok(v.im)));
        }
    }

    #[test]
    fn numpy_reads_it() {
        let have = std::process::Command::new("python3")
            .args(["-c", "import numpy"])
            .status();
        if !have.is_ok_and(|s| s.success()) {
            eprintln!("skipped: no NumPy here");
            return;
        }
        let p = sample();
        let at = std::env::temp_dir().join(format!("mic-array-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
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
        std::fs::remove_dir_all(at).unwrap();
    }
}
