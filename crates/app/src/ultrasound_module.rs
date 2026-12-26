//! Ultrasound tab.

use egui::CollapsingHeader;
use lab_ui::settings::{self, Fields};
use lab_ui::widgets::joined;
use lab_ui::{Clock, Palette};
use sonic_core::Law;
use ultrasound::views::beam::BeamView;
use ultrasound::views::image::ImageView;
use ultrasound::views::pulse::PulseView;
use ultrasound::{panels, Given, GivenViews, Setup, ViewCtx, Views, PRESETS};

use crate::app::StartOptions;
use crate::module::{Caption, Module, Request};
use crate::tab_frame::{central, examples, play, section, TabFrame};

const TITLE: &str = "Ultrasound";
const NAME: &str = "ultrasound";
/// Set by examples, but not what their texts are about.
const VIEW: &[&str] = &[
    "clock",
    "view",
    "space",
    "scan.pass_seconds",
    "beam",
    "time.brightness",
    "time.brush_wl",
    "time.grid",
    "time.hold_crossings",
    "time.map_only",
    "time.mouse",
    "imaging.chosen_point",
    "imaging.colours",
    "imaging.ghosts",
    "imaging.image_seconds",
    "imaging.map_only",
    "imaging.range_db",
    "imaging.truth",
];

pub struct UltrasoundModule {
    setup: Setup,
    views: Views,
    frame: TabFrame,
    caption: Caption,
    /// What the last settings led to and nobody asked for.
    news: Option<String>,
}

impl Default for UltrasoundModule {
    fn default() -> Self {
        Self {
            setup: Setup::default(),
            views: Views::default(),
            frame: TabFrame::new("ultrasound"),
            caption: Caption::default(),
            news: None,
        }
    }
}

impl UltrasoundModule {
    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (Given, GivenViews, TabFrame) {
        let list = PRESETS.iter().map(|p| (p.title, p.about));
        let frame = self.frame.settings(s, list);
        let setup = self.setup.settings(s);
        // the views suit the array as read
        let views = self.views.settings(s, setup.cfg());
        (setup, views, frame)
    }

    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.load(start.preset_for(TITLE).unwrap_or(0));
        start.apply_clock(&mut me.setup.clock);
        if let Some(v) = start.view.as_deref().filter(|_| start.targets(TITLE)) {
            me.views.pick(v);
        }
        if let Some(deg) = start.steer.filter(|_| start.targets(TITLE)) {
            me.setup.cfg.law = Law::Steer {
                theta: deg.to_radians(),
                phi: 0.0,
            };
        }
        if let Some((yaw, pitch)) = start.cam.filter(|_| start.targets(TITLE)) {
            me.views.set("cam", &format!("{yaw},{pitch}"));
        }
        for (key, value) in start.settings_for(TITLE) {
            me.views.set(key, value);
        }
        me
    }

    fn load(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        (p.apply)(&mut self.setup, &mut self.views);
        self.frame.about = p.about;
        true
    }

    /// Why the image is not what was chosen, and the view angle asked for.
    fn image(&mut self) -> (Option<String>, Option<f64>) {
        let cfg = &self.setup.cfg;
        let Some(v) = self.views.find_mut::<ImageView>() else {
            return (None, None);
        };
        let idle = v.follows_scan(cfg).map(|_| v.half_angle);
        (v.fallback(cfg), idle)
    }

    fn lost(&mut self) -> Option<String> {
        self.views.find_mut::<PulseView>()?.news()
    }
}

