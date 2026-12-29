//! Colours of the console, and rows made of pieces in different colours.

use crate::text::{cell, cells};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// From here to `other`, `part` of the way.
    pub fn to(self, other: Self, part: f32) -> Self {
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part) as u8;
        Self(
            mix(self.0, other.0),
            mix(self.1, other.1),
            mix(self.2, other.2),
        )
    }

    fn is_dark(self) -> bool {
        2 * u32::from(self.0) + 7 * u32::from(self.1) + u32::from(self.2) < 1280
    }

    /// The nearest of the 256 that every theme leaves alone.
    fn index(self) -> u8 {
        let [r, g, b] = [self.0, self.1, self.2].map(i32::from);
        let step = |v: i32| if v < 48 { 0 } else { ((v - 35) / 40).min(5) };
        let level = |n: i32| if n == 0 { 0 } else { 55 + 40 * n };
        let cube = [step(r), step(g), step(b)];
        let grey = (((r + g + b) / 3 - 3) / 10).clamp(0, 23);
        let far = |c: [i32; 3]| (c[0] - r).pow(2) + (c[1] - g).pow(2) + (c[2] - b).pow(2);
        let index = if far([8 + 10 * grey; 3]) < far(cube.map(level)) {
            232 + grey
        } else {
            16 + 36 * cube[0] + 6 * cube[1] + cube[2]
        };
        index as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    /// As the terminal writes.
    Text,
    Dim,
    Accent,
    Value,
    Good,
    Warn,
    Error,
    Own(Rgb),
}

/// What a row lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ground {
    None,
    /// The newest line.
    Last,
    /// The line being typed.
    Prompt,
    /// The bar at the bottom.
    Bar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub accent: Rgb,
    /// The far end of a gradient that begins with `accent`.
    pub far: Rgb,
    /// Letters on `accent`.
    pub on_accent: Rgb,
    value: Rgb,
    dim: Rgb,
    good: Rgb,
    warn: Rgb,
    error: Rgb,
    /// Last, prompt, bar; none while the terminal's own background is unknown.
    grounds: Option<[Rgb; 3]>,
    /// 24-bit colours.
    full: bool,
}

impl Theme {
    /// For a terminal that has not told its background; `dark` if something else did.
    pub fn guess(dark: Option<bool>, full: bool) -> Self {
        let known = |dark: bool| match dark {
            true => Rgb(0, 0, 0),
            false => Rgb(255, 255, 255),
        };
        if let Some(dark) = dark {
            return Self {
                grounds: None,
                ..Self::new(known(dark), full)
            };
        }
        // in the middle, to be read on both
        Self {
            accent: Rgb(0, 135, 175),
            far: Rgb(200, 90, 160),
            on_accent: Rgb(0, 0, 0),
            value: Rgb(175, 100, 0),
            dim: Rgb(128, 128, 128),
            good: Rgb(70, 140, 40),
            warn: Rgb(205, 95, 0),
            error: Rgb(240, 40, 40),
            grounds: None,
            full,
        }
    }

    /// `ground`: the terminal's background.
    pub fn new(ground: Rgb, full: bool) -> Self {
        let grounds = |tint: Rgb, ink: Rgb| {
            Some([
                ground.to(ink, 0.08),
                ground.to(tint, 0.15),
                ground.to(ink, 0.13),
            ])
        };
        if ground.is_dark() {
            return Self {
                accent: Rgb(94, 226, 255),
                far: Rgb(255, 98, 200),
                on_accent: Rgb(8, 12, 20),
                value: Rgb(255, 196, 110),
                dim: Rgb(154, 162, 182),
                good: Rgb(112, 226, 142),
                warn: Rgb(255, 180, 84),
                error: Rgb(255, 124, 124),
                grounds: grounds(Rgb(94, 226, 255), Rgb(255, 255, 255)),
                full,
            };
        }
        Self {
            accent: Rgb(0, 112, 160),
            far: Rgb(176, 32, 140),
            on_accent: Rgb(255, 255, 255),
            value: Rgb(140, 78, 0),
            dim: Rgb(92, 99, 112),
            good: Rgb(24, 112, 48),
            warn: Rgb(150, 84, 0),
            error: Rgb(188, 28, 36),
            grounds: grounds(Rgb(0, 112, 160), Rgb(0, 0, 0)),
            full,
        }
    }

