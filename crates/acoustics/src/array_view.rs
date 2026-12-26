//! What the microphones together make of an echo.

use egui::{vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use lab_ui::plot::Legend;
use lab_ui::{fmt, Palette, Plot};
use mic_array::{Beam, Free, Mode, Output, Patterns, Survey, Taper};
use std::sync::Arc;

use crate::pattern_view::aged;
use crate::setup::{ArrayLook, Setup, Weights, Whence};
use crate::work::Job;

/// Ways to put the microphones together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Steered by the places of the microphones alone.
    #[default]
    Plain,
    /// The solved patterns taken into account by a matrix.
    Calibrated,
    /// Capon's method with the solved patterns.
    Sharp,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Plain, Way::Calibrated, Way::Sharp];
    pub const WORDS: [(Way, &'static str); 3] = [
        (Way::Plain, "plain"),
        (Way::Calibrated, "calibrated"),
        (Way::Sharp, "sharp"),
    ];

    pub fn name(self) -> &'static str {
        Self::WORDS[self as usize].1
    }

    pub fn about(self) -> &'static str {
        match self {
            Way::Plain => "Delay and sum, steered by the places of the microphones alone: it knows nothing of the board",
            Way::Calibrated => "Delay and sum after a matrix that undoes what the board does, from the solved patterns",
            Way::Sharp => "Capon's method steered with the solved patterns: narrow peaks, needs a good calibration",
        }
    }

    pub fn mode(self, look: &ArrayLook) -> Mode {
        let taper = look.weights.taper();
        match self {
            Way::Plain => Mode::Sum(taper),
            Way::Calibrated => Mode::Corrected(taper),
            Way::Sharp => Mode::Sharp {
                loading: look.loading,
                smooth: 0,
            },
        }
    }

    pub fn on(self, look: &ArrayLook) -> bool {
        [look.plain, look.calibrated, look.sharp][self as usize]
    }

    pub fn colour(self, pal: &Palette) -> Color32 {
        [pal.e, pal.h, pal.fwd][self as usize]
    }

    fn beam(self, p: &Arc<Patterns>, look: &ArrayLook) -> Result<Beam, String> {
        let known: Arc<dyn mic_array::Hears> = match self {
            Way::Plain => Arc::new(Free::of(&**p)),
            _ => p.clone(),
        };
        Beam::new(p.clone(), known, self.mode(look))
    }
}

impl Weights {
    pub fn taper(self) -> Taper {
        match self {
            Weights::Even => Taper::Even,
            Weights::Hann => Taper::Hann,
            Weights::Hamming => Taper::Hamming,
            Weights::Chebyshev => Taper::Chebyshev(30.0),
        }
    }
}

type Outcome = Result<Output, String>;
/// Echo and way to weigh that the curves are for.
type Asked = (usize, f64, f64, Weights, f64);
type Surveys = [Result<Survey, String>; 3];

#[derive(Default)]
pub struct ArrayView {
    asked: Option<Asked>,
    out: Vec<Outcome>,
    /// The survey's patterns, weights and noise.
    of: Option<(usize, Weights, f64, Whence)>,
    job: Option<Arc<Job<Surveys>>>,
    surveys: Option<Arc<Surveys>>,
}

impl Drop for ArrayView {
    fn drop(&mut self) {
        self.halt();
    }
}

impl ArrayView {
    fn halt(&mut self) {
        if let Some(job) = self.job.take() {
            job.stop.stop();
        }
    }

    /// One echo, as each way shows it.
    fn echo(&mut self, look: &ArrayLook, p: &Arc<Patterns>) {
        let asked = (
            Arc::as_ptr(p) as usize,
            look.angle,
            look.tilt,
            look.weights,
            look.loading,
        );
        if self.asked != Some(asked) {
            self.asked = Some(asked);
            let one = |w: Way| w.beam(p, look)?.echo(look.angle, look.tilt);
            self.out = Way::ALL.map(one).into();
        }
    }

    /// All echoes, on a thread; true while it runs.
    fn survey(&mut self, st: &Setup, p: &Arc<Patterns>) -> bool {
        let look = &st.array;
        let of = (
            Arc::as_ptr(p) as usize,
            look.weights,
            look.loading,
            look.echoes,
        );
        if self.of != Some(of) {
            self.halt();
            (self.of, self.surveys) = (Some(of), None);
            let (p, look, echoes) = (p.clone(), *look, look.echoes.echoes(&st.scene));
            let work = move |job: &Job<Surveys>| -> Result<Surveys, String> {
                let one = |w: Way| w.beam(&p, &look)?.survey(&echoes, &job.stop);
                let all = Way::ALL.map(one);
                job.stop.check()?;
                Ok(all)
            };
            self.job = Job::start("survey", work).ok();
        }
        if let Some(end) = self.job.as_ref().and_then(|j| j.ended()) {
            self.job = None;
            self.surveys = end.ok();
        }
        self.job.is_some()
    }

