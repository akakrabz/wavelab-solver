//! App shell: top bar and module tabs.

use crate::acoustics_module::AcousticsModule;
use crate::antenna_module::AntennaModule;
use crate::demos::Shelf;
use crate::field3d_module::FieldModule;
use crate::line_module::LineModule;
use crate::media_module::MediaModule;
use crate::module::{Module, Request};
use crate::smith_module::SmithModule;
use crate::ultrasound_module::UltrasoundModule;
use lab_ui::fmt::{self, Notation};
use lab_ui::render::{self, Background, Look, RenderStyle};
use toml::{Table, Value};

use crate::project::{self, Looks};

/// Startup choices from the command line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartOptions {
    /// Index into the Smith chart examples.
    pub example: Option<usize>,
    pub theme: Option<egui::Theme>,
    pub tool: Option<String>,
    /// Tab to open, by title prefix.
    pub tab: Option<String>,
    /// Example of the opened tab.
    pub preset: Option<usize>,
    /// Freeze animations at this time.
    pub time: Option<f64>,
    pub view: Option<String>,
    /// Camera yaw and pitch, degrees.
    pub cam: Option<(f32, f32)>,
    /// Field 3-D layers on.
    pub layers: Option<Vec<String>>,
    pub look: Option<Look>,
    pub bg: Option<Background>,
    /// Sun azimuth and elevation, degrees.
    pub sun: Option<(f32, f32)>,
    pub ambient: Option<f32>,
    /// Only the central view, no words.
    pub bare: bool,
    /// How readouts write numbers.
    pub notation: Option<Notation>,
    /// Ultrasound beam direction, degrees.
    pub steer: Option<f64>,
    /// Named settings of an ultrasound view.
    pub set: Vec<(String, String)>,
    /// Picture file.
    pub shot: Option<String>,
    /// Picture size, points.
    pub size: Option<[f32; 2]>,
    /// Pixels per point.
    pub scale: Option<f32>,
    /// Font file for the picture.
    pub font: Option<String>,
}

impl StartOptions {
    /// `--key value` pairs, as typed.
    #[cfg(test)]
    pub fn from_args(args: impl Iterator<Item = String>) -> Self {
        let args: Vec<String> = args.collect();
        Self::from_pairs(
            args.windows(2)
                .filter_map(|w| Some((w[0].strip_prefix("--")?, w[1].as_str()))),
        )
    }

