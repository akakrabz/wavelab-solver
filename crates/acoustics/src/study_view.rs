//! Sweeps and random changes: what becomes of the false copies as sizes change.

use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use lab_ui::plot::{tick_label, Legend};
use lab_ui::{fmt, Palette, Plot};
use mic_array::{figure, Knows, Plan, Run as Done, Spread, Spreading, Steps, Table, Vary};
use sound_solver::{Options, Stop};
use std::sync::{Arc, Mutex, Weak};

use crate::array_view::Way;
use crate::lab::seconds;
use crate::pattern_view::aged;
use crate::setup::{Fineness, Inputs, Setup, Whence};
use crate::work::{Job, Run, LIBS};

/// Levels like this mean that there is no copy at all, dB.
const NONE: f64 = -119.0;

/// Which number of a run is on show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Figure {
    Typical,
    #[default]
    Worst,
    TypicalAdded,
    WorstAdded,
    Off,
    Gain,
    Width,
}

impl Figure {
    pub const WORDS: [(Figure, &'static str); 7] = [
        (Figure::Typical, "typical"),
        (Figure::Worst, "worst"),
        (Figure::TypicalAdded, "typical-added"),
        (Figure::WorstAdded, "worst-added"),
        (Figure::Off, "pointing"),
        (Figure::Gain, "gain"),
        (Figure::Width, "width"),
    ];

    pub fn title(self) -> &'static str {
        match self {
            Figure::Typical => "typical false copy",
            Figure::Worst => "worst false copy",
            Figure::TypicalAdded => "typical copy, board and parts only",
            Figure::WorstAdded => "worst copy, board and parts only",
            Figure::Off => "largest pointing error",
            Figure::Gain => "gain straight ahead",
            Figure::Width => "width of the beam",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Figure::Off | Figure::Width => "°",
            _ => "dB",
        }
    }

    fn column(self) -> usize {
        match self {
            Figure::Typical => figure::TYPICAL,
            Figure::Worst => figure::WORST,
            Figure::TypicalAdded => figure::TYPICAL_ADDED,
            Figure::WorstAdded => figure::WORST_ADDED,
            Figure::Off => figure::OFF,
            Figure::Gain => figure::GAIN,
            Figure::Width => figure::WIDTH,
        }
    }

    fn say(self, x: f64) -> String {
        if x <= NONE && self.unit() == "dB" {
            return "none".into();
        }
        let gap = if self.unit() == "°" { "" } else { " " };
        format!("{}{gap}{}", fmt::fixed(x, 1), self.unit())
    }
}

/// A named size that changes. Metres, degrees, Hz, °C or dB, as its name asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub name: String,
    pub from: f64,
    pub to: f64,
    pub count: usize,
    /// Standard deviation of a random change.
    pub spread: f64,
}

impl Change {
    /// A little to both sides of the value there is now.
    pub fn near(name: &str, now: Option<f64>) -> Self {
        let (mid, half) = match unit(name).0 {
            "Hz" => (40e3, 5e3),
            "°C" => (20.0, 20.0),
            "dB" => (0.0, 2.0),
            "degrees" => (0.0, 10.0),
            "" => (1.0, 0.1),
            _ => (0.0, 4e-3),
        };
        let mid = now.unwrap_or(mid);
        let all = span(name);
        let end = |x: f64| {
            // -0.026, not -0.026000000000000002
            let x = (x * 1e7).round() / 1e7;
            x.clamp(*all.start(), *all.end())
        };
        Self {
            name: name.into(),
            from: end(mid - half),
            to: end(mid + half),
            count: 9,
            spread: end(half / 8.0),
        }
    }
}

/// What a named size is given in: the unit of its settings, that of its box, and how many of the
/// first one of the second is.
pub fn unit(name: &str) -> (&'static str, &'static str, f64) {
    match name.rsplit('.').next().unwrap_or(name) {
        "frequency" => ("Hz", "kHz", 1e3),
        "temperature" => ("°C", "°C", 1.0),
        "gain" => ("dB", "dB", 1.0),
        "phase" | "turn" | "turn_deg" => ("degrees", "°", 1.0),
        "scale" => ("", "", 1.0),
        _ => ("m", "mm", 1e-3),
    }
}

