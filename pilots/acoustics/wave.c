/* Sound around rigid bodies as a plain simulation in time, the referee for the boundary-element solver.

   Staggered grid of cubes: pressure p in the middle of a cell, flux u (velocity times the open share of the face) on
   its faces. Leapfrog of  rho dv/dt = -grad p,  dp/dt = -rho c^2 div v.  A steady tone of 40 kHz is ramped up and run
   until the field on a closed surface around everything repeats; one Fourier sum over a period gives its phasors. That
   surface, written to a file, holds the far field (see wave.py).

     wave SCENE OUT      SCENE is text, metres, one item per line:
       h SIZE                 grid
       f HZ | c M/S | rho KG/M3
       face X Y Z             a grid plane passes through each of these three coordinates ...
       centre X Y Z           ... or a cell centre lies there
       box X0 X1 Y0 Y1 Z0 Z1  rigid
       can X Y Z0 Z1 R        rigid, upright
       ball X Y Z R           rigid
       port X Y Z R SIGN Q    round piston in a horizontal wall at height Z, blowing up (1) or down (-1)
       point X Y Z Q          pulsating point, volume velocity Q in m3/s
       probe X Y Z            prints the pressure in the cell there
       stairs                 cells are either air or rigid; without it, cells cut by a round wall keep the share of
                              their volume and faces that is air
       slow N                 N times more steps per period than needed
       gap N | room N | layer N   cells from the bodies to the closed surface, to the absorbing layer, and in it
       periods N | tol T | still (no far field: only probes)

   Absorbing layer: stretched coordinates with a recursive convolution (Roden & Gedney 2000), damping rising with the
   cube of the depth. Cut cells: finite volumes. The leapfrog is stable if sum(A)/V <= 2/S^2 in every cell, S = c dt/h
   (Gershgorin; in plain air 6 <= 2/S^2, the usual limit). A cell with less volume is given that much; this is the
   largest error left on a round wall, and `slow` makes it smaller.
   Grid waves run slightly slow and depending on direction; c is raised so that the mean over directions is right:
   k_grid/k = 1 + (kh)^2/24 (sum n^4 - S^2), mean of sum n^4 = 3/5.                                      */
#include <immintrin.h>
#include <math.h>
#include <omp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { char kind; double v[6]; } Body;                 /* b box, c can, s ball */
typedef struct { char kind; double x, y, z, r, sign, q; } Src;   /* p port, o point */
typedef struct { long at; float w; } Fix;
typedef struct { Fix *a; long n, room; } List;

static Body body[64]; static Src src[16]; static double probe[4096][3];
static int nbody, nsrc, nprobe, stairs, layer = 14, gap = 3, room = 4, periods = 150, still;
static double h, f0 = 40e3, c0 = 343.2, rho = 1.204, tol = 3e-4, slow = 1, grid[3], shift;
static long nx, ny, nz; static double org[3];

static void push(List *l, long at, double w) {
    if (l->n == l->room) l->a = realloc(l->a, (l->room = l->room * 2 + 1024) * sizeof(Fix));
    l->a[l->n++] = (Fix){at, (float)w};
}

/* Signed distance to the nearest body, negative inside. */
static double dist(double x, double y, double z) {
    double best = 1e9;
    for (int i = 0; i < nbody; i++) {
        const double *v = body[i].v; double d;
        if (body[i].kind == 's') d = sqrt((x-v[0])*(x-v[0]) + (y-v[1])*(y-v[1]) + (z-v[2])*(z-v[2])) - v[3];
        else {
            double q[3] = {0, 0, fabs(z - (body[i].kind == 'b' ? v[4]+v[5] : v[2]+v[3]) / 2)};
            if (body[i].kind == 'b') {
                q[0] = fabs(x - (v[0]+v[1])/2) - (v[1]-v[0])/2; q[1] = fabs(y - (v[2]+v[3])/2) - (v[3]-v[2])/2;
                q[2] -= (v[5]-v[4])/2;
            } else { q[0] = hypot(x-v[0], y-v[1]) - v[4]; q[1] = -1e9; q[2] -= (v[3]-v[2])/2; }
            double a = fmax(q[0], 0), b = fmax(q[1], 0), c = fmax(q[2], 0);
            d = sqrt(a*a + b*b + c*c) + fmin(fmax(q[0], fmax(q[1], q[2])), 0);
        }
        if (d < best) best = d;
    }
    return best;
}

