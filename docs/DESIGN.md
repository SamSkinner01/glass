# Glass Design Decisions

> **Seeded before implementation.** This log records every design decision in Glass as an architecture decision record (ADR). It was seeded from the [design spec](../PROMPT.md), the [language reference](LANGUAGE.md), the [standard library listing](STDLIB.md), the [guide](guide/README.md), and the second cold-read review of those docs (2026-12-01).

Each ADR says what Glass does and why, what it gave up, and the measurable condition that would reopen the question. When the docs and this log disagree, `PROMPT.md` wins, and the docs and this log are fixed together.

## How to read this log

- **Format.** Every ADR has the fields that `PROMPT.md` §11 sets out: Status, Context, Decision, Why, Trade-offs and Revisit if.
- **Status** is `accepted`, `proposed`, or `superseded by ADR-NNN`. An ADR is never deleted or renumbered; a new ADR supersedes it.
- **Objectives** are cited as O1–O8, in the ranked order of `PROMPT.md` §1: O1 first-attempt correctness, O2 actionable feedback, O3 local reasoning, O4 safe execution, O5 runtime performance, O6 learnability, O7 human reviewability, O8 token efficiency.
- **Principles** P1–P10 are the design principles of `PROMPT.md` §2, such as P1 familiar over novel and P5 likely mistakes are compile errors.
- **Section numbers** such as §4.7 refer to `PROMPT.md`. §10.1 is the AI-authoring benchmark and §10.2 the performance suite, which most "Revisit if" conditions are measured against.
- **Numbering.** ADR-001 to ADR-151 were seeded from the spec and docs. ADR-152 to ADR-199 are spare for amendments to the seeded set. Implementation agents append new ADRs from ADR-200 upward.

## Decisions from the second cold-read review

A cold read of the drafted docs on 2026-12-01 found gaps and contradictions. Each decision it produced is recorded here, with the review cited in the ADR's Context.

