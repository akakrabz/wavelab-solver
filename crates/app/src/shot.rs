//! One picture of a scene, without a window.
//!
//! `--shot FILE.png --size WxH --scale N`

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use egui::{
    vec2, Color32, FontData, FontDefinitions, FontFamily, Pos2, RawInput, Rect, ViewportId,
};

use lab_ui::render::RenderStyle;
use toml::Table;

use crate::app::{self, StartOptions, WavelabApp};
use crate::project;
use crate::raster::{self, Textures};

/// Frames allowed for refinement and solvers.
const MOST: usize = 20_000;
/// Pixels per side of the largest picture.
const LARGEST: f32 = 16_384.0;

/// Render as `start` says; returns a report.
pub fn take(start: StartOptions, file: &Path) -> Result<String, String> {
    let [w, h] = start.size.unwrap_or([1360.0, 880.0]);
    let scale = start.scale.unwrap_or(2.0);
    if w.max(h) * scale > LARGEST {
        return Err(format!("larger than {LARGEST} pixels a side"));
    }
    let ctx = egui::Context::default();
    if let Some(font) = &start.font {
        let data = std::fs::read(font).map_err(|e| format!("{font}: {e}"))?;
        use_font(&ctx, data);
    }
    let mut app = WavelabApp::new(&ctx, &start);
    let (size, frames) = draw(&ctx, &mut app, file, [w, h], scale, &AtomicBool::default())?;
    let mut report = format!(
        "{}: {} × {} px, {frames} frames\n",
        file.display(),
        size[0],
        size[1]
    );
    for (name, value) in app.tab(app.open()).report() {
        report += &format!("  {name}: {value}\n");
    }
    Ok(report)
}

/// The open tab of a saved state, at rest; size in pixels.
///
/// `dark`: what the system's theme is now. `stop` ends it; set here once the file is being written.
pub fn picture(
    state: Table,
    dark: bool,
    file: &Path,
    size: [f32; 2],
    scale: f32,
    stop: &AtomicBool,
) -> Result<[usize; 2], String> {
    if size[0].max(size[1]) * scale > LARGEST {
        return Err(format!("larger than {LARGEST} pixels a side"));
    }
    let ctx = egui::Context::default();
    let mut app = WavelabApp::new(&ctx, &StartOptions::default());
    app.set_state(&ctx, state)?;
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let mut style = RenderStyle::of(&ctx);
    (style.bare, style.detail) = (true, scale.clamp(1.0, 4.0));
    style.store(&ctx);
    for i in 0..app.tabs().len() {
        if let Some(clock) = app.tab(i).clock() {
            clock.playing = false;
        }
    }
    draw(&ctx, &mut app, file, size, scale, stop).map(|(size, _)| size)
}

/// Pixels a side, and frames it took.
fn draw(
    ctx: &egui::Context,
    app: &mut WavelabApp,
    file: &Path,
    [w, h]: [f32; 2],
    scale: f32,
    stop: &AtomicBool,
) -> Result<([usize; 2], usize), String> {
    // edges need fewer samples when large
    let n = if scale >= 3.0 { 2 } else { 3 };
    let mut textures = Textures::default();
    let mut frame = 0;
    let stopped = || Err("it was stopped.".to_owned());
    let shapes = loop {
        if stop.load(Ordering::Relaxed) {
            return stopped();
        }
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
            time: Some(frame as f64 / 60.0),
            max_texture_side: Some(LARGEST as usize),
            ..Default::default()
        };
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(scale * n as f32);
        let mut out = ctx.run_ui(input, |ui| {
            app.show(ui);
        });
        textures.apply(&mut out.textures_delta);
        let delay = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay);
        frame += 1;
        // a few frames settle the layout
        let still = delay == Some(Duration::MAX) && frame > 3;
        if still || frame >= MOST {
            break std::mem::take(&mut out.shapes);
        }
        // threads are at work: leave them the processor
        let wait = delay.unwrap_or_default().min(Duration::from_millis(5));
        std::thread::sleep(wait);
    };
    let prims = ctx.tessellate(shapes, scale * n as f32);
    let size = [w, h].map(|x| (x * scale).round() as usize);
    let img = raster::paint(&prims, &textures, size, scale, n, Color32::WHITE, stop);
    if stop.swap(true, Ordering::AcqRel) {
        return stopped();
    }
    save(file, &img).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok((size, frame))
}

/// Text in this font, symbols from egui's own.
fn use_font(ctx: &egui::Context, data: Vec<u8>) {
    let mut fonts: FontDefinitions = app::fonts();
    let own = Arc::new(FontData::from_owned(data));
    fonts.font_data.insert("own".into(), own);
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        list.insert(0, "own".into());
    }
    ctx.set_fonts(fonts);
}

fn save(file: &Path, img: &egui::ColorImage) -> Result<(), String> {
    let mut out = Vec::new();
    let [w, h] = img.size;
    let mut png = png::Encoder::new(&mut out, w as u32, h as u32);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    let rgb: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| [c.r(), c.g(), c.b()])
        .collect();
    let mut png = png.write_header().map_err(|e| e.to_string())?;
    png.write_image_data(&rgb).map_err(|e| e.to_string())?;
    png.finish().map_err(|e| e.to_string())?;
    project::replace(file, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(file: &Path) -> (u32, u32, Vec<u8>) {
        let f = std::io::BufReader::new(std::fs::File::open(file).unwrap());
        let mut r = png::Decoder::new(f).read_info().unwrap();
        let mut px = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut px).unwrap();
        (r.info().width, r.info().height, px)
    }

    /// Bare paper pictures of every tab are white.
    #[test]
    fn pictures_have_the_size_and_a_white_page() {
        let dir = std::env::temp_dir();
        for tab in ["smith", "waves", "trans", "ant", "field", "ultra"] {
            let file = dir.join(format!("wavelab_{}_{tab}.png", std::process::id()));
            let flags = format!("--tab {tab} --look paper --bare on --size 420x300 --scale 1.5");
            let start = StartOptions::from_args(flags.split(' ').map(String::from));
            take(start, &file).unwrap();
            let (w, h, px) = read(&file);
            std::fs::remove_file(&file).unwrap();
            assert_eq!((w, h), (630, 450), "{tab}");
            let at = |x: u32, y: u32| &px[3 * (y * w + x) as usize..][..3];
            for (x, y) in [(0, 0), (629, 0), (0, 449), (629, 449)] {
                assert_eq!(at(x, y), [255; 3], "{tab} at {x}, {y}");
            }
            let white = px.chunks(3).filter(|p| *p == [255; 3]).count();
            let share = white as f64 / (w * h) as f64;
            assert!((0.15..0.995).contains(&share), "{tab}: {share}");
        }
    }
}
