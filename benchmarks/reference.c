#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <stdint.h>

static double now(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) abort();
    return ts.tv_sec + 1e-9 * ts.tv_nsec;
}

static void outage_flows(size_t n, size_t m, const size_t *ids,
                         const double *base, const double *factors,
                         double *restrict out) {
    for (size_t k = 0; k < m; ++k) {
        const double lost = base[ids[k]];
        for (size_t i = 0; i < n; ++i)
            out[k*n+i] = base[i] + lost * factors[k*n+i];
    }
}

int main(void) {
    FILE *src = fopen("target/kernel.bin", "rb");
    double dims[2];
    if (!src || fread(dims, sizeof(double), 2, src) != 2) return 1;
    size_t n = dims[0], m = dims[1];
    size_t *ids = malloc(m * sizeof(size_t));
    double *base = malloc(n * sizeof(double));
    double *factors = malloc(n * m * sizeof(double));
    double *out = malloc(n * m * sizeof(double));
    if (!ids || !base || !factors || !out) return 1;
    for (size_t k = 0; k < m; ++k) {
        double id;
        if (fread(&id, sizeof(double), 1, src) != 1 || !(id >= 0 && id < n)) return 1;
        ids[k] = id;
    }
    if (fread(base, sizeof(double), n, src) != n ||
        fread(factors, sizeof(double), n*m, src) != n*m) return 1;
    fclose(src);
    for (int run = 0; run < 12; ++run) {
        double start = now();
        for (int repeat = 0; repeat < 256; ++repeat) {
            outage_flows(n, m, ids, base, factors, out);
            __asm__ volatile("" : : "r"(out) : "memory");
        }
        if (run >= 3) printf("%.17g\n", (now()-start)/256);
    }
    FILE *dst = fopen("target/c.bin", "wb");
    if (!dst || fwrite(out, sizeof(double), n*m, dst) != n*m || fclose(dst)) return 1;
    free(out);
    free(factors);
    free(base);
    free(ids);
}
