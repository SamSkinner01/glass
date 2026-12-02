#include <regex.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The few (service, status) categories, counted with a linear search. */
typedef struct {
    char key[64];
    long count;
} Category;

static int by_key(const void *a, const void *b) {
    return strcmp(((const Category *)a)->key, ((const Category *)b)->key);
}

int main(void) {
    regex_t re;
    if (regcomp(&re, "\\[([a-z]+)\\] (GET|POST|PUT|DELETE) /api/v[0-9]+/([a-z]+)/[0-9]+ status=(5[0-9][0-9])",
                REG_EXTENDED) != 0) {
        fprintf(stderr, "error: bad pattern\n");
        return 1;
    }
    Category cats[256];
    int ncats = 0;
    long lines = 0, matched = 0;
    char line[4096];
    regmatch_t m[5];
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\n")] = 0;
        lines++;
        if (regexec(&re, line, 5, m, 0) != 0)
            continue;
        matched++;
        char key[64];
        snprintf(key, sizeof key, "%.*s %.*s", (int)(m[1].rm_eo - m[1].rm_so), line + m[1].rm_so,
                 (int)(m[4].rm_eo - m[4].rm_so), line + m[4].rm_so);
        int i = 0;
        while (i < ncats && strcmp(cats[i].key, key) != 0)
            i++;
        if (i == ncats) {
            if (ncats == 256) {
                fprintf(stderr, "error: too many categories\n");
                return 1;
            }
            strcpy(cats[ncats].key, key);
            cats[ncats++].count = 0;
        }
        cats[i].count++;
    }
    qsort(cats, ncats, sizeof(Category), by_key);
    printf("%ld lines, %ld failed API requests\n", lines, matched);
    for (int i = 0; i < ncats; i++)
        printf("%s: %ld\n", cats[i].key, cats[i].count);
    regfree(&re);
    return 0;
}
