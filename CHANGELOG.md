# Changelog

## Unreleased

- **Six harder AI tasks** (`alg_recurrence`, `alg_spreadsheet`, `alg_unified_diff`, `dt_expense_split`, `ext_fulfillment_backorders`, `fix_mini_interpreter`), with 283 hidden tests, aimed at the ceiling where Claude Sonnet solved every Python task at the first attempt. Results and raw data are in `bench/ai/REPORT.md`. Both models solved all six in both languages within two rounds, and Sonnet's Python was still 6 of 6 at the first attempt. Every Glass first-attempt miss was a mechanical rule whose certain fix alone made it pass.
- **`Some(..)`, `Ok(..)` and `Err(..)`** (E0404) now say "`Err` holds one value, not fields: write `Err(_)`", with a certain fix. Before, the error had no fix.
- **`f(width:)`** (E0013) now says "`width:` needs a value: arguments have no shorthand", with the certain fix `width: width`, instead of "expected an expression".
- `bench/ai/tools/standin_prompts.py` writes the first-round prompts for stand-in models that reply outside the harness. `tools/glass_lint.py` loses three false positives.

## 0.2.1

Packaging and continuous integration. The language, the standard library and the compiler's output are unchanged. The design decision is ADR-258.

- **Prebuilt Linux x86-64 builds.** Each release now has `glass-VERSION-x86_64-linux.tar.gz`, holding `bin/glass`, the native runtime in `lib/glass/`, the license, the README and this changelog, plus `SHA256SUMS`. LLVM is linked in, so the build needs only glibc 2.35 or newer and a C compiler for native executables. `tools/release.sh` builds the archive in an Ubuntu 22.04 container from the release tag, then checks it on Debian 12 without LLVM.
- **`glass` finds its runtime in a release layout.** It looks in `../lib/glass/` from its own path before the copy recorded at build time.
- **`GLASS_LLVM_STATIC=1`** links LLVM's IR reader, optimization passes and x86 backend statically, instead of `libLLVM-22.so`.
- **Tests run on GitHub.** A new workflow builds and tests the workspace on every push to main and every pull request, on the free standard runner. It never runs if the repository is made private.

## 0.2.0

This release changes the standard library's server API, so programs that call `http.serve` or `net.listen(port, handler)` need updating: `glass check --fix` rewrites them. The design decision is ADR-252 in [docs/DESIGN.md](docs/DESIGN.md).

### Servers bind first, then serve (ADR-252)

- **New API, replacing `http.serve(port, handler)` and `net.listen(port, handler)`.** This breaks programs that use the old calls:
  - `http.listen(port, host = "127.0.0.1")` binds now and returns a `Server`;
  - `server.port()` is the bound port, the OS's choice for port 0;
  - `server.serve(handler)` answers requests, a task each, until its task is cancelled;
  - `std.net` has the same shape with `net.listen` and `Listener`.
- **Loopback by default.** A server is reachable from other machines only with `host: "0.0.0.0"`.
- **Tests can be their own server's client.** Bind port 0, spawn `serve` in a `scope`, connect to `server.port()`, and leave the scope with `return`. There's no sleeping or polling. While a test holds a bound socket, `glass test` runs its blocking calls on helper threads, so the client and server run at once. Every other test is scheduled exactly as before. Guide chapter 11 has the example.
- *http_json* now binds 127.0.0.1 before starting its clients, and no longer polls a health URL.

### Fixes

- **Native: a cancelled `serve` now cleans up.** Waiting requests get a 500, and handler connections close. Before, it only stopped accepting: waiting requests were never answered.
- **Native: two coroutines could end up sharing one stack.** A scope that cancelled a waiting task and freed it at once raced the stack reaper. A later task could then lose its stack. This showed up as a segfault when a run started a second server.
- **Native: the helper pool could strand a blocking call.** Two calls submitted together could share one waking thread, so a read could wait forever for a write queued behind it. The pool now starts a thread whenever queued calls outnumber idle threads, as the VM's does.

## 0.1.1

This release closes the performance shortfalls 0.1.0 reported, and adds a harder AI-authoring task set. The language and its standard library are unchanged. Design decisions are ADR-253 to ADR-257 in [docs/DESIGN.md](docs/DESIGN.md).

### Performance