/// Range of such a size.
pub fn span(name: &str) -> std::ops::RangeInclusive<f64> {
    match unit(name).0 {
        "Hz" => 100.0..=250e3,
        "°C" => -40.0..=85.0,
        "dB" => -40.0..=40.0,
        "degrees" => -180.0..=180.0,
        "" => 1e-6..=1e3,
        _ => -0.5..=0.5,
    }
}

/// The name and the factor under which a plan knows it.
fn known(name: &str) -> (String, f64) {
    let name = name.strip_suffix("_deg").unwrap_or(name);
    let factor = if unit(name).0 == "degrees" {
        std::f64::consts::PI / 180.0
    } else {
        1.0
    };
    (name.to_owned(), factor)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    /// Random changes, or steps.
    pub random: bool,
    pub runs: usize,
    pub seed: usize,
    pub way: Way,
    /// Each board has its own calibration, not that of the drawing.
    pub each: bool,
    pub figure: Figure,
    pub sizes: Vec<Change>,
}

impl Default for Study {
    fn default() -> Self {
        Self {
            random: false,
            runs: 100,
            seed: 1,
            way: Way::Plain,
            each: false,
            figure: Figure::Worst,
            sizes: vec![Change {
                name: "c1.x".into(),
                from: -0.034,
                to: -0.026,
                count: 9,
                spread: 0.5e-3,
            }],
        }
    }
}

impl Study {
    /// What the results depend on.
    fn vary(&self) -> Vary {
        let steps = |c: &Change| {
            let (what, k) = known(&c.name);
            Steps {
                what,
                from: c.from * k,
                to: c.to * k,
                count: c.count,
            }
        };
        let spread = |c: &Change| {
            let (what, k) = known(&c.name);
            Spread {
                what,
                kind: Spreading::Normal,
                size: c.spread * k,
                together: false,
            }
        };
        if self.random {
            Vary::Chance {
                spreads: self.sizes.iter().map(spread).collect(),
                runs: self.runs,
                seed: self.seed as u64,
            }
        } else {
            Vary::Steps(self.sizes.iter().map(steps).collect())
        }
    }
}

/// All that the results of a study depend on.
#[derive(Clone, PartialEq)]
struct Basis {
    inputs: Inputs,
    vary: Vary,
    mode: mic_array::Mode,
    knows: Knows,
    echoes: Whence,
}

/// A study under way, or done.
pub struct Going {
    job: Arc<Job<Table>>,
    live: Arc<Mutex<Vec<Done>>>,
    planned: usize,
    basis: Basis,
    columns: Vec<String>,
    figure: Figure,
}

impl Going {
    fn count(&self) -> usize {
        self.live.lock().map_or(0, |l| l.len())
    }
}

impl Run for Going {
    fn words(&self) -> String {
        let n = self.count();
        let mut out = format!("Study: {n} of {} runs", self.planned);
        if n > 0 && n < self.planned {
            let each = self.job.begun.elapsed() / n as u32;
            out += &format!(", about {} left", seconds(each * (self.planned - n) as u32));
        }
        out
    }

    fn stop(&self) {
        self.job.stop.stop();
    }

    fn over(&self) -> bool {
        self.job.ended().is_some()
    }

    fn outcome(&self) -> Result<String, String> {
        match self.job.ended() {
            Some(Ok(_)) if self.job.stop.stopped() => Err(Stop::WORDS.into()),
            Some(Ok(t)) => Ok(summary(&t, self.figure, self.basis.echoes)),
            Some(Err(e)) => Err(e),
            None => Err("It is not over yet.".into()),
        }
    }
}

/// What came out, in a few lines.
fn summary(t: &Table, of: Figure, from: Whence) -> String {
    let Some(s) = t.summary(of.column(), None) else {
        let why = t.runs.iter().find_map(|r| r.figures.as_ref().err());
        let why = why.map_or("nothing ran".into(), Clone::clone);
        return format!("No run gave a result: {why}");
    };
    let failed = match s.failed {
        0 => String::new(),
        n => format!(" {n} runs gave nothing."),
    };
    let head = format!("{} runs.{failed}", s.count + s.failed);
    let range = format!(
        "{}, echoes {}: {} in the middle, {} to {}, 95 of 100 below {}.",
        of.title(),
        from.title(),
        of.say(s.middle),
        of.say(s.least),
        of.say(s.most),
        of.say(s.high)
    );
    let mover = s
        .drivers
        .first()
        .filter(|d| d.strength() > s.chance && t.inputs.len() > 1);
    let mover = mover.map(|d| format!(" Strongest cause: {}.", t.inputs[d.input].name));
    let mut range = range;
    if let Some(c) = range.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    format!("{head} {range}{}", mover.unwrap_or_default())
}

