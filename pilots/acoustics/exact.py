"""Sound fields with exact answers, for checking a solver. Nothing here comes from the solver.

SI units, phasors exp(+jwt), outgoing waves exp(-jkr)/r. A far field F means p -> F exp(-jkr)/r at distance r from the
origin. Q is a volume velocity in m3/s, v a velocity in m/s. Spherical functions: h_n = j_n - i y_n (second kind).

    python3 exact.py        checks every formula here against another way to the same number

Sources: Morse & Ingard, Theoretical Acoustics, ch. 7 and 8; Pierce, Acoustics, ch. 5; Bowman, Senior & Uslenghi,
Electromagnetic and Acoustic Scattering by Simple Shapes, ch. 10; the lines below each formula say how it follows.
"""
import numpy as np
from scipy import special

C, RHO = 343.2, 1.204
PI = np.pi


def wave(f, c=C):
    return 2 * PI * f / c


# ------------------------------------------------------------------ free space


def monopole(k, q, at, x, c=C, rho=RHO):
    """p = j w rho Q exp(-jkR)/(4 pi R)."""
    r = np.linalg.norm(np.asarray(x) - at, axis=-1)
    return 1j * k * c * rho * q * np.exp(-1j * k * r) / (4 * PI * r)


def monopole_far(k, q, at, d, c=C, rho=RHO):
    """R -> r - d.at for the unit vector d."""
    return 1j * k * c * rho * q / (4 * PI) * np.exp(1j * k * (np.asarray(d) @ np.asarray(at, float)))


def monopole_over_wall(k, q, at, x, **air):
    """A rigid plane z = 0: the same source once more at -z, both only for z >= 0."""
    at = np.asarray(at, float)
    return monopole(k, q, at, x, **air) + monopole(k, q, at * [1, 1, -1], x, **air)


# ------------------------------------------------------------------ rigid sphere of radius a round the origin


def _slopes(z, n):
    """1/h_n'(z), j_n'(z)/h_n'(z)*h_n(z) is left to the caller. Large orders overflow in h, where 1/h is 0 anyway."""
    m = np.arange(n + 1)
    with np.errstate(over="ignore", invalid="ignore"):
        dh = special.spherical_jn(m, z, True) - 1j * special.spherical_yn(m, z, True)
        out = 1 / dh
    return np.where(np.isfinite(dh), out, 0)


def _legendre(n, x):
    """P_0..P_n at x, one row per order."""
    x = np.asarray(x, float)
    out = np.empty((n + 1,) + x.shape)
    out[0], out[1:2] = 1, x
    for m in range(1, n):
        out[m + 1] = ((2 * m + 1) * x * out[m] - m * out[m - 1]) / (m + 1)
    return out


def _orders(z):
    return int(z + 6 * z ** (1 / 3) + 25)


def sphere_plane_surface(k, a, cosg):
    """Plane wave of pressure 1 at the origin, coming from direction s; cosg = x.s/|x|. Total pressure on the sphere.

    exp(jkr cosg) = sum (2n+1) j^n j_n(kr) P_n; with j_n h_n' - j_n' h_n = -i/z^2 the total on r = a is
    sum (2n+1) j^n P_n (-i)/(z^2 h_n'(z)), z = ka."""
    z = k * a
    n = np.arange(_orders(z) + 1)
    return ((2 * n + 1) * 1j**n * -1j / z**2 * _slopes(z, n[-1])) @ _legendre(n[-1], cosg)


def sphere_plane_scattered(k, a, r, cosg):
    """The same wave: scattered pressure at distance r, -sum (2n+1) j^n j_n'(ka)/h_n'(ka) h_n(kr) P_n."""
    n = np.arange(_orders(k * a) + 1)
    h = special.spherical_jn(n, k * r) - 1j * special.spherical_yn(n, k * r)
    co = -(2 * n + 1) * 1j**n * special.spherical_jn(n, k * a, True) * _slopes(k * a, n[-1])
    return (co * h) @ _legendre(n[-1], cosg)


