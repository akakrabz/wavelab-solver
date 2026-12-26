//! The mesher against exact volumes, on many scenes.

use parts::{mesh, norm, refine_from, sub, Detail, Mesh, Part, Port, Scene, Shape, Spot, V3};
use std::f64::consts::PI;
use std::sync::Arc;

const MM: f64 = 1e-3;

/// Smallest angle in degrees, and the share of triangles with one below 20.
fn angles(m: &Mesh) -> (f64, f64) {
    let all: Vec<f64> = (0..m.triangles.len()).map(|t| m.least_angle(t)).collect();
    let few = all.iter().filter(|a| a.to_degrees() < 20.0).count();
    let least = all.iter().copied().fold(f64::INFINITY, f64::min);
    (least.to_degrees(), few as f64 / all.len() as f64)
}

fn middle(m: &Mesh, t: usize) -> V3 {
    let [a, b, c] = m.corners(t);
    [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0)
}

#[test]
fn ten_rounds_round_a_port_keep_the_angles() {
    let scene = Scene::bat16();
    let mut m = mesh(&scene, &Detail::even(4.0 * MM)).unwrap();
    let port = scene.place(&scene.ports[3]).0;
    let volume = m.volume();
    let area = m.whole_area();
    for round in 0..10 {
        let reach = 2.0 * MM * 0.6f64.powi(round);
        let marked: Vec<bool> = (0..m.triangles.len())
            .map(|t| {
                let near = m.corners(t).iter().any(|&p| norm(sub(p, port)) < reach);
                near || norm(sub(middle(&m, t), port)) < reach
            })
            .collect();
        let old = m.clone();
        let (new, from) = refine_from(&scene, &m, &marked, 100_000).unwrap();
        assert_eq!(from.len(), new.nodes.len());
        for (i, &[a, b]) in from.iter().enumerate() {
            let [p, q] = [a, b].map(|v| old.nodes[v as usize]);
            let half = [0, 1, 2].map(|k| 0.5 * (p[k] + q[k]));
            assert!(norm(sub(new.nodes[i], half)) <= 0.08 * norm(sub(p, q)) + 1e-4 * MM);
        }
        m = new;
        let (least, few) = angles(&m);
        eprintln!(
            "round {round}: {} triangles, {least:.1} {few:.4}",
            m.triangles.len()
        );
        assert!(least > 18.0);
    }
    assert!((m.volume() / volume - 1.0).abs() < 1e-5);
    assert!((m.whole_area() / area - 1.0).abs() < 1e-3);
}

/// Reproducible numbers from 0 to 1 (SplitMix64).
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    }
    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.roll()
    }
}

/// Exact volume; round corners of the board and the parts' own shapes.
fn volume(s: &Scene) -> f64 {
    let one = |p: &Part| match &p.shape {
        Shape::Board {
            width,
            depth,
            thickness,
            corner,
            ..
        } => (width * depth - (4.0 - PI) * corner * corner) * thickness,
        Shape::Block {
            width,
            depth,
            height,
        } => width * depth * height,
        Shape::Can { diameter, height } => PI * diameter * diameter / 4.0 * height,
        Shape::Body { surface, scale, .. } => surface.volume() * scale.powi(3),
    };
    s.parts.iter().filter(|p| p.on).map(one).sum()
}

/// Exact surface without the hidden faces of what stands on the board.
fn surface(s: &Scene) -> f64 {
    let one = |p: &Part| match p.shape {
        Shape::Board {
            width,
            depth,
            thickness,
            corner,
            ..
        } => {
            let flat = width * depth - (4.0 - PI) * corner * corner;
            2.0 * flat + (2.0 * (width + depth) - (8.0 - 2.0 * PI) * corner) * thickness
        }
        Shape::Block {
            width,
            depth,
            height,
        } => {
            let ends = if p.lift > 0.0 { 2.0 } else { 0.0 };
            2.0 * (width + depth) * height + ends * width * depth
        }
        Shape::Can { diameter, height } => {
            let ends = if p.lift > 0.0 { 2.0 } else { 0.0 };
            PI * diameter * height + ends * PI * diameter * diameter / 4.0
        }
        Shape::Body { .. } => 0.0,
    };
    s.parts.iter().filter(|p| p.on).map(one).sum()
}

