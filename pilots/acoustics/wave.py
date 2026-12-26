"""Runs wave.c and turns its closed surface into a far field.

    w = run(["h 0.0004", "point 0 0 0 1e-6"]);  F = w.far(directions)
"""
import os, pathlib, subprocess, tempfile
import numpy as np

HERE = pathlib.Path(__file__).resolve().parent
PI = np.pi


def built():
    exe = pathlib.Path(tempfile.gettempdir()) / f"wavelab-referee-{os.getuid()}"
    exe.mkdir(mode=0o700, exist_ok=True)
    exe /= "wave"
    if not exe.exists() or exe.stat().st_mtime < (HERE / "wave.c").stat().st_mtime:
        subprocess.run(["gcc", "-O3", "-march=native", "-fopenmp", "-fno-math-errno", "-fno-trapping-math", "-Wall", "-Wextra",
                        "-o", exe, HERE / "wave.c", "-lm"], check=True)
    return str(exe)


class Wave:
    def __init__(self, path, probes=()):
        raw = np.fromfile(path)
        self.h, self.f, self.c, self.rho, self.change, self.periods, self.cells, self.seconds, self.fast, self.per = raw[:10]
        self.probes, self.sides, at = np.array(probes), [], 10
        for _ in range(6):
            g, at = raw[at:at + 8], at + 8
            n = int(g[2] * g[3])
            p, u = (raw[at + 2 * n * i:at + 2 * n * (i + 1)].view(complex).reshape(int(g[3]), int(g[2])) for i in (0, 1))
            at += 4 * n
            self.sides.append((g, p, u))

    def grid_k(self, d):
        """Wavenumber of a plane wave along d in the grid: sum sin^2(k d_i h/2) = (h/(c dt))^2 sin^2(w dt/2)."""
        right = (self.h * self.per * self.f / self.fast * np.sin(PI / self.per)) ** 2
        k = np.full(len(d), 2 * PI * self.f / self.c)
        for _ in range(6):
            x = k[:, None] * d * self.h / 2
            k -= (np.sum(np.sin(x) ** 2, 1) - right) / np.sum(np.sin(2 * x) * d * self.h / 2, 1)
        return k

    def far(self, to, source=(0, 0, 0), origin=(0, 0, 0)):
        """F in the unit directions `to`: p -> F exp(-jkr)/r, r from `origin`.

        Outside the surface the field is that of its flux as monopoles in the first outer cells and of the pressure there
        as forces on the wall between. A monopole of flow Q sends jw rho Q/(4 pi), a force f sends (d.f) times the
        gradient's jk/(4 pi). With the grid's own wavenumber this is exact in the grid, wherever the surface lies; phases
        are then counted from `source` with the grid's, from there to the origin with the true wavenumber."""
        d = np.atleast_2d(np.asarray(to, float))
        k0, k, a4 = 2 * PI * self.f / self.c, self.grid_k(d), self.h**2 / (4 * PI)
        out = np.zeros(len(d), complex)
        turn = lambda axis, x: np.exp(1j * (k * d[:, axis])[:, None] * np.atleast_1d(x))
        for g, p, u in self.sides:
            a, s = int(g[0]), g[1]
            b, e = (a + 1) % 3, (a + 2) % 3
            eb = turn(b, g[4] + self.h * np.arange(int(g[2])))
            ee = turn(e, g[5] + self.h * np.arange(int(g[3])))
            add = lambda m: np.einsum("ij,ij->i", ee @ m, eb)
            slope = 2j / self.h * np.sin(k * d[:, a] * self.h / 2)
            out += a4 * s * (1j * k0 * self.c * self.rho * add(u) * turn(a, g[6])[:, 0] + slope * add(p) * turn(a, g[7])[:, 0])
        src = np.asarray(source, float)
        return out * np.exp(1j * (k0 - k) * (d @ src) - 1j * k0 * (d @ np.asarray(origin, float)))


def run(lines, keep=None, quiet=True):
    with tempfile.TemporaryDirectory() as tmp:
        scene, out = os.path.join(tmp, "scene.txt"), keep or os.path.join(tmp, "out.bin")
        pathlib.Path(scene).write_text("\n".join(lines) + "\n")
        r = subprocess.run(["nice", "-n", "10", built(), scene, out], capture_output=True, text=True,
                           env=dict({"OMP_WAIT_POLICY": "passive"}, **os.environ))  # other work on the machine stalls busy waiting
        if r.returncode:
            raise RuntimeError(r.stderr)
        if not quiet:
            print(r.stderr, end="")
        probes = [[float(v) for v in line.split()[1:]] for line in r.stdout.splitlines()]
        return Wave(out, [(x, y, z, complex(re, im)) for x, y, z, re, im in probes])


def scene_lines(parts, port, h, **options):
    """A board with parts as `wave` wants it. parts: name -> ("board", w, d, t) round the origin with its top at z = 0,
    or ("can", x, y, diameter, height). port: x, y, radius; flow 1e-6 m3/s."""
    out = []
    for p in parts.values():
        if p[0] == "board":
            out += [f"box {-p[1] / 2:.9g} {p[1] / 2:.9g} {-p[2] / 2:.9g} {p[2] / 2:.9g} {-p[3]:.9g} 0", f"face {-p[1] / 2:.9g} {-p[2] / 2:.9g} 0"]
        else:
            out.append(f"can {p[1]:.9g} {p[2]:.9g} 0 {p[4]:.9g} {p[3] / 2:.9g}")
    return [f"h {h:.9g}", *out, f"port {port[0]:.9g} {port[1]:.9g} 0 {port[2]:.9g} 1 1e-6"] + [f"{k} {v}" for k, v in options.items()]


def sphere_grid(step=10):
    """Directions every `step` degrees in theta and phi, unit vectors, phi fastest."""
    t, p = np.radians(np.arange(0, 180.1, step)), np.radians(np.arange(0, 360, step))
    T, P = np.meshgrid(t, p, indexing="ij")
    return np.stack([np.sin(T) * np.cos(P), np.sin(T) * np.sin(P), np.cos(T)], -1).reshape(-1, 3)


def compare(got, want, within=25.0):
    """Error in dB and degrees where `want` is within so many dB of its maximum: rms dB, worst dB, rms deg, worst deg."""
    m = np.abs(want) > np.abs(want).max() * 10 ** (-within / 20)
    q = np.asarray(got)[m] / np.asarray(want)[m]
    db, deg = 20 * np.log10(np.abs(q)), np.degrees(np.angle(q))
    return np.sqrt(np.mean(db**2)), np.abs(db).max(), np.sqrt(np.mean(deg**2)), np.abs(deg).max()
