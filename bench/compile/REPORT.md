# Compile speed (objective 2)

**Date:** 2026-12-02. **Machine:** AMD Ryzen 7 7800X3D 8-Core Processor, 16 threads. **Binary:** `target/release/glass`.
**Reproduce:** `bench/compile/run.sh` (generates the package, runs `hyperfine` with 20 runs after 3 warm-ups).

The package is 109 files and 10,791 lines: 12 copies of every program in `examples/` as separate modules, plus a `main`. Every module has tests, 336 in all.

| Target (§10.2) | Measured (mean ± σ) | Met? |
|---|---|---|
| `glass check` on a 10,000-line project < 0.5 s | **64 ms ± 3 ms** | yes, 7.8× under |
| `glass test` (VM) starts running tests < 1 s | **72 ms ± 2 ms** | yes, 14× under |

"Starts running tests" is measured as `glass test --filter` with a filter that matches nothing: parsing, checking, lowering and VM setup, which is everything before the first test runs. Running all 336 tests takes 1.55 s in total, dominated by property tests with 100 cases each.

Checking is single-threaded. About half the wall time is system time (process start, reading 109 files, building the stdlib from its embedded listing), so per-module parallel checking isn't worth adding yet.