/// Does the part lie within the outline of the board, taken without its round corners?
fn inside(s: &Scene, p: &Part) -> bool {
    let Shape::Board {
        width,
        depth,
        corner,
        ..
    } = s.parts[0].shape
    else {
        return true;
    };
    let (w, d) = match p.shape {
        Shape::Block { width, depth, .. } => (width / 2.0, depth / 2.0),
        Shape::Can { diameter, .. } => (diameter / 2.0, diameter / 2.0),
        _ => return true,
    };
    let (sin, cos) = p.turn.sin_cos();
    [[-w, -d], [-w, d], [w, d], [w, -d]].iter().all(|[x, y]| {
        let (x, y) = (p.x + cos * x - sin * y, p.y + sin * x + cos * y);
        let (sin, cos) = s.parts[0].turn.sin_cos();
        let (x, y) = (cos * x + sin * y, cos * y - sin * x);
        x.abs() < width / 2.0 - corner && y.abs() < depth / 2.0 - corner
    })
}

fn random_scene(dice: &mut Dice) -> Scene {
    let board = Shape::Board {
        width: dice.between(20.0, 60.0) * MM,
        depth: dice.between(15.0, 40.0) * MM,
        thickness: dice.between(0.6, 3.0) * MM,
        corner: if dice.roll() < 0.5 {
            0.0
        } else {
            dice.between(0.5, 5.0) * MM
        },
        outline: Vec::new(),
    };
    let mut scene = Scene {
        parts: vec![Part::new("board", board, 0.0, 0.0)],
        ports: Vec::new(),
    };
    scene.parts[0].turn = if dice.roll() < 0.5 {
        0.0
    } else {
        dice.between(-3.0, 3.0)
    };
    for i in 0..(1.0 + 7.0 * dice.roll()) as usize {
        let shape = if dice.roll() < 0.5 {
            Shape::Can {
                diameter: dice.between(1.0, 12.0) * MM,
                height: dice.between(0.5, 15.0) * MM,
            }
        } else {
            Shape::Block {
                width: dice.between(0.6, 12.0) * MM,
                depth: dice.between(0.6, 12.0) * MM,
                height: dice.between(0.4, 8.0) * MM,
            }
        };
        let (x, y) = (dice.between(-25.0, 25.0), dice.between(-18.0, 18.0));
        let mut part = Part::new(&format!("u{i}"), shape, x * MM, y * MM);
        part.turn = if dice.roll() < 0.3 {
            0.0
        } else {
            dice.between(-3.0, 3.0)
        };
        part.bottom = dice.roll() < 0.4;
        if dice.roll() < 0.2 {
            part.lift = dice.between(0.2, 3.0) * MM;
        }
        // Keep it only if it fits, which the mesher itself decides.
        scene.parts.push(part);
        if mesh(&scene, &Detail::even(6.0 * MM)).is_err() {
            scene.parts.pop();
        }
    }
    scene
}

#[test]
fn many_random_scenes_are_closed_and_right() {
    let mut dice = Dice(7);
    let (mut worst, mut sharpest) = (0.0f64, 90.0f64);
    let (mut slim, mut over) = (0.0f64, 0);
    for i in 0..25 {
        let scene = random_scene(&mut dice);
        let mut detail = Detail::even(dice.between(1.2, 4.0) * MM);
        if i % 3 == 0 {
            detail.edges = Some(0.4 * detail.size);
        }
        let m = match mesh(&scene, &detail) {
            Ok(m) => m,
            Err(e) => panic!("scene {i}: {e}\n{scene:#?}"),
        };
        let off = (m.volume() / volume(&scene) - 1.0).abs();
        let skin = (m.whole_area() / surface(&scene) - 1.0).abs();
        let (least, few) = angles(&m);
        worst = worst.max(off);
        sharpest = sharpest.min(least);
        slim = slim.max(few);
        // Cans over the edge are not widened, so their volume is a little low.
        let inside = scene.parts[1..]
            .iter()
            .all(|p| p.lift > 0.0 || inside(&scene, p));
        over += usize::from(!inside);
        let most = if inside { 2e-3 } else { 2e-2 };
        assert!(off < most, "scene {i}: volume off by {off}\n{scene:#?}");
        assert!(!inside || skin < 1e-2, "scene {i}: area off by {skin}");
        assert!(
            m.longest() <= detail.size * (1.0 + 1e-9),
            "scene {i}: {}",
            m.longest()
        );
        if few > 0.0 {
            eprintln!(
                "scene {i}: {least:.1} degrees, {few:.4} of {}",
                m.triangles.len()
            );
        }
    }
    assert!(over > 5);
    eprintln!(
        "{over} over the edge, volume within {worst:.1e}, angle {sharpest:.1}, slim {slim:.4}"
    );
    // Outlines that cross at 3 degrees leave a triangle of 3 degrees between them.
    assert!(sharpest > 2.0 && slim < 0.002);
}

