//! Sinusoidal steady state along the line.

use egui::{pos2, Align2, Color32, Rect, Sense, Stroke, Ui};
use lab_ui::drag::Scale;
use lab_ui::fmt;
use lab_ui::knobs::Track;
use lab_ui::plot::tick_label;
use lab_ui::{around, solid, Labels, Legend, Palette, Plot};
use rf_core::{dist_to_vmax, dist_to_vmin, LineSolution, Load, C64};
use std::f64::consts::TAU;

use crate::schematic::{self, Ends, Termination};
use crate::state::{LineState, Show};

/// Margins leaving room for circuit ends.
pub(crate) const SIDE: f32 = 74.0;
pub(crate) const SCHEMATIC_H: f32 = 88.0;
/// Space above a frame for its legend.
pub(crate) const LEGEND_H: f32 = 22.0;

/// Stack `n` plot frames under the schematic.
pub(crate) fn frames(area: Rect, n: usize) -> Vec<Rect> {
    let top = area.top() + SCHEMATIC_H;
    let h = (area.bottom() - top) / n as f32;
    (0..n)
        .map(|k| {
            let y0 = top + h * k as f32;
            solid(Rect::from_min_max(
                pos2(area.left() + SIDE, y0 + LEGEND_H),
                pos2(area.right() - SIDE, y0 + h - 36.0),
            ))
        })
        .collect()
}

fn load_text(load: &Load) -> (String, Termination) {
    match load.impedance() {
        None => ("open circuit".into(), Termination::Open),
        Some(z) if z.norm() == 0.0 => ("short circuit".into(), Termination::Short),
        Some(z) if z.im == 0.0 => (format!("Z_L = {} Ω", fmt::sig(z.re, 4)), Termination::Box),
        Some(z) => (format!("Z_L = {} Ω", fmt::complex(z, 3)), Termination::Box),
    }
}

/// Points that the heading inside a plot takes from its top.
pub(crate) const HEADING_H: f64 = 21.0;

/// Limit of a plot of ±`x`, this high, that leaves the heading its place.
fn headroom(x: f64, height: f32) -> f64 {
    if x > 0.0 && x.is_finite() {
        // a low plot keeps two thirds for the curve
        let strip = (HEADING_H / height as f64).min(1.0 / 6.0);
        x * (1.0 / (1.0 - 2.0 * strip)).max(1.24)
    } else {
        1.0
    }
}

