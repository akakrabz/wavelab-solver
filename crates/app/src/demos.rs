//! Demos: ready scenes with a few words on what to see, why it is so, and what to try.
//!
//! Each is a file demos/TAB/NAME.txt with a picture docs/img/demos/TAB-NAME.png; `build.rs` puts both into the program.
//! What the lessons of [`crate::lessons`] need too is here: files, names, windows, and the lines over a tab.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align, ColorImage, CornerRadius, Id, Rect, RichText, ScrollArea, Sense, Stroke,
    TextStyle, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo,
};

use crate::app::Wish;
use crate::commands::TABLE;

/// One file, as `build.rs` found it.
#[derive(Clone)]
pub struct File {
    pub folder: &'static str,
    pub name: &'static str,
    pub text: &'static str,
    pub picture: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/demos.rs"));

/// Folders in demos/ and the tabs they belong to, in the app's order.
pub const FOLDERS: [(&str, &str); 7] = [
    ("smith", "smith"),
    ("waves", "media"),
    ("line", "line"),
    ("antennas", "antenna"),
    ("field", "field"),
    ("ultrasound", "ultrasound"),
    ("acoustics", "acoustics"),
];

/// Words after `demo` that are no names.
pub const WORDS: [&str; 4] = ["next", "back", "random", "end"];

#[derive(Debug, PartialEq)]
pub struct Demo {
    pub name: &'static str,
    /// Place of its tab in the app.
    pub tab: usize,
    pub title: &'static str,
    /// What is on the screen.
    pub see: &'static str,
    /// The physics behind it.
    pub why: &'static str,
    /// What to change, and what happens then.
    pub change: &'static str,
    /// Its commands, header included.
    pub text: &'static str,
    /// A small PNG.
    picture: Option<&'static [u8]>,
}

/// The demos that can be read, by tab and name, and what is wrong with the others.
static ALL: LazyLock<(Vec<Demo>, Vec<String>)> = LazyLock::new(|| {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for file in files("DEMOS", FILES).iter() {
        match parse(file) {
            Ok(demo) => good.push(demo),
            Err(e) => bad.push(e),
        }
    }
    good.sort_by_key(|d| (d.tab, d.name));
    (good, bad)
});

pub fn all() -> &'static [Demo] {
    &ALL.0
}

/// One sentence for each file that is no demo.
pub fn faults() -> &'static [String] {
    &ALL.1
}

/// What Tab offers after `demo`.
pub fn words() -> Vec<String> {
    let names = all().iter().map(|d| d.name);
    let tabs = FOLDERS.iter().map(|f| f.0);
    let words = WORDS.into_iter().chain(tabs).chain(names);
    words.map(str::to_owned).collect()
}

/// The files in the program.
///
/// A debug build takes those of the folder that the variable `name` gives, so that who writes them needs no compiler.
pub fn files(name: &str, built_in: &'static [File]) -> Cow<'static, [File]> {
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os(name) {
        return Cow::Owned(read_files(folder.as_ref()));
    }
    #[cfg(not(debug_assertions))]
    let _ = name;
    Cow::Borrowed(built_in)
}

#[cfg(debug_assertions)]
fn read_files(root: &std::path::Path) -> Vec<File> {
    let inside = |folder: &std::path::Path| {
        let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
        all.map(|e| e.path()).collect::<Vec<_>>()
    };
    let word = |s: Option<&std::ffi::OsStr>| -> &'static str {
        s.unwrap_or_default().to_string_lossy().into_owned().leak()
    };
    let texts = inside(root).into_iter().flat_map(|folder| inside(&folder));
    let texts = texts.filter(|f| f.extension().is_some_and(|e| e == "txt"));
    let file = |f: std::path::PathBuf| File {
        folder: word(f.parent().and_then(|p| p.file_name())),
        name: word(f.file_stem()),
        text: std::fs::read_to_string(&f).unwrap_or_default().leak(),
        picture: None,
    };
    texts.map(file).collect()
}

