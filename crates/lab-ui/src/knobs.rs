//! Number boxes, sliders and handles that share the feel of [`crate::drag`].
//!
//! [`DragValue`] and [`Slider`] take the place of egui's of the same names.

use std::ops::RangeInclusive;

use egui::emath::Numeric;
use egui::{
    accesskit, pos2, vec2, EventFilter, Id, Key, Label, PointerButton, Pos2, Rect, Response, Sense,
    StrokeKind, TextStyle, TextWrapMode, Ui, Vec2, Widget, WidgetInfo,
};

use crate::boxes::{pair, NumberBox, Reads};
use crate::drag::{decade, tidy, Drag, Pace, Scale};

/// Travel that crosses the range of a box at full speed, points.
const CROSS: f64 = 800.0;
/// The same for the handle of a slider, which is there for the large moves.
const RAIL_CROSS: f64 = 450.0;
/// A box whose range is far wider than its use moves by this part of its value per point.
const SHARE: f64 = 1.0 / 250.0;
/// Points the hand has to go on at the edge of the screen before it counts.
const EDGE_PX: f32 = 12.0;
/// Boxes for positive numbers whose ends are this far apart go by ratios.
const DECADES: f64 = 1e4;

/// Slowest and fastest mouse of [`set_mouse`].
pub const MOUSE: RangeInclusive<f64> = 0.2..=5.0;

thread_local! {
    static MOUSE_SPEED: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// How far a number goes for the same movement of the hand; 1 is usual.
pub fn mouse() -> f64 {
    MOUSE_SPEED.get()
}

pub fn set_mouse(speed: f64) {
    if speed.is_finite() {
        MOUSE_SPEED.set(speed.clamp(*MOUSE.start(), *MOUSE.end()));
    }
}

type GetSet<'a> = Box<dyn FnMut(Option<f64>) -> f64 + 'a>;

fn get_set<'a, T: Numeric>(v: &'a mut T) -> GetSet<'a> {
    Box::new(move |new| {
        if let Some(x) = new {
            *v = T::from_f64(if T::INTEGRAL { x.round() } else { x });
        }
        v.to_f64()
    })
}

fn pace(ui: &Ui) -> Pace {
    let m = ui.input(|i| i.modifiers);
    if m.shift {
        Pace::Fine
    } else if m.ctrl || m.command {
        Pace::Coarse
    } else {
        Pace::Free
    }
}

/// 0.01 for 0.05.
fn power(x: f64) -> f64 {
    tidy(10f64.powf((x.abs().max(1e-300).log10() + 1e-9).floor()))
}

/// The value inside the range, and its ends exactly in spite of a conversion.
fn within((lo, hi): (f64, f64), v: f64) -> f64 {
    let near = |end: &f64| (v - end).abs() <= 1e-9 * end.abs();
    [lo, hi].into_iter().find(near).unwrap_or(v).clamp(lo, hi)
}

/// A drag and what it left behind.
#[derive(Clone)]
struct Hand {
    drag: Drag,
    /// The value as it was set last.
    set: f64,
    /// When the pointer was looked at last.
    time: f64,
    /// From the handle to the pointer, points along the rail.
    grab: f64,
    /// Way of the hand since the pointer last moved, along x and y.
    stuck: Vec2,
}

impl Hand {
    /// The one under way, unless something else changed the value.
    fn of(ui: &Ui, id: Id, now: f64) -> Self {
        let old: Option<Self> = ui.data(|d| d.get_temp(id));
        let same = |h: &Self| (h.set - now).abs() <= 1e-6 * now.abs().max(1e-12);
        old.filter(same).unwrap_or_else(|| Self::new(ui, now))
    }

    fn new(ui: &Ui, now: f64) -> Self {
        Self {
            drag: Drag::new(now),
            set: now,
            time: ui.input(|i| i.time - f64::from(i.unstable_dt)),
            grab: 0.0,
            stuck: Vec2::ZERO,
        }
    }

    /// Way of the pointer since the last frame.
    ///
    /// At the edge of the screen the pointer stops, and the hand goes on.
    fn moved(&mut self, ui: &Ui) -> Vec2 {
        let (mut d, hand) = ui.input(|i| {
            let raw = |e: &egui::Event| match e {
                egui::Event::MouseMoved(d) => *d,
                _ => Vec2::ZERO,
            };
            let raw = i.events.iter().map(raw).fold(Vec2::ZERO, |a, b| a + b);
            (i.pointer.delta(), raw / i.pixels_per_point())
        });
        for k in 0..2 {
            if d[k] != 0.0 {
                self.stuck[k] = 0.0;
                continue;
            }
            // reports of the hand and of the pointer can be a frame apart
            if self.stuck[k].abs() > EDGE_PX {
                d[k] = hand[k];
            }
            self.stuck[k] += hand[k];
        }
        d
    }

    /// Note the pointer's speed since the last look.
    fn hurry(&mut self, ui: &Ui, px: f64) {
        let time = ui.input(|i| i.time);
        self.drag.hurry(px, time - self.time);
        self.time = time;
    }