/// The last study, for a picture of the tab that is made elsewhere in this program.
static LAST: Mutex<Option<Weak<Going>>> = Mutex::new(None);

#[derive(Default)]
pub struct StudyView {
    going: Option<Arc<Going>>,
}

impl Drop for StudyView {
    fn drop(&mut self) {
        self.stop();
    }
}

impl StudyView {
    pub fn stop(&mut self) {
        if let Some(g) = &self.going {
            g.stop();
        }
    }

    pub fn running(&self) -> Option<&Arc<Going>> {
        self.going.as_ref().filter(|g| !g.over())
    }

    /// The study of another copy of the tab, as when a picture is made, if it is for the same.
    pub fn collect(&mut self, st: &Setup) {
        if self.going.is_some() {
            return;
        }
        let last = LAST.lock().ok().and_then(|l| l.as_ref()?.upgrade());
        self.going = last.filter(|g| g.over() && g.basis == Self::basis(st));
    }

    fn basis(st: &Setup) -> Basis {
        let s = &st.study;
        Basis {
            inputs: st.inputs(),
            vary: s.vary(),
            mode: s.way.mode(&st.array),
            echoes: st.array.echoes,
            knows: match (s.way, s.each) {
                (Way::Plain, _) => Knows::Ideal,
                (_, false) => Knows::Drawn,
                (_, true) => Knows::Own,
            },
        }
    }

    pub fn start(&mut self, st: &Setup) -> Result<Arc<Going>, String> {
        if self.running().is_some() {
            return Err("A study is running already. `stop` ends it.".into());
        }
        if st.scene.ports.len() < 2 {
            return Err("A study needs at least two microphones: it looks at their beam.".into());
        }
        if st.study.sizes.is_empty() {
            return Err("No size changes. Add one, such as: sweep c1.x -34mm -26mm 9".into());
        }
        let basis = Self::basis(st);
        let mut plan = Plan::new(st.scene.clone(), basis.vary.clone());
        plan.frequencies = vec![st.frequency];
        // the temperature with this speed of sound: c grows with the root of the absolute one
        let zero = mic_array::air(0.0).c;
        plan.celsius = 273.15 * ((st.air().c / zero).powi(2) - 1.0);
        plan.detail = (st.fineness != Fineness::Medium).then(|| st.detail());
        plan.options = Options {
            method: st.method,
            libs: LIBS.get().and_then(|find| find()),
        };
        (plan.mode, plan.knows) = (basis.mode, basis.knows);
        plan.echoes = basis.echoes.echoes(&st.scene);
        // steps are changes of the design, and whoever builds it knows them
        plan.told = !st.study.random;
        let columns = plan.inputs()?.iter().map(|c| c.label()).collect();
        let live: Arc<Mutex<Vec<Done>>> = Arc::default();
        let (planned, seen) = (plan.count(), live.clone());
        let job = Job::start("study", move |job| {
            let each = |r: &Done| {
                if let Ok(mut all) = seen.lock() {
                    all.push(r.clone());
                }
            };
            plan.run(&each, &job.stop)
        })?;
        let going = Arc::new(Going {
            job,
            live,
            planned,
            basis,
            columns,
            figure: st.study.figure,
        });
        if let Ok(mut last) = LAST.lock() {
            *last = Some(Arc::downgrade(&going));
        }
        self.going = Some(going.clone());
        Ok(going)
    }

    /// The runs as a table for a file.
    pub fn csv(&self) -> Option<String> {
        let table = self.going.as_ref()?.job.ended()?.ok()?;
        Some(table.csv())
    }

    /// The results are for what is set now.
    fn fresh(&self, st: &Setup) -> bool {
        self.going
            .as_ref()
            .is_none_or(|g| g.basis == Self::basis(st))
    }

