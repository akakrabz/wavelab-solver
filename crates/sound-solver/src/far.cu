// Pairs of triangles that are far from each other, for the matrix and for a given flux: the same formulas
// as `far_entries` and `far_flux` in matrix.rs, in single precision. `fill.rs` makes the tables.
//
// One block of threads does 16 receiving triangles (a slot) and up to 32 sending ones (a cluster), one
// thread per pair. The nine numbers of every pair go to shared memory; then the same threads add up what
// belongs together, so that the matrix in the card's memory gets few additions.

typedef unsigned int uint;

#define SLOT 16
#define CLUSTER 32

// receiving slot: number of nodes, their rows, where the corners of each start, corners, points of the rule
#define R_ROW 1
#define R_START (R_ROW + 3 * SLOT)
#define R_CORNER (R_START + 3 * SLOT + 1)
#define R_SIX (R_CORNER + 3 * SLOT)
#define R_SIZE (R_SIX + 1)
// sending cluster: the same with columns, then the first triangle and how many
#define S_COLUMN 1
#define S_START (S_COLUMN + 3 * CLUSTER)
#define S_CORNER (S_START + 3 * CLUSTER + 1)
#define S_SIX (S_CORNER + 3 * CLUSTER)
#define S_FIRST (S_SIX + 1)
#define S_COUNT (S_SIX + 2)
#define S_SIZE (S_SIX + 3)

#define PER_4PI 0.0795774715f

static __device__ __forceinline__ float dot(float3 a, float3 b) {
  return fmaf(a.x, b.x, fmaf(a.y, b.y, a.z * b.z));
}
static __device__ __forceinline__ float3 minus(float3 a, float3 b) {
  return make_float3(a.x - b.x, a.y - b.y, a.z - b.z);
}
// a + s b
static __device__ __forceinline__ float3 along(float3 a, float s, float3 b) {
  return make_float3(fmaf(s, b.x, a.x), fmaf(s, b.y, a.y), fmaf(s, b.z, a.z));
}

// The rules THREE and SIX of rules.rs in groups of three points: point i of a group lies at
// a (p0 + p1 + p2) + b p_i, so its hat functions are a, and a + b for corner i.
struct Group {
  float a, b, weight;
};
static __device__ __forceinline__ Group group(bool six, int g) {
  Group r;
  r.a = !six ? 1.0f / 6.0f : g ? 0.091576213509771f : 0.445948490915965f;
  r.b = !six ? 0.5f : g ? 1.0f - 3.0f * 0.091576213509771f : 1.0f - 3.0f * 0.445948490915965f;
  r.weight = !six ? 1.0f / 3.0f : g ? 0.109951743655322f : 0.223381589678011f;
  return r;
}

// sin and cos for x from 0 to some thousands: reduced by multiples of pi/2, polynomials from Cephes, as in
// rules.rs
static __device__ __forceinline__ void turn(float x, float* s, float* c) {
  float shifted = fmaf(x, 0.636619772f, 12582912.0f);  // 1.5 * 2^23: rounds to a whole number
  int n = __float_as_int(shifted);
  float m = shifted - 12582912.0f;
  float r = fmaf(m, -1.57079601e+00f, x);
  r = fmaf(m, -3.13916473e-07f, r);
  float z = r * r;
  float u = fmaf(fmaf(fmaf(-1.9515295891e-4f, z, 8.3321608736e-3f), z, -1.6666654611e-1f), z * r, r);
  float v = fmaf(fmaf(fmaf(2.443315711809948e-5f, z, -1.388731625493765e-3f), z, 4.166664568298827e-2f),
                 z * z, fmaf(-0.5f, z, 1.0f));
  bool odd = n & 1;
  float sn = odd ? v : u, cs = odd ? u : v;
  *s = (n & 2) ? -sn : sn;
  *c = ((n + 1) & 2) ? -cs : cs;
}