/// The rest of line `number`, which has to begin with `start`. `place`: the file's name for a complaint.
pub fn header<'a>(
    place: &str,
    text: &'a str,
    number: usize,
    start: &str,
) -> Result<&'a str, String> {
    let line = text.lines().nth(number - 1).unwrap_or("");
    let rest = line.strip_prefix(start).map(str::trim);
    rest.filter(|r| !r.is_empty()).ok_or_else(|| {
        format!("{place}, line {number}: it must be `{start}` and a text; got `{line}`")
    })
}

fn parse(file: &File) -> Result<Demo, String> {
    let File { folder, name, .. } = file;
    let place = format!("demos/{folder}/{name}.txt");
    let tab = FOLDERS.iter().position(|(f, _)| f == folder);
    let tab = tab.ok_or_else(|| {
        let names = FOLDERS.map(|f| f.0).join(", ");
        format!("{place}: there is no tab {folder}. Folders: {names}")
    })?;
    let line = |number, start| header(&place, file.text, number, start);
    Ok(Demo {
        name: file.name,
        tab,
        title: line(1, "# ")?,
        see: line(2, "# See: ")?,
        why: line(3, "# Why: ")?,
        change: line(4, "# Try: ")?,
        text: file.text,
        picture: file.picture,
    })
}

/// The tab whose demos `word` asks for: its folder's name or its own.
pub fn folder(word: &str) -> Option<usize> {
    let word = word.to_lowercase();
    FOLDERS.iter().position(|(f, t)| *f == word || *t == word)
}

/// The demo with this name, the start of one, or a part of its title.
pub fn find(word: &str) -> Result<usize, String> {
    let key = |d: &Demo| Key {
        // `smith/stub` and `smith-stub`, as files and pictures are called
        exact: ["/", "-"].map(|sign| format!("{}{sign}{}", FOLDERS[d.tab].0, d.name)),
        name: d.name.to_owned(),
        title: d.title,
    };
    find_in("demo", &all().iter().map(key).collect::<Vec<_>>(), word)
}

/// What a demo or a lesson is found by.
pub struct Key {
    /// Other names for it.
    pub exact: [String; 2],
    pub name: String,
    pub title: &'static str,
}

/// The place of the one that `word` means. `what`: the command that lists them.
pub fn find_in(what: &str, all: &[Key], word: &str) -> Result<usize, String> {
    let word = word.trim().to_lowercase();
    let exact = |k: &Key| k.name == word || k.exact.contains(&word);
    if let Some(i) = all.iter().position(exact) {
        return Ok(i);
    }
    let hits = |fits: &dyn Fn(&Key) -> bool| -> Vec<usize> {
        (0..all.len()).filter(|i| fits(&all[*i])).collect()
    };
    let mut found = hits(&|k| k.name.starts_with(&word));
    if found.is_empty() {
        found = hits(&|k| k.name.contains(&word) || k.title.to_lowercase().contains(&word));
    }
    match found.as_slice() {
        _ if word.is_empty() => {}
        [one] => return Ok(*one),
        [] => {}
        some => {
            let names: Vec<_> = some.iter().take(6).map(|i| all[*i].name.as_str()).collect();
            let more = if some.len() > names.len() { " …" } else { "" };
            return Err(format!(
                "Several {what}s fit `{word}`: {}{more}",
                names.join(", ")
            ));
        }
    }
    Err(format!("There is no {what} `{word}`. `{what}` lists them."))
}

/// All of them, or those of one tab. `titles`: of the tabs, `now`: on show.
pub fn list(only: Option<usize>, titles: &[&str], now: Option<usize>) -> String {
    let width = all().iter().map(|d| d.name.chars().count()).max();
    let width = width.unwrap_or(0);
    let mut text = Vec::new();
    for (tab, title) in titles.iter().enumerate() {
        let here = all().iter().enumerate().filter(|(_, d)| d.tab == tab);
        let rows: Vec<String> = here
            .map(|(i, d)| {
                let mark = if Some(i) == now { "*" } else { " " };
                format!("{mark} {:<width$}  {}", d.name, d.title)
            })
            .collect();
        if only.is_some_and(|t| t != tab) || rows.is_empty() && only.is_none() {
            continue;
        }
        text.push((*title).to_owned());
        text.extend(rows);
        if text.last().is_some_and(|t| t == title) {
            text.push("  no demos yet".to_owned());
        }
    }
    if text.is_empty() {
        text.push("There are no demos in this program.".to_owned());
    }
    text.join("\n")
}

