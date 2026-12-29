//! The window: the lab, a notice line, and the desk behind them.

use std::time::{Duration, Instant};

use crate::app::shortcuts;
use crate::desk::Desk;

pub struct Window {
    desk: Desk,
}

impl Window {
    pub fn new(desk: Desk) -> Self {
        Self { desk }
    }

    /// What no console could say.
    fn notice(&self, ui: &mut egui::Ui) {
        let Ok(mut notice) = self.desk.notice.lock() else {
            return;
        };
        let Some(text) = notice.clone() else { return };
        egui::Panel::bottom("notice").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, text);
                if ui.button("Close").clicked() {
                    *notice = None;
                }
            });
        });
    }
}

impl eframe::App for Window {
    // also called while the window is hidden, so the console always answers
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let by_button = ctx.input(|i| i.viewport().close_requested());
        self.desk.quitting |= by_button;
        self.desk.tick();
        if !self.desk.quitting {
            return;
        }
        if self.desk.may_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if by_button {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let spent = frame.info().cpu_usage.unwrap_or(0.0);
        let spent = Duration::from_secs_f32(spent.max(0.0));
        self.desk.lab.pace.frames.add(Instant::now(), spent);
        self.desk.lab.pace.begin(ui);
        if ui.input(|i| !i.events.is_empty()) {
            self.desk.touch();
        }
        self.desk.before_frame();
        let mut wishes = shortcuts(ui.ctx());
        self.notice(ui);
        wishes.extend(self.desk.lab.show(ui));
        self.desk.after_frame();
        self.desk.grant(wishes);
        self.desk.lab.pace.end(ui);
        if self.desk.measuring() {
            ui.ctx().request_repaint();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.desk.end();
    }
}
