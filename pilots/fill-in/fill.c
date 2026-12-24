// Exact size of a sparse LDL^T factor for 3D edge-element (Nedelec) matrices, without computing it.
// Usage: fill NX NY NZ ORDER   (a box of NX*NY*NZ cubes, 6 tetrahedra each; ORDER 1 or 2)
// Order 1 has one unknown per edge; order 2 has two per edge and two per face.
// Geometric nested dissection, elimination tree, exact column counts. No pivoting is assumed.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef int32_t I;
typedef int64_t L;
static int nx, ny, nz;
static const int D[7] = {1, 2, 4, 3, 5, 6, 7}; // edge directions as bit sets (x=1, y=2, z=4)
static int F1[12], F2[12];                     // faces: nested pairs of directions
static int dimidx[8];
static I *lo, *hi, *perm;                      // packed corners of each entity; elimination order
static L cnt;

static inline L node(int x, int y, int z) { return x + (L)(nx + 1) * (y + (L)(ny + 1) * z); }
static inline int cx(I p, int a) { return (p >> (10 * a)) & 1023; }

static void dissect(I *e, L m, int b0[3], int b1[3]) {
  if (m == 0) return;
  int a = 0;
  for (int k = 1; k < 3; k++) if (b1[k] - b0[k] > b1[a] - b0[a]) a = k;
  if (b1[a] - b0[a] <= 1) { for (L i = 0; i < m; i++) perm[cnt++] = e[i]; return; }
  int mid = (b0[a] + b1[a]) / 2;
  I *t = malloc(sizeof(I) * m);
  L l = 0, s = 0;
  for (L i = 0; i < m; i++) {
    int p = cx(lo[e[i]], a), q = cx(hi[e[i]], a);
    if (p == mid && q == mid) s++; else if (q <= mid) l++;
  }
  L il = 0, ir = l, is = m - s;
  for (L i = 0; i < m; i++) {
    int p = cx(lo[e[i]], a), q = cx(hi[e[i]], a);
    if (p == mid && q == mid) t[is++] = e[i]; else if (q <= mid) t[il++] = e[i]; else t[ir++] = e[i];
  }
  memcpy(e, t, sizeof(I) * m);
  free(t);
  int c1[3] = {b1[0], b1[1], b1[2]}, c0[3] = {b0[0], b0[1], b0[2]};
  c1[a] = mid; c0[a] = mid;
  dissect(e, l, b0, c1);
  dissect(e + l, m - l - s, c0, b1);
  for (L i = m - s; i < m; i++) perm[cnt++] = e[i];
}

