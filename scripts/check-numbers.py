#!/usr/bin/env python3
"""Compare the numbers that Wavelab Solver reports with an independent calculation.

    scripts/check-numbers.py [PROGRAM] [--quick] [--tab NAME] [--seed N] [--cases F] [-v]

PROGRAM is a built `wavelab-solver`; without it, target/release or target/debug. The script writes command files with
the borders of every range and a few hundred random settings per tab, runs them through `wavelab-solver --run`, reads the
`report` output and prints one line per kind of number. A number is off when it differs by more than its printed digits
explain; an extra allowance has its reason next to it. Exit code 1 if any number is off.

--quick takes few random settings (under half a minute on an idle machine), --cases 3 three times as many as usual,
-v lists every mismatch. Needs Python 3.9, numpy and scipy.

Nothing here comes from the program. Each formula stands in the comment above its function: Maxwell's equations, Pozar
(Microwave Engineering), Balanis (Antenna Theory), Orfanidis (Electromagnetic Waves and Antennas), ISO 9613-1, Cramer
(JASA 93, 1993), Marczak (JASA 102, 1997). Matching networks are checked by carrying the load back through them,
directivity by integrating the pattern, near fields by integrating the current, beams by summing the elements.
Phasors are peak values with exp(+j w t); a wave to +z is exp(-g z).

Not covered: anything only drawn, the spiral layout, trap and two-focus laws, silent elements in a grid, metals and
tissue, echoes in the time domain.
"""
import argparse, cmath, math, os, re, subprocess, sys, tempfile, time
import numpy as np
from scipy import optimize, special

C0 = 299792458.0
MU0 = 1.25663706127e-6
EPS0 = 1 / (MU0 * C0**2)
ETA0 = MU0 * C0
NP_DB = 20 / math.log(10)
INF = float("inf")
PI = math.pi

# ---------------------------------------------------------------- running and reading


def run(prog, blocks, tab):
    """blocks: list of lists of commands. Returns one [(label, value), ...] per block."""
    env = dict(os.environ, LANG="C.UTF-8")
    work = tempfile.mkdtemp(prefix="check-")
    os.chmod(work, 0o700)
    for k in ("XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME"):
        env[k] = work
    path = os.path.join(work, "steps.txt")
    with open(path, "w") as f:
        for i, b in enumerate(blocks):
            f.write(f"print @@{i}\n" + "\n".join(b) + f"\nreport {tab}\n")
    p = subprocess.run([prog, "--run", path], env=env, capture_output=True, text=True, cwd=work)
    out, cur = [], None
    for line in p.stdout.splitlines():
        m = re.match(r"@@(\d+)$", line)
        if m:
            cur = []
            out.append(cur)
            continue
        m = re.match(r"  (\S.*?)\s{2,}(\S.*)$", line)
        if cur is not None and m:
            cur.append((m.group(1), m.group(2)))
    if p.returncode or len(out) != len(blocks):
        sys.exit(f"{tab}: the program stopped: {p.stderr.strip() or p.stdout[-400:]}")
    return out


SUP = str.maketrans("⁰¹²³⁴⁵⁶⁷⁸⁹⁻", "0123456789-")
NUM = r"[+\-]?(?:\d+(?:\.\d+)?(?:e[+\-]?\d+)?|∞)"
PRE = {"": 1, "T": 1e12, "G": 1e9, "M": 1e6, "k": 1e3, "m": 1e-3, "µ": 1e-6, "μ": 1e-6, "n": 1e-9, "p": 1e-12,
       "f": 1e-15, "E": 1e18, "P": 1e15, "a": 1e-18, "c": 1e-2, "h": 1e2, "d": 1e-1}
BASES = ["m/s", "m²", "m", "Hz", "Ω", "V", "A", "W", "s", "Pa", "S"]


class Rows(dict):
    """The rows of one report; remembers which of them were looked at."""

    seen, all = set(), {}

    def __init__(self, rows):
        super().__init__(rows)
        for k, v in rows:
            Rows.all.setdefault((TAB, plain(k)), v)

    def __getitem__(self, k):
        Rows.seen.add((TAB, plain(k)))
        return super().__getitem__(k)

    def get(self, k, other=None):
        return self[k] if k in self else other


def plain(k):
    return re.sub(r"[\d.]+", "#", k)


def norm(s):
    s = s.replace("−", "-")
    s = re.sub(r"×10([⁰¹²³⁴⁵⁶⁷⁸⁹⁻]+)", lambda m: "e" + m.group(1).translate(SUP), s)
    return s


def scale(unit):
    """Factor to SI of a unit such as mV, cm², Mm/s; 1 for λ, °, dB, % and the like."""
    for b in BASES:
        if unit.endswith(b) and unit[: -len(b)] in PRE:
            p = PRE[unit[: -len(b)]]
            return p * p if b == "m²" else p
    return 1.0


class Num:
    """A printed number: v value in SI, h half a unit of its last digit."""

    def __init__(self, text, unit=""):
        k = scale(unit)
        self.text = text + (" " + unit if unit else "")
        if "∞" in text:
            self.v, self.h = (-INF if text[0] == "-" else INF), 0.0
            return
        m = re.match(r"([+\-]?)(\d+)(?:\.(\d+))?(?:e([+\-]?\d+))?$", text)
        e = int(m.group(4) or 0)
        self.v = float(text) * k
        self.h = 0.5 * 10.0 ** (e - len(m.group(3) or "")) * k


def nums(s):
    """All plain numbers of a value, with the unit that follows each."""
    out = []
    for m in re.finditer(rf"(?<![\w.])({NUM})(?:\s?([A-Za-zµμΩλ°%²/]+))?", norm(s)):
        out.append(Num(m.group(1), m.group(2) or ""))
    return out


def rect(s):
    """'a + jb unit' as two numbers in SI."""
    t = norm(s)
    m = re.match(rf"({NUM}) ([+\-]) j({NUM})\s*(\S*)", t)
    if not m:
        return None
    u = m.group(4)
    return Num(m.group(1), u), Num(m.group(2) + m.group(3), u)


# ---------------------------------------------------------------- comparing

STAT = {}
FAILS = []
TAB = ""


def note(what, ok, got, want, case, rel=0.0, digits=0.0, beyond=0.0):
    st = STAT.setdefault((TAB, what), [0, 0.0, 0.0, 0, 0.0])
    st[4] = max(st[4], beyond)
    st[0] += 1
    st[1] = max(st[1], rel)
    st[2] = max(st[2], digits)
    if not ok:
        st[3] += 1
        FAILS.append((TAB, what, got, want, case))


def same(what, got, want, case, slack=0.0, period=None):
    """Printed number against the true one. slack: extra absolute allowance, with a reason at the call."""
    if got is None:
        return note(what, False, "missing", want, case)
    if math.isinf(got.v) or (isinstance(want, float) and math.isinf(want)):
        return note(what, got.v == want, got.text, want, case)
    d = got.v - want
    if period:
        d = (d + period / 2) % period - period / 2
    lim = got.h * 1.0001 + slack + 1e-9 * abs(want)
    # relative error only where the number has at least three digits, else rounding hides it
    rel = abs(d) / abs(want) if want and abs(want) > 200 * got.h else 0.0
    beyond = max(0.0, abs(d) - got.h) / abs(want) if rel else 0.0
    note(what, abs(d) <= lim, got.text, want, case, rel, abs(d) / (2 * got.h) if got.h else 0.0, beyond)


def text(what, got, want, case):
    note(what, got == want, got, want, case)


def first(s):
    n = nums(s) if s is not None else []
    return n[0] if n else None


def unit_db(x):
    return -INF if x <= 0 else 20 * math.log10(x)


NOTES = ["notation auto", "notation exponential"]
nth = {1: "First", 2: "Second"}


def ang(z):
    return math.degrees(cmath.phase(z))


# ---------------------------------------------------------------- Smith chart
# Γ = (z-1)/(z+1). Toward the generator by d: Γ exp(-j 4 pi d). V max where Γ exp(-j4 pi d) > 0.
# Shunt stub: walk to y = 1 + jb. There Γ = -jb/(2+jb), so |Γ|^2 = b^2/(4+b^2) and b = ±2|Γ|/sqrt(1-|Γ|^2);
# the stub adds -jb. Shorted: y = -j cot(2 pi l); open: y = j tan(2 pi l). Series stub: the same with z.
# Quarter wave: at V max z = SWR, so Z1 = Z0 sqrt(SWR); at V min Z0/sqrt(SWR).


def wrap(x, p=0.5):
    x = x % p
    return 0.0 if p - x < 1e-12 else x


def stubs(g, series):
    a = abs(g)
    out = []
    for s in (1, -1):
        b = s * 2 * a / math.sqrt(1 - a * a)
        need = 1j * b / (2 + 1j * b) * (1 if series else -1)
        d = wrap((cmath.phase(g) - cmath.phase(need)) / (4 * PI))
        cot, tan = math.atan2(1, b) / (2 * PI), math.atan2(-b, 1) / (2 * PI)
        short, opn = (tan, cot) if series else (cot, tan)
        out.append((d, wrap(short), wrap(opn)))
    return sorted(out)


def residual(g, d, l, series, short):
    """|Γ| that remains after the line d and the stub l, from the line equations alone."""
    gd = g * cmath.exp(-4j * PI * d)
    t = math.tan(2 * PI * l)
    zs = 1j * t if short else (-1j / t if t else INF)
    if series:
        z = (1 + gd) / (1 - gd) + zs
        return abs((z - 1) / (z + 1))
    y = (1 - gd) / (1 + gd) + (1 / zs if zs else INF)
    return abs((1 - y) / (1 + y))


