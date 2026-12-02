## Notes

**How the programs are written.** Each program is the plain version a competent developer
(or a model) writes in that language: safe Rust with std only (`cargo --release` settings:
`-C opt-level=3`, overflow checks off), idiomatic Go, plain C with `malloc` and `-O2`, and
Glass as a model writes it (`var bodies = bodies` then indexed updates, `groups[k].push(row)`,
`counts[w] = counts.get(w).unwrap_or(0) + 1`). Glass keeps its overflow, bounds and
`requires` checks in release builds. All binaries target generic x86-64 (no `-march=native`;
`GLASS_TARGET_CPU=native` exists but isn't used here). `run.py` checks that every version
prints byte-identical output before timing it. The file inputs come from `gen_data.py`
(fixed seeds): 2,000,000 CSV rows (≈ 60 MB), 500,000 lines of text (≈ 5 million words),
the fasta output for N = 2,500,000 (≈ 25 MB), 220,000 JSON orders (≈ 100 MB), 1,000,000
log lines (≈ 96 MB) and 30 MB of source text. Every Glass program runs natively; none is
pending.

**Read the geometric mean with care.** binary_trees pulls it down by about 8%: see the
"without binary_trees" row. The required targets are about the geometric mean and the worst
program, so the worst-program rows matter as much as the means.

**Where Glass wins.**

- *binary_trees* (and peak memory generally) comes from the runtime, not the code
  generator. Native Glass allocates from a thread-caching size-class allocator with sized
  frees and no block headers (ADR-240), and Perceus reference counting frees each tree as
  soon as `check` is done with it. Rust and C call glibc `malloc`/`free` per node, and Go
  traces its heap. The fair reading is "Glass's allocator beats glibc malloc on this
  workload", which real programs also benefit from.
- *csv_groupby* gains from small-string optimization (most fields fit in 15 bytes, so
  splitting a row allocates nothing per field) and from moving each parsed row into its
  group without copying.
- *json* decodes straight from the text into native structs in two passes (ADR-247). The
  first pass checks the text against the type and counts each list's items; the second
  allocates every list once, at its final size. Go's `encoding/json` decodes by reflection.
- *regex_log* runs the `regex` crate that the VM also uses, which beats Go's `regexp` and
  glibc's `<regex.h>` on this pattern.
- *shared_map_scan* peaks lower than every other version. Each entry takes 24 bytes in the
  entry array plus an 8-byte index slot, and the tasks share the map instead of copying it.
  *tokenizer* peaks at about half of Go's memory: each token holds its short text inline.
- *sort_records* (0.42× Go, 0.52× Rust, 0.65× C) sorts the records themselves, in place,
  with a 32-bit starting position per record to stay stable (ADR-256). Partitions scan
  memory in order. The key `(r.score, r.id)` only reads fields, so it is computed at each
  comparison and no key array is built. Rust's `sort_by_key` is a stable merge sort with a
  scratch buffer, which is also why it peaks at 2.3× Glass's memory. Glass's 1.10× Go's
  memory is the position array.
- *Huge pages.* Blocks of 4 MiB or more ask for transparent huge pages (ADR-256), which the
  usual `madvise` setting otherwise gives nobody. Glass's json and tokenizer each run about
  20% faster for it, because they read big buffers at random. The Rust, Go and C versions
  run without huge pages.

**Where Glass is slower, and why** (classified as §10.2 asks: (a) a code generator or
optimizer gap, (b) a runtime gap, (c) the language rules it out):

- *fib*, 1.8× Rust and 3.7× C (the one stretch-target miss): (c). The language keeps Int overflow
  checks in release builds. `fib(n - 1) + fib(n - 2)` becomes `llvm.sadd.with.overflow`
  plus a branch, which stops the accumulator-recursion and unrolling transforms that Rust
  (unchecked `+` in release) and GCC apply. This is the documented price of objective 1, so
  no ADR is proposed. Glass beats Go here. (0.1.0 measured 29 ms; the code is
  byte-identical, but ADR-255's smaller runtime moved it to a different alignment.)
- *par_map*, 1.9× Rust and 1.1× C: (c), as fib. The Collatz step `3 * n + 1` and the
  chain counter are overflow-checked in Glass and unchecked in Rust and C. Glass beats Go.
- *nbody*, 1.4× Rust: (a). Every `bodies[i].f` access is bounds-checked and every update
  re-checks that the list is unique (copy-on-write). Type-based alias information for list
  headers removed most reloads; the remaining gap is the checks Rust hoists by iterating
  slices. Plan: hoist uniqueness checks out of loops when the list can't be shared inside
  them (a local owned list), and range-check `0..n` loops once.
- *k_nucleotide*, 1.33× Go (the worst program against Go), 1.16× Rust and 2.0× C, and
  1.3× Go's memory: (b). Counting is fused into one
  lookup per k-mer (ADR-248), so what's left is the map's layout. A lookup in a big map
  probes the index array and then visits the entry array: two cache misses where Go's Swiss
  table usually takes one. The 18-mers are 18 bytes, so each key is a heap string (ADR-238
  keeps 15 bytes inline), which costs an allocation per step and a third miss when keys are
  compared; each of those keys also carries a 72-byte string header, which is the memory
  gap. Plan: a Swiss-table layout with the keys next to their control bytes.
- *json*, 1.07× Rust: (b). Rust's version is a hand-written typed reader (what serde's
  derive generates) that makes one pass. Glass's fast path makes two (check, then build) and
  parses numbers through `str::parse`; `json.encode` still goes through the VM's encoder.
- *regex_log*, 2.9× Rust: (b), and not a like-for-like comparison. Rust's std has no regex,
  so its version matches the pattern by hand. Glass hands each line to the regex engine
  through the effect bridge (ADR-234), which copies it into a VM string.
- *tokenizer*, 0.73× Go, 2.2× Rust and 1.8× C: (c), with (a) behind it. Glass walks the
  text with `src.slice(start: i, end: i + 1)` and compares one-character Strings, because
  String has no byte or character indexing (ADR-023). The others index bytes. Since 0.1.1,
  slices of 1 to 8 characters, one-character `contains` and `split(sep).len()` are inline
  or fused (ADR-253), so a step is a byte load and byte compares. What's left is building
  each token's String and the per-token map updates.
- *http_json*, 0.48× Go and 1.7× Rust: (b). Until 0.1.1 the client closed each connection
  before the server did, which left every connection's TIME_WAIT on the client's
  ephemeral ports, and `connect` slowed down searching past them (ADR-254). Now the
  server's side holds it. What's left is the thread per connection, the helper thread per
  blocking call (no epoll, ADR-236) and the effect bridge each request and response
  crosses. Rust's version is a minimal server with no routing or header handling.
- *shared_map_scan*, 1.6× C: (b), the map layout again. C's hand-written table keeps keys and
  values in the probe array. Glass beats Rust and Go.
- *mandelbrot*, 1.07× Go: within run-to-run noise (Rust ran it in 768 ms here and in
  906 ms in the previous run), so there is no gap left to classify.
- *word_freq*, 1.12× Rust (1.05× in 0.1.0, with the same code generator for this program,
  so code placement is the likely difference): (b). `to_lower` and `split_whitespace` copy every line.
  Plan: make `split_whitespace` on a unique string return slices of it.
- **Small programs' memory** (fib, nbody, fannkuch, mandelbrot, par_map: 2.4 to 2.9 MiB
  against Go's 2.1 to 2.7 MiB; 3.2 to 3.5 MiB in 0.1.0): (b). Since 0.1.1, executables link
  `libm` only when they call it, and only test executables carry the test runner (ADR-255).
  What's left is code that runs at startup (the OS sandbox, the runtime's start) and Rust
  std's backtrace symbolizer. The kernel maps an executable's code 64 KiB at a time, so
  resident size follows total code size. None of it grows with the input.

