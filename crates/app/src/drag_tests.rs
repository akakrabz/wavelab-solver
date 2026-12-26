//! A number box of every tab, dragged slowly and fast.

use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use toml::{Table, Value};

use crate::app::{StartOptions, WavelabApp};

/// Tab, setting to drag, its value and how the box writes it, finest step,
/// and what else has to be set.
type Case = (
    usize,
    &'static str,
    f64,
    &'static str,
    f64,
    &'static [(&'static str, f64)],
);

const CASES: [Case; 7] = [
    (0, "z0", 43.7, "43.7", 0.1, &[]),
    (1, "eps_r", 7.31, "7.31", 0.01, &[]),
    (2, "z0", 43.7, "43.7", 0.1, &[]),
    (3, "phase_deg", 37.0, "37", 1.0, &[("elements", 4.0)]),
    (4, "tilt_deg", 37.0, "37", 1.0, &[]),
    (5, "pitch", 0.0127, "12.7", 1e-4, &[]),
    (6, "temperature", 17.4, "17.4", 0.1, &[]),
];

/// The first table that has `key`.
fn holder<'a>(t: &'a mut Table, key: &str) -> Option<&'a mut Table> {
    if t.contains_key(key) {
        return Some(t);
    }
    t.iter_mut()
        .filter_map(|(_, v)| v.as_table_mut())
        .find_map(|v| holder(v, key))
}

fn number(app: &mut WavelabApp, tab: usize, key: &str) -> f64 {
    let mut all = app.tab(tab).state().unwrap();
    let v = &holder(&mut all, key).unwrap()[key];
    v.as_float().or(v.as_integer().map(|i| i as f64)).unwrap()
}

fn set(app: &mut WavelabApp, tab: usize, key: &str, value: f64) {
    let mut all = app.tab(tab).state().unwrap();
    let t = holder(&mut all, key).unwrap_or_else(|| panic!("tab {tab} has no {key}"));
    t[key] = match t[key] {
        Value::Integer(_) => Value::Integer(value as i64),
        _ => Value::Float(value),
    };
    app.change(tab, all).unwrap();
}

struct Screen {
    ctx: egui::Context,
    app: WavelabApp,
    time: f64,
    texts: Vec<(String, Rect)>,
}

impl Screen {
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            // tall enough for every section
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1800.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| {
            app.show(ui);
        });
        out.textures_delta.clear();
        self.texts.clear();
        for s in &out.shapes {
            texts(&s.shape, &mut self.texts);
        }
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
}

fn texts(shape: &Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
        Shape::Text(t) => out.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
        _ => {}
    }
}

#[test]
fn slow_is_fine_and_fast_is_round() {
    let mut wrong = vec![];
    for (tab, key, start, text, fine, more) in CASES {
        let ctx = egui::Context::default();
        let app = WavelabApp::new(&ctx, &StartOptions::default());
        let mut s = Screen {
            ctx,
            app,
            time: 0.0,
            texts: vec![],
        };
        s.app.go(tab);
        for (k, v) in more {
            set(&mut s.app, tab, k, *v);
        }
        for (speed, px) in [(10.0, 30.0), (900.0, 45.0)] {
            set(&mut s.app, tab, key, start);
            for _ in 0..3 {
                s.frame(vec![]);
            }
            let on = |t: &&(String, Rect)| t.0 == text || t.0.starts_with(&format!("{text} "));
            let at = s.texts.iter().find(on);
            let at = at.unwrap_or_else(|| panic!("no {text} among {:?}", s.texts));
            let at = at.1.center();
            s.frame(vec![Event::PointerMoved(at)]);
            s.button(at, true);
            let n = (px / speed * 60.0f32).ceil() as usize;
            let mut seen = vec![start];
            for i in 1..=n {
                let to = pos2(at.x + px * i as f32 / n as f32, at.y);
                s.frame(vec![Event::PointerMoved(to)]);
                let x = number(&mut s.app, tab, key);
                if seen.last() != Some(&x) {
                    seen.push(x);
                }
            }
            s.button(at + vec2(px, 0.0), false);
            let last = seen[seen.len() - 1];
            let whole = |x: f64| (x - x.round()).abs() < 1e-6;
            let good = if speed < 100.0 {
                let step = |w: &[f64]| (w[1] - w[0] - fine).abs() < 1e-6;
                seen.len() > 3 && seen.windows(2).all(step)
            } else {
                last > start && whole(last / (5.0 * fine))
            };
            if !good {
                wrong.push(format!("tab {tab}, {key} at {speed}: {seen:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
