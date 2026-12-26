//! One feature of the app, one tab.

use rf_core::{Medium, C64};
use toml::{Table, Value};

use crate::tree;

/// A message from one tool to another.
#[derive(Clone, Debug)]
pub enum Request {
    /// Plot a load on the Smith chart.
    SmithLoad {
        z0: f64,
        /// Infinite if open.
        z_load: C64,
        /// Distance to mark, toward the generator.
        toward_gen: f64,
        /// What a wave loses over that distance, one way.
        loss_db: f64,
        /// Its wavelength, for lengths in metres.
        line: Medium,
    },
    /// Antennas tab configuration; broadcast.
    AntennaConfig {
        antenna: rf_core::Antenna,
        freq_hz: f64,
    },
    /// Switch to the tab with this title.
    ShowTab(&'static str),
    /// Run a console command.
    Run(String),
}

impl Request {
    /// Goes to every tab, focus unchanged.
    pub fn is_broadcast(&self) -> bool {
        matches!(self, Request::AntennaConfig { .. })
    }
}

/// Each tool of the lab implements this.
pub trait Module {
    /// Tab title.
    fn title(&self) -> &'static str;

    /// One lowercase word for commands and project files, such as `line`.
    fn name(&self) -> &'static str;

    /// Titles of the examples, in menu order.
    fn examples(&self) -> Vec<&'static str>;

    /// Load an example, as its menu does; false if there is none.
    fn open_example(&mut self, i: usize) -> bool;

    /// Every setting of the tab, for project files and `get`.
    ///
    /// Results that can be worked out again are not in it.
    fn state(&self) -> Result<toml::Table, String>;

    /// Take settings back.
    ///
    /// Settings left out get their default. Nothing changes on an error.
    /// Values a slider could not reach are errors that say the range.
    ///
    /// `by_hand`: `state` is what [`Module::state`] gave with one setting
    /// changed by somebody. Others may follow, as they do on the panels.
    fn take(&mut self, state: toml::Table, by_hand: bool) -> Result<(), String>;

    /// Take the settings of a file, each as it is.
    fn set_state(&mut self, state: toml::Table) -> Result<(), String> {
        self.take(state, false)
    }

    /// Take the settings after `set` changed one of them.
    fn change(&mut self, state: toml::Table) -> Result<(), String> {
        self.take(state, true)
    }

    /// When `setting`, such as `clock.speed`, counts, if it has no effect now.
    ///
    /// For those that are kept and may be set all the same.
    fn rests(&self, _setting: &str) -> Option<String> {
        None
    }

    /// What the last `set_state` led to that was not asked for, once.
    fn news(&mut self) -> Option<String> {
        None
    }

    /// Drop what this version has no name for, before `set_state`.
    ///
    /// Returns the rest and the names of what went, such as `clock.speed`.
    fn known(&self, state: toml::Table) -> (toml::Table, Vec<String>);

    /// The animation, if it has one.
    fn clock(&mut self) -> Option<&mut lab_ui::Clock>;

    /// Draw panels and content into `ui`.
    fn ui(&mut self, ui: &mut egui::Ui, out: &mut Vec<Request>);

    /// Announce what other tabs follow, if it changed.
    ///
    /// At startup, and after `set_state` or `open_example`.
    fn start(&mut self, _out: &mut Vec<Request>) {}