int main(int argc, char **v) {
  if (argc != 5) { fprintf(stderr, "usage: fill NX NY NZ ORDER\n"); return 2; }
  nx = atoi(v[1]); ny = atoi(v[2]); nz = atoi(v[3]);
  int ord = atoi(v[4]);
  if (nx < 1 || ny < 1 || nz < 1 || nx > 1000 || ny > 1000 || nz > 1000 || ord < 1 || ord > 2) return 2;
  int k = 0;
  for (int b = 1; b < 8; b++) for (int a = 1; a < b; a++) if ((a & b) == a) { F1[k] = a; F2[k] = b; k++; }
  for (int i = 0; i < 7; i++) dimidx[D[i]] = i;
  L nn = (L)(nx + 1) * (ny + 1) * (nz + 1);
  int per = ord == 1 ? 7 : 19;
  L N0 = nn * per, m = 0;
  lo = malloc(4 * N0); hi = malloc(4 * N0);
  I *list = malloc(4 * N0);
  for (int z = 0; z <= nz; z++) for (int y = 0; y <= ny; y++) for (int x = 0; x <= nx; x++) {
    L n = node(x, y, z);
    for (int d = 0; d < per; d++) {
      int far = d < 7 ? D[d] : F2[d - 7];
      int X = x + (far & 1), Y = y + ((far >> 1) & 1), Z = z + ((far >> 2) & 1);
      if (X > nx || Y > ny || Z > nz) continue;
      L id = n * per + d;
      lo[id] = x | (y << 10) | (z << 20); hi[id] = X | (Y << 10) | (Z << 20); list[m++] = id;
    }
  }
  perm = malloc(4 * m); cnt = 0;
  int b0[3] = {0, 0, 0}, b1[3] = {nx, ny, nz};
  dissect(list, m, b0, b1);
  if (cnt != m) { fprintf(stderr, "ordering error\n"); return 1; }
  I *rank = malloc(4 * N0);
  memset(rank, -1, 4 * N0);
  for (L i = 0; i < m; i++) rank[perm[i]] = i;

  // unknown groups of each tetrahedron, in elimination order
  L nt = (L)6 * nx * ny * nz, q = 0;
  int ne = ord == 1 ? 6 : 10;
  I *T = malloc(4 * nt * ne);
  static const int P[6][3] = {{1, 2, 4}, {1, 4, 2}, {2, 1, 4}, {2, 4, 1}, {4, 1, 2}, {4, 2, 1}};
  for (int z = 0; z < nz; z++) for (int y = 0; y < ny; y++) for (int x = 0; x < nx; x++) for (int p = 0; p < 6; p++) {
    int s[4] = {0, P[p][0], P[p][0] | P[p][1], 7};
    for (int a = 0; a < 4; a++) for (int b = a + 1; b < 4; b++) {
      L n = node(x + (s[a] & 1), y + ((s[a] >> 1) & 1), z + ((s[a] >> 2) & 1));
      T[q++] = rank[n * per + dimidx[s[b] - s[a]]];
    }
    if (ord == 2) for (int o = 0; o < 4; o++) {
      int t[3], u = 0;
      for (int a = 0; a < 4; a++) if (a != o) t[u++] = s[a];
      L n = node(x + (t[0] & 1), y + ((t[0] >> 1) & 1), z + ((t[0] >> 2) & 1));
      int f1 = t[1] - t[0], f2 = t[2] - t[0], kk = 0;
      while (F1[kk] != f1 || F2[kk] != f2) kk++;
      T[q++] = rank[n * per + 7 + kk];
    }
  }
  L *ptr = calloc(m + 1, 8), *pos = malloc(8 * m);
  for (L i = 0; i < nt * ne; i++) ptr[T[i] + 1]++;
  for (L i = 0; i < m; i++) ptr[i + 1] += ptr[i];
  I *inc = malloc(4 * nt * ne);
  memcpy(pos, ptr, 8 * m);
  for (L t = 0; t < nt; t++) for (int a = 0; a < ne; a++) inc[pos[T[t * ne + a]]++] = t;

  // elimination tree with path compression
  I *par = malloc(4 * m), *anc = malloc(4 * m);
  for (I i = 0; i < m; i++) {
    par[i] = anc[i] = -1;
    for (L p = ptr[i]; p < ptr[i + 1]; p++) for (int a = 0; a < ne; a++) {
      I j = T[(L)inc[p] * ne + a];
      while (j != -1 && j < i) { I nxt = anc[j]; anc[j] = i; if (nxt == -1) par[j] = i; j = nxt; }
    }
  }
  // column counts by row subtrees
  L *col = calloc(m, 8), nnzA = 0;
  I *mark = malloc(4 * m), *seen = malloc(4 * m);
  memset(mark, -1, 4 * m); memset(seen, -1, 4 * m);
  for (I i = 0; i < m; i++) {
    mark[i] = i;
    for (L p = ptr[i]; p < ptr[i + 1]; p++) for (int a = 0; a < ne; a++) {
      I j = T[(L)inc[p] * ne + a];
      if (seen[j] != i) { seen[j] = i; nnzA++; }
      for (; j < i && mark[j] != i; j = par[j]) { mark[j] = i; col[j]++; }
    }
  }
  int w = ord; // unknowns per group
  double nnzL = 0, ops = 0, big = 0;
  for (L j = 0; j < m; j++) for (int a = 0; a < w; a++) {
    double c = (double)col[j] * w + (w - a);
    nnzL += c; ops += c * c; if (c > big) big = c;
  }
  printf("{\"n\":%lld,\"nnzA\":%lld,\"nnzL\":%.0f,\"ops\":%.6e,\"front\":%.0f}\n",
         (long long)m * w, (long long)nnzA * w * w, nnzL, ops, big);
}
