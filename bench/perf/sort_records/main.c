#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    long id;
    const char *name;
    long score;
    double balance;
} Record;

/* One step of a 64-bit linear congruential generator; returns the top 31 bits. */
static uint64_t next(uint64_t *seed) {
    *seed = *seed * 6364136223846793005ULL + 1442695040888963407ULL;
    return (*seed >> 33) & 0x7FFFFFFF;
}

/* By score, then id. */
static int by_score(const void *a, const void *b) {
    const Record *x = a, *y = b;
    if (x->score != y->score)
        return x->score < y->score ? -1 : 1;
    return x->id < y->id ? -1 : x->id > y->id;
}

static void show(const Record *r) {
    printf("%ld %s %ld %.2f\n", r->id, r->name, r->score, r->balance);
}

int main(int argc, char **argv) {
    long n = argc > 1 ? atol(argv[1]) : 10000000;
    static const char *syllables[] = {"ka", "lo", "mi", "re", "su", "ta", "ve", "no",
                                      "pi", "da", "go", "be", "zu", "ri", "an", "el"};
    static char names[4096][8];
    for (int i = 0; i < 4096; i++)
        snprintf(names[i], sizeof names[i], "%s%s%s", syllables[i / 256], syllables[i / 16 % 16], syllables[i % 16]);
    uint64_t seed = 42;
    Record *records = malloc(n * sizeof(Record));
    for (long i = 0; i < n; i++) {
        records[i].id = i;
        records[i].name = names[next(&seed) % 4096];
        records[i].score = next(&seed) % 1000000;
        records[i].balance = (double)(next(&seed) % 10000000) / 100.0;
    }
    qsort(records, n, sizeof(Record), by_score);
    long checksum = 0;
    for (long i = 0; i < n; i++)
        checksum = (checksum * 31 + records[i].id) % 1000000007;
    printf("%ld records, checksum %ld\n", n, checksum);
    for (long i = 0; i < 3; i++)
        show(&records[i]);
    for (long i = n - 3; i < n; i++)
        show(&records[i]);
    free(records);
    return 0;
}