    /// The same once the terminal has told.
    pub fn on(&self, ground: Rgb) -> Self {
        Self::new(ground, self.full)
    }

    /// Has the terminal told its background?
    pub fn sure(&self) -> bool {
        self.grounds.is_some()
    }

    fn ground(&self, ground: Ground) -> Option<Rgb> {
        let [last, prompt, bar] = self.grounds?;
        match ground {
            Ground::None => None,
            Ground::Last => Some(last),
            Ground::Prompt => Some(prompt),
            Ground::Bar => Some(bar),
        }
    }

    fn ink(&self, ink: Ink) -> Option<Rgb> {
        Some(match ink {
            Ink::Text => return None,
            Ink::Dim => self.dim,
            Ink::Accent => self.accent,
            Ink::Value => self.value,
            Ink::Good => self.good,
            Ink::Warn => self.warn,
            Ink::Error => self.error,
            Ink::Own(rgb) => rgb,
        })
    }

    fn code(&self, layer: u8, rgb: Rgb) -> String {
        match self.full {
            true => format!(";{layer};2;{};{};{}", rgb.0, rgb.1, rgb.2),
            false => format!(";{layer};5;{}", rgb.index()),
        }
    }

    /// The bytes for a row. A ground reaches to the edge of a window with `width` columns.
    pub fn paint(&self, row: &Row, ground: Ground, width: usize) -> String {
        let ground = self.ground(ground).map(|g| self.code(48, g));
        let ground = ground.unwrap_or_default();
        let mut out = String::new();
        if let Some(link) = &row.link {
            out += &format!("\x1b]8;;{link}\x1b\\");
        }
        for piece in &row.pieces {
            let mut codes = String::new();
            if piece.bold {
                codes += ";1";
            }
            codes += &match piece.on {
                Some(on) => self.code(48, on),
                None => ground.clone(),
            };
            if let Some(ink) = self.ink(piece.ink) {
                codes += &self.code(38, ink);
            }
            match codes.strip_prefix(';') {
                Some(codes) => out += &format!("\x1b[{codes}m{}\x1b[0m", piece.text),
                None => out += &piece.text,
            }
        }
        if row.link.is_some() {
            out += "\x1b]8;;\x1b\\";
        }
        // in a full row this would take the last letter away
        let full = row.cells() > 0 && row.cells().is_multiple_of(width.max(1));
        if !ground.is_empty() && !full {
            out += &format!("\x1b[0{ground}m\x1b[K\x1b[0m");
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub ink: Ink,
    pub bold: bool,
    /// Its own ground.
    pub on: Option<Rgb>,
}

/// One row of the screen, or one line before it is wrapped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub pieces: Vec<Piece>,
    /// Where a click on it leads.
    pub link: Option<String>,
}

impl Row {
    pub fn new(ink: Ink, text: impl Into<String>) -> Self {
        Self::default().add(ink, text)
    }

    pub fn add(self, ink: Ink, text: impl Into<String>) -> Self {
        self.piece(ink, text, false, None)
    }

    pub fn bold(self, ink: Ink, text: impl Into<String>) -> Self {
        self.piece(ink, text, true, None)
    }

    pub fn piece(mut self, ink: Ink, text: impl Into<String>, bold: bool, on: Option<Rgb>) -> Self {
        let text = text.into();
        if !text.is_empty() {
            self.pieces.push(Piece {
                text,
                ink,
                bold,
                on,
            });
        }
        self
    }

    pub fn join(mut self, other: Self) -> Self {
        self.pieces.extend(other.pieces);
        self
    }

    /// Letters that go from one colour to another.
    pub fn fade(mut self, text: &str, from: Rgb, to: Rgb) -> Self {
        let last = text.chars().count().saturating_sub(1).max(1) as f32;
        for (n, c) in text.chars().enumerate() {
            let ink = Ink::Own(from.to(to, n as f32 / last));
            self = self.bold(ink, c);
        }
        self
    }

    pub fn text(&self) -> String {
        self.pieces
            .iter()
            .map(|piece| piece.text.as_str())
            .collect()
    }

    pub fn cells(&self) -> usize {
        self.pieces.iter().map(|piece| cells(&piece.text)).sum()
    }