**What the newer programs measure** (k_nucleotide through par_map). Each has Glass, Rust and
Go versions, and all but json and http_json have a C version too (a JSON codec or an HTTP
stack in plain C is a library-sized project, not the program a C developer would write for
this; csv_groupby and word_freq skip C for the same kind of reason). The Rust, Go and C
versions agree at full size, and the Glass versions print the same output natively and on
the VM at the quick size (`run.py --vm`). What each program does, and the choices that keep
the comparison fair:

- *k_nucleotide*: the Benchmarks Game program on the THREE sequence of the fasta output
  (12.5M bases; `gen_data.py` reimplements the fasta generator). It counts every k-mer for
  k = 1, 2, 3, 4, 6, 12 and 18 in a string-keyed map: `Map[String, Int]` with
  `seq.slice(...)` keys in Glass, `HashMap<&[u8], usize>` over `windows(k)` in Rust,
  `map[string]int` over substrings in Go, and in C the usual hand-written open-addressing
  table keyed by pointers into the sequence. The fasta generator's LCG repeats every
  139,968 draws, so even the 18-mer maps stay small (about 140,000 keys). The program
  measures hashing and lookups, not memory.
- *sort_records*: builds 10M `Record { id, name, score, balance }` values from a 64-bit LCG
  (`wrapping_mul` in Glass) and sorts them by (score, id). Because the key is unique, every
  language can use its default sort (Glass `sorted_by`, Rust `sort_by_key`, Go
  `slices.SortFunc`, C `qsort`) and still print the same order. Sorting by score alone
  would need a stable sort to agree, and Go's `slices.SortStableFunc` takes 3× as long as
  its default sort here.