// Sums over all points x of `outer` and y of `inner`, `gap` from the centre of one to that of the other;
// `out[i][j]` for hat i of `outer` and hat j of `inner`, `whole` the integral of G alone, all for unit
// areas and without 1/4pi. With n the normal of `inner`, d = x - y and G = exp(-jkr)/r:
//   for the matrix  -n.d (1 + jkr) G/r^2 + j facing G     (`outer` receives, `inner` sends)
//   for a flux      -G + j/k n.d (1 + jkr) G/r^2          (`outer` sends, `inner` receives)
// n.d is the same for all y because they lie in one plane.
// the same for |x| < 2, good to 6e-8: no multiples of pi/2 to take away
static __device__ __forceinline__ void small_turn(float x, float* s, float* c) {
  float z = x * x;
  *s = fmaf(fmaf(fmaf(fmaf(2.507548060748377e-6f, z, -1.975223422050476e-4f), z, 8.332021534442902e-3f), z,
                 -1.6666603088378906e-1f), z * x, x);
  *c = fmaf(fmaf(fmaf(fmaf(-2.537952354941808e-7f, z, 2.4718430722714402e-5f), z, -1.3887557433918118e-3f), z,
                 4.166659340262413e-2f), z * z, fmaf(-0.5f, z, 1.0f));
}

static __device__ __forceinline__ float3 three(float4 a) { return make_float3(a.x, a.y, a.z); }

template <bool FLUX>
static __device__ __forceinline__ void pair(const float4* outer, bool six_outer, const float4* inner,
                                            bool six_inner, float3 gap, float k, float facing, float curl,
                                            float2* out) {
  float4 q0 = inner[0], q1 = inner[1], q2 = inner[2], q3 = inner[3];
  float3 normal = make_float3(q0.w, q1.w, q2.w), sum = three(q3);
  float3 q[3] = {three(q0), three(q1), three(q2)};
  float4 far = outer[3];
  float r0;
  {
    float3 d = along(minus(make_float3(far.x / 3, far.y / 3, far.z / 3), gap), -1.0f / 3, sum);
    r0 = sqrtf(dot(d, d));
  }
  float2 all[3], whole = make_float2(0, 0);
#pragma unroll
  for (int j = 0; j < 3; j++) all[j] = make_float2(0, 0);
  int groups = six_outer ? 2 : 1, others = six_inner ? 2 : 1;
#pragma unroll 1
  for (int g = 0; g < groups; g++) {
    Group a = group(six_outer, g);
    float wa = a.weight * a.a, wb = a.weight * a.b;
#pragma unroll 1
    for (int i = 0; i < 3; i++) {
      float3 x = along(along(minus(make_float3(0, 0, 0), gap), a.a, three(outer[3])), a.b, three(outer[i]));
      float dn = dot(normal, minus(x, q[0]));
      if (FLUX) dn /= k;
      float2 by[3];
#pragma unroll
      for (int j = 0; j < 3; j++) by[j] = make_float2(0, 0);
      float br = 0, bi = 0, sr = 0, si = 0;
#pragma unroll 1
      for (int h = 0; h < others; h++) {
        Group b = group(six_inner, h);
        float3 base = along(x, -b.a, sum);
        float2 f[3];
        float ur = 0, ui = 0;
#pragma unroll
        for (int j = 0; j < 3; j++) {
          float3 d = along(base, -b.b, q[j]);
          float r2 = dot(d, d);
          float over = rsqrtf(r2);
          float r = r2 * over;
          float t = dn * over * over;
          float s, c;
          small_turn(k * (r - r0), &s, &c);
          float p, q;  // the factor of exp(-jkr)
          if (FLUX) {
            p = fmaf(-t, k * r, -1.0f) * over;
            q = t * over;
          } else {
            p = -t * over;
            q = fmaf(-t, k * r, facing) * over;
            ur = fmaf(c, over, ur);
            ui = fmaf(-s, over, ui);
          }
          f[j].x = fmaf(c, p, s * q);
          f[j].y = fmaf(c, q, -s * p);
        }
        float wa = b.weight * b.a, wb = b.weight * b.b;
#pragma unroll
        for (int j = 0; j < 3; j++) {
          by[j].x = fmaf(wb, f[j].x, by[j].x);
          by[j].y = fmaf(wb, f[j].y, by[j].y);
        }
        br = fmaf(wa, f[0].x + f[1].x + f[2].x, br);
        bi = fmaf(wa, f[0].y + f[1].y + f[2].y, bi);
        sr = fmaf(b.weight, ur, sr);
        si = fmaf(b.weight, ui, si);
      }
#pragma unroll
      for (int j = 0; j < 3; j++) {
        float re = by[j].x + br, im = by[j].y + bi;
        all[j].x = fmaf(wa, re, all[j].x);
        all[j].y = fmaf(wa, im, all[j].y);
        float2 v = g ? out[3 * i + j] : make_float2(0, 0);
        out[3 * i + j] = make_float2(fmaf(wb, re, v.x), fmaf(wb, im, v.y));
      }
      whole.x = fmaf(a.weight, sr, whole.x);
      whole.y = fmaf(a.weight, si, whole.y);
    }
  }
  float s, c;
  turn(k * r0, &s, &c);
  float size = far.w * q3.w * PER_4PI;
#pragma unroll
  for (int i = 0; i < 3; i++) {
    float3 u;
    if (!FLUX) u = minus(three(outer[(i + 2) % 3]), three(outer[(i + 1) % 3]));
#pragma unroll
    for (int j = 0; j < 3; j++) {
      float2 v = out[3 * i + j];
      float re = size * (v.x + all[j].x), im = size * (v.y + all[j].y);
      if (!FLUX) {
        // -(j/k) curl.curl times the integral of G
        float w = curl * dot(u, minus(q[(j + 2) % 3], q[(j + 1) % 3]));
        re = fmaf(w, whole.y, re);
        im = fmaf(-w, whole.x, im);
      }
      out[3 * i + j] = make_float2(fmaf(re, c, im * s), fmaf(im, c, -re * s));
    }
  }
}

