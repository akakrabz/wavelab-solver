//! Puts the demos, small copies of their pictures and the lessons into the program.
//!
//! Reads demos/TAB/NAME.txt, docs/img/demos/TAB-NAME.png and lessons/TAB/N-NAME.txt; writes `demos.rs` and `lessons.rs`
//! for the files of these names in src/.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

/// Pixels of the largest small copy.
const BOX: [usize; 2] = [320, 213];
/// Colours of a small copy.
const COLOURS: usize = 128;

type Rgb = [u8; 3];

fn main() -> Result<(), String> {
    let var = |name: &str| std::env::var(name).map_err(|e| format!("{name}: {e}"));
    let root = PathBuf::from(var("CARGO_MANIFEST_DIR")?).join("../..");
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let out = PathBuf::from(var("OUT_DIR")?);
    println!("cargo:rerun-if-changed=build.rs");
    for what in ["demos", "lessons"] {
        let code = list(&root, what, &out)?;
        let to = out.join(what).with_extension("rs");
        fs::write(&to, code).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

/// The files of a folder as a Rust constant; small copies of their pictures go to `out`.
fn list(root: &Path, what: &str, out: &Path) -> Result<String, String> {
    let (texts, pictures) = (root.join(what), root.join("docs/img").join(what));
    // cargo looks at everything in them; one that is not there yet would build the app anew each time
    for folder in [&texts, &pictures] {
        let mut there = folder.as_path();
        while !there.exists() && there.parent().is_some_and(|up| up != root) {
            there = there.parent().unwrap_or(root);
        }
        println!("cargo:rerun-if-changed={}", there.display());
    }

    let mut code = "const FILES: &[File] = &[\n".to_owned();
    for tab in inside(&texts)?.iter().filter(|p| p.is_dir()) {
        for file in inside(tab)? {
            if file.extension().is_none_or(|e| e != "txt") {
                continue;
            }
            let word = |p: &Path| p.file_stem().unwrap_or_default().display().to_string();
            let (tab, name) = (word(tab), word(&file));
            let whole = format!("{tab}-{name}.png");
            let picture = pictures.join(&whole);
            let mut small = "None".to_owned();
            if picture.exists() {
                match shrink(&picture) {
                    Ok(bytes) => {
                        let to = out.join(&whole);
                        fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))?;
                        small = format!("Some(include_bytes!({:?}))", to.display().to_string());
                    }
                    Err(e) => println!("cargo:warning={}: {e}", picture.display()),
                }
            }
            let file = file.display().to_string();
            writeln!(
                code,
                "    File {{ folder: {tab:?}, name: {name:?}, text: include_str!({file:?}), picture: {small} }},"
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(code + "];\n")
}

/// What is in a folder, by name; nothing if it is not there.
fn inside(folder: &Path) -> Result<Vec<PathBuf>, String> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let fail = |e: std::io::Error| format!("{}: {e}", folder.display());
    let all = fs::read_dir(folder).map_err(fail)?;
    let all: Result<Vec<_>, _> = all.map(|e| e.map(|e| e.path())).collect();
    let mut all = all.map_err(fail)?;
    all.sort();
    Ok(all)
}

/// A PNG with few colours that fits in [`BOX`].
fn shrink(file: &Path) -> Result<Vec<u8>, String> {
    let (size, pixels) = read(file)?;
    let (size, pixels) = resize(size, &pixels);
    let (palette, places) = reduce(&pixels);
    let mut out = Vec::new();
    let mut png = png::Encoder::new(&mut out, size[0] as u32, size[1] as u32);
    png.set_color(png::ColorType::Indexed);
    png.set_depth(png::BitDepth::Eight);
    png.set_palette(palette.concat());
    png.set_compression(png::Compression::High);
    png.set_filter(png::Filter::NoFilter);
    let mut png = png.write_header().map_err(|e| e.to_string())?;
    png.write_image_data(&places).map_err(|e| e.to_string())?;
    png.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

fn read(file: &Path) -> Result<([usize; 2], Vec<Rgb>), String> {
    let open = File::open(file).map_err(|e| e.to_string())?;
    let mut png = png::Decoder::new(BufReader::new(open));
    png.set_transformations(png::Transformations::normalize_to_color8());
    let mut png = png.read_info().map_err(|e| e.to_string())?;
    let bytes = png.output_buffer_size().ok_or("too large")?;
    let mut bytes = vec![0; bytes];
    let info = png.next_frame(&mut bytes).map_err(|e| e.to_string())?;
    let bytes = &bytes[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgb => bytes.as_chunks().0.to_vec(),
        png::ColorType::Rgba => rgb(bytes.as_chunks().0),
        png::ColorType::Grayscale => bytes.iter().map(|c| [*c; 3]).collect(),
        other => return Err(format!("{other:?} pixels are not known here")),
    };
    Ok(([info.width as usize, info.height as usize], pixels))
}

fn rgb(pixels: &[[u8; 4]]) -> Vec<Rgb> {
    pixels.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect()
}

/// Means of the light, not of its code, so that thin lines on a dark ground stay bright.
fn resize([w, h]: [usize; 2], from: &[Rgb]) -> ([usize; 2], Vec<Rgb>) {
    let scale = (w as f64 / BOX[0] as f64)
        .max(h as f64 / BOX[1] as f64)
        .max(1.0);
    let side = |n: usize| ((n as f64 / scale).round() as usize).max(1);
    let to = [side(w), side(h)];
    let light: Vec<f32> = (0..256).map(|c| (c as f32 / 255.0).powf(2.2)).collect();
    // source pixels of each target pixel, with their shares
    let shares = |n: usize, to: usize| -> Vec<Vec<(usize, f32)>> {
        let step = n as f64 / to as f64;
        let share = |i: usize| {
            let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
            let last = (b.ceil() as usize).min(n);
            let part = move |k: usize| (b.min(k as f64 + 1.0) - a.max(k as f64)) / step;
            (a as usize..last).map(|k| (k, part(k) as f32)).collect()
        };
        (0..to).map(share).collect()
    };
    let (columns, rows) = (shares(w, to[0]), shares(h, to[1]));
    let mut out = Vec::with_capacity(to[0] * to[1]);
    for row in &rows {
        for column in &columns {
            let mut sum = [0f32; 3];
            for (y, a) in row {
                for (x, b) in column {
                    let c = from[y * w + x];
                    for k in 0..3 {
                        sum[k] += a * b * light[usize::from(c[k])];
                    }
                }
            }
            out.push(sum.map(|s| (s.powf(1.0 / 2.2) * 255.0).round() as u8));
        }
    }
    (to, out)
}

/// A group of colours.
struct Group {
    colours: Vec<(Rgb, f64)>,
    mean: [f64; 3],
    /// Channel that varies most, and the error of the whole group.
    axis: usize,
    error: f64,
}

impl Group {
    fn new(colours: Vec<(Rgb, f64)>) -> Self {
        let weight: f64 = colours.iter().map(|c| c.1).sum();
        let sum = |k: usize, power: i32| -> f64 {
            let all = colours.iter();
            all.map(|(c, n)| f64::from(c[k]).powi(power) * n).sum()
        };
        let mean = [0, 1, 2].map(|k| sum(k, 1) / weight);
        let error = [0, 1, 2].map(|k| sum(k, 2) - mean[k] * mean[k] * weight);
        let axis = (0..3).fold(0, |a, b| if error[b] > error[a] { b } else { a });
        Self {
            axis: if colours.len() > 1 { axis } else { 0 },
            error: if colours.len() > 1 {
                error.iter().sum()
            } else {
                0.0
            },
            colours,
            mean,
        }
    }
}

/// Palette and each pixel's place in it: the group with the largest error is cut in two at its mean, again and again.
fn reduce(pixels: &[Rgb]) -> (Vec<Rgb>, Vec<u8>) {
    let mut count: HashMap<Rgb, f64> = HashMap::new();
    for c in pixels {
        *count.entry(*c).or_default() += 1.0;
    }
    let mut colours: Vec<_> = count.into_iter().collect();
    // the same file each time
    colours.sort_by_key(|c| c.0);
    let mut groups = vec![Group::new(colours)];
    while groups.len() < COLOURS {
        let worst = (0..groups.len()).fold(0, |a, b| {
            if groups[b].error > groups[a].error {
                b
            } else {
                a
            }
        });
        if groups[worst].error < 0.1 {
            break;
        }
        let Group {
            colours,
            mean,
            axis,
            ..
        } = groups.swap_remove(worst);
        let (low, high) = colours
            .into_iter()
            .partition(|(c, _)| f64::from(c[axis]) <= mean[axis]);
        groups.extend([Group::new(low), Group::new(high)]);
    }
    groups.sort_by_key(|g| g.mean.map(|x| x as u8));
    let mut place = HashMap::new();
    for (i, group) in groups.iter().enumerate() {
        place.extend(group.colours.iter().map(|(c, _)| (*c, i as u8)));
    }
    let palette = groups.iter().map(|g| g.mean.map(|x| x.round() as u8));
    (palette.collect(), pixels.iter().map(|c| place[c]).collect())
}
