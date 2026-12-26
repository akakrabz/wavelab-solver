"""The bat16 receiver by the wave simulation alone: what each of 16 microphones hears from 245 echo directions, and the false
copies plain beamforming shows. No part of the solver is used.

    python3 bat16.py cans|bare|moved [GRID IN MM]     16 runs, kept in bat16-NAME.npz after each one
    python3 bat16.py                                  false copies from the kept files

THE PLACES AND HEIGHTS OF THE CANS ARE GUESSES, as in Scene::bat16(). `moved`: every can 5 mm away, each another way.
"""
import pathlib, sys
import numpy as np
import exact, wave

MM = 1e-3
BOARD = {"board": ("board", 130 * MM, 85 * MM, 1.6 * MM)}
PLACES = {"cans": [(-30, -12), (-12, -12), (32, -20)], "moved": [(-25, -12), (-12, -7), (28.46, -16.46)], "bare": []}
MICS = [((i - 7.5) * 4.29 * MM, 30 * MM, 0.5 * MM) for i in range(16)]
ANGLES, TILTS = np.radians(np.arange(-60, 60.1, 2.5)), np.radians([-30, -15, 0, 15, 30])
HERE = pathlib.Path(__file__).parent


def parts(name):
    return {**BOARD, **{f"c{i + 1}": ("can", x * MM, y * MM, 12.5 * MM, 20 * MM) for i, (x, y) in enumerate(PLACES[name])}}


def toward(angle, tilt):
    """The line runs along x, +z is straight ahead."""
    a, t = np.broadcast_arrays(angle, tilt)
    return np.stack([np.sin(a), np.cos(a) * np.sin(t), np.cos(a) * np.cos(t)], -1).reshape(-1, 3)


def echoes():
    return toward(ANGLES[None, :], TILTS[:, None])


def solve(name, h):
    k, to, file = exact.wave(40e3), echoes(), HERE / f"bat16-{name}.npz"
    got = dict(np.load(file)) if file.exists() and np.load(file)["h"] == h else {"h": h}
    for i, m in enumerate(MICS):
        if f"m{i + 1}" in got:
            continue
        w = wave.run(wave.scene_lines(parts(name), m, h * MM, tol=1e-3), quiet=False)
        # reciprocity: response = F 4 pi/(jw rho Q)
        got[f"m{i + 1}"] = w.far(to, source=(m[0], m[1], 0)) * 4 * np.pi / (1j * k * w.c * w.rho * 1e-6)
        np.savez_compressed(file, **got)


def heard(name):
    f = np.load(HERE / f"bat16-{name}.npz")
    return np.array([f[f"m{i + 1}"] for i in range(16)])


def copies(R, to=None, step=0.1):
    """R[mic][echo], echoes from the unit vectors `to`. For each echo the strongest false copy, dB against its peak: as shown, of the array alone, and of what the
    bodies add (output for the pressure heard less the one without bodies, once the factor common to all microphones is out).
    Plain sum of 16 with ideal steering. A copy is a local maximum outside the main lobe, which ends at the first minima of the
    array without bodies."""
    k, x = exact.wave(40e3), np.array([m[0] for m in MICS])
    look = np.radians(np.arange(-90, 90 + step / 2, step))
    A = np.exp(-1j * k * np.outer(np.sin(look), x)) / len(x)
    out = []
    for e, d in enumerate(echoes() if to is None else to):
        x0 = np.exp(1j * k * d[0] * x)
        h = R[:, e] / np.mean(np.conj(x0) * R[:, e])
        shown, own, added = np.abs(A @ h) ** 2, np.abs(A @ x0) ** 2, np.abs(A @ (h - x0)) ** 2
        i = j = int(np.argmin(np.abs(look - np.arcsin(d[0]))))
        while i > 0 and own[i - 1] < own[i]:
            i -= 1
        while j < len(look) - 1 and own[j + 1] < own[j]:
            j += 1
        peak = shown[i:j + 1].max()
        row = []
        for p, top in ((shown, peak), (own, own[i:j + 1].max()), (added, peak)):
            q = np.r_[-1, p, -1]
            local = (q[1:-1] >= q[:-2]) & (q[1:-1] >= q[2:])
            local[i:j + 1] = False
            row.append(10 * np.log10(p[local].max() / top) if local.any() else -120.0)
        out.append(row)
    return np.array(out)


def table(names):
    for name, most in ((n, m) for m in (60, 50) for n in names):
        c = copies(heard(name))[np.abs(echoes()[:, 0]) < np.sin(np.radians(most + 1))]
        print(f"  {name:6} {len(c)} echoes within {most}°: as shown {np.median(c[:, 0]):6.1f} / {c[:, 0].max():6.1f}   array alone {np.median(c[:, 1]):6.1f} / {c[:, 1].max():6.1f}"
              f"   added by the bodies {np.median(c[:, 2]):6.1f} / {c[:, 2].max():6.1f}")


if __name__ == "__main__":
    print("false copies, dB: median / worst over the echo directions, tilt within 30°")
    if len(sys.argv) > 1:
        solve(sys.argv[1], float(sys.argv[2]) if len(sys.argv) > 2 else 1.6 / 3)
    table([n for n in PLACES if (HERE / f"bat16-{n}.npz").exists() and len(np.load(HERE / f"bat16-{n}.npz").files) == 17])
