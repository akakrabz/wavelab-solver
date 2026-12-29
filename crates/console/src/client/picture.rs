//! Pictures between the lines, as kitty shows them: signs stand for their parts, and move like text.

use std::io::Cursor;

use super::style::{Ink, Rgb, Row};

/// A piece of a picture. Its colour tells which one, and marks on it the row.
const SIGN: char = '\u{10eeee}';
/// Mark for each row, from the list in kitty's description.
const ROWS: [char; 16] = [
    '\u{305}', '\u{30d}', '\u{30e}', '\u{310}', '\u{312}', '\u{33d}', '\u{33e}', '\u{33f}',
    '\u{346}', '\u{34a}', '\u{34b}', '\u{34c}', '\u{350}', '\u{351}', '\u{352}', '\u{357}',
];
/// Bytes in one code.
const PART: usize = 4096;

pub struct Picture {
    /// What tells the terminal the picture.
    pub codes: String,
    pub rows: Vec<Row>,
}

impl Picture {
    /// From a PNG, `rows` high and at most `most` columns wide. `cell`: width and height of a letter in pixels.
    pub fn new(png: &[u8], id: u32, rows: usize, most: usize, cell: [f64; 2]) -> Option<Self> {
        let picture = Pixels::read(png)?;
        let shape = picture.wide as f64 / picture.high as f64;
        let mut rows = rows.min(ROWS.len());
        let mut columns = rows as f64 * cell[1] * shape / cell[0];
        if columns > most as f64 {
            rows = (rows as f64 * most as f64 / columns).round().max(1.0) as usize;
            columns = most as f64;
        }
        let columns = columns.round().max(1.0) as usize;
        let high = rows as f64 * cell[1];
        let png = picture.shrink(high * shape, high).write()?;
        let id = id % (1 << 24);
        let mut codes = String::new();
        let mut front = format!("a=T,U=1,q=2,f=100,i={id},c={columns},r={rows},");
        let text = base64(&png);
        let mut parts = text.as_bytes().chunks(PART).peekable();
        while let Some(part) = parts.next() {
            let more = u8::from(parts.peek().is_some());
            let part = String::from_utf8_lossy(part);
            codes += &format!("\x1b_G{front}m={more};{part}\x1b\\");
            front.clear();
        }
        let [_, r, g, b] = id.to_be_bytes();
        let row = |mark: &char| {
            let signs = format!("{SIGN}{mark}{}", SIGN.to_string().repeat(columns - 1));
            Row::new(Ink::Own(Rgb(r, g, b)), signs)
        };
        Some(Self {
            codes,
            rows: ROWS[..rows].iter().map(row).collect(),
        })
    }
}

/// Red, green, blue and alpha.
struct Pixels {
    wide: usize,
    high: usize,
    all: Vec<[u8; 4]>,
}

impl Pixels {
    fn read(png: &[u8]) -> Option<Self> {
        let mut png = png::Decoder::new(Cursor::new(png));
        png.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut png = png.read_info().ok()?;
        let mut bytes = vec![0; png.output_buffer_size()?];
        let info = png.next_frame(&mut bytes).ok()?;
        let bytes = bytes.get(..info.buffer_size())?;
        let all: Vec<[u8; 4]> = match info.color_type {
            png::ColorType::Rgba => bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect(),
            png::ColorType::GrayscaleAlpha => bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            _ => return None,
        };
        let (wide, high) = (info.width as usize, info.height as usize);
        (wide > 0 && all.len() == wide * high).then_some(Self { wide, high, all })
    }

    /// Smaller, each pixel the mean of those it stands for; never larger.
    fn shrink(self, wide: f64, high: f64) -> Self {
        let (wide, high) = (
            wide.round().max(1.0) as usize,
            high.round().max(1.0) as usize,
        );
        if wide >= self.wide || high >= self.high {
            return self;
        }
        let part = |n: usize, new: usize, old: usize| n * old / new..((n + 1) * old).div_ceil(new);
        let mut all = Vec::with_capacity(wide * high);
        for y in 0..high {
            for x in 0..wide {
                let (mut sum, mut weight, mut count) = ([0; 3], 0, 0);
                for row in part(y, high, self.high) {
                    for pixel in &self.all[row * self.wide..][part(x, wide, self.wide)] {
                        let alpha = u32::from(pixel[3]);
                        for (sum, value) in sum.iter_mut().zip(pixel) {
                            *sum += u32::from(*value) * alpha;
                        }
                        weight += alpha;
                        count += 1;
                    }
                }
                let [r, g, b] = sum.map(|sum| (sum / weight.max(1)) as u8);
                all.push([r, g, b, (weight / count) as u8]);
            }
        }
        Self { wide, high, all }
    }

    fn write(&self) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut png = png::Encoder::new(&mut out, self.wide as u32, self.high as u32);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let mut png = png.write_header().ok()?;
        png.write_image_data(self.all.as_flattened()).ok()?;
        png.finish().ok()?;
        Some(out)
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |n: usize| u32::from(three.get(n).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for n in 0..4 {
            match n <= three.len() {
                true => out.push(LETTERS[(bits >> (18 - 6 * n) & 63) as usize].into()),
                false => out.push('='),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_for_bytes() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }

    #[test]
    fn a_picture_gets_smaller() {
        let (wide, high) = (300, 200);
        // black left, white right, and the last row cannot be seen
        let pixel = |n: usize| {
            let light = if n % wide < 150 { 0 } else { 255 };
            [light, light, light, if n / wide == 199 { 0 } else { 255 }]
        };
        let all = (0..wide * high).map(pixel).collect();
        let png = Pixels { wide, high, all }.write().unwrap();
        let small = Pixels::read(&png).unwrap().shrink(30.0, 20.0);
        assert_eq!((small.wide, small.high), (30, 20));
        assert_eq!((small.all[14], small.all[15]), ([0, 0, 0, 255], [255; 4]));
        assert_eq!(small.all[599], [255, 255, 255, 229]);

        let picture = Picture::new(&png, 258, 10, 80, [10.0, 20.0]).unwrap();
        assert_eq!(picture.rows.len(), 10);
        assert!(picture.rows.iter().all(|row| row.cells() == 30));
        assert_eq!(picture.rows[0].pieces[0].ink, Ink::Own(Rgb(0, 1, 2)));
        assert!(picture
            .codes
            .starts_with("\x1b_Ga=T,U=1,q=2,f=100,i=258,c=30,r=10,m="));
        assert!(picture.codes.ends_with("\x1b\\"));
        // too wide for the window
        let picture = Picture::new(&png, 1, 10, 15, [10.0, 20.0]).unwrap();
        assert_eq!((picture.rows[0].cells(), picture.rows.len()), (15, 5));
        assert!(Picture::new(&png[..100], 1, 10, 15, [10.0, 20.0]).is_none());
    }
}
