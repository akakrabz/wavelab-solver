"""A piece of board, 60 x 40 x 1.6 mm, with no, one and three cans of 12.5 mm x 20 mm, and one small port: far field by
wave.c, kept in cutout.npz for comparing the solver with it.

    python3 cutout.py [GRID IN MM ...]        0.4 and 0.2667 by default; about 3 minutes on two quiet cores

cutout.npz: `to` unit vectors (xz cut in 2 degree steps, yz cut, then a grid of 10 degrees in theta and phi), `cut` 0, 1, 2 for
those three, and per scene `NAME`: F in Pa m for 1e-6 m3/s at 40 kHz, phases from the origin on the board's top face; c 343.2,
rho 1.204. `NAME h` holds the same per grid; NAME is extrapolated from the two finest, error taken as h^2.
"""
import pathlib, sys
import numpy as np
import wave

MM = 1e-3
BOARD = {"board": ("board", 60 * MM, 40 * MM, 1.6 * MM)}
CANS = {"c1": ("can", -17 * MM, -8 * MM, 12.5 * MM, 20 * MM), "c2": ("can", -1.5 * MM, -8 * MM, 12.5 * MM, 20 * MM),
        "c3": ("can", 18 * MM, -8 * MM, 12.5 * MM, 20 * MM)}
PORT = (4.2 * MM, 9 * MM, 0.5 * MM)
SCENES = {"board": BOARD, "one can": {**BOARD, "c2": CANS["c2"]}, "three cans": {**BOARD, **CANS}}
FILE = pathlib.Path(__file__).with_name("cutout.npz")


def directions():
    t = np.radians(np.arange(0, 360, 2))
    xz = np.stack([np.sin(t), 0 * t, np.cos(t)], -1)
    grid = wave.sphere_grid(10)
    return np.concatenate([xz, xz[:, [1, 0, 2]], grid]), np.repeat([0, 1, 2], [len(t), len(t), len(grid)])


def main(grids):
    to, cut = directions()
    got = dict(np.load(FILE)) if FILE.exists() else {}
    got.update(to=to, cut=cut)
    for h in grids:
        for name, parts in SCENES.items():
            w = wave.run(wave.scene_lines(parts, PORT, h * MM, slow=2), quiet=False)
            F = got[f"{name} {h:.4g}"] = w.far(to, source=(*PORT[:2], 0))
            for old in sorted((float(n.split()[-1]) for n in got if n.startswith(name + " ") and n.split()[-1][0].isdigit()), reverse=True):
                if old > 1.001 * h:
                    print(f"  {name}, {h:.4g} against {old:.4g} mm: %.3f dB rms, %.3f worst; %.2f deg rms, %.2f worst" % wave.compare(got[f"{name} {old:.4g}"], F), flush=True)
            np.savez_compressed(FILE, **got)
    for name in SCENES:  # the last lines also run alone: python3 cutout.py none
        a, b = sorted(float(n.split()[-1]) for n in got if n.startswith(name + " ") and n.split()[-1][0].isdigit())[:2]
        A, B = got[f"{name} {a:.4g}"], got[f"{name} {b:.4g}"]
        got[name] = A + (A - B) * a**2 / (b**2 - a**2)
        print(f"{name}: {a:g} mm against the extrapolated one: %.3f dB rms, %.3f worst; %.2f deg rms, %.2f worst" % wave.compare(A, got[name]))
    np.savez_compressed(FILE, **got)


if __name__ == "__main__":
    main([float(x) for x in sys.argv[1:] if x != "none"] if sys.argv[1:] else [0.4, 0.8 / 3])