/// The window with all demos, and the pane with the words of the one on show.
#[derive(Default)]
pub struct Shelf {
    /// The window is there.
    pub open: bool,
    /// Frames in which its search line has asked for the keyboard.
    asked: u8,
    search: String,
    /// Only the demos of this tab.
    only: Option<usize>,
    now: Option<usize>,
    /// The pane was closed; the demo stays.
    hidden: bool,
    /// Pictures on the graphics card; `None`: there is none, or it cannot be read.
    pictures: HashMap<usize, Option<TextureHandle>>,
}

/// Least width of a card, and the gaps between cards.
const CARD: f32 = 190.0;
const GAP: f32 = 12.0;
/// Width through height of a small picture.
const SHAPE: f32 = 1.5;

impl Shelf {
    /// The demo on show, or none any more.
    pub fn show(&mut self, demo: Option<usize>) {
        self.now = demo;
        self.hidden = false;
        self.open &= demo.is_none();
    }

    pub fn now(&self) -> Option<usize> {
        self.now
    }

    /// The demo on show, for the console.
    pub fn words(&self) -> Option<String> {
        let demo = &all()[self.now?];
        let texts = texts(demo).map(|(head, text)| format!("\n  {head}  {text}"));
        Some(format!("{}{}", demo.title, texts.concat()))
    }

    /// The window. `titles`: of the tabs.
    pub fn window(&mut self, ui: &Ui, id: Id, titles: &[&str], wishes: &mut Vec<Wish>) {
        if !self.open {
            self.asked = 0;
            self.pictures.clear();
            return;
        }
        self.open = window(ui, "Demos", id, vec2(840.0, 670.0), |ui| {
            self.grid(ui, titles, wishes);
        });
    }

