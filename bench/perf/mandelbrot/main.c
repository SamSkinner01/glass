#include <stdio.h>
#include <stdlib.h>

static int in_set(double cr, double ci) {
    double zr = 0, zi = 0;
    for (int i = 0; i < 50; i++) {
        double tr = zr * zr - zi * zi + cr;
        zi = 2 * zr * zi + ci;
        zr = tr;
        if (zr * zr + zi * zi > 4) return 0;
    }
    return 1;
}

int main(int argc, char **argv) {
    long n = argc > 1 ? atol(argv[1]) : 4000;
    long count = 0;
    for (long y = 0; y < n; y++) {
        double ci = 2.0 * y / n - 1;
        for (long x = 0; x < n; x++) {
            double cr = 2.0 * x / n - 1.5;
            count += in_set(cr, ci);
        }
    }
    printf("%ldx%ld: %ld points in the set\n", n, n, count);
    return 0;
}
