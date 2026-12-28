//! Antennas tab.

use antenna_sim::{panels, AntennaState, ElementKind, View, Which, PRESETS};
use egui::CollapsingHeader;
use lab_ui::settings::{self, Fields, Table};
use lab_ui::Clock;
use rf_core::Medium;

use crate::app::StartOptions;
use crate::module::{Module, Request};
use crate::tab_frame::{central, play, section, TabFrame};

const TITLE: &str = "Antennas";
const NAME: &str = "antenna";
/// Set by examples, but not what their texts are about.
const VIEW: &[&str] = &[
    // the match of a J-pole depends on it
    "frequency",
    "clock",
    "view",
    "hertzian_length_wl",
    "cut_phi_deg",
    "elevation_cursor_deg",
    "azimuth_cursor_deg",
    "active_cursor",
    "wave_plane",
    "scale",
    "floor_db",
    "show",
];
/// First array example.
const ARRAYS: Option<usize> = Some(7);

pub struct AntennaModule {
    state: AntennaState,
    pub(crate) frame: TabFrame,
    /// Last configuration broadcast.
    sent: Option<(rf_core::Antenna, f64)>,
}

impl Default for AntennaModule {
    fn default() -> Self {
        Self {
            state: AntennaState::default(),
            frame: TabFrame::new(NAME),
            sent: None,
        }
    }
}

impl AntennaModule {
    pub fn new(start: &StartOptions) -> Self {
        let mut me = Self::default();
        me.open_example(start.preset_for(TITLE).unwrap_or(Self::first()));
        start.apply_clock(&mut me.state.clock);
        if let Some(v) = start.view_for(TITLE) {
            me.state.set_view(v);
        }
        me
    }

    /// List every setting; returns them as read.
    fn settings(&self, s: &mut Fields) -> (AntennaState, TabFrame) {
        let frame = self.frame.settings(s, &self.presets());
        (self.state.settings(s), frame)
    }

    /// Broadcast the configuration if it changed.
    fn announce(&mut self, out: &mut Vec<Request>) {
        let now = (self.state.antenna(), self.state.freq_hz);
        if self.sent != Some(now) {
            self.sent = Some(now);
            out.push(Request::AntennaConfig {
                antenna: now.0,
                freq_hz: now.1,
            });
        }
    }
}

/// The way down the section, from the end of the radiator to the tap.
fn smith(ui: &mut egui::Ui, st: &AntennaState, out: &mut Vec<Request>) {
    let tip = "The end impedance as the load on the section's own Z, moved down to the tap; \
               the shorted piece below then takes the rest of the reactance away";
    if !ui
        .button("Show on Smith chart")
        .on_hover_text(tip)
        .clicked()
    {
        return;
    }
    let j = st.j_pole();
    let line = Medium {
        freq_hz: st.freq_hz,
        velocity_factor: j.velocity_factor,
    };
    out.push(Request::SmithLoad {
        z0: j.section_z(),
        z_load: j.end_impedance(st.freq_hz),
        toward_gen: line.to_wavelengths(j.section - j.tap),
        loss_db: 0.0,
        line,
    });
}

impl Module for AntennaModule {
    fn title(&self) -> &'static str {
        TITLE
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn presets(&self) -> Vec<(&'static str, &'static str)> {
        PRESETS.iter().map(|p| (p.title, p.about)).collect()
    }

    fn first() -> usize {
        1
    }

    fn open_example(&mut self, i: usize) -> bool {
        let Some(p) = PRESETS.get(i) else {
            return false;
        };
        (p.apply)(&mut self.state);
        self.frame.about = p.about;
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

    /// Only the wave view moves.
    fn clock(&mut self) -> Option<&mut Clock> {
        (self.state.view == View::Wave).then_some(&mut self.state.clock)
    }

    fn caption(&mut self) -> String {
        let (now, list) = (self.state().unwrap_or_default(), self.presets());
        let view = match self.state.kind {
            ElementKind::JPole => &VIEW[1..],
            _ => VIEW,
        };
        self.frame.caption::<Self>(now, &list, view)
    }

    fn report(&mut self) -> Vec<(String, String)> {
        panels::report(&mut self.state)
    }

    fn start(&mut self, out: &mut Vec<Request>) {
        self.announce(out);
    }

    fn ui(&mut self, ui: &mut egui::Ui, out: &mut Vec<Request>) {
        let list = self.presets();
        let st = &mut self.state;
        let pick = self.frame.bar(ui, &list, ARRAYS, |frame, ui| {
            panels::mode(ui, st);
            ui.separator();
            if st.view == View::Wave {
                play(ui, &mut st.clock);
                ui.separator();
            }
            if st.view == View::Match {
                smith(ui, st, out);
                ui.separator();
            }
            frame.toggles(ui);
        });
        if let Some(i) = pick {
            self.open_example(i);
        }
        let about = self.caption();
        let Self {
            state: st, frame, ..
        } = self;
        let hint = match st.view {
            View::Cuts => {
                "Drag on a cut to move its cursor · far field of ideal currents: \
                 element pattern × array factor, no mutual coupling or loss"
            }
            View::Solid => {
                "Drag to rotate · far field of ideal currents: \
                 element pattern × array factor, no mutual coupling or loss"
            }
            View::Match => {
                "Drag the tap, here or in the plot beside it · exact lossless line, approximate \
                 end impedance · the section's own radiation is left out"
            }
            View::Wave => {
                "Scalar far-field-style model: each element sends a spherical wave weighted \
                 by its own pattern · not a near-field solution · time is slowed to watch"
            }
        };
        frame.status(ui, &about, hint);
        frame.controls(ui, 270.0, 235.0, |ui| {
            section(ui, "Element", |ui| panels::element(ui, st));
            section(ui, "Array", |ui| panels::array(ui, st));
            if st.view != View::Match {
                section(ui, "Display", |ui| panels::display(ui, st));
            }
        });
        frame.readout(ui, 310.0, 260.0, |ui| {
            if st.kind == ElementKind::JPole {
                section(ui, "Match", |ui| panels::match_readout(ui, st));
            }
            section(ui, "Pattern", |ui| panels::pattern_readout(ui, st));
            let phi = lab_ui::fmt::fixed(st.cut_phi_deg, 0);
            CollapsingHeader::new(format!("Elevation cut, φ = {phi}°"))
                .id_salt("antenna_elev_head")
                .default_open(true)
                .show(ui, |ui| panels::cut_readout(ui, st, Which::Elevation))
                .header_response
                .on_hover_text("θ counts from the z axis, not from the horizon");
            section(ui, "Azimuth cut, θ = 90°", |ui| {
                panels::cut_readout(ui, st, Which::Azimuth);
            });
            if st.n > 1 {
                section(ui, "Array", |ui| panels::array_readout(ui, st));
            }
            section(ui, "Radiation resistance", |ui| {
                panels::element_readout(ui, st);
            });
            section(ui, "At the cursors", |ui| panels::cursor_readout(ui, st));
        });
        central(ui, |ui| antenna_sim::show(ui, st));
        self.announce(out);
    }
}
