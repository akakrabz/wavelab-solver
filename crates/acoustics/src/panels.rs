//! Side panels: how to solve, what is there, what to show; and the numbers.

use egui::{Button, CollapsingHeader, Grid, RichText, SliderClamping, Ui};
use lab_ui::knobs::{DragValue, Slider};
use lab_ui::scene3d::{CameraPreset, Projection};
use lab_ui::widgets::{si_slider, table};
use lab_ui::{fmt, NumberBox, Palette, Reads};
use parts::{Part, Shape};
use sound_solver::Method;
use std::ops::RangeInclusive;

use crate::array_view::Way;
use crate::lab::{now, Lab, Wishes};
use crate::settings::{
    Kind, CHANGES, CORNER, COUNT, DIAMETER, FREQUENCY, HEIGHT, LENGTH, LIFT, LOADING, PLACE,
    RADIUS, RANGE_DB, REACH, RUNS, SCALE, SPEED, TEMPERATURE, THICKNESS, TILT, UNKNOWNS,
};
use crate::setup::{air, Across, Colours, Fineness, Setup, Sound, View, Weights, Whence};
use crate::study_view::{span, unit, Change, Figure};
use crate::work::{self, Cost, Run as _};

const MM: f64 = 1e-3;

/// A length kept in metres and shown in millimetres.
fn length(ui: &mut Ui, x: &mut f64, range: RangeInclusive<f64>) -> egui::Response {
    let reads = Reads::new("mm", range)
        .per(MM)
        .shown(|x| format!("{} mm", short(x / MM, 3)));
    ui.add(DragValue::new(x).speed(0.1 * MM).reads(reads))
}