def smith(prog, rng, n):
    cases = []
    edge = [0, 1, -1, 1j, -1j, 0.6 + 0.8j, 1e-5, -1e-3j, -0.999, 0.9999 + 1e-4j, 1 / 3, -1 / 3, 0.4 + 0.2j, 0.5j,
            -0.2, 1e-9, 0.99999j, 0.8 - 0.6j]
    for i in range(n + len(edge)):
        if i < len(edge):
            g = complex(edge[i])
            z0, mv = 50.0, [0, 0.125, 0.25, 0.5, 1.0][i % 5]
        else:
            r = [rng.random() ** 0.5, 1 - 10 ** rng.uniform(-6, -1), 10 ** rng.uniform(-6, -1)][i % 3]
            g = cmath.rect(r, rng.uniform(-PI, PI))
            if i % 20 == 0:  # a pure reactance, |Γ| = 1 but for the last bit
                x = float(10 ** rng.uniform(-1, 1))
                g = (1j * x - 1) / (1j * x + 1)
                while abs(g) > 1:
                    g *= 1 - 1.2e-16
            z0, mv = float(10 ** rng.uniform(-1, 4)), float(rng.uniform(0, 5))
        cases.append((g, z0, mv, i % 2 == 0, (i // 2) % 2 == 0, float(10 ** rng.uniform(3, 12)),
                      float(rng.uniform(0.01, 1)), i))
    blocks = [[NOTES[(i // 4) % 2], f"set smith.points.0.gamma [{g.real!r}, {g.imag!r}]", f"set smith.z0 {z0!r}",
               f"set smith.input.move_wl {mv!r}", f"set smith.input.move_toward {'generator' if gen else 'load'}",
               f"set smith.input.stub {'series' if ser else 'shunt'}", "set smith.lengths_in_metres on",
               f"set smith.frequency {f!r}", f"set smith.velocity_factor {vf!r}"]
              for g, z0, mv, gen, ser, f, vf, i in cases]
    for (g, z0, mv, gen, ser, f, vf, i), rows in zip(cases, run(prog, blocks, "smith")):
        d = Rows(rows)
        c = f"Γ={g:.7g} z0={z0:.6g} move={mv:.5g} {'gen' if gen else 'load'} {'series' if ser else 'shunt'} " \
            f"f={f:.5g} vf={vf:.4g} {NOTES[(i // 4) % 2]}"
        a = abs(g)
        q = nums(d["Γ"])
        same("|Γ|", q[0], a, c)
        if a > 0:
            same("angle of Γ", q[1], ang(g), c, period=360)
        re_im = rect(d["Γ"].split("  ")[1])
        same("Γ real and imaginary", re_im[0], g.real, c)
        same("Γ real and imaginary", re_im[1], g.imag, c)

        def imp(label, w, k, slack=0.0):
            s = d.get(label)
            if abs(w) > 1e12:
                return text(label.split(",")[-1].strip() + " infinite", "∞" in (s or ""), True, c)
            p = rect(s) if s else None
            name = {"z": "z, y", "y": "z, y", "Z": "Z, Y", "Y": "Z, Y"}.get(label, "moved " + label[-1])
            same(name, p and p[0], w.real * k, c, 1e-12 * abs(w * k) + slack)
            same(name, p and p[1], w.imag * k, c, 1e-12 * abs(w * k) + slack)

        big = 1e30
        z = (1 + g) / (1 - g) if g != 1 else big
        y = (1 - g) / (1 + g) if g != -1 else big
        # 1 - |Γ|^2 is known to 1e-16 only, so Re z of a point on the rim is only known to about that times |z|^2
        imp("z", z, 1), imp("Z", z, z0), imp("y", y, 1), imp("Y", y, 1 / z0)
        rim = 1 - a < 1e-15
        same("SWR", first(d["SWR"]), INF if rim else (1 + a) / (1 - a), c)
        same("return loss", first(d["Return loss"]), INF if a == 0 else -20 * math.log10(a) + 0.0, c, 1e-12)
        same("mismatch loss", first(d["Mismatch loss"]), INF if rim else -10 * math.log10(1 - a * a) + 0.0, c, 1e-12)
        same("power reflected", first(d["Power reflected"]), 100 * a * a, c)
        th = cmath.phase(g)
        lam = vf * C0 / f

        def length(label, want, what, metres=True):
            q = nums(d[label]) if label in d else [None]
            same(what, q[0], want, c, period=0.5)
            if metres and q[0] is not None:
                same(what + ", metres", q[1] if len(q) > 1 else None, want * lam, c, period=0.5 * lam)

        if a < 1e-9:
            text("matched: no V max to give", d["To V max"], "none, no reflection", c)
            same("matched: SWR 1", first(d["SWR"]), 1.0, c, 1e-8)
        if a > 0:
            length("Toward generator", wrap((PI - th) / (4 * PI)), "rim scales", False)
            length("Toward load", wrap((PI + th) / (4 * PI)), "rim scales", False)
            length("To V max", wrap(th / (4 * PI)), "to V max, V min")
            length("To V min", wrap((th + PI) / (4 * PI)), "to V max, V min")
        gm = g * cmath.exp((-4j if gen else 4j) * PI * mv)
        lab = [k for k in d if "λ toward" in k and k.endswith("z")]
        same("move length", first(lab[0]) if lab else None, mv, c)
        # near the rim the last bits of the turn decide where infinity lies
        zm = (1 + gm) / (1 - gm) if abs(1 - gm) > 1e-13 else big
        if lab:
            sl = 1e-14 * abs(zm) ** 2 if zm != big else 0
            imp(lab[0], zm, 1, sl), imp(lab[0][:-1] + "Z", zm, z0, sl * z0)
        if 0 < a and not rim:
            sol = stubs(g, ser)
            for k, (dd, s, o) in enumerate(sol, 1):
                gap = min(abs(sol[0][0] - sol[1][0]), 1)
                if gap < 1e-9:
                    continue
                length(f"{nth[k]} stub, d", dd, "stub distance d")
                length(f"{nth[k]} stub, short stub", s, "stub length", False)
                length(f"{nth[k]} stub, open stub", o, "stub length", False)
                # is it a match at all? Start from the printed lengths and polish them: the perfect match
                # must lie within the last printed digit
                for kind, short in (("short", True), ("open", False)):
                    p = [first(d.get(f"{nth[k]} stub, d")), first(d.get(f"{nth[k]} stub, {kind} stub"))]
                    if None in p:
                        continue
                    left = residual(g, dd, s if short else o, ser, short)
                    note("stub: Γ left by the exact match < 1e-6", left < 1e-6, left, 0, c)
                    left = residual(g, p[0].v, p[1].v, ser, short)
                    # d|Γ|/dd and d|Γ|/dl are at most 4 pi (1 + SWR-like slope of the stub's susceptance)
                    b = 2 * a / math.sqrt(1 - a * a)
                    lim = 2 * PI * 5.1e-5 * ((1 + b * b) + 2 * b * math.sqrt(1 + b * b) + 2)
                    note("stub: Γ left by the printed lengths", left < lim, left, f"< {lim:.2g}", c)
            s = (1 + a) / (1 - a)
            quarter = sorted([(wrap(th / (4 * PI)), z0 * math.sqrt(s), "V max"),
                              (wrap((th + PI) / (4 * PI)), z0 / math.sqrt(s), "V min")])
            for k, (dd, zq, where) in enumerate(quarter, 1):
                length(f"{nth[k]} quarter wave, d", dd, "quarter wave, d")
                got = first(d.get(f"{nth[k]} quarter wave, section Z₀"))
                same("quarter wave, section Z0", got, zq, c)
                # carry the load back: along Z0 to the section, through the section (Zin = Z1²/Z), against Z0
                gd = g * cmath.exp(-4j * PI * dd)
                zin = zq**2 / (z0 * (1 + gd) / (1 - gd))
                left = abs((zin - z0) / (zin + z0))
                note("quarter wave: Γ left by the match < 1e-6", left < 1e-6, left, 0, c)
                text("quarter wave, V max or V min", where in d.get(f"{nth[k]} quarter wave, d", ""), True, c)
        else:
            text("no stub offered when matched or on the rim", any("stub" in k or "quarter" in k for k in d), False, c)


# ---------------------------------------------------------------- waves in media
# curl E = -jwμ H, curl H = (σ+jwε) E, so g^2 = jwμ(σ+jwε), η = jwμ/g. With s = σ/wε:
# β = w sqrt(με/2) sqrt(sqrt(1+s^2)+1) and αβ = wμσ/2 (imaginary part of g^2), which keeps α exact for small s.
# Group velocity: differentiate g^2 at fixed σ, ε: 2 g g' = -2wμε + jμσ, v_g = 1/Im g'.
# Boundary at normal incidence: E and H are continuous, so 1+Γ = τ and (1-Γ)/η1 = τ/η2. The power that enters is
# Re(E H*)/2 at the boundary, over the incident wave's own Re(1/η1*)/2. In a lossy medium 1 the two waves interfere:
# entering = 1 - |Γ|^2 + 2 Im(Γ) Im(1/η1)/Re(1/η1) up to sign, so reflected + entering is not 100 %.


class Medium:
    def __init__(self, f, er, mr, sigma):
        self.w = w = 2 * PI * f
        self.e, self.m, self.sigma = er * EPS0, mr * MU0, sigma
        self.s = sigma / (w * self.e)
        self.beta = w * math.sqrt(self.m * self.e / 2) * math.sqrt(math.hypot(1, self.s) + 1)
        self.alpha = w * self.m * sigma / (2 * self.beta)
        self.g = complex(self.alpha, self.beta)
        self.eta = 1j * w * self.m / self.g
        self.vg = 1 / ((-2 * w * self.m * self.e + 1j * self.m * sigma) / (2 * self.g)).imag


def one_medium(d, pre, m, c):
    def row(label):
        return d.get(pre + label)

    def nth(label, k=0):
        q = nums(row(label)) if row(label) else []
        return q[k] if len(q) > k else None

    lam = 2 * PI / m.beta
    same("σ/ωε", nth("σ/ωε"), m.s, c)
    same("α", nth("α"), m.alpha, c)
    same("α in dB/m", nth("α", 1), m.alpha * NP_DB, c)
    same("β", nth("β"), m.beta, c)
    same("λ", nth("λ = 2π/β"), lam, c)
    vp = m.w / m.beta
    same("phase velocity", nth("v_p = ω/β"), vp, c)
    same("phase velocity / c", nth("v_p = ω/β", 1), vp / C0, c)
    same("|η|", nth("η"), abs(m.eta), c)
    same("angle of η", nth("η", 1), ang(m.eta), c)
    th = math.degrees(math.atan(m.s))
    same("angles θ, arg η, arg γ", nth("θ = atan(σ/ωε)"), th, c)
    same("angles θ, arg η, arg γ", nth("arg η = θ/2"), th / 2, c)
    same("angles θ, arg η, arg γ", nth("arg γ = 90° − θ/2"), 90 - th / 2, c)
    kind = ("perfect dielectric" if m.s == 0 else "imperfect dielectric" if m.s < 0.1 else
            "good conductor" if m.s > 10 else "in between: use exact forms")
    text("regime (limits 0.1 and 10)", row("regime"), kind, c)
    if m.s > 0:
        same("group velocity", nth("v_g = dω/dβ"), m.vg, c)
        same("δ", nth("δ = 1/α"), 1 / m.alpha, c)
        same("δ/λ", nth("δ / λ"), 1 / m.alpha / lam, c)
        same("loss per λ", nth("loss per λ"), m.alpha * lam * NP_DB, c)
        same("lag of H", nth("H lags E by"), ang(m.eta), c)
        same("lag of H, time", nth("H lags E by", 1), cmath.phase(m.eta) / m.w, c)
        same("frequency where σ = ωε", nth("σ = ωε at"), m.sigma / (2 * PI * m.e), c)
        if kind == "good conductor":
            a = math.sqrt(m.w * m.m * m.sigma / 2)
            short = (a, a, math.sqrt(m.w * m.m / m.sigma), 45.0)
        elif kind == "imperfect dielectric":
            short = (m.sigma / 2 * math.sqrt(m.m / m.e), m.w * math.sqrt(m.m * m.e), math.sqrt(m.m / m.e),
                     math.degrees(m.s / 2))
        else:
            return
        for lab, v, exact in zip(("α", "β", "|η|"), short, (m.alpha, m.beta, abs(m.eta))):
            same("shortcut values", nth("shortcut " + lab), v, c)
            same("shortcut errors", nth("shortcut " + lab, 1), abs(v / exact - 1) * 100, c)
        same("shortcut values", nth("shortcut arg η"), short[3], c)
        same("shortcut values", nth("shortcut arg η", 1), ang(m.eta), c)


def media(prog, rng, n):
    def med(f):
        er, mr = (float(10 ** rng.uniform(0, 2)) if rng.random() < 0.8 else 1.0 for _ in range(2))
        k = rng.integers(0, 6)
        if k == 0:
            return er, mr, 0.0
        s = 10 ** [0, rng.uniform(-6, -2), rng.uniform(-2, 0), rng.uniform(-1.3, 1.3), rng.uniform(1, 8), 0][k]
        sig = s * 2 * PI * f * er * EPS0 if k < 5 else 10 ** rng.uniform(-12, 9)
        return er, mr, float(min(max(sig, 1e-12), 1e9))

    cases = []
    for f, m2, m1 in [(1e9, (1, 1, 0), (1, 1, 0)), (1e9, (4, 1, 0), (1, 1, 0)), (1e9, (1, 1, 5.8e7), (1, 1, 0)),
                      (1e4, (81, 1, 4), (1, 1, 0)), (1e9, (81, 1, 4), (81, 1, 4)), (1e3, (1, 1, 1e9), (1, 1, 1e9)),
                      (1e11, (100, 100, 1e-12), (1, 1, 1e-12)), (1e3, (1, 100, 1e9), (100, 1, 0)),
                      (1e9, (4, 4, 0), (1, 1, 0)), (1e9, (2, 1, 0.5), (2, 1, 5e7)), (1e9, (1, 1, 0), (1, 1, 5.8e7))]:
        cases += [(f, m2, m1, False), (f, m2, m1, True)]
    for i in range(n):
        f = float(10 ** rng.uniform(3, 11))
        cases.append((f, med(f), med(f), i % 2 == 1))
    blocks = [[NOTES[(i // 2) % 2], f"set media.scene {'two-media' if two else 'one-medium'}", f"set media.frequency {f!r}"]
              + [f"set media.{nm}.{k} {float(v)!r}" for nm, m in (("medium", m2), ("medium_1", m1))
                 for k, v in zip(("eps_r", "mu_r", "conductivity"), m)]
              for i, (f, m2, m1, two) in enumerate(cases)]
    for i, ((f, p2, p1, two), rows) in enumerate(zip(cases, run(prog, blocks, "media"))):
        d = Rows(rows)
        c = f"f={f:.6g} medium=(εr {p2[0]:.5g}, μr {p2[1]:.5g}, σ {p2[2]:.5g})"
        m2 = Medium(f, *p2)
        if not two:
            one_medium(d, "", m2, c)
            continue
        c += f" medium_1=(εr {p1[0]:.5g}, μr {p1[1]:.5g}, σ {p1[2]:.5g})"
        m1 = Medium(f, *p1)
        one_medium(d, "Medium 2, ", m2, c)
        # η2 - η1 loses digits when the media are alike; 1e-15 of the sum is all a double can hold
        gam = (m2.eta - m1.eta) / (m2.eta + m1.eta)
        tau = 2 * m2.eta / (m2.eta + m1.eta)
        q = nums(d["Γ = (η₂−η₁)/(η₂+η₁)"].replace("∠", " "))
        same("boundary |Γ|", q[0], abs(gam), c, 1e-15)
        if abs(gam) > 1e-9:
            same("boundary angle of Γ", q[1], ang(gam), c, period=360)
        q = nums(d["τ = 1 + Γ"])
        same("boundary |τ|", q[0], abs(tau), c, 1e-15)
        same("boundary angle of τ", q[1], ang(tau), c, 1e-6, period=360)
        same("reflected power", first(d["reflected power"]), 100 * abs(gam) ** 2, c)
        inside = ((1 + gam) * ((1 - gam) / m1.eta).conjugate()).real / (1 / m1.eta).conjugate().real
        other = abs(tau) ** 2 * (1 / m2.eta).real / (1 / m1.eta).real
        note("own check: power is continuous across", abs(inside - other) < 1e-9 * other + 1e-13, inside, other, c)
        same("power entering medium 2", first(d["entering medium 2"]), 100 * other, c)
        if m1.s == 0:
            a, b = first(d["reflected power"]), first(d["entering medium 2"])
            note("reflected + entering = 100 % (lossless 1)", abs(a.v + b.v - 100) <= a.h + b.h + 1e-9, a.v + b.v, 100, c)
            g = abs(gam)
            same("SWR in medium 1", first(d["SWR in medium 1"]), (1 + g) / (1 - g), c, 1e-15 * 2 / (1 - g) ** 2)
        else:
            text("no SWR in a lossy medium 1", "SWR in medium 1" in d, False, c)
        for lab, m in (("₁", m1), ("₂", m2)):
            q = nums(d["η" + lab])
            same("boundary η₁, η₂", q[0], abs(m.eta), c)
            same("boundary η₁, η₂ angle", q[1], ang(m.eta), c)
            same("boundary λ₁, λ₂", first(d["λ" + lab]), 2 * PI / m.beta, c)
        if m2.s:
            same("δ", first(d["δ₂"]), 1 / m2.alpha, c)


# ---------------------------------------------------------------- transmission line, steady state
# V(d) = A (e^{gd} + Γ e^{-gd}), I(d) = A/Z0 (e^{gd} - Γ e^{-gd}), d from the load, g = α + j 2 pi per wavelength.
# The generator loop Vg = V(l) + Zg I(l) gives A, without ever dividing by an infinite impedance.
# Powers: Re(V I*)/2; available |Vg|^2/(8 Rg). A line with real Z0 and loss α has R' = αZ0 and G' = α/Z0, so the
# line itself burns the integral of (α Z0 |I|^2 + α |V|^2/Z0)/2: input = load + line, checked below by quadrature.


def polar(what, s, w, c, floor=1e-12):
    """'1.2 V ∠ 30°'; the angle only counts where the value is not zero."""
    q = nums(s) if s else [None, None]
    same(what, q[0], abs(w), c, floor)
    if abs(w) > 1e-6 and len(q) > 1:
        same(what + ", angle", q[1], ang(w), c, 1e-9, period=360)


def impedance(what, s, v, i, c):
    if abs(i) < 1e-13 * max(abs(v), 1e-3):
        return text(what + " open", "∞" in (s or ""), True, c)
    z = v / i
    p = rect(s) if s else None
    # an impedance far above Z0 near an open point: V/I carries the rounding of I
    sl = 1e-13 * abs(z) * max(1, abs(z) / 50) + 1e-11
    same(what, p and p[0], z.real, c, sl)
    same(what, p and p[1], z.imag, c, sl)


GL_X, GL_W = np.polynomial.legendre.leggauss(80)


def line(prog, rng, n):
    cases = []
    base = dict(z0=50.0, load="custom", load_r=100.0, load_x=50.0, generator_r=50.0, generator_x=0.0,
                generator_voltage=1.0, length_wl=1.25, loss_db=0.0, probe=0.6)
    for e in [{}, dict(load="matched"), dict(load="short"), dict(load="open"), dict(load="short", length_wl=0.25),
              dict(load="open", length_wl=0.25), dict(load="open", length_wl=0.5), dict(load="short", length_wl=0.5),
              dict(load="short", length_wl=0.125), dict(load="short", length_wl=0.25, generator_r=0.0),
              dict(load_r=0.0, load_x=70.0), dict(load_r=0.0, load_x=0.0), dict(load_r=50.0, load_x=0.0),
              dict(load_r=100.0, load_x=0.0, z0=70.710678, length_wl=0.25), dict(generator_r=0.0, loss_db=3.0),
              dict(loss_db=12.0, load="short"), dict(loss_db=12.0, load="open", length_wl=0.05),
              dict(loss_db=6.0, load="matched"), dict(probe=0.0), dict(probe=1.0), dict(length_wl=0.05),
              dict(length_wl=3.0, loss_db=1.0, probe=1.0), dict(load_r=10000.0, load_x=-10000.0, z0=1.0),
              dict(generator_r=10000.0, generator_x=10000.0, loss_db=0.01), dict(load_r=20.0, load_x=0.0),
              dict(generator_r=20.0, generator_x=10.0), dict(generator_voltage=1000.0), dict(generator_voltage=0.01),
              dict(load_r=0.0, load_x=195.0), dict(z0=147.2, load_r=0.0, load_x=649.0), dict(load_r=0.0, load_x=-30.0),
              dict(load="open", length_wl=0.25, generator_r=0.0), dict(load="short", length_wl=0.5, generator_r=0.0),
              dict(load="short", length_wl=0.125, generator_r=0.0, generator_x=-50.0)]:
        cases.append(dict(base, **e))
    lg = lambda a, b: float(10 ** rng.uniform(a, b))
    for i in range(n):
        near = lg(-1, 1)
        z0 = lg(0, 3)
        cases.append(dict(
            z0=z0, load=(["custom"] * 7 + ["matched", "short", "open"])[rng.integers(0, 10)],
            load_r=[min(z0 * near, 1e4), lg(-2, 4), 0.0][rng.choice(3, p=[0.6, 0.3, 0.1])],
            load_x=float(rng.choice([-1, 1]) * min(1e4, [z0 * lg(-1, 1), lg(-2, 4), 0.0][rng.integers(0, 3)])),
            generator_r=[z0, min(1e4, z0 * lg(-1, 1)), 0.0][rng.choice(3, p=[0.2, 0.7, 0.1])],
            generator_x=float(rng.choice([-1, 1]) * [0.0, z0 * lg(-1, 1)][rng.integers(0, 2)]),
            generator_voltage=lg(-2, 3), length_wl=float(rng.choice([rng.uniform(0.05, 3), rng.integers(1, 24) / 8])),
            loss_db=float(rng.choice([0, rng.uniform(0, 12), lg(-3, 0)])), probe=float(rng.random())))
    blocks = [[NOTES[i % 2], "set line.mode sinusoidal"] + [f"set line.{k} {v!r}" if k != "load" else f"set line.load {v}"
               for k, v in q.items()] for i, q in enumerate(cases)]
    for i, (q, rows) in enumerate(zip(cases, run(prog, blocks, "line"))):
        d = Rows(rows)
        c = " ".join(f"{k}={v:.6g}" if k != "load" else f"load={v}" for k, v in q.items() if q["load"] == "custom"
                     or not k.startswith("load_"))
        z0, l, vg = q["z0"], q["length_wl"], q["generator_voltage"]
        zg = complex(q["generator_r"], q["generator_x"])
        zl = complex(q["load_r"], q["load_x"])
        g = {"matched": 0j, "short": -1 + 0j, "open": 1 + 0j, "custom": (zl - z0) / (zl + z0)}[q["load"]]
        lossy = q["loss_db"] > 0
        gam = q["loss_db"] / NP_DB / l + 2j * PI

        def turn(x):  # exp(g x), exact at the quarter waves
            k = (4 * x) % 4
            u = 1j ** int(k) if k == int(k) else cmath.exp(2j * PI * x)
            return u * math.exp(gam.real * x)

        loop = turn(l) + g / turn(l) + zg / z0 * (turn(l) - g / turn(l))
        if abs(loop) < 1e-13 * (1 + abs(zg) / z0):  # an ideal source on a lossless resonance: V and I have no limit
            for k in ("V at the input", "V at the load", "I at the load", "power into line", "At the probe, V", "At the probe, I"):
                text("resonance on an ideal source: no steady value", d[k], "none: resonance without loss", c)
            same("SWR", first(d["SWR"]), INF, c)
            continue
        amp = vg / loop
        V = lambda x: amp * (turn(x) + g / turn(x))
        I = lambda x: amp / z0 * (turn(x) - g / turn(x))
        a = abs(g)
        polar("Γ at the load", d["Γ at the load"], g, c)
        rim = 1 - a < 1e-15
        same("SWR", first(d["SWR at the load" if lossy else "SWR"]), INF if rim else (1 + a) / (1 - a), c)
        if lossy:
            b = a / abs(turn(l)) ** 2
            same("SWR at the input", first(d["SWR at the input"]), (1 + b) / (1 - b), c)
        same("return loss", first(d["return loss"]), INF if a == 0 else -20 * math.log10(a) + 0.0, c, 1e-12)
        same("mismatch loss", first(d["mismatch loss"]), INF if rim else -10 * math.log10(1 - a * a) + 0.0, c, 1e-12)
        vin, iin, vl, il = V(l), I(l), V(0), I(0)
        size = abs(vg)
        impedance("Z in", d["Z in"], vin, iin, c)
        if lossy:
            polar("Γ at the input", d["Γ at the input"], g / turn(l) ** 2, c)
        polar("V at the input", d["V at the input"], vin, c, 1e-12 * size)
        polar("V at the load", d["V at the load"], vl, c, 1e-12 * size)
        polar("I at the load", d["I at the load"], il, c, 1e-12 * size)
        pin, pl = (vin * iin.conjugate()).real / 2, (vl * il.conjugate()).real / 2
        x = (GL_X + 1) * l / 2
        e = np.exp(gam * x)
        vv, ii = abs(amp * (e + g / e)) ** 2, abs(amp / z0 * (e - g / e)) ** 2
        burnt = float(np.sum(GL_W * (gam.real * z0 * ii + gam.real * vv / z0)) / 2 * l / 2)
        note("own check: input = load + line loss", abs(pin - pl - burnt) < 1e-9 * abs(vin * iin) + 1e-15, pin, pl + burnt, c)
        eps = 1e-13 * (abs(vin * iin) + abs(vl * il)) + 1e-18
        same("power into line", first(d["power into line"]), pin, c, eps)
        same("power in load", first(d["power in load"]), pl, c, eps)
        rg = q["generator_r"]
        same("available power", first(d["available power"]), vg**2 / 8 / rg if rg else INF, c)
        if rg:
            same("delivered / available", first(d["delivered / available"]), 100 * pl / (vg**2 / 8 / rg), c, 1e-9)
        if not lossy and a > 1e-12:
            th = cmath.phase(g)
            for k, x in (("first V max", wrap(th / 4 / PI)), ("first V min", wrap((th + PI) / 4 / PI))):
                if x > l + 1e-9:
                    text("V max or V min beyond a short line", "too short" in d[k], True, c)
                elif x < l - 1e-9:
                    same("first V max, V min", first(d[k]), x, c, period=0.5)
        x = (1 - q["probe"]) * l
        same("probe distance", first(d["At the probe, from the load"]), x, c)
        polar("V at the probe", d["At the probe, V"], V(x), c, 1e-12 * size)
        polar("I at the probe", d["At the probe, I"], I(x), c, 1e-12 * size)
        impedance("Z at the probe", d["At the probe, Z = V/I"], V(x), I(x), c)
        polar("Γ at the probe", d["At the probe, Γ(d)"], g / turn(x) ** 2, c)


# ---------------------------------------------------------------- transmission line, transient
# Branin's delay equations with resistive ends, solved backwards in time instead of by the bounce table:
# forward wave at the generator u(t) = Vg(t) Z0/(Rg+Z0) + Γg r(t), r(t) = ΓL u(t-2); times in one-way delays.
# V(z,t) = u(t-z) + ΓL u(t-2+z), I = [u(t-z) - ΓL u(t-2+z)]/Z0. Final step value: a plain divider.
# RC-like: a short open line behind Rg >> Z0 is a capacitor C = T/Z0, V = Vg (1 - exp(-t/(Rg C))) to order Z0/Rg.


def transient(prog, rng, n):
    base = dict(z0=50.0, transient_generator_r=25.0, transient_load_r=100.0, transient_load_open=False, pulse=False,
                pulse_width_delays=0.4, transient_length=3.0, velocity_factor=0.66, generator_voltage=1.0, probe=0.6,
                shown_delays=8.0, t=3.3)
    cases = [dict(base, **e) for e in [
        {}, dict(t=0.0), dict(t=1.0), dict(t=2.0), dict(transient_load_open=True, transient_generator_r=50.0),
        dict(transient_load_r=0.0, pulse=True, transient_generator_r=50.0), dict(transient_load_r=0.0),
        dict(transient_generator_r=0.0), dict(transient_generator_r=0.0, transient_load_open=True, t=7.7),
        dict(transient_generator_r=0.0, transient_load_r=0.0, t=5.5), dict(transient_load_r=50.0, t=1.5),
        dict(transient_generator_r=450.0, transient_load_open=True, shown_delays=24.0, t=23.5),
        dict(pulse=True, pulse_width_delays=3.0, t=7.9), dict(probe=0.0), dict(probe=1.0), dict(transient_length=1e5),
        dict(transient_length=1e-3, velocity_factor=1.0)]]
    for i in range(n):
        sh = float(rng.uniform(3, 24))
        r = lambda: float(rng.choice([rng.uniform(0, 1000), 10 ** rng.uniform(-1, 3), 0.0], p=[0.45, 0.5, 0.05]))
        cases.append(dict(
            z0=float(10 ** rng.uniform(0, 3)), transient_generator_r=r(), transient_load_r=r(),
            transient_load_open=bool(rng.random() < 0.15), pulse=bool(rng.random() < 0.4),
            pulse_width_delays=float(rng.uniform(0.05, 3)), transient_length=float(10 ** rng.uniform(-3, 5)),
            velocity_factor=float(rng.uniform(0.2, 1)), generator_voltage=float(10 ** rng.uniform(-2, 3)),
            probe=float(rng.random()), shown_delays=sh, t=float(rng.uniform(0, sh))))
    rc = len(cases)
    for ratio, t in [(500, 23.5), (1000, 22.2), (300, 15.1), (1000, 10.4)]:
        cases.append(dict(base, z0=1.0, transient_generator_r=float(ratio), transient_load_open=True, shown_delays=24.0, t=t))
    word = lambda v: ("on" if v else "off") if isinstance(v, bool) else repr(v)
    blocks = [[NOTES[i % 2], "set line.mode transient", "set line.transient_clock.playing off"] + [
        f"set line.{'transient_clock.t' if k == 't' else k} {word(v)}" for k, v in q.items()] for i, q in enumerate(cases)]
    for i, (q, rows) in enumerate(zip(cases, run(prog, blocks, "line"))):
        d = Rows(rows)
        c = " ".join(f"{k}={v:.6g}" if isinstance(v, float) else f"{k}={v}" for k, v in q.items())
        z0, rg, rl, vg, t = (q[k] for k in ("z0", "transient_generator_r", "transient_load_r", "generator_voltage", "t"))
        gg = (rg - z0) / (rg + z0)
        gl = 1.0 if q["transient_load_open"] else (rl - z0) / (rl + z0)
        v1 = vg * z0 / (rg + z0)
        width = q["pulse_width_delays"] if q["pulse"] else INF

        def u(x):
            total, k = 0.0, 1.0
            while x > -1e-12:
                total += k * v1 * (x < width)
                x, k = x - 2, k * gg * gl
            return total

        V = lambda z: u(t - z) + gl * u(t - 2 + z)
        same("Γg, ΓL", first(d["Γg = (Rg−Z₀)/(Rg+Z₀)"]), gg, c)
        same("Γg, ΓL", first(d["ΓL = (R_L−Z₀)/(R_L+Z₀)"]), gl, c)
        same("first wave", first(d["first wave"].split("  ")[-1]), v1, c)
        same("one-way delay", first(d["one-way delay T"]), q["transient_length"] / (q["velocity_factor"] * C0), c)
        if not q["pulse"]:
            fv, fi = (vg, 0.0) if q["transient_load_open"] else (vg * rl / (rg + rl), vg / (rg + rl)) if rg + rl else (0.0, INF)
            rows = d["final V = Vg·R_L/(Rg+R_L)"], d["final I"]
            if abs(gg * gl) == 1:  # the waves never lose anything: V swings between 0 and 2 Vg, or I climbs for ever
                text("|Γg ΓL| = 1: no final value", all("never settles" in x for x in rows), True, c)
            else:
                same("final V", first(rows[0]), fv, c)
                same("final I", first(rows[1]), fi, c)
                # the last sum of the bounce series itself, V = v1 (1 + ΓL)/(1 - Γg ΓL)
                note("own check: divider = sum of all bounces", abs(v1 * (1 + gl) / (1 - gg * gl) - fv) < 1e-9 * vg + 1e-6 * vg * (abs(gg * gl) > 0.9999), 0, 0, c)
        else:
            text("no final value for a pulse", "final I" in d, False, c)
        k, waves = 0, 0
        while True:
            row = d.get(f"Wave at t = {k} T, " + ("back" if k % 2 else "to load"))
            if row is None:
                break
            same("waves in the bounce diagram", first(row), v1 * gl ** ((k + 1) // 2) * gg ** (k // 2), c)
            k += 1
        text("first wave is listed", k > 0, True, c)
        lab = [r for r in d if r.startswith("At t = ")]
        same("clock", first(lab[0].split(",")[0][7:]) if lab else None, t, c)
        got = {r.split(", ")[1]: d[r] for r in lab}
        same("V at the generator end", first(got.get("V generator end")), V(0.0), c, 1e-12 * vg)
        same("V at the probe", first(got.get("V at the probe")), V(q["probe"]), c, 1e-12 * vg)
        same("V at the load end", first(got.get("V load end")), V(1.0), c, 1e-12 * vg)
        z = q["probe"]
        same("I at the probe", first(got.get("I at the probe")), (u(t - z) - gl * u(t - 2 + z)) / z0, c, 1e-12 * vg / z0)
        if i >= rc:
            want = vg * (1 - math.exp(-t / (rg / z0)))
            q2 = first(got.get("V at the probe"))
            note("RC-like charging within Z0/Rg", abs(q2.v - want) < 1.5 * vg * z0 / rg, q2.text, want, c)


# ---------------------------------------------------------------- antennas
# Element fields: isotropic 1, Hertzian sin θ, thin dipole F = [cos(kL/2 cos θ) - cos(kL/2)]/sin θ (sinusoidal current).
# Array: sum a_n exp(j n ψ), ψ = kd cos γ + α; cos γ = sin θ cos φ (along x) or cos θ (along z).
# D = 4 pi U_max / P. Along x the φ integral of |AF|^2 is exact: the lag-m term gives 2 pi J0(k d m sin θ), so
# P = 2 pi sum_m r_m cos(mα) int F^2 J0(kdm sin θ) sin θ dθ with r_m the autocorrelation of the amplitudes.
# Along z only θ is left. Both by Gauss-Legendre in cos θ; the maximum by a refined search over both angles.
# Radiation resistance: P = |I|^2 R/2 gives R = η0/(2 pi) int F^2 sin θ dθ, also in closed form (Balanis 4-70, Ci, Si).

GU, GW = np.polynomial.legendre.leggauss(700)


def element(kind, L, u):
    """Field against u = cos θ."""
    s2 = np.maximum(1 - u * u, 0)
    if kind == "isotropic":
        return np.ones_like(u)
    if kind == "hertzian":
        return np.sqrt(s2)
    h = PI * L
    with np.errstate(divide="ignore", invalid="ignore"):
        # cos A - cos B = 2 sin((A+B)/2) sin((B-A)/2) keeps digits next to the axis
        f = 2 * np.sin(h * (1 + np.abs(u)) / 2) * np.sin(h * (1 - np.abs(u)) / 2) / np.sqrt(s2)
    return np.where(s2 > 1e-24, f, 0.0)


def amplitudes(n, taper):
    return np.array([math.comb(n - 1, k) for k in range(n)], float) if taper == "binomial" else np.ones(n)


def factor(a, psi):
    if len(a) > 2 and a[1] == len(a) - 1:  # binomial: (1 + z)^(N-1), free of rounding noise between its lobes
        return np.abs(np.cos(psi / 2)) ** (len(a) - 1)
    z, r = np.exp(1j * psi), 0
    for x in a[::-1]:
        r = r * z + x
    return np.abs(r) / a.sum()


class Pattern:
    def __init__(self, q):
        self.kind, self.L = q["element"], q["length_wl"]
        self.n, self.d, self.along_x = q["elements"], q["spacing_wl"], q["axis"] == "side-by-side"
        self.a = amplitudes(self.n, q["taper"])
        self.alpha, self.kd = math.radians(q["phase_deg"]), 2 * PI * self.d
        f2 = element(self.kind, self.L, GU) ** 2
        if self.n == 1:
            p = float(np.sum(GW * f2))
        elif self.along_x:
            r = np.correlate(self.a, self.a, "full")[self.n - 1:] / self.a.sum() ** 2
            st = np.sqrt(1 - GU * GU)
            p = sum((1 if m == 0 else 2) * r[m] * math.cos(m * self.alpha)
                    * float(np.sum(GW * f2 * special.j0(self.kd * m * st))) for m in range(self.n))
        else:
            p = float(np.sum(GW * f2 * factor(self.a, self.kd * GU + self.alpha) ** 2))
        self.power = p / 2  # mean of F^2 AF^2 over the sphere
        self.top = 1.0
        self.top = self.peak()
        self.D = self.top**2 / self.power

    def raw(self, u, cx):
        """u = cos θ, cx = sin θ cos φ."""
        f = element(self.kind, self.L, np.asarray(u, float))
        if self.n > 1:
            f = f * factor(self.a, self.kd * (np.asarray(cx) if self.along_x else np.asarray(u)) + self.alpha)
        return np.abs(f)

    def at(self, th, ph):
        """Field over its largest value, angles in degrees."""
        t, p = np.radians(th), np.radians(ph)
        return self.raw(np.cos(t), np.sin(t) * np.cos(p)) / self.top

    def peak(self):
        if self.n == 1 or not self.along_x:
            g = lambda u: self.raw(u, 0)
            u = np.linspace(-1, 1, 20001)
            v = g(u)
            best = 0
            for i in np.argsort(v)[-3:]:
                lo, hi = max(-1, u[i] - 1e-4), min(1, u[i] + 1e-4)
                best = max(best, float(g(np.linspace(lo, hi, 2001)).max()))
            return best
        v = np.linspace(-1, 1, 20001)
        af = factor(self.a, self.kd * v + self.alpha)
        s = np.sqrt(1 - np.linspace(0, 1, 2001) ** 2)  # sin θ on a grid of cos θ
        half = np.maximum(af[10000:], af[10000::-1])
        reach = np.maximum.accumulate(half)
        f = np.abs(element(self.kind, self.L, np.linspace(0, 1, 2001)))
        i = int(np.argmax(f * reach[np.floor(s * 10000 + 1e-9).astype(int)]))
        k = int(np.argmax(half[: int(s[i] * 10000 + 1e-9) + 1]))
        sign = 1 if af[10000 + k] >= af[10000 - k] else -1
        # from the best grid point uphill in θ and φ, which keeps |cos γ| <= sin θ by itself
        t0, p0 = math.acos(i / 2000), math.acos(max(-1, min(1, sign * k / 10000 / max(s[i], 1e-9))))
        g = lambda x: -float(self.raw(math.cos(x[0]), math.sin(x[0]) * math.cos(x[1])))
        start = [[t0, p0], [t0 + 2e-3, p0], [t0, p0 + 2e-3]]
        r = optimize.minimize(g, start[0], method="Nelder-Mead",
                              options=dict(initial_simplex=start, xatol=1e-9, fatol=1e-13, maxiter=400))
        return -float(r.fun)


def dipole_r(L):
    """Balanis 4-70 with C the Euler constant, k l = 2 pi L; at the current maximum."""
    x = 2 * PI * L
    si, ci = special.sici(x)
    s2, c2 = special.sici(2 * x)
    g = np.euler_gamma
    return ETA0 / (2 * PI) * (g + math.log(x) - ci + math.sin(x) / 2 * (s2 - 2 * si)
                              + math.cos(x) / 2 * (g + math.log(x / 2) + c2 - 2 * ci))


CUT = np.arange(0, 360, 0.02)


class Cut:
    """A full circle of the pattern: lobes, half-power points and nulls from a fine table, then refined."""

    def __init__(self, fn):
        self.fn = fn
        v = self.v = fn(CUT)
        self.max = float(v.max())
        self.flat = self.max - float(v.min()) < 1e-9 * max(self.max, 1e-12)
        if self.flat:
            return
        up, dn = np.roll(v, 1), np.roll(v, -1)
        self.lobes = [self.polish(i, 1) for i in np.nonzero((v >= up) & (v > dn) & (v > 1e-12 * self.max))[0]]
        self.max = max(x[1] for x in self.lobes)
        low = [self.polish(i, -1) for i in np.nonzero((v <= up) & (v < dn))[0]]
        self.zeros = sorted(t for t, y in low if y < 1e-4 * self.max)  # deep enough to be called a null
        raw = sorted(t for t, y in low if y < 1e-8 * self.max)  # a true zero
        # two zeros with less than -60 dB between them are one null to anybody who measures; either count will do
        self.nulls = [t for k, t in enumerate(raw)
                      if len(raw) < 2 or fn(np.linspace(raw[k - 1] - (360 if k == 0 else 0), t, 60)).max() > 1e-3 * self.max]

    def polish(self, i, sign):
        c, w = CUT[i], 0.02
        for _ in range(5):
            t = np.linspace(c - w, c + w, 41)
            y = self.fn(t)
            k = int(np.argmax(sign * y))
            c, w = t[k], w / 15
        return float(c % 360), float(y[k])

    def width(self, t0):
        """Half-power width of the lobe at t0, None if it never falls 3 dB."""
        lim = self.max / math.sqrt(2)
        if self.v.min() > lim * (1 - 1e-9):
            return None
        i = int(round(t0 / 0.02)) % len(CUT)
        edge = []
        for s in (1, -1):
            y = np.roll(self.v[::s], -(i if s == 1 else len(CUT) - 1 - i))
            k = int(np.argmax(y < lim))
            t = np.linspace(max(0, k - 2.5) * 0.02, (k + 1.5) * 0.02, 4001)
            edge.append(float(t[np.argmax(self.fn(t0 + s * t) < lim)]))
        return edge[0] + edge[1]

    def neighbours(self, t0):
        """The lobes on either side of the one at t0; past a lobe below -60 dB the next one counts as well."""
        ls = sorted(self.lobes)
        i = min(range(len(ls)), key=lambda k: abs((ls[k][0] - t0 + 180) % 360 - 180))
        out = []
        for s in (1, -1):
            for k in range(1, len(ls)):
                out.append(ls[(i + s * k) % len(ls)])
                if out[-1][1] > 1e-3 * self.max:
                    break
        return out


def antenna(prog, rng, n):
    base = dict(element="dipole", length_wl=0.5, hertzian_length_wl=0.02, elements=1, axis="side-by-side",
                taper="uniform", spacing_wl=0.5, phase_deg=0.0, frequency=3e8, cut_phi_deg=0.0,
                elevation_cursor_deg=60.0, azimuth_cursor_deg=30.0)
    cases = [dict(base, length_wl=x) for x in (0.05, 0.1, 0.25, 0.4, 0.5, 0.75, 1.0, 1.2, 1.25, 1.3, 1.4, 1.5, 1.75, 2.0, 2.25,
                                               2.5, 2.75, 3.0)]
    cases += [dict(base, element="hertzian", hertzian_length_wl=x) for x in (0.005, 0.02, 0.1)]
    cases += [dict(base, **e) for e in [
        dict(element="isotropic"), dict(element="isotropic", elements=2), dict(element="isotropic", elements=2, phase_deg=180.0),
        dict(element="isotropic", elements=2, phase_deg=-90.0, spacing_wl=0.25), dict(elements=8), dict(elements=8, phase_deg=-90.0),
        dict(elements=8, phase_deg=-90.0, cut_phi_deg=60.0), dict(element="isotropic", elements=4, spacing_wl=1.5),
        dict(element="isotropic", elements=5, taper="binomial"), dict(elements=4, axis="collinear", spacing_wl=1.0),
        dict(element="isotropic", elements=10, spacing_wl=1.0), dict(element="isotropic", elements=10, spacing_wl=0.99),
        dict(element="isotropic", elements=10, spacing_wl=0.5, phase_deg=180.0), dict(elements=32, spacing_wl=2.0),
        dict(elements=32, spacing_wl=0.05), dict(elements=6, spacing_wl=0.3, phase_deg=170.0),
        dict(elements=32, spacing_wl=0.5, axis="collinear", phase_deg=-120.0), dict(elements=32, taper="binomial"),
        dict(element="isotropic", elements=4, spacing_wl=0.25, phase_deg=-90.0, axis="collinear"),
        dict(element="isotropic", elements=6, spacing_wl=0.3, phase_deg=180.0), dict(elements=5, spacing_wl=0.3, phase_deg=170.0),
        dict(element="isotropic", elements=6, spacing_wl=0.3, phase_deg=170.0, axis="collinear"),
        dict(elements=2, spacing_wl=0.5, phase_deg=180.0), dict(length_wl=1.0, elements=4, axis="collinear", spacing_wl=1.0)]]
    for i in range(n):
        el = ["dipole", "isotropic", "hertzian"][rng.choice(3, p=[0.6, 0.25, 0.15])]
        N = int(rng.choice([1, 2, 3, rng.integers(2, 33), rng.integers(2, 12)]))
        d = float(rng.choice([rng.uniform(0.05, 2), rng.uniform(0.2, 1), rng.integers(1, 9) / 4]))
        q = dict(base, element=el, length_wl=float(rng.choice([rng.uniform(0.05, 3), rng.uniform(0.05, 1.3)])),
                 hertzian_length_wl=float(rng.uniform(0.005, 0.1)), elements=N, spacing_wl=d,
                 axis=["side-by-side", "collinear"][rng.integers(0, 2)], taper=["uniform", "binomial"][int(rng.random() < 0.25)],
                 frequency=float(10 ** rng.uniform(6, 11)), cut_phi_deg=float(rng.choice([0, 90, rng.uniform(0, 180)])),
                 elevation_cursor_deg=float(rng.uniform(0, 360)), azimuth_cursor_deg=float(rng.uniform(0, 360)))
        if rng.random() < 0.5:
            q["phase_deg"] = float(rng.choice([0, rng.uniform(-180, 180)]))
        else:
            del q["phase_deg"]
            q["steer_deg"] = float(rng.uniform(0, 180))
        cases.append(q)
    blocks = [[NOTES[i % 2]] + [f"set antenna.{k} {v if isinstance(v, str) else repr(v)}" for k, v in q.items()] for i, q in enumerate(cases)]
    for i, (q, rows) in enumerate(zip(cases, run(prog, blocks, "antenna"))):
        d = Rows(rows)
        c = " ".join(f"{k}={v:.6g}" if isinstance(v, float) else f"{k}={v}" for k, v in q.items())
        steer = q.get("steer_deg")
        if steer is not None:
            al = -360 * q["spacing_wl"] * math.cos(math.radians(steer))
            q["phase_deg"] = (al + 180) % 360 - 180
        P = Pattern(q)
        lam = C0 / q["frequency"]
        s = nums(d["directivity D"])
        same("directivity D", s[0], P.D, c)
        same("directivity, dBi", s[1], 10 * math.log10(P.D), c, 1e-9)
        s = nums(d["A_e = λ²D/4π"])
        same("effective area", s[0], P.D / 4 / PI, c)
        same("effective area, m²", s[1], P.D / 4 / PI * lam**2, c)
        # element
        if "Element, R at current max" in d or P.n == 1:
            if P.kind == "dipole":
                r = dipole_r(P.L)
                num = ETA0 / 2 / PI * float(np.sum(GW * element("dipole", P.L, GU) ** 2))
                note("own check: R closed form = integral", abs(r / num - 1) < 1e-6, r, num, c)
                same("length", first(d["Element, length L"]), P.L * lam, c)
                same("radiation resistance at maximum", first(d["Element, R at current max"]), r, c)
                sn = math.sin(PI * P.L) ** 2
                got = d["Element, R at the feed"]
                if sn < 1e-6:
                    text("radiation resistance at the feed → ∞", "∞" in got, True, c)
                else:
                    same("radiation resistance at the feed", first(got), r / sn, c, 1e-12 * r / sn**2)
            elif P.kind == "hertzian":
                same("length", first(d["Element, length ℓ"]), q["hertzian_length_wl"] * lam, c)
                same("Hertzian resistance, η0 2π/3 (ℓ/λ)²", first(d["Element, R ≈ 80π²(ℓ/λ)²"]),
                     ETA0 * 2 * PI / 3 * q["hertzian_length_wl"] ** 2, c)
        # array numbers
        if P.n > 1:
            kd, al = 360 * P.d, q["phase_deg"]
            s = nums(d["Array, kd"])
            same("kd", s[0], kd, c)
            same("kd", s[1], math.radians(kd), c)
            same("α", first(d["Array, α"]), al, c, 1e-9, period=360)
            s = nums(d["Array, visible ψ"].replace("…", " "))
            same("visible range of ψ", s[0], al - kd, c, 1e-9)
            same("visible range of ψ", s[1], al + kd, c, 1e-9)
            s = nums(d["Array, length (N−1)d"])
            same("array length", s[0], (P.n - 1) * P.d, c)
            same("array length", s[1], (P.n - 1) * P.d * lam, c)
            g0 = [d[k] for k in d if k.startswith("Array, cos γ₀")][0]
            if steer is not None:
                got = nums(g0.split("=")[1])[0]
                same("γ₀ when steered", got, steer, c)
                w = nums(g0.split("(")[1])
                same("off broadside", w[0], abs(steer - 90), c)
            elif abs(al) > kd * (1 + 1e-12):
                text("γ₀: no real angle", "no real angle" in g0, True, c)
            else:
                # with several lobes the tab may name any of them: the label then has to say 2πm
                lab = [k for k in d if k.startswith("Array, cos γ₀")][0]
                ms = [0] if "2πm" not in lab else range(-6, 7)
                got = nums(g0.split("=")[1])[0]
                can = [math.degrees(math.acos(max(-1, min(1, (360 * m - al) / kd)))) for m in ms
                       if abs(360 * m - al) <= kd * (1 + 1e-9)] + ([0.0] if abs(al) == 180 and P.d == 0.5 else [])
                same("γ₀ from α", got, min(can, key=lambda x: abs(x - got.v)), c)
            lobes = sorted(math.degrees(math.acos(max(-1, min(1, (360 * m - al) / kd)))) for m in range(-6, 7)
                           if abs(360 * m - al) <= kd * (1 + 1e-9))
            s = d["Array, lobes at ψ = 2πm"]
            got = nums(s.split("γ =")[1].replace("…", "")) if "γ =" in s else []
            text("number of grating-lobe angles", len(got) == len(lobes) or (len(got) < len(lobes) and "…" in s), True, c)
            for a, b in zip(got, lobes):
                same("grating-lobe angles", a, b, c)
        # values at the cursors
        t, p = q["elevation_cursor_deg"], q["cut_phi_deg"]
        th, ph = (t, p) if t <= 180 else (360 - t, p + 180)
        for lab, th, ph in (("Cursor, elevation", th, ph), ("Cursor, azimuth", 90.0, q["azimuth_cursor_deg"])):
            s = nums(d[lab].replace("θ", " ").replace("φ", " ").split("D(")[0]) + nums(d[lab].split("=")[-1])
            same("cursor angles", s[0], th, c)
            same("cursor angles", s[1], ph, c, period=360)
            v = float(P.at(np.array([th]), np.array([ph]))[0])
            sl = 1e-9
            same("pattern at the cursor", s[2], v, c, sl)
            if v > 1e-5:
                same("pattern at the cursor, dB", s[3], unit_db(v), c, 1e-6)
                same("directivity at the cursor", s[4], unit_db(v) + 10 * math.log10(P.D), c, 1e-6)
        beams(d, P, c)
        cuts(d, P, q["cut_phi_deg"], c)


# ---------------------------------------------------------------- J-pole
# Walked with chain matrices from both ends to the tap, V and I as a pair; the program uses tangent formulas instead.
# Tip: V = 1, I = 0, then the radiator as a lossy line Za, αl = R/Za, βl = 2πl/λ + 2X/Zd, with R + jX = η0/4π (Cin 2π + j Si 2π),
# Zd = 120 (ln(l/a) - 1) and Za = 90 (ln(2l/a) - 1): 1.5 times the average impedance 60 (ln(2l/a) - 1) of a single wire,
# a fit to 21 J-poles in NEC-2, good to 20 % in R. Then the section, Zs = η0 v/π acosh(s/D), down to the tap.
# Middle of the bar: V = 0, I = 1, then half the bar and the section up to the tap.


def j_ends(q, f):
    """Impedance at the end of the radiator and at the tap."""
    lam0, v = C0 / q["frequency"], q["velocity_factor"]
    l, sec, tap = (q[k] * lam0 for k in ("radiator_wl", "section_wl", "tap_wl"))
    s, a = q["spacing"], q["wire_diameter"] / 2
    si, ci = special.sici(2 * PI)
    R, X = ETA0 / 4 / PI * (np.euler_gamma + math.log(2 * PI) - ci), ETA0 / 4 / PI * si
    Za, Zd = 90 * (math.log(2 * l / a) - 1), 120 * (math.log(l / a) - 1)
    Zs = ETA0 * v / PI * math.acosh(s / 2 / a)

    def step(vi, z, gl):
        return np.array([[cmath.cosh(gl), z * cmath.sinh(gl)], [cmath.sinh(gl) / z, cmath.cosh(gl)]]) @ vi

    k = 2 * PI * f / C0
    base = step(np.array([1, 0j]), Za, R / Za + 1j * (k * l + 2 * X / Zd))
    up = step(base, Zs, 1j * k / v * (sec - tap))
    low = step(np.array([0j, 1]), Zs, 1j * k / v * (tap + s / 2))
    return Zs, base[0] / base[1], 1 / (up[1] / up[0] + low[1] / low[0])


def j_swr(q, f):
    g = abs((j_ends(q, f)[2] - q["feeder_z0"]) / (j_ends(q, f)[2] + q["feeder_z0"]))
    return (1 + g) / (1 - g)


def j_pole(prog, rng, n):
    base = dict(wire_diameter=9.5e-3, spacing=30e-3, velocity_factor=1.0, radiator_wl=0.4739, section_wl=0.2516, tap_wl=0.0189,
                feeder_z0=50.0, frequency=146e6)
    cases = [base, dict(base, tap_wl=0.039), dict(base, wire_diameter=28e-3, spacing=60e-3, radiator_wl=0.4648, section_wl=0.2475),
             dict(base, tap_wl=0.001), dict(base, tap_wl=0.2516), dict(base, radiator_wl=0.5, section_wl=0.25),
             dict(base, velocity_factor=0.82, section_wl=0.2055, tap_wl=0.016, feeder_z0=75.0), dict(base, frequency=150e6)]
    for _ in range(n):
        f = float(10 ** rng.uniform(6.5, 9.3))
        d = float(min(0.1, max(1e-4, C0 / f * 10 ** rng.uniform(-4.5, -2.2))))
        v = float(rng.choice([1.0, rng.uniform(0.6, 1)]))
        sec = float(rng.uniform(0.23, 0.27) * v if rng.random() < 0.7 else rng.uniform(0.05, 0.4))
        cases.append(dict(wire_diameter=d, spacing=float(min(0.5, max(1e-3, d * 10 ** rng.uniform(0.1, 1.3)))), velocity_factor=v,
                          radiator_wl=float(rng.uniform(0.45, 0.5) if rng.random() < 0.7 else rng.uniform(0.4, 0.6)), section_wl=sec,
                          tap_wl=float(max(0.001, sec * rng.choice([rng.uniform(0.03, 0.2), rng.uniform(0, 1)]))),
                          feeder_z0=float(rng.choice([50, 75, 300, rng.uniform(10, 1000)])), frequency=f))
        if rng.random() < 0.6:  # near a match: λ/4 with half the bar, tap where R sin² = feeder
            q, k = cases[-1], 2 * PI * f / C0
            q["radiator_wl"] = float(max(0.4, 0.5 - 42.5 / 120 / PI / (math.log(C0 / f / d) - 1)))
            bar = q["spacing"] / 2 * f / C0
            q["section_wl"] = float(min(0.4, max(0.05, 0.253 * v - bar)))
            tap = math.asin(min(1, math.sqrt(q["feeder_z0"] / j_ends(q, f)[1].real))) * v / 2 / PI - bar
            q["tap_wl"] = float(min(q["section_wl"], max(0.001, tap * rng.uniform(0.9, 1.1))))
    head = ["set antenna.element j-pole"]
    blocks = [head + [NOTES[i % 2]] + [f"set antenna.{'' if k == 'frequency' else 'j_pole.'}{k} {v!r}" for k, v in q.items()]
              for i, q in enumerate(cases)]
    for q, rows in zip(cases, run(prog, blocks, "antenna")):
        d = Rows([(k.removeprefix("J-pole, "), v) for k, v in rows if k.startswith("J-pole")])
        c = " ".join(f"{k}={v:.6g}" for k, v in q.items())
        f, lam, feed = q["frequency"], C0 / q["frequency"], q["feeder_z0"]
        for name, want in (("long wire", q["radiator_wl"] + q["section_wl"]), ("short wire", q["section_wl"]), ("tap height", q["tap_wl"])):
            s = nums(d[name])
            same(f"{name}, metres", s[0], want * lam, c)
            same(f"{name}, wavelengths", s[1], want, c)
        zs, end, z = j_ends(q, f)
        same("Z of the section", first(d["Z of the section"]), zs, c)
        for name, want in (("end impedance", end), ("input impedance", z)):
            r = rect(d[name])
            # noise in the smaller part is no error
            same(f"{name}, R", r[0], want.real, c, 1e-9 * abs(want))
            same(f"{name}, X", r[1], want.imag, c, 1e-9 * abs(want))
        now = j_swr(q, f)
        same("SWR", first(d["SWR"]), now, c)
        # P = |V|²/2 · Re(1/Z) = 1 W
        same("V at the top for 1 W", first(d["V at the top for 1 W"]), math.sqrt(2 / (1 / end).real), c)
        s = nums(d["bandwidth"])
        if now > 2:
            text("bandwidth: none", "none" in d["bandwidth"] and "SWR below 2" not in d, True, c)
        elif "SWR below 2" in d:
            e = nums(d["SWR below 2"].replace("…", " "))
            unit = scale(d["SWR below 2"].split()[-1])  # stands once, after the second number
            e[0].v, e[0].h = e[0].v * unit, e[0].h * unit
            width = 0
            for sign, x in ((-1, e[0]), (1, e[1])):
                t = np.linspace(0, 0.9, 9001)
                k = int(np.argmax([j_swr(q, f * (1 + sign * u)) > 2 for u in t]))
                u = optimize.brentq(lambda u: j_swr(q, f * (1 + sign * u)) - 2, t[k - 1], t[k], xtol=1e-14)
                same("edges of SWR 2", x, f * (1 + sign * u), c)
                width += u * f
            same("bandwidth", s[0], width, c)
            same("bandwidth, %", s[1], 100 * width / f, c)
        t = np.linspace(-0.2, 0.2, 4001)
        y = [j_swr(q, f * (1 + u)) for u in t]
        k = int(np.argmin(y))
        if min(k, 4000 - k) < 25:  # no dip, or one at the very end
            continue
        r = optimize.minimize_scalar(lambda u: j_swr(q, f * (1 + u)), bounds=(t[k - 1], t[k + 1]), method="bounded",
                                     options=dict(xatol=1e-9))
        same("lowest SWR", first(d["lowest SWR"].replace(" at", ",")), min(y[k], float(r.fun)), c, 1e-6)


def beams(d, P, c):
    """Every main-beam direction printed must be at the maximum, and none may be missing."""
    s = d["main beam"]
    if P.n == 1 and P.kind == "isotropic":
        return text("main beam", s, "every direction", c)
    if P.along_x and P.n > 1 and P.kind == "isotropic":  # a cone about x
        fn = lambda g: P.raw(np.zeros_like(g), np.cos(np.radians(g))) / P.top
        got = nums(s.split("γ =")[1].split("from")[0].replace("…", ""))
    elif P.along_x and P.n > 1:
        got = nums(s.split("φ =")[1].replace("±", " ").replace("…", ""))
        ths = nums(s.split("φ =")[0])
        fn = lambda g: np.max([P.at(np.full_like(g, t.v), g) for t in ths], axis=0)
    else:
        got = nums(s.split("θ =")[1].split("all")[0].replace("…", ""))
        fn = lambda g: P.at(g, np.zeros_like(g))
    cut = np.arange(0, 180.0001, 0.02)
    v = fn(cut)
    for g in got:
        near = v[max(0, int((g.v - 0.06) / 0.02)): int((g.v + 0.06) / 0.02) + 2]
        note("main beam is at the maximum", len(near) and near.max() > 1 - 2e-4 - 3e-6 * (P.n * P.d) ** 2, f"{s}: {near.max() if len(near) else 0:.5f}", 1.0, c)
    if "…" not in s and not (P.along_x and P.n > 1 and P.kind != "isotropic" and abs(nums(s.split("φ =")[0])[0].v - 90) > 0.06):
        pad = np.concatenate([[-1], v, [-1]])
        tops = [cut[k - 1] for k in range(1, len(pad) - 1) if pad[k] >= pad[k - 1] and pad[k] > pad[k + 1] and pad[k] > 1 - 1e-6]
        miss = [round(float(t), 1) for t in tops if not any(abs(g.v - t) < 0.12 for g in got)]
        note("no equal main beam is missing", not miss, s, f"also {miss}", c)


def cuts(d, P, phi, c):
    def ele(t):
        t = np.asarray(t, float) % 360
        far = t > 180
        return P.at(np.where(far, 360 - t, t), np.where(far, phi + 180, phi))

    for name, fn in (("Elevation", ele), ("Azimuth", lambda t: P.at(np.full_like(np.asarray(t, float), 90.0), t))):
        C = Cut(fn)
        row = lambda k: d[f"{name} cut, {k}"]
        if f"{name} cut" in d or C.max < 1e-7:
            note("a cut that is all null says so", "null" in d.get(f"{name} cut", "") and C.max < 1e-3, d.get(f"{name} cut"), C.max, c)
            continue
        if C.flat:
            text("flat cut", row("peak").startswith("the same all round") and row("HPBW").startswith("none"), True, c)
            continue
        if "the same all round" in row("peak"):
            note("flat cut", False, row("peak"), f"{C.v.min():.4f} to {C.max:.4f}", c)
            continue

        def place(s):
            t = nums(s.split("=")[1])[0]
            if "far" in s:
                t.v = 360 - t.v
            return t

        t0 = place(row("peak"))
        near = [x for x in C.lobes if abs((x[0] - t0.v + 180) % 360 - 180) < 0.06]
        note("cut peak is at the cut's maximum", bool(near) and near[0][1] > C.max * (1 - 1e-6), row("peak"),
             [f"{a:.2f}° {b / C.max:.6f}" for a, b in sorted(C.lobes, key=lambda x: -x[1])[:3]], c)
        lev = re.search(r"\((\S+) dB\)", norm(row("peak")))
        same("cut peak level", Num(lev.group(1)) if lev else Num("0.0"), unit_db(C.max), c, 1e-6)
        if not near:
            continue
        w = C.width(near[0][0])
        if w is None:
            text("half-power beamwidth", row("HPBW").startswith("none"), True, c)
        else:
            same("half-power beamwidth", first(row("HPBW")), w, c, 1e-4)
        s = row("first side lobe")
        side = C.neighbours(near[0][0])
        got = first(s)
        if got is None or "=" not in s:
            note("no side lobe: the next lobes are equal to the main beam", s == "none" and all(b > 0.994 * C.max or b < 1e-3 * C.max for a, b in side),
                 s, [(round(a, 1), round(unit_db(b / C.max), 2)) for a, b in side], c)
        else:
            t = place(s)
            hit = [b for a, b in side if abs((a - t.v + 180) % 360 - 180) < 0.06]
            note("first side lobe lies next to the main beam", bool(hit), s, [(round(a, 1), round(unit_db(b / C.max), 1)) for a, b in side], c)
            if hit and hit[0] > 1e-10 * C.max:  # far below that the program writes -∞
                same("first side lobe level", got, unit_db(hit[0] / C.max), c, 1e-4)
        s = row("nulls")
        if "in this cut" in s:
            k = int(first(s).v)
            note("number of nulls", len(C.nulls) <= k <= len(C.zeros), k, f"{len(C.nulls)} to {len(C.zeros)}", c)
        elif s == "none":
            note("number of nulls", not C.nulls, s, C.nulls, c)
        else:
            got = []
            for x in s.split(","):
                t = nums(x)[0]
                got.append((360 - t.v if "far" in x else t.v) % 360)
            ok = (len(C.nulls) <= len(got) <= len(C.zeros)
                  and all(min(abs((g - t + 180) % 360 - 180) for t in C.zeros) < 0.0501 for g in got))
            note("null directions", ok, s, [round(t, 2) for t in C.zeros], c)


# ---------------------------------------------------------------- field in 3-D
# Exact field of the assumed current I sin k(L/2-|z'|) (Balanis 8-13..8-19), lengths in λ, in units η0 I/(2 pi λ) so that
# the far field is |E| r = F(θ):
#   Ez = -j/2 [e1 + e2 - 2 cos(kL/2) e0], e_i = exp(-jk R_i)/R_i, R1, R2 to the ends, R0 to the centre
#   Eρ = j/(2ρ) [(z-L/2) e1 + (z+L/2) e2 - 2 z cos(kL/2) e0],  η0 Hφ = j/(2ρ) [R1 e1 + R2 e2 - 2 cos(kL/2) R0 e0]
# The script first proves this against the integral of the exact Hertzian dipole field along the wire (own check).
# Hertzian: Eθ = j sin θ/r (1 + 1/jkr - 1/(kr)^2), Er = 2 cos θ/(k r^2) (1 + 1/jkr), η0 Hφ = j sin θ/r (1 + 1/jkr).
# Several elements: moved to (n-(N-1)/2)d, phase nα, divided by the sum of the amplitudes. Pose R = Rz(az) Ry(tilt) Rz(roll).
# Complex Poynting vector S = E x H*/2 = P + jQ: phase = atan(|Q|/|P|), power density |P|. The sense of rotation is the
# IEEE one, seen along P (that is what fits the program; lab.md does not say it).
K = 2 * PI


def wire(p, L):
    x, y, z = p
    rho, h = math.hypot(x, y), L / 2
    r0, r1, r2 = (math.hypot(rho, z - s) for s in (0, h, -h))
    e0, e1, e2 = (cmath.exp(-1j * K * r) / r for r in (r0, r1, r2))
    c = 2 * math.cos(K * h)
    ez = -0.5j * (e1 + e2 - c * e0)
    er = 0.5j / rho * ((z - h) * e1 + (z + h) * e2 - z * c * e0)
    hp = 0.5j / rho * (r1 * e1 + r2 * e2 - c * r0 * e0)
    return np.array([er * x / rho, er * y / rho, ez]), np.array([-hp * y / rho, hp * x / rho, 0])


def hertz(p):
    r = float(np.linalg.norm(p))
    u = np.asarray(p) / r
    jk = 1j * K * r
    g = cmath.exp(-jk) / r
    z = np.array([0, 0, 1.0])
    e = -1j * g * ((1 + 1 / jk + 1 / jk**2) * z - (1 + 3 / jk + 3 / jk**2) * u[2] * u)
    return e, 1j * g * (1 + 1 / jk) * np.cross(z, u)


def wire_by_integral(p, L):
    x, w = np.polynomial.legendre.leggauss(120)
    e = h = 0
    for s in (-1, 1):
        for a, b in zip(s * (x + 1) * L / 4, w * L / 4):
            de, dh = hertz(np.array([p[0], p[1], p[2] - a]))
            i = K / 2 * b * math.sin(K * (L / 2 - abs(a)))
            e, h = e + i * de, h + i * dh
    return e, h


def pose(az, tilt, roll):
    a, t, g = map(math.radians, (az, tilt, roll))
    rz = lambda q: np.array([[math.cos(q), -math.sin(q), 0], [math.sin(q), math.cos(q), 0], [0, 0, 1]])
    return rz(a) @ np.array([[math.cos(t), 0, math.sin(t)], [0, 1, 0], [-math.sin(t), 0, math.cos(t)]]) @ rz(g)


def field(prog, rng, n):
    for L in (0.05, 0.5, 0.77, 1.5, 3.0):
        for q in ((0.1, 0.05, 0.2), (0.3, -1.0, 0.4), (0.06, 0.0, 0.9 * L)):
            (e, h), (e2, h2) = wire(q, L), wire_by_integral(q, L)
            d = max(abs(e - e2).max() / abs(e).max(), abs(h - h2).max() / abs(h).max())
            note("own check: closed near field = integral", d < 1e-6, d, 0, f"L={L} at {q}")
    base = dict(element="dipole", length_wl=0.5, elements=1, axis="side-by-side", taper="uniform", spacing_wl=0.5, phase_deg=0.0,
                frequency=3e8, box_half_wl=4.0, position=[0.0, 0.0, 0.0], tilt_deg=0.0, roll_deg=0.0, azimuth_deg=0.0)
    cases = [dict(base, probe=x) for x in ([0.1, 0.0, 0.2], [0.05, 0.0, 0.0], [0.0, 1.5, 0.0], [3.0, 2.0, 2.0], [24.0, 24.0, 24.0],
                                           [0.02, 0.0, 0.25])]
    cases += [dict(base, **e) for e in [
        dict(element="hertzian", probe=[0.05, 0.04, 0.02]), dict(element="isotropic", elements=3, probe=[0.1, 0.4, 0.2]),
        dict(probe="beam"), dict(probe="beam", tilt_deg=45.0), dict(probe="beam", elements=8, phase_deg=-90.0, box_half_wl=5.0),
        dict(probe="beam", length_wl=1.0, position=[2.0, 1.0, -1.0]), dict(length_wl=3.0, probe=[0.3, 0.1, 1.6]),
        dict(position=[3.0, 3.0, -3.0], probe=[2.0, 0.5, -2.0]), dict(elements=32, spacing_wl=2.0, probe=[0.5, 1.0, 0.5]),
        dict(elements=4, axis="collinear", spacing_wl=1.0, probe=[1.0, 0.0, 0.3])]]
    f = lambda a, b: float(rng.uniform(a, b))
    for i in range(n):
        size = 10 ** f(-1.2, 0.9)
        v = rng.normal(size=3)
        cases.append(dict(
            element=["dipole", "hertzian", "isotropic"][rng.choice(3, p=[0.65, 0.2, 0.15])], length_wl=[f(0.05, 3), f(0.05, 1)][i % 2],
            elements=int([1, rng.integers(1, 5), rng.integers(1, 33)][rng.integers(0, 3)]), axis=["side-by-side", "collinear"][rng.integers(0, 2)],
            taper=["uniform", "binomial"][int(rng.random() < 0.25)], spacing_wl=f(0.05, 2) if i % 3 else 0.5, phase_deg=f(-180, 180),
            frequency=float(10 ** rng.uniform(6, 11)), box_half_wl=f(1, 12), position=[0.0] * 3 if i % 3 == 0 else [f(-3, 3) for _ in range(3)],
            tilt_deg=f(0, 180), roll_deg=f(-180, 180), azimuth_deg=f(-180, 180), probe=[float(x) for x in v / np.linalg.norm(v) * size]))
        b = cases[-1]["box_half_wl"]
        cases[-1]["position"] = [max(-b, min(b, x)) for x in cases[-1]["position"]]
    blocks = [["example field 10", NOTES[i % 2], "set field.linked off", "set field.probe.offset_wl [1.0, 0.0, 0.0]"]
              + [f"set field.{'probe.offset_wl' if k == 'probe' else k} {v if isinstance(v, str) else repr(v)}" for k, v in q.items()
               if not (k == "length_wl" and q["element"] != "dipole")]
              for i, q in enumerate(cases)]
    for q, rows in zip(cases, run(prog, blocks, "field")):
        d = Rows(rows)
        c = " ".join(f"{k}={v:.6g}" if isinstance(v, float) else f"{k}={v}" for k, v in q.items()).replace("np.float64", "")
        P = Pattern(q)
        lam, N, h, pos = C0 / q["frequency"], q["elements"], q["box_half_wl"], np.array(q["position"])
        same("elements", first(d["Elements"]), N, c)
        s = nums(d["Directivity"])
        same("directivity", s[0], P.D, c)
        same("directivity, dBi", s[1], 10 * math.log10(P.D), c, 1e-9)
        same("frequency", first(d["f"]), q["frequency"], c)
        same("wavelength", first(d["λ"]), lam, c)
        s = nums(d["Box"].replace("±", " "))
        same("box", s[0], h, c)
        same("box, metres", s[1], h * lam, c)
        # largest dimension: along x' the wires stand across the row
        L = P.L if P.kind == "dipole" else 0.0
        span = (N - 1) * P.d
        size = math.hypot(span, L) if P.along_x else span + L
        s = nums(d["Emitter size D"]) if "Emitter size D" in d else []
        if P.kind != "hertzian" and s:  # a Hertzian dipole's length is not a setting of this tab
            same("emitter size", s[0], size, c)
            same("emitter size, metres", s[1] if len(s) > 1 else None, size * lam, c)
        size = s[0].v if P.kind == "hertzian" and s else size
        sl = s[0].h if P.kind == "hertzian" and s else 0
        near, far = max(1 / K, 0.62 * size**1.5), 2 * size**2
        s = nums(d["Reactive near field"])
        same("reactive near field", s[0], near, c, sl * 1.4 * size**0.5)
        same("reactive near field, metres", s[1], near * lam, c, sl * 1.4 * size**0.5 * lam)
        s = nums(d["Far field 2D²/λ"])
        if s:
            same("far-field distance", s[0], far, c, 4 * size * sl)
            if len(s) > 1:
                same("far-field distance, metres", s[1], far * lam, c, 4 * size * sl * lam)
        s = nums(d["Farthest corner"])
        corner = float(np.linalg.norm(h + np.abs(np.clip(pos, -h, h))))
        same("farthest corner", s[0], corner, c)
        same("farthest corner, metres", s[1], corner * lam, c)
        # the probe; it stays inside the box
        R = pose(q["azimuth_deg"], q["tilt_deg"], q["roll_deg"])
        s = nums(d["Probe r"].replace("·", " "))
        same("probe r = kr/2π", s[2], K * s[0].v, c, K * s[0].h)
        if q["probe"] == "beam":
            g0 = 0.0 if N == 1 else -math.radians(q["phase_deg"]) / P.kd
            w = R @ np.array([g0, math.sqrt(1 - g0 * g0), 0]) * s[0].v  # broadside elements: θ = 90°
            sl = 2 * s[0].h
        else:
            w = np.clip(np.clip(pos, -h, h) + np.array(q["probe"]), -h, h) - np.clip(pos, -h, h)
            sl = 0.0
        r = float(np.linalg.norm(w))
        same("probe r", s[0], r, c)
        same("probe r, metres", s[1], r * lam, c, sl * lam)
        p = R.T @ w
        at = [(np.array([1.0, 0, 0]) if P.along_x else np.array([0, 0, 1.0])) * (m - (N - 1) / 2) * P.d for m in range(N)]
        close = min((math.hypot(math.hypot(p[0] - a[0], p[1] - a[1]), max(0, abs(p[2] - a[2]) - L / 2)) for a in at))
        if close < 0.02 or "Probe" in d and "conductor" in d["Probe"]:
            note("field undefined only on a conductor", close < 0.05, d.get("Probe"), f"{close:.3g} λ away", c)
            continue
        text("probe region", d["Probe region"], "reactive near field" if r < near else "radiating near field (Fresnel)" if r < far else
             "far field by 2D²/λ, but kr < 10" if K * r < 10 else "far field", c)
        wt = P.a / P.a.sum()
        ph = [cmath.exp(1j * m * P.alpha) * wt[m] for m in range(N)]
        if P.kind == "isotropic":
            psi = sum(f * cmath.exp(-1j * K * np.linalg.norm(p - a)) / np.linalg.norm(p - a) for f, a in zip(ph, at))
            same("isotropic |ψ|", first(d["|ψ|"]), abs(psi), c, 1e-14)
            same("isotropic ∠ψ", first(d["∠ψ"]), ang(psi), c, 1e-6, period=360)
            same("isotropic |ψ|·r", first(d["|ψ|·r"]), abs(psi) * r, c, 1e-14)
            continue
        E = H = 0
        for f, a in zip(ph, at):
            e1, h1 = wire(p - a, L) if P.kind == "dipole" else hertz(p - a)
            E, H = E + f * e1, H + f * h1
        ea, ha = float(np.linalg.norm(E)), float(np.linalg.norm(H))
        u = p / r
        dirn = float(P.raw(u[2], u[0]))  # the pattern's own value this way
        rel = 1e-12 + 3 * sl / r
        same("|E| at the probe", first(d["|E|"]), ea, c, rel * ea)
        same("|E| re the beam's far field, dB", nums(d["|E|"].split("·")[1])[0], unit_db(ea * r / P.top), c, 9 * rel)
        same("|ηH| at the probe", first(d["|η₀H|"]), ha, c, rel * ha)
        same("|E|/|H|", first(d["|E|/|H|"]), ea / ha * ETA0, c, rel * ea / ha * ETA0)
        S = np.cross(E, H.conj()) / 2
        re, im = float(np.linalg.norm(S.real)), float(np.linalg.norm(S.imag))
        same("angle between E and H", first(d["E–H angle"]), math.degrees(math.acos(min(1, abs(np.vdot(H, E)) / ea / ha))), c, 60 * rel + 1e-6)
        same("phase between E and H", first(d["E–H phase"]), math.degrees(math.atan2(im, re)), c, 60 * rel + 1e-6)
        s = nums(d["η₀|<S>|"])
        same("power density", s[0], re, c, 2 * rel * re)
        same("power density off radial", s[1], math.degrees(math.acos(max(-1, min(1, float(S.real @ u) / re)))), c, 60 * rel + 1e-5)
        t = first(d["|<S>|·r²"])
        if t and dirn > 1e-6:
            same("power density re the far value", t, re * r * r / (dirn**2 / 2), c, 1e-6 * re * r * r / dirn**2)
        # polarisation ellipse: E exp(-jδ) = a + jb with a, b at right angles, so E(t) turns from a towards -b
        X = E * cmath.exp(-0.5j * cmath.phase(E @ E))
        a, b = X.real, X.imag
        A, B = float(np.linalg.norm(a)), float(np.linalg.norm(b))
        t = d["Polarisation"]
        s = nums(t)
        ar = 20 * math.log10(A / B) if B > 1e-15 else INF
        if "> 40" in t:
            note("axial ratio", ar > 39.95, t, ar, c)
        elif "circular" not in t:
            same("axial ratio", s[0], ar, c, 1e-5 + 9 * rel)
        if ar > 0.5 and math.hypot(u[0], u[1]) > 1e-6 and "tilt" in t:
            th = np.cross(np.cross(np.array([0, 0, 1.0]), u), u)
            th /= np.linalg.norm(th)
            same("tilt of the polarisation from θ̂", s[-1], math.degrees(math.acos(min(1, abs(a @ th) / A))), c, 1e-3 + 99 * rel)
        spin = float(np.cross(a, -b) @ S.real) / re / (A * A)
        if ar < 39 and abs(spin) > 1e-3 and ("RH" in t or "LH" in t):
            text("sense of rotation", "RH" in t, spin > 0, c)
    # a probe left on "beam" must stay in the beam when the emitter turns, whether or not a report came between
    for steps in (["set field.tilt_deg 45"], ["set field.tilt_deg 45", "set field.probe.offset_wl beam"], ["example field 10", "set field.tilt_deg 45"]):
        for between in ([], ["report field"]):
            todo = ["example field 10"] + between + steps
            d = Rows(run(prog, [todo], "field")[0])
            same('probe "beam" follows the emitter', first(d["|E|"]), float(np.linalg.norm(wire((1.5, 0, 0), 0.5)[0])), "; ".join(todo))


# ---------------------------------------------------------------- ultrasound
# Speed of sound in air: an ideal gas mixture, c^2 = γRT/M with the water vapour of ISO 9613-1, scaled to the 343.21 m/s
# that ISO gives for dry air at 20 °C; Cramer's fit as a second opinion from 0 to 30 °C. Absorption: ISO 9613-1, eqs. 3 to 5.
# Water: speed after Marczak, absorption after the pure-water term of Francois and Garrison.
# Element: round piston, D = 2 J1(ka sin θ)/(ka sin θ). Field: sum of A D(θn)/rn exp(-α rn) exp(j(φn - k rn)), A in Pa at 1 m.
# Grating lobe of a row with pitch p steered to θs: sin θg = sin θs - λ/p (p sqrt(3)/2 between the rows of a hexagon).
# Near-field length: last maximum on the axis of a piston of the array's size. Rectangle: |F(wa) F(wb)| with
# F(w) = int_0^w exp(j pi t^2/2) dt and w = a/sqrt(2 λ z); circle: D^2/4λ.
# Steering loss: a beam focused straight ahead against one focused at the target, both at the same distance.


def vapour(t, rh):
    """Molar share of water vapour, ISO 9613-1 annex B, at one atmosphere."""
    return rh * 10 ** (-6.8346 * (273.16 / (t + 273.15)) ** 1.261 + 4.6151)


def air_speed(t, rh):
    x = vapour(t, rh)
    cp = 3.5 * 8.314463 * (1 - x) + 33.6 * x  # J/mol K
    g, m = cp / (cp - 8.314463), 28.9645e-3 * (1 - x) + 18.0153e-3 * x
    return 343.21 * math.sqrt((t + 273.15) / 293.15 * (g / 1.4) * (28.9645e-3 / m))


def cramer(t, rh, p=101325.0, xc=0.0004):
    T = t + 273.15
    x = rh * (1.00062 + 3.14e-8 * p + 5.6e-7 * t * t) * math.exp(1.2811805e-5 * T * T - 1.9509874e-2 * T + 34.04926034 - 6353.6311 / T) / p
    return (331.5024 + 0.603055 * t - 0.000528 * t * t + (51.471935 + 0.1495874 * t - 0.000782 * t * t) * x
            + (-1.82e-7 + 3.73e-8 * t - 2.93e-10 * t * t) * p + (-85.20931 - 0.228525 * t + 5.91e-5 * t * t) * xc
            - 2.835149 * x * x - 2.15e-13 * p * p + 29.179762 * xc * xc + 0.000486 * x * p * xc)


def air_loss(f, t, rh):
    T, h = (t + 273.15) / 293.15, 100 * vapour(t, rh)
    fo = 24 + 4.04e4 * h * (0.02 + h) / (0.391 + h)
    fn = T**-0.5 * (9 + 280 * h * math.exp(-4.170 * (T ** (-1 / 3) - 1)))
    k = 293.15 * T
    return 8.686 * f * f * (1.84e-11 * T**0.5 + T**-2.5 * (0.01275 * math.exp(-2239.1 / k) / (fo + f * f / fo)
                                                          + 0.1068 * math.exp(-3352.0 / k) / (fn + f * f / fn)))


def water_speed(t):
    return 1402.385 + 5.038813 * t - 5.799136e-2 * t**2 + 3.287156e-4 * t**3 - 1.398845e-6 * t**4 + 2.787860e-9 * t**5


def water_loss(f, t):
    a = (4.937e-4 - 2.59e-5 * t + 9.11e-7 * t**2 - 1.50e-8 * t**3 if t <= 20 else
         3.964e-4 - 1.146e-5 * t + 1.45e-7 * t**2 - 6.5e-10 * t**3)
    return a * (f / 1e3) ** 2 / 1e3


def piston(x):
    x = np.abs(np.asarray(x, float))
    return np.where(x < 1e-6, 1.0, 2 * special.j1(x) / np.where(x < 1e-6, 1.0, x))


def near_length(a, b, lam):
    """Last axial maximum of an a x b piston, Fresnel approximation."""
    z = a * a / lam * np.geomspace(0.1, 1.5, 6000)
    f = 1.0
    for s in (a, b):
        S, C = special.fresnel(s / np.sqrt(2 * lam * z))
        f = f * np.hypot(S, C)
    k = np.nonzero((f[1:-1] >= f[:-2]) & (f[1:-1] > f[2:]))[0]
    return float(z[k[-1] + 1])


class Sound:
    def __init__(self, q, c, alpha):
        self.k, self.ka = 2 * PI * q["frequency"] / c, PI * q["frequency"] * q["diameter"] / c
        self.al, self.out, p = alpha / NP_DB, q["output"], max(q["pitch"], q["diameter"])  # discs cannot overlap
        if q["layout"] == "hex":
            n = q["rings"]
            xy = [((i + j / 2) * p, j * p * math.sqrt(3) / 2) for j in range(-n, n + 1) for i in range(-n, n + 1) if abs(i + j) <= n]
        else:
            nx, ny = (q["columns"], q["rows"]) if q["layout"] == "grid" else (q["elements"], 1)
            xy = [((i - (nx - 1) / 2) * p, (j - (ny - 1) / 2) * p) for j in range(ny) for i in range(nx)]
        self.xy = np.array([x for i, x in enumerate(xy) if i not in q.get("dead_elements", ())])

    def focus(self, t):
        return np.exp(1j * self.k * np.sqrt(((self.xy - t[:2]) ** 2).sum(1) + t[2] ** 2))

    def steer(self, u):
        return np.exp(-1j * self.k * (self.xy @ u[:2]))

    def at(self, pts, w):
        pts = np.atleast_2d(pts)
        out = []
        for part in np.array_split(pts, max(1, len(pts) * len(self.xy) // 400000)):
            d = part[:, None, :2] - self.xy[None]
            r = np.sqrt((d**2).sum(2) + part[:, 2:3] ** 2)
            st = np.sqrt(np.maximum(0, 1 - (part[:, 2:3] / r) ** 2))
            out.append(np.abs((piston(self.ka * st) / r * np.exp(-self.al * r - 1j * self.k * r)) @ w) * self.out)
        return np.concatenate(out)

    def other_lobes(self, level, main, lam):
        """Lobes beside the one at `main`, strongest first: level re the beam, equal ones, and if a dip of 0.5 dB parts them."""
        size = np.maximum(np.ptp(self.xy, axis=0), 0)
        ring = lambda uv: np.c_[uv, np.sqrt(np.maximum(0, 1 - (uv**2).sum(1)))]
        far = np.maximum(size + 2 * self.ka / self.k, 0.3 * lam)
        axes = [np.linspace(-1, 1, 2 * int(max(40, 6 * D / lam)) + 1) for D in far]
        X, Y = np.meshgrid(*axes, indexing="ij")
        y, on = np.zeros(X.size), (X**2 + Y**2).ravel() < 0.99998
        y[on] = level(ring(np.c_[X.ravel(), Y.ravel()][on]))
        y = y.reshape(X.shape)
        # the beam: a cone for a row, so any direction across belongs to it
        near = np.abs(X - main[0]) < 0.6 * lam / max(size[0] + lam / 2, lam)
        if size[1] > 0:
            near &= np.abs(Y - main[1]) < 0.6 * lam / max(size[1] + lam / 2, lam)
        top = y[near].max()
        pad = np.pad(y, 1)
        peak = np.all([y >= pad[1 + i:pad.shape[0] - 1 + i, 1 + j:pad.shape[1] - 1 + j] for i in (-1, 0, 1) for j in (-1, 0, 1)], 0)
        peak &= ~near & (y > 1e-3 * top)
        at = np.c_[X[peak], Y[peak]]
        at = at[np.argsort(-y[peak])][:24]
        step = np.array([a[1] - a[0] for a in axes])

        def climb(q, h):
            v = level(ring(q[None]))[0]
            for _ in range(60):
                t = q + h * np.array([(i, j) for i in (-1, 0, 1) for j in (-1, 0, 1)])
                t = t[(t**2).sum(1) < 0.999999]
                z = level(ring(t))
                k = int(np.argmax(z))
                q, h, v = (t[k], h, z[k]) if z[k] > v * (1 + 1e-12) else (q, h / 2, v)
                if h.max() < 1e-5:
                    break
            return q, v

        top = climb(np.array(main[:2], float), step)[1]
        out = []
        for q in at:
            q, v = climb(q, step / 2)
            path = level(ring(np.linspace(q, main[:2], 400)))
            out.append((v / top, ring(q[None])[0], path.min() < 0.93 * v))
        out.sort(key=lambda x: -x[0])
        return [(a, [m for b, m, _ in out if b > 0.98 * a], ok) for a, _, ok in out]

    def far(self, u, w):
        """Far pattern towards the unit vectors u, 1 if every element adds up straight ahead."""
        return np.abs(np.exp(1j * self.k * (u[:, :2] @ self.xy.T)) @ w) / len(self.xy) * piston(self.ka * np.hypot(u[:, 0], u[:, 1]))


def fall(fn, reach, n=1200):
    """Distances on both sides at which fn first drops to half of its nearest maximum."""
    t = np.linspace(-reach, reach, 2 * n + 1)
    y = fn(t)
    i = n
    while 0 < i < 2 * n and max(y[i - 1], y[i + 1]) > y[i]:
        i += 1 if y[i + 1] > y[i - 1] else -1
    top = float(y[i])
    out = []
    for s in (1, -1):
        t = np.linspace(0, reach, n)
        for _ in range(2):
            y = fn(s * t) < top / 2
            if not y.any():
                return None
            k = int(np.argmax(y))
            t = np.linspace(t[k - 1], t[k], 60)
        out.append(t[int(np.argmax(fn(s * t) < top / 2))])
    return out


def ultrasound(prog, rng, n):
    f = lambda a, b: float(rng.uniform(a, b))
    base = dict(medium="air", temperature_c=20.0, humidity=0.5, layout="grid", columns=8, rows=8, elements=64, rings=4, pitch=0.01,
                diameter=0.009, frequency=4e4, output=2.7, law="focus", target=[0.0, 0.0, 0.1], off_axis_deg=0.0, azimuth_deg=0.0)
    half = 0.5 * air_speed(20.0, 0.5) / 4e4
    cases = [dict(base, **e) for e in [
        {}, dict(target=[0.05, 0.0, 0.1]), dict(target=[0.0, 0.06, 0.15]), dict(target=[0.04, 0.05, 0.12]), dict(target=[0.0, 0.0, 0.4]),
        dict(law="flat"), dict(law="steer", off_axis_deg=20.0), dict(law="steer", off_axis_deg=35.0), dict(columns=1, rows=1),
        dict(layout="line", elements=1, diameter=0.01, target=[0.0, 0.0, 0.22]), dict(layout="line", elements=16, pitch=half * 0.9999, diameter=0.0026, law="steer", off_axis_deg=30.0),
        dict(pitch=half * 1.0001, diameter=0.0042), dict(pitch=2 * half * 0.9999, diameter=0.006), dict(pitch=2 * half * 1.0001, diameter=0.006),
        dict(layout="hex"), dict(layout="hex", pitch=0.0105, target=[0.0, 0.0, 0.15]), dict(temperature_c=-20.0), dict(temperature_c=50.0, humidity=1.0),
        dict(humidity=0.0), dict(medium="water", frequency=1e6, pitch=0.001, diameter=0.0009, target=[0.0, 0.0, 0.02], temperature_c=0.0),
        dict(medium="water", frequency=1e6, pitch=0.001, diameter=0.0009, target=[0.0, 0.0, 0.02], temperature_c=60.0),
        dict(columns=20, rows=20, target=[0.0, 0.0, 0.3]), dict(columns=4, rows=7), dict(columns=20, rows=1), dict(columns=1, rows=20),
        dict(pitch=0.005), dict(layout="line", elements=12, pitch=0.003, diameter=0.0045, law="steer", off_axis_deg=15.0),
        dict(layout="line", elements=16, pitch=0.00429, diameter=0.0026, law="steer", off_axis_deg=30.0, dead_elements=list(range(1, 16, 2))),
        dict(layout="line", elements=17, pitch=0.0043, diameter=0.0026, target=[0.02, 0.0, 0.12], dead_elements=[i for i in range(17) if i % 3]),
        dict(output=30.0, columns=2, rows=2), dict(columns=1, rows=1, pitch=0.03)]]
    for i in range(n):
        m = "air" if i % 3 else "water"
        fr = float(10 ** (rng.uniform(4.31, 5.3) if m == "air" else rng.uniform(5, 7)))
        t = f(-20, 50) if m == "air" else f(0, 60)
        rh = float(rng.random())
        lam = (air_speed(t, rh) if m == "air" else water_speed(t)) / fr
        p = lam * f(0.3, 1.8)
        lay = ["grid", "line", "hex"][rng.integers(0, 3)]
        nx, ny, ne, nr = int(rng.integers(2, 13)), int(rng.integers(1, 13)), int(rng.integers(2, 65)), int(rng.integers(1, 6))
        size = p * {"grid": max(nx, ny), "line": ne, "hex": 2 * nr + 1}[lay]
        r = size * size / 4 / lam * f(0.15, 1.5) + size * 0.3 + 2 * lam
        a, b = math.radians(f(0, 45) if i % 4 else 0.0), float(rng.choice([0, PI, rng.uniform(-PI, PI)]))
        cases.append(dict(medium=m, temperature_c=t, humidity=rh, layout=lay, columns=nx, rows=ny, elements=ne, rings=nr, pitch=p,
                          diameter=p * f(0.3, 1), frequency=fr, output=float(10 ** rng.uniform(-1, 1.5)), law=["focus", "focus", "steer", "flat"][rng.integers(0, 4)],
                          target=[min(49.0, float(r * x)) for x in (math.sin(a) * math.cos(b), math.sin(a) * math.sin(b), math.cos(a))],
                          off_axis_deg=f(0, 45), azimuth_deg=0.0))
    use = {"grid": ("columns", "rows"), "line": ("elements",), "hex": ("rings",)}
    blocks = []
    for i, q in enumerate(cases):
        b = ["example ultrasound 1", NOTES[i % 2], f"set ultrasound.medium.name {q['medium']}", f"set ultrasound.medium.temperature_c {q['temperature_c']!r}"]
        b += [f"set ultrasound.medium.humidity {q['humidity']!r}"] if q["medium"] == "air" else []
        b += [f"set ultrasound.array.{k} {q[k] if k == 'layout' else repr(q[k])}" for k in ("layout",) + use[q["layout"]] + ("frequency", "pitch", "diameter", "output")]
        b += [f"set ultrasound.array.dead_elements {q.get('dead_elements', [])!r}"]
        b += [f"set ultrasound.drive.law {q['law']}"]
        b += [f"set ultrasound.drive.target {q['target']!r}"] if q["law"] == "focus" else []
        b += [f"set ultrasound.drive.{k} {q[k]!r}" for k in ("off_axis_deg", "azimuth_deg")] if q["law"] == "steer" else []
        blocks.append(b)
    for q, rows in zip(cases, run(prog, blocks, "ultrasound")):
        d = Rows(rows)
        c = " ".join(f"{k}={v:.6g}" if isinstance(v, float) else f"{k}={v}" for k, v in q.items()
                     if k not in {"columns", "rows", "elements", "rings"} - set(use[q["layout"]]) and not (k == "target" and q["law"] != "focus"))
        one = lambda k: first(d.get(k))
        t, rh, fr, lay, pit = q["temperature_c"], q["humidity"], q["frequency"], q["layout"], max(q["pitch"], q["diameter"])
        cs = one("Sound speed")
        if q["medium"] == "air":
            same("speed of sound, air, within 0.1 %", cs, air_speed(t, rh), c, 1e-3 * cs.v)
            if 0 <= t <= 30:
                same("speed of sound, air, against Cramer, 0.1 %", cs, cramer(t, rh), c, 1e-3 * cs.v)
            al = air_loss(fr, t, rh)
            same("absorption, air", one("Absorption"), al, c)
        else:
            same("speed of sound, water, within 0.05 %", cs, water_speed(t), c, 5e-4 * cs.v)
            al = water_loss(fr, t)
            same("absorption, water", one("Absorption"), al, c)
        # from here on the printed speed; its last digit is worth this share of everything
        v, e = cs.v, cs.h / cs.v
        lam = v / fr
        same("wavelength", one("Wavelength λ"), lam, c, e * lam)
        same("period", one("Period"), 1 / fr, c)
        same("pitch / λ", one("Pitch / λ"), pit / lam, c, e * pit / lam)
        S = Sound(q, v, al)
        N = len(S.xy)
        dead = q.get("dead_elements", [])
        same("elements", one("Elements"), N + len(dead), c)
        s = d["Pitch / λ"]
        text("elements that touch are called so", "touch" in s, q["pitch"] < q["diameter"] * (1 - 1e-9), c)
        if dead:  # in these cases the silent ones leave a regular row, so the lobes follow its wider step
            same("silent elements", (nums(d["Elements"]) + [None])[1], len(dead), c)
            pit = S.xy[1][0] - S.xy[0][0]
            same("pitch of the elements that are on", (nums(s) + [None])[1], pit / lam, c, e * pit / lam)
        ka = S.ka
        # element: 2 J1(x)/x = 1/2 at x = 2.21509 (10^(-6/20) at 2.2097: no difference in whole degrees, but close to 90°)
        s = 2.21509 / ka
        if s < 0.999:
            # the last digit of the printed speed moves the angle by e tan θ
            same("one element, -6 dB", one("One element −6 dB"), math.degrees(math.asin(s)), c, math.degrees((e + 5e-5) * s / math.sqrt(1 - s * s)))
        elif s > 1.001:
            text("one element, -6 dB", "wider" in d["One element −6 dB"], True, c)
        # grating lobes
        eff = pit * (math.sqrt(3) / 2 if lay == "hex" else 1)
        g = lam / eff
        s = d["No grating lobe"]
        if N > 1 and abs(g - 2) > 1e-3 and abs(g - 1) > 1e-3:
            if g >= 2 or g <= 1:
                text("grating lobe: none ever, or always", s, "at any angle" if g >= 2 else "at no angle", c)
            else:
                same("grating-lobe onset angle", first(s), math.degrees(math.asin(g - 1)), c, 0.05)
            eq = d["Lobe = beam at"]
            if g < 2:
                same("steering where lobe = beam", first(eq), math.degrees(math.asin(g / 2)), c, 0.05)
                x = np.linspace(max(0.0, g - 1), g / 2, 4001)
                ratio = np.abs(piston(ka * (x - g)) / piston(ka * x))
                k = int(np.argmax(ratio >= 10**-0.3))
                s = d["Lobe 6 dB down at"]
                if k == 0 and g <= 1:
                    note("steering where the lobe is 6 dB down", "no steering" in s or (first(s) and first(s).v == 0), s, "already straight ahead", c)
                else:
                    same("steering where the lobe is 6 dB down", first(s), math.degrees(math.asin(x[k])), c, 0.6)
            else:
                text("steering where lobe = beam", "no angle" in eq, True, c)
        # near field; the tab counts pitch times number as the size of a row or grid, a hexagon as a disc of the same area
        if lay == "hex":
            size = (2 * q["rings"] * pit + q["diameter"],) * 2
            near = (3 * q["rings"] * (q["rings"] + 1) + 1) * math.sqrt(3) / 2 * pit**2 / math.pi / lam
        else:
            nx, ny = (q["columns"], q["rows"]) if lay == "grid" else (q["elements"], 1)
            pit = max(q["pitch"], q["diameter"])
            size = tuple(k * pit if k > 1 else q["diameter"] for k in (nx, ny))
            near = q["diameter"] ** 2 / 4 / lam if N == 1 else near_length(max(size), min(size), lam)
        s = norm(d["Array size"]).replace("×", " × ")
        z, k = nums(s), scale(s.split()[-1])  # '80 × 80 mm': the unit behind counts for both
        z = [x.v * (k if len(x.text.split()) == 1 else 1) for x in z]
        note("array size", all(abs(a - b) < 2e-2 * b for a, b in zip(z, size)), d["Array size"], size, c)
        same("near-field length, one element" if N == 1 else "near-field length, within 4 %", one("Near-field length"), near, c, 0.04 * near)
        # the beam
        if q["law"] == "focus":
            T = np.array(q["target"])
            R = float(np.linalg.norm(T))
            w = S.focus(T)
            same("target range", one("Target range"), R, c)
            same("echo delay", one("Echo from target"), 2 * R / v, c, e * 2 * R / v)
        else:
            a = math.radians(q["off_axis_deg"]) if q["law"] == "steer" else 0.0
            R = one("Judged at range")
            far = max(3 * lam, min(one("Near-field length").v, 60 * lam))  # the limits are not in lab.md
            same("judged at the near-field length, 3 to 60 λ", R, far, c, one("Near-field length").h + 1e-3 * far)
            R, dR = R.v, R.h / R.v
            T = R * np.array([math.sin(a), 0, math.cos(a)])
            w = S.steer(T / R)
        u = T / R
        p0 = float(S.at(T, w)[0])
        # rounding of c and of the range moves phases a little: compare at the digits that survive
        loose = 2e-3 if q["law"] == "focus" else 2e-3 + 2 * dR + float(abs(S.at(T * (1 + dR), w)[0] / p0 - 1))
        ref = 2e-5 if q["medium"] == "air" else 1e-6
        s = nums(d["Level there"].replace("re 1 µPa", " "))
        same("level at the target, dB", s[0], 20 * math.log10(p0 / math.sqrt(2) / ref), c, 9 * loose)
        same("level at the target, peak pressure", s[1], p0, c, loose * p0)
        one_there = q["output"] * math.exp(-S.al * R) / R
        s = nums(d["Over one element"].replace("×", " "))
        same("gain over one element", s[0], p0 / one_there, c, loose * p0 / one_there)
        same("gain over one element, dB", s[1], 20 * math.log10(p0 / one_there), c, 9 * loose)
        ahead = np.array([0, 0, R])
        turn = 20 * math.log10(float(S.at(ahead, S.focus(ahead))[0]) / float(S.at(T, S.focus(T))[0]))
        same("steering loss", one("Steering loss"), turn, c, 0.02 + 9 * (loose - 2e-3))
        # pressure along the beam: how far does it stay over 100 dB SPL?
        if q["medium"] == "air":
            r = np.geomspace(R, 300, 1500)
            lev = S.at(r[:, None] * u, w) / math.sqrt(2) / 2e-5
            k = np.nonzero(lev > 1e5)[0]
            if len(k) and k[-1] + 1 < len(r) and "Over 100 dB SPL to" in d:
                far = float(np.interp(-1e5, -lev[[k[-1], k[-1] + 1]], r[[k[-1], k[-1] + 1]]))
                if far > 100:
                    text("distance over 100 dB SPL", "more than 100" in d["Over 100 dB SPL to"], True, c)
                else:
                    same("distance over 100 dB SPL", one("Over 100 dB SPL to"), far, c, 0.004 * far)
        if N == 1:
            continue
        if q["law"] == "focus":
            for name, ax in (("x", np.array([1.0, 0, 0])), ("y", np.array([0, 1.0, 0]))):
                key = f"−6 dB width in {name}"
                x = fall(lambda s: S.at(T + np.outer(s, ax), w), 3 * R * lam / max(min(size), lam) + 4 * lam)
                got = one(key)
                if x is not None and got is not None and "wider" not in d[key]:
                    same("-6 dB width", got, sum(x), c, 6e-3 * sum(x))
            r = np.geomspace(R * 0.05, R * 20, 3000)
            y = S.at(r[:, None] * u, w)
            k = int(np.argmin(np.abs(r - R)))  # uphill from the target to the peak of the beam
            while 0 < k < len(r) - 1 and max(y[k - 1], y[k + 1]) > y[k]:
                k += 1 if y[k + 1] > y[k - 1] else -1
            lo, hi = y[k::-1] < y[k] / 2, y[k:] < y[k] / 2
            s = nums(d.get("Depth of field", ""))
            if lo.any() and hi.any() and len(s) == 2:
                unit = scale(norm(d["Depth of field"]).split()[-1])
                near_end, far_end = float(r[k - int(np.argmax(lo))]), float(r[k + int(np.argmax(hi))])
                milli = unit == 1 and s[0].v > s[1].v  # '327 to 1.31 m' means 327 mm
                note("depth of field: one unit for both ends", not milli, d["Depth of field"], f"{near_end:.4g} to {far_end:.4g} m", c)
                for x, want in zip(s, (near_end, far_end)):
                    m = (1e-3 if milli and x is s[0] else unit) if scale(x.text.split()[-1]) == 1 else 1
                    x.v, x.h = x.v * m, x.h * m
                    same("depth of field, within 1 %", x, want, c, 0.01 * want)
            cut = lambda m: S.at(R * m, w) / p0
        else:
            cut = lambda m: S.far(m, w)
        # strongest other lobe in any direction, and where
        key = [k for k in d if k in ("Worst grating lobe", "Worst side lobe")]
        if key:
            got, words = nums(d[key[0]]), d[key[0]]
            back = got[1].v < 0
            turn = {"x–z": 180 if back else 0, "y–z": -90 if back else 90}
            turn = next((v for k, v in turn.items() if k in words), got[-1].v)
            got[1].v = abs(got[1].v)
            # near a target the app looks no lower than λ/2 above the board: its model of an element fails there
            low = lam / 2 / R if q["law"] == "focus" else 0.0
            for lev, dirs, sure in S.other_lobes(lambda m: np.where(m[:, 2] >= low, cut(m), 0.0), u, lam):
                if not sure and got[0].v < unit_db(lev) - 0.1:
                    continue  # a shoulder: whether it is a lobe of its own is a matter of taste
                same("strongest other lobe, dB", got[0], unit_db(lev), c, 0.1 + 9 * loose)
                tilt = [math.degrees(math.atan2(math.hypot(x, y), z)) for x, y, z in dirs]
                same("strongest other lobe, angle", got[1], min(tilt, key=lambda t: abs(t - got[1].v)), c, 1.0)
                off = [abs((math.degrees(math.atan2(y, x)) - turn + 180) % 360 - 180) for x, y, _ in dirs]
                note("strongest other lobe, azimuth", min(off) < 2.5, words, sorted(off)[:3], c)
                break
        if q["law"] != "focus":
            a = np.linspace(-90, 90, 36001)
            z = S.far(np.c_[np.sin(np.radians(a)), 0 * a, np.cos(np.radians(a))], w)
            want = math.degrees(math.asin(u[0]))
            i = min((i for i in range(1, len(a) - 1) if z[i] >= z[i - 1] and z[i] > z[i + 1]), key=lambda i: abs(a[i] - want), default=None)
            if i is not None:
                same("pattern peak", one("Pattern peak at"), float(a[i]), c, 0.01)
                lo, hi = z[i::-1] < z[i] * 10**-0.3, z[i:] < z[i] * 10**-0.3
                got = one("−6 dB beam width")
                if lo.any() and hi.any():
                    same("-6 dB beam width", got, float(a[i + int(np.argmax(hi))] - a[i - int(np.argmax(lo))]), c, 0.02 + 3e-3 * (got.v if got else 0))
                elif max(z[0], z[-1]) > z[i] * 0.51:
                    text("-6 dB beam width not reached", d["−6 dB beam width"], "not reached", c)


# ---------------------------------------------------------------- ultrasound, the other views
# Imaging. Gaussian envelopes exp(-t²/2σ²): half height over 2.3548 σ, spectrum exp(-(2πfσ)²/2) half height over
# 2.3548/(2πσ). The echo passes the drive burst once and the transducer twice, variances add. Listening to range R takes
# 2R/c. A sector needs one line per λ/(2D) of sin θ, the two-way beam of an aperture D: 4 D sin θ/λ + 1 lines.
# Every element fires alone, all listen (total-focus): the image near the point is (sum of the one-way terms)², so its
# half height is where |sum D(θn)/rn exp(jk(rn(x) - rn(0)))| falls to 1/sqrt 2. The grating copy of a point at sin θ lies at
# sin θ ± λ/p. 3-D: the peak found on a coarse grid is compared with the exact sum at the place it names.
# Time domain: a piston of face pressure p0 gives p0 k a²/2 at 1 m; a 2-D leapfrog grid is stable up to dt = dx/(c sqrt 2).
FWHM = 2 * math.sqrt(2 * math.log(2))


def views(prog, rng, n):
    base = dict(columns=8, rows=8, pitch=0.01, diameter=0.009, frequency=4e4, method="total-focus", bandwidth=0.05, burst_cycles=8.0,
                half_angle_deg=45.0, lines=101, target_z=0.1, point_r=0.5, point_deg=0.0)
    cases = [dict(base), dict(base, point_deg=10.0), dict(base, method="sector"), dict(base, method="one-shot"), dict(base, method="plane-waves"), dict(base, pitch=0.005)]
    for i in range(n):
        f = float(rng.uniform(3e4, 6e4))
        p = 343.9 / f * float(rng.uniform(0.5, 1.3))
        cases.append(dict(columns=int(rng.integers(4, 17)), rows=int(rng.integers(1, 9)), pitch=p, diameter=p * float(rng.uniform(0.5, 0.95)), frequency=f,
                          method=["total-focus", "sector", "one-shot", "plane-waves"][i % 4], bandwidth=float(rng.uniform(0.03, 0.8)),
                          burst_cycles=float(rng.uniform(1, 20)), half_angle_deg=float(rng.uniform(10, 70)), lines=int(rng.integers(9, 242)),
                          target_z=float(rng.uniform(0.08, 0.4)), point_r=float(rng.uniform(0.3, 0.7)), point_deg=float(rng.uniform(-9, 9))))
    blocks = []
    for i, q in enumerate(cases):
        b = ["example ultrasound 1", NOTES[i % 2], "set ultrasound.array.layout grid"]
        b += [f"set ultrasound.array.{k} {q[k]!r}" for k in ("columns", "rows", "frequency", "pitch", "diameter")]
        b += [f"set ultrasound.drive.target [0.0, 0.0, {q['target_z']!r}]", "set ultrasound.imaging.scene custom",
              f"set ultrasound.imaging.points [[{q['point_r'] * math.sin(math.radians(q['point_deg']))!r}, "
              f"{q['point_r'] * math.cos(math.radians(q['point_deg']))!r}, 0.0, 0]]", "set ultrasound.imaging.snr_db no-noise",
              f"set ultrasound.imaging.method {q['method']}"]
        b += [f"set ultrasound.imaging.{k} {q[k]!r}" for k in ("bandwidth", "burst_cycles", "half_angle_deg", "lines")]
        blocks += [b + ["set ultrasound.view imaging"], ["set ultrasound.view 3-d"], ["set ultrasound.view time-domain"]]
    out = run(prog, blocks, "ultrasound")
    for i, q in enumerate(cases):
        d, space, pulse = (Rows(x) for x in out[3 * i: 3 * i + 3])
        c = " ".join(f"{k}={v:.6g}" if isinstance(v, float) else f"{k}={v}" for k, v in q.items())
        v, f = first(d["Sound speed"]), q["frequency"]
        e, lam, pit = 2 * v.h / v.v, v.v / f, max(q["pitch"], q["diameter"])
        D = q["columns"] * pit
        R = first(d["Point at"])
        same("imaging: range of the point", R, q["point_r"], c)
        same("imaging: λR/D", first(d["estimate λR/D"]), lam * R.v / D, c, (e + R.h / R.v) * lam * R.v / D)
        drive, one = q["burst_cycles"] / f / FWHM, FWHM / (2 * PI * q["bandwidth"] * f)
        sig = math.sqrt(drive**2 + 2 * one**2)
        B = FWHM / (2 * PI * sig)
        same("imaging: echo bandwidth", first(d["Echo bandwidth B"]), B, c)
        same("imaging: c/2B", first(d["estimate c/2B"]), v.v / 2 / B, c, e * v.v / 2 / B)
        same("imaging: blind range c·T/2", first(d["Blind below about"]), v.v * FWHM * sig / 2, c, e * v.v * FWHM * sig / 2)
        T, far = first(d["Listen per shot"]), first(d["Unambiguous to"])
        same("imaging: listening time 2R/c", T, 2 * far.v / v.v, c, (e + far.h / far.v) * T.v)
        shots = {"total-focus": q["columns"] * q["rows"], "sector": q["lines"], "one-shot": 1}.get(q["method"])
        m = first(d["Shots per image"])
        if shots:
            same("imaging: shots", m, shots, c)
        same("imaging: time per image", first(d["Time per image"]), m.v * T.v, c, m.v * T.h)
        same("imaging: image rate", first(d["Fastest rate"]), 1 / (m.v * T.v), c, T.h / T.v / (m.v * T.v))
        if q["method"] == "sector":
            x = 4 * math.sin(math.radians(q["half_angle_deg"])) * D / lam
            if min(x % 1, 1 - x % 1) > 2 * e * x + 1e-3:
                same("imaging: lines needed", first(d["Lines needed"]), math.ceil(x) + 1, c)
        S = Sound(dict(q, layout="grid", output=1.0), v.v, 0.0)
        if "total" in q["method"] and "not" not in d["Lateral, −6 dB"]:
            w, want = first(d["Lateral, −6 dB"]), lateral(S, q["point_r"], math.radians(q["point_deg"]))
            note("imaging: lateral width of total focusing, within 3 %", abs(w.v / want - 1) < 0.03, w.text, want, c, abs(w.v / want - 1))
        if "total" in q["method"] and "not" not in d["Axial, −6 dB"]:
            w, want = first(d["Axial, −6 dB"]), v.v * FWHM * sig / 2
            note("imaging: axial width is c·T/2, within 5 %", abs(w.v / want - 1) < 0.05, w.text, want, c, abs(w.v / want - 1))
        s = d["Its strongest ghost"]
        if "none" not in s:
            u = math.sin(math.radians(q["point_deg"]))
            can = [math.degrees(math.asin(x)) for k in range(-4, 5) if k and abs(x := u + k * lam / pit) < 1]
            got = nums(s)[1]
            same("imaging: ghost at sin θ ± mλ/p", got, min(can, key=lambda x: abs(x - got.v), default=INF), c, 0.1)
        # 3-D
        z = [x.v * 1e-3 for x in nums(space["Peak at x, y, z"].replace(" mm", ""))]
        S = Sound(dict(q, layout="grid", output=2.7), v.v, air_loss(f, 20.0, 0.5))
        there = float(S.at(np.array(z), S.focus(np.array([0, 0, q["target_z"]])))[0])
        P = first(space["Peak pressure"])
        same("3-D: peak pressure, within 3 %", P, there, c, 0.03 * there)
        same("3-D: peak level", first(space["0 dB (peak)"]), 20 * math.log10(P.v / math.sqrt(2) / 2e-5), c, 9 * P.h / P.v)
        # time domain
        k, a = 2 * PI / lam, q["diameter"] / 2
        same("time domain: face pressure", first(pulse["Face pressure p₀ = ρc·v"]), 2 * 2.7 / (k * a * a), c, e * 5.4 / (k * a * a))
        per, dt = nums(pulse["Grid"])[-1], first(pulse["Time step"])
        note("time domain: step within the stability limit", dt.v <= lam / per.v / v.v / math.sqrt(2) * 1.03, dt.text, "", c)
        t = nums(pulse["Shots every"])
        same("time domain: shots per second", t[1], 1 / t[0].v, c, t[0].h / t[0].v / t[0].v)


def lateral(S, R, a):
    """Width of |sum|² at half its height, across the line of sight at the angle a."""
    at, side = np.array([math.sin(a), 0, math.cos(a)]) * R, np.array([math.cos(a), 0, -math.sin(a)])
    w = S.focus(at)
    x = np.linspace(0, 3 * R * 2 * PI / S.k / np.ptp(S.xy[:, 0]), 1500)
    out = 0
    for s in (1, -1):
        y = S.at(at + s * x[:, None] * side, w)
        out += x[int(np.argmax(y < y[0] / math.sqrt(2)))]
    return float(out)


TABS = {"smith": smith, "media": media, "line": line, "transient": transient, "antenna": antenna, "j-pole": j_pole, "field": field,
        "ultrasound": ultrasound, "views": views}


def built():
    """The program of this checkout."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    for kind in ("release", "debug"):
        path = os.path.join(root, "target", kind, "wavelab-solver")
        if os.path.exists(path):
            return path
    sys.exit("No built program in target/. Run `cargo build --release` or name one.")


def main():
    global TAB
    ap = argparse.ArgumentParser(description="Compare every reported number with an independent calculation.")
    ap.add_argument("program", nargs="?", help="a built wavelab-solver; default: the one in target/")
    ap.add_argument("-v", action="store_true", help="print every mismatch")
    ap.add_argument("--quick", action="store_true", help="few random settings")
    ap.add_argument("--tab", choices=list(TABS))
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--cases", type=float, default=1.0, help="multiplies the number of random settings")
    a = ap.parse_args()
    prog = os.path.abspath(a.program or built())
    if not os.access(prog, os.X_OK):
        sys.exit(f"{prog} is not a program that can be run.")
    share = 0.08 if a.quick else a.cases
    count = {"smith": 300, "media": 300, "line": 400, "transient": 250, "antenna": 250, "j-pole": 120, "field": 250, "ultrasound": 130, "views": 24}
    for name, fn in TABS.items():
        if a.tab and name != a.tab:
            continue
        TAB, t0 = name, time.time()
        fn(prog, np.random.default_rng(a.seed), max(4, int(count[name] * share)))
        print(f"-- {name}: {time.time() - t0:.1f} s")
        left = [f"{k} = {v}" for (t, k), v in Rows.all.items() if t == name and (t, k) not in Rows.seen]
        if left:
            print("    reported but not compared here: " + "; ".join(left))
        for (t, what), (n, rel, dig, bad, beyond) in STAT.items():
            if t == name:
                print(f"{'FAIL' if bad else 'ok  '}  {t:10} {what:46} {n:6} compared"
                      f"{f', {bad} off' if bad else ''}, largest relative error {rel:.1e}"
                      f" ({beyond:.0e} beyond rounding), {dig:.2f} of the last digit")
                for f in [f for f in FAILS if f[:2] == (t, what)][: None if a.v else 3]:
                    print(f"        printed {f[2]}, should be {f[3]}  [{f[4]}]")
    print("\ntab           checks   off")
    for name in TABS:
        rows = [v for (t, _), v in STAT.items() if t == name]
        if rows:
            print(f"{name:10} {sum(v[0] for v in rows):9} {sum(v[3] for v in rows):5}")
    sys.exit(1 if any(v[3] for v in STAT.values()) else 0)


if __name__ == "__main__":
    main()
