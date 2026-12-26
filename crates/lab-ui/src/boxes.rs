//! Number boxes that read units, and say so when they cannot.

use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use egui::emath::{format_with_decimals_in_range, round_to_decimals, Numeric};
use egui::{Area, Context, Frame, Id, Key, Order, Rect};

use crate::fmt;
use crate::typed::{read, Fault};

/// Seconds that a note stays.
const NOTE_S: f64 = 8.0;

/// How a box writes its value and what may be typed.
pub struct Reads<'a> {
    pub(crate) unit: &'static str,
    /// Value for one unit.
    pub(crate) per: f64,
    pub(crate) range: (f64, f64),
    pub(crate) whole: bool,
    pub(crate) step: Option<f64>,
    /// Fewest and most decimals.
    pub(crate) decimals: Option<(usize, usize)>,
    word: Option<(&'static str, f64)>,
    pub(crate) show: Option<Box<dyn Fn(f64) -> String + 'a>>,
}

impl<'a> Reads<'a> {
    /// The unit in which the box shows its value, and the range of the value.
    pub fn new<T: Numeric>(unit: &'static str, range: RangeInclusive<T>) -> Self {
        let (a, b) = (range.start().to_f64(), range.end().to_f64());
        Self {
            unit,
            per: 1.0,
            range: (a.min(b), a.max(b)),
            whole: T::INTEGRAL,
            step: None,
            decimals: None,
            word: None,
            show: None,
        }
    }

    /// The value is `per` times what is shown: 0.01 for percent.
    pub fn per(mut self, per: f64) -> Self {
        self.per = per;
        self
    }

    /// The slider moves in steps from the start of its range.
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    /// The slider keeps and shows so many decimals.
    pub fn fixed(mut self, decimals: usize) -> Self {
        self.decimals = Some((decimals, decimals));
        self
    }

    /// The slider keeps so many decimals and shows those it needs.
    pub fn most(mut self, decimals: usize) -> Self {
        self.decimals = Some((0, decimals));
        self
    }

    /// A word that stands for a value.
    pub fn word(mut self, word: &'static str, value: f64) -> Self {
        self.word = Some((word, value));
        self
    }

    /// The text for a value, with its unit.
    pub fn shown(mut self, text: impl Fn(f64) -> String + 'a) -> Self {
        self.show = Some(Box::new(text));
        self
    }

    /// What the box shows for a value.
    pub(crate) fn text(&self, v: f64, decimals: RangeInclusive<usize>) -> String {
        match &self.show {
            Some(show) => show(v),
            None => format_with_decimals_in_range(v / self.per, decimals),
        }
    }

    /// A value as messages name it.
    fn name(&self, value: f64) -> String {
        match &self.show {
            Some(show) => show(value),
            None => with_unit(&plain(value / self.per), self.unit),
        }
    }

    /// A box can read what it shows, with its unit and without.
    fn legible(&self, text: &str) -> bool {
        let all = [text.to_owned(), with_unit(text, self.unit)];
        let ok = |t: &String| read(t.trim_start_matches('±'), self.unit, self.unit).is_ok();
        let word = self.word.is_some() && !text.contains(|c: char| c.is_ascii_digit());
        word || all.iter().any(ok) && (self.show.is_some() || all.iter().all(ok))
    }