// Whether the pair is for the card, from the table of near pairs.
static __device__ __forceinline__ bool is_far(const uint* index, const uint* masks, int cluster, int slots,
                                              int slot, int s, int t) {
  uint at = index[cluster * slots + slot];
  return at == 0 || (masks[(at - 1) * SLOT + s] >> t & 1);
}

static __device__ __forceinline__ float3 between(const double* centres, int to, int from) {
  const double *a = centres + 3 * to, *b = centres + 3 * from;
  return make_float3((float)(b[0] - a[0]), (float)(b[1] - a[1]), (float)(b[2] - a[2]));
}


extern "C" __global__ __maxnreg__(64) void matrix(const float4* triangles, const double* centres, const uint* receive,
                                  const uint* send, const uint* index, const uint* masks, int slots,
                                  int first, float k, int rows, float2* out) {
  __shared__ float2 part[SLOT * CLUSTER][9];
  int slot = blockIdx.x, cluster = first + blockIdx.y, me = threadIdx.x;
  const uint* to = receive + slot * R_SIZE;
  const uint* from = send + cluster * S_SIZE;
  int s = me / CLUSTER, t = me % CLUSTER;
  if (t < from[S_COUNT]) {
    int at = from[S_FIRST] + t;
    if (is_far(index, masks, cluster, slots, slot, s, t)) {
      const float4 *x = triangles + 4 * (slot * SLOT + s), *y = triangles + 4 * at;
      float facing = k * (x[0].w * y[0].w + x[1].w * y[1].w + x[2].w * y[2].w);
      pair<false>(x, to[R_SIX], y, from[S_SIX], between(centres, slot, at / SLOT), k, facing, PER_4PI / (4 * k), part[me]);
    } else {
#pragma unroll
      for (int i = 0; i < 9; i++) part[me][i] = make_float2(0, 0);
    }
  }
  __syncthreads();
  // the corners are places in `part`, one share from each side
  const float2* parts = part[0];
  int down = to[0], across = from[0];
  float over = 1.0f / down;
  for (int e = me; e < down * across; e += SLOT * CLUSTER) {
    int column = (int)((e + 0.5f) * over), row = e - column * down;
    float re = 0, im = 0;
    uint first = from[S_START + column], end = from[S_START + column + 1];
    for (uint a = to[R_START + row]; a < to[R_START + row + 1]; a++) {
      const float2* near = parts + to[R_CORNER + a];
      for (uint b = first; b < end; b++) {
        float2 v = near[from[S_CORNER + b]];
        re += v.x;
        im += v.y;
      }
    }
    float2* place = out + (size_t)from[S_COLUMN + column] * rows + to[R_ROW + row];
    atomicAdd(&place->x, re);
    atomicAdd(&place->y, im);
  }
}

