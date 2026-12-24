"""Statistical eye against Monte Carlo on a lossy 10 Gb/s line, then Monte Carlo over the board.

    python3 eye.py                      100 million random bits, 200 boards
    python3 eye.py --bits 1e10 --boards 2000      the numbers in the plan (about 4 minutes on 16 threads)
Needs numpy and matplotlib, and gcc. Noise, jitter and board spreads are assumed values: change them below.
"""
import argparse, os, pathlib, subprocess, time
import numpy as np

ap = argparse.ArgumentParser(); ap.add_argument("--bits", type=float, default=1e8); ap.add_argument("--boards", type=int, default=200)
args = ap.parse_args()
NOISE, JITTER = 6e-3, 1.5e-12                  # volts rms, seconds rms
UI, OS, NU = 100e-12, 128, 1024                # bit time, samples per bit, bits in the window
PRE, NC = 4, 64                                # bits before the main one, bits in all
dt = UI / OS; n = OS * NU; freq = np.fft.rfftfreq(n, dt); w = 2 * np.pi * freq; mid = OS // 2
here = pathlib.Path(__file__).parent; build = here / "build"; build.mkdir(exist_ok=True)


def pulse(length=0.3, z0=50., er=4.0, tand=0.02, width=150e-6, pad=0.4e-12, term=50., rise=30e-12):
    """Response to one bit: a lossy line with a pad capacitance and a resistor at each end."""
    c0 = 299792458.; L = z0 * np.sqrt(er) / c0; C = np.sqrt(er) / (z0 * c0); jw = 1j * np.maximum(w, 1.)
    skin = np.sqrt(w * 4e-7 * np.pi * 1.72e-8 / 2) / width; dc = 1.72e-8 / (width * 35e-6)
    z = np.sqrt(dc ** 2 + ((1 + 1j) * skin) ** 2) + jw * L                    # copper with skin effect
    y = jw * C * (jw / (2e9 * np.pi)) ** (-2 * np.arctan(tand) / np.pi)        # constant loss tangent, causal
    g = np.sqrt(z * y); zc = np.sqrt(z / y); ch, sh = np.cosh(g * length), np.sinh(g * length)
    yp = jw * pad; A = ch + zc * sh * yp; C2 = yp * ch + sh / zc + yp * (yp * zc * sh + ch)
    H = 2 * term / (A * term + zc * sh + C2 * term ** 2 + A * term) * np.exp(-(w * rise / 3.366) ** 2 / 2)
    x = np.zeros(n); x[:OS] = 1.
    return np.fft.irfft(np.fft.rfft(x) * H, n), H


def cursors(p, amplitude=0.5):
    """C[phase, k]: what the bit sent k - PRE bit times ago adds to the sampled voltage."""
    k0 = int(np.argmax(np.convolve(p, np.ones(5) / 5, "same")))
    return amplitude * p[(k0 + np.arange(-mid, mid)[:, None] + OS * (np.arange(NC) - PRE)[None]) % n]


NV, dv = 8192, 0.25e-3; volts = (np.arange(NV) - NV / 2) * dv; u = 2 * np.pi * np.fft.rfftfreq(NV, dv)


def statistical(C):
    """Exact voltage distribution when a one was sent, over all other bit patterns, for every phase."""
    ch = np.exp(-(NOISE * u) ** 2 / 2) * np.exp(-1j * np.outer(C[:, PRE] + NV * dv / 2, u))
    for k in range(NC):
        if k != PRE: ch = ch * np.cos(np.outer(C[:, k], u))
    P = np.clip(np.fft.irfft(ch, NV, axis=1), 0, None)
    s = np.arange(-int(7 * JITTER / dt) - 1, int(7 * JITTER / dt) + 2); g = np.exp(-(s * dt / JITTER) ** 2 / 2); g /= g.sum()
    P = sum(gi * np.roll(P, -si, axis=0) for gi, si in zip(g, s))
    return P, np.cumsum(P, 1)


level = lambda cdf, rate: np.interp(np.log(rate), np.log(np.maximum(cdf, 1e-300)), volts)