    /// Typical and worst false copies in words, for the panel and the console.
    pub fn rows(&mut self, st: &Setup, p: &Arc<Patterns>, wait: bool) -> Vec<(String, String)> {
        let look = &st.array;
        while self.survey(st, p) && wait {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.echo(look, p);
        let mut out = Vec::new();
        let level = |x: f64| format!("{} dB", fmt::fixed(x, 1));
        for (w, o) in Way::ALL.into_iter().zip(&self.out) {
            let text = match o {
                Err(e) => e.clone(),
                Ok(o) => match o.copies.first() {
                    Some(c) => format!("{} at {}", level(c.level), degrees(c.angle)),
                    None => "none".into(),
                },
            };
            out.push((format!("This echo, {}", w.name()), text));
        }
        match &self.surveys {
            None => out.push(("All echoes".into(), "being worked out".into())),
            Some(all) => {
                let whence = look.echoes.title();
                for (w, s) in Way::ALL.into_iter().zip(all.iter()) {
                    let text = match s {
                        Err(e) => e.clone(),
                        Ok(s) => format!(
                            "typical {}, worst {}",
                            level(s.heard.typical),
                            level(s.heard.worst)
                        ),
                    };
                    out.push((format!("Echoes {whence}, {}", w.name()), text));
                }
                if let Some(Ok(s)) = all.first() {
                    let text = format!(
                        "typical {}, worst {}",
                        level(s.added.typical),
                        level(s.added.worst)
                    );
                    out.push(("Board and parts add".into(), text));
                }
            }
        }
        out
    }

    pub fn show(&mut self, ui: &mut Ui, st: &mut Setup, p: &Arc<Patterns>, fresh: bool) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        if p.names.len() < 2 {
            let text = "A beam needs at least two microphones.";
            ui.put(rect, egui::Label::new(text));
            return;
        }
        if self.survey(st, p) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(60));
            if Palette::of(ui).look.bare {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        self.echo(&st.array, p);
        let low = if rect.height() > 380.0 {
            0.4 * rect.height()
        } else {
            0.0
        };
        let (upper, lower) = rect.split_top_bottom_at_y(rect.bottom() - low);
        self.beams(ui, st, upper, &resp, fresh);
        if low > 0.0 {
            self.echoes(ui, st, lower, fresh);
        }
    }