    pub fn rows(&self, st: &Setup) -> Vec<(String, String)> {
        let Some(g) = &self.going else {
            return vec![("Study".into(), "none yet".into())];
        };
        let state = if !g.over() {
            format!("{} of {} runs", g.count(), g.planned)
        } else if self.fresh(st) {
            format!("{} runs, current", g.count())
        } else {
            format!("{} runs, old: something changed since", g.count())
        };
        let mut out = vec![
            ("Study".to_owned(), state),
            ("Echoes".to_owned(), g.basis.echoes.title().to_owned()),
        ];
        let Some(Ok(t)) = g.job.ended() else {
            return out;
        };
        for (f, _) in Figure::WORDS {
            if let Some(s) = t.summary(f.column(), None) {
                let mut name = f.title().to_owned();
                if let Some(c) = name.get_mut(0..1) {
                    c.make_ascii_uppercase();
                }
                let text = format!(
                    "{} ({} to {})",
                    f.say(s.middle),
                    f.say(s.least),
                    f.say(s.most)
                );
                out.push((name, text));
            }
        }
        out
    }

    pub fn show(&mut self, ui: &mut Ui, st: &Setup) {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let pal = Palette::of(ui);
        let Some(g) = &self.going else {
            let text =
                "No study yet. Choose sizes in the panel and press Run.\n\nOr type, for example:\n\
                        sweep c1.x -34mm -26mm 9\nmonte 100 c1.x=0.5mm c1.y=0.5mm";
            let galley = ui.painter().layout(
                text.into(),
                FontId::proportional(13.0),
                pal.weak,
                rect.width() - 20.0,
            );
            ui.painter()
                .galley(rect.center() - 0.5 * galley.size(), galley, pal.weak);
            return;
        };
        if !g.over() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        }
        let fresh = self.fresh(st);
        let mut runs = g.live.lock().map(|l| l.clone()).unwrap_or_default();
        runs.sort_by_key(|r| r.number);
        let (head, body) = rect.split_top_bottom_at_y(rect.top() + 24.0);
        let words = if !g.over() {
            g.words()
        } else if !fresh {
            "Old: something changed since this study. Run it again.".into()
        } else {
            match g.outcome() {
                Ok(text) => text,
                Err(e) if e == Stop::WORDS => {
                    format!("Stopped after {} of {} runs.", g.count(), g.planned)
                }
                Err(e) => format!("The study failed: {e}"),
            }
        };
        let ink = if g.over() && fresh { pal.ink } else { pal.mark };
        let galley =
            ui.painter()
                .layout(words, FontId::proportional(12.0), ink, head.width() - 12.0);
        let extra = (galley.size().y - 18.0).max(0.0);
        ui.painter().galley(head.min + vec2(6.0, 3.0), galley, ink);
        let body = Rect::from_min_max(body.min + vec2(0.0, extra), body.max);
        if g.columns.len() == 2 && matches!(g.basis.vary, Vary::Steps(_)) {
            table(ui, st.study.figure, g, &runs, body, fresh);
        } else if let Vary::Steps(_) = g.basis.vary {
            let (a, b) = halves(body);
            copies(ui, g, &runs, a, fresh);
            if let Some(b) = b {
                other(ui, st.study.figure, g, &runs, b, fresh);
            }
        } else {
            let (a, b) = halves(body);
            histogram(ui, st.study.figure, &runs, a, fresh);
            if let Some(b) = b {
                causes(ui, st.study.figure, g, b, fresh);
            }
        }
    }
}

fn halves(r: Rect) -> (Rect, Option<Rect>) {
    if r.width() > 760.0 {
        let (a, b) = r.split_left_right_at_fraction(0.56);
        (a, Some(b))
    } else if r.height() > 330.0 {
        let (a, b) = r.split_top_bottom_at_fraction(0.55);
        (a, Some(b))
    } else {
        (r, None)
    }
}

/// `(input, figure)` of the runs that gave something.
fn points(runs: &[Done], of: Figure) -> Vec<(f64, f64)> {
    let one = |r: &Done| {
        let y = *r.figures.as_ref().ok()?.get(of.column())?;
        Some((*r.inputs.first()?, y)).filter(|p| p.1.is_finite())
    };
    runs.iter().filter_map(one).collect()
}