/// At most so many decimals, and no zeros at the end.
fn short(x: f64, most: usize) -> String {
    let text = format!("{x:.most$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    let text = if text == "-0" { "0" } else { text };
    text.replace('-', "−")
}

fn degrees(ui: &mut Ui, x: &mut f64, range: RangeInclusive<f64>) -> egui::Response {
    let one = 1f64.to_radians();
    let reads = Reads::new("°", range)
        .per(one)
        .shown(move |x| format!("{}°", short(x / one, 2)));
    ui.add(DragValue::new(x).speed(0.5 * one).reads(reads))
}

fn section(ui: &mut Ui, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    CollapsingHeader::new(title)
        .default_open(open)
        .show(ui, add);
}

pub fn controls(ui: &mut Ui, lab: &mut Lab, wishes: &mut Wishes) {
    section(ui, "Solve", true, |ui| solve(ui, lab, wishes));
    let view = lab.setup.view;
    if view == View::Study {
        section(ui, "Study", true, |ui| study(ui, lab, wishes));
    }
    section(ui, "Parts", view != View::Study, |ui| {
        parts(ui, lab, wishes)
    });
    match view {
        View::Scene => {
            section(ui, "Sound on show", true, |ui| sound(ui, &mut lab.setup));
            section(ui, "Slice", true, |ui| slice(ui, &mut lab.setup));
            section(ui, "Camera", false, |ui| camera(ui, &mut lab.setup));
        }
        View::Pattern => section(ui, "Pattern", true, |ui| pattern(ui, &mut lab.setup)),
        View::Array => section(ui, "Echo and beam", true, |ui| array(ui, &mut lab.setup)),
        View::Study => {}
    }
}

fn solve(ui: &mut Ui, lab: &mut Lab, wishes: &mut Wishes) {
    let st = &mut lab.setup;
    Grid::new("acoustics_solve")
        .num_columns(2)
        .spacing([8.0, 5.0])
        .show(ui, |ui| {
            ui.label("frequency");
            si_slider(ui, &mut st.frequency, FREQUENCY, "Hz");
            ui.end_row();
            ui.label("air");
            ui.horizontal(|ui| {
                let reads = Reads::new("°C", TEMPERATURE);
                let mut t = st.temperature;
                let warm = DragValue::new(&mut t)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" °C")
                    .reads(reads);
                if ui.add_enabled(st.speed.is_none(), warm).changed() {
                    st.temperature = t;
                }
                let mut own = st.speed.is_some();
                if ui
                    .checkbox(&mut own, "set c")
                    .on_hover_text("Give the speed of sound instead of the temperature")
                    .changed()
                {
                    st.speed = own.then(|| (air(st.temperature).c * 10.0).round() / 10.0);
                }
            });
            ui.end_row();
            ui.label("speed");
            match &mut st.speed {
                Some(c) => {
                    let reads = Reads::new("m/s", SPEED);
                    ui.add(
                        DragValue::new(c)
                            .speed(0.2)
                            .max_decimals(2)
                            .suffix(" m/s")
                            .reads(reads),
                    );
                }
                None => {
                    let c = fmt::fixed(air(st.temperature).c, 1);
                    ui.label(RichText::new(format!("{c} m/s")).weak());
                }
            }
            ui.end_row();
            ui.label("detail");
            ui.horizontal(|ui| {
                for (f, word) in Fineness::WORDS {
                    let about = match f {
                        Fineness::Limit => "As fine as a number of unknowns allows".to_owned(),
                        f => format!("Triangle edges up to 1/{} of a wavelength", f.per_wave()),
                    };
                    ui.selectable_value(&mut st.fineness, f, word)
                        .on_hover_text(about);
                }
            });
            ui.end_row();
            if st.fineness == Fineness::Limit {
                ui.label("unknowns");
                let slider = Slider::new(&mut st.unknowns, UNKNOWNS).logarithmic(true);
                ui.add(slider.clamping(SliderClamping::Edits).unit("", UNKNOWNS));
                ui.end_row();
            }
            ui.label("solve on");
            ui.horizontal(|ui| {
                for (m, word, about) in [
                    (
                        Method::Auto,
                        "auto",
                        "The graphics card if it is there and worth it",
                    ),
                    (Method::Processor, "processor", "The processor's cores"),
                    (
                        Method::Card,
                        "card",
                        "The NVIDIA graphics card; needs `benchmark setup` once",
                    ),
                ] {
                    ui.selectable_value(&mut st.method, m, word)
                        .on_hover_text(about);
                }
            });
            ui.end_row();
        });
    ui.label(RichText::new(expected(&lab.cost(), lab.current().is_some())).weak())
        .on_hover_text("One unknown per corner of the triangle mesh. The matrix is n × n, so memory grows as n², time as n³.");
    ui.horizontal(|ui| {
        let busy = lab.running().is_some();
        let go = Button::new(RichText::new("Solve").strong());
        if ui.add_enabled(!busy, go).clicked() {
            wishes.push("solve".into());
        }
        if ui.add_enabled(busy, Button::new("Stop")).clicked() {
            wishes.push("stop".into());
        }
        let ready = lab.current().is_some();
        if ui
            .add_enabled(ready, Button::new("Export"))
            .on_hover_text(
                "What each microphone hears from every direction, for NumPy or as a table",
            )
            .clicked()
        {
            wishes.push("export".into());
        }
        if let Some(job) = lab.running() {
            ui.spinner();
            ui.label(RichText::new(job.words()).small());
        }
    });
    let pal = Palette::of(ui);
    if let Some(free) = work::free_memory().filter(|f| lab.cost().bytes > *f) {
        let text = format!(
            "That is more than the {} that are free. Take a coarser mesh or a lower frequency.",
            bytes(free)
        );
        ui.label(RichText::new(text).color(pal.mark));
    }
    for text in lab.warnings() {
        ui.label(RichText::new(text).color(pal.mark));
    }
    let news = lab.news();
    if news.strong && news.done.is_none() {
        ui.label(RichText::new(news.text).color(pal.mark));
    }
}

/// `about 11,900 unknowns · 1.1 GB · 12 s`
fn expected(c: &Cost, counted: bool) -> String {
    let about = if counted { "" } else { "about " };
    let n = if counted {
        c.unknowns
    } else {
        rounded(c.unknowns)
    };
    let time = span_of(c.seconds);
    format!(
        "{about}{} unknowns · {} · {time}",
        thousands(n),
        bytes(c.bytes)
    )
}