#[test]
fn refining_everything_comes_closer_to_the_circle() {
    let mut scene = Scene::bat16();
    scene.parts[1].bottom = true;
    let mut m = mesh(&scene, &Detail::even(5.0 * MM)).unwrap();
    let board = |m: &Mesh| m.volume() - 3.0 * PI * (6.25 * MM).powi(2) * 20.0 * MM;
    let right = (130.0 * 85.0 - (4.0 - PI) * 4.0) * 1.6 * MM.powi(3);
    let before = (board(&m) / right - 1.0).abs();
    for _ in 0..2 {
        let all = vec![true; m.triangles.len()];
        m = refine_from(&scene, &m, &all, 200_000).unwrap().0;
    }
    let after = (board(&m) / right - 1.0).abs();
    eprintln!(
        "{} triangles, board {before:e} then {after:e}, {:?}",
        m.triangles.len(),
        angles(&m)
    );
    assert!(after < before / 5.0);
    assert!(angles(&m).0 > 18.0);
}

fn board(width: f64, depth: f64) -> Part {
    let shape = Shape::Board {
        width: width * MM,
        depth: depth * MM,
        thickness: 1.6 * MM,
        corner: 0.0,
        outline: Vec::new(),
    };
    Part::new("board", shape, 0.0, 0.0)
}

fn can(name: &str, diameter: f64, height: f64, x: f64, y: f64) -> Part {
    let shape = Shape::Can {
        diameter: diameter * MM,
        height: height * MM,
    };
    Part::new(name, shape, x * MM, y * MM)
}

fn block(name: &str, size: [f64; 3], x: f64, y: f64) -> Part {
    let [width, depth, height] = size.map(|s| s * MM);
    let shape = Shape::Block {
        width,
        depth,
        height,
    };
    Part::new(name, shape, x * MM, y * MM)
}

fn scene(parts: Vec<Part>) -> Scene {
    Scene {
        parts,
        ports: Vec::new(),
    }
}

fn port(x: f64, y: f64) -> Port {
    Port {
        name: "m1".into(),
        x: x * MM,
        y: y * MM,
        radius: 0.5 * MM,
        bottom: false,
    }
}

/// A closed box from a file, with its base at z = `base`, in units of 1 mm.
fn body(name: &str, base: f64, x: f64, y: f64) -> Part {
    let mut s = scene(vec![block("b", [4.0, 3.0, 2.0], 0.0, 0.0)]);
    s.parts[0].lift = 1.0 * MM;
    let mut m = mesh(&s, &Detail::even(1.0 * MM)).unwrap();
    for p in &mut m.nodes {
        *p = [p[0] / MM, p[1] / MM, p[2] / MM - 1.0 + base];
    }
    let shape = Shape::Body {
        surface: Arc::new(m),
        file: "box.step".into(),
        scale: MM,
    };
    Part::new(name, shape, x * MM, y * MM)
}

fn good(s: &Scene, d: &Detail) -> Mesh {
    let m = mesh(s, d).unwrap();
    let (least, few) = angles(&m);
    let off = m.volume() / volume(s) - 1.0;
    eprintln!(
        "{} triangles, {least:.1} degrees, {few:.4}, volume {off:.1e}",
        m.triangles.len()
    );
    assert!(m.longest() <= d.size * (1.0 + 1e-9));
    m
}