    /// The value for a text, or what is wrong with it.
    ///
    /// `now`: the value before and how the box writes it.
    fn value(&self, text: &str, now: &(f64, String)) -> Typed {
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        // left as it was: not even rounded
        if same(text, &now.1) {
            return Typed::good(now.0);
        }
        if let Some((_, value)) = self.word.filter(|w| same(text, w.0)) {
            return Typed::good(value);
        }
        let bare = unit_of(&now.1).filter(|_| self.show.is_some());
        let bare = bare.unwrap_or(self.unit);
        let fault = |f: Fault| Typed {
            value: None,
            say: Some(format!("{} Nothing changed.", f.why(text, bare))),
        };
        let given = match read(text.trim().trim_start_matches('±'), bare, self.unit) {
            Ok(x) => x * self.per,
            Err(f) => return fault(f),
        };
        let typed = || {
            let bare_number = read(text, "", "").is_ok();
            with_unit(text.trim(), if bare_number { bare } else { "" })
        };
        let (lo, hi) = self.range;
        // the limit itself, through a conversion
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs();
        if given > hi && !near(given, hi) || given < lo && !near(given, lo) {
            let (end, side) = if given > hi {
                (hi, "above")
            } else {
                (lo, "below")
            };
            return Typed {
                value: Some(end),
                say: Some(format!(
                    "{} is {side} the limit. Set to {}.",
                    typed(),
                    self.name(end)
                )),
            };
        }
        let given = given.clamp(lo, hi);
        if self.whole && given.fract() != 0.0 {
            return Typed {
                value: None,
                say: Some(format!(
                    "\"{}\" is not a whole number. Nothing changed.",
                    text.trim()
                )),
            };
        }
        let kept = match (self.step, self.decimals) {
            (Some(step), _) => lo + ((given - lo) / step).round() * step,
            (None, Some((_, n))) => round_to_decimals(given, n),
            _ => given,
        };
        let say = (!near(kept, given) && kept != given)
            .then(|| format!("Rounded to {}.", self.name(kept)));
        Typed {
            value: Some(kept),
            say,
        }
    }
}

struct Typed {
    /// None: keep the old one.
    value: Option<f64>,
    say: Option<String>,
}

impl Typed {
    fn good(value: f64) -> Self {
        Self {
            value: Some(value),
            say: None,
        }
    }
}

/// `75 Ω`, `45°`, `0.5`.
fn with_unit(number: &str, unit: &str) -> String {
    match unit {
        "" => number.to_owned(),
        "°" => format!("{number}°"),
        _ => format!("{number} {unit}"),
    }
}

/// `75`, `0.05`, `1e-7`.
fn plain(x: f64) -> String {
    // 80, not 80.00000000000001
    let x: f64 = format!("{x:.9e}").parse().unwrap_or(x);
    let text = if x == 0.0 || (1e-4..1e7).contains(&x.abs()) {
        x.to_string()
    } else {
        format!("{x:e}")
    };
    text.replace('-', "−")
}

/// `GHz` of `2.400 GHz`.
fn unit_of(shown: &str) -> Option<&str> {
    let at = shown.rfind(|c: char| c.is_ascii_digit())? + 1;
    Some(shown[at..].trim()).filter(|u| !u.is_empty())
}

/// egui hands over a text up to three times after the box is left, also one
/// given up with Escape. It counts once.
#[derive(Default)]
struct Desk {
    /// Frames that [`notes`] has seen.
    frame: u64,
    /// Somebody typed at the end of the last one.
    open: bool,
    /// The text read last, and when.
    last: (String, u64),
    /// What became of it, if not as typed.
    said: Option<String>,
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
}

impl Desk {
    fn takes(&mut self, text: &str) -> bool {
        // without `notes` there are no frames to go by
        let again = self.frame > 0 && self.last.0 == text && self.frame <= self.last.1 + 2;
        let given_up = self.frame > 0 && !self.open;
        if again || given_up {
            return false;
        }
        self.last = (text.to_owned(), self.frame);
        true
    }
}

/// Boxes whose text goes by the rules of [`crate::typed`].
///
/// The text counts once the box is left, not key by key.
pub trait NumberBox<'a>: Sized {
    fn reads(self, how: Reads<'a>) -> Self;

    /// Plain numbers in `unit`; `range` is the one the box has.
    fn unit<T: Numeric>(self, unit: &'static str, range: RangeInclusive<T>) -> Self {
        self.reads(Reads::new(unit, range))
    }
}

type Shown = Rc<RefCell<(f64, String)>>;

