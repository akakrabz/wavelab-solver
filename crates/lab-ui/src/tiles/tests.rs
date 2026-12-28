use super::cheb::{PP, TESTS};
use super::*;
use crate::scene3d::{v3, Projection};
use egui::{Pos2, Rect};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const WAVE: f64 = 8.6e-3;
const LONG: Duration = Duration::from_secs(20);

fn square(side: f64) -> Patch {
    Patch {
        origin: [-0.5 * side, -0.5 * side, 0.0],
        across: [side, 0.0, 0.0],
        up: [0.0, side, 0.0],
    }
}

/// Seen from above, `side` metres fill a view of `px` points, `at` in its middle.
fn above(at: V3, side: f64, px: f32) -> View {
    let mut cam = Camera::new(at, -std::f32::consts::FRAC_PI_2, 0.0, 1.0);
    cam.pitch = std::f32::consts::FRAC_PI_2;
    cam.projection = Projection::Orthographic;
    let clip = Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(px));
    cam.set_viewport(clip);
    cam.distance = cam.scale_at_target() * side as f32 / px;
    View {
        lens: cam.lens(),
        clip,
        dense: 1.0,
    }
}

/// All of `square(0.12)`.
fn whole(px: f32) -> View {
    above(V3::ZERO, 0.12, px)
}

fn point(f: impl Fn([f64; 3]) -> C64 + Send + Sync + 'static) -> Field {
    Field {
        threads: 2,
        ..Field::new(move |p| p.iter().map(|p| f(*p)).collect())
    }
}

/// Until nothing is left to do.
fn settle(t: &mut Tiles, ctx: &egui::Context, view: View, scale: Scale) -> Counts {
    loop {
        t.update(ctx, view, scale);
        if !t.counts().busy {
            t.update(ctx, view, scale);
            return t.counts();
        }
        assert!(t.finish(LONG), "too slow");
    }
}

fn picture(field: Field, px: f32, scale: Scale) -> (Tiles, Counts) {
    let ctx = egui::Context::default();
    let mut t = Tiles::new("test");
    t.set(&ctx, 1, square(0.12), || field);
    let c = settle(&mut t, &ctx, whole(px), scale);
    (t, c)
}

/// Level of the smallest tiles.
fn finest(t: &Tiles) -> u8 {
    let s = t.show.as_ref().unwrap();
    s.tree.leaves().map(|k| k.level).max().unwrap()
}

/// Share of the picture with an error above one colour step, and the largest, in steps.
fn miss(
    n: usize,
    scale: &Scale,
    want: impl Fn(f64, f64) -> C64,
    got: impl Fn(f64, f64) -> Option<C64>,
) -> (f64, f64) {
    let (mut bad, mut all, mut worst) = (0, 0, 0.0f64);
    for k in 0..n * n {
        let u = ((k % n) as f64 + 0.5) / n as f64;
        let v = ((k / n) as f64 + 0.5) / n as f64;
        let w = want(u, v);
        if !w.re.is_finite() {
            continue;
        }
        // hidden where there is a field: wrong
        let g = got(u, v).filter(|g| g.re.is_finite());
        let e = g.map_or(99.0, |g| (g - w).norm() / scale.step(w.norm()));
        all += 1;
        bad += usize::from(e > 1.0);
        worst = worst.max(e);
    }
    (bad as f64 / all.max(1) as f64, worst)
}

/// Points a side of an even grid, drawn with straight lines between them as a texture is, that
/// leaves no more of the picture wrong than `share`.
fn even_grid(scale: &Scale, share: f64, f: &dyn Fn(f64, f64) -> C64) -> usize {
    let mut n = 32;
    while n < 1200 {
        let g: Vec<C64> = (0..n * n)
            .map(|k| {
                f(
                    (k % n) as f64 / (n - 1) as f64,
                    (k / n) as f64 / (n - 1) as f64,
                )
            })
            .collect();
        let read = |u: f64, v: f64| {
            let (x, y) = (u * (n - 1) as f64, v * (n - 1) as f64);
            let (i, j) = ((x as usize).min(n - 2), (y as usize).min(n - 2));
            let (a, b) = (x - i as f64, y - j as f64);
            let at = |i: usize, j: usize| g[j * n + i];
            let low = at(i, j) * (1.0 - a) + at(i + 1, j) * a;
            let high = at(i, j + 1) * (1.0 - a) + at(i + 1, j + 1) * a;
            Some(low * (1.0 - b) + high * b)
        };
        if miss(300, scale, f, read).0 <= share {
            return n;
        }
        n = n * 5 / 4;
    }
    n
}

