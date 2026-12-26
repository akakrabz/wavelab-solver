//! Every view in windows no one would choose.

use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, ViewportId};
use lab_ui::RenderStyle;
use toml::Value;

use crate::app::{StartOptions, WavelabApp};

/// Tab, and the setting that picks its view.
const VIEWS: [(usize, &str, &str); 19] = [
    (0, "tool", "pointer"),
    (1, "view", "graph"),
    (1, "view", "3-d"),
    (1, "scene", "two-media"),
    (2, "mode", "sinusoidal"),
    (2, "mode", "transient"),
    (3, "view", "cuts"),
    (3, "view", "3-d"),
    (3, "view", "wave"),
    (3, "view", "match"),
    (4, "linked", ""),
    (5, "view", "beam"),
    (5, "view", "3-d"),
    (5, "view", "time-domain"),
    (5, "view", "imaging"),
    (6, "view", "scene"),
    (6, "view", "pattern"),
    (6, "view", "array"),
    (6, "view", "study"),
];

/// What surrounds the view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Around {
    Open,
    Closed,
    /// As in a saved picture: nothing.
    Bare,
}
use Around::*;

/// Window in pixels, zoom, surroundings.
const CASES: [([f32; 2], f32, Around); 14] = [
    ([1000.0, 700.0], 1.0, Open),
    ([1.0, 1.0], 1.0, Closed),
    ([1.0, 1.0], 5.0, Bare),
    ([60.0, 2000.0], 1.0, Bare),
    ([60.0, 2000.0], 0.5, Open),
    ([3000.0, 200.0], 1.0, Closed),
    ([3000.0, 200.0], 1.5, Bare),
    ([120.0, 120.0], 1.0, Bare),
    ([200.0, 200.0], 1.0, Bare),
    ([400.0, 300.0], 1.0, Closed),
    ([760.0, 350.0], 1.0, Closed),
    ([760.0, 520.0], 2.5, Closed),
    ([760.0, 520.0], 0.5, Open),
    ([1000.0, 700.0], 5.0, Open),
];

fn set(app: &mut WavelabApp, tab: usize, name: &str, value: impl Into<Value>) {
    let mut all = app.tab(tab).state().unwrap();
    assert!(all.contains_key(name), "tab {tab} has no {name}");
    all[name] = value.into();
    app.change(tab, all).unwrap();
}

/// Four frames: look, press, drag, let go.
fn draw(app: &mut WavelabApp, ctx: &egui::Context, size: [f32; 2], zoom: f32) {
    ctx.set_zoom_factor(zoom);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(size[0], size[1]) / zoom);
    let at = |u: f32, v: f32| pos2(u * screen.width(), v * screen.height());
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let (from, to) = (at(0.5, 0.7), at(0.55, 0.75));
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(to)],
        vec![button(to, false), Event::PointerGone],
    ] {
        let mut input = RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(1.0);
        let mut out = ctx.run_ui(input, |ui| {
            app.show(ui);
        });
        out.textures_delta.clear();
        for p in ctx.tessellate(std::mem::take(&mut out.shapes), zoom) {
            if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
                let lost = m.vertices.iter().find(|v| !v.pos.is_finite());
                assert!(lost.is_none(), "a corner at {lost:?}");
            }
        }
    }
}

#[test]
fn no_size_or_zoom_stops_the_app() {
    for (tab, name, view) in VIEWS {
        let ctx = egui::Context::default();
        let mut app = WavelabApp::new(&ctx, &StartOptions::default());
        app.go(tab);
        if !view.is_empty() {
            set(&mut app, tab, name, view);
        }
        for (size, zoom, around) in CASES {
            // shown by the test runner when a case panics
            println!("tab {tab}, {name} {view}: {size:?}, zoom {zoom}, {around:?}");
            let mut style = RenderStyle::of(&ctx);
            style.bare = around == Bare;
            style.store(&ctx);
            for panel in ["controls_panel", "readout_panel"] {
                set(&mut app, tab, panel, around == Open);
            }
            draw(&mut app, &ctx, size, zoom);
            let state = app.tab(tab).state().unwrap();
            app.change(tab, state).unwrap();
        }
    }
}