#[test]
fn close_parts_get_small_triangles_between_them() {
    for gap in [1.0, 0.2, 0.03] {
        // two cans, a can at the edge, two parallel blocks, a turned block with its corner near
        let mut s = scene(vec![
            board(60.0, 40.0),
            can("c1", 12.0, 10.0, -20.0, 0.0),
            can("c2", 12.0, 10.0, -8.0 + gap, 0.0),
            can("c3", 6.0, 5.0, 27.0 - gap, -10.0),
            block("u1", [10.0, 4.0, 1.0], 10.0, 5.0),
            block("u2", [10.0, 4.0, 1.0], 10.0, 9.0 + gap),
            block("u3", [2.0, 2.0, 1.0], 10.0, 3.0 - gap - 2f64.sqrt()),
        ]);
        s.parts[6].turn = PI / 4.0;
        let m = good(&s, &Detail::even(3.0 * MM));
        assert!((m.volume() / volume(&s) - 1.0).abs() < 1e-9);
        assert!(angles(&m).0 > 20.0);
    }
}

#[test]
fn growth_and_spots_are_kept() {
    let mut s = scene(vec![board(60.0, 40.0)]);
    s.ports.push(port(5.0, 3.0));
    let detail = Detail::even(4.0 * MM).at_ports(&s, 0.1 * MM);
    let m = good(&s, &detail);
    let at = s.place(&s.ports[0]).0;
    let mut near = 0;
    for t in 0..m.triangles.len() {
        let c = m.corners(t);
        let long = (0..3).map(|k| norm(sub(c[k], c[(k + 1) % 3])));
        let long = long.fold(0.0, f64::max);
        let d = c
            .iter()
            .map(|&p| norm(sub(p, at)))
            .fold(f64::INFINITY, f64::min);
        if d < 0.4 * MM {
            assert!(long <= 0.1001 * MM + 0.4 * 0.1 * MM, "{long}");
            near += 1;
        }
        if m.normal(t)[2] > 0.5 {
            assert!(long < 0.2 * MM + 0.55 * d, "{long} at {d}");
        }
    }
    assert!(near > 100);
    // the other face knows nothing of the port
    let below = (0..m.triangles.len())
        .filter(|&t| m.normal(t)[2] < -0.5)
        .count();
    assert!(below < 700, "{below}");

    let edges = Detail {
        edges: Some(0.3 * MM),
        spots: vec![Spot {
            at: [0.0; 3],
            radius: 1.0 * MM,
            size: 0.5 * MM,
        }],
        ..Detail::even(4.0 * MM)
    };
    let mut s = scene(vec![board(60.0, 40.0), can("c1", 10.0, 9.0, -15.0, 0.0)]);
    s.parts.push(block("u1", [5.0, 8.0, 3.0], 15.0, 0.0));
    let m = good(&s, &edges);
    // along the rim of the can and of the board, but not where the can meets the board
    let along = |z: f64, r: f64| {
        let on = |p: V3| {
            (p[2] - z).abs() < 1e-9 && ((p[0] + 15.0 * MM).hypot(p[1]) - r).abs() < 0.15 * MM
        };
        let mut longest: f64 = 0.0;
        for t in 0..m.triangles.len() {
            let c = m.corners(t);
            for k in 0..3 {
                let (a, b) = (c[k], c[(k + 1) % 3]);
                if on(a) && on(b) {
                    longest = longest.max(norm(sub(a, b)));
                }
            }
        }
        longest
    };
    assert!(along(9.0 * MM, 5.0 * MM) <= 0.3 * MM);
    assert!(along(0.0, 5.0 * MM) > 0.6 * MM);
}