fn wave_from(at: [f64; 3], p: [f64; 3]) -> C64 {
    let r = (0..3).map(|k| (p[k] - at[k]).powi(2)).sum::<f64>().sqrt();
    C64::from_polar(1e-3 / r, -std::f64::consts::TAU * r / WAVE)
}

/// Half a wavelength above a hard edge at y = 0, x > 0: the source, and an echo that ends.
fn near_edge(p: [f64; 3]) -> C64 {
    let own = wave_from([0.0043, 0.0043, 0.001], p);
    let echo = wave_from([0.0043, -0.0043, 0.001], p);
    // seen from the mirror, the edge spreads over a few degrees
    let light = 0.5 + 0.5 * ((p[0] + 0.3 * p[1]) / 0.004).tanh();
    own + echo * light
}

fn sixteen(p: [f64; 3]) -> C64 {
    let at = |i: usize| [(i as f64 - 7.5) * 0.5 * WAVE, -0.055, 0.002];
    (0..16).map(|i| wave_from(at(i), p)).sum()
}

fn on(patch: Patch, f: fn([f64; 3]) -> C64) -> impl Fn(f64, f64) -> C64 {
    move |u, v| f(patch.at(u, v))
}

/// Field evaluations against even grids with as much of the picture wrong.
#[test]
fn far_fewer_points_than_an_even_grid() {
    let level = |top: f64| Scale::Decibel { top, range: 40.0 };
    let linear = |top: f64| Scale::Linear { top };
    let (one, row) = ([0.0043, 0.0043, 0.001], [0.0, -0.055, 0.002]);
    type Case = (&'static str, fn([f64; 3]) -> C64, Scale, [f64; 3], f64);
    // a row of sources has no one centre: nothing gained by its phase, little lost
    let cases: [Case; 4] = [
        (
            "source at an edge, linear",
            near_edge,
            linear(0.1),
            one,
            0.6,
        ),
        ("source at an edge, 40 dB", near_edge, level(0.2), one, 0.6),
        ("16 sources, linear", sixteen, linear(0.3), row, 1.15),
        ("16 sources, 40 dB", sixteen, level(0.3), row, 1.15),
    ];
    for (name, f, scale, centre, most) in cases {
        let want = on(square(0.12), f);
        let (t, c) = picture(point(f).wavelength(WAVE), 800.0, scale);
        let (share, _) = miss(500, &scale, &want, |u, v| t.probe(u, v));
        assert!(share < 0.01, "{name}: {share}");
        let n = even_grid(&scale, share.max(1e-3), &want);
        assert!(n * n > 6 * c.points, "{name}: {n}², {c:?}");

        let (t, out) = picture(point(f).wavelength(WAVE).about(centre), 800.0, scale);
        let (share, _) = miss(500, &scale, &want, |u, v| t.probe(u, v));
        assert!(share < 0.01, "{name}, carrier out: {share}");
        let gain = out.points as f64 / c.points as f64;
        assert!(gain < most, "{name}, carrier out: {gain}");
    }
}

#[test]
fn a_quiet_field_stays_coarse() {
    let f = |_| C64::new(0.3, -0.2);
    let (t, c) = picture(point(f), 800.0, Scale::Linear { top: 1.0 });
    assert_eq!((c.tiles, c.points), (1, PP + TESTS));
    assert!((t.probe(0.3, 0.77).unwrap() - f([0.0; 3])).norm() < 1e-6);
}

/// A plate 1.6 mm thick and a can on it, between 40 kHz waves of different strength above and below.
fn board(p: [f64; 3]) -> bool {
    let plate = p[0].abs() < 0.03 && (-0.0016..0.0).contains(&p[1]);
    let can = (p[0] - 0.01).abs() < 0.00625 && (-0.001..0.0125).contains(&p[1]);
    plate || can
}

fn jump(p: [f64; 3]) -> C64 {
    if board(p) {
        return C64::new(f64::NAN, f64::NAN);
    }
    let near = wave_from([-0.02, 0.012, 0.003], p);
    // angle about the nearer edge of the plate, from its upper face round to its lower one
    let (x, y) = (p[0].abs() - 0.03, p[1] + 0.0008);
    let round = std::f64::consts::PI - y.atan2(x);
    near * (0.575 - 0.425 * ((round - 3.6) / 0.6).tanh())
}

#[test]
fn a_jump_at_a_body() {
    let scale = Scale::Decibel {
        top: 0.3,
        range: 40.0,
    };
    let want = on(square(0.12), jump);
    let (mut points, mut most) = (Vec::new(), 1e-3f64);
    let field = || point(jump).wavelength(WAVE);
    for field in [field().inside(board), field()] {
        let (t, c) = picture(field, 800.0, scale);
        let (share, _) = miss(500, &scale, &want, |u, v| t.probe(u, v));
        assert!(share < 0.01, "{share}");
        most = most.max(share);
        assert!(t.probe(0.5, 0.5 - 0.0008 / 0.12).is_none(), "in the plate");
        assert!(t.probe(0.5, 0.52).is_some());
        points.push(c.points);
    }
    let n = even_grid(&scale, most, &want);
    assert!(n * n > 6 * points[0], "{n}², {points:?}");
    assert!(points[0] < points[1], "{points:?}");
}

/// Values on both sides of every border, in colour steps.
fn seams(t: &Tiles, scale: &Scale) -> f64 {
    let s = t.show.as_ref().unwrap();
    let mut worst: f64 = 0.0;
    for k in s.tree.leaves() {
        for side in [0, 2] {
            let [a, b, c, d] = k.span(s.tree.first);
            for n in 0..23 {
                let x = (n as f64 + 0.5) / 23.0;
                let e = 1e-12;
                let ([u, v], [p, q]) = if side == 0 {
                    ([a - e, b + x * (d - b)], [a + e, b + x * (d - b)])
                } else {
                    ([a + x * (c - a), b - e], [a + x * (c - a), b + e])
                };
                if let (Some(f), Some(g)) = (t.probe(u, v), t.probe(p, q)) {
                    worst = worst.max((f - g).norm() / scale.step(f.norm()));
                }
            }
        }
    }
    worst
}

#[test]
fn no_seams() {
    for (f, scale) in [
        (near_edge as fn([f64; 3]) -> C64, Scale::Linear { top: 0.1 }),
        (
            near_edge,
            Scale::Decibel {
                top: 0.2,
                range: 40.0,
            },
        ),
        (sixteen, Scale::Linear { top: 0.05 }),
    ] {
        let (t, _) = picture(point(f), 800.0, scale);
        assert!(finest(&t) > 2);
        let worst = seams(&t, &scale);
        assert!(worst < 1e-3, "{worst}");
    }
}

#[test]
fn a_change_cancels_at_once() {
    let ctx = egui::Context::default();
    let mut t = Tiles::new("test");
    let calls = Arc::new([const { AtomicUsize::new(0) }; 2]);
    let field = |k: usize| {
        let calls = calls.clone();
        Field {
            threads: 2,
            batch: 32..=32,
            ..Field::new(move |p| {
                calls[k].fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(2));
                p.iter().map(|p| near_edge(*p)).collect()
            })
        }
    };
    let scale = Scale::Linear { top: 0.1 };
    let count = |k: usize| calls[k].load(Ordering::SeqCst);
    t.set(&ctx, 1, square(0.12), || field(0).wavelength(WAVE));
    t.update(&ctx, whole(800.0), scale);
    while count(0) < 60 {
        std::thread::sleep(Duration::from_millis(1));
        t.update(&ctx, whole(800.0), scale);
    }
    assert!(t.counts().tiles > 0 && !t.counts().old);
    t.set(&ctx, 2, square(0.12), || field(1).wavelength(WAVE));
    let before = count(0);
    t.update(&ctx, whole(800.0), scale);
    let c = t.counts();
    assert!(c.old && c.tiles > 0, "the old picture stays: {c:?}");
    settle(&mut t, &ctx, whole(800.0), scale);
    // the calls under way, no more
    assert!(count(0) <= before + 2, "{before} {}", count(0));
    assert!(count(1) > 60 && !t.counts().old);
    // someone drags: pictures still arrive
    let (mut shown, mut last, mut n) = (0, 0, 3);
    let begin = Instant::now();
    while shown < 5 {
        t.set(&ctx, n, square(0.12), || field(1).wavelength(WAVE));
        std::thread::sleep(Duration::from_millis(12));
        t.update(&ctx, whole(800.0), scale);
        let epoch = t.show.as_ref().unwrap().epoch;
        shown += usize::from(epoch != last);
        (last, n) = (epoch, n + 1);
        assert!(begin.elapsed() < LONG, "{shown} pictures in {n} frames");
    }
}