    fn grid(&mut self, ui: &mut Ui, titles: &[&str], wishes: &mut Vec<Wish>) {
        let word = self.search.trim().to_lowercase();
        let found: Vec<usize> = (0..all().len())
            .filter(|i| fits(&all()[*i], titles[all()[*i].tab], &word))
            .collect();
        let count = |tab: usize| found.iter().filter(|i| all()[**i].tab == tab).count();
        let mut chosen = None;
        ui.horizontal(|ui| {
            let hint = format!("Search {} demos", all().len());
            let line = egui::TextEdit::singleline(&mut self.search)
                .hint_text(hint)
                .desired_width(240.0);
            let line = ui.add(line);
            // the button that opened the window takes it back at first
            if self.asked < 3 {
                self.asked += 1;
                line.request_focus();
                ui.ctx().request_repaint();
            }
            // the first one, as the grid shows them
            if line.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !word.is_empty()
            {
                chosen = found.first().copied();
            }
            if !word.is_empty() {
                let text = match found.len() {
                    0 => "none fits".to_owned(),
                    1 => "1 fits".to_owned(),
                    n => format!("{n} fit"),
                };
                ui.weak(text);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.only, None, "All");
            for (tab, title) in titles.iter().enumerate().filter(|(t, _)| count(*t) > 0) {
                ui.selectable_value(&mut self.only, Some(tab), *title);
            }
        });
        // a tab in which nothing fits has no button to leave it
        let only = self.only.filter(|tab| count(*tab) > 0);
        ui.separator();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            // the scroll bar floats over the right end
            let width = ui.available_width() - 10.0;
            let columns = ((width + GAP) / (CARD + GAP)).floor().max(1.0);
            let card = (width - GAP * (columns - 1.0)) / columns;
            for (tab, title) in titles.iter().enumerate() {
                let here: Vec<usize> = found
                    .iter()
                    .copied()
                    .filter(|i| all()[*i].tab == tab)
                    .collect();
                if here.is_empty() || only.is_some_and(|t| t != tab) {
                    continue;
                }
                ui.strong(format!("{title} ({})", here.len()));
                for row in here.chunks(columns as usize) {
                    let lines = |i: &usize| heading(ui, &all()[*i], card, false).rows.len();
                    let lines = row.iter().map(lines).max().unwrap_or(1);
                    ui.horizontal_top(|ui| {
                        for i in row {
                            if self.card(ui, *i, card, lines) {
                                chosen = Some(*i);
                            }
                        }
                    });
                }
                ui.add_space(4.0);
            }
            if all().is_empty() {
                ui.weak("There are no demos in this program.");
            }
        });
        if let Some(i) = chosen {
            wishes.push(Wish::Line(format!("demo {}", all()[i].name)));
        }
    }

    /// Picture and title of one demo, with room for so many lines; was it clicked?
    fn card(&mut self, ui: &mut Ui, i: usize, width: f32, lines: usize) -> bool {
        let demo = &all()[i];
        let words = ui.text_style_height(&TextStyle::Body) * lines as f32 + 6.0;
        let picture = width / SHAPE;
        let (rect, card) = ui.allocate_exact_size(vec2(width, picture + words), Sense::click());
        card.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, demo.title));
        if !ui.is_rect_visible(rect) {
            return card.clicked();
        }
        let frame = Rect::from_min_size(rect.min, vec2(width, picture));
        let look = ui.visuals();
        let round = CornerRadius::same(4);
        let (ink, ground) = (look.text_color(), look.extreme_bg_color);
        let edge = if card.hovered() || card.has_focus() {
            Stroke::new(2.0, look.selection.stroke.color)
        } else if self.now == Some(i) {
            Stroke::new(2.0, look.selection.bg_fill)
        } else {
            look.widgets.noninteractive.bg_stroke
        };
        ui.painter().rect_filled(frame, round, ground);
        match self.picture(ui, i) {
            Some(small) => {
                let size = small.size_vec2();
                let size = size * (frame.width() / size.x).min(frame.height() / size.y);
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                egui::Image::new((small.id(), size))
                    .corner_radius(round)
                    .uv(whole)
                    .paint_at(ui, Rect::from_center_size(frame.center(), size));
                let text = heading(ui, demo, width, false);
                let at = frame.left_bottom() + vec2(0.0, 4.0);
                ui.painter().galley(at, text, ink);
            }
            None => {
                let text = heading(ui, demo, width - 24.0, true);
                let at = frame.center() - vec2(0.0, text.size().y / 2.0);
                ui.painter().galley(at, text, ink);
            }
        }
        ui.painter()
            .rect_stroke(frame, round, edge, egui::StrokeKind::Inside);
        let card = card.on_hover_ui(|ui| {
            ui.set_max_width(460.0);
            for (head, text) in texts(demo) {
                paragraph(ui, head, text, None);
            }
        });
        card.clicked()
    }

    fn picture(&mut self, ui: &Ui, i: usize) -> Option<TextureHandle> {
        let load = || {
            let image = decode(all()[i].picture?)?;
            let name = format!("demo {}", all()[i].name);
            Some(ui.ctx().load_texture(name, image, TextureOptions::LINEAR))
        };
        self.pictures.entry(i).or_insert_with(load).clone()
    }

    /// The words of the demo on show, over the tab that is `open`.
    pub fn pane(&mut self, ui: &mut Ui, open: &str, wishes: &mut Vec<Wish>) {
        let Some(i) = self.now.filter(|_| !self.hidden) else {
            return;
        };
        let demo = &all()[i];
        let mut run = Vec::new();
        pane(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                button(ui, wishes, "Back", "The demo before this one", "demo back");
                button(ui, wishes, "Next", "The demo after this one", "demo next");
                ui.strong(demo.title);
                ui.weak(format!("{} of {}", i + 1, all().len()));
                if ui.button("All demos").clicked() {
                    self.open = true;
                }
                let tip = "Bring back what was open before the demos";
                button(ui, wishes, "End demos", tip, "demo end");
                let tip = "Close these lines; the demo stays";
                if ui.button("Hide").on_hover_text(tip).clicked() {
                    self.hidden = true;
                }
            });
            scrolled(ui, ("demo", i), |ui| columns(ui, demo, &mut run));
        });
        go_first(FOLDERS[demo.tab].1, open, &run, wishes);
        wishes.append(&mut run);
    }
}

