//! Waves-in-media tab.

use egui::CollapsingHeader;
use lab_ui::settings::{self, Fields, Table};
use lab_ui::Clock;
use wave_sim::{panels, MediaState, Scene, PRESETS};

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{central, play, section, TabFrame};

const TITLE: &str = "Waves in media";
const NAME: &str = "media";
/// Set by examples, but not what their texts are about.
///
/// Some are about the lossless reference.
const VIEW: &[&str] = &[
    "clock",
    "fit_window",
    "window_wl",
    "show.e",
    "show.h",
    "show.envelope",
    "show.markers",
    "show.parts",
    "show.power",
    "medium.last_conductivity",
    "medium_1.last_conductivity",
];

pub struct MediaModule {
    state: MediaState,
    pub(crate) frame: TabFrame,
}

impl Default for MediaModule {
    fn default() -> Self {
        Self {
            state: MediaState::default(),
            frame: TabFrame::new(NAME),
        }
    }
}

impl MediaModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.open_example(start.preset_for(TITLE).unwrap_or(Self::first()));
        start.apply_clock(&mut me.state.clock);
        if start.view_for(TITLE) == Some("3d") {
            me.state.view = wave_sim::View::Oblique;
        }
        me
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (MediaState, TabFrame) {
        let frame = self.frame.settings(s, &self.presets());
        (self.state.settings(s), frame)
    }
}

impl Module for MediaModule {
    fn title(&self) -> &'static str {
        TITLE
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn presets(&self) -> Vec<(&'static str, &'static str)> {
        PRESETS.iter().map(|p| (p.title, p.about)).collect()
    }

    fn first() -> usize {
        2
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
        Some(&mut self.state.clock)
    }

    fn caption(&mut self) -> String {
        let (now, list) = (self.state().unwrap_or_default(), self.presets());
        self.frame.caption::<Self>(now, &list, VIEW)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&self.state)
    }

    fn ui(&mut self, ui: &mut egui::Ui, _out: &mut Vec<Request>) {
        let list = self.presets();
        let st = &mut self.state;
        let pick = self.frame.bar(ui, &list, None, |frame, ui| {
            play(ui, &mut st.clock);
            ui.separator();
            frame.toggles(ui);
        });
        if let Some(i) = pick {
            self.open_example(i);
        }
        let about = self.caption();
        let Self { state: st, frame } = self;
        frame.status(
            ui,
            &about,
            "Exact γ = √(jωμ(σ + jωε)) and η = √(jωμ/(σ + jωε)) at every frequency · \
             H is drawn as |η|·H so it shares E's scale · time is slowed to watch",
        );
        frame.controls(ui, 280.0, 240.0, |ui| {
            section(ui, "Wave", |ui| panels::scene(ui, st));
            let f = st.freq_hz;
            if st.scene == Scene::Boundary {
                section(ui, "Medium 1  (incident side)", |ui| {
                    panels::material(ui, &mut st.medium1, f, &mut st.sigma_memory1);
                });
            }
            let name = match st.scene {
                Scene::Single => "Medium",
                Scene::Boundary => "Medium 2  (behind the boundary)",
            };
            section(ui, name, |ui| {
                panels::material(ui, &mut st.medium, f, &mut st.sigma_memory);
            });
            section(ui, "Display", |ui| panels::display(ui, st));
        });
        frame.readout(ui, 310.0, 260.0, |ui| {
            if st.scene == Scene::Boundary {
                section(ui, "Boundary", |ui| panels::boundary_readout(ui, st));
            }
            let name = match st.scene {
                Scene::Single => "Wave parameters",
                Scene::Boundary => "Medium 2 parameters",
            };
            section(ui, name, |ui| panels::readout(ui, st));
            section(ui, "Angles of γ and η", |ui| {
                panels::angles(ui, &st.wave());
            });
            CollapsingHeader::new("Regime shortcut")
                .default_open(st.scene == Scene::Single)
                .show(ui, |ui| panels::approximation(ui, st));
        });
        central(ui, |ui| wave_sim::show(ui, st));
    }
}