    /// Decoded `key`, `value` pairs, any order.
    ///
    /// Unknown keys and bad values are ignored.
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut out = Self::default();
        for (key, value) in pairs {
            let word = value.trim().to_lowercase();
            match key {
                "example" => out.example = word.parse().ok(),
                "theme" => {
                    out.theme = match word.as_str() {
                        "dark" => Some(egui::Theme::Dark),
                        "light" => Some(egui::Theme::Light),
                        _ => None,
                    }
                }
                "tool" => out.tool = Some(word),
                "tab" => out.tab = Some(word),
                "preset" => out.preset = word.parse().ok(),
                // no nan, no inf
                "time" => out.time = word.parse().ok().filter(|t: &f64| t.is_finite()),
                "view" => out.view = Some(word),
                "cam" => out.cam = parse_pair(&word),
                "look" => out.look = Look::from_name(&word),
                "bg" => out.bg = Background::parse(&word),
                "sun" => out.sun = parse_pair(&word),
                "ambient" => out.ambient = number(&word, 0.0..=1.0),
                "bare" => out.bare = matches!(word.as_str(), "on" | "1" | "true"),
                "notation" => out.notation = Notation::from_name(&word),
                "steer" => out.steer = number(&word, -90.0..=90.0).map(f64::from),
                "set" => {
                    if let Some((k, v)) = word.split_once('=') {
                        out.set.push((k.trim().into(), v.trim().into()));
                    }
                }
                "shot" => out.shot = Some(value.trim().to_owned()),
                "size" => {
                    out.size = word.split_once('x').and_then(|(w, h)| {
                        let side = |s: &str| number(s, 120.0..=8192.0);
                        Some([side(w)?, side(h)?])
                    });
                }
                "scale" => out.scale = number(&word, 0.5..=16.0),
                "font" => out.font = Some(value.trim().to_owned()),
                "layers" => {
                    out.layers = Some(word.split(',').map(|x| x.trim().to_owned()).collect());
                }
                _ => {}
            }
        }
        out
    }

    /// The first pair whose value [`Self::from_pairs`] would ignore, and what it takes.
    pub fn refuse<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<(), String> {
        for (key, value) in pairs {
            let switch = ["on", "1", "true", "off", "0", "false"];
            let fits = match key {
                "bare" => switch.contains(&value.trim().to_lowercase().as_str()),
                _ => Self::from_pairs([(key, value)]) != Self::default(),
            };
            if fits {
                continue;
            }
            let looks = || Look::ALL.map(Look::name).join(", ");
            let want = match key {
                "theme" => "dark or light".to_owned(),
                "notation" => project::NOTATIONS.join(", "),
                "look" => looks(),
                "example" | "preset" => "the number of an example, from 0".to_owned(),
                "size" => "WIDTHxHEIGHT with sides from 120 to 8192, such as 1360x880".to_owned(),
                "scale" => "a number from 0.5 to 16".to_owned(),
                "time" => "seconds".to_owned(),
                "cam" | "sun" => "two angles in degrees, such as 30,20".to_owned(),
                "ambient" => "a number from 0 to 1".to_owned(),
                "steer" => "degrees from -90 to 90".to_owned(),
                "bg" => "theme, white, #rrggbb or two of them with a comma".to_owned(),
                "set" => "NAME=VALUE".to_owned(),
                "bare" => "on or off".to_owned(),
                _ => "another value".to_owned(),
            };
            return Err(format!("--{key} does not take {value}. It takes: {want}"));
        }
        Ok(())
    }

    /// `--tab` names this tab, or none.
    pub fn targets(&self, title: &str) -> bool {
        self.tab.as_ref().is_none_or(|t| begins(title, t))
    }

    /// Does the tab exist, and its example?
    pub fn check(&self) -> Result<(), String> {
        let all = modules(&Self::default());
        let points = all[0].examples().len();
        if let Some(n) = self.example.filter(|n| *n >= points) {
            let last = points - 1;
            return Err(format!(
                "--example takes the Smith chart's examples 0 to {last}, not {n}"
            ));
        }
        if let Some(font) = &self.font {
            check_font(font)?;
        }
        let Some(word) = &self.tab else {
            let given = [
                ("preset", self.preset.is_some()),
                ("view", self.view.is_some()),
                ("set", !self.set.is_empty()),
            ];
            return match given.iter().find(|(_, given)| *given) {
                Some((key, _)) => Err(format!(
                    "--{key} is for the tab that --tab names, so it needs --tab too"
                )),
                None => Ok(()),
            };
        };
        let Some(tab) = all.iter().find(|m| begins(m.title(), word)) else {
            let names: Vec<_> = all.iter().map(|m| m.name()).collect();
            return Err(format!(
                "there is no tab {word}. Tabs: {}",
                names.join(", ")
            ));
        };
        if let Some(view) = &self.view {
            let all = views(tab.name());
            // its views have longer titles
            let short = tab.name() == "ultrasound";
            let fits = |v: &String| v == view || short && v.starts_with(view.as_str());
            if !all.iter().any(fits) {
                let name = tab.name();
                return Err(match all.join(", ") {
                    none if none.is_empty() => format!("the tab {name} takes no --view"),
                    all => format!("the tab {name} has no view {view}. Views: {all}"),
                });
            }
        }
        let count = tab.examples().len();
        match self.preset {
            Some(n) if n >= count => Err(format!(
                "the tab {} has examples 0 to {}, no {n}",
                tab.name(),
                count - 1
            )),
            _ => Ok(()),
        }
    }

    /// `--preset`, only for the targeted tab.
    pub fn preset_for(&self, title: &str) -> Option<usize> {
        self.preset
            .filter(|_| self.tab.is_some() && self.targets(title))
    }

    /// `--view`, only for the targeted tab.
    pub fn view_for(&self, title: &str) -> Option<&str> {
        self.view
            .as_deref()
            .filter(|_| self.tab.is_some() && self.targets(title))
    }

    /// Named settings and beam, only for the targeted tab.
    pub fn settings_for(&self, title: &str) -> &[(String, String)] {
        match self.tab {
            Some(_) if self.targets(title) => &self.set,
            _ => &[],
        }
    }

    /// Render style the flags ask for.
    pub fn style(&self) -> RenderStyle {
        let mut s = RenderStyle::default();
        if let Some(look) = self.look {
            s.wear(look);
        }
        if let Some(bg) = self.bg {
            s.back = bg;
        }
        if let Some((azimuth, elevation)) = self.sun {
            s.sun.azimuth = azimuth;
            s.sun.elevation = elevation.clamp(0.0, 90.0);
            s.sun.follow = false;
        }
        if let Some(a) = self.ambient {
            s.sun.ambient = a;
        }
        (s.quiet, s.bare) = (self.bare, self.bare);
        if self.shot.is_some() {
            s.detail = self.scale.unwrap_or(2.0).clamp(1.0, 4.0);
        }
        s
    }

    /// Pause a clock at `--time`.
    pub fn apply_clock(&self, clock: &mut lab_ui::Clock) {
        // pictures are always frozen
        let still = self.shot.is_some().then_some(0.0);
        if let Some(t) = self.time.or(still) {
            clock.t = t;
            clock.playing = false;
        }
    }
}

/// What `--view` can name on a tab.
fn views(tab: &str) -> Vec<String> {
    let names: &[&str] = match tab {
        "media" => &["3d"],
        "line" => &["parts"],
        "antenna" => &["cuts", "3d", "wave", "waves", "solid"],
        "field" => &["front", "top", "side", "iso"],
        "acoustics" => &["scene", "pattern", "array", "study"],
        "ultrasound" => {
            let all = ultrasound::Views::default();
            return all.iter().map(|v| v.title().to_lowercase()).collect();
        }
        _ => &[],
    };
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// The library that reads fonts ends the app if it gets anything else.
fn check_font(file: &str) -> Result<(), String> {
    use std::io::Read as _;
    let mut start = [0; 4];
    let read = std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut start));
    match read {
        Err(e) if e.kind() != std::io::ErrorKind::UnexpectedEof => {
            Err(format!("could not read {file}: {}", project::reason(e)))
        }
        Ok(()) if matches!(&start, [0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf") => Ok(()),
        _ => Err(format!(
            "{file} is not a font. --font takes a .ttf or .otf file"
        )),
    }
}

/// One of the title's words begins like that: `line` is the Transmission line.
fn begins(title: &str, word: &str) -> bool {
    let title = title.to_lowercase();
    title.starts_with(word) || title.split(' ').any(|w| w.starts_with(word))
}

/// `a,b` as two numbers.
fn parse_pair(s: &str) -> Option<(f32, f32)> {
    let (a, b) = s.split_once(',')?;
    let num = |t: &str| t.trim().parse().ok().filter(|x: &f32| x.is_finite());
    Some((num(a)?, num(b)?))
}

/// A number inside `range`.
fn number(s: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    s.trim().parse().ok().filter(|x| range.contains(x))
}

/// Deliver requests; focused ones switch tabs.
fn route(modules: &mut [Box<dyn Module>], active: &mut usize, requests: Vec<Request>) {
    for req in requests {
        if let Request::ShowTab(title) = req {
            if let Some(i) = modules.iter().position(|m| m.title() == title) {
                *active = i;
            }
        } else if req.is_broadcast() {
            for m in modules.iter_mut() {
                m.accept(&req);
            }
        } else if let Some(i) = modules.iter_mut().position(|m| m.accept(&req)) {
            // first tool that accepts gets focus
            *active = i;
        }
    }
}

/// egui's fonts, with every raised digit and sign.
pub fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    // the text font has no raised minus, the monospace one does
    let text = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    text.push("Hack".into());
    fonts
}