| Review item | Decision | ADRs |
|---|---|---|
| D1 | Newline continuation: `?` doesn't continue a line; struct-literal braces ignore newlines | [ADR-007](#adr-007-a-line-ending-in--is-complete) |
| D2 | Printing: strings and chars print as themselves, everything else as written | [ADR-029](#adr-029-strings-print-as-themselves-everything-else-as-written) |
| D3 | `Map` and `Set` equality ignores insertion order | [ADR-028](#adr-028-map-and-set-equality-ignores-insertion-order) |
| D4 | Bounded test inputs: `in a..b` excludes `b`, `in a..=b` includes it | [ADR-078](#adr-078-bounded-inputs-use-the-loops-range-syntax) |
| D5 | Named arguments: every same-typed argument, never the receiver | [ADR-042](#adr-042-named-means-every-same-typed-argument-and-never-the-receiver), [ADR-004](#adr-004-documentation-examples-obey-every-rule-and-are-checked) |
| D6 | Map iteration through `entries()` and the `Entry` struct | [ADR-051](#adr-051-iterating-a-map-goes-through-entries) |
| D7 | Walking a string by position | [ADR-023](#adr-023-walking-a-string-by-position) |
| D8 | Tests may use any effect without `uses` | [ADR-080](#adr-080-tests-may-use-any-effect-in-a-deterministic-environment), [ADR-062](#adr-062-effects-are-checked-statically-and-fixed-in-one-pass) |
| D9 | Postfix above prefix in precedence; `&&` and `\|\|` short-circuit | [ADR-053](#adr-053-rusts-operator-precedence-with-postfix-above-prefix) |
| D10 | Several `ensures` clauses; invariants at every return; `var self` may return a value | [ADR-072](#adr-072-requires-and-ensures-contracts), [ADR-073](#adr-073-struct-invariants-are-checked-at-every-return), [ADR-046](#adr-046-var-self-methods-may-return-a-value) |
| D11 | Shadowing with `var`, even over a parameter | [ADR-037](#adr-037-shadowing-including-a-var-over-a-parameter) |
| D12 | Patterns match payload fields by name | [ADR-049](#adr-049-patterns-match-payload-fields-by-name) |
| D13 | Missing syntax in the reference; `"""` string rules | [ADR-018](#adr-018-the-reference-shows-every-syntactic-form), [ADR-014](#adr-014-multi-line-strings-strip-the-closing-lines-indentation) |
| D14 | Scalar parsing, rounding and the JSON number rule | [ADR-122](#adr-122-scalar-parsing-and-formatting-rules), [ADR-123](#adr-123-json-mapping) |
| D15 | JSON encoding, CSV dialect, `Request.path` | [ADR-123](#adr-123-json-mapping), [ADR-124](#adr-124-csv-mapping), [ADR-126](#adr-126-http-client-and-server) |
| D16 | The `clock` effect name; guide edge cases | [ADR-071](#adr-071-the-time-effect-is-called-clock), [ADR-077](#adr-077-property-tests-generate-inputs-from-types) |
| Not adopted | A `Result.all` helper for lists of results | [ADR-119](#adr-119-no-helper-for-collecting-a-list-of-results) |

## Contents

**Foundations** (ADR-001 to ADR-004)

- [ADR-001: Glass targets AI-written application code](#adr-001-glass-targets-ai-written-application-code)
- [ADR-002: The ranked objectives decide every question](#adr-002-the-ranked-objectives-decide-every-question)
- [ADR-003: The reference documents are part of the spec](#adr-003-the-reference-documents-are-part-of-the-spec)
- [ADR-004: Documentation examples obey every rule and are checked](#adr-004-documentation-examples-obey-every-rule-and-are-checked)

**Syntax** (ADR-005 to ADR-018)

- [ADR-005: Braces delimit blocks, and indentation has no meaning](#adr-005-braces-delimit-blocks-and-indentation-has-no-meaning)
- [ADR-006: Newlines end statements, with three continuation rules](#adr-006-newlines-end-statements-with-three-continuation-rules)
- [ADR-007: A line ending in `?` is complete](#adr-007-a-line-ending-in--is-complete)
- [ADR-008: Lists use commas, with trailing commas everywhere](#adr-008-lists-use-commas-with-trailing-commas-everywhere)
- [ADR-009: Line comments and doc comments only](#adr-009-line-comments-and-doc-comments-only)
- [ADR-010: ASCII identifiers and enforced naming case](#adr-010-ascii-identifiers-and-enforced-naming-case)
- [ADR-011: A small keyword set](#adr-011-a-small-keyword-set)
- [ADR-012: Literals for strings, raw strings, characters and numbers](#adr-012-literals-for-strings-raw-strings-characters-and-numbers)
- [ADR-013: Mistaken interpolation is a compile error](#adr-013-mistaken-interpolation-is-a-compile-error)
- [ADR-014: Multi-line strings strip the closing line's indentation](#adr-014-multi-line-strings-strip-the-closing-lines-indentation)
- [ADR-015: Square-bracket generics without call-site type arguments](#adr-015-square-bracket-generics-without-call-site-type-arguments)
- [ADR-016: `.` is the only path separator](#adr-016--is-the-only-path-separator)
- [ADR-017: Collection and struct literals](#adr-017-collection-and-struct-literals)
- [ADR-018: The reference shows every syntactic form](#adr-018-the-reference-shows-every-syntactic-form)

**Types** (ADR-019 to ADR-032)

- [ADR-019: One 64-bit integer type, and overflow panics](#adr-019-one-64-bit-integer-type-and-overflow-panics)
- [ADR-020: Floats follow IEEE 754](#adr-020-floats-follow-ieee-754)
- [ADR-021: No implicit conversions](#adr-021-no-implicit-conversions)
- [ADR-022: Strings are UTF-8, counted in characters, and never indexed with `[]`](#adr-022-strings-are-utf-8-counted-in-characters-and-never-indexed-with-)
- [ADR-023: Walking a string by position](#adr-023-walking-a-string-by-position)
- [ADR-024: The built-in types](#adr-024-the-built-in-types)
- [ADR-025: Structs and enums with named payloads and qualified constructors](#adr-025-structs-and-enums-with-named-payloads-and-qualified-constructors)
- [ADR-026: Recursive types are boxed automatically](#adr-026-recursive-types-are-boxed-automatically)
- [ADR-027: Equality, hashing, printing and JSON are automatic](#adr-027-equality-hashing-printing-and-json-are-automatic)
- [ADR-028: Map and Set equality ignores insertion order](#adr-028-map-and-set-equality-ignores-insertion-order)
- [ADR-029: Strings print as themselves, everything else as written](#adr-029-strings-print-as-themselves-everything-else-as-written)
- [ADR-030: Ordering and generic bounds are compiler-known](#adr-030-ordering-and-generic-bounds-are-compiler-known)
- [ADR-031: Wire names with `as`](#adr-031-wire-names-with-as)
- [ADR-032: Default values are literals](#adr-032-default-values-are-literals)

**Bindings and memory** (ADR-033 to ADR-038)

- [ADR-033: `let`, `var` and literal `const`, with no global variables](#adr-033-let-var-and-literal-const-with-no-global-variables)
- [ADR-034: All data has value semantics](#adr-034-all-data-has-value-semantics)
- [ADR-035: Reference counting, with no ownership and no tracing GC](#adr-035-reference-counting-with-no-ownership-and-no-tracing-gc)
- [ADR-036: Mutation through places](#adr-036-mutation-through-places)
- [ADR-037: Shadowing, including a `var` over a parameter](#adr-037-shadowing-including-a-var-over-a-parameter)
- [ADR-038: Discarding a non-`()` value is an error](#adr-038-discarding-a-non--value-is-an-error)

**Functions** (ADR-039 to ADR-047)

- [ADR-039: Signatures are fully annotated, bodies are inferred](#adr-039-signatures-are-fully-annotated-bodies-are-inferred)
- [ADR-040: One lambda syntax, with local exits and capture by value](#adr-040-one-lambda-syntax-with-local-exits-and-capture-by-value)
- [ADR-041: Same-typed arguments must be named](#adr-041-same-typed-arguments-must-be-named)
- [ADR-042: Named means every same-typed argument, and never the receiver](#adr-042-named-means-every-same-typed-argument-and-never-the-receiver)
- [ADR-043: No overloading, variadics or custom operators](#adr-043-no-overloading-variadics-or-custom-operators)
- [ADR-044: Blocks, `if` and `match` are expressions](#adr-044-blocks-if-and-match-are-expressions)
- [ADR-045: Methods live in `impl` blocks in the type's file](#adr-045-methods-live-in-impl-blocks-in-the-types-file)
- [ADR-046: `var self` methods may return a value](#adr-046-var-self-methods-may-return-a-value)
- [ADR-047: `pub` exports, and `pub` items need doc comments](#adr-047-pub-exports-and-pub-items-need-doc-comments)

**Control flow and operators** (ADR-048 to ADR-055)

- [ADR-048: `match` is exhaustive](#adr-048-match-is-exhaustive)
- [ADR-049: Patterns match payload fields by name](#adr-049-patterns-match-payload-fields-by-name)
- [ADR-050: `for`, `while` and ranges, with no `loop` or labels](#adr-050-for-while-and-ranges-with-no-loop-or-labels)
- [ADR-051: Iterating a Map goes through `entries()`](#adr-051-iterating-a-map-goes-through-entries)
- [ADR-052: No `if let`, `while let` or ternary operator](#adr-052-no-if-let-while-let-or-ternary-operator)
- [ADR-053: Rust's operator precedence, with postfix above prefix](#adr-053-rusts-operator-precedence-with-postfix-above-prefix)
- [ADR-054: Integer arithmetic and bit operations](#adr-054-integer-arithmetic-and-bit-operations)
- [ADR-055: Concatenation, comparisons and compound assignment](#adr-055-concatenation-comparisons-and-compound-assignment)

**Errors** (ADR-056 to ADR-060)

- [ADR-056: Recoverable errors are `Result` values propagated with `?`](#adr-056-recoverable-errors-are-result-values-propagated-with-)
- [ADR-057: Panics are for bugs and can't be caught](#adr-057-panics-are-for-bugs-and-cant-be-caught)
- [ADR-058: `expect` instead of `unwrap`](#adr-058-expect-instead-of-unwrap)
- [ADR-059: Panic reports carry a trace with argument values](#adr-059-panic-reports-carry-a-trace-with-argument-values)
- [ADR-060: `main` takes the arguments and may return a `Result`](#adr-060-main-takes-the-arguments-and-may-return-a-result)

**Effects and capabilities** (ADR-061 to ADR-071)

- [ADR-061: Functions are pure by default, with eight effects](#adr-061-functions-are-pure-by-default-with-eight-effects)
- [ADR-062: Effects are checked statically and fixed in one pass](#adr-062-effects-are-checked-statically-and-fixed-in-one-pass)
- [ADR-063: Effects flow through higher-order functions](#adr-063-effects-flow-through-higher-order-functions)
- [ADR-064: `dbg` debugs pure code without an effect](#adr-064-dbg-debugs-pure-code-without-an-effect)
- [ADR-065: Capabilities are denied by default and granted at run time](#adr-065-capabilities-are-denied-by-default-and-granted-at-run-time)
- [ADR-066: Built binaries carry their grants](#adr-066-built-binaries-carry-their-grants)
- [ADR-067: Two enforcement layers: the runtime and the OS sandbox](#adr-067-two-enforcement-layers-the-runtime-and-the-os-sandbox)
- [ADR-068: `proc` grants are only as narrow as the OS sandbox](#adr-068-proc-grants-are-only-as-narrow-as-the-os-sandbox)
- [ADR-069: Dependencies can act as confused deputies](#adr-069-dependencies-can-act-as-confused-deputies)
- [ADR-070: No FFI in v1](#adr-070-no-ffi-in-v1)
- [ADR-071: The time effect is called `clock`](#adr-071-the-time-effect-is-called-clock)

**Contracts** (ADR-072 to ADR-074)

- [ADR-072: `requires` and `ensures` contracts](#adr-072-requires-and-ensures-contracts)
- [ADR-073: Struct invariants are checked at every return](#adr-073-struct-invariants-are-checked-at-every-return)
- [ADR-074: Contracts are checked by build mode and assign blame](#adr-074-contracts-are-checked-by-build-mode-and-assign-blame)

**Tests and holes** (ADR-075 to ADR-081)

- [ADR-075: Tests live beside the code](#adr-075-tests-live-beside-the-code)
- [ADR-076: One assertion that shows its work](#adr-076-one-assertion-that-shows-its-work)
- [ADR-077: Property tests generate inputs from types](#adr-077-property-tests-generate-inputs-from-types)
- [ADR-078: Bounded inputs use the loop's range syntax](#adr-078-bounded-inputs-use-the-loops-range-syntax)
- [ADR-079: `requires` filters property inputs](#adr-079-requires-filters-property-inputs)
- [ADR-080: Tests may use any effect, in a deterministic environment](#adr-080-tests-may-use-any-effect-in-a-deterministic-environment)
- [ADR-081: Typed holes with `todo()`](#adr-081-typed-holes-with-todo)

**Modules and packages** (ADR-082 to ADR-088)

- [ADR-082: One file is one module, in any order, with no cycles](#adr-082-one-file-is-one-module-in-any-order-with-no-cycles)
- [ADR-083: Explicit imports, with `as` only for clashes](#adr-083-explicit-imports-with-as-only-for-clashes)
- [ADR-084: Git dependencies pinned to full commit hashes, with no registry](#adr-084-git-dependencies-pinned-to-full-commit-hashes-with-no-registry)
- [ADR-085: `glass add` writes the pin and the effects](#adr-085-glass-add-writes-the-pin-and-the-effects)
- [ADR-086: Only `add` and `fetch` use the network](#adr-086-only-add-and-fetch-use-the-network)
- [ADR-087: Each dependency has an effect limit](#adr-087-each-dependency-has-an-effect-limit)
- [ADR-088: One commit per repository, and no code at fetch or build time](#adr-088-one-commit-per-repository-and-no-code-at-fetch-or-build-time)

**Concurrency** (ADR-089 to ADR-096)

- [ADR-089: Structured concurrency with `scope` and `spawn`](#adr-089-structured-concurrency-with-scope-and-spawn)
- [ADR-090: Tasks can't escape their scope](#adr-090-tasks-cant-escape-their-scope)
- [ADR-091: Leaving a scope cancels its tasks, and panics propagate](#adr-091-leaving-a-scope-cancels-its-tasks-and-panics-propagate)
- [ADR-092: No data races, by construction](#adr-092-no-data-races-by-construction)
- [ADR-093: `Atom` is the one shared cell, behind the `state` effect](#adr-093-atom-is-the-one-shared-cell-behind-the-state-effect)
- [ADR-094: Bounded parallelism with `par_map`](#adr-094-bounded-parallelism-with-par_map)
- [ADR-095: Deterministic scheduling under `glass test`](#adr-095-deterministic-scheduling-under-glass-test)
- [ADR-096: An M:N runtime with green threads](#adr-096-an-mn-runtime-with-green-threads)

**Toolchain** (ADR-097 to ADR-102)

- [ADR-097: One static binary, with `--json` on every command](#adr-097-one-static-binary-with---json-on-every-command)
- [ADR-098: The VM runs `run` and `test`, and LLVM builds binaries](#adr-098-the-vm-runs-run-and-test-and-llvm-builds-binaries)
- [ADR-099: One formatting style](#adr-099-one-formatting-style)
- [ADR-100: `glass outline` prints Glass declarations](#adr-100-glass-outline-prints-glass-declarations)
- [ADR-101: The binary embeds its language reference](#adr-101-the-binary-embeds-its-language-reference)
- [ADR-102: The documentation website](#adr-102-the-documentation-website)

**Diagnostics** (ADR-103 to ADR-109)

- [ADR-103: One Diagnostic shape for every problem](#adr-103-one-diagnostic-shape-for-every-problem)
- [ADR-104: Every independent error in one pass, with no cascades](#adr-104-every-independent-error-in-one-pass-with-no-cascades)
- [ADR-105: Diagnostics say what was expected, what was found, and why](#adr-105-diagnostics-say-what-was-expected-what-was-found-and-why)
- [ADR-106: The compiler knows other languages' habits](#adr-106-the-compiler-knows-other-languages-habits)
- [ADR-107: Only mechanically correct fixes are `certain`](#adr-107-only-mechanically-correct-fixes-are-certain)
- [ADR-108: Stable codes, `explain`, 1-based positions and readable output](#adr-108-stable-codes-explain-1-based-positions-and-readable-output)
- [ADR-109: Only four warnings](#adr-109-only-four-warnings)

**Editor support and grammar** (ADR-110 to ADR-113)

- [ADR-110: A full language server in v1](#adr-110-a-full-language-server-in-v1)
- [ADR-111: Incremental checking through signature tables](#adr-111-incremental-checking-through-signature-tables)
- [ADR-112: A VS Code extension and a tree-sitter grammar](#adr-112-a-vs-code-extension-and-a-tree-sitter-grammar)
- [ADR-113: A normative EBNF, a constrained-decoding GBNF, and conformance tests](#adr-113-a-normative-ebnf-a-constrained-decoding-gbnf-and-conformance-tests)

**Standard library** (ADR-114 to ADR-129)

- [ADR-114: A broad standard library and a small prelude](#adr-114-a-broad-standard-library-and-a-small-prelude)
- [ADR-115: `STDLIB.md` is the normative API](#adr-115-stdlibmd-is-the-normative-api)
- [ADR-116: The names a model guesses first, and positions asked for by name](#adr-116-the-names-a-model-guesses-first-and-positions-asked-for-by-name)
- [ADR-117: Transforms return new values, and marked methods mutate](#adr-117-transforms-return-new-values-and-marked-methods-mutate)
- [ADR-118: Fallible operations return module error enums](#adr-118-fallible-operations-return-module-error-enums)
- [ADR-119: No helper for collecting a list of results](#adr-119-no-helper-for-collecting-a-list-of-results)
- [ADR-120: Deterministic order everywhere](#adr-120-deterministic-order-everywhere)
- [ADR-121: Pure chains fuse and run element by element](#adr-121-pure-chains-fuse-and-run-element-by-element)
- [ADR-122: Scalar parsing and formatting rules](#adr-122-scalar-parsing-and-formatting-rules)
- [ADR-123: JSON mapping](#adr-123-json-mapping)
- [ADR-124: CSV mapping](#adr-124-csv-mapping)
- [ADR-125: Command-line parsing from a struct](#adr-125-command-line-parsing-from-a-struct)
- [ADR-126: HTTP client and server](#adr-126-http-client-and-server)
- [ADR-127: TCP connections are handles](#adr-127-tcp-connections-are-handles)
- [ADR-128: Files, processes, environment and standard input](#adr-128-files-processes-environment-and-standard-input)
- [ADR-129: Time, randomness and regular expressions](#adr-129-time-randomness-and-regular-expressions)

**Exclusions** (ADR-130 to ADR-132)

- [ADR-130: No macros, reflection, `eval` or attributes](#adr-130-no-macros-reflection-eval-or-attributes)
- [ADR-131: No classes, inheritance or user-defined traits in v1](#adr-131-no-classes-inheritance-or-user-defined-traits-in-v1)
- [ADR-132: No speed-only features](#adr-132-no-speed-only-features)

**Implementation** (ADR-133 to ADR-140)

- [ADR-133: Rust implementation and crate layout](#adr-133-rust-implementation-and-crate-layout)
- [ADR-134: A hand-written parser that recovers](#adr-134-a-hand-written-parser-that-recovers)
- [ADR-135: Bidirectional type checking scoped to one body](#adr-135-bidirectional-type-checking-scoped-to-one-body)
- [ADR-136: One typed IR with two consumers](#adr-136-one-typed-ir-with-two-consumers)
- [ADR-137: A register-based bytecode VM](#adr-137-a-register-based-bytecode-vm)
- [ADR-138: LLVM is the only native backend](#adr-138-llvm-is-the-only-native-backend)
- [ADR-139: Phases with acceptance gates](#adr-139-phases-with-acceptance-gates)
- [ADR-140: Tests first, snapshots and differential testing](#adr-140-tests-first-snapshots-and-differential-testing)

**Performance model** (ADR-141 to ADR-149)

- [ADR-141: Native code with monomorphized generics](#adr-141-native-code-with-monomorphized-generics)
- [ADR-142: Unboxed, inline data](#adr-142-unboxed-inline-data)
- [ADR-143: Perceus reference counting with in-place reuse](#adr-143-perceus-reference-counting-with-in-place-reuse)
- [ADR-144: Cross-task reference counting without a graph walk](#adr-144-cross-task-reference-counting-without-a-graph-walk)
- [ADR-145: Strings with O(1) `len` and `slice`](#adr-145-strings-with-o1-len-and-slice)
- [ADR-146: `noalias` and static dispatch](#adr-146-noalias-and-static-dispatch)
- [ADR-147: Panics abort in release builds and unwind in tests](#adr-147-panics-abort-in-release-builds-and-unwind-in-tests)
- [ADR-148: Safety checks stay on, and the optimizer removes what it can prove](#adr-148-safety-checks-stay-on-and-the-optimizer-removes-what-it-can-prove)
- [ADR-149: Unique append, hashing once, and no deep recursion](#adr-149-unique-append-hashing-once-and-no-deep-recursion)

**Validation** (ADR-150 to ADR-151)

- [ADR-150: Measure AI authoring against a Python baseline](#adr-150-measure-ai-authoring-against-a-python-baseline)
- [ADR-151: Measure performance against Rust, C and Go](#adr-151-measure-performance-against-rust-c-and-go)

---
## ADR-001: Glass targets AI-written application code

**Status:** accepted

**Context:** A general-purpose language can't serve every domain well, and the workloads it targets drive the stdlib, the runtime and the performance goals.

**Decision:** Glass targets scripts, CLI tools, data processing, API and service glue, automation, backend services and business logic. It compiles to native code and aims to be faster than Go and close to Rust and C. In v1, services reach databases through HTTP APIs or through drivers written in Glass on `std.net`. Operating systems, embedded systems, GPU code and hand-tuned SIMD are not targets.

**Why:** These are the programs agents are most often asked to write (§0). The non-targets need manual control of memory and hardware, which conflicts with O1, O4 and O6.

**Trade-offs:** No `unsafe` or layout control for systems work. No built-in database drivers in v1.

**Revisit if:** more than 20% of the §10.1 tasks requested by users fall outside these workloads.

## ADR-002: The ranked objectives decide every question

**Status:** accepted

**Context:** Many design questions trade one good against another, and an AI author has needs a human author doesn't (§1).

**Decision:** Conflicts are resolved in this order: O1 first-attempt correctness, O2 actionable feedback, O3 local reasoning, O4 safe execution, O5 runtime performance, O6 learnability, O7 human reviewability, O8 token efficiency. Principles P1–P10 (§2) follow from them, and every ADR cites them. No feature goes beyond the spec without an ADR and benchmark evidence. A decision that proves wrong gets a `proposed` ADR with the evidence, and the original stands until it is replaced.

**Why:** A wrong answer costs more than a slow one, and an extra agent iteration costs more than a few explicit tokens: verbosity is cheap for a machine author, ambiguity is expensive.

**Trade-offs:** Brevity and expressiveness lose most ties, so some Glass code is longer than its Python or Rust equivalent.

**Revisit if:** at equal pass rates, the §10.1 benchmark shows Glass using more than 1.5× the total tokens of the Python baseline.

## ADR-003: The reference documents are part of the spec

**Status:** accepted

**Context:** A model has no training data for Glass. It learns the language from `glass spec` alone, and facts stated only in the drafted docs would otherwise have no standing.

**Decision:** `docs/LANGUAGE.md`, `docs/STDLIB.md` and `docs/guide/` are part of the spec. A fact stated only there is binding and is recorded in this log. Where they conflict with `PROMPT.md`, the prompt wins and the docs are fixed. `LANGUAGE.md` stays at or under 4,500 words (about 6,000 tokens) and `STDLIB.md` within about 8,000 tokens, both enforced by tests.

**Why:** O6: the language must be learnable from one document. O1: the model writes what the reference says. A feature that can't be explained within the budget is too complex for v1.

**Trade-offs:** Detail that doesn't fit the budget lives in STDLIB comments or the guide, so the reference stays terse.

**Revisit if:** after two rounds of fixes within the budget, more than 10% of recurring §10.1 failures are still classified "spec unclear".

## ADR-004: Documentation examples obey every rule and are checked

**Status:** accepted

**Context:** Models copy examples. The second cold-read review (2026-12-01) found examples that broke the language's own rules, including `pub` items without `///` docs and a call that named only the second of two `String` arguments (D5).

**Decision:** Every code block tagged `glass` in `docs/` must parse: items stay top-level, loose statements are wrapped in a synthetic function, and a line meant to fail carries `// error`. `glass-outline` blocks parse in declaration-only mode. Examples also follow the checked rules: same-typed arguments named, no discarded values, `uses` declared, `///` on `pub` items, and no reliance on a `?`-ending line continuing. Programs in `examples/` must check, run and pass their tests.

**Why:** P2 and O1: an example that breaks a rule teaches the model to break it, and parsing every block keeps the docs from drifting away from the parser.

**Trade-offs:** Examples are slightly longer.

**Revisit if:** once Phase 2 lands, type-checking the doc blocks would reject more than 5% of them for reasons a reader wouldn't call mistakes.

## ADR-005: Braces delimit blocks, and indentation has no meaning

**Status:** accepted

**Context:** Code passes through JSON strings, markdown, chat UIs and diff tools that mangle whitespace, and agents edit with search and replace.

**Decision:** Blocks are delimited by `{` and `}`. Indentation never changes meaning, and `glass fmt` normalizes it.

**Why:** Reproducing leading whitespace exactly is a common agent edit failure (O1). With braces, a wrong indent is a formatting nit, not a semantic change. Indentation-sensitive grammars aren't context-free, which would rule out constrained decoding (ADR-113). C-family prior (P1).

**Trade-offs:** Closing braces cost tokens (O8), and Python users have to write them.

**Revisit if:** the §10.1 benchmark attributes more than 2% of first-attempt parse failures to unbalanced braces.

## ADR-006: Newlines end statements, with three continuation rules

**Status:** accepted

**Context:** Semicolons are redundant in most code and cost a token per statement (O8).

**Decision:** Inside a block, a newline ends a statement unless (a) the line is inside an unclosed `(`, `[` or struct-literal `{`; (b) it ends with a binary operator, `,`, `=`, `=>` or `->`; or (c) the next non-blank, non-comment line starts with `.`, `else`, or a binary operator other than `-`. Newlines don't matter in item headers (`fn`, `struct`, `enum`, `impl` or `test` up to `{`). A line starting with `-` gets a diagnostic whose certain fix moves the `-` up a line. A stray `;` is accepted, and `glass fmt` removes it.

**Why:** Rules (a)–(c) match Swift, Kotlin and Go code, and (c) accepts the line-leading operators formatters produce (P1). Rejecting a stray `;` would cost an iteration for nothing, since formatted code is canonical (O2).

**Trade-offs:** A line can't start with `-`. The tree-sitter grammar needs an external scanner.

**Revisit if:** more than 2% of first-attempt parse failures in §10.1 involve statement boundaries.

## ADR-007: A line ending in `?` is complete

**Status:** accepted

**Context:** The second cold-read review (D1) found that `LANGUAGE.md` and the guide said a statement continues after a line ending with "an operator". That reads as including the postfix `?`, which ends many lines, and both omitted struct-literal braces from the places where newlines don't matter.

**Decision:** Only a binary operator at the end of a line continues a statement. The postfix `?` and the prefix `-` and `!` don't count. Newlines are insignificant inside `(...)`, `[...]`, parameter lists, struct-literal braces and item headers. Every doc states the rule this way.

**Why:** `let x = f()?` followed by a new statement is the common case, and joining the two would be a silent misparse (O1, P5). Listing struct-literal braces matches how multi-line literals are already written (P1).

**Trade-offs:** None beyond a slightly longer rule.

**Revisit if:** §10.1 shows code that meant a `?`-ending line to continue in more than 1% of tasks.

## ADR-008: Lists use commas, with trailing commas everywhere

**Status:** accepted

**Context:** Separator rules differ by construct across languages, and per-construct tables are easy to get wrong.

**Decision:** One rule: lists use commas and statements use newlines. Lists include parameters, arguments, struct fields, enum variants, match arms, collection literals, `uses a, b`, `requires x, y` and `ensures x, y`. A trailing comma is allowed everywhere, and `glass fmt` adds one to multi-line lists. After a match arm whose body is a block, the comma is optional.

**Why:** P2 and O6: one rule replaces a table. Trailing commas make adding an item a one-line diff that never touches the line above (O7). The optional comma after a block keeps the Rust prior (P1).

**Trade-offs:** Match arms need commas, which some styles omit.

**Revisit if:** comma errors exceed 2% of first-attempt parse failures in §10.1.

## ADR-009: Line comments and doc comments only

**Status:** accepted

**Context:** A block comment opened during an edit can silently disable a large region, and nesting rules differ between languages.

**Decision:** `//` starts a comment and `///` starts a doc comment that attaches to the next item. There are no block comments.

**Why:** `//` is the strongest prior across the C family (P1). Removing block comments removes a silent failure under textual edits (O1).

**Trade-offs:** Commenting out a region means prefixing every line.

**Revisit if:** `/*` appears in more than 2% of §10.1 first attempts.

## ADR-010: ASCII identifiers and enforced naming case

**Status:** accepted

**Context:** Unicode identifiers tokenize into rare multi-token sequences and allow homoglyph attacks a reviewer can't see. Case conventions only help a reader if they're reliable.

**Decision:** Identifiers match `[A-Za-z_][A-Za-z0-9_]*`. String contents may be any Unicode. Naming case is a compile error with an auto-fix: `snake_case` for values, functions and modules, `PascalCase` for types and enum variants, and `SCREAMING_SNAKE_CASE` for constants.

**Why:** O4 and O7: no homoglyphs. O8: common tokens. Enforced case tells both reader and parser what kind of thing a name is without a lookup, and removes a choice (P2).

**Trade-offs:** No non-English identifiers. External names that break the case rules need wire names (ADR-031).

**Revisit if:** naming-case errors exceed 5% of first-attempt check errors in §10.1.

## ADR-011: A small keyword set

**Status:** accepted

**Context:** Every keyword is something to learn and a name the model can't use.

**Decision:** Glass has 28 keywords: `fn let var const if else match for in while break continue return struct enum impl pub use as test requires ensures uses scope spawn self true false`. `result` and `old` are keywords only inside `ensures`. `Self` is a type name inside an `impl`, not a keyword.

**Why:** O6: the keyword set is part of the learnability budget. Each keyword is a common English word or abbreviation that tokenizes as one token (O8).

**Trade-offs:** Constructs other languages give keywords, such as `loop` and `async`, are absent or spelled with existing ones.

**Revisit if:** a later ADR needs a new keyword; it must cite §10.1 evidence.

## ADR-012: Literals for strings, raw strings, characters and numbers

**Status:** accepted

**Context:** Literal syntax should match priors while avoiding known traps: literal braces in JSON and CSS templates, double-escaped regexes, and the ambiguity of `1.max(2)`.

**Decision:** Strings are `"..."` with `${expr}` interpolation and the escapes `\n \t \\ \" \$ \{ \u{...}`. Raw strings `r"..."` have no escapes and no interpolation. Characters are `'a'`, `'\n'`, `'\u{1F600}'`. Numbers are written `1_000_000`, `0xFF`, `0b1010`, `1.5`, `2.0e9`, and a float needs digits on both sides of the point.

**Why:** `${` almost never appears literally, unlike `{`, and it's the JS, Kotlin, Dart and shell prior (P1). Raw strings stop double-escaping bugs in regexes and Windows paths (O1). Single-quoted characters follow Rust, C, Java and Go. Digits on both sides of the point keep `1.max(2)` unambiguous.

**Trade-offs:** `.5` and `5.` aren't valid, and there's no `f"..."` prefix.

**Revisit if:** interpolation or float-literal errors exceed 2% of first-attempt parse failures in §10.1.

## ADR-013: Mistaken interpolation is a compile error

**Status:** accepted

**Context:** `{name}` (Python f-strings, Rust, C#) and `$name` (Kotlin, shell) are the most common interpolation habits. In Glass they would compile and print the literal text: silently wrong output.

**Decision:** In a non-raw string, `{name}`, `{name.field}` and `$name` are compile errors when `name` is a binding in scope. The certain fix rewrites them to `${...}`. A literal brace in that position is written `\{`.

**Why:** P5: a likely mistake becomes a compile error with a one-step fix (O2). Requiring the name to be in scope keeps JSON and CSS templates error-free.

**Trade-offs:** A literal `{x}` in a string, with a binding `x` in scope, needs an escape.

**Revisit if:** in §10.1, the error fires on intended literal text in more than 10% of its occurrences.

## ADR-014: Multi-line strings strip the closing line's indentation

**Status:** accepted

**Context:** `PROMPT.md` said only that `"""` strings strip common leading indentation. The second cold-read review (D13) found the start and end of the text, escaping, and the meaning of "common" unspecified.

**Decision:** A `"""` string interpolates, and `"` needs no escape inside it. Its text starts on the line after the opening `"""`, and nothing may follow the opening on its line. The text ends at the end of the line before the closing `"""`, with no final newline. The closing line's indentation is stripped from every line, and a line indented less is a compile error.

**Why:** Swift's rule (P1). Taking the indentation from the closing delimiter makes the result visible in the source (O1, O7).

**Trade-offs:** A trailing newline is written as an empty last line.

**Revisit if:** more than 1% of §10.1 tasks produce output that differs only by a leading or trailing newline from a `"""` string.

## ADR-015: Square-bracket generics without call-site type arguments

**Status:** accepted

**Context:** `<>` collides with comparison operators and forces turbofish syntax or unbounded lookahead. Explicit type arguments in expressions would also collide with indexing.

**Decision:** Type parameters use square brackets: `List[Int]`, `fn first[T](xs: List[T])`, `struct Pair[A, B]`. Call sites never pass type arguments. Generic calls are inferred from the arguments and the expected type, and when inference has nothing to go on, the compiler asks for an annotation on the binding and offers it as a fix: `let repos: List[Repo] = json.decode(text)?`.

**Why:** The grammar stays context-free and small (ADR-113), with no `name[` ambiguity between generics and indexing. Binding annotations are a familiar prior (P1).

**Trade-offs:** A generic call whose result isn't bound needs a temporary binding to annotate.

**Revisit if:** missing-annotation errors exceed 3% of first-attempt check errors in §10.1.

## ADR-016: `.` is the only path separator

**Status:** accepted

**Context:** Models learning Rust often mix up `::` and `.`.

**Decision:** `.` separates modules, enum variants, static functions and methods: `std.json`, `Shape.Circle`, `Point.origin()`. There is no `::`, and writing it gets a certain fix.

**Why:** With one separator, the rule to get wrong doesn't exist (P2, O1).

**Trade-offs:** The syntax alone can't show whether a path names a module or a value. Naming case (ADR-010) shows it instead.

**Revisit if:** module-versus-value resolution errors exceed 2% of first-attempt check errors in §10.1.

## ADR-017: Collection and struct literals

**Status:** accepted

**Context:** Literal syntax has to be unambiguous next to block expressions, and familiar.

**Decision:** Lists are `[1, 2, 3]`. Maps are `["a": 1]`, and the empty map is `[:]`. Sets are `Set.from([1, 2])` or `Set.new()`. A struct literal `Point { x: 1.0, y: 2.0 }` must give every field without a default, and `Point { x, y }` is shorthand when variables have the fields' names. A struct literal can't appear directly in an `if`, `while`, `for` or `match` head, and the offered fix wraps it in parentheses.

**Why:** `{k: v}` would be ambiguous with blocks, while Swift's dictionary syntax is unambiguous and has a real prior (P1). Shorthand is the Rust and JS prior and mirrors pattern shorthand. The head restriction is Rust's, and keeps `if x == y { ... }` parseable.

**Trade-offs:** JS and Python users have to learn `[k: v]` and `[:]`.

**Revisit if:** map-literal errors exceed 2% of first-attempt parse failures in §10.1.

## ADR-018: The reference shows every syntactic form

**Status:** accepted

**Context:** The second cold-read review (D13) found forms that `PROMPT.md` or the guide defined but `LANGUAGE.md`, the only document a model sees, never showed: a property test with a precondition, a variant wire name, and an import alias.

**Decision:** `LANGUAGE.md` shows every syntactic form at least once, including `test "t" for a: Int, b: Int requires b != 0 { ... }`, `Circle(radius: Float) as "circle"` and `use std.json.{decode as decode_json}`. New syntax enters the reference in the same change that adds it.

**Why:** ADR-003 and O6: the reference is the model's only source. A form it never saw is a form it will invent differently (O1).

**Trade-offs:** Each example uses part of the 4,500-word budget.

**Revisit if:** `LANGUAGE.md` can't hold every form within 4,500 words; then measure whether moving examples to the guide raises §10.1 misuse.

## ADR-019: One 64-bit integer type, and overflow panics

**Status:** accepted

**Context:** Choosing between `i8` and `u64` gains nothing in the target workloads and causes conversion bugs. Silent wraparound produces wrong numbers that still pass tests.

**Decision:** `Int` is a 64-bit signed integer with `Int.MIN` and `Int.MAX`. Overflow panics in every build mode. `wrapping_add`, `wrapping_sub` and `wrapping_mul` wrap on purpose. There are no unsigned or fixed-width integers in v1; binary data uses `Bytes`.

**Why:** P5 and O1: a crash with a location beats a silently wrong number, and the check is one well-predicted branch. Fewer types mean fewer conversions to get wrong (O6).

**Trade-offs:** Numeric code that would use 32-bit values pays in memory bandwidth.

**Revisit if:** the §10.2 suite shows a memory-bandwidth gap of more than 1.5× against Go that 64-bit integers cause.

## ADR-020: Floats follow IEEE 754

**Status:** accepted

**Context:** NaN and `-0.0` make float equality and hashing inconsistent, yet sorting must always be well defined.

**Decision:** `Float` is an IEEE-754 64-bit float, with `Float.INFINITY` and `Float.NAN`. `==` and `<` follow IEEE rules, so NaN equals nothing. `sorted`, `min` and `max` use IEEE total order, with NaN last. Float division by zero gives an infinity. `Float` isn't `Hash`, so floats, and structs containing them, can't be map keys or set members.

**Why:** IEEE semantics are the universal prior (P1). Total order keeps sorting deterministic (P8). Excluding floats from hashing avoids lookups that silently miss (P5); Rust makes the same choice.

**Trade-offs:** A struct with a `Float` field can't key a map; key by an `Int` or `String` instead.

**Revisit if:** "Float isn't Hash" errors exceed 2% of first-attempt check errors in §10.1.

## ADR-021: No implicit conversions

**Status:** accepted

**Context:** Implicit numeric conversion causes silent precision bugs, and implicit truthiness causes logic bugs.

**Decision:** Mixing `Int` and `Float` in one operation is a type error with the fix `x.to_float()`. `x.to_int()` truncates toward zero and panics on NaN or out-of-range values. `"n=" + 5` is a type error that suggests interpolation. Nothing converts to `Bool` implicitly.

**Why:** P4 and P5: every conversion is visible on the line that does it, and a mismatch is a compile error with a fix (O2).

**Trade-offs:** Mixed arithmetic needs explicit calls.

**Revisit if:** mixed-number errors exceed 5% of first-attempt check errors in §10.1.

## ADR-022: Strings are UTF-8, counted in characters, and never indexed with `[]`

**Status:** accepted

**Context:** `s[i]` means a byte, a code point or a grapheme depending on the language, a classic cross-language bug.

**Decision:** `String` is immutable UTF-8 text. `s[i]` is an error. `len` counts characters (Unicode scalar values) and `slice(start:, end:)` takes character positions, both in O(1) time, amortized for non-ASCII text (ADR-145). `s.chars()` gives a `List[Char]` and `s.bytes()` gives `Bytes`.

**Why:** P2 and O1: positions have one meaning, chosen explicitly. O(1) positions keep the character loop a model naturally writes linear (O5).

**Trade-offs:** Grapheme clusters need library code, and byte offsets go through `bytes()`.

**Revisit if:** `s[i]` errors exceed 3% of first-attempt check errors in §10.1 with ADR-023's guidance in the reference.

## ADR-023: Walking a string by position

**Status:** accepted

**Context:** The second cold-read review (D7) found that `LANGUAGE.md` said strings can't be indexed but not what to write instead. The idiom appeared only in `PROMPT.md` and the guide.

**Decision:** The reference's `String` row gives both idioms: loop with `s.slice(start: i, end: i + 1)` while `i < s.len()`, or call `s.chars()` once and index the list.

**Why:** O1 and O6: the reference must answer the question its own rule raises. Both idioms are linear (ADR-145), so neither is a performance trap.

**Trade-offs:** About 20 words of the reference budget.

**Revisit if:** §10.1 shows `s.chars()` called inside a loop, which is quadratic, in more than 5% of string tasks; then recommend only the `slice` form.

## ADR-024: The built-in types

**Status:** accepted

**Context:** The target workloads need a fixed set of collection and sum types, and absence has to be explicit.

**Decision:** The built-in types are `Int`, `Float`, `Bool`, `Char`, `String`, `Bytes`, `()`, tuples `(A, B)` with fields `.0` and `.1`, `List[T]`, `Map[K, V]`, `Set[T]`, `Option[T]`, `Result[T, E]`, function types `fn(A, B) -> R` (which may end with `uses ...`), `Task[T]` and `Atom[T]`. In `Bytes`, `b[i]` is an `Int` from 0 to 255. There is no null: absence is `Option` and failure is `Result`.

**Why:** P4: null is an invisible case at every use. One built-in set keeps the stdlib uniform (O6).

**Trade-offs:** There are no user-defined collection interfaces, so specialized structures are built on these.

**Revisit if:** more than 10% of §10.1 data-structure tasks work around a missing collection such as a deque or sorted map.

## ADR-025: Structs and enums with named payloads and qualified constructors

**Status:** accepted

**Context:** Product and sum types are central to the target workloads, and positional payloads break silently when reordered.

**Decision:** `struct` is a product type and `enum` a tagged union, with Rust's keywords and punctuation. Enum payload fields are always named. Variant constructors are always qualified, `Shape.Circle(radius: 1.0)`, except the prelude's `Some`, `None`, `Ok` and `Err`. Constructors follow the named-argument rule (ADR-041).

**Why:** Rust has the strongest prior for ADT syntax (P1). Named payloads survive reordering and say what each value means (O1). A qualified name shows where it comes from, and grep finds every use (P4, O7).

**Trade-offs:** More tokens than positional payloads (O8).

**Revisit if:** unqualified-variant errors exceed 3% of first-attempt check errors in §10.1.

## ADR-026: Recursive types are boxed automatically

**Status:** accepted

**Context:** Trees are everywhere in the target workloads (JSON, syntax trees, configuration), and Rust's explicit `Box` is a frequent model error.

**Decision:** Recursive types need no annotation: `enum Expr { Num(value: Int), Add(left: Expr, right: Expr) }`. The compiler stores recursive fields behind a reference-counted pointer.

**Why:** Boxing is a representation detail, and P10 gives representation to the compiler. It removes an error class (O1).

**Trade-offs:** The programmer can't choose the layout of recursive data.

**Revisit if:** binary-trees or another recursive-data program in §10.2 runs more than 1.5× slower than Go because of the boxing scheme.

## ADR-027: Equality, hashing, printing and JSON are automatic

**Status:** accepted

**Context:** "Doesn't implement Debug/PartialEq/Serialize" is the most common Rust-style compile error, and `derive` lists are boilerplate a model forgets.

**Decision:** Every struct and enum supports structural `==`, hashing, `Show` and JSON encoding and decoding whenever its fields do. Function values support none of them, and comparing functions is a compile error. There's no `derive` and no custom equality in v1.

**Why:** `assert`, map keys and JSON I/O just work (O1). Elm and Gleam do the same.

**Trade-offs:** No custom equality or hashing; a type that needs it compares a derived key.

**Revisit if:** more than 5% of §10.1 tasks need custom equality.

## ADR-028: Map and Set equality ignores insertion order

**Status:** accepted

**Context:** The second cold-read review (D3) found that the docs said maps and sets iterate in insertion order, but not whether `==` depends on that order.

**Decision:** Two maps are equal when they hold the same entries, and two sets when they hold the same elements, whatever order they were inserted in. Hashing ignores order too, so it stays consistent with `==`. Iteration still follows insertion order.

**Why:** A map is a mapping, not a sequence: an `assert` that compares a computed map to a literal should pass however the map was built (O1). Python's `dict` and `set` behave this way (P1).

**Trade-offs:** Two equal maps can print differently. An order-sensitive comparison compares `m.entries()`.

**Revisit if:** more than 1% of §10.1 tasks fail because a test expected order-sensitive map equality.

## ADR-029: Strings print as themselves, everything else as written

**Status:** accepted

**Context:** The second cold-read review (D2) found `STDLIB.md` promising that `"${e}"` gives "a readable message", which suggested custom error text. The docs also didn't say how a `Char` or a string nested in a value prints.

**Decision:** In `print` and `"${...}"`, a top-level `String` or `Char` prints as itself. Every other value, error enums included, prints the way it would be written in Glass, quoting strings and chars inside it: `FsError.NotFound(path: "a.csv")`, `["x"]`, `['a']`, `Some("hi")`. Floats print in the shortest form that reads back exactly, and `to_fixed` gives fixed decimals.

**Why:** One rule, with no per-type printing code (P2). An error prints as the variant that produced it, which tells the agent exactly which case it hit (O2). Shortest round-trip floats are deterministic (P8).

**Trade-offs:** User-facing error text needs a `match` that builds a message.

**Revisit if:** more than 5% of §10.1 tasks fail on the expected text of an error message.

## ADR-030: Ordering and generic bounds are compiler-known

**Status:** accepted

**Context:** Structural ordering of a struct depends on field declaration order, an invisible dependency. User-defined constraints would need traits, which v1 excludes (ADR-131).

**Decision:** `<` and `sorted()` work only on `Int`, `Float`, `String`, `Char`, `Bool`, and tuples and lists of those. Other types sort by key: `sorted_by(fn(w) => (-w.count, w.word))`. Generic bounds are limited to `Eq`, `Hash`, `Ord`, `Show` and `Json`, written `[K: Hash]`, and users can't define new ones.

**Why:** P4: no ordering at a distance. Key functions are Python's dominant idiom (P1). Five structural bounds cover the stdlib with no trait system to learn (O6).

**Trade-offs:** Sorting structs always needs a key function.

**Revisit if:** "not orderable" errors exceed 3% of first-attempt check errors in §10.1.

## ADR-031: Wire names with `as`

**Status:** accepted

**Context:** Naming case is enforced (ADR-010), so without an escape hatch a typed struct could never decode `{"createdAt": ...}` or a CSV column called `Order ID`.

**Decision:** A struct field or enum variant may declare the name it uses in JSON, CSV headers and command-line flags. On a field, `as` follows the type and comes before any default: `is_admin: Bool as "isAdmin" = false`. On a variant, it follows the payload: `Circle(radius: Float) as "circle"`. `json.encode` and `json.decode` take a `tag:` argument for the enum tag key, which defaults to `"type"`.

**Why:** Keeps the JSON-API workload typed instead of hand-walking `json.Value` (O1). Reusing the `as` keyword avoids attribute syntax (ADR-130, O6).

**Trade-offs:** Wire names only rename. Any other mapping is ordinary code.

**Revisit if:** more than 10% of §10.1 JSON tasks fall back to `json.Value`.

## ADR-032: Default values are literals

**Status:** accepted

**Context:** Defaults cut call-site noise, but an arbitrary default expression could hide effects or depend on context the reader can't see.

**Decision:** Parameters and struct fields may have defaults, and each default is a literal constant, such as `timeout_ms: Int = 5000`, `[]` or `[:]`.

**Why:** The default is visible in the signature and in `outline` (P3), and a literal can't hide an effect (P4, P9).

**Trade-offs:** A computed default needs an `Option` parameter or a constructor function.

**Revisit if:** more than 2% of §10.1 tasks hit the non-literal-default error.


## ADR-033: `let`, `var` and literal `const`, with no global variables

**Status:** accepted

**Context:** Mutable globals are action at a distance, and Rust's `let mut` costs an extra token.

**Decision:** `let` binds immutably and `var` mutably. A top-level `const` has a type and a literal value: `const MAX_RETRIES: Int = 3`. There are no global variables.

**Why:** `var` is one token and the Swift, Kotlin, JS and C# prior (P1, O8). Without globals, a function's behavior depends only on its inputs (P4, O3). Literal constants need no compile-time evaluation (P9).

**Trade-offs:** Shared configuration is passed as arguments, and shared mutable state needs an `Atom` (ADR-093).

**Revisit if:** `let mut` or global-variable errors appear in more than 3% of §10.1 first attempts.

## ADR-034: All data has value semantics

**Status:** accepted

**Context:** Aliasing is the biggest source of non-local mutation bugs. In Python or JS, a function can change its caller's list.

**Decision:** Assignment and argument passing behave like copies, for every type. A function affects its caller only through its return value, and a `var self` method only through its receiver. The one shared, mutable thing is an `Atom` (ADR-093). Copies are cheap: heap data is reference-counted and copy-on-write, so a copy is O(1) until something mutates it.

**Why:** P3 and P4: what a function changes is visible in its signature (O3). Swift's collections are the precedent. The absence of aliasing also helps the optimizer (ADR-146).

**Trade-offs:** No shared mutable object graphs. Graphs are modeled as IDs into a `List` or `Map`.

**Revisit if:** graph-heavy §10.1 tasks take more than 1.5× the iterations of the Python baseline.

## ADR-035: Reference counting, with no ownership and no tracing GC

**Status:** accepted

**Context:** Borrow-checker errors are a frequent failure when models write Rust, while a tracing GC adds pauses and memory overhead.

**Decision:** Memory is automatic, with no ownership, borrowing, lifetimes or garbage collector. Value semantics and the absence of mutable references mean reference cycles can't form, and an `Atom` can't contain an `Atom` or a function value, so it can't close one either. Reference counting therefore reclaims everything. The compiler inserts and optimizes the counting itself (ADR-143).

**Why:** O1 and O6: no lifetime errors to fix. Deterministic freeing with no pauses is part of beating Go (O5).

**Trade-offs:** Allocation-heavy code with many short-lived objects is where a tracing GC can win.

**Revisit if:** allocation-heavy §10.2 programs, such as binary-trees, run more than 1.5× slower than Go after reuse analysis.

## ADR-036: Mutation through places

**Status:** accepted

**Context:** Without in-place updates, the group-by a model naturally writes (`var g = groups.get(k).unwrap_or([])`, `g.push(row)`, `groups[k] = g`) shares `g` with the map, so every `push` copies the list and the loop is O(n²). Swift has exactly this trap.

**Decision:** A place is a `var` binding followed by any chain of `.field` and `[index]`, such as `p.x`, `state.users[i].name` or `groups[k]`. Assignment, compound assignment and `var self` calls work on any place and update it in place, with a uniqueness check at each level and no copy-out. `m[k]` as a place panics when `k` is missing, and `m.update(key:, default:, f)` inserts a default first. Free functions can't take mutable parameters.

**Why:** Places add no syntax; they make the obvious code fast (O5, P10). Swift's `modify` accessors are the precedent.

**Trade-offs:** Writing through a missing key panics, like reading it.

**Revisit if:** the §10.2 CSV group-by is more than 1.5× slower than Go.

## ADR-037: Shadowing, including a `var` over a parameter

**Status:** accepted

**Context:** Rust code shadows constantly (`let line = line.trim()`). The second cold-read review (D11) found the docs allowed shadowing only with `let`, which left no way to change a copy of a lambda parameter, since parameters are immutable.

**Decision:** A new `let` or `var` may shadow an earlier binding with the same name, in the same block or an inner one, and that includes a parameter: `var m = m` gives a mutable copy.

**Why:** A strong Rust habit (P1). With value semantics, shadowing can't hide a mutation (P4). `var m = m` is the obvious spelling and needs no new rule (P2).

**Trade-offs:** A reader has to find the nearest binding of a name.

**Revisit if:** failures from using a shadowed binding by mistake exceed 1% of §10.1 tasks.

## ADR-038: Discarding a non-`()` value is an error

**Status:** accepted

**Context:** Models trained on Python write `xs.sort()` as a statement, and an ignored `Result` hides a failure.

**Decision:** An expression statement whose value isn't `()` is a compile error, with a suggested fix such as `xs = xs.sorted()`. `let _ = expr` discards on purpose. This includes tasks: `let _ = spawn log_event(e)` ignores a task's result, and the scope still waits for it.

**Why:** P5: it catches "called a pure function for its side effect" and ignored errors (O1), and the fix is one step (O2).

**Trade-offs:** Deliberate discards need `let _ =`.

**Revisit if:** more than 10% of these errors in §10.1 are on values the author meant to discard.

## ADR-039: Signatures are fully annotated, bodies are inferred

**Status:** accepted

**Context:** When a body isn't in context, its signature is all the model sees (`glass outline`, hover). Inside a body, everything is visible.

**Decision:** Top-level functions annotate every parameter, the return type (omitted only for `()`), `uses` effects and contracts. Local bindings and lambda parameters are inferred from context. A lambda with no context, such as one bound with `let`, annotates its parameters.

**Why:** P3: explicit at boundaries, inferred inside. The signature is complete for outline and hover (O3), and annotations inside a body would only cost tokens (O8). Since signatures are never inferred, checking stays incremental (ADR-111).

**Trade-offs:** Signatures are longer than in languages with global inference.

**Revisit if:** missing-annotation errors on signatures exceed 5% of first-attempt check errors in §10.1.

## ADR-040: One lambda syntax, with local exits and capture by value

**Status:** accepted

**Context:** `|x| e`, `(x) => e`, `lambda x:` and `{ x -> e }` are all in the model's priors, and each needs a different parse.

**Decision:** The only lambda form is `fn(x) => expr`, where `expr` may be a block. `|x| e` and `(x) => e` get a dedicated diagnostic with a certain fix. `return` and `?` in a lambda leave only the lambda, and `break` and `continue` can't cross it. Lambdas capture variables by value. Named functions are values too.

**Why:** One `fn` keyword for every function is greppable and parses without lookahead (P2). Local early exit is the Rust, Swift and JS prior; Kotlin's non-local return is the outlier (P1). Capture by value follows from ADR-034.

**Trade-offs:** `fn(x) =>` is longer than `|x|`.

**Revisit if:** lambda-syntax diagnostics fire in more than 5% of §10.1 first attempts.

## ADR-041: Same-typed arguments must be named

**Status:** accepted

**Context:** Swapped arguments are among the most common LLM bugs, and they type-check exactly when the swapped parameters share a type.

**Decision:** When a call passes two or more arguments to parameters of the same type, those arguments must be named: `resize(img, width: 640, height: 480)`. A type parameter counts as the same type as every other non-function parameter, so `xs.insert(at: 0, value: x)` needs names. Calls through function values are exempt, and variant constructors follow the rule. Naming is optional elsewhere. The error, E0207, carries a certain fix that inserts the names.

**Why:** P5: the rule covers exactly the swap that types can't catch (O1). Counting `T` as a collision keeps the rule independent of instantiation. Symmetric operations are methods, like `a.max(b)`, so they need no names.

**Trade-offs:** Optional naming elsewhere is a deliberate exception to P2. Both forms are checked, so it adds no new kind of error.

**Revisit if:** the benchmark shows E0207 firing on more than 10% of calls with no swap risk.

## ADR-042: Named means every same-typed argument, and never the receiver

**Status:** accepted

**Context:** The second cold-read review (D5) found the rule's wording, "those arguments must be named", let a reader name only the second argument. The guide did exactly that: `json.decode(text, tag: "kind")`.

**Decision:** When ADR-041 applies, every same-typed argument is named, the first included: `json.decode(text: t, tag: "kind")`. The method receiver never counts, so `a.max(b)` is fine. Every doc states both points, and the examples were fixed.

**Why:** A positional first argument beside a named second one can still be a swap (O1). One reading of the rule (P2).

**Trade-offs:** Slightly longer calls.

**Revisit if:** E0207 on a positional first argument exceeds 5% of first-attempt check errors in §10.1.

## ADR-043: No overloading, variadics or custom operators

**Status:** accepted

**Context:** Overloading makes a call's meaning depend on type-directed lookup across the codebase.

**Decision:** Each function name has exactly one signature. There are no variadic functions (pass a list), no operator overloading and no custom operators.

**Why:** P4: a call resolves by name alone, and `a + b` always means one thing (O3). Static dispatch everywhere also helps the optimizer (ADR-146).

**Trade-offs:** Vector or money types can't use `+`; they use methods.

**Revisit if:** §10.1 shows models calling user methods as operators in more than 5% of tasks that define such types.

## ADR-044: Blocks, `if` and `match` are expressions

**Status:** accepted

**Context:** Statement-oriented languages need a ternary operator and temporaries, and Rust has a trap where a trailing `;` changes a block's value.

**Decision:** A block's value is its last expression, and `if`, `match` and blocks are expressions. An `if` without `else` has type `()`. Conditions take no parentheses, and braces are required. `return`, `break` and `continue` can appear anywhere an expression can, such as in a `match` arm, and `return` is only for early exit.

**Why:** The Rust, Kotlin and Swift prior (P1), and it replaces the ternary (P2). Without semicolons, there's no trailing-`;` trap.

**Trade-offs:** Python and Go authors adjust to implicit returns.

**Revisit if:** "missing return value" errors exceed 3% of §10.1 first attempts.

## ADR-045: Methods live in `impl` blocks in the type's file

**Status:** accepted

**Context:** Methods scattered across files make a type's API impossible to see in one outline.

**Decision:** Methods go in `impl Type { ... }` blocks in the same file as the type. A `self` method reads the receiver. A `var self` method changes it and can only be called on a `var` place. A function without `self` is called on the type, as in `Point.origin()`. Inside an `impl`, `Self` names the type, type parameters included.

**Why:** All of a type's API is in one file, so one `outline` shows it (O3). `Self` is a Rust and Swift habit that costs nothing to accept (P1).

**Trade-offs:** No extension methods on types from other modules.

**Revisit if:** more than 5% of §10.1 extension tasks try to add methods to a type from another file.

## ADR-046: `var self` methods may return a value

**Status:** accepted

**Context:** The second cold-read review (D10) found the docs didn't say whether a `var self` method could return a value, although the stdlib's `pop` does.

**Decision:** A `var self` method may return a value as well as change its receiver. The stdlib's mutating methods return `()`, except `pop`.

**Why:** It matches `pop` and the familiar mutate-and-return pattern (P1). Forbidding it would force two calls and a temporary (O8).

**Trade-offs:** The returned value must still be used or discarded on purpose (ADR-038).

**Revisit if:** discarded `var self` results make up more than 10% of unused-value errors in §10.1.

## ADR-047: `pub` exports, and `pub` items need doc comments

**Status:** accepted

**Context:** A smaller exported surface keeps `outline` short, and undocumented exports leave callers reading bodies.

**Decision:** `pub` exports an item from its module, and everything else is private to the module. Fields of a `pub struct` are public. A `pub` item without a `///` doc comment gets a warning.

**Why:** A smaller outline (O3, O8). Docs appear on hover and in `outline`, where callers read them instead of bodies (O3). Rust's `pub` is the prior (P1).

**Trade-offs:** No per-field visibility. Struct invariants (ADR-073) protect public fields instead.

**Revisit if:** more than 5% of §10.1 multi-file failures come from code depending on a field that should have been private.

## ADR-048: `match` is exhaustive

**Status:** accepted

**Context:** When a model adds an enum variant, it has to find every `match` that needs updating.

**Decision:** A `match` must cover every case. A missing case is an error that lists the missing patterns, with a fix inserting arms with `todo()`. Arms are `pattern => expr`, separated by commas. Patterns are literals, bindings, `_`, tuples, `Some`/`None`/`Ok`/`Err`, variants, `p | q` (both sides bind the same names) and guards (`p if cond`). A `_` arm on an enum defined in the current package triggers a warning. Exhaustiveness uses Maranget's usefulness algorithm.

**Why:** P5 and O2: the compiler points at every site to update. A `_` arm would hide those sites, so it warns on local enums.

**Trade-offs:** Matches on large enums are long.

**Revisit if:** the `_` warning is left unaddressed in more than 20% of §10.1 solutions that trigger it.

## ADR-049: Patterns match payload fields by name

**Status:** accepted

**Context:** The second cold-read review (D12) found the pattern table had no way to ignore a whole payload, didn't say whether positional patterns like `Variant(_)` are allowed, and never showed a variant from another module.

**Decision:** Payload fields are matched by name. `Shape.Circle(radius)` binds the field `radius`, `Shape.Rect(width: w, ..)` binds `width` as `w` and ignores the rest, and `Shape.Circle(..)` matches any payload. Positional patterns such as `Shape.Circle(_)` are an error. A variant from another module is written in full: `Err(http.HttpError.Timeout) => ...`.

**Why:** Named payloads (ADR-025) only stay reorder-safe if patterns use the names too (O1). There's one way to ignore a payload (P2).

**Trade-offs:** The Rust habit `Variant(_)` needs the `..` form instead.

**Revisit if:** positional-pattern errors exceed 3% of first-attempt check errors in §10.1.

## ADR-050: `for`, `while` and ranges, with no `loop` or labels

**Status:** accepted

**Context:** Loop syntax varies widely, and labels and `loop` add forms without adding power.

**Decision:** Loops are `for x in xs`, `for (i, x) in xs.enumerate()` and `while cond`, with `break` and `continue`. Ranges are `0..n`, which excludes `n`, and `0..=n`, which includes it. There's no `loop` keyword (write `while true`) and no labels.

**Why:** The Rust and Python priors (P1), with one way to loop forever (P2).

**Trade-offs:** Leaving nested loops early needs a flag or a helper function.

**Revisit if:** more than 3% of §10.1 tasks work around the missing labeled `break`.

## ADR-051: Iterating a Map goes through `entries()`

**Status:** accepted

**Context:** The second cold-read review (D6) found that `Map.entries()` returned an `Entry` type that was defined nowhere, and the docs didn't say whether `for` can iterate a map directly.

**Decision:** `for` iterates a `List`, a `Set` or a range. A `Map` is iterated through `m.entries()`, which returns `List[Entry[K, V]]`. `struct Entry[K, V] { key: K, value: V }` is in the prelude. `keys()` and `values()` also exist.

**Why:** One iteration protocol keeps `for` simple (P2), and named fields read better than tuple positions (O1). Defining `Entry` closes a gap the §3 example already relied on.

**Trade-offs:** Python's and Rust's `for (k, v) in m` doesn't work, so the diagnostic should suggest `entries()`.

**Revisit if:** map-iteration errors exceed 3% of first-attempt check errors in §10.1.

## ADR-052: No `if let`, `while let` or ternary operator

**Status:** accepted

**Context:** Each is a second way to do what `match`, `?` and the combinators already do.

**Decision:** Glass has no `if let`, `while let` or `c ? a : b`. `match`, `?`, `if` expressions and the `Option` and `Result` combinators cover them. The foreign forms get dedicated diagnostics with fixes.

**Why:** P2: fewer forms for the model to mix up and for reviewers to recognize (O7).

**Trade-offs:** Matching a single case is wordier than `if let`.

**Revisit if:** after one round of reference fixes, the `if let` diagnostic still fires in more than 5% of §10.1 first attempts.

## ADR-053: Rust's operator precedence, with postfix above prefix

**Status:** accepted

**Context:** C puts bitwise operators below comparisons, a known trap (`x & 1 == 0`). The second cold-read review (D9) found the reference lumped prefix and postfix operators into one row, left out field access, calls and indexing, and didn't say whether `&&` and `||` short-circuit.

**Decision:** From highest to lowest: postfix `.f`, `f()`, `[i]` and `?`; prefix `-x` and `!x`; `* / %`; `+ -`; `<< >>`; `&`; `^`; `|`; `..` and `..=`; comparisons; `&&`; `||`; then compound assignment. `&&` and `||` short-circuit.

**Why:** Rust and Python avoid C's trap, and Rust's order is the prior for the rest (P1). With postfix binding tighter, `-x?` is `-(x?)` and `-s.len()` negates the length, as in Rust.

**Trade-offs:** None known.

**Revisit if:** precedence mistakes cause wrong results in more than 1% of §10.1 tasks.

## ADR-054: Integer arithmetic and bit operations

**Status:** accepted

**Context:** Integer division differs across languages (Python floors), and hashes, checksums, random-number generators and binary formats need bit operations.

**Decision:** `Int / Int` truncates toward zero, and `%` takes the sign of the dividend. Integer division by zero panics. `& | ^ << >>` work on `Int`, and `!` flips an `Int`'s bits (`~x` gets a fix). A shift amount outside 0–63 panics, and `>>` is arithmetic.

**Why:** Truncation is the Rust, Go, C and JS majority prior (P1). Bit operations are needed by the workloads and by mandelbrot in §10.2. An out-of-range shift panics rather than misbehaving silently (P5).

**Trade-offs:** Python authors meet different results for negative division.

**Revisit if:** negative-division bugs appear in more than 1% of §10.1 arithmetic tasks.

## ADR-055: Concatenation, comparisons and compound assignment

**Status:** accepted

**Context:** `+` for concatenation is too strong a prior to forbid, mixed-type `+` is a JS and Java trap, and chained comparisons mean different things in Python and C.

**Decision:** `+` concatenates `String + String`, `List + List` and `Bytes + Bytes` only. `a < b < c` is a compile error. `==` is structural and works on any type that supports `Eq`. Compound assignment, `+= -= *= /= %= &= |= ^= <<= >>=`, works on any place. There is no `++` or `--`.

**Why:** Banning mixed `+` removes the coercion trap (P5). Whatever chained comparisons meant, some models would expect the other meaning (O1). Every prior language has `+=`, so leaving it out would only cause errors (P1 over P2). `++` has pre and post forms with different meanings, and Python, Rust and Swift don't have it.

**Trade-offs:** `x++` habits need a fix, which is offered.

**Revisit if:** `++` or chained-comparison errors exceed 2% of first-attempt errors in §10.1.

## ADR-056: Recoverable errors are `Result` values propagated with `?`

**Status:** accepted

**Context:** Exceptions are invisible control flow, and implicit conversion in `?` (Rust's `From`) is action at a distance.

**Decision:** A function that can fail returns `Result[T, E]`. `expr?` unwraps `Ok` or returns the `Err`, and the error type must match the function's exactly. `?` also works on an `Option` in a function that returns an `Option`, and `ok_or` and `ok` convert between the two. Error conversion is explicit with `.map_err(...)`. Error types are usually enums, but any type works, and `String` is fine for scripts and `main`.

**Why:** Every failure path is visible in the signature (P3, O3). Explicit conversion keeps each line's meaning local (P4).

**Trade-offs:** More `map_err` calls than in Rust.

**Revisit if:** `?` error-type mismatches exceed 5% of first-attempt check errors in §10.1.

## ADR-057: Panics are for bugs and can't be caught

**Status:** accepted

**Context:** Catchable panics would become a second, invisible error mechanism, and models would use them as exceptions.

**Decision:** `panic(msg)` signals a bug. Panics come from a failed contract or invariant, integer overflow, integer division by zero, an out-of-range index or missing key (`xs[i]`, `m[k]`; `.get()` returns an `Option` instead), `todo()`, `.expect(msg)` on `None` or `Err`, and explicit `panic`. Glass code can't catch a panic; only the runtime and the test harness see it.

**Why:** Failures a caller should handle stay in `Result` (P2), and a bug stops at its location (P5).

**Trade-offs:** A long-running service can't recover from a panic in Glass code, so it relies on being restarted.

**Revisit if:** more than 5% of §10.1 service tasks need to survive a panic in a request handler.

## ADR-058: `expect` instead of `unwrap`

**Status:** accepted

**Context:** `.unwrap()` hides the assumption that makes it safe.

**Decision:** There is no `unwrap()`. `.expect("why this can't fail")` is the way to force an `Option` or `Result`, and `.unwrap()` gets a dedicated diagnostic that asks for the reason.

**Why:** Each panic site documents its assumption for the reviewer (O7), and the model has to decide whether failure is really impossible (O1).

**Trade-offs:** A few more tokens per forced unwrap.

**Revisit if:** more than half of the `expect` messages in §10.1 solutions are empty or generic.

## ADR-059: Panic reports carry a trace with argument values

**Status:** accepted

**Context:** A panic message on its own usually needs another run to diagnose.

**Decision:** Every panic report has the message, the source location and a stack trace. In dev builds (`run`, `test`), each frame shows its argument values as truncated `Show` output. Release builds show function names and lines only. With `--json`, the report uses the diagnostic schema (ADR-103).

**Why:** Argument values usually make the bug obvious without another iteration (O2).

**Trade-offs:** Keeping argument values costs speed, so release builds drop them.

**Revisit if:** §10.1 agents rerun with added `dbg` calls after more than 30% of panics.

## ADR-060: `main` takes the arguments and may return a `Result`

**Status:** accepted

**Context:** Scripts must be able to tell a bug from an expected failure, and models reach for `sys.argv` or `os.Args`.

**Decision:** `main` is `fn main()` or `fn main(args: List[String])`, where `args` excludes the program name, and it may return `Result[(), E]`. A normal finish exits with status 0. `Err(e)` prints `error: ` followed by `e` to stderr and exits with status 1. A panic prints its report and exits with status 101. Bad user input is an `Err`, not a panic.

**Why:** Arguments as a parameter keep inputs visible (P4). 101 is Rust's convention and separates bugs from expected failures (O7).

**Trade-offs:** v1 has no way to exit with any other status.

**Revisit if:** more than 5% of §10.1 CLI tasks need a specific exit status.

## ADR-061: Functions are pure by default, with eight effects

**Status:** accepted

**Context:** Reviewers, sandboxes and tests all need to know what a function can touch before it runs.

**Decision:** A function without `uses` is pure. A function that performs I/O declares its effects, as in `uses fs, io`. The v1 set is closed: `io` (stdin, stdout, stderr), `fs`, `net`, `env`, `clock`, `random`, `proc` (subprocesses) and `state` (reading or updating an `Atom`).

**Why:** Review: `glass outline` shows which functions can touch the network or disk (O7). Safety: the static effect set over-approximates what the program can do (O4). Testability: pure functions need no mocks. Determinism: `clock` and `random` are visible and controllable (P8).

**Trade-offs:** One `print` deep in pure code changes signatures up the chain, which ADR-062 and ADR-064 ease.

**Revisit if:** effect errors are more than 15% of first-attempt check errors in §10.1 even with `--fix`.

## ADR-062: Effects are checked statically and fixed in one pass

**Status:** accepted

**Context:** An agent that adds one `print` five calls deep would otherwise need five check-fix iterations, the checked-exceptions problem Java is known for.

**Decision:** A body may perform only the effects its signature declares, including through the functions it calls. The error shows the call chain that introduced the effect and offers to add it. The fix is certain, and `--fix` applies it to every caller in the package in one pass. It stops with an error where an effect can't be added: a stored function type or a dependency's `effects` limit. Propagation ends at a test, which needs no `uses` (ADR-080).

**Why:** O2: one step fixes the whole chain. P3: every signature stays complete.

**Trade-offs:** One edit can change many signatures, though review sees all of them (O7).

**Revisit if:** §10.1 tasks average more than one effect-fix iteration.

## ADR-063: Effects flow through higher-order functions

**Status:** accepted

**Context:** Effect variables, as in Koka, cost learnability, while forbidding effectful callbacks would cripple `map`.

**Decision:** Function-typed parameters are implicitly effect-polymorphic: `xs.map(f)` has `f`'s effects. A function type in a return type carries the effects it lists plus those of the function's function-typed parameters, and it must be parenthesized when it lists `uses`: `fn logged(h: fn(Request) -> Response) -> (fn(Request) -> Response uses io)`. Function types stored in data name their effects, as in `on_save: fn(String) -> () uses io`, and a parameter stored in such a field takes the field's effects, which outline and hover show. The internal `spawn` effect never flows into a returned or stored function type.

**Why:** Koka-style polymorphism without its syntax (O6). Wrappers and middleware stay expressible, and every signature tells the truth (P3).

**Trade-offs:** A stored callback commits to a fixed effect set.

**Revisit if:** stored-function effect errors appear in more than 3% of §10.1 tasks.

## ADR-064: `dbg` debugs pure code without an effect

**Status:** accepted

**Context:** Strict effects make print-debugging a pure function painful, because one `print` changes every caller's signature.

**Decision:** `dbg(x)` prints `file:line: expr = value` to stderr and returns `x`. It needs no effect. `glass check` warns on every call, and `--strict`, release builds and dependency builds reject it.

**Why:** Elm's `Debug.log`, Rust's `dbg!` and Haskell's `Debug.Trace` show that a fenced escape hatch is what makes strict effects bearable (O2). The fence keeps it out of shipped code (O4).

**Trade-offs:** In dev builds, pure code can write to stderr.

**Revisit if:** `dbg` is left in more than 5% of final §10.1 solutions.

## ADR-065: Capabilities are denied by default and granted at run time

**Status:** accepted

**Context:** Code that no human has reviewed must not be able to do anything it wasn't granted.

**Decision:** `io`, `clock`, `random` and `state` are granted by default. `fs`, `net`, `env` and `proc` need `--allow`, repeated per grant: `net=HOST[:PORT]`, `net=listen:PORT`, `net=*`, `fs=PATH:read`, `fs=PATH:write` (which includes read), `env=NAME` and `proc=PROGRAM`. `glass check --json` reports the program's static effect set, so an orchestrator can decide before running anything. Using a capability that wasn't granted panics with a message naming the flag to add.

**Why:** P7 and O4. The default grants can't leak data or damage anything. A missing grant is a configuration error, not a condition the program should handle, so it panics with the fix (O2).

**Trade-offs:** Every run of a networked tool needs flags.

**Revisit if:** more than 5% of §10.1 runs fail on a missing grant that the task legitimately needed.

## ADR-066: Built binaries carry their grants

**Status:** accepted

**Context:** A deployed artifact should be auditable without trusting how it's launched.

**Decision:** `glass build --allow ...` bakes the grant set into the binary, which enforces it with no runtime flags.

**Why:** An auditor can say exactly what a binary can reach, for example `api.example.com` and nothing else (O4, O7).

**Trade-offs:** Changing a grant means rebuilding.

**Revisit if:** more than 10% of reported deployments rebuild only to change grants.

## ADR-067: Two enforcement layers: the runtime and the OS sandbox

**Status:** accepted

**Context:** Glass compiles to native code, so a compiler bug could break memory safety in untrusted code, while an OS sandbox alone gives poor errors.

**Decision:** The runtime checks every effectful call against the grants and reports precise errors. The process also locks itself down at startup with the OS sandbox (Landlock and seccomp on Linux, Seatbelt on macOS), configured from the same grants. With no FFI, the runtime is the only path to the OS. Both layers are tested.

**Why:** O4: the OS layer is the backstop. The runtime layer gives actionable errors (O2).

**Trade-offs:** The OS layer is coarse and can't check hostnames.

**Revisit if:** a security review finds a grant, other than a hostname, that the OS layer can't back on a supported platform.

## ADR-068: `proc` grants are only as narrow as the OS sandbox

**Status:** accepted

**Context:** A child process runs outside the runtime's checks.

**Decision:** A program granted with `proc=PROGRAM` is limited only by the OS sandbox, so `--allow proc=curl` plus any network grant lets it reach any host the OS allows. `glass check --json` marks such grants `"unbounded"`, and the docs say so.

**Why:** O4 and O7: the limitation is stated where reviewers look instead of being hidden.

**Trade-offs:** Programs that need subprocesses accept a coarser sandbox.

**Revisit if:** more than 1% of §10.1 runs use `proc` to reach the network.

## ADR-069: Dependencies can act as confused deputies

**Status:** accepted

**Context:** A dependency with `effects = []` can receive functions from its caller and chooses the arguments it passes them.

**Decision:** Effects that come in through functions you pass to a dependency count toward your signature, not the dependency's, and its `effects` limit doesn't cover them. The guide documents this: hand a library `fs.read_text` and it chooses which path to read.

**Why:** Attributing a caller-supplied effect to the callee would need effect variables (O6). Stating the limit keeps reviewers from over-trusting `effects = []` (O7).

**Trade-offs:** A malicious library can misuse a capability you hand it.

**Revisit if:** an audit or incident shows this path being exploited in a real dependency.

## ADR-070: No FFI in v1

**Status:** accepted

**Context:** Foreign code runs outside the capability checks.

**Decision:** v1 has no foreign function interface. The standard library covers the target workloads.

**Why:** FFI is an unbounded hole in the capability model (O4, P7).

**Trade-offs:** No C libraries, native database drivers or system APIs beyond the stdlib.

**Revisit if:** more than 10% of §10.1 or user tasks are blocked by a missing system library.

## ADR-071: The time effect is called `clock`

**Status:** accepted

**Context:** The second cold-read review (D16) found the effect and module names easy to confuse: the time functions live in `std.time`, but the effect they use is `clock`.

**Decision:** The effect is `clock` everywhere: in `uses`, the effect tables, grants and diagnostics. The module stays `std.time`.

**Why:** One name for one thing (P2). `clock` says what the effect observes, and `std.time` matches Python and Go module names (P1).

**Trade-offs:** The effect and its module have different names.

**Revisit if:** `uses time` errors appear in more than 2% of §10.1 tasks that use time.


## ADR-072: `requires` and `ensures` contracts

**Status:** accepted

**Context:** A model's understanding of intent is otherwise invisible until a test fails somewhere else. The second cold-read review (D10) found that every example showed a single `ensures` clause, which left it unclear how to write several.

**Decision:** `requires` lists preconditions over the parameters and `ensures` lists postconditions, each as comma-separated clauses: `ensures result == balance - amount, result >= 0`. Inside `ensures`, `result` is the return value and `old(expr)` is the value of `expr` on entry. Contract expressions must be pure, which the compiler checks. Contracts appear in `outline` and hover.

**Why:** The model writes down its understanding in a form the runtime checks, so a wrong understanding fails immediately and points at the misunderstanding (O1, O2). Callers learn the rules from the signature (P3, O3).

**Trade-offs:** Contracts cost run time in dev and test builds.

**Revisit if:** fewer than 10% of §10.1 solutions use contracts, or contract failures catch no bugs the tests would have missed.

## ADR-073: Struct invariants are checked at every return

**Status:** accepted

**Context:** Without invariants, a `pub struct` with public fields can be built in an invalid state anywhere, and property tests then fail on inputs that can't occur. The second cold-read review (D10) found "at the end of each `var self` method" left early returns unclear.

**Decision:** A struct states invariants with `requires` before its `{`. They're checked when a value is built (a struct literal) or decoded (`json.decode` and `csv.decode` return `Err` for invalid data), after each direct field assignment, and whenever a `var self` method returns, early returns included, but not in the middle of a method. Property tests generate only valid values. A failure blames the code that built or changed the value.

**Why:** Eiffel and Ada's `Type_Invariant` are the precedents, and reusing `requires` adds no keyword (O6). Checking at every exit closes the early-return hole (O1).

**Trade-offs:** Each direct field assignment pays for a check.

**Revisit if:** invariant checks take more than 5% of run time in a §10.2 program that uses them.

## ADR-074: Contracts are checked by build mode and assign blame

**Status:** accepted

**Context:** Preconditions guard against bad input from callers, which often comes from outside data. Postconditions check the function's own logic, which the tests already exercised, and some are expensive: `ensures result.is_sorted()` is O(n).

**Decision:** Dev and test builds check every contract. Release builds check `requires` and invariants and skip `ensures`. `--contracts=all|requires|none` overrides either default. A failed `requires` blames the call site and a failed `ensures` blames the function. The report names the clause and shows the argument values.

**Why:** Release builds keep the cheap checks against outside data (O1, O4) and drop the expensive self-checks (O5). Blame tells the agent which code to fix (O2).

**Trade-offs:** A postcondition bug that tests missed goes unchecked in release.

**Revisit if:** `requires` checks take more than 3% of release run time in §10.2.

## ADR-075: Tests live beside the code

**Status:** accepted

**Context:** When code is in the model's context, its tests should be too.

**Decision:** `test "description" { ... }` is a top-level block allowed in any file. `glass run` and `glass build` exclude tests. `glass test` runs them, and `--filter TEXT` selects them by name. `glass test --json` emits one result object per test, using the diagnostic schema for failures.

**Why:** Locality (O3): the model reads code and tests together. JSON results are tool responses (P6, O2).

**Trade-offs:** Source files grow with their tests.

**Revisit if:** more than 5% of §10.1 tasks have a file with tests too large for the harness's context budget.

## ADR-076: One assertion that shows its work

**Status:** accepted

**Context:** `assert_eq(expected, actual)` makes the author remember which argument is which, and a bare assertion failure says little.

**Decision:** `assert(expr)` is the only assertion. On failure, the compiler-instrumented assertion prints the value of every subexpression (power-assert, like pytest's assertion rewriting), including a structural diff for `==`.

**Why:** One form (P2), with better feedback than `assert_eq` (O2).

**Trade-offs:** The instrumentation is compiler work.

**Revisit if:** after an assertion failure, §10.1 agents need more than one more iteration in over 30% of cases.

## ADR-077: Property tests generate inputs from types

**Status:** accepted

**Context:** Example tests mirror the model's own, possibly wrong, understanding, while properties probe inputs it didn't think of. The second cold-read review (D16) also found the guide listing the edge cases as "0, -1" where the spec says "0, ±1".

**Decision:** `test "name" for x: T, y: U { ... }` generates inputs from the types, structurally for any data type. It runs 100 cases with a deterministic seed. Edge cases come first: 0, ±1, `Int.MIN`, `Int.MAX`, empty collections and unusual Unicode. Then sizes grow: case k uses size k, so unbounded `Int`s are within ±k² and collections and strings have at most k elements. A failure is shrunk to a minimal counterexample and printed with its seed, and `glass test --seed N` replays it.

**Why:** Generating from types means no boilerplate (O8), and seeds keep runs reproducible (P8).

**Trade-offs:** Property tests take longer than example tests.

**Revisit if:** property tests time out in more than 2% of §10.1 tasks.

## ADR-078: Bounded inputs use the loop's range syntax

**Status:** accepted

**Context:** Most arithmetic properties overflow on `Int.MIN` or `Int.MAX`, and the obvious guard, `requires x.abs() < 1000`, itself panics on `Int.MIN`. The second cold-read review (D4) found the docs wrote `in a..b`, with edge cases at "the ends", without saying whether `b` is included or whether `..=` works.

**Decision:** `in a..b` bounds an `Int` or `Float` input and excludes `b`, and `in a..=b` includes it, exactly as in loops. The edge cases become the lowest and highest values in the range, plus 0 if it's inside.

**Why:** Ranges mean the same thing everywhere (P2, O1). A range states the intended domain in one place.

**Trade-offs:** For an exclusive `Float` range, the highest edge case is the largest float below `b`.

**Revisit if:** off-by-one failures at range ends appear in more than 1% of §10.1 property tests.

## ADR-079: `requires` filters property inputs

**Status:** accepted

**Context:** Some properties only hold under a precondition, but heavy filtering can starve a test of cases.

**Decision:** A property test may add `requires cond` after its inputs: `test "t" for a: Int, b: Int requires b != 0 { ... }`. After 1,000 rejected inputs, the test fails with a T-code that says `requires` rejected too much and suggests a range. A panic inside `requires` is a test failure. Struct inputs satisfy their invariants, and those rejections count toward the same budget.

**Why:** It reuses contract syntax (O6). The budget turns a silently weak test into an actionable failure (O2).

**Trade-offs:** A narrow precondition needs a range instead.

**Revisit if:** the rejection failure fires in more than 3% of §10.1 property tests.

## ADR-080: Tests may use any effect, in a deterministic environment

**Status:** accepted

**Context:** Flaky tests send agents chasing ghosts. The second cold-read review (D8) found `PROMPT.md` saying `--fix` effect propagation "stops with an error" at a test, which implied tests need `uses`, while no doc said whether a test block could declare one.

**Decision:** A `test` block needs no `uses` and may use any effect. The environment limits what it can touch: the clock is frozen (and configurable), randomness is seeded with the seed printed on failure, `fs` is rooted in a fresh temporary directory, and `net`, `env` and `proc` are denied unless granted with `glass test --allow`. `--fix` propagation simply ends at a test.

**Why:** No code calls a test, so a `uses` list would inform no caller; the environment, not a signature, is its safety boundary (P7, P8). Every test failure is reproducible.

**Trade-offs:** A test's effects aren't visible in its header.

**Revisit if:** more than 2% of §10.1 test failures come from an effect the reader didn't expect the test to use.

## ADR-081: Typed holes with `todo()`

**Status:** accepted

**Context:** Agents decompose work top-down, and a skeleton should type-check before every body exists.

**Decision:** `todo()` or `todo("note")` is an expression of any type. `glass check` accepts it and warns with the expected type, the bindings in scope with their types, and up to five in-scope functions whose return type matches. Hovering a hole shows the same. Reaching a hole at run time panics with "not implemented".

**Why:** The model writes types, signatures and tests first, then fills holes one at a time with exact context (O2). Agda, Idris and Haskell have worked this way for years.

**Trade-offs:** Holes can ship if warnings are ignored, though `--strict` rejects them.

**Revisit if:** holes remain in more than 2% of final §10.1 solutions.

## ADR-082: One file is one module, in any order, with no cycles

**Status:** accepted

**Context:** The model must be able to find any module from its name and insert code anywhere without reasoning about order.

**Decision:** A file is a module, and its path under `src/` is its name: `src/export/csv.gls` is `export.csv`. Top-level items can appear in any order. Cyclic imports between modules are an error that shows the cycle.

**Why:** Finding a module needs no configuration (O3). Free ordering means an insertion never breaks a file (O1). Acyclic imports keep incremental checking simple (ADR-111).

**Trade-offs:** Mutually dependent modules have to be merged or split differently.

**Revisit if:** cycle errors appear in more than 3% of §10.1 multi-file tasks.

## ADR-083: Explicit imports, with `as` only for clashes

**Status:** accepted

**Context:** Every name in a file should trace back to a line in that same file.

**Decision:** `use std.json` makes the module available, so code calls `json.decode(...)`, and `use std.json.{decode, encode}` imports specific items. There are no wildcard imports. `as` is allowed only to resolve a name clash: `use std.json.{decode as decode_json}`.

**Why:** P4: no name arrives from a distance (O3). Restricting `as` keeps one name per item across a codebase (P2, O7).

**Trade-offs:** Import lists are longer.

**Revisit if:** missing-import errors exceed 5% of first-attempt check errors in §10.1.

## ADR-084: Git dependencies pinned to full commit hashes, with no registry

**Status:** accepted

**Context:** Models hallucinate package names, and attackers register those names ("slopsquatting"). Tags and branches can move.

**Decision:** A package has a `glass.toml` with its name, language version and `[dependencies]`. A dependency is a local `path`, or a `git` URL with `rev` set to a full 40-character commit hash; branches, tags and short hashes are rejected. The key is the import name (`use textkit.wrap`) and must not collide with a top-level module of the package. There is no central registry in v1.

**Why:** Full hashes remove guessing and mutable-tag attacks (O4). Without a registry, there are no names to squat.

**Trade-offs:** No version ranges or automatic upgrades, and discovery happens outside the toolchain.

**Revisit if:** dependency management takes more than 10% of agent iterations in multi-package §10.1 tasks.

## ADR-085: `glass add` writes the pin and the effects

**Status:** accepted

**Context:** A model can't produce a valid commit hash, so without help it would invent one or leave the entry unpinned.

**Decision:** `glass add URL@REF`, where `REF` is a tag, branch or commit, resolves `REF` to its full commit hash, fetches the source, computes the effects the dependency's own code uses, and writes the `[dependencies]` entry with that `effects` list for a human to review.

**Why:** The model never invents a hash (O1), and the human reviews a concrete permission list (O7).

**Trade-offs:** `add` needs the network.

**Revisit if:** hand-written dependency entries fail validation in more than 5% of §10.1 tasks that add a dependency.

## ADR-086: Only `add` and `fetch` use the network

**Status:** accepted

**Context:** Builds must be reproducible and must work offline inside agent sandboxes.

**Decision:** `glass fetch` downloads dependencies into a global cache and writes `glass.lock`, which records a SHA-256 hash of each dependency's source tree and is committed. `check`, `build`, `run` and every other command work offline, and fail with a clear diagnostic if a dependency is missing or its hash doesn't match.

**Why:** Content hashes make builds reproducible (P8) and tampering visible (O4).

**Trade-offs:** A fresh checkout needs one `fetch` before it builds.

**Revisit if:** missing-dependency errors stop more than 2% of §10.1 runs.

## ADR-087: Each dependency has an effect limit

**Status:** accepted

**Context:** A string-formatting library that suddenly opens network connections should fail the build, not run.

**Decision:** `effects` lists what a dependency's own code may do, and it's required for git dependencies. `effects = []` means the dependency's code must be pure. The check is static and runs on every build. Effects that come in through functions you pass to it don't count (ADR-069).

**Why:** It turns the effect system into supply-chain protection (O4, P7) at no run-time cost.

**Trade-offs:** An upgrade that adds an effect needs a reviewed change to `glass.toml`.

**Revisit if:** more than 20% of limit failures on upgrades involve no real change in what the dependency can do.

## ADR-088: One commit per repository, and no code at fetch or build time

**Status:** accepted

**Context:** Diamond dependencies can pull in two commits of one repository, and build scripts run arbitrary code.

**Decision:** Each git URL resolves to exactly one commit per build. If two dependencies need different commits, the build fails and lists both; the root package resolves it by declaring the repository itself, which overrides both. Dependencies can't run code when fetched or built: there are no build scripts and no install hooks.

**Why:** One version per repository keeps builds predictable (P8). With no install-time code, fetching is safe (P9, O4).

**Trade-offs:** Conflicts are resolved by hand.

**Revisit if:** version conflicts block more than 5% of builds with three or more git dependencies.

## ADR-089: Structured concurrency with `scope` and `spawn`

**Status:** accepted

**Context:** async/await "colors" functions, and a missing `await` is a common bug in model-written JS and Python.

**Decision:** `scope { ... }` is an expression. Inside it, `spawn expr` starts a task and returns a `Task[T]`, and `t.join()` waits for it and returns its `T`. A scope waits for every task it started before it finishes. There are no detached tasks and no async/await; task code is ordinary blocking-style code on green threads. The effects of spawned code count toward the enclosing function's `uses`, and spawning itself needs no effect.

**Why:** Because tasks are scoped, a function never leaves work running after it returns, so its signature still tells the whole story (P3, O3). Nothing is colored (O1).

**Trade-offs:** Fire-and-forget background work can't be expressed.

**Revisit if:** more than 5% of §10.1 concurrency tasks need work that outlives the function that started it.

## ADR-090: Tasks can't escape their scope

**Status:** accepted

**Context:** A task handle that left its scope would bring back detached work and break ADR-089's guarantee.

**Decision:** `spawn` must appear lexically inside a `scope` in the same function, possibly inside a lambda passed to a call there. A `Task`, or a function value whose type carries the `spawn` effect, may live in local variables and lists inside the scope. It can't be part of the scope's result, be returned, be stored in a struct field, be assigned to a variable declared outside the scope, or appear in a signature. The checker enforces this with an escape check on types, using `spawn` as an internal effect that only `scope` discharges and that can't be written in `uses`.

**Why:** A type-based check covers every position at once, including `scope { fn() => spawn work() }` (O1).

**Trade-offs:** Helper functions can't return tasks.

**Revisit if:** escape errors appear in more than 5% of §10.1 concurrency tasks.

## ADR-091: Leaving a scope cancels its tasks, and panics propagate

**Status:** accepted

**Context:** Early exits and failures must not leave tasks running.

**Decision:** When `return`, `?`, `break` or a panic leaves a scope early, the scope cancels its unfinished tasks and waits for them to stop. Cancellation is cooperative: a task stops at its next effect call or `join`. Expected failures are values, so a failing task returns `Err`. If a task panics, the scope cancels its siblings and the panic propagates to the parent.

**Why:** Nothing outlives its scope, even on failure (O3), and a bug in one task stops the work (P5).

**Trade-offs:** A pure CPU loop isn't cancelled until it reaches an effect or a `join`.

**Revisit if:** cancellation takes longer than 100 ms in more than 1% of §10.2 parallel runs.

## ADR-092: No data races, by construction

**Status:** accepted

**Context:** Channels, mutexes and shared mutable references bring back aliasing and races.

**Decision:** Spawned code captures values, and values can't be shared mutably (ADR-034). Tasks communicate through arguments, results and `Atom`. Channels, mutexes and shared mutable references are excluded from v1.

**Why:** Data races are impossible without a race checker (O1, O4).

**Trade-offs:** Producer-consumer pipelines use `par_map`, results or an `Atom` instead of channels.

**Revisit if:** a §10.1 or §10.2 workload can't be written within 1.5× of Go's run time or the Python baseline's iterations without channels.

## ADR-093: `Atom` is the one shared cell, behind the `state` effect

**Status:** accepted

**Context:** Backend services need shared counters and caches, which value semantics alone can't express.

**Decision:** `Atom[T]` in `std.sync` is a cell whose copies all refer to the same value. `get` returns a snapshot, `set` replaces the value, and `update(f)` and `update_and_get(f)` apply a pure function atomically. Every operation except `Atom.new` uses the `state` effect, which is granted by default. `T` can't contain an `Atom` or a function value. Each Atom holds a small lock; `update` moves the value out so `f` can change it in place, runs `f` exactly once and stores the result.

**Why:** Clojure's atoms are the precedent. Every other value stays unshared, and the `state` effect keeps hidden state out of pure functions, so purity-based optimizations stay valid (O5). Since `f` is pure, it can't touch another Atom, so it can't deadlock.

**Trade-offs:** Contended updates serialize on one lock.

**Revisit if:** Atom contention makes the §10.2 HTTP handler benchmark more than 1.5× slower than Go.

## ADR-094: Bounded parallelism with `par_map`

**Status:** accepted

**Context:** A crawler that spawns one task per URL would open 10,000 connections at once.

**Decision:** `xs.par_map(f, max_tasks: n)` runs `f` over a list in parallel, with at most `n` tasks at once, and returns the results in order. `max_tasks` defaults to 0, which means one task per CPU core. It needs no `scope`.

**Why:** Bounded parallelism must be the easy path (O1, O4).

**Trade-offs:** Uneven work can leave cores idle.

**Revisit if:** more than 5% of §10.1 concurrency tasks hand-write bounded parallelism with `scope`.

## ADR-095: Deterministic scheduling under `glass test`

**Status:** accepted

**Context:** Flaky concurrent tests send agents chasing ghosts.

**Decision:** `join` results don't depend on timing; only the interleaving of effects, such as the order of `print` output, can vary. `glass test` runs tasks on a deterministic scheduler seeded by the test's seed, so a concurrent test replays exactly with `--seed`. `glass run` uses the parallel scheduler.

**Why:** P8: every failure reproduces.

**Trade-offs:** Tests can't observe real parallel timing.

**Revisit if:** more than 1% of concurrency bugs seen under `glass run` can't be reproduced under any test seed.

## ADR-096: An M:N runtime with green threads

**Status:** accepted

**Context:** Blocking-style task code needs cheap tasks and non-blocking I/O underneath.

**Decision:** A work-stealing scheduler in `glass_runtime` runs tasks on one worker thread per core. I/O goes through epoll or kqueue, so a blocked task never blocks its thread. Native tasks are stackful coroutines on `mmap`ed stacks with guard pages, committed lazily. VM tasks are VM frames on the same scheduler.

**Why:** Tens of thousands of tasks stay cheap (O5) without function coloring (O1).

**Trade-offs:** Stackful coroutines use more memory per task than stackless futures.

**Revisit if:** 10,000 tasks blocked on sleep or I/O need more than 200 MB, the Phase 7 gate.

## ADR-097: One static binary, with `--json` on every command

**Status:** accepted

**Context:** Agents run in sandboxes where installing a toolchain is costly, and they parse tool output.

**Decision:** One static binary, `glass`, holds the compiler, VM, LLVM backend, formatter, package manager, language server and test runner. Its commands are `new`, `check`, `run`, `test`, `build`, `fmt`, `add`, `fetch`, `outline`, `find`, `explain`, `lsp` and `spec`. `check --fix` applies certain fixes and `--strict` turns warnings into errors. Every command accepts `--json`, and each JSON output has a JSON Schema in `schemas/`. `glass new` creates `glass.toml`, `src/main.gls` and a sample test.

**Why:** The binary drops into any agent sandbox (O4). Every output is a tool response with a schema (P6, O2).

**Trade-offs:** The binary is large.

**Revisit if:** agent harnesses fail to parse more than 0.1% of `--json` outputs.

## ADR-098: The VM runs `run` and `test`, and LLVM builds binaries

**Status:** accepted

**Context:** An agent iteration shouldn't wait for native compilation, but shipped code must be fast.

**Decision:** `glass run` and `glass test` run on the bytecode VM, which starts instantly, and `--native` compiles with LLVM first. `glass build` emits a native executable. Dev builds keep dev semantics: every contract is checked and traces show argument values. `--release` uses release semantics and full optimization.

**Why:** O2: no compile wait in the inner loop. O5: native speed where it matters.

**Trade-offs:** Two engines must agree (ADR-140).

**Revisit if:** a typical §10.1 task's tests take more than 10 s on the VM.

## ADR-099: One formatting style

**Status:** accepted

**Context:** Style choices are decisions with no value, and unstable formatting produces noisy diffs.

**Decision:** `glass fmt` produces canonical formatting with no options, at a 100-column width, and is idempotent. It removes `;`, splitting the line, and adds trailing commas to multi-line lists. `glass fmt --check` only reports, for CI.

**Why:** P2 and O7: stable diffs and no style debates.

**Trade-offs:** Teams can't choose their own style.

**Revisit if:** more than 5% of §10.1 diff lines are formatting churn after `glass fmt`.

## ADR-100: `glass outline` prints Glass declarations

**Status:** accepted

**Context:** Reading a large codebase's bodies costs tokens, and a separate API format would be a second language to learn.

**Decision:** `glass outline <path or std.module>` prints `pub` signatures, types, effects, contracts and doc comments without bodies, in Glass's own declaration syntax. `glass outline std --brief` is the signatures-only listing in `STDLIB.md`. `glass find <qualified.name>` gives a definition and every reference.

**Why:** O3 and O8: the API at a fraction of the tokens, with no second format (O6). `find` resolves names, which grep can't.

**Trade-offs:** Outline omits private helpers.

**Revisit if:** §10.1 agents read whole files after an outline in more than 30% of multi-file tasks.

## ADR-101: The binary embeds its language reference

**Status:** accepted

**Context:** A language with no training data needs docs that never drift from the installed toolchain.

**Decision:** `glass spec` prints the embedded `LANGUAGE.md` followed by `STDLIB.md`, for the binary's language version. `glass explain CODE` prints the long explanation of any diagnostic code.

**Why:** Version-matched docs, with the real API in context (O1, O6).

**Trade-offs:** The binary carries its docs.

**Revisit if:** any §10.1 failure traces to a mismatch between the reference and the toolchain.

## ADR-102: The documentation website

**Status:** accepted

**Context:** §11 requires a docs site that fails on broken links. This log needs a place in it, and `design.html` was already used for `PROMPT.md`.

**Decision:** `tools/build_docs.py` builds `site/` with only the Python standard library and exits non-zero on a broken link or anchor. Its Glass highlighter's keyword list stays in sync with the grammar. The Reference section lists the language reference (`reference.html`), the standard library (`stdlib.html`), this log as "Design decisions" (`design.html`) and `PROMPT.md` as "Design spec" (`spec.html`).

**Why:** Nothing to install, and link checking keeps the docs consistent (O1, O7). The log gets the URL that matches its title; the prompt moved because nothing linked to its old URL.

**Trade-offs:** The builder supports only the Markdown subset the docs use.

**Revisit if:** a doc needs Markdown the builder doesn't support.

## ADR-103: One Diagnostic shape for every problem

**Status:** accepted

**Context:** In an agentic loop, the diagnostic is the prompt for the next step. Several formats would each need their own parsing.

**Decision:** Parse errors, type errors, lints, runtime panics and test failures share one `Diagnostic` shape: `code`, `severity`, `message`, `file`, `span`, `snippet`, `notes`, `fixes` (each with a `title`, `certain` and `edits`) and `explain`. Codes start with `E` (error), `W` (warning), `R` (runtime) or `T` (test). One Rust type produces all of them.

**Why:** P6: diagnostics are an API (O2).

**Trade-offs:** Runtime reports carry fields shaped for compile errors.

**Revisit if:** agent harnesses need a field the schema lacks for more than 5% of failures.

## ADR-104: Every independent error in one pass, with no cascades

**Status:** accepted

**Context:** Each unreported error costs another iteration, and each cascade error is noise.

**Decision:** The compiler reports every independent error in one pass and suppresses cascades: an expression whose type is already an error produces no further errors. The parser recovers, synchronizing at `}`, statement-ending newlines and top-level keywords.

**Why:** O2: one iteration fixes every error.

**Trade-offs:** Recovery logic in the parser and checker.

**Revisit if:** §10.1 agents average more than 1.5 check iterations on code with several independent errors.

## ADR-105: Diagnostics say what was expected, what was found, and why

**Status:** accepted

**Context:** "Type mismatch" without context needs a lookup before anyone can act on it.

**Decision:** A type error says what was expected, what was found and why it was expected, such as "expected Int because of the return type declared at line 4". Unknown names, fields and methods get the closest matches by edit distance and a list of what is available, up to 10. When a call is involved, the callee's signature is in `notes`.

**Why:** O2: every fact the diagnostic leaves out costs a tool call or a wrong guess.

**Trade-offs:** Messages are longer.

**Revisit if:** §10.1 agents call `outline` or `find` right after more than 20% of type errors.

## ADR-106: The compiler knows other languages' habits

**Status:** accepted

**Context:** Every habit a model brings from training would otherwise become a confusing parse or name error.

**Decision:** An alias table maps other languages' names to Glass's: `length`, `size` and `count` to `len`; `append` to `push`; `includes` to `contains`; `toUpperCase` to `to_upper`; `sort` to `sorted`; `unwrap` to `expect`; `to_string`, `toString` and `str` to `"${x}"`; `toFixed` to `to_fixed`; `remove` on a `List` to `remove_at` or `filter`; `args()` and `argv` to `main`'s parameter. The parser recovers from `if let`, `|x| e`, `(x) => e`, `Vec<T>`, `List<T>`, `T[]`, `a::b`, `let mut`, `x++`, `c ? a : b`, `null`, `nil`, `~x`, a line starting with `-`, and the `{name}` and `$name` mistakes, each with a dedicated diagnostic and certain fix. These are suggestions, not real aliases.

**Why:** One-step fixes protect the first-attempt parse rate (O1, O2) without adding synonyms (P2).

**Trade-offs:** The table needs upkeep from §10.1 data.

**Revisit if:** a foreign form missing from the table appears in more than 1% of §10.1 first attempts; then add it.

## ADR-107: Only mechanically correct fixes are `certain`

**Status:** accepted

**Context:** Orchestrators apply certain fixes without review.

**Decision:** A fix is marked `certain` only when it is mechanically correct. `--fix` applies only certain fixes, and every other suggestion goes in `notes`. Applying every certain fix makes the program check clean of the errors they address, which Phase 2 tests.

**Why:** O2 without risk to O1.

**Trade-offs:** Some likely fixes stay as notes.

**Revisit if:** any certain fix is found to change behavior wrongly; then downgrade it.

## ADR-108: Stable codes, `explain`, 1-based positions and readable output

**Status:** accepted

**Context:** Agents and docs refer to error codes, and positions must match editors.

**Decision:** Error codes are stable forever and never reused. Each has a `glass explain` entry with a wrong and a right example, and a snapshot test. `docs/DIAGNOSTICS.md` is generated from the registry. Positions are 1-based, and columns count Unicode scalar values. Without `--json`, output is human-readable in Rust's style, with snippet, carets and labels.

**Why:** Stable codes make explanations and statistics reliable (O2). Columns count the same units as `String.len` (P2).

**Trade-offs:** Retired codes leave gaps.

**Revisit if:** editor integrations report position mismatches on non-ASCII text.

## ADR-109: Only four warnings

**Status:** accepted

**Context:** Agents and humans learn to ignore noise.

**Decision:** In v1 the only warnings are typed holes, `dbg` calls, a `_` arm on an enum from the current package, and a `pub` item without a `///` doc. `--strict` turns warnings into errors.

**Why:** Every warning is actionable, so none is ignored (O2, O7).

**Trade-offs:** No style lints.

**Revisit if:** a proposed warning catches a bug class present in more than 2% of §10.1 tasks.

## ADR-110: A full language server in v1

**Status:** accepted

**Context:** Humans write Glass too, and they expect IntelliSense.

**Decision:** `glass lsp` implements the Language Server Protocol over stdio, with live diagnostics (certain fixes become quick fixes, and codes link to `explain`), completion (after `.`, in `use` paths, argument names, missing `match` variants, in-scope names), hover in `outline` format with inferred types and hole details, signature help that marks required names, inlay hints, navigation, rename, formatting, code actions (fill arms, add `uses`, name arguments, add an annotation), a "Run test" code lens on the VM, and semantic tokens with an `effectful` modifier.

**Why:** One server works in VS Code, Neovim, Helix, Zed and Emacs (O7). Rename is always safe because nothing is dynamic.

**Trade-offs:** Phase 6 is large.

**Revisit if:** the Phase 6 integration suite can't meet ADR-111's latency targets with every feature on.

## ADR-111: Incremental checking through signature tables

**Status:** accepted

**Context:** Function bodies depend only on other items' signatures (P3), never on other bodies.

**Decision:** On each edit, the server re-parses the file (recovery keeps partial code usable, including a dangling `foo.`), rebuilds that module's signature table, and re-checks only the edited bodies if the table didn't change, or also the bodies of importing modules if it did. No general incremental-computation framework is used. Targets on a 10,000-line workspace: completion and hover under 50 ms, diagnostics under 200 ms after typing stops, and startup under 1 s.

**Why:** Explicit signatures keep the dependency graph shallow, so simple invalidation is fast (O7).

**Trade-offs:** A signature change re-checks every importer.

**Revisit if:** the latency targets are missed on the 10,000-line workspace.

## ADR-112: A VS Code extension and a tree-sitter grammar

**Status:** accepted

**Context:** Highlighting must be instant, and it must work before the server starts or when it isn't installed.

**Decision:** `editors/vscode/` has a TypeScript LSP client that launches `glass lsp`, a TextMate grammar, `language-configuration.json`, and settings for the `glass` path, format on save and inlay hints, packaged as a `.vsix` for the Marketplace and Open VSX. `editors/tree-sitter-glass/` has a grammar with `highlights.scm`, `locals.scm` and `textobjects.scm` queries and a small external scanner for the newline rule, for Neovim, Helix and Zed.

**Why:** LSP supplies semantics, while TextMate (VS Code doesn't use tree-sitter) and tree-sitter give instant highlighting (O7).

**Trade-offs:** Several grammars to keep in agreement (ADR-113).

**Revisit if:** a language change needs more than one follow-up fix to the TextMate grammar.

## ADR-113: A normative EBNF, a constrained-decoding GBNF, and conformance tests

**Status:** accepted

**Context:** Grammar-constrained decoding makes syntax errors impossible during generation, which matters most for small local models, but it only works if the grammar is context-free and small.

**Decision:** `grammar/glass.ebnf` is the normative grammar, and the parser conforms to it. `grammar/glass.gbnf` is the same grammar in llama.cpp's GBNF format. The tree-sitter grammar must agree with the EBNF: a conformance test parses the corpus with both, and checks that they accept the same files and agree on top-level structure.

**Why:** O1: syntax errors become impossible under constrained decoding. It is one more reason for braces, square-bracket generics and `.` paths (ADR-005, ADR-015, ADR-016).

**Trade-offs:** The newline rule needs special handling in each grammar format.

**Revisit if:** GBNF-constrained generation still produces parse errors in more than 0.5% of §10.1 first attempts.


## ADR-114: A broad standard library and a small prelude

**Status:** accepted

**Context:** Every missing feature becomes a dependency, and dependencies are where hallucination and supply-chain risk live.

**Decision:** Methods on built-in types need no import. The modules are `std.io`, `std.fs`, `std.env`, `std.proc`, `std.json`, `std.csv`, `std.cli`, `std.http`, `std.net`, `std.sync`, `std.time`, `std.random`, `std.regex` and `std.math`. The prelude holds `print`, `eprint`, `panic`, `todo`, `assert`, `dbg`, `Some`, `None`, `Ok`, `Err` and `Entry`. `print` and `eprint` take any `Show` value, add a newline and use `io`. `panic` and `todo` fit any type.

**Why:** The stdlib covers the target workloads (ADR-001), so models rarely need dependencies (O1, O4).

**Trade-offs:** A large stdlib to build, and to keep within the 8,000-token listing.

**Revisit if:** more than 10% of §10.1 tasks need functionality outside the stdlib.

## ADR-115: `STDLIB.md` is the normative API

**Status:** accepted

**Context:** A model writing Glass needs the real API in its context, not a guess.

**Decision:** `docs/STDLIB.md` lists every public item's signature in `glass outline` form, and the implementation follows it. Additions and changes go through an ADR and update the file. Once `glass_std` exists, `glass outline std --brief` generates the file, and a test fails if the checked-in copy differs. Every public stdlib item has a `///` doc with at least one example. The stdlib may use compiler intrinsics that user code can't: `json`, `csv` and `cli` read field names, wire names, defaults and `///` docs through derived `Json` metadata, and `Atom.update` requires a pure argument.

**Why:** O1 and O6: the exact API is in context. The intrinsics are fixed, type-checked support for named functions, not reflection, so P4 and P9 hold.

**Trade-offs:** User code can't write its own metadata-driven encoders.

**Revisit if:** invented stdlib names exceed 3% of first-attempt check errors in §10.1.

## ADR-116: The names a model guesses first, and positions asked for by name

**Status:** accepted

**Context:** An invented API name costs an iteration. Python's `list.remove(x)` removes by value, while other languages remove by index.

**Decision:** Where languages disagree, the stdlib uses the Python or Rust name (`len`, `push`, `pop`, `contains`, `map`, `filter`, `fold`, `split`, `join`, `trim`, `starts_with`, `to_lower`) and puts the others in the alias table (ADR-106). There's no `to_string`; interpolation converts. `List.remove_at(i)` is named for its position argument, and removing by value uses `filter`.

**Why:** O1: the first guess is usually right. On a `List[Int]`, removing by value and by position would silently differ (P5).

**Trade-offs:** Some names differ from JS or Go habits.

**Revisit if:** one alias-table suggestion fires in more than 2% of §10.1 first attempts; then consider renaming.

## ADR-117: Transforms return new values, and marked methods mutate

**Status:** accepted

**Context:** Python's in-place `sort` trains models to call transforms for their side effect.

**Decision:** Collection transforms return new values, and their names say so: `sorted`, `sorted_by`, `reversed`, `filter`, `map`. There's no in-place `sort`. Only the methods marked `var self` in `STDLIB.md` mutate (`push`, `pop`, `insert`, `remove_at`, `update`, `remove`, `clear` and a few more), plus assignment to places, and they need a `var` place. They return `()`, except `pop`.

**Why:** Value semantics (ADR-034) and the unused-value rule (ADR-038) together catch `xs.sorted()` written as a statement (P5).

**Trade-offs:** Sorting a variable is written `xs = xs.sorted()`.

**Revisit if:** `xs.sorted()` statement errors appear in more than 5% of §10.1 tasks.

## ADR-118: Fallible operations return module error enums

**Status:** accepted

**Context:** Callers need to match on failures, and string errors lose the case.

**Decision:** Fallible stdlib operations return `Result` with one error enum per module: `FsError`, `ProcError`, `JsonError`, `CsvError`, `CliError`, `HttpError`, `NetError` and `RegexError`. Lookups that can miss return `Option`: `get`, `first`, `index_of`, `parse_int`, `read_line`. Operations whose failure means a bug panic, and their docs say so: `Int.abs` on `Int.MIN`, `Int.pow` on overflow or a negative exponent, `Float.to_int` on NaN or out of range, `Bytes.from` outside 0–255, and out-of-range `slice` or indexing.

**Why:** Callers can match each case (O1), and every failure path is in the signature (P3).

**Trade-offs:** One more type to learn per module.

**Revisit if:** more than 5% of §10.1 tasks convert a module error to `String` only to inspect its text.

## ADR-119: No helper for collecting a list of results

**Status:** accepted

**Context:** The second cold-read review proposed a `Result.all`-style helper to turn a `List[Result[T, E]]` into a `Result[List[T], E]`.

**Decision:** Not adopted. The idiom is a loop that pushes `r?` onto a `var` list.

**Why:** §12 rule 4: no new API without evidence. The loop is short and obvious and uses only existing rules (P2, O6).

**Trade-offs:** Three lines instead of one call.

**Revisit if:** the loop is wrong or missing in more than 3% of §10.1 tasks that produce a list of results.

## ADR-120: Deterministic order everywhere

**Status:** accepted

**Context:** Output that changes from run to run sends agents chasing ghosts.

**Decision:** `Map` and `Set` are insertion-ordered hash tables, the same design as Python's `dict`, so ordered iteration costs little. Sorting is stable. `group_by` keeps keys in first-seen order, `unique` keeps first occurrences, and `fs.list_dir` and `fs.walk` return sorted names. Floats print in the shortest form that round-trips. `random` is seeded under `glass test`.

**Why:** P8: the same inputs give the same output. Python's `dict` is the prior (P1).

**Trade-offs:** Insertion order costs some memory compared with an unordered table.

**Revisit if:** ordering makes the §10.2 hash-map programs, such as k-nucleotide, more than 1.5× slower than Go.

## ADR-121: Pure chains fuse and run element by element

**Status:** accepted

**Context:** Eager `map(f).filter(g).take(n)` allocates intermediate lists, while lazy iterators bring Rust's forgotten-`.collect()` error.

**Decision:** Collections are eager, with no lazy-iterator concept. When every lambda in a chain is pure, the compiler fuses the chain into one loop. A fusible chain (`map`, `filter`, `flat_map`, `enumerate`, `zip`, `take`, `skip`, `any`, `all`, `find`, `first`, `fold`, `sum`, `len`) is defined to pass each element through every stage before the next, and to stop when a later stage needs no more, in every engine including the VM. `sorted`, `reversed`, `group_by` and `unique` end a segment. The only observable difference from naive eager evaluation is that a panic in an element no stage needed doesn't happen: `[1, 0].map(fn(x) => 100 / x).take(1)` is `[100]`. Chains with effectful lambdas aren't fused.

**Why:** Simple semantics (O6) at hand-written-loop speed (O5). Defining the fused order keeps the VM and native code in agreement (ADR-140).

**Trade-offs:** No infinite sequences.

**Revisit if:** a §10.2 chain-heavy program runs more than 1.2× slower than its hand-written loop.

## ADR-122: Scalar parsing and formatting rules

**Status:** accepted

**Context:** The second cold-read review (D14) found scalar edge cases unspecified: how `to_fixed` rounds, what `parse_int` and `parse_float` accept, and whether `Char.is_digit` includes non-ASCII digits.

**Decision:** `parse_int` accepts an optional leading `+` or `-` and no whitespace, and returns `None` on overflow. `parse_float` follows the same rules and returns `None` when the value is out of range. `Char.is_digit` is ASCII `0`–`9` only. `Float.to_fixed` and `Float.round` round half away from zero.

**Why:** Strict parsing turns bad input into an explicit `None` instead of a surprising number (P5); callers `trim()` first. ASCII digits are what data formats mean by digits (O1). Rounding half away from zero is what people expect when formatting money.

**Trade-offs:** `" 42"` doesn't parse without `trim()`.

**Revisit if:** `parse_int` returns `None` on untrimmed input in more than 3% of §10.1 parsing tasks.

## ADR-123: JSON mapping

**Status:** accepted

**Context:** Typed JSON is the core of the API-glue workload. The second cold-read review (D14, D15) found the number-to-`Int` rule, the encoder's spacing and key order, and inference through `map_err` unspecified.

**Decision:** Keys are field names or wire names. `Option` fields may be missing or `null`, fields with defaults may be missing, and unknown keys are ignored. An enum is an object whose tag key (default `"type"`) holds the variant name. `Map[String, V]` is an object and tuples are arrays. Decoding checks invariants. A number decodes into an `Int` only if it's integral and in range: `8` and `8.0` work, and `8.5` is a `Shape` error. `json.encode` is compact, with struct keys in field order and map keys in insertion order. The target type comes from context, through `map_err` too: `let repos: List[Repo] = json.decode(text).map_err(f)?`.

**Why:** Lenient about optional data, strict about types (O1). Deterministic output (P8). Inference through `map_err` follows from body-local bidirectional checking (ADR-135).

**Trade-offs:** Documents are decoded whole, with no streaming API in v1.

**Revisit if:** more than 10% of §10.1 JSON tasks fall back to `json.Value`.

## ADR-124: CSV mapping

**Status:** accepted

**Context:** CSV is the common input for data processing. The second cold-read review (D15) found the dialect, header matching, whitespace handling and decimals unspecified.

**Decision:** `std.csv` follows RFC 4180. `csv.decode` maps rows to a struct whose fields are `String`, `Int`, `Float`, `Bool` or `Option`s of those. Header names match field names, or their wire names, exactly, and nothing is trimmed. There's no decimal type: store money as `Int` cents, or read a `Float` and format it with `to_fixed`. `csv.parse` returns raw rows, header included. Errors are `CsvError.Syntax` or `CsvError.Field`, with the line and column.

**Why:** RFC 4180 is what spreadsheets export (P1). Exact matching avoids silent mis-mapping (P5). A decimal type would cost learnability for one workload (O6).

**Trade-offs:** A header with stray spaces needs a wire name.

**Revisit if:** more than 5% of §10.1 CSV tasks fail on header matching or money rounding.

## ADR-125: Command-line parsing from a struct

**Status:** accepted

**Context:** Hand-written argument parsing is long and error-prone, and a struct already describes the options.

**Decision:** `cli.parse(args)` fills a struct inferred from context. Fields become kebab-case flags (`skip_blank` is `--skip-blank`). `Bool` fields are switches, and fields with defaults or `Option` types are optional. A `List[String]` field named `rest` collects positional arguments. `--help` prints help built from the `///` docs and exits with status 0, which is why `cli.parse` uses `io`. Failures are `CliError` values.

**Why:** One declaration gives parsing, validation and help (O1, O8), reusing wire names and invariants.

**Trade-offs:** Options that don't fit a flat struct need manual parsing of `args`.

**Revisit if:** more than 10% of §10.1 CLI tasks parse `args` by hand.

## ADR-126: HTTP client and server

**Status:** accepted

**Context:** API glue and backend services need HTTP. The second cold-read review (D15) found it unspecified whether `Request.path` includes the query string.

**Decision:** `http.get`, `http.post` and `http.send` return `Ok` for a response with any status, and callers check `status`. Header names are lowercase, and timeouts default to 30,000 ms. `http.serve(port:, handler:)` runs an HTTP/1.1 server with each request in its own task, until the process stops. `Request.path` excludes the query string, which arrives parsed in `Request.query`. `Request` and `Response` are plain structs with defaults, so a handler is a pure function that can be tested without a network.

**Why:** A status code is data, not an error (O1). Pure handlers keep effects at the edge (P3).

**Trade-offs:** The server speaks HTTP/1.1, and bodies are whole `String`s.

**Revisit if:** §10.2 JSON handler throughput is more than 1.5× slower than Go.

## ADR-127: TCP connections are handles

**Status:** accepted

**Context:** A socket can't be copied the way a value can.

**Decision:** `std.net` provides TCP clients (`connect`) and servers (`listen`, with a task per connection). A `Conn` is a handle: copies refer to the same socket, which closes when the last copy is dropped or on `close()`. A `read` that returns empty `Bytes` means the peer closed. Failures are `NetError` values.

**Why:** Database and protocol drivers can be written in Glass (ADR-001). Closing on the last drop needs no `defer` (O1).

**Trade-offs:** Besides `Atom`, `Conn` is the only value whose copies share state. Every operation on it uses `net`, so the sharing is visible in signatures.

**Revisit if:** bugs from sharing a `Conn` between tasks appear in more than 2% of §10.1 TCP tasks.

## ADR-128: Files, processes, environment and standard input

**Status:** accepted

**Context:** The file-processing and automation workloads need small, predictable file and process APIs.

**Decision:** Paths are `String`s. `fs.write_text` creates or replaces, `fs.make_dir` creates parents, `fs.remove` removes a file or an empty directory, and `fs.list_dir` and `fs.walk` return sorted names. Failures are `FsError` values carrying the path. `proc.run(program, args:)` returns `Output { status, stdout, stderr }`, and a non-zero exit status isn't an error. `env.get` returns an `Option`. `io.read_line` returns `None` at the end of input and drops the newline, and `io.read_all` reads everything.

**Why:** Errors carry the path, which is what the agent needs to act (O2). A non-zero exit is data, like an HTTP status (P2).

**Trade-offs:** No path type; joining paths is interpolation, as in `"${dir}/${name}"`.

**Revisit if:** path-joining bugs appear in more than 3% of §10.1 file tasks.

## ADR-129: Time, randomness and regular expressions

**Status:** accepted

**Context:** These modules carry determinism and performance hazards: wall-clock time, unseeded randomness and backtracking regexes.

**Decision:** `std.time` has `now()` (an `Instant`), `unix_ms()`, `sleep(ms:)`, which pauses only the current task, and UTC ISO-8601 formatting and parsing of unix milliseconds. `std.random` has `int(min:, max:)` with both ends included, `float()` from 0.0 up to but not including 1.0, `choice` and `shuffled`, all seeded under `glass test`. `std.regex` uses RE2 syntax, which runs in linear time and has no backreferences; positions are character positions, `captures` gives `""` for an unmatched group, and `$1` in `replace_all` means group 1. `std.math` has `PI` and `E`, and other math is methods on numbers.

**Why:** P8: `clock` and `random` are effects the test environment controls. RE2 rules out catastrophic backtracking (O4, O5).

**Trade-offs:** No backreferences, and no time zones beyond UTC.

**Revisit if:** more than 5% of §10.1 tasks need a regex feature RE2 lacks.

## ADR-130: No macros, reflection, `eval` or attributes

**Status:** accepted

**Context:** Each of these makes the code the model reads differ from the code that runs.

**Decision:** Glass has no macros, no metaprogramming and no compile-time code execution beyond literal constants. It has no reflection or `eval`, and no attribute or annotation syntax such as `#[...]` or `@...`. `glass check` never executes user code.

**Why:** P9: an orchestrator can type-check untrusted code without sandboxing the compiler. P4: no meaning at a distance. Attributes would be an unbounded metadata sub-language (O6); wire names reuse `as` instead.

**Trade-offs:** Boilerplate that macros would remove stays. Automatic traits (ADR-027) and stdlib intrinsics (ADR-115) cover the common cases.

**Revisit if:** §10.1 shows one boilerplate pattern in more than 10% of tasks that no stdlib or language change can remove.

## ADR-131: No classes, inheritance or user-defined traits in v1

**Status:** accepted

**Context:** Behavior spread across a class hierarchy is rarely all in context, and resolving which trait implementation applies needs global knowledge.

**Decision:** v1 has no classes, no inheritance and no user-defined interfaces or traits. Closed sets of cases use enums, and open sets use function values.

**Why:** P4 and O3: every call target is known locally. Static dispatch everywhere also helps performance (ADR-146).

**Trade-offs:** No user-defined generic abstractions beyond the five built-in bounds.

**Revisit if:** more than 10% of §10.1 extension tasks fail for lack of user-defined interfaces.

## ADR-132: No speed-only features

**Status:** accepted

**Context:** `unsafe`, manual memory, lifetimes, inline hints and fixed-width integer zoos are a large part of what makes Rust and C++ hard for models to write correctly.

**Decision:** Glass has no feature that exists only for speed: no `unsafe`, raw pointers, manual memory management, lifetimes, inline or optimization hints, or fixed-width integers beyond `Int` and `Bytes`. A speed-only feature can be added only through an ADR that shows a benchmark gap the compiler can't close.

**Why:** P10: performance comes from the compiler (ADR-141 to ADR-149), and Glass's restrictions (no aliasing, static dispatch, no exceptions, no reflection) help the optimizer. Learnability is protected (O6).

**Trade-offs:** Hand-tuning isn't possible.

**Revisit if:** a §10.2 required target is missed and the miss is classified as (c), the language blocking the optimization.

## ADR-133: Rust implementation and crate layout

**Status:** accepted

**Context:** One binary must hold the compiler, VM, LLVM backend, language server and runtime, and the runtime enforces the sandbox.

**Decision:** The implementation is stable Rust, in a cargo workspace: `glass_syntax`, `glass_diag`, `glass_check`, `glass_ir`, `glass_opt`, `glass_vm`, `glass_lsp`, `glass_pkg`, `glass_codegen` (behind the `llvm` feature), `glass_runtime` (with mimalloc), `glass_std` (written in Glass), `glass_fmt` and `glass_cli`. Contributors can build the front end and VM without LLVM, and distributed binaries enable it.

**Why:** One static binary (ADR-097). Mature LLVM bindings (`inkwell`). A memory-safe runtime matters because it enforces the sandbox (O4). ADTs and exhaustive `match` suit compiler work, and `serde_json` and `insta` fit diagnostics and snapshot tests.

**Trade-offs:** Slower iteration than TypeScript, and LLVM is a heavy build dependency.

**Revisit if:** `cargo test` without the `llvm` feature takes more than 10 minutes on CI.

## ADR-134: A hand-written parser that recovers

**Status:** accepted

**Context:** Parser generators give poor diagnostics and poor recovery, and recovery is what lets the toolchain report every error in one pass and handle files in the middle of an edit.

**Decision:** `glass_syntax` is a hand-written recursive-descent parser with Pratt parsing for expressions. It keeps comments as trivia, synchronizes at `}`, statement-ending newlines and top-level keywords, and recognizes the foreign forms of ADR-106. A file with three independent syntax errors reports all three.

**Why:** O2: complete, precise parse diagnostics. Keeping comments as trivia lets the formatter preserve them.

**Trade-offs:** More code than a generated parser. Conformance with the EBNF is tested instead (ADR-113).

**Revisit if:** the parser and the EBNF disagree on any corpus file.

## ADR-135: Bidirectional type checking scoped to one body

**Status:** accepted

**Context:** Global Hindley-Milner inference reports errors far from their cause.

**Decision:** Type checking is bidirectional, with unification variables scoped to a single function body. Signatures are never inferred. Exhaustiveness checking uses Maranget's usefulness algorithm.

**Why:** Inference stays local, so errors are local: "expected X here because Y" (O2, O3). Bodies depend only on signatures, which makes checking incremental (ADR-111).

**Trade-offs:** Some code needs an annotation that global inference would avoid.

**Revisit if:** missing-annotation errors exceed 3% of first-attempt check errors in §10.1.

## ADR-136: One typed IR with two consumers

**Status:** accepted

**Context:** Two execution engines must agree on semantics, and codegen needs an IR designed for it from day one.

**Decision:** The checker lowers code to `glass_ir`, a monomorphized mid-level IR with concrete types, explicit control flow and explicit reference-count operations. The bytecode VM and the LLVM backend both consume it, and `glass_opt` (Perceus, lambda specialization, chain fusion, inlining) transforms it.

**Why:** One lowering means one place for semantic bugs, and the VM can serve as an oracle for the backend (ADR-140, O1).

**Trade-offs:** The VM interprets a lower-level IR than a tree-walker would.

**Revisit if:** sharing one IR blocks a VM or backend optimization worth more than 20% on §10.2.

## ADR-137: A register-based bytecode VM

**Status:** accepted

**Context:** The inner loop needs instant starts, and correct semantics are needed long before codegen exists.

**Decision:** `glass_vm` is register-based, as in Lua 5, with type-specialized instructions such as `add_int` (with an overflow check) and `add_float`, and no runtime type tags or dynamic dispatch. Glass calls don't recurse on the Rust stack, so a task can be suspended at any effect call. The VM is the reference engine from Phase 4 on, the default engine for `run`, `test` and code lenses, and the engine in builds without `llvm`.

**Why:** A register VM executes fewer instructions per operation than a stack VM, and simple instructions keep it trustworthy as an oracle (O1, O2).

**Trade-offs:** It's much slower than native code; it only has to be fast enough that a typical benchmark task's tests finish in seconds.

**Revisit if:** §10.1 task tests take more than 10 s on the VM.

## ADR-138: LLVM is the only native backend

**Status:** accepted

**Context:** A second native backend would be a third engine to keep in agreement.

**Decision:** `glass build` emits an object file through LLVM and links it with the system linker or a bundled `lld`. `run --native` and `test --native` compile the same way and run the result in a child process that locks itself down before user code runs. There's no Cranelift backend and no C emitter.

**Why:** The VM already gives instant starts, so a fast-compiling backend would add little (O2). Emitting C would need a C compiler on every machine, which breaks the single-binary rule.

**Trade-offs:** Release builds compile slowly.

**Revisit if:** `glass build --release` of a 10,000-line project takes more than 60 s.

## ADR-139: Phases with acceptance gates

**Status:** accepted

**Context:** The riskiest assumptions, that the memory model can beat Go and that models can write the syntax, should be tested before other work depends on them.

**Decision:** Work proceeds in Phases 0–10, each gated on the acceptance criteria in §9.2. Phase 0 seeds this log and the grammar, reviews the drafted docs, and runs a Rust spike with Glass's exact semantics against Go; any spike program more than 1.5× slower than Go stops work for an ADR. Phase 3 measures first-attempt parse and check rates before an IR exists. Phase 9 runs the full AI benchmark before the native backend. After v1, a self-hosted front end, database drivers, a debugger, a REPL, a browser playground, channels, user-defined interfaces and static contract verification each need an ADR with evidence.

**Why:** Syntax and semantics are cheapest to change before a backend depends on them (O1, O5).

**Trade-offs:** Native performance arrives last.

**Revisit if:** a phase gate can't be met; then report with a proposed ADR instead of skipping it.

## ADR-140: Tests first, snapshots and differential testing

**Status:** accepted

**Context:** A compiler with two engines and stable error codes needs regression protection from the start.

**Decision:** Every error code and feature gets its test first. Diagnostics and formatter output use snapshot tests. From Phase 10 on, every test runs on both the VM and native code, and their outputs must match.

**Why:** Stable codes (ADR-108) need one snapshot each, and differential testing makes the VM an oracle for the backend (O1).

**Trade-offs:** Every test runs twice.

**Revisit if:** more than 10% of differential failures come from behavior the spec leaves open; that signals a spec gap to close.

## ADR-141: Native code with monomorphized generics

**Status:** accepted

**Context:** Interpreters and JIT warm-up cost speed and startup time, and Go's dictionary-passing generics are slower than specialized code.

**Decision:** Shipped binaries are compiled ahead of time to static native code that starts in milliseconds. Each generic function is compiled separately for every concrete type, as in Rust and C++.

**Why:** O5: no interpreter overhead, no JIT warm-up and no runtime dictionaries.

**Trade-offs:** Bigger binaries and slower release builds.

**Revisit if:** monomorphization pushes a 10,000-line release build past 60 s.

## ADR-142: Unboxed, inline data

**Status:** accepted

**Context:** Boxing every value costs cache misses and allocations.

**Decision:** `Int`, `Float`, `Bool` and `Char` live in registers. Structs and enums are stored inline, so a `List[Point]` is one contiguous array of points. Only recursive fields and collection contents go on the heap. Large structs are passed by hidden reference when the callee doesn't mutate them.

**Why:** Values have no identity (ADR-034), so the compiler chooses the representation (P10, O5).

**Trade-offs:** Users can't control layout.

**Revisit if:** layout causes a gap of more than 1.5× against Rust on a §10.2 data-structure program.

## ADR-143: Perceus reference counting with in-place reuse

**Status:** accepted

**Context:** Naive reference counting is slow, and copy-on-write is only cheap if uniqueness is known.

**Decision:** The compiler inserts reference-count operations precisely and skips them for parameters that are only read (borrow inference). It specializes drops, and when nothing else holds a value it reuses that value's memory in place: `xs.push(x)` on an unshared list doesn't allocate, and neither does `map` over a list that is about to be dropped. With no cycles, this is the whole memory manager.

**Why:** Perceus (Reinking, Xie, de Moura and Leijen, PLDI 2021), used by Koka and Lean 4, gives deterministic freeing with no GC pauses (O5).

**Trade-offs:** Many short-lived small objects are where a tracing GC like Go's can win. Reuse analysis and mimalloc are the mitigation, and the suite includes such workloads.

**Revisit if:** §10.2 allocation workloads run more than 1.5× slower than Go.

## ADR-144: Cross-task reference counting without a graph walk

**Status:** accepted

**Context:** Lean 4 marks everything reachable from a value before sharing it and keeps it atomic forever, so a 1 GB index captured by 8 tasks would be walked and its counts made atomic.

**Decision:** Counts are non-atomic by default. A `scope` takes one reference to each captured value and holds it until the scope ends, so tasks that only read a capture do no counting on it, and the parent's own writes during the scope copy. When a task retains a value derived from a capture, the compiler emits a "share" on that one object (mark it shared, then increment atomically), and its children are marked lazily. Biased reference counting, if used, biases to the task, not the OS thread.

**Why:** Single-threaded code never pays for atomics, and crossing into a task costs no walk (O5).

**Trade-offs:** More complex invariants in the compiler and runtime.

**Revisit if:** the §10.2 parallel read-only scan of one large shared map runs more than 1.5× slower than Go.

## ADR-145: Strings with O(1) `len` and `slice`

**Status:** accepted

**Context:** Character positions (ADR-022) must not make the natural character loop quadratic.

**Decision:** A string header stores the byte length, the character count and an all-ASCII flag. ASCII strings index directly. A non-ASCII string builds a sparse character-to-byte index, with one entry per 64 characters, the first time it's indexed, so `slice` is O(1) amortized, as in PyPy. A slice may share its parent's buffer, but copies when it's much smaller than the parent, so a small slice doesn't keep a large buffer alive.

**Why:** O5 and O1: the obvious code is fast.

**Trade-offs:** Extra header fields, plus index memory for non-ASCII text.

**Revisit if:** the §10.2 string tokenizer runs more than 1.5× slower than Go.

## ADR-146: `noalias` and static dispatch

**Status:** accepted

**Context:** C compilers often skip optimizations because pointers might alias, and dynamic dispatch blocks inlining.

**Decision:** Two variables never share mutable memory, and the backend tells LLVM so with `noalias`. Every call target is known at compile time except calls through function values, and those are specialized when the function is a known lambda, the way Rust handles closures, so `xs.map(fn(x) => x * 2)` compiles to a tight loop.

**Why:** Glass's AI-first restrictions (no aliasing, no traits, no overloading, no reflection) become facts the optimizer can use (P10, O5). Rust's edge over C comes from the same guarantee.

**Trade-offs:** None at the language level.

**Revisit if:** §10.2 CPU kernels run more than 1.5× slower than Rust.

## ADR-147: Panics abort in release builds and unwind in tests

**Status:** accepted

**Context:** Exceptions need unwinding tables and landing pads in hot code.

**Decision:** Release builds abort on panic after printing the report. Test builds unwind, so one failing test doesn't stop the whole run. With no exceptions, hot code has no landing pads.

**Why:** O5 in release builds, and O2 in tests, where every failure is reported.

**Trade-offs:** A release panic can't run cleanup code; the OS reclaims the process's resources.

**Revisit if:** unwinding support makes test builds more than 10% slower than release-semantics builds.

## ADR-148: Safety checks stay on, and the optimizer removes what it can prove

**Status:** accepted

**Context:** O1 outranks O5, but checks in tight numeric loops can block vectorization.

**Decision:** Overflow checks, bounds checks and copy-on-write uniqueness checks are always emitted, release builds included. LLVM removes most bounds checks in loops: `for x in xs` has none, and neither does `for i in 0..xs.len()` once the range is proven. Uniqueness checks are hoisted out of loops (Swift's COWArrayOpt). Overflow checks in pure reductions accumulate a flag without branching and test it after the loop, so `sum()` vectorizes; the panic happens at the end of the loop instead of mid-way, which pure code can't observe.

**Why:** Correctness first (O1), at a typical cost of a few percent (O5).

**Trade-offs:** Outliers remain in some tight numeric loops.

**Revisit if:** checks make any §10.2 kernel more than 1.5× slower than Go.

## ADR-149: Unique append, hashing once, and no deep recursion

**Status:** accepted

**Context:** Some code patterns models write naturally would be quadratic, or would crash, without specific compiler and runtime work.

**Decision:** `s = s + piece` and `xs = xs + [x]` reuse the left side's buffer when it's unique, so building a string or list in a loop is linear. `m[k] = m.get(k).unwrap_or(0) + 1` and similar get-then-set pairs on one key hash the key once. `Map.update` moves the value out of its slot before calling `f`, so `fn(g) => g + [row]` reuses the buffer. Drop, `==`, hashing and `Show` on recursive types are iterative, so a 1,000,000-node chain can't overflow a task's stack.

**Why:** The obvious code is fast and safe (O5, O1), with no new syntax (P10). CPython does the same for `s += t`.

**Trade-offs:** More special cases in the optimizer.

**Revisit if:** any of these patterns runs more than 2× slower than its hand-optimized form on §10.2.

## ADR-150: Measure AI authoring against a Python baseline

**Status:** accepted

**Context:** The language exists for AI authors, so the design has to be measured with them, not argued about.

**Decision:** `bench/ai/tasks/` holds at least 30 tasks across data transformation, string parsing, JSON APIs, file processing, algorithms, CLI tools, concurrency, bug fixes and extensions, each with a spec, hidden tests and a Python baseline. `bench/ai/run --model-cmd` gives the model only `glass spec` and up to five rounds of `--json` feedback. It measures first-attempt parse, check and test rates, the pass rate within five iterations, iterations, tokens and attempted ungranted capabilities. Targets: a first-attempt parse rate of at least 98%, and a pass rate at least equal to Python's. Recurring failures are classified as an unclear spec, an unhelpful diagnostic, or a language that invites the mistake. The user supplies the model command; the harness never fakes one.

**Why:** It makes every "Revisit if" in this log testable (O1, O2).

**Trade-offs:** Results depend on the models available.

**Revisit if:** the task set stops covering a workload that more than 10% of user requests involve.

## ADR-151: Measure performance against Rust, C and Go

**Status:** accepted

**Context:** "Faster than Go" is a claim that needs a fixed, honest benchmark.

**Decision:** `bench/perf/` holds each program in Glass, Rust, C and Go, each written the way a competent developer normally would: CPU kernels, allocation and data-structure programs, the target workloads (JSON, CSV group-by, regex, a tokenizer, HTTP) and parallel programs, as listed in §10.2. It reports median wall time over at least 10 runs and peak memory, on every merge. Required: a geometric mean faster than Go, no program more than 1.5× slower than Go, and geometric-mean peak memory no higher than Go's. Stretch: within 1.5× of Rust and C, with none worse than 3×. On 10,000 lines, `glass check` finishes in under 0.5 s and `glass test` starts in under 1 s. Each miss is classified as a codegen, runtime or language gap.

**Why:** O5 is a ranked objective, so it's measured, and only a language gap can justify a language change (P10).

**Trade-offs:** Four implementations of every program to maintain.

**Revisit if:** the suite stops representing the target workloads (ADR-001).

---

# Implementation decisions (ADR-200 and up)

These were made while building the toolchain. Each notes which phase or component raised it.

## ADR-200: Struct literals aren't allowed bare in `if`, `while`, `for` and `match` heads

**Status:** accepted

**Context:** Editor grammar work (Phase 1). In `if p == Point { x: 1, y: 2 } { ... }` the parser can't tell where the condition ends and the block starts without unbounded lookahead.

**Decision:** As in Rust, a struct literal in a condition or scrutinee position must be parenthesized: `if p == (Point { x: 1, y: 2 }) { ... }`. The parser reports a dedicated diagnostic with a certain fix that adds the parentheses. The tree-sitter grammar should reject it too.

**Why:** It keeps the grammar context-free and small (§7, P1) and matches the Rust prior models already have.

**Trade-offs:** One more rule; a rare case needs parentheses.

**Revisit if:** the AI benchmark shows this diagnostic in more than 1% of first attempts.

## ADR-201: Lexical details settled while writing the grammars

**Status:** accepted

**Context:** Editor grammar work (Phase 1) found small gaps in §4.1.

**Decision:**
- `1e9`, `2.5e-3` are Float literals. An exponent makes a literal a Float even without a dot.
- A newline inside `${...}` in a single-line string is an error, like any newline in a single-line string. `"""` strings may contain newlines inside interpolations.
- A function type's `uses` list has no trailing comma: `fn(Int) -> Int uses net` inside a field list ends at the next `,`.
- Several `requires` or `ensures` keywords on one function are accepted and mean the same as one keyword with comma-separated conditions. `glass fmt` merges them.
- A `const` may omit its type when the value's type is obvious from a literal: `const LIMIT = 100`.
- Outside an item header, a line starting with `->`, `{`, `requires`, `ensures` or `uses` doesn't continue the previous line. A line starting with `=` or `=>` never continues.

**Why:** Each choice matches the most common prior (Rust, Python, Swift) and keeps tree-sitter and the real parser in agreement (§7).

**Trade-offs:** None worth noting.

**Revisit if:** the conformance test finds a file the two parsers disagree on.

## ADR-202: The VS Code setting is `glass.serverPath`

**Status:** accepted

**Context:** VS Code extension (Phase 1/6).

**Decision:** The extension's setting for the `glass` binary is `glass.serverPath`; `glass.path` is accepted as a deprecated alias. Query captures follow Neovim's naming. The `.vsix` is built with `vsce package`; no repository URL is invented.

**Why:** It follows the naming most LSP extensions use.

**Trade-offs:** None.

**Revisit if:** never.

## ADR-203: Escapes are `\n \r \t \\ \" \' \$ \{ \u{...}` in strings and chars

**Status:** accepted

**Context:** Runtime work (Phase 4 prep). The escape list had no way to write the quote character as a `Char`, and the guide's TCP example already used `\r`.

**Decision:** Strings and `Char` literals share one escape set: `\n \r \t \\ \" \' \$ \{ \u{HEX}`. There is no `\0`; `\u{0}` covers it. Any other escape is E0003. Nested `Char` values print with `\'` when needed.

**Why:** Every C-family language has `\'` and `\r`, so a model writes them without thinking (O1, P2).

**Trade-offs:** Two more escapes to document.

**Revisit if:** the AI benchmark shows other escapes (`\0`, `\x41`) in more than 1% of attempts.

## ADR-204: Every `fs` grant names a path and an access mode

**Status:** accepted

**Context:** Runtime work (Phase 5). The spec lists only `fs=PATH:read` and `fs=PATH:write`; the first runtime draft also accepted bare `fs` and `fs=PATH`, both as write access to everything or to PATH.

**Decision:** `--allow fs` and `--allow fs=PATH` are rejected with E0904, and the message shows both correct forms (`fs=./data:read`, `fs=./data:write`). `net` without a value is accepted as a synonym for `net=*`. `env` and `proc` without a value grant every variable or program.

**Why:** Write access is the dangerous half of `fs`, so it's never granted implicitly (§4.7, P7). The error costs one retry and teaches the form.

**Trade-offs:** `--allow fs=.` no longer works as a quick "allow everything" for a throwaway script; write `fs=.:write`.

**Revisit if:** the AI benchmark shows more than 5% of runs failing on this error.

## ADR-205: Runtime semantics the spec left open

**Status:** accepted

**Context:** Runtime work (Phases 4–5). These details are observable from Glass code, so they are fixed here and tested in `glass_runtime`.

**Decision:**
- **Strings:** a slice shares its parent's buffer unless it is under 1/4 of the buffer and would waste more than 64 bytes, then it copies. `"abc".split("")` gives single characters; `"".split(",")` is `[""]`; `lines()` drops a trailing `\r`.
- **Numbers:** `parse_float` accepts decimal syntax only (no `inf`/`nan`; overflow is `None`). Floats print in shortest round-trip form, in scientific notation outside 1e-4..1e16 (`1.0e16`), and as `NaN`, `inf`, `-inf`. `to_fixed` rounds the decimal value half away from zero, never prints `-0.00`, and takes 0–100 digits. `Int.MIN % -1` is 0. `clamp` with inverted bounds, `repeat(-1)` and `random.int` with `min > max` panic with R0013.
- **Printing:** sets print as `Set.from([...])`.
- **JSON:** duplicate keys, last wins; lone surrogates are errors; NaN and infinities encode as `null`.
- **CSV:** strict RFC 4180; output uses `\n`; blank lines are skipped; an empty cell is `None` for an `Option` field; `Bool` cells accept only `true`/`false`; every row must match the header width.
- **Capabilities:** paths resolve the way the OS would, symlinks included, and the operation runs on the resolved path. Hosts match exactly, so `localhost` and `127.0.0.1` are separate grants. `proc=NAME` matches the program name; a grant containing `/` matches the resolved file.
- **Tests:** the clock is frozen at 2026-01-01T00:00:00Z and `sleep` advances it instantly. The RNG is SplitMix64 seeding xoshiro256**, so seeds reproduce across versions and platforms.
- **HTTP:** the client follows up to 10 redirects and checks the grant on each hop, and drops auth and cookie headers across origins; `timeout_ms` covers the whole call. The server percent-decodes the path and keeps the first value of a repeated query key; a handler panic sends a 500 and stops the server with that panic.
- **Time:** `parse_iso` treats a timestamp without an offset as UTC.

**Why:** Each follows the most common prior (Python, JavaScript, Rust) or the safer choice.

**Trade-offs:** None worth noting.

**Revisit if:** a stdlib test or benchmark task shows a model expecting a different behavior more than once.


## Phase 0 outcome

The spike (`spike/REPORT.md`) tripped the Phase 0 gate: with the system allocator, binary-trees ran at 1.75× Go and k-nucleotide at 1.63×. Neither loss came from reference counting, copy-on-write or places. The three fixes below are implementation-only (no language change) and bring the projected geometric mean to 0.49× Go, the worst program to 0.87× and memory to 0.88×. They were accepted so Phases 1–9, which don't depend on them, could proceed; the gate is re-checked in Phase 4 with the real allocator, as ADR-206 requires.

## ADR-206: A mimalloc-class allocator is part of the memory model, not a tuning knob

**Status:** accepted (proposed by the Phase 0 spike as ADR-S1)

**Context:** Phase 0 spike (spike/REPORT.md §2, §3). With glibc malloc, binary-trees is 1.75× Go, with 4.4 of its 19 CPU-seconds in the kernel (per-thread arena trim and regrow), and freeing 4M small objects is 45% of csv-groupby's runtime. The same unmodified model with a mimalloc-like allocator runs binary-trees at 0.41× Go and csv-groupby at 0.86×; glibc with trimming disabled gets binary-trees to 0.95×. §9.1 item 4 already names mimalloc as the mitigation for allocation-heavy code, but only as a library choice.

**Decision:** glass_runtime always statically links its own allocator (mimalloc, or an equivalent thread-caching size-class allocator with cheap cross-thread frees, since work stealing frees objects on other threads). No native build and no VM build falls back to the system allocator. The §10.2 suite records the allocator and its version. The Phase 0 spike is re-run with the real allocator as soon as glass_runtime exists (Phase 4), before codegen is built on it.

**Why:** objective 5. P10: speed comes from the implementation, and here the implementation choice outweighs every compiler optimization. Reference counting frees each object individually, so free() is as hot as malloc(), unlike in a tracing GC.

**Trade-offs:** a C dependency when building glass itself (users still need no C compiler), slightly larger binaries, and an allocator to keep up to date.

**Revisit if:** with the real allocator, binary-trees or csv-groupby is above 1.0× Go, or the allocator's cross-thread free path shows up in the par_map benchmark.

## ADR-207: Small strings live inside the String value (small-string optimization)

**Status:** accepted (proposed by the Phase 0 spike as ADR-S2)

**Context:** Phase 0 spike. Every String is a reference-counted heap object (§9.1 item 7). Programs full of short strings (CSV fields, JSON tags, map keys) pay an allocation, a count and a free per string, and an extra cache miss per key comparison. Geometric-mean peak memory is 1.20× Go (1.11× even with a fast allocator), which misses the §10.2 memory target. With strings of up to 22 bytes stored inline: csv-groupby goes from 1.49× to 0.63× and its memory to 0.96× Go; parallel-read lookups get faster than Go's (0.142 s against 0.184 s) and memory falls to 0.70×; geometric-mean memory across all five programs is 0.88×.

**Decision:** amend §9.1 item 7. A String whose UTF-8 bytes fit in the value (at least 15 bytes with a 16-byte value; 22 with a 24-byte value; pick the size in Phase 10 by measuring) is stored inline, with no heap object and no count. Longer strings keep the §9.1 header. `len` and `slice` stay O(1). Semantics are unchanged; this is representation only, so it doesn't touch LANGUAGE.md.

**Why:** objective 5 and the §10.2 memory target. P10: the representation belongs to the compiler and runtime (values have no identity, §4.3).

**Trade-offs:** a branch on every string access; a bigger value if 24 bytes is chosen; more code in the runtime and in codegen. It does not fix k-nucleotide by itself (1.68× with SSO alone), because building even an inline string per lookup costs about 6 ns.

**Revisit if:** §10.2 string-heavy programs show the branch costing more than 5%, or the 16-byte variant matches the 24-byte one on memory.

## ADR-208: A slice used only as a lookup key is not materialized

**Status:** accepted (proposed by the Phase 0 spike as ADR-S3)

**Context:** Phase 0 spike. k-nucleotide (`counts.update(key: seq.slice(start: i, end: i + k), ...)`, exactly what a model writes) is 1.63× Go with glibc, 1.42× with a fast allocator and 1.68× with SSO. Building and dropping the key string costs 5–8 ns per position; the map update itself is on par with Go's. Go builds nothing, because its substrings are views. Looking up with a borrowed view of the bytes and building the String only on insert gives 0.84× Go.

**Decision:** add to §9.1: when the result of `s.slice(...)` (and, where cheap, string interpolation) is used only as a borrowed argument, it compiles to a byte view of the parent with no allocation. "Borrowed" covers map and set lookup keys (`get`, `contains_key`, `m[k]`, `m[k]` as a place), `==` and ordering, `starts_with`/`contains`, and hashing. `Map.update`, `m[k] = v` and `Set.insert` take the key as a view and materialize it only if they insert. This is the same escape question Perceus borrow inference already answers, applied to slice results.

**Why:** objective 5. P10: the obvious code becomes fast without a "byte view" type in the language for a model to learn. Go handles `m[string(b)]` the same way.

**Trade-offs:** specialized entry points for map and set operations; escape analysis for slice results. The VM may materialize eagerly: the difference is unobservable, so differential testing is unaffected.

**Revisit if:** §10.2's string-heavy tokenizer (character by character with `slice`) or the regex log scan still allocates per character after this lands.

## ADR-209: Parser decisions from Phase 1

**Status:** accepted

**Context:** Phase 1 (`glass_syntax`, `glass_fmt`, `grammar/glass.ebnf`, `grammar/glass.gbnf`). These settle details that §4.1 left open, in the way the parser, the formatter and both grammars now implement them.

**Decision:**
- **Block braces stay on the line.** The `{` that opens the body of `if`, `else`, `for`, `while`, `match` or `scope` must be on the same line (E0005 with a certain fix). Only item headers may put `{` on its own line.
- **Continuation:** prefix `-` and `!` never continue a line; a line starting with `else`, `.` or a binary operator other than `-` does.
- **Contract order is free:** `uses`, `requires` and `ensures` may come in any order and repeat; `glass fmt` prints them in the canonical order `uses`, `requires`, `ensures`.
- **Struct literals** need a capitalized last path segment, and aren't allowed bare in `if`/`while`/`for`/`match` heads, contracts or test ranges (ADR-200).
- **Patterns:** a single lowercase identifier binds; a capitalized or dotted name is a variant.
- **Comparisons and ranges don't chain:** `a < b < c` is E0016 with a fix to `a < b && b < c`.
- **Match arms** need commas, except after a block body that ends its line.
- **`$a.b`** in a string is reported as `${a}.b` (E0007), as Kotlin reads it. E0007 fires only for names in scope, so `"{json}"` with no `json` binding is plain text.
- **`use a.b as c`** is an error with a fix to `use a.{b as c}`.
- **Recovery:** an item keyword at the start of a line inside a block means the block was left unclosed (E0006).
- **Extra foreign-syntax diagnostics** beyond §5.1 rule 4: `while let`, `fn f<T>`, `/* */`, `&self`/`&mut self`, `{"a": 1}` maps, `pub` fields, `{ }` variant payloads, `&T`, `fn f(): T`, `->` or `:` in match arms, and a lambda without `=>`.
- **Formatter:** width 100, 4-space indent; method chains break before each `.` after the first call; long binary expressions break after operators; trailing commas only in broken lists; a final block lambda argument is hugged; literals are printed as written. Every result is re-parsed and compared before it's written.
- **GBNF** is slightly more permissive than the parser (keywords as identifiers, name-dependent checks, `"""` indentation); its header lists the differences.

**Why:** Each choice keeps the grammar context-free (§7), matches what Go, Rust, Swift and Kotlin code already looks like (P2), and turns a likely model habit into a one-step fix (§5.1).

**Trade-offs:** Allman-style braces inside function bodies are rejected; the fix is certain, so it costs one `--fix`.

**Revisit if:** the Phase 3 early AI check shows E0005 for brace placement in more than 1% of first attempts.

## ADR-210: Package manager details

**Status:** accepted

**Context:** Phase 8 (`glass_pkg`). §4.11 fixes the model (git + content hash, effect limits, offline builds); these are the details it left open.

**Decision:**
- **Effect limits from `glass add`:** the new entry's `effects` is the union of the `uses` clauses on the dependency's named functions and methods (not function types or tests), and the command names the function that introduced each effect.
- **Diamonds:** if the root depends on a repository directly, its rev and limit win. Otherwise every pin of the same repository must agree (E0905), and the limits intersect.
- **One lockfile:** only the root's `glass.lock` is read, and it lists every git package in the graph. A git dependency can't use path dependencies (E0909). Every dependency has a `glass.toml` at its repository root.
- **Content hash (v1):** SHA-256 over `"glass-tree-v1\0"` followed by each file in bytewise path order as `"file\0" path "\0" length "\0" bytes`; `.git` is excluded and file modes are ignored.
- **Safe fetching:** files are written from raw git blobs (`ls-tree` + `cat-file`), so no checkout, filters or hooks run; symlinks and submodules are skipped; unsafe paths are rejected; only https, http, ssh, git, file and `user@host:path` URLs are accepted, and the `ext::` transport is disabled. Cache entries are read-only, and `glass fetch` repairs a changed entry only if the fresh download matches the lock.
- **Refs:** `glass add URL` without `@REF` uses the default branch; a tag beats a branch of the same name; short hashes are expanded to full commits.
- **Manifest:** `[package]` has `name` and `language` only (a `version` key gets a certain fix that deletes it); unknown keys are errors; package names are snake_case, at most 64 characters, and not a keyword or `std`.
- **Build output:** `glass build` writes to `build/NAME` by default, where NAME is the package name or the file's stem, and `glass new` puts `/build/` in `.gitignore`.

**Why:** Each choice keeps builds reproducible and offline (§4.11) and closes a supply-chain hole a git-based manager would otherwise have (O3, P7).

**Trade-offs:** No version ranges or registry, by design; diamond conflicts must be fixed by the root package.

**Revisit if:** real packages hit E0905 more than occasionally.

## ADR-211: The VM runs tasks as green threads on one OS thread

**Status:** accepted

**Context:** Phase 4 (`glass_ir`, `glass_vm`). The VM's values use non-atomic reference counts (`Rc`), and the VM is the reference engine, not the performance tier (§9).

**Decision:** Every task of a VM run shares one OS thread, scheduled cooperatively at effect calls, spawns and joins. Glass calls push frames on a heap stack, never the Rust stack, so any task can be suspended. Blocking effects may later move to helper threads that receive only thread-safe copies of their arguments. CPU parallelism (`par_map` on pure work, many tasks computing at once) is the native backend's job.

**Why:** It keeps `Rc` sound without atomics, makes the deterministic test scheduler simple, and matches the VM's jobs: correct semantics, instant start, and an oracle for differential testing (O1, O2).

**Trade-offs:** On the VM, `par_map` gives no speedup, and until helper threads land, a blocking call blocks every task, so `http.serve` handles one request at a time.

**Revisit if:** VM-run tests of concurrent programs are too slow to stay in the inner loop (over 10 s for a typical benchmark task), or differential tests find a concurrency bug that only native runs show.

## ADR-212: VM and runtime semantics settled in Phase 4

**Status:** accepted

**Context:** Phase 4. Observable behaviors the spec left open.

**Decision:**
- **Test scheduling:** under `glass test`, the next task is picked by a seeded RNG at each switch point (effects and spawns), so a seed reproduces the interleaving. `time.sleep` advances a virtual clock.
- **Panics in tasks:** a panicking task cancels its siblings and their descendants; the scope's owner re-raises the panic at `join` or at the end of the scope.
- **Blame:** a failed `requires` points at the caller's call site (R0006). Struct invariants are checked on construction, after `var self` methods, and on JSON/CSV decode.
- **Traces:** argument values are truncated to 80 characters; a moved-out value shows as `<moved>`. Exceeding the frame limit is R0012.
- **Property tests:** 100 cases, edge cases first, then sizes that grow with the case number; more than 1,000 rejections is T0003; shrinking is greedy, up to 1,000 steps. The generator seed mixes the user's seed with a hash of the test name, and reports show the user's seed.
- **JSON:** `None` and `()` encode as `null`. `Map[String, V]` is an object; other maps are arrays of `[key, value]` pairs. An enum is an object with the tag key plus its payload fields under their wire names. Decoding ignores unknown keys, fills in missing `Option` and defaulted fields, and accepts integral numbers for `Int` (D14).
- **`cli.parse`:** flags are `--kebab-case` field names (or the wire name); `Bool` fields are switches; a `List` flag can repeat; `rest: List[String]` collects positionals; `--help` prints help and exits 0.
- **`main`:** `Err(e)` prints `error: ${e}` to stderr and exits 1; a panic exits 101.

**Why:** Each follows the closest prior (serde, Python's argparse, Rust) or is what makes runs reproducible (§4.9).

**Trade-offs:** None worth noting.

**Revisit if:** the AI benchmark shows a model expecting a different JSON or CLI shape more than once.

## ADR-213: Checker decisions from Phase 2

**Status:** accepted

**Context:** Phase 2 (`glass_check`). Rules the spec stated in outline and the checker had to make exact.

**Decision:**
- **Positional after named is allowed.** Positional arguments fill the remaining parameters in order, so `m.update(key: k, default: 0, fn(n) => n + 1)` works; E0204 is reserved and never emitted.
- **Effect propagation:** E0601 propagates through the call graph with one certain `uses` fix per function; it stops at tests and doc snippets; inside a dependency it becomes E0604 with no fix. Storing or returning an effectful function where the declared type allows none is E0606.
- **Unused import (E0115) is an error** with a certain fix, as in Go. A `var` never mutated (E0505) has a certain fix to `let`; an unused value (E0503) offers only a maybe fix, because the right fix depends on intent.
- **Naming case (E0116)** renames the declaration and its uses in the same file, named arguments included; the fix is certain unless another file uses the name.
- **Missing match arms (E0410)** are inserted as `Variant => todo()`, so the result checks and shows holes.
- **Foreign mutators:** `xs.sort()` and `xs.reverse()` get a certain fix to `xs = xs.sorted()` / `xs = xs.reversed()`.
- **Literals:** hex, octal and binary literals wrap into Int's 64 bits (`0xFFFF_FFFF_FFFF_FFFF` is -1), so bit constants can be written naturally; decimal literals out of range are E0309.
- **`Some`, `Ok` and `Err` used as function values** are E0209: write `fn(x) => Some(x)`.
- **A function-typed field** can be called with method syntax: `hooks.on_save(doc)`.
- **Declaration order never matters:** signatures are collected enums first, then structs, then everything else.
- **Single-file mode** checks against std only; a file inside a package checks the whole package and reports that file.
- **`glass check --json`** ends with a summary line: `{"summary": {"errors", "warnings", "fixed", "effects"}}`, where `effects` is what `main` uses, so an agent knows which `--allow` flags a run will need.
- **`as` in `use`** is for resolving clashes by convention; it isn't enforced.

**Why:** Each choice turns a frequent model mistake into a one-step certain fix (§5.1) or removes a rule that would reject code models already write (O1).

**Trade-offs:** Unused imports block a build, which some humans find strict.

**Revisit if:** E0115 appears in more than 5% of first attempts in the AI benchmark.

## ADR-214: Diagnostics carry secondary labels in JSON too

**Status:** accepted

**Context:** Phase 2. E0601 names the call that introduced each effect as a secondary label ("`print` uses io"). The §5.1 JSON shape had no field for labels, so `--json` consumers, the main audience, lost that fact while human output showed it.

**Decision:** Every JSON diagnostic has a `labels` array of `{span, text}` objects (empty when there are none), and `schemas/diagnostic.json` requires it. In human output, a label on the primary span is printed on the caret line, and a fix whose title already shows its edit doesn't repeat it.

**Why:** §5.1: "every fact it leaves out costs a tool call or a wrong guess." The JSON output must carry at least what the human output does (O2).

**Trade-offs:** One more field in the schema.

**Revisit if:** never.

## ADR-215: How the VM runs blocking effects and concurrent servers

**Status:** accepted (amended by ADR-252 for tests that bind a server)

**Context:** Phase 7 (VM side). ADR-211 keeps every task on one OS thread; blocking calls must not stop the other tasks, and servers must run one task per request (§4.12).

**Decision:**
- **Helper threads:** under `glass run`, blocking calls (`http`, `net` connect/read/write, `fs` reads and writes, `proc.run`) run on a helper pool that grows on demand up to 256 threads and drops threads idle for 10 s. Only thread-safe copies cross; the calling task is suspended. With no other task to run, the call runs inline. Capabilities are checked on the VM thread before dispatch, and HTTP redirects are re-checked hop by hop.
- **Timers:** sleepers sit in a deadline heap; the virtual clock under `glass test` jumps straight to the next deadline.
- **Test mode:** under `glass test`, blocking calls run inline on the VM thread and take no virtual time, so a seed replays exactly. (ADR-252: not while the test holds a socket it bound with `listen`.)
- **Cancellation** can't interrupt a call already running on a helper; the scope waits for it, so nothing outlives its scope.
- **Servers:** `http.serve` and `net.listen` accept on a helper thread and run each request or connection as its own task.
- **`par_map`** runs `min(max_tasks, len)` worker tasks; `max_tasks: 0` means 8 on the VM; a negative value panics (R0013). It waits like a scope and keeps input order.
- **Atom:** `update`'s function is pure and never yields, so the update is atomic on the VM; joining a task from outside the update inside `f` panics instead of deadlocking.

**Why:** It gives real I/O concurrency on the VM (20 overlapping 200 ms requests finish in 206 ms; 10,000 sleeping tasks use 14 MB) while keeping `Rc` sound and tests deterministic (O1, O2).

**Trade-offs:** A CPU-bound task delays other tasks' I/O results until it blocks, because `glass run` doesn't preempt. More than 256 simultaneously blocked calls queue up. In `glass test`, a client and server talking over a socket in the same test can hang, because blocking calls run inline.

**Revisit if:** a benchmark concurrency task hits one of these limits.

## ADR-216: AI benchmark layout and harness details

**Status:** accepted

**Context:** Phase 3 preparation (`bench/ai/`, §10.1, ADR-150).

**Decision:**
- **33 tasks** across the nine §10.1 categories (9 easy, 20 medium, 4 hard), each with `task.md`, hidden tests, a Glass reference, a Python baseline with the same cases, and `meta.json`; bug-fix and extension tasks add `starter/`. Every reference passes its hidden tests in both languages (277/277 each).
- **Hidden tests** live in the module `src/bench_tests.gls` and import the solution with `use solution.{...}`. `glass check` runs without them, so a wrong signature shows up as test failures, not check errors.
- **Mock server:** `bench/ai/mock_server.py` restarts for every test run; its URL reaches tests through `BENCH_MOCK_URL`, granted with `--allow env=BENCH_MOCK_URL --allow net=127.0.0.1:PORT`.
- **Python baseline:** no system prompt; parse and type-check are both "compiles"; a bundled `pytest_lite` stands in for pytest and rewrites asserts, so Python feedback is as detailed as Glass's.
- **Tokens** are estimated as characters / 4 unless the model command reports `BENCH_USAGE`. A model or tool failure is excluded from the rates and reported.
- **Modes:** `--model-cmd`, `--score-dir` (score replies produced elsewhere), `--reference` and `--validate`.

**Why:** A provider-agnostic, reproducible harness is what makes every "Revisit if" in this log testable (O1, O2).

**Trade-offs:** 33 tasks is a small sample; differences of a few points are noise.

**Revisit if:** the task set stops covering a workload that more than 10% of real requests involve.

## ADR-217: Language server architecture

**Status:** accepted

**Context:** Phase 6 (`glass_lsp`). §5.2 asks for every editor feature with incremental checking and fixed latency budgets.

**Decision:**
- **Protocol:** JSON-RPC over stdio written by hand with `serde_json` (no LSP crates are available offline); full document sync; UTF-16 positions; `--stdio` is accepted because VS Code's client appends it.
- **Two-tier checking:** if an edit leaves the module's signature fingerprint unchanged, the server shifts signature spans and re-checks only the bodies after the edit (0.7 ms on 10,000 lines). A full "settle" check then refreshes package-level passes (effects, lints), immediately if the last full check took under 40 ms, otherwise after 300 ms idle.
- **Diagnostics** are debounced by 150 ms and sent only when they change. Each links to its `glass explain` text through `codeDescription`, and certain fixes become quick fixes.
- **Code lens** "Run test" uses the extension's `glass.runTest` command; the server registers no commands.
- **Rename** refuses std, dependencies, `self`, `main`, tests and modules, enforces naming case, and expands shorthand fields (`Point { x }` becomes `Point { x: new_x }`).
- **Resilience:** a panic while handling a message becomes an internal-error response and the projects are rebuilt; a package that fails to load falls back to single-file mode with its load errors shown.

**Why:** Explicit signatures (P3) keep the dependency graph shallow, so a simple two-tier scheme meets the budgets without an incremental-computation framework (§5.2). Measured on 10,322 lines: startup 28 ms, completion p95 0.85 ms, hover p95 0.03 ms, diagnostics p95 170 ms including the 150 ms debounce.

**Trade-offs:** No incremental document sync, range or delta semantic tokens, or multi-root workspaces yet.

**Revisit if:** a workspace makes completion exceed 50 ms or diagnostics exceed 200 ms.

## ADR-218: Lowering and the `run`/`test` commands

**Status:** accepted

**Context:** Phase 4 (`glass_lower`, `glass run`, `glass test`). Choices observable to users that the spec left open.

**Decision:**
- **Determinism by default:** `glass test` uses seed 0 when `--seed` isn't given. `glass run --seed N` seeds only `std.random`; the clock stays real.
- **Test failures:** a panicking test fails as T0001 (or T0002 for a property); the panic's R-code is kept in a note and in the JSON field `panic_code`. `glass test --json` prints one object per test, then a summary object.
- **Chain fusion:** a method chain is fused into one element-by-element loop when it has at least two calls (or a literal range source) and every function in it is pure; otherwise each call runs eagerly in order. Either way the result follows §6's element-by-element semantics.
- **Loops over a list** iterate over the value at loop entry; changing the list inside the loop doesn't affect the iteration (values are copied, §4.3).
- **Closures** capture values when they're created: a later `k = 10` doesn't change what an earlier closure sees.
- **Power-assert** shows each subexpression's value once, skips literals and functions, and adds a `left`/`right` diff for `==` when neither side is a literal.
- **Exit codes:** a program that doesn't check exits 1; an internal compiler error exits 2; `glass run` on a file without `main` exits 1 and suggests `glass test`; `--native` exits 2 with "not available yet" until Phase 10.

**Why:** Reproducible runs make agent iterations reliable (O2); capture-by-value and loop-over-a-copy follow directly from value semantics (§4.3).

**Trade-offs:** None worth noting.

**Revisit if:** the AI benchmark shows a model relying on reference capture or on mutating a list it is iterating.

## ADR-219: A match arm's body may be an assignment

**Status:** accepted

**Context:** Phase 3 early AI check (`bench/ai/REPORT-early.md`). The only first-attempt parse failure in 33 tasks was a flag parser written as `"--count" => count = true,` in every arm, which Rust allows. Glass rejected it with an E0005 per arm plus cascading E0503/E0505 errors: 12 errors for one habit. Classified as (c), the language invites the mistake.

**Decision:** An assignment or compound assignment may be a match arm's body; the arm's value is `()`, exactly as if written `=> { count = true }`. `glass fmt` keeps the brace-less form. Separately, a function body that contains a parse error no longer gets the unused-value, unused-variable or never-mutated lints, which only cascade from the parse error.

**Why:** It matches the Rust prior models bring (P2) and costs no new concept: an arm body is already any expression or block. The parse rate is the first v1 target (≥ 98%, §10.1).

**Trade-offs:** Assignment remains a statement elsewhere (`let x = (y = 1)` is still an error), so there's one place where an assignment appears in expression position.

**Revisit if:** models start writing assignments in other expression positions (lambda bodies, `if` branches without braces).

## ADR-220: A std module used without its import gets a certain fix

**Status:** accepted

**Context:** Phase 9 AI evaluation (`bench/ai/REPORT.md`). Haiku's `fp_env_rewrite` attempt called `fs.read_text` without `use std.fs`. E0101 only suggested the import in a note, so the model had to act on prose instead of a mechanical fix. Classified (b), an unhelpful diagnostic.

**Decision:** When an unknown name is exactly a standard module's name (`fs`, `json`, `http`, ...), E0101 says "the standard module `std.fs` isn't imported" and carries a certain fix that adds `use std.fs` after the file's last `use` line (or at the top). Repeated uses of the same module produce identical edits, which `--fix` applies once.

**Why:** It's the most common omission in code written from a spec (forgetting an import), and the fix is unambiguous (§5.1 rule 6).

**Trade-offs:** A local variable deliberately named like a std module and misspelled elsewhere would get the import fix instead of a rename; rare, and the error still names both.

**Revisit if:** the fix is ever reported as wrong in the AI benchmark.

## ADR-221: Phase 9 evaluated with two Claude stand-in models

**Status:** accepted (deviation from §10.1, which says to ask the user for the model command)

**Context:** The user was asleep and had said not to prompt them. Phase 9 needs a model command.

**Decision:** As in Phase 3, Claude subagents stood in for the model command: Sonnet (its Phase 3 first attempts, continued with feedback rounds) and Haiku (fresh first attempts written after every Phase 3 fix, the independent measurement). Each read only what the harness would send and ran no commands; `bench/ai/run --score-dir` scored the replies and wrote the harness's own feedback (`feedback-N.md`, new in score mode) for the next round. Results: both models parse 100% on first attempt and pass 33/33 within 5 rounds, equal to Python's 33/33 (`bench/ai/REPORT.md`).

**Why:** Measured numbers from real models beat no numbers, and the protocol keeps the stand-ins blind to everything the harness wouldn't show them.

**Trade-offs:** Both are Claude models; token counts are estimates; the task set is easy enough that Python is at ceiling, so it can show parity but not an advantage.

**Revisit if:** the user supplies a `--model-cmd`; rerun `bench/ai/run --model-cmd "<cmd>" --lang both` and replace the report.

## ADR-222: Stdlib item docs live in `docs/std/*.gls`, a documented copy of the listing

**Status:** accepted

**Context:** §8 requires that every public stdlib item has a `///` doc with at least one example, that `glass outline std` shows the docs, and that `glass outline std --brief` is the signatures-only listing in `docs/STDLIB.md` (≤ 8,000 tokens, embedded in `glass spec`). The checker reads its signatures from `STDLIB.md` (ADR on the normative listing), so there was nowhere for docs to live, and `--brief` was ignored for std modules.

**Decision:** Each std module has a file `docs/std/<module>.gls` (`prelude.gls`, `fs.gls`, `json.gls`, ...) that is exactly that module's `STDLIB.md` listing with `///` doc lines inserted before items. A test strips every `///` line and asserts the result equals the listing byte for byte, so the two can't drift. A second test puts every fenced example into a scratch program and type-checks it. `glass outline std.X` prints the documented file; `--brief` prints the `STDLIB.md` listing. The checker and `glass spec` are unchanged. LSP hover on a std item shows its doc.

**Why:** Keeps `STDLIB.md` small enough for the system prompt while giving humans and editors full docs, with mechanical drift checks in both directions.

**Trade-offs:** Each signature is written twice (listing and documented copy); the byte-equality test makes that a mechanical edit.

**Revisit if:** the stdlib moves to real Glass source with bodies (`glass_std`), at which point the docs move onto those items and both files are generated.

## ADR-223: Small diagnostic and tooling corrections after Phase 9

**Status:** accepted

**Decisions:**
1. **`assert x == y` / `print x` / `panic "msg"`.** Python's statement forms of Glass's prelude calls now get one E0005, "`assert` is a function: write `assert(...)`", with a certain fix that adds the parentheses. Previously the error was "expected the end of the statement, found `x`", with no fix. A model trained on Python and pytest writes this form by habit.
2. **A parameter without a type is E0110** ("parameter `a` needs a type: write `a: Type`"), the registry's code for a missing annotation, instead of a generic E0005. The registry text now says what is and isn't inferred: `let` bindings, and constants whose value is a literal.
3. **`glass find` / LSP rename.** A payload field name in a variant pattern (`radius` in `Shape.Circle(radius)`) was recorded as a use of the variant. `glass find Shape.Circle` listed it, and renaming the variant would have rewritten the field name. The variant is now referenced only at its own name.
4. **Human diagnostics.** Continuation lines of a multi-line note are indented under the note text.
5. **`docs/DIAGNOSTICS.md`** is generated from the code registry, and a test fails if it is stale. It is published on the docs site.

**Why:** Each was found by the Phase 9 evaluation or the code audit that followed it, and each makes the first diagnostic a model sees more specific or more correct.

## ADR-224: Tests have a wall-clock limit (T0004); `Bytes` elements are assignable

**Status:** accepted

**Context:** (1) ADR-215 accepted that, in `glass test`, a client and server talking over a socket in one test hang, because blocking calls run inline to keep the schedule a function of the seed. Any test that waits forever (a server, an infinite loop, an exponential recursion) hung the whole run, and a hang is the worst outcome for an agent waiting on `glass test --json`. (2) `b[i] = v` on `Bytes` type-checked but failed in lowering with an internal error.

**Decisions:**
1. **Every test has a wall-clock limit**, 10 s by default, set with `glass test --timeout-ms N` (0 means no limit). A test over the limit fails with the new code **T0004**, located where it was running, with its stack trace. The VM checks the deadline every 65,536 instructions and bounds every idle wait by it. Under the test scheduler, a blocking call still runs synchronously, so the interleaving is unchanged, but it runs on a helper thread with the VM waiting up to the deadline. A read whose peer is another task of the same test now fails with T0004, and a note explains why, instead of hanging. The limit uses real time, not the test's virtual clock.
2. **`b[i] = v` and `b[i] op= v` on `Bytes`** lower to a new mutating intrinsic, `Bytes.set`. It panics with R0003 out of range and R0013 outside 0..=255, and keeps value semantics (copy-on-write).

**Why:** An agent's loop must always terminate with a diagnostic. Bytes assignment was accepted by the checker, so the program was valid Glass, and an internal error is never acceptable.

**Trade-offs:** The deadline check costs one decrement per instruction on the VM. A legitimately slow test needs `--timeout-ms`. A helper thread blocked in a call that timed out is abandoned until the process exits.

**Revisit if:** tests need to exercise real client and server pairs. That would mean an opt-in, non-deterministic test mode.

## ADR-225: `fs.size`

**Status:** accepted

**Context:** Writing `examples/dir_walk.gls` showed that `std.fs` had no way to ask a file's size, so a directory report had to read every file into memory to measure it.

**Decision:** Add `fn size(path: String) -> Result[Int, FsError] uses fs`: a file's length in bytes, following symlinks; `NotFound` when missing, `Other` for a directory. It needs the same `fs` read grant as `read_bytes`.

**Why:** It's the one metadata query a file-processing program routinely needs, and it costs a single line of the system-prompt listing. Modification times, permissions and the like stay out until a task needs them.

## ADR-226: The Linux OS sandbox

**Status:** accepted

**Context:** The capability ADR requires an OS backstop configured from the same grants as the runtime checks, in case a compiler bug breaks memory safety in untrusted code. It didn't exist.

**Decision:** `crates/glass_sandbox` locks the process down once, before any thread starts:
- **Landlock** (probing the ABI) for file read/write/exec under the granted paths, TCP connect/bind ports, UDP restricted to DNS where the ABI allows, and scoped signals and abstract sockets.
- **seccomp-bpf** returning `EPERM` (never kill), so the runtime's precise errors still come first. It blocks IP sockets without a net grant, `execve` without a proc grant, and always-dangerous calls: ptrace, `process_vm_*`, kexec, modules, mount, bpf, perf, io_uring, keyrings, userfaultfd, namespaces and TIOCSTI.

The read-only system allowlist is the shared libraries, `ld.so.cache`, `/dev/{null,urandom,random}` and `/proc/self`. Name-resolution files are added with a host grant, and certificate stores with an outgoing net grant. A grant path that doesn't exist yet is widened to its nearest existing parent, so the OS layer never refuses what the runtime allows. On older kernels it applies what exists and the `LockdownReport` says what wasn't enforced. macOS isn't enforced yet (an honest stub).

`glass check --allow ... --json` lists grants, with `"unbounded": true` for a `proc` grant when an outgoing net grant exists, an fs grant was widened, or no OS sandbox is available.

`glass run` and native binaries lock down at startup. VM tests don't (per-test temp roots are created later and Landlock can't add rules); native tests lock down inside each per-test child.

**Why:** O4 (safety), with the runtime layer still giving the good errors (O2).

**Trade-offs:** Hostnames aren't checked at the OS layer; widened paths and `proc` grants can exceed the runtime grants. Child processes inherit the whole environment regardless of `env` grants (documented in the guide).

**Revisit if:** Seatbelt is implemented, Landlock gains host rules, or child processes should get only granted environment variables.

## ADR-227: Panic traces keep the first 20 and last 10 frames

**Status:** accepted

**Context:** A stack overflow from 100M-deep recursion produced a VM panic report of about 97 MB, and the native runtime's symbolizer grew past 4 GB walking about 30M frames, which got a whole test run OOM-killed. A trace that long helps nobody, human or model.

**Decision:** Panic reports (VM and native) keep the 20 innermost frames and the 10 outermost, and replace the rest with `... N frames omitted ...`. The JSON report carries `omitted: N`, and frame indices stay real, so the tail still says how deep it was. Native test children also run under `setrlimit` limits in the differential harness.

**Why:** O2: the innermost frames locate the bug, the outermost show how the program got there, and the count says it's runaway recursion. Bounded output also keeps `--json` usable by agents.

**Trade-offs:** A bug in the middle of a deep, legitimate recursion loses frames. Raise the limits if that comes up.

**Revisit if:** users ask for the full trace (an opt-in flag).

## ADR-228: Parser recovery is tested against damaged programs

**Status:** accepted

**Context:** The audit found an infinite loop: statement recovery used `peek()`, which reports a `}` or end of input on a new line as `Newline`. Recovery then lost track of nesting and never stopped. Editors and `glass check` hung on some half-typed files (O3 requires every half-edited file to parse).

**Decision:** Statement recovery looks at the real token kind. `crates/glass_syntax/tests/mutations.rs` damages every example program (a deletion or an insertion every 41 characters, over 1,000 cases) and requires each damaged copy to parse within 5 seconds on a watchdog thread. It catches the original bug.

**Why:** Hand-written recovery has many paths. Bounded random damage tests them more cheaply than a fuzzer and runs in CI in about 2 seconds.

**Trade-offs:** It's deterministic, so it only explores the damage it generates. A coverage-guided fuzzer would find more.

**Revisit if:** a hang or panic is found that this doesn't cover. Add its case and consider `cargo fuzz`.

## ADR-229: Diagnostic fixes from the Phase 9 audit

**Status:** accepted

**Context:** An audit of the toolchain against the spec found promised diagnostics that didn't exist, `--fix` producing broken code, and cascades.

**Decision:**
- **Struct literal in a condition head** (ADR-200's promise): one E0005, "a struct literal in an `if`, `while`, `for` or `match` head needs parentheses", with the parentheses as a certain fix. The parser treats `{` after a type-like name in a head as a literal when it starts `field:`, or when another `{` follows its matching `}` on the same line.
- **Habits the language reference lists:**
  - `f"..."` gets E0008 with removing the `f` as a certain fix; the `{name}` inside still gets E0007.
  - `lambda x: e` gets E0008 and is rewritten to `fn(x) =>`.
  - `sys.argv`, `os.Args` and `process.argv` get E0101 explaining that arguments are `main`'s parameter. The fix to `args` is only a "maybe", because `args` excludes the program name.
  - `std.json.x` gets E0101 explaining that modules are named by their last segment, with `json.x` (and the import, if missing) as a certain fix.
- **Conflicting fixes:** a name used only inside a mistaken interpolation (E0007) counts as used, so the unused-binding fix (`_name`) can't conflict with the interpolation fix.
- **Cascades:**
  - `a < b < c` reports only E0016.
  - A list never closed before the enclosing `}` reports only E0006, and the next line is the next statement.
  - A map or set whose key type isn't hashable is reported once, and its type becomes the error type.
  - A lambda with the wrong number of parameters is one E0201.
  - `::` after `std` reports only E0008.
- **`requires` among a struct's fields** (a mistake made while writing `examples/repos.gls`) gets one E0005 with a certain fix moving it into the header, instead of "keywords can't be used as names". The invariant still counts.
- **Format specs** (`"{x:.2f}"`, `"{n:>4}"`, `"{n:05d}"`, Rust's `"{x:?}"`, C#'s `"{x:F2}"`) are mistaken interpolation too. Without this, removing an `f` prefix left a string that printed literally with no diagnostic. E0007 translates the spec:
  - width, fill and alignment become `pad_left`/`pad_right`, as a certain fix;
  - precision becomes `to_fixed(n)`, as a "maybe" fix, since it needs a Float and the parser can't know the type;
  - signs, exponents, centering and grouping get the plain `${x}` as a "maybe" fix, with a note on formatting methods.
- **Fix display:** deletions aren't shown, and a multi-line replacement is shown on one line.
- **Unconstrained type variables fall back to `()`**, as in Rust, instead of the error type. This covers the `T` of a `panic(...)` whose value is discarded. Before, any `if c { panic("...") }` reached lowering with an error type; the typed-output test found it. An unresolved binding still gets E0302 and keeps the error type.

**Why:** O2: one root cause, one diagnostic, and `glass check --fix` must only make code better.

**Trade-offs:** More special cases in the parser and checker, each covered by a snapshot test.

**Revisit if:** the AI benchmark shows a habit we don't catch.

## ADR-230: The VM moves a list or string into a concatenation at its last use

**Status:** accepted

**Context:** The audit found `xs = xs + [i]` quadratic on the VM: 80,000 appends took 19 s. The lowering reads named locals as copies, so during the concatenation the register still held the list, its reference count was 2, and every append copied the buffer. Strings had the same problem, only faster.

**Decision:** The VM compiler runs a backward liveness pass. A concatenation whose left operand is a local that dies at that instruction takes the value, so a unique buffer grows in place. It never moves a `var self` receiver (written back on return) or a local that is also the right operand. `xs + [i]`, `s + piece` and `m.update(k, fn(g) => g + [i])` are now linear (80,000 appends take 0.01 s). A test counts buffer copies (`glass_vm::vm::concat_copies()`) and requires zero for five idioms. Value semantics are unchanged; a test checks that copies taken before an append keep their value.

Two runtime details settled at the same time:
- `cli.parse --help` shows the `///` docs of the struct and its fields. Lowering now carries type, field and variant docs into the IR.
- Show writes a quoted `'` char as `'\''` and NUL as `\u{0}`. Every shown string and char lexes back to the same value, which a test checks.

**Why:** O5 (performance). The idiomatic way to build a list must not be the slow way.

**Trade-offs:** Only concatenation moves at last use. `var h = g; h.push(x)` inside a lambda, and `acc = f(acc, x)`, still copy.

**Revisit if:** profiles show those patterns. General last-use moves in the lowering would cover them.

## ADR-231: `glass run --json` shares stdout with the program

**Status:** accepted

**Context:** `glass run --json` must report compile errors and panics as Diagnostic objects, but the program's own output is also on stdout. Any choice affects programs that pipe their output.

**Decision:** The program's stdout and stderr are passed through untouched. Glass's own records (diagnostics, error objects) are JSON Lines on stdout. Consumers skip lines that aren't JSON objects with a `code` field (`schemas/run.json`, `schemas/README.md`). The exit status separates the cases: 1 for a check failure or `main` returning `Err`, 101 for a panic, 2 for an internal error. An agent that needs clean separation runs `glass check --json` first, then `glass run` without `--json`, and reads the panic from stderr.

**Why:** Programs must behave the same under `glass run`, whatever flags the toolchain gets (O2, P4). Wrapping their output in JSON would break pipes, and moving Glass's records to stderr would mix them with the program's stderr instead.

**Trade-offs:** A program that prints diagnostic-shaped JSON lines can confuse a careless consumer.

**Revisit if:** agents in the benchmark misread `run --json` output. A `--report FILE` flag that writes Glass's records to a separate file would fix it.

## ADR-232: Native code goes through LLVM IR text, hand-written LLVM-C bindings and a Rust runtime library

**Status:** accepted (amends ADR-133, which names `inkwell`, and ADR-138 on the linker)

**Context:** Phase 10. ADR-138 makes LLVM the only native backend. The phase brief rules out `llvm-sys`, and `inkwell` is built on it. The code generator also has to be testable on machines without LLVM, and the runtime it calls (allocation, strings, collections, panics, the scheduler) needs a home.

**Decision:**
- `glass_codegen` writes LLVM IR as text in plain Rust. With the default `llvm` feature, 33 hand-declared LLVM-C functions (`llvm.rs`) parse it, verify it, run the new pass manager (`default<O1>` for dev builds, `default<O3>` for `--release`) and emit an object file. `build.rs` runs `llvm-config`, requires 22.x and links the `LLVM-22` shared library.
- The runtime is a Rust crate, `glass_rt_native`, built as a static library by `glass_codegen`'s `build.rs` (a nested `cargo build`: release, LTO, `panic=abort`). Executables are linked with `cc` (`GLASS_CC` overrides it) against it and the C libraries Rust's std needs, with `--gc-sections`.
- Without the `llvm` feature, `glass build`, `run --native` and `test --native` exit 2 with "built without LLVM".

**Why:** IR text is plain data: unit tests check it without LLVM, and a miscompile can be read and diffed (O1, O2). Hand-written bindings cover only what Glass uses. A Rust runtime is memory-safe where it enforces capabilities (O4) and can link the existing `glass_runtime` and `glass_vm` code (ADR-233).

**Trade-offs:** Printing and reparsing IR text costs some compile time, which is small next to optimization. The bindings have to follow LLVM-C changes by hand. `glass` needs `libLLVM-22.so` at run time, which bends the one-static-binary rule (ADR-097), and linking needs a `cc` driver instead of a bundled `lld`.

**Revisit if:** glass ships to machines without LLVM 22 and a C toolchain (then link LLVM statically and bundle `lld`), or LLVM-C changes break the bindings more than once per LLVM release.

## ADR-233: The native runtime reuses `glass_vm` and `glass_runtime` so results match the VM

**Status:** accepted (amended by ADR-247 for `json.decode`)

**Context:** Native code has to produce byte-identical output to the VM (PROMPT.md §9.2) for files, HTTP, JSON, CSV, `cli.parse`, regexes, time, random and property tests. Writing each of these a second time would give the two engines two implementations to keep in agreement.

**Decision:** `glass_rt_native` links `glass_runtime` (the effect implementations, with TLS for `https`), `glass_sandbox`, and `glass_vm` for its value types, `Show`, the type-directed codecs (`json`, `csv`, `cli`), the result values the stdlib builds, and the property-test runner. Native values are converted to `glass_vm` values and back where these are used (ADR-234, ADR-235). To share code without duplicating it, `glass_vm` gained:
- `host.rs`: the result values both engines build (`HttpError`, `NetError`, `Request` and `Response` values, and so on);
- `codec::CliOutcome`;
- public entry points for its intrinsics;
- `proptest::run_test_with(host, ...)`, the test runner with calls into Glass behind a `TestHost` trait.

**Why:** One implementation of each behavior means native and VM can't drift, and differential tests (ADR-140) compare engines rather than reimplementations (O1). Error messages and failure reports are the same text (O2).

**Trade-offs:** Native executables are about 5 MB, because they carry the VM's codecs and the TLS stack. JSON, CSV and `cli.parse` convert between representations, which costs time and memory that a native codec wouldn't. The runtime depends on the VM crate.

**Revisit if:** a §10.2 program that uses these codecs (json, csv_groupby) misses its Go target because of conversion, or binary size becomes a user complaint. In either case, give that codec a native implementation and keep the VM's as the oracle.

## ADR-234: Effects and the type-directed stdlib reach the runtime through one bridge call

**Status:** accepted

**Context:** About a hundred stdlib intrinsics perform effects or depend on types (fs, env, proc, http, net, time, random, json, csv, cli, regex). Giving each one its own native ABI would mean a hundred hand-written conversions to get wrong.

**Decision:** Code generation inlines strings, lists, maps, sets, `Bytes`, `Atom`, tasks and `par_map` natively. It also calls a few hot effects directly: `time.sleep`, `random.int`, `random.float` and `time.unix_ms`. Every other intrinsic compiles to `glass_rt_intrinsic(index, argv, types, n, ret, out, site)`, with its operands spilled to memory alongside their type ids. The runtime:
1. converts the operands to `glass_vm` values;
2. checks the capability, giving the VM's R0009 message;
3. calls the same `glass_runtime` function the VM calls, on a helper thread if it blocks and other tasks could run (ADR-236);
4. builds the result with `glass_vm::host` and writes it back as a native value.

A constant whose type comes from its context (an empty collection or `None`) is passed with a stand-in type, since its conversion doesn't depend on the element type.

**Why:** One calling convention covers the whole effect surface (O1). Capability checks live in one place on the native side (O4, P7).

**Trade-offs:** Every bridge call converts its arguments: a regex match per line copies the line into a VM string. An effect call costs more than a direct native call would.

**Revisit if:** a §10.2 program spends more than 10% of its time in bridge conversions (regex_log, json). Then give that intrinsic a direct entry point, as `random.int` already has.

## ADR-235: Executables embed their type table for the runtime's conversions

**Status:** accepted

**Context:** The bridge, the codecs and the property-test runner work on `glass_vm` values (ADR-233). They need a program's types and the native layout of each type at run time, including the types of test inputs and the functions the runner calls.

**Decision:** An executable that needs them embeds `@glass.reflect`, which holds:
- the program's type table, with the same ids as the IR;
- the native layout (size, field offsets, enum payloads, boxed variants) of every type the runtime converts;
- the property tests;
- call entries (thunks that take owned arguments) for the functions the runtime calls: tests, `requires` filters, invariants;
- closure thunks for the function values it calls.

`glass_codegen/src/typeblob.rs` encodes the blob and `glass_rt_native` decodes it; the same file is compiled into both crates, so the format has one definition. The set of converted types is computed as a fixpoint over these functions' parameters, results and closures. `Reflect::to_value` and `write_value` convert by type, and `drop_at` frees a native value by type.

**Why:** It is the narrowest bridge between native layouts and the VM's code (O1). It is internal to the runtime: Glass programs still have no reflection (P4).

**Trade-offs:** Binaries carry the blob. Conversions copy rather than share.

**Revisit if:** the codecs get native implementations (ADR-233's revisit condition), which would leave only tests needing the blob.

## ADR-236: Native tasks run M:N on pinned coroutines, and reference counts go atomic only while tasks run in parallel

**Status:** accepted (deviates from ADR-096 and ADR-144; see Trade-offs)

**Context:** `scope`, `spawn`, `par_map`, `Atom` and the servers must run natively, and the §10.2 parallel programs (par_map, shared_map_scan, http_json) need real threads. Generated code counts references with plain arithmetic. ADR-144's scheme makes counts atomic only for what tasks share, through scope-borrowed captures and lazy "share" marks, which needs an escape analysis the backend doesn't have yet.

**Decision:**
- **Workers.** Tasks are stackful coroutines: 16 MiB reserved per task, committed lazily, with a 64 KiB guard. The Glass thread is worker 0, and its own stack is the root task. Under `glass run` and in built executables, one more worker per core (`GLASS_RT_THREADS` overrides the count) starts at the first `spawn`.
- **Scheduling.** A task runs on the first worker that picks it up and never migrates, so thread-local state (allocator caches, the VM values the bridge builds) never moves under running code. New tasks wait in a shared queue; resumed tasks go to their own worker's queue. An idle worker sleeps on a futex.
- **One scheduler lock.** It is held across each context switch (the task that resumes releases it), and Glass code runs without it.
- **Blocking effects** run on helper threads and park only the calling task. `time.sleep` parks it on a timer. When nothing else could run, the call runs inline.
- **Atomic counts.** `glass_rt_mt` is set before a task first becomes runnable on another worker. The root task clears it when no task is left. In a program that can start tasks (one with a `scope`, a `par_map` or a server), every count change loads the flag and branches: an atomic increment (monotonic) or decrement (acq_rel) when set, plain arithmetic otherwise. Programs that never start a task get plain counts with no check. The runtime's own count changes check the same flag. Uniqueness checks stay plain loads: a holder that sees a count of 1 is the only holder.
- **`glass test`** runs one worker, which picks the next task at random (seeded) at every spawn, effect and blocking point, on a virtual clock (ADR-095). The flag is never set, so test executables use plain counts.
- **`Atom`** is a spin lock in the cell (free, held, poisoned). An update whose function panics poisons the cell until the next `set`, as on the VM.
- **`par_map`'s default `max_tasks`** is the worker count, as §4.12 says. Under `glass test`, or with one worker, it is the VM's 8. The results are the same either way.
- **Output.** Stdout and stdin are locked only while the flag is set.

**Why:** O5. With 16 threads, par_map runs in 0.71 s against Go's 0.85 s, the 4M-entry shared_map_scan in 0.42 s against 0.52 s, and http_json in 3.4 s against 3.0 s. Pinning and a single lock kept the switch to M:N small and easy to check, and every value that two threads might touch is counted atomically (O1, no data races). Tests stay deterministic (P8).

**Trade-offs:**
- Against ADR-096, there is no work stealing: a resumed task waits for its own worker even if another is idle. There is no epoll either: each in-flight blocking call holds a helper thread.
- Against ADR-144, while any task runs, every count change in the process is atomic, not just changes to shared values. A program that starts tasks pays a load and a well-predicted branch per count change even when it runs alone. The branch also blocks some LLVM optimizations: fannkuch ran 25% slower when every program carried it, which is why programs without tasks are compiled without it.
- One global lock serializes scheduling decisions.
- Uniqueness checks read counts that other threads may be changing atomically. On x86-64 a racing read can only see a higher count and make an unnecessary copy, but in LLVM's memory model it is a data race.

**Revisit if:** a §10.2 parallel program falls behind Go, a server needs more than about 1,000 concurrent blocking calls, or ADR-096's gate (10,000 tasks blocked on sleep or I/O in under 200 MB) fails natively. The first condition already holds for http_json, which trails Go by about 13% (within §10.2's 1.5× limit). Its time goes to the thread per connection and the helper threads, so an epoll reactor comes first. Work stealing with migration at blocking points and ADR-144's per-value sharing follow. *(Update, ADR-254: the gap came from the client closing first, not the threads. With that fixed, http_json takes half of Go's time, and the reactor is deferred.)*

## ADR-237: `glass test --native` runs the VM's test runner, one process per test

**Status:** accepted (amends ADR-147 for native tests)

**Context:** A failing native test must report exactly what the VM reports: the cases tried, edge cases, the shrunk counterexample, power-assert values and panic traces (PROMPT.md §9.2). Native code doesn't unwind (ADR-242, ADR-245).

**Decision:**
- `glass test --native` compiles one test executable per file. It runs `EXE K SEED` once per test, each in its own process, with the test's temporary root in `GLASS_RT_TEST_ROOT` and a record file on descriptor 3 (`GLASS_RT_RECORD_FD`).
- The executable locks itself down, with the test root writable (ADR-244). It then runs `glass_vm::proptest::run_test_with` with a native `TestHost`: each call into Glass (the test body, a `requires` filter, an invariant) runs as a task, so a panic fails that case instead of ending the process. Generation, shrinking and reports are the VM's code.
- The outcome is one JSON record: `{"report": {...}}`, or `{"panic": {...}}` from the fatal path (a stack overflow, `exit`). The CLI turns it into the same text and JSON as a VM run. `--timeout-ms` kills the child (T0004).
- Test executables don't count leaks, because a failed case abandons what its task held (ADR-245).

**Why:** Identical failure reports from both engines (O2), with one test runner to maintain (O1). Each seed replays exactly (P8).

**Trade-offs:** A process start per test, of a few milliseconds. Property-test inputs are built as VM values and converted. A panic doesn't unwind: the case's task is abandoned, and the process ends after one test, which bounds what it leaks.

**Revisit if:** native test runs of a project with 1,000 tests take more than twice as long as VM runs.

## ADR-238: Native value layout

**Status:** accepted (settles ADR-207's open string size)

**Context:** §9.1 item 3 asks for unboxed, inline data. ADR-207 left the inline string size (16 or 24 bytes) to Phase 10.

**Decision:**
- **Scalars:** `Int` is `i64`, `Float` is `double`, `Bool` is `i1`, `Char` is `i32` and `()` is `i8`.
- **Structs and tuples** are inline. **Enums** are `{i32 tag, payload}`, with recursive variants in counted boxes `{rc, fields}`.
- **`String`** is 16 bytes, passed in two registers. Up to 15 UTF-8 bytes are stored inline, with no allocation and no count. Longer strings point to a counted object holding the byte length, the character count and an ASCII flag. A slice of it shares the parent's bytes.
- **Character positions** in a long non-ASCII string come from a cursor in its object (the last position looked up and its byte offset) while one thread runs Glass code, and otherwise from an index with one entry per 64 characters, built on first use. Either way, walking a string with `slice(start: i, end: i + 1)` costs O(1) per step. A slice of up to 15 bytes is built in registers. `==` and ordering between two inline strings are compiled inline as word comparisons.
- **`List`** is one counted block `{rc, len, cap, items...}` with items inline. The empty list is a static object that is never freed. **`Map`** and **`Set`** are pointers, null when empty.
- **Function values** are `{code, env}`, with `env` a counted `{rc, drop_fn, captures...}`.
- **`Bytes`** is a list block with 1-byte items, so it shares the list code.
- **`Regex`, `Conn` and `Instant`** are counted boxes around the VM's handle, so the bridge passes them through unchanged. While tasks run in parallel, each conversion gets its own copy of the handle (a `Regex` shares its compiled program), because the VM's `Rc` count isn't atomic.
- **`Atom`** is a counted `{rc, type, lock, value}`. Tasks and scopes are unmanaged pointers owned by their scope.

**Why:** §9.1 item 3 and O5. A 16-byte string travels in two registers through the C ABI, and most CSV fields, JSON tags and map keys fit in 15 bytes. csv_groupby beats Go and Rust. The cursor, the register-built slices and the inline comparisons took tokenizer from 1.98 s to 0.63 s.

**Trade-offs:** Strings of 16 to 22 bytes allocate; a 24-byte value would have kept them inline. The 24-byte variant wasn't measured. The cursor and the index make a string object 72 bytes before its text.

**Revisit if:** a §10.2 string-heavy program misses its target with many 16- to 22-byte strings (ADR-207's condition).

## ADR-239: Perceus reference counting from liveness, with inferred parameter conventions

**Status:** accepted

**Context:** §9.1 item 4 asks for precise reference counting with borrow inference and in-place updates.

**Decision:**
- Counting is planned from liveness on the IR. A value is released at its last use. A consuming use that is the value's last use moves it instead of adding a reference. Reads of parts (fields, items) are borrowed aliases with no count.
- Each function's parameters are inferred owned or borrowed from whether its body consumes them, and callers follow that convention.
- A collection whose count is 1 is updated in place (`push`, indexed stores, `Map.update`, concatenation at its last use).
- Intrinsics borrow their operands, except those that store or return them. `push`, `insert`, `update` and `fold` take their value. `sorted` and `sorted_by` take their list, so a list that dies at the call is sorted in place when nothing else holds it. On sort_records this cut peak memory from 1.41 GB to 0.61 GB and time from 2.95 s to 2.67 s. Sorting sorts an index array (32-bit when it fits), then permutes the items in place.

**Why:** §9.1 item 4 and O5: no tracing GC, no pauses, and deterministic freeing.

**Trade-offs:** Perceus reuse tokens (building a new cell in the memory of one just dropped) aren't implemented; the allocator's free lists make drop-then-allocate cheap instead. Uniqueness checks are still made at every store rather than hoisted out of loops (ADR-148, §9.1 item 12).

**Revisit if:** profiles of §10.2 programs show allocation after a same-sized drop, or per-store uniqueness checks, as a measurable share of the time (nbody is the candidate).

## ADR-240: The native allocator: thread caches, central lists and orphaned heaps

**Status:** accepted (implements ADR-206)

**Context:** ADR-206 requires a thread-caching size-class allocator with cheap cross-thread frees. Real threads (ADR-236) and the HTTP server's thread per connection showed two problems. Memory allocated on one thread and freed on another accumulated on the freeing thread: http_json peaked at 275 MB, against Go's 18 MB. A thread that exited stranded its 4 MiB chunk. Leak counting also has to see every thread.

**Decision:** `glass_rt_native::alloc` is the allocator for generated code and the Rust global allocator of the runtime.
- **Size classes:** multiples of 16 bytes up to 1 KiB, then four classes per power of two up to 256 KiB. Larger blocks are mapped directly and grown with `mremap`.
- **Thread caches:** each thread owns its free lists and a bump region carved from 4 MiB chunks. Frees are sized, so blocks have no header.
- **Central lists:** a block freed on another thread joins the freeing thread's list. When a list exceeds about 64 KiB of blocks (8 to 1,024 blocks), it moves whole to a central list for its class. A thread with an empty list takes one from there before carving new blocks.
- **Orphaned heaps:** when a thread exits, its lists and the rest of its chunk go to a pool that the next new thread adopts.
- **Leak counting:** `GLASS_RT_LEAKS` counts live blocks globally with one atomic counter (only when set). It excludes the blocks each worker thread keeps for its lifetime.

**Why:** ADR-206 and O5. binary_trees runs at 0.25× Go. With central lists, http_json peaks at about 15 MB (Go: 18 MB) at the same speed.

**Trade-offs:** Memory in size classes is never returned to the OS. The central lists use a spin lock per class.

**Revisit if:** a long-running server's resident memory keeps growing after its load peak, or the central lists' lock shows up in a profile.

## ADR-241: Dev builds favor traces and compile speed; release builds keep every safety check; binaries target generic x86-64

**Status:** accepted

**Context:** `glass run --native` and `glass test --native` must give complete panic traces like the VM's. `glass build --release` must be fast without dropping the checks objective 1 requires (§9.1 item 12). Binaries are copied between machines.

**Decision:**
- **Dev builds** (`run --native`, `test --native`, `build` without `--release`) optimize at `default<O1>`. They mark Glass functions `noinline` and keep frame pointers, so every Glass call is a frame in the trace.
- **Release builds** optimize at `default<O3>` with inlining. They keep overflow, bounds, `requires` and invariant checks. By default they skip `ensures` (ADR-074; `--contracts` overrides it).
- **Target:** code targets generic x86-64. `GLASS_TARGET_CPU=native` opts in to the host CPU.

**Why:** Dev builds serve O2: every frame is reported. Release builds serve O5 without giving up O1. A binary built on one machine runs on any x86-64 machine.

**Trade-offs:** Dev builds are slower than release builds. Generic x86-64 gives up AVX2 vectorization.

**Revisit if:** a §10.2 program's gap to Rust or C comes from instruction-set features. Then consider an x86-64-v3 default with a fallback.

## ADR-242: Native panic traces come from a bounded unwinder walk and a function table

**Status:** accepted

**Context:** A native panic must print the VM's report, trace included (ADR-227), without symbolizing an unbounded stack. Symbolizing 30 million frames of a 100M-deep recursion once grew past 4 GB.

**Decision:**
- Generated Glass functions go in section `glass_text`, and codegen emits a table of their addresses and names (`@glass.fntab`). This works on stripped binaries.
- On a panic, the runtime walks the stack with `_Unwind_Backtrace` and stops after 4,096 frames. It names each frame from the table and skips non-Glass frames.
- A complete walk is reported as the VM reports it: the innermost 20 frames, `... N frames omitted ...`, then the outermost 10.
- A walk that stops early (runaway recursion) prints the innermost 20, then `... more frames omitted ...` and `main`.
- Stack overflow is caught by a guard-page handler and reported as R0012.
- Test reports carry the frames as structured data, so failing-test output matches the VM's.

**Why:** O2 with bounded cost: a 100M-deep recursion reports R0012 in milliseconds.

**Trade-offs:** A trace with more than 4,096 Glass frames doesn't state its exact depth. Frames have no argument values (the VM shows them in dev builds, ADR-059).

**Revisit if:** users need exact depths or argument values in native traces.

## ADR-243: List headers and Glass values are separate alias classes

**Status:** accepted

**Context:** In early native fannkuch, every store to a list item made LLVM reload the list's length and count, because both are `i64` in memory that might alias.

**Decision:** Generated code tags its memory accesses for type-based alias analysis. List headers and object counts are in one class, and Glass values (locals, fields, items, map entries) are in another. Accesses that may be either stay untagged. Collection locals are never passed to the runtime by address, so they don't escape.

**Why:** O5. Together these cut fannkuch from 186 ms to 134 ms. Value semantics guarantee the property (§4.3, ADR-146).

**Trade-offs:** Wrong tags would miscompile silently. The corpus and release-build differential tests guard against this.

**Revisit if:** a differential test fails only at `-O3`.

## ADR-244: Native binaries carry their grants and lock themselves down

**Status:** accepted

**Context:** The first native backend rejected every effect except `io` (E0920), because native binaries had no grants and no OS sandbox. Native code must enforce the same capabilities as the VM, with the same errors and the same OS backstop (ADR-226).

**Decision:**
- `glass build --allow ...` checks the grants (E0904, as `glass run` does) and bakes them, plus `--seed`, into the executable as a JSON configuration. `glass run --native --allow ...` and `glass test --native --allow ...` bake them into the temporary executable.
- At startup, `glass_rt_start` builds the capabilities from the baked grants. It then calls `glass_sandbox::lockdown(&caps, &LockdownOptions::default())` before any thread starts, and on failure prints `glass: {error}` and exits 2.
- Test executables add the per-test root to `extra_write`. VM tests still don't lock down (ADR-226).
- The runtime checks capabilities in the effect bridge (ADR-234), so a denied effect panics with the VM's R0009 message.
- A built binary takes no grant flags at run time: its arguments all go to `main`.

**Why:** P7 and O4: a native binary can do only what it was built to be allowed to do, with the runtime's precise errors first (O2) and the OS layer behind them.

**Trade-offs:** Changing a binary's grants means rebuilding it. The grants can be read from the binary (they aren't secret, and shouldn't be).

**Revisit if:** deployments need different grants per run from the same binary. Then add a run-time grant file that can only narrow the baked grants.

## ADR-245: A task that panics or is cancelled doesn't release what it held

**Status:** accepted

**Context:** Native code has no unwinding tables or landing pads (ADR-147). When a task panics, or is cancelled and stops at an effect call or `join` (ADR-091), the values its frames own have no code path that releases them.

**Decision:** The scheduler abandons the task's coroutine. It frees or pools the stack, records the panic for the scope (which cancels the siblings and re-raises it), and releases neither the values the task's frames held nor its function value (the captures). A `Conn` held only by an abandoned frame stays open until exit; the servers close the connections they handed out themselves.

**Why:** O5: no landing pads in hot code (ADR-147), and a panic is a bug report (O2) that usually ends the program or the test anyway.

**Trade-offs:** A long-running program that cancels tasks repeatedly (early `return` from a scope in a loop, or a server whose handlers panic) leaks what those tasks held each time. That includes file and socket handles. Test executables don't report leaks for this reason (ADR-237).

**Revisit if:** a long-running server's memory or descriptor count grows with cancellations. Then emit cleanup landing pads, or track each task's owned roots so that cancellation can release them.

## ADR-246: What the native backend still rejects (E0920)

**Status:** accepted (supersedes the first native backend's list of unsupported effects)

**Context:** The first native backend rejected `Bytes`, every effect except `io`, `json`, `csv`, `regex`, `cli`, concurrency and property tests with E0920 ("the native backend doesn't support X yet", with the location and a suggestion to use the VM). The rule is that unsupported constructs fail clearly and never miscompile.

**Decision:** Every construct of a program that `glass check` accepts now compiles natively. That covers the whole stdlib, grants (ADR-244), concurrency (ADR-236) and property tests (ADR-237). E0920 stays as a guard for IR that a checked program never contains:
- a function without a body, or a block without a terminator (lowering produces these only after errors that `glass check` reports first);
- a `var self` method used as a function value (the checker rejects method values, E0103);
- an intrinsic the backend doesn't know (a stdlib addition that the backend predates).

**Why:** O1: a gap in the backend must fail at build time with a location, never at run time. O2: the message names the feature and suggests `glass run` on the VM.

**Trade-offs:** None for checked programs. The guard costs a branch in the code generator.

**Revisit if:** any program that passes `glass check` gets E0920. That is a backend bug, so add it to the corpus.

## ADR-247: Native `json.decode` builds common shapes directly; the VM's decoder handles the rest

**Status:** accepted (amends ADR-233)

**Context:** ADR-233's revisit condition fired on json. Through the bridge, `json.decode` copies the 100 MB text into a VM string, parses it into a JSON tree, converts the tree into VM values, and converts those into native values. The program ran 2.15× slower than Go and peaked at 1.95 GB against Go's 297 MB.

**Decision:** `glass_rt_native::jsonfast` decodes from the native string straight into native values when the target is built from `Int`, `Float`, `Bool`, `String`, `List`, `Option`, and structs that have no invariant, no field default and at most 64 fields.
- **Two passes.** The first pass checks syntax and shape by the VM parser's rules, allocates nothing, and records each list's length. The second pass allocates each list once, at its final size, and fills it.
- **Fallback.** Anything the fast path doesn't handle sends the call down the bridge to the VM's decoder, which returns the same value or the exact error. That covers any syntax or shape error, a repeated field key, an escaped object key, a number that needs converting (`8.0` into an `Int`), nesting deeper than 256 levels, and every other target type.
- **Tests.** The corpus program `json_decode.gls` exercises both paths, and the differential tests compare its output with the VM's in dev and release builds.

**Why:** O5: json now runs in 468 ms at 204 MB peak, against Go's 999 ms and 297 MB. O1 and O2: every error still comes from one implementation, so error messages can't drift. The fast path only accepts input the VM would decode without error, and the corpus checks that the values it builds match.

**Trade-offs:**
- There are now two decoders to keep in agreement on the subset the fast path accepts.
- Input with an error is parsed twice: the fast path gives up, then the VM parses it again.
- Enums other than `Option`, maps, sets, tuples, `Bytes`, `json.Value` and `json.encode` still go through the bridge.

**Revisit if:** a program decodes large documents into maps, enums or `json.Value`, or `json.encode` shows up in a profile. Widen the subset and keep the VM's decoder as the oracle.

## ADR-248: Counting into a map looks the key up once

**Status:** accepted (implements ADR-149's "hash the key once" in native code)

**Context:** Models count with `counts[w] = counts.get(w).unwrap_or(0) + 1`, the guide's idiom, and ADR-149 promises that such a get-then-set pair hashes the key once. The first native backend compiled it literally: two runtime calls, each hashing the key and probing the table. k_nucleotide, which does nothing else 87 million times, ran 3.4× slower than Go, and word_freq trailed Rust for the same reason.

**Decision:**
- **Fusion.** The code generator recognizes `m[k] = m.get(k).unwrap_or(d)`, optionally with one arithmetic step before the store, when `m` is a local map with `Int`, `Float` or `Bool` values, `d` is a constant, and nothing else runs between the `get` and the store. The `get` finds the key's slot, inserting `k` with `d` when it's missing, and the store writes that slot. Nothing can observe the early insertion: only the `unwrap_or` and the arithmetic run in between, and if the arithmetic panics, no code runs afterwards that could see the map.
- **Remembered entry.** Every map remembers the entry its last lookup found, while one thread runs Glass code. A store whose key equals that entry's key (other get-then-store shapes, values that need counting) skips hashing.
- **Hash.** String keys hash with a folded multiply (the 128-bit product's halves XORed, as in foldhash): two multiplications up to 16 bytes. Iteration order doesn't depend on the hash, because maps keep insertion order.

**Why:** O5 with no change to what programs mean (O1). k_nucleotide went from 3.81 s to 1.58 s (Go: 1.11 s), and word_freq from 282 ms to 212 ms.

**Trade-offs:**
- The fusion matches one shape. `m[k] = m.get(k).unwrap_or(0) + m.len()`, a default that isn't a constant, or a map in a struct field are compiled as written.
- The remembered entry costs a word per map and a key comparison on stores that miss it.
- Big maps still take a probe of the index and a visit to the entry array, two cache misses where Go's Swiss table usually takes one. That is the rest of k_nucleotide's gap.

**Revisit if:** another §10.2 program spends its time in map lookups with a shape the fusion misses, or k_nucleotide falls behind 1.5× Go. Next steps: fuse `Map.update` and struct-field maps, and move to a Swiss-table layout with keys next to their control bytes.

## ADR-249: Rust's `loop` and macros are recognized habits

**Status:** accepted

**Context:** Glass borrows Rust's syntax (P1), so models also bring Rust's `loop { }` and macros: `println!("{}", x)`, `format!`, `vec![...]`, `assert_eq!`, `panic!`, `dbg!`. Each gave "unknown name" plus a syntax error, and no fix.

**Decision:**
- `loop { ... }` gets one E0008, with `while true { ... }` as a certain fix. It parses as that loop, so the body is checked normally.
- `name!(...)` and `name![...]` written without spaces get one E0008 each, with the Glass form as the fix:
  - `println!`/`eprintln!` become `print`/`eprint` with the format string rewritten to interpolation: `{}`, `{:?}`, `{0}` and `{name}` become `${arg}`, and specs go through the E0007 translation (ADR-229).
  - `format!` becomes the interpolated string. `vec![a, b]` becomes `[a, b]`. `assert_eq!(a, b)` becomes `assert(a == b)`, which shows both sides on failure.
  - `panic!`, `assert!`, `dbg!`, `todo!` and `unimplemented!` become the same-named functions.
  - A fix is certain only when every placeholder matches an argument and needs no type-dependent method. Otherwise it's a "maybe": `print!` (Glass's `print` always ends the line), precision specs, or unused arguments.
  - A rewrite that keeps the arguments (`vec!`, `dbg!`) parses as the real expression, so checking continues. Others become an error expression, so they don't cascade.

**Why:** O2: one diagnostic per mistake, and `glass check --fix` turns the habit into working Glass.

**Trade-offs:** A small parser module that knows a dozen Rust macro names.

**Revisit if:** the AI benchmark shows another macro or habit recurring.

## ADR-250: `glass fmt` packs short list elements into rows

**Status:** accepted

**Context:** A list that doesn't fit on one line was broken one element per line. Sixteen two-letter strings became 18 lines, which models and humans both find wasteful (feedback from writing the performance suite).

**Decision:** A list literal whose elements are all short literals or names (at most 10 columns each, as in rustfmt) and that has no comments is packed: as many elements per row as fit in 100 columns, with a trailing comma. Other lists keep one element per line. The formatter's document model gains a `FillLine` separator for this.

**Why:** Readability, with the same rule rustfmt uses, which models have seen.

**Trade-offs:** One more layout rule. Diffs of packed lists touch whole rows.

**Revisit if:** packed lists cause merge pain in practice.

## ADR-251: Language feedback from writing the performance suite

**Status:** accepted

**Context:** An agent wrote eight new §10.2 programs in idiomatic Glass and reported what was hard.

**Decision:**
- **No CPU-count function.** `par_map` already defaults to one task per core, and that's the idiomatic way to spread CPU work. Hand-rolled "one task per core" with `spawn` is a Go habit.
- **No `String.char_at(i)`.** Strings index by character, so `char_at` would be O(n) per call on non-ASCII text, and a loop over it quadratic. STDLIB.md now gives the idiom next to `chars()`: call it once, then index the list.
- **No unsigned types or logical shift in v1.** `wrapping_*` and masks cover hashing and generators (P10: no speed-only features without a benchmark gap).
- **In-place sorting is an optimization, not an API.** `xs = xs.sorted_by(key)` on a list nothing else holds reorders it without a copy, on both the VM (the ADR-230 liveness move, extended to `sorted`, `sorted_by`, `reversed` and `unique`, with a copy counter in the tests), and natively for `sorted` and `sorted_by` (ADR-239). The 10M-record sort no longer needs two copies.
- **Documentation:** LANGUAGE.md says a `const` may be a list, map or tuple of literals. The concurrency guide says capturing a value in a task is O(1) (copy-on-write), so tasks can read one large map without copying it.

**Why:** P10 and O5: close performance gaps in the compiler first. O2: document the idiom where a model reaches for a missing function.

**Trade-offs:** `char_at` and CPU count stay unavailable even where they'd be convenient.

**Revisit if:** the AI benchmark shows models repeatedly reaching for them.

## ADR-252: Servers bind first, then serve, on loopback by default

**Status:** accepted

**Context:** `http.serve(port, handler)` and `net.listen(port, handler)` bound 0.0.0.0, so a development server was exposed on every interface. They also couldn't report the port chosen for port 0, and they bound inside the serving call, so a client in another task had to poll or sleep until the server was ready. The performance suite's `http_json` polled a health URL, and `crates/glass_cli/tests/test_timeout.rs` slept 50 ms. Even then, a test couldn't be its own server's client: under `glass test`, blocking calls run inline (ADR-215), so the client's first read blocked the only thread, and the test hung until T0004 (ADR-224).

**Decision:**
- **Bind, then serve.** These replace `http.serve` and `net.listen(port, handler)`:
  - `http.listen(port: Int, host: String = "127.0.0.1") -> Result[Server, HttpError] uses net` binds at once;
  - `Server.port() -> Int` is the bound port, the OS's choice for port 0;
  - `Server.serve(handler: fn(Request) -> Response) -> Result[(), HttpError] uses net` runs a task per request until the task running it is cancelled;
  - `std.net` has the same shape: `net.listen(port, host = "127.0.0.1") -> Result[Listener, NetError]`, `Listener.port()` and `Listener.serve(handler: fn(Conn) -> ())`.
- **Handles.** `Server` and `Listener` are handles, like `Conn`: copies share the socket, which closes when the last copy is dropped.
  - One `serve` at a time per socket; a second one panics (R0013).
  - A `serve` whose scope just ended may still be winding down on its accept thread. The next `serve` waits up to 2 s for it, rather than reporting it as a second `serve`.
- **Grants are unchanged:** `net=listen:PORT`, checked at `listen`. `net=listen:0` allows port 0.
- **The idiom.** A test binds port 0, spawns `serve` in a `scope`, talks to `server.port()`, and leaves the scope with `return`, which cancels `serve`. The T0004 note for a test that waits on a server now gives this advice.
- **Test scheduler (amends ADR-215).** While a test holds a socket it bound, its blocking calls run on the helper pool, as under `glass run`, so its tasks can be that server's clients.
  - The VM counts its live `Server`/`Listener` handles.
  - A native test runs alone in its process, so the native runtime counts the process's bound sockets.
  - Every other test still runs blocking calls inline.
  - With calls in flight, a test's virtual clock waits up to 50 ms for a result before it jumps to the next timer. The native runtime now does this too, as the VM already did.
- **Native fixes the new idiom exposed.** All three predate this ADR:
  - **A cancelled `serve` only stopped accepting.** A task cancelled while it waits is never resumed, so the rest of `serve`'s cleanup never ran: requests still waiting were never answered, and handler connections stayed open. All of it now runs from the task's `on_cancel`: waiting requests get a 500, handler connections close, and the socket stops accepting.
  - **Freeing a task raced with `reap`.** A scope freed a child it had just cancelled while the child's stack was still queued for `reap`. A later task allocated at the same address then lost its stack to the pool, and two coroutines shared one stack (a segfault on the second server of a run). Freeing a task now reaps first, under the lock.
  - **The helper pool could strand a job.** It started a thread only when none was idle, so two jobs submitted together could share one waking thread. A read then blocked while the write it waited for sat in the queue. It now starts a thread whenever queued jobs outnumber idle threads, as the VM's pool does.

**Why:**
- O4 (safe defaults): a server is reachable only from this machine unless the program says otherwise.
- O2: no sleep-and-retry in tests. A model can write a real client test on the first try, with no timing guesswork.

**Trade-offs:**
- The simplest server takes one more call: `http.listen(8080)?.serve(handle)`.
- A test that runs a server isn't exactly replayable. The seed still orders the ready tasks, but the network decides when replies arrive. Tests that bind nothing are unchanged.
- Natively, a cancelled `serve` leaves its handler scope, the tasks still in it and a few small buffers allocated, as any native task cancelled while it waits leaves what its frame owned. A server cancelled once per test or per run won't notice; one cancelled thousands of times in a loop would.
- Renaming breaks programs that use `http.serve` or `net.listen(port, handler)`. There are no published users, so there is no deprecation path.

**Revisit if:** a test that runs a server proves flaky under some seed, or programs need to serve TLS or Unix sockets.

## ADR-253: Short string slices and one-character `contains` run inline; `split(sep).len()` counts

**Status:** accepted

**Context:** In 0.1.0, *tokenizer* was 3.8× Rust, missing the §10.2 stretch target of 3×. No profiler was available, so the cost was split up by timing variants of the program. Of its 636 ms:
- walking the text with `src.slice(start: i, end: i + 1)` took about 150 ms, nearly all of it the runtime call per character;
- `src.split("\n").len()`, which counts lines, took 78 ms and 85 MB, building 621,000 strings nobody reads;
- `"+-*/%=<>!&|.".contains(c)` took 23 ms in runtime calls.

**Decision:**
- **Inline slices.** Native code takes 1 to 8 characters of a heap string inline while no task runs in parallel (`@glass_rt_mt` clear), and calls the runtime for everything else.
  - For an ASCII string, the slice comes from one 8-byte load.
  - For any other string, the 8 bytes starting at or ending at the string's position cursor are loaded, and the slice is taken from them if its bytes are all ASCII, because then they are exactly its characters. A slice starting at the cursor moves the cursor to its end, as `glass_rt_str_slice` does.
  - Loads stay inside the string's bytes. A test pins the `StrObj` field offsets the generated code reads.
- **Inline `contains`.** `s.contains(part)` with an inline `s` and a one-character ASCII `part` is a word-at-a-time byte search in registers. An ASCII byte never occurs inside a multi-byte UTF-8 sequence, so finding the byte finds the character.
- **`split(sep).len()` counts.** The lowering turns `<String>.split(sep).len()` into the internal intrinsic `StrSplitCount`, on the VM and natively. The list was a temporary nothing else could see, and the operands are evaluated in the same order, so only the allocation disappears. The rewrite isn't applied inside `assert`, which shows every subexpression when it fails.
- String object fields and string bytes get their own alias classes (TBAA), so the cursor stores in a loop don't force Glass values to be reloaded.

**Results:**
- tokenizer: 636 ms → **450 ms**, 3.85× → **2.73× Rust** and 0.88× Go;
- peak memory: 283 MB → 198 MB (Rust 174 MB).

Correctness is checked by three new differential-corpus programs, each also run with property tests on both engines:
- `str_slices`: every slice of several ASCII and non-ASCII strings, walked forwards, token by token and backwards, against `chars()`;
- `str_contains`: `contains` against `index_of`;
- `split_count`: the count against the parts.

**Why:** P10 and O5: the gap was in the compiler, and the program is written the way a model writes it.

**Trade-offs:**
- A slice is about 40 instructions of generated code instead of one call, so binaries are slightly larger.
- The inline paths are off while tasks run in parallel, as the runtime's cursor already was.
- Only the exact expression `s.split(sep).len()` is rewritten. Binding the list first (`let parts = s.split(sep)`) still builds it.

**Revisit if:** binary size or compile time grows noticeably, or a §10.2 program slices tokens longer than 8 characters in its hot loop.

## ADR-254: The HTTP client lets the server close first; server connection threads are reused

**Status:** accepted (defers the epoll reactor planned in ADR-236)

**Context:** In 0.1.0, *http_json* was 3.9× Rust, missing the §10.2 stretch target of 3×. ADR-236 attributed the gap to a thread per connection and planned an epoll reactor. Measuring showed otherwise:
- System time was 20.9 s for a 3.1 s run (Rust 4.9 s).
- After a run, about 21,000 connections sat in TIME_WAIT on the client's side, against 9,000 for Rust.
- The client sends `connection: close` and closed its socket as soon as it had read the body, before the server's FIN arrived. Whichever side closes first keeps the connection's TIME_WAIT for 60 s.
- On the client, those TIME_WAIT sockets hold ephemeral ports to the same server. Linux's ephemeral range is about 28,000 ports, so every new `connect` searched past thousands of them.

**Decision:**
- **The client waits for the server's close.** After a response whose framing ended it (a `content-length`, chunked, or no body) and that carries `connection: close`, with nothing more buffered, the client waits for the server to close the connection before closing its own socket. The server closes right after the response, so its FIN is normally already there.
  - The wait is at most 20 ms, and never past the call's deadline. A server that says `close` but keeps the connection open costs at most that.
  - The TIME_WAIT then stays on the server, as HTTP/1.1 intends.
- **Server connection threads are reused.** A thread whose connection ends waits for the next one; up to 64 wait. A new connection goes to a waiting thread, or starts a thread when none is waiting, so a slow or keep-alive connection never holds up another. When the server stops, the waiting threads end.
- **The epoll reactor is deferred.** With the TIME_WAIT gap fixed, http_json is at half of Go's time, so the reactor would no longer close a measured gap. ADR-236's other revisit conditions still stand: more than about 1,000 concurrent blocking calls, and ADR-096's 10,000-blocked-tasks gate.

**Results** (50,000 requests, 8 clients):

| | Time | System time | Peak memory |
|---|---|---|---|
| Before | 3.07 s | 20.9 s | 17.4 MiB |
| After | **1.43 s** | 7.3 s | 14.9 MiB |
| Rust | 0.87 s | 4.9 s | 2.2 MiB |
| Go | 3.00 s | 7.7 s | 17.4 MiB |

- After the change, client-side TIME_WAIT is 2 sockets.
- Glass is now **1.65× Rust** and **0.48× Go**.
- Thread reuse alone is worth 1.59 s → 1.43 s, and 17.4 → 14.9 MiB.

**Why:** O5 and P10. The fix sits in std.http, so every Glass program that makes many requests benefits, on the VM too, not only this benchmark.

**Trade-offs:**
- A client talking to a server that announces `close` and then holds the connection open loses up to 20 ms per request.
- Up to 64 idle threads stay parked between bursts.
- The servers still use one thread per connection.

**Revisit if:** a server needs thousands of concurrent connections (ADR-236's reactor), or a well-behaved server is seen to delay its close.

## ADR-255: Executables link `libm` only when used, and only test executables carry the test runner

**Status:** accepted

**Context:** Small native programs peaked at 3.2 to 3.5 MiB of resident memory, against 2.1 to 2.6 MiB for Go, C and Rust. Measured on *fib*:
- `libm`, which *fib* never calls, accounted for 472 KiB. The link passed `-lm` without `--as-needed`.
- The executable's own code accounted for 780 KiB. Startup touches code in 11 of its 12 64 KiB windows, and the kernel maps each touched window whole (fault-around). So the resident share follows the code's total size, not what runs.
- Every executable linked the test runner, the property-test engine and serde_json. The test runner was reachable from the shared start function. serde_json read the baked-in configuration and wrote test records.

**Decision:**
- **`libm` only when used.** Executables link with `--as-needed` and without `-lm`. GNU ld decides `--as-needed` before `--gc-sections` removes code, and the runtime archive mentions `libm` functions from code most programs never reach, so leaving `-lm` out is the only way to drop it.
  - A program that does call into `libm` (`Float.pow`, `sin`, `exp`, ...) fails that link and is linked again with every library. That costs one extra link, at build time only.
- **A separate start for tests.** Test executables start through `glass_rt_start_tests`, which installs the test runner and the JSON panic recorder. `glass_rt_start` refers to neither, so ordinary executables don't link them.
  - The record file (`GLASS_RT_RECORD_FD`) is honored only by test executables. Before, setting it in the environment of an ordinary executable redirected its panic reports.
- **Netstring configuration.** The baked-in configuration (seed, grants) is netstrings (`len:bytes,`) instead of JSON, so reading it needs no JSON parser. The format can't be ambiguous even if a grant holds a NUL or a comma.

**Results** (*fib*):

| | Before | After |
|---|---|---|
| Code | 926 KB | 634 KB |
| Shared libraries | libgcc_s, libm, libc | libgcc_s, libc |
| Peak memory | 3,228 KiB | **2,628 KiB** |

For comparison, peak memory is 2,096 KiB for C, 2,132 KiB for Go and 2,196 KiB for Rust. Most of the remaining 0.4 to 0.5 MiB is code that runs at startup: the OS sandbox and the runtime's start-up code. Some is Rust std's backtrace symbolizer, which Rust's own executables carry too. The VM, the differential corpus and native test runs (passing and failing tests, properties and panics) are unchanged.

**Why:** O5. None of this memory does any work for a program that doesn't use it.

**Trade-offs:**
- A program that uses `libm` links twice. The second link runs only after the first fails, so other link errors are reported from the full link.
- `GLASS_CC` linkers must accept `-Wl,--as-needed`. All of cc, gcc, clang, lld and mold do.

**Revisit if:** small-program memory becomes a target. Ordering startup code together at link time (`--section-ordering-file`, binutils 2.43+) would shrink the resident share further.

## ADR-256: Native sorts move the items in place, projection keys need no key array, and big blocks ask for huge pages

**Status:** accepted

**Context:** In 0.1.0, *sort_records* (10 million 40-byte records sorted by `(r.score, r.id)`) took 2.6 s and 608 MB, against Go's 2.7 s and 394 MB.
- `sorted_by` computed every key into an array (160 MB).
- It then stable-sorted a 32-bit index array (40 MB, plus 20 MB of merge scratch) by reading `keys[i]`, and finally permuted the records.
- Go sorts the records themselves. A first attempt that compared records through the key function, still via an index array, cut memory to 452 MB but slowed the sort to 3.4 s. Every comparison then reached into 400 MB at random.

**Decision:**
- **In-place sorts.** `sorted()`, `sorted_by` and `sorted_by` with a key array all sort the items themselves: an introsort (median-of-three quicksort, insertion sort below 17 items, heapsort past a depth of 2·log₂ n).
  - The introsort is unstable, so each item carries its starting position in a 32-bit side array (64-bit past 2³² items), and ties break on that position. No two items then compare equal, so the result is exactly the stable order.
  - Keys, when there are any, move with their items.
  - Partitions scan memory in order, which is what makes Go's and C's sorts fast on large arrays.
- **Projection keys.** When the key is a literal function with no captures whose body only reads fields of its parameter and builds tuples of them (`fn(r) => (r.score, r.id)`), codegen emits a comparator that calls it on both items. No key array is built.
  - Such a key can't panic and has no effects, so computing it at every comparison instead of once per item can't be observed.
  - Any other key, including `-r.stars` (negation can overflow) or `r.name.to_lower()`, still goes through a key array.
- **Huge pages for big blocks.** Blocks of 4 MiB or more are `madvise(MADV_HUGEPAGE)`, including a block that grows past 4 MiB through `mremap`. Most Linux systems ship transparent huge pages in `madvise` mode, so nothing gets 2 MiB pages unless it asks. With 4 KiB pages, a random read into a big list or map nearly always misses the TLB as well as the cache.

**Results** (*sort_records*, 10 million records):

| Version | Time | Peak memory |
|---|---|---|
| 0.1.0 | 2.61 s | 608 MB |
| Key array, with huge pages, index sort | 2.04 s | 609 MB |
| Projection comparator, index sort | 2.81 s | 453 MB |
| Projection comparator, in place (this ADR) | **1.13 s** | **433 MB** |
| Computed key, in place (this ADR) | 1.42 s | 589 MB |
| Go | 2.71 s | 394 MB |
| Rust | 2.16 s | 1,018 MB |

- Glass's *sort_records* is now 0.42× Go's time and 1.10× its memory.
- Across the suite, huge pages make *json* and *tokenizer* about 20% faster. A run with huge pages disabled for the process (`PR_SET_THP_DISABLE`) leaves *k_nucleotide*, *word_freq* and *csv_groupby* unchanged within noise, and no program is slower with them. The suite's geometric mean moved from 0.81× to 0.69× Go's time and from 0.92× to 0.79× Go's memory across 0.1.1 (ADR-253 to ADR-256 together).
- Correctness is checked by a new differential-corpus program (`sorts`) and its property test. They compare projection-key sorts against the same keys computed (`r.score + 0`), and `sorted()` against the VM, on ints, strings, tuples and floats with many ties. Stability is visible in the order of `0.0` and `-0.0`.

**Why:** O5. The sorts did more memory traffic than the problem needs. The language's semantics (stable `sorted_by`, keys computed once) are unchanged wherever a difference could be observed.

**Trade-offs:**
- Introsort makes O(n log n) calls to the comparison function where the old merge sort on an index array made fewer on presorted input. Already-sorted input is now about as fast as random input, not faster.
- Huge pages may round a big block's resident size up by at most one 2 MiB page.
- The projection test is syntactic, so an equivalent key written differently, such as through a helper function, takes the key-array path.

**Revisit if:** a §10.2 program sorts presorted data in its hot path (add run detection), or huge pages are seen to raise peak memory measurably.

## ADR-257: Native asserts keep their parts alive until the check, and `assert(a == b)` shows the VM's diff

**Status:** accepted

**Context:** ADR-076 says a failed `assert` prints the value of every subexpression, including a structural diff for `==`. Native code in 0.1.0 fell short of this in two ways.
- **Parts could be freed before they were shown.** The ownership pass (ADR-239) treated a `check` as using only its condition. A part whose last other use came before the check, such as `ys` in `assert(ys.contains(5) || xs.contains(9))`, was released there. If the assert then failed, the report read freed memory: garbage values, or a crash reported as an internal error.
- **No diff for `a == b`.** The VM appended `left:`, `right:`, the first differing index of two lists and the differing fields of two structs. Native code showed only the parts. A property test failing on `assert(half * 2 == n)` printed `left: 14 / right: 15` on the VM and nothing natively.

**Decision:**
- **Parts are used by the check.** The ownership pass counts every part of an assert as borrowed by its `check`, so parts and the locals they borrow from stay alive until it runs. On success they are released right after it.
- **The diff is the VM's.** For `assert(a == b)` where both sides are parts, codegen registers both types for reflection and, once both sides were evaluated, calls `glass_rt_assert_eq_diff`. This converts the two values to VM values through the reflection table and appends `glass_vm::native::eq_diff`'s note.
  - The diff stays one function, so native and VM output can't drift apart.
  - A side compared with a literal (`n == 0`) isn't a part, so it gets no diff note, on either backend.
- **The reflection table is decoded on first use**, not at start: a program that carries one only for an assert never decodes it unless the assert fails. Under `GLASS_RT_LEAKS` it is still decoded before counting starts, since it lives as long as the program.

**Results:**
- A new differential test (`assert_notes_match_the_vm`) runs failing asserts on both backends and requires identical `glass test` output. It covers parts that die early, lists, strings, structs, a short-circuited `&&` and a property test.
- An executable whose `main` contains an equality assert on a struct with a list field grows by 92 KB of code, which is the value conversion and display code from `glass_vm`. Its peak memory is unchanged within noise (±50 KiB). Programs without such an assert, which is every program in the performance suite, are unchanged.

**Why:** O2 and O4. A failure report is most useful when it shows the data, it must be the same on both backends (PROMPT.md §9.2), and it must never read freed memory. Keeping parts alive costs nothing until a check fails, except that a part's release moves a few instructions later.

**Trade-offs:**
- The code added for the diff is linked into any ordinary executable that has an equality assert with two non-literal sides. A native diff written against the runtime's own value layout would be smaller, but it would be a second copy of the diff to keep identical.

**Revisit if:** equality asserts become common in hot, size-sensitive executables, or the diff note grows beyond lists and structs.

## ADR-258: Releases are Linux archives with LLVM linked in, built locally; CI runs the tests for free

**Status:** accepted

**Context:** Up to 0.2.0, Glass was built from source only, which needs Rust and LLVM 22, and nothing ran the tests on GitHub. The user wants downloadable builds and CI, without spending money on GitHub Actions. Two things stood in the way of a downloadable `glass`:
- It linked `libLLVM-22.so`. A copy of that library would bring along dependencies whose version numbers differ between distributions (`libffi`, `libxml2`, `libedit`).
- With LLVM enabled, it found the native runtime only at the path baked in at build time, which doesn't exist on another machine. It skipped a copy next to the executable on purpose, so a stale runtime in `target/release` is never used.

**Decision:**
- **Static LLVM on request.** `GLASS_LLVM_STATIC=1` makes `glass_codegen`'s build script link LLVM's IR reader, passes and x86 target statically (`llvm-config --link-static --libs irreader passes x86`). The other system libraries stay shared, and the linker drops the unused ones. The binary is about 64 MB and needs only `libc`, `libm`, `libstdc++`, `libgcc_s`, `libz` and `libzstd`.
- **Release layout.** The archive holds `bin/glass` and `lib/glass/libglass_rt_native.a`. `runtime_library()` looks in `../lib/glass/` from the executable first, after `$GLASS_RT_NATIVE`. Cargo never writes that layout, so the stale-copy rule still holds.
- **Built locally, in a container.** `tools/release.sh REF` builds the tagged source (`git archive`) in Ubuntu 22.04, with LLVM 22 from apt.llvm.org. It then runs `new`, `run`, `test` and a native `build` in Debian 12 with only `gcc` installed, and writes the archive and `SHA256SUMS` to `dist/`. Building releases outside Actions costs no minutes, so the release is uploaded with `gh release create`.
- **CI is free.** `.github/workflows/test.yml` runs `cargo test --workspace` on pushes to main and on pull requests:
  - it uses the standard `ubuntu-24.04` runner, which is free for public repositories (larger runners are billed even then);
  - it is skipped if the repository is private;
  - a newer push cancels an older run, and a run stops after 45 minutes.

  The full suite peaks at 1.3 GB while running and 4.3 GB while compiling, so it fits a standard runner. (The OOM that once crashed a full run here was a 30M-frame stack trace, fixed earlier.)

**Why:**
- O6 (learnability): trying Glass shouldn't need a Rust and LLVM toolchain.
- An unchecked push to main shouldn't be how a regression is found.

**Trade-offs:**
- Only Linux x86-64 is built.
- glibc 2.35 excludes older long-term distributions such as Ubuntu 20.04 and RHEL 9.
- The archive is about 25 MB compressed.
- A release needs Podman or Docker on the maintainer's machine.

**Revisit if:** Glass runs on macOS or arm64 (add those archives), or the repository goes private (CI would then need a budget, or a self-hosted runner).