- **Strings (ADR-253).** Native code takes short slices of a string (1 to 8 characters) and one-character `contains` checks inline, and `s.split(sep).len()` counts the parts without building them. *tokenizer*: 636 → 450 ms, from 3.85× to 2.73× Rust, inside the 3× stretch target.
- **HTTP (ADR-254).** The `std.http` client lets the server close the connection first, so a client making many requests no longer fills its own ephemeral ports with TIME_WAIT sockets. Server connection threads are reused. *http_json*: 3.07 → 1.43 s, from 3.5× to 1.65× Rust and half of Go's time. The epoll reactor planned in ADR-236 is deferred: the gap was never the threads.
- **Startup memory (ADR-255).** Executables link `libm` only when they call into it, and only test executables carry the test runner and the JSON it reports in. *fib*: 926 → 634 KB of code, peak memory 3.2 → 2.6 MiB.
- **Sorting (ADR-256).** `sorted()` and `sorted_by` sort the items in place, keeping a 32-bit position per item to stay stable. A key that only reads fields (`fn(r) => (r.score, r.id)`) needs no key array. Blocks of 4 MiB or more ask for transparent huge pages. *sort_records*: 2.61 s / 608 MB → 1.13 s / 433 MB (Go: 2.71 s / 394 MB). Huge pages also make *json* and *tokenizer* about 20% faster (*tokenizer* is now 2.2× Rust).
- **The whole suite** ([report](bench/perf/REPORT.md)): 0.69× Go's time (0.81× in 0.1.0) and 0.79× Go's peak memory (0.92×). Every program is within 3× Rust. The one stretch target still missed is *fib* at 3.7× C: Int overflow checks stay on in release builds, by design.

### Fixes

- **Failed asserts in native code (ADR-257).** An assert's parts stay alive until the check. Before, a part whose last other use came before the check, such as `ys` in `assert(ys.contains(5) || xs.contains(9))`, was already freed when a failure showed it, giving garbage values or a crash. `assert(a == b)` now shows the same `left:`/`right:` diff as the VM, including the first differing list index and the differing struct fields.
- **One-line `"""` strings.** `let a = """text"""`, a Python habit, is read as one string and reported once (E0015), with a fix that rewrites it as `"text"`. Before, the lexer skipped to the next line looking for the string's end, so the rest of the file became string and the first error shown was a misleading "unclosed `{`". If any non-ASCII character followed, `glass check` panicked.
- **Fields named with a keyword.** `requires: List[String]` in a struct is reported as a field named with a keyword, like every other keyword. Before, it was taken for a misplaced struct invariant, and `test: Int` ended the struct as if a test item started there.
- A native executable no longer redirects its panic reports to the file named by `GLASS_RT_RECORD_FD`. Only test executables, run by `glass test --native`, honor it.

### Benchmarks

- **Eight hard multi-file AI tasks** ([report](bench/ai/REPORT.md#011-eight-hard-multi-file-tasks)): four extensions and four bug fixes, with starters of 453 to 744 lines over 8 to 12 modules. Each bug report leaves one bug out. With Claude Haiku and Sonnet standing in for the model, as in 0.1.0: both models passed every task in both languages within two rounds, and every Glass attempt that type-checked passed all its hidden tests (82 of 82 across both task sets). Glass passed 7 of 8 tasks at the first attempt with each model. Python passed 7 of 8 with Haiku and 8 of 8 with Sonnet. Every first-attempt miss, in either language, was a mistake a checker finds without running the code. Glass's misses had certain fixes, so `glass check --fix` alone makes them pass. Even these tasks don't show Glass beating Python with these models.
- The task linter run by `bench/ai/run --validate` no longer flags `{{name}}` template text as mistaken interpolation, or a `var self` method that changes a field through a method call (`self.items.remove_at(0)`) as never mutating.
- The raw model replies, feedback and scores behind both AI reports are now committed under `bench/ai/results/`, so the reports' links resolve in a fresh clone.
- Four new differential-corpus programs cover the new native paths: `str_slices`, `str_contains`, `split_count` and `sorts`.

### Repository

- Glass is released under the MIT License, now in [LICENSE](LICENSE). The crate, editor-extension and grammar metadata said `MIT OR Apache-2.0` and now say `MIT`.
