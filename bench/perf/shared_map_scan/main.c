#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

/* An open-addressing hash table from 64-bit keys to values; EMPTY marks a free slot. */
#define EMPTY UINT64_MAX

typedef struct {
    uint64_t key;
    long value;
} Slot;

typedef struct {
    Slot *slots;
    size_t cap, len;
} Table;

static size_t slot_of(const Table *t, uint64_t key) {
    size_t i = (key * 0x9E3779B97F4A7C15ULL) & (t->cap - 1);
    while (t->slots[i].key != EMPTY && t->slots[i].key != key)
        i = (i + 1) & (t->cap - 1);
    return i;
}

static Table table_new(size_t cap) {
    Table t = {malloc(cap * sizeof(Slot)), cap, 0};
    for (size_t i = 0; i < cap; i++)
        t.slots[i].key = EMPTY;
    return t;
}

static void table_put(Table *t, uint64_t key, long value) {
    if ((t->len + 1) * 2 > t->cap) {
        Table bigger = table_new(t->cap * 2);
        for (size_t i = 0; i < t->cap; i++)
            if (t->slots[i].key != EMPTY)
                bigger.slots[slot_of(&bigger, t->slots[i].key)] = t->slots[i];
        bigger.len = t->len;
        free(t->slots);
        *t = bigger;
    }
    size_t i = slot_of(t, key);
    if (t->slots[i].key == EMPTY)
        t->len++;
    t->slots[i] = (Slot){key, value};
}

static const long *table_get(const Table *t, uint64_t key) {
    size_t i = slot_of(t, key);
    return t->slots[i].key == EMPTY ? NULL : &t->slots[i].value;
}

/* The key stored for entry i: a scrambled 32-bit number, so the keys aren't a dense range. */
static uint64_t key(uint64_t i) { return i * 2654435761ULL % 4294967296ULL; }

typedef struct {
    const Table *table;
    long from, to, size;
    long hits, sum;
} Work;

/* Looks up the keys of queries from..to; half of them are in the table. */
static void *scan(void *arg) {
    Work *w = arg;
    for (long q = w->from; q < w->to; q++) {
        const long *v = table_get(w->table, key(q * 7 % (2 * w->size)));
        if (v) {
            w->hits++;
            w->sum += *v;
        }
    }
    return NULL;
}

int main(int argc, char **argv) {
    long size = argc > 1 ? atol(argv[1]) : 4000000;
    long workers = argc > 2 ? atol(argv[2]) : 8;
    Table table = table_new(1024);
    for (long i = 0; i < size; i++)
        table_put(&table, key(i), i % 1000);
    long lookups = 16 * size;
    pthread_t *ids = malloc(workers * sizeof(pthread_t));
    Work *work = malloc(workers * sizeof(Work));
    for (long w = 0; w < workers; w++) {
        work[w] = (Work){&table, w * lookups / workers, (w + 1) * lookups / workers, size, 0, 0};
        pthread_create(&ids[w], NULL, scan, &work[w]);
    }
    long hits = 0, sum = 0;
    for (long w = 0; w < workers; w++) {
        pthread_join(ids[w], NULL);
        hits += work[w].hits;
        sum += work[w].sum;
    }
    printf("%ld entries, %ld lookups, %ld hits, sum %ld\n", size, lookups, hits, sum);
    free(ids);
    free(work);
    free(table.slots);
    return 0;
}
