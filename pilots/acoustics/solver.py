"""Hands jobs to the boundary-element solver through cases.rs. Meshes of spheres are made here, not by the solver's mesher."""
import json, os, pathlib, subprocess, tempfile
import numpy as np

ROOT = pathlib.Path(__file__).resolve().parents[2]
PROGRAM = ROOT / "target/debug/examples/acoustic-cases"


def run(job, program=None):
    def plain(v):
        return v.tolist() if isinstance(v, np.ndarray) else {k: plain(x) for k, x in v.items()} if isinstance(v, dict) else [plain(x) for x in v] if isinstance(v, (list, tuple)) else v

    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "job.json")
        pathlib.Path(path).write_text(json.dumps(plain(job)))
        r = subprocess.run(["nice", "-n", "10", str(program or PROGRAM), path], capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(r.stderr.strip())
    out = json.loads(r.stdout)
    for name in ("far", "field", "surface"):
        if name in out:
            a = np.array(out[name], float)
            out[name] = a[..., 0] + 1j * a[..., 1] if a.size else np.zeros((len(a), 0), complex)
    return out


def sphere(a, n):
    """20 n^2 triangles: an icosahedron with every edge in n pieces, pushed out to a ball with the volume of radius a."""
    g = (1 + 5**0.5) / 2
    v = np.array([(-1, g, 0), (1, g, 0), (-1, -g, 0), (1, -g, 0), (0, -1, g), (0, 1, g), (0, -1, -g), (0, 1, -g), (g, 0, -1), (g, 0, 1), (-g, 0, -1), (-g, 0, 1)], float)
    f = [(0, 11, 5), (0, 5, 1), (0, 1, 7), (0, 7, 10), (0, 10, 11), (1, 5, 9), (5, 11, 4), (11, 10, 2), (10, 7, 6), (7, 1, 8),
         (3, 9, 4), (3, 4, 2), (3, 2, 6), (3, 6, 8), (3, 8, 9), (4, 9, 5), (2, 4, 11), (6, 2, 10), (8, 6, 7), (9, 8, 1)]
    ids, nodes, tris = {}, [], []

    def node(p):
        p = p / np.linalg.norm(p)
        key = tuple(np.round(p, 9) + 0.0)
        if key not in ids:
            ids[key] = len(nodes)
            nodes.append(p)
        return ids[key]

    for A, B, C in v[np.array(f)]:
        at = lambda i, j: node(A + (B - A) * i / n + (C - A) * j / n)
        for i in range(n):
            for j in range(n - i):
                tris.append((at(i, j), at(i + 1, j), at(i, j + 1)))
                if i + j < n - 1:
                    tris.append((at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)))
    x, t = np.array(nodes), np.array(tris)
    p, q, r = x[t[:, 0]], x[t[:, 1]], x[t[:, 2]]
    volume = np.einsum("ij,ij->", p, np.cross(q, r)) / 6
    return {"nodes": x * a * (4 * np.pi / 3 / volume) ** (1 / 3), "triangles": t}


def scene(parts, ports=()):
    """The parts of wave.scene_lines as the solver's scene."""
    out = []
    for name, p in parts.items():
        if p[0] == "board":
            out.append({"name": name, "shape": {"board": {"width": p[1], "depth": p[2], "thickness": p[3]}}, "x": 0.0, "y": 0.0, "on": True})
        else:
            out.append({"name": name, "shape": {"can": {"diameter": p[3], "height": p[4]}}, "x": p[1], "y": p[2], "on": True})
    return {"parts": out, "ports": [{"name": f"m{i + 1}", "x": x, "y": y, "radius": r} for i, (x, y, r) in enumerate(ports)]}


def port(x, y, r, flow=1e-6):
    return {"piston": [x, y, 0.0], "facing": [0.0, 0.0, 1.0], "radius": r, "velocity": flow / (np.pi * r * r)}