    fn store(mut self, ui: &Ui, id: Id, set: f64) {
        self.set = set;
        ui.data_mut(|d| d.insert_temp(id, self));
    }
}

fn hand_id(id: Id) -> Id {
    id.with("hand")
}

/// Clicks of the wheel over a control that has the focus; a panel around it
/// then does not scroll.
fn wheel(ui: &Ui, id: Id, over: bool) -> i32 {
    if !over || !ui.memory(|m| m.has_focus(id)) {
        return 0;
    }
    let turned: f32 = ui.input_mut(|i| {
        // Ctrl with the wheel zooms the window
        if i.modifiers.ctrl || i.modifiers.command {
            return 0.0;
        }
        i.smooth_scroll_delta = Vec2::ZERO;
        let turn = |e: &egui::Event| match e {
            egui::Event::MouseWheel { unit, delta, .. } => match unit {
                egui::MouseWheelUnit::Point => (delta.x + delta.y) / 40.0,
                _ => delta.x + delta.y,
            },
            _ => 0.0,
        };
        i.events.iter().map(turn).sum()
    });
    // a touchpad sends small parts of a click
    let key = id.with("wheel");
    let all = turned + ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    ui.data_mut(|d| d.insert_temp(key, all.fract()));
    all.trunc() as i32
}

/// Requests of a screen reader to go up or down.
fn asked(ui: &Ui, id: Id) -> i32 {
    ui.input(|i| {
        i.num_accesskit_action_requests(id, accesskit::Action::Increment) as i32
            - i.num_accesskit_action_requests(id, accesskit::Action::Decrement) as i32
    })
}

/// Up less down, whatever the modifiers.
fn keys(ui: &Ui, up: Key, down: Key) -> i32 {
    ui.input_mut(|i| {
        let m = i.modifiers;
        i.count_and_consume_key(m, up) as i32 - i.count_and_consume_key(m, down) as i32
    })
}

/// Everything about a number but its place on the screen.
struct Number<'a> {
    value: GetSet<'a>,
    range: (f64, f64),
    whole: bool,
    log: bool,
    /// Change per point that the caller finds usual.
    speed: Option<f64>,
    /// Fewest and most decimals.
    least: usize,
    most: Option<usize>,
    suffix: String,
    reads: Option<Reads<'a>>,
    /// Length of the rail beside it, points.
    rail: Option<f32>,
}

impl<'a> Number<'a> {
    fn new<T: Numeric>(v: &'a mut T, range: (f64, f64)) -> Self {
        let whole = T::INTEGRAL;
        Self {
            value: get_set(v),
            range,
            whole,
            log: false,
            speed: None,
            least: 0,
            most: whole.then_some(0),
            suffix: String::new(),
            reads: None,
            rail: None,
        }
    }

    fn get(&mut self) -> f64 {
        (self.value)(None)
    }

    /// Set a value given in the unit on show.
    fn set(&mut self, x: f64) {
        let v = within(self.range, x * self.per());
        (self.value)(Some(v));
    }

    fn per(&self) -> f64 {
        self.reads.as_ref().map_or(1.0, |r| r.per)
    }

    /// Change per point as egui has it, for the decimals.
    fn usual(&self, now: f64) -> f64 {
        let (lo, hi) = self.range;
        let on_rail = |w: f32| {
            let w = f64::from(w.max(1.0));
            if self.log && lo > 0.0 {
                now.clamp(lo, hi) * (hi / lo).ln() / w
            } else {
                (hi - lo) / w
            }
        };
        self.speed.or(self.rail.map(on_rail)).unwrap_or(1.0)
    }

    /// Decimals on show: at least, at most.
    fn decimals(&self, ui: &Ui, now: f64) -> RangeInclusive<usize> {
        let aim = f64::from(ui.input(|i| i.aim_radius()));
        let auto = (aim / self.usual(now).abs()).log10().ceil();
        let auto = auto.clamp(0.0, 15.0) as usize;
        let most = self.most.unwrap_or(auto + 2).max(self.least);
        auto.clamp(self.least, most)..=most
    }