fn rounded(n: usize) -> usize {
    let step = 10usize.pow((n.max(1).ilog10()).saturating_sub(1));
    (n + step / 2) / step * step
}

pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn bytes(b: f64) -> String {
    match b {
        b if b < 1e9 => format!("{:.0} MB", (b / 1e6).ceil()),
        b => format!("{:.1} GB", b / 1e9),
    }
}

/// `12.5 × 20 mm` and the like.
pub fn sizes(p: &Part) -> String {
    let mm = |x: f64| fmt::sig(x / MM, 3);
    match &p.shape {
        Shape::Board { width, depth, .. } => format!("{} × {} mm", mm(*width), mm(*depth)),
        Shape::Block {
            width,
            depth,
            height,
        } => format!("{} × {} × {}", mm(*width), mm(*depth), mm(*height)),
        Shape::Can { diameter, height } => format!("ø {} × {}", mm(*diameter), mm(*height)),
        Shape::Body { file, .. } => file.rsplit('/').next().unwrap_or("").to_owned(),
    }
}

fn parts(ui: &mut Ui, lab: &mut Lab, wishes: &mut Wishes) {
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("Add", |ui| {
            for word in ["can", "block", "microphone"] {
                if ui.button(word).clicked() {
                    wishes.push(format!("part add {word}"));
                    ui.close();
                }
            }
        });
        if ui
            .button("Import")
            .on_hover_text("A KiCad board, or a body from STL or STEP")
            .clicked()
        {
            wishes.push("import".into());
        }
        if !lab.notes.is_empty() {
            ui.toggle_value(&mut lab.reading, "Notes")
                .on_hover_text("What the import found, guessed and left out");
        }
        let chosen = lab
            .scene
            .chosen
            .clone()
            .filter(|n| n != "board" && there(&lab.setup, n));
        for (label, command) in [("Copy", "part copy"), ("Remove", "part remove")] {
            let b = ui.add_enabled(chosen.is_some(), Button::new(label));
            if let (true, Some(n)) = (b.clicked(), &chosen) {
                wishes.push(format!("{command} {n}"));
            }
        }
    });
    let chosen = &mut lab.scene.chosen;
    for p in &mut lab.setup.scene.parts {
        let mine = chosen.as_deref() == Some(p.name.as_str());
        ui.horizontal(|ui| {
            let board = matches!(p.shape, Shape::Board { .. });
            if board {
                ui.add_enabled(false, egui::Checkbox::without_text(&mut true));
            } else {
                ui.add(egui::Checkbox::without_text(&mut p.on))
                    .on_hover_text("On: it is there when the sound is solved");
            }
            if ui
                .selectable_label(mine, RichText::new(&p.name).strong())
                .clicked()
            {
                *chosen = (!mine).then(|| p.name.clone());
            }
            ui.label(RichText::new(sizes(p)).weak().small());
        });
        if mine {
            ui.indent("part", |ui| part(ui, p));
        }
    }
    let count = lab.setup.scene.ports.len();
    if count == 0 {
        ui.label(RichText::new("No microphone").weak());
        return;
    }
    ui.add_space(2.0);
    let title = if count == 1 {
        "1 microphone".into()
    } else {
        format!("{count} microphones")
    };
    ui.label(RichText::new(title).weak());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        for p in &lab.setup.scene.ports {
            let mine = lab.setup.mic == p.name;
            if ui.selectable_label(mine, &p.name).clicked() {
                lab.setup.mic.clone_from(&p.name);
                *chosen = Some(p.name.clone());
            }
        }
    });
    let mic = &lab.setup.mic;
    if let Some(p) = lab.setup.scene.ports.iter_mut().find(|p| p.name == *mic) {
        ui.indent("microphone", |ui| {
            sizes_grid(ui, |ui| {
                row(ui, "x", &mut p.x, PLACE);
                row(ui, "y", &mut p.y, PLACE);
                row(ui, "radius", &mut p.radius, RADIUS);
                side(ui, &mut p.bottom);
            });
        });
    }
}

fn there(st: &Setup, name: &str) -> bool {
    crate::scene_view::there(&st.scene, name)
}

