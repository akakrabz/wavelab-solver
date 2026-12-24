"""How big is the factor of a 3D edge-element matrix, and what fits on a graphics card?

Counts factor entries exactly with fill.c for cubes and for board-shaped blocks (8 : 8 : 1), then
finds the largest problem whose factors alone fit in a given memory. Last, it compares factoring the
whole second-order problem with factoring only its first-order version, as Palace's multigrid does.
    python3 run.py            sizes used in the plan (about 1 minute, up to 5 GB of RAM)
    python3 run.py --quick    small sizes only
"""
import csv, json, math, pathlib, subprocess, sys

here = pathlib.Path(__file__).parent
build = here / "build"; build.mkdir(exist_ok=True)
exe = build / "fill"
subprocess.run(["gcc", "-O3", "-march=native", "-o", exe, here / "fill.c"], check=True)
quick = "--quick" in sys.argv
cubes = {1: (16, 24, 32) if quick else (16, 24, 32, 48, 64, 80), 2: (8, 12, 16) if quick else (8, 12, 16, 24, 32, 40)}
slabs = {1: (2, 3, 4, 6, 8) if quick else (2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 16, 20), 2: (2, 3, 4) if quick else (2, 3, 4, 5, 6, 7, 8, 9, 10)}
rows = []
for shape, sizes in (("cube", cubes), ("board", slabs)):
    for order, ns in sizes.items():
        for n in ns:
            box = (n, n, n) if shape == "cube" else (8 * n, 8 * n, n)
            r = json.loads(subprocess.run([exe, *map(str, box), str(order)], capture_output=True, check=True, text=True).stdout)
            rows.append(dict(shape=shape, order=order, nx=box[0], ny=box[1], nz=box[2], **r,
                             GB_single=r["nnzL"] * 8 / 1e9, GB_double=r["nnzL"] * 16 / 1e9))
if not quick:
    with open(here / "fill_in.csv", "w", newline="") as f:
        w = csv.DictWriter(f, rows[0].keys()); w.writeheader(); w.writerows(rows)

print("Largest problem whose factors fit, in millions of unknowns (complex numbers):")
print(f"{'shape':6} order  growth | 12 GB single  12 GB double | 24 GB single  24 GB double")
for shape in ("cube", "board"):
    for order in (1, 2):
        d = [r for r in rows if r["shape"] == shape and r["order"] == order][-3:]
        x = [math.log(r["n"]) for r in d]; y = [math.log(r["nnzL"]) for r in d]
        mx, my = sum(x) / 3, sum(y) / 3
        p = sum((a - mx) * (b - my) for a, b in zip(x, y)) / sum((a - mx) ** 2 for a in x)
        fit = [math.exp((math.log(gb * 1e9 / size) - my) / p + mx) / 1e6 for gb in (12, 24) for size in (8, 16)]
        print(f"{shape:6} {order:5}  n^{p:.2f} | {fit[0]:12.2f}  {fit[1]:12.2f} | {fit[2]:12.2f}  {fit[3]:12.2f}")

print("Board-shaped, second order: everything in complex64, or only the first-order version in float64")
first = {r["nz"]: r["nnzL"] for r in rows if r["shape"] == "board" and r["order"] == 1}
for r in rows:
    if r["shape"] == "board" and r["order"] == 2 and r["nz"] in first:
        print(f"{r['n'] / 1e6:6.2f} million unknowns: {r['GB_single']:6.2f} GB or {first[r['nz']] * 8 / 1e9:5.2f} GB")
