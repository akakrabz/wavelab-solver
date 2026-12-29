//! Field 3-D tab.

use egui::{CollapsingHeader, RichText};
use field3d::panels::{self, Action};
use field3d::{FieldState, PRESETS};
use lab_ui::settings::{self, Fields, Table};
use lab_ui::{Clock, Palette};

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{central, play, section, TabFrame};

const TITLE: &str = "Field 3-D";
const NAME: &str = "field";
/// Set by examples, but not what their texts are about.
const VIEW: &[&str] = &[
    "clock",
    "camera",
    "show",
    "slice.detail",
    "slice.opacity",
    "slice.times_r",
    "slice.weak_fades",
    "glyphs.colour",
    "glyphs.density",
    "glyphs.length",
    "glyphs.outline",
    "lines.loops",
    "swing.detail",
    "flow.colour",
    "flow.packets",
    "flow.trails",
    "shells.floor_db",
    "shells.opacity",
    "probe.inset",
    // its text asks to move it
    "probe.offset_wl",
];

pub struct FieldModule {
    state: FieldState,
    frame: TabFrame,
    news: Option<String>,
}

impl Default for FieldModule {
    fn default() -> Self {
        Self {
            state: FieldState::default(),
            frame: TabFrame::new(NAME),
            news: None,
        }
    }
}

impl FieldModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.open_example(start.preset_for(TITLE).unwrap_or(Self::first()));
        start.apply_clock(&mut me.state.clock);
        if let Some(v) = start.view_for(TITLE) {
            me.state.set_view(v);
        }
        if let Some(want) = &start.layers {
            // exactly the named layers on
            let layers = &mut me.state.layers;
            for i in 0..layers.len() {
                let name = layers.get(i).name().to_lowercase();
                let on = want
                    .iter()
                    .any(|w| !w.is_empty() && name.contains(w.as_str()));
                layers.get_mut(i).set_enabled(on);
            }
        }
        if let Some((yaw, pitch)) = start.cam {
            let c = &mut me.state.camera;
            c.yaw = yaw.to_radians();
            c.pitch = pitch.to_radians().clamp(
                -lab_ui::scene3d::Camera::PITCH_MAX,
                lab_ui::scene3d::Camera::PITCH_MAX,
            );
        }
        me
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (FieldState, TabFrame) {
        let frame = self.frame.settings(s, &self.presets());
        (self.state.settings(s), frame)
    }

    /// A new tab that follows the same antenna.
    fn blank(&self) -> Self {
        Self {
            state: self.state.blank(),
            ..Self::default()
        }
    }
}

impl Module for FieldModule {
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
        self.blank().settings(s);
    }

    fn take(&mut self, state: Table, by_hand: bool) -> Result<(), String> {
        let (before, blank) = (Module::state(self)?, self.blank());
        let (new, frame) = settings::load(NAME, before, |s| blank.settings(s), state, by_hand)?;
        let known = self.state.probe_trouble();
        self.state.take(new);
        self.frame = frame;
        let now = self.state.probe_trouble();
        self.news = now.filter(|now| known.as_ref() != Some(now));
        Ok(())
    }

    fn news(&mut self) -> Option<String> {
        self.news.take()
    }

    fn clock(&mut self) -> Option<&mut Clock> {
        Some(&mut self.state.clock)
    }

    fn caption(&mut self) -> String {
        let (now, list) = (Module::state(self).unwrap_or_default(), self.presets());
        self.frame.caption::<Self>(now, &list, VIEW)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&mut self.state)
    }

    fn accept(&mut self, req: &Request) -> bool {
        match req {
            Request::AntennaConfig { antenna, freq_hz } => {
                self.state.receive(*antenna, *freq_hz);
                true
            }
            _ => false,
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, out: &mut Vec<Request>) {
        let pal = Palette::of(ui);
        let list = self.presets();
        let st = &mut self.state;
        let pick = self.frame.bar(ui, &list, None, |frame, ui| {
            play(ui, &mut st.clock);
            ui.separator();
            frame.toggles(ui);
            if ui.button("Reset view").clicked() {
                st.camera.reset();
            }
        });
        if let Some(i) = pick {
            self.open_example(i);
        }
        let about = self.caption();
        let Self {
            state: st, frame, ..
        } = self;
        let (what, how) = panels::status(st);
        frame.status(ui, &what, &how);
        frame.controls(ui, 280.0, 240.0, |ui| {
            section(ui, "Emitter", |ui| {
                if panels::emitter(ui, st) == Some(Action::OpenAntennas) {
                    out.push(Request::ShowTab("Antennas"));
                }
            });
            section(ui, "Position", |ui| panels::position(ui, st));
            section(ui, "Orientation", |ui| panels::orientation(ui, st));
            CollapsingHeader::new("Box").show(ui, |ui| panels::box_size(ui, st));
            section(ui, "Layers", |ui| panels::layers(ui, st, pal));
            section(ui, "Camera", |ui| panels::camera(ui, st));
            CollapsingHeader::new("Display").show(ui, |ui| panels::display(ui, st));
        });
        frame.readout(ui, 300.0, 250.0, |ui| {
            if !about.is_empty() {
                ui.label(RichText::new(about).weak());
                ui.add_space(4.0);
            }
            section(ui, "Emitter and regions", |ui| {
                panels::readout(ui, st, pal);
            });
        });
        central(ui, |ui| field3d::show(ui, st));
    }
}

#[cfg(test)]
mod tests {
    use rf_core::Taper;

    use super::*;
    use crate::module::testing::{pause, set, Screen};

    #[test]
    fn an_example_brings_its_antenna() {
        for k in 0..PRESETS.len() {
            let mut fresh = FieldModule::default();
            fresh.open_example(k);
            for j in 0..PRESETS.len() {
                let mut used = FieldModule::default();
                used.open_example(j);
                used.open_example(k);
                assert_eq!(used.state.antenna, fresh.state.antenna, "{k} after {j}");
                assert_eq!(used.state.freq_hz, fresh.state.freq_hz, "{k} after {j}");
            }
        }
    }

    #[test]
    fn the_taper_has_a_control() {
        let mut m = FieldModule::default();
        m.open_example(3);
        pause(&mut m);
        let mut screen = Screen::new(1300.0, 1800.0);
        screen.draw(&mut m, 3);
        let at = screen.find("binomial").expect("a button");
        screen.drag(&mut m, at, at);
        assert_eq!(m.state.antenna.array.taper, Taper::Binomial);
        // one element has none
        set(&mut m, "elements", 1).unwrap();
        screen.draw(&mut m, 1);
        assert_eq!(screen.find("binomial"), None);
    }
}
