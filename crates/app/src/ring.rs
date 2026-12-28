//! A ring round the control that has a given label, wherever it is now.
//!
//! egui names every control for screen readers and moves one into sight when they ask for it. The ring uses both, so
//! no panel has to know of it.

use egui::accesskit::{Action, ActionRequest, Node, Role, TreeId};
use egui::containers::collapsing_header::CollapsingState;
use egui::{
    Context, CornerRadius, Event, Id, IdMap, LayerId, Rect, Stroke, StrokeKind, WidgetRect,
    WidgetRects,
};

/// The settings that open the side panels of a tab.
pub const PANELS: [&str; 2] = ["readout_panel", "controls_panel"];

/// Frames in which a panel may still settle, and a group open.
const SETTLE: u8 = 12;

#[derive(Default)]
pub struct Ring {
    label: Option<&'static str>,
    /// Frames of the search left before the next group is opened; `None`: the search is over.
    patience: Option<u8>,
    /// Groups that were closed and opened in the search.
    opened: Vec<Id>,
    /// To move into sight in the next frame.
    far: Option<Id>,
    /// Side panels to open next, if it is in none of the groups.
    panels: std::slice::Iter<'static, &'static str>,
    /// Where the control was in the last frame.
    at: Option<Rect>,
}

struct Found {
    id: Id,
    layer: LayerId,
    /// The control with its label.
    rect: Rect,
    visible: bool,
}

impl Ring {
    /// Go round the control with this label from now on, or round none.
    ///
    /// Its panel scrolls to it, and its group opens if it is closed.
    pub fn seek(&mut self, ctx: &Context, label: Option<&'static str>) {
        *self = Self {
            label,
            patience: label.map(|_| SETTLE),
            panels: PANELS.iter(),
            ..Self::default()
        };
        // the names cost a little, so only while they are needed
        if label.is_some() {
            ctx.enable_accesskit();
            ctx.request_repaint();
        } else {
            ctx.disable_accesskit();
        }
    }

    /// Where it is; nothing if there is no such control in sight.
    #[cfg(test)]
    pub fn at(&self) -> Option<Rect> {
        self.at
    }

    /// Before the tab is drawn.
    pub fn before(&mut self, ctx: &Context) {
        let Some(far) = self.far.take() else { return };
        let ask = Event::AccessKitActionRequest(ActionRequest {
            action: Action::ScrollIntoView,
            target_tree: TreeId::ROOT,
            target_node: far.accesskit_id(),
            data: None,
        });
        ctx.input_mut(|i| i.events.push(ask));
    }

    /// After the tab is drawn. `apart`: where labels do not count.
    ///
    /// Returns the side panel to open if the control is in none that is open.
    pub fn draw(&mut self, ctx: &Context, apart: Rect) -> Option<&'static str> {
        self.at = None;
        let label = self.label?;
        let found = ctx.viewport(|v| match &v.this_pass.accesskit_state {
            Some(names) => look(&names.nodes, &v.this_pass.widgets, label, apart),
            None => Err(Vec::new()),
        });
        if let Ok(found) = &found {
            if found.visible {
                self.patience = None;
                self.at = Some(found.rect);
                let ink = Stroke::new(2.0, ctx.global_style().visuals.warn_fg_color);
                ctx.layer_painter(found.layer).rect_stroke(
                    found.rect.expand(4.0),
                    CornerRadius::same(5),
                    ink,
                    StrokeKind::Middle,
                );
                return None;
            }
        }
        let left = self.patience?;
        ctx.request_repaint();
        self.patience = left.checked_sub(1);
        match found {
            // it scrolls once more if the panel was not ready
            Ok(found) => self.far = Some(found.id),
            Err(closed) if self.patience.is_none() => return self.open_next(ctx, &closed),
            Err(_) => {}
        }
        None
    }

    /// The label is in none of the open groups: close the one opened last, and open another, or else a panel.
    fn open_next(&mut self, ctx: &Context, closed: &[Id]) -> Option<&'static str> {
        let turn = |id: Id, open: bool| {
            let mut group = CollapsingState::load_with_default_open(ctx, id, false);
            group.set_open(open);
            group.store(ctx);
        };
        if let Some(last) = self.opened.last() {
            turn(*last, false);
        }
        if let Some(next) = closed.iter().find(|id| !self.opened.contains(id)) {
            turn(*next, true);
            self.opened.push(*next);
            self.patience = Some(SETTLE);
            return None;
        }
        let panel = self.panels.next()?;
        self.patience = Some(SETTLE);
        Some(panel)
    }
}

/// The first control with this label, or the heading of a group if there is none, or else the groups that are closed.
fn look(
    names: &IdMap<Node>,
    widgets: &WidgetRects,
    label: &str,
    apart: Rect,
) -> Result<Found, Vec<Id>> {
    let (mut heading, mut closed) = (None, Vec::new());
    let mut layers: Vec<_> = widgets.layers().collect();
    // the panels come before the windows over them
    layers.sort_by_key(|(layer, _)| layer.order);
    for (layer, here) in layers {
        for (i, w) in here.iter().enumerate() {
            // one that is scrolled out of its panel is only behind the lines over the tab
            let seen = w.interact_rect.is_positive();
            let inside = seen && apart.contains_rect(w.interact_rect);
            let Some(node) = names.get(&w.id).filter(|_| !inside) else {
                continue;
            };
            if node.is_expanded() == Some(false) {
                closed.push(w.id);
            }
            // a plain text and a drop-down list have their words as the value
            let text = match node.role() {
                Role::Label | Role::ComboBox => node.value(),
                _ => node.label(),
            };
            if text.map(str::trim) != Some(label) {
                continue;
            }
            let of_label = |o: &&WidgetRect| {
                let names_it = |n: &Node| n.labelled_by().contains(&w.id.accesskit_id());
                names.get(&o.id).is_some_and(names_it)
            };
            // rail and box of a slider say what names them; a box beside a text does not
            let mut own = here.iter().filter(of_label).peekable();
            let alone = node.role() == Role::Label && own.peek().is_none();
            let beside = here.get(i + 1).filter(|next| alone && follows(w, next));
            let all = own.chain(beside);
            let found = Found {
                id: w.id,
                layer: *layer,
                rect: all.fold(w.rect, |all, o| all.union(o.rect)),
                visible: w.interact_rect.height() > 0.6 * w.rect.height(),
            };
            if node.role() != Role::DisclosureTriangle {
                return Ok(found);
            }
            // the button Solve is in the group Solve
            heading.get_or_insert(found);
        }
    }
    heading.ok_or(closed)
}

