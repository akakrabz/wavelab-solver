//! Texts in pictures: none cut off, none over another, nothing drawn over them.

use egui::epaint::ClippedShape;
use egui::{Pos2, RawInput, Rect, Shape};
use lab_ui::RenderStyle;

use crate::app::{StartOptions, WavelabApp};
use crate::tree;

const MEDIA: usize = 1;
const ANTENNA: usize = 3;

/// Pictures as people save them, in points.
const SIZES: [[f32; 2]; 3] = [[600.0, 400.0], [800.0, 533.0], [900.0, 600.0]];

/// One frame: what was drawn, with what it was clipped to.
struct Drawn(Vec<(Shape, Rect)>);

struct Words {
    text: String,
    rect: Rect,
    /// Place in the order of drawing.
    at: usize,
}

/// The central view of a tab after `example N` and some `set` commands.
fn draw(tab: usize, example: Option<usize>, sets: &[(&str, &str)], size: [f32; 2]) -> Drawn {
    let ctx = egui::Context::default();
    let mut app = WavelabApp::new(&ctx, &StartOptions::default());
    app.go(tab);
    if let Some(n) = example {
        app.open_example(tab, n - 1);
    }
    let mut style = RenderStyle::of(&ctx);
    style.bare = true;
    for (name, text) in sets {
        if *name == "look.no_captions" {
            style.quiet = *text == "on";
            continue;
        }
        let edit = tree::edit(&app.tables().unwrap(), name, text).unwrap();
        app.change(tab, edit.table).unwrap();
    }
    style.store(&ctx);
    let mut out = Drawn(Vec::new());
    for _ in 0..2 {
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        let input = RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut full = ctx.run_ui(input, |ui| drop(app.show(ui)));
        full.textures_delta.clear();
        out.0 = flat(std::mem::take(&mut full.shapes));
    }
    out
}

/// Shapes without groups, each with what it is clipped to.
fn flat(shapes: Vec<ClippedShape>) -> Vec<(Shape, Rect)> {
    fn add(s: Shape, clip: Rect, out: &mut Vec<(Shape, Rect)>) {
        match s {
            Shape::Vec(all) => all.into_iter().for_each(|s| add(s, clip, out)),
            s => out.push((s, clip)),
        }
    }
    let mut out = Vec::new();
    shapes
        .into_iter()
        .for_each(|s| add(s.shape, s.clip_rect, &mut out));
    out
}

/// Every text of a frame, and where it is.
pub fn texts(shapes: Vec<ClippedShape>) -> Vec<(Rect, String)> {
    let text = |(s, _)| match s {
        Shape::Text(t) => {
            let at = t.galley.rect.translate(t.pos.to_vec2());
            Some((at, t.galley.text().to_owned()))
        }
        _ => None,
    };
    flat(shapes).into_iter().filter_map(text).collect()
}

impl Drawn {
    fn words(&self) -> Vec<Words> {
        let text = |(at, (s, _)): (usize, &(Shape, Rect))| match s {
            Shape::Text(t) if !t.galley.text().is_empty() => Some(Words {
                text: t.galley.text().to_owned(),
                rect: Rect::from_min_size(t.pos, t.galley.size()),
                at,
            }),
            _ => None,
        };
        self.0.iter().enumerate().filter_map(text).collect()
    }

    /// The texts that hold `part`.
    fn with(&self, part: &str) -> Vec<Words> {
        let mut all = self.words();
        all.retain(|w| w.text.contains(part));
        all
    }

    /// The only text that holds `part`, or that is `part` with nothing around it.
    fn one(&self, part: &str) -> Words {
        let mut all = self.with(part);
        if let Some(k) = all.iter().position(|w| w.text == part) {
            all = vec![all.swap_remove(k)];
        }
        assert_eq!(all.len(), 1, "{part}");
        all.remove(0)
    }