fn sizes_grid(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Grid::new("sizes")
        .num_columns(2)
        .spacing([8.0, 3.0])
        .show(ui, add);
}

fn row(ui: &mut Ui, name: &str, x: &mut f64, range: RangeInclusive<f64>) {
    ui.label(name);
    length(ui, x, range);
    ui.end_row();
}

fn side(ui: &mut Ui, bottom: &mut bool) {
    ui.label("side");
    ui.horizontal(|ui| {
        ui.selectable_value(bottom, false, "top");
        ui.selectable_value(bottom, true, "bottom");
    });
    ui.end_row();
}

fn part(ui: &mut Ui, p: &mut Part) {
    let kind = Kind::of(&p.shape);
    sizes_grid(ui, |ui| {
        if kind != Kind::Board {
            row(ui, "x", &mut p.x, PLACE);
            row(ui, "y", &mut p.y, PLACE);
        }
        match &mut p.shape {
            Shape::Board {
                width,
                depth,
                thickness,
                corner,
                outline,
            } => {
                row(ui, "width", width, LENGTH);
                row(ui, "depth", depth, LENGTH);
                row(ui, "thickness", thickness, THICKNESS);
                if outline.is_empty() {
                    row(ui, "corner", corner, CORNER);
                } else {
                    ui.label("outline");
                    ui.label(RichText::new(format!("{} corners", outline.len())).weak());
                    ui.end_row();
                }
            }
            Shape::Block {
                width,
                depth,
                height,
            } => {
                row(ui, "width", width, LENGTH);
                row(ui, "depth", depth, LENGTH);
                row(ui, "height", height, HEIGHT);
            }
            Shape::Can { diameter, height } => {
                row(ui, "diameter", diameter, DIAMETER);
                row(ui, "height", height, HEIGHT);
            }
            Shape::Body { scale, .. } => {
                ui.label("scale");
                let reads = Reads::new("", SCALE);
                ui.add(DragValue::new(scale).speed(0.001).reads(reads));
                ui.end_row();
            }
        }
        if matches!(kind, Kind::Block | Kind::Body) {
            ui.label("turn");
            degrees(
                ui,
                &mut p.turn,
                -std::f64::consts::PI..=std::f64::consts::PI,
            );
            ui.end_row();
        }
        if kind != Kind::Board {
            row(ui, "lift", &mut p.lift, LIFT);
            side(ui, &mut p.bottom);
        }
    });
}

/// Who sends.
pub fn sender(ui: &mut Ui, st: &mut Setup) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.sound, Sound::One, "chosen microphone")
            .on_hover_text("It sends instead of hearing: where its sound is loud, it hears well");
        ui.selectable_value(&mut st.sound, Sound::Array, "steered array")
            .on_hover_text("All send, each in time for one direction");
    });
    if st.sound == Sound::Array {
        ui.horizontal(|ui| {
            ui.label("steered to");
            degrees(ui, &mut st.array.angle, TILT)
                .on_hover_text("Along the line of microphones, from straight ahead");
            ui.label("tilt");
            degrees(ui, &mut st.array.tilt, TILT).on_hover_text("About that line");
        });
    }
}

fn sound(ui: &mut Ui, st: &mut Setup) {
    sender(ui, st);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.show.colours, Colours::Level, "level, dB")
            .on_hover_text("0 dB: louder than 99 % of the surface");
        ui.selectable_value(&mut st.show.colours, Colours::Wave, "wave")
            .on_hover_text(
                "The pressure itself, slowed down; weak waves are drawn stronger than they are",
            );
    });
    if st.show.colours == Colours::Level {
        range(ui, &mut st.show.range_db);
    }
    ui.checkbox(&mut st.show.surface, "Colours on the surface");
    ui.checkbox(&mut st.show.mesh, "Triangle mesh");
    ui.checkbox(&mut st.show.names, "Names");
}