def sphere_plane_far(k, a, cosg):
    """h_n(z) -> j^(n+1) exp(-jz)/z."""
    n = np.arange(_orders(k * a) + 1)
    co = -(2 * n + 1) * 1j**n * special.spherical_jn(n, k * a, True) * _slopes(k * a, n[-1])
    return (co * 1j ** (n + 1) / k) @ _legendre(n[-1], cosg)


def sphere_point_far(k, a, r0, q, cosg, c=C, rho=RHO):
    """Point source of flow q at distance r0 >= a from the centre; total far field at the angle g from it.

    exp(-jkR)/R = -jk sum (2n+1) j_n(kr<) h_n(kr>) P_n plus the scattered part that makes the slope at r = a zero."""
    z, z0 = k * a, k * r0
    n = np.arange(_orders(z0) + 1)
    if r0 == a:
        co = -1j / z**2 * _slopes(z, n[-1])
    else:
        h0 = special.spherical_jn(n, z0) - 1j * special.spherical_yn(n, z0)
        co = special.spherical_jn(n, z0) - special.spherical_jn(n, z, True) * _slopes(z, n[-1]) * h0
    return 1j * k * c * rho * q / (4 * PI) * ((2 * n + 1) * 1j**n * co) @ _legendre(n[-1], cosg)


def _cap(n, alpha):
    """Legendre coefficients of a radial velocity 1 for angles below alpha: (P_(n-1) - P_(n+1))/2, (1 - cos alpha)/2."""
    p = _legendre(n + 1, np.cos(alpha))
    out = 0.5 * (np.r_[1.0, p[:-2]] - p[1:])
    return out


def cap_flow(a, alpha):
    """Volume velocity per 1 m/s of radial velocity."""
    return 2 * PI * a * a * (1 - np.cos(alpha))


def cap_far(k, a, alpha, v, cosg, c=C, rho=RHO):
    """A cap of half angle alpha on the sphere moves with radial velocity v.

    p = -j rho c sum v_n h_n(kr)/h_n'(ka) P_n from -dp/dr/(jw rho) = v."""
    n = np.arange(_orders(k * a) + 1)
    return (-1j * rho * c * v / k * _cap(n[-1], alpha) * 1j ** (n + 1) * _slopes(k * a, n[-1])) @ _legendre(n[-1], cosg)


def cap_surface(k, a, alpha, v, cosg, c=C, rho=RHO, orders=3000):
    """Pressure on the sphere itself. h_n/h_n' by the ratio q_n = h_(n-1)/h_n, 1/q_(n+1) = (2n+1)/z - q_n."""
    z = k * a
    h0 = 1j * np.exp(-1j * z) / z
    h1 = np.exp(-1j * z) * (-1 / z + 1j / z**2)
    ratio = np.empty(orders + 1, complex)
    ratio[0] = -h0 / h1
    q = h0 / h1
    for n in range(1, orders + 1):
        ratio[n] = 1 / (q - (n + 1) / z)
        q = 1 / ((2 * n + 1) / z - q)
    return (-1j * rho * c * v * _cap(orders, alpha) * ratio) @ _legendre(orders, cosg)


# ------------------------------------------------------------------ round piston of radius a in an infinite rigid wall


def piston_far(k, a, v, sin, c=C, rho=RHO):
    """Rayleigh: p = j w rho v/(2 pi) times the integral over the face; far away a^2 pi 2 J1(x)/x, x = ka sin."""
    x = k * a * np.asarray(sin, float)
    return 0.5j * k * c * rho * v * a * a * 2 * special.jve(1, x + 1e-30) / (x + 1e-30)