#[test]
fn no_work_while_nothing_changes() {
    let ctx = egui::Context::default();
    let mut t = Tiles::new("test");
    let scale = Scale::Linear { top: 0.1 };
    let lut: Vec<Color32> = (0..=255).map(Color32::from_gray).collect();
    let made = AtomicBool::new(false);
    let frame = |t: &mut Tiles, phase: f64| {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            t.set(ui.ctx(), 1, square(0.12), || {
                assert!(!made.swap(true, Ordering::Relaxed), "made once");
                point(near_edge).wavelength(WAVE)
            });
            t.update(ui.ctx(), whole(600.0), scale);
            let tone = Tone::Wave {
                lut: &lut,
                top: 0.1,
                phase,
            };
            t.paint(ui.ctx(), &tone);
        });
        let sent = std::mem::take(&mut out.textures_delta.set);
        let still = out
            .viewport_output
            .values()
            .all(|v| v.repaint_delay == Duration::MAX);
        out.drop_without_applying_deltas();
        let mine = |d: &egui::epaint::ImageDelta| d.image.width() * d.image.height();
        (sent.values().flatten().map(mine).max().unwrap_or(0), still)
    };
    frame(&mut t, 0.3);
    while t.counts().busy {
        t.finish(LONG);
        frame(&mut t, 0.3);
    }
    let c = t.counts();
    for _ in 0..4 {
        frame(&mut t, 0.3);
    }
    let (sent, still) = frame(&mut t, 0.3);
    assert!(sent == 0 && still, "{sent} {still}");
    // the phase moves: colours only
    let (sent, _) = frame(&mut t, 0.4);
    assert!(sent > 300_000, "{sent}");
    assert_eq!(t.counts(), c);
}