    /// The number as [`Scale`] sees it, in the unit on show.
    fn scale(&self, ui: &Ui, now: f64) -> Scale {
        let per = self.per();
        let (lo, hi) = (self.range.0 / per, self.range.1 / per);
        let x = now / per;
        let log = self.log || self.rail.is_none() && lo > 0.0 && hi / lo >= DECADES;
        let log = log && lo > 0.0;
        let reads = self.reads.as_ref();
        let shown = reads.is_some_and(|r| r.show.is_some());
        let step = reads.and_then(|r| r.step).map(|s| s / per);
        let fine = if let Some(s) = step {
            s
        } else if self.whole {
            1.0
        } else {
            let places = self.most.map(|n| 0.1f64.powi(n as i32) / per);
            let by_use = match self.speed {
                // the usual step, but for numbers too small for it
                Some(s) if log => power(s / per).min(0.01 * decade(x)),
                // four digits where the box has its own format, else three
                None if log && !shown => 0.01 * decade(x),
                _ if log => 0.0,
                Some(s) => power(s / per),
                None if self.most.is_some() => 0.0,
                None => power((hi - lo) / if shown { 1000.0 } else { 100.0 }),
            };
            by_use.max(places.map_or(0.0, tidy))
        };
        let mut s = Scale::new(lo, hi, log, fine, CROSS);
        s.only = step;
        if let Some(r) = reads {
            s = s.unit(r.unit);
        }
        if let (Some(speed), false) = (self.speed, log) {
            let most = s.rate;
            s.rate = (speed / per).max(SHARE * x.abs()).min(most);
        }
        s = s.geared();
        if self.whole || step.is_some() {
            return s;
        }
        // a step that the box cannot show is no step
        if let Some(r) = reads {
            let decimals = self.decimals(ui, now);
            let seen = |step: f64| {
                let text = |k: f64| r.text((x + k * step) * per, decimals.clone());
                let all = [0.0, 1.0, 2.0, 3.0].map(text);
                all.windows(2).all(|w| w[0] != w[1])
            };
            for _ in 0..6 {
                let least = s.least(x);
                if least > 0.0 && !seen(least) {
                    s.fine = tidy(10.0 * power(least));
                }
            }
            if seen(0.1 * s.least(x))
                && self
                    .most
                    .is_none_or(|n| 0.1 * s.least(x) * per >= 0.1f64.powi(n as i32))
            {
                s.finer = 0.1;
            }
        }
        s
    }

    /// Steps of the wheel, a key or a screen reader; true when it moved.
    fn step(&mut self, ui: &Ui, n: i32) -> bool {
        let now = self.get();
        if n == 0 || !now.is_finite() {
            return false;
        }
        let s = self.scale(ui, now);
        let per = self.per();
        let usual = self.speed.unwrap_or((self.range.1 - self.range.0) / 100.0);
        let to = s.stepped(now / per, n, usual / per, pace(ui));
        self.set(to);
        self.get() != now
    }

    /// The box itself. `rail`: the slider that goes with it.
    fn show(mut self, ui: &mut Ui, rail: Option<Id>) -> Response {
        let old = self.get();
        let id = ui.next_auto_id();
        let on = ui.is_enabled();
        if on {
            let mut n = asked(ui, id);
            if ui.memory(|m| m.has_focus(id)) {
                n += keys(ui, Key::ArrowUp, Key::ArrowDown);
            }
            let over = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
            n += wheel(ui, id, over);
            self.step(ui, n);
        }
        let now = self.get();
        let decimals = self.decimals(ui, now);
        let scale = self.scale(ui, now);
        let per = self.per();
        // a number that gets shorter must not move its neighbours
        let held = |i: Id| ui.ctx().is_being_dragged(i);
        let held = held(id) || rail.is_some_and(held);
        let wide = id.with("width");
        let mut size = ui.spacing().interact_size;
        if let Some(w) = ui.data(|d| d.get_temp::<f32>(wide)).filter(|_| held) {
            size.x = size.x.max(w);
        }
        let (lo, hi) = self.range;
        let reads = self.reads.take();
        let reads = reads.unwrap_or_else(|| Reads::new("", lo..=hi));
        let (write, parse) = pair(reads);
        let mut r = ui.add(
            // speed 0: the drag is ours
            egui::DragValue::from_get_set(&mut self.value)
                .speed(0.0)
                .range(lo..=hi)
                // egui would clamp the value on every draw, as if it had been typed
                .clamp_existing_to_range(false)
                .suffix(self.suffix.as_str())
                .custom_formatter(move |v, _| write(v, decimals.clone()))
                .custom_parser(parse)
                .update_while_editing(false)
                .min_size(size),
        );
        if held {
            ui.data_mut(|d| d.insert_temp(wide, r.rect.width()));
        } else {
            ui.data_mut(|d| d.remove::<f32>(wide));
        }
        if on && r.dragged() && now.is_finite() {
            let key = hand_id(id);
            let mut hand = if r.drag_started() {
                Hand::new(ui, now / per)
            } else {
                Hand::of(ui, key, now / per)
            };
            let d = hand.moved(ui);
            // up and right is more
            let px = f64::from(d.x - d.y) * mouse();
            hand.hurry(ui, px);
            let before = hand.drag.shown();
            let to = hand.drag.go(&scale, px, pace(ui));
            if to != before {
                // `per` went with `reads`
                (self.value)(Some(within((lo, hi), to * per)));
            }
            let set = self.get() / per;
            hand.store(ui, key, set);
        }
        if self.get() != old {
            r.mark_changed();
            ui.ctx().request_repaint();
        }
        r
    }
}

/// A number to drag, or to click and type.
pub struct DragValue<'a> {
    n: Number<'a>,
}

impl<'a> DragValue<'a> {
    pub fn new<T: Numeric>(value: &'a mut T) -> Self {
        let mut n = Number::new(value, (f64::MIN, f64::MAX));
        n.speed = Some(1.0);
        Self { n }
    }

    /// Usual change per point: sets the finest step and the reach.
    pub fn speed(mut self, speed: f64) -> Self {
        self.n.speed = Some(speed);
        self
    }