    /// Output against the direction one looks to.
    fn beams(&self, ui: &Ui, st: &mut Setup, rect: Rect, resp: &egui::Response, fresh: bool) {
        let frame = Plot::inner(rect);
        if frame.width() < 40.0 || frame.height() < 30.0 {
            return;
        }
        let range = st.array.range_db;
        let plot = Plot::new(ui, frame, (-90.0, 90.0), (-range, 4.0));
        let pal = plot.pal;
        // pull the echo along
        let at = resp
            .interact_pointer_pos()
            .filter(|p| frame.expand(6.0).contains(*p));
        if let (true, Some(at)) = (resp.dragged() || resp.clicked(), at) {
            let x = (plot.x_at(at.x) * 2.0).round() / 2.0;
            st.array.angle = x.clamp(-90.0, 90.0).to_radians();
        }
        plot.background();
        plot.x_axis("direction looked to along the line, degrees", |v, s| {
            lab_ui::plot::tick_label(v, s)
        });
        plot.y_axis("output, dB under the echo");
        let first = self
            .out
            .iter()
            .flatten()
            .find(|o| !o.looks.angles.is_empty());
        let Some(first) = first else {
            let why = self.out.iter().find_map(|o| o.as_ref().err());
            let text = why.map_or("These microphones are not in a line.", |e| e.as_str());
            plot.text(0.0, -0.5 * range, Align2::CENTER_CENTER, text, pal.ink);
            plot.border();
            return;
        };
        let deg = |o: &Output| {
            o.looks
                .angles
                .iter()
                .map(|a| a.to_degrees())
                .collect::<Vec<_>>()
        };
        let x = deg(first);
        let mut legend = Vec::new();
        if st.array.ideal {
            let floor = vec![-range; x.len()];
            let ink = aged(pal.reference, fresh);
            plot.fill_between(&x, &floor, &first.own, Palette::fade(ink, 0.16));
            plot.line(
                x.iter().copied().zip(first.own.iter().copied()),
                Stroke::new(1.2, ink),
            );
            legend.push(Legend::solid("plain, nothing around", ink));
        }
        let echo = st.array.angle.to_degrees();
        plot.vline_dashed(echo, Stroke::new(1.2, pal.mark));
        for (w, o) in Way::ALL.into_iter().zip(&self.out) {
            if let (true, Ok(o)) = (w.on(&st.array), o) {
                let c = aged(w.colour(&pal), fresh);
                plot.line(
                    deg(o).into_iter().zip(o.level.iter().copied()),
                    Stroke::new(1.8, c),
                );
                legend.push(Legend::solid(w.name(), c));
            }
        }
        // the strongest copies, of the first way on show
        let shown = Way::ALL
            .into_iter()
            .zip(&self.out)
            .find(|(w, o)| w.on(&st.array) && o.is_ok());
        if let Some((w, Ok(o))) = shown {
            let c = aged(w.colour(&pal), fresh);
            let mut names = lab_ui::Labels::default();
            for (i, copy) in o.copies.iter().take(3).enumerate() {
                let (x, y) = (copy.angle.to_degrees(), copy.level);
                if y < -range {
                    continue;
                }
                plot.dot(x, y, 4.0, c);
                let text = format!("{} dB at {}", fmt::fixed(y, 1), degrees(copy.angle));
                let at = plot.pos(x, y);
                let size = vec2(6.4 * text.chars().count() as f32, 15.0);
                let room = Rect::from_center_size(at - vec2(0.0, 15.0), size);
                if i == 0 || !names.covers(room) {
                    names.keep(room);
                    plot.boxed_text(at - vec2(0.0, 7.0), Align2::CENTER_BOTTOM, &text, pal.ink);
                }
            }
        }
        // where the parts stand: what they scatter comes from about there
        let mut names = lab_ui::Labels::default();
        for (name, angle) in mic_array::bearings(&st.scene) {
            let x = angle.to_degrees();
            let at = plot.pos(x, -range) - vec2(0.0, 3.0);
            let room = Rect::from_center_size(at, vec2(7.0 * name.len() as f32 + 6.0, 14.0));
            if !names.covers(room) {
                names.keep(room);
                plot.vline(x, Stroke::new(1.0, Palette::fade(pal.weak, 0.35)));
                plot.boxed_text(at, Align2::CENTER_BOTTOM, &name, pal.weak);
            }
        }
        plot.boxed_text(
            plot.pos(echo, 4.0) + vec2(0.0, -2.0),
            Align2::CENTER_BOTTOM,
            &format!("echo from {}", degrees(st.array.angle)),
            pal.mark,
        );
        plot.border();
        if frame.width() > 420.0 {
            plot.legend(&legend);
        }
    }

    /// The strongest copy of each echo, and what they come to.
    fn echoes(&self, ui: &Ui, st: &Setup, rect: Rect, fresh: bool) {
        let table = if rect.width() > 560.0 { 260.0 } else { 0.0 };
        let (left, right) = rect.split_left_right_at_x(rect.right() - table);
        let frame = Plot::inner(left);
        if frame.width() < 40.0 || frame.height() < 30.0 {
            return;
        }
        let range = st.array.range_db;
        let e = st.array.echoes.echoes(&st.scene);
        let ends = |v: &[f64]| (v[0].to_degrees(), v[v.len() - 1].to_degrees());
        let plot = Plot::new(ui, frame, ends(&e.angles), (-range, 0.0));
        let pal = plot.pal;
        plot.background();
        plot.x_axis("direction of the echo along the line, degrees", |v, s| {
            lab_ui::plot::tick_label(v, s)
        });
        let title = format!(
            "strongest false copy, dB, echoes {}",
            st.array.echoes.title()
        );
        plot.y_axis(&title);
        let Some(all) = &self.surveys else {
            plot.text(
                0.0,
                -0.5 * range,
                Align2::CENTER_CENTER,
                "going through all echoes …",
                pal.weak,
            );
            plot.border();
            return;
        };
        // the worst over the tilts
        let worst = |v: &[f64], n: usize| -> Vec<f64> {
            (0..n)
                .map(|i| {
                    v.iter()
                        .skip(i)
                        .step_by(n)
                        .copied()
                        .fold(f64::MIN, f64::max)
                })
                .collect()
        };
        let draw = |v: &[f64], angles: &[f64], stroke: Stroke| {
            let y = worst(v, angles.len());
            plot.line(angles.iter().map(|a| a.to_degrees()).zip(y), stroke);
        };
        if let (true, Some(Ok(s))) = (st.array.ideal, all.first()) {
            draw(
                &s.own.strongest,
                &s.echoes.angles,
                Stroke::new(1.2, aged(pal.reference, fresh)),
            );
        }
        for (w, s) in Way::ALL.into_iter().zip(all.iter()) {
            if let (true, Ok(s)) = (w.on(&st.array), s) {
                let c = aged(w.colour(&pal), fresh);
                draw(&s.heard.strongest, &s.echoes.angles, Stroke::new(1.8, c));
            }
        }
        plot.vline_dashed(st.array.angle.to_degrees(), Stroke::new(1.0, pal.mark));
        plot.border();
        if table > 0.0 {
            tally(ui, st, all, right.shrink2(vec2(8.0, 10.0)), &pal, fresh);
        }
    }
}

