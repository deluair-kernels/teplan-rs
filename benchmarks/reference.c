#define _POSIX_C_SOURCE 200809L
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static double now(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts))
        abort();
    return ts.tv_sec + 1e-9 * ts.tv_nsec;
}

static void outage_loading(size_t n, size_t m, size_t hours, const size_t *ids,
                           const double *base, const double *factors, const double *scale,
                           double *restrict out) {
    for (size_t start = 0; start < hours; start += 512) {
        size_t width = hours - start < 512 ? hours - start : 512;
        for (size_t k = 0; k < m; ++k) {
            const double *lost = base + ids[k] * hours + start;
            double *peak = out + k * hours + start;
            for (size_t i = 0; i < width; ++i)
                peak[i] = 0.;
            for (size_t j = 0; j < n; ++j) {
                if (j == ids[k])
                    continue;
                const double *x = base + j * hours + start;
                const double a = factors[k * n + j], inv = scale[j];
                for (size_t i = 0; i < width; ++i) {
                    const double load = fabs(x[i] + lost[i] * a) * inv;
                    peak[i] = fmax(load, peak[i]);
                }
            }
        }
    }
}

typedef struct {
    size_t n, hours;
    const size_t *id;
    const double *base, *row, *scale;
    double *out;
} task;

static void *worker(void *arg) {
    task *t = arg;
    outage_loading(t->n, 1, t->hours, t->id, t->base, t->row, t->scale, t->out);
    return NULL;
}

static double *read_values(FILE *src, size_t count) {
    double *values = malloc(count * sizeof(double));
    if (!values || fread(values, sizeof(double), count, src) != count)
        exit(1);
    return values;
}

int main(void) {
    FILE *src = fopen("target/replay.bin", "rb");
    double dims[2];
    if (!src || fread(dims, sizeof(double), 2, src) != 2)
        return 1;
    size_t n = dims[0], m = dims[1];
    size_t *ids = malloc(m * sizeof(size_t));
    if (!ids)
        return 1;
    for (size_t k = 0; k < m; ++k) {
        double id;
        if (fread(&id, sizeof(double), 1, src) != 1 || !(id >= 0 && id < n))
            return 1;
        ids[k] = id;
    }
    double count;
    if (fread(&count, sizeof(double), 1, src) != 1)
        return 1;
    size_t hours = count;
    double *scale = read_values(src, n);
    double *factors = read_values(src, n * m);
    double *base = read_values(src, n * hours);
    double *out = malloc(m * hours * sizeof(double));
    if (!out || fgetc(src) != EOF || fclose(src))
        return 1;
    task *tasks = malloc(m * sizeof(task));
    pthread_t *threads = malloc(m * sizeof(pthread_t));
    if (!tasks || !threads)
        return 1;
    for (size_t k = 0; k < m; ++k)
        tasks[k] = (task){n, hours, ids + k, base, factors + k * n, scale, out + k * hours};
    for (int parallel = 0; parallel <= 1; ++parallel) {
        for (int run = 0; run < 12; ++run) {
            double start = now();
            for (int repeat = 0; repeat < 8; ++repeat) {
                if (parallel) {
                    for (size_t k = 1; k < m; ++k)
                        if (pthread_create(&threads[k], NULL, worker, &tasks[k]))
                            return 1;
                    worker(tasks);
                    for (size_t k = 1; k < m; ++k)
                        if (pthread_join(threads[k], NULL))
                            return 1;
                } else {
                    outage_loading(n, m, hours, ids, base, factors, scale, out);
                }
                __asm__ volatile("" : : "r"(out) : "memory");
            }
            if (run >= 3)
                printf("%.17g\n", (now() - start) * 125);
        }
        FILE *dst = fopen(parallel ? "target/clang.bin" : "target/clang_serial.bin", "wb");
        if (!dst || fwrite(out, sizeof(double), m * hours, dst) != m * hours || fclose(dst))
            return 1;
    }
    free(tasks);
    free(threads);
    free(out);
    free(base);
    free(factors);
    free(scale);
    free(ids);
}
