"""Can a single-precision factor solve edge-element problems at board scale?

Three checks:
1. The element matrices: resonances of a closed metal box against the exact formula.
2. The factor size counted by ../fill-in/fill.c against a real factorisation.
3. Plain edge elements against a tree-cotree split, each factored in complex64 and refined in
   complex128, as the mesh gets finer compared with the wavelength.
Needs numpy and scipy. Takes about a minute.
"""
import itertools, json, pathlib, subprocess
import numpy as np, scipy.sparse as sp, scipy.sparse.linalg as sla
from scipy.sparse.csgraph import minimum_spanning_tree

DIR = [1, 2, 4, 3, 5, 6, 7]  # edge directions as bit sets (x=1, y=2, z=4)


def bits(b):
    return np.array([b & 1, (b >> 1) & 1, (b >> 2) & 1])


def nedelec(n, h=1.0):
    """Lowest-order edge elements on n^3 cubes of side h, 6 tetrahedra each.

    Returns the curl-curl matrix, the mass matrix and both end points of every edge."""
    g = np.arange(n); X, Y, Z = np.meshgrid(g, g, g, indexing="ij")
    base = np.c_[X.ravel(), Y.ravel(), Z.ravel()]
    node = lambda p: p[:, 0] + (n + 1) * (p[:, 1] + (n + 1) * p[:, 2])
    pairs = [(a, b) for a in range(4) for b in range(a + 1, 4)]
    I, J, KV, MV = [], [], [], []
    for P in itertools.permutations([1, 2, 4]):
        s = [0, P[0], P[0] | P[1], 7]
        e = np.stack([node(base + bits(s[a])) * 7 + DIR.index(s[b] - s[a]) for a, b in pairs], 1)
        T = np.c_[np.ones(4), np.array([bits(b) for b in s], float) * h]
        G = np.linalg.inv(T)[1:].T; V = abs(np.linalg.det(T)) / 6  # gradients of the corner functions
        d = lambda i, j: 1.0 * (i == j)
        k = np.zeros((6, 6)); m = np.zeros((6, 6))
        for p, (i, j) in enumerate(pairs):
            for q, (r, l) in enumerate(pairs):
                k[p, q] = V * np.dot(2 * np.cross(G[i], G[j]), 2 * np.cross(G[r], G[l]))
                m[p, q] = V / 20 * ((1 + d(i, r)) * G[j] @ G[l] - (1 + d(i, l)) * G[j] @ G[r]
                                    - (1 + d(j, r)) * G[i] @ G[l] + (1 + d(j, l)) * G[i] @ G[r])
        I.append(np.repeat(e, 6, 1).ravel()); J.append(np.tile(e, (1, 6)).ravel())
        KV.append(np.tile(k.ravel(), len(e))); MV.append(np.tile(m.ravel(), len(e)))
    I, J = np.concatenate(I), np.concatenate(J)
    u, inv = np.unique(I, return_inverse=True); jn = np.searchsorted(u, J); shape = (len(u),) * 2
    K = sp.csr_matrix((np.concatenate(KV), (inv, jn)), shape); M = sp.csr_matrix((np.concatenate(MV), (inv, jn)), shape)
    nd = u // 7; lo = np.c_[nd % (n + 1), (nd // (n + 1)) % (n + 1), nd // (n + 1) ** 2]
    return K, M, lo, lo + np.array([bits(DIR[i]) for i in u % 7])


def inside(lo, hi, n):
    """Edges that do not lie on the metal wall."""
    wall = np.zeros(len(lo), bool)
    for a in range(3):
        wall |= ((lo[:, a] == 0) & (hi[:, a] == 0)) | ((lo[:, a] == n) & (hi[:, a] == n))
    return np.where(~wall)[0]


def dissect(lo, hi, idx, b0, b1):
    if len(idx) == 0: return []
    s = [b1[k] - b0[k] for k in range(3)]; a = max(range(3), key=lambda k: (s[k], -k))
    if s[a] <= 1: return list(idx)
    m = (b0[a] + b1[a]) // 2; p, q = lo[idx, a], hi[idx, a]
    on = (p == m) & (q == m); left = (q <= m) & ~on; right = ~on & ~left
    c1 = list(b1); c1[a] = m; c0 = list(b0); c0[a] = m
    return dissect(lo, hi, idx[left], b0, c1) + dissect(lo, hi, idx[right], c0, b1) + list(idx[on])