p, H = pulse(); C = cursors(p)
print(f"Channel loss at 5 GHz: {-20 * np.log10(np.interp(5e9, freq, abs(H))):.1f} dB")
t = time.time(); pdf, cdf = statistical(C); t_stat = time.time() - t
rates = (1e-3, 1e-6, 1e-9, 1e-12); height = {r: 2e3 * level(cdf[mid], r) for r in rates}

subprocess.run(["gcc", "-O3", "-march=native", "-o", build / "mc_eye", here / "mc_eye.c", "-lm", "-lpthread"], check=True)
NP = 33; Cs = C[mid - NP // 2: mid + NP // 2 + 1]; sign = ((np.arange(256)[:, None] >> np.arange(8)) & 1) * 2 - 1
np.stack([Cs[:, 8 * c:8 * c + 8] @ sign.T for c in range(8)], 1).astype(np.float32).tofile(build / "table.bin")
threads = os.cpu_count(); t = time.time()
out = subprocess.run([build / "mc_eye", build / "table.bin", str(NP), repr(JITTER / dt), repr(NOISE), str(int(args.bits)), str(threads), str(PRE)],
                     capture_output=True, check=True).stdout
t_mc = time.time() - t; h = np.frombuffer(out, np.int64); cum = np.cumsum(h)
print(f"Statistical eye: {t_stat:.2f} s. Monte Carlo, {h.sum():.0e} bits on {threads} threads: {t_mc:.1f} s.")
print("error rate   statistical   Monte Carlo (errors counted)")
for r in rates:
    k = int(np.searchsorted(cum, r * h.sum()))
    mc = f"{2e3 * (-1 + (k + 1) / 4000):.1f} mV ({cum[k]})" if r * h.sum() >= 10 else "out of reach"
    print(f"{r:10.0e}   {height[r]:8.1f} mV   {mc}")
print(f"Ten errors at 1e-12 need 1e13 bits: about {1e13 / (h.sum() / t_mc) / 3600:.0f} hours here.")

rng = np.random.default_rng(1); hs = []; spread = dict(z0=(50, .05), er=(4, .03), tand=(.02, .10), width=(150e-6, .07), pad=(.4e-12, .10))
t = time.time()
for _ in range(args.boards):
    c = cursors(pulse(**{k: m * (1 + s * rng.standard_normal()) for k, (m, s) in spread.items()})[0])[mid - 14: mid + 15]
    hs.append(2e3 * level(statistical(c)[1][14], 1e-12))
if hs:
    print(f"{args.boards} varied boards in {time.time() - t:.0f} s: eye height at 1e-12 has median {np.median(hs):.0f} mV, "
          f"worst 1 % below {np.percentile(hs, 1):.0f} mV, {sum(x <= 0 for x in hs)} closed.")

import matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
from matplotlib.colors import LogNorm
full = .5 * (pdf + np.roll(pdf[:, ::-1], 1, axis=1)) / dv; wide = np.vstack([full] * 3)[mid: mid + 2 * OS]
tt = (np.arange(2 * OS) - OS) * dt * 1e12; ph = (np.arange(OS) - mid) * dt * 1e12; s = abs(volts) <= .55
fig, ax = plt.subplots(figsize=(6.4, 4.4), layout="constrained")
im = ax.pcolormesh(tt, 1e3 * volts[s], np.maximum(wide[:, s].T, 1e-13), norm=LogNorm(1e-9, wide.max()), cmap="Blues", shading="auto", rasterized=True)
for r, ls in ((1e-6, "--"), (1e-12, "-")):
    q = np.array([level(c, r) for c in cdf]); o = q > 0
    for shift in (-100, 0, 100):
        for sg in (1, -1):
            ax.plot(ph[o] + shift, sg * 1e3 * q[o], ls, color="#B3261E", lw=1.4, label=f"Error rate {r:.0e}" if (shift, sg) == (0, 1) else None)
ax.set(xlim=(-100, 100), ylim=(-550, 550), xlabel="Time from the sampling point (ps)", ylabel="Received voltage (mV)")
ax.set_title("Statistical eye, 10 Gb/s over 0.3 m of FR-4", loc="left"); fig.colorbar(im, ax=ax, label="Probability density (per volt)")
fig.legend(loc="outside lower center", ncols=2, frameon=False); fig.savefig(here / "eye.png", dpi=200)
