//! The tab's state: what is set, what runs and what came out.

use egui::Ui;
use lab_ui::{fmt, Palette, Preset};
use parts::{Part, Port, Scene, Shape};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::array_view::ArrayView;
use crate::pattern_view::PatternView;
use crate::scene_view::{there, News, SceneView};
use crate::settings::{fits, held, CHANGES, COUNT, MOST, RUNS};
use crate::setup::{board, ground, Setup, View};
use crate::solid::reach;
use crate::study_view::{span, unit, Change, Going, Study, StudyView};
use crate::work::{self, Cost, Job, Solved};
use crate::{bodies, panels};

/// What a button asks for: a console command, so that both do the same.
pub type Wishes = Vec<String>;

/// Kinds of part that one can add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    Can,
    Block,
    Mic,
}

impl New {
    pub const WORDS: [(New, &'static str); 3] = [
        (New::Can, "can"),
        (New::Block, "block"),
        (New::Mic, "microphone"),
    ];
}

#[derive(Default)]
pub struct Lab {
    pub setup: Setup,
    pub scene: SceneView,
    pub(crate) pattern: PatternView,
    pub(crate) array: ArrayView,
    pub(crate) study: StudyView,
    solving: Option<Arc<Job<Solved>>>,
    solved: Option<Arc<Solved>>,
    /// Why the last solve gave nothing.
    failed: Option<String>,
    /// What the last import found, guessed and left out, and the file.
    pub(crate) notes: Vec<String>,
    source: String,
    /// The notes are on show.
    pub(crate) reading: bool,
}

/// Air under a body from a file that is thinner rings; metres.
const THIN_GAP: f64 = 0.3e-3;
/// Less than this and a can or a block stands on the board.
const STANDS: f64 = 0.05e-3;
/// Narrower parts do no harm with a gap.
const NARROW: f64 = 3e-3;

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Lab {
    /// Take over what a run has finished.
    pub fn collect(&mut self) {
        if let Some(end) = self.solving.as_ref().and_then(|j| j.ended()) {
            self.solving = None;
            match end {
                Ok(s) => {
                    work::publish(&s);
                    self.solved = Some(s);
                    self.failed = None;
                }
                Err(e) if e == sound_solver::Stop::WORDS => self.failed = None,
                Err(e) => self.failed = Some(e),
            }
        }
        self.study.collect(&self.setup);
        let inputs = self.setup.inputs();
        if self.solved.as_ref().is_none_or(|s| s.inputs != inputs) {
            if let Some(s) = work::found(&inputs) {
                self.solved = Some(s);
            }
        }
    }

    /// Results for exactly what is set now.
    pub(crate) fn current(&self) -> Option<&Arc<Solved>> {
        let inputs = self.setup.inputs();
        self.solved.as_ref().filter(|s| s.inputs == inputs)
    }

    /// Results, whether they still hold or not.
    pub(crate) fn last(&self) -> Option<(&Arc<Solved>, bool)> {
        let s = self.solved.as_ref()?;
        Some((s, s.inputs == self.setup.inputs()))
    }

    pub(crate) fn running(&self) -> Option<&Arc<Job<Solved>>> {
        self.solving.as_ref()
    }

    /// Unknowns, memory and time of the next solve; counted once there is a mesh.
    pub(crate) fn cost(&self) -> Cost {
        let known = self.current().map(|s| s.mesh.nodes.len());
        let n = known.unwrap_or_else(|| work::expected(&self.setup.scene, &self.setup.detail()));
        work::cost(n, self.setup.scene.ports.len(), self.setup.method)
    }

    /// Start to solve what is set now.
    pub fn solve(&mut self) -> Result<Arc<Job<Solved>>, String> {
        self.collect();
        if self.solving.is_some() {
            return Err("A solve is running already. `stop` ends it.".into());
        }
        if self.setup.scene.ports.is_empty() {
            return Err("There is no microphone to solve for. Try: part add microphone".into());
        }
        let inputs = self.setup.inputs();
        let job = Job::start("solve", move |job| {
            work::solve(&inputs, &|p| job.tell(p), &job.stop)
        })?;
        self.failed = None;
        self.solving = Some(job.clone());
        Ok(job)
    }

    pub fn stop(&mut self) {
        self.study.stop();
        if let Some(job) = &self.solving {
            job.stop.stop();
        }
    }

    /// State of the results in one line.
    pub(crate) fn news(&self) -> News {
        let quiet = |text: String| News {
            text,
            strong: false,
            done: None,
        };
        let loud = |text: String| News {
            strong: true,
            ..quiet(text)
        };
        if let Some(job) = &self.solving {
            let p = job.progress();
            return News {
                text: format!("Solving: {}", job.words()),
                strong: true,
                done: Some(p.map_or(0.0, |p| p.done)),
            };
        }
        if let Some(e) = &self.failed {
            return loud(format!("Could not solve: {e}"));
        }
        match self.last() {
            None => quiet("Not solved yet: press Solve".into()),
            Some((_, false)) => loud("Changed since the last solve: press Solve again".into()),
            Some((s, true)) => quiet(format!(
                "Solved: {} unknowns in {}",
                s.mesh.nodes.len(),
                seconds(s.took)
            )),
        }
    }

    /// Save the patterns, or the runs of the last study; what to say about it.
    pub fn export(&mut self, file: &Path, study: bool) -> Result<String, String> {
        self.collect();
        if study {
            let text = self.study.csv();
            let text = text.ok_or("There is no finished study to save. Try: sweep")?;
            if file.extension().is_none_or(|e| e != "csv") {
                return Err("A study is saved as .csv.".into());
            }
            std::fs::write(file, text)
                .map_err(|e| format!("{} could not be written: {e}", file.display()))?;
            return Ok(format!("Saved {} (the runs of the study)", file.display()));
        }
        let solved = match self.last() {
            None => return Err("Nothing is solved yet. Run `solve` first.".into()),
            Some((_, false)) => {
                let e = "The results are old: something changed since. Run `solve` first.";
                return Err(e.into());
            }
            Some((s, true)) => s,
        };
        let p = &solved.patterns;
        p.save(file)?;
        Ok(format!(
            "Saved {} ({}, {} directions, {})",
            file.display(),
            panels::microphones(p.names.len()),
            fmt::thousands(p.directions.count()),
            fmt::si(p.frequencies[0], "Hz")
        ))
    }

    /// Take over a board or a body; what came in, and what was left out or guessed.
    ///
    /// `one`: a KiCad board with all its 3-D models as a single body, drawn by KiCad itself.
    pub fn import(&mut self, file: &Path, one: bool) -> Result<(String, Vec<String>), String> {
        let (text, notes) = self.take_in(file, one)?;
        self.notes = first_things_first(notes);
        self.source = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.reading = !self.notes.is_empty();
        Ok((text, self.notes.clone()))
    }

    fn take_in(&mut self, file: &Path, one: bool) -> Result<(String, Vec<String>), String> {
        let ending = file.extension().map(|e| e.to_string_lossy().to_lowercase());
        let whole = ending.as_deref() == Some("kicad_pcb");
        if one {
            if !whole {
                return Err("`whole` is for a KiCad board (.kicad_pcb).".into());
            }
            let (mut scene, mut notes) = parts::import::body(file)?;
            let text = "KiCad's models of round cans are as high as they are wide, which is too low for most. \
                        In one body their height cannot be changed: import without `whole` for that.";
            notes.insert(0, text.into());
            for p in &mut scene.parts {
                if let Shape::Body { surface, file, .. } = &mut p.shape {
                    settle_file(file, surface);
                }
            }
            tidy(&mut scene);
            let mics = panels::microphones(scene.ports.len());
            self.put(scene);
            let text = format!("Read {} as one body, {mics}.", file.display());
            return Ok((text, notes));
        }
        let (mut scene, mut notes) = parts::import::load(file)?;
        if whole {
            tidy(&mut scene);
            let n = scene.parts.len().saturating_sub(1);
            let mics = scene.ports.len();
            if board(&scene).is_none() {
                return Err(format!("{} holds no board.", file.display()));
            }
            if n + mics >= MOST {
                return Err(format!("{} has more than {MOST} parts.", file.display()));
            }
            let kept = held(&scene)?;
            notes.splice(0..0, cut_sizes(&scene, &kept));
            self.put(kept);
            let parts = if n == 1 { "part" } else { "parts" };
            let mics = panels::microphones(mics);
            let text = format!("Read {}: {n} {parts}, {mics}.", file.display());
            return Ok((text, notes));
        }
        let mut part = scene.parts.pop().ok_or("The file holds no body.")?;
        if let Shape::Body { surface, file, .. } = &mut part.shape {
            settle_file(file, surface);
        }
        let own = crate::OWN.contains(&part.name.as_str());
        if own || there(&self.setup.scene, &part.name) || !fits(&part.name) {
            part.name = self.free_name("body");
        }
        self.check_name(&part.name)?;
        [part.x, part.y] = self.room();
        let name = part.name.clone();
        self.setup.scene.parts.push(part);
        self.changed(&name);
        Ok((format!("Added {name} from {}.", file.display()), notes))
    }

    // Studies

    /// Go through steps: `NAME FROM TO [COUNT]` or `NAME ±SIZE [COUNT]`, one or two sizes; without
    /// words as set in the panel.
    pub fn sweep(&mut self, words: &[&str]) -> Result<Arc<Going>, String> {
        let mut study = Study {
            random: false,
            ..self.setup.study.clone()
        };
        if !words.is_empty() {
            study.sizes = steps(&self.setup, words)?;
        }
        self.study_of(study)
    }

    /// Change sizes at random: `[RUNS] NAME=SPREAD …`.
    pub fn monte(&mut self, words: &[&str]) -> Result<Arc<Going>, String> {
        let mut study = Study {
            random: true,
            ..self.setup.study.clone()
        };
        let mut sizes = Vec::new();
        for (i, word) in words.iter().enumerate() {
            if let (0, Ok(n)) = (i, word.parse::<usize>()) {
                if !RUNS.contains(&n) {
                    return Err(format!(
                        "There can be {} to {} runs; got {n}",
                        RUNS.start(),
                        RUNS.end()
                    ));
                }
                study.runs = n;
                continue;
            }
            let (name, value) = word
                .split_once('=')
                .ok_or_else(|| format!("Write a size and its spread as c1.x=0.5mm; got {word}"))?;
            if name == "seed" {
                study.seed = value
                    .parse()
                    .map_err(|_| format!("seed is a whole number; got {value}"))?;
                continue;
            }
            let spread = number(name, value.trim_start_matches(['±', '+', '-']))?;
            sizes.push(Change {
                spread,
                ..Change::near(name, now(&self.setup, name))
            });
        }
        if !sizes.is_empty() {
            study.sizes = sizes;
        }
        self.study_of(study)
    }

    fn study_of(&mut self, study: Study) -> Result<Arc<Going>, String> {
        if study.sizes.len() > CHANGES {
            return Err(format!("A study changes at most {CHANGES} sizes."));
        }
        let before = std::mem::replace(&mut self.setup.study, study);
        let going = self.study.start(&self.setup);
        if going.is_err() {
            self.setup.study = before;
        } else {
            self.setup.view = View::Study;
        }
        going
    }

    /// The command that does what the panel's Run does.
    pub(crate) fn study_line(&self) -> String {
        let s = &self.setup.study;
        let text = |name: &str, x: f64| {
            let (_, shown, per) = unit(name);
            let n = format!("{:.6}", x / per);
            let n = n.trim_end_matches('0').trim_end_matches('.');
            format!("{n}{}", shown.replace('°', "deg").replace("degC", ""))
        };
        let mut out = if s.random {
            format!("monte {}", s.runs)
        } else {
            "sweep".to_owned()
        };
        for c in &s.sizes {
            let n = &c.name;
            out += &if s.random {
                format!(" {n}={}", text(n, c.spread))
            } else {
                format!(" {n} {} {} {}", text(n, c.from), text(n, c.to), c.count)
            };
        }
        if s.random {
            out += &format!(" seed={}", s.seed);
        }
        out
    }

    /// What will make the results wrong, a sentence each.
    ///
    /// Measured by the solver's tests: a block 0.1 mm over a board changes the far field by up to
    /// 0.75 dB if it is 3.5 mm wide and by 11 dB at 7 mm, where the gap resonates.
    pub fn warnings(&self) -> Vec<String> {
        let scene = &self.setup.scene;
        if board(scene).is_none() {
            return Vec::new();
        }
        let thin = |p: &&Part| {
            let (width, always) = match &p.shape {
                Shape::Board { .. } => return false,
                Shape::Can { diameter, .. } => (*diameter, false),
                Shape::Block { width, depth, .. } => (width.min(*depth), false),
                Shape::Body { surface, scale, .. } => {
                    let [x, y] = reach(surface, *scale);
                    (2.0 * x.min(y), true)
                }
            };
            p.on && width > NARROW && p.lift < THIN_GAP && (always || p.lift > STANDS)
        };
        let say = |p: &Part| {
            let gap = if matches!(p.shape, Shape::Body { .. }) {
                p.lift.max(1e-4)
            } else {
                p.lift
            };
            format!(
                "{} hangs {} mm over the board. Air this thin resonates and makes the sound wrong, by up to \
                 11 dB. Put a block or a can that stands on the board in its place, or read the whole board \
                 as one body: import FILE whole",
                p.name,
                fmt::sig(gap * 1e3, 2)
            )
        };
        scene.parts.iter().filter(thin).map(say).collect()
    }

    // Parts

    /// A name nobody has: `c4` after `c3`.
    fn free_name(&self, stem: &str) -> String {
        let taken = |n: &String| there(&self.setup.scene, n);
        let names = (1..).map(|i| format!("{stem}{i}"));
        names.into_iter().find(|n| !taken(n)).unwrap_or_default()
    }

    fn check_name(&self, name: &str) -> Result<(), String> {
        if !fits(name) {
            return Err(format!(
                "\"{name}\" is no name for a part: letters, digits, - and _ only, a letter first."
            ));
        }
        if there(&self.setup.scene, name) {
            return Err(format!("There is a part {name} already."));
        }
        if crate::OWN.contains(&name) {
            return Err(format!("{name} is the name of a setting. Take another."));
        }
        if self.setup.scene.parts.len() + self.setup.scene.ports.len() >= MOST {
            return Err(format!("A scene has at most {MOST} parts and microphones."));
        }
        Ok(())
    }

    /// Add a part; its name. `at` in metres, or where there is room.
    pub fn add(
        &mut self,
        kind: New,
        name: Option<&str>,
        at: Option<[f64; 2]>,
    ) -> Result<String, String> {
        let stem = match kind {
            New::Can => "c",
            New::Block => "b",
            New::Mic => "m",
        };
        let name = name.map_or_else(|| self.free_name(stem), str::to_owned);
        self.check_name(&name)?;
        let [x, y] = at.unwrap_or_else(|| self.room());
        let shape = match kind {
            New::Can => Shape::Can {
                diameter: 0.0125,
                height: 0.02,
            },
            New::Block => Shape::Block {
                width: 0.012,
                depth: 0.008,
                height: 0.005,
            },
            New::Mic => {
                self.setup.scene.ports.push(Port {
                    name: name.clone(),
                    x,
                    y,
                    radius: 0.5e-3,
                    bottom: false,
                });
                self.changed(&name);
                return Ok(name);
            }
        };
        self.setup.scene.parts.push(Part::new(&name, shape, x, y));
        self.changed(&name);
        Ok(name)
    }

    /// The first place on a grid that is far from every part.
    fn room(&self) -> [f64; 2] {
        let Some((mid, size)) = ground(&self.setup.scene) else {
            return [0.0; 2];
        };
        let scene = &self.setup.scene;
        let far = |at: [f64; 2]| {
            let parts = scene
                .parts
                .iter()
                .filter(|p| !matches!(p.shape, Shape::Board { .. }));
            let ports = scene.ports.iter().map(|p| (p.x - at[0]).hypot(p.y - at[1]));
            let parts = parts.map(|p| (p.x - at[0]).hypot(p.y - at[1]));
            parts.chain(ports).fold(f64::INFINITY, f64::min)
        };
        let cells = (0..=6).flat_map(|j| (0..=6).map(move |i| (i, j)));
        let spots = cells.map(|(i, j)| {
            let at = |k: usize, mid: f64, n: i32| {
                let x = mid + 0.8 * size[k] * (f64::from(n) / 6.0 - 0.5);
                (x * 1e4).round() / 1e4
            };
            [at(0, mid[0], i), at(1, mid[1], j)]
        });
        let best = spots
            .map(|at| (far(at), at))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        best.map_or(mid, |b| b.1)
    }

    /// Another like `name`, beside it.
    pub fn copy(&mut self, name: &str, new: Option<&str>) -> Result<String, String> {
        let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let stem = if stem.is_empty() { "p" } else { stem };
        let free = new.map_or_else(|| self.free_name(stem), str::to_owned);
        let scene = &self.setup.scene;
        let part = scene.parts.iter().find(|p| p.name == name).cloned();
        let port = scene.ports.iter().find(|p| p.name == name).cloned();
        self.check_name(&free)?;
        let shift = 0.005;
        match (part, port) {
            (Some(p), _) if matches!(p.shape, Shape::Board { .. }) => {
                return Err("There can be one board only.".into());
            }
            (Some(p), _) => {
                let wide = match &p.shape {
                    Shape::Can { diameter, .. } => *diameter,
                    Shape::Block { width, .. } => *width,
                    _ => 0.01,
                };
                let x = ((p.x + wide + 1e-3) * 1e4).round() / 1e4;
                let p = Part {
                    name: free.clone(),
                    x,
                    ..p
                };
                self.setup.scene.parts.push(p);
            }
            (_, Some(p)) => {
                let x = ((p.x + shift) * 1e4).round() / 1e4;
                let p = Port {
                    name: free.clone(),
                    x,
                    ..p
                };
                self.setup.scene.ports.push(p);
            }
            _ => return Err(self.no_part(name)),
        }
        self.changed(&free);
        Ok(free)
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let scene = &mut self.setup.scene;
        let before = scene.parts.len() + scene.ports.len();
        let is_board = |p: &Part| matches!(p.shape, Shape::Board { .. });
        if scene.parts.iter().any(|p| p.name == name && is_board(p)) {
            return Err("The board stays: everything stands on it.".into());
        }
        scene.parts.retain(|p| p.name != name);
        scene.ports.retain(|p| p.name != name);
        if scene.parts.len() + scene.ports.len() == before {
            return Err(self.no_part(name));
        }
        self.setup.settle();
        if self.scene.chosen.as_deref() == Some(name) {
            self.scene.chosen = None;
        }
        Ok(())
    }

    /// Every part and microphone with its place.
    pub fn list(&self) -> String {
        let scene = &self.setup.scene;
        let mm = |x: f64| fmt::fixed(x * 1e3, 2);
        let parts = scene.parts.iter().map(|p| {
            let off = if p.on { "" } else { "   off" };
            (p.name.clone(), p.x, p.y, panels::sizes(p) + off)
        });
        let ports = scene
            .ports
            .iter()
            .map(|p| (p.name.clone(), p.x, p.y, "microphone".into()));
        let rows: Vec<(String, f64, f64, String)> = parts.chain(ports).collect();
        let wide = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
        let line = |(n, x, y, what): &(String, f64, f64, String)| {
            format!("{n:<wide$}  x {:>7}  y {:>7} mm  {what}", mm(*x), mm(*y))
        };
        rows.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    fn no_part(&self, name: &str) -> String {
        let scene = &self.setup.scene;
        let names = scene.parts.iter().map(|p| p.name.as_str());
        let names: Vec<_> = names
            .chain(scene.ports.iter().map(|p| p.name.as_str()))
            .collect();
        let more = if names.len() > 12 { ", …" } else { "" };
        let names = names.into_iter().take(12).collect::<Vec<_>>().join(", ");
        format!("There is no part {name}. There are: {names}{more}")
    }

    fn changed(&mut self, name: &str) {
        self.setup.settle();
        self.scene.chosen = Some(name.to_owned());
    }

    /// Load an example. The notes of an earlier import are about another scene, so they go.
    pub fn open(&mut self, example: &Preset<Setup>) {
        (example.apply)(&mut self.setup);
        self.scene.chosen = None;
        self.notes.clear();
    }

    /// Another scene in place of this one.
    fn put(&mut self, scene: Scene) {
        self.setup.show_scene(scene);
        self.scene.chosen = None;
    }

    // Window

    /// Left panel.
    pub fn controls(&mut self, ui: &mut Ui, wishes: &mut Wishes) {
        panels::controls(ui, self, wishes);
    }

    pub fn readout(&mut self, ui: &mut Ui) {
        panels::readout(ui, self);
    }

    /// The sentences of an import, over the view until somebody has read them.
    fn show_notes(&mut self, ui: &Ui) {
        if Palette::of(ui).look.quiet || self.notes.is_empty() {
            return;
        }
        let view = ui.available_rect_before_wrap();
        let title = format!("Notes on {}", self.source);
        egui::Window::new(title)
            .id(egui::Id::unique("acoustics import notes"))
            .open(&mut self.reading)
            .default_pos(view.min + egui::vec2(12.0, 60.0))
            .default_width((view.width() - 60.0).clamp(220.0, 520.0))
            .collapsible(false)
            .show(ui.ctx(), |ui| {
                let tall = (view.height() - 150.0).max(80.0);
                egui::ScrollArea::vertical()
                    .max_height(tall)
                    .show(ui, |ui| {
                        for n in &self.notes {
                            ui.horizontal_top(|ui| {
                                ui.label("•");
                                ui.add(egui::Label::new(n).wrap().selectable(true));
                            });
                        }
                    });
            });
    }

    /// The view between the panels.
    pub fn show(&mut self, ui: &mut Ui) {
        self.collect();
        if self.solving.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        let news = self.news();
        let solved = self.current().cloned();
        self.show_notes(ui);
        match self.setup.view {
            View::Scene => self.scene.show(ui, &mut self.setup, solved.as_ref(), &news),
            View::Study => self.study.show(ui, &self.setup),
            view => {
                let Some((s, fresh)) = self.last() else {
                    return nothing(ui, &news);
                };
                let p = s.patterns.clone();
                if !fresh || news.done.is_some() {
                    banner(ui, &news, fresh);
                }
                if view == View::Pattern {
                    self.pattern.show(ui, &mut self.setup, &p, fresh);
                } else {
                    self.array.show(ui, &mut self.setup, &p, fresh);
                }
            }
        }
    }
}

/// A view without results.
fn nothing(ui: &mut Ui, news: &News) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, egui::Sense::hover());
    let pal = Palette::of(ui);
    let font = egui::FontId::proportional(14.0);
    let color = if news.strong { pal.mark } else { pal.weak };
    let p = ui.painter();
    let galley = p.layout(news.text.clone(), font, color, rect.width() - 20.0);
    p.galley(rect.center() - 0.5 * galley.size(), galley, color);
    if let Some(done) = news.done {
        let size = egui::vec2(rect.width().min(220.0), 5.0);
        let bar = egui::Rect::from_center_size(rect.center() + egui::vec2(0.0, 22.0), size);
        p.rect_filled(bar, 2.0, Palette::fade(pal.weak, 0.35));
        let part = bar.with_max_x(bar.left() + bar.width() * done.clamp(0.0, 1.0));
        p.rect_filled(part, 2.0, pal.mark);
    }
}