def piston_axis(k, a, v, z, c=C, rho=RHO):
    """rho c v (exp(-jkz) - exp(-jk sqrt(z^2+a^2))); its size is 2 rho c v |sin(k/2 (sqrt(z^2+a^2) - z))|."""
    z = np.asarray(z, float)
    return rho * c * v * (np.exp(-1j * k * z) - np.exp(-1j * k * np.hypot(z, a)))


def piston_near(k, a, v, x, z, c=C, rho=RHO, rings=60, spokes=240):
    """Rayleigh integral at distance x from the axis and z from the wall."""
    g, w = np.polynomial.legendre.leggauss(rings)
    s, w = 0.5 * a * (g + 1), 0.5 * a * w
    t = (np.arange(spokes) + 0.5) * 2 * PI / spokes
    S, T = np.meshgrid(s, t, indexing="ij")
    r = np.sqrt((x - S * np.cos(T)) ** 2 + (S * np.sin(T)) ** 2 + z * z)
    return 0.5j * k * c * rho * v / PI * np.sum((w * s)[:, None] * np.exp(-1j * k * r) / r) * 2 * PI / spokes


def piston_impedance(k, a, c=C, rho=RHO):
    """Force over velocity, N s/m: rho c pi a^2 (1 - J1(2ka)/ka + j H1(2ka)/ka) with the Struve function H1."""
    z = k * a
    return rho * c * PI * a * a * (1 - special.jv(1, 2 * z) / z + 1j * special.struve(1, 2 * z) / z)


# ------------------------------------------------------------------ checks