/// The window with the looks.
const RENDER: &str = "render window";
/// The window with other settings.
const SETTINGS: &str = "settings window";
/// The window with the demos.
const DEMOS: &str = "demos window";

/// Width of the buttons at the right end.
const RIGHT_BUTTONS: f32 = 310.0;

/// What a button of the frame asks for; the desk does it.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// A console command.
    Run(&'static str),
    /// One that a tab has put together.
    Line(String),
    Open,
    SaveAs,
    Picture,
    /// A board or a body for the Acoustics tab.
    Import,
    /// What its microphones hear.
    Export,
    Console,
}

pub struct WavelabApp {
    modules: Vec<Box<dyn Module>>,
    active: usize,
    /// Render settings on show.
    styling: bool,
    /// Other settings on show.
    setting: bool,
    /// Window and texts of the demos.
    pub shelf: Shelf,
}

/// Every tab, in order.
fn modules(start: &StartOptions) -> Vec<Box<dyn Module>> {
    vec![
        Box::new(SmithModule::new(start)),
        Box::new(MediaModule::new(start)),
        Box::new(LineModule::new(start)),
        Box::new(AntennaModule::new(start)),
        Box::new(FieldModule::new(start)),
        Box::new(UltrasoundModule::new(start)),
        Box::new(AcousticsModule::new(start)),
    ]
}

impl WavelabApp {
    pub fn new(ctx: &egui::Context, start: &StartOptions) -> Self {
        if let Some(theme) = start.theme {
            ctx.set_theme(theme);
        }
        lab_ui::theme::dress(ctx);
        start.style().store(ctx);
        // a picture may bring its own font
        if start.font.is_none() {
            ctx.set_fonts(fonts());
        }
        fmt::set_notation(start.notation.unwrap_or_default());
        let mut modules = modules(start);
        let mut active = start
            .tab
            .as_ref()
            .and_then(|t| modules.iter().position(|m| begins(m.title(), t)))
            .unwrap_or(0);
        let mut first = Vec::new();
        for m in modules.iter_mut() {
            m.start(&mut first);
        }
        route(&mut modules, &mut active, first);
        Self {
            modules,
            active,
            styling: false,
            setting: false,
            shelf: Shelf::default(),
        }
    }