pub(crate) type Write<'a> = Box<dyn Fn(f64, RangeInclusive<usize>) -> String + 'a>;
pub(crate) type Parse<'a> = Box<dyn Fn(&str) -> Option<f64> + 'a>;

/// Formatter and parser that know each other's last text.
pub(crate) fn pair<'a>(how: Reads<'a>) -> (Write<'a>, Parse<'a>) {
    let how = Rc::new(how);
    let shown: Shown = Rc::default();
    let (how2, shown2) = (how.clone(), shown.clone());
    let write = move |v: f64, decimals: RangeInclusive<usize>| {
        let text = how.text(v, decimals);
        debug_assert!(
            !v.is_finite() || how.legible(&text),
            "{text} in {}",
            how.unit
        );
        *shown.borrow_mut() = (v, text.clone());
        text
    };
    let parse = move |text: &str| {
        if !DESK.with_borrow_mut(|d| d.takes(text)) {
            return None;
        }
        let typed = how2.value(text, &shown2.borrow());
        if typed.say.is_some() {
            DESK.with_borrow_mut(|d| d.said = typed.say);
        }
        typed.value
    };
    (Box::new(write), Box::new(parse))
}

/// What is remembered from one frame to the next.
#[derive(Clone, Default)]
struct Memory {
    /// The box somebody types in.
    typing: Option<Id>,
    at: Option<Rect>,
    /// The box before, if this one was entered in the last frame: egui reads
    /// the first after that.
    left: Option<Rect>,
    /// Text of the note and when it goes.
    note: Option<(String, Rect, f64)>,
}

fn key() -> Id {
    Id::unique("number box notes")
}

/// Shows below a box what became of a text it could not take as typed.
///
/// Call it once at the end of a frame.
pub fn notes(ctx: &Context) {
    let mut m: Memory = ctx.data(|d| d.get_temp(key())).unwrap_or_default();
    let now = ctx.input(|i| i.time);
    let typing = ctx
        .memory(|m| m.focused())
        .filter(|_| ctx.text_edit_focused());
    let said = DESK.with_borrow_mut(|d| {
        d.frame += 1;
        d.open = typing.is_some();
        d.said.take()
    });
    let acts = ctx.input(|i| {
        let press = |e: &egui::Event| {
            matches!(
                e,
                egui::Event::Text(_) | egui::Event::Key { pressed: true, .. }
            )
        };
        i.pointer.any_pressed() || i.events.iter().any(press)
    });
    if let Some(text) = said {
        m.note = m.left.or(m.at).map(|at| (text, at, now + NOTE_S));
    } else if acts {
        m.note = None;
    }
    let moved = m.typing.is_some() && typing.is_some() && m.typing != typing;
    m.left = m.at.filter(|_| moved);
    m.typing = typing;
    if let Some(at) = m.typing.and_then(|id| ctx.read_response(id)) {
        m.at = Some(at.rect);
    }
    m.note = m.note.filter(|n| n.2 > now);
    if let Some((text, at, until)) = &m.note {
        Area::new(key())
            .order(Order::Tooltip)
            .fixed_pos(at.left_bottom() + egui::vec2(0.0, 4.0))
            .constrain(true)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(260.0);
                    ui.label(text);
                });
            });
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }
    ctx.data_mut(|d| d.insert_temp(key(), m));
}

/// Escape was pressed, and not to leave a box somebody typed in or a menu.
pub fn escape(ctx: &Context) -> bool {
    if egui::Popup::is_any_open(ctx) {
        return false;
    }
    let typing = ctx.data(|d| d.get_temp::<Memory>(key()).and_then(|m| m.typing));
    typing.is_none() && ctx.input(|i| i.key_pressed(Key::Escape))
}

