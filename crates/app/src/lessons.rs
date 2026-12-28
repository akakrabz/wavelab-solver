//! Lessons: scenes in steps, with something to do in some of them.
//!
//! Each is a command file lessons/TAB/N-NAME.txt, or lessons/start/…; `build.rs` puts them into the program.

use std::collections::HashSet;
use std::io::Write as _;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::LazyLock;

use egui::{
    vec2, Context, CornerRadius, Frame, Id, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder,
    WidgetInfo,
};
use lab_ui::{fmt, typed, Palette};
use toml::Value;

use crate::app::Wish;
use crate::demos::{self, button, header, paragraph, File, Key, FOLDERS, READ};
use crate::project::OPEN_KEY;
use crate::ring::Ring;
use crate::tree;

include!(concat!(env!("OUT_DIR"), "/lessons.rs"));

/// The folder before those of the tabs.
const START: &str = "start";

/// Words after `lesson` that are no names.
const WORDS: [&str; 4] = ["next", "back", "show", "end"];

#[derive(Debug, PartialEq)]
pub struct Lesson {
    /// Place of its folder: 0 is `start`, then the tabs.
    group: usize,
    /// Its place in the folder, from 1.
    number: usize,
    /// The file's name without the number.
    name: &'static str,
    pub title: &'static str,
    /// What one can do or understand at the end.
    pub about: &'static str,
    pub steps: Vec<Step>,
    /// Its commands, texts included.
    text: &'static str,
}

#[derive(Debug, PartialEq)]
pub struct Step {
    pub title: &'static str,
    pub text: Vec<&'static str>,
    /// Label of the control that gets a ring.
    pub point: Option<&'static str>,
    pub goal: Option<Goal>,
    /// A command that reaches the goal.
    pub answer: Option<&'static str>,
    /// Its lines in the file, from 0.
    lines: Range<usize>,
}

/// A setting and what it should become.
#[derive(Debug, PartialEq)]
pub struct Goal {
    pub path: &'static str,
    want: Want,
    /// `want` as the file has it.
    text: &'static str,
    /// The unit of the answer and its size, for numbers on show: files have metres and hertz.
    unit: (&'static str, f64),
}

/// The unit in `set array.pitch 4.2mm`, and what one of it is in metres or hertz.
fn unit(answer: &'static str) -> Option<(&'static str, f64)> {
    let last = answer.rsplit(' ').next()?;
    let unit = last.trim_start_matches(|c: char| !c.is_alphabetic());
    let own = ["m", "Hz"].into_iter().find(|own| unit.ends_with(own))?;
    let size = typed::read(&format!("1{unit}"), own, own).ok()?;
    Some((unit, size))
}

#[derive(Debug, PartialEq)]
enum Want {
    Between(f64, f64),
    /// A number or a list of them; the mouse seldom sets one exactly.
    Near(Vec<f64>),
    Word(&'static str),
}

/// A number, or a list of numbers.
fn numbers(value: &Value) -> Option<Vec<f64>> {
    let one = |v: &Value| v.as_float().or_else(|| v.as_integer().map(|n| n as f64));
    match value {
        Value::Array(all) => all.iter().map(one).collect(),
        other => one(other).map(|x| vec![x]),
    }
}

impl Goal {
    /// `line.z0 50..75`, `line.load open`, `smith.input.point [20, 0]`, or `open line` for the tab on show.
    fn parse(text: &'static str) -> Option<Self> {
        let (path, want) = text.split_once(' ')?;
        let text = want.trim();
        let want = match text.split_once("..") {
            None => match text.parse().ok().and_then(|v| numbers(&v)) {
                Some(all) => Want::Near(all),
                None => Want::Word(text),
            },
            Some((from, to)) => {
                let (from, to) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
                (from <= to).then_some(Want::Between(from, to))?
            }
        };
        (path.contains('.') || path == OPEN_KEY).then_some(Self {
            path,
            want,
            text,
            unit: ("", 1.0),
        })
    }

    pub fn holds(&self, now: &Value) -> bool {
        match (&self.want, numbers(now)) {
            (Want::Between(from, to), Some(now)) => {
                matches!(now[..], [x] if (*from..=*to).contains(&x))
            }
            (Want::Near(want), Some(now)) => {
                let largest = want.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
                let near = |(a, b): (&f64, &f64)| (a - b).abs() <= 0.01 * largest;
                want.len() == now.len() && want.iter().zip(&now).all(near)
            }
            (Want::Word(word), None) => tree::typed(now).iter().any(|w| w == word),
            _ => false,
        }
    }

    /// The setting, without the name of the tab `open`, and what it should become.
    fn words(&self, open: &str) -> [String; 2] {
        let short = self.path.strip_prefix(open);
        let short = short.and_then(|s| s.strip_prefix('.'));
        let want = match self.want {
            Want::Between(from, to) => {
                let (unit, size) = self.unit;
                // 5.7, not 5.700000000000001
                let [from, to] = [from, to].map(|x| (x / size * 1e6).round() / 1e6);
                format!("from {from} to {to} {unit}").trim_end().to_owned()
            }
            _ => self.text.to_owned(),
        };
        [short.unwrap_or(self.path).to_owned(), want]
    }