pub fn show(ui: &mut Ui, st: &mut LineState) {
    st.clock.tick(ui);
    st.clock.wrap(1000.0);
    let area = ui.available_rect_before_wrap().shrink(4.0);
    let response = ui.allocate_rect(area, Sense::click_and_drag());
    let pal = Palette::of(ui);
    let circuit = st.circuit();
    let sol = circuit.solve();
    let len = circuit.len_wl;

    let mut kinds = vec![Kind::Voltage];
    let more = [
        (st.show.current, Kind::Current),
        (st.show.impedance, Kind::Impedance),
    ];
    for (on, kind) in more {
        // short windows get fewer plots
        if on && area.height() > [340.0, 520.0][kinds.len() - 1] {
            kinds.push(kind);
        }
    }
    let rects = frames(area, kinds.len());
    let (x0, x1) = (rects[0].left(), rects[0].right());

    // drag anywhere to move the probe
    let scale = Scale::new(0.0, len, false, 1e-3, 100.0).unit("λ");
    // by the distance from the load, as the axis has it
    let d = (1.0 - st.probe) * len;
    if let Some(d) = Track::across(x1, x0).follow(ui, &response, d, &scale) {
        st.probe = (1.0 - d / len).clamp(0.0, 1.0);
    }

    // the sketch has no room for powers of ten
    let ends = fmt::automatic(|| {
        let (load, termination) = load_text(&circuit.load);
        let zg = if circuit.zg.im == 0.0 {
            format!("{} Ω", fmt::sig(circuit.zg.re, 3))
        } else {
            format!("{} Ω", fmt::complex(circuit.zg, 3))
        };
        Ends {
            source: format!("{} V", fmt::sig(circuit.vg, 3)),
            zg,
            line: format!(
                "Z₀ = {} Ω,  length {} λ{}",
                fmt::sig(circuit.z0, 3),
                fmt::sig(len, 3),
                if circuit.loss_db > 0.0 {
                    format!(",  loss {} dB", fmt::capped(circuit.loss_db, 3, 3))
                } else {
                    String::new()
                }
            ),
            load,
            termination,
        }
    });
    let strip = Rect::from_min_max(area.min, pos2(area.right(), area.top() + SCHEMATIC_H));
    let probe_px = x0 + (x1 - x0) * st.probe as f32;
    schematic::draw(ui.painter(), &pal, strip, (x0, x1), &ends, probe_px);

    // about one sample per pixel: peaks of R(d) are sharp on a long line
    let n = ((len * 240.0) as usize).clamp(600, 2400);
    let ss: Vec<f64> = (0..=n).map(|k| k as f64 / n as f64).collect();
    // x is minus distance from load
    let xs: Vec<f64> = ss.iter().map(|s| (s - 1.0) * len).collect();
    let rot = C64::from_polar(1.0, TAU * st.clock.t);
    let probe_x = (st.probe - 1.0) * len;
    let last = kinds.len() - 1;
    for (k, (kind, rect)) in kinds.iter().zip(&rects).enumerate() {
        let ctx = Ctx {
            sol: &sol,
            ss: &ss,
            xs: &xs,
            rot,
            len,
            probe_s: st.probe,
            probe_x,
            x_label: k == last,
        };
        match kind {
            Kind::Voltage => voltage(ui, &st.show, *rect, &ctx),
            Kind::Current => current(ui, &st.show, *rect, &ctx),
            Kind::Impedance => impedance(ui, *rect, &ctx),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Voltage,
    Current,
    Impedance,
}

struct Ctx<'a> {
    sol: &'a LineSolution,
    ss: &'a [f64],
    xs: &'a [f64],
    rot: C64,
    len: f64,
    probe_s: f64,
    probe_x: f64,
    x_label: bool,
}

fn x_axis(plot: &Plot, ctx: &Ctx) {
    let label = if ctx.x_label {
        "distance from the load  d  [λ]      (generator at the left end)"
    } else {
        ""
    };
    plot.x_axis(label, |v, step| tick_label(-v, step));
}

fn pairs<'a>(x: &'a [f64], y: &'a [f64]) -> impl Iterator<Item = (f64, f64)> + 'a {
    x.iter().copied().zip(y.iter().copied())
}

/// A quantity that travels both ways: phasors at a place, 0 generator to 1 load.
struct Wave<'a> {
    title: &'a str,
    unit: &'a str,
    color: Color32,
    total: &'a dyn Fn(f64) -> C64,
    fwd: &'a dyn Fn(f64) -> C64,
    bwd: &'a dyn Fn(f64) -> C64,
}

/// Returns the plot, what its values are divided by, and the place of its heading.
fn wave_plot(
    ui: &Ui,
    show: &Show,
    rect: Rect,
    ctx: &Ctx,
    wave: &Wave,
) -> (Plot, f64, Option<Rect>) {
    let Wave {
        title,
        unit,
        color,
        total,
        fwd,
        bwd,
    } = *wave;
    let mag: Vec<f64> = ctx.ss.iter().map(|&s| total(s).norm()).collect();
    let mut peak = mag.iter().copied().fold(0.0, f64::max);
    if show.parts {
        peak = peak.max(fwd(0.0).norm()).max(bwd(1.0).norm());
    }
    let (div, prefix) = fmt::si_scale(peak);
    let top = headroom(peak / div, rect.height());
    let plot = Plot::new(ui, rect, (-ctx.len, 0.0), (-top, top));
    let pal = plot.pal;
    plot.background();
    x_axis(&plot, ctx);
    plot.y_axis(&format!("{title}  [{prefix}{unit}]"));
    plot.zero_line();
    let mut legend = vec![Legend::solid("total, now", color)];
    if show.envelope {
        let hi: Vec<f64> = mag.iter().map(|m| m / div).collect();
        let lo: Vec<f64> = hi.iter().map(|m| -m).collect();
        plot.fill_between(ctx.xs, &lo, &hi, Palette::fade(color, 0.10));
        let stroke = Stroke::new(1.0, pal.weak);
        plot.dashed(pairs(ctx.xs, &hi), stroke);
        plot.dashed(pairs(ctx.xs, &lo), stroke);
        legend.push(Legend::dashed("envelope (magnitude)", pal.weak));
    }
    let now = |f: &dyn Fn(f64) -> C64| -> Vec<f64> {
        ctx.ss.iter().map(|&s| (f(s) * ctx.rot).re / div).collect()
    };
    if show.parts {
        plot.dashed(pairs(ctx.xs, &now(fwd)), Stroke::new(1.4, pal.fwd));
        plot.dashed(pairs(ctx.xs, &now(bwd)), Stroke::new(1.4, pal.bwd));
        legend.push(Legend::dashed("forward wave", pal.fwd));
        legend.push(Legend::dashed("reflected wave", pal.bwd));
    }
    plot.line(pairs(ctx.xs, &now(total)), Stroke::new(2.0, color));
    plot.vline(ctx.probe_x, Stroke::new(1.3, pal.mark));
    let here = (total(ctx.probe_s) * ctx.rot).re / div;
    plot.dot(ctx.probe_x, here, 4.0, pal.mark);
    let heading = plot.border();
    plot.legend_above(&legend);
    (plot, div, heading)
}