/// Closer in: new detail in sight only; back out: nothing new.
#[test]
fn zoom_refines_what_is_in_sight() {
    let ctx = egui::Context::default();
    let scale = Scale::Linear { top: 1.0 };
    // a small picture: tiles stop at its picture elements
    let (mut t, _) = picture(point(near_edge), 60.0, scale);
    let far = finest(&t);
    // the source fills the view
    let (lo, hi) = (0.508, 0.563);
    let at = (0.12 * (0.5 * (lo + hi) - 0.5)) as f32;
    let close = above(v3(at, at, 0.0), 0.12 * (hi - lo), 500.0);
    let near = settle(&mut t, &ctx, close, scale);
    assert!(finest(&t) > far, "{near:?} {far}");
    let s = t.show.as_ref().unwrap();
    for k in s.tree.leaves().filter(|k| k.level > far) {
        let [a, b, c, d] = k.up(1).span(s.tree.first);
        assert!(c > lo && a < hi && d > lo && b < hi, "{k:?}");
    }
    assert!(
        t.canvas.part([0.0, 0.0, 0.3, 1.0]).is_none(),
        "only what is in sight"
    );
    let back = settle(&mut t, &ctx, whole(60.0), scale);
    assert_eq!(back.points, near.points);
    assert!(t.canvas.part([0.0, 0.0, 0.3, 1.0]).is_some());
}

/// Colours of the texture against the field itself.
#[test]
fn colours_are_right() {
    let ctx = egui::Context::default();
    let level = Scale::Decibel {
        top: 0.2,
        range: 40.0,
    };
    let wave = Scale::Linear { top: 0.1 };
    for (scale, carrier) in [(wave, false), (level, false), (wave, true)] {
        let mut field = point(near_edge).wavelength(WAVE);
        if carrier {
            field = field.about([0.0043, 0.0043, 0.001]);
        }
        let (mut t, _) = picture(field, 700.0, scale);
        let lut: Vec<Color32> = (0..=255).map(Color32::from_gray).collect();
        let phase = 0.8;
        let tone = match scale {
            Scale::Linear { top } => Tone::Wave {
                lut: &lut,
                top,
                phase,
            },
            Scale::Decibel { top, range } => Tone::Level {
                lut: &lut,
                top,
                range,
            },
        };
        t.paint(&ctx, &tone);
        let (img, [w, h]) = (t.canvas.image(), t.canvas.size());
        assert!(
            (700..703).contains(&w) && (700..703).contains(&h),
            "{w} {h}"
        );
        let f = on(square(0.12), near_edge);
        let (mut off, mut worst) = (0, 0);
        for (k, c) in img.pixels.iter().enumerate() {
            let p = f(
                ((k % w) as f64 + 0.5) / w as f64,
                ((k / w) as f64 + 0.5) / h as f64,
            );
            let x = match scale {
                Scale::Linear { top } => 0.5 + 0.5 * (p * C64::from_polar(1.0, phase)).re / top,
                Scale::Decibel { top, range } => 1.0 + 20.0 * (p.norm() / top).log10() / range,
            };
            let want = (255.0 * x.clamp(0.0, 1.0)).round() as i32;
            let d = (want - c.r() as i32).abs();
            off += usize::from(d > 1);
            worst = worst.max(d);
        }
        let share = off as f64 / (w * h) as f64;
        assert!(share < 0.01 && worst < 12, "{share} {worst}");
    }
}