    /// The setting as it is now.
    fn shown(&self, now: &Value) -> String {
        let (unit, size) = self.unit;
        match now {
            Value::Float(x) => format!("{} {unit}", fmt::sig(x / size, 4))
                .trim_end()
                .to_owned(),
            other => {
                let [plain, _] = tree::typed(other);
                plain
            }
        }
    }
}

impl Lesson {
    /// Its folder and number, as `lesson` takes them.
    pub fn id(&self) -> String {
        format!("{}/{}", folder(self.group), self.number)
    }

    /// What the lists of those that are finished calls it; the number may change.
    fn mark(&self) -> String {
        format!("{}/{}", folder(self.group), self.name)
    }

    fn key(&self) -> Key {
        let (folder, number) = (folder(self.group), self.number);
        Key {
            exact: ["/", "-"].map(|sign| format!("{folder}{sign}{number}")),
            name: format!("{folder}/{number}-{}", self.name),
            title: self.title,
        }
    }
}

fn folder(group: usize) -> &'static str {
    match group.checked_sub(1) {
        None => START,
        Some(tab) => FOLDERS[tab].0,
    }
}

/// The folder that `word` means: its name or its tab's.
fn group(word: &str) -> Option<usize> {
    if word.eq_ignore_ascii_case(START) {
        return Some(0);
    }
    demos::folder(word).map(|tab| tab + 1)
}

/// The lessons that can be read, in order, and what is wrong with the others.
static ALL: LazyLock<(Vec<Lesson>, Vec<String>)> =
    LazyLock::new(|| read(&demos::files("LESSONS", FILES)));

fn read(files: &[File]) -> (Vec<Lesson>, Vec<String>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for file in files {
        match parse(file) {
            Ok(lesson) => good.push(lesson),
            Err(e) => bad.push(e),
        }
    }
    good.sort_by_key(|l| (l.group, l.number));
    (good, bad)
}

/// One sentence for each file that is no lesson.
pub fn faults() -> &'static [String] {
    &ALL.1
}

/// What Tab offers after `lesson`.
pub fn words() -> Vec<String> {
    let folders = (0..=FOLDERS.len()).map(|g| folder(g).to_owned());
    let words = WORDS.map(str::to_owned).into_iter().chain(folders);
    words.chain(ALL.0.iter().map(Lesson::id)).collect()
}

fn parse(file: &File) -> Result<Lesson, String> {
    let text = file.text;
    let place = format!("lessons/{}/{}.txt", file.folder, file.name);
    let group = (0..=FOLDERS.len()).find(|g| folder(*g) == file.folder);
    let group = group.ok_or_else(|| {
        let names = FOLDERS.map(|f| f.0).join(", ");
        format!(
            "{place}: there is no tab {}. Folders: {START}, {names}",
            file.folder
        )
    })?;
    let named = file.name.split_once('-');
    let named = named.and_then(|(n, name)| Some((n.parse().ok()?, name)));
    let (number, name) = named.ok_or_else(|| {
        format!("{place}: the name must begin with a number, as in 1-first-steps.txt")
    })?;
    let title = header(&place, text, 1, "# ")?;
    let about = header(&place, text, 2, "# About: ")?;
    let end = text.lines().count();
    let mut steps: Vec<Step> = Vec::new();
    for (i, line) in text.lines().enumerate().skip(2) {
        let fail = |why: &str| Err(format!("{place}, line {}: {why}; got `{line}`", i + 1));
        if let Some(title) = line.strip_prefix("## ") {
            if let Some(last) = steps.last_mut() {
                last.lines.end = i;
            }
            steps.push(Step {
                title: title.trim(),
                text: Vec::new(),
                point: None,
                goal: None,
                answer: None,
                lines: i..end,
            });
            continue;
        }
        // a command
        let Some(words) = line.strip_prefix('#') else {
            continue;
        };
        let Some(words) = words.strip_prefix(' ') else {
            return fail("it must begin with `# ` or `## `");
        };
        let Some(step) = steps.last_mut() else {
            return fail("a text needs a step before it, `## Title`");
        };
        let (key, rest) = words.split_once(':').unwrap_or((words, ""));
        let rest = rest.trim();
        let once = match key {
            "Point" => step.point.replace(rest).is_none(),
            "Answer" => step.answer.replace(rest).is_none(),
            "Goal" => {
                let Some(goal) = Goal::parse(rest) else {
                    return fail(
                        "it must be `# Goal: TAB.SETTING FROM..TO` or `# Goal: TAB.SETTING WORD`",
                    );
                };
                step.goal.replace(goal).is_none()
            }
            _ => {
                step.text.push(words.trim());
                continue;
            }
        };
        if rest.is_empty() {
            return fail(&format!("`# {key}: ` needs a text"));
        }
        if !once {
            return fail(&format!("a step has one line `# {key}: ` at most"));
        }
    }
    if steps.is_empty() {
        return Err(format!(
            "{place}: it has no step. One begins with `## Title`"
        ));
    }
    for step in &mut steps {
        let line = step.lines.start + 1;
        if let (Some(goal), Some(answer)) = (&mut step.goal, step.answer) {
            goal.unit = unit(answer).unwrap_or(goal.unit);
        }
        if step.text.is_empty() {
            return Err(format!("{place}, line {line}: this step has no text"));
        }
        if step.goal.is_some() != step.answer.is_some() {
            return Err(format!(
                "{place}, line {line}: this step needs both `# Goal: ` and `# Answer: `, or none"
            ));
        }
    }
    Ok(Lesson {
        group,
        number,
        name,
        title,
        about,
        steps,
        text,
    })
}

