//! Acoustics tab.

use acoustics::{panels, Lab, Setup, View, PRESETS};
use lab_ui::settings::{self, Fields, Table};
use lab_ui::Clock;

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{central, play, TabFrame};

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
}

impl Default for AcousticsModule {
    fn default() -> Self {
        Self {
            lab: Lab::default(),
            frame: TabFrame::new(NAME),
        }
    }
}

impl AcousticsModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.open_example(start.preset_for(TITLE).unwrap_or(Self::first()));
        start.apply_clock(&mut me.lab.setup.clock);
        if let Some(word) = start.view_for(TITLE) {
            let view = View::WORDS.iter().find(|w| w.1 == word);
            me.lab.setup.view = view.map_or(me.lab.setup.view, |w| w.0);
        }
        me
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (Setup, TabFrame) {
        let frame = self.frame.settings(s, &self.presets());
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

    fn presets(&self) -> Vec<(&'static str, &'static str)> {
        PRESETS.iter().map(|p| (p.title, p.about)).collect()
    }

    fn open_example(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        self.lab.open(p);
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
        (self.lab.setup, self.frame) =
            settings::load(NAME, self.state()?, |s| blank.settings(s), state, by_hand)?;
        Ok(())
    }

    fn clock(&mut self) -> Option<&mut Clock> {
        Some(&mut self.lab.setup.clock)
    }

    fn caption(&mut self) -> String {
        let (now, list) = (self.state().unwrap_or_default(), self.presets());
        self.frame.caption::<Self>(now, &list, SIGHT)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&mut self.lab)
    }

    fn acoustics(&mut self) -> Option<&mut Lab> {
        Some(&mut self.lab)
    }

    fn ui(&mut self, ui: &mut egui::Ui, out: &mut Vec<Request>) {
        let list = self.presets();
        let st = &mut self.lab.setup;
        let pick = self.frame.bar(ui, &list, None, |frame, ui| {
            for (view, _) in View::WORDS {
                ui.selectable_value(&mut st.view, view, view.title())
                    .on_hover_text(view.about());
            }
            ui.separator();
            play(ui, &mut st.clock);
            ui.separator();
            frame.toggles(ui);
        });
        if let Some(i) = pick {
            self.open_example(i);
        }
        let about = self.caption();
        let Self { lab, frame } = self;
        let how =
            "Rigid surfaces, open air · boundary elements · one solve serves every microphone";
        frame.status(ui, &about, how);
        let mut wishes = Vec::new();
        frame.controls(ui, 290.0, 250.0, |ui| lab.controls(ui, &mut wishes));
        frame.readout(ui, 290.0, 240.0, |ui| lab.readout(ui));
        central(ui, |ui| lab.show(ui));
        out.extend(wishes.into_iter().map(Request::Run));
    }
}
