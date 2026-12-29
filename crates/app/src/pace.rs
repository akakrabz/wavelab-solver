//! How fast the window draws: "Performance" in the Render window, and the clock of the graphics card.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui_glow::{CallbackFn, Painter};
use eframe::glow::{self, HasContext as _};
use egui::{vec2, Color32, Rect, RichText, Sense, Ui};
use lab_ui::Palette;

use crate::app::Wish;
use crate::frames::Frames;

/// Track of the card in a recording.
pub const CARD: &str = "Graphics card";
/// Frames in the graph.
const SHOWN: usize = 120;
/// Answers of the card that are waited for at a time.
const ASKED: usize = 8;

/// Of the window as a whole.
#[derive(Default)]
pub struct Pace {
    pub frames: Frames,
    /// Draw frame after frame, even if nothing moves.
    pub always: bool,
    /// Do not time the card.
    without_card: bool,
    /// The part of the Render window is open.
    open: bool,
    /// Since when marks are recorded for the user.
    pub recording: Option<Instant>,
    card: Arc<Mutex<Card>>,
}

/// Two time stamps around all that the card draws for a frame.
#[derive(Default)]
struct Card {
    /// Waiting for an answer, oldest first.
    asked: VecDeque<[glow::Query; 2]>,
    free: Vec<glow::Query>,
    /// What its clock is behind ours, nanoseconds, and when we looked.
    behind: Option<(i128, Instant)>,
    /// Seconds per frame, newest last.
    took: VecDeque<f32>,
    /// This driver tells no times.
    mute: bool,
}

fn lock(card: &Mutex<Card>) -> MutexGuard<'_, Card> {
    card.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Card {
    /// Can it tell the time?
    fn speaks(gl: &glow::Context) -> bool {
        let version = gl.version();
        let new = !version.is_embedded && (version.major, version.minor) >= (3, 3);
        new || gl.supported_extensions().contains("GL_ARB_timer_query")
    }

    /// Before a frame is drawn: the answers so far, and the first of two stamps.
    fn begin(&mut self, gl: &glow::Context) {
        self.mute = !Self::speaks(gl);
        if self.mute {
            return;
        }
        // SAFETY: the context of the window is current while it is painted, and it has these calls
        unsafe {
            while let Some([begin, end]) = self.asked.front().copied() {
                if gl.get_query_parameter_u32(end, glow::QUERY_RESULT_AVAILABLE) == 0 {
                    break;
                }
                let times = [begin, end].map(|q| gl.get_query_parameter_u64(q, glow::QUERY_RESULT));
                self.asked.pop_front();
                self.free.extend([begin, end]);
                self.told(times);
            }
            if self.asked.len() >= ASKED {
                return;
            }
            let old = |at: &Instant| at.elapsed() > Duration::from_secs(1);
            if self.behind.is_none_or(|(_, at)| old(&at)) {
                let theirs = i128::from(gl.get_parameter_i64(glow::TIMESTAMP));
                self.behind = Some((i128::from(profile::now()) - theirs, Instant::now()));
            }
            let mut query = || match self.free.pop() {
                Some(query) => Ok(query),
                None => gl.create_query(),
            };
            if let (Ok(begin), Ok(end)) = (query(), query()) {
                gl.query_counter(begin, glow::TIMESTAMP);
                self.asked.push_back([begin, end]);
            }
        }
    }

    /// After it was drawn.
    fn end(&mut self, gl: &glow::Context) {
        if let Some([_, end]) = self.asked.back().filter(|_| !self.mute) {
            // SAFETY: as above
            unsafe { gl.query_counter(*end, glow::TIMESTAMP) };
        }
    }

    fn told(&mut self, [begin, end]: [u64; 2]) {
        self.took.push_back(end.saturating_sub(begin) as f32 / 1e9);
        let old = self.took.len().saturating_sub(SHOWN);
        self.took.drain(..old);
        if let Some((behind, _)) = self.behind {
            let ours = |time: u64| u64::try_from(i128::from(time) + behind).unwrap_or(0);
            profile::slice(CARD, "window", ours(begin), ours(end));
        }
    }
}