/// Says over a view that its results are not those of what is set.
fn banner(ui: &mut Ui, news: &News, fresh: bool) {
    let pal = Palette::of(ui);
    let old = if fresh {
        ""
    } else {
        "Old results, drawn grey. "
    };
    ui.label(egui::RichText::new(format!("{old}{}", news.text)).color(pal.mark));
}

/// The whole path, so that the file is found from wherever the project is opened.
fn settle_file(file: &mut String, surface: &Arc<parts::Mesh>) {
    let whole = std::path::absolute(&*file).map(|p| p.to_string_lossy().into_owned());
    *file = whole.unwrap_or_else(|_| file.clone());
    bodies::keep(file, surface.clone());
}

/// The heights of the cans matter most: that note comes first.
fn first_things_first(mut notes: Vec<String>) -> Vec<String> {
    let rank = |n: &String| match n {
        n if n.contains("as high as they are wide") => 0,
        n if n.contains("measure yours") || n.contains("Measure it") => 1,
        _ => 2,
    };
    notes.sort_by_key(rank);
    if notes.first().is_some_and(|n| rank(n) < 2) {
        let n = notes.iter().take_while(|n| rank(n) < 2).count();
        let text = "Measure your cans and type their height, such as: set acoustics.c1.height 20mm";
        notes.insert(n, text.into());
    }
    notes
}

