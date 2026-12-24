// Monte Carlo eye: random bits through a linear channel with Gaussian noise and sampling jitter.
// Usage: mc_eye TABLE PHASES JITTER_IN_PHASES NOISE_V BITS THREADS PRE > histogram
// TABLE holds float32 [phase][8][256]: the sum of 8 bit contributions for each byte of bit history.
// Writes 8000 int64 counts of received voltage from -1 V to +1 V; sent zeros are mirrored onto ones.
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NH 8000
static int NP, NT, PRE;
static float *T;
static double sj, sn;
static int64_t NB, H[NH];

typedef struct { uint64_t s[4]; } Rng; // xoshiro256++
static inline uint64_t rotl(uint64_t x, int k) { return (x << k) | (x >> (64 - k)); }
static inline uint64_t next(Rng *r) {
  uint64_t *s = r->s, q = rotl(s[0] + s[3], 23) + s[0], t = s[1] << 17;
  s[2] ^= s[0]; s[3] ^= s[1]; s[1] ^= s[2]; s[0] ^= s[3]; s[2] ^= t; s[3] = rotl(s[3], 45);
  return q;
}
static uint64_t splitmix(uint64_t *x) {
  uint64_t z = (*x += 0x9e3779b97f4a7c15ull);
  z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ull; z = (z ^ (z >> 27)) * 0x94d049bb133111ebull;
  return z ^ (z >> 31);
}
static void *work(void *arg) {
  Rng r;
  uint64_t seed = 20261224 + 1000003ull * (uint64_t)(intptr_t)arg, pool = 0;
  for (int i = 0; i < 4; i++) r.s[i] = splitmix(&seed);
  int64_t *h = calloc(NH, 8), n = NB / NT;
  uint64_t hist = next(&r);
  for (int64_t i = 0; i < n; i++) {
    if ((i & 63) == 0) pool = next(&r);
    hist = (hist << 1) | (pool & 1); pool >>= 1;
    double u1 = ((next(&r) >> 11) + 1) * 0x1p-53, u2 = (next(&r) >> 11) * 0x1p-53;
    double m = sqrt(-2 * log(u1)), g1 = m * cos(6.283185307179586 * u2), g2 = m * sin(6.283185307179586 * u2);
    double p = NP / 2 + sj * g1;
    if (p < 0) p = 0;
    if (p > NP - 1.001) p = NP - 1.001;
    int k = (int)p;
    float f = p - k, v0 = 0, v1 = 0;
    const float *A = T + (size_t)k * 2048, *B = A + 2048;
    for (int c = 0; c < 8; c++) { int b = (hist >> (8 * c)) & 255; v0 += A[c * 256 + b]; v1 += B[c * 256 + b]; }
    double v = v0 + f * (v1 - v0) + sn * g2;
    if (!((hist >> PRE) & 1)) v = -v;
    int q = (int)floor((v + 1.0) * 4000);
    h[q < 0 ? 0 : q >= NH ? NH - 1 : q]++;
  }
  for (int i = 0; i < NH; i++) __atomic_fetch_add(&H[i], h[i], __ATOMIC_RELAXED);
  free(h);
  return 0;
}
int main(int argc, char **v) {
  if (argc != 8) { fprintf(stderr, "usage: mc_eye TABLE PHASES JITTER NOISE BITS THREADS PRE\n"); return 2; }
  NP = atoi(v[2]); sj = atof(v[3]); sn = atof(v[4]); NB = atoll(v[5]); NT = atoi(v[6]); PRE = atoi(v[7]);
  if (NT < 1 || NT > 256 || NP < 2) return 2;
  T = malloc((size_t)NP * 2048 * 4);
  FILE *f = fopen(v[1], "rb");
  if (!f || fread(T, 4, (size_t)NP * 2048, f) != (size_t)NP * 2048) { fprintf(stderr, "bad table\n"); return 1; }
  fclose(f);
  pthread_t t[256];
  for (int i = 0; i < NT; i++) pthread_create(t + i, 0, work, (void *)(intptr_t)i);
  for (int i = 0; i < NT; i++) pthread_join(t[i], 0);
  fwrite(H, 8, NH, stdout);
  return 0;
}