/// A round range around values.
fn around(v: impl Iterator<Item = f64>, least: f64) -> (f64, f64) {
    let (lo, hi) = v.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    if lo > hi {
        return (0.0, 1.0);
    }
    let gap = (0.12 * (hi - lo)).max(0.5 * (least - (hi - lo))).max(1e-9);
    (lo - gap, hi + gap)
}

fn plot(ui: &Ui, rect: Rect, x: (f64, f64), y: (f64, f64)) -> Option<Plot> {
    let mut frame = Plot::inner(rect);
    frame.min.y += 14.0;
    (frame.width() > 40.0 && frame.height() > 30.0).then(|| Plot::new(ui, frame, x, y))
}

/// Typical and worst copies along a sweep.
fn copies(ui: &Ui, g: &Going, runs: &[Done], rect: Rect, fresh: bool) {
    let all = [
        Figure::Worst,
        Figure::Typical,
        Figure::WorstAdded,
        Figure::TypicalAdded,
    ];
    let lines = all.map(|f| points(runs, f));
    let x = ends(g);
    let y = around(lines.iter().flatten().map(|p| p.1), 6.0);
    let Some(plot) = plot(ui, rect, x, y) else {
        return;
    };
    let pal = plot.pal;
    plot.background();
    plot.x_axis(&g.columns[0], tick_label);
    plot.y_axis("false copies, dB under the echo");
    let c = [pal.h, pal.e, pal.h, pal.e].map(|c| aged(c, fresh));
    for (k, v) in lines.iter().enumerate() {
        if k < 2 {
            plot.line(v.iter().copied(), Stroke::new(1.8, c[k]));
            v.iter().for_each(|p| plot.dot(p.0, p.1, 3.2, c[k]));
        } else {
            plot.dashed(v.iter().copied(), Stroke::new(1.3, c[k]));
        }
    }
    plot.border();
    if plot.frame.width() > 300.0 {
        plot.legend_above(&[
            Legend::solid("worst", c[0]),
            Legend::solid("typical", c[1]),
            Legend::dashed("board and parts only", pal.weak),
        ]);
    }
}

/// First and last value of a sweep, in the column's unit.
fn ends(g: &Going) -> (f64, f64) {
    let Vary::Steps(all) = &g.basis.vary else {
        return (0.0, 1.0);
    };
    let s = &all[0];
    let k = match unit(&s.what).0 {
        "m" => 1e3,
        "degrees" => 180.0 / std::f64::consts::PI,
        _ => 1.0,
    };
    let (a, b) = (s.from.min(s.to) * k, s.from.max(s.to) * k);
    let gap = (0.03 * (b - a)).max(1e-6);
    (a - gap, b + gap)
}

fn other(ui: &Ui, of: Figure, g: &Going, runs: &[Done], rect: Rect, fresh: bool) {
    // the copies are on show already
    let of = match of {
        Figure::Off | Figure::Width => of,
        _ => Figure::Gain,
    };
    let v = points(runs, of);
    let Some(plot) = plot(ui, rect, ends(g), around(v.iter().map(|p| p.1), 0.5)) else {
        return;
    };
    plot.background();
    plot.x_axis(&g.columns[0], tick_label);
    plot.y_axis(&format!("{}, {}", of.title(), of.unit()));
    let c = aged(plot.pal.fwd, fresh);
    plot.line(v.iter().copied(), Stroke::new(1.8, c));
    v.iter().for_each(|p| plot.dot(p.0, p.1, 3.2, c));
    plot.border();
}

