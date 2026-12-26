//! Acoustics tab.

use acoustics::{panels, Lab, Setup, View, PRESETS};
use lab_ui::settings::{self, Fields};
use lab_ui::Clock;

use crate::app::StartOptions;
use crate::module::{Caption, Module, Request};
use crate::tab_frame::{central, examples, play, TabFrame};

const TITLE: &str = "Acoustics";
const NAME: &str = "acoustics";
/// Set by examples, but not what their texts are about.
const SIGHT: &[&str] = &[
    "clock",
    "camera",
    "turntable",
    "view",
    "show",
    "slice",
    "pattern",
    "array",
    "study",
    "sound",
    "microphone",
    "detail",
    "unknowns",
    "solve_on",
];

pub struct AcousticsModule {
    lab: Lab,
    frame: TabFrame,
    caption: Caption,
}

impl Default for AcousticsModule {
    fn default() -> Self {
        Self {
            lab: Lab::default(),
            frame: TabFrame::new("acoustics"),
            caption: Caption::default(),
        }
    }
}

impl AcousticsModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.load(start.preset_for(TITLE).unwrap_or(0));
        start.apply_clock(&mut me.lab.setup.clock);
        if let Some(v) = start.view_for(TITLE) {
            let view = View::WORDS.iter().find(|w| w.1 == v);
            me.lab.setup.view = view.map_or(me.lab.setup.view, |w| w.0);
        }
        me
    }

    fn load(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        (p.apply)(&mut self.lab.setup);
        self.lab.scene.chosen = None;
        self.frame.about = p.about;
        true
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (Setup, TabFrame) {
        let list = PRESETS.iter().map(|p| (p.title, p.about));
        let frame = self.frame.settings(s, list);
        (self.lab.setup.settings(s), frame)
    }
}

impl Module for AcousticsModule {
    fn title(&self) -> &'static str {
        TITLE
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn examples(&self) -> Vec<&'static str> {
        PRESETS.iter().map(|e| e.title).collect()
    }

    fn open_example(&mut self, i: usize) -> bool {
        self.load(i)
    }

    fn state(&self) -> Result<toml::Table, String> {
        Ok(settings::save(NAME, |s| self.settings(s)))
    }

    fn known(&self, state: toml::Table) -> (toml::Table, Vec<String>) {
        let before = Module::state(self).unwrap_or_default();
        settings::known(NAME, before, |s| Self::default().settings(s), state)
    }

    fn take(&mut self, state: toml::Table, by_hand: bool) -> Result<(), String> {
        let blank = Self::default();
        let before = Module::state(self)?;
        let (setup, frame) = settings::load(NAME, before, |s| blank.settings(s), state, by_hand)?;
        self.lab.setup = setup;
        self.frame = frame;
        Ok(())
    }

    fn rests(&self, setting: &str) -> Option<String> {
        settings::resting(setting, |s| self.settings(s))
    }

    fn clock(&mut self) -> Option<&mut Clock> {
        Some(&mut self.lab.setup.clock)
    }

    fn caption(&mut self) -> String {
        let list = PRESETS.iter().map(|p| (p.title, p.about));
        let now = Module::state(self).unwrap_or_default();
        self.caption
            .text::<Self>(now, self.frame.about, list, SIGHT)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&mut self.lab)
    }

    fn acoustics(&mut self) -> Option<&mut Lab> {
        Some(&mut self.lab)
    }

    fn ui(&mut self, ui: &mut egui::Ui, out: &mut Vec<Request>) {
        let st = &mut self.lab.setup;
        let pick = self.frame.bar(ui, |frame, ui| {
            let pick = examples(ui, PRESETS.iter().map(|p| (p.title, p.about)), None);
            for (view, _) in View::WORDS {
                ui.selectable_value(&mut st.view, view, view.title())
                    .on_hover_text(view.about());
            }
            ui.separator();
            play(ui, &mut st.clock);
            ui.separator();
            frame.toggles(ui);
            pick
        });
        if let Some(i) = pick {
            self.load(i);
        }
        let about = self.caption();
        let Self { lab, frame, .. } = self;
        let how =
            "Rigid surfaces, open air · boundary elements · one solve serves every microphone";
        frame.status(ui, &about, how);
        let mut wishes = Vec::new();
        frame.controls(ui, 290.0, 250.0, |ui| lab.controls(ui, &mut wishes));
        frame.readout(ui, 290.0, 240.0, |ui| lab.readout(ui));
        let page = egui::Frame::central_panel(ui.style());
        central(ui, page, |ui| lab.show(ui));
        out.extend(wishes.into_iter().map(Request::Run));
    }
}