#[test]
fn free_outlines() {
    // an L, given clockwise and with a doubled corner
    let l = vec![
        [-0.5, -0.5],
        [-0.5, 0.5],
        [0.0, 0.5],
        [0.0, 0.0],
        [0.5, 0.0],
        [0.5, 0.0],
        [0.5, -0.5],
    ];
    // a disc cut into 90 pieces
    let disc: Vec<[f64; 2]> = (0..90)
        .map(|i| f64::from(i) / 90.0 * 2.0 * PI)
        .map(|t| [0.5 * t.cos(), 0.5 * t.sin()])
        .collect();
    // two halves joined by a neck 0.5 mm wide, slot 0.4 mm
    let neck = vec![
        [-0.5, -0.5],
        [-0.01, -0.5],
        [-0.01, 0.4875],
        [0.0, 0.4875],
        [0.0, -0.5],
        [0.5, -0.5],
        [0.5, 0.5],
        [-0.5, 0.5],
    ];
    let disc_area = 0.5 * 90.0 * 0.25 * (2.0 * PI / 90.0).sin();
    for (outline, area, turn) in [
        (l, 0.75, 0.3),
        (disc, disc_area, 0.0),
        (neck, 1.0 - 0.01 * 0.9875, 0.0),
    ] {
        let mut s = scene(vec![board(40.0, 40.0), can("c1", 3.0, 5.0, -9.0, -9.0)]);
        s.parts[0].turn = turn;
        if let Shape::Board { outline: o, .. } = &mut s.parts[0].shape {
            *o = outline;
        }
        let m = mesh(&s, &Detail::even(2.0 * MM)).unwrap();
        let right = area * 1600.0 * 1.6 * MM.powi(3) + PI * 2.25 * 5.0 * MM.powi(3);
        let (least, few) = angles(&m);
        eprintln!(
            "{} triangles, {least:.1} degrees, off {:.1e}",
            m.triangles.len(),
            m.volume() / right - 1.0
        );
        assert!((m.volume() / right - 1.0).abs() < 3e-3);
        assert!(least > 20.0 && few == 0.0);
    }
}

#[test]
fn bodies_from_files() {
    let mut below = body("j2", -1.0, 0.0, 0.0);
    below.bottom = true;
    below.lift = 3.0 * MM;
    // one by itself, one on each face, one over the edge
    for (parts, low, high) in [
        (vec![body("j1", 0.0, 0.0, 0.0)], 0.0, 2.0),
        (
            vec![board(30.0, 20.0), body("j1", 0.0, 0.0, 0.0)],
            -1.6,
            2.1,
        ),
        (vec![board(30.0, 20.0), below], -5.6, 0.0),
        (
            vec![board(30.0, 20.0), body("j1", 0.0, 14.0, 0.0)],
            -1.6,
            2.1,
        ),
    ] {
        let s = scene(parts);
        let m = mesh(&s, &Detail::even(3.0 * MM)).unwrap();
        assert!((m.volume() / volume(&s) - 1.0).abs() < 1e-9);
        let z = |f: fn(f64, f64) -> f64| m.nodes.iter().map(|p| p[2] / MM).reduce(f).unwrap();
        assert!((z(f64::min) - low).abs() < 1e-6 && (z(f64::max) - high).abs() < 1e-6);
    }
}

