#include <stdio.h>
#include <stdlib.h>

typedef struct Tree { struct Tree *left, *right; } Tree;

static Tree *leaf(void) {
    Tree *t = malloc(sizeof(Tree));
    t->left = t->right = NULL;
    return t;
}

static Tree *make(int depth) {
    Tree *t = malloc(sizeof(Tree));
    t->left = depth == 0 ? leaf() : make(depth - 1);
    t->right = depth == 0 ? leaf() : make(depth - 1);
    return t;
}

static long check(const Tree *t) {
    return t->left == NULL ? 0 : 1 + check(t->left) + check(t->right);
}

static void release(Tree *t) {
    if (t->left) {
        release(t->left);
        release(t->right);
    }
    free(t);
}

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 18;
    int max_depth = n < 6 ? 6 : n;
    int stretch = max_depth + 1;
    Tree *s = make(stretch);
    printf("stretch tree of depth %d\t check: %ld\n", stretch, check(s));
    release(s);
    Tree *long_lived = make(max_depth);
    for (int depth = 4; depth <= max_depth; depth += 2) {
        long iterations = 1L << (max_depth - depth + 4);
        long sum = 0;
        for (long i = 0; i < iterations; i++) {
            Tree *t = make(depth);
            sum += check(t);
            release(t);
        }
        printf("%ld\t trees of depth %d\t check: %ld\n", iterations, depth, sum);
    }
    printf("long lived tree of depth %d\t check: %ld\n", max_depth, check(long_lived));
    release(long_lived);
    return 0;
}