/// A window over the app that is as large as fits; false once it is closed.
pub fn window(ui: &Ui, name: &str, id: Id, size: Vec2, add: impl FnOnce(&mut Ui)) -> bool {
    let room = ui.max_rect().size() - vec2(60.0, 90.0);
    let mut open = true;
    egui::Window::new(name)
        .id(id)
        .open(&mut open)
        .default_pos(ui.max_rect().left_top() + vec2(20.0, 40.0))
        .default_size(size.min(room))
        .min_size([260.0, 220.0])
        .collapsible(false)
        .show(ui.ctx(), add);
    open
}

/// The lines over the tab, at the top, so that Next stays under the mouse however long the texts are.
pub fn pane(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> Rect {
    let pane = egui::Panel::top("scene pane").show(ui, |ui| {
        ui.add_space(2.0);
        add(ui);
        ui.add_space(2.0);
    });
    pane.response.rect
}

/// Texts of the pane. They scroll if it would take more than a quarter of the window.
///
/// `id`: other texts begin at their first line again.
pub fn scrolled(ui: &mut Ui, id: impl egui::AsIdSalt, texts: impl FnOnce(&mut Ui)) {
    let rows = 2.0 * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y);
    let most = 0.25 * ui.ctx().content_rect().height() - rows;
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(most)
        .auto_shrink([false, true])
        .show(ui, texts);
}

/// A button that runs a line in the console.
pub fn button(ui: &mut Ui, wishes: &mut Vec<Wish>, text: &str, tip: &str, line: &str) {
    if ui.button(text).on_hover_text(tip).clicked() {
        wishes.push(Wish::Line(line.to_owned()));
    }
}

/// Short names of settings mean the open tab: go to `tab` before the lines of `run`, unless it is `open`.
pub fn go_first(tab: &str, open: &str, run: &[Wish], wishes: &mut Vec<Wish>) {
    if !run.is_empty() && open != tab {
        wishes.push(Wish::Line(format!("tab {tab}")));
    }
}

/// What to see, why, and what to try, side by side.
fn columns(ui: &mut Ui, demo: &Demo, run: &mut Vec<Wish>) {
    let room = ui.available_width() - 10.0;
    let gap = ui.spacing().item_spacing.x;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        // as their usual lengths are
        for ((head, text), share) in texts(demo).into_iter().zip([0.30, 0.46, 0.24]) {
            ui.vertical(|ui| {
                ui.set_width(((room - 36.0) * share).min(READ));
                ui.spacing_mut().item_spacing.x = gap;
                paragraph(ui, head, text, Some(&mut *run));
            });
        }
    });
}

/// The title in two lines at most.
fn heading(ui: &Ui, demo: &Demo, width: f32, center: bool) -> Arc<egui::Galley> {
    let font = TextStyle::Body.resolve(ui.style());
    let ink = ui.visuals().text_color();
    let mut job = LayoutJob::simple(demo.title.into(), font, ink, width);
    job.wrap.max_rows = 2;
    job.halign = if center { Align::Center } else { Align::Min };
    ui.fonts_mut(|f| f.layout_job(job))
}

fn texts(demo: &Demo) -> [(&'static str, &'static str); 3] {
    [("See", demo.see), ("Why", demo.why), ("Try", demo.change)]
}

/// Width of a text that is read with ease, about 110 letters.
pub const READ: f32 = 680.0;

/// A text after a word that says what it is about; `run` takes the commands in it that are clicked.
pub fn paragraph(ui: &mut Ui, head: &str, text: &str, mut run: Option<&mut Vec<Wish>>) {
    ui.horizontal_wrapped(|ui| {
        if !head.is_empty() {
            ui.strong(head);
        }
        ui.spacing_mut().item_spacing.x = 0.0;
        for (code, part) in parts(text) {
            let command = code && command(part);
            match run.as_deref_mut().filter(|_| command) {
                Some(run) => {
                    let link = ui.link(RichText::new(part).monospace());
                    if link.on_hover_text("Click to run this command").clicked() {
                        run.push(Wish::Line(part.to_owned()));
                    }
                }
                None if code => {
                    ui.monospace(part);
                }
                None => {
                    ui.label(part);
                }
            }
        }
    });
}

