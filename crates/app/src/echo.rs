//! What a person changed by hand, as the commands that do the same.

use std::time::{Duration, Instant};

use egui::{Context, Event, Id};
use toml::{Table, Value};

use crate::app::WavelabApp;
use crate::project::{Looks, LOOK_KEY, OPEN_KEY};
use crate::tree::{self, Change};

/// Trials for one action.
const TRIALS: usize = 300;
/// So many of them to find the one setting that brings others along.
const CHOOSING: usize = 60;

/// The names of an example and of a clock's settings in a tab's table.
const EXAMPLE: &str = "started_from";
const PLAYING: &str = "playing";
const TIME: &str = "t";
const SPEED: &str = "speed";
/// The tab that another one follows.
const FOLLOWED: &str = "antenna";

/// A wheel that rests this long has stopped.
const REST: Duration = Duration::from_millis(350);
/// A key held longer without a word from it was let go elsewhere.
const HELD: Duration = Duration::from_secs(1);

/// Notices when somebody begins to do something in the window, and when it is over.
#[derive(Default)]
pub struct Hand {
    /// The state before, and the window's time then.
    begun: Option<(Table, f64)>,
    wheel: Option<Instant>,
    key: Option<Instant>,
    /// The text box somebody types in.
    typing: Option<Id>,
    /// One was left just now: egui may use its text a frame later.
    left: bool,
}

/// What a frame's input means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Nothing,
    Something,
    /// Something else than the text typed so far.
    Next,
}

impl Hand {
    /// Before a frame is drawn: does somebody act?
    pub fn hears(&mut self, ctx: &Context) -> Act {
        let now = Instant::now();
        let mut act = ctx.input(|i| i.pointer.any_pressed());
        let next = act && self.typing.is_some();
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    Event::PointerMoved(_)
                    | Event::MouseMoved(_)
                    | Event::PointerButton { .. }
                    | Event::PointerGone
                    | Event::WindowFocused(_)
                    | Event::Copy
                    | Event::Key { pressed: false, .. } => continue,
                    Event::MouseWheel { .. } | Event::Zoom(_) => self.wheel = Some(now),
                    _ => self.key = Some(now),
                }
                act = true;
            }
        });
        match (act, next) {
            (_, true) => Act::Next,
            (true, _) => Act::Something,
            _ => Act::Nothing,
        }
    }

    /// After a frame: is it over?
    pub fn rests(&mut self, ctx: &Context) -> bool {
        let typing = ctx
            .memory(|m| m.focused())
            .filter(|_| ctx.text_edit_focused());
        let left = self.typing.is_some() && self.typing != typing;
        self.typing = typing;
        if ctx.input(|i| i.pointer.any_down()) {
            return false;
        }
        if std::mem::replace(&mut self.left, left) {
            return true;
        }
        if left {
            ctx.request_repaint();
            return false;
        }
        let wait = |since: Option<Instant>, span: Duration| {
            let left = span
                .checked_sub(since?.elapsed())
                .filter(|d| !d.is_zero())?;
            ctx.request_repaint_after(left);
            Some(())
        };
        let held = ctx.input(|i| !i.keys_down.is_empty());
        let busy = typing.is_some()
            || wait(self.wheel, REST).is_some()
            || held && wait(self.key, HELD).is_some();
        !busy
    }

    pub fn busy(&self) -> bool {
        self.begun.is_some()
    }

    pub fn begin(&mut self, ctx: &Context, state: Option<Table>) {
        self.begun = state.map(|s| (s, ctx.input(|i| i.time)));
    }

    /// The commands for what was done up to now, `state`.
    pub fn end(&mut self, ctx: &Context, state: &Table) -> Echo {
        let Some((before, since)) = self.begun.take() else {
            return Echo::default();
        };
        if before == *state {
            return Echo::default();
        }
        // the clocks run on the same time
        let passed = ctx.input(|i| i.time) - since;
        commands(&before, state, Duration::from_secs_f64(passed.max(0.0)))
    }
}

/// Commands in order, and how many changes they leave out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Echo {
    pub lines: Vec<String>,
    pub missed: usize,
}

