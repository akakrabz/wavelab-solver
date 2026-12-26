// A stand-in for libnvidia-ml.so.1 with the names and layouts of nvml.h 13.
//
// It has one card at 0000:01:00.0. Processes: the one that loads it with 512 MB, and others.
// Options: INIT=code, NO_V3, NO_V2, OLD_DRIVER (v3 is there but the driver does not know it),
// LISTS=code, MANY=processes, LONG_ENTRIES (as drivers 530 to 535 wrote them), SAMPLES=code,
// NO_MEMORY_V2, HIDDEN (memory of processes is not available).
#include <stdio.h>
#include <string.h>
#include <unistd.h>

typedef struct { int dummy; } *nvmlDevice_t;
typedef unsigned long long u64;
typedef struct { u64 total, free, used; } nvmlMemory_t;
typedef struct { unsigned version; u64 total, reserved, free, used; } nvmlMemory_v2_t;
typedef struct { unsigned gpu, memory; } nvmlUtilization_t;
typedef struct { unsigned pid; u64 usedGpuMemory; } nvmlProcessInfo_v1_t;
typedef struct { unsigned pid; u64 usedGpuMemory; unsigned gpuInstanceId, computeInstanceId; } nvmlProcessInfo_t;
typedef struct { nvmlProcessInfo_t info; u64 usedGpuCcProtectedMemory; } long_entry;
typedef struct { unsigned pid; u64 timeStamp; unsigned smUtil, memUtil, encUtil, decUtil; } nvmlProcessUtilizationSample_t;

#ifndef INIT
#define INIT 0
#endif
#ifndef LISTS
#define LISTS 0
#endif
#ifndef SAMPLES
#define SAMPLES 0
#endif
#ifndef MANY
#define MANY 2
#endif

static struct { int dummy; } card;
static int started;

int nvmlInit_v2(void) { started += INIT == 0; return INIT; }
int nvmlShutdown(void) { started--; return 0; }

static int text(char *to, unsigned length, const char *from) {
    if (!started) return 1;
    if (strlen(from) >= length) return 7;
    strcpy(to, from);
    return 0;
}
int nvmlSystemGetDriverVersion(char *to, unsigned length) { return text(to, length, "590.48.01"); }
int nvmlDeviceGetName(nvmlDevice_t d, char *to, unsigned length) { return text(to, length, "NVIDIA GeForce RTX 3060"); }

int nvmlDeviceGetHandleByPciBusId_v2(const char *slot, nvmlDevice_t *device) {
    unsigned domain, bus, dev, fn;
    if (!started) return 1;
    if (sscanf(slot, "%x:%x:%x.%x", &domain, &bus, &dev, &fn) != 4) return 2;
    if (domain || bus != 1 || dev || fn) return 6;
    *device = (nvmlDevice_t)&card;
    return 0;
}
static int known(nvmlDevice_t d) { return started && d == (nvmlDevice_t)&card; }

#ifndef NO_MEMORY_V2
int nvmlDeviceGetMemoryInfo_v2(nvmlDevice_t d, nvmlMemory_v2_t *m) {
    if (!known(d)) return 2;
    if (m->version != (sizeof *m | 2 << 24)) return 25;
    m->total = 12288ull << 20; m->reserved = 300ull << 20; m->used = 1000ull << 20;
    m->free = m->total - m->reserved - m->used;
    return 0;
}
#endif
int nvmlDeviceGetMemoryInfo(nvmlDevice_t d, nvmlMemory_t *m) {
    if (!known(d)) return 2;
    m->total = 12288ull << 20; m->used = 1300ull << 20; m->free = m->total - m->used;
    return 0;
}
int nvmlDeviceGetUtilizationRates(nvmlDevice_t d, nvmlUtilization_t *u) { u->gpu = 37; u->memory = 12; return known(d) ? 0 : 2; }
int nvmlDeviceGetTemperature(nvmlDevice_t d, int sensor, unsigned *t) { *t = 41; return known(d) && sensor == 0 ? 0 : 2; }
int nvmlDeviceGetPowerUsage(nvmlDevice_t d, unsigned *p) { *p = 16940; return known(d) ? 0 : 2; }

// this process first, then strangers
#define FILL(T, SET) \
    unsigned room = *count; \
    if (!known(d)) return 2; \
    if (LISTS) return LISTS; \
    *count = MANY; \
    if (room < MANY) return 7; \
    for (unsigned i = 0; i < MANY; i++) { \
        unsigned pid = i ? 4000000 + i : (unsigned)getpid(); \
        u64 memory = (i ? 100ull : 512ull) << 20; \
        T *e = (T *)list + i; \
        SET; \
    } \
    return 0;

int nvmlDeviceGetComputeRunningProcesses(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_v1_t *list) {
    FILL(nvmlProcessInfo_v1_t, (e->pid = pid, e->usedGpuMemory = memory))
}
int nvmlDeviceGetGraphicsRunningProcesses(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_v1_t *list) {
    return nvmlDeviceGetComputeRunningProcesses(d, count, list);
}
static int entries(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) {
#ifdef HIDDEN
#define USED -1ull
#else
#define USED memory
#endif
#ifdef LONG_ENTRIES
    FILL(long_entry, (e->info.pid = pid, e->info.usedGpuMemory = USED, e->info.gpuInstanceId = -1, e->usedGpuCcProtectedMemory = 0))
#else
    FILL(nvmlProcessInfo_t, (e->pid = pid, e->usedGpuMemory = USED, e->gpuInstanceId = e->computeInstanceId = -1))
#endif
}
#ifndef NO_V2
int nvmlDeviceGetComputeRunningProcesses_v2(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) { return entries(d, count, list); }
int nvmlDeviceGetGraphicsRunningProcesses_v2(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) { return entries(d, count, list); }
#endif
#ifndef NO_V3
#ifdef OLD_DRIVER
int nvmlDeviceGetComputeRunningProcesses_v3(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) { return 13; }
int nvmlDeviceGetGraphicsRunningProcesses_v3(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) { return 13; }
#else
int nvmlDeviceGetComputeRunningProcesses_v3(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) { return entries(d, count, list); }
int nvmlDeviceGetGraphicsRunningProcesses_v3(nvmlDevice_t d, unsigned *count, nvmlProcessInfo_t *list) { return entries(d, count, list); }
#endif
#endif

int nvmlDeviceGetProcessUtilization(nvmlDevice_t d, nvmlProcessUtilizationSample_t *to, unsigned *count, u64 after) {
    unsigned room = *count, me = getpid();
    if (!known(d)) return 2;
    if (SAMPLES) return SAMPLES;
    *count = 5;
    if (!to || room < 5) return 7;
    nvmlProcessUtilizationSample_t s[5] = {
        {me, after + 2000, 63, 9, 0, 0},      // the newest of this process
        {me, after + 1000, 20, 9, 0, 0},
        {4000001, after + 1000, 30, 1, 0, 0},
        {0, after + 3000, 50, 0, 0, 0},       // an entry left unset
        {me, after + 9000, 4294967, 0, 0, 0}, // nonsense that drivers do return
    };
    memcpy(to, s, sizeof s);
    return 0;
}