fn voltage(ui: &Ui, show: &Show, rect: Rect, ctx: &Ctx) {
    let sol = ctx.sol;
    let wave = Wave {
        title: "voltage",
        unit: "V",
        color: Palette::of(ui).e,
        total: &|s| sol.v(s),
        fwd: &|s| sol.v_inc(s),
        bwd: &|s| sol.v_ref(s),
    };
    let (plot, div, heading) = wave_plot(ui, show, rect, ctx, &wave);
    // maxima and minima, lossless only
    let g = sol.gamma_load;
    if !sol.lossless() || g.norm() < 1e-6 || !show.envelope {
        return;
    }
    let pal = plot.pal;
    let height = |d: f64| sol.v(1.0 - d / ctx.len).norm() / div;
    let mut labels = Labels::default();
    heading.into_iter().for_each(|r| labels.keep(r));
    let crest = ctx.xs.iter().map(|x| plot.pos(*x, height(-x)));
    labels.avoid(crest.collect());
    let all = [(dist_to_vmax(g), "V max"), (dist_to_vmin(g), "V min")];
    for (first, _) in all {
        let mut d = first;
        while d <= ctx.len + 1e-9 {
            plot.dot(-d, height(d), 3.0, pal.ink);
            labels.keep_dot(plot.pos(-d, height(d)), 4.5);
            d += 0.5;
        }
    }
    for (d, name) in all.into_iter().filter(|a| a.0 <= ctx.len + 1e-9) {
        let text = format!("{name}, d = {} λ", fmt::fixed(d, 3));
        plot.placed_text(&mut labels, around(plot.pos(-d, height(d)), 6.0), &text);
    }
}

fn current(ui: &Ui, show: &Show, rect: Rect, ctx: &Ctx) {
    let sol = ctx.sol;
    let wave = Wave {
        title: "current",
        unit: "A",
        color: Palette::of(ui).h,
        total: &|s| sol.i(s),
        fwd: &|s| sol.v_inc(s) / sol.z0,
        bwd: &|s| -sol.v_ref(s) / sol.z0,
    };
    wave_plot(ui, show, rect, ctx, &wave);
}

fn impedance(ui: &Ui, rect: Rect, ctx: &Ctx) {
    let sol = ctx.sol;
    let z0 = sol.z0;
    let lim = z0 * sol.swr().min(6.0) * 1.15;
    let plot = Plot::new(ui, rect, (-ctx.len, 0.0), (-lim, lim));
    let pal = plot.pal;
    plot.background();
    x_axis(&plot, ctx);
    plot.y_axis("impedance seen toward the load  [Ω]");
    plot.zero_line();
    plot.hline_dashed(z0, Stroke::new(1.0, pal.weak));
    // break the curve across poles
    let curve = |part: &dyn Fn(C64) -> f64| -> Vec<(f64, f64)> {
        let mut out = Vec::with_capacity(ctx.ss.len());
        let mut prev = f64::NAN;
        for (&s, &x) in ctx.ss.iter().zip(ctx.xs) {
            let z = sol.z_at(s);
            // a sample on a pole is noise; its neighbours show the jump
            if z.norm() >= 1e6 * z0 || z.is_nan() {
                continue;
            }
            let y = part(z);
            if (y - prev).abs() > 1.5 * lim {
                out.push((x, f64::NAN));
            }
            out.push((x, y));
            prev = y;
        }
        out
    };
    plot.dashed(curve(&|z| z.im), Stroke::new(1.6, pal.ink));
    plot.line(curve(&|z| z.re), Stroke::new(2.0, pal.ink));
    plot.vline(ctx.probe_x, Stroke::new(1.3, pal.mark));
    let z = sol.z_at(ctx.probe_s);
    for y in [z.re, z.im] {
        if y.abs() <= lim {
            plot.dot(ctx.probe_x, y, 4.0, pal.mark);
        }
    }
    plot.boxed_text(
        pos2(plot.frame.left() + 6.0, plot.y_px(z0) - 2.0),
        Align2::LEFT_BOTTOM,
        "Z₀",
        pal.weak,
    );
    plot.border();
    plot.legend_above(&[
        Legend::solid("resistance R(d)", pal.ink),
        Legend::dashed("reactance X(d)", pal.ink),
    ]);
}