/// Says which sizes had to change so that the settings can hold them.
fn cut_sizes(scene: &Scene, kept: &Scene) -> Option<String> {
    let mut cut = Vec::new();
    for p in scene.parts.iter().filter(|p| p.on) {
        let Some(q) = kept.parts.iter().find(|q| q.name == p.name) else {
            continue;
        };
        let (mut old, mut new) = (p.clone(), q.clone());
        for ((size, was), (_, is)) in old.sizes().into_iter().zip(new.sizes()) {
            if (*was - *is).abs() > 1e-9 {
                let [was, is] = [*was, *is].map(|x| fmt::sig(x * 1e3, 3));
                cut.push(format!("{}.{size} {was} to {is} mm", p.name));
            }
        }
    }
    (!cut.is_empty()).then(|| {
        format!(
            "Beyond the range of its setting, so it was changed: {}.",
            cut.join(", ")
        )
    })
}

/// Names that settings can have, no two the same.
fn tidy(scene: &mut Scene) {
    let mut seen: Vec<String> = Vec::new();
    let mut good = |name: &mut String| {
        name.retain(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            name.insert(0, 'p');
        }
        name.truncate(36);
        let stem = name.clone();
        let mut n = 2;
        while seen.contains(name) || crate::OWN.contains(&name.as_str()) {
            *name = format!("{stem}_{n}");
            n += 1;
        }
        seen.push(name.clone());
    };
    scene.parts.iter_mut().for_each(|p| good(&mut p.name));
    scene.ports.iter_mut().for_each(|p| good(&mut p.name));
}

