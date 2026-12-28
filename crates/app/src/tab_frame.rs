//! Bars and side panels every tab shares.

use egui::{
    CentralPanel, CollapsingHeader, Frame, Id, Panel, Rect, RichText, ScrollArea, Ui, UiBuilder,
};
use lab_ui::knobs::Slider;
use lab_ui::render::{backdrop, RenderStyle};
use lab_ui::settings::{Fields, Flag, OneOf, Or, Table};
use lab_ui::{Clock, Palette};

use crate::module::{Caption, Module};

/// Least width of a window with both panels: 300 points are left between them.
const BOTH: f32 = 880.0;

/// Panel switches, status and example of one tab.
pub struct TabFrame {
    /// Prefix of the panel ids.
    id: &'static str,
    /// Opened or closed by hand; `None`: as suits the window.
    controls: Option<bool>,
    readout: Option<bool>,
    /// About the loaded example.
    pub about: &'static str,
    caption: Caption,
}

impl TabFrame {
    pub fn new(id: &'static str) -> Self {
        Self {
            id,
            controls: None,
            readout: None,
            about: "",
            caption: Caption::default(),
        }
    }

    /// Which panels are open, and the example the text is about.
    ///
    /// `examples`: title and text of each.
    pub fn settings(&self, s: &mut Fields, examples: &[(&'static str, &'static str)]) -> Self {
        let list: Vec<_> = examples
            .iter()
            .map(|(title, about)| (*about, *title))
            .collect();
        let words: Vec<&str> = list.iter().map(|e| e.1).chain(["none"]).collect();
        let about = Some(self.about).filter(|a| list.iter().any(|e| e.0 == *a));
        let about = s.get("started_from", about, Or("none", OneOf(&list)));
        s.passing("started_from", &words);
        self.panels(s, about.unwrap_or(""))
    }

    /// Which panels are open.
    pub fn panels(&self, s: &mut Fields, about: &'static str) -> Self {
        Self {
            id: self.id,
            controls: s.get("controls_panel", self.controls, Or("auto", Flag)),
            readout: s.get("readout_panel", self.readout, Or("auto", Flag)),
            about,
            caption: Caption::default(),
        }
    }

    /// What to say about the example, for a tab like `M` with the settings `now`.
    ///
    /// `view` as for [`Caption::text`].
    pub fn caption<M: Module + Default>(
        &mut self,
        now: Table,
        examples: &[(&str, &str)],
        view: &[&str],
    ) -> String {
        self.caption.text::<M>(now, self.about, examples, view)
    }

    fn id(&self, part: &str) -> Id {
        Id::unique((self.id, part))
    }

    /// Which panels an `auto` window of this width has open.
    ///
    /// One opens where there is plenty of room and closes where the view
    /// would get too narrow; between the two it stays as it is.
    fn fit(&self, ui: &Ui) {
        let width = self.width(ui);
        let both = (width >= 1000.0, width < BOTH);
        let one = match self.readout {
            Some(true) => both,
            _ => (width >= 720.0, width < 600.0),
        };
        for (part, (opens, closes)) in [("left", one), ("right", both)] {
            let key = self.id(part).with("fits");
            ui.data_mut(|d| {
                let open = d.get_temp_mut_or_insert_with(key, || opens);
                *open = opens || *open && !closes;
            });
        }
    }

    /// Width of the window when the bar was drawn.
    fn width(&self, ui: &Ui) -> f32 {
        let own = ui.data(|d| d.get_temp(self.id("width")));
        own.unwrap_or_else(|| ui.available_width())
    }

    fn open(&self, ui: &Ui, part: &str, chosen: Option<bool>) -> bool {
        let key = self.id(part).with("fits");
        chosen.unwrap_or_else(|| ui.data(|d| d.get_temp(key)).unwrap_or(true))
    }

    fn controls_open(&self, ui: &Ui) -> bool {
        self.open(ui, "left", self.controls)
    }

    fn readout_open(&self, ui: &Ui) -> bool {
        self.open(ui, "right", self.readout)
    }

    /// Tool bar under the tabs, the examples first; the example picked, if any.
    ///
    /// `rule`: draw a separator before that example. Call first: it fits the panels.
    pub fn bar(
        &mut self,
        ui: &mut Ui,
        examples: &[(&str, &str)],
        rule: Option<usize>,
        add: impl FnOnce(&mut Self, &mut Ui),
    ) -> Option<usize> {
        let width = ui.available_width();
        ui.data_mut(|d| d.insert_temp(self.id("width"), width));
        self.fit(ui);
        let panel = Panel::top(self.id("bar"));
        let fill = |ui: &mut Ui| {
            let pick = menu(ui, examples, rule);
            add(self, ui);
            pick
        };
        if bare(ui) {
            // out of sight, but it answers
            let nowhere = Rect::from_min_size(ui.max_rect().min, egui::vec2(4000.0, 20.0));
            let mut ui = ui.new_child(UiBuilder::new().max_rect(nowhere).invisible());
            return fill(&mut ui);
        }
        panel.show(ui, |ui| ui.horizontal_wrapped(fill).inner).inner
    }

