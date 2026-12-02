# Glass

**Glass is a programming language designed to be written by AI models and reviewed by people.**

Most code is now drafted by AI agents working in a loop: write, check, run the tests, read the feedback, edit. Today's languages were designed for human authors, so they reward brevity and rely on the author remembering conventions and seeing the whole codebase. Glass is designed for the agent's loop instead. It's small enough to learn from one document in a model's context, it turns a model's typical mistakes into compile errors, and every error comes with a machine-readable fix. A person still decides what the code is allowed to touch, and can see that at a glance.

Glass compiles to native code through LLVM and aims to be faster than Go. It's for the code agents are most often asked to write: scripts, CLI tools, data processing, API glue, automation and backend services.

📖 **Documentation:** [samskinner01.github.io/glass](https://samskinner01.github.io/glass/), with a [guide](docs/guide/README.md), the [language reference](docs/LANGUAGE.md), the [standard library](docs/STDLIB.md) and [editor setup](docs/EDITORS.md).

```glass
use std.http
use std.json

/// A repository as the API returns it.
pub struct Repo {
    name: String,
    stars: Int,
}

/// Fetches a user's repositories, most-starred first.
pub fn fetch_repos(user: String) -> Result[List[Repo], String] uses net {
    let resp = http.get("https://api.example.com/users/${user}/repos")
        .map_err(fn(e) => "request failed: ${e}")?
    let repos: List[Repo] = json.decode(resp.body)
        .map_err(fn(e) => "unexpected response: ${e}")?
    Ok(repos.sorted_by(fn(r) => -r.stars))
}

test "most-starred first" for a: Int in 0..1000, b: Int in 0..1000 {
    let repos = [Repo { name: "a", stars: a }, Repo { name: "b", stars: b }]
    let sorted = repos.sorted_by(fn(r) => -r.stars)
    assert(sorted[0].stars >= sorted[1].stars)
}
```

## What "designed for AI" means

| An AI model writing code… | …so Glass |
|---|---|
| has never seen the language, and learns it from a spec in its context | fits its whole reference and standard library into about 12,700 tokens (`glass spec`), and borrows the most common syntax from Rust, TypeScript, Python, Go and Swift |
| sees a context window, not the whole codebase | makes every function readable from its own text plus the signatures it calls: full signatures at the top level, no global mutable state, no implicit conversions, overloading, exceptions, null, macros or inheritance |
| makes confident small mistakes: swapped arguments, missed cases, invented names | turns them into compile errors: exhaustive `match`, required named arguments when two parameters share a type, unused results, checked Int overflow, and a recognized diagnostic for habits carried over from other languages |
| improves by iterating on feedback | gives every error a code, a location and, where possible, a fix as JSON; `glass check --fix` applies the fixes it is sure of |
| edits by search and replace | has one formatting, one way to write each thing, and syntax that survives textual edits |
| writes code nobody has reviewed yet | denies effects by default: a function declares what it `uses` (`net`, `fs`, `io`, ...), and a program can only do what the runner grants (`--allow net=api.example.com`), enforced by an OS sandbox |

The design ranks its goals, in this order: first-attempt correctness, actionable feedback, local reasoning, safe execution, runtime performance, learnability, human reviewability, and token efficiency. Verbosity is cheap for a machine author, and ambiguity is expensive. The full reasoning is in [`PROMPT.md`](PROMPT.md), and the [design decisions](docs/DESIGN.md) are recorded as 210 short ADRs.

## How far along it is

**Version 0.2.1: the whole v1 plan is built, and every program in the performance suite is within 3× of Rust. Linux x86-64 builds are on the [releases page](https://github.com/samskinner01/glass/releases/latest), and every push is tested on GitHub.** What changed is in the [changelog](CHANGELOG.md).

All eleven phases of the [implementation plan](PROMPT.md#92-phases-and-acceptance-criteria-dont-start-a-phase-until-the-previous-one-passes) are built and met their acceptance criteria:
- the parser, formatter and type checker, with effects, contracts, property tests and typed holes;
- a bytecode VM for instant `run` and `test`, and an LLVM native backend with compile-time reference counting;
- capabilities and an OS sandbox;
- structured concurrency on an M:N scheduler;
- packages with hash-pinned git dependencies;
- a language server, a VS Code extension and a tree-sitter grammar.

| Measured | Result |
|---|---|
| Speed: 16-program suite against Go, Rust and C ([report](bench/perf/REPORT.md)) | **0.69× Go's time** (geometric mean), slowest program 1.33× Go; 1.06× Rust, 1.09× C |
| Peak memory on the same suite | **0.79× Go's** |
| AI authoring: 47 tasks, Glass against Python ([report](bench/ai/REPORT.md)) | **100%** of first attempts parse, and **100% pass within 5 rounds**, the same as Python. On the six hardest tasks (44–50 hidden tests each, up to 1,635-line starters), every Glass first attempt passes once `glass check --fix` applies the checker's certain fixes; without it, 83% (Sonnet) and 67% (Haiku), against Python's 100% and 83% |
| Correct once it compiles | 94 of 94 Glass attempts that type-checked passed every hidden test |
| `glass check` on 10,800 lines ([report](bench/compile/REPORT.md)) | 64 ms |
| Language server on 10,000 lines | completion 0.85 ms, hover 0.03 ms (95th percentile) |
| Compiler test suite | 634 tests passing, on every push ([CI](.github/workflows/test.yml)) |

**Limits of v0.2.1:**
- **Platforms.** Only Linux on x86-64 has been tested.
- **AI evaluation.** Two Claude models stood in for a general model command. Glass is as learnable as Python for them, on programs of up to about 1,500 lines in 16 modules, but no task set has shown Glass beating Python: even six tasks tuned until blind Python attempts failed were solved by Sonnet in Python at the first attempt. Showing an advantage needs a different model through `--model-cmd`.
- **Performance.** One stretch target is still missed: `fib` is 3.7× C, because Int overflow checks stay on in release builds, by design. Small programs use up to 0.4 MiB more memory than Go.

**Next:**
- run the AI benchmark with a non-Claude model through `--model-cmd`;
- test on macOS and on arm64.

## Getting started

**Download (Linux x86-64).** The [latest release](https://github.com/samskinner01/glass/releases/latest) has an archive with `glass` and its native runtime, with LLVM built in. It needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 or later), and a C compiler (`cc`) to link native executables.

```sh
curl -LO https://github.com/samskinner01/glass/releases/download/v0.2.1/glass-0.2.1-x86_64-linux.tar.gz
tar -xzf glass-0.2.1-x86_64-linux.tar.gz
export PATH="$PWD/glass-0.2.1-x86_64-linux/bin:$PATH"
```

**From source.** You need Rust (developed with 1.97), LLVM 22 with `llvm-config` on your `PATH` (or `LLVM_CONFIG` set), and `cc`:

```sh
cargo install --path crates/glass_cli
```

**Then:**

```sh
glass new hello && cd hello
glass run src/main.gls      # runs on the VM, starts instantly
glass test                  # unit and property tests
glass build --release       # a native executable
```

For completion, hover, live errors and quick fixes, set up [VS Code, VSCodium or Neovim](docs/EDITORS.md). To hand Glass to a model, give it the output of `glass spec`.

## Repository layout

| Path | Contents |
|---|---|
| `crates/` | The toolchain, all in Rust: `glass_syntax` (lexer, parser), `glass_check` (types, effects, diagnostics), `glass_fmt`, `glass_ir`, `glass_lower`, `glass_vm`, `glass_codegen` (LLVM), `glass_runtime` and `glass_rt_native`, `glass_sandbox`, `glass_pkg`, `glass_lsp`, and `glass_cli` (the `glass` command) |
| `docs/` | The guide, language reference, standard library, diagnostics and design decisions |
| `editors/` | The VS Code extension and the tree-sitter grammar |
| `examples/` | Complete example programs, each with tests |
| `bench/` | The AI authoring harness (`ai/`), compile speed (`compile/`) and the performance suite (`perf/`) |
| `grammar/` | EBNF and GBNF grammars, the latter for constrained decoding |
| `spike/` | The Phase 0 memory-model experiment |
| `PROMPT.md` | The design and implementation plan Glass was built from |

**Running the tests:** run them one crate at a time, as in `cargo test -p glass_check`. The whole workspace at once needs a lot of memory.

## License

Glass is released under the [MIT License](LICENSE).