    pub fn max_decimals(mut self, most: usize) -> Self {
        self.n.most = Some(most);
        self
    }

    pub fn suffix(mut self, suffix: &str) -> Self {
        self.n.suffix = suffix.to_owned();
        self
    }
}

impl<'a> NumberBox<'a> for DragValue<'a> {
    fn reads(mut self, how: Reads<'a>) -> Self {
        self.n.range = how.range;
        if let Some((least, most)) = how.decimals {
            (self.n.least, self.n.most) = (least, Some(most));
        }
        self.n.reads = Some(how);
        self
    }
}

impl Widget for DragValue<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.n.show(ui, None)
    }
}

/// A rail with a handle, a [`DragValue`] and a label.
pub struct Slider<'a> {
    n: Number<'a>,
    text: String,
    show_value: bool,
}

impl<'a> Slider<'a> {
    pub fn new<T: Numeric>(value: &'a mut T, range: RangeInclusive<T>) -> Self {
        let (a, b) = (range.start().to_f64(), range.end().to_f64());
        Self {
            n: Number::new(value, (a.min(b), a.max(b))),
            text: String::new(),
            show_value: true,
        }
    }

    pub fn logarithmic(mut self, log: bool) -> Self {
        self.n.log = log;
        self
    }

    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn suffix(mut self, suffix: &str) -> Self {
        self.n.suffix = suffix.to_owned();
        self
    }

    fn rail(&mut self, ui: &mut Ui) -> Response {
        let tall = ui.text_style_height(&TextStyle::Body);
        let tall = tall.max(ui.spacing().interact_size.y);
        let size = vec2(ui.spacing().slider_width, tall);
        let mut r = ui.allocate_response(size, Sense::drag());
        let radius = tall / 2.5;
        let aspect = match ui.visuals().handle_shape {
            egui::style::HandleShape::Circle => 1.0,
            egui::style::HandleShape::Rect { aspect_ratio } => aspect_ratio,
        };
        let ends = r.rect.x_range().shrink(radius * aspect);
        self.n.rail = Some(ends.span());

        let old = self.n.get();
        let per = self.n.per();
        let scale = self.n.scale(ui, old);
        if ui.is_enabled() {
            let track = Track {
                from: ends.min,
                to: ends.max,
                upright: false,
                reach: radius * aspect + 3.0,
                gear: Some(RAIL_CROSS),
            };
            if let Some(x) = track.follow(ui, &r, old / per, &scale) {
                self.n.set(x);
                settle(ui, &r, self.n.get() / per);
            }
            // the wheel and the arrows go on from here
            if r.is_pointer_button_down_on() {
                r.request_focus();
            } else if r.has_focus() && ui.input(|i| i.pointer.any_pressed()) {
                r.surrender_focus();
            }
            let mut n = asked(ui, r.id) + wheel(ui, r.id, r.hovered());
            if r.has_focus() {
                let arrows = EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(r.id, arrows));
                n += keys(ui, Key::ArrowRight, Key::ArrowLeft);
            }
            self.n.step(ui, n);
            let told = ui.input(|i| {
                let all = i.accesskit_action_requests(r.id, accesskit::Action::SetValue);
                let value = |q: &accesskit::ActionRequest| match q.data {
                    Some(accesskit::ActionData::NumericValue(v)) => Some(v),
                    _ => None,
                };
                all.filter_map(value).last()
            });
            if let Some(v) = told {
                self.n.set(v / per);
            }
        }
        let now = self.n.get();
        if now != old {
            r.mark_changed();
        }

        if ui.is_rect_visible(r.rect) {
            let v = ui.visuals();
            let still = &v.widgets.inactive;
            let half = (ui.spacing().slider_rail_height / 2.0).max(0.0);
            let y = r.rect.center().y;
            let rail = Rect::from_x_y_ranges(r.rect.x_range(), y - half..=y + half);
            let p = ui.painter();
            p.rect_filled(rail, still.corner_radius, still.bg_fill);
            let at = pos2(ends.min + ends.span() * scale.part(now / per) as f32, y);
            if v.slider_trailing_fill {
                let past = f32::from(still.corner_radius.nw);
                let done = rail.with_max_x((at.x + past).min(rail.max.x));
                p.rect_filled(done, still.corner_radius, v.selection.bg_fill);
            }
            let look = ui.style().interact(&r);
            if aspect == 1.0 {
                p.circle(at, radius + look.expansion, look.bg_fill, look.fg_stroke);
            } else {
                let knob = Rect::from_center_size(at, 2.0 * vec2(radius * aspect, radius));
                let knob = knob.expand(look.expansion);
                p.rect(
                    knob,
                    look.corner_radius,
                    look.bg_fill,
                    look.fg_stroke,
                    StrokeKind::Inside,
                );
            }
        }
        r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), now, &self.text));
        let (lo, hi) = self.n.range;
        ui.ctx().accesskit_node_builder(r.id, |b| {
            b.set_min_numeric_value(lo);
            b.set_max_numeric_value(hi);
            b.add_action(accesskit::Action::SetValue);
            if now < hi {
                b.add_action(accesskit::Action::Increment);
            }
            if now > lo {
                b.add_action(accesskit::Action::Decrement);
            }
        });
        r
    }
}