/* Share of air in the block of sides dx, dy, dz (0 or h) round a point. */
static double air(double x, double y, double z, double dx, double dy, double dz) {
    double d = dist(x, y, z);
    if (stairs) return d > 1e-9;
    if (d > 0.87 * h) return 1;
    if (d < -0.87 * h) return 0;
    enum { M = 10 };
    int in = 0, all = 0;
    for (int a = 0; a < (dx > 0 ? M : 1); a++) for (int b = 0; b < (dy > 0 ? M : 1); b++) for (int c = 0; c < (dz > 0 ? M : 1); c++) {
        double u = dx > 0 ? (a+0.5)/M-0.5 : 0, v = dy > 0 ? (b+0.5)/M-0.5 : 0, w = dz > 0 ? (c+0.5)/M-0.5 : 0;
        all++; in += dist(x+u*dx, y+v*dy, z+w*dz) > 1e-9;
    }
    return (double)in / all;
}

static float *field(long n) {
    float *a = aligned_alloc(64, (n * sizeof(float) + 127) / 64 * 64);
    if (!a) { fprintf(stderr, "wave: no memory for the grid\n"); exit(2); }
    #pragma omp parallel for schedule(static)
    for (long i = 0; i < n; i++) a[i] = 0;
    return a;
}

static void bad(const char *why) { fprintf(stderr, "wave: %s\n", why); exit(2); }

static void read_scene(const char *path) {
    FILE *in = fopen(path, "r"); char line[512], w[32]; double v[6];
    if (!in) bad("cannot read the scene");
    while (fgets(line, sizeof line, in)) {
        int used = 0; if (sscanf(line, "%31s%n", w, &used) != 1 || w[0] == '#') continue;
        int n = sscanf(line + used, "%lf %lf %lf %lf %lf %lf", v, v+1, v+2, v+3, v+4, v+5);
        #define IS(name, need) (!strcmp(w, name) && n >= need)
        if (IS("h", 1)) h = v[0]; else if (IS("f", 1)) f0 = v[0]; else if (IS("c", 1)) c0 = v[0]; else if (IS("rho", 1)) rho = v[0];
        else if (IS("face", 3)) { memcpy(grid, v, sizeof grid); shift = 0; }
        else if (IS("centre", 3)) { memcpy(grid, v, sizeof grid); shift = 0.5; }
        else if (IS("box", 6)) { body[nbody].kind = 'b'; memcpy(body[nbody++].v, v, sizeof v); }
        else if (IS("can", 5)) { body[nbody].kind = 'c'; memcpy(body[nbody++].v, v, sizeof v); }
        else if (IS("ball", 4)) { body[nbody].kind = 's'; memcpy(body[nbody++].v, v, sizeof v); }
        else if (IS("port", 6)) src[nsrc++] = (Src){'p', v[0], v[1], v[2], v[3], v[4], v[5]};
        else if (IS("point", 4)) src[nsrc++] = (Src){'o', v[0], v[1], v[2], 0, 0, v[3]};
        else if (IS("probe", 3)) memcpy(probe[nprobe++], v, 3 * sizeof *v);
        else if (!strcmp(w, "stairs")) stairs = 1; else if (IS("layer", 1)) layer = v[0]; else if (IS("gap", 1)) gap = v[0]; else if (IS("room", 1)) room = v[0];
        else if (IS("periods", 1)) periods = v[0]; else if (IS("tol", 1)) tol = v[0]; else if (IS("slow", 1)) slow = v[0]; else if (IS("still", 0)) still = 1;
        else { fprintf(stderr, "wave: cannot read this line: %s", line); exit(2); }
        if (nbody > 63 || nsrc > 15 || nprobe > 4095) bad("too many items");
    }
    fclose(in);
    if (h <= 0 || !nsrc) bad("the scene needs h and a source");
}