/// A number with a unit for a named size, in the unit of its settings.
fn number(name: &str, word: &str) -> Result<f64, String> {
    let (own, _, _) = unit(name);
    let own = if own == "degrees" { "°" } else { own };
    let plain = if own == "°" {
        word.trim_end_matches("deg").trim_end_matches('°')
    } else {
        word
    };
    let x = lab_ui::typed::read(plain, own, own).map_err(|_| {
        let such = match own {
            "m" => "2.5mm",
            "Hz" => "40kHz",
            "°C" => "25",
            "°" => "10",
            _ => "1.5",
        };
        format!("{name} needs a number such as {such}; got {word}")
    })?;
    let all = span(name);
    if !all.contains(&x) {
        let (lo, hi) = (all.start(), all.end());
        return Err(format!(
            "{name} must be between {lo} and {hi} {own}; got {word}"
        ));
    }
    Ok(x)
}

/// The value of a named size now, in the unit of its settings.
pub fn now(st: &Setup, name: &str) -> Option<f64> {
    match name {
        "frequency" => Some(st.frequency),
        "temperature" => Some(st.temperature),
        _ => {
            let x = st.scene.get(name.strip_suffix("_deg").unwrap_or(name))?;
            let turned = unit(name).0 == "degrees";
            Some(if turned { x.to_degrees() } else { x })
        }
    }
}