/// A lesson and a step in it.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub struct Place {
    lesson: usize,
    pub step: usize,
}

/// How to get to a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// It is the first one of a lesson.
    Open,
    /// From the step before it, whatever was done there.
    Next,
    /// From the start again.
    Back,
}

/// The step on show.
struct Now {
    place: Place,
    /// The tab that its commands left open; empty until they have run.
    tab: &'static str,
    /// Its goal was reached.
    reached: bool,
}

/// The window with the lessons, and the pane with the step on show.
pub struct Guide {
    lessons: &'static [Lesson],
    /// The window is there.
    pub open: bool,
    now: Option<Now>,
    /// Lessons whose last step was seen.
    finished: HashSet<String>,
    /// Where they are kept from one start to the next.
    file: Option<PathBuf>,
    pub ring: Ring,
}

impl Default for Guide {
    fn default() -> Self {
        Self {
            lessons: &ALL.0,
            open: false,
            now: None,
            finished: HashSet::new(),
            file: None,
            ring: Ring::default(),
        }
    }
}

impl Guide {
    /// Take the finished lessons from this file, and add those to come.
    pub fn keep(&mut self, file: PathBuf) {
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        self.finished.extend(kept.lines().map(str::to_owned));
        self.file = Some(file);
    }

    fn step(&self) -> Option<(&'static Lesson, &'static Step)> {
        let Place { lesson, step } = self.now.as_ref()?.place;
        let lesson = &self.lessons[lesson];
        Some((lesson, &lesson.steps[step]))
    }