def refine(A, b, steps=5):
    """Factor in complex64, refine in complex128; relative residual after each solve."""
    lu = sla.splu(A.astype(np.complex64)); x = np.zeros(len(b), complex); out = []
    for _ in range(steps):
        x = x + lu.solve((b - A @ x).astype(np.complex64)); out.append(np.linalg.norm(b - A @ x) / np.linalg.norm(b))
    return out


if __name__ == "__main__":
    print("1. Lowest resonance of a metal box, error against the exact k^2 = 2 pi^2")
    for n in (4, 8, 12):
        K, M, lo, hi = nedelec(n, 1 / n); f = inside(lo, hi, n)
        w = np.sort(sla.eigsh(K[f][:, f].tocsc(), k=4, M=M[f][:, f].tocsc(), sigma=18.0, return_eigenvectors=False))[:3]
        print(f"   {n:2} cells a side: {100 * (w[0] / (2 * np.pi ** 2) - 1):+.2f} %")

    here = pathlib.Path(__file__).parent; exe = here / "build" / "fill"; exe.parent.mkdir(exist_ok=True)
    subprocess.run(["gcc", "-O3", "-o", exe, here.parent / "fill-in" / "fill.c"], check=True)
    print("2. Entries in the factor: counted, and in a real factorisation")
    for n in (4, 8, 12):
        K, M, lo, hi = nedelec(n); p = np.array(dissect(lo, hi, np.arange(len(lo)), [0] * 3, [n] * 3))
        A = abs(K) + abs(M); A = (A + sp.diags(np.asarray(A.sum(1)).ravel())).tocsc()[p][:, p].tocsc()
        lu = sla.splu(A, permc_spec="NATURAL", diag_pivot_thresh=0.0, options=dict(SymmetricMode=True))
        c = json.loads(subprocess.run([exe, *[str(n)] * 3, "1"], capture_output=True, text=True, check=True).stdout)["nnzL"]
        print(f"   {n:2} cells a side: {c:,} and {lu.L.nnz:,}")

    n = 14; K, M, lo, hi = nedelec(n); f = inside(lo, hi, n); K, M, lo, hi = K[f][:, f], M[f][:, f], lo[f], hi[f]
    on = lambda p: ((p == 0) | (p == n)).any(1); nid = lambda p: p[:, 0] + (n + 1) * (p[:, 1] + (n + 1) * p[:, 2])
    pts = np.unique(np.r_[nid(lo)[~on(lo)], nid(hi)[~on(hi)]]); m = len(pts); e = np.arange(len(f))
    a = np.where(on(lo), m, np.searchsorted(pts, nid(lo))); b = np.where(on(hi), m, np.searchsorted(pts, nid(hi)))
    # G turns voltages at the inner points into edge values; its columns have zero curl
    G = sp.csr_matrix((np.r_[-np.ones(len(f)), np.ones(len(f))], (np.r_[e, e], np.r_[a, b])), (len(f), m + 1))[:, :m]
    assert abs(K @ G).max() < 1e-12
    lohi = np.minimum(a, b) * (m + 1.0) + np.maximum(a, b); _, first = np.unique(lohi, return_index=True)
    first = first[a[first] != b[first]]
    tree = minimum_spanning_tree(sp.csr_matrix((first + 1.0, (np.minimum(a, b)[first], np.maximum(a, b)[first])), (m + 1,) * 2))
    C = sp.identity(len(f), format="csc")[:, np.setdiff1d(e, tree.data.astype(int) - 1)]
    rhs = (M @ np.random.default_rng(0).standard_normal(len(f))).astype(complex); er = 1 - 0.02j
    print(f"3. Relative residual after 5 solves with a complex64 factor ({len(f):,} unknowns)")
    print("   elements per wavelength   plain edges   with the split")
    for per in (10, 100, 1000, 10_000, 1_000_000):
        k0 = 2 * np.pi / per; plain = (K - k0 ** 2 * er * M).tocsc(); off = -k0 * er * (C.T @ M @ G)
        split = sp.bmat([[C.T @ plain @ C, off], [off.T, -er * (G.T @ M @ G)]]).tocsc()
        r1 = refine(plain, rhs)[-1]; r2 = refine(split, np.r_[C.T @ rhs, G.T @ rhs / k0])[-1]
        print(f"   {per:23,}   {'fails' if r1 > 1 else format(r1, '.0e'):>11}   {r2:14.0e}")