impl<'a> NumberBox<'a> for Slider<'a> {
    fn reads(mut self, how: Reads<'a>) -> Self {
        if let Some((least, most)) = how.decimals {
            (self.n.least, self.n.most) = (least, Some(most));
        }
        self.n.reads = Some(how);
        self
    }
}

impl Widget for Slider<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let row = ui.horizontal(|ui| {
            let rail = self.rail(ui);
            let mut r = rail.clone();
            let mut number = None;
            if self.show_value {
                let n = self.n.show(ui, Some(rail.id));
                // whoever types in the box has the slider's focus
                r = if n.gained_focus() || n.has_focus() || n.lost_focus() {
                    n.union(r)
                } else {
                    r.union(n.clone())
                };
                number = Some(n);
            }
            if !self.text.is_empty() {
                let label = ui.add(Label::new(self.text).wrap_mode(TextWrapMode::Extend));
                rail.labelled_by(label.id);
                if let Some(n) = number {
                    n.labelled_by(label.id);
                }
            } else if let Some(n) = number {
                if r.id == n.id {
                    rail.labelled_by(n.id);
                } else {
                    n.labelled_by(rail.id);
                }
            }
            r
        });
        row.inner | row.response
    }
}

/// The line along which a handle moves, in screen points.
///
/// A press beside the handle brings it there. Then the handle goes with the
/// pointer, or slower than a slow one; with a `gear` it goes slower always.
#[derive(Clone, Copy, Debug)]
pub struct Track {
    /// Place of the least value.
    from: f32,
    /// Place of the greatest.
    to: f32,
    /// Along y, not x.
    upright: bool,
    /// A press this near the handle takes hold without moving it.
    reach: f32,
    /// Travel that crosses the range, for a line too short to aim on.
    gear: Option<f64>,
}

impl Track {
    pub fn across(from: f32, to: f32) -> Self {
        Self {
            from,
            to,
            upright: false,
            reach: 6.0,
            gear: None,
        }
    }

    pub fn upright(from: f32, to: f32) -> Self {
        Self {
            upright: true,
            ..Self::across(from, to)
        }
    }

    /// The new value, if the pointer moves it.
    pub fn follow(&self, ui: &Ui, r: &Response, x: f64, scale: &Scale) -> Option<f64> {
        let (id, len) = (hand_id(r.id), f64::from(self.to - self.from));
        let mine = r.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.button_down(PointerButton::Primary));
        // pressed and released between two frames, as over a slow connection
        let tapped = r.contains_pointer()
            && ui.input(|i| i.pointer.primary_pressed() && i.pointer.primary_released());
        if !(mine || tapped) || len == 0.0 || !x.is_finite() {
            return None;
        }
        let along = |p: Pos2| f64::from(if self.upright { p.y } else { p.x } - self.from);
        // points toward greater values
        let sign = len.signum();
        let pointer = along(ui.input(|i| i.pointer.interact_pos())?) * sign;
        let len = len.abs();
        let scale = &scale.over(len);
        let pace = pace(ui);
        let mut hand = Hand::of(ui, id, x);
        if ui.input(|i| i.pointer.primary_pressed()) {
            hand = Hand::new(ui, x);
            if self.gear.is_none() {
                hand.drag = Drag::handle(x);
            }
            hand.time = ui.input(|i| i.time);
            let off = pointer - scale.part(x) * len;
            if off.abs() <= f64::from(self.reach) {
                hand.grab = off;
                hand.store(ui, id, x);
                return None;
            }
            hand.drag.jump(scale, scale.at(pointer / len), pace);
        } else if let Some(cross) = self.gear {
            let d = hand.moved(ui);
            let px = f64::from(if self.upright { d.y } else { d.x }) * sign * mouse();
            hand.hurry(ui, px);
            hand.drag.go(&scale.over(cross).geared(), px, pace);
        } else {
            let d = ui.input(|i| i.pointer.delta());
            let px = f64::from(if self.upright { d.y } else { d.x }) * sign;
            hand.hurry(ui, px);
            // after a slow stretch the handle is behind: catch up on the way
            let off = pointer - px - hand.grab - scale.part(hand.drag.exact()) * len;
            let k = match pace {
                Pace::Free => hand.drag.haste(),
                _ => 0.0,
            };
            let more = off.abs().min(px.abs()) * k * k;
            let px = if off * px >= 0.0 {
                px + more * px.signum()
            } else {
                px - 0.5 * more * px.signum()
            };
            hand.drag.go(scale, px, pace);
        }
        let to = hand.drag.shown();
        hand.store(ui, id, to);
        ui.ctx().request_repaint();
        (to != x).then_some(to)
    }
}

/// Note the value as it was kept, which may not be what [`Track::follow`] gave.
fn settle(ui: &Ui, r: &Response, x: f64) {
    ui.data_mut(|d| {
        if let Some(mut hand) = d.get_temp::<Hand>(hand_id(r.id)) {
            hand.set = x;
            d.insert_temp(hand_id(r.id), hand);
        }
    });
}

