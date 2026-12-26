#!/usr/bin/env python3
"""Compare the sound solver with exact answers and with an independent wave simulation.

    scripts/check-acoustics.py [PROGRAM] [--quick] [--case NAME]

PROGRAM is the example `acoustic-cases`; without it, target/debug/examples or target/release/examples. Build it with
`cargo build -p mic-array --example acoustic-cases`. Prints one line per comparison and leaves with exit code 1 if any is
off. --quick (under a minute on an idle machine) takes coarse meshes and leaves out the cut-out board. Needs numpy and scipy.

The exact answers are in pilots/acoustics/exact.py: rigid sphere (plane wave, point source on and near it, vibrating cap),
round piston in an endless wall, mirror image over a wall, two monopoles. The fields of the cut-out board come from the
time-domain simulation pilots/acoustics/wave.c and are kept in cutout.npz, right to about 0.05 dB rms and 0.2 dB worst.

Each line gives the difference in level (dB) and phase (degrees), rms and worst, over all directions or points where the level
is within 25 dB of its maximum. `limit` is the rms and worst difference in dB allowed on the mesh used here, about 1.5 times what a
sound solver of this order showed on it; `goal` says whether 0.1 dB rms (exact answers) or 0.5 dB rms (wave simulation, within
10 dB of the maximum) is met. A sharp edge sends sound back, so a finite plate only stands for an endless wall if little
sound runs along it: the piston has ka = 3.83 and the ring of points k r = 2.40, whose sound along the plate is zero.
"""
import argparse, pathlib, sys, time
import numpy as np

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "pilots/acoustics"))
import exact, solver, wave  # noqa: E402

MM, PI = 1e-3, np.pi
F0 = 40e3
K = exact.wave(F0)
ROWS = []


def row(case, what, got, want, limit, goal=0.1, within=25.0):
    v = wave.compare(np.ravel(got), np.ravel(want), within)
    n = int(np.sum(np.abs(want) > np.abs(want).max() * 10 ** (-within / 20)))
    bad = not (v[0] <= limit[0] and v[1] <= limit[1])
    ROWS.append((case, bad, v[0] > goal))
    print(f"{'FAIL' if bad else 'ok  '}  {case:8} {what:47} {n:4} compared, {v[0]:6.3f} dB rms {v[1]:6.3f} worst, {v[2]:5.2f}° rms {v[3]:6.2f}° worst"
          f"   limit {limit[0]:g} / {limit[1]:g}   goal {'missed' if v[0] > goal else 'met'}", flush=True)


def number(case, what, got, want, limit, goal=None):
    off = abs(got / want - 1)
    goal = goal or limit
    ROWS.append((case, off > limit, off > goal))
    print(f"{'FAIL' if off > limit else 'ok  '}  {case:8} {what:47} {got:.6g}, should be {want:.6g}: {off * 100:.2f} % off   limit {limit * 100:g} %"
          f"   goal {'missed' if off > goal else 'met'}", flush=True)


def job(prog, case, j):
    r = solver.run(dict(j, frequency=F0), prog)
    print(f"-- {case}: {r['nodes']} points, longest edge {r['longest'] / MM:.2f} mm ({exact.C / F0 / r['longest']:.1f} per wavelength), {sum(r['seconds']):.1f} s")
    return r


def cap_points(p, s, angle, whole):
    """Points that stand for a vibrating cap round s: one for every triangle, or four if not `whole`, each with the area that
    lies within the cap, found on smaller ones, at the middle of that area. Their exact fields add up to the cap's within
    0.05 dB rms (four for each of 1,280 triangles) or 0.08 (one for each of 3,380)."""
    for depth in range(4):
        h = 0.5 * (p + p[:, [1, 2, 0]])
        p = np.concatenate([np.stack([p[:, 0], h[:, 0], h[:, 2]], 1), np.stack([p[:, 1], h[:, 1], h[:, 0]], 1), np.stack([p[:, 2], h[:, 2], h[:, 1]], 1), h])
        group = np.arange(len(p)) if depth == 0 and not whole else np.tile(np.arange(len(p) // 4) if depth == 0 else group, 4)
    c, area = p.mean(1), np.linalg.norm(np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]), axis=1) / 2
    m = c @ s > np.cos(angle) * np.linalg.norm(c, axis=1)
    q = np.bincount(group[m], area[m])
    x = np.stack([np.bincount(group[m], area[m] * c[m, i]) for i in range(3)], 1)
    return x[q > 0] / q[q > 0][:, None], q[q > 0]