/// The commands that make `after` of `before`, two whole states `passed` apart.
///
/// Each is tried on a lab of its own, so typing them gives the same state.
/// What animations do by themselves is no change.
pub fn commands(before: &Table, after: &Table, passed: Duration) -> Echo {
    let mut work = Work {
        now: Table::new(),
        goal: Table::new(),
        noise: Vec::new(),
        echo: Echo::default(),
        left: TRIALS,
    };
    for (key, to) in after {
        let from = before.get(key);
        let needed = key == OPEN_KEY || key == FOLLOWED;
        if needed || from != Some(to) {
            work.goal.insert(key.clone(), to.clone());
            work.now.extend(from.map(|v| (key.clone(), v.clone())));
        }
    }
    if before.get(OPEN_KEY) != after.get(OPEN_KEY) {
        if let Some(tab) = after.get(OPEN_KEY) {
            work.now.insert(OPEN_KEY.into(), tab.clone());
            let tab = tab.as_str().unwrap_or("");
            work.echo.lines.push(format!("tab {tab}"));
        }
    }
    if !work.changes().is_empty() {
        work.settings();
    }
    work.clocks(passed);
    work.echo
}

struct Work {
    /// The groups that differ, as the lines so far make them.
    now: Table,
    /// The same groups after the action.
    goal: Table,
    /// Settings that a lab does not take exactly as they are.
    noise: Vec<String>,
    echo: Echo,
    left: usize,
}

impl Work {
    /// What is still to be done, clocks apart.
    fn changes(&self) -> Vec<Change> {
        self.from(&self.now)
    }

    fn from(&self, state: &Table) -> Vec<Change> {
        let mut all = tree::changes(&still(state), &still(&self.goal));
        all.retain(|c| !self.noise.contains(&c.path));
        all
    }

    fn accept(&mut self, line: String, state: Table) {
        self.echo.lines.push(line);
        self.now = state;
    }

    fn settings(&mut self) {
        if let Some(same) = tried(&self.now, |_| Ok(())) {
            let odd = tree::changes(&still(&self.now), &still(&same));
            self.noise = odd.into_iter().map(|c| c.path).collect();
        }
        for tab in WavelabApp::blank().tabs() {
            if self.goal.contains_key(tab.name()) {
                self.example(tab.name(), &tab.examples());
            }
        }
        let mut used: Vec<String> = Vec::new();
        loop {
            let mut open = self.changes();
            // a setting may be said twice: a later line can undo it (a chosen point, then the points)
            let said = |path: &String| used.iter().filter(|u| *u == path).count();
            open.retain(|c| c.to.is_some() && said(&c.path) < 2);
            if open.is_empty() || self.left == 0 {
                break;
            }
            let Some((path, line, state)) = self.best(&open, used.is_empty()) else {
                break;
            };
            used.push(path);
            self.accept(line, state);
        }
        self.echo.missed = self.changes().len();
    }

    /// An example was picked, now or once more after other changes.
    fn example(&mut self, tab: &str, titles: &[&str]) {
        let own = format!("{tab}.");
        let mine = |all: Vec<Change>| all.into_iter().filter(|c| c.path.starts_with(&own)).count();
        let changes = self.changes();
        let about = format!("{own}{EXAMPLE}");
        let picked = changes.iter().any(|c| c.path == about);
        let whole =
            |c: &Change| matches!(&c.to, Some(Value::Array(a)) if a.iter().any(Value::is_table));
        let list = changes.iter().any(|c| c.path.starts_with(&own) && whole(c));
        let much = mine(changes);
        // one plain setting is better said by its name
        if much == 0 || much == 1 && !picked && !list {
            return;
        }
        let title = tree::at(&self.goal, &about).and_then(Value::as_str);
        for (i, name) in titles.iter().enumerate() {
            if title.is_some_and(|t| t != *name) {
                continue;
            }
            let Some(state) = tried(&self.now, |lab| {
                let at = lab.tabs().iter().position(|m| m.name() == tab);
                lab.open_example(at.ok_or("no such tab")?, i);
                Ok(())
            }) else {
                continue;
            };
            let rest = mine(self.from(&state));
            if rest == 0 || picked && rest < much {
                self.accept(format!("example {tab} {}", i + 1), state);
                return;
            }
        }
    }

    /// The setting that, once set, leaves the least to do; of two such the shorter line.
    fn best(&mut self, open: &[Change], first: bool) -> Option<(String, String, Table)> {
        let much = self.changes().len();
        // later on, the first that helps will do
        let choose = first || self.left + CHOOSING > TRIALS;
        let mut best: Option<((usize, usize), String, String, Table)> = None;
        for c in open {
            let Some(to) = &c.to else { continue };
            let Some((line, state)) = self.set(&c.path, to) else {
                continue;
            };
            let rest = self.from(&state).len();
            // whoever moved a slider chose a round value, not what follows from it
            let rank = (rest, line.len() - c.path.len());
            if best.as_ref().is_none_or(|b| rank < b.0) {
                best = Some((rank, c.path.clone(), line, state));
            }
            if !choose && rest < much {
                break;
            }
        }
        best.map(|(_, path, line, state)| (path, line, state))
    }