- *json*: decodes 100 MB of orders into typed structs. The orders have a nested customer and
  items, `\uXXXX` escapes on half the lines, a null or missing optional field, and fields the
  program doesn't read. It then aggregates revenue by country, status and customer, and
  encodes a report. Revenue is summed in Int cents, so no Float is printed: the encoders
  format floats differently. Rust's std has no JSON and the suite allows no crates, so the
  Rust version carries about 230 lines of typed JSON reader (no intermediate tree, the shape
  serde's derive generates) and writer. Go uses `encoding/json`.
- *regex_log*: matches 1M log lines against
  `\[([a-z]+)\] (GET|POST|PUT|DELETE) /api/v[0-9]+/([a-z]+)/[0-9]+ status=(5[0-9][0-9])`
  and counts failed API requests per service and status. The pattern avoids `\d` and `\w`,
  so POSIX extended regexes accept it unchanged. Every group is unambiguous, so leftmost-first
  (RE2, Go) and POSIX leftmost-longest capture the same text. Glass uses `std.regex`
  `captures`, Go `regexp` and C `<regex.h>`. Rust's std has no regex, so the Rust version
  matches the pattern by hand, trying each `[` as an unanchored search would. Read its time
  as Glass against a hand-written matcher, not regex engine against regex engine.
- *tokenizer*: splits 30 MB of generated Glass-like source (non-ASCII inside strings and
  comments) into a list of tokens, then counts them by kind. Glass walks the text with
  `src.slice(start: i, end: i + 1)` and compares one-character Strings, as a model writes
  it. The others walk bytes, as each is normally written, and their tokens borrow their
  text. Edge cases (unterminated strings, a trailing backslash, non-ASCII outside strings)
  give the same tokens in every version.
- *http_json*: one process runs a server, whose handler decodes a JSON order and answers with
  a JSON summary, and 8 client workers, which POST 50,000 orders in total and decode the
  answers. Four method choices:
  - Every request uses a fresh connection (`connection: close`), because `std.http`'s
    client has no keep-alive. The Go client is set up the same way (`DisableKeepAlives`),
    so each version measures connection setup plus the handler. Glass's client waits for
    the server to close first (ADR-254), so TIME_WAIT stays on the server's side.
  - The server and the clients share one process, so `run.py` times this program like the
    others.
  - Every version binds 127.0.0.1. The port is fixed at 18431, and `run.py` builds the
    Glass version with `--allow net=listen:18431 --allow net=127.0.0.1:18431`, so the
    grants are baked into the binary (ADR-244).
  - The Glass version binds with `http.listen` before it starts the clients, serves in a
    task, and leaves the `scope` with `return` when the clients are done, which cancels
    the server task (ADR-252). Before 0.2.0, `http.serve` bound 0.0.0.0 inside the serving
    task, so the program polled a health URL until the server answered.

  Rust's std has no HTTP, so its version has a minimal HTTP/1.1 server (a thread per
  connection, as Glass's runtime uses, with keep-alive) and client over `std::net`, plus
  json's reader. Go uses `net/http`.
- *shared_map_scan*: builds a 4M-entry `Map[Int, Int]` with scrambled 32-bit keys. Then W
  workers look up 64M keys in total, each worker a contiguous share and about half of the
  keys present, without writing to the map. W is the number of cores, which `run.py` passes
  to every version as the second argument. Glass has no way to ask for the core count, and
  passing it keeps the split of work identical everywhere. Glass spawns one task per worker
  in a `scope`, each capturing the map: by the language's rules a copy, so sharing it is up
  to the runtime. Rust uses `Arc<HashMap>` and `thread::spawn`, Go goroutines reading a
  plain map, and C pthreads over the hand-written table.
- *par_map*: 40,000 blocks of 1,000 pseudo-random starting numbers below 10M; each block
  finds its longest Collatz chain. The starting numbers are spread evenly, so every block
  costs about the same and the program measures the parallel map, not load balancing.
  Glass calls `(0..blocks).to_list().par_map(...)` (one task per core). Rust uses
  `thread::scope` over `chunks_mut` (one contiguous chunk per core from
  `available_parallelism`). Go uses a pool of `NumCPU` goroutines fed by a channel, and C one
  pthread per core over contiguous chunks.

shared_map_scan, par_map and http_json use every core, so other load on the machine skews
them more than the rest.

**Native backend coverage.** Every program that `glass check` accepts compiles natively
(ADR-246): the whole stdlib, grants (`glass build --allow`, ADR-244), concurrency (ADR-236)
and property tests (`glass test --native`, ADR-237). Effects, the type-directed codecs and
regexes run the VM's implementations through one bridge call (ADR-233, ADR-234), except
`json.decode` into common shapes, which is native (ADR-247).