/// `NAME FROM TO [COUNT]` or `NAME ±SIZE [COUNT]`, and perhaps another.
fn steps(st: &Setup, words: &[&str]) -> Result<Vec<Change>, String> {
    let mut out: Vec<Change> = Vec::new();
    let mut rest = words;
    while let [name, more @ ..] = rest {
        if !name.starts_with(|c: char| c.is_alphabetic()) {
            return Err(format!(
                "A sweep begins with the name of a size such as c1.x; got {name}"
            ));
        }
        let half = more
            .first()
            .and_then(|w| w.strip_prefix('±').or(w.strip_prefix("+-")));
        let (from, to, more) = match (half, more) {
            (Some(half), [_, more @ ..]) => {
                let half = number(name, half)?;
                let mid = now(st, name).ok_or_else(|| {
                    format!("± goes around the present value of one size, and there is no {name}.")
                })?;
                (mid - half, mid + half, more)
            }
            (None, [from, to, more @ ..]) => (number(name, from)?, number(name, to)?, more),
            _ => {
                return Err(format!(
                "How far does {name} go? Such as: sweep {name} -3mm 3mm 7, or: sweep {name} ±3mm 7"
            ))
            }
        };
        let (count, more) = match more {
            [n, more @ ..] if n.parse::<usize>().is_ok() => (n.parse().unwrap_or(0), more),
            _ => (9, more),
        };
        if !COUNT.contains(&count) {
            let (lo, hi) = (COUNT.start(), COUNT.end());
            return Err(format!("A sweep has {lo} to {hi} steps; got {count}"));
        }
        let round = |x: f64| (x * 1e9).round() / 1e9;
        out.push(Change {
            from: round(from),
            to: round(to),
            count,
            ..Change::near(name, now(st, name))
        });
        rest = more;
    }
    if out.len() > 2 {
        let e = "A sweep goes over one or two sizes. For more, let them change at random: monte";
        return Err(e.into());
    }
    Ok(out)
}

