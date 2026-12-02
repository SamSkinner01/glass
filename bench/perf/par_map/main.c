#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define BLOCK 1000
#define LIMIT 10000000L

typedef struct {
    long start, steps, total;
} Best;

typedef struct {
    Best *results;
    long from, to;
} Work;

static long collatz_steps(long start) {
    long n = start, steps = 0;
    while (n != 1) {
        n = n % 2 == 0 ? n / 2 : 3 * n + 1;
        steps++;
    }
    return steps;
}

static Best block(long b) {
    Best best = {0, -1, 0};
    for (long i = b * BLOCK; i < (b + 1) * BLOCK; i++) {
        long start = i * 2654435761L % LIMIT + 1;
        long steps = collatz_steps(start);
        best.total += steps;
        if (steps > best.steps) {
            best.start = start;
            best.steps = steps;
        }
    }
    return best;
}

static void *worker(void *arg) {
    Work *w = arg;
    for (long b = w->from; b < w->to; b++)
        w->results[b] = block(b);
    return NULL;
}

int main(int argc, char **argv) {
    long blocks = argc > 1 ? atol(argv[1]) : 40000;
    long threads = sysconf(_SC_NPROCESSORS_ONLN);
    Best *results = malloc(blocks * sizeof(Best));
    pthread_t *ids = malloc(threads * sizeof(pthread_t));
    Work *work = malloc(threads * sizeof(Work));
    long chunk = (blocks + threads - 1) / threads;
    for (long t = 0; t < threads; t++) {
        long from = t * chunk, to = from + chunk;
        work[t] = (Work){results, from < blocks ? from : blocks, to < blocks ? to : blocks};
        pthread_create(&ids[t], NULL, worker, &work[t]);
    }
    for (long t = 0; t < threads; t++)
        pthread_join(ids[t], NULL);
    Best best = {0, -1, 0};
    long checksum = 0;
    for (long b = 0; b < blocks; b++) {
        best.total += results[b].total;
        if (results[b].steps > best.steps) {
            best.start = results[b].start;
            best.steps = results[b].steps;
        }
        checksum = (checksum * 31 + results[b].steps) % 1000000007;
    }
    printf("%ld blocks, %ld steps in total, checksum %ld\n", blocks, best.total, checksum);
    printf("longest chain: %ld takes %ld steps\n", best.start, best.steps);
    free(results);
    free(ids);
    free(work);
    return 0;
}
