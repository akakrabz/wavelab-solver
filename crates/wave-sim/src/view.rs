//! The animated plots.

use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use lab_ui::fmt;
use lab_ui::labels::Labels;
use lab_ui::plot::{arrow, dashes, nice_ticks, tick_label};
use lab_ui::{solid, Legend, Palette, Plot};
use rf_core::{Interface, Material, PlaneWave, C64};
use std::f64::consts::TAU;

use crate::state::{MediaState, Scene, Signal, View};

/// Draw the simulator into the free space.
pub fn show(ui: &mut Ui, st: &mut MediaState) {
    st.clock.tick(ui);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let outer = rect.shrink(4.0);
    let (main, power) = if st.show.power && outer.height() > 380.0 {
        let cut = outer.top() + outer.height() * 0.64;
        (
            Rect::from_min_max(outer.min, pos2(outer.right(), cut)),
            Some(Rect::from_min_max(pos2(outer.left(), cut), outer.max)),
        )
    } else {
        (outer, None)
    };
    match st.scene {
        Scene::Single => {
            let s = sample(st);
            match st.view {
                View::Graph => single_graph(ui, st, main, &s),
                View::Oblique => single_oblique(ui, st, main, &s),
            }
            if let Some(r) = power {
                single_power(ui, st, r);
            }
        }
        Scene::Boundary => boundary(ui, st, main, power),
    }
}

/// One-line description of a medium.
fn describe(m: &Material) -> String {
    let mut s = format!("εr = {}", fmt::sig(m.eps_r, 3));
    if m.mu_r != 1.0 {
        s += &format!(", μr = {}", fmt::sig(m.mu_r, 3));
    }
    if m.sigma > 0.0 {
        s += &format!(", σ = {}", fmt::si(m.sigma, "S/m"));
    } else {
        s += ", lossless";
    }
    s
}

struct Samples {
    span: f64,
    z: Vec<f64>,
    e: Vec<f64>,
    /// |η|·H, same scale as E.
    h: Vec<f64>,
    /// E with σ = 0.
    reference: Vec<f64>,
    env: Vec<f64>,
    wave: PlaneWave,
}

fn sample(st: &mut MediaState) -> Samples {
    let wave = st.wave();
    let span = st.span();
    let n = ((span / wave.wavelength()) * 48.0).clamp(300.0, 4000.0) as usize;
    let z: Vec<f64> = (0..=n).map(|i| span * i as f64 / n as f64).collect();
    let ideal = st.medium.lossless().wave(st.freq_hz);
    let env: Vec<f64> = z.iter().map(|z| (-wave.alpha * z).exp()).collect();
    let (e, h, reference);
    match st.signal {
        Signal::Sine => {
            // whole periods keep the phase continuous
            st.clock.wrap(1000.0);
            let phase = TAU * st.clock.t;
            let tau = wave.tau();
            e = z
                .iter()
                .zip(&env)
                .map(|(z, a)| a * (phase - wave.beta * z).cos())
                .collect();
            h = z
                .iter()
                .zip(&env)
                .map(|(z, a)| a * (phase - wave.beta * z - tau).cos())
                .collect();
            reference = z.iter().map(|z| (phase - ideal.beta * z).cos()).collect();
        }
        Signal::Pulse => {
            let f = st.freq_hz;
            let period = st.pulse().period * f;
            st.clock.wrap(period);
            let t = st.clock.t.rem_euclid(period) / f;
            let eta = wave.eta.norm();
            let v = ideal.v_phase();
            let pulse = st.pulse();
            e = z.iter().map(|&z| pulse.e(z, t)).collect();
            h = z.iter().map(|&z| pulse.h_scaled(z, t, eta)).collect();
            reference = z.iter().map(|&z| pulse.ideal(z, t, v)).collect();
        }
    }
    Samples {
        span,
        z,
        e,
        h,
        reference,
        env,
        wave,
    }
}