def sphere(prog, quick):
    a, d = 12 * MM, wave.sphere_grid(10)
    m = solver.sphere(a, 8 if quick else 13)
    X, T = m["nodes"], m["triangles"]
    mid = X[T].mean(1)
    face = int(np.argmax(mid @ [1, 2, 2]))
    s = mid[face] / np.linalg.norm(mid[face])
    c, q = cap_points(X[T], s, 0.5, not quick)
    q = q / q.sum() * exact.cap_flow(a, 0.5)
    away = [s * (a + 3 * MM), s * (a + 1 * MM)]
    near = np.array([v * r for v in (s, -s, np.array([2, -2, 1]) / 3) for r in (1.02 * a, 1.1 * a, 1.5 * a, 3 * a)])
    r = job(prog, "sphere", {"mesh": m, "far": d, "field": near, "surface": True, "first": 4,
                             "sources": [{"plane": s}, *({"point": x, "flow": 1e-6} for x in [mid[face], *away]), *({"point": x, "flow": v} for x, v in zip(c, q))]})
    cos = d @ s
    R, C = np.linalg.norm(near, axis=1), near @ s / np.linalg.norm(near, axis=1)
    lim = (lambda full, coarse: coarse if quick else full)
    row("sphere", "plane wave: scattered far field", r["far"][0], exact.sphere_plane_far(K, a, cos), lim((0.04, 0.12), (0.1, 0.3)))
    row("sphere", "plane wave: pressure in the air near it", r["field"][0],
        [np.exp(1j * K * u * v) + exact.sphere_plane_scattered(K, a, u, v) for u, v in zip(R, C)], lim((0.04, 0.12), (0.12, 0.35)))
    # linear elements overshoot at their corners by about (kh)^2/12
    row("sphere", "plane wave: pressure at the mesh points", r["surface"][0], exact.sphere_plane_surface(K, a, X @ s / np.linalg.norm(X, axis=1)), lim((0.55, 0.8), (1.4, 2.1)))
    row("sphere", "point 3 mm over it: far field", r["far"][2], exact.sphere_point_far(K, a, a + 3 * MM, 1e-6, cos), lim((0.03, 0.08), (0.08, 0.2)))
    row("sphere", "point 1 mm over it: far field", r["far"][3], exact.sphere_point_far(K, a, a + 1 * MM, 1e-6, cos), lim((0.03, 0.1), (0.08, 0.25)))
    row("sphere", "point on it: far field", r["far"][1], exact.sphere_point_far(K, a, a, 1e-6, cos), lim((0.04, 0.1), (0.08, 0.25)))
    row("sphere", f"vibrating cap, {len(c)} points: far field", r["far"][4:].sum(0), exact.cap_far(K, a, 0.5, 1.0, cos), lim((0.12, 0.3), (0.15, 0.4)))
    G, w = np.polynomial.legendre.leggauss(80)
    P = PI / (exact.RHO * exact.C) * np.sum(w * abs(exact.sphere_point_far(K, a, a + 3 * MM, 1e-6, G)) ** 2)
    number("sphere", "point 3 mm over it: power given to the air, W", r["power"][2], P, 0.005)


def open_air(prog, _):
    """A ball of 0.1 mm scatters less than 1e-4."""
    at, d = np.array([[1, 2, 3], [-2, 1, 0.5]]) * MM, wave.sphere_grid(10)
    r = job(prog, "air", {"mesh": solver.sphere(0.1 * MM, 2), "far": d, "field": at + 9 * MM, "sources": [{"point": x, "flow": v} for x, v in zip(at, (1e-6, -0.6e-6))]})
    row("air", "two monopoles: far field", r["far"].sum(0), exact.monopole_far(K, 1e-6, at[0], d) + exact.monopole_far(K, -0.6e-6, at[1], d), (0.005, 0.02))
    row("air", "two monopoles: pressure near them", r["field"].sum(0), exact.monopole(K, 1e-6, at[0], at + 9 * MM) + exact.monopole(K, -0.6e-6, at[1], at + 9 * MM), (0.005, 0.02))