/// Two sizes at once: a coloured table.
fn table(ui: &Ui, of: Figure, g: &Going, runs: &[Done], rect: Rect, fresh: bool) {
    let Vary::Steps(all) = &g.basis.vary else {
        return;
    };
    let (n, m) = (all[0].count.max(1), all[1].count.max(1));
    let pal = Palette::of(ui);
    let frame = Rect::from_min_max(rect.min + vec2(64.0, 26.0), rect.max - vec2(12.0, 40.0));
    if frame.width() < 40.0 || frame.height() < 40.0 {
        return;
    }
    let value = |r: &Done| r.figures.as_ref().ok()?.get(of.column()).copied();
    let good: Vec<f64> = runs
        .iter()
        .filter_map(value)
        .filter(|v| v.is_finite())
        .collect();
    let (lo, hi) = good
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    let p = ui.painter_at(rect);
    let cell = vec2(frame.width() / n as f32, frame.height() / m as f32);
    let small = FontId::proportional(11.0);
    let place = |i: usize, j: usize| {
        // the second size grows upwards
        let min = frame.left_bottom() + vec2(i as f32 * cell.x, -(j as f32 + 1.0) * cell.y);
        Rect::from_min_size(min, cell)
    };
    for r in runs {
        let (i, j) = (r.number / m, r.number % m);
        let cell = place(i, j).shrink(0.5);
        match value(r).filter(|v| v.is_finite()) {
            Some(v) => {
                let t = if hi - lo > 1e-9 {
                    ((v - lo) / (hi - lo)) as f32
                } else {
                    0.5
                };
                let c = aged(pal.level(t), fresh);
                p.rect_filled(cell, 0.0, c);
                if cell.width() > 34.0 && cell.height() > 14.0 {
                    let ink = if lab_ui::render::luma(c) > 0.35 {
                        egui::Color32::from_gray(15)
                    } else {
                        egui::Color32::from_gray(240)
                    };
                    let text = fmt::fixed(v, 1);
                    p.text(
                        cell.center(),
                        Align2::CENTER_CENTER,
                        text,
                        small.clone(),
                        ink,
                    );
                }
            }
            None => {
                p.rect_stroke(cell, 0.0, Stroke::new(1.0, pal.grid), StrokeKind::Inside);
                p.text(
                    cell.center(),
                    Align2::CENTER_CENTER,
                    "–",
                    small.clone(),
                    pal.weak,
                );
            }
        }
        // values along both sides
        let skip = |k: usize, count: usize, room: f32| {
            k.is_multiple_of(((count as f32 / room).ceil() as usize).max(1))
        };
        if j == 0 && skip(i, n, frame.width() / 46.0) {
            let at = pos2(place(i, 0).center().x, frame.bottom() + 4.0);
            p.text(
                at,
                Align2::CENTER_TOP,
                fmt::sig(r.inputs[0], 3),
                small.clone(),
                pal.weak,
            );
        }
        if i == 0 && skip(j, m, frame.height() / 16.0) {
            let at = pos2(frame.left() - 5.0, place(0, j).center().y);
            p.text(
                at,
                Align2::RIGHT_CENTER,
                fmt::sig(r.inputs[1], 3),
                small.clone(),
                pal.weak,
            );
        }
    }
    p.rect_stroke(frame, 0.0, Stroke::new(1.0, pal.frame), StrokeKind::Outside);
    let font = FontId::proportional(12.0);
    p.text(
        pos2(frame.center().x, frame.bottom() + 20.0),
        Align2::CENTER_TOP,
        &g.columns[0],
        font.clone(),
        pal.ink,
    );
    let title = format!(
        "{}, {}   ·   upwards: {}",
        of.title(),
        of.unit(),
        g.columns[1]
    );
    p.text(
        rect.min + vec2(8.0, 5.0),
        Align2::LEFT_TOP,
        title,
        font,
        pal.ink,
    );
}

fn histogram(ui: &Ui, of: Figure, runs: &[Done], rect: Rect, fresh: bool) {
    let mut v: Vec<f64> = points(runs, of).into_iter().map(|p| p.1).collect();
    v.sort_by(f64::total_cmp);
    let (lo, hi) = around(v.iter().copied(), 1.0);
    let bins = ((v.len() as f64).sqrt().ceil() as usize).clamp(6, 30);
    let step = (hi - lo) / bins as f64;
    let mut count = vec![0usize; bins];
    for x in &v {
        count[(((x - lo) / step) as usize).min(bins - 1)] += 1;
    }
    let most = count.iter().copied().max().unwrap_or(1).max(1);
    let Some(plot) = plot(ui, rect, (lo, hi), (0.0, 1.35 * most as f64)) else {
        return;
    };
    let pal = plot.pal;
    plot.background();
    plot.x_axis(&format!("{}, {}", of.title(), of.unit()), tick_label);
    plot.y_axis("runs");
    let c = aged(pal.e, fresh);
    for (i, n) in count.iter().enumerate() {
        let x = lo + i as f64 * step;
        let bar = Rect::from_two_pos(plot.pos(x, 0.0), plot.pos(x + step, *n as f64));
        plot.clipped()
            .rect_filled(bar.shrink2(vec2(0.8, 0.0)), 0.0, Palette::fade(c, 0.75));
    }
    if v.len() > 4 {
        for (i, (share, name)) in [(5.0, "5 %"), (50.0, "half"), (95.0, "95 %")]
            .into_iter()
            .enumerate()
        {
            let x = mic_array::percentile(&v, share);
            plot.vline_dashed(x, Stroke::new(1.2, pal.mark));
            // one below the other, clear of the heading
            let at = plot.pos(x, 1.34 * most as f64) + vec2(0.0, 17.0 * (i + 1) as f32);
            plot.boxed_text(
                at,
                Align2::CENTER_TOP,
                &format!("{name}: {}", of.say(x)),
                pal.ink,
            );
        }
    }
    plot.border();
}