fn pairs<'a>(x: &'a [f64], y: &'a [f64]) -> impl Iterator<Item = (f64, f64)> + 'a {
    x.iter().copied().zip(y.iter().copied())
}

/// Axis label and divisor for metres.
fn metre_axis(span: f64, what: &str) -> (String, f64) {
    let (div, prefix) = fmt::si_scale(span);
    (format!("{what}  [{prefix}m]"), div)
}

fn single_graph(ui: &Ui, st: &MediaState, outer: Rect, s: &Samples) {
    let plot = Plot::new(ui, Plot::inner(outer), (0.0, s.span), (-1.42, 1.42));
    let pal = plot.pal;
    let lossy = s.wave.alpha > 0.0;
    let (label, div) = metre_axis(s.span, "distance z");
    plot.background();
    plot.x_axis(&label, |v, step| tick_label(v / div, step / div));
    let title = heading(st);
    plot.y_axis(title);
    plot.zero_line();
    let mut legend = Vec::new();
    if st.show.envelope && lossy {
        let neg: Vec<f64> = s.env.iter().map(|a| -a).collect();
        plot.fill_between(&s.z, &neg, &s.env, Palette::fade(pal.e, 0.10));
        let stroke = Stroke::new(1.0, pal.weak);
        plot.dashed(pairs(&s.z, &s.env), stroke);
        plot.dashed(pairs(&s.z, &neg), stroke);
        legend.push(Legend::dashed("envelope e^(−αz)", pal.weak));
    }
    if st.show.reference && lossy {
        plot.dashed(pairs(&s.z, &s.reference), Stroke::new(1.3, pal.reference));
        legend.push(Legend::dashed("same medium, σ = 0", pal.reference));
    }
    if st.show.h {
        plot.line(pairs(&s.z, &s.h), Stroke::new(2.0, pal.h));
        let label = if st.show.e && !lossy {
            "|η|·H, same line as E"
        } else {
            "|η|·H"
        };
        legend.push(Legend::solid(label, pal.h));
    }
    if st.show.e {
        plot.line(pairs(&s.z, &s.e), Stroke::new(2.0, pal.e));
        legend.push(Legend::solid("E", pal.e));
    }
    legend.reverse();
    if st.show.markers {
        let mut kept = vec![plot.title_rect(title)];
        kept.extend(plot.legend_rect(&legend));
        markers(&plot, &s.wave, s.span, 1.22, &kept);
    }
    plot.border();
    plot.legend(&legend);
}

/// Names what the graph shows.
fn heading(st: &MediaState) -> &'static str {
    match (st.show.e, st.show.h) {
        (true, true) => "E / E₀  and  |η|H / E₀",
        (true, false) => "E / E₀",
        (false, true) => "|η|H / E₀",
        (false, false) => "field / E₀",
    }
}

/// The dashed line at δ, outside of the boxes in `kept`.
fn depth_line(plot: &Plot, depth: f64, kept: &[Rect]) -> Vec<Pos2> {
    let x = plot.x_px(depth);
    let crossed = kept
        .iter()
        .filter(|r| r.expand(4.0).x_range().contains(x))
        .map(|r| r.bottom() + 3.0);
    let top = crossed.fold(plot.frame.top(), f32::max);
    let line = vec![pos2(x, top), pos2(x, plot.frame.bottom())];
    let stroke = Stroke::new(1.3, plot.pal.mark);
    plot.clipped()
        .extend(Shape::dashed_line(&line, stroke, 5.0, 4.0));
    line
}

