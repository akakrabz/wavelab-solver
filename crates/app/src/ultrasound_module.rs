//! Ultrasound tab.

use egui::CollapsingHeader;
use lab_ui::settings::{self, Fields, Table};
use lab_ui::widgets::joined;
use lab_ui::{Clock, Palette};
use sonic_core::Law;
use ultrasound::views::beam::BeamView;
use ultrasound::views::image::ImageView;
use ultrasound::views::pulse::PulseView;
use ultrasound::{panels, Given, GivenViews, Setup, Views, PRESETS};

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{central, play, section, TabFrame};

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
    /// What the last settings led to and nobody asked for.
    news: Option<String>,
}

impl Default for UltrasoundModule {
    fn default() -> Self {
        Self {
            setup: Setup::default(),
            views: Views::default(),
            frame: TabFrame::new(NAME),
            news: None,
        }
    }
}

impl UltrasoundModule {
    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (Given, GivenViews, TabFrame) {
        let frame = self.frame.settings(s, &self.presets());
        let setup = self.setup.settings(s);
        // the views suit the array as read
        let views = self.views.settings(s, setup.cfg());
        (setup, views, frame)
    }

    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.open_example(start.preset_for(TITLE).unwrap_or(Self::first()));
        start.apply_clock(&mut me.setup.clock);
        if let Some(v) = start.view_for(TITLE) {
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

    fn presets(&self) -> Vec<(&'static str, &'static str)> {
        PRESETS.iter().map(|p| (p.title, p.about)).collect()
    }

    fn open_example(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        (p.apply)(&mut self.setup, &mut self.views);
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
        self.views.settle(&self.setup.cfg);
        let blank = Self::default();
        let (setup, views, frame) =
            settings::load(NAME, self.state()?, |s| blank.settings(s), state, by_hand)?;
        let same_array = *setup.cfg() == self.setup.cfg;
        // told already
        self.lost();
        let (old_why, old_angle) = self.image();
        self.setup.take(setup);
        self.views.take(views, same_array);
        self.views.settle(&self.setup.cfg);
        self.frame = frame;
        let (why, angle) = self.image();
        let new_why = why.filter(|why| old_why.as_ref() != Some(why));
        let sector = new_why.map(|why| format!("The image is a sector scan: {why}."));
        let turned = angle
            .zip(old_angle)
            .is_some_and(|(a, b)| (a - b).abs() > 1e-9);
        let idle = turned.then(|| "It does not count now: the view follows the scan.".into());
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
        let (now, list) = (self.state().unwrap_or_default(), self.presets());
        self.frame.caption::<Self>(now, &list, VIEW)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        let pal = Palette::new(false);
        self.setup.solve();
        let ctx = self.setup.context(pal, false);
        let view = self.views.current();
        view.work_out(&ctx);
        let mut out = panels::common_rows(&self.setup.cfg);
        out.extend(joined("", view.readout(&ctx)));
        out
    }

    fn ui(&mut self, ui: &mut egui::Ui, _out: &mut Vec<Request>) {
        let list = self.presets();
        let (setup, views) = (&mut self.setup, &mut self.views);
        let pick = self.frame.bar(ui, &list, None, |frame, ui| {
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
        });
        if let Some(i) = pick {
            self.open_example(i);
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
            let ctx = st.context(pal, interacting);
            let view = views.current();
            section(ui, view.title(), |ui| view.controls(ui, &ctx));
        });
        st.solve();
        frame.readout(ui, 300.0, 250.0, |ui| {
            panels::readout(ui, st);
            ui.separator();
            let list = views.current().readout(&st.context(pal, interacting));
            panels::extra_rows(ui, &list);
        });
        central(ui, |ui| {
            views.current().show(ui, &st.context(pal, interacting));
        });
        // clicks made in the Beam view
        if let Some(v) = views.find_mut::<BeamView>() {
            v.apply(&mut st.cfg);
        }
        views.rest(&st.cfg);
    }
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2, Pos2};
    use toml::Value;

    use super::*;
    use crate::module::testing::{self, at, get, pause, row, through_text, Screen};

    fn opened(example: usize) -> UltrasoundModule {
        let mut m = UltrasoundModule::default();
        assert!(m.open_example(example));
        pause(&mut m);
        m
    }

    fn set(m: &mut UltrasoundModule, path: &str, value: impl Into<Value>) {
        testing::set(m, path, value).unwrap();
    }

    /// Every text of the tab after so many frames.
    fn look(m: &mut UltrasoundModule, frames: usize) -> String {
        let mut screen = Screen::new(1300.0, 2400.0);
        screen.draw(m, frames);
        said(&screen)
    }

    fn said(screen: &Screen) -> String {
        let texts: Vec<_> = screen.texts.iter().map(|t| t.0.as_str()).collect();
        texts.join("\n")
    }

    /// Press at one place and let go at another; every text then.
    fn drag(m: &mut UltrasoundModule, from: Pos2, to: Pos2) -> String {
        let mut screen = Screen::new(1300.0, 2400.0);
        screen.draw(m, 1);
        screen.drag(m, from, to);
        screen.draw(m, 1);
        said(&screen)
    }

    /// Everything of the tab in a file, opened in a new tab.
    fn reopened(m: &UltrasoundModule) -> UltrasoundModule {
        let state = m.state().unwrap();
        let mut other = UltrasoundModule::default();
        other.set_state(through_text(state.clone())).unwrap();
        assert_eq!(other.state().unwrap(), state);
        other
    }

    /// Sliders at their ends leave a file that opens.
    #[test]
    fn slider_ends_are_saved() {
        let change: [fn(&mut ImageView); 4] = [
            |v| v.half_angle = 0.1,
            |v| v.half_angle = 1.3,
            |v| (v.method, v.reach, v.focus) = (sonic_core::echo::Method::Planes, 3.4, 0.06),
            |v| (v.reach, v.focus) = (0.11, 4.0),
        ];
        for change in change {
            let mut me = opened(0);
            me.views.pick("imag");
            me.views.settle(&me.setup.cfg);
            change(me.views.find_mut::<ImageView>().unwrap());
            reopened(&me);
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
                    let mut me = opened(example);
                    panels::set_medium(&mut me.setup.cfg, first);
                    let mut want = me.setup.cfg.clone();
                    set(&mut me, "medium.name", to);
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
                let mut me = opened(i);
                me.views.pick(view);
                let before = me.setup.cfg.clone();
                look(&mut me, 4);
                assert_eq!(me.setup.cfg, before, "{} in {view}", p.title);
            }
        }
    }

    const BURST: usize = 17;

    #[test]
    fn chosen_places_outlast_a_new_array() {
        let place = Value::from(vec![0.02, 0.15]);
        for (path, value) in [("array.pitch", 0.0051), ("array.frequency", 41e3)] {
            let mut m = opened(BURST);
            set(&mut m, "time.receiver", 3);
            set(&mut m, "time.obstacle_at", place.clone());
            look(&mut m, 3);
            set(&mut m, path, value);
            look(&mut m, 3);
            assert_eq!(get(&m, "time.receiver"), 3.into(), "{path}");
            assert_eq!(get(&m, "time.obstacle_at"), place, "{path}");
        }
        // a column that is gone cannot listen
        let mut m = opened(BURST);
        set(&mut m, "time.receiver", 3);
        look(&mut m, 3);
        set(&mut m, "array.elements", 3);
        look(&mut m, 3);
        assert_eq!(get(&m, "time.receiver"), "all".into());
    }

    #[test]
    fn an_automatic_obstacle_stays_automatic() {
        for law in ["focus", "steer", "flat"] {
            let mut m = opened(BURST);
            set(&mut m, "drive.law", law);
            look(&mut m, 3);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{law}, drawn");
            set(&mut m, "time.cycles", 3.0);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{law}, set");
            look(&mut m, 3);
            set(&mut m, "medium.name", "water");
            look(&mut m, 3);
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
                look(&mut m, 3);
            }
            set(&mut m, "drive.target", target.clone());
            look(&mut m, 3);
            assert_eq!(get(&m, "time.obstacle_at"), "target".into(), "{drawn}");
        }
        let mut m = opened(BURST);
        look(&mut m, 3);
        m.setup.cfg.law = Law::Focus {
            at: [0.03, 0.0, 0.08],
        };
        look(&mut m, 3);
        let left = Value::from(vec![0.0, 0.1]);
        assert_eq!(get(&m, "time.obstacle_at"), left);
        set(&mut m, "time.cycles", 3.0);
        look(&mut m, 3);
        assert_eq!(get(&m, "time.obstacle_at"), left);
        reopened(&m);
        // it was no choice: a new array starts over
        set(&mut m, "medium.name", "water");
        assert_eq!(get(&m, "time.obstacle_at"), "target".into());
        look(&mut m, 3);
        assert_eq!(get(&m, "time.obstacle_at"), "target".into());

        // aimed in another view: nothing was in the way
        let mut m = opened(BURST);
        look(&mut m, 3);
        set(&mut m, "view", "beam");
        look(&mut m, 3);
        m.setup.cfg.law = Law::Focus {
            at: [0.03, 0.0, 0.08],
        };
        look(&mut m, 3);
        set(&mut m, "view", "time-domain");
        look(&mut m, 3);
        assert_eq!(get(&m, "time.obstacle_at"), "target".into());
    }

    fn dab(of: &str) -> Value {
        let [x, z, r] = [0.0, 0.05, 0.004].map(Value::Float);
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
                look(m, 3);
            };
            let mut m = opened(BURST);
            set(&mut m, "time.obstacle_material", "co2");
            set(&mut m, "time.paint", paint(&["helium", "rigid", "none"]));
            look(&mut m, 3);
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
        assert!(look(&mut m, 3).contains(want), "on the panel too");
        set(&mut m, "time.cycles", 3.0);
        assert_eq!(m.news(), None);
        set(&mut m, "medium.name", "air");
        assert_eq!(m.news(), None, "nothing to lose");
        assert!(!look(&mut m, 3).contains(want));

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
        let mut m = opened(BURST);
        assert_eq!(row(&mut m, "Blind to"), "–", "nothing sent yet");
        // long after the four cycles, before the next shot
        m.setup.clock.t = 1.5;
        look(&mut m, 60);
        let far = row(&mut m, "Blind to");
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

    /// Methods the array cannot do, and an angle that does not count.
    #[test]
    fn the_image_says_what_it_really_is() {
        let mut m = opened(2);
        set(&mut m, "view", "imaging");
        assert_eq!(row(&mut m, "Method"), "sector");
        set(&mut m, "imaging.method", "x-y-slice");
        let said = row(&mut m, "Method");
        assert!(said.starts_with("sector") && said.contains("2-D"), "{said}");
        let on_panel = look(&mut m, 3);
        assert!(on_panel.contains("needs a 2-D array"), "{on_panel}");

        let mut m = opened(5);
        set(&mut m, "view", "imaging");
        set(&mut m, "imaging.method", "total-focus");
        let said = row(&mut m, "Method");
        assert!(said.starts_with("sector") && said.contains("128"), "{said}");
        let on_panel = look(&mut m, 3);
        assert!(on_panel.contains("128 elements"), "{on_panel}");

        let mut m = opened(16);
        set(&mut m, "imaging.half_angle_deg", 20.0);
        let said = row(&mut m, "View angle");
        assert!(said.contains("34") && said.contains("scan"), "{said}");
        let on_panel = look(&mut m, 3);
        assert!(on_panel.contains("follows the scan"), "{on_panel}");
        // a method that fell back follows the scan like the one it became
        set(&mut m, "imaging.method", "x-y-slice");
        let said = row(&mut m, "View angle");
        assert!(said.contains("34") && said.contains("scan"), "{said}");
    }

    /// All that is on show is in the file.
    #[test]
    fn paint_stops_where_a_file_does() {
        let count = |m: &UltrasoundModule| get(m, "time.paint").as_array().unwrap().len();
        let mut m = opened(BURST);
        set(&mut m, "time.mouse", "draw");
        set(&mut m, "time.paint", vec![dab("rigid"); 4998]);
        let (from, to) = (pos2(600.0, 500.0), pos2(700.0, 520.0));
        let said = drag(&mut m, from, to);
        assert!(said.contains("5000 dabs"), "{said}");
        assert!((4998..=5000).contains(&count(&m)), "{}", count(&m));
        let other = reopened(&m);
        assert_eq!(count(&other), count(&m));

        let mut m = opened(BURST);
        set(&mut m, "time.mouse", "draw");
        let said = drag(&mut m, from, to);
        assert!(count(&m) > 2 && !said.contains("5000 dabs"));
    }

    #[test]
    fn scatterers_stop_where_a_file_does() {
        let count = |m: &UltrasoundModule| get(m, "imaging.points").as_array().unwrap().len();
        let mut m = opened(2);
        set(&mut m, "view", "imaging");
        set(&mut m, "imaging.scene", "custom");
        let mut spots = (1..23).map(|i| pos2(560.0, 100.0 * i as f32));
        let spot = spots.find(|p| {
            drag(&mut m, *p, *p);
            count(&m) > 0
        });
        let spot = spot.expect("the image takes clicks");
        let point = |i: usize| vec![0.0, 1e-3 + 1e-6 * i as f64, 0.0, i as f64];
        let list: Vec<_> = (0..1999).map(point).collect();
        let mut t = m.state().unwrap();
        at(&mut t, "imaging")
            .as_table_mut()
            .unwrap()
            .insert("points".into(), list.into());
        m.set_state(t).unwrap();
        for x in [0.0, 40.0] {
            let spot = spot + vec2(x, 0.0);
            let said = drag(&mut m, spot, spot);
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
    }
}