// `out[3 * triangle + corner][source]` += what the clusters `list[first..first + count]` send. One block of
// threads per slot, so nobody else writes there. Sums over a cluster in single precision, over all of them
// in double.
#define SOURCES 16
extern "C" __global__ __maxnreg__(64) void flux(const float4* triangles, const double* centres, const uint* receive,
                                const uint* send, const uint* index, const uint* masks, int slots,
                                const uint* list, int first, int count, float k, const float4* given,
                                double* out) {
  __shared__ float2 part[SLOT * CLUSTER][9];
  int slot = blockIdx.x, me = threadIdx.x;
  const uint* to = receive + slot * R_SIZE;
  int s = me / CLUSTER, t = me % CLUSTER;
  const float4* x = triangles + 4 * (slot * SLOT + s);
  // two sources and one corner of a receiving triangle for each thread
  const int GROUPS = SOURCES / 2;
  int corner = me / GROUPS, group = me % GROUPS;
  bool adds = corner < 3 * SLOT;
  double sum[4] = {0, 0, 0, 0};
  for (int c = first; c < first + count; c++) {
    int cluster = list[c];
    const uint* from = send + cluster * S_SIZE;
    int begin = from[S_FIRST], many = from[S_COUNT];
    if (t < many) {
      if (is_far(index, masks, cluster, slots, slot, s, t)) {
        const float4* y = triangles + 4 * (begin + t);
        // out[i][j]: hat i of the sender, hat j of the receiver
        pair<true>(y, from[S_SIX], x, to[R_SIX], between(centres, begin / SLOT, slot), k, 0, 0, part[me]);
      } else {
#pragma unroll
        for (int i = 0; i < 9; i++) part[me][i] = make_float2(0, 0);
      }
    }
    __syncthreads();
    if (adds) {
      float a = 0, b = 0, u = 0, v = 0;
      for (int o = 0; o < many; o++) {
        const float2* row = part[corner / 3 * CLUSTER + o] + corner % 3;
        const float4* g = given + (3 * (begin + o) * GROUPS + group);
#pragma unroll
        for (int j = 0; j < 3; j++) {
          float2 e = row[3 * j];
          float4 q = g[j * GROUPS];
          a = fmaf(e.x, q.x, fmaf(-e.y, q.y, a));
          b = fmaf(e.x, q.y, fmaf(e.y, q.x, b));
          u = fmaf(e.x, q.z, fmaf(-e.y, q.w, u));
          v = fmaf(e.x, q.w, fmaf(e.y, q.z, v));
        }
      }
      sum[0] += a;
      sum[1] += b;
      sum[2] += u;
      sum[3] += v;
    }
    __syncthreads();
  }
  if (adds) {
    double* place = out + 4 * ((3 * SLOT * slot + corner) * GROUPS + group);
#pragma unroll
    for (int i = 0; i < 4; i++) place[i] += sum[i];
  }
}