/// λ bracket below, δ label on top; neither covers what is in `kept`.
fn markers(plot: &Plot, w: &PlaneWave, span: f64, y: f64, kept: &[Rect]) {
    let pal = plot.pal;
    let mut labels = Labels::default();
    kept.iter().for_each(|r| labels.keep(*r));
    let depth = w.depth();
    if depth < span {
        let line = depth_line(plot, depth, kept);
        let at = plot.pos(depth, y);
        labels.avoid(line);
        let tries = (0..8).flat_map(|k| {
            let q = at + vec2(0.0, 9.0 * k as f32);
            [
                (q + vec2(5.0, 0.0), Align2::LEFT_CENTER),
                (q - vec2(5.0, 0.0), Align2::RIGHT_CENTER),
            ]
        });
        plot.placed_text(&mut labels, tries, &format!("δ = {}", fmt::si(depth, "m")));
    }
    let wl = w.wavelength();
    if wl <= span {
        let stroke = Stroke::new(1.2, pal.ink);
        let (a, b) = (plot.pos(0.0, -y), plot.pos(wl, -y));
        let p = plot.clipped();
        p.line_segment([a, b], stroke);
        for q in [a, b] {
            p.line_segment([q - vec2(0.0, 4.0), q + vec2(0.0, 4.0)], stroke);
        }
        let (y, x) = (a.y + 5.0, plot.x_px(depth.min(span)));
        let tries = [
            (pos2((a.x + b.x) / 2.0, y), Align2::CENTER_TOP),
            (pos2(x + 6.0, y), Align2::LEFT_TOP),
            (pos2(x - 6.0, y), Align2::RIGHT_TOP),
            (pos2(b.x + 8.0, a.y), Align2::LEFT_CENTER),
        ];
        plot.placed_text(&mut labels, tries, &format!("λ = {}", fmt::si(wl, "m")));
    }
}

/// The axes of the 3-D view, as they lie on the screen.
struct Axes {
    origin: Pos2,
    /// Length of z, points.
    z_len: f32,
    /// Where E = 1 points.
    up: Vec2,
    /// Where H = 1 points: ŷ = ẑ×x̂ is toward the viewer.
    out: Vec2,
}

impl Axes {
    fn new(frame: Rect) -> Self {
        let amp = frame.height() * 0.30;
        let origin = pos2(
            frame.left() + 0.87 * amp + 52.0,
            frame.center().y - 0.06 * frame.height(),
        );
        Self {
            origin,
            z_len: (frame.right() - 40.0 - origin.x).max(1.0),
            up: vec2(0.0, -amp),
            out: vec2(-0.62, 0.50) * amp,
        }
    }

    /// A point of the z axis, 0 to 1.
    fn along(&self, part: f64) -> Pos2 {
        self.origin + vec2(part as f32 * self.z_len, 0.0)
    }

    /// Arrows and names, clear of the plot's `title`.
    fn draw(&self, plot: &Plot, title: &str) {
        let (p, pal) = (plot.clipped(), plot.pal);
        let font = FontId::proportional(12.0);
        let stroke = Stroke::new(1.2, pal.frame);
        let Self {
            origin,
            z_len,
            up,
            out,
        } = *self;
        arrow(p, origin, origin + vec2(z_len + 22.0, 0.0), stroke);
        p.text(
            origin + vec2(z_len + 26.0, 0.0),
            Align2::LEFT_CENTER,
            "z",
            font.clone(),
            pal.ink,
        );
        arrow(p, origin, origin + up * 1.32, stroke);
        // beside the tip, past the heading if that is there
        let tip = origin + up * 1.32 + vec2(8.0, 4.0);
        let heading = plot.title_rect(title);
        let past = heading.bottom() > tip.y - 8.0;
        let x = tip.x.max(if past { heading.right() + 8.0 } else { 0.0 });
        p.text(
            pos2(x, tip.y),
            Align2::LEFT_CENTER,
            "E along x",
            font.clone(),
            pal.e,
        );
        arrow(p, origin, origin + out * 1.32, stroke);
        p.text(
            origin + out * 1.4,
            Align2::CENTER_TOP,
            "H along y",
            font,
            pal.h,
        );
    }