    /// Whole, inside its plot, and not under what came later.
    fn check(&self, w: &Words) -> Result<(), String> {
        let (shape, clip) = &self.0[w.at];
        let Shape::Text(t) = shape else {
            unreachable!()
        };
        if t.galley.elided || !clip.expand(0.5).contains_rect(w.rect) {
            return Err(format!("{:?} is cut off", w.text));
        }
        // letters do not fill their line
        let ink = w.rect.shrink2(egui::vec2(1.0, 2.5));
        let over = self.0[w.at + 1..].iter().find(|(s, clip)| match s {
            Shape::Text(t) => {
                let r = Rect::from_min_size(t.pos, t.galley.size());
                !t.galley.text().is_empty() && r.shrink2(egui::vec2(1.0, 2.5)).intersects(ink)
            }
            Shape::LineSegment { points, .. } => {
                crosses(ink.intersect(*clip), points[0], points[1])
            }
            Shape::Circle(c) => ink.distance_to_pos(c.center) < c.radius && c.radius < 9.0,
            _ => false,
        });
        match over {
            Some((s, _)) => Err(format!("{:?} is under {:?}", w.text, name(s))),
            None => Ok(()),
        }
    }
}

fn name(s: &Shape) -> String {
    match s {
        Shape::Text(t) => t.galley.text().to_owned(),
        Shape::Circle(c) => format!("a dot at {:?}", c.center),
        _ => "a line".into(),
    }
}

fn crosses(r: Rect, a: Pos2, b: Pos2) -> bool {
    (0..=200).any(|k| r.contains(a + (b - a) * (k as f32 / 200.0)))
}

#[test]
fn the_wave_map_has_whole_captions_or_none() {
    for size in [
        [600.0, 400.0],
        [800.0, 533.0],
        [420.0, 420.0],
        [1400.0, 900.0],
    ] {
        let wave = ("antenna.view", "wave");
        let d = draw(ANTENNA, Some(12), &[wave], size);
        for part in ["Σ a·g", "far-field"] {
            assert_eq!(d.check(&d.one(part)), Ok(()), "{size:?}");
        }
        let d = draw(ANTENNA, Some(12), &[wave, ("look.no_captions", "on")], size);
        assert!(d.with("Σ").is_empty() && d.with("far-field").is_empty());
        assert_eq!(d.with("t = ").len(), 1);
    }
}

#[test]
fn the_sketch_of_an_array_is_not_cut() {
    for size in SIZES {
        // isotropic, dipoles, many, end to end, with a section
        for example in [8, 9, 10, 11, 13, 14, 15] {
            for view in ["cuts", "3-d"] {
                let d = draw(ANTENNA, Some(example), &[("antenna.view", view)], size);
                let line = d.one("(N−1)d = ");
                assert_eq!(d.check(&line), Ok(()), "{example} {view} {size:?}");
                for w in d.words().iter().filter(|w| w.text == "d") {
                    assert_eq!(d.check(w), Ok(()), "{example} {view} {size:?}");
                }
            }
        }
        // the names of two wires a quarter wave apart
        let sets = [("antenna.elements", "2"), ("antenna.spacing_wl", "0.25")];
        let d = draw(ANTENNA, Some(1), &sets, size);
        assert_eq!(d.check(&d.one("(N−1)d = ")), Ok(()));
        for w in d.words().iter().filter(|w| w.text == "d") {
            assert_eq!(d.check(w), Ok(()), "{size:?}");
        }
    }
}

#[test]
fn the_cursor_leaves_the_words_of_a_cut_free() {
    for size in SIZES {
        for deg in (0..360).step_by(30) {
            let deg = deg.to_string();
            let cursors = [
                ("antenna.azimuth_cursor_deg", deg.as_str()),
                ("antenna.elevation_cursor_deg", deg.as_str()),
            ];
            for view in ["cuts", "3-d"] {
                let mut sets = vec![("antenna.length_wl", "2"), ("antenna.view", view)];
                sets.extend(cursors);
                let d = draw(ANTENNA, Some(2), &sets, size);
                let null = d.one("this whole cut is a null");
                assert_eq!(d.check(&null), Ok(()), "{view} {size:?} at {deg}°");
            }
            // on the beam too
            let d = draw(ANTENNA, Some(2), &cursors, size);
            assert_eq!(d.check(&d.one("78.1°")), Ok(()), "{size:?} at {deg}°");
        }
    }
}

#[test]
fn the_j_pole_has_whole_headings() {
    for size in SIZES {
        for example in [5, 6, 7] {
            let d = draw(ANTENNA, Some(example), &[], size);
            for part in ["SWR on", "impedance at the tap"] {
                assert_eq!(d.check(&d.one(part)), Ok(()), "{example} {size:?}");
            }
        }
    }
}