/// Something for the painter to run at its place among the shapes.
fn call(ui: &Ui, card: &Arc<Mutex<Card>>, what: fn(&mut Card, &glow::Context)) -> egui::Shape {
    let card = card.clone();
    let run = move |_: egui::PaintCallbackInfo, painter: &Painter| {
        what(&mut lock(&card), painter.gl());
    };
    egui::Shape::Callback(egui::PaintCallback {
        rect: ui.ctx().viewport_rect(),
        callback: Arc::new(CallbackFn::new(run)),
    })
}

impl Pace {
    fn times_card(&self) -> bool {
        !self.without_card && (self.open || profile::is_on())
    }

    /// Before anything is drawn.
    pub fn begin(&self, ui: &Ui) {
        if self.times_card() {
            ui.painter().add(call(ui, &self.card, Card::begin));
        }
    }

    /// After everything else.
    pub fn end(&self, ui: &Ui) {
        if self.times_card() {
            let all = ui.ctx().debug_painter();
            all.add(call(ui, &self.card, Card::end));
        }
        if self.always {
            ui.ctx().request_repaint();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, wishes: &mut Vec<Wish>) {
        let part = egui::CollapsingHeader::new("Performance")
            .default_open(false)
            .show(ui, |ui| {
                self.graph(ui);
                self.record(ui, wishes);
                ui.checkbox(&mut self.always, "draw without a pause")
                    .on_hover_text(
                        "Frame after frame, even if nothing moves. The screen's rate is the limit",
                    );
                let mut card = !self.without_card;
                ui.checkbox(&mut card, "time the graphics card")
                    .on_hover_text(
                        "Two time stamps per frame, one before and one after all drawing",
                    );
                self.without_card = !card;
            });
        self.open = part.openness > 0.0;
    }

    /// One column per frame: the processor's time, and the card's in front of it.
    fn graph(&self, ui: &mut Ui) {
        let pal = Palette::of(ui);
        let card = lock(&self.card);
        let size = vec2(ui.available_width().min(300.0), 56.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
        // two frames at 60 Hz are the top
        let top = 2.0 / 60.0;
        let high = |seconds: f32| rect.height() * (seconds / top).min(1.0);
        let wide = rect.width() / SHOWN as f32;
        let columns = |times: &mut dyn Iterator<Item = f32>, colour: Color32, part: f32| {
            for (n, seconds) in times.take(SHOWN).enumerate() {
                let right = rect.right() - n as f32 * wide;
                let low = egui::pos2(right, rect.bottom());
                let up = egui::pos2(right - part * wide, rect.bottom() - high(seconds).max(1.0));
                painter.rect_filled(Rect::from_two_pos(low, up), 0.0, colour);
            }
        };
        columns(&mut self.frames.newest(), pal.fwd, 0.8);
        if !card.mute && !self.without_card {
            columns(&mut card.took.iter().rev().copied(), pal.bwd, 0.4);
        }
        let line = rect.bottom() - high(1.0 / 60.0);
        let faint = egui::Stroke::new(1.0, ui.visuals().weak_text_color().gamma_multiply(0.5));
        painter.hline(rect.x_range(), line, faint);
        response.on_hover_text("Each column is a frame. The line is 16.7 ms: 60 frames per second");

        let mean = |times: &mut dyn Iterator<Item = f32>| {
            let times: Vec<f32> = times.take(30).collect();
            1e3 * times.iter().sum::<f32>() / times.len().max(1) as f32
        };
        let small = |text: String| RichText::new(text).small();
        ui.horizontal_wrapped(|ui| {
            let ms = mean(&mut self.frames.newest());
            ui.label(small(format!("processor {ms:.1} ms")).color(pal.fwd));
            if card.mute {
                ui.weak(small("this driver does not time the card".into()));
            } else if !card.took.is_empty() && !self.without_card {
                let ms = mean(&mut card.took.iter().rev().copied());
                ui.label(small(format!("card {ms:.1} ms")).color(pal.bwd));
            }
            if let Some(rate) = self.frames.rate() {
                ui.label(small(format!("{rate:.0} frames per second")));
            }
        });
    }

    fn record(&self, ui: &mut Ui, wishes: &mut Vec<Wish>) {
        ui.horizontal_wrapped(|ui| match self.recording {
            None => {
                let tip = "Everything that the threads and the card do from now on, \
                           saved as a file for ui.perfetto.dev";
                if ui.button("Record").on_hover_text(tip).clicked() {
                    wishes.push(Wish::line("performance start"));
                }
                ui.weak("a trace for Perfetto");
            }
            Some(since) => {
                if ui.button("Stop and save").clicked() {
                    wishes.push(Wish::line("performance stop"));
                }
                let seconds = since.elapsed().as_secs();
                ui.colored_label(ui.visuals().error_fg_color, format!("● {seconds} s"));
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
        });
    }
}

/// Where the time went, for the console. `frames` were drawn meanwhile.
pub fn report(recording: &profile::Recording, frames: usize) -> String {
    const LINES: usize = 8;
    let mut out = String::new();
    if let Some([middle, most]) = recording.track(CARD) {
        out += &format!(
            "  Graphics card         {:.1} ms per frame, at most {:.1} ms\n",
            1e3 * middle,
            1e3 * most
        );
    }
    let times = recording.times();
    for main in [true, false] {
        let own: Vec<_> = times.iter().filter(|time| time.main == main).collect();
        // waiting for the screen is no work
        let own = own
            .into_iter()
            .filter(|time| !time.name.contains("swap_buffers"));
        let own: Vec<_> = own.filter(|time| time.own > 1e-4).take(LINES).collect();
        if own.is_empty() {
            continue;
        }
        out += match main {
            true if frames > 1 => "\nMost time in the window, per frame\n",
            true => "\nMost time in the window\n",
            false => "\nMost time on other threads, all together\n",
        };
        // of a long name the end says enough: `WindowEvent::RedrawRequested`
        let name = |time: &profile::Time| match time.name.rsplit_once(": ") {
            Some((_, end)) if time.name.len() > 40 => end.to_owned(),
            _ => time.name.clone(),
        };
        let wide = own.iter().map(|time| name(time).chars().count()).max();
        for time in &own {
            let per = if main { frames.max(1) as f64 } else { 1.0 };
            let long = match 1e3 * time.own / per {
                ms if ms < 10.0 => format!("{ms:.2} ms"),
                ms if ms < 1000.0 => format!("{ms:.0} ms"),
                ms => format!("{:.1} s", ms / 1e3),
            };
            out += &format!("  {:<1$}   {long}\n", name(time), wide.unwrap_or(0));
        }
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_draws_and_records() {
        let ctx = egui::Context::default();
        let mut pace = Pace::default();
        let begin = Instant::now();
        for n in 0..200 {
            let at = begin + Duration::from_millis(16 * n);
            pace.frames.add(at, Duration::from_millis(3 + n % 5));
        }
        lock(&pace.card).told([1_000_000, 3_000_000]);
        let mut wishes = Vec::new();
        for recording in [None, Some(Instant::now())] {
            pace.recording = recording;
            let input = egui::RawInput::default();
            let run = ctx.run_ui(input, |ui| {
                pace.graph(ui);
                pace.record(ui, &mut wishes);
                pace.show(ui, &mut wishes);
            });
            run.drop_without_applying_deltas();
        }
        assert!(wishes.is_empty() && !pace.open);
        assert_eq!(lock(&pace.card).took, [0.002]);
    }
}