    pub fn goal(&self) -> Option<&'static Goal> {
        self.step()?.1.goal.as_ref()
    }

    /// The command that reaches the goal of the step on show.
    pub fn answer(&self) -> Result<&'static str, String> {
        let (_, step) = self.step().ok_or("No lesson is open.")?;
        step.answer
            .ok_or_else(|| "There is nothing to do in this step. `lesson next` goes on.".to_owned())
    }

    /// Where `next`, `back`, a name, a part of a title or a tab leads, and how.
    pub fn find(&self, word: &str) -> Result<(Place, Way), String> {
        let all = self.lessons;
        if all.is_empty() {
            return Err("There are no lessons in this program.".into());
        }
        let first = |lesson| (Place { lesson, step: 0 }, Way::Open);
        if let "next" | "back" = word {
            let now = self.now.as_ref().map(|n| n.place);
            let Place { lesson, step } =
                now.ok_or("No lesson is open. `lesson` lists them, `lesson NAME` opens one.")?;
            return match (word, step) {
                ("next", _) if step + 1 < all[lesson].steps.len() => {
                    let step = step + 1;
                    Ok((Place { lesson, step }, Way::Next))
                }
                ("next", _) if lesson + 1 < all.len() => Ok(first(lesson + 1)),
                ("next", _) => Err("This was the last lesson. `lesson` lists them all.".into()),
                (_, 0) => Err("This is the first step.".into()),
                _ => {
                    let step = step - 1;
                    Ok((Place { lesson, step }, Way::Back))
                }
            };
        }
        let of_tab = group(word).and_then(|g| all.iter().position(|l| l.group == g));
        if let Some(lesson) = of_tab {
            return Ok(first(lesson));
        }
        let keys: Vec<_> = all.iter().map(Lesson::key).collect();
        demos::find_in("lesson", &keys, word).map(first)
    }

    /// Name of the lesson, its lines that lead to this step, and how many are before them.
    pub fn commands(&self, to: Place, way: Way) -> (String, Vec<String>, usize) {
        let lesson = &self.lessons[to.lesson];
        let Range { start, end } = lesson.steps[to.step].lines;
        let start = if way == Way::Next { start } else { 0 };
        let lines = lesson.text.lines().skip(start).take(end - start);
        let name = format!("lesson {}", lesson.id());
        (name, lines.map(str::to_owned).collect(), start)
    }

    /// This step is on show from now on, or none any more.
    pub fn show(&mut self, ctx: &Context, place: Option<Place>) {
        self.open &= place.is_none();
        self.now = place.map(|place| Now {
            place,
            tab: "",
            reached: false,
        });
        self.ring.seek(ctx, None);
    }

    /// The commands of the step are over, and `tab` is open.
    pub fn ready(&mut self, ctx: &Context, tab: &'static str) {
        let Some((lesson, step)) = self.step() else {
            return;
        };
        if let Some(now) = &mut self.now {
            now.tab = tab;
        }
        self.ring.seek(ctx, step.point);
        let last = lesson.steps.last() == Some(step);
        if !last || !self.finished.insert(lesson.mark()) {
            return;
        }
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(file);
        // a mark that is lost does no harm
        file.and_then(|mut f| writeln!(f, "{}", lesson.mark())).ok();
    }

    /// The step on show, for the console.
    pub fn words(&self) -> Option<String> {
        let (lesson, step) = self.step()?;
        let at = self.now.as_ref()?.place.step + 1;
        let count = lesson.steps.len();
        let mut text = format!("{}, step {at} of {count}: {}", lesson.title, step.title);
        for line in &step.text {
            text += &format!("\n  {line}");
        }
        if let Some(goal) = &step.goal {
            let [name, want] = goal.words("");
            text += &format!("\n  Goal: {name} {want}. `lesson show` does it for you.");
        }
        Some(text)
    }

    /// All of them. `titles`: of the tabs.
    pub fn list(&self, titles: &[&str]) -> String {
        let now = self.now.as_ref().map(|n| n.place.lesson);
        let mut text = Vec::new();
        for (heading, here) in self.groups(titles) {
            text.push(heading.to_owned());
            for i in here {
                let lesson = &self.lessons[i];
                let mark = if Some(i) == now { "*" } else { " " };
                let done = match self.finished.contains(&lesson.mark()) {
                    true => ", finished",
                    false => "",
                };
                let (id, title, steps) = (lesson.id(), lesson.title, lesson.steps.len());
                text.push(format!("{mark} {id:<13} {title} ({steps} steps{done})"));
            }
        }
        if text.is_empty() {
            text.push("There are no lessons in this program.".to_owned());
        }
        text.join("\n")
    }

    /// Heading and lessons of each folder that has some.
    fn groups<'a>(&self, titles: &[&'a str]) -> Vec<(&'a str, Range<usize>)> {
        let headings = ["Start"].into_iter().chain(titles.iter().copied());
        let all = headings.enumerate().map(|(group, heading)| {
            let from = self.lessons.partition_point(|l| l.group < group);
            let to = self.lessons.partition_point(|l| l.group <= group);
            (heading, from..to)
        });
        all.filter(|(_, here)| !here.is_empty()).collect()
    }

    /// The window. `titles`: of the tabs.
    pub fn window(&mut self, ui: &Ui, id: Id, titles: &[&str], wishes: &mut Vec<Wish>) {
        if !self.open {
            return;
        }
        self.open = demos::window(ui, "Guide", id, vec2(620.0, 640.0), |ui| {
            ui.weak(
                "A lesson takes about five minutes. What is open now comes back when you end it.",
            );
            ui.separator();
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (heading, here) in self.groups(titles) {
                    ui.strong(heading);
                    for i in here {
                        if self.row(ui, &self.lessons[i]) {
                            let line = format!("lesson {}", self.lessons[i].id());
                            wishes.push(Wish::Line(line));
                        }
                    }
                    ui.add_space(8.0);
                }
                if self.lessons.is_empty() {
                    ui.weak("There are no lessons in this program.");
                }
            });
        });
    }

    /// One lesson in the window; was it clicked?
    fn row(&self, ui: &mut Ui, lesson: &Lesson) -> bool {
        let row = UiBuilder::new().id_salt(lesson.id()).sense(Sense::click());
        let row = ui.scope_builder(row, |ui| {
            let look = ui.style().interact(&ui.response()).weak_bg_fill;
            let over = ui.response().hovered() || ui.response().has_focus();
            let ground = if over {
                look
            } else {
                ui.visuals().faint_bg_color
            };
            Frame::new()
                .fill(ground)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let still = |text: RichText| egui::Label::new(text).selectable(false);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(still(RichText::new(lesson.title).strong()));
                        let steps = format!("{} steps", lesson.steps.len());
                        ui.add(still(RichText::new(steps).weak()));
                        if self.finished.contains(&lesson.mark()) {
                            let done = RichText::new("✔ finished").color(Palette::of(ui).fwd);
                            ui.add(still(done));
                        }
                    });
                    ui.add(still(RichText::new(lesson.about)));
                });
        });
        let row = row.response;
        row.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, lesson.title));
        row.clicked()
    }

    /// The step on show, over the tab that is `open`. `value`: of its goal now.
    ///
    /// Returns where that is, for the ring.
    pub fn pane(
        &mut self,
        ui: &mut Ui,
        open: &str,
        value: Option<Value>,
        wishes: &mut Vec<Wish>,
    ) -> Rect {
        let (Some((lesson, step)), Some(now)) = (self.step(), &mut self.now) else {
            return Rect::NOTHING;
        };
        let holds = |goal: &Goal| value.as_ref().is_some_and(|v| goal.holds(v));
        // until its commands have run, the values are those of the step before
        let ready = !now.tab.is_empty();
        let holds = ready && step.goal.as_ref().is_some_and(holds);
        // a hand that only passes by has not arrived
        now.reached |= holds && !ui.input(|i| i.pointer.any_down());
        let done = holds || now.reached;
        let (at, tab) = (now.place, now.tab);
        let more = at.step + 1 < lesson.steps.len();
        let mut run = Vec::new();
        let rect = demos::pane(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(at.step > 0, |ui| {
                    let tip = "The step before this one, as it was at first";
                    button(ui, wishes, "Back", tip, "lesson back");
                });
                let (name, tip) = match more {
                    true => ("Next", "The next step; you need not reach the goal"),
                    false => ("Next lesson", "This was the last step"),
                };
                ui.add_enabled_ui(more || at.lesson + 1 < self.lessons.len(), |ui| {
                    button(ui, wishes, name, tip, "lesson next");
                });
                ui.strong(lesson.title);
                ui.weak(format!("Step {} of {}", at.step + 1, lesson.steps.len()));
                if ui.button("All lessons").clicked() {
                    self.open = true;
                }
                let tip = "Bring back what was open before the lesson";
                button(ui, wishes, "End lesson", tip, "lesson end");
            });
            ui.strong(step.title);
            demos::scrolled(ui, at, |ui| {
                ui.set_max_width(ui.available_width().min(READ));
                for text in &step.text {
                    paragraph(ui, "", text, Some(&mut run));
                }
            });
            if let Some(goal) = &step.goal {
                ui.horizontal_wrapped(|ui| {
                    goal_line(ui, goal, open, value.as_ref(), done);
                    if !done {
                        button(ui, wishes, "Show me", "Do it for me", "lesson show");
                    }
                });
            }
        });
        // in `start` one is asked to go from tab to tab
        if lesson.group > 0 && !tab.is_empty() {
            demos::go_first(tab, open, &run, wishes);
        }
        wishes.append(&mut run);
        rect
    }
}