impl Module for UltrasoundModule {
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
        self.views.settle(&self.setup.cfg);
        let blank = Self::default();
        let (setup, views, frame) =
            settings::load(NAME, self.state()?, |s| blank.settings(s), state, by_hand)?;
        let same_array = *setup.cfg() == self.setup.cfg;
        self.lost();
        let before = self.image();
        self.setup.take(setup);
        self.views.take(views, same_array);
        self.views.settle(&self.setup.cfg);
        self.frame = frame;
        let (why, angle) = self.image();
        let why = if why == before.0 { None } else { why };
        let sector = why.map(|why| format!("The image is a sector scan: {why}."));
        let idle = (angle.zip(before.1)).filter(|(a, b)| (a - b).abs() > 1e-9);
        let idle = idle.map(|_| "It does not count now: the view follows the scan.".into());
        self.news = self.lost().or(sector).or(idle);
        Ok(())
    }

    fn news(&mut self) -> Option<String> {
        self.news.take()
    }

    fn clock(&mut self) -> Option<&mut Clock> {
        Some(&mut self.setup.clock)
    }

    fn caption(&mut self) -> String {
        let list = PRESETS.iter().map(|p| (p.title, p.about));
        let now = Module::state(self).unwrap_or_default();
        self.caption.text::<Self>(now, self.frame.about, list, VIEW)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        let pal = Palette::new(false);
        self.setup.solve();
        let ctx = context(&self.setup, pal, false);
        let view = self.views.current();
        view.work_out(&ctx);
        let mut out = panels::common_rows(&self.setup.cfg);
        out.extend(joined("", view.readout(&ctx)));
        out
    }

    fn ui(&mut self, ui: &mut egui::Ui, _out: &mut Vec<Request>) {
        let (setup, views) = (&mut self.setup, &mut self.views);
        let pick = self.frame.bar(ui, |frame, ui| {
            let pick = examples(ui, PRESETS.iter().map(|p| (p.title, p.about)), None);
            let mut active = views.active;
            for (i, v) in views.iter().enumerate() {
                ui.selectable_value(&mut active, i, v.title())
                    .on_hover_text(v.about());
            }
            views.active = active;
            ui.separator();
            play(ui, &mut setup.clock);
            ui.separator();
            frame.toggles(ui);
            pick
        });
        if let Some(i) = pick {
            self.load(i);
        }
        let about = self.caption();
        let Self {
            setup: st,
            views,
            frame,
            ..
        } = self;
        st.clock.tick(ui);
        st.solve();
        let how = "Linear acoustics · piston elements · time slowed to watch";
        frame.status(ui, &about, how);
        let interacting = ui.input(|i| i.pointer.any_down());
        let pal = Palette::of(ui);
        frame.controls(ui, 280.0, 240.0, |ui| {
            section(ui, "Array", |ui| panels::array(ui, &mut st.cfg));
            section(ui, "Drive", |ui| panels::drive(ui, &mut st.cfg));
            section(ui, "Scan", |ui| panels::scan(ui, st));
            CollapsingHeader::new("Medium").show(ui, |ui| panels::medium(ui, &mut st.cfg));
            st.solve();
            let ctx = context(st, pal, interacting);
            let view = views.current();
            section(ui, view.title(), |ui| view.controls(ui, &ctx));
        });
        st.solve();
        frame.readout(ui, 300.0, 250.0, |ui| {
            panels::readout(ui, st);
            ui.separator();
            let list = views.current().readout(&context(st, pal, interacting));
            panels::extra_rows(ui, &list);
        });
        let page = egui::Frame::central_panel(ui.style());
        central(ui, page, |ui| {
            views.current().show(ui, &context(st, pal, interacting));
        });
        // clicks made in the Beam view
        if let Some(v) = views.find_mut::<BeamView>() {
            v.apply(&mut st.cfg);
        }
        views.rest(&st.cfg);
    }
}