#[test]
fn errors_name_the_parts() {
    let fails = |s: &Scene, d: &Detail, words: &[&str]| {
        let Err(e) = mesh(s, d) else {
            panic!("should fail with {words:?}");
        };
        eprintln!("{e}");
        for w in words {
            assert!(e.contains(w), "{e}: no {w}");
        }
    };
    let even = Detail::even(2.0 * MM);
    let with = |more: Vec<Part>| {
        let mut parts = vec![board(60.0, 40.0)];
        parts.extend(more);
        scene(parts)
    };
    fails(&scene(Vec::new()), &even, &["no part"]);
    let two = with(vec![
        can("c1", 10.0, 5.0, 0.0, 0.0),
        can("c2", 10.0, 5.0, 9.0, 0.0),
    ]);
    fails(&two, &even, &["c1", "c2", "overlap", "1.00 mm"]);
    let two = with(vec![
        can("c1", 10.0, 5.0, 0.0, 0.0),
        block("u1", [2.0, 2.0, 2.0], 6.0, 0.0),
    ]);
    fails(&two, &even, &["c1", "u1", "touch"]);
    let inside = with(vec![
        can("c1", 10.0, 5.0, 0.0, 0.0),
        block("u1", [2.0, 2.0, 2.0], 1.0, 0.0),
    ]);
    fails(&inside, &even, &["c1", "u1", "overlap"]);
    let crossed = with(vec![
        block("u1", [20.0, 2.0, 2.0], 0.0, 0.0),
        block("u2", [2.0, 20.0, 2.0], 0.0, 0.0),
    ]);
    fails(&crossed, &even, &["u1", "u2", "overlap"]);
    for part in [
        can("c1", 10.0, 5.0, 25.0, 0.0),
        can("c1", 10.0, 5.0, 35.0, 0.0),
        block("c1", [10.0, 5.0, 2.0], 35.0, 0.0),
    ] {
        fails(
            &with(vec![part]),
            &even,
            &["c1", "touches the edge", "0.10 mm"],
        );
    }
    fails(
        &with(vec![can("c1", 10.0, 0.0, 0.0, 0.0)]),
        &even,
        &["c1.height", "more than 0"],
    );
    fails(
        &with(vec![can("c1", -1.0, 1.0, 0.0, 0.0)]),
        &even,
        &["c1.diameter", "-1.00 mm"],
    );
    fails(
        &with(vec![can("c1", f64::NAN, 1.0, 0.0, 0.0)]),
        &even,
        &["c1.diameter"],
    );
    fails(&with(vec![board(5.0, 5.0)]), &even, &["both boards"]);
    fails(
        &with(vec![body("j1", -1.0, 0.0, 0.0)]),
        &even,
        &["j1", "board", "cut into"],
    );
    fails(
        &with(vec![
            can("c1", 10.0, 5.0, 0.0, 0.0),
            body("j1", 0.1, 0.0, 0.0),
        ]),
        &even,
        &["j1", "c1", "cut into"],
    );
    fails(
        &with(vec![body("j2", 0.0, 0.0, 0.0), body("j1", 0.0, 3.0, 0.0)]),
        &even,
        &["j1", "j2", "cut into"],
    );
    let mut s = with(vec![can("c1", 10.0, 5.0, 0.0, 0.0)]);
    s.ports.push(port(5.2, 0.0));
    fails(&s, &even, &["m1", "under c1"]);
    s.ports[0].x = 29.8 * MM;
    fails(&s, &even, &["m1", "0.30 mm over the edge"]);
    s.parts.push(body("j1", 0.0, -15.0, 0.0));
    s.ports[0].x = -15.0 * MM;
    fails(&s, &even, &["m1", "under j1"]);
    s.ports[0].bottom = true;
    assert!(mesh(&s, &even).is_ok());
    fails(&s, &Detail::even(0.0), &["more than 0"]);
    fails(&s, &Detail::even(0.05 * MM), &["200000 triangles", "0.05"]);
    s.parts[0].on = false;
    assert!(mesh(&s, &even).is_ok());
}

#[test]
fn extreme_sizes() {
    // triangles larger than the board, a very thin and a very thick board, a pin, a wire, a coin
    good(&scene(vec![board(10.0, 5.0)]), &Detail::even(1.0));
    let mut s = scene(vec![board(60.0, 40.0)]);
    s.parts[0].name = "thin".into();
    for t in [0.1, 80.0] {
        assert!(s.set("thin.thickness", t * MM));
        good(&s, &Detail::even(4.0 * MM));
    }
    let s = scene(vec![
        board(130.0, 85.0),
        can("pin", 0.3, 10.0, 0.0, 0.0),
        can("coin", 20.0, 0.1, 30.0, 0.0),
        block("wire", [40.0, 0.2, 0.2], -30.0, 10.0),
    ]);
    let m = good(&s, &Detail::even(5.0 * MM));
    assert!(angles(&m).0 > 15.0);
    // a fine spot of 2 µm
    let mut fine = Detail::even(5.0 * MM);
    fine.spots.push(Spot {
        at: [0.05, 0.02, 0.0],
        radius: 0.0,
        size: 2e-6,
    });
    good(&scene(vec![board(130.0, 85.0)]), &fine);
}