def _check():
    import mpmath as mp

    rows, k, a = [], wave(40e3), 0.012
    say = lambda what, got, want: rows.append((what, float(np.max(np.abs(np.asarray(got) - want)) / np.max(np.abs(want)))))
    g = np.linspace(0, PI, 37)
    x = np.cos(g)

    # the wall does not move: slope of incident plus scattered sound at r = a, by central differences
    e = 1e-6
    total = lambda r: np.exp(1j * k * r * x) + sphere_plane_scattered(k, a, r, x)
    slope = (total(a + e) - total(a - e)) / (2 * e)
    rows.append(("sphere, plane wave: slope at the wall over k", float(np.max(np.abs(slope)) / k)))
    say("sphere, plane wave: surface against r = a", total(a), sphere_plane_surface(k, a, x))
    r = 2000.0
    say("sphere, plane wave: far field against r = 2 km", sphere_plane_scattered(k, a, r, x) * r * np.exp(1j * k * r), sphere_plane_far(k, a, x))
    # power: what the shadow takes out of the wave is what the sphere sends elsewhere (rigid, no loss)
    G, w = np.polynomial.legendre.leggauss(200)
    F = sphere_plane_far(k, a, G)
    say("sphere, plane wave: optical theorem", -4 * PI / k * np.imag(sphere_plane_far(k, a, np.array([-1.0]))[0]), 2 * PI * np.sum(w * abs(F) ** 2))
    # 30 digits
    mp.mp.dps = 30
    zz, cg = mp.mpf(k) * mp.mpf(a), mp.mpf("0.3")
    jn = lambda n, t: mp.sqrt(mp.pi / (2 * t)) * mp.besselj(n + mp.mpf(1) / 2, t)
    hn = lambda n, t: mp.sqrt(mp.pi / (2 * t)) * mp.hankel2(n + mp.mpf(1) / 2, t)
    d = lambda fn, n, t: fn(n - 1, t) - (n + 1) / t * fn(n, t)
    s = mp.nsum(lambda n: (2 * n + 1) * mp.j ** int(n) * mp.legendre(int(n), cg) * -mp.j / (zz**2 * d(hn, int(n), zz)), [0, 45])
    say("sphere, plane wave: against 30 digits", sphere_plane_surface(k, a, np.array([0.3]))[0], complex(s))
    # reciprocity: a source on the sphere sends to d what the sphere's surface hears from d
    say("sphere, point on it: reciprocity", sphere_point_far(k, a, a, 1e-6, x) * 4 * PI / (1j * k * C * RHO * 1e-6), sphere_plane_surface(k, a, x))
    r0 = 1.4 * a
    say("sphere, point near it: reciprocity", sphere_point_far(k, a, r0, 1e-6, x) * 4 * PI / (1j * k * C * RHO * 1e-6),
        np.exp(1j * k * r0 * x) + sphere_plane_scattered(k, a, r0, x))
    say("sphere, point near it: limit r0 -> a", sphere_point_far(k, a, a * (1 + 1e-9), 1e-6, x), sphere_point_far(k, a, a, 1e-6, x))
    say("cap: small cap against a point", cap_far(k, a, 1e-3, 1.0, x), sphere_point_far(k, a, a, cap_flow(a, 1e-3), x))
    # power: pressure times velocity on the cap against the far field
    al = 0.6
    t, wt = 0.5 * (G + 1) * (1 - np.cos(al)) + np.cos(al), 0.5 * w * (1 - np.cos(al))
    near = PI * a * a * np.sum(wt * np.real(cap_surface(k, a, al, 1.0, t)))
    say("cap: power on the cap against far field", near, PI / (RHO * C) * np.sum(w * abs(cap_far(k, a, al, 1.0, G)) ** 2))
    say("cap: whole sphere breathes", cap_far(k, a, PI, 1.0, x), RHO * C * 1j * k * a * a / (1 + 1j * k * a) * np.exp(1j * k * a) * np.ones(37))

    say("piston: axis against the integral", [piston_near(k, a, 1.0, 0, z, rings=200) for z in (0.005, 0.02, 0.1)], piston_axis(k, a, 1.0, [0.005, 0.02, 0.1]))
    z = 0.02
    say("piston: |axis| against 2 rho c v |sin|", abs(piston_axis(k, a, 1.0, z)), 2 * RHO * C * abs(np.sin(k / 2 * (np.hypot(z, a) - z))))
    sn, R = 0.4, 300.0
    say("piston: far field against the integral", piston_near(k, a, 1.0, R * sn, R * np.sqrt(1 - sn**2)) * R * np.exp(1j * k * R), piston_far(k, a, 1.0, sn))
    # power: Re Z/2 against the far field over the half space
    c1, w1 = 0.5 * (G + 1), 0.5 * w
    say("piston: resistance against far-field power", np.real(piston_impedance(k, a)), 2 * PI / (RHO * C) * np.sum(w1 * abs(piston_far(k, a, 1.0, np.sqrt(1 - c1**2))) ** 2))
    # reactance by King's integral over the evanescent waves: rho c 2 pi a^2 int_0^inf J1(ka cosh u)^2 / cosh u du
    y = float(mp.quad(lambda u: mp.besselj(1, k * a * mp.cosh(u)) ** 2 / mp.cosh(u), mp.linspace(0, 8, 65)))
    say("piston: reactance against King's integral", 2 * PI * a * a * RHO * C * y, np.imag(piston_impedance(k, a)))
    at = np.array([0.001, 0.002, 0.003])
    say("wall: slope on it", monopole_over_wall(k, 1.0, at, [0.01, 0, e]) - monopole_over_wall(k, 1.0, at, [0.01, 0, -e]) + 1, 1)
    D = np.array([0.6, 0.0, 0.8])
    say("two monopoles: far field against r = 2 km", sum(monopole(k, q, p, D * r) for q, p in ((1, at), (-0.5j, -at))) * r * np.exp(1j * k * r),
        sum(monopole_far(k, q, p, D) for q, p in ((1, at), (-0.5j, -at))))
    for what, err in rows:
        print(f"{what:55} {err:.1e}")
    return max(e for _, e in rows)


if __name__ == "__main__":
    worst = _check()
    print("largest difference", f"{worst:.1e}")
    raise SystemExit(worst > 2e-4)