/// `820 ms`, `4.2 s`, `3 min 10 s`.
pub fn seconds(t: Duration) -> String {
    let s = t.as_secs_f64();
    if s < 1.0 {
        format!("{:.0} ms", s * 1e3)
    } else if s < 99.5 {
        format!("{s:.1} s")
    } else {
        format!("{:.0} min {:02.0} s", (s / 60.0).floor(), s % 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_come_and_go() {
        let mut lab = Lab::default();
        assert_eq!(lab.add(New::Can, None, None).unwrap(), "c4");
        assert_eq!(
            lab.add(New::Block, Some("usb"), Some([0.01, 0.02]))
                .unwrap(),
            "usb"
        );
        assert_eq!(lab.copy("c1", None).unwrap(), "c5");
        assert_eq!(lab.copy("m16", None).unwrap(), "m17");
        assert_eq!(lab.setup.scene.get("usb.y"), Some(0.02));
        let names: Vec<_> = lab
            .setup
            .scene
            .parts
            .iter()
            .map(|p| p.name.clone())
            .collect();
        assert_eq!(names, ["board", "c1", "c2", "c3", "c4", "c5", "usb"]);
        lab.remove("c1").unwrap();
        lab.remove("m8").unwrap();
        assert_ne!(lab.setup.mic, "m8");
        assert!(lab.setup.chosen().is_some());
        for (e, want) in [
            (lab.remove("c1"), "no part c1"),
            (lab.remove("board"), "board stays"),
            (lab.add(New::Can, Some("c2"), None).map(|_| ()), "already"),
            (lab.add(New::Can, Some("view"), None).map(|_| ()), "setting"),
            (lab.add(New::Can, Some("a.b"), None).map(|_| ()), "no name"),
            (lab.copy("board", None).map(|_| ()), "one board"),
        ] {
            assert!(e.unwrap_err().contains(want), "{want}");
        }
    }

    /// The words of `sweep` and `monte`, and the line that the panel's button types.
    #[test]
    fn studies_by_words() {
        let st = Setup::default();
        let s = steps(&st, &["c1.x", "-33mm", "-27mm", "7"]).unwrap();
        assert_eq!((s[0].from, s[0].to, s[0].count), (-0.033, -0.027, 7));
        let s = steps(&st, &["c1.x", "±3mm", "c2.height", "10mm", "2cm", "4"]).unwrap();
        assert_eq!((s[0].from, s[0].to, s[0].count), (-0.033, -0.027, 9));
        assert_eq!((s[1].from, s[1].to, s[1].count), (0.01, 0.02, 4));
        for (words, want) in [
            (vec!["c1.x"], "How far"),
            (vec!["3", "4"], "begins with the name"),
            (vec!["c1.x", "a", "b"], "such as 2.5mm"),
            (vec!["c1.x", "-3m", "3mm"], "must be between"),
            (vec!["c1.x", "±3mm", "1"], "2 to 200 steps"),
            (
                vec!["a.x", "0", "0.1", "b.x", "0", "0.1", "c.x", "0", "0.1"],
                "one or two",
            ),
            (vec!["c*.x", "±1mm"], "no c*.x"),
        ] {
            let e = steps(&st, &words).unwrap_err();
            assert!(e.contains(want), "{words:?}: {e}");
        }
        let mut lab = Lab::default();
        assert_eq!(lab.study_line(), "sweep c1.x -34mm -26mm 9");
        let study = &mut lab.setup.study;
        study.random = true;
        study.sizes.push(Change::near("b1.turn_deg", None));
        study.sizes.push(Change::near("temperature", None));
        let line = lab.study_line();
        assert_eq!(
            line,
            "monte 100 c1.x=0.5mm b1.turn_deg=1.25deg temperature=2.5 seed=1"
        );
        assert_eq!(number("b1.turn_deg", "1.25deg"), Ok(1.25));
        assert_eq!(number("frequency", "40kHz"), Ok(40e3));
        let e = lab.monte(&["c9.x=1mm"]).err().unwrap();
        assert!(e.contains("c9.x"), "{e}");
        assert_eq!(lab.setup.study.sizes.len(), 3, "as before");
        assert!(lab.monte(&["c1.x"]).err().unwrap().contains("c1.x=0.5mm"));
    }

    #[test]
    fn names_from_files_are_made_to_fit() {
        let mut scene = Scene::bat16();
        scene.parts[1].name = "C 1.a".into();
        scene.parts[2].name = "view".into();
        scene.parts[3].name = "10u".into();
        scene.ports[0].name = "m2".into();
        tidy(&mut scene);
        let names: Vec<_> = scene.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["board", "C1a", "view_2", "p10u"]);
        assert_eq!(
            (scene.ports[0].name.as_str(), scene.ports[1].name.as_str()),
            ("m2", "m2_2")
        );
    }

    /// What a setting cannot hold is told, and not changed later without a word.
    #[test]
    fn sizes_beyond_their_range_are_told() {
        let file = format!("wavelab-acoustics-{}.kicad_pcb", std::process::id());
        let file = std::env::temp_dir().join(file);
        let read = |edge: &str| {
            let text = format!(
                "(kicad_pcb (version 1) (general (thickness 1.6)) (gr_{edge} (layer \"Edge.Cuts\")))"
            );
            std::fs::write(&file, text).unwrap();
            let mut lab = Lab::default();
            let (_, notes) = lab.import(&file, false).unwrap();
            std::fs::remove_file(&file).unwrap();
            (lab.setup.scene.clone(), notes.join("\n"))
        };
        let (scene, notes) = read("circle (center 100 100) (end 160 100)");
        assert_eq!(scene.get("board.corner"), Some(0.05));
        assert!(notes.contains("board.corner 60.0 to 50.0 mm"), "{notes}");
        let (_, notes) = read("circle (center 100 100) (end 140 100)");
        assert!(!notes.contains("Beyond"), "{notes}");
    }

    #[test]
    fn an_example_leaves_no_notes_of_an_import() {
        let mut lab = Lab::default();
        lab.notes.push("U1 has no height.".into());
        lab.open(&crate::PRESETS[2]);
        assert!(lab.notes.is_empty());
        assert_eq!(lab.setup.mic, "m1");
    }

    /// Results are current for exactly what they were made from.
    #[test]
    fn old_results_are_told_apart() {
        let mut lab = Lab::default();
        lab.setup.fineness = crate::setup::Fineness::Limit;
        lab.setup.unknowns = 900;
        lab.setup.scene.parts.truncate(1);
        assert!(lab.current().is_none());
        let job = lab.solve().unwrap();
        assert!(lab.solve().err().unwrap().contains("already"));
        while job.ended().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        lab.collect();
        assert!(lab.current().is_some(), "{:?}", lab.failed);
        lab.setup.scene.set("m3.x", 0.001);
        assert!(lab.current().is_none() && lab.last().is_some_and(|l| !l.1));
        assert!(lab.news().text.contains("Changed"));
        let same = lab
            .solved
            .as_ref()
            .unwrap()
            .inputs
            .scene
            .get("m3.x")
            .unwrap();
        lab.setup.scene.set("m3.x", same);
        assert!(lab.current().is_some());
        // another view changes no result
        lab.setup.view = View::Array;
        assert!(lab.current().is_some());
        // a copy of the tab finds them too, as when a picture is made
        let mut other = Lab::default();
        other.setup = lab.setup.clone();
        other.collect();
        assert!(other.current().is_some());
    }
}