fn slice(ui: &mut Ui, st: &mut Setup) {
    let s = &mut st.slice;
    ui.checkbox(&mut s.on, "Slice through the air");
    if !s.on {
        return;
    }
    let mut across = s.across;
    ui.horizontal(|ui| {
        for (a, name) in [(Across::Y, "x–z"), (Across::X, "y–z"), (Across::Z, "x–y")] {
            ui.selectable_value(&mut across, a, name);
        }
    });
    if across != s.across {
        s.across = across;
        st.slice.at = st.slice_through_mic();
    }
    let through = st.slice_through_mic();
    let extent = crate::setup::ground(&st.scene).map_or([0.1; 2], |b| b.1);
    let s = &mut st.slice;
    let (name, half) = match s.across {
        Across::X => ("x", 0.5 * extent[0] + s.reach),
        Across::Y => ("y", 0.5 * extent[1] + s.reach),
        Across::Z => ("z", 0.06),
    };
    ui.horizontal(|ui| {
        ui.label(name);
        let slider = Slider::new(&mut s.at, -half..=half).clamping(SliderClamping::Never);
        let reads = Reads::new("mm", PLACE).per(MM).most(5);
        ui.add(slider.suffix(" mm").reads(reads));
    });
    ui.horizontal(|ui| {
        if s.across != Across::Z && ui.button("Through the microphone").clicked() {
            s.at = through;
        }
        ui.label("reach");
        length(ui, &mut s.reach, REACH).on_hover_text("How far it goes past the board");
    });
    ui.checkbox(&mut s.tiles, "Show its tiles")
        .on_hover_text("The slice is worked out in tiles: small ones where much happens, large ones where little does");
}

fn range(ui: &mut Ui, x: &mut f64) {
    ui.horizontal(|ui| {
        ui.label("range");
        let reads = Reads::new("dB", RANGE_DB).fixed(0);
        let slider = Slider::new(x, RANGE_DB).clamping(SliderClamping::Edits);
        ui.add(slider.suffix(" dB").reads(reads));
    });
}

fn pattern(ui: &mut Ui, st: &mut Setup) {
    let o = &mut st.pattern;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut o.balloon, true, "balloon")
            .on_hover_text("Far from the middle: loud from there");
        ui.selectable_value(&mut o.balloon, false, "map")
            .on_hover_text("Colours over direction: from above, and from below the board");
    });
    range(ui, &mut o.range_db);
    ui.checkbox(&mut o.plate, "Beside an endless plate")
        .on_hover_text("On a rigid wall without end a microphone hears twice the pressure, +6 dB, from everywhere in front");
    ui.label(
        RichText::new("The microphone is chosen under Parts.")
            .weak()
            .small(),
    );
}

/// Which echoes the false copies are counted over.
fn whence(ui: &mut Ui, from: &mut Whence) {
    ui.horizontal(|ui| {
        ui.label("all echoes");
        for (f, _) in Whence::WORDS {
            ui.selectable_value(from, f, f.title())
                .on_hover_text(f.about());
        }
    });
}

fn array(ui: &mut Ui, st: &mut Setup) {
    let o = &mut st.array;
    ui.horizontal(|ui| {
        ui.label("echo from");
        degrees(ui, &mut o.angle, TILT).on_hover_text(
            "Along the line of microphones, from straight ahead. Or drag in the upper plot.",
        );
        ui.label("tilt");
        degrees(ui, &mut o.tilt, TILT).on_hover_text("About that line");
    });
    for w in Way::ALL {
        let on = match w {
            Way::Plain => &mut o.plain,
            Way::Calibrated => &mut o.calibrated,
            Way::Sharp => &mut o.sharp,
        };
        ui.checkbox(on, w.name()).on_hover_text(w.about());
    }
    ui.checkbox(&mut o.ideal, "nothing around").on_hover_text(
        "The plain beam of the same microphones in open air: its side lobes are the array's own",
    );
    ui.horizontal(|ui| {
        ui.label("weights");
        for (w, word) in Weights::WORDS {
            let about = match w {
                Weights::Even => "All the same: narrow, first side lobe −13 dB",
                Weights::Chebyshev => "All side lobes 30 dB down",
                _ => "Softer ends: lower side lobes, a wider beam",
            };
            ui.selectable_value(&mut o.weights, w, word)
                .on_hover_text(about);
        }
    });
    ui.horizontal(|ui| {
        ui.label("noise of the sharp way");
        let reads = Reads::new("dB", LOADING);
        ui.add(DragValue::new(&mut o.loading).speed(0.2).max_decimals(1).suffix(" dB").reads(reads))
            .on_hover_text("How far below the echo at one microphone the noise is taken to be. More dB: sharper, and more easily upset.");
    });
    range(ui, &mut o.range_db);
    whence(ui, &mut o.echoes);
}

