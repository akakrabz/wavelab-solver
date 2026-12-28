//! What the tests of the tabs share: a screen without a window, and settings by name.

use egui::epaint::{ClippedPrimitive, ClippedShape, Primitive, Vertex};
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Ui, Vec2, ViewportId};
use toml::{Table, Value};

use super::{Module, Request};
use crate::acoustics_module::AcousticsModule;
use crate::antenna_module::AntennaModule;
use crate::app::StartOptions;
use crate::field3d_module::FieldModule;
use crate::line_module::LineModule;
use crate::media_module::MediaModule;
use crate::raster::Textures;
use crate::smith_module::SmithModule;
use crate::tree;
use crate::ultrasound_module::UltrasoundModule;

pub const TABS: usize = 7;

/// A new tab, numbered as in the window.
pub fn tab(i: usize) -> Box<dyn Module> {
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

/// A new tab of the same kind.
pub fn tab_like(m: &dyn Module) -> Box<dyn Module> {
    let mut all = (0..TABS).map(tab);
    all.find(|t| t.name() == m.name()).unwrap()
}

/// A screen without a window: 60 frames a second, one pixel a point.
pub struct Screen {
    pub ctx: egui::Context,
    pub size: Vec2,
    pub textures: Textures,
    /// Every text of the last frame, and its place.
    pub texts: Vec<(String, Rect)>,
    frames: u32,
}

impl Screen {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            ctx: egui::Context::default(),
            size: Vec2::new(width, height),
            textures: Textures::default(),
            texts: Vec::new(),
            frames: 0,
        }
    }

    /// One frame of anything.
    pub fn frame(&mut self, events: Vec<Event>, draw: impl FnMut(&mut Ui)) -> Vec<ClippedShape> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(f64::from(self.frames) / 60.0),
            events,
            ..Default::default()
        };
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(1.0);
        let mut out = self.ctx.run_ui(input, draw);
        self.frames += 1;
        self.textures.apply(&mut out.textures_delta);
        self.texts.clear();
        for s in &out.shapes {
            texts(&s.shape, &mut self.texts);
        }
        std::mem::take(&mut out.shapes)
    }

    /// So many frames of a tab; the last one's triangles.
    pub fn draw(&mut self, m: &mut dyn Module, frames: usize) -> Vec<ClippedPrimitive> {
        let mut shapes = Vec::new();
        for _ in 0..frames {
            shapes = self.frame(Vec::new(), |ui| m.ui(ui, &mut Vec::new()));
        }
        self.ctx.tessellate(shapes, 1.0)
    }

    /// Press at `from`, let go at `to`, a frame for each step; what the tab asks for.
    pub fn drag(&mut self, m: &mut dyn Module, from: Pos2, to: Pos2) -> Vec<Request> {
        let mut asked = Vec::new();
        for event in [
            Event::PointerMoved(from),
            button(from, true),
            Event::PointerMoved(to),
            button(to, false),
            Event::PointerGone,
        ] {
            self.frame(vec![event], |ui| m.ui(ui, &mut asked));
        }
        asked
    }

    /// The middle of a text.
    pub fn find(&self, text: &str) -> Option<Pos2> {
        let found = self.texts.iter().find(|t| t.0 == text);
        found.map(|t| t.1.center())
    }
}

/// The left button of the mouse goes down or up.
pub fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn texts(shape: &Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
        Shape::Text(t) => {
            let place = t.galley.rect.translate(t.pos.to_vec2());
            out.push((t.galley.text().to_owned(), place));
        }
        _ => {}
    }
}

/// The corners of all triangles.
pub fn corners(all: &[ClippedPrimitive]) -> impl Iterator<Item = &Vertex> {
    all.iter().flat_map(|p| match &p.primitive {
        Primitive::Mesh(m) => m.vertices.as_slice(),
        Primitive::Callback(_) => &[],
    })
}

/// Names of every setting in a table, with dots.
pub fn names(t: &Table) -> Vec<String> {
    let below = |(key, value): (&String, &Value)| match value {
        Value::Table(t) => names(t).iter().map(|n| format!("{key}.{n}")).collect(),
        _ => vec![key.clone()],
    };
    t.iter().flat_map(below).collect()
}

/// The place of a setting that there is.
pub fn at<'a>(t: &'a mut Table, path: &str) -> &'a mut Value {
    match path.split_once('.') {
        Some((group, rest)) => at(t[group].as_table_mut().unwrap(), rest),
        None => &mut t[path],
    }
}

pub fn get(m: &dyn Module, path: &str) -> Value {
    at(&mut m.state().unwrap(), path).clone()
}

/// As the console does it: the whole state with one thing changed.
pub fn set(m: &mut dyn Module, path: &str, value: impl Into<Value>) -> Result<(), String> {
    let mut t = m.state().unwrap();
    let (group, key) = match path.rsplit_once('.') {
        Some((group, key)) => (at(&mut t, group).as_table_mut().unwrap(), key),
        None => (&mut t, path),
    };
    group.insert(key.into(), value.into());
    m.change(t)
}

/// A number of the readout.
pub fn row(m: &mut dyn Module, name: &str) -> String {
    let rows = m.report();
    let row = rows.iter().find(|r| r.0 == name);
    row.unwrap_or_else(|| panic!("{name}: {rows:?}")).1.clone()
}

pub fn pause(m: &mut dyn Module) {
    if let Some(clock) = m.clock() {
        clock.playing = false;
    }
}

/// As written to a file and read again.
pub fn through_text(state: Table) -> Table {
    toml::to_string(&state).unwrap().parse().unwrap()
}

/// Everything of the tab in a file, opened in a new tab.
pub fn reopened(m: &dyn Module, what: &str) -> Box<dyn Module> {
    let saved = through_text(m.state().unwrap());
    let mut other = tab_like(m);
    let (rest, gone) = other.known(saved.clone());
    assert_eq!((&rest, gone.len()), (&saved, 0), "{what}: {gone:?}");
    other.set_state(rest).expect(what);
    assert_same(&other.state().unwrap(), &saved, what);
    other
}

/// The same settings, to the last digit.
pub fn assert_same(a: &Table, b: &Table, what: &str) {
    for name in names(a).iter().chain(&names(b)) {
        assert_eq!(tree::at(a, name), tree::at(b, name), "{name} after {what}");
    }
}