    /// The line that gives a setting this value, and what comes of it.
    fn set(&mut self, path: &str, to: &Value) -> Option<(String, Table)> {
        for text in tree::typed(to) {
            self.left = self.left.checked_sub(1)?;
            let line = format!("set {path} {}", word(&text));
            // a new line would end the command in a file
            if line.contains('\n') {
                continue;
            }
            let Some(state) = set(&self.now, path, &text) else {
                continue;
            };
            let arrived = tree::at(&state, path).map(|v| (v.clone(), to.clone()));
            let table = |v| Table::from_iter([(String::new(), v)]);
            if arrived.is_some_and(|(a, b)| tree::changes(&table(a), &table(b)).is_empty()) {
                let line = match path.strip_prefix("look.") {
                    Some(name @ ("theme" | "notation")) => format!("{name} {}", word(&text)),
                    _ => line,
                };
                return Some((line, state));
            }
        }
        None
    }

    /// Play, pause and a time that somebody chose.
    fn clocks(&mut self, passed: Duration) {
        let open = self.goal.get(OPEN_KEY).and_then(Value::as_str);
        let Some(tab) = open.map(str::to_owned) else {
            return;
        };
        let Some(Value::Table(goal)) = self.goal.get(&tab) else {
            return;
        };
        let names = goal.iter().filter(|(_, v)| is_clock(v));
        for name in names.map(|(k, _)| k.clone()).collect::<Vec<_>>() {
            let path = format!("{tab}.{name}");
            let clock = |all: &Table| tree::at(all, &path).and_then(Clock::read);
            let (Some(from), Some(to)) = (clock(&self.now), clock(&self.goal)) else {
                continue;
            };
            // this one stops where the last wave has died out, then starts again
            let end = tree::at(&self.goal, &format!("{tab}.shown_delays"))
                .and_then(Value::as_float)
                .filter(|_| name == "transient_clock");
            let time = to.chosen(&from, passed, end);
            let time = time.map(|t| {
                let text = &tree::typed(&Value::Float(t))[0];
                format!("set {path}.{TIME} {text}")
            });
            let switch = (from.playing != to.playing).then(|| {
                let shown = tried(&self.now, |lab| {
                    lab.play(to.playing);
                    Ok(())
                });
                match shown.as_ref().and_then(clock) {
                    Some(c) if c.playing != from.playing => {
                        if to.playing { "play" } else { "pause" }.to_owned()
                    }
                    _ => {
                        let text = &tree::typed(&to.playing.into())[0];
                        format!("set {path}.{PLAYING} {text}")
                    }
                }
            });
            let lines = if to.playing {
                [time, switch]
            } else {
                [switch, time]
            };
            self.echo.lines.extend(lines.into_iter().flatten());
        }
    }
}

struct Clock {
    playing: bool,
    speed: f64,
    t: f64,
}

impl Clock {
    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            playing: v.get(PLAYING)?.as_bool()?,
            speed: v.get(SPEED)?.as_float()?,
            t: v.get(TIME)?.as_float()?,
        })
    }

    /// The time, unless the clock came there by itself.
    fn chosen(&self, from: &Self, passed: Duration, end: Option<f64>) -> Option<f64> {
        let ran = from.playing || self.playing;
        // the first frame counts too: a tenth of a second at most, and some to spare
        let most = if ran {
            self.speed.max(from.speed) * (passed.as_secs_f64() + 0.2)
        } else {
            0.0
        };
        let went = self.t - from.t;
        let again = ran && self.t <= most && end.is_none_or(|e| from.t + most > e);
        if again || (0.0..=most).contains(&went) {
            return None;
        }
        // Restart, and a moment later
        Some(if self.playing && self.t <= most {
            0.0
        } else {
            self.t
        })
    }
}

/// `state` after something was done to it.
///
/// Only the groups in `state` are listed again. None if it was refused.
fn tried(state: &Table, act: impl FnOnce(&mut WavelabApp) -> Result<(), String>) -> Option<Table> {
    let mut lab = WavelabApp::blank();
    let mut rest = state.clone();
    let look = rest.remove(LOOK_KEY);
    lab.take(rest).ok()?;
    act(&mut lab).ok()?;
    let mut out = lab.tables().ok()?;
    out.retain(|k, _| state.contains_key(k));
    out.extend(look.map(|l| (LOOK_KEY.to_owned(), l)));
    Some(out)
}

