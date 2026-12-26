//! Field 3-D tab.

use egui::{CollapsingHeader, RichText};
use field3d::panels::{self, Action};
use field3d::{FieldState, PRESETS};
use lab_ui::settings::{self, Fields};
use lab_ui::{Clock, Palette};

use crate::app::StartOptions;
use crate::module::{Caption, Module, Request};
use crate::tab_frame::{central, examples, play, section, TabFrame};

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
    caption: Caption,
    news: Option<String>,
}

impl Default for FieldModule {
    fn default() -> Self {
        Self {
            state: FieldState::default(),
            frame: TabFrame::new("field3d"),
            caption: Caption::default(),
            news: None,
        }
    }
}

impl FieldModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.load(start.preset_for(TITLE).unwrap_or(0));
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

    fn load(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        (p.apply)(&mut self.state);
        self.frame.about = p.about;
        true
    }

    #[cfg(test)]
    pub fn state(&self) -> &FieldState {
        &self.state
    }
}

impl FieldModule {
    /// List every setting; returns them as read.
    pub fn settings(&self, s: &mut Fields) -> Self {
        let list = PRESETS.iter().map(|p| (p.title, p.about));
        Self {
            frame: self.frame.settings(s, list),
            state: self.state.settings(s),
            caption: Caption::default(),
            news: None,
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
        let mut blank = Self::new(&StartOptions::default());
        (blank.state, blank.frame) = (self.state.blank(), TabFrame::new("field3d"));
        settings::known(NAME, before, |s| blank.settings(s), state)
    }

    fn take(&mut self, state: toml::Table, by_hand: bool) -> Result<(), String> {
        let blank = Self {
            state: self.state.blank(),
            ..Self::default()
        };
        let before = Module::state(self)?;
        let new = settings::load(NAME, before, |s| blank.settings(s), state, by_hand)?;
        let known = self.state.probe_trouble();
        self.state.take(new.state);
        self.frame = new.frame;
        self.news = self
            .state
            .probe_trouble()
            .filter(|now| known.as_ref() != Some(now));
        Ok(())
    }

    fn news(&mut self) -> Option<String> {
        self.news.take()
    }

    fn clock(&mut self) -> Option<&mut Clock> {
        Some(&mut self.state.clock)
    }

    fn caption(&mut self) -> String {
        let list = PRESETS.iter().map(|p| (p.title, p.about));
        let now = Module::state(self).unwrap_or_default();
        self.caption.text::<Self>(now, self.frame.about, list, VIEW)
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
        let st = &mut self.state;
        let pick = self.frame.bar(ui, |frame, ui| {
            let pick = examples(ui, PRESETS.iter().map(|p| (p.title, p.about)), None);
            play(ui, &mut st.clock);
            ui.separator();
            frame.toggles(ui);
            if ui.button("Reset view").clicked() {
                st.camera.reset();
            }
            pick
        });
        if let Some(i) = pick {
            self.load(i);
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
            ui.label(RichText::new(about).weak());
            ui.add_space(4.0);
            section(ui, "Emitter and regions", |ui| {
                panels::readout(ui, st, pal);
            });
        });
        let page = egui::Frame::central_panel(ui.style());
        central(ui, page, |ui| field3d::show(ui, st));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Event, PointerButton, Pos2, RawInput, Rect, Shape};
    use rf_core::Taper;

    fn opened(example: usize) -> FieldModule {
        let mut m = FieldModule::new(&StartOptions::default());
        assert!(m.open_example(example));
        m.state.clock.playing = false;
        m
    }

    fn at<'a>(t: &'a mut toml::Table, path: &str) -> &'a mut toml::Value {
        match path.split_once('.') {
            Some((group, rest)) => at(t[group].as_table_mut().unwrap(), rest),
            None => &mut t[path],
        }
    }

    fn set(m: &mut FieldModule, path: &str, value: impl Into<toml::Value>) {
        let mut t = Module::state(m).unwrap();
        *at(&mut t, path) = value.into();
        m.change(t).unwrap();
    }

    /// Where a text is, once the tab is drawn with these events.
    fn find(ctx: &egui::Context, m: &mut FieldModule, text: &str, events: Vec<Event>) -> Pos2 {
        fn at(shape: &Shape, text: &str) -> Option<Pos2> {
            match shape {
                Shape::Vec(v) => v.iter().find_map(|s| at(s, text)),
                Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            }
        }
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300.0, 1800.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| m.ui(ui, &mut Vec::new()));
        out.textures_delta.clear();
        let spot = out.shapes.iter().find_map(|s| at(&s.shape, text));
        spot.unwrap_or(pos2(-1.0, -1.0))
    }

    /// What a person chose stays: how fast it runs and which panels are open.
    #[test]
    fn an_example_is_the_same_whatever_was_open() {
        let fresh = |k: usize| Module::state(&opened(k)).unwrap();
        let mut used = opened(1);
        for (path, value) in [
            ("frequency", toml::Value::from(2.4e9)),
            ("slice.quantity", "power".into()),
            ("slice.opacity", 0.5.into()),
            ("slice.times_r", true.into()),
            ("probe.on", true.into()),
            ("probe.offset_wl", vec![1.0, 0.0, 0.0].into()),
            ("flow.packets", 600.into()),
            ("glyphs.on", true.into()),
            ("glyphs.field", "h".into()),
            ("shells.pattern", "walls".into()),
            ("show.floor", false.into()),
            ("camera.projection", "orthographic".into()),
        ] {
            set(&mut used, path, value);
        }
        let changed = Module::state(&used).unwrap();
        for k in 0..PRESETS.len() {
            let want = fresh(k);
            used.set_state(changed.clone()).unwrap();
            used.open_example(k);
            assert_eq!(Module::state(&used).unwrap(), want, "{k} after changes");
            for j in 0..PRESETS.len() {
                used.open_example(j);
                used.open_example(k);
                assert_eq!(Module::state(&used).unwrap(), want, "{k} after {j}");
                assert_eq!(used.state.antenna, opened(k).state.antenna, "{k} after {j}");
                assert_eq!(used.state.freq_hz, opened(k).state.freq_hz, "{k} after {j}");
            }
        }
        let mut m = opened(3);
        set(&mut m, "clock.speed", 0.7);
        set(&mut m, "readout_panel", false);
        m.open_example(8);
        let mut t = Module::state(&m).unwrap();
        assert_eq!(*at(&mut t, "clock.speed"), 0.7.into());
        assert_eq!(*at(&mut t, "clock.playing"), false.into());
        assert_eq!(*at(&mut t, "readout_panel"), false.into());
    }

    #[test]
    fn the_taper_has_a_control() {
        let mut m = opened(3);
        let ctx = egui::Context::default();
        let mut spot = Pos2::ZERO;
        for _ in 0..3 {
            spot = find(&ctx, &mut m, "binomial", Vec::new());
        }
        assert!(spot.x > 0.0, "no such button");
        let button = |pressed| Event::PointerButton {
            pos: spot,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for event in [Event::PointerMoved(spot), button(true), button(false)] {
            find(&ctx, &mut m, "", vec![event]);
        }
        assert_eq!(m.state.antenna.array.taper, Taper::Binomial);
        // one element has none
        set(&mut m, "elements", 1);
        assert!(find(&ctx, &mut m, "binomial", Vec::new()).x < 0.0);
    }
}