    /// Whole window, no eframe needed.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Vec<Wish> {
        let mut wishes = Vec::new();
        self.escape(ui.ctx());
        if !RenderStyle::of(ui.ctx()).bare {
            self.top_bar(ui, &mut wishes);
            let titles: Vec<_> = self.modules.iter().map(|m| m.title()).collect();
            let id = egui::Id::unique(DEMOS);
            self.shelf.window(ui, id, &titles, &mut wishes);
            self.shelf.pane(ui, self.active, &mut wishes);
        }
        let mut requests = Vec::new();
        if let Some(m) = self.modules.get_mut(self.active) {
            m.ui(ui, &mut requests);
        }
        requests.retain_mut(|r| match r {
            Request::Run(line) => {
                wishes.push(match line.as_str() {
                    "import" => Wish::Import,
                    "export" => Wish::Export,
                    _ => Wish::Line(std::mem::take(line)),
                });
                false
            }
            _ => true,
        });
        route(&mut self.modules, &mut self.active, requests);
        lab_ui::boxes::notes(ui.ctx());
        wishes
    }

    /// Escape closes one of our windows, the front one first.
    ///
    /// The tabs hear of the key only if there was none.
    fn escape(&mut self, ctx: &egui::Context) {
        let mut ours = [
            (RENDER, &mut self.styling),
            (SETTINGS, &mut self.setting),
            (DEMOS, &mut self.shelf.open),
        ];
        ours.sort_by_key(|(_, open)| !**open);
        let count = ours.iter().filter(|(_, open)| **open).count();
        if count == 0 || !lab_ui::boxes::escape(ctx) {
            return;
        }
        let front = ctx.memory(|m| m.areas().top_layer_id(egui::Order::Middle));
        let is_front = |name| front.is_some_and(|l| l.id == egui::Id::unique(name));
        let open = &mut ours[..count];
        let hit = open.iter().position(|(name, _)| is_front(*name));
        *open[hit.unwrap_or(0)].1 = false;
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }

    pub fn tabs(&self) -> &[Box<dyn Module>] {
        &self.modules
    }

    pub fn tab(&mut self, i: usize) -> &mut dyn Module {
        self.modules[i].as_mut()
    }

    /// The tab on show.
    pub fn open(&self) -> usize {
        self.active
    }

    pub fn go(&mut self, i: usize) {
        self.active = i.min(self.modules.len() - 1);
    }

    /// Settings of a tab nobody has touched.
    pub fn fresh_state(i: usize) -> Result<Table, String> {
        modules(&StartOptions::default())[i].state()
    }

    /// A lab nobody has touched, without a window.
    pub fn blank() -> Self {
        Self {
            modules: modules(&StartOptions::default()),
            active: 0,
            styling: false,
            setting: false,
            shelf: Shelf::default(),
        }
    }

    /// Give tab `i` its settings with one of them changed by hand.
    ///
    /// The tabs that follow it hear of it.
    pub fn change(&mut self, i: usize, state: Table) -> Result<(), String> {
        self.modules[i].change(state)?;
        self.announce();
        Ok(())
    }

    /// Give tab `i` the defaults.
    pub fn reset(&mut self, i: usize) -> Result<(), String> {
        let fresh = Self::fresh_state(i)?;
        self.modules[i].set_state(fresh)?;
        self.announce();
        Ok(())
    }

    /// What to add after `set NAME`, if that has no effect as things are.
    pub fn remark(&self, name: &str) -> Option<String> {
        let (tab, setting) = name.split_once('.')?;
        let m = self.modules.iter().find(|m| m.name() == tab)?;
        let when = m.rests(setting)?;
        Some(format!(
            "Kept, but not in use now: {name} counts with {when}."
        ))
    }

    /// Open example `k` of tab `i`.
    pub fn open_example(&mut self, i: usize, k: usize) {
        self.modules[i].open_example(k);
        self.active = i;
        self.announce();
    }

    /// As if a tab had asked for it.
    #[cfg(test)]
    pub fn send(&mut self, request: Request) {
        route(&mut self.modules, &mut self.active, vec![request]);
    }

    /// Run or hold the animation of the tab on show; a remark if nothing moves there.
    pub fn play(&mut self, on: bool) -> Option<String> {
        let m = &mut self.modules[self.active];
        if let Some(clock) = m.clock() {
            clock.playing = on;
            return None;
        }
        let title = m.title();
        Some(match m.rests("clock.playing") {
            Some(when) => format!("Nothing moves here: {title} is animated with {when}."),
            None => format!("Nothing moves here: {title} has no animation."),
        })
    }

    /// Tabs that follow others hear about a change made by a command.
    fn announce(&mut self) {
        let mut news = Vec::new();
        for m in self.modules.iter_mut() {
            m.start(&mut news);
        }
        news.retain(Request::is_broadcast);
        route(&mut self.modules, &mut self.active, news);
    }

    /// Everything a project file keeps, without its header.
    pub fn state(&self, ctx: &egui::Context) -> Result<Table, String> {
        let mut all = self.tables()?;
        all.insert(project::LOOK_KEY.into(), project::look(ctx).into());
        Ok(all)
    }

    /// The same without the look.
    pub fn tables(&self) -> Result<Table, String> {
        let mut all = Table::new();
        let open = self.modules[self.active].name();
        all.insert(project::OPEN_KEY.into(), open.into());
        for m in &self.modules {
            let state = m.state().map_err(|e| format!("{}: {e}", m.title()))?;
            all.insert(m.name().into(), state.into());
        }
        Ok(all)
    }

    /// The state of an empty project, in the present look.
    pub fn fresh(ctx: &egui::Context) -> Result<Table, String> {
        Self::blank().state(ctx)
    }

    /// What a lab makes of a state that may leave settings out.
    pub fn filled(all: Table) -> Result<Table, String> {
        let mut lab = Self::blank();
        let (look, _) = lab.take(all)?;
        let mut all = lab.tables()?;
        all.insert(project::LOOK_KEY.into(), look.table().into());
        Ok(all)
    }

    /// Take a whole state; what it leaves out gets its default.
    ///
    /// Nothing changes on an error. Returns the names it does not know.
    pub fn set_state(&mut self, ctx: &egui::Context, all: Table) -> Result<Vec<String>, String> {
        let (look, odd) = self.take(all)?;
        look.apply(ctx);
        Ok(odd)
    }

    /// [`Self::set_state`] with the look still to be applied.
    pub fn take(&mut self, mut all: Table) -> Result<(Looks, Vec<String>), String> {
        let mut odd = Vec::new();
        let look = match all.remove(project::LOOK_KEY) {
            None => Table::new(),
            Some(Value::Table(t)) => t,
            Some(_) => return Err(format!("`{}` must be a group", project::LOOK_KEY)),
        };
        let (look, unknown) = Looks::parse(&look)?;
        odd.extend(unknown.iter().map(|k| format!("{}.{k}", project::LOOK_KEY)));
        let open = all.remove(project::OPEN_KEY);
        let mut fresh = modules(&StartOptions::default());
        for m in fresh.iter_mut() {
            let name = m.name();
            let state = match all.remove(name) {
                None => continue,
                Some(Value::Table(t)) => t,
                Some(_) => return Err(format!("`{name}` must be a group")),
            };
            let (state, unknown) = m.known(state);
            odd.extend(unknown.iter().map(|k| format!("{name}.{k}")));
            m.set_state(state)?;
        }
        odd.extend(all.keys().cloned());
        let open = open.as_ref().and_then(Value::as_str);
        let open = open.and_then(|o| fresh.iter().position(|m| m.name() == o));
        self.modules = fresh;
        self.active = open.unwrap_or(0);
        self.announce();
        Ok((look, odd))
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        egui::Panel::top("wavelab_top").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Wavelab Solver");
                ui.menu_button("File", |ui| file_menu(ui, wishes));
                ui.toggle_value(&mut self.shelf.open, "Demos")
                    .on_hover_text("Ready scenes with pictures: what to see, what to try");
                ui.separator();
                for (i, m) in self.modules.iter().enumerate() {
                    ui.selectable_value(&mut self.active, i, m.title());
                }
                let (styling, setting) = (&mut self.styling, &mut self.setting);
                let mut theme = |ui: &mut egui::Ui| {
                    egui::widgets::global_theme_preference_buttons(ui);
                    ui.toggle_value(styling, "Render")
                        .on_hover_text("Looks, background, sun, shadows");
                    ui.toggle_value(setting, "Settings")
                        .on_hover_text("How numbers are written");
                    if ui
                        .button("Console")
                        .on_hover_text("Type commands in your terminal (F12)")
                        .clicked()
                    {
                        wishes.push(Wish::Console);
                    }
                };
                // right end of this row, or of one below
                if ui.available_size_before_wrap().x < RIGHT_BUTTONS {
                    ui.end_row();
                }
                if ui.available_width() < RIGHT_BUTTONS {
                    theme(ui);
                } else {
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, theme);
                }
            });
        });
        let mut style = RenderStyle::of(ui.ctx());
        let mut changed = false;
        egui::Window::new("Render")
            .id(egui::Id::unique(RENDER))
            .open(&mut self.styling)
            .default_pos(ui.max_rect().right_top() + egui::vec2(-340.0, 40.0))
            .default_width(300.0)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                changed = render::panel::show(ui, &mut style);
            });
        if changed {
            style.store(ui.ctx());
            ui.ctx().request_repaint();
        }
        let mut changed = false;
        egui::Window::new("Settings")
            .id(egui::Id::unique(SETTINGS))
            .open(&mut self.setting)
            .default_pos(ui.max_rect().right_top() + egui::vec2(-710.0, 60.0))
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.strong("Number notation");
                changed = lab_ui::widgets::notation_picker(ui);
                let kept = "For every readout. Angles, dB levels, percentages, axes, sketches \
                            and input boxes stay as they are.";
                ui.label(egui::RichText::new(kept).small().weak());
            });
        if changed {
            ui.ctx().request_repaint();
        }
    }
}