/// `state` after `set PATH TEXT`.
fn set(state: &Table, path: &str, text: &str) -> Option<Table> {
    let edit = tree::edit(state, path, text).ok()?;
    if edit.group == LOOK_KEY {
        let look = Looks::parse(&edit.table).ok()?.0.table();
        let mut out = state.clone();
        out.insert(edit.group, look.into());
        return Some(out);
    }
    tried(state, |lab| {
        let i = lab.tabs().iter().position(|m| m.name() == edit.group);
        lab.change(i.ok_or("no such tab")?, edit.table)
    })
}

/// A value as `set` takes it: quoted only where the words would not come back.
fn word(text: &str) -> String {
    let words = console::words::split(text).unwrap_or_default();
    if !words.is_empty() && words[0] != "=" && words.join(" ") == text {
        text.to_owned()
    } else {
        console::words::quote(text)
    }
}

fn is_clock(v: &Value) -> bool {
    Clock::read(v).is_some()
}

/// Without what animations change.
fn still(state: &Table) -> Table {
    let still = |(k, v): (&String, &Value)| {
        let v = match v {
            Value::Table(t) => {
                let mut t = still(t);
                if is_clock(v) {
                    t.retain(|k, _| k == SPEED);
                }
                t.into()
            }
            other => other.clone(),
        };
        (k.clone(), v)
    };
    state.iter().map(still).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refuses where nothing moves: no line of the echo may be idle.
    fn moves(lab: &mut WavelabApp, on: bool) -> Result<(), String> {
        lab.play(on).map_or(Ok(()), Err)
    }

    fn moment() -> Duration {
        Duration::from_millis(50)
    }

    /// Run the lines on the state before.
    fn replay(before: &Table, lines: &[String]) -> Table {
        let mut state = before.clone();
        for line in lines {
            let words = console::words::split(line).unwrap();
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            state = match words.as_slice() {
                ["tab", name] => {
                    state.insert(OPEN_KEY.into(), (*name).into());
                    Some(state)
                }
                ["example", tab, n] => tried(&state, |lab| {
                    let i = lab.tabs().iter().position(|m| m.name() == *tab);
                    lab.open_example(i.unwrap(), n.parse::<usize>().unwrap() - 1);
                    Ok(())
                }),
                ["play"] => tried(&state, |lab| moves(lab, true)),
                ["pause"] => tried(&state, |lab| moves(lab, false)),
                ["theme" | "notation", v] => set(&state, &format!("look.{}", words[0]), v),
                ["set", name, rest @ ..] => set(&state, name, &rest.join(" ")),
                _ => None,
            }
            .unwrap_or_else(|| panic!("refused: {line}"));
        }
        state
    }

    fn check(before: &Table, after: &Table) -> Echo {
        let echo = commands(before, after, moment());
        let got = replay(before, &echo.lines);
        if echo.missed == 0 {
            let off = tree::changes(&still(&got), &still(after));
            assert!(off.is_empty(), "{:?}\n{off:?}", echo.lines);
        }
        echo
    }

    fn fresh() -> Table {
        let mut all = WavelabApp::blank().tables().unwrap();
        for m in WavelabApp::blank().tabs() {
            let state = tried(&all, |lab| {
                let i = lab.tabs().iter().position(|t| t.name() == m.name());
                lab.open_example(i.unwrap(), 0);
                Ok(())
            });
            all = state.unwrap();
        }
        let ctx = Context::default();
        all.insert(LOOK_KEY.into(), crate::project::look(&ctx).into());
        all.insert(OPEN_KEY.into(), "line".into());
        all
    }

    fn change(state: &Table, line: &str) -> Table {
        replay(state, &[line.to_owned()])
    }

    #[test]
    fn one_setting_is_one_line() {
        let before = fresh();
        for line in [
            "tab smith",
            "set line.z0 75",
            "set line.z0 73.28571428571429",
            "set line.show.parts on",
            "set line.readout_panel off",
            "set line.clock.speed 0.5",
            "set smith.view.center [0.1, -0.25]",
            "set smith.points.0.name New load",
            "set smith.selected none",
            "set antenna.steer_deg 60",
            "set field.linked off",
            "set field.camera.yaw_deg 12.5",
            "set ultrasound.array.columns 16",
            "set look.fog 0.3",
            "set look.style paper",
            "set look.background \"#102030\"",
            "set look.sun_azimuth 33",
            "theme dark",
            "notation engineering",
            "pause",
            "example line 7",
            "example smith 4",
        ] {
            let line = line.replace("\"#102030\"", &console::words::quote("#102030"));
            let mut before = before.clone();
            if line.starts_with("set antenna") {
                before = change(&before, "example antenna 8");
            }
            let after = change(&before, &line);
            assert_ne!(before, after, "{line}");
            let mut lines = commands(&before, &after, moment()).lines;
            if line == "example smith 4" {
                assert_eq!(lines.remove(0), "tab smith");
            }
            assert_eq!(lines, [line]);
        }
    }

    #[test]
    fn every_example_is_known_again() {
        let before = fresh();
        for m in WavelabApp::blank().tabs() {
            for k in 1..=m.examples().len() {
                let line = format!("example {} {k}", m.name());
                let after = change(&before, &line);
                let echo = check(&before, &after);
                let lines: Vec<_> = echo
                    .lines
                    .iter()
                    .filter(|l| !l.starts_with("tab"))
                    .collect();
                assert!(lines.is_empty() || *lines == [&line], "{line}: {lines:?}");
                assert_eq!(echo.missed, 0);
            }
        }
    }

    /// Any state from any other, setting by setting.
    #[test]
    fn whole_states_are_reached_without_an_example() {
        for m in WavelabApp::blank().tabs() {
            let n = m.examples().len();
            let mut most = (0, String::new());
            for k in 1..=n {
                let a = change(&fresh(), &format!("example {} {k}", m.name()));
                let mut b = change(&a, &format!("example {} {}", m.name(), k % n + 1));
                let own = |t: &Table| t[m.name()].get(EXAMPLE).cloned();
                if let Some(about) = own(&a) {
                    b[m.name()][EXAMPLE] = about;
                }
                let t = Instant::now();
                let echo = check(&a, &b);
                println!(
                    "{} {k}: {} lines, {} missed, {:?}",
                    m.name(),
                    echo.lines.len(),
                    echo.missed,
                    t.elapsed()
                );
                if echo.missed > most.0 {
                    most = (echo.missed, format!("{:?}", echo.lines));
                }
            }
            println!("{most:?}");
        }
    }

    #[test]
    fn a_load_sent_to_the_smith_chart() {
        let before = change(&fresh(), "example line 2");
        let mut lab = WavelabApp::blank();
        let mut state = before.clone();
        let look = state.remove(LOOK_KEY);
        lab.take(state).unwrap();
        lab.send(crate::module::Request::SmithLoad {
            z0: 100.0,
            z_load: rf_core::C64::new(200.0, 0.0),
            toward_gen: 0.163,
            loss_db: 0.0,
            line: rf_core::Medium {
                freq_hz: 1e8,
                velocity_factor: 0.66,
            },
        });
        let mut after = lab.tables().unwrap();
        after.extend(look.map(|l| (LOOK_KEY.to_owned(), l)));
        let echo = check(&before, &after);
        assert_eq!((echo.missed, &*echo.lines[0]), (0, "tab smith"), "{echo:?}");
    }

    #[test]
    fn time_is_told_only_when_somebody_chose_it() {
        let before = change(&fresh(), "example line 7");
        let at = |state: &Table, t: f64, playing: bool| {
            let mut out = state.clone();
            let clock = out["line"]["transient_clock"].as_table_mut().unwrap();
            clock.insert(TIME.into(), t.into());
            clock.insert(PLAYING.into(), playing.into());
            out
        };
        let lines = |a: &Table, b: &Table| commands(a, b, Duration::from_secs(1)).lines;
        let none: [&str; 0] = [];
        let run = at(&before, 3.0, true);
        assert_eq!(lines(&run, &at(&run, 3.5, true)), none);
        assert_eq!(lines(&run, &at(&run, 3.5, false)), ["pause"]);
        let scrub = ["pause", "set line.transient_clock.t 6.25"];
        assert_eq!(lines(&run, &at(&run, 6.25, false)), scrub);
        // Restart
        let again = ["set line.transient_clock.t 0"];
        assert_eq!(lines(&run, &at(&run, 0.01, true)), again);
        let held = at(&before, 3.0, false);
        assert_eq!(lines(&held, &at(&held, 3.01, true)), ["play"]);
        assert_eq!(
            lines(&held, &at(&held, 0.01, true)),
            ["set line.transient_clock.t 0", "play"]
        );
        // a slow frame before the click
        let slow = 3.0 + 0.6 * (1.0 + f64::from(0.1_f32));
        assert_eq!(lines(&run, &at(&run, slow, true)), none);
        // it starts again by itself
        let late = at(&before, 9.1, true);
        assert_eq!(lines(&late, &at(&late, 0.2, true)), none);
    }
}