    /// Distances along z, which is `span` metres long.
    fn ticks(&self, plot: &Plot, span: f64) {
        let (p, pal, bottom) = (plot.clipped(), plot.pal, plot.frame.bottom());
        let (label, div) = metre_axis(span, "distance z");
        let (ticks, step) = nice_ticks(0.0, span, (self.z_len / 95.0).clamp(2.0, 12.0) as f64);
        for t in ticks {
            let q = self.along(t / span);
            p.line_segment(
                [q - vec2(0.0, 3.0), q + vec2(0.0, 3.0)],
                Stroke::new(1.2, pal.frame),
            );
            p.text(
                pos2(q.x, bottom - 34.0),
                Align2::CENTER_TOP,
                tick_label(t / div, step / div),
                FontId::proportional(11.0),
                pal.weak,
            );
        }
        p.text(
            pos2(self.origin.x + self.z_len / 2.0, bottom - 19.0),
            Align2::CENTER_TOP,
            label,
            FontId::proportional(12.0),
            pal.ink,
        );
    }
}

fn ribbon(base: &[Pos2], tip: &[Pos2], color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for (a, b) in base.iter().zip(tip) {
        mesh.colored_vertex(*a, color);
        mesh.colored_vertex(*b, color);
    }
    for i in 0..base.len().saturating_sub(1) as u32 {
        let a = 2 * i;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    Shape::mesh(mesh)
}

/// E up, H toward the viewer.
fn single_oblique(ui: &Ui, st: &MediaState, outer: Rect, s: &Samples) {
    // same left and right as the plots
    let inner = Plot::inner(outer);
    let frame = solid(Rect::from_min_max(
        pos2(inner.left(), outer.top() + 8.0),
        pos2(inner.right(), outer.bottom() - 8.0),
    ));
    let plot = Plot::new(ui, frame, (0.0, 1.0), (0.0, 1.0));
    let (p, pal) = (plot.clipped(), plot.pal);
    let title = "E × H points along +z";
    let axes = Axes::new(frame);
    plot.background();
    axes.draw(&plot, title);
    axes.ticks(&plot, s.span);

    let base: Vec<Pos2> = s.z.iter().map(|z| axes.along(z / s.span)).collect();
    let lift = |v: &[f64], dir: Vec2| -> Vec<Pos2> {
        base.iter()
            .zip(v)
            .map(|(b, y)| *b + dir * *y as f32)
            .collect()
    };
    let sticks = (s.z.len() / 70).max(1);
    let wave = |v: &[f64], dir: Vec2, color: Color32| {
        let tip = lift(v, dir);
        p.add(ribbon(&base, &tip, Palette::fade(color, 0.16)));
        for (a, b) in base.iter().zip(&tip).step_by(sticks) {
            p.line_segment([*a, *b], Stroke::new(1.0, Palette::fade(color, 0.55)));
        }
        p.line(tip, Stroke::new(2.0, color));
    };
    let mut legend = Vec::new();
    if st.show.h {
        wave(&s.h, axes.out, pal.h);
        legend.push(Legend::solid("|η|·H", pal.h));
    }
    if st.show.envelope && s.wave.alpha > 0.0 {
        let stroke = Stroke::new(1.0, pal.weak);
        p.extend(dashes(&lift(&s.env, axes.up), stroke, 6.0, 4.0));
        p.extend(dashes(&lift(&s.env, -axes.up), stroke, 6.0, 4.0));
        legend.push(Legend::dashed("envelope e^(−αz)", pal.weak));
    }
    if st.show.reference && s.wave.alpha > 0.0 {
        let line = lift(&s.reference, axes.up);
        let stroke = Stroke::new(1.3, pal.reference);
        p.extend(Shape::dashed_line(&line, stroke, 6.0, 4.0));
        legend.push(Legend::dashed("E, same medium, σ = 0", pal.reference));
    }
    if st.show.e {
        wave(&s.e, axes.up, pal.e);
        legend.push(Legend::solid("E", pal.e));
    }
    legend.reverse();
    plot.title(title);
    plot.border();
    plot.legend(&legend);
}

fn single_power(ui: &Ui, st: &MediaState, outer: Rect) {
    let w = st.wave();
    let span = st.span();
    let plot = Plot::new(ui, Plot::inner(outer), (0.0, span), (0.0, 1.12));
    let pal = plot.pal;
    let (label, div) = metre_axis(span, "distance z");
    plot.background();
    plot.x_axis(&label, |v, step| tick_label(v / div, step / div));
    let title = "fraction left";
    plot.y_axis(title);
    let n = 240;
    let zs = (0..=n).map(|i| span * i as f64 / n as f64);
    plot.line(
        zs.clone().map(|z| (z, (-w.alpha * z).exp())),
        Stroke::new(2.0, pal.e),
    );
    plot.line(
        zs.map(|z| (z, (-2.0 * w.alpha * z).exp())),
        Stroke::new(2.0, pal.mark),
    );
    let amplitude = if w.alpha == 0.0 {
        "amplitude  e^(−αz), same line as power"
    } else {
        "amplitude  e^(−αz)"
    };
    let legend = [
        Legend::solid(amplitude, pal.e),
        Legend::solid("average power  e^(−2αz)", pal.mark),
    ];
    let depth = w.depth();
    if depth < span {
        let mut kept = vec![plot.title_rect(title)];
        kept.extend(plot.legend_rect(&legend));
        let mut labels = Labels::default();
        labels.avoid(depth_line(&plot, depth, &kept));
        kept.iter().for_each(|r| labels.keep(*r));
        for (y, text) in [
            ((-1f64).exp(), "37 % of E"),
            ((-2f64).exp(), "13.5 % of power"),
        ] {
            plot.dot(depth, y, 3.5, pal.ink);
            let at = plot.pos(depth, y);
            labels.keep_dot(at, 4.0);
            let tries = [
                (at + vec2(7.0, -2.0), Align2::LEFT_BOTTOM),
                (at + vec2(-7.0, -2.0), Align2::RIGHT_BOTTOM),
                (at + vec2(9.0, 0.0), Align2::LEFT_CENTER),
                (at + vec2(-9.0, 0.0), Align2::RIGHT_CENTER),
            ];
            plot.placed_text(&mut labels, tries, text);
        }
    } else if w.alpha == 0.0 {
        plot.boxed_text(
            plot.frame.center(),
            Align2::CENTER_CENTER,
            "lossless: nothing is absorbed",
            pal.ink,
        );
    } else {
        let left = (-2.0 * w.alpha * span).exp();
        plot.boxed_text(
            plot.frame.center(),
            Align2::CENTER_CENTER,
            &format!(
                "{} of the power survives this window; δ = {}",
                fmt::percent(left),
                fmt::si(depth, "m")
            ),
            pal.ink,
        );
    }
    plot.border();
    plot.legend(&legend);
}

/// `l` metres of a medium, in steps that suit its wavelength.
fn grid(l: f64, wl: f64) -> Vec<f64> {
    let n = ((l / wl) * 48.0).clamp(200.0, 3000.0) as usize;
    (0..=n).map(|k| l * k as f64 / n as f64).collect()
}

/// Two media with the places where their waves are worked out.
struct Boundary {
    waves: Interface,
    /// Metres on show of medium 1 and of medium 2.
    spans: (f64, f64),
    z: [Vec<f64>; 2],
}

fn boundary(ui: &Ui, st: &mut MediaState, main: Rect, power: Option<Rect>) {
    st.clock.wrap(1000.0);
    let waves = st.interface();
    let spans = st.boundary_spans();
    let mut z = [
        grid(spans.0, waves.w1.wavelength()),
        grid(spans.1, waves.w2.wavelength()),
    ];
    z[0].iter_mut().for_each(|z| *z -= spans.0);
    let b = Boundary { waves, spans, z };
    boundary_fields(ui, st, main, &b);
    if let Some(outer) = power {
        boundary_power(ui, outer, &b);
    }
}

/// Two plots that meet at the boundary, medium 2 in grey.
fn halves(ui: &Ui, outer: Rect, (l1, l2): (f64, f64), y: (f64, f64), label: &str) -> [Plot; 2] {
    let inner = Plot::inner(outer);
    let mid = inner.center().x;
    let left = Rect::from_min_max(inner.min, pos2(mid, inner.bottom()));
    let right = Rect::from_min_max(pos2(mid, inner.top()), inner.max);
    let left = Plot::new(ui, left, (-l1, 0.0), y);
    let right = Plot::new(ui, right, (0.0, l2), y);
    left.background();
    right.background();
    right.shade(0.0, l2, Palette::fade(right.pal.weak, 0.10));
    // short where the names would meet
    let axis = |plot: &Plot, l: f64, name: &str| {
        let ((long, div), (short, _)) = (metre_axis(l, name), metre_axis(l, "z"));
        (plot.fitting(&[&long, &short]).to_owned(), div)
    };
    let (name, div) = axis(&left, l1, "z in medium 1");
    left.x_axis(&name, |v, step| tick_label(v / div, step / div));
    let (name, div) = axis(&right, l2, "z in medium 2");
    right.x_axis(&name, |v, step| match v {
        // the left plot has it
        0.0 => String::new(),
        v => tick_label(v / div, step / div),
    });
    left.y_axis(label);
    right.y_grid();
    [left, right]
}

/// Frames, and the boundary between them.
fn close([left, right]: &[Plot; 2]) {
    left.border();
    right.border();
    left.vline(0.0, Stroke::new(2.0, left.pal.ink));
}

fn boundary_fields(ui: &Ui, st: &MediaState, outer: Rect, b: &Boundary) {
    let i = &b.waves;
    let phase = C64::from_polar(1.0, TAU * st.clock.t);
    let eta1 = i.w1.eta.norm();
    let plots = halves(ui, outer, b.spans, (-2.4, 2.4), "");
    let pal = plots[0].pal;
    plots.iter().for_each(Plot::zero_line);
    for (plot, zs) in plots.iter().zip(&b.z) {
        let field = |f: &dyn Fn(f64) -> C64| -> Vec<f64> {
            zs.iter().map(|&z| (f(z) * phase).re).collect()
        };
        if st.show.envelope {
            let hi: Vec<f64> = zs.iter().map(|&z| i.e(z).norm()).collect();
            let lo: Vec<f64> = hi.iter().map(|a| -a).collect();
            plot.fill_between(zs, &lo, &hi, Palette::fade(pal.e, 0.10));
            let stroke = Stroke::new(1.0, pal.weak);
            plot.dashed(pairs(zs, &hi), stroke);
            plot.dashed(pairs(zs, &lo), stroke);
        }
        if st.show.parts && zs[0] < 0.0 {
            let inc = field(&|z| i.e_inc(z));
            let back = field(&|z| i.e_ref(z));
            plot.dashed(pairs(zs, &inc), Stroke::new(1.4, pal.fwd));
            plot.dashed(pairs(zs, &back), Stroke::new(1.4, pal.bwd));
        }
        if st.show.h {
            let h = field(&|z| i.h(z) * eta1);
            plot.line(pairs(zs, &h), Stroke::new(2.0, pal.h));
        }
        if st.show.e {
            let e = field(&|z| i.e(z));
            plot.line(pairs(zs, &e), Stroke::new(2.0, pal.e));
        }
    }
    // E covers what is equal to it
    let matched = st.show.e && i.refl.norm() < 1e-9;
    let mut legend = Vec::new();
    if st.show.e {
        legend.push(Legend::solid("E", pal.e));
    }
    if st.show.h {
        let label = if matched && i.w1.alpha + i.w2.alpha == 0.0 {
            "|η₁|·H, same line as E"
        } else {
            "|η₁|·H"
        };
        legend.push(Legend::solid(label, pal.h));
    }
    if st.show.parts {
        let label = if matched {
            "incident E, same line as E"
        } else {
            "incident E"
        };
        legend.push(Legend::dashed(label, pal.fwd));
        legend.push(Legend::dashed("reflected E", pal.bwd));
    }
    if st.show.envelope {
        legend.push(Legend::dashed("|E| envelope", pal.weak));
    }
    let [left, right] = &plots;
    left.title(&format!("medium 1 · {}", describe(&st.medium1)));
    let what = describe(&st.medium);
    let named = format!("medium 2 · {what}");
    // beside the legend, or it takes the short form, or the legend goes below it
    let free = right
        .legend_rect(&legend)
        .map_or(f32::INFINITY, |r| r.left())
        - 6.0;
    let fits = |text: &str| right.title_rect(text).right() <= free;
    let beside = fits(&what);
    let title = right.title(if fits(&named) || !beside {
        &named
    } else {
        &what
    });
    if st.show.markers {
        depth_in_medium_2(right, i.w2.depth());
    }
    close(&plots);
    let mut below = right.frame;
    if !beside {
        below.min.y = title.bottom();
    }
    Plot::new(ui, below, right.x, right.y).legend(&legend);
}

/// The dashed line at δ₂, if it is in the window.
fn depth_in_medium_2(plot: &Plot, depth: f64) {
    if depth >= plot.x.1 {
        return;
    }
    // up to the title, not through it
    let (low, high) = plot.y;
    let top = high - (high - low) * 24.0 / f64::from(plot.frame.height());
    plot.dashed(
        [(depth, low), (depth, top)],
        Stroke::new(1.3, plot.pal.mark),
    );
    let mut labels = Labels::default();
    labels.avoid(vec![plot.pos(depth, low), plot.pos(depth, top)]);
    let at = plot.pos(depth, -2.1);
    let tries = [
        (at + vec2(5.0, 0.0), Align2::LEFT_CENTER),
        (at - vec2(5.0, 0.0), Align2::RIGHT_CENTER),
    ];
    plot.placed_text(&mut labels, tries, &format!("δ₂ = {}", fmt::si(depth, "m")));
}

fn boundary_power(ui: &Ui, outer: Rect, b: &Boundary) {
    let i = &b.waves;
    let s_inc = i.s_incident();
    let start = -b.spans.0;
    let top = (i.s_avg(start) / s_inc).max(1.0) * 1.15;
    let label = "net average power flow / incident";
    let plots = halves(ui, outer, b.spans, (0.0, top), label);
    let pal = plots[0].pal;
    for (plot, zs) in plots.iter().zip(&b.z) {
        plot.line(
            zs.iter().map(|&z| (z, i.s_avg(z) / s_inc)),
            Stroke::new(2.0, pal.mark),
        );
    }
    let [left, right] = &plots;
    left.hline_dashed(1.0, Stroke::new(1.0, pal.weak));
    let crossing = i.transmitted_fraction();
    right.dot(0.0, crossing, 3.5, pal.ink);
    right.boxed_text(
        right.pos(0.0, crossing) + vec2(8.0, -4.0),
        Align2::LEFT_BOTTOM,
        &format!("{} crosses the boundary", fmt::percent(crossing)),
        pal.ink,
    );
    left.boxed_text(
        left.pos(start, 1.0) + vec2(8.0, 3.0),
        Align2::LEFT_TOP,
        "incident alone = 1",
        pal.weak,
    );
    close(&plots);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The legend says so.
    #[test]
    fn without_loss_h_is_the_same_line_as_e() {
        for signal in [Signal::Sine, Signal::Pulse] {
            let mut st = MediaState {
                signal,
                medium: Material::new(4.0, 1.0, 0.0),
                ..Default::default()
            };
            // the pulse is inside by then
            st.clock.t = 6.0;
            let s = sample(&mut st);
            let off = s.e.iter().zip(&s.h).map(|(e, h)| (e - h).abs());
            assert!(off.fold(0.0, f64::max) < 1e-9, "{signal:?}");
            assert!(s.e.iter().any(|e| *e > 0.5), "{signal:?}");
        }
    }
}