#[test]
fn parts_over_the_edge_of_the_board() {
    let round = |r: f64| {
        let mut b = board(40.0, 30.0);
        if let Shape::Board { corner, .. } = &mut b.shape {
            *corner = r * MM;
        }
        b
    };
    let turned = |mut p: Part, t: f64| {
        p.turn = t;
        p
    };
    let below = |mut p: Part| {
        p.bottom = true;
        p
    };
    let u = |size, x, y| block("u1", size, x, y);
    let cases = [
        (
            "over one edge",
            vec![round(0.0), u([8.0, 6.0, 3.0], 19.0, 2.0)],
        ),
        (
            "below, turned",
            vec![
                round(0.0),
                below(turned(u([8.0, 6.0, 3.0], 19.0, 2.0), 0.4)),
            ],
        ),
        (
            "over a corner",
            vec![round(0.0), u([8.0, 6.0, 3.0], 19.0, 14.0)],
        ),
        (
            "over a round corner",
            vec![round(4.0), u([8.0, 6.0, 3.0], 17.0, 12.0)],
        ),
        ("flush", vec![round(3.0), u([8.0, 6.0, 3.0], 16.0, 2.0)]),
        (
            "nearly flush",
            vec![round(3.0), u([8.0, 6.0, 3.0], 16.03, 2.0)],
        ),
        (
            "flush on two sides",
            vec![round(0.0), u([8.0, 6.0, 3.0], 16.0, 12.0)],
        ),
        (
            "the whole edge",
            vec![round(0.0), u([8.0, 30.0, 3.0], 16.0, 0.0)],
        ),
        (
            "wider than the board",
            vec![round(0.0), u([8.0, 40.0, 3.0], 5.0, 0.0)],
        ),
        (
            "covers the board",
            vec![round(2.0), u([50.0, 40.0, 3.0], 0.0, 0.0)],
        ),
        (
            "beside the board",
            vec![round(0.0), u([8.0, 6.0, 3.0], 26.0, 0.0)],
        ),
        (
            "both faces",
            vec![
                round(0.0),
                u([8.0, 6.0, 3.0], 19.0, 2.0),
                below(block("u2", [6.0, 8.0, 2.0], 19.0, 1.0)),
                block("u3", [6.0, 4.0, 2.0], 19.0, -5.0),
            ],
        ),
        ("a can", vec![round(0.0), can("c1", 8.0, 5.0, 18.0, 0.0)]),
        (
            "a can, a little",
            vec![round(0.0), can("c1", 8.0, 5.0, 16.1, 0.0)],
        ),
        (
            "a can on a round corner",
            vec![round(4.0), can("c1", 8.0, 5.0, 17.0, 12.0)],
        ),
    ];
    let mut wrong = 0;
    for (name, parts) in cases {
        let s = scene(parts);
        for size in [2.5, 0.9] {
            let detail = Detail {
                edges: (size < 1.0).then_some(0.5 * MM),
                ..Detail::even(size * MM)
            };
            let m = match mesh(&s, &detail) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("{name}: {e}");
                    wrong += 1;
                    continue;
                }
            };
            let (least, few) = angles(&m);
            // round corners of the board have their nodes on the arc, so its volume is a bit low
            let off = m.volume() / volume(&s) - 1.0;
            let count = m.triangles.len();
            eprintln!("{name}: {count} triangles, {least:.1} degrees, {few:.4}, volume {off:.1e}");
            let near = if name.contains("can") { 2e-2 } else { 1.5e-3 };
            let marked: Vec<bool> = (0..count).map(|t| t % 7 == 0).collect();
            let finer = refine_from(&s, &m, &marked, 100_000).unwrap().0;
            let good = off.abs() < near
                && m.longest() <= detail.size * (1.0 + 1e-9)
                && few < 0.01
                && angles(&finer).0 > 0.5 * least;
            if !good {
                eprintln!(
                    "  WRONG: longest {}, finer {}",
                    m.longest(),
                    angles(&finer).0
                );
            }
            wrong += usize::from(!good);
        }
    }
    assert_eq!(wrong, 0);
}