#define AT(i, j, k) (((k) * ny + (j)) * nx + (i))

int main(int argc, char **argv) {
    if (argc != 3) bad("use: wave SCENE OUT");
    read_scene(argv[1]);
    double lo[3] = {1e9, 1e9, 1e9}, hi[3] = {-1e9, -1e9, -1e9};
    #define GROW(a, l, u) { if ((l) < lo[a]) lo[a] = l; if ((u) > hi[a]) hi[a] = u; }
    for (int i = 0; i < nbody; i++) {
        double *v = body[i].v;
        if (body[i].kind == 'b') for (int a = 0; a < 3; a++) GROW(a, v[2*a], v[2*a+1])
        if (body[i].kind == 'c') { GROW(0, v[0]-v[4], v[0]+v[4]) GROW(1, v[1]-v[4], v[1]+v[4]) GROW(2, v[2], v[3]) }
        if (body[i].kind == 's') for (int a = 0; a < 3; a++) GROW(a, v[a]-v[3], v[a]+v[3])
    }
    for (int i = 0; i < nsrc; i++) { GROW(0, src[i].x, src[i].x) GROW(1, src[i].y, src[i].y) GROW(2, src[i].z, src[i].z) }
    for (int i = 0; i < nprobe; i++) for (int a = 0; a < 3; a++) GROW(a, probe[i][a], probe[i][a])
    long n[3], pad = layer + room + gap;
    for (int a = 0; a < 3; a++) {
        double base = grid[a] + shift * h, i0 = floor((lo[a] - base) / h + 1e-6), i1 = ceil((hi[a] - base) / h - 1e-6);
        org[a] = base + (i0 - pad) * h; n[a] = (long)(i1 - i0) + 2 * pad;
    }
    nx = n[0]; ny = n[1]; nz = n[2];
    long cells = nx * ny * nz;

    double lam = c0 / f0, kh = 2 * M_PI * h / lam;
    int per = (int)ceil(slow * lam / h * sqrt(3) / 0.985);              /* steps per period, a whole number */
    double dt = 1 / f0 / per, S = c0 * dt / h, c = c0 * (1 + kh * kh / 24 * (0.6 - S * S));
    float cv = dt / (rho * h), cp = rho * c * c * dt / h;
    fprintf(stderr, "wave: %ld x %ld x %ld = %.2f M cells, %.1f per wavelength, %d steps per period\n", nx, ny, nz, cells / 1e6, lam / h, per);

    float *p = field(cells), *u[3] = {field(cells), field(cells), field(cells)};
    long step[3] = {1, nx, nx * ny};

    /* faces and cells that are not plain air */
    List face[3] = {{0}}, cut = {0};
    #pragma omp parallel for schedule(dynamic, 4)
    for (long k = 1; k < nz - 1; k++) {
        List mf[3] = {{0}}, mc = {0};
        for (long j = 1; j < ny - 1; j++) for (long i = 1; i < nx - 1; i++) {
            double x = org[0] + (i+0.5)*h, y = org[1] + (j+0.5)*h, z = org[2] + (k+0.5)*h, H = h / 2;
            if (dist(x, y, z) > 2 * h) continue;
            double A[6] = {air(x-H, y, z, 0, h, h), air(x+H, y, z, 0, h, h), air(x, y-H, z, h, 0, h), air(x, y+H, z, h, 0, h),
                           air(x, y, z-H, h, h, 0), air(x, y, z+H, h, h, 0)}, V = air(x, y, z, h, h, h), sum = 0;
            if (stairs) {                                        /* a face is shut if either cell is rigid */
                double q[6][3] = {{-h,0,0},{h,0,0},{0,-h,0},{0,h,0},{0,0,-h},{0,0,h}};
                for (int a = 0; a < 6; a++) A[a] = V > 0 && air(x+q[a][0], y+q[a][1], z+q[a][2], h, h, h) > 0;
            }
            for (int a = 0; a < 6; a++) sum += A[a];
            for (int a = 0; a < 3; a++) if (A[2*a] < 1) push(&mf[a], AT(i, j, k), (1 - A[2*a]) * cv);
            V = fmax(V, sum * S * S / 2);
            if (V > 0 && V < 1) push(&mc, AT(i, j, k), cp * (1 - 1 / V));
        }
        #pragma omp critical
        {
            for (int a = 0; a < 3; a++) for (long q = 0; q < mf[a].n; q++) push(&face[a], mf[a].a[q].at, mf[a].a[q].w);
            for (long q = 0; q < mc.n; q++) push(&cut, mc.a[q].at, mc.a[q].w);
        }
        for (int a = 0; a < 3; a++) free(mf[a].a);
        free(mc.a);
    }

    /* sources: faces of a port share its flow by covered area */
    List sf = {0}, sp = {0};
    for (int s = 0; s < nsrc; s++) {
        double ks = (src[s].z - org[2]) / h;
        if (src[s].kind == 'o') {
            push(&sp, AT((long)((src[s].x-org[0])/h), (long)((src[s].y-org[1])/h), (long)ks), src[s].q * rho * c * c * dt / (h*h*h));
            continue;
        }
        long k = lround(ks); if (fabs(ks - k) > 1e-3) bad("a port must lie on a grid plane; use `face`");
        long r = (long)(src[s].r / h) + 2, ic = (src[s].x-org[0])/h, jc = (src[s].y-org[1])/h, first = sf.n; double sum = 0;
        for (long j = jc - r; j <= jc + r; j++) for (long i = ic - r; i <= ic + r; i++) {
            int in = 0;
            for (int a = 0; a < 20; a++) for (int b = 0; b < 20; b++)
                in += hypot(org[0] + (i+(a+0.5)/20)*h - src[s].x, org[1] + (j+(b+0.5)/20)*h - src[s].y) < src[s].r;
            if (in) { push(&sf, AT(i, j, k), in); sum += in; }
        }
        for (long q = first; q < sf.n; q++) sf.a[q].w *= src[s].sign * src[s].q / (sum * h * h);
    }

    /* absorbing layer: b, a = b - 1 on faces and in cells, by depth */
    float *bf = malloc(layer * sizeof(float) + 4), *bc = malloc(layer * sizeof(float) + 4);
    double top = layer ? 4 * c * log(10) * layer / 2 / (2 * layer * h) : 0; /* by theory reflects 10^(-layer/2) at normal incidence */
    for (int d = 0; d < layer; d++) { bf[d] = exp(-top * pow((d + 1.0) / layer, 3) * dt); bc[d] = exp(-top * pow((d + 0.5) / layer, 3) * dt); }
    float *mp[3][2], *mu[3][2];
    for (int a = 0; a < 3; a++) for (int s = 0; s < 2; s++) { long m = cells / n[a] * (layer + 1); mp[a][s] = field(m); mu[a][s] = field(m); }

    /* the closed surface: cells i0..i1 are inside */
    long i0[3], i1[3]; for (int a = 0; a < 3; a++) { i0[a] = layer + room; i1[a] = n[a] - layer - room - 1; }
    double *sum[6][2], *old[6]; long sn[6];
    for (int s = 0; s < 6; s++) {
        int a = s / 2, b = (a + 1) % 3, d = (a + 2) % 3; sn[s] = (i1[b] - i0[b] + 1) * (i1[d] - i0[d] + 1);
        for (int q = 0; q < 2; q++) sum[s][q] = calloc(2 * sn[s], sizeof(double));
        old[s] = calloc(2 * sn[s], sizeof(double));
    }
    double *ps = calloc(2 * nprobe + 2, sizeof(double)), t0 = omp_get_wtime(), change = 1;
    int period = 0;
    for (; period < periods; period++) {
        int look = period >= 8;
        if (look) { for (int s = 0; s < 6; s++) { memcpy(old[s], sum[s][0], 2 * sn[s] * sizeof(double)); for (int q = 0; q < 2; q++) memset(sum[s][q], 0, 2 * sn[s] * sizeof(double)); } memset(ps, 0, 2 * nprobe * sizeof(double)); }
        for (int m = 0; m < per; m++) {
            double cycles = period + (m + 0.5) / per, ramp = cycles < 6 ? pow(sin(M_PI / 12 * cycles), 2) : 1;
            float now = ramp * cos(2 * M_PI * (m + 0.5) / per);
            #pragma omp parallel
            {
                _mm_setcsr(_mm_getcsr() | 0x8040);               /* tiny numbers become 0; they are slow */
                #pragma omp for schedule(static)
                for (long k = 0; k < nz; k++) for (long j = 0; j < ny; j++) {
                    long o = AT(0, j, k); float *restrict U = u[0] + o, *restrict V = u[1] + o, *restrict W = u[2] + o; const float *P = p + o;
                    #pragma omp simd
                    for (long i = 1; i < nx; i++) U[i] -= cv * (P[i] - P[i-1]);
                    if (j)
                        #pragma omp simd
                        for (long i = 0; i < nx; i++) V[i] -= cv * (P[i] - P[i-nx]);
                    if (k)
                        #pragma omp simd
                        for (long i = 0; i < nx; i++) W[i] -= cv * (P[i] - P[i-nx*ny]);
                }
                /* layer, both ends of each axis: m <- b m + (b-1) dp, v -= cv m */
                for (int a = 0; a < 3; a++) for (int s = 0; s < 2; s++) {
                    long na = n[a], nb = a == 0 ? ny : nx, nc = a == 2 ? ny : nz, sb = a == 0 ? nx : 1, sc = a == 2 ? nx : nx * ny, sa = step[a];
                    #pragma omp for schedule(static) nowait
                    for (long g = 0; g < nc; g++) for (int d = 0; d < layer; d++) {
                        /* face at depth d+1 from the inner side of the layer */
                        long ia = s ? na - layer + d + 1 : layer - d - 1; if (ia < 1 || ia >= na) continue;
                        long o = ia * sa + g * sc; float *M = mp[a][s] + (g * (layer + 1) + d) * nb, b = bf[d];
                        #pragma omp simd
                        for (long e = 0; e < nb; e++) { long at = o + e * sb; float dp = p[at] - p[at - sa]; M[e] = b * M[e] + (b - 1) * dp; u[a][at] -= cv * M[e]; }
                    }
                }
                #pragma omp barrier
                for (int a = 0; a < 3; a++) { long sa = step[a];
                    #pragma omp for schedule(static)
                    for (long q = 0; q < face[a].n; q++) { long at = face[a].a[q].at; u[a][at] += face[a].a[q].w * (p[at] - p[at - sa]); } }
                #pragma omp single
                for (long q = 0; q < sf.n; q++) u[2][sf.a[q].at] = now * sf.a[q].w;

                #pragma omp for schedule(static)
                for (long k = 0; k < nz; k++) for (long j = 0; j < ny; j++) {
                    long o = AT(0, j, k); const float *U = u[0] + o, *V = u[1] + o, *W = u[2] + o; float *restrict P = p + o;
                    if (j == ny - 1 || k == nz - 1) continue;
                    #pragma omp simd
                    for (long i = 0; i < nx - 1; i++) P[i] -= cp * (U[i+1] - U[i] + V[i+nx] - V[i] + W[i+nx*ny] - W[i]);
                }
                for (int a = 0; a < 3; a++) for (int s = 0; s < 2; s++) {
                    long na = n[a], nb = a == 0 ? ny : nx, nc = a == 2 ? ny : nz, sb = a == 0 ? nx : 1, sc = a == 2 ? nx : nx * ny, sa = step[a];
                    #pragma omp for schedule(static)
                    for (long g = 0; g < nc; g++) for (int d = 0; d < layer; d++) {
                        long ia = s ? na - layer + d : layer - 1 - d; if (ia >= na - 1) continue;
                        long o = ia * sa + g * sc; float *M = mu[a][s] + (g * (layer + 1) + d) * nb, b = bc[d];
                        #pragma omp simd
                        for (long e = 0; e < nb; e++) { long at = o + e * sb; float du = u[a][at + sa] - u[a][at]; M[e] = b * M[e] + (b - 1) * du; p[at] -= cp * M[e]; }
                    }
                }
                #pragma omp for schedule(static)
                for (long q = 0; q < cut.n; q++) { long at = cut.a[q].at;
                    p[at] += cut.a[q].w * (u[0][at+1] - u[0][at] + u[1][at+nx] - u[1][at] + u[2][at+nx*ny] - u[2][at]); }
                #pragma omp single
                for (long q = 0; q < sp.n; q++) p[sp.a[q].at] += now * sp.a[q].w;

                if (look && !still) {
                    double wu = 2 * M_PI * (m + 0.5) / per, wp = 2 * M_PI * (m + 1.0) / per, g = 2.0 / per;
                    double cu = g * cos(wu), su = -g * sin(wu), cq = g * cos(wp), sq = -g * sin(wp);
                    #pragma omp for schedule(dynamic)
                    for (int s = 0; s < 6; s++) {
                        int a = s / 2, b = (a + 1) % 3, d = (a + 2) % 3; long q = 0;
                        long cell = s % 2 ? i1[a] + 1 : i0[a] - 1, wall = s % 2 ? i1[a] + 1 : i0[a];
                        for (long y = i0[d]; y <= i1[d]; y++) for (long x = i0[b]; x <= i1[b]; x++, q += 2) {
                            long o = y * step[d] + x * step[b]; float P = p[o + cell * step[a]], U = u[a][o + wall * step[a]];
                            sum[s][0][q] += cq * P; sum[s][0][q+1] += sq * P; sum[s][1][q] += cu * U; sum[s][1][q+1] += su * U;
                        }
                    }
                }
                #pragma omp single
                if (look) for (int q = 0; q < nprobe; q++) {
                    double wp = 2 * M_PI * (m + 1.0) / per;
                    float P = p[AT((long)((probe[q][0]-org[0])/h), (long)((probe[q][1]-org[1])/h), (long)((probe[q][2]-org[2])/h))];
                    ps[2*q] += 2.0 / per * cos(wp) * P; ps[2*q+1] -= 2.0 / per * sin(wp) * P;
                }
            }
        }
        if (look) {
            double a = 0, b = 0;
            for (int s = 0; s < 6; s++) for (long q = 0; q < 2 * sn[s]; q++) { double v = sum[s][0][q], w = v - old[s][q]; a += w * w; b += v * v; }
            change = still ? 1 : sqrt(a / b);
            if (!(b < 1e30)) bad("the field grows without limit");
            if (change < tol) { period++; break; }
        }
    }
    double t = omp_get_wtime() - t0;
    fprintf(stderr, "wave: %d periods, last change %.1e, %.1f s, %.0f M cells/s\n", period, change, t, cells / 1e6 * period * per / t);
    for (int q = 0; q < nprobe; q++) {
        double at[3]; for (int a = 0; a < 3; a++) at[a] = org[a] + (floor((probe[q][a] - org[a]) / h) + 0.5) * h;
        printf("probe %.9g %.9g %.9g %.9g %.9g\n", at[0], at[1], at[2], ps[2*q], ps[2*q+1]);
    }
    /* file: 10 numbers, then per side: axis, sign, sizes, corner of its first cell middle; pressures, fluxes */
    FILE *out = fopen(argv[2], "wb"); if (!out) bad("cannot write the result");
    double head[10] = {h, f0, c0, rho, change, period, (double)cells, t, c, per}; fwrite(head, 8, 10, out);
    for (int s = 0; s < 6; s++) {
        int a = s / 2, b = (a + 1) % 3, d = (a + 2) % 3;
        double cell = org[a] + ((s % 2 ? i1[a] + 1 : i0[a] - 1) + 0.5) * h, wall = org[a] + (s % 2 ? i1[a] + 1 : i0[a]) * h;
        double g[8] = {a, s % 2 ? 1 : -1, i1[b] - i0[b] + 1, i1[d] - i0[d] + 1, org[b] + (i0[b] + 0.5) * h, org[d] + (i0[d] + 0.5) * h, cell, wall};
        fwrite(g, 8, 8, out); fwrite(sum[s][0], 8, 2 * sn[s], out); fwrite(sum[s][1], 8, 2 * sn[s], out);
    }
    fclose(out);
    return 0;
}