/// Is `next` in the same row, right after `label`?
fn follows(label: &WidgetRect, next: &WidgetRect) -> bool {
    let gap = next.rect.left() - label.rect.right();
    (0.0..60.0).contains(&gap) && next.rect.y_range().contains(label.rect.center().y)
}

#[cfg(test)]
mod tests {
    use egui::{vec2, CollapsingHeader, ComboBox, DragValue, ScrollArea, Ui};
    use lab_ui::knobs::Slider;

    use super::*;
    use crate::module::testing::Screen;

    /// A panel that is too long, with groups that are closed.
    struct Panel {
        screen: Screen,
        ring: Ring,
        places: Places,
    }

    /// What was drawn, and where.
    #[derive(Default)]
    struct Places {
        slider: Option<Rect>,
        list: Option<Rect>,
        /// The box in each group that is open.
        boxes: [Option<Rect>; 3],
    }

    fn draw(ui: &mut Ui, at: &mut Places) {
        let mut length = 2.0;
        let slider = Slider::new(&mut length, 0.0..=4.0).text("wavelengths");
        at.slider = Some(ui.add(slider).rect);
        let list = ComboBox::from_id_salt("list").selected_text("one");
        at.list = Some(list.show_ui(ui, |_| {}).response.rect);
        for (i, name) in ["first", "second", "third"].into_iter().enumerate() {
            ui.add_space(150.0);
            CollapsingHeader::new(name).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("in the {name}"));
                    at.boxes[i] = Some(ui.add(DragValue::new(&mut 3.0)).rect);
                });
                if i == 2 {
                    ui.button("third").clicked();
                }
            });
        }
    }

    impl Panel {
        fn new() -> Self {
            Self {
                screen: Screen::new(300.0, 340.0),
                ring: Ring::default(),
                places: Places::default(),
            }
        }

        fn seek(&mut self, label: Option<&'static str>) -> Option<Rect> {
            self.ring.seek(&self.screen.ctx, label);
            for _ in 0..80 {
                let (ring, places) = (&mut self.ring, &mut self.places);
                *places = Places::default();
                self.screen.frame(vec![], |ui| {
                    ring.before(ui.ctx());
                    let pane = ui.allocate_ui(vec2(300.0, 200.0), |ui| {
                        ui.label("apart");
                        ui.set_min_height(200.0);
                    });
                    let pane = pane.response.rect;
                    ScrollArea::vertical().show(ui, |ui| draw(ui, places));
                    ring.draw(ui.ctx(), pane);
                });
            }
            self.ring.at()
        }
    }

    #[test]
    fn it_opens_the_group_and_scrolls_to_the_control() {
        let mut panel = Panel::new();
        let at = panel.seek(Some("in the third")).expect("a ring");
        let [None, None, Some(there)] = panel.places.boxes else {
            panic!("groups without it stay open: {:?}", panel.places.boxes);
        };
        assert!(at.contains_rect(there), "{at}: {there}");
        let window = Rect::from_min_size(egui::Pos2::ZERO, panel.screen.size);
        assert!(at.left() < 40.0 && window.contains_rect(at), "{at}");
    }

    #[test]
    fn it_goes_round_the_whole_control() {
        let mut panel = Panel::new();
        let at = panel.seek(Some("wavelengths")).expect("a ring");
        let slider = panel.places.slider.unwrap();
        assert!(slider.expand(0.5).contains_rect(at), "{at}: {slider}");
        // rail, box and label
        assert!(at.width() > 0.95 * slider.width(), "{at}: {slider}");
        assert_eq!(panel.seek(Some("one")), panel.places.list);
    }

    /// Its place is then under the lines over the tab, where labels do not count.
    #[test]
    fn it_scrolls_back_to_a_control() {
        let mut panel = Panel::new();
        panel.seek(Some("first")).expect("a ring");
        assert!(panel.places.slider.unwrap().top() < 180.0);
        let at = panel.seek(Some("wavelengths")).expect("a ring");
        assert!(at.top() > 199.0, "{at}");
    }

    /// The button Solve is in the group Solve.
    #[test]
    fn a_control_goes_before_the_heading_of_a_group() {
        let mut panel = Panel::new();
        let heading = panel.seek(Some("third")).expect("the closed group");
        panel.seek(Some("in the third"));
        let button = panel.seek(Some("third")).expect("the button");
        let there = panel.places.boxes[2].unwrap();
        assert!(button.top() > there.top(), "{button} {there} {heading}");
    }

    #[test]
    fn without_such_a_control_nothing_happens() {
        let mut panel = Panel::new();
        for label in ["fourth", "apart", "in the"] {
            assert_eq!(panel.seek(Some(label)), None, "{label}");
            assert_eq!(panel.places.boxes, [None; 3]);
        }
        assert!(panel.seek(Some("second")).is_some());
        assert_eq!(panel.seek(None), None);
    }
}