    /// Shortened to `width` columns, with `cut` where something is left out.
    pub fn fit(self, width: usize, cut: &str) -> Self {
        if self.cells() <= width {
            return self;
        }
        let mut left = width.saturating_sub(cells(cut));
        let mut out = Self {
            link: self.link,
            ..Self::default()
        };
        for piece in self.pieces {
            let wide = cells(&piece.text);
            if wide <= left {
                left -= wide;
                out.pieces.push(piece);
                continue;
            }
            let mut text = String::new();
            for c in piece.text.chars() {
                if cell(c) > left {
                    break;
                }
                left -= cell(c);
                text.push(c);
            }
            if width >= cells(cut) {
                text += cut;
            }
            out.pieces.push(Piece { text, ..piece });
            break;
        }
        out
    }
}

/// A command with its parts told apart. `own`: typed here, not by a button or elsewhere.
pub fn command(line: &str, own: bool) -> Row {
    let mut row = Row::default();
    let mut first = "";
    for (n, word) in line.split_inclusive(' ').enumerate() {
        let bare = word.trim_end();
        let names = ["set", "get", "reset", "sweep"].contains(&first);
        row = match n {
            0 => {
                first = bare;
                match own {
                    true => row.bold(Ink::Accent, word),
                    false => row.add(Ink::Dim, word),
                }
            }
            _ if bare.starts_with("--") => row.add(Ink::Dim, word),
            1 if names => row.add(Ink::Text, word),
            _ => row.add(Ink::Value, word),
        };
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_near_in_the_palette_of_256() {
        for (rgb, index) in [
            (Rgb(0, 0, 0), 16),
            (Rgb(255, 255, 255), 231),
            (Rgb(255, 0, 0), 196),
            (Rgb(95, 215, 255), 81),
            (Rgb(128, 128, 128), 244),
        ] {
            assert_eq!(rgb.index(), index, "{rgb:?}");
        }
    }

    #[test]
    fn rows_are_shortened_with_their_colours() {
        let row = Row::new(Ink::Good, "✔ ").add(Ink::Text, "one two 三");
        assert_eq!(row.cells(), 12);
        for (width, text) in [
            (12, "✔ one two 三"),
            (11, "✔ one two …"),
            (8, "✔ one t…"),
            (3, "✔ …"),
            (2, "✔…"),
            (1, "…"),
            (0, ""),
        ] {
            let short = row.clone().fit(width, "…");
            assert_eq!(short.text(), text);
            assert!(short.pieces.iter().skip(1).all(|p| p.ink == Ink::Text));
        }
    }

    /// As the accessibility rules (WCAG) count it, on usual backgrounds.
    #[test]
    fn everything_can_be_read() {
        let light = |c: Rgb| {
            let [r, g, b] = [c.0, c.1, c.2].map(|part| {
                let part = f64::from(part) / 255.0;
                match part <= 0.04045 {
                    true => part / 12.92,
                    false => ((part + 0.055) / 1.055).powf(2.4),
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let contrast = |a: Rgb, b: Rgb| {
            let (a, b) = (light(a), light(b));
            a.max(b) / a.min(b)
        };
        for ground in [
            Rgb(0, 0, 0),
            Rgb(35, 38, 39),
            Rgb(40, 42, 54),
            Rgb(255, 255, 255),
            Rgb(253, 246, 227),
        ] {
            let theme = Theme::new(ground, true);
            let [last, prompt, bar] = theme.grounds.unwrap();
            for ink in [
                theme.accent,
                theme.value,
                theme.dim,
                theme.good,
                theme.warn,
                theme.error,
            ] {
                for on in [ground, last, prompt, bar] {
                    let found = contrast(ink, on);
                    assert!(found >= 3.6, "{ink:?} on {on:?}: {found:.2}");
                }
            }
            for part in [0.0, 0.5, 1.0] {
                let on = theme.accent.to(theme.far, part);
                assert!(contrast(theme.on_accent, on) >= 4.5);
            }
        }
    }

    #[test]
    fn a_command_is_told_apart() {
        let inks = |line| {
            let row = command(line, true);
            assert_eq!(row.text(), line);
            row.pieces.iter().map(|p| p.ink).collect::<Vec<_>>()
        };
        assert_eq!(inks("set line.z0 75"), [Ink::Accent, Ink::Text, Ink::Value]);
        assert_eq!(
            inks("save a --replace"),
            [Ink::Accent, Ink::Value, Ink::Dim]
        );
        assert_eq!(inks(""), []);
    }
}
