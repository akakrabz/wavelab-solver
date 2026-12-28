//! Small widgets shared by the panels.

use egui::{Grid, InnerResponse, Response, RichText, Ui};
use std::ops::RangeInclusive;

use crate::boxes::{self, NumberBox, Reads};
use crate::fmt::{self, Notation};
use crate::knobs::Slider;

/// Logarithmic slider shown with SI prefixes.
///
/// A bare number typed into it has the prefix on show.
/// Values outside `range` stay until edited.
pub fn si_slider(
    ui: &mut Ui,
    value: &mut f64,
    range: RangeInclusive<f64>,
    unit: &'static str,
) -> Response {
    ui.add(
        Slider::new(value, range.clone())
            .logarithmic(true)
            .reads(boxes::si(unit, range)),
    )
}

/// A named slider on a line of its own, for a value in `unit` with so many decimals.
pub fn line(
    ui: &mut Ui,
    name: &str,
    v: &mut f64,
    range: RangeInclusive<f64>,
    unit: &'static str,
    decimals: usize,
) -> InnerResponse<Response> {
    let how = Reads::new(unit, range.clone()).fixed(decimals);
    let gap = if unit == "λ" { " " } else { "" };
    let slider = Slider::new(v, range).suffix(&format!("{gap}{unit}"));
    ui.horizontal(|ui| {
        ui.label(name);
        ui.add(slider.reads(how))
    })
}

/// Choice of number notation, with live examples; true when it changed.
pub fn notation_picker(ui: &mut Ui) -> bool {
    const EXAMPLES: [f64; 3] = [0.0447, 6.08e-4, 4.7e7];
    let now = fmt::notation();
    let mut pick = now;
    Grid::new("notation")
        .num_columns(1 + EXAMPLES.len())
        .spacing([14.0, 5.0])
        .show(ui, |ui| {
            for n in Notation::ALL {
                ui.radio_value(&mut pick, n, n.name())
                    .on_hover_text(n.about());
                fmt::set_notation(n);
                for x in EXAMPLES {
                    ui.label(RichText::new(fmt::sig(x, 3)).monospace().weak());
                }
                ui.end_row();
            }
        });
    fmt::set_notation(pick);
    ui.label(RichText::new(pick.about()).small());
    pick != now
}

/// Two-column table of names and values.
pub fn table(ui: &mut Ui, id: &str, rows: &[(&str, String)]) -> Response {
    Grid::new(id)
        .num_columns(2)
        .spacing([10.0, 3.0])
        .show(ui, |ui| {
            for (name, value) in rows {
                ui.label(RichText::new(*name).weak());
                ui.label(RichText::new(value).monospace());
                ui.end_row();
            }
        })
        .response
}

/// Rows of a table as a list for the console, names after `prefix`.
///
/// Rows without a name go on with the one above.
pub fn joined<S: AsRef<str>>(prefix: &str, rows: Vec<(S, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::with_capacity(rows.len());
    for (name, value) in rows {
        let name = name.as_ref().trim().trim_end_matches(" =");
        match out.last_mut().filter(|_| name.is_empty()) {
            Some(last) => last.1 = format!("{}  {value}", last.1),
            None => out.push((format!("{prefix}{name}"), value)),
        }
    }
    out
}