fn file_menu(ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
    let mut item = |ui: &mut egui::Ui, text: &str, keys: &str, wish: Wish| {
        if ui
            .add(egui::Button::new(text).shortcut_text(keys))
            .clicked()
        {
            wishes.push(wish);
            ui.close();
        }
    };
    item(ui, "New", "", Wish::Run("new"));
    item(ui, "Open…", "Ctrl+O", Wish::Open);
    item(ui, "Save", "Ctrl+S", Wish::Run("save"));
    item(ui, "Save as…", "Ctrl+Shift+S", Wish::SaveAs);
    ui.separator();
    item(ui, "Save picture…", "", Wish::Picture);
    ui.separator();
    item(ui, "Quit", "", Wish::Run("quit"));
}

/// Menu entries that have keys.
pub fn shortcuts(ctx: &egui::Context) -> Vec<Wish> {
    use egui::{Key, KeyboardShortcut, Modifiers};
    let both = Modifiers::COMMAND.plus(Modifiers::SHIFT);
    // the longer one first: Ctrl+S would take it
    let keys = [
        (both, Key::S, Wish::SaveAs),
        (Modifiers::COMMAND, Key::S, Wish::Run("save")),
        (Modifiers::COMMAND, Key::O, Wish::Open),
        (Modifiers::NONE, Key::F12, Wish::Console),
    ];
    // a key held down asks once
    let fresh = |i: &egui::InputState, key: Key| {
        let first = |e: &egui::Event| matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key);
        i.events.iter().any(first)
    };
    let hit = |m, k| {
        ctx.input_mut(|i| {
            let new = fresh(i, k);
            i.consume_shortcut(&KeyboardShortcut::new(m, k)) && new
        })
    };
    keys.into_iter()
        .filter_map(|(m, k, wish)| hit(m, k).then_some(wish))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demos;
    use crate::smith_module::SmithModule;
    use rf_core::C64;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Records what it is offered.
    struct Probe(Rc<RefCell<Vec<String>>>);

    impl Module for Probe {
        fn title(&self) -> &'static str {
            "Probe"
        }
        fn name(&self) -> &'static str {
            "probe"
        }
        fn examples(&self) -> Vec<&'static str> {
            Vec::new()
        }
        fn open_example(&mut self, _i: usize) -> bool {
            false
        }
        fn state(&self) -> Result<Table, String> {
            Ok(Table::new())
        }
        fn known(&self, state: Table) -> (Table, Vec<String>) {
            (state, Vec::new())
        }
        fn take(&mut self, _state: Table, _by_hand: bool) -> Result<(), String> {
            Ok(())
        }
        fn clock(&mut self) -> Option<&mut lab_ui::Clock> {
            None
        }
        fn ui(&mut self, _ui: &mut egui::Ui, _out: &mut Vec<Request>) {}
        fn accept(&mut self, req: &Request) -> bool {
            self.0.borrow_mut().push(format!("{req:?}"));
            matches!(req, Request::AntennaConfig { .. })
        }
    }

    #[test]
    fn antenna_config_broadcasts_without_focus() {
        let start = StartOptions::default();
        let mut ant = AntennaModule::new(&start);
        let mut first = Vec::new();
        ant.start(&mut first);
        assert_eq!(first.len(), 1, "announced once at start");
        let log = Rc::new(RefCell::new(Vec::new()));
        let log2 = Rc::new(RefCell::new(Vec::new()));
        let mut mods: Vec<Box<dyn Module>> = vec![
            Box::new(SmithModule::new(&start)),
            Box::new(Probe(log.clone())),
            Box::new(Probe(log2.clone())),
        ];
        let mut active = 0;
        route(&mut mods, &mut active, first);
        assert_eq!(active, 0, "broadcast keeps focus");
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log2.borrow().len(), 1, "every tab gets it");
        assert!(log.borrow()[0].contains("Dipole"));
    }

    #[test]
    fn smith_load_still_takes_focus() {
        let start = StartOptions::default();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut mods: Vec<Box<dyn Module>> = vec![
            Box::new(Probe(log.clone())),
            Box::new(SmithModule::new(&start)),
        ];
        let mut active = 0;
        let req = Request::SmithLoad {
            z0: 50.0,
            z_load: C64::new(25.0, 10.0),
            toward_gen: 0.0,
            loss_db: 0.0,
            line: rf_core::Medium::default(),
        };
        route(&mut mods, &mut active, vec![req]);
        assert_eq!(active, 1);
        route(&mut mods, &mut active, vec![Request::ShowTab("Probe")]);
        assert_eq!(active, 0);
    }

    #[test]
    fn field_tab_follows_the_antennas_tab() {
        let start = StartOptions::default();
        let mut field = FieldModule::new(&start);
        let antenna = rf_core::Antenna::single(rf_core::Element::Hertzian);
        assert!(field.accept(&Request::AntennaConfig {
            antenna,
            freq_hz: 1e9
        }));
        assert_eq!(field.state().antenna, antenna);
        assert_eq!(field.state().freq_hz, 1e9);
    }

    /// Texts of one frame and where they are.
    fn frame(
        ctx: &egui::Context,
        app: &mut WavelabApp,
        events: Vec<egui::Event>,
    ) -> Vec<(egui::Pos2, String)> {
        frame_in(ctx, app, events, egui::vec2(1360.0, 880.0))
    }

    fn frame_in(
        ctx: &egui::Context,
        app: &mut WavelabApp,
        events: Vec<egui::Event>,
        size: egui::Vec2,
    ) -> Vec<(egui::Pos2, String)> {
        frame_and_wishes(ctx, app, events, size).0
    }

    fn frame_and_wishes(
        ctx: &egui::Context,
        app: &mut WavelabApp,
        events: Vec<egui::Event>,
        size: egui::Vec2,
    ) -> (Vec<(egui::Pos2, String)>, Vec<Wish>) {
        fn texts(shape: &egui::Shape, out: &mut Vec<(egui::Pos2, String)>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                egui::Shape::Text(t) => {
                    let at = t.pos + t.galley.rect.center().to_vec2();
                    out.push((at, t.galley.text().to_owned()));
                }
                _ => {}
            }
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut wishes = Vec::new();
        let mut out = ctx.run_ui(input, |ui| wishes.extend(app.show(ui)));
        out.textures_delta.clear();
        let mut all = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut all));
        (all, wishes)
    }

    #[test]
    fn a_demo_opens_with_a_click_and_with_enter() {
        let Some((i, demo)) = demos::all().iter().enumerate().next() else {
            return;
        };
        let line = Wish::Line(format!("demo {}", demo.name));
        for size in [egui::vec2(1360.0, 880.0), egui::vec2(760.0, 520.0)] {
            let ctx = egui::Context::default();
            let mut app = WavelabApp::new(&ctx, &StartOptions::default());
            app.shelf.open = true;
            let mut texts = Vec::new();
            for _ in 0..3 {
                texts = frame_in(&ctx, &mut app, vec![], size);
            }
            let at = texts.iter().find(|t| t.1 == demo.title).expect("a card").0;
            let click = |at| {
                let press = |pressed| egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                [egui::Event::PointerMoved(at), press(true), press(false)]
            };
            let mut wishes = Vec::new();
            for event in click(at) {
                wishes.extend(frame_and_wishes(&ctx, &mut app, vec![event], size).1);
            }
            assert_eq!(wishes, std::slice::from_ref(&line), "{size}");

            app.shelf.open = false;
            let texts = frame_in(&ctx, &mut app, vec![], size);
            let at = texts.iter().find(|t| t.1 == "Demos").expect("a button").0;
            for event in click(at) {
                frame_in(&ctx, &mut app, vec![event], size);
            }
            assert!(app.shelf.open);
            for _ in 0..3 {
                frame_in(&ctx, &mut app, vec![], size);
            }
            let typed = egui::Event::Text(demo.title.to_owned());
            frame_in(&ctx, &mut app, vec![typed], size);
            let enter = egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let (_, wishes) = frame_and_wishes(&ctx, &mut app, vec![enter], size);
            assert_eq!(wishes, std::slice::from_ref(&line), "{size}");

            // the texts under the tab, and a button there
            app.shelf.show(Some(i));
            frame_in(&ctx, &mut app, vec![], size);
            let texts = frame_in(&ctx, &mut app, vec![], size);
            assert!(!app.shelf.open);
            let inside = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            for word in [demo.title, "Back", "Next", "End demos", "Hide"] {
                let at = texts.iter().find(|t| t.1 == word).expect(word).0;
                assert!(inside.contains(at), "{word} at {at}, {size}");
            }

            // a command in them runs in its own tab
            let tried = demos::tests::tried(demo);
            let link = texts.iter().find(|t| tried.contains(&t.1.as_str()));
            let Some((at, line)) = link else { continue };
            app.go((demo.tab + 1) % 7);
            let mut wishes = Vec::new();
            for event in click(*at) {
                wishes.extend(frame_and_wishes(&ctx, &mut app, vec![event], size).1);
            }
            assert_eq!(wishes.len(), 2, "{wishes:?}");
            assert_eq!(wishes[1], Wish::Line(line.clone()));
        }
    }

    #[test]
    fn settings_change_the_readouts() {
        let ctx = egui::Context::default();
        let mut app = WavelabApp::new(&ctx, &StartOptions::default());
        let mut click = |what: &str| {
            let all = frame(&ctx, &mut app, vec![]);
            let at = all.iter().find(|t| t.1 == what).expect(what).0;
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for e in [egui::Event::PointerMoved(at), press(true), press(false)] {
                frame(&ctx, &mut app, vec![e]);
            }
            // a window takes a frame or two to appear
            frame(&ctx, &mut app, vec![]);
            let all = frame(&ctx, &mut app, vec![]);
            move |text: &str| all.iter().any(|t| t.1 == text)
        };
        // the load 100 + j50 Ω, and the box that sets Z0: input stays as it is
        let seen = click("Settings");
        assert!(seen("Number notation") && seen("100.0 + j50.00 Ω") && seen("50.0"));
        let seen = click("Scientific");
        assert!(seen("1.000×10² + j5.000×10¹ Ω") && seen("50.0"));
        let seen = click("Engineering");
        assert!(seen("400.0×10⁻³ + j200.0×10⁻³") && seen("100.0 + j50.00 Ω"));
        let seen = click("Automatic");
        assert!(seen("100.0 + j50.00 Ω"));
    }

    fn escape() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Windows first, then the chart.
    #[test]
    fn escape_closes_a_window_before_a_construction() {
        let ctx = egui::Context::default();
        let start = StartOptions::from_pairs([("example", "3")]);
        let mut app = WavelabApp::new(&ctx, &start);
        (app.styling, app.setting) = (true, true);
        let over = || egui::Event::PointerMoved(egui::pos2(560.0, 300.0));
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![over()]);
        }
        let built = |app: &WavelabApp| {
            let state = app.tables().unwrap();
            state["smith"]["construction"]["kind"].as_str() == Some("single-stub")
        };
        let mut open = 2;
        while open > 0 {
            frame(&ctx, &mut app, vec![over(), escape()]);
            open -= 1;
            assert_eq!(usize::from(app.styling) + usize::from(app.setting), open);
            assert!(built(&app));
            frame(&ctx, &mut app, vec![over()]);
        }
        frame(&ctx, &mut app, vec![over(), escape()]);
        assert!(!built(&app));
    }

    /// In a narrow window one panel makes room for the other.
    #[test]
    fn panels_leave_the_view_its_room() {
        let shown = |width: f32, line: &str| {
            let ctx = egui::Context::default();
            let start = StartOptions::from_pairs([("tab", "line")]);
            let mut app = WavelabApp::new(&ctx, &start);
            let mut all = app.tables().unwrap();
            for word in line.split_whitespace() {
                let (panel, on) = word.split_once('=').unwrap();
                all["line"][panel] = Value::Boolean(on == "on");
            }
            app.take(all).unwrap();
            let mut texts = Vec::new();
            // it follows the window
            for width in [1360.0, width] {
                for _ in 0..3 {
                    texts = frame_in(&ctx, &mut app, vec![], egui::vec2(width, 520.0));
                }
            }
            let has = |what: &str| texts.iter().any(|t| t.1 == what);
            (has("Generator"), has("Circuit"))
        };
        assert_eq!(shown(1360.0, ""), (true, true));
        assert_eq!(shown(760.0, ""), (true, false));
        assert_eq!(shown(760.0, "readout_panel=on"), (false, true));
        assert_eq!(shown(760.0, "controls_panel=on"), (true, false));
        assert_eq!(shown(900.0, ""), (true, true), "room enough");
        assert_eq!(shown(590.0, ""), (false, false));
        assert_eq!(shown(1360.0, "readout_panel=off"), (true, false));
        assert_eq!(
            shown(760.0, "readout_panel=on controls_panel=on"),
            (true, true),
            "both asked for"
        );
    }

    /// The buttons at the right end keep their order when they wrap.
    #[test]
    fn the_top_bar_keeps_its_order() {
        for width in [1360.0, 900.0, 760.0, 600.0] {
            let ctx = egui::Context::default();
            let mut app = WavelabApp::new(&ctx, &StartOptions::default());
            let mut all = Vec::new();
            for _ in 0..3 {
                all = frame_in(&ctx, &mut app, vec![], egui::vec2(width, 520.0));
            }
            let at = |what: &str| all.iter().find(|t| t.1 == what).expect(what).0;
            let places = ["Console", "Settings", "Render"].map(at);
            assert!(places
                .iter()
                .all(|p| p.y == places[0].y && p.x > 0.0 && p.x < width));
            assert!(
                places.windows(2).all(|w| w[0].x < w[1].x),
                "{width}: {places:?}"
            );
        }
    }

    #[test]
    fn options_parse() {
        let o = StartOptions::from_args(
            [
                "--tab", "field", "--preset", "3", "--cam", "30,-10", "--view", "Top",
            ]
            .into_iter()
            .map(String::from),
        );
        assert_eq!(o.cam, Some((30.0, -10.0)));
        assert_eq!(o.view.as_deref(), Some("top"));
        assert_eq!(o.preset_for("Field 3-D"), Some(3));
        assert_eq!(o.preset_for("Antennas"), None);
        assert_eq!(o.view_for("Antennas"), None);
        assert!(StartOptions::default().targets("Antennas"));
        let sci = StartOptions::from_pairs([("notation", "Sci")]);
        assert_eq!(sci.notation, Some(Notation::Scientific));
    }

    #[test]
    fn url_and_flags_agree() {
        // ?tab=Field&preset=3&view=iso&time=0.3&cam=30,-10&layers=slice,flow
        let url = StartOptions::from_pairs([
            ("cam", "30,-10"),
            ("layers", "slice, flow"),
            ("preset", "3"),
            ("tab", "Field"),
            ("theme", "light"),
            ("time", "0.3"),
            ("view", "iso"),
        ]);
        let flags = "--tab field --preset 3 --view iso --time 0.3 \
                     --cam 30,-10 --layers slice,flow --theme light";
        let flags = StartOptions::from_args(flags.split_whitespace().map(String::from));
        assert_eq!(url, flags);
        assert_eq!(url.time, Some(0.3));
        assert_eq!(url.theme, Some(egui::Theme::Light));
        assert_eq!(url.layers.as_deref().map(<[_]>::len), Some(2));
    }

    #[test]
    fn render_flags_reach_the_style() {
        let flags = "--look golden --bg #ffffff,#d0e0f0 --sun -30,12 --ambient 0.4 --bare on \
                     --set levels=6+12 --set show=db --steer 30 --shot a/B.png --size 396x300 \
                     --scale 6 --tab ultra";
        let o = StartOptions::from_args(flags.split_whitespace().map(String::from));
        let s = o.style();
        assert_eq!((s.look, s.sun.follow), (Look::Golden, false));
        assert_eq!((s.sun.azimuth, s.sun.elevation), (-30.0, 12.0));
        assert_eq!((s.sun.ambient, s.detail), (0.4, 4.0));
        assert!(matches!(s.back, Background::Gradient(..)) && s.quiet && s.bare);
        assert_eq!((o.size, o.scale), (Some([396.0, 300.0]), Some(6.0)));
        assert_eq!(o.shot.as_deref(), Some("a/B.png"), "case kept");
        assert_eq!(o.settings_for("Ultrasound").len(), 2);
        assert!(o.settings_for("Antennas").is_empty());
        assert_eq!(StartOptions::default().style(), RenderStyle::default());
        // a sun alone keeps the theme colours
        let o = StartOptions::from_pairs([("sun", "10,20"), ("bg", "teal"), ("size", "9x9")]);
        assert!(!o.style().restyled() && !o.style().sun.follow && o.size.is_none());
    }

    #[test]
    fn bad_url_values_are_ignored() {
        let o = StartOptions::from_pairs([
            ("time", "NaN"),
            ("cam", "inf,2"),
            ("preset", "-1"),
            ("example", "x"),
            ("theme", "blue"),
            ("notation", "roman"),
            ("utm_source", "notes"),
        ]);
        assert_eq!(o, StartOptions::default());
        // past the end: still opens
        for tab in ["smith", "waves", "trans", "ant", "field", "nowhere", ""] {
            let ctx = egui::Context::default();
            let o = StartOptions::from_pairs([("tab", tab), ("preset", "99"), ("example", "99")]);
            WavelabApp::new(&ctx, &o);
        }
    }

    #[test]
    fn bad_values_of_options_are_refused() {
        for (key, value, want) in [
            ("size", "100x100", "120 to 8192"),
            ("size", "big", "1360x880"),
            ("theme", "drak", "dark or light"),
            ("preset", "x", "number of an example"),
            ("example", "-1", "number of an example"),
            ("scale", "40", "0.5 to 16"),
            ("time", "nan", "seconds"),
            ("cam", "30", "two angles"),
            ("sun", "a,b", "two angles"),
            ("look", "pretty", "paper"),
            ("bg", "x", "#rrggbb"),
            ("ambient", "2", "0 to 1"),
            ("notation", "roman", "engineering"),
            ("steer", "91", "-90 to 90"),
            ("set", "levels", "NAME=VALUE"),
            ("bare", "perhaps", "on or off"),
        ] {
            let e = StartOptions::refuse([("tab", "line"), (key, value)]).unwrap_err();
            assert!(
                e.starts_with(&format!("--{key} does not take {value}")),
                "{e}"
            );
            assert!(e.contains(want), "{e}");
        }
        let good = [
            ("tab", "line"),
            ("preset", "0"),
            ("example", "0"),
            ("bare", "off"),
            ("theme", "Dark"),
            ("size", "120x8192"),
            ("time", "0"),
        ];
        StartOptions::refuse(good).unwrap();
        let check =
            |pairs: &[(&str, &str)]| StartOptions::from_pairs(pairs.iter().copied()).check();
        check(&good).unwrap();
        assert!(check(&[("preset", "1")])
            .unwrap_err()
            .contains("needs --tab"));
        assert!(check(&[("example", "999")]).unwrap_err().contains("0 to"));
        assert!(check(&[("view", "3d")])
            .unwrap_err()
            .contains("needs --tab"));
        for (tab, view, want) in [
            ("field", "sideways", "Views: front, top, side, iso"),
            ("ultra", "x", "beam"),
            ("smith", "3d", "takes no --view"),
            ("ant", "wav", "wave"),
            ("ant", "3d", ""),
            ("ultra", "imag", ""),
            ("line", "parts", ""),
        ] {
            let said = check(&[("tab", tab), ("view", view)])
                .err()
                .unwrap_or_default();
            assert!(
                said.contains(want) && said.is_empty() == want.is_empty(),
                "{said}"
            );
        }
        assert!(check(&[("tab", "line"), ("preset", "999")])
            .unwrap_err()
            .contains("0 to"));
        let file = std::env::temp_dir().join(format!("wavelab-font-{}", std::process::id()));
        std::fs::write(&file, "not a font").unwrap();
        let name = file.display().to_string();
        assert!(check(&[("font", &name)])
            .unwrap_err()
            .contains("is not a font"));
        std::fs::write(&file, "").unwrap();
        assert!(check(&[("font", &name)])
            .unwrap_err()
            .contains("is not a font"));
        std::fs::remove_file(&file).unwrap();
        assert!(check(&[("font", &name)])
            .unwrap_err()
            .contains("could not read"));
    }

    #[test]
    fn preset_and_view_reach_one_tab() {
        let start = StartOptions::from_pairs([("tab", "field"), ("preset", "0"), ("view", "3d")]);
        let plain = StartOptions::from_pairs([("tab", "field")]);
        let about = |o: &StartOptions| {
            (
                MediaModule::new(o).frame.about,
                LineModule::new(o).frame.about,
                AntennaModule::new(o).frame.about,
            )
        };
        assert_eq!(about(&start), about(&plain));
    }

    /// Runs until egui asks for no frame.
    fn frames_until_idle(app: &mut WavelabApp, ctx: &egui::Context) -> Option<usize> {
        for k in 0..200 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 880.0),
                )),
                time: Some(k as f64 / 60.0),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| drop(app.show(ui)));
            let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            out.shapes.clear();
            out.drop_without_applying_deltas();
            if delay == std::time::Duration::MAX {
                return Some(k);
            }
        }
        None
    }

    #[test]
    fn paused_tabs_stop_repainting() {
        for tab in ["smith", "waves", "trans", "ant", "field", "ultra"] {
            let ctx = egui::Context::default();
            let start = StartOptions::from_pairs([("tab", tab), ("time", "0.3")]);
            let mut app = WavelabApp::new(&ctx, &start);
            let n = frames_until_idle(&mut app, &ctx);
            assert!(n.is_some_and(|n| n < 60), "{tab}: {n:?}");
        }
        // a running clock keeps going
        let ctx = egui::Context::default();
        let mut app = WavelabApp::new(&ctx, &StartOptions::from_pairs([("tab", "waves")]));
        assert_eq!(frames_until_idle(&mut app, &ctx), None);
    }
}