#[test]
fn waves_in_3d_have_their_names() {
    for size in SIZES {
        for power in ["on", "off"] {
            for example in [1, 3, 7] {
                let sets = [("media.view", "3-d"), ("media.show.power", power)];
                let d = draw(MEDIA, Some(example), &sets, size);
                for part in ["E along x", "H along y", "E × H points"] {
                    assert_eq!(d.check(&d.one(part)), Ok(()), "{example} {power} {size:?}");
                }
            }
        }
    }
}

/// In the view of a window of 900x600 with both panels open.
#[test]
fn two_media_have_their_names_in_a_narrow_view() {
    for parts in ["on", "off"] {
        let d = draw(
            MEDIA,
            Some(13),
            &[("media.show.parts", parts)],
            [292.0, 372.0],
        );
        for axis in ["z  [mm]", "z  [µm]"] {
            assert_eq!(d.check(&d.one(axis)), Ok(()));
        }
        let title = d.one("medium 2").rect;
        for name in ["E", "|η₁|·H", "|E| envelope"] {
            assert!(!d.one(name).rect.intersects(title), "{name}");
        }
    }
    let d = draw(MEDIA, Some(13), &[("media.show.power", "off")], SIZES[1]);
    for part in ["z in medium 1", "z in medium 2", "medium 2 · εr"] {
        assert_eq!(d.check(&d.one(part)), Ok(()));
    }
}

#[test]
fn the_heading_names_what_is_drawn() {
    let heading = |e: &str, h: &str| {
        let sets = [("media.show.e", e), ("media.show.h", h)];
        let d = draw(MEDIA, Some(5), &sets, SIZES[1]);
        d.one("/ E₀").text
    };
    assert_eq!(heading("on", "on"), "E / E₀  and  |η|H / E₀");
    assert_eq!(heading("on", "off"), "E / E₀");
    assert_eq!(heading("off", "on"), "|η|H / E₀");
    assert_eq!(heading("off", "off"), "field / E₀");
}

/// δ from the left edge to the right one: its name is there and free.
#[test]
fn the_depth_is_named_everywhere() {
    for size in SIZES {
        // copper, where δ = λ/2π: 0.16 of the window by one wavelength
        for window in [0.25, 0.4, 0.8, 1.2, 2.0, 5.0, 12.0, 60.0] {
            let window = window.to_string();
            let sets = [
                ("media.fit_window", "off"),
                ("media.window_wl", window.as_str()),
            ];
            // δ/λ of slightly lossy matter, seawater at 1 GHz and copper
            for (example, depth_wl) in [(3, 6.4), (5, 0.419), (7, 0.159), (13, 0.159)] {
                let d = draw(MEDIA, Some(example), &sets, size);
                let said = format!("{example}, {window} λ, {size:?}: ");
                for part in ["δ = ", "δ₂ = ", "λ = ", "of power", "of E"] {
                    for w in d.with(part) {
                        assert_eq!(d.check(&w), Ok(()), "{said}{part}");
                    }
                }
                let shown = d.with("δ").len();
                let inside = depth_wl < 0.98 * window.parse::<f64>().unwrap();
                assert!(shown > 0 || !inside, "{said}no δ");
            }
        }
    }
}

/// No frequency from mains to millimetre waves writes `NaN` or `∞`.
#[test]
fn ten_hertz_is_a_frequency_too() {
    for f in ["10", "60", "1000", "1e11"] {
        for example in [1, 2, 5, 7, 8, 9, 10, 12, 13] {
            for view in ["graph", "3-d"] {
                let sets = [("media.view", view), ("media.frequency", f)];
                let d = draw(MEDIA, Some(example), &sets, SIZES[1]);
                for w in d.words() {
                    let bad = ["NaN", "nan", "inf", "∞"];
                    assert!(!bad.iter().any(|b| w.text.contains(b)), "{}", w.text);
                }
            }
        }
    }
    // σ = 58 MS/m at 60 Hz: δ = 1/√(π·60·μ₀·σ) = 8.53 mm
    let sets = [("media.frequency", "60"), ("media.fit_window", "on")];
    let d = draw(MEDIA, Some(7), &sets, SIZES[1]);
    assert_eq!(d.one("δ = ").text, "δ = 8.532 mm");
}
