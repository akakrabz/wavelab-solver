//! Smith chart tab: chart plus panels.

use lab_ui::fmt;
use lab_ui::settings::{self, Fields, Table};
use rf_core::{quarter_wave, rotate, rotate_lossy, single_stub, StubKind, C64};
use smith_chart::{panels, Overlay, SmithState, Tool};

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{page, section, TabFrame};

const TITLE: &str = "Smith chart";
const NAME: &str = "smith";

pub struct SmithModule {
    state: SmithState,
    frame: TabFrame,
}

/// A ready-made scenario.
struct Example {
    title: &'static str,
    about: &'static str,
    load: fn(&mut SmithState),
}

const EXAMPLES: &[Example] = &[
    Example {
        title: "Load 100 + j50 Ω on a 50 Ω line",
        about: "One point: read z, Γ, SWR and the rim scales.",
        load: |s| {
            s.add_impedance("L", C64::new(100.0, 50.0));
        },
    },
    Example {
        title: "Input impedance 0.2 λ from a load",
        about: "25 − j50 Ω moved 0.2 λ toward the generator.",
        load: |s| {
            let i = s.add_impedance("L", C64::new(25.0, -50.0));
            let from = s.markers[i].gamma;
            s.add_named("in", rotate(from, 0.2), "L moved 0.2000 λ toward generator");
            s.overlay = Some(Overlay::Travel {
                from,
                d: 0.2,
                loss_db: 0.0,
            });
        },
    },
    Example {
        title: "Short, open and matched loads",
        about: "The three reference points of the chart.",
        load: |s| {
            s.add_named("short", C64::new(-1.0, 0.0), "Z = 0");
            s.add_named("open", C64::new(1.0, 0.0), "Z = ∞");
            s.add_named("matched", C64::new(0.0, 0.0), "Z = Z₀");
            s.selected = None;
        },
    },
    Example {
        title: "Single-stub tuner for 100 + j50 Ω",
        about: "Walk to the g = 1 circle, then cancel the susceptance.",
        load: |s| {
            let i = s.add_impedance("L", C64::new(100.0, 50.0));
            let load = s.markers[i].gamma;
            s.opts.y_grid = true;
            if let Some(sol) = single_stub(load, StubKind::Shunt).first() {
                s.overlay = Some(Overlay::Stub { load, sol: *sol });
            }
        },
    },
    Example {
        title: "Quarter-wave transformer for 200 Ω",
        about: "A real load: the section goes right at the load.",
        load: |s| {
            let i = s.add_impedance("L", C64::new(200.0, 0.0));
            let load = s.markers[i].gamma;
            if let Some(q) = quarter_wave(load).first() {
                s.overlay = Some(Overlay::QuarterWave { load, sol: *q });
            }
        },
    },
    Example {
        title: "50 Ω coax into a 75 Ω load",
        about: "Γ = 0.2, SWR 1.5, 4 % of the power reflected.",
        load: |s| {
            let i = s.add_impedance("L", C64::new(75.0, 0.0));
            s.markers[i].note = "75 Ω on 50 Ω".into();
        },
    },
];

impl Default for SmithModule {
    fn default() -> Self {
        Self {
            state: SmithState::default(),
            frame: TabFrame::new(NAME),
        }
    }
}

impl SmithModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        let pick = start.example.or(start.preset_for(TITLE));
        me.open_example(pick.unwrap_or(0));
        if let Some(word) = &start.tool {
            let named = |t: &Tool| t.label().to_lowercase().starts_with(word.as_str());
            me.state.tool = Tool::ALL.into_iter().find(named).unwrap_or(me.state.tool);
        }
        me
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (SmithState, TabFrame) {
        (self.state.settings(s), self.frame.panels(s, ""))
    }
}

impl Module for SmithModule {
    fn title(&self) -> &'static str {
        TITLE
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn presets(&self) -> Vec<(&'static str, &'static str)> {
        EXAMPLES.iter().map(|e| (e.title, e.about)).collect()
    }

    fn open_example(&mut self, i: usize) -> bool {
        let Some(example) = EXAMPLES.get(i) else {
            return false;
        };
        // keep line settings, drop everything else
        let (medium, physical) = (self.state.medium, self.state.physical_lengths);
        self.state = SmithState::default();
        self.state.medium = medium;
        self.state.physical_lengths = physical;
        (example.load)(&mut self.state);
        true
    }

    fn list(&self, s: &mut Fields) {
        self.settings(s);
    }

    fn list_defaults(&self, s: &mut Fields) {
        Self::default().settings(s);
    }