/// What one can change in a study.
fn choices(st: &Setup) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in st.scene.names() {
        let (part, size) = name.split_once('.').unwrap_or((&name, ""));
        let shape = st
            .scene
            .parts
            .iter()
            .find(|p| p.name == part)
            .map(|p| &p.shape);
        let idle = match shape {
            Some(Shape::Board { .. }) => matches!(size, "x" | "y" | "turn" | "lift"),
            Some(Shape::Can { .. }) => size == "turn",
            _ => false,
        };
        if !idle {
            out.push(if size == "turn" {
                format!("{name}_deg")
            } else {
                name
            });
        }
    }
    out.extend(["frequency".into(), "temperature".into()]);
    for p in &st.scene.ports {
        out.extend([format!("{}.gain", p.name), format!("{}.phase", p.name)]);
    }
    out
}

fn study(ui: &mut Ui, lab: &mut Lab, wishes: &mut Wishes) {
    let names = choices(&lab.setup);
    let st = &mut lab.setup;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.study.random, false, "sweep")
            .on_hover_text("Steps through one or two sizes; the beamformer knows them, as for a change of the design");
        ui.selectable_value(&mut st.study.random, true, "random")
            .on_hover_text("Changes at random around the drawing, which the beamformer does not know: tolerances");
    });
    let random = st.study.random;
    let mut gone = None;
    let present: Vec<Option<f64>> = st.study.sizes.iter().map(|c| now(st, &c.name)).collect();
    let mut picked = None;
    for (i, c) in st.study.sizes.iter_mut().enumerate() {
        let (own, shown, per) = unit(&c.name);
        let all = span(&c.name);
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("size")
                    .selected_text(&c.name)
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for n in &names {
                            if ui.selectable_label(*n == c.name, n).clicked() {
                                picked = Some((i, n.clone()));
                            }
                        }
                    });
                if ui
                    .small_button("×")
                    .on_hover_text("Leave this size out")
                    .clicked()
                {
                    gone = Some(i);
                }
                if let Some(x) = present.get(i).copied().flatten() {
                    let x = fmt::sig(x / per, 4);
                    let gap = if shown == "°" { "" } else { " " };
                    ui.label(RichText::new(format!("now {x}{gap}{shown}")).weak().small());
                }
            });
            ui.horizontal(|ui| {
                let speed = match own {
                    "m" => 5e-5,
                    "Hz" => 50.0,
                    _ => 0.05,
                };
                let number = |ui: &mut Ui, x: &mut f64, range: RangeInclusive<f64>| {
                    let gap = if shown == "°" || shown.is_empty() {
                        ""
                    } else {
                        " "
                    };
                    let reads = Reads::new(shown, range).per(per);
                    let reads = reads.shown(move |x| format!("{}{gap}{shown}", short(x / per, 3)));
                    ui.add(DragValue::new(x).speed(speed).reads(reads));
                };
                if random {
                    ui.label("±");
                    number(ui, &mut c.spread, 0.0..=*all.end());
                    ui.label(RichText::new("standard deviation").weak().small());
                } else {
                    number(ui, &mut c.from, all.clone());
                    ui.label("to");
                    number(ui, &mut c.to, all.clone());
                    ui.label("in");
                    ui.add(DragValue::new(&mut c.count).unit("", COUNT));
                }
            });
        });
    }
    if let Some((i, name)) = picked {
        let near = now(st, &name);
        st.study.sizes[i] = Change::near(&name, near);
    }
    if let Some(i) = gone {
        st.study.sizes.remove(i);
    }
    let most = if random { CHANGES } else { 2 };
    ui.horizontal(|ui| {
        let more = st.study.sizes.len() < most;
        if ui.add_enabled(more, Button::new("Another size")).clicked() {
            let used = |n: &&String| st.study.sizes.iter().any(|c| c.name == **n);
            if let Some(name) = names.iter().find(|n| !used(n)).cloned() {
                let near = now(st, &name);
                st.study.sizes.push(Change::near(&name, near));
            }
        }
        if random {
            ui.label("runs");
            ui.add(DragValue::new(&mut st.study.runs).unit("", RUNS));
        }
    });
    if !random && st.study.sizes.len() > 2 {
        ui.label(RichText::new("A sweep takes the first two at most: leave some out.").small());
    }
    ui.horizontal(|ui| {
        ui.label("beam");
        for w in Way::ALL {
            ui.selectable_value(&mut st.study.way, w, w.name())
                .on_hover_text(w.about());
        }
    });
    if st.study.way != Way::Plain {
        ui.horizontal(|ui| {
            ui.label("calibrated on");
            ui.selectable_value(&mut st.study.each, false, "the drawing")
                .on_hover_text(
                    "One solved calibration for all: what a change of the board does to it",
                );
            ui.selectable_value(&mut st.study.each, true, "each board")
                .on_hover_text("Every board measured by itself");
        });
    }
    whence(ui, &mut st.array.echoes);
    ui.horizontal(|ui| {
        ui.label("on show");
        let now = st.study.figure;
        egui::ComboBox::from_id_salt("figure")
            .selected_text(now.title())
            .width(170.0)
            .show_ui(ui, |ui| {
                for (f, _) in Figure::WORDS {
                    ui.selectable_value(&mut st.study.figure, f, f.title());
                }
            });
    });
    let runs = if random {
        st.study.runs
    } else {
        st.study.sizes.iter().map(|c| c.count).product()
    };
    let each = lab.cost();
    let text = format!(
        "{} runs of {} unknowns, up to {} each",
        thousands(runs),
        thousands(rounded(each.unknowns)),
        span_of(each.seconds)
    );
    ui.label(RichText::new(text).weak()).on_hover_text(
        "Runs that move only microphones, or change only gain and phase, need no new matrix and take a moment.",
    );
    ui.horizontal(|ui| {
        let busy = lab.studying();
        if ui
            .add_enabled(!busy, Button::new(RichText::new("Run").strong()))
            .clicked()
        {
            wishes.push(lab.study_line());
        }
        if ui.add_enabled(busy, Button::new("Stop")).clicked() {
            wishes.push("stop".into());
        }
        if let Some(g) = lab.study.running() {
            ui.spinner();
            ui.label(RichText::new(g.words()).small());
        }
    });
}