/// The pieces of a text, and whether they stood between backticks.
pub fn parts(text: &str) -> impl Iterator<Item = (bool, &str)> {
    let pieces = text.split('`').enumerate();
    let pieces = pieces.map(|(i, part)| (i % 2 == 1, part));
    pieces.filter(|(_, part)| !part.is_empty())
}

/// Is this a line for the console?
pub fn command(text: &str) -> bool {
    let words = console::words::split(text).unwrap_or_default();
    words.first().is_some_and(|w| TABLE.find(w).is_ok())
}

/// Every word that is searched for is somewhere in the demo's texts.
fn fits(demo: &Demo, tab: &str, search: &str) -> bool {
    let text = [demo.name, demo.title, demo.see, demo.why, demo.change, tab].join(" ");
    let text = text.to_lowercase();
    search.split_whitespace().all(|word| text.contains(word))
}

/// Pixels of a picture that `build.rs` has made.
fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes));
    png.set_transformations(png::Transformations::normalize_to_color8());
    let mut png = png.read_info().ok()?;
    let mut rgb = vec![0; png.output_buffer_size()?];
    let info = png.next_frame(&mut rgb).ok()?;
    let size = [info.width as usize, info.height as usize];
    let rgb = rgb.get(..info.buffer_size())?;
    (info.color_type == png::ColorType::Rgb && rgb.len() == 3 * size[0] * size[1])
        .then(|| ColorImage::from_rgb(size, rgb))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::WavelabApp;

    /// These need a file of the user's, or have no place in a demo or a lesson.
    pub const APART: [&str; 21] = [
        "load",
        "save",
        "restore",
        "sessions",
        "picture",
        "demo",
        "lesson",
        "import",
        "export",
        "benchmark",
        "run",
        "record",
        "stop",
        "log",
        "folder",
        "files",
        "console",
        "history",
        "clear",
        "help",
        "quit",
    ];

    fn file(folder: &'static str, name: &'static str, text: &'static str) -> File {
        File {
            folder,
            name,
            text,
            picture: None,
        }
    }

    /// Is it a comment, or a command that needs nothing of the user's?
    pub fn sound(line: &str) -> Result<(), String> {
        let words = console::words::split(line).unwrap_or_default();
        let Some(word) = words.first() else {
            return Ok(());
        };
        let name = TABLE.find(word)?.name;
        match APART.contains(&name) {
            true => Err(format!("there is no `{name}` in a demo or a lesson")),
            false => Ok(()),
        }
    }

    #[test]
    fn folders_are_the_tabs() {
        let names: Vec<_> = WavelabApp::blank()
            .tabs()
            .iter()
            .map(|m| m.name())
            .collect();
        assert_eq!(names, FOLDERS.map(|f| f.1));
    }

    #[test]
    fn a_broken_file_says_where() {
        let good = "# A title\n# See: this\n# Why: so\n# Try: that\nnew\n";
        let demo = parse(&file("waves", "a", good)).unwrap();
        assert_eq!(
            (demo.tab, demo.title, demo.see, demo.why, demo.change),
            (1, "A title", "this", "so", "that")
        );
        for (folder, text, want) in [
            ("wave", good, "demos/wave/a.txt: there is no tab wave"),
            ("line", "", "demos/line/a.txt, line 1: it must be `# `"),
            (
                "line",
                "# A\nnew\n",
                "line 2: it must be `# See: ` and a text; got `new`",
            ),
            (
                "line",
                "# A\n# See: x\n# Try: y\n",
                "line 3: it must be `# Why: ` and a text; got `# Try: y`",
            ),
            (
                "line",
                "# A\n# See: x\n# Why: y\n# Try:\n",
                "line 4: it must be `# Try: `",
            ),
            ("line", "# A\n# See:   \n# Why: y\n# Try: x\n", "line 2"),
        ] {
            let said = parse(&file(folder, "a", text)).unwrap_err();
            assert!(said.contains(want), "{said}");
        }
    }

    /// Header, name, commands and picture of every file.
    #[test]
    fn every_file_is_sound() {
        let mut wrong = faults().to_vec();
        let mut names = std::collections::HashMap::new();
        let mut bytes = 0;
        for d in all() {
            let here = format!("demos/{}/{}.txt", FOLDERS[d.tab].0, d.name);
            if let Some(other) = names.insert(d.name, here.clone()) {
                wrong.push(format!("{here}: {other} has the same name"));
            }
            if WORDS.contains(&d.name) || folder(d.name).is_some() {
                wrong.push(format!("{here}: `demo {}` means something else", d.name));
            }
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if !d.name.chars().all(plain) {
                wrong.push(format!("{here}: a name has a to z, 0 to 9 and - only"));
            }
            if d.title.split_whitespace().count() > 7 {
                wrong.push(format!("{here}: the title has more than 7 words"));
            }
            let words = d.why.split_whitespace().count();
            if !(40..=110).contains(&words) {
                wrong.push(format!("{here}: Why has {words} words, not 40 to 110"));
            }
            for text in [d.see, d.why, d.change] {
                if text.matches('`').count() % 2 == 1 {
                    wrong.push(format!("{here}: a backtick is left over in: {text}"));
                }
            }
            let others = tried(d).into_iter().filter_map(|l| l.strip_prefix("demo "));
            let missing = others.filter_map(|name| find(name).err());
            wrong.extend(missing.map(|e| format!("{here}: {e}")));
            for (i, line) in d.text.lines().enumerate() {
                if let Err(e) = sound(line) {
                    wrong.push(format!("{here}, line {}: {e}", i + 1));
                }
            }
            if let Some(picture) = d.picture {
                bytes += picture.len();
                if decode(picture).is_none() {
                    wrong.push(format!("{here}: its picture cannot be read"));
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
        println!("{} demos, small pictures: {bytes} bytes", all().len());
        assert!(bytes <= 25_000 * all().len(), "{bytes} bytes of pictures");
    }

    #[test]
    fn names_and_titles_are_found() {
        let key = |folder: &str, name: &str, title| Key {
            exact: ["/", "-"].map(|sign| format!("{folder}{sign}{name}")),
            name: name.to_owned(),
            title,
        };
        let demos = [
            key("smith", "stub", "One stub"),
            key("smith", "stub-double", "The blind spot"),
            key("line", "ringing", "Why an edge rings"),
        ];
        let find = |word| find_in("demo", &demos, word);
        for (word, want) in [
            ("stub", 0),
            ("STUB-D", 1),
            ("smith/stub", 0),
            ("smith-stub-double", 1),
            ("blind", 1),
            ("edge rings", 2),
            ("r", 2),
        ] {
            assert_eq!(find(word), Ok(want), "{word}");
        }
        let many = find("st").unwrap_err();
        assert!(many.contains("stub, stub-double"), "{many}");
        for word in ["", "zebra", "line/stub"] {
            assert!(find(word).unwrap_err().contains("no demo"));
        }
        assert_eq!((folder("Waves"), folder("media")), (Some(1), Some(1)));
        assert!(find_in("demo", &[], "a").is_err());
    }

    #[test]
    fn pieces_of_a_text() {
        let all: Vec<_> = parts("`set z0 75`: less, `demo` or `x.y`").collect();
        let want = [
            (true, "set z0 75"),
            (false, ": less, "),
            (true, "demo"),
            (false, " or "),
            (true, "x.y"),
        ];
        assert_eq!(all, want);
        assert!(command("set z0 75") && !command("x.y") && !command("5 cm"));
    }

    /// The commands between backticks in a demo's texts.
    pub fn tried(demo: &Demo) -> Vec<&'static str> {
        let all = [demo.see, demo.why, demo.change]
            .into_iter()
            .flat_map(parts);
        all.filter(|(code, part)| *code && command(part))
            .map(|p| p.1)
            .collect()
    }
}