/// The text of a box with a prefix that suits the value.
pub fn si<'a>(unit: &'static str, range: RangeInclusive<f64>) -> Reads<'a> {
    Reads::new(unit, range).shown(move |v| fmt::automatic(|| fmt::si(v, unit)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knobs::{DragValue, Slider};
    use egui::{Event, Modifiers, RawInput, Ui};

    /// A window with one box, as a person uses it.
    struct Bench {
        ctx: Context,
        value: f64,
        draw: fn(&mut Ui, &mut f64),
        /// Every value the box had, oldest first.
        seen: Vec<f64>,
    }

    impl Bench {
        fn new(value: f64, draw: fn(&mut Ui, &mut f64)) -> Self {
            let ctx = Context::default();
            let seen = vec![value];
            let mut me = Self {
                ctx,
                value,
                draw,
                seen,
            };
            me.frame(vec![]);
            me
        }

        fn frame(&mut self, events: Vec<Event>) -> Vec<String> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Default::default(),
                    [600.0, 300.0].into(),
                )),
                events,
                ..Default::default()
            };
            let (value, draw) = (&mut self.value, self.draw);
            let out = self.ctx.run_ui(input, |ui| {
                draw(ui, value);
                notes(ui.ctx());
            });
            if self.seen.last() != Some(&self.value) {
                self.seen.push(self.value);
            }
            let mut all = Vec::new();
            for s in &out.shapes {
                texts(&s.shape, &mut all);
            }
            out.drop_without_applying_deltas();
            all
        }

        fn key(&mut self, key: Key) -> Vec<String> {
            let press = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![press(true)]);
            self.frame(vec![press(false)]);
            self.frame(vec![])
        }

        /// Into the box with Tab, the text in one go or letter by letter, and out.
        fn types(&mut self, text: &str, slowly: bool, out: Key) -> Option<String> {
            self.ctx.memory_mut(|m| m.stop_text_input());
            // from a slider's rail to its number
            for _ in 0..3 {
                self.key(Key::Tab);
                if self.ctx.text_edit_focused() {
                    break;
                }
            }
            assert!(self.ctx.text_edit_focused());
            if slowly {
                for c in text.chars() {
                    self.frame(vec![Event::Text(c.into())]);
                }
            } else {
                self.frame(vec![Event::Text(text.into())]);
            }
            let all = self.key(out);
            all.into_iter()
                .find(|t| t.ends_with('.') && t.contains(' ') && !t.starts_with("box"))
        }
    }

    fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            _ => {}
        }
    }

    fn megahertz(ui: &mut Ui, v: &mut f64) {
        ui.add(DragValue::new(v).suffix(" MHz").unit("MHz", 1e-3..=1e6));
    }

    fn hertz(ui: &mut Ui, v: &mut f64) {
        ui.add(
            Slider::new(v, 1e3..=1e11)
                .logarithmic(true)
                .reads(si("Hz", 1e3..=1e11)),
        );
    }

    #[test]
    fn a_frequency_in_megahertz() {
        for slowly in [false, true] {
            for (text, want) in [
                ("2.4 GHz", 2400.0),
                ("2.4e9 Hz", 2400.0),
                ("2400 MHz", 2400.0),
                ("2400", 2400.0),
                ("0,5", 0.5),
            ] {
                let mut b = Bench::new(300.0, megahertz);
                assert_eq!(b.types(text, slowly, Key::Enter), None, "{text}");
                assert_eq!(b.seen, [300.0, want], "{text}: nothing in between");
            }
            let mut b = Bench::new(300.0, megahertz);
            let say = b.types("2.4e9", slowly, Key::Enter).unwrap();
            assert_eq!(say, "2.4e9 MHz is above the limit. Set to 1000000 MHz.");
            assert_eq!(b.seen, [300.0, 1e6]);
            for text in ["2.4 GHx", "75 ohm", "fast", "1,000"] {
                let mut b = Bench::new(300.0, megahertz);
                let say = b.types(text, slowly, Key::Enter).unwrap();
                assert!(
                    say.contains(text) && say.ends_with("Nothing changed."),
                    "{say}"
                );
                assert_eq!(b.seen, [300.0], "{text}");
            }
        }
    }

    #[test]
    fn the_prefix_on_show_counts() {
        for out in [Key::Enter, Key::Tab] {
            let mut b = Bench::new(1e8, hertz);
            assert_eq!(b.types("2400", true, out), None);
            assert_eq!(b.seen, [1e8, 2.4e9], "read once, {out:?}");
            assert_eq!(b.types("5", true, out), None);
            assert_eq!(b.value, 5e9);
            let say = b.types("2400", true, out).unwrap();
            assert_eq!(say, "2400 GHz is above the limit. Set to 100.0 GHz.");
            assert_eq!(b.value, 1e11);
        }
    }

    #[test]
    fn looking_changes_nothing() {
        let mut b = Bench::new(123_456_789.0, hertz);
        assert_eq!(b.types("", true, Key::Enter), None);
        assert_eq!(b.seen, [123_456_789.0]);
        assert_eq!(b.types("7", true, Key::Escape), None);
        assert_eq!(b.seen, [123_456_789.0]);
    }

    #[test]
    fn rounding_words_and_whole_numbers() {
        let value = |how: &Reads, text: &str, now: f64| {
            let shown = how.name(now);
            let t = how.value(text, &(now, shown));
            (t.value, t.say.unwrap_or_default())
        };
        let how = Reads::new("λ", 0.05..=3.0).fixed(2);
        assert_eq!(value(&how, "0.25", 1.0), (Some(0.25), "".into()));
        let (v, say) = value(&how, "0.123 λ", 1.0);
        assert_eq!((v, &*say), (Some(0.12), "Rounded to 0.12 λ."));
        let how = Reads::new("dB", -60.0..=-10.0).step(5.0);
        assert_eq!(
            value(&how, "-33", -40.0),
            (Some(-35.0), "Rounded to −35 dB.".into())
        );
        let how = Reads::new("", 1..=16usize);
        assert_eq!(value(&how, "8", 4.0), (Some(8.0), "".into()));
        assert_eq!(value(&how, "2.5", 4.0).0, None);
        assert_eq!(
            value(&how, "99", 4.0),
            (Some(16.0), "99 is above the limit. Set to 16.".into())
        );
        let how = Reads::new("%", 0.0..=1.0)
            .per(0.01)
            .shown(|v| format!("{:.0} %", v * 100.0));
        assert_eq!(value(&how, "45", 0.5).0, Some(0.45));
        assert_eq!(value(&how, "12.5 %", 0.5).0, Some(0.125));
        assert_eq!(
            value(&how, "150", 0.5).1,
            "150 % is above the limit. Set to 100 %."
        );
        let top = 80f64.to_radians();
        let how = Reads::new("°", 0.0..=top)
            .per(1f64.to_radians())
            .shown(|v| format!("±{:.0}°", v.to_degrees()));
        assert_eq!(value(&how, "±80°", 0.5), (Some(top), "".into()));
        assert_eq!(value(&how, "0.5 rad", 0.2).0, Some(0.5));
        assert_eq!(
            value(&how, "90", 0.2).1,
            "90° is above the limit. Set to ±80°."
        );
        let how = Reads::new("dB", 0.0..=60.0).word("no noise", 60.0);
        assert_eq!(value(&how, "No noise", 20.0).0, Some(60.0));
        assert_eq!(
            value(&how, "", 20.0).1,
            "There is no number. Nothing changed."
        );
    }

    #[test]
    fn escape_leaves_the_box_first() {
        let mut b = Bench::new(300.0, megahertz);
        assert!(!escape(&b.ctx));
        b.key(Key::Tab);
        assert!(b.ctx.text_edit_focused());
        let press = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for (n, want) in [false, true].into_iter().enumerate() {
            let mut heard = false;
            let input = RawInput {
                events: vec![press.clone()],
                ..Default::default()
            };
            let out = b.ctx.run_ui(input, |ui| {
                heard = escape(ui.ctx());
                megahertz(ui, &mut b.value);
                notes(ui.ctx());
            });
            out.drop_without_applying_deltas();
            assert_eq!(heard, want, "time {n}");
        }
    }
}