    /// The numbers of the readout panel: name and value with unit.
    fn report(&mut self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// What to say about the example it started from; empty if none.
    fn caption(&mut self) -> String {
        String::new()
    }

    /// The Acoustics tab, for the commands that are its own.
    fn acoustics(&mut self) -> Option<&mut acoustics::Lab> {
        None
    }

    /// Take a request; true if handled.
    fn accept(&mut self, _req: &Request) -> bool {
        false
    }
}

/// Keeps the text about an example from claiming old numbers.
///
/// The text holds while loading the example again would change nothing but
/// the view and what is not in use, whether the settings were made here or
/// come from a file.
#[derive(Default)]
pub struct Caption {
    seen: Option<(usize, Table)>,
    holds: bool,
}

impl Caption {
    /// `about` for the settings `now` of a tab like `M`, if it holds.
    ///
    /// `examples`: title and text of each. `view` names what the texts are
    /// not about, such as `clock` or `scan.pass_seconds`.
    pub fn text<M: Module + Default>(
        &mut self,
        now: Table,
        about: &str,
        examples: impl Iterator<Item = (&'static str, &'static str)>,
        view: &[&str],
    ) -> String {
        let example = examples.enumerate().find(|(_, e)| e.1 == about);
        let Some((i, (title, _))) = example else {
            return String::new();
        };
        let seen = Some((i, without(now, view)));
        // most frames change nothing
        if self.seen != seen {
            self.holds = seen
                .as_ref()
                .is_some_and(|(_, now)| as_opened::<M>(i, now, view));
            self.seen = seen;
        }
        if self.holds {
            about.into()
        } else {
            format!("Started from the example “{title}”, changed since.")
        }
    }
}

/// Example `i` loaded over `now` changes nothing that is in use.
fn as_opened<M: Module + Default>(i: usize, now: &Table, view: &[&str]) -> bool {
    let (mut again, mut copy) = (M::default(), M::default());
    if again.set_state(now.clone()).is_err() || copy.set_state(now.clone()).is_err() {
        return false;
    }
    again.open_example(i);
    let Ok(again) = again.state() else {
        return false;
    };
    let off = tree::changes(now, &without(again, view));
    off.iter().all(|c| copy.rests(&c.path).is_some())
}

fn without(mut t: Table, names: &[&str]) -> Table {
    for name in names {
        match name.split_once('.') {
            None => {
                t.remove(*name);
            }
            Some((group, key)) => {
                if let Some(Value::Table(t)) = t.get_mut(group) {
                    t.remove(key);
                }
            }
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui::{pos2, vec2, Color32, ColorImage, RawInput, Rect, ViewportId};

    use super::*;
    use crate::acoustics_module::AcousticsModule;
    use crate::antenna_module::AntennaModule;
    use crate::app::{StartOptions, WavelabApp};
    use crate::field3d_module::FieldModule;
    use crate::line_module::LineModule;
    use crate::media_module::MediaModule;
    use crate::raster::{self, Textures};
    use crate::smith_module::SmithModule;
    use crate::ultrasound_module::UltrasoundModule;

    const TABS: usize = 7;

    fn tab(i: usize) -> Box<dyn Module> {
        let start = StartOptions::default();
        match i {
            0 => Box::new(SmithModule::new(&start)),
            1 => Box::new(MediaModule::new(&start)),
            2 => Box::new(LineModule::new(&start)),
            3 => Box::new(AntennaModule::new(&start)),
            4 => Box::new(FieldModule::new(&start)),
            5 => Box::new(UltrasoundModule::new(&start)),
            _ => Box::new(AcousticsModule::new(&start)),
        }
    }

    /// A tab on a screen of its own.
    struct Screen {
        ctx: egui::Context,
        textures: Textures,
        frame: u32,
        size: [f32; 2],
        /// For the next frame.
        events: Vec<egui::Event>,
    }

    impl Screen {
        fn new(size: [f32; 2]) -> Self {
            Self {
                ctx: egui::Context::default(),
                textures: Textures::default(),
                frame: 0,
                size,
                events: Vec::new(),
            }
        }

        /// Press at `from`, let go at `to`.
        fn drag(&mut self, m: &mut dyn Module, from: egui::Pos2, to: egui::Pos2) {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [
                egui::Event::PointerMoved(from),
                button(from, true),
                egui::Event::PointerMoved(to),
                button(to, false),
                egui::Event::PointerGone,
            ] {
                self.events.push(event);
                self.draw(m, 1);
            }
        }

        /// The text is somewhere on the screen.
        fn says(&mut self, m: &mut dyn Module, text: &str) -> bool {
            let mut seen = Vec::new();
            for _ in 0..3 {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size.into())),
                    ..Default::default()
                };
                let mut out = self.ctx.run_ui(input, |ui| m.ui(ui, &mut Vec::new()));
                out.textures_delta.clear();
                seen.clear();
                out.shapes.iter().for_each(|s| texts(&s.shape, &mut seen));
            }
            seen.iter().any(|t| t == text)
        }

        /// So many frames; the last one's triangles.
        fn draw(&mut self, m: &mut dyn Module, frames: usize) -> Vec<egui::ClippedPrimitive> {
            let mut shapes = Vec::new();
            for _ in 0..frames {
                let mut input = RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size.into())),
                    time: Some(f64::from(self.frame) / 60.0),
                    events: std::mem::take(&mut self.events),
                    ..Default::default()
                };
                let root = input.viewports.entry(ViewportId::ROOT).or_default();
                root.native_pixels_per_point = Some(1.0);
                let mut out = self.ctx.run_ui(input, |ui| m.ui(ui, &mut Vec::new()));
                self.textures.apply(&mut out.textures_delta);
                shapes = std::mem::take(&mut out.shapes);
                self.frame += 1;
            }
            self.ctx.tessellate(shapes, 1.0)
        }

        fn picture(&mut self, m: &mut dyn Module, frames: usize) -> ColorImage {
            let prims = self.draw(m, frames);
            let size = self.size.map(|x| x as usize);
            raster::paint(
                &prims,
                &self.textures,
                size,
                1.0,
                1,
                Color32::BLACK,
                &std::sync::atomic::AtomicBool::default(),
            )
        }
    }

    fn through_text(state: Table) -> Table {
        let text = toml::to_string(&state).unwrap();
        text.parse().unwrap()
    }

    /// Every example, saved and loaded: same settings, same picture.
    #[test]
    fn examples_survive_a_file() {
        for i in 0..TABS {
            let mut used = tab(i);
            let n = used.examples().len();
            assert!(n > 4 && !used.open_example(n), "{}", used.name());
            for k in 0..n {
                let what = format!("{} example {k}", used.name());
                let mut a = tab(i);
                assert!(a.open_example(k), "{what}");
                let saved = a.state().unwrap();
                let mut b = tab(i);
                b.set_state(through_text(saved.clone())).expect(&what);
                assert_eq!(b.state().unwrap(), saved, "{what}");
                // over whatever was there before
                used.set_state(through_text(saved.clone())).expect(&what);
                assert_eq!(used.state().unwrap(), saved, "{what} over another");
                assert_eq!(a.known(saved.clone()), (saved, Vec::new()), "{what}");

                let size = [1100.0, 700.0];
                let (mut one, mut two) = (Screen::new(size), Screen::new(size));
                let (pa, pb) = (one.picture(a.as_mut(), 5), two.picture(b.as_mut(), 5));
                let off = pa.pixels.iter().zip(&pb.pixels).filter(|(p, q)| p != q);
                assert_eq!(off.count(), 0, "{what} looks different");

                // drawing made some choices of its own
                let saved = a.state().unwrap();
                b = tab(i);
                b.set_state(through_text(saved.clone())).expect(&what);
                assert_eq!(b.state().unwrap(), saved, "{what} drawn");
            }
        }
    }

    /// Looking at a tab is no change to its project.
    #[test]
    fn drawing_changes_no_setting() {
        for i in 0..TABS {
            for k in 0..tab(i).examples().len() {
                let mut m = tab(i);
                m.open_example(k);
                let what = format!("{} example {k}", m.name());
                looked_at(m.as_mut(), &what);
            }
        }
    }

    /// Drawn with the panels open and every section unfolded, it stays the same.
    fn looked_at(m: &mut dyn Module, what: &str) {
        pause(m);
        for panel in ["controls_panel", "readout_panel"] {
            set(m, panel, true).unwrap();
        }
        let before = m.state().unwrap();
        let mut screen = Screen::new([1200.0, 900.0]);
        screen.ctx.memory_mut(|m| m.set_everything_is_visible(true));
        screen.draw(m, 3);
        m.report();
        assert_same(&m.state().unwrap(), &before, &format!("{what}, drawn"));
    }

    /// Points a hand can make: turned from the rim, seen through, very large.
    #[test]
    fn a_chosen_point_stays_what_it_is() {
        let mut m = SmithModule::default();
        for (from, turn) in [(1, 0.066), (1, 0.05), (1, 0.044), (0, 0.184), (1, 0.146)] {
            m.open_example(2);
            set(&mut m, "selected", from).unwrap();
            set(&mut m, "input.move_wl", turn).unwrap();
            press(&mut m, "Add as point");
            let what = format!("point {from} moved {turn}");
            assert_eq!(get(&m, "points").as_array().unwrap().len(), 4, "{what}");
            looked_at(&mut m, &what);
            // a place stays where it is
            assert_eq!(get(&m, "points")[3]["impedance"], "none".into(), "{what}");
            let place = pair(&get(&m, "points")[3]["gamma"]);
            set(&mut m, "z0", 75).unwrap();
            assert_eq!(pair(&get(&m, "points")[3]["gamma"]), place, "{what}");
        }
        let mut random = dice(3);
        for step in 0..150 {
            m.open_example(step % 2);
            let mut t = m.state().unwrap();
            let point = &mut t["points"][0];
            let x = |n: usize| (n as f64 / 500.0 - 1.0) * 10f64.powi(n as i32 % 13);
            match step % 3 {
                0 => point["impedance"] = vec![x(random(1000)).abs(), x(random(1000))].into(),
                1 => {
                    point["impedance"] = "none".into();
                    let g = C64::from_polar(1.0, random(1000) as f64);
                    let g = g * [1.0, 1.0 - 1e-12, 0.5][random(3)];
                    point["gamma"] = vec![g.re.clamp(-1.0, 1.0), g.im.clamp(-1.0, 1.0)].into();
                }
                _ => {}
            }
            let colour = format!("#{:06x}{:02x}", random(0x1_00_00_00), random(256));
            point["colour"] = colour.clone().into();
            m.set_state(t).unwrap();
            looked_at(&mut m, &format!("step {step}, {colour}"));
        }
    }

    /// Names of every setting in a table, with dots.
    fn leaves(t: &Table, path: &str, out: &mut Vec<String>) {
        for (key, value) in t {
            let path = format!("{path}{key}");
            match value {
                Value::Table(t) => leaves(t, &format!("{path}."), out),
                _ => out.push(path),
            }
        }
    }

    fn at<'a>(t: &'a mut Table, path: &str) -> &'a mut Value {
        match path.split_once('.') {
            Some((group, rest)) => at(t[group].as_table_mut().unwrap(), rest),
            None => &mut t[path],
        }
    }

    fn odd_values() -> Vec<Value> {
        let mut out: Vec<Value> = [0, -1, 1, 7, i64::MAX, i64::MIN].map(Value::Integer).into();
        let inf = f64::INFINITY;
        for x in [
            0.5,
            -0.5,
            1e-300,
            1e300,
            -1e300,
            1e9,
            1e-9,
            inf,
            -inf,
            f64::NAN,
        ] {
            out.push(Value::Float(x));
        }
        for text in ["", "none", "auto", "all", "#", "é", &"long ".repeat(5000)] {
            out.push(Value::String(text.into()));
        }
        out.push(Value::Boolean(true));
        out.push(Value::Boolean(false));
        for list in [vec![], vec![0.0; 2], vec![0.0; 3], vec![1e300; 3]] {
            out.push(Value::Array(list.into_iter().map(Value::Float).collect()));
        }
        out.push(Value::Array(vec![Value::Float(0.5); 200_000]));
        let row = Value::Array(vec![Value::Float(0.01); 4]);
        out.push(Value::Array(vec![row; 100_000]));
        out.push(Value::Array(vec![Value::Table(Table::new()); 100_000]));
        out.push(Value::Array(vec![Value::Table(Table::new()); 3]));
        out.push(Value::Table(Table::new()));
        out
    }

    /// Draws, reports, and checks that the state can be read back.
    fn use_it(m: &mut dyn Module, screen: &mut Screen, what: &str) {
        let start = Instant::now();
        let saved = m.state().unwrap();
        tab_like(m).set_state(through_text(saved)).expect(what);
        for clipped in screen.draw(m, 2) {
            if let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive {
                let fine = |v: &egui::epaint::Vertex| v.pos.x.is_finite() && v.pos.y.is_finite();
                assert!(mesh.vertices.iter().all(fine), "{what}: nowhere to draw");
            }
        }
        for (name, value) in m.report() {
            assert!(!name.is_empty() && !value.is_empty(), "{what}: {name}");
        }
        let took = start.elapsed();
        assert!(took < Duration::from_secs(8), "{what} took {took:?}");
        if took > Duration::from_millis(1000) {
            println!("{what}: {took:?}");
        }
    }

    fn tab_like(m: &dyn Module) -> Box<dyn Module> {
        let all = (0..TABS).map(tab);
        all.into_iter().find(|t| t.name() == m.name()).unwrap()
    }

    #[test]
    fn odd_values_are_errors_or_harmless() {
        let odd = odd_values();
        for i in 0..TABS {
            let mut m = tab(i);
            let mut screen = Screen::new([900.0, 600.0]);
            let mut seen = Vec::new();
            for k in 0..m.examples().len() {
                m.open_example(k);
                let base = m.state().unwrap();
                let mut paths = Vec::new();
                leaves(&base, "", &mut paths);
                for path in paths {
                    if seen.contains(&path) {
                        continue;
                    }
                    seen.push(path.clone());
                    let mut good = 0;
                    for value in &odd {
                        let mut t = base.clone();
                        *at(&mut t, &path) = value.clone();
                        let text = format!("{value}");
                        let text: String = text.chars().take(60).collect();
                        let what = format!("{}.{path} = {text}", m.name());
                        let before = m.state().unwrap();
                        match m.change(t) {
                            Err(e) => {
                                assert!(e.len() < 1500, "{what}: {e}");
                                let full = format!("{}.{path}", m.name());
                                assert!(e.contains(&full), "{what}: {e}");
                                assert_eq!(m.state().unwrap(), before, "{what}");
                            }
                            Ok(()) => {
                                good += 1;
                                use_it(m.as_mut(), &mut screen, &what);
                                m.set_state(base.clone()).expect(&what);
                                // drawing may have settled a few things
                                screen.draw(m.as_mut(), 1);
                            }
                        }
                    }
                    assert!(good < odd.len() / 2, "{path} takes nearly anything");
                }
            }
            println!("{}: {} settings", m.name(), seen.len());
        }
    }

    /// Values an error message says are allowed: ends, words, lists.
    fn allowed(message: &str) -> Vec<Value> {
        let Some((_, rest)) = message.split_once(" must be ") else {
            return Vec::new();
        };
        let rest = rest.rsplit_once("; got").map_or(rest, |r| r.0);
        let mut out = Vec::new();
        if let Some((_, words)) = rest.split_once("one of ") {
            let words = words.split(", ");
            out.extend(words.map(|w| w.parse().map_or(Value::String(w.into()), Value::Integer)));
        }
        if rest.starts_with("true") {
            out.extend([Value::Boolean(true), Value::Boolean(false)]);
        }
        if let Some((_, range)) = rest.split_once("between ") {
            let mut words = range.split_whitespace();
            let mut next = || words.next().and_then(|w| w.parse::<f64>().ok());
            let (lo, _, hi) = (next().unwrap(), next(), next().unwrap());
            let mut ends = vec![lo, hi, 0.5 * (lo + hi), 0.3 * lo + 0.7 * hi];
            if lo > 0.0 {
                ends.push((lo * hi).sqrt());
            }
            let whole = rest.contains("whole");
            let ends = ends.into_iter().map(|x| match whole {
                true => Value::Integer(x as i64),
                false => Value::Float(x),
            });
            match rest.split_once("list of ") {
                None => out.extend(ends),
                Some((_, n)) => {
                    let n = n.trim_end_matches(|c: char| !c.is_numeric());
                    let n = n.split([' ', ',']).next().and_then(|n| n.parse().ok());
                    let n: usize = n.unwrap_or(3).min(3);
                    let ends: Vec<Value> = ends.collect();
                    out.extend(ends.iter().map(|x| Value::Array(vec![x.clone(); n])));
                    let mixed = ends.iter().cycle().skip(1).step_by(2).take(n);
                    out.push(Value::Array(mixed.cloned().collect()));
                }
            }
        }
        if let Some(word) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) {
            out.push(Value::String(word.into()));
        }
        out
    }

    /// Press the button with this text; what the tab asks for.
    fn press(m: &mut dyn Module, text: &str) -> Vec<Request> {
        let ctx = egui::Context::default();
        let mut find = None;
        let mut out = Vec::new();
        for step in 0..5 {
            let button = |pressed| egui::Event::PointerButton {
                pos: find.unwrap_or_default(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let events = match step {
                0 | 1 => vec![],
                2 => vec![egui::Event::PointerMoved(find.expect(text))],
                3 => vec![button(true)],
                _ => vec![button(false)],
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 880.0))),
                time: Some(f64::from(step) / 10.0),
                events,
                ..Default::default()
            };
            let mut frame = ctx.run_ui(input, |ui| m.ui(ui, &mut out));
            frame.textures_delta.clear();
            fn at(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Vec(v) => v.iter().find_map(|s| at(s, text)),
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.rect.center().to_vec2())
                    }
                    _ => None,
                }
            }
            find = frame
                .shapes
                .iter()
                .find_map(|s| at(&s.shape, text))
                .or(find);
        }
        out
    }

    fn row(m: &mut dyn Module, name: &str) -> String {
        let rows = m.report();
        let row = rows.iter().find(|r| r.0 == name);
        row.unwrap_or_else(|| panic!("{name}: {rows:?}")).1.clone()
    }

    fn pair(v: &Value) -> C64 {
        let x = |i: usize| v[i].as_float().unwrap();
        C64::new(x(0), x(1))
    }

    /// A point on the rim, moved on and on, is still one that a file can hold.
    #[test]
    fn points_moved_along_the_rim_can_be_saved() {
        let mut m = SmithModule::default();
        for moves in [[0.066, 0.184], [0.146, 0.354]] {
            m.open_example(2);
            set(&mut m, "selected", 1).unwrap();
            for turn in moves {
                set(&mut m, "input.move_wl", turn).unwrap();
                press(&mut m, "Add as point");
                reopened(&m, &format!("open end moved {turn}"));
            }
            let points = get(&m, "points");
            let last = pair(&points.as_array().unwrap().last().unwrap()["gamma"]);
            assert!((last.norm() - 1.0).abs() < 1e-12, "{last}");
        }
        // a file from before, with the rounding in it
        let old = "[[points]]\nname = 'A'\ngamma = [1.0000000000000002, 0.0]\n\
                   [construction]\nkind = 'ruler'\nfrom = [0.0, -1.0000000000000002]\nto = [0, 0]";
        let (rest, gone) = m.known(old.parse().unwrap());
        assert_eq!(gone, Vec::<String>::new());
        m.set_state(rest).unwrap();
        assert_eq!(pair(&get(&m, "points")[0]["gamma"]), C64::new(1.0, 0.0));
        assert!(set(&mut m, "construction.from", vec![1.001, 0.0]).is_err());
    }

    /// Whatever a tab writes it reads, and it stays the same.
    ///
    /// Many settings at once, often at the very ends of what they may be.
    #[test]
    fn what_is_saved_opens() {
        let rounds = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
        for i in 0..TABS {
            let mut random = dice(11 + i as u64);
            // least, most, and whether whole numbers only
            type Range = Option<(f64, f64, bool)>;
            let mut ranges: Vec<(String, Range)> = Vec::new();
            let mut done = 0;
            for round in 0..rounds.unwrap_or(120) {
                let mut m = tab(i);
                m.open_example(random(m.examples().len()));
                let mut what = format!("{} round {round}", m.name());
                for _ in 0..1 + random(12) {
                    let mut paths = Vec::new();
                    leaves(&m.state().unwrap(), "", &mut paths);
                    let path = paths.swap_remove(random(paths.len()));
                    if !ranges.iter().any(|r| r.0 == path) {
                        ranges.push((path.clone(), range_of(m.as_mut(), &path)));
                    }
                    let range = ranges.iter().find(|r| r.0 == path).unwrap().1;
                    let Some((lo, hi, whole)) = range else {
                        continue;
                    };
                    let inside = lo + (hi - lo) * random(1_000_003) as f64 / 1_000_003.0;
                    let x = match random(6) {
                        0 => lo,
                        1 => hi,
                        2 => lo.next_up(),
                        3 => hi.next_down(),
                        4 if lo > 0.0 => (lo.ln() + (hi / lo).ln() * inside / hi).exp(),
                        _ => inside,
                    };
                    let value = match whole {
                        true => Value::Integer(x.clamp(lo, hi).round() as i64),
                        false => Value::Float(x.clamp(lo, hi)),
                    };
                    let said = format!("\n  {path} = {value}");
                    if set(m.as_mut(), &path, value).is_ok() {
                        what += &said;
                        done += 1;
                    }
                }
                reopened(m.as_ref(), &what);
            }
            println!("{}: {done} set", tab(i).name());
        }
    }

    fn dice(mut seed: u64) -> impl FnMut(usize) -> usize {
        move |n| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % n
        }
    }

    /// One setting apart from a fresh tab is no hand: all else stays as saved.
    #[test]
    fn a_file_is_taken_word_for_word() {
        for (i, path, value) in [
            (4, "box_half_wl", Value::from(2.0)),
            (4, "camera.distance_wl", 18.4.into()),
            (5, "array.elements", 9.into()),
            (5, "time.obstacle", "layer".into()),
            (5, "time.obstacle_material", "rigid".into()),
        ] {
            let mut m = tab(i);
            let mut t = m.state().unwrap();
            // a new default may have no such setting
            if tree::at(&t, path).is_none() {
                continue;
            }
            *at(&mut t, path) = value;
            m.set_state(through_text(t.clone())).unwrap();
            assert_same(&m.state().unwrap(), &t, &format!("{path} from a file"));
        }
        // the same by hand moves the camera with the box
        let mut m = tab(4);
        let far = |m: &dyn Module| get(m, "camera.distance_wl").as_float().unwrap();
        let before = far(m.as_ref());
        set(m.as_mut(), "box_half_wl", 2.0).unwrap();
        assert!(far(m.as_ref()) < 0.9 * before);
        // a place typed is a place; from a file the load stands
        let mut m = SmithModule::default();
        m.open_example(0);
        let mut t = m.state().unwrap();
        t["points"][0]["gamma"] = vec![0.5, 0.5].into();
        m.set_state(t.clone()).unwrap();
        assert_eq!(row(&mut m, "Z"), "100.0 + j50.00 Ω");
        m.change(t).unwrap();
        assert_eq!(get(&m, "points")[0]["impedance"], "none".into());
        // the lab knows which is which
        let mut lab = WavelabApp::blank();
        let mut t = lab.tab(4).state().unwrap();
        t["box_half_wl"] = 2.0.into();
        let all = Table::from_iter([("field".to_owned(), Value::Table(t.clone()))]);
        lab.take(all).unwrap();
        assert_eq!(far(lab.tab(4)), before);
        lab.reset(4).unwrap();
        lab.change(4, t).unwrap();
        assert!(far(lab.tab(4)) < 0.9 * before);
    }

    /// What was open before leaves no trace in an example.
    #[test]
    fn an_example_is_the_same_whatever_was_open() {
        // the choice of whoever watches
        let kept: [&[&str]; 4] = [
            &["frequency", "velocity_factor", "lengths_in_metres"],
            &["view", "clock.speed", "clock.playing"],
            &[
                "clock.speed",
                "clock.playing",
                "transient_clock.speed",
                "transient_clock.playing",
            ],
            &[
                "view",
                "yaw_deg",
                "pitch_deg",
                "clock.speed",
                "clock.playing",
            ],
        ];
        for (i, kept) in kept.into_iter().enumerate() {
            let mut random = dice(5);
            let plain = |m: &dyn Module| {
                let t = without(m.state().unwrap(), kept);
                without(t, &["controls_panel", "readout_panel"])
            };
            let n = tab(i).examples().len();
            let fresh = |k: usize| {
                let mut m = tab(i);
                m.open_example(k);
                plain(m.as_ref())
            };
            let mut used = tab(i);
            for k in (0..n).chain(0..n) {
                for _ in 0..25 {
                    let t = used.state().unwrap();
                    let mut paths = Vec::new();
                    leaves(&t, "", &mut paths);
                    let path = paths.swap_remove(random(paths.len()));
                    let mut bad = t.clone();
                    *at(&mut bad, &path) = Value::Table(Table::new());
                    let list = used
                        .set_state(bad)
                        .map_or_else(|e| allowed(&e), |()| vec![]);
                    if !list.is_empty() {
                        // some do not go together
                        let _ = set(used.as_mut(), &path, list[random(list.len())].clone());
                    }
                }
                let before = used.state().unwrap();
                used.open_example(k);
                let what = format!("{} example {k} opened over\n{before}", used.name());
                assert_same(&plain(used.as_ref()), &fresh(k), &what);
                for name in kept.iter().filter(|n| !n.ends_with("playing")) {
                    let of = |t: &Table| tree::at(t, name).cloned();
                    let mut want = of(&before);
                    // a J-pole opens on its match, which no other antenna has
                    let j_pole = used.examples()[k].starts_with("J-pole");
                    if *name == "view" && (j_pole || want == Some("match".into())) {
                        want = Some(if j_pole { "match" } else { "cuts" }.into());
                    }
                    assert_eq!(of(&used.state().unwrap()), want, "{name}: {what}");
                }
            }
        }
    }

    /// 6 dB in the text and 3 dB on the line do not go together.
    #[test]
    fn texts_about_values_go_when_they_change() {
        for (i, example, path, value) in [
            (2, 5, "loss_db", Value::from(3.0)),
            (2, 0, "load_r", 80.0.into()),
            (2, 6, "transient_generator_r", 30.0.into()),
            (1, 8, "show.reference", false.into()),
            (1, 9, "medium_1.eps_r", 2.0.into()),
            (3, 10, "taper", "binomial".into()),
            (3, 4, "frequency", 140e6.into()),
        ] {
            let mut m = tab(i);
            m.open_example(example);
            let about = m.caption();
            set(m.as_mut(), path, value).unwrap();
            let said = m.caption();
            assert!(said.ends_with("changed since."), "{path}: {said}");
            let mut screen = Screen::new([1100.0, 700.0]);
            assert!(screen.says(m.as_mut(), &said), "{path}");
            assert!(!screen.says(m.as_mut(), &about), "{path}: {about}");
        }
        // what is not in use changes nothing the text is about
        for (i, example, path, value) in [
            (2, 5, "load_r", Value::from(80.0)),
            (2, 0, "transient_load_r", 7.0.into()),
            (1, 0, "medium_1.eps_r", 2.0.into()),
            (3, 0, "spacing_wl", 0.7.into()),
            (3, 0, "frequency", 140e6.into()),
            (3, 4, "view", "3-d".into()),
        ] {
            let mut m = tab(i);
            m.open_example(example);
            let about = m.caption();
            set(m.as_mut(), path, value).unwrap();
            assert_eq!(m.caption(), about, "{path}");
        }
    }

    /// A setting without effect says when it has one, and only then.
    #[test]
    fn settings_without_effect_say_so() {
        let mut lab = WavelabApp::blank();
        let mut remark = |tab: usize, example: usize, name: &str| {
            lab.open_example(tab, example);
            lab.remark(name)
        };
        let said = "Kept, but not in use now: line.load_r counts with mode = sinusoidal.";
        assert_eq!(remark(2, 6, "line.load_r").as_deref(), Some(said));
        assert_eq!(remark(2, 0, "line.load_r"), None);
        for (tab, example, name, when) in [
            (2, 2, "line.load_r", "load = custom"),
            (2, 6, "line.show.envelope", "mode = sinusoidal"),
            (2, 0, "line.transient_clock.speed", "mode = transient"),
            (2, 7, "line.transient_load_r", "transient_load_open = false"),
            (
                2,
                0,
                "line.pulse_width_delays",
                "mode = transient and pulse = true",
            ),
            (1, 0, "media.medium_1.eps_r", "scene = two-media"),
            (1, 0, "media.pulse_cycles", "signal = pulse"),
            (1, 0, "media.window_wl", "fit_window = false"),
            (1, 9, "media.view", "scene = one-medium"),
            (3, 0, "antenna.length_wl", "element = dipole"),
            (3, 1, "antenna.j_pole.tap_wl", "element = j-pole"),
            (3, 4, "antenna.show.sketch", "view = cuts, 3-d or wave"),
            (3, 0, "antenna.steer_deg", "elements above 1"),
            (3, 0, "antenna.floor_db", "scale = db"),
            (3, 0, "antenna.clock.speed", "view = wave"),
            (0, 0, "smith.frequency", "lengths_in_metres = true"),
        ] {
            let said = format!("Kept, but not in use now: {name} counts with {when}.");
            assert_eq!(remark(tab, example, name), Some(said));
        }
        for name in [
            "line.z0",
            "line.nothing",
            "look.theme",
            "line",
            "smith.points.0.gamma",
        ] {
            assert_eq!(remark(2, 6, name), None, "{name}");
        }
    }

    /// The remarks are true: nothing drawn or reported follows a setting at rest.
    #[test]
    fn a_setting_at_rest_changes_nothing() {
        let mut lively: Vec<String> = Vec::new();
        let mut met: Vec<String> = Vec::new();
        for i in 1..4 {
            // examples and the modes no example has
            let modes: &[(usize, &[(&str, &str)])] = match i {
                1 => &[(2, &[]), (2, &[("view", "3-d")]), (8, &[]), (9, &[])],
                2 => &[(0, &[]), (2, &[]), (6, &[]), (7, &[]), (8, &[])],
                _ => &[
                    (0, &[]),
                    (1, &[("view", "3-d")]),
                    (4, &[]),
                    (11, &[("scale", "db")]),
                    (11, &[("view", "wave")]),
                    (14, &[("view", "wave")]),
                ],
            };
            for (example, words) in modes {
                let mut m = tab(i);
                m.open_example(*example);
                for (path, word) in *words {
                    set(m.as_mut(), path, *word).unwrap();
                }
                pause(m.as_mut());
                let base = m.state().unwrap();
                let look = |m: &mut dyn Module| {
                    // its own time and wait: the same number of frames
                    let shapes = Screen::new([1200.0, 900.0]).draw(m, 3);
                    let mut out = Vec::new();
                    for p in shapes {
                        if let egui::epaint::Primitive::Mesh(mesh) = p.primitive {
                            out.extend(mesh.vertices.iter().map(|v| (v.pos, v.uv, v.color)));
                        }
                    }
                    (out, m.report())
                };
                let first = look(m.as_mut());
                let mut paths = Vec::new();
                leaves(&base, "", &mut paths);
                for path in paths {
                    let name = format!("{}.{path}", m.name());
                    if !met.contains(&name) {
                        met.push(name.clone());
                    }
                    let rests = m.rests(&path);
                    if rests.is_none() && lively.contains(&name) {
                        continue;
                    }
                    m.set_state(base.clone()).unwrap();
                    let mut bad = base.clone();
                    *at(&mut bad, &path) = Value::Table(Table::new());
                    let list = m.set_state(bad).map_or_else(|e| allowed(&e), |()| vec![]);
                    let now = tree::at(&base, &path).cloned();
                    let Some(other) = list.into_iter().rev().find(|v| Some(v) != now.as_ref())
                    else {
                        continue;
                    };
                    set(m.as_mut(), &path, other.clone()).unwrap();
                    pause(m.as_mut());
                    let same = look(m.as_mut()) == first;
                    let what = format!("{name} = {other}, example {example} {words:?}");
                    match rests {
                        Some(when) => assert!(same, "{what} counts without {when}"),
                        None if !same => lively.push(name),
                        None => {}
                    }
                    m.set_state(base.clone()).unwrap();
                }
            }
        }
        met.retain(|name| !lively.contains(name));
        // the last σ waits for a click, a clock that is held for the next frame
        let known = ["last_conductivity", "clock.", "_panel"];
        met.retain(|n| !known.iter().any(|k| n.contains(k)));
        assert_eq!(met, Vec::<String>::new(), "never seen to have an effect");
    }

    /// The Smith chart shows the probe where the line tab says it is.
    #[test]
    fn the_smith_chart_gets_the_loss_of_the_line() {
        let cases = [
            (0, 50.0, 0.0, 0.6),
            (0, 50.0, 3.0, 0.25),
            (1, 50.0, 3.0, 0.3),
            (2, 50.0, 0.0, 0.62),
            (3, 75.0, 12.0, 0.0),
            (4, 100.0, 0.5, 1.0),
            (5, 60.0, 3.0, 0.62),
        ];
        for (example, z0, loss, probe) in cases {
            let what = format!("example {example}, {loss} dB, probe {probe}");
            let mut line = LineModule::new(&StartOptions::default());
            line.open_example(example);
            set(&mut line, "z0", z0).unwrap();
            set(&mut line, "loss_db", loss).unwrap();
            set(&mut line, "probe", probe).unwrap();
            let asked = press(&mut line, "Show on Smith chart");
            assert_eq!(asked.len(), 1, "{what}");
            let mut smith = SmithModule::default();
            assert!(smith.accept(&asked[0]), "{what}");

            // λ in metres is that of the line
            for name in ["frequency", "velocity_factor"] {
                assert_eq!(get(&smith, name), get(&line, name), "{what}");
            }

            let gamma = row(&mut line, "At the probe, Γ(d)");
            assert!(row(&mut smith, "Γ").starts_with(&gamma), "{what}: {gamma}");
            let z = row(&mut line, "At the probe, Z = V/I").replace("∞  (open)", "∞ Ω");
            assert_eq!(row(&mut smith, "Z"), z, "{what}");

            // by hand: |Γ| falls by twice the loss, and turns by 720° a wavelength
            let long = get(&line, "length_wl").as_float().unwrap() * (1.0 - probe);
            let points = get(&smith, "points");
            let load = pair(&points[0]["gamma"]);
            let here = pair(&points.as_array().unwrap().last().unwrap()["gamma"]);
            let shrunk = load.norm() * 10f64.powf(-2.0 * loss * (1.0 - probe) / 20.0);
            assert!((here.norm() - shrunk).abs() < 1e-9, "{what}: {here}");
            let turned =
                here / C64::from_polar(shrunk, load.arg() - long * 2.0 * std::f64::consts::TAU);
            assert!(
                shrunk < 1e-9 || (turned - 1.0).norm() < 1e-9,
                "{what}: {turned}"
            );
            if probe < 1.0 {
                let note = points[1]["note"].as_str().unwrap();
                assert_eq!(note.contains("lossy"), loss > 0.0, "{what}: {note}");
            }

            // the way there is kept in a file
            let saved = smith.state().unwrap();
            let mut other = SmithModule::default();
            other.set_state(through_text(saved.clone())).unwrap();
            assert_eq!(other.state().unwrap(), saved, "{what}");
            Screen::new([900.0, 600.0]).draw(&mut other, 2);
        }
    }

    #[test]
    fn a_lossy_way_is_a_setting() {
        let mut m = SmithModule::default();
        m.open_example(1);
        let long = get(&m, "construction.distance_wl");
        assert_eq!(get(&m, "construction.loss_db"), 0.0.into());
        set(&mut m, "construction.loss_db", 1).unwrap();
        assert_eq!(get(&m, "construction.distance_wl"), long);
        // toward the load the wave would grow
        set(&mut m, "construction.distance_wl", -0.1).unwrap();
        let e = set(&mut m, "construction.loss_db", 1).unwrap_err();
        assert!(e.contains("distance_wl above 0"), "{e}");
    }

    /// 100 + j50 Ω stays 100 + j50 Ω; a place on the chart stays a place.
    #[test]
    fn loads_in_ohms_move_with_z0_and_places_stay() {
        let mut m = SmithModule::default();
        m.open_example(0);
        let z = "100.0 + j50.00 Ω";
        assert_eq!(row(&mut m, "Z"), z);
        set(&mut m, "z0", 75).unwrap();
        assert_eq!(row(&mut m, "Z"), z);
        assert_eq!(row(&mut m, "z"), "1.333 + j0.6667");
        // (100 + j50 − 75) / (100 + j50 + 75)
        let g = C64::new(25.0, 50.0) / C64::new(175.0, 50.0);
        assert!((pair(&get(&m, "points")[0]["gamma"]) - g).norm() < 1e-12);

        // from a file too
        let mut other = SmithModule::default();
        other.set_state(through_text(m.state().unwrap())).unwrap();
        assert_eq!(other.state().unwrap(), m.state().unwrap());
        set(&mut other, "z0", 50).unwrap();
        assert_eq!(row(&mut other, "Z"), z);
        assert_eq!(row(&mut other, "z"), "2.000 + j1.000");

        // put somewhere by hand, it is a place
        let mut t = other.state().unwrap();
        t["points"][0]["gamma"] = vec![0.0, 0.5].into();
        other.change(t).unwrap();
        assert_eq!(get(&other, "points")[0]["impedance"], "none".into());
        let before = row(&mut other, "z");
        set(&mut other, "z0", 75).unwrap();
        assert_eq!(row(&mut other, "z"), before);
        // and given in ohms again
        let mut t = other.state().unwrap();
        t["points"][0]["impedance"] = vec![75.0, 0.0].into();
        other.change(t).unwrap();
        assert_eq!(row(&mut other, "SWR"), "1.000");

        // files from before have places only
        let old = "z0 = 50\nselected = 1\n[[points]]\nname = 'L'\ngamma = [0.4, 0.2]";
        let mut m = SmithModule::default();
        m.set_state(old.parse().unwrap()).unwrap();
        assert_eq!(row(&mut m, "Point"), "L", "it counted from 1");
        set(&mut m, "z0", 75).unwrap();
        assert_eq!(row(&mut m, "z"), "2.000 + j1.000");
        // a load may come without its place
        let new = "z0 = 100\nselected = 0\n[[points]]\nimpedance = [50, 0]";
        m.set_state(new.parse().unwrap()).unwrap();
        assert_eq!(row(&mut m, "SWR"), "2.000");
        for bad in [vec![-1.0, 0.0], vec![1.0], vec![0.0, 1e13]] {
            let mut t = m.state().unwrap();
            t["points"][0]["impedance"] = bad.into();
            let e = m.set_state(t).unwrap_err();
            assert!(
                e.contains("smith.points.0.impedance must be") && e.contains("[R, X]"),
                "{e}"
            );
        }
    }

    /// What is drawn from a load goes where the load goes.
    #[test]
    fn constructions_follow_their_load() {
        for example in [1, 3, 4] {
            let mut m = SmithModule::default();
            m.open_example(example);
            for z0 in [75.0, 30.0, 200.0, 50.0] {
                set(&mut m, "z0", z0).unwrap();
                let points = get(&m, "points");
                let load = pair(&points[0]["gamma"]);
                let c = get(&m, "construction");
                if load.norm() < 1e-9 {
                    // matched: nothing left to do
                    assert_eq!(c["kind"], "none".into(), "example {example}");
                    m.open_example(example);
                    continue;
                }
                let start = c.get("from").or(c.get("load")).unwrap();
                assert!(
                    (pair(start) - load).norm() < 1e-9,
                    "example {example}, {z0}"
                );
                if example == 1 {
                    let end = pair(&points[1]["gamma"]);
                    assert!((end - rf_core::rotate(load, 0.2)).norm() < 1e-9, "{z0}");
                }
            }
        }
    }

    /// A list says 0 first: in names, in what points into it, in errors.
    #[test]
    fn lists_count_from_0() {
        let mut m = SmithModule::default();
        m.open_example(2);
        for (i, name) in ["short", "open", "matched"].into_iter().enumerate() {
            set(&mut m, "selected", i as i64).unwrap();
            assert_eq!(get(&m, "points")[i]["name"], name.into());
            assert_eq!(row(&mut m, "Point"), name);
        }
        let e = set(&mut m, "selected", 3).unwrap_err();
        assert_eq!(e, "smith.selected must be \"none\" or a point, 0 to 2");
        let mut none = SmithModule::default();
        let e = set(&mut none, "selected", 0).unwrap_err();
        assert_eq!(e, "smith.selected must be \"none\"; there are no points");
        // two solutions have names instead
        m.open_example(3);
        let first = get(&m, "construction.solution");
        assert_eq!(first, "first".into());
        set(&mut m, "construction.solution", "second").unwrap();
        let second = m.state().unwrap();
        set(&mut m, "construction.solution", 1).unwrap();
        assert_eq!(get(&m, "construction.solution"), first, "older files");
        set(&mut m, "construction.solution", 2).unwrap();
        assert_eq!(m.state().unwrap(), second, "older files");
        let e = set(&mut m, "construction.solution", 0).unwrap_err();
        assert!(e.contains("must be one of first, second; got 0"), "{e}");

        let mut m = UltrasoundModule::new(&StartOptions::default());
        m.open_example(17);
        set(&mut m, "time.receiver", 0).unwrap();
        set(&mut m, "time.receiver", 15).unwrap();
        let e = set(&mut m, "time.receiver", 16).unwrap_err();
        assert!(e.ends_with("must be \"all\" or a column, 0 to 15"), "{e}");
        let custom = "view = 'imaging'\n[imaging]\nscene = 'custom'\n\
                      points = [[0, 0.1, 0, 0], [0, 0.2, 0, 1]]";
        m.set_state(custom.parse().unwrap()).unwrap();
        set(&mut m, "imaging.chosen_point", 1).unwrap();
        let e = set(&mut m, "imaging.chosen_point", 2).unwrap_err();
        assert!(e.ends_with("must be a point, 0 to 1"), "{e}");
    }

    /// The ends of a range in a message can be typed.
    #[test]
    fn messages_offer_what_is_allowed() {
        let mut seen = Vec::new();
        for i in 0..TABS {
            let mut m = tab(i);
            for k in 0..m.examples().len() {
                m.open_example(k);
                let base = m.state().unwrap();
                let mut paths = Vec::new();
                leaves(&base, "", &mut paths);
                for path in paths {
                    let full = format!("{}.{path}", m.name());
                    let number = match at(&mut base.clone(), &path) {
                        Value::Float(_) => 1e13,
                        _ => continue,
                    };
                    if seen.contains(&full) {
                        continue;
                    }
                    seen.push(full.clone());
                    let mut t = base.clone();
                    *at(&mut t, &path) = Value::Float(number);
                    let Err(e) = m.set_state(t) else { continue };
                    let mut type_in = |value: &Value| {
                        let mut t = base.clone();
                        *at(&mut t, &path) = value.clone();
                        let done = m.set_state(t);
                        m.set_state(base.clone()).unwrap();
                        done
                    };
                    for value in allowed(&e) {
                        // some have a narrower limit for this set-up, and say so
                        let again = type_in(&value).err().map_or(vec![], |e| {
                            assert!(e.starts_with(&full), "{e}");
                            allowed(&e)
                        });
                        for value in again {
                            type_in(&value).unwrap_or_else(|e| panic!("{value}: {e}"));
                        }
                    }
                }
            }
        }
        assert!(seen.len() > 100, "{}", seen.len());
    }

    /// An example's text shows while the settings are its own.
    #[test]
    fn captions_claim_nothing_old() {
        for i in 1..TABS {
            let n = tab(i).examples().len();
            for k in 0..n {
                let mut m = tab(i);
                // over another, as from the menu
                m.open_example((k + 1) % n);
                let other = m.caption();
                m.open_example(k);
                let what = format!("{} example {k}", m.name());
                let about = m.caption();
                assert!(!about.contains("changed since"), "{what}: {about}");
                assert!(!about.is_empty() && about != other, "{what}");
                let mut screen = Screen::new([1100.0, 700.0]);
                screen.draw(m.as_mut(), 3);
                assert_eq!(m.caption(), about, "{what} drawn");

                // the view, the panels and the time are no part of it
                let first = m.state().unwrap();
                let mut looked = first.clone();
                looked["controls_panel"] = false.into();
                looked["clock"]["t"] = 3.5.into();
                for (key, value) in [("yaw_deg", 20.0), ("probe", 0.25)] {
                    if looked.get(key).is_some_and(Value::is_float) {
                        looked[key] = value.into();
                    }
                }
                if let Some(Value::Table(camera)) = looked.get_mut("camera") {
                    camera["yaw_deg"] = 20.0.into();
                }
                m.set_state(looked).unwrap();
                assert_eq!(m.caption(), about, "{what} looked at");

                // the first number of the set-up, a little larger
                let path = match i {
                    1 => "frequency",
                    2 if first["mode"].as_str() == Some("transient") => "transient_generator_r",
                    2 => "z0",
                    3 => "elements",
                    4 => "box_half_wl",
                    5 => "array.pitch",
                    _ => "frequency",
                };
                let mut changed = first.clone();
                let x = at(&mut changed, path);
                *x = match x.as_integer() {
                    Some(n) => Value::Integer(n + 1),
                    None => Value::Float(1.5 * x.as_float().unwrap() + 0.001),
                };
                m.set_state(changed.clone()).unwrap();
                let title = m.examples()[k];
                let said = m.caption();
                assert!(
                    said.contains(title) && said.contains("changed since"),
                    "{what}: {said}"
                );
                assert_eq!(m.state().unwrap()["started_from"].as_str(), Some(title));
                // the same from a file, and from the panels drawn
                let mut other = tab(i);
                other.set_state(through_text(changed)).unwrap();
                assert_eq!(other.caption(), said, "{what} from a file");
                other.set_state(through_text(first.clone())).unwrap();
                assert_eq!(other.caption(), about, "{what} set back");
            }
        }
        let mut m = tab(2);
        m.set_state(Table::new()).unwrap();
        assert_eq!(m.caption(), "", "from no example");
    }

    /// Settings no text cares about, to be read by eye.
    #[test]
    #[ignore = "report, run by hand"]
    fn settings_that_keep_a_caption() {
        for i in 1..TABS {
            let mut kept: Vec<(String, Vec<usize>)> = Vec::new();
            for k in 0..tab(i).examples().len() {
                let mut m = tab(i);
                m.open_example(k);
                let first = m.state().unwrap();
                let about = m.caption();
                let mut paths = Vec::new();
                leaves(&first, "", &mut paths);
                for path in paths {
                    let mut t = first.clone();
                    *at(&mut t, &path) = Value::Table(Table::new());
                    let list = m.set_state(t).map_or_else(|e| allowed(&e), |()| Vec::new());
                    for value in list {
                        let mut t = first.clone();
                        *at(&mut t, &path) = value.clone();
                        if t == first || m.set_state(t.clone()).is_err() || m.caption() != about {
                            continue;
                        }
                        match kept.iter_mut().find(|p| p.0 == path) {
                            Some(p) if p.1.last() == Some(&k) => {}
                            Some(p) => p.1.push(k),
                            None => kept.push((path.clone(), vec![k])),
                        }
                    }
                    m.set_state(first.clone()).unwrap();
                }
            }
            let name = tab(i).name();
            for (path, examples) in kept {
                println!("{name}.{path}: {examples:?}");
            }
        }
    }

    #[test]
    #[ignore = "timing report, run by hand"]
    fn caption_times() {
        for i in 1..TABS {
            let mut m = tab(i);
            let mut time = |other_examples: bool| {
                let mut spent = Duration::ZERO;
                for k in 0..200 {
                    if other_examples {
                        m.open_example(k % 5);
                    }
                    if let Some(clock) = m.clock() {
                        clock.t = k as f64;
                    }
                    let start = Instant::now();
                    std::hint::black_box(m.caption());
                    spent += start.elapsed();
                }
                spent / 200
            };
            let (same, changed) = (time(false), time(true));
            println!(
                "{}: {same:?} a frame, {changed:?} after a change",
                tab(i).name()
            );
        }
    }

    /// Random walks through everything the console can set.
    #[test]
    fn any_mix_of_settings_draws() {
        let mut seed = 7_u64;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % n
        };
        for i in 0..TABS {
            let mut m = tab(i);
            let mut screen = Screen::new([900.0, 600.0]);
            let mut pool: Vec<(String, Vec<Value>)> = Vec::new();
            let (mut done, mut refused) = (0, 0);
            let mut trail = Vec::new();
            for step in 0..600 {
                if step % 60 == 0 {
                    let k = random(m.examples().len());
                    m.open_example(k);
                    trail = vec![format!("{} example {k}", m.name())];
                }
                let mut t = m.state().unwrap();
                let mut paths = Vec::new();
                leaves(&t, "", &mut paths);
                let path = paths.swap_remove(random(paths.len()));
                if !pool.iter().any(|p| p.0 == path) {
                    let mut t = t.clone();
                    *at(&mut t, &path) = Value::Table(Table::new());
                    let list = m.set_state(t).map_or_else(|e| allowed(&e), |()| Vec::new());
                    pool.push((path.clone(), list));
                }
                let list = &pool.iter().find(|p| p.0 == path).unwrap().1;
                if list.is_empty() {
                    continue;
                }
                let value = list[random(list.len())].clone();
                let what = format!("{path} = {value}");
                *at(&mut t, &path) = value;
                if let Err(e) = m.change(t) {
                    assert!(e.contains(m.name()), "{what}: {e}");
                    refused += 1;
                    continue;
                }
                done += 1;
                trail.push(what);
                let what = trail.join("\n  ");
                // and a file of it opens as it was
                let now = m.state().unwrap();
                assert_eq!(m.known(now.clone()), (now.clone(), Vec::new()), "{what}");
                let mut other = tab(i);
                other.set_state(now.clone()).expect(&what);
                assert_eq!(other.state().unwrap(), now, "{what}");
                if step % 4 == 0 {
                    use_it(m.as_mut(), &mut screen, &what);
                } else {
                    screen.draw(m.as_mut(), 1);
                }
            }
            println!("{}: {done} set, {refused} refused", m.name());
            assert!(done > 4 * refused, "{}: {done}, {refused}", m.name());
        }
    }

    fn get(m: &dyn Module, path: &str) -> Value {
        at(&mut m.state().unwrap(), path).clone()
    }

    /// As the console does it: the whole state with one thing changed.
    fn set(m: &mut dyn Module, path: &str, value: impl Into<Value>) -> Result<(), String> {
        let mut t = m.state().unwrap();
        let (mut group, mut key) = (&mut t, path);
        while let Some((name, rest)) = key.split_once('.') {
            group = group[name].as_table_mut().unwrap();
            key = rest;
        }
        group.insert(key.into(), value.into());
        m.change(t)
    }

    /// What belongs together stays together, whichever was set last.
    #[test]
    fn a_j_pole_by_hand() {
        let mut m = AntennaModule::new(&StartOptions::default());
        let number = |m: &AntennaModule, name: &str| get(m, name).as_float().unwrap();
        set(&mut m, "view", "match").unwrap();
        assert_eq!(get(&m, "element"), "j-pole".into());
        set(&mut m, "element", "dipole").unwrap();
        assert_eq!(get(&m, "view"), "cuts".into());
        set(&mut m, "element", "j-pole").unwrap();
        assert_eq!(get(&m, "view"), "cuts".into());

        set(&mut m, "j_pole.wire_diameter", "50 mm").unwrap();
        assert!((number(&m, "j_pole.spacing") - 0.055).abs() < 1e-12);
        set(&mut m, "j_pole.spacing", 0.0088).unwrap();
        assert!((number(&m, "j_pole.wire_diameter") - 0.008).abs() < 1e-12);
        set(&mut m, "j_pole.tap_wl", 0.3).unwrap();
        assert_eq!(number(&m, "j_pole.section_wl"), 0.3);
        set(&mut m, "j_pole.section_wl", 0.2).unwrap();
        assert_eq!(number(&m, "j_pole.tap_wl"), 0.2);
        reopened(&m, "a J-pole by hand");

        let mut field = FieldModule::new(&StartOptions::default());
        set(&mut field, "linked", false).unwrap();
        let e = set(&mut field, "section_wl", 0.3).unwrap_err();
        assert_eq!(e, "field.section_wl only counts with element = j-pole");
        set(&mut field, "element", "j-pole").unwrap();
        for (name, value) in [("section_wl", 0.4), ("section_gap_wl", 0.5)] {
            set(&mut field, name, value).unwrap();
        }
        looked_at(&mut field, "a J-pole in the field tab");
        reopened(&field, "a J-pole in the field tab");

        // resting settings say what they wait for
        set(&mut m, "element", "dipole").unwrap();
        let why = m.rests("j_pole.tap_wl").unwrap();
        assert!(why.contains("j-pole"), "{why}");
    }

    /// The buttons: a tap for SWR 1, and the way there on the Smith chart.
    #[test]
    fn a_j_pole_is_matched_and_shown() {
        for (example, vf) in [(4, 1.0), (5, 1.0), (6, 0.8)] {
            let what = format!("example {example}, v/c {vf}");
            let mut m = AntennaModule::new(&StartOptions::default());
            m.open_example(example);
            set(&mut m, "j_pole.velocity_factor", vf).unwrap();
            press(&mut m, "Tap for a match");
            assert_eq!(row(&mut m, "J-pole, SWR"), "1.00", "{what}");
            assert!(row(&mut m, "J-pole, input impedance").starts_with("50.00 "));

            let asked = press(&mut m, "Show on Smith chart");
            let asked: Vec<_> = asked.iter().filter(|r| !r.is_broadcast()).collect();
            assert_eq!(asked.len(), 1, "{what}");
            let mut smith = SmithModule::default();
            assert!(smith.accept(asked[0]), "{what}");
            let z0 = get(&smith, "z0").as_float().unwrap();
            let points = get(&smith, "points");
            let here = pair(&points.as_array().unwrap().last().unwrap()["gamma"]);
            // seen upwards from the tap, the conductance is the feeder's
            let y = (1.0 - here) / (1.0 + here) / z0;
            assert!((y.re - 1.0 / 50.0).abs() < 1e-6, "{what}: {y}");
            // and the shorted piece takes away what is left
            let part = |name: &str| get(&m, name).as_float().unwrap();
            let wl = rf_core::C0 / part("frequency");
            let low = part("j_pole.tap_wl") * wl + 0.5 * part("j_pole.spacing");
            let t = std::f64::consts::TAU * low / (vf * wl);
            assert!((y.im - 1.0 / (z0 * t.tan())).abs() < 1e-6, "{what}: {y}");
        }
    }

    /// The tap goes where the mouse lets go, in the drawing and in the plot.
    #[test]
    fn a_tap_can_be_dragged() {
        let mut m = AntennaModule::new(&StartOptions::default());
        m.open_example(4);
        for panel in ["controls_panel", "readout_panel"] {
            set(&mut m, panel, false).unwrap();
        }
        let tap = |m: &AntennaModule| get(m, "j_pole.tap_wl").as_float().unwrap();
        let mut screen = Screen::new([1200.0, 900.0]);
        screen.draw(&mut m, 2);
        let before = tap(&m);
        screen.drag(&mut m, pos2(200.0, 800.0), pos2(200.0, 700.0));
        let high = tap(&m);
        assert!(high > 3.0 * before && high < 0.25, "{high}");
        screen.drag(&mut m, pos2(200.0, 700.0), pos2(200.0, 2000.0));
        assert_eq!(tap(&m), 0.001);
        // the upper part of the drawing is not for the tap
        screen.drag(&mut m, pos2(200.0, 200.0), pos2(200.0, 300.0));
        assert_eq!(tap(&m), 0.001);
        screen.drag(&mut m, pos2(800.0, 200.0), pos2(900.0, 200.0));
        assert!(tap(&m) > 0.005, "{}", tap(&m));
    }

    #[test]
    fn the_console_sets_one_thing() {
        let mut m = LineModule::new(&StartOptions::default());
        set(&mut m, "z0", 75).unwrap();
        assert_eq!(get(&m, "z0"), Value::Float(75.0));
        assert_eq!(
            set(&mut m, "z0", -5).unwrap_err(),
            "line.z0 must be between 1 and 1000 ohm; got -5"
        );
        assert_eq!(
            set(&mut m, "zo", 75).unwrap_err(),
            "line.zo is not a setting; did you mean line.z0?"
        );
        assert_eq!(get(&m, "z0"), Value::Float(75.0), "nothing changed");
        assert_eq!(m.clock().unwrap().speed, 0.35);
        set(&mut m, "mode", "transient").unwrap();
        assert_eq!(m.clock().unwrap().speed, 0.6, "the clock on show");
        m.set_state(Table::new()).unwrap();
        assert_eq!(get(&m, "z0"), Value::Float(50.0), "left out: the default");
    }

    #[test]
    fn a_newer_file_loads_without_what_is_new() {
        let m = LineModule::new(&StartOptions::default());
        let mut t = m.state().unwrap();
        t.insert("skin_depth".into(), Value::Float(1.0));
        t["clock"]
            .as_table_mut()
            .unwrap()
            .insert("tempo".into(), Value::Integer(3));
        t.insert("started_from".into(), "An example of later".into());
        let (rest, gone) = m.known(t);
        assert_eq!(gone, ["clock.tempo", "skin_depth", "started_from"]);
        LineModule::default().set_state(rest).unwrap();
    }

    #[test]
    fn a_tab_without_an_example_is_known_too() {
        for i in 0..TABS {
            let mut m = tab(i);
            m.set_state(Table::new()).unwrap();
            let t = m.state().unwrap();
            assert_eq!(m.known(t.clone()), (t, Vec::new()), "{}", m.name());
        }
    }

    #[test]
    fn steering_and_phase_go_together() {
        let mut m = AntennaModule::new(&StartOptions::default());
        m.open_example(10);
        set(&mut m, "steer_deg", 60).unwrap();
        let phase = get(&m, "phase_deg").as_float().unwrap();
        assert!((phase + 90.0).abs() < 1e-9, "{phase}");
        set(&mut m, "phase_deg", 0).unwrap();
        let steer = get(&m, "steer_deg").as_float().unwrap();
        assert!((steer - 90.0).abs() < 1e-9, "{steer}");
        // a file may give only one of them
        for text in [
            "elements = 8\nsteer_deg = 60",
            "elements = 8\nphase_deg = -90",
        ] {
            m.set_state(text.parse().unwrap()).unwrap();
            let both = ["steer_deg", "phase_deg"].map(|k| get(&m, k).as_float().unwrap());
            assert!((both[0] - 60.0).abs() < 1e-9 && (both[1] + 90.0).abs() < 1e-9);
        }
    }

    #[test]
    fn the_field_tab_follows_a_loaded_antenna() {
        let start = StartOptions::default();
        let mut antenna = AntennaModule::new(&start);
        let mut field = FieldModule::new(&start);
        let pass_on = |antenna: &mut AntennaModule, field: &mut FieldModule| {
            let mut out = Vec::new();
            antenna.start(&mut out);
            out.iter().filter(|r| field.accept(r)).count()
        };
        assert_eq!(pass_on(&mut antenna, &mut field), 1);
        set(&mut antenna, "clock.speed", 1).unwrap();
        assert_eq!(pass_on(&mut antenna, &mut field), 0, "same antenna");
        set(&mut antenna, "elements", 5).unwrap();
        assert_eq!(pass_on(&mut antenna, &mut field), 1);
        let rows = field.report();
        assert!(rows.contains(&("Elements".into(), "5".into())), "{rows:?}");

        let e = set(&mut field, "elements", 3).unwrap_err();
        assert_eq!(e, "field.elements only counts with linked = false");
        // the copy to edit is the antenna it followed
        set(&mut field, "linked", false).unwrap();
        assert_eq!(get(&field, "elements"), Value::Integer(5));
        set(&mut field, "elements", 3).unwrap();
        set(&mut field, "linked", true).unwrap();
        set(&mut field, "linked", false).unwrap();
        assert_eq!(get(&field, "elements"), Value::Integer(5));
    }

    #[test]
    fn a_new_box_is_framed_like_the_old_one() {
        let mut m = FieldModule::new(&StartOptions::default());
        set(&mut m, "position", vec![3.0, 0.0, 0.0]).unwrap();
        let far = get(&m, "camera.distance_wl").as_float().unwrap();
        set(&mut m, "box_half_wl", 2).unwrap();
        let near = get(&m, "camera.distance_wl").as_float().unwrap();
        assert!((near - 0.5 * far).abs() < 1e-3, "{far} {near}");
        assert_eq!(get(&m, "position"), vec![2.0, 0.0, 0.0].into());
        let e = set(&mut m, "position", vec![3.0, 0.0, 0.0]).unwrap_err();
        assert_eq!(e, "field.position must stay in the box, ±2");
    }

    #[test]
    fn a_new_law_aims_where_the_old_one_did() {
        let mut m = UltrasoundModule::new(&StartOptions::default());
        m.open_example(7);
        let target = get(&m, "drive.target");
        set(&mut m, "drive.law", "twin").unwrap();
        assert_eq!(get(&m, "drive.target"), target);
        set(&mut m, "drive.law", "steer").unwrap();
        let tilt = get(&m, "drive.off_axis_deg").as_float().unwrap();
        assert!((tilt - (51.0f64 / 140.0).atan().to_degrees()).abs() < 1e-9);
        let e = set(&mut m, "drive.target", target).unwrap_err();
        assert_eq!(
            e,
            "ultrasound.drive.target only counts with a law that has a target"
        );

        m.open_example(10);
        assert_eq!(get(&m, "array.dead_elements").as_array().unwrap().len(), 7);
        set(&mut m, "array.layout", "hex").unwrap();
        assert_eq!(get(&m, "array.rings"), Value::Integer(4), "about 64 again");
        assert!(get(&m, "array.dead_elements")
            .as_array()
            .unwrap()
            .is_empty());
        let e = set(&mut m, "array.dead_elements", vec![70]).unwrap_err();
        assert!(
            e.ends_with("must name elements of this array, 0 to 60"),
            "{e}"
        );
    }

    /// Setting something else does not start a slow view again.
    #[test]
    fn running_views_go_on() {
        let mut m = UltrasoundModule::new(&StartOptions::default());
        m.open_example(17);
        let mut screen = Screen::new([900.0, 600.0]);
        screen.draw(&mut m, 120);
        let heard = |m: &mut UltrasoundModule| {
            let rows = m.report();
            let row = rows.iter().find(|r| r.0 == "Peak at target");
            row.map(|r| r.1.clone())
        };
        let before = heard(&mut m);
        assert!(before.is_some(), "sound got there");
        for (path, value) in [
            ("time.brightness", Value::Float(4.0)),
            ("clock.speed", Value::Float(0.5)),
            ("imaging.range_db", Value::Float(30.0)),
        ] {
            set(&mut m, path, value).unwrap();
            assert_eq!(heard(&mut m), before, "{path}");
        }
        set(&mut m, "time.signal", "chirp").unwrap();
        screen.draw(&mut m, 1);
        assert_eq!(heard(&mut m), None, "another signal starts over");
    }

    /// The panel's limits move with the wavelength, and a file keeps to them.
    #[test]
    fn a_new_wavelength_leaves_the_project_loadable() {
        let start = "view = \"imaging\"\n[array]\nfrequency = 40e3\n[imaging]\nrange = 3.4\n\
                     scene = \"custom\"\nscene_range = 10\npoints = [[1, 9, 0, 0]]\n[clock]\nplaying = false";
        for (path, value) in [
            ("medium.temperature_c", Value::Integer(0)),
            ("array.frequency", Value::Float(80e3)),
            ("array.frequency", Value::Float(20e3)),
        ] {
            let mut m = UltrasoundModule::new(&StartOptions::default());
            m.set_state(start.parse().unwrap()).unwrap();
            set(&mut m, path, value).unwrap();
            let t = m.state().unwrap();
            assert_eq!(get(&m, "imaging.points").as_array().unwrap().len(), 1);
            let mut other = UltrasoundModule::new(&StartOptions::default());
            other.set_state(t.clone()).unwrap();
            assert_eq!(other.state().unwrap(), t, "{path}");
            Screen::new([900.0, 600.0]).draw(&mut m, 3);
            assert_eq!(m.state().unwrap(), t, "{path}: the panel agrees");
        }
    }

    /// Every text of a frame.
    fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            _ => {}
        }
    }

    #[test]
    fn reports_say_what_the_readout_shows() {
        for i in 0..TABS {
            for k in 0..tab(i).examples().len() {
                let mut m = tab(i);
                m.open_example(k);
                if let Some(clock) = m.clock() {
                    clock.playing = false;
                }
                // no frame drawn yet
                let early = m.report();
                assert!(early.len() > 3 || i == 0, "{} {k}: {early:?}", m.name());
                let ctx = egui::Context::default();
                let mut seen = Vec::new();
                for _ in 0..3 {
                    let input = RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            pos2(0.0, 0.0),
                            vec2(1200.0, 4000.0),
                        )),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| m.ui(ui, &mut Vec::new()));
                    seen.clear();
                    out.shapes.iter().for_each(|s| texts(&s.shape, &mut seen));
                    out.textures_delta.clear();
                }
                let seen = seen.join("\n");
                for (name, value) in m.report() {
                    // rows without a name are joined to the one above
                    let shown = value.split("  ").all(|part| seen.contains(part));
                    // slices go on refining on their threads between the frame and the report
                    let folded =
                        name == "Point" || name.contains("shortcut") || name.starts_with("Slice ");
                    assert!(shown || folded, "{} {k}: {name}: {value}", m.name());
                }
                if i < 4 {
                    assert_eq!(m.report(), early, "{} {k}", m.name());
                }
            }
        }
    }

    /// Found by long walks: reachable with the sliders, and once slow,
    /// out of memory or a panic.
    #[test]
    fn hard_cases_stay_quick() {
        let cases = [
            (2, "load = \"matched\""),
            (
                4,
                "linked = false\nelement = \"hertzian\"\nelements = 32\nspacing_wl = 0.05\n\
                 position = [4.0, 0.0, 0.0]\n[shells]\non = true\npattern = \"sphere\"",
            ),
            (
                5,
                "view = \"3-d\"\n[array]\nfrequency = 20e6\n[space]\nwavefronts = true",
            ),
            (
                5,
                "view = \"time-domain\"\n[array]\nlayout = \"line\"\nelements = 128\n\
                 pitch = 0.043\n[time]\ngrid = \"fine\"",
            ),
            (
                5,
                "view = \"imaging\"\n[array]\nfrequency = 20e6\npitch = 1.0",
            ),
        ];
        // points out of reach, for every way to image
        let far = [
            "sector",
            "plane-waves",
            "total-focus",
            "one-shot",
            "x-y-slice",
        ]
        .map(|way| {
            format!(
                "view = \"imaging\"\n[array]\nfrequency = 20e6\npitch = 1e-5\n[imaging]\n\
                 scene = \"custom\"\nmethod = \"{way}\"\n\
                 points = [[1e4, 1e4, 0, 0], [-1e4, 1e4, 0, 1], [0, 0, 0, 2]]"
            )
        });
        let far = far.iter().map(|text| (5, text.as_str()));
        for (i, text) in cases.into_iter().chain(far) {
            let mut m = tab(i);
            m.set_state(text.parse().unwrap()).unwrap();
            use_it(m.as_mut(), &mut Screen::new([900.0, 600.0]), text);
        }
        // fewer points than the last one scanned
        let mut m = UltrasoundModule::new(&StartOptions::default());
        let mut screen = Screen::new([900.0, 600.0]);
        let slice = "view = \"imaging\"\n[imaging]\nmethod = \"x-y-slice\"\nslice_points = 81";
        m.set_state(slice.parse().unwrap()).unwrap();
        screen.draw(&mut m, 75);
        set(&mut m, "clock.playing", false).unwrap();
        set(&mut m, "imaging.slice_points", 11).unwrap();
        screen.draw(&mut m, 30);
    }

    fn ultrasound(example: usize) -> UltrasoundModule {
        let mut m = UltrasoundModule::new(&StartOptions::default());
        assert!(m.open_example(example));
        pause(&mut m);
        m
    }

    fn number(m: &dyn Module, path: &str) -> f64 {
        get(m, path).as_float().unwrap()
    }

    #[test]
    fn a_longer_range_takes_the_send_focus_along() {
        let mut m = ultrasound(0);
        for (path, value) in [
            ("imaging.method", Value::from("plane-waves")),
            ("imaging.send_focus", 0.06.into()),
            ("imaging.range", 3.4.into()),
        ] {
            set(&mut m, path, value).unwrap();
            reopened(&m, path);
        }
        assert!((number(&m, "imaging.send_focus") - 0.17).abs() < 1e-12);
        // no focus stays none
        set(&mut m, "imaging.send_focus", "plane").unwrap();
        for range in [0.5, 3.4, 1.0] {
            set(&mut m, "imaging.range", range).unwrap();
            assert_eq!(get(&m, "imaging.send_focus"), "plane".into(), "{range}");
        }
    }

    /// A view not looked at since the array changed still saves its lengths.
    #[test]
    fn a_warmer_day_keeps_the_picture() {
        for drawn in [0, 3] {
            let mut m = ultrasound(0);
            set(&mut m, "view", "imaging").unwrap();
            if drawn > 0 {
                Screen::new([900.0, 600.0]).draw(&mut m, drawn);
            }
            let names = ["imaging.range", "imaging.scene_range"];
            let before = names.map(|n| number(&m, n));
            set(&mut m, "medium.temperature_c", 35).unwrap();
            assert_eq!(names.map(|n| number(&m, n)), before);
            let mut other = reopened(&m, "35 degrees");
            Screen::new([900.0, 600.0]).draw(other.as_mut(), 3);
            assert_eq!(
                names.map(|n| number(other.as_ref(), n)),
                before,
                "drawn {drawn}"
            );
        }
    }

    #[test]
    fn a_number_with_its_unit_where_a_word_was() {
        let mut m = ultrasound(0);
        assert_eq!(get(&m, "beam.map_height"), "auto".into());
        set(&mut m, "beam.map_height", "300mm").unwrap();
        assert_eq!(number(&m, "beam.map_height"), 0.3);
        set(&mut m, "beam.full_colour", "3kPa").unwrap();
        assert_eq!(number(&m, "beam.full_colour"), 3e3);
        set(&mut m, "array.output", "3Pa").unwrap();
        assert_eq!(number(&m, "array.output"), 3.0);
        assert!(set(&mut m, "array.frequency", "50000Pa").is_err());
        assert!(set(&mut m, "beam.map_height", "tall").is_err());
    }

    #[test]
    fn another_layout_has_no_dead_elements() {
        for (path, value) in [
            ("array.columns", Value::from(10)),
            ("array.rows", 7.into()),
            ("array.layout", "hex".into()),
        ] {
            let mut m = ultrasound(10);
            let dead = |m: &dyn Module| get(m, "array.dead_elements").as_array().unwrap().len();
            assert_eq!(dead(&m), 7);
            set(&mut m, "array.pitch", 0.009).unwrap();
            assert_eq!(dead(&m), 7, "same elements");
            // a file says itself which are dead
            let mut t = m.state().unwrap();
            *at(&mut t, "array.columns") = 10.into();
            *at(&mut t, "array.pitch") = 0.01.into();
            m.set_state(t).unwrap();
            assert_eq!(dead(&m), 7, "from a file");
            m.open_example(10);
            set(&mut m, path, value).unwrap();
            assert_eq!(dead(&m), 0, "{path}");
        }
    }

    #[test]
    fn limits_that_are_shown_are_allowed() {
        let mut m = ultrasound(0);
        for path in [
            "imaging.half_angle_deg",
            "scan.half_angle_deg",
            "imaging.plate_tilt_deg",
        ] {
            set(&mut m, "scan.path", "sector").unwrap();
            let e = set(&mut m, path, 1e3).unwrap_err();
            let ends = allowed(&e);
            for end in &ends[..2] {
                set(&mut m, path, end.clone()).expect(&e);
            }
        }
        let far = set(&mut m, "space.camera.distance", 1e-4).unwrap_err();
        assert!(far.contains("must be \"auto\" or between "), "{far}");
        for end in &allowed(&far)[..2] {
            set(&mut m, "space.camera.distance", end.clone()).expect(&far);
            set(&mut m, "view", "3-d").unwrap();
            let before = m.state().unwrap();
            Screen::new([900.0, 600.0]).draw(&mut m, 3);
            assert_same(
                &m.state().unwrap(),
                &before,
                &format!("distance {end}, drawn"),
            );
            reopened(&m, "the ends of the distance");
        }
    }

    /// A smaller array: the camera follows before it is drawn, not only then.
    #[test]
    fn the_camera_saved_is_the_one_drawn() {
        let mut m = ultrasound(0);
        set(&mut m, "view", "3-d").unwrap();
        let mut screen = Screen::new([900.0, 600.0]);
        screen.draw(&mut m, 2);
        for own in [false, true] {
            if own {
                set(&mut m, "space.camera.distance", 0.3).unwrap();
                set(&mut m, "space.camera.target", vec![0.01, 0.0, 0.02]).unwrap();
            }
            for pitch in [0.006, 0.02] {
                set(&mut m, "array.pitch", pitch).unwrap();
                let before = m.state().unwrap();
                screen.draw(&mut m, 2);
                let what = format!("pitch {pitch}, drawn, own view {own}");
                assert_same(&m.state().unwrap(), &before, &what);
                reopened(&m, &what);
                assert_eq!(get(&m, "space.camera.target").is_str(), !own, "{what}");
            }
        }
    }

    #[test]
    fn paint_keeps_its_size_and_the_name_of_its_material() {
        let mut m = ultrasound(0);
        let dab = |r: f64, of: Value| {
            let at = [0.0, 0.05].map(Value::Float);
            Value::Array(vec![at[0].clone(), at[1].clone(), Value::Float(r), of])
        };
        let list = |dabs: &[Value]| Value::Array(dabs.to_vec());
        // files once held numbers
        let old = list(&[
            dab(0.034, 1.into()),
            dab(0.01, 0.into()),
            dab(0.01, 3.0.into()),
        ]);
        set(&mut m, "time.paint", old).unwrap();
        let names = ["rigid", "none", "co2"];
        let named = |r: [f64; 3]| {
            let all = r.into_iter().zip(names);
            list(&all.map(|(r, n)| dab(r, n.into())).collect::<Vec<_>>())
        };
        let want = named([0.034, 0.01, 0.01]);
        assert_eq!(get(&m, "time.paint"), want);
        // four wavelengths of brush are forty at ten times the frequency
        set(&mut m, "array.frequency", 400e3).unwrap();
        assert_eq!(get(&m, "time.paint"), want);
        reopened(&m, "paint");
        for bad in [
            dab(3.0, "rigid".into()),
            dab(0.01, "rubber".into()),
            dab(0.0, 1.into()),
        ] {
            let e = set(&mut m, "time.paint", list(&[bad])).unwrap_err();
            assert!(
                e.starts_with("ultrasound.time.paint ") && e.contains("rigid"),
                "{e}"
            );
        }
        // helium is not known in water, and no reason to refuse water
        set(&mut m, "time.paint", list(&[dab(0.01, "helium".into())])).unwrap();
        set(&mut m, "medium.name", "water").unwrap();
        reopened(&m, "paint in water");
    }

    /// The console again: everything of the tab in one file, on a new tab.
    fn reopened(m: &dyn Module, what: &str) -> Box<dyn Module> {
        let saved = through_text(m.state().unwrap());
        let mut other = tab_like(m);
        let (rest, gone) = other.known(saved.clone());
        assert_eq!((&rest, gone.len()), (&saved, 0), "{what}: {gone:?}");
        other.set_state(rest).expect(what);
        assert_same(&other.state().unwrap(), &saved, what);
        other
    }

    fn assert_same(a: &Table, b: &Table, what: &str) {
        let mut names = Vec::new();
        leaves(a, "", &mut names);
        leaves(b, "", &mut names);
        let get = |t: &Table, path: &str| {
            path.split('.')
                .try_fold(Value::Table(t.clone()), |v, key| v.get(key).cloned())
        };
        for name in names {
            let (x, y) = (get(a, &name), get(b, &name));
            assert_eq!(x, y, "{name} after {what}");
        }
    }

    fn pause(m: &mut dyn Module) {
        if let Some(clock) = m.clock() {
            clock.playing = false;
        }
    }

    /// Ends of the range a setting may have, if it is a number.
    fn range_of(m: &mut dyn Module, path: &str) -> Option<(f64, f64, bool)> {
        let mut t = m.state().unwrap();
        // gone with the setting before it
        tree::at(&t, path)?;
        *at(&mut t, path) = Value::Table(Table::new());
        let e = m.set_state(t).err()?;
        let (_, range) = e
            .split_once("between ")
            .filter(|_| !e.contains("list of"))?;
        let mut words = range.split_whitespace();
        let mut next = || words.next().and_then(|w| w.parse::<f64>().ok());
        let (lo, _, hi) = (next()?, next(), next()?);
        Some((lo, hi, e.contains("whole")))
    }

    /// What was typed is not rounded to what a slider shows.
    #[test]
    fn drawing_leaves_odd_numbers_alone() {
        for i in 0..TABS {
            let mut screen = Screen::new([1360.0, 2400.0]);
            // folded sections too
            screen.ctx.memory_mut(|m| m.set_everything_is_visible(true));
            let mut tried: Vec<String> = Vec::new();
            let mut numbers = 0;
            for k in 0..tab(i).examples().len() {
                let mut m = tab(i);
                m.open_example(k);
                pause(m.as_mut());
                let mut paths = Vec::new();
                leaves(&m.state().unwrap(), "", &mut paths);
                // every mode once, on whatever example has it first
                let mut modes = vec![None];
                for path in &paths {
                    let mut t = m.state().unwrap();
                    *at(&mut t, path) = Value::Table(Table::new());
                    let list = m.set_state(t).map_or_else(|e| allowed(&e), |()| Vec::new());
                    for word in list.into_iter().filter(|v| v.is_str() || v.is_bool()) {
                        let name = format!("{path} = {word}");
                        if path != "clock.playing" && !tried.contains(&name) {
                            tried.push(name.clone());
                            modes.push(Some((path.clone(), word, name)));
                        }
                    }
                }
                let base = m.state().unwrap();
                for mode in modes {
                    m.set_state(base.clone()).unwrap();
                    let mut what = format!("{} example {k}", m.name());
                    if let Some((path, word, name)) = mode {
                        if set(m.as_mut(), &path, word).is_err() {
                            continue;
                        }
                        what = format!("{what}, {name}");
                    }
                    // another mode may have another clock
                    pause(m.as_mut());
                    let mut paths = Vec::new();
                    leaves(&m.state().unwrap(), "", &mut paths);
                    for path in paths {
                        let Some((lo, hi, whole)) = range_of(m.as_mut(), &path) else {
                            continue;
                        };
                        let small = path.ends_with(".t") || path.ends_with("frequency");
                        let x = match (whole, lo > 0.0 && hi > 50.0 * lo) {
                            (true, _) => (0.5 * (lo + hi.min(lo + 20.0))).floor(),
                            _ if small => at(&mut m.state().unwrap(), &path)
                                .as_float()
                                .map_or(lo, |x| 1.012_345_67 * x + 0.123_456),
                            (_, true) => (lo.ln() * 0.612_345 + hi.ln() * 0.387_655).exp(),
                            _ => 0.612_345 * lo + 0.387_655 * hi,
                        };
                        let value = if whole {
                            Value::Integer(x as i64)
                        } else {
                            Value::Float(x)
                        };
                        if set(m.as_mut(), &path, value).is_ok() {
                            numbers += 1;
                        }
                    }
                    let before = m.state().unwrap();
                    screen.draw(m.as_mut(), 3);
                    assert_same(&m.state().unwrap(), &before, &format!("{what}, drawn"));
                    reopened(m.as_ref(), &what);
                }
            }
            println!(
                "{}: {numbers} numbers, {} modes",
                tab(i).name(),
                tried.len()
            );
        }
    }

    /// Whatever is wrong in a file, the rest of it opens.
    #[test]
    fn a_file_opens_without_what_is_no_good() {
        let odd = odd_values();
        for i in 0..TABS {
            let mut seen = Vec::new();
            let examples = tab(i).examples().len();
            for k in 0..examples {
                let mut m = tab(i);
                m.open_example(k);
                let base = m.state().unwrap();
                let mut paths = Vec::new();
                leaves(&base, "", &mut paths);
                paths.retain(|p| !seen.contains(p));
                seen.extend(paths.iter().cloned());
                for path in paths {
                    // long lists take long
                    for value in odd
                        .iter()
                        .filter(|v| v.as_array().is_none_or(|a| a.len() < 9))
                    {
                        let mut t = base.clone();
                        *at(&mut t, &path) = value.clone();
                        let mut other = tab(i);
                        let strict = tab(i).set_state(t.clone());
                        let (rest, gone) = other.known(t);
                        let what = format!("{}.{path} = {value}, left out {gone:?}", m.name());
                        other.set_state(rest).expect(&what);
                        match strict {
                            Ok(()) => assert!(gone.is_empty(), "{what}"),
                            Err(e) => {
                                // or another that needs this one to be otherwise
                                let name = gone.iter().find(|g| {
                                    path.starts_with(g.split(' ').next().unwrap())
                                        || g.contains("only counts with")
                                });
                                assert!(name.is_some(), "{what}: {e}");
                                assert!(gone[0].contains(" (") || path == "started_from", "{what}");
                            }
                        }
                        // the others are as they were
                        if gone.len() < 2
                            && !["mode", "layout", "law", "path", "name", "linked"]
                                .iter()
                                .any(|k| path.ends_with(k))
                        {
                            let now = other.state().unwrap();
                            let same = base.iter().filter(|(k, v)| now.get(*k) == Some(*v)).count();
                            assert!(same + 3 >= base.len(), "{what}: {now}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn what_is_left_out_says_why() {
        let gone = |i: usize, text: &str| {
            let mut m = tab(i);
            let (rest, gone) = m.known(text.parse().unwrap());
            m.set_state(rest).unwrap();
            (m, gone)
        };
        let (m, list) = gone(
            2,
            "z0 = -1\nload_r = 80\nmode = \"warp\"\ntempo = 3\n[clock]\nspeed = 'x'",
        );
        assert_eq!(
            list,
            [
                "tempo",
                "mode (must be one of sinusoidal, transient; got \"warp\")",
                "z0 (must be between 1 and 1000 ohm; got -1)",
                "clock.speed (must be between 0.02 and 3; got \"x\")",
            ]
            .map(String::from)
        );
        assert_eq!(get(m.as_ref(), "load_r"), Value::Float(80.0));
        assert_eq!(get(m.as_ref(), "z0"), Value::Float(50.0));
        // points of a list, one by one
        let (m, list) = gone(
            0,
            "[[points]]\nname = \"A\"\ngamma = [2, 0]\n[[points]]\nname = \"B\"\ngamma = [0.5, 0]",
        );
        assert_eq!(list.len(), 1, "{list:?}");
        let why = "points.0.gamma (must be [real, imaginary]";
        assert!(list[0].starts_with(why), "{list:?}");
        let points = get(m.as_ref(), "points");
        assert_eq!(points.as_array().map(Vec::len), Some(2));
        assert_eq!(points[1]["gamma"][0], Value::Float(0.5));
        // a default that fails with the rest: its group goes
        let (_, list) = gone(
            0,
            "[[points]]\ngamma = [0, 0]\n[construction]\nkind = \"single-stub\"",
        );
        assert_eq!(list.len(), 1, "{list:?}");
        assert!(
            list[0].starts_with("construction (load cannot be matched"),
            "{list:?}"
        );
        // a word that came later takes along what counts with it only
        let (m, list) = gone(5, "[array]\nlayout = \"ring\"\nrings = 3\nfrequency = 41e3");
        assert!(
            list[0].starts_with("array.layout (must be one of line, "),
            "{list:?}"
        );
        assert!(
            list[1].starts_with("array.rings (only counts with"),
            "{list:?}"
        );
        assert_eq!(get(m.as_ref(), "array.frequency"), Value::Float(41e3));
    }

    /// Set, draw, click, save and open again, at random.
    fn walk(i: usize, steps: usize, seed: u64) {
        let mut state = seed;
        let mut random = |n: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as usize % n
        };
        let mut m = tab(i);
        let mut screen = Screen::new([1100.0, 1500.0]);
        let mut pool: Vec<(String, Vec<Value>)> = Vec::new();
        let (mut done, mut refused, mut clicks) = (0, 0, 0);
        let mut trail = vec![format!("{} from seed {seed}", m.name())];
        for step in 0..steps {
            if step % 40 == 0 {
                let k = random(m.examples().len());
                m.open_example(k);
                trail.truncate(1);
                trail.push(format!("example {k}"));
            }
            pause(m.as_mut());
            if step % 5 == 4 {
                // somewhere on the panels or the picture
                let spot = pos2(random(1100) as f32, random(1500) as f32);
                let to = spot + vec2(random(90) as f32 - 45.0, 0.0);
                screen.drag(m.as_mut(), spot, to);
                trail.push(format!("dragged from {spot:?} to {to:?}"));
                clicks += 1;
            } else {
                let mut t = m.state().unwrap();
                let mut paths = Vec::new();
                leaves(&t, "", &mut paths);
                let path = paths.swap_remove(random(paths.len()));
                if !pool.iter().any(|p| p.0 == path) {
                    let mut t = t.clone();
                    *at(&mut t, &path) = Value::Table(Table::new());
                    let mut list = m.set_state(t).map_or_else(|e| allowed(&e), |()| Vec::new());
                    if let Some((lo, hi, false)) = range_of(m.as_mut(), &path) {
                        list.push(Value::Float(0.731_234_5 * lo + 0.268_765_5 * hi));
                    }
                    pool.push((path.clone(), list));
                }
                let list = &pool.iter().find(|p| p.0 == path).unwrap().1;
                if list.is_empty() || path == "clock.playing" {
                    continue;
                }
                let value = list[random(list.len())].clone();
                let what = format!("{path} = {value}");
                *at(&mut t, &path) = value;
                if m.change(t).is_err() {
                    refused += 1;
                    continue;
                }
                trail.push(what);
                done += 1;
            }
            pause(m.as_mut());
            let what = trail.join("\n  ");
            let mut early = reopened(m.as_ref(), &what);
            let before = m.state().unwrap();
            screen.draw(m.as_mut(), 1 + random(2));
            assert_same(&m.state().unwrap(), &before, &format!("{what}\n  drawn"));
            if step % 3 == 0 {
                Screen::new(screen.size).draw(early.as_mut(), 2);
                assert_same(
                    &early.state().unwrap(),
                    &before,
                    &format!("{what}\n  opened, drawn"),
                );
            }
        }
        println!(
            "{}: seed {seed}, {done} set, {refused} refused, {clicks} drags",
            m.name()
        );
    }

    /// `WALK=2000 SEED=5` for longer ones.
    #[test]
    fn a_long_walk_loses_nothing() {
        let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse().ok());
        let steps = number("WALK").unwrap_or(120);
        let only = number("TAB").map(|n| n as usize);
        for i in (0..TABS).filter(|i| only.is_none_or(|o| o == *i)) {
            walk(i, steps as usize, number("SEED").unwrap_or(1));
        }
    }

    /// A window made smaller closes no panel, whatever is set then.
    #[test]
    fn a_setting_moves_no_panel() {
        let count = |s: &mut Screen, m: &mut dyn Module| {
            s.draw(m, 3);
            let mut root = None;
            s.ctx
                .run_ui(RawInput::default(), |ui| root = Some(ui.scope_id()))
                .drop_without_applying_deltas();
            s.draw(m, 1);
            let root = root.unwrap();
            // where egui has the handle of a panel
            let edge = |part: &str| {
                root.with(egui::Id::unique((m.name(), part)))
                    .with("__resize")
            };
            let open = ["left", "right"].map(|part| s.ctx.read_response(edge(part)));
            open.iter().flatten().count()
        };
        for i in [1, 2, 3, 5] {
            let mut m = tab(i);
            let mut screen = Screen::new([1360.0, 800.0]);
            assert_eq!(count(&mut screen, m.as_mut()), 2, "{}: wide", m.name());
            screen.size = [900.0, 800.0];
            assert_eq!(
                count(&mut screen, m.as_mut()),
                2,
                "{}: made smaller",
                m.name()
            );
            set(m.as_mut(), "clock.speed", 0.5).unwrap();
            assert_eq!(count(&mut screen, m.as_mut()), 2, "{}: set", m.name());
            set(m.as_mut(), "controls_panel", false).unwrap();
            assert_eq!(
                count(&mut screen, m.as_mut()),
                1,
                "{}: one closed",
                m.name()
            );
            set(m.as_mut(), "controls_panel", "auto").unwrap();
            assert_eq!(count(&mut screen, m.as_mut()), 2, "{}: as before", m.name());

            // a narrow one starts without, and closing the other opens none
            let mut m = tab(i);
            let mut screen = Screen::new([900.0, 800.0]);
            assert_eq!(count(&mut screen, m.as_mut()), 1, "{}: narrow", m.name());
            set(m.as_mut(), "controls_panel", false).unwrap();
            assert_eq!(count(&mut screen, m.as_mut()), 0, "{}: none", m.name());
        }
    }
}