fn goal_line(ui: &mut Ui, goal: &Goal, open: &str, value: Option<&Value>, done: bool) {
    if done {
        ui.colored_label(Palette::of(ui).fwd, "✔ Goal reached");
    } else {
        ui.strong("○ Goal");
    }
    let [name, want] = goal.words(open);
    ui.monospace(name);
    let Some(now) = value.map(|v| goal.shown(v)) else {
        return;
    };
    ui.label(if done {
        format!("is {now}")
    } else {
        format!("{want}, now {now}")
    });
}

#[cfg(test)]
pub mod tests {
    use console::{Hub, Kind};

    use super::*;
    use crate::app::{StartOptions, WavelabApp};
    use crate::commands::TABLE;
    use crate::demos::tests::sound;
    use crate::desk::{at_rest, Desk};
    use crate::module::testing::Screen;

    const SMITH: &str = "# Read a load off the chart
# About: You can put a load on the chart and read its SWR.
new
tab smith

## The centre
# The centre of the chart is a load of 50 Ω.
# Point: Z₀
set z0 60

## Your turn
# Set the reference impedance to 75 Ω. The load stays, so its dot moves.
# `set show.grid_labels off` takes the numbers away.
# Goal: smith.z0 74..76
# Answer: set z0 75
# Point: Grid labels

## The end
# The dot is where Γ is. Go on with `demo stub-bandwidth`.
set show.rim off
";

    /// Its first ring is in a closed group, its second far down in the panel.
    const ULTRASOUND: &str = "# Warm air
# About: You can change the medium.
new
tab ultrasound

## Closed group
# The group Medium is closed at first.
# Point: humidity

## Your turn
# Make the air 40 °C warm.
# Goal: ultrasound.medium.temperature_c 40..40
# Answer: set ultrasound.medium.temperature_c 40

## Another tab
# Open the tab Transmission line.
# Goal: open line
# Answer: tab line
";

    fn file(folder: &'static str, name: &'static str, text: &'static str) -> File {
        File {
            folder,
            name,
            text,
            picture: None,
        }
    }