    /// Buttons that open the side panels.
    ///
    /// Where there is room for one only, the other goes back to `auto`.
    pub fn toggles(&mut self, ui: &mut Ui) {
        let narrow = self.width(ui) < BOTH;
        let mut on = self.controls_open(ui);
        if ui.toggle_value(&mut on, "Controls").changed() {
            self.controls = Some(on);
            if on && narrow {
                self.readout = None;
            }
        }
        let mut on = self.readout_open(ui);
        if ui.toggle_value(&mut on, "Readout").changed() {
            self.readout = Some(on);
            if on && narrow {
                self.controls = None;
            }
        }
        self.fit(ui);
    }

    /// Two status lines at the bottom.
    pub fn status(&self, ui: &mut Ui, what: &str, how: &str) {
        if bare(ui) {
            return;
        }
        Panel::bottom(self.id("status")).show(ui, |ui| {
            ui.label(RichText::new(what).small());
            ui.label(RichText::new(how).weak().small());
        });
    }

    /// Left panel, `size` and least width.
    pub fn controls(&self, ui: &mut Ui, size: f32, least: f32, add: impl FnOnce(&mut Ui)) {
        if self.controls_open(ui) && !bare(ui) {
            side(ui, Panel::left(self.id("left")), size, least, add);
        }
    }

    /// Right panel, `size` and least width.
    pub fn readout(&self, ui: &mut Ui, size: f32, least: f32, add: impl FnOnce(&mut Ui)) {
        if self.readout_open(ui) && !bare(ui) {
            side(ui, Panel::right(self.id("right")), size, least, add);
        }
    }
}

/// Only the central view is wanted.
fn bare(ui: &Ui) -> bool {
    RenderStyle::of(ui.ctx()).bare
}

/// The view between the panels, with a margin.
pub fn central(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let frame = Frame::central_panel(ui.style());
    page(ui, frame, add);
}

/// The view between the panels.
///
/// Its page follows the render style.
pub fn page(ui: &mut Ui, frame: Frame, add: impl FnOnce(&mut Ui)) {
    let pal = Palette::of(ui);
    // pictures bring their own margins
    let frame = if pal.look.bare {
        frame.inner_margin(0.0)
    } else {
        frame
    };
    if !pal.look.restyled() {
        CentralPanel::default().frame(frame).show(ui, add);
        return;
    }
    let page = ui.available_rect_before_wrap();
    backdrop(ui.painter(), page, &pal, [pal.bg; 2]);
    CentralPanel::default()
        .frame(frame.fill(egui::Color32::TRANSPARENT))
        .show(ui, |ui| {
            if ui.visuals().dark_mode != pal.dark {
                *ui.visuals_mut() = lab_ui::theme::visuals(pal.dark);
            }
            ui.visuals_mut().override_text_color = Some(pal.ink);
            ui.visuals_mut().weak_text_color = Some(pal.weak);
            add(ui);
        });
}

fn side(ui: &mut Ui, panel: Panel, size: f32, least: f32, add: impl FnOnce(&mut Ui)) {
    panel
        .resizable(true)
        .default_size(size)
        .min_size(least)
        .show(ui, |ui| {
            // keep the chosen width: a panel that hugs its text
            // moves the view whenever a number changes
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.add_space(4.0);
                add(ui);
            });
        });
}

/// Examples menu; the index picked, if any.
fn menu(ui: &mut Ui, examples: &[(&str, &str)], rule: Option<usize>) -> Option<usize> {
    let mut pick = None;
    ui.menu_button("Examples", |ui| {
        for (i, (title, about)) in examples.iter().enumerate() {
            if rule == Some(i) {
                ui.separator();
            }
            if ui.button(*title).on_hover_text(*about).clicked() {
                pick = Some(i);
                ui.close();
            }
        }
    });
    ui.separator();
    pick
}

/// Play or pause, and speed.
pub fn play(ui: &mut Ui, clock: &mut Clock) {
    let label = if clock.playing { "Pause" } else { "Play" };
    if ui.button(label).clicked() {
        clock.playing = !clock.playing;
    }
    ui.add(
        Slider::new(&mut clock.speed, Clock::SPEED)
            .logarithmic(true)
            .show_value(false)
            .text("speed"),
    );
}

/// Section of a side panel, open.
pub fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) {
    CollapsingHeader::new(title)
        .default_open(true)
        .show(ui, add);
}