/// Typical and worst of each way.
fn tally(ui: &Ui, st: &Setup, all: &Surveys, rect: Rect, pal: &Palette, fresh: bool) {
    let painter = ui.painter_at(rect);
    let font = FontId::proportional(12.0);
    let mono = FontId::monospace(12.0);
    let columns = [0.0, 0.66 * rect.width(), rect.width()];
    let row = 19.0;
    let head = [("false copies, dB", 0), ("typical", 1), ("worst", 2)];
    let anchor = |k: usize| {
        if k == 0 {
            Align2::LEFT_TOP
        } else {
            Align2::RIGHT_TOP
        }
    };
    for (text, k) in head {
        let at = rect.left_top() + vec2(columns[k], 0.0);
        painter.text(at, anchor(k), text, font.clone(), pal.weak);
    }
    let mut y = row;
    let mut line = |name: &str, c: Color32, values: Option<[f64; 2]>| {
        let at = rect.left_top() + vec2(0.0, y);
        painter.circle_filled(at + vec2(4.0, 8.0), 4.0, c);
        painter.text(
            at + vec2(14.0, 0.0),
            Align2::LEFT_TOP,
            name,
            font.clone(),
            pal.ink,
        );
        for (k, v) in values.into_iter().flatten().enumerate() {
            let at = at + vec2(columns[k + 1], 0.0);
            painter.text(
                at,
                Align2::RIGHT_TOP,
                fmt::fixed(v, 1),
                mono.clone(),
                pal.ink,
            );
        }
        y += row;
    };
    for (w, s) in Way::ALL.into_iter().zip(all.iter()) {
        let values = s.as_ref().ok().map(|s| [s.heard.typical, s.heard.worst]);
        let c = aged(w.colour(pal), fresh);
        line(
            w.name(),
            if w.on(&st.array) {
                c
            } else {
                Palette::fade(c, 0.35)
            },
            values,
        );
    }
    if let Some(Ok(s)) = all.first() {
        let grey = aged(pal.reference, fresh);
        line("nothing around", grey, Some([s.own.typical, s.own.worst]));
        line(
            "added by the board",
            Color32::TRANSPARENT,
            Some([s.added.typical, s.added.worst]),
        );
    }
    let note = format!(
        "Echoes {}: {}. Typical: median of the strongest copy of each. \"Added by the board\": by its edges and parts.",
        st.array.echoes.title(),
        st.array.echoes.about()
    );
    let galley = painter.layout(note, FontId::proportional(11.0), pal.weak, rect.width());
    let at = rect.left_top() + vec2(0.0, y + 6.0);
    if at.y + galley.size().y < rect.bottom() {
        painter.galley(at, galley, pal.weak);
    }
}

pub fn degrees(x: f64) -> String {
    format!("{}°", fmt::fixed(x.to_degrees(), 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Microphones in open air: no way shows more than its own side lobes.
    #[test]
    fn nothing_around_adds_nothing() {
        let free = Free::line(16, 4.29e-3, 343.2, 40e3);
        let p = Arc::new(Patterns::sample(&free, &crate::work::sphere(3.0)).unwrap());
        let mut v = ArrayView::default();
        let st = Setup::default();
        let rows = v.rows(&st, &p, true);
        assert!(
            rows.iter().any(|r| r.0 == "Board and parts add"),
            "{rows:?}"
        );
        let all = v.surveys.as_ref().unwrap();
        let s = all[0].as_ref().unwrap();
        assert!(s.added.worst < -40.0, "{}", s.added.worst);
        // Chebyshev weights: all side lobes 30 dB down
        assert!((s.heard.worst + 30.0).abs() < 1.5, "{}", s.heard.worst);
    }
}