/// A round value near `x` for a handle that stays under the pointer.
///
/// `per_px`: change of `x` for a point. Slow, it takes the finest step a
/// point can tell apart; fast, coarser ones. `axis` tells two values of one
/// response apart.
pub fn under(ui: &Ui, r: &Response, axis: &str, x: f64, per_px: f64, scale: &Scale) -> f64 {
    let id = hand_id(r.id).with(axis);
    let mut hand: Hand = ui
        .data(|d| d.get_temp(id))
        .filter(|_| !ui.input(|i| i.pointer.any_pressed()))
        .unwrap_or_else(|| Hand {
            drag: Drag::handle(x),
            ..Hand::new(ui, x)
        });
    let px = ui.input(|i| i.pointer.delta().length());
    hand.hurry(ui, f64::from(px));
    let pace = pace(ui);
    let k = match pace {
        Pace::Free => hand.drag.haste(),
        Pace::Fine => 0.0,
        Pace::Coarse => 3.0,
    };
    let to = scale.near(x, per_px.abs(), k, pace);
    hand.store(ui, id, to);
    to
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boxes::{notes, si};
    use egui::{Context, Event, Modifiers, RawInput};

    /// A panel that scrolls, with one control in it.
    struct Bench {
        ctx: Context,
        value: f64,
        draw: fn(&mut Ui, &mut f64) -> Response,
        time: f64,
        keys: Modifiers,
        /// Of the control, in the last frame.
        rect: Rect,
        changed: bool,
        texts: Vec<(String, Rect)>,
    }

    impl Bench {
        fn new(value: f64, draw: fn(&mut Ui, &mut f64) -> Response) -> Self {
            let mut me = Self {
                ctx: Context::default(),
                value,
                draw,
                time: 0.0,
                keys: Modifiers::NONE,
                rect: Rect::NOTHING,
                changed: false,
                texts: vec![],
            };
            me.frame(vec![]);
            me.frame(vec![]);
            me
        }

        fn frame(&mut self, mut events: Vec<Event>) {
            events.insert(0, Event::ModifiersChanged(self.keys));
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 300.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (value, draw) = (&mut self.value, self.draw);
            let mut seen = None;
            let out = self.ctx.run_ui(input, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    seen = Some(draw(ui, value));
                    ui.allocate_space(vec2(10.0, 2000.0));
                });
                notes(ui.ctx());
            });
            self.texts.clear();
            for s in &out.shapes {
                texts(&s.shape, &mut self.texts);
            }
            out.drop_without_applying_deltas();
            let seen = seen.unwrap();
            (self.rect, self.changed) = (seen.rect, seen.changed());
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            let modifiers = self.keys;
            let button = PointerButton::Primary;
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }]);
        }

        /// Move from `from` by `px` at `speed` points per second, button down.
        fn drag(&mut self, from: Pos2, px: f32, speed: f32) -> Vec<f64> {
            self.frame(vec![Event::PointerMoved(from)]);
            self.button(from, true);
            let n = (px.abs() / speed * 60.0).ceil();
            let mut seen = vec![self.value];
            for i in 1..=n as usize {
                let to = from + vec2(px * i as f32 / n, 0.0);
                self.frame(vec![Event::PointerMoved(to)]);
                if seen.last() != Some(&self.value) {
                    seen.push(self.value);
                }
            }
            self.button(from + vec2(px, 0.0), false);
            seen
        }

        fn key(&mut self, key: Key) {
            let modifiers = self.keys;
            for pressed in [true, false] {
                self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                }]);
            }
        }

        fn turn(&mut self, clicks: f32) {
            self.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, clicks),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: self.keys,
            }]);
            for _ in 0..30 {
                self.frame(vec![]);
            }
        }
    }

    fn texts(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
            }
            _ => {}
        }
    }

    fn ohms(ui: &mut Ui, v: &mut f64) -> Response {
        let field = DragValue::new(v).speed(0.5).max_decimals(2).suffix(" Ω");
        ui.add(field.unit("Ω", 0.0..=10_000.0))
    }

    fn megahertz(ui: &mut Ui, v: &mut f64) -> Response {
        ui.add(DragValue::new(v).suffix(" MHz").unit("MHz", 1e-3..=1e6))
    }

    fn phase(ui: &mut Ui, v: &mut f64) -> Response {
        let how = Reads::new("°", -180.0..=180.0).fixed(0);
        ui.add(Slider::new(v, -180.0..=180.0).suffix("°").reads(how))
    }

    fn hertz(ui: &mut Ui, v: &mut f64) -> Response {
        let range = 1e6..=1e11;
        let s = Slider::new(v, range.clone()).logarithmic(true);
        ui.add(s.reads(si("Hz", range)))
    }

    fn radians(ui: &mut Ui, v: &mut f64) -> Response {
        let range = 0.0..=80f64.to_radians();
        let how = Reads::new("°", range.clone()).per(1f64.to_radians());
        let how = how.shown(|v| format!("{:.1}°", v.to_degrees()));
        ui.add(Slider::new(v, range).text("off axis").reads(how))
    }

    /// On the rail for a part of its range.
    fn rail(b: &Bench, part: f32) -> Pos2 {
        let style = b.ctx.global_style();
        let tall = b.rect.height();
        let ends = egui::Rangef::new(b.rect.left(), b.rect.left() + style.spacing.slider_width);
        let ends = ends.shrink(tall / 2.5);
        pos2(ends.min + part * ends.span(), b.rect.center().y)
    }

    #[test]
    fn a_box_slow_and_fast() {
        let mut b = Bench::new(50.0, ohms);
        let at = b.rect.center();
        let seen = b.drag(at, 40.0, 10.0);
        assert!(seen.len() > 6, "{seen:?}");
        for w in seen.windows(2) {
            assert!((w[1] - w[0] - 0.1).abs() < 1e-9, "{w:?}");
        }
        for (px, less, more) in [(150.0, 50.0, 120.0), (-40.0, 25.0, 47.0)] {
            let mut b = Bench::new(47.3, ohms);
            let at = b.rect.center();
            b.drag(at, px, 700.0);
            let x = b.value;
            assert!((less..more).contains(&x), "{px}: {x}");
            assert!((2.0 * x).fract() == 0.0, "{px}: {x}");
        }
        // back at zero, and no further
        let mut b = Bench::new(50.0, ohms);
        let at = b.rect.center();
        b.drag(at, -400.0, 900.0);
        assert_eq!(b.value, 0.0);
    }

    #[test]
    fn a_wide_range_goes_by_decades() {
        let mut b = Bench::new(300.0, megahertz);
        let at = b.rect.center();
        b.drag(at, 60.0, 900.0);
        let x = b.value;
        assert!((310.0..=600.0).contains(&x) && x % 5.0 == 0.0, "{x}");
        b.drag(at, 700.0, 2000.0);
        assert!(b.value >= 100.0 * x, "{}", b.value);
    }

    #[test]
    fn a_rail_slow_and_fast() {
        let mut b = Bench::new(0.0, phase);
        let from = rail(&b, 0.5);
        b.button(from, true);
        b.button(from, false);
        assert_eq!(b.value, 0.0, "taking hold moves nothing");
        let seen = b.drag(from, 30.0, 8.0);
        assert!(seen.windows(2).all(|w| w[1] - w[0] == 1.0), "{seen:?}");
        assert!(seen.len() > 4 && b.value < 30.0, "{seen:?}");

        // the rail is short: a quick nudge must not cross it
        let mut b = Bench::new(0.0, phase);
        b.drag(from, 40.0, 700.0);
        assert!((5.0..=25.0).contains(&b.value), "{}", b.value);
        let mut b = Bench::new(0.0, phase);
        b.drag(from, 500.0, 1500.0);
        assert_eq!(b.value, 180.0);

        // a press beside the handle brings it
        let mut b = Bench::new(0.0, phase);
        let at = rail(&b, 0.75);
        b.button(at, true);
        b.button(at, false);
        assert_eq!(b.value, 90.0);
        assert!(b.changed || b.value == 90.0);
    }

    #[test]
    fn a_click_within_one_frame_moves_the_handle() {
        let mut b = Bench::new(0.0, phase);
        let pos = rail(&b, 0.75);
        b.frame(vec![Event::PointerMoved(pos)]);
        let [press, release] = [true, false].map(|pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        b.frame(vec![press, release]);
        assert!((b.value - 90.0).abs() < 3.0, "{}", b.value);
        b.frame(vec![Event::PointerMoved(rail(&b, 0.1))]);
        assert!((b.value - 90.0).abs() < 3.0, "it is let go: {}", b.value);
    }

    #[test]
    fn a_rail_of_decades() {
        let mut b = Bench::new(2.4e9, hertz);
        let from = rail(&b, (2.4e3f32).log10() / 5.0);
        let seen = b.drag(from, 40.0, 8.0);
        assert!(seen.len() > 5 && b.value < 2.6e9, "{seen:?}");
        for w in seen.windows(2) {
            assert!((w[1] - w[0] - 1e6).abs() < 1.0, "{w:?}");
        }
        b.drag(
            rail(&b, (b.value as f32 / 1e6).log10() / 5.0),
            700.0,
            2000.0,
        );
        assert_eq!(b.value, 1e11);
    }

    #[test]
    fn the_unit_on_show_is_round() {
        let mut b = Bench::new(0.2, radians);
        let from = rail(&b, 0.2f32.to_degrees() / 80.0);
        b.drag(from, 25.0, 400.0);
        let deg = b.value.to_degrees();
        assert!(deg > 0.2f64.to_degrees() + 0.5, "{deg}");
        assert!((10.0 * deg - (10.0 * deg).round()).abs() < 1e-9, "{deg}");
        b.drag(rail(&b, deg as f32 / 80.0), 700.0, 1500.0);
        assert_eq!(b.value, 80f64.to_radians(), "the end itself");
    }

    #[test]
    fn keys_and_wheel_need_the_focus() {
        let mut b = Bench::new(50.0, ohms);
        let at = b.rect.center();
        b.frame(vec![Event::PointerMoved(at)]);
        let top = b.rect.top();
        b.turn(-1.0);
        assert_eq!(b.value, 50.0, "the panel scrolls");
        assert!(b.rect.top() < top);
        b.turn(5.0);
        assert_eq!(b.rect.top(), top);

        b.button(at, true);
        b.button(at, false);
        b.frame(vec![]);
        assert!(b.ctx.text_edit_focused(), "a click types");
        b.turn(2.0);
        assert_eq!(b.value, 51.0);
        assert_eq!(b.rect.top(), top, "the panel stays");
        b.key(Key::ArrowDown);
        assert_eq!(b.value, 50.5);
        b.keys = Modifiers::SHIFT;
        b.key(Key::ArrowUp);
        assert!(
            (b.value - 50.51).abs() < 1e-9 || b.value == 50.6,
            "{}",
            b.value
        );
        b.keys = Modifiers::NONE;
        b.frame(vec![Event::Text("7".into())]);
        b.key(Key::Escape);
        assert!(b.value < 51.0);

        let mut b = Bench::new(0.0, phase);
        let at = rail(&b, 0.5);
        b.frame(vec![Event::PointerMoved(at)]);
        b.button(at, true);
        b.button(at, false);
        b.key(Key::ArrowRight);
        assert_eq!(b.value, 5.0);
        b.turn(-1.0);
        assert_eq!(b.value, 0.0);
        let aside = pos2(700.0, 200.0);
        b.frame(vec![Event::PointerMoved(aside)]);
        b.button(aside, true);
        b.button(aside, false);
        b.key(Key::ArrowRight);
        assert_eq!(b.value, 0.0, "the focus went with the click");
    }

    #[test]
    fn typed_digits_stay() {
        let mut b = Bench::new(50.0, ohms);
        let at = b.rect.center();
        b.button(at, true);
        b.button(at, false);
        b.frame(vec![]);
        b.frame(vec![Event::Text("47.123456".into())]);
        b.key(Key::Enter);
        assert_eq!(b.value, 47.123456);
        // looking and pressing keep them too
        b.frame(vec![Event::PointerMoved(at)]);
        b.button(at, true);
        assert_eq!(b.value, 47.123456);
    }

    #[test]
    fn the_box_gets_no_narrower_in_a_drag() {
        fn row(ui: &mut Ui, v: &mut f64) -> Response {
            ui.horizontal(|ui| {
                let r = ohms(ui, v);
                ui.label("next");
                r
            })
            .inner
        }
        let mut b = Bench::new(9000.0, row);
        let next = |b: &Bench| {
            let t = b.texts.iter().find(|t| t.0 == "next").unwrap();
            t.1.left()
        };
        let (from, before) = (b.rect.center(), next(&b));
        b.frame(vec![Event::PointerMoved(from)]);
        b.button(from, true);
        for i in 1..120 {
            b.frame(vec![Event::PointerMoved(from - vec2(20.0 * i as f32, 0.0))]);
            assert!(next(&b) >= before, "frame {i}: {}", b.value);
        }
        assert_eq!(b.value, 0.0);
    }

    #[test]
    fn at_the_edge_of_the_screen_the_hand_goes_on() {
        let mut b = Bench::new(50.0, ohms);
        let at = b.rect.center();
        b.frame(vec![Event::PointerMoved(at)]);
        b.button(at, true);
        let edge = pos2(0.0, at.y);
        b.frame(vec![Event::PointerMoved(edge)]);
        b.frame(vec![]);
        let there = b.value;
        // one late report is no drag
        b.frame(vec![Event::MouseMoved(vec2(-9.0, 0.0))]);
        assert_eq!(b.value, there);
        for _ in 0..60 {
            b.frame(vec![Event::MouseMoved(vec2(-15.0, 0.0))]);
        }
        assert_eq!(b.value, 0.0);
        // a hand at rest moves nothing
        for _ in 0..5 {
            b.frame(vec![]);
        }
        assert_eq!(b.value, 0.0);
    }

    #[test]
    fn a_fast_mouse_can_be_slowed_down() {
        let went = |speed: f64| {
            set_mouse(speed);
            let mut b = Bench::new(50.0, ohms);
            let at = b.rect.center();
            b.drag(at, 200.0, 800.0);
            set_mouse(1.0);
            b.value - 50.0
        };
        let (slow, usual, fast) = (went(0.5), went(1.0), went(2.0));
        assert!(
            2.0 * slow < usual && 2.0 * usual < fast,
            "{slow} {usual} {fast}"
        );
        set_mouse(99.0);
        assert_eq!(mouse(), *MOUSE.end());
        set_mouse(f64::NAN);
        assert_eq!(mouse(), *MOUSE.end());
        set_mouse(1.0);
    }

    #[test]
    fn a_value_out_of_range_waits_for_a_hand() {
        let mut b = Bench::new(400.0, phase);
        b.frame(vec![]);
        assert_eq!(b.value, 400.0);
        b.drag(rail(&b, 1.0), -4.0, 60.0);
        assert!(b.value <= 180.0);
    }
}
