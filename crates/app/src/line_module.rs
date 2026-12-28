//! Transmission-line tab.

use lab_ui::settings::{self, Fields, Table};
use lab_ui::Clock;
use rf_core::{Medium, C64};
use tline_viz::{panels, LineState, Mode, PRESETS};

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{central, play, section, TabFrame};

const TITLE: &str = "Transmission line";
const NAME: &str = "line";
/// Set by examples, but not what their texts are about.
const VIEW: &[&str] = &[
    "clock",
    "transient_clock",
    "show",
    "shown_delays",
    "probe",
    "frequency",
    "velocity_factor",
    "transient_length",
];
/// First transient example.
const TRANSIENTS: Option<usize> = Some(6);

pub struct LineModule {
    state: LineState,
    pub(crate) frame: TabFrame,
}

impl Default for LineModule {
    fn default() -> Self {
        Self {
            state: LineState::default(),
            frame: TabFrame::new(NAME),
        }
    }
}

impl LineModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.open_example(start.preset_for(TITLE).unwrap_or(Self::first()));
        start.apply_clock(me.state.clock_mut());
        if start.view_for(TITLE) == Some("parts") {
            me.state.show.parts = true;
        }
        me
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (LineState, TabFrame) {
        let frame = self.frame.settings(s, &self.presets());
        (self.state.settings(s), frame)
    }
}

/// Buttons after the clock, per mode.
fn mode_tools(ui: &mut egui::Ui, st: &mut LineState, out: &mut Vec<Request>) {
    match st.mode {
        Mode::Transient => {
            if ui.button("Restart").clicked() {
                st.tclock.t = 0.0;
                st.tclock.playing = true;
            }
            panels::time(ui, st);
        }
        Mode::Steady => {
            if ui
                .button("Show on Smith chart")
                .on_hover_text("Plot this load and the probe position")
                .clicked()
            {
                let open = C64::new(f64::INFINITY, 0.0);
                out.push(Request::SmithLoad {
                    z0: st.z0,
                    z_load: st.load().impedance().unwrap_or(open),
                    toward_gen: st.probe_d(),
                    loss_db: st.probe_loss_db(),
                    line: Medium {
                        freq_hz: st.freq_hz,
                        velocity_factor: st.vf,
                    },
                });
            }
        }
    }
}

impl Module for LineModule {
    fn title(&self) -> &'static str {
        TITLE
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn presets(&self) -> Vec<(&'static str, &'static str)> {
        PRESETS.iter().map(|p| (p.title, p.about)).collect()
    }

    fn open_example(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        (p.apply)(&mut self.state);
        self.frame.about = p.about;
        true
    }

    fn list(&self, s: &mut Fields) {
        self.settings(s);
    }

    fn list_defaults(&self, s: &mut Fields) {
        Self::default().settings(s);
    }

    fn take(&mut self, state: Table, by_hand: bool) -> Result<(), String> {
        let blank = Self::default();
        (self.state, self.frame) =
            settings::load(NAME, self.state()?, |s| blank.settings(s), state, by_hand)?;
        Ok(())
    }

    fn clock(&mut self) -> Option<&mut Clock> {
        Some(self.state.clock_mut())
    }

    fn caption(&mut self) -> String {
        let (now, list) = (self.state().unwrap_or_default(), self.presets());
        self.frame.caption::<Self>(now, &list, VIEW)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&self.state)
    }

    fn ui(&mut self, ui: &mut egui::Ui, out: &mut Vec<Request>) {
        let list = self.presets();
        let st = &mut self.state;
        let pick = self.frame.bar(ui, &list, TRANSIENTS, |frame, ui| {
            panels::mode(ui, st);
            ui.separator();
            play(ui, st.clock_mut());
            mode_tools(ui, st, out);
            ui.separator();
            frame.toggles(ui);
        });
        if let Some(i) = pick {
            self.open_example(i);
        }
        let about = self.caption();
        let Self { state: st, frame } = self;
        let hint = match st.mode {
            Mode::Steady => {
                "Drag on the plots to move the probe · the generator is on the left, \
                 distances are measured back from the load · Z₀ real, time slowed to watch"
            }
            Mode::Transient => {
                "Drag the upper plots to move the probe · drag the bounce diagram to scrub time · \
                 lossless line, resistive ends, z = 0 at the generator"
            }
        };
        frame.status(ui, &about, hint);
        frame.controls(ui, 270.0, 230.0, |ui| {
            match st.mode {
                Mode::Steady => {
                    section(ui, "Line", |ui| panels::line(ui, st));
                    section(ui, "Generator", |ui| panels::generator(ui, st));
                    section(ui, "Load", |ui| panels::load(ui, st));
                }
                Mode::Transient => section(ui, "Circuit", |ui| panels::transient(ui, st)),
            }
            section(ui, "Display", |ui| panels::display(ui, st));
        });
        frame.readout(ui, 300.0, 250.0, |ui| match st.mode {
            Mode::Steady => {
                section(ui, "Circuit", |ui| panels::steady_readout(ui, st));
                section(ui, "At the probe", |ui| panels::probe_readout(ui, st));
            }
            Mode::Transient => section(ui, "Bounces", |ui| panels::transient_readout(ui, st)),
        });
        central(ui, |ui| tline_viz::show(ui, st));
    }
}