/// What moves the figure, strongest first.
fn causes(ui: &Ui, of: Figure, g: &Going, rect: Rect, fresh: bool) {
    let pal = Palette::of(ui);
    let p = ui.painter_at(rect);
    let font = FontId::proportional(12.0);
    let at = rect.min + vec2(14.0, 6.0);
    let title = format!("What moves the {}", of.title());
    p.text(at, Align2::LEFT_TOP, title, font.clone(), pal.ink);
    let Some(Ok(t)) = g.job.ended() else {
        let text = "comes with the last run";
        p.text(at + vec2(0.0, 24.0), Align2::LEFT_TOP, text, font, pal.weak);
        return;
    };
    let Some(s) = t.summary(of.column(), None) else {
        return;
    };
    let names = 110.0f32.min(0.4 * rect.width());
    let full = (rect.width() - names - 70.0).max(20.0);
    let row = 20.0;
    let rows = ((rect.height() - 60.0) / row).max(1.0) as usize;
    for (i, d) in s.drivers.iter().take(rows).enumerate() {
        let y = at.y + 26.0 + i as f32 * row;
        let name = t.inputs[d.input].name.trim_start_matches("change of ");
        let sure = d.strength() > s.chance;
        let c = aged(if sure { pal.h } else { pal.reference }, fresh);
        p.text(
            pos2(at.x + names - 8.0, y + 7.0),
            Align2::RIGHT_CENTER,
            name,
            font.clone(),
            pal.ink,
        );
        let bar = Rect::from_min_size(
            pos2(at.x + names, y),
            vec2(full * d.strength() as f32, 14.0),
        );
        p.rect_filled(bar, 2.0, c);
        let text = fmt::fixed(d.strength(), 2);
        p.text(
            bar.right_center() + vec2(6.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            font.clone(),
            pal.weak,
        );
    }
    let note = format!(
        "Rank correlation, 0 to 1. Grey: below {}, may be chance.",
        fmt::fixed(s.chance, 2)
    );
    let galley = p.layout(
        note,
        FontId::proportional(11.0),
        pal.weak,
        rect.width() - 24.0,
    );
    p.galley(
        pos2(at.x, rect.bottom() - galley.size().y - 6.0),
        galley,
        pal.weak,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_units() {
        assert_eq!(unit("c1.x").0, "m");
        assert_eq!(unit("b1.turn_deg").0, "degrees");
        assert_eq!(unit("frequency").1, "kHz");
        let (name, k) = known("b1.turn_deg");
        assert_eq!(name, "b1.turn");
        assert!((k - 0.017_453_3).abs() < 1e-6);
        let s = Study::default();
        let Vary::Steps(v) = s.vary() else { panic!() };
        assert_eq!((v[0].what.as_str(), v[0].count), ("c1.x", 9));
    }

    #[test]
    fn a_study_that_cannot_run_says_why() {
        let mut v = StudyView::default();
        let mut st = Setup::default();
        st.study.sizes[0].name = "c9.x".into();
        assert!(v.start(&st).err().unwrap().contains("c9.x"));
        st.study.sizes.clear();
        assert!(v.start(&st).err().unwrap().contains("No size changes"));
        st.scene.ports.truncate(1);
        assert!(v.start(&st).err().unwrap().contains("two microphones"));
    }
}