    fn samples() -> &'static [Lesson] {
        let (good, bad) = read(&[
            file("ultrasound", "1-warm-air", ULTRASOUND),
            file("smith", "2-again", SMITH),
            file("smith", "1-read-a-load", SMITH),
        ]);
        assert!(bad.is_empty(), "{bad:?}");
        good.leak()
    }

    /// For the tests of the window.
    pub fn give_samples(guide: &mut Guide) {
        guide.lessons = samples();
    }

    /// The app without a window, drawn where nobody sees it.
    struct Rig {
        desk: Desk,
        hub: Hub,
        screen: Screen,
        /// Lines of the console that were read.
        seen: usize,
    }

    impl Rig {
        fn new(lessons: &'static [Lesson]) -> Self {
            let hub = Hub::open_unlisted("test", TABLE, || {}).unwrap();
            let screen = Screen::new(1360.0, 880.0);
            let lab = WavelabApp::new(&screen.ctx, &StartOptions::default());
            let mut desk = Desk::new(&screen.ctx, hub.clone(), lab, false);
            desk.lab.guide.lessons = lessons;
            Self {
                desk,
                hub,
                screen,
                seen: 0,
            }
        }

        /// What a line printed, or its complaint.
        fn run(&mut self, line: &str) -> Result<String, String> {
            self.hub.push(line);
            loop {
                self.desk.tick();
                if self.desk.idle() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let log = self.hub.log();
            let new = &log[self.seen.min(log.len())..];
            self.seen = log.len();
            let text = |kind: Kind| {
                let texts = new.iter().filter(|n| n.kind == kind);
                texts.map(|n| n.text.as_str()).collect::<Vec<_>>()
            };
            match text(Kind::Error) {
                bad if !bad.is_empty() => Err(bad.join("\n")),
                _ => Ok([text(Kind::Out), text(Kind::Good)].concat().join("\n")),
            }
        }

        fn state(&self) -> toml::Table {
            at_rest(self.desk.lab.state(&self.screen.ctx).unwrap())
        }

        /// The goal of the step on show; true without one.
        fn reached(&self) -> bool {
            let lab = &self.desk.lab;
            lab.guide.goal().is_none_or(|g| {
                let now = lab.value(&self.screen.ctx, g.path);
                now.is_some_and(|v| g.holds(&v))
            })
        }

        fn frame(&mut self) {
            let lab = &mut self.desk.lab;
            self.screen.frame(vec![], |ui| drop(lab.show(ui)));
        }

        /// Where the ring is, once the window has settled.
        fn ring(&mut self) -> Option<Rect> {
            (0..200).find_map(|_| {
                self.frame();
                self.desk.lab.guide.ring.at()
            })
        }
    }

    /// Go through a lesson as a reader does; what is wrong with it.
    fn faults_of(lesson: &'static Lesson) -> Vec<String> {
        let mut rig = Rig::new(std::slice::from_ref(lesson));
        let mut wrong = Vec::new();
        let mut states = Vec::new();
        for (i, step) in lesson.steps.iter().enumerate() {
            let here = format!("{}, step {}: ", lesson.key().name, i + 1);
            let mut fault = |text: String| wrong.push(here.clone() + &text);
            let line = if i == 0 { &lesson.id() } else { "next" };
            if let Err(e) = rig.run(&format!("lesson {line}")) {
                fault(e);
            }
            if step.goal.is_some() && rig.reached() {
                fault("its goal is reached before anything was done".into());
            }
            if let Some(label) = step.point.filter(|_| rig.ring().is_none()) {
                let tab = rig.desk.lab.tabs()[rig.desk.lab.open()].name();
                fault(format!(
                    "no control in the tab {tab} has the label `{label}`"
                ));
            }
            states.push(rig.state());
        }
        for i in (0..lesson.steps.len() - 1).rev().take(2) {
            rig.run("lesson back").unwrap();
            if rig.state() != states[i] {
                let name = lesson.key().name;
                wrong.push(format!(
                    "{name}: Back to step {} gives other settings",
                    i + 1
                ));
            }
        }
        // once more, with all that can be clicked, in a small window
        rig.screen.size = egui::vec2(760.0, 520.0);
        rig.run(&format!("lesson {}", lesson.id())).ok();
        for (i, step) in lesson.steps.iter().enumerate() {
            let here = format!("{}, step {}: ", lesson.key().name, i + 1);
            let mut fault = |text: String| wrong.push(here.clone() + &text);
            if step.point.is_some() && rig.ring().is_none() {
                fault("there is no ring in a small window".into());
            }
            if step.answer.is_some() {
                if let Err(e) = rig.run("lesson show") {
                    fault(e);
                }
                if !rig.reached() {
                    fault("its answer does not reach the goal".into());
                }
            }
            let texts = step.text.iter().flat_map(|t| demos::parts(t));
            for (_, line) in texts.filter(|(code, part)| *code && demos::command(part)) {
                let said = match line.strip_prefix("demo ") {
                    Some(_) if demos::all().is_empty() => Ok(String::new()),
                    Some(name) => demos::find(name).map(|_| String::new()),
                    None => rig.run(line),
                };
                if let Err(e) = said {
                    fault(format!("`{line}`: {e}"));
                }
            }
            if i + 1 < lesson.steps.len() {
                rig.run("lesson next").ok();
            }
        }
        wrong
    }

    /// `LESSONS=/path/to/lessons LESSON=smith/1` takes the files of a folder, and one of them.
    fn chosen() -> impl Iterator<Item = &'static Lesson> {
        let only = std::env::var("LESSON").unwrap_or_default();
        let all = ALL.0.iter();
        all.filter(move |l| only.is_empty() || l.id() == only || l.key().name == only)
    }

    /// Texts and commands of every file.
    #[test]
    fn every_lesson_is_sound() {
        let mut wrong = faults().to_vec();
        let mut before: Option<&Lesson> = None;
        for lesson in chosen() {
            let place = format!("lessons/{}.txt", lesson.key().name);
            if before.is_some_and(|b| b.id() == lesson.id()) {
                wrong.push(format!("{place}: another one has the same number"));
            }
            before = Some(lesson);
            let first = lesson.name.split('-').next().unwrap_or("");
            if WORDS.contains(&lesson.name) || first.is_empty() {
                wrong.push(format!("{place}: its name means something else"));
            }
            if lesson.title.split_whitespace().count() > 7 {
                wrong.push(format!("{place}: the title has more than 7 words"));
            }
            if !(5..=9).contains(&lesson.steps.len()) {
                let n = lesson.steps.len();
                wrong.push(format!("{place}: it has {n} steps, not 5 to 9"));
            }
            if lesson.steps.iter().filter(|s| s.goal.is_some()).count() < 2 {
                wrong.push(format!("{place}: it has fewer than two goals"));
            }
            for step in &lesson.steps {
                let place = format!("{place}, line {}", step.lines.start + 1);
                let words = step.text.iter().map(|t| t.split_whitespace().count());
                let words: usize = words.sum();
                if !(25..=80).contains(&words) {
                    wrong.push(format!("{place}: the step has {words} words, not 25 to 80"));
                }
                if step.text.iter().any(|t| t.matches('`').count() % 2 == 1) {
                    wrong.push(format!("{place}: a backtick is left over"));
                }
                let answer = step.answer.and_then(|a| sound(a).err());
                wrong.extend(answer.map(|e| format!("{place}: {e}")));
            }
            for (i, line) in lesson.text.lines().enumerate() {
                if let Err(e) = sound(line) {
                    wrong.push(format!("{place}, line {}: {e}", i + 1));
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    /// Rings, goals, answers and Back, in every lesson that solves nothing.
    #[test]
    fn quick_lessons_can_be_taken() {
        let slow = |l: &&Lesson| l.text.lines().any(|l| l.starts_with("solve"));
        let wrong: Vec<_> = chosen().filter(|l| !slow(l)).flat_map(faults_of).collect();
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    #[ignore = "a few minutes"]
    fn every_lesson_can_be_taken() {
        let wrong: Vec<_> = chosen().flat_map(faults_of).collect();
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    /// The checks above find nothing in the samples, and each fault in a spoiled one.
    #[test]
    fn a_reader_finds_what_is_wrong() {
        for lesson in samples() {
            assert_eq!(faults_of(lesson), [""; 0]);
        }
        for (good, bad, want) in [
            (
                "Point: Z₀",
                "Point: Z0",
                "step 1: no control in the tab smith has the label `Z0`",
            ),
            (
                "set z0 60",
                "set z0 75",
                "step 2: its goal is reached before",
            ),
            (
                "Answer: set z0 75",
                "Answer: set z0 80",
                "step 2: its answer does not reach",
            ),
            (
                "set show.rim off",
                "set show.rom off",
                "lesson smith/1, line 20: smith.show.rom is not a setting",
            ),
            (
                "`set show.grid_labels off`",
                "`set show.labels 3`",
                "step 2: `set show.labels 3`: ",
            ),
        ] {
            let text = SMITH.replace(good, bad).leak();
            let (lessons, _) = read(&[file("smith", "1-spoiled", text)]);
            let said = faults_of(&lessons.leak()[0]).join("\n");
            assert!(said.contains(want), "{bad}: {said}");
        }
    }

    #[test]
    fn a_broken_file_says_where() {
        let head = "# Title\n# About: this\nnew\n";
        let step = "## Step\n# Text.\n";
        for (folder, name, text, want) in [
            (
                "wave",
                "1-a",
                String::new(),
                "wave/1-a.txt: there is no tab wave. Folders: start, smith",
            ),
            (
                "line",
                "a",
                String::new(),
                "line/a.txt: the name must begin with a number",
            ),
            (
                "line",
                "1-a",
                String::new(),
                "line/1-a.txt, line 1: it must be `# `",
            ),
            (
                "line",
                "1-a",
                "# T\n# See: x".into(),
                "line 2: it must be `# About: ` and a text; got `# See: x`",
            ),
            ("line", "1-a", head.into(), "it has no step"),
            (
                "line",
                "1-a",
                format!("{head}# Text.\n"),
                "line 4: a text needs a step before it",
            ),
            (
                "line",
                "1-a",
                format!("{head}{step}#Text.\n"),
                "line 6: it must begin with `# ` or `## `",
            ),
            (
                "line",
                "1-a",
                format!("{head}## A\n{step}"),
                "line 4: this step has no text",
            ),
            (
                "line",
                "1-a",
                format!("{head}{step}# Point:\n"),
                "line 6: `# Point: ` needs a text",
            ),
            (
                "line",
                "1-a",
                format!("{head}{step}# Point: a\n# Point: b\n"),
                "line 7: a step has one line `# Point: `",
            ),
            (
                "line",
                "1-a",
                format!("{head}{step}# Goal: z0 3..4\n"),
                "line 6: it must be `# Goal: TAB.SETTING FROM..TO`",
            ),
            (
                "line",
                "1-a",
                format!("{head}{step}# Goal: line.z0 4..3\n"),
                "line 6: it must be `# Goal: ",
            ),
            (
                "line",
                "1-a",
                format!("{head}{step}# Goal: line.z0 3..4\n"),
                "line 4: this step needs both",
            ),
        ] {
            let said = parse(&file(folder, name, text.leak())).unwrap_err();
            assert!(
                said.starts_with("lessons/") && said.contains(want),
                "{said}"
            );
        }
    }

    #[test]
    fn goals_of_all_kinds() {
        for (goal, good, bad) in [
            (
                "line.z0 74.5..75",
                vec!["75", "74.5", "75.0"],
                vec!["74", "\"75\"", "[75, 75]"],
            ),
            (
                "line.load_x -20..-10",
                vec!["-10", "-15.5"],
                vec!["10", "-21"],
            ),
            (
                "line.load_r 50",
                vec!["50", "50.4", "49.6"],
                vec!["49", "\"50\""],
            ),
            (
                "smith.input.point [20, 0]",
                vec!["[20, 0]", "[19.9, 0.1]"],
                vec!["[20, 1]", "[20]", "20"],
            ),
            ("line.pulse on", vec!["true"], vec!["false", "1"]),
            ("line.load open", vec!["\"open\""], vec!["\"short\""]),
        ] {
            let goal = Goal::parse(goal).unwrap();
            let holds = |text: &&str| goal.holds(&text.parse().unwrap());
            assert!(good.iter().all(holds) && !bad.iter().any(holds), "{goal:?}");
        }
        let goal = Goal::parse("line.z0 74.5..75").unwrap();
        assert_eq!(goal.words("line")[0], "z0");
        assert_eq!(goal.words("smith"), ["line.z0", "from 74.5 to 75"]);

        // in the unit of the panel
        let mut goal = Goal::parse("ultrasound.array.pitch 0.003..0.0057").unwrap();
        for (answer, want, now) in [
            ("set array.pitch 4.2mm", "from 3 to 5.7 mm", "10.00 mm"),
            ("set array.pitch 0.0042", "from 0.003 to 0.0057", "0.01000"),
            ("set line.load custom", "from 0.003 to 0.0057", "0.01000"),
        ] {
            goal.unit = unit(answer).unwrap_or(("", 1.0));
            assert_eq!(goal.words("line")[1], want);
            assert_eq!(goal.shown(&Value::Float(0.01)), now);
        }
        assert_eq!(unit("set frequency 2.45GHz"), Some(("GHz", 1e9)));
    }

    #[test]
    fn names_tabs_and_titles_find_a_lesson() {
        let mut rig = Rig::new(samples());
        let mut at = |line: &str| {
            let said = rig.run(line);
            let now = rig.desk.lab.guide.now.as_ref().map(|n| n.place);
            let now = now.map(|p| (rig.desk.lab.guide.lessons[p.lesson].id(), p.step));
            (said, now)
        };
        for word in [
            "smith",
            "smith/1",
            "smith-1",
            "SMITH/1",
            "smith/1-read-a-load",
            "1-read",
        ] {
            assert_eq!(
                at(&format!("lesson {word}")).1,
                Some(("smith/1".into(), 0)),
                "{word}"
            );
            at("lesson smith/2").0.unwrap();
        }
        assert_eq!(at("lesson warm air").1, Some(("ultrasound/1".into(), 0)));
        for (line, want) in [
            (
                "lesson read",
                "Several lessons fit `read`: smith/1-read-a-load, smith/2-again",
            ),
            (
                "lesson zebra",
                "There is no lesson `zebra`. `lesson` lists them.",
            ),
            ("lesson back", "This is the first step."),
            ("lesson show", "nothing to do in this step"),
        ] {
            let (said, now) = at(line);
            assert!(said.unwrap_err().contains(want), "{line}");
            assert_eq!(now, Some(("ultrasound/1".into(), 0)));
        }
        at("lesson next").0.unwrap();
        assert_eq!(at("lesson next").1, Some(("ultrasound/1".into(), 2)));
        assert!(at("lesson next").0.unwrap_err().contains("last lesson"));
        assert_eq!(at("demo end").1, None);
        assert!(at("lesson next")
            .0
            .unwrap_err()
            .contains("No lesson is open"));
        assert!(at("lesson end")
            .0
            .unwrap_err()
            .contains("No lesson is open"));
    }

    #[test]
    fn a_goal_waits_for_the_commands_of_its_step() {
        let mut rig = Rig::new(samples());
        for line in ["lesson smith/1", "lesson next", "lesson show"] {
            rig.run(line).unwrap();
        }
        rig.frame();
        let ctx = rig.screen.ctx.clone();
        let guide = &mut rig.desk.lab.guide;
        assert!(guide.now.as_ref().unwrap().reached);
        let place = guide.now.as_ref().unwrap().place;
        guide.show(&ctx, Some(place));
        rig.frame();
        assert!(!rig.desk.lab.guide.now.as_ref().unwrap().reached);
    }

    /// The user's own work and look come back, and a lesson goes on from what the reader did.
    #[test]
    fn a_lesson_gives_back_what_was_open() {
        let mut rig = Rig::new(samples());
        rig.run("set line.z0 75").unwrap();
        rig.run("theme light").unwrap();
        let (mine, project) = (rig.state(), rig.run("project").unwrap());

        let said = rig.run("lesson smith/1").unwrap();
        assert!(
            said.contains("step 1 of 3: The centre\n  The centre of"),
            "{said}"
        );
        assert_eq!(rig.run("get line.z0").unwrap(), "line.z0 = 50.0");
        rig.run("set show.snap off").unwrap();
        rig.run("lesson next").unwrap();
        assert_eq!(rig.run("get show.snap").unwrap(), "smith.show.snap = false");
        assert!(!rig.reached());
        rig.run("lesson show").unwrap();
        assert!(rig.reached());
        rig.run("lesson back").unwrap();
        assert_eq!(rig.run("get smith.z0").unwrap(), "smith.z0 = 60.0");
        assert_eq!(rig.run("get show.snap").unwrap(), "smith.show.snap = true");

        assert!(rig.run("lesson end").unwrap().contains("is back"));
        assert_eq!((rig.state(), rig.run("project").unwrap()), (mine, project));
        rig.frame();
        assert_eq!(rig.desk.lab.guide.ring.at(), None);

        // a colour that a step asks for is not the user's choice, the button Dark is
        let text = SMITH
            .replace("smith.z0 74..76", "look.style paper")
            .replace("set z0 75", "set look.style paper");
        let (lessons, _) = read(&[file("start", "1-look", text.leak())]);
        rig.desk.lab.guide.lessons = lessons.leak();
        for line in ["start", "next", "show", "next"] {
            rig.run(&format!("lesson {line}")).unwrap();
        }
        rig.run("theme dark").unwrap();
        rig.run("lesson end").unwrap();
        let look = rig.run("get look").unwrap();
        let has = |name: &str, word: &str| {
            let mut lines = look.lines().filter(|l| l.starts_with(name));
            lines.any(|l| l.contains(word))
        };
        assert!(
            has("look.theme", "dark") && !has("look.style", "paper"),
            "{look}"
        );
    }

    #[test]
    fn a_lesson_is_finished_with_its_last_step() {
        let dir = std::env::temp_dir().join(format!("wavelab-lessons-{}", std::process::id()));
        let file = dir.join("new").join("lessons");
        let mut rig = Rig::new(samples());
        rig.desk.lab.guide.keep(file.clone());
        for line in ["smith/1", "next", "back", "next"] {
            rig.run(&format!("lesson {line}")).unwrap();
        }
        assert!(!file.exists() && !rig.run("lesson").unwrap().contains("finished"));
        for line in ["next", "back", "next"] {
            rig.run(&format!("lesson {line}")).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "smith/read-a-load\n"
        );

        let mut rig = Rig::new(samples());
        rig.desk.lab.guide.keep(file);
        let list = rig.run("lesson").unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let row = |id: &str| {
            list.lines()
                .find(|l| l.contains(id))
                .unwrap()
                .contains("finished")
        };
        assert_eq!(
            ["smith/1", "smith/2", "ultrasound/1"].map(row),
            [true, false, false]
        );
    }
}