fn context(st: &Setup, pal: Palette, interacting: bool) -> ViewCtx<'_> {
    ViewCtx {
        cfg: &st.cfg,
        solved: st.solved(),
        geometry_gen: st.geometry_gen,
        drive_gen: st.drive_gen,
        t: st.clock.t,
        playing: st.clock.playing,
        scan_phase: st.scan_phase(),
        pal,
        interacting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sliders at their ends leave a file that opens.
    #[test]
    fn slider_ends_are_saved() {
        let change: [fn(&mut ImageView); 4] = [
            |v| v.half_angle = 0.1,
            |v| v.half_angle = 1.3,
            |v| (v.method, v.reach, v.focus) = (sonic_core::echo::Method::Planes, 3.4, 0.06),
            |v| (v.reach, v.focus) = (0.11, 4.0),
        ];
        for (i, change) in change.into_iter().enumerate() {
            let mut me = UltrasoundModule::new(&StartOptions::default());
            me.views.pick("imag");
            me.views.settle(&me.setup.cfg);
            change(me.views.find_mut::<ImageView>().unwrap());
            let state = me.state().unwrap();
            let mut other = UltrasoundModule::new(&StartOptions::default());
            let text = toml::to_string(&state).unwrap();
            other.set_state(text.parse().unwrap()).unwrap();
            assert_eq!(other.state().unwrap(), state, "{i}");
        }
    }

    #[test]
    fn a_medium_by_name_is_a_medium_by_button() {
        use sonic_core::Medium;
        let media = [
            ("air", Medium::default()),
            ("water", Medium::Water { temp_c: 20.0 }),
            ("soft-tissue", Medium::Tissue),
            ("steel", Medium::Steel),
            ("aluminium", Medium::Aluminium),
        ];
        for example in [0, 2, 7, 10] {
            for (from, first) in media {
                for (to, medium) in media {
                    let mut me = UltrasoundModule::new(&StartOptions::default());
                    me.load(example);
                    panels::set_medium(&mut me.setup.cfg, first);
                    let mut want = me.setup.cfg.clone();
                    let mut t = me.state().unwrap();
                    t["medium"]["name"] = to.into();
                    me.change(t).unwrap();
                    if from != to {
                        panels::set_medium(&mut want, medium);
                    }
                    let close = |a: f64, b: f64| (a / b - 1.0).abs() < 1e-12;
                    let (a, b) = (&me.setup.cfg, &want);
                    let what = format!("{example}: {from} to {to}, {a:?}");
                    assert_eq!(a.medium, b.medium, "{what}");
                    assert_eq!(a.spec.freq_hz, b.spec.freq_hz, "{what}");
                    assert!(close(a.spec.pitch, b.spec.pitch), "{what}");
                    assert!(close(a.spec.source_pa_m, b.spec.source_pa_m), "{what}");
                    if let (Some(p), Some(q)) = (a.law.target(), b.law.target()) {
                        assert!(close(p[2], q[2]), "{what}");
                    }
                }
            }
        }
    }

    /// Idle drawing leaves every setting alone.
    #[test]
    fn drawing_changes_no_setting() {
        for (i, p) in PRESETS.iter().enumerate() {
            for view in ["beam", "3-d", "time", "imag"] {
                let mut me = UltrasoundModule::new(&StartOptions::default());
                me.load(i);
                me.views.pick(view);
                me.setup.clock.playing = false;
                let before = me.setup.cfg.clone();
                let ctx = egui::Context::default();
                for _ in 0..4 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1360.0, 2400.0),
                        )),
                        ..Default::default()
                    };
                    ctx.run_ui(input, |ui| me.ui(ui, &mut Vec::new()))
                        .drop_without_applying_deltas();
                }
                assert_eq!(me.setup.cfg, before, "{} in {view}", p.title);
            }
        }
    }

    fn opened(example: usize) -> UltrasoundModule {
        let mut m = UltrasoundModule::new(&StartOptions::default());
        assert!(m.open_example(example));
        m.setup.clock.playing = false;
        m
    }

    fn at<'a>(t: &'a mut toml::Table, path: &str) -> &'a mut toml::Value {
        match path.split_once('.') {
            Some((group, rest)) => at(t[group].as_table_mut().unwrap(), rest),
            None => &mut t[path],
        }
    }

    fn get(m: &UltrasoundModule, path: &str) -> toml::Value {
        at(&mut m.state().unwrap(), path).clone()
    }

    /// As the console does it: the whole state with one thing changed.
    fn set(m: &mut UltrasoundModule, path: &str, value: impl Into<toml::Value>) {
        let mut t = m.state().unwrap();
        *at(&mut t, path) = value.into();
        m.change(t).unwrap();
    }

    /// Frames of the whole tab; every text of the last one.
    fn draw(m: &mut UltrasoundModule, frames: Vec<Vec<egui::Event>>) -> Vec<String> {
        fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut out = Vec::new();
        for (i, events) in frames.into_iter().enumerate() {
            let size = egui::vec2(1300.0, 2400.0);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(i as f64 / 60.0),
                events,
                ..Default::default()
            };
            let mut done = ctx.run_ui(input, |ui| m.ui(ui, &mut Vec::new()));
            out.clear();
            done.shapes.iter().for_each(|s| texts(&s.shape, &mut out));
            done.textures_delta.clear();
        }
        out
    }

    fn look(m: &mut UltrasoundModule) -> Vec<String> {
        draw(m, vec![Vec::new(); 3])
    }

    /// Press, move and let go, a frame each.
    fn drag(from: egui::Pos2, to: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![
            Vec::new(),
            vec![egui::Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false)],
            Vec::new(),
        ]
    }

    fn reopened(m: &UltrasoundModule) -> UltrasoundModule {
        let state = m.state().unwrap();
        let mut other = UltrasoundModule::new(&StartOptions::default());
        let text = toml::to_string(&state).unwrap();
        other.set_state(text.parse().unwrap()).unwrap();
        assert_eq!(other.state().unwrap(), state);
        other
    }

    const BURST: usize = 17;

    #[test]
    fn chosen_places_outlast_a_new_array() {
        let place = toml::Value::from(vec![0.02, 0.15]);
        for (path, value) in [("array.pitch", 0.0051), ("array.frequency", 41e3)] {
            let mut m = opened(BURST);
            set(&mut m, "time.receiver", 3);
            set(&mut m, "time.obstacle_at", place.clone());
            look(&mut m);
            set(&mut m, path, value);
            look(&mut m);
            assert_eq!(get(&m, "time.receiver"), 3.into(), "{path}");
            assert_eq!(get(&m, "time.obstacle_at"), place, "{path}");
        }
        // a column that is gone cannot listen
        let mut m = opened(BURST);
        set(&mut m, "time.receiver", 3);
        look(&mut m);
        set(&mut m, "array.elements", 3);
        look(&mut m);
        assert_eq!(get(&m, "time.receiver"), "all".into());
    }

    #[test]
    fn an_automatic_obstacle_stays_automatic() {
        for law in ["focus", "steer", "flat"] {
            let mut m = opened(BURST);
            set(&mut m, "drive.law", law);
            look(&mut m);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{law}, drawn");
            set(&mut m, "time.cycles", 3.0);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{law}, set");
            look(&mut m);
            set(&mut m, "medium.name", "water");
            look(&mut m);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{law}, water");
        }
    }

    /// A target moved by hand leaves the obstacle where it is; one typed
    /// takes it along, drawn or not, as `target` says.
    #[test]
    fn aiming_past_an_obstacle() {
        let target = vec![0.03, 0.0, 0.08];
        for drawn in [false, true] {
            let mut m = opened(BURST);
            if drawn {
                look(&mut m);
            }
            set(&mut m, "drive.target", target.clone());
            look(&mut m);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{drawn}");
        }
        let mut m = opened(BURST);
        look(&mut m);
        m.setup.cfg.law = Law::Focus {
            at: [0.03, 0.0, 0.08],
        };
        look(&mut m);
        let left = toml::Value::from(vec![0.0, 0.1]);
        assert_eq!(get(&m, "time.obstacle_at"), left);
        set(&mut m, "time.cycles", 3.0);
        look(&mut m);
        assert_eq!(get(&m, "time.obstacle_at"), left);
        reopened(&m);
        // it was no choice: a new array starts over
        set(&mut m, "medium.name", "water");
        assert_eq!(get(&m, "time.obstacle_at"), "target".into());
        look(&mut m);
        assert_eq!(get(&m, "time.obstacle_at"), "target".into());

        // aimed in another view: nothing was in the way
        let mut m = opened(BURST);
        look(&mut m);
        set(&mut m, "view", "beam");
        look(&mut m);
        m.setup.cfg.law = Law::Focus {
            at: [0.03, 0.0, 0.08],
        };
        look(&mut m);
        set(&mut m, "view", "time-domain");
        look(&mut m);
        assert_eq!(get(&m, "time.obstacle_at"), "target".into());
    }

    fn dab(of: &str) -> toml::Value {
        let [x, z, r] = [0.0, 0.05, 0.004].map(toml::Value::Float);
        vec![x, z, r, of.into()].into()
    }

    #[test]
    fn materials_go_by_name() {
        let paint = |names: &[&str]| names.iter().map(|n| dab(n)).collect::<Vec<_>>();
        for by_hand in [false, true] {
            let to = |m: &mut UltrasoundModule, name: &str| {
                if by_hand {
                    let medium = match name {
                        "water" => sonic_core::Medium::Water { temp_c: 20.0 },
                        _ => sonic_core::Medium::Aluminium,
                    };
                    panels::set_medium(&mut m.setup.cfg, medium);
                } else {
                    set(m, "medium.name", name);
                }
                look(m);
            };
            let mut m = opened(BURST);
            set(&mut m, "time.obstacle_material", "co2");
            set(&mut m, "time.paint", paint(&["helium", "rigid", "none"]));
            look(&mut m);
            to(&mut m, "water");
            assert_eq!(get(&m, "time.obstacle_material"), "rigid".into());
            assert_eq!(get(&m, "time.paint"), paint(&["rigid", "none"]).into());
            reopened(&m);
            // the list of a metal has steel in another place
            set(&mut m, "time.obstacle_material", "steel");
            set(&mut m, "time.paint", paint(&["fat", "steel"]));
            to(&mut m, "aluminium");
            assert_eq!(get(&m, "time.obstacle_material"), "steel".into());
            assert_eq!(get(&m, "time.paint"), paint(&["steel"]).into());
        }
    }

    /// What went, and what does not count, is said once.
    #[test]
    fn a_change_tells_what_came_of_it() {
        let mut m = opened(BURST);
        set(&mut m, "time.obstacle_material", "co2");
        set(&mut m, "time.paint", vec![dab("helium"), dab("rigid")]);
        assert_eq!(m.news(), None);
        set(&mut m, "medium.name", "water");
        let want =
            "Water has no CO₂ or helium: the obstacle is rigid now and 1 dab of paint is gone.";
        assert_eq!(m.news().as_deref(), Some(want));
        assert_eq!(m.news(), None);
        assert!(look(&mut m).iter().any(|t| t == want), "on the panel too");
        set(&mut m, "time.cycles", 3.0);
        assert_eq!(m.news(), None);
        set(&mut m, "medium.name", "air");
        assert_eq!(m.news(), None, "nothing to lose");
        assert!(!look(&mut m).iter().any(|t| t == want));

        let mut m = opened(16);
        set(&mut m, "imaging.range_db", 50.0);
        assert_eq!(m.news(), None);
        set(&mut m, "imaging.half_angle_deg", 20.0);
        assert!(m.news().unwrap().contains("follows the scan"));
        set(&mut m, "imaging.method", "x-y-slice");
        assert!(m.news().unwrap().contains("needs a 2-D array"));
        set(&mut m, "imaging.range_db", 40.0);
        assert_eq!(m.news(), None);
    }

    #[test]
    fn the_blind_zone_is_known_after_the_burst() {
        let blind = |m: &mut UltrasoundModule| {
            let rows = m.report();
            rows.iter().find(|r| r.0 == "Blind to").unwrap().1.clone()
        };
        let mut m = opened(BURST);
        assert_eq!(blind(&mut m), "–", "nothing sent yet");
        // long after the four cycles, before the next shot
        m.setup.clock.t = 1.5;
        draw(&mut m, vec![Vec::new(); 60]);
        let far = blind(&mut m);
        assert!(far.ends_with(" cm"), "{far}");
    }

    #[test]
    fn a_law_by_name_is_a_law_by_button() {
        let close = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12);
        for example in [0, 2, BURST] {
            for law in ["focus", "twin", "vortex", "bottle", "two-foci"] {
                let mut m = opened(example);
                m.setup.cfg.law = Law::Flat;
                let size = m.setup.cfg.spec.aperture();
                set(&mut m, "drive.law", law);
                let at = match m.setup.cfg.law {
                    Law::TwoFoci { a, b } => [0, 1, 2].map(|i| 0.5 * (a[i] + b[i])),
                    law => law.target().unwrap(),
                };
                assert!(close(at, [0.0, 0.0, size]), "{example} {law}: {at:?}");
            }
        }
    }

    /// What a person chose stays: how fast it runs and which panels are open.
    #[test]
    fn an_example_is_the_same_whatever_was_open() {
        let own = ["controls_panel", "readout_panel"];
        let fresh = |k: usize| opened(k).state().unwrap();
        let mut used = opened(0);
        for (path, value) in [
            ("beam.map_height", toml::Value::from(0.3)),
            ("beam.full_colour", 900.0.into()),
            ("beam.picture", "map".into()),
            ("beam.show", "db".into()),
            ("space.camera.distance", 0.4.into()),
            ("space.camera.yaw_deg", 10.0.into()),
            ("space.slice_xy", false.into()),
            ("imaging.scene", "pair".into()),
            ("imaging.range_db", 60.0.into()),
            ("time.receiver", 2.into()),
            ("time.signal", "chirp".into()),
            ("time.grid", "fast".into()),
            ("time.paint", vec![dab("rigid")].into()),
        ] {
            set(&mut used, path, value);
        }
        let changed = used.state().unwrap();
        for k in 0..PRESETS.len() {
            let want = fresh(k);
            used.set_state(changed.clone()).unwrap();
            used.open_example(k);
            assert_eq!(used.state().unwrap(), want, "{k} after changes");
            for j in 0..PRESETS.len() {
                used.open_example(j);
                used.open_example(k);
                assert_eq!(used.state().unwrap(), want, "{k} after {j}");
            }
        }
        let mut m = opened(3);
        set(&mut m, "clock.speed", 0.5);
        for path in own {
            set(&mut m, path, false);
        }
        m.open_example(5);
        assert_eq!(get(&m, "clock.speed"), 0.5.into());
        assert_eq!(get(&m, "clock.playing"), false.into());
        assert!(own.iter().all(|p| get(&m, p) == false.into()));
    }

    /// Methods the array cannot do, and an angle that does not count.
    #[test]
    fn the_image_says_what_it_really_is() {
        let method = |m: &mut UltrasoundModule, name: &str| {
            let rows = m.report();
            let row = rows.iter().find(|r| r.0 == name);
            row.expect("a row").1.clone()
        };
        let mut m = opened(2);
        set(&mut m, "view", "imaging");
        assert_eq!(method(&mut m, "Method"), "sector");
        set(&mut m, "imaging.method", "x-y-slice");
        let said = method(&mut m, "Method");
        assert!(said.starts_with("sector") && said.contains("2-D"), "{said}");
        let on_panel = look(&mut m).join("\n");
        assert!(on_panel.contains("needs a 2-D array"), "{on_panel}");

        let mut m = opened(5);
        set(&mut m, "view", "imaging");
        set(&mut m, "imaging.method", "total-focus");
        let said = method(&mut m, "Method");
        assert!(said.starts_with("sector") && said.contains("128"), "{said}");
        let on_panel = look(&mut m).join("\n");
        assert!(on_panel.contains("128 elements"), "{on_panel}");

        let mut m = opened(16);
        set(&mut m, "imaging.half_angle_deg", 20.0);
        let said = method(&mut m, "View angle");
        assert!(said.contains("34") && said.contains("scan"), "{said}");
        let on_panel = look(&mut m).join("\n");
        assert!(on_panel.contains("follows the scan"), "{on_panel}");
        // a method that fell back follows the scan like the one it became
        set(&mut m, "imaging.method", "x-y-slice");
        let said = method(&mut m, "View angle");
        assert!(said.contains("34") && said.contains("scan"), "{said}");
    }

    /// All that is on show is in the file.
    #[test]
    fn paint_stops_where_a_file_does() {
        let count = |m: &UltrasoundModule| get(m, "time.paint").as_array().unwrap().len();
        let mut m = opened(BURST);
        set(&mut m, "time.mouse", "draw");
        set(&mut m, "time.paint", vec![dab("rigid"); 4998]);
        let stroke = drag(egui::pos2(600.0, 500.0), egui::pos2(700.0, 520.0));
        let said = draw(&mut m, stroke.clone()).join("\n");
        assert!(said.contains("5000 dabs"), "{said}");
        assert!((4998..=5000).contains(&count(&m)), "{}", count(&m));
        let other = reopened(&m);
        assert_eq!(count(&other), count(&m));

        let mut m = opened(BURST);
        set(&mut m, "time.mouse", "draw");
        let said = draw(&mut m, stroke).join("\n");
        assert!(count(&m) > 2 && !said.contains("5000 dabs"));
    }

    #[test]
    fn scatterers_stop_where_a_file_does() {
        let count = |m: &UltrasoundModule| get(m, "imaging.points").as_array().unwrap().len();
        let mut m = opened(2);
        set(&mut m, "view", "imaging");
        set(&mut m, "imaging.scene", "custom");
        let spot = (1..23).map(|i| egui::pos2(560.0, 100.0 * i as f32));
        let mut spot = spot.filter(|p| {
            draw(&mut m, drag(*p, *p));
            count(&m) > 0
        });
        let spot = spot.next().expect("the image takes clicks");
        let point = |i: usize| vec![0.0, 1e-3 + 1e-6 * i as f64, 0.0, i as f64];
        let list: Vec<_> = (0..1999).map(point).collect();
        let mut t = m.state().unwrap();
        at(&mut t, "imaging")
            .as_table_mut()
            .unwrap()
            .insert("points".into(), list.into());
        m.set_state(t).unwrap();
        for x in [0.0, 40.0] {
            let spot = spot + egui::vec2(x, 0.0);
            let said = draw(&mut m, drag(spot, spot)).join("\n");
            assert_eq!(count(&m), 2000);
            assert_eq!(said.contains("2000 points"), x > 0.0, "{said}");
            reopened(&m);
        }
    }

    /// The longest lengths of the panels, and a click far out.
    #[test]
    fn far_targets_are_saved() {
        use sonic_core::{Layout, Medium, Scan};
        let mut m = opened(0);
        let c = &mut m.setup.cfg;
        c.medium = Medium::Aluminium;
        c.spec.layout = Layout::Line { n: 128 };
        c.spec.freq_hz = 20e3;
        c.spec.pitch = 5.0 * c.medium.wavelength(c.spec.freq_hz);
        let size = c.spec.aperture();
        let reach = 3.0 * size;
        for law in [
            Law::Focus {
                at: [0.5 * reach, -0.5 * reach, reach],
            },
            Law::TwoFoci {
                a: [-0.5 * reach, 0.0, reach],
                b: [0.5 * reach, 0.0, reach],
            },
        ] {
            m.setup.cfg.law = law;
            m.setup.cfg.scan = Scan::Raster {
                width: 2.0 * size,
                height: 2.0 * size,
                lines: 6,
            };
            let other = reopened(&m);
            assert_eq!(other.setup.cfg, m.setup.cfg);
        }
        let mut view = BeamView::default();
        view.request = Some([-1e5, 0.0, 1e5]);
        view.apply(&mut m.setup.cfg);
        let other = reopened(&m);
        assert_eq!(other.setup.cfg, m.setup.cfg);
    }
}
