#include <ctype.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* An open-addressing hash table from k-mers (pointers into the sequence) to counts. */
typedef struct {
    const char *key;
    long count;
} Entry;

typedef struct {
    Entry *slots;
    size_t cap, len, k;
} Table;

static uint64_t hash(const char *s, size_t n) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < n; i++) {
        h ^= (unsigned char)s[i];
        h *= 1099511628211ULL;
    }
    return h;
}

static Entry *find(Table *t, const char *key) {
    size_t i = hash(key, t->k) & (t->cap - 1);
    while (t->slots[i].key && memcmp(t->slots[i].key, key, t->k) != 0)
        i = (i + 1) & (t->cap - 1);
    return &t->slots[i];
}

static void grow(Table *t) {
    Entry *old = t->slots;
    size_t old_cap = t->cap;
    t->cap *= 2;
    t->slots = calloc(t->cap, sizeof(Entry));
    for (size_t i = 0; i < old_cap; i++)
        if (old[i].key)
            *find(t, old[i].key) = old[i];
    free(old);
}

static Table frequencies(const char *seq, size_t len, size_t k) {
    Table t = {calloc(1024, sizeof(Entry)), 1024, 0, k};
    for (size_t i = 0; i + k <= len; i++) {
        Entry *e = find(&t, seq + i);
        if (!e->key) {
            e->key = seq + i;
            t.len++;
            if (t.len * 2 > t.cap) {
                grow(&t);
                e = find(&t, seq + i);
            }
        }
        e->count++;
    }
    return t;
}

static size_t sort_k;

static int by_count(const void *a, const void *b) {
    const Entry *x = a, *y = b;
    if (x->count != y->count)
        return x->count > y->count ? -1 : 1;
    return memcmp(x->key, y->key, sort_k);
}

static void print_frequencies(const char *seq, size_t len, size_t k) {
    Table t = frequencies(seq, len, k);
    Entry *entries = malloc(t.len * sizeof(Entry));
    size_t n = 0;
    for (size_t i = 0; i < t.cap; i++)
        if (t.slots[i].key)
            entries[n++] = t.slots[i];
    sort_k = k;
    qsort(entries, n, sizeof(Entry), by_count);
    double total = (double)(len - k + 1);
    for (size_t i = 0; i < n; i++)
        printf("%.*s %.3f\n", (int)k, entries[i].key, 100.0 * entries[i].count / total);
    printf("\n");
    free(entries);
    free(t.slots);
}

static void print_count(const char *seq, size_t len, const char *fragment) {
    size_t k = strlen(fragment);
    Table t = frequencies(seq, len, k);
    Entry *e = find(&t, fragment);
    printf("%ld\t%s\n", e->key ? e->count : 0, fragment);
    free(t.slots);
}

int main(void) {
    char line[256];
    size_t cap = 1 << 20, len = 0;
    char *seq = malloc(cap);
    int in_three = 0;
    while (fgets(line, sizeof line, stdin)) {
        if (!in_three) {
            in_three = strncmp(line, ">THREE", 6) == 0;
            continue;
        }
        for (char *p = line; *p && *p != '\n'; p++) {
            if (len == cap)
                seq = realloc(seq, cap *= 2);
            seq[len++] = toupper((unsigned char)*p);
        }
    }
    print_frequencies(seq, len, 1);
    print_frequencies(seq, len, 2);
    const char *fragments[] = {"GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"};
    for (int i = 0; i < 5; i++)
        print_count(seq, len, fragments[i]);
    free(seq);
    return 0;
}