/// A time as one says it before.
fn span_of(s: f64) -> String {
    match s {
        s if s < 1.0 => "under 1 s".to_owned(),
        s if s < 90.0 => format!("{:.0} s", s.ceil()),
        s => format!("{:.0} min", (s / 60.0).ceil()),
    }
}

fn camera(ui: &mut Ui, st: &mut Setup) {
    ui.horizontal_wrapped(|ui| {
        for p in CameraPreset::ALL {
            if ui.button(p.name()).clicked() {
                st.camera.look(p);
            }
        }
        if ui.button("Whole board").clicked() {
            st.camera.reset();
        }
    });
    ui.horizontal(|ui| {
        let c = &mut st.camera;
        ui.selectable_value(&mut c.projection, Projection::Perspective, "Perspective");
        ui.selectable_value(&mut c.projection, Projection::Orthographic, "Orthographic");
    });
}

type Rows = Vec<(&'static str, String)>;

fn scene_rows(lab: &Lab) -> Rows {
    let st = &lab.setup;
    let mut out = Vec::new();
    if let Some((p, _)) = crate::setup::board(&st.scene) {
        out.push(("Board", sizes(p)));
    }
    let on = st
        .scene
        .parts
        .iter()
        .filter(|p| p.on)
        .count()
        .saturating_sub(1);
    out.push(("Parts on it", on.to_string()));
    out.push(("Microphones", st.scene.ports.len().to_string()));
    let wave = st.wavelength();
    if let [a, b, ..] = st.scene.ports.as_slice() {
        let gap = (a.x - b.x).hypot(a.y - b.y);
        let share = fmt::fixed(gap / wave, 2);
        out.push(("Spacing", format!("{} = {share} λ", fmt::metres(gap))));
    }
    out.push(("f", fmt::si(st.frequency, "Hz")));
    out.push(("c", format!("{} m/s", fmt::fixed(st.air().c, 1))));
    out.push(("λ", fmt::metres(wave)));
    out
}

fn result_rows(lab: &Lab) -> Rows {
    let Some((s, current)) = lab.last() else {
        return vec![("Results", "none yet".into())];
    };
    let state = if current {
        "current"
    } else {
        "old: something changed since"
    };
    vec![
        ("Results", state.into()),
        ("Unknowns", thousands(s.mesh.nodes.len())),
        ("Triangles", thousands(s.mesh.triangles.len())),
        ("Took", crate::lab::seconds(s.took)),
        (
            "Solved on",
            if s.system.on_card() {
                "graphics card"
            } else {
                "processor"
            }
            .into(),
        ),
    ]
}

/// Numbers of the view on show. `wait`: until all of them are there.
fn view_rows(lab: &mut Lab, wait: bool) -> Vec<(String, String)> {
    let own = |v: Vec<(&'static str, String)>| -> Vec<(String, String)> {
        v.into_iter().map(|(a, b)| (a.to_owned(), b)).collect()
    };
    let view = lab.setup.view;
    if view == View::Study {
        return lab.study.rows(&lab.setup);
    }
    if view == View::Scene {
        let told = lab.scene.told().filter(|_| lab.setup.slice.on);
        return told
            .map(|t| ("Worked out at".to_owned(), t))
            .into_iter()
            .collect();
    }
    let Some((s, fresh)) = lab.last() else {
        return Vec::new();
    };
    let p = s.patterns.clone();
    let mut out = match view {
        View::Pattern => own(lab.pattern.rows(&lab.setup, &p)),
        View::Array if p.names.len() > 1 => lab.array.rows(&lab.setup, &p, wait),
        _ => return Vec::new(),
    };
    if !fresh {
        out.iter_mut().for_each(|r| r.1 += " (old)");
    }
    out
}

pub fn readout(ui: &mut Ui, lab: &mut Lab) {
    let title = match lab.setup.view {
        View::Scene => Some("Slice"),
        View::Pattern => Some("Pattern"),
        View::Array => Some("False copies"),
        View::Study => Some("Study"),
    };
    let rows = view_rows(lab, false);
    if let Some(title) = title.filter(|_| !rows.is_empty()) {
        section(ui, title, true, |ui| {
            // the names are too long for two columns
            for (name, value) in &rows {
                ui.label(RichText::new(name).weak().small());
                ui.label(RichText::new(value).monospace());
            }
        });
    }
    section(ui, "Scene and results", true, |ui| {
        table(ui, "acoustics_scene", &scene_rows(lab));
        ui.separator();
        table(ui, "acoustics_results", &result_rows(lab));
        if let Some(note) = lab.last().and_then(|(s, _)| s.system.note()) {
            ui.label(RichText::new(note).weak().small());
        }
    });
}

/// The same numbers for the console.
pub fn report(lab: &mut Lab) -> Vec<(String, String)> {
    lab.collect();
    let mut out = scene_rows(lab);
    out.extend(result_rows(lab));
    let mut out: Vec<(String, String)> = out.into_iter().map(|(a, b)| (a.to_owned(), b)).collect();
    out.extend(view_rows(lab, true));
    out.extend(
        lab.warnings()
            .into_iter()
            .map(|w| ("Warning".to_owned(), w)),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_one_says_them() {
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
        assert_eq!(rounded(11_873), 12_000);
        let c = Cost {
            unknowns: 11_873,
            bytes: 1.13e9,
            seconds: 11.2,
        };
        assert_eq!(expected(&c, false), "about 12,000 unknowns · 1.1 GB · 12 s");
        assert_eq!(expected(&c, true), "11,873 unknowns · 1.1 GB · 12 s");
    }
}