def plate(prog, quick):
    a, at = 3.8317 / K, np.array([2.2, -1.4, 0]) * MM
    v = 1e-6 / (PI * a * a)
    t, p = np.radians(np.arange(0, 46, 5)), np.radians(np.arange(0, 360, 30))
    d = np.array([[np.sin(x) * np.cos(y), np.sin(x) * np.sin(y), np.cos(x)] for x in t for y in p])
    z = np.array([1, 2, 3, 4, 6, 8, 12, 16, 24, 32]) * MM
    ring = [at + np.array([np.cos(b), np.sin(b), 0]) * 2.4048 / K + [0, 0, 4 * MM] for b in np.arange(8) * PI / 4]
    small, back = np.array([-12.0, 8.0, 0]) * MM, wave.sphere_grid(30)[12:-11]
    parts = {"board": ("board", 50 * MM, 40 * MM, 1.6 * MM)}
    r = job(prog, "plate", {"scene": solver.scene(parts), "size": (2.1 if quick else 1.6) * MM, "far": np.concatenate([d, back]), "field": np.concatenate([at + np.outer(z, [0, 0, 1]), [small]]),
                            "sources": [solver.port(at[0], at[1], a), *({"point": x, "flow": 1e-6} for x in ring), {"point": small, "flow": 1e-6}, *({"plane": x} for x in back)]})
    n = len(d)
    turn = np.exp(1j * K * (d @ at))
    row("plate", "piston, up to 45°: far field of 2J₁(x)/x", r["far"][0][:n], exact.piston_far(K, a, v, np.hypot(d[:, 0], d[:, 1])) * turn, (0.06, 0.2))
    row("plate", "piston: pressure on its axis, 1 to 32 mm", r["field"][0][:-1], exact.piston_axis(K, a, v, z), (0.02, 0.05))
    number("plate", "piston: radiation resistance, N s/m", 2 * r["power"][0] / v**2, exact.piston_impedance(K, a).real, 0.005)
    row("plate", "8 points 4 mm over it against mirror images", r["far"][1:9, :n].sum(0), sum(exact.monopole_far(K, 1e-6, x * s, d) for x in ring for s in ([1, 1, 1], [1, 1, -1])), (0.1, 0.45))
    # reciprocity: response = F 4 pi/(jw rho Q)
    row("plate", "a small port hears as it sends, all round", r["far"][9][n:] * 4 * PI / (1j * K * exact.C * exact.RHO * 1e-6), r["field"][10:, -1], (0.26, 0.75) if quick else (0.15, 0.5), goal=0.5)


def copies(prog, quick):
    import bat16

    parts = {"board": ("board", 76 * MM, 24 * MM, 1.6 * MM), "c1": ("can", -14 * MM, -4 * MM, 8 * MM, 9 * MM)}
    ports = [(x, 7 * MM, r) for x, _, r in bat16.MICS]
    r = job(prog, "copies", {"scene": solver.scene(parts, ports), "size": (2.4 if quick else 1.8) * MM, "sources": [solver.port(*p) for p in ports], "echoes": True})["beam"]
    R = np.array(r["response"], float).reshape(-1, 16, 2) @ [1, 1j]
    to, his = np.array(r["to"]), np.array(r["copies"]).T
    mine = bat16.copies(R.T, to)
    for i, what in enumerate(("as shown", "array alone", "added by the bodies")):
        diff = np.abs(mine[:, i] - his[:, i])
        bad = diff.max() > 0.1
        ROWS.append(("copies", bad, bad))
        print(f"{'FAIL' if bad else 'ok  '}  copies   strongest false copy, {what:23} {len(to)} echoes: {diff.max():.3f} dB apart at worst; median {np.median(his[:, i]):.1f}, worst {his[:, i].max():.1f} dB   limit 0.1")


def cutout(prog, quick):
    if quick:
        return
    import cutout as c

    g, name = np.load(c.FILE), "one can"
    r = job(prog, "cut-out", {"scene": solver.scene(c.SCENES[name], [c.PORT]), "size": 1.7 * MM, "ports": 0.4 * MM, "sources": [solver.port(*c.PORT)], "far": g["to"]})
    for i, what in enumerate(("xz cut", "yz cut", "all round")):
        m = g["cut"] == i
        row("cut-out", f"board with a can, {what}, within 10 dB", r["far"][0][m], g[name][m], (0.1, 0.3), goal=0.5, within=10)
    row("cut-out", "board with a can, all round, within 25 dB", r["far"][0][m], g[name][m], (0.3, 1.2), goal=0.5)


CASES = {"air": open_air, "sphere": sphere, "plate": plate, "copies": copies, "cut-out": cutout}


def built():
    for kind in ("release", "debug"):
        path = ROOT / "target" / kind / "examples/acoustic-cases"
        if path.exists():
            return path
    sys.exit("No built program in target/. Run `cargo build -p mic-array --example acoustic-cases`, or name one.")


def main():
    ap = argparse.ArgumentParser(description="Compare the sound solver with exact answers and an independent simulation.")
    ap.add_argument("program", nargs="?", help="the built example acoustic-cases; default: the one in target/")
    ap.add_argument("--quick", action="store_true", help="coarse meshes, no cut-out board")
    ap.add_argument("--case", choices=list(CASES))
    a = ap.parse_args()
    prog, t0 = pathlib.Path(a.program or built()).resolve(), time.time()
    for name, fn in CASES.items():
        if a.case in (None, name):
            try:
                fn(prog, a.quick)
            except RuntimeError as e:
                ROWS.append((name, True, True))
                print(f"FAIL  {name:8} the program stopped: {e}")
    print("\ncase      checks   off   goal missed")
    for name in CASES:
        rows = [r for r in ROWS if r[0] == name]
        if rows:
            print(f"{name:8} {len(rows):7} {sum(r[1] for r in rows):5} {sum(r[2] for r in rows):13}")
    print(f"{time.time() - t0:.0f} s")
    sys.exit(1 if any(r[1] for r in ROWS) else 0)


if __name__ == "__main__":
    main()