    fn take(&mut self, state: Table, by_hand: bool) -> Result<(), String> {
        let blank = Self::default();
        (self.state, self.frame) =
            settings::load(NAME, self.state()?, |s| blank.settings(s), state, by_hand)?;
        Ok(())
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&self.state)
    }

    fn accept(&mut self, req: &Request) -> bool {
        let Request::SmithLoad {
            z0,
            z_load,
            toward_gen,
            loss_db,
            line,
        } = *req
        else {
            return false;
        };
        let st = &mut self.state;
        st.clear();
        st.set_z0(z0);
        st.medium = line;
        let i = st.add_impedance("L", z_load);
        st.markers[i].note = "load of the transmission line".into();
        if toward_gen > 0.0 {
            let from = st.markers[i].gamma;
            let mut note = format!("L moved {toward_gen:.4} λ toward generator");
            if loss_db > 0.0 {
                note += &format!(" on a lossy line, {} dB one way", fmt::sig(loss_db, 3));
            }
            st.add_named("probe", rotate_lossy(from, toward_gen, loss_db), note);
            st.overlay = Some(Overlay::Travel {
                from,
                d: toward_gen,
                loss_db,
            });
        }
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, _out: &mut Vec<Request>) {
        let list = self.presets();
        let st = &mut self.state;
        let pick = self.frame.bar(ui, &list, None, |frame, ui| {
            for t in Tool::ALL {
                ui.selectable_value(&mut st.tool, t, t.label())
                    .on_hover_text(t.hint());
            }
            ui.separator();
            frame.toggles(ui);
            if ui.button("Reset view").clicked() {
                st.reset_view();
            }
        });
        if let Some(i) = pick {
            self.open_example(i);
        }
        let Self { state: st, frame } = self;
        frame.status(
            ui,
            st.tool.hint(),
            "Scroll or pinch to zoom · right-drag to pan · right-click for a menu · \
             keys 1–5 pick a tool · Esc clears a construction · Del removes the selected point",
        );
        frame.controls(ui, 280.0, 230.0, |ui| {
            section(ui, "Points", |ui| {
                panels::point_list(ui, st);
                panels::edit_selected(ui, st);
            });
            section(ui, "Add a point", |ui| panels::add_point(ui, st));
            section(ui, "Line", |ui| panels::line_setup(ui, st));
            section(ui, "Display", |ui| panels::display(ui, st));
        });
        frame.readout(ui, 300.0, 250.0, |ui| {
            section(ui, "Readout", |ui| panels::readout(ui, st));
            section(ui, "Move along the line", |ui| panels::travel(ui, st));
            section(ui, "Matching", |ui| panels::matching(ui, st));
        });
        page(ui, egui::Frame::NONE, |ui| {
            smith_chart::show(ui, st);
        });
    }
}

#[cfg(test)]
mod tests {
    use egui::{pos2, Event};

    use crate::app::{StartOptions, WavelabApp};
    use crate::module::testing::Screen;

    /// Readings near zero neither grow nor push the chart aside.
    #[test]
    fn readout_holds_still_under_the_cursor() {
        for (name, most) in [
            ("auto", "0.1234 + j0.1234 mS"),
            ("dec", "0.1234 + j0.1234 mS"),
            ("exp", "−1.234e−1 + j1.234e−1 mS"),
            ("sci", "−1.234×10⁻¹ + j1.234×10⁻¹ mS"),
            ("eng", "−123.4×10⁻³ + j123.4×10⁻³ mS"),
        ] {
            sweep(name, most.chars().count());
        }
    }

    /// Cursor along the real axis, where x passes through zero, then across.
    fn sweep(notation: &str, most: usize) {
        let mut screen = Screen::new(1360.0, 880.0);
        // nothing selected: the readout follows the cursor
        let flags = format!("--tab smith --preset 2 --notation {notation}");
        let start = StartOptions::from_args(flags.split(' ').map(String::from));
        let mut app = WavelabApp::new(&screen.ctx, &start);
        let mut edge = None;
        let mut read = 0;
        for k in 0..400 {
            let y = if k < 200 {
                449.0 + (k % 5) as f32
            } else {
                300.0 + (k % 100) as f32 * 3.0
            };
            let at = pos2(480.0 + k as f32, y);
            screen.frame(vec![Event::PointerMoved(at)], |ui| drop(app.show(ui)));
            // a few frames settle the layout
            if k < 5 {
                continue;
            }
            let left = |t: &(String, egui::Rect)| t.1.min.x;
            let Some(title) = screen.texts.iter().find(|t| t.0 == "Under the cursor") else {
                continue;
            };
            let x: f32 = *edge.get_or_insert(left(title));
            assert_eq!(x, left(title), "{notation} at {at}");
            for t in screen.texts.iter().filter(|t| left(t) > x) {
                assert!(t.0.chars().count() <= most, "{notation}: {}", t.0);
                read += usize::from(t.0.contains(" j"));
            }
        }
        assert!(read > 1000, "{notation}: {read}");
    }
}
