# Build "Glass": a programming language designed for AI authors

> Working name: **Glass**. Source files use `.gls` and the CLI is `glass`. The name stands for transparent code with nothing hidden. Rename it freely.

## 0. Your role and the mission

You are a programming-language designer and compiler engineer. Build **Glass**, a general-purpose language whose main author and reader is an AI model working in an agentic loop: write code, check it, run the tests, read the feedback, edit. Humans are the second audience. They review what the AI wrote, decide what it may access, and sometimes edit it.

This document has already made every major decision and explains each one. Implement them as written. Where the document is silent, decide using the ranked objectives in §1 and record the decision in `docs/DESIGN.md` (format in §11). Do not add features this document doesn't ask for.

**Target workloads:** scripts, CLI tools, data processing, API and service glue, automation, backend services and business logic. This is the code AI agents are most often asked to write. Glass compiles to native code and must be fast enough that nobody rewrites a Glass service in another language for speed: **faster than Go, and close to Rust and C** (§9.1, §10.2). In v1, services reach databases through HTTP APIs, or through drivers written in Glass on top of `std.net`. Built-in database drivers come after v1.

**Not targeted:** operating systems, embedded systems, GPU programming, hand-tuned SIMD numerics. These need manual control of memory and hardware, which conflicts with the objectives below.

---

## 1. What "designed for AI" means

Existing languages were designed for human authors. They reward brevity and expressiveness, and they rely on the programmer's memory of conventions, knowledge of the whole codebase, and tolerance for implicit behavior. An LLM author is different:

| An LLM author… | …so the language must |
|---|---|
| has no training data for a new language, so it learns the language from a spec in its context | be small enough to learn from one document, and reuse syntax the model already knows |
| sees only a context window, not the whole codebase | make each function understandable from its own text plus the signatures it calls |
| writes fluently but makes confident small mistakes, like swapped arguments, missed cases, or invented API names | turn those mistakes into compile errors instead of silent wrong behavior |
| gets better by iterating on feedback | produce precise, machine-readable diagnostics that include fixes |
| edits with search/replace and diffs, not an IDE | have syntax that survives textual edits |
| produces code no human has reviewed yet | run code sandboxed, with explicit and auditable permissions |
| pays for every token it reads and writes | avoid wasting tokens, but never at the expense of anything above |

### Ranked objectives (resolve conflicts in this order)

1. **First-attempt correctness.** The model's code is right, or the compiler explains why it isn't.
2. **Actionable feedback.** The model can act on every failure in one step.
3. **Local reasoning.** A function can be understood from its own text plus the signatures of what it calls.
4. **Safe execution.** Untrusted generated code cannot do anything it wasn't granted.
5. **Runtime performance.** Faster than Go, and close to Rust and C, on the suite in §10.2. Speed comes from the compiler, not from extra language features (P10).
6. **Learnability.** The core language reference fits in about 6,000 tokens, and the stdlib listing in about 8,000 more.
7. **Human reviewability.** A reviewer skimming a diff can see what changed and what it can touch.
8. **Token efficiency.** Be concise where it costs nothing on objectives 1–7.

*Why this order:* a wrong answer costs more than a slow one, so correctness and safety come first. Memory safety, overflow checks and bounds checks stay on even in release builds, at a typical cost of a few percent. Performance ranks above learnability, so it justifies implementation work: a native backend, an optimizer, careful data layout. P10 stops it from justifying new syntax the model must learn. And an extra agent iteration costs far more than a few extra tokens of explicit code. **Verbosity is cheap for a machine author. Ambiguity is expensive.**

---

## 2. Design principles

These follow from the objectives. Cite them in ADRs.

- **P1 Familiar over novel.** Each construct uses the most common spelling across Rust, TypeScript, Python, Go, Kotlin and Swift. *Why:* the model's priors from billions of tokens in those languages carry over. Novel syntax gets "autocorrected" back into a language the model knows, which produces errors.
- **P2 One way to do each thing.** *Why:* every alternative is another choice the model can get wrong or mix up, and another pattern a reviewer has to recognize. Less variety in the output means more consistent code.
- **P3 Explicit at boundaries, inferred inside.** Top-level signatures are fully annotated: parameters, return type, effects, contracts. Function bodies use local inference. *Why:* the signature is what the model sees when the body isn't in context (see `glass outline`), so it has to be complete. Inside a body everything is visible, so annotations would only cost tokens.
- **P4 Nothing implicit, nothing at a distance.** No implicit conversions, operator or function overloading, global mutable state, exceptions, null, macros, reflection, inheritance, or wildcard imports. *Why:* each of these makes a line's meaning depend on code that may not be in the context window.
- **P5 Likely mistakes are compile errors.** *Why:* a compile error comes with a location and an explanation. A runtime surprise sends the agent on a debugging hunt.
- **P6 Every diagnostic is a tool response.** Diagnostics are the prompt for the agent's next step, so design them like an API.
- **P7 Deny by default.** A program can perform only the effects it declares and the runner grants.
- **P8 Deterministic by default.** The same inputs and seed produce the same output. *Why:* flaky behavior sends agents chasing ghosts, and reproducible runs make minimal repros and replay possible.
- **P9 Checking is always safe.** `glass check` never executes user code: no macros, no build scripts, no compile-time evaluation beyond literal constants. *Why:* an orchestrator must be able to type-check untrusted code without sandboxing the compiler.
- **P10 Fast by compilation, not by annotation.** Performance comes from the compiler: native code, monomorphized generics, unboxed values, compile-time reference counting with in-place reuse, specialization (§9.1). Glass has no feature that exists only for speed: no `unsafe`, no manual memory, no lifetimes, no inline hints, no zoo of fixed-width integers. *Why:* those features are a large part of what makes Rust and C++ hard for models to write correctly, and they cost learnability. Glass's AI-first restrictions help the optimizer instead: no aliasing, static dispatch everywhere, no exceptions, no reflection. A speed-only feature can be added only through an ADR that shows a benchmark gap the compiler can't close.

---

## 3. A taste of Glass

Both programs are normative. The implementation must parse, check and run them, and they belong in `examples/`.

**Pure code, contracts, and tests:**

```glass
/// One word and how often it appears.
pub struct WordCount {
    word: String,
    count: Int,
}

/// Returns the `limit` most frequent words, most frequent first.
/// Ties are broken alphabetically.
pub fn top_words(text: String, limit: Int) -> List[WordCount]
    requires limit >= 0
    ensures result.len() <= limit
{
    var counts: Map[String, Int] = [:]
    for word in text.to_lower().split_whitespace() {
        counts[word] = counts.get(word).unwrap_or(0) + 1
    }
    counts.entries()
        .map(fn(e) => WordCount { word: e.key, count: e.value })
        .sorted_by(fn(w) => (-w.count, w.word))
        .take(limit)
}

test "most frequent first, ties alphabetical" {
    let got = top_words("b a b a c", limit: 2)
    assert(got == [WordCount { word: "a", count: 2 }, WordCount { word: "b", count: 2 }])
}

test "never returns more than limit" for text: String, limit: Int in 0..100 {
    assert(top_words(text, limit: limit).len() <= limit)
}
```

**Effects, errors, and the entry point:**

```glass
use std.http
use std.json

/// A repository as the API returns it.
pub struct Repo {
    name: String,
    stars: Int,
}

/// Why fetching repositories failed.
pub enum FetchError {
    Network(detail: String),
    Status(code: Int),
    BadJson(detail: String),
}

/// Fetches a user's repositories, most-starred first.
pub fn fetch_repos(user: String) -> Result[List[Repo], FetchError] uses net {
    let resp = http.get("https://api.example.com/users/${user}/repos")
        .map_err(fn(e) => FetchError.Network(detail: "${e}"))?
    if resp.status != 200 {
        return Err(FetchError.Status(code: resp.status))
    }
    let repos: List[Repo] = json.decode(resp.body)
        .map_err(fn(e) => FetchError.BadJson(detail: "${e}"))?
    Ok(repos.sorted_by(fn(r) => -r.stars))
}

fn main(args: List[String]) -> Result[(), String] uses net, io {
    let user = args.get(0).ok_or("usage: repos <user>")?
    for repo in fetch_repos(user).map_err(fn(e) => "${e}")? {
        print("${repo.name}: ${repo.stars}")
    }
    Ok(())
}
```

Run it with `glass run repos.gls --allow net=api.example.com -- someuser`.

What these examples show, with the section that explains each one:
- `uses net` in the signature tells a reviewer which functions can reach the network (§4.7).
- `Result` and `?`, with no exceptions, keep every failure path visible (§4.6).
- `requires` and `ensures` state intent in a form the runtime can check (§4.8).
- The property test generates inputs from types, and `in 0..100` bounds one of them (§4.9).
- A missing argument is user error, so `main` reports it as an `Err`, not a panic (§4.6).
- `json.decode` infers its target type from the `let` annotation, so call sites never need explicit type arguments (§4.2).
- `Repo` gets equality, printing and JSON support with no `derive` (§4.2).
- `sorted_by` returns a new list, and ignoring that result would be a compile error (§6).
- `limit: 2` shows optional argument naming; for some parameters naming is required (§4.4).

---

## 4. Language specification and rationale

Each item gives the **decision**, then *why*. Where relevant it also names a *trade-off* that was accepted on purpose.

### 4.1 Lexical structure and syntax

- **Braces delimit blocks. Indentation has no meaning.**
  *Why:* (1) code passes through JSON strings, markdown, chat UIs and diff tools that mangle whitespace. (2) A search/replace edit to indentation-sensitive code has to reproduce leading whitespace exactly, which agents often get wrong. (3) With braces, a wrong indent is a formatting nit that `glass fmt` fixes, not a semantic change. (4) Indentation-sensitive grammars can't be expressed cleanly as a context-free grammar, which rules out grammar-constrained decoding (§7).
- **No semicolons needed. Inside a block, a newline ends a statement unless:**
  - (a) the line is inside an unclosed `(` or `[`;
  - (b) the line ends with a binary operator (the postfix `?` and the prefix `-` and `!` don't count), `,`, `=`, `=>` or `->`;
  - (c) the next non-blank, non-comment line starts with `.` (a method chain), `else`, or a binary operator that can't start an expression (any binary operator except `-`).

  Newlines are insignificant in an item header (from `fn`, `struct`, `enum`, `impl` or `test` up to its `{`), in parameter lists, `[...]`, `(...)` and struct-literal braces.
  *Why:* semicolons are redundant under this rule and cost a token per statement. Rules (a)–(c) match what Swift, Kotlin and Go code already looks like, and (c) also accepts the line-leading operators that rustfmt, Black and Prettier produce and the `}` / `else` split some styles use. A line starting with `-` would be ambiguous with negation, so it gets a dedicated diagnostic with a certain fix (move the `-` to the end of the previous line) instead of a confusing unused-value error.
- **A `;` is tolerated.** A `;` may end a statement or separate two statements on one line, and `glass fmt` removes it (splitting the line). *Why:* a stray `;` is the most common habit from C-family languages. Rejecting it would cost an agent iteration and buy nothing, because formatted code is still canonical. P2 applies to formatted code, not to raw input.
- **Punctuation rule: lists use commas, statements use newlines.** This covers parameters, arguments, struct fields, enum variants, match arms, collection literals, `uses a, b` and `requires x, y`. Trailing commas are allowed everywhere, and the formatter adds them to multi-line lists.
  *Why:* one rule instead of a per-construct table. Trailing commas mean adding an item is a one-line diff that never touches the line above.
- **Comments:** `//` for line comments, `///` for doc comments. There are no block comments.
  *Why:* `//` is the strongest prior across the C family. A block comment opened during an edit can silently disable a large region, and nesting rules differ between languages.
- **Identifiers are ASCII** (`[A-Za-z_][A-Za-z0-9_]*`). String contents may be any Unicode.
  *Why:* Unicode identifiers tokenize into rare multi-token sequences and allow homoglyph attacks (Cyrillic `а` vs Latin `a`) that a human reviewer can't see.
- **Naming case is enforced as an error, with an auto-fix:** `snake_case` for values, functions and modules, `PascalCase` for types and enum variants, `SCREAMING_SNAKE_CASE` for constants.
  *Why:* the case tells both the reader and the parser what kind of thing a name is without a lookup, and enforcing it removes a choice (P2).
- **Strings:** `"..."` with `${expr}` interpolation and the escapes `\n \r \t \\ \" \' \$ \{ \u{...}` (the same set works in `Char` literals). Multi-line strings use `"""..."""`, which also interpolates. The text starts on the line after the opening `"""` (nothing may follow it on that line) and ends at the end of the line before the closing `"""`, with no final newline. The closing line's indentation is stripped from every line, and a less-indented line is an error. `"` needs no escape inside. Raw strings use `r"..."`, with no escapes and no interpolation.
  *Why `${}` and not `{}`:* literal braces are common in strings that hold JSON, CSS or code templates. With `{}` interpolation, every one of them would need escaping, a constant source of model errors. `${` almost never appears literally. It is also the JS/Kotlin/Dart/shell prior. *Why raw strings:* regexes and Windows paths in escaped strings cause double-escaping bugs.
- **Mistaken interpolation is an error.** In a non-raw string, `{name}` or `{name.field}`, and `$name`, are compile errors when `name` is a binding in scope. The certain fix rewrites them to `${...}`. A literal brace in that position is written `\{`.
  *Why:* `{name}` (Python f-strings, Rust, C#) and `$name` (Kotlin, shell) are the most common interpolation habits. Both would otherwise compile and print the literal text, which is silently wrong output (P5). Requiring the name to be in scope keeps JSON and CSS templates error-free.
- **Characters:** `'a'`, `'\n'`, `'\u{1F600}'`, of type `Char`. *Why single quotes:* that's the Rust, C, Java and Go prior.
- **Numbers:** `1_000_000`, `0xFF`, `0b1010`, `1.5`, `2.0e9`. A float literal needs digits on both sides of the `.`.
  *Why:* it keeps `1.max(2)` unambiguous.
- **Keywords (28):** `fn let var const if else match for in while break continue return struct enum impl pub use as test requires ensures uses scope spawn self true false`. `result` and `old` are keywords only inside `ensures` (§4.8). `Self` is a type name inside `impl`, not a keyword.
  *Why:* a small keyword set is part of the learnability budget. Every keyword is a common English word or a common abbreviation that tokenizes as one token.

### 4.2 Types

- **Primitives:** `Int` (64-bit signed, overflow panics), `Float` (IEEE-754 f64), `Bool`, `Char` (a Unicode scalar value), `String` (UTF-8, immutable), `Bytes`, `()` (unit).
  *Why a single integer type:* choosing between `i8` and `u64` gains nothing in the target workloads and causes conversion bugs. *Why overflow panics:* a crash with a location beats a silently wrong number that passes the tests (P5), and the check is one well-predicted branch. *Trade-off:* no unsigned or fixed-width ints in v1. Use `Bytes` for binary data. Numeric code that would use 32-bit values pays in memory bandwidth. Revisit with the performance suite (§10.2).
- **Strings can't be indexed with `s[i]`.** Use `s.chars()` (a `List[Char]`), `s.bytes()` (`Bytes`), or `s.slice(start: a, end: b)` (character indices).
  *Why:* `s[i]` means a byte, a code point or a grapheme depending on the language. That's a classic cross-language bug.
  *Performance:* `len` and `slice` are O(1) (amortized for non-ASCII text; see §9.1), so the character-by-character loop a model naturally writes, `s.slice(start: i, end: i + 1)` inside `while i < s.len()`, stays linear.
- **Built-in generics:** `List[T]`, `Map[K, V]`, `Set[T]`, `Option[T]`, `Result[T, E]`, tuples `(A, B)`, and function types `fn(A, B) -> R`.
- **Generic parameters use square brackets:** `fn first[T](xs: List[T]) -> Option[T]`, `struct Pair[A, B] { ... }`.
  *Why:* `<>` collides with comparison operators and forces turbofish-style hacks or unbounded lookahead.
- **Call sites never have explicit type arguments.** Generic calls are instantiated by inference from arguments and the expected type, as in `let repos: List[Repo] = json.decode(body)?`. When inference has nothing to go on, the compiler asks for a type annotation on the binding and offers it as a fix.
  *Why:* this removes the remaining `name[` ambiguity between generics and indexing in expressions, and binding annotations are already familiar.
- **Literals:** list `[1, 2, 3]`, map `["a": 1, "b": 2]` (empty `[:]`), set `Set.from([1, 2])`, struct `Point { x: 1.0, y: 2.0 }`. Every struct field must be given unless the field declares a default.
  *Why `[k: v]` for maps:* `{k: v}` would be ambiguous with block expressions. Swift's dictionary syntax is unambiguous and has a real prior.
- **User types:** `struct` (product) and `enum` (tagged union, payload fields always named). Constructors are always qualified: `Shape.Circle(radius: 1.0)`. The prelude constructors `Some`, `None`, `Ok` and `Err` are the only exception.
  ```glass
  /// A shape to draw.
  pub enum Shape {
      Circle(radius: Float),
      Rect(width: Float, height: Float),
      Empty,
  }
  ```
  *Why Rust's keywords and punctuation:* Rust has the strongest prior for ADT syntax (P1). *Why named payload fields:* patterns and constructors survive reordering and say what each value means. *Why always qualified:* a name always shows where it comes from, and grep finds every use.
- **Recursive types are allowed**, as in `enum Expr { Num(value: Int), Add(left: Expr, right: Expr) }`. The compiler automatically stores recursive fields behind a reference-counted pointer.
  *Why:* trees are everywhere in the target workloads (JSON, syntax trees, config). Rust makes the programmer write `Box`, which models often get wrong. Boxing is a representation detail, and P10 gives those to the compiler.
- **Path separator is `.` everywhere:** modules, variants, static functions and methods. There is no `::`.
  *Why:* models learning Rust often mix up `::` and `.`. With a single separator the rule doesn't exist.
- **Equality, hashing, printing (`Show`) and JSON encode/decode are automatic and structural** for every struct and enum whose fields support them, meaning anything except function values.
  *Why:* this removes the most common Rust-style compile error ("doesn't implement Debug/PartialEq/Serialize") and makes `assert`, map keys and JSON I/O just work. Elm and Gleam do the same. *Trade-off:* no custom equality in v1.
  `Map` and `Set` equality, and their hashing, ignore insertion order: two maps with the same entries are equal. Iteration still follows insertion order.
- **Wire names.** A struct field or enum variant may declare the name it uses in JSON, CSV headers and command-line flags: `created_at: String as "createdAt"`, `Circle(radius: Float) as "circle"`. On a field, `as` comes right after the type and before any default: `is_admin: Bool as "isAdmin" = false`. `json.encode` and `json.decode` take a `tag:` argument for the enum tag key (default `"type"`).
  *Why:* naming case is enforced (§4.1), so without this a typed struct could never decode `{"createdAt": ...}` or a CSV column called `Order ID`, and the "JSON APIs" workload would need hand-written `json.Value` traversal. It reuses the `as` keyword, so there's no attribute syntax (§8).
- **Printing (`Show`).** In `print` and `"${...}"`, a top-level `String` or `Char` prints as itself. Every other value, error enums included, prints the way it would be written in Glass, quoting strings and chars inside it: `Point { x: 1.0, y: 2.0 }`, `FsError.NotFound(path: "a.csv")`, `["a": 1]`, `Some("hi")`, `['a']`.
  *Why:* an error prints as the variant that produced it, so `"${e}"` in `map_err` and `main`'s `error:` line show the agent exactly which case it hit, with no per-type message code to write.
- **Floats follow IEEE 754.** `==` and `<` use IEEE semantics, so NaN equals nothing. `sorted`, `min` and `max` use IEEE total order, so NaN sorts last and sorting is always well defined. `Float` is not `Hash`, so floats, and structs containing them, can't be map keys or set members.
  *Why:* NaN and `-0.0` make float hashing inconsistent with `==`. Rust makes the same choice.
- **Ordering is built in only for** `Int`, `Float`, `String`, `Char`, `Bool`, and tuples or lists of orderable types. Structs and enums aren't orderable. Sort them by key, for example `sorted_by(fn(w) => (-w.count, w.word))`.
  *Why:* structural ordering of a struct depends on field declaration order, an invisible dependency at a distance (P4). Key functions are also Python's dominant idiom.
- **Generic bounds** are limited to five compiler-known structural constraints: `Eq`, `Hash`, `Ord`, `Show` and `Json`, written as `[K: Hash]`. Users can't define new ones in v1 (see §8).
- **No null.** Absence is `Option[T]`. Failure is `Result[T, E]`.

### 4.3 Bindings, mutability and memory

- **`let` is immutable. `var` is mutable.** A top-level `const` must be a literal constant expression. There are no global variables.
  *Why `var` and not `let mut`:* one token, and the Swift/Kotlin/JS/C# prior.
- **All data has value semantics.** Assignment and argument passing behave like copies. Copies are cheap (§9.1). Small structs live inline. Heap data (strings, collections, recursive fields) is reference-counted and copy-on-write, so a copy is O(1) until something mutates it, and a value nothing else holds is mutated in place.
  *Why:* aliasing is the biggest source of non-local mutation bugs. In Python or JS, a function can mutate its caller's list. In Glass, a function can affect its caller only through its return value, or a `var self` method through its receiver, and that is visible in the signature (P3, P4). Swift's collections are the precedent.
  *Trade-off:* there are no shared mutable object graphs. Model graphs as IDs into a `List` or `Map`. The one shared mutable thing is `Atom[T]` (§4.12), and using it is an effect.
- **Memory is automatic, with no ownership, borrowing, lifetimes or garbage collector.** With value semantics and no mutable references, reference cycles can't form (an `Atom[T]` can't contain an `Atom` or a function value, so it can't close a cycle either), so reference counting reclaims everything without a cycle collector or tracing GC. The compiler inserts and optimizes the counting itself (Perceus, §9.1).
  *Why no ownership system:* borrow-checker errors are a frequent failure when models write Rust, and Perceus gets most of the benefit automatically: deterministic freeing and in-place updates. *Why no tracing GC:* no pauses and lower memory use, which is part of how Glass beats Go.
- **Mutation works through places.** A *place* is a `var` binding followed by any chain of `.field` and `[index]`: `count`, `p.x`, `state.users[i].name`, `groups[k]`. Assignment, compound assignment and `var self` method calls work on any place and update it in place, with a uniqueness check at each level and no copy-out: `groups[k].push(row)` appends to the list inside the map. `m[k]` as a place panics if `k` is missing, like reading it. `Map.update(key:, default:, f)` inserts a default first. A method that mutates its receiver declares `var self`, and it may also return a value (the stdlib's mutating methods return `()`, except `pop`). Free functions can't take mutable parameters. They return new values instead.
  *Why places:* without them, the group-by a model naturally writes (`var g = groups.get(k).unwrap_or([])`, `g.push(row)`, `groups[k] = g`) shares `g` with the map, so every `push` copies the whole list and the loop is O(n²). Swift has exactly this trap and fixed it with in-place `modify` accessors. Places add no syntax: they make the obvious code fast.
- **Shadowing is allowed.** `let line = line.trim()` declares a new binding that hides the old one, in the same block or an inner one. A `var` may shadow too, even a parameter: `var m = m` is how to get a mutable copy of a lambda or function parameter. *Why:* it is a strong Rust habit, and with immutable values it can't hide a mutation.

### 4.4 Functions

- **Top-level functions are fully annotated:** parameter types, return type (omitted only for `()`), `uses` effects, and contracts. Parameter types of lambdas are inferred from context.
- **There is one lambda syntax:** `fn(x) => expr`, where `expr` may be a block `{ ... }`.
  *Why the `fn` keyword:* one keyword for all functions, greppable, and the parse is unambiguous (no `|x|` or `(x) =>` lookahead). `|x| e` and `(x) => e` get a dedicated diagnostic with a certain fix.
- **Early exit inside a lambda is local.** `return` and `?` in a lambda leave only the lambda, whose return type must allow it. `break` and `continue` can't cross a lambda boundary (a compile error). *Why:* this is the Rust, Swift and JS prior. Kotlin's non-local return from inline lambdas is the outlier.
- **Named arguments are required when a call passes two or more arguments to parameters of the same type, for every one of those arguments, the first included:** `json.decode(text: t, tag: "kind")`. Naming is optional elsewhere. The method receiver never counts, so `a.max(b)` needs no name.
  - A type parameter counts as the same type as every other non-function parameter, so `xs.insert(at: 0, value: x)` and `m.update(key: k, default: 0, f)` need names. Instantiation can make them collide (`List[Int]`), and the rule must not depend on the instantiation.
  - Calls through function values are exempt, because function types have no parameter names.
  - Enum variant constructors follow the same rule: `Shape.Rect(width: 2.0, height: 1.0)`.
  ```glass
  // given: fn resize(img: Image, width: Int, height: Int) -> Image
  resize(img, 640, 480)                  // error E0207: name `width` and `height`
  resize(img, width: 640, height: 480)   // ok
  ```
  *Why:* swapped arguments are among the most common LLM bugs, and they type-check exactly when the swapped parameters share a type. This rule covers precisely that case. The auto-fix inserts the names. Symmetric binary operations are written as methods (`a.max(b)`) so they don't need names.
  *Trade-off:* optional naming elsewhere is a deliberate exception to P2. Both forms are checked and unambiguous, so the exception adds no new kind of error.
- **Default parameter values** are allowed if they are literal constants: `timeout_ms: Int = 5000`.
  *Why:* the default is visible in the signature. Arbitrary expressions could hide effects.
- **No overloading and no variadics.** *Why:* each name has exactly one signature, so a call can be resolved by name alone, without type-directed lookup.
- **Expression-oriented.** `if`, `match` and blocks are expressions, and a block's value is its last expression. `return` is only for early exit.
  *Why:* the Rust/Kotlin/Swift prior. Without semicolons there's no Rust-style trap where a trailing `;` changes the value.
- **Methods** live in `impl Type { ... }` blocks, which must be in the same module as the type. Static functions omit `self` and are called as `Type.name(...)`. Inside an `impl`, `Self` names the type, type parameters included.
  *Why:* all of a type's API is in one file, so one `outline` shows all of it. `Self` is a Rust and Swift habit that costs nothing to accept.
- **Struct literal shorthand:** `Point { x, y }` means `Point { x: x, y: y }`. *Why:* the Rust and JS prior, and it matches the existing pattern shorthand `Shape.Circle(radius)`.
- **`pub` exports. Everything else is module-private.** Fields of a `pub struct` are public. *Why:* a smaller `outline` surface.

### 4.5 Control flow and operators

- `if cond { } else if cond { } else { }` with no parentheses around the condition. An `if` without `else` has type `()`. Struct literals aren't allowed directly in an `if`, `while`, `for` or `match` head; wrap them in parentheses (the compiler offers the fix).
- **`match` is exhaustive.** Arms are `pattern => expr`, comma-separated (the comma is optional after a block body, as in Rust, and `glass fmt` adds it). An arm body may also be an assignment, `"-v" => verbose = true`, whose value is `()` (ADR-219, from the Phase 3 early AI check); with `_` as the wildcard and `if` guards. A non-exhaustive match is an error that lists the missing patterns and offers a fix inserting arms with `todo()`. A `_` arm on an enum defined in the current package triggers a warning.
  *Why the warning:* when the model adds a variant, the compiler should point to every match that needs updating, and `_` hides those places.
  - **Payload fields are matched by name.** `Shape.Circle(radius)` binds the field `radius`, `Shape.Rect(width: w, ..)` binds it to `w` and ignores the rest, and `Shape.Circle(..)` ignores the whole payload. Positional patterns such as `Shape.Circle(_)` are an error. A variant from another module is written in full: `Err(http.HttpError.Timeout) => ...`. *Why:* named payloads (§4.2) are only reorder-safe if patterns use the names too.
- **Loops:** `for x in xs`, `for (i, x) in xs.enumerate()`, `while cond`, `break`, `continue`. `for` iterates a `List`, a `Set` or a range. A `Map` is iterated through `m.entries()`, which returns `List[Entry[K, V]]` (`struct Entry[K, V] { key: K, value: V }`, in the prelude). Ranges are `0..n` (exclusive) and `0..=n` (inclusive). Glass has no `loop` and no labels.
- **Deliberately missing: `if let`, `while let` and the ternary operator.** `match`, `?` and the `Option`/`Result` combinators cover them (P2).
- **Operators,** from highest precedence to lowest, in Rust's order: postfix `.f`, `f()`, `[i]` and `?`; prefix `-` and `!`; `* / %`; `+ -`; `<< >>`; `&`; `^`; `|`; `..` `..=`; `== != < <= > >=`; `&&`; `||`. `&&` and `||` short-circuit.
  - **Bitwise operators** work on `Int`: `& | ^ << >>`, and `!` flips the bits of an `Int` (Rust's rule; `~x` gets a fix). A shift amount outside 0–63 panics, and `>>` is arithmetic. `wrapping_add`, `wrapping_sub` and `wrapping_mul` wrap instead of panicking on overflow. *Why:* hashes, checksums, random-number generators, binary formats and the mandelbrot benchmark (§10.2) can't be written without them. *Why Rust's precedence:* C puts bitwise operators below comparisons, a well-known trap (`x & 1 == 0`). Rust and Python don't.
  - Mixing `Int` and `Float` is a type error, with the fix `x.to_float()`. *Why:* implicit numeric conversion causes silent precision bugs.
  - `Int / Int` truncates toward zero and `%` takes the sign of the dividend, as in Rust, Go, C and JS. Division by zero panics. *Why:* this is the majority prior. Python's floor division is the outlier.
  - `+` concatenates `String + String`, `List + List` and `Bytes + Bytes`. `"n=" + 5` is a type error that suggests interpolation. *Why:* concatenation is too strong a prior to forbid, and banning mixed types removes the JS/Java trap.
  - Chained comparisons like `a < b < c` are a compile error. *Why:* Python and C give them different meanings, so whichever one Glass chose, some models would get it wrong.
  - `==` is structural and works on any type that supports `Eq`. Comparing function values is a compile error.
  - Compound assignment `+= -= *= /= %= &= |= ^= <<= >>=` works on any place (§4.3). There is no `++` or `--`. *Why:* every prior language has `+=` and its meaning is unambiguous, so leaving it out would only cause errors (P1 over P2). `++` has pre and post forms with different meanings, and Python, Rust and Swift don't have it.

### 4.6 Errors

- **Recoverable failure is `Result[T, E]` with `?` propagation.** `?` also works on `Option` inside functions that return `Option`. Error types are usually user enums, so callers can match on them, but any type is allowed, and `String` is fine for scripts and `main`.
- **Error conversion is explicit with `.map_err(...)`.** There's no implicit `From` conversion in `?`. *Why:* implicit conversion is action at a distance (P4).
- **`panic(msg)` signals a bug.** Glass code can't catch a panic; only the runtime and the test harness see it. *Why:* catchable panics would become a second, invisible error-handling mechanism, and models would use them as exceptions.
- **Panics come from:** contract and invariant violations, integer overflow, division by zero, an out-of-range index or missing map key (`xs[i]`, `m[k]`; use `.get()` for an `Option`), `todo()`, `.expect(msg)` on `None`/`Err`, and explicit `panic`.
- **There's no `.unwrap()`, only `.expect("why this can't fail")`.** If the model writes `.unwrap()`, it gets a dedicated diagnostic asking for the invariant. *Why:* each panic site then documents its assumption for the reviewer, and the model has to think about whether the failure is really impossible.
- **Every panic report** contains the message, the source location, and a stack trace. In dev builds (`run`, `test`), the trace shows each frame's argument values (truncated `Show` output). Release builds show function names and lines only, because keeping the values around costs speed. With `--json` the report uses the same schema as compile diagnostics (§5.1).
  *Why:* the argument values usually make the bug obvious without another run.
- **`main`** is `fn main()` or `fn main(args: List[String])`, where `args` excludes the program name, and it may return `Result[(), E]`. A normal finish exits with status 0. If `main` returns `Err(e)`, the runtime prints `error: ` followed by `e` (with `Show`) to stderr and exits with status 1. A panic prints its report and exits with status 101.
  *Why 101:* Rust's convention, which lets scripts tell a bug from an expected failure.

### 4.7 Effects and capabilities

- **Functions are pure by default.** A function that performs I/O declares its effects: `uses net, fs`. The v1 effect set is closed: `io` (stdin, stdout, stderr), `fs`, `net`, `env`, `clock`, `random`, `proc` (subprocesses) and `state` (reading or updating an `Atom`, §4.12).
- **Effects are checked statically.** A body can only perform effects its signature declares. The error shows the call chain that introduced the effect and offers to add it to `uses`. That fix is `certain`, and `--fix` applies it to every caller in the package that needs it in one pass. It stops with an error where the effect can't be added: a stored function type or a dependency's `effects` limit. Propagation simply ends at a test, which may use any effect without `uses`.
  *Why propagate:* an agent that adds one `print` five calls deep would otherwise need five check-fix iterations, the checked-exceptions problem Java is known for.
- **Effects flow through higher-order functions automatically.** Users never write effect variables.
  - Function-typed parameters are implicitly effect-polymorphic: `xs.map(f)` has `f`'s effects.
  - A function type in a return type carries the effects it lists plus those of the function's function-typed parameters. That makes wrappers and middleware expressible: `fn logged(h: fn(Request) -> Response) -> (fn(Request) -> Response uses io)` returns a function with `h`'s effects plus `io`. In a return type, a function type with `uses` must be parenthesized; otherwise `uses` belongs to the function being declared.
  - Function types stored in data must name their effects explicitly (`on_event: fn(Event) -> () uses io`). A function-typed parameter that the function stores in data takes the stored type's effects. `glass outline` and hover show that bound, and a caller passing a function with other effects gets an error naming the field.
  - The internal `spawn` effect (§4.12) never flows into a returned or stored function type.

  *Why:* this is Koka-style effect polymorphism, restricted so it costs no syntax and no learnability.
- **`dbg(x)`** prints `file:line: expr = value` to stderr and returns `x`. It needs no effect, so an agent can debug a pure function without touching any signature. `glass check` warns on every `dbg`, and `--strict`, `build --release` and dependency builds reject it. *Why:* Elm's `Debug.log`, Rust's `dbg!` and Haskell's `Debug.Trace` show that a fenced escape hatch from purity is what makes strict effects bearable while debugging.
- **Why effects in signatures:**
  1. *Review:* `glass outline` shows a human exactly which functions can touch the network or disk.
  2. *Safety:* the program's static effect set is an over-approximation of what it can do, and it's known before the program runs.
  3. *Testability:* pure functions need no mocks.
  4. *Determinism:* `clock` and `random` are effects, so non-determinism is visible and controllable (P8).
- **Runtime capabilities are denied by default and granted by the runner:**
  `glass run app.gls --allow net=api.example.com --allow fs=./data:read --allow env=HOME`. Grant forms: `net=HOST[:PORT]`, `net=listen:PORT`, `net=*`, `fs=PATH:read`, `fs=PATH:write` (which includes read), `env=NAME`, `proc=PROGRAM`. `io`, `clock`, `random` and `state` are granted by default because they can't leak data or damage anything. `fs`, `net`, `env` and `proc` must be granted. `--allow` is repeated for each grant. `glass check --json` reports the program's static effect set (`"effects": ["net", "io"]`) so an orchestrator can decide what to grant before running anything. Using an effect that wasn't granted panics with an actionable message such as `capability net:evil.com not granted; rerun with --allow net=evil.com`.
  *Why panic and not `Err`:* a missing grant is a configuration error, not a condition the program should handle.
- **Built binaries carry their grants.** `glass build --release --allow net=api.example.com` bakes the grant set into the binary, which enforces it with no runtime flags. A deployed artifact can be audited: this binary can reach `api.example.com` and nothing else.
- **Enforcement has two layers.** The runtime checks every effectful call against the grants and gives precise, actionable errors. The process also locks itself down at startup with the OS sandbox (Landlock and seccomp on Linux, Seatbelt on macOS), configured from the same grants. The OS layer is coarser: it can block all network access, or files outside the granted paths, but it can't check hostnames.
  *Why both:* Glass compiles to native code, so a compiler bug could break memory safety in untrusted code. The OS layer is the backstop, and the runtime layer gives the good errors.
- **`proc` grants are only as narrow as the OS layer.** A child process is constrained by the OS sandbox, not by the runtime, so `--allow proc=curl` together with any network grant lets `curl` reach any host. `glass check --json` marks such grants as `"unbounded"`, and the docs say so.
- **Dependencies can be confused deputies.** A dependency with `effects = []` can still perform effects through a function you pass it (§4.11), and it chooses the arguments, such as the path given to `fs.read_text`. The effect appears in your signature, not the dependency's. Document this in the guide.
- **v1 has no FFI.** *Why:* FFI is an unbounded hole in the capability model, and the stdlib (§6) covers the target workloads.
- **The test environment is deterministic:** the clock is frozen (and configurable), `random` is seeded with the seed printed on failure, `fs` is rooted in a fresh temporary directory, and `net`, `env` and `proc` are denied unless explicitly allowed. A `test` block needs no `uses`: it may use any effect, and this environment plus `glass test --allow` limit what it can actually touch.

### 4.8 Contracts

```glass
/// Takes `amount` out of `balance`.
pub fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0, amount <= balance
    ensures result == balance - amount, result >= 0
{ balance - amount }
```

- `requires` lists preconditions over the parameters. `ensures` lists postconditions, with several clauses separated by commas, where `result` is the return value and `old(expr)` is the value of `expr` on entry (`ensures self.len() == old(self.len()) + 1` on a `var self` method). Contract expressions must be pure, which the compiler checks.
- **Struct invariants** use the same syntax, written before the struct's `{` like a function's contracts:
  ```glass
  /// A range of days, start first.
  pub struct DateRange
      requires start <= end
  {
      start: Int,
      end: Int,
  }
  ```
  The invariant is checked whenever a value is built (struct literal), decoded (`json.decode` and `csv.decode` return `Err` for invalid data), or changed: after each direct field assignment, and whenever a `var self` method returns (early returns included) rather than in the middle of it. Property tests generate only valid values (§4.9). A failed invariant blames the code that built or changed the value.
  *Why:* without invariants, a `pub struct` with public fields can be built in an invalid state anywhere. Property tests then fail on inputs that can't occur. Eiffel and Ada (`Type_Invariant`) are the precedents, and reusing `requires` adds no keyword.
- **Contracts are checked at runtime.** Dev and test builds check all of them. Release builds check `requires` and invariants, and skip `ensures`. `--contracts=all|requires|none` overrides either default.
  *Why this release default:* preconditions guard against bad input from callers, which often comes from outside data, and they're usually cheap. Postconditions check the function's own logic, which the tests already exercised, and some are expensive (`ensures result.is_sorted()` is O(n)).
- **Violations assign blame.** A failed precondition blames the call site. A failed postcondition blames the function. The report names the clause and shows the argument values.
  *Why blame:* it tells the agent which code to fix.
- **Why contracts:** they let the model write down its understanding of the intent in a form the runtime checks. When the understanding is wrong, the failure is immediate and points at the misunderstanding. Contracts appear in `outline`, so callers learn the rules without reading the body. Static verification with SMT is a possible future extension, not v1.

### 4.9 Tests

- **`test "description" { ... }` is a top-level block that can appear in any file.** `run` excludes tests.
  *Why in the same file:* when the code is in context, so are its tests.
- **`assert(expr)` is the only assertion.** On failure, the compiler-instrumented assertion prints the value of every subexpression (power-assert, like pytest's assertion rewriting), including a structural diff for `==`.
  *Why:* a single form (P2), and it gives better feedback than `assert_eq` because no one has to remember which argument is "expected".
- **Property tests:** `test "name" for x: T, y: U in a..b requires cond { ... }`. Inputs are generated from the types, structurally for any data type. The default is 100 cases with a deterministic seed. A failure is shrunk to a minimal counterexample and printed with its seed. `glass test --seed N` replays it.
  - **Edge cases come first:** 0, ±1, `Int.MIN`, `Int.MAX`, empty collections, unusual Unicode.
  - **Then sizes grow.** Case k uses size k (0 to 99): unbounded `Int`s are within ±k², and collections and strings have at most k elements.
  - **`in a..b`** (excluding `b`) or **`in a..=b`** (including it), exactly as in loops, bounds an `Int` or `Float` input. Its edge cases become the lowest and highest values in the range, plus 0 if it's inside. *Why:* most arithmetic properties overflow on `Int.MIN` or `Int.MAX`, and the obvious guard, `requires x.abs() < 1000`, itself panics on `Int.MIN`. A range states the intended domain in one place.
  - **`requires` filters inputs.** After 1,000 rejected inputs the test fails with a T-code saying that `requires` rejected too much, and suggests a range. A panic inside `requires` is a test failure.
  - **Struct inputs satisfy their invariants** (§4.8), which counts toward the rejection budget.

  *Why:* example tests mirror the model's own (possibly wrong) understanding, while properties probe inputs it didn't think of. Generating inputs from types means no boilerplate.
- `glass test --json` emits one result object per test, using the diagnostic schema for failures.

### 4.10 Typed holes

- **`todo()` or `todo("note")` is an expression of any type.** `glass check` accepts code with holes and emits a warning for each one, listing the expected type, the bindings in scope with their types, and up to 5 in-scope functions whose return type matches. Reaching a hole at runtime panics.
  *Why:* the model can write the skeleton first (types, signatures, tests), get it to type-check, and then fill holes one at a time with exact context. This matches how agents already decompose work top-down. Agda, Idris and Haskell have used this approach for years.

### 4.11 Modules and packages

- **One file is one module, and the path is the name:** `src/net/client.gls` is `net.client`. *Why:* the model can find any module from its name.
- **Imports are explicit:** `use std.json` (then call `json.decode`) or `use std.json.{decode, encode}`. There are no wildcard imports, and `as` is allowed only to resolve a name collision. *Why:* every name in a file traces back to a `use` line in that same file (P4).
- **Top-level declarations can appear in any order.** *Why:* an agent can insert a new function anywhere without reasoning about order.
- **Cyclic imports between modules are an error,** and the error shows the cycle.
- **A package has a `glass.toml`** with its name, language version and dependencies. Dependencies are local paths or git repositories pinned to a full commit hash. There is no central registry.
  ```toml
  [package]
  name = "report_tool"
  language = "0.1"

  [dependencies]
  shared = { path = "../shared" }
  textkit = { git = "https://github.com/example/textkit", rev = "<full 40-character commit hash>", effects = [] }
  ```
  - `rev` must be a full commit hash. Branches, tags and short hashes are rejected because they can move or collide.
  - **`glass add URL@REF`** (a tag, branch or commit) resolves `REF` to its full commit hash, fetches the source, computes the effects the dependency's own code uses, and writes the `[dependencies]` entry with that `effects` list for the human to review. *Why:* a model can't produce a valid commit hash, so without this command it would invent one or leave the entry unpinned.
  - `glass add` and `glass fetch` are the only commands that touch the network. `fetch` downloads into a global cache and writes `glass.lock`, which records a SHA-256 hash of each dependency's source tree. `check`, `build` and `run` work offline, and they fail with a clear diagnostic if a dependency is missing or its hash doesn't match.
  - **`effects` limits what a dependency may do. It is required for git dependencies.** `effects = []` means the dependency's own code must be pure. Effects that come in through functions you pass to it don't count (see "confused deputies" in §4.7). The check is static and runs on every build.
  - The key in `[dependencies]` is the name you import (`use textkit.wrap`). It must not collide with a top-level module of your package.
  - Each git URL resolves to exactly one commit per build. If two dependencies need different commits of the same repository, the build fails and lists both. The root package resolves this by declaring the repository itself, which overrides both.
  - Dependencies can't run code at fetch or build time (P9), so fetching is safe.
  *Why:* models hallucinate package names, and attackers register those names ("slopsquatting"). Full hashes remove guessing and mutable-tag attacks. Content hashes make builds reproducible. Per-dependency effect limits turn the effect system into supply-chain protection: if a string-formatting library suddenly opens network connections, the build fails.
- **The `glass` binary embeds the reference for its language version** (`glass spec`, §5). *Why:* docs never drift from the installed toolchain, which matters for a language with no training data.

### 4.12 Concurrency

```glass
use std.http

fn fetch_all(urls: List[String]) -> List[Result[http.Response, http.HttpError]] uses net {
    scope {
        let tasks = urls.map(fn(url) => spawn http.get(url))
        tasks.map(fn(t) => t.join())
    }
}
```

- **Structured concurrency only.** `scope { ... }` is an expression. Inside it, `spawn expr` starts a task and returns a `Task[T]`. `t.join()` waits for that task and returns its `T`. When the scope ends, it waits for every task it started. There are no detached tasks and no async/await. Code inside a task is ordinary blocking-style code running on a green thread.
  *Why:* async/await "colors" functions, and a missing `await` is a common bug in model-written JS and Python. Because tasks are scoped, a function never leaves work running after it returns, so its signature still tells the whole story (P3).
- **Tasks can't escape their scope.** `spawn` must appear lexically inside a `scope` in the same function, though it may sit inside a lambda passed to a call there, as in the example. A `Task` can be kept in local variables and lists inside the scope.
  - Neither a `Task` nor a function value whose type carries the `spawn` effect may leave the scope that created it. It can't be part of the scope's result, be returned, be stored in a struct field, be assigned to a variable declared outside the scope, or appear in a signature. The checker enforces this with an escape check on types, not with a list of syntactic positions.
  - *Implementation:* `spawn` is an internal effect that only `scope` discharges and that can't be written in `uses`. Effect polymorphism (§4.7) carries it through `map` and similar functions, and function types carry it, so `scope { fn() => spawn work() }` is rejected because its result type carries `spawn`.
- **Leaving a scope early cancels it.** When `return`, `?`, `break` or a panic leaves a scope before its end, the scope cancels its unfinished tasks and waits for them to stop before control continues.
- **No data races, by construction.** Spawned code captures values, and values can't be shared mutably (§4.3). Tasks communicate through arguments and results, plus `Atom` (below). Channels and locks are excluded (§8).
- **`Atom[T]`** (`std.sync`) is the one shared, mutable cell: copies of an `Atom` refer to the same cell. `get` returns a snapshot, `set` replaces the value, and `update(f)` and `update_and_get(f)` apply a pure function atomically. Every operation except `Atom.new` uses the `state` effect, which is granted by default (§4.7). `T` can't contain an `Atom` or a function value.
  - *Implementation:* each Atom holds a small lock. `update` takes the lock, moves the value out so `f` can change it in place, runs `f` exactly once, and stores the result. `f` is pure, so it can't touch another Atom and can't deadlock. A snapshot that a reader still holds makes the next update copy (copy-on-write).
  - *Why:* backend services need shared counters and caches, and the target workloads include them (§0). An Atom keeps every other value unshared, and the `state` effect keeps hidden state out of pure functions, so purity-based optimizations (§6) stay valid. Clojure's atoms are the precedent.
- **`xs.par_map(f, max_tasks: n)`** runs `f` over a list in parallel with at most `n` tasks at once (default: one per core) and returns the results in order. It needs no `scope`. *Why:* a crawler that spawns one task per URL would open 10,000 connections at once. Bounded parallelism must be the easy path.
- **Failure.** Errors are values, so a task that fails returns `Err`. If a task panics, the scope cancels its other tasks and the panic propagates to the parent. Cancellation is cooperative: a cancelled task stops at its next effect call or `join`.
- **Effects.** The effects of spawned code count toward the enclosing function's `uses`. Spawning itself needs no effect.
- **Determinism.** `join` results don't depend on timing. Only the interleaving of effects can vary, such as the order of `print` output. `glass test` runs tasks on a deterministic, seeded scheduler, so concurrent tests replay exactly (P8). `glass run` uses the parallel scheduler.
- **Runtime.** An M:N work-stealing scheduler in `glass_runtime` runs tasks on one worker thread per core. I/O goes through epoll or kqueue, so a blocked task never blocks its thread. Native tasks are stackful coroutines on `mmap`ed stacks with guard pages. VM tasks are VM frames on the same scheduler.
- **Reference counts are non-atomic by default.** Crossing into a task must not cost a walk over the data, and must not make data atomic forever (§9.1 item 5 gives the scheme). Single-threaded code never pays for atomics.

---

## 5. Toolchain

There is one static binary, `glass`. Every command accepts `--json`, and each JSON output has a JSON Schema in `schemas/`.

| Command | Does | Why it matters for an agent |
|---|---|---|
| `glass check [path] [--fix] [--strict]` | parse, resolve, type-check and effect-check; report all diagnostics; `--fix` applies certain fixes; `--strict` turns warnings into errors | fast inner loop without running anything (P9) |
| `glass new <name>` | create a package: `glass.toml`, `src/main.gls` and a sample test | a working start in one command |
| `glass run [file] [--allow ...] [--seed N] [--native] -- args` | run with the given grants on the bytecode VM, which starts instantly; `--native` compiles with LLVM first | explicit grants (P7); no compile wait in the inner loop |
| `glass build [--release] [--allow ...] [-o out]` | compile to a native executable with LLVM, grants baked in; dev builds keep dev semantics (all contracts, argument values in traces), `--release` uses release semantics and full optimization | fast binaries when shipping |
| `glass add <url>@<ref>` | resolve `ref` to a full commit hash, fetch, and write the dependency entry with its computed `effects` | the model never has to invent a hash |
| `glass fetch` | download git dependencies into the cache and write `glass.lock` | with `add`, the only commands that use the network |
| `glass lsp` | run the language server over stdio (§5.2) | IntelliSense in any LSP editor |
| `glass test [path] [--filter s] [--seed N] [--allow ...] [--native]` | run unit and property tests on the VM; `--native` compiles them with LLVM | deterministic, replayable (P8) |
| `glass fmt [--check]` | canonical formatting with no options, idempotent, 100-column width | no style decisions, stable diffs |
| `glass outline <path or std.module>` | pub signatures, types, effects, contracts and doc comments, without bodies, written in Glass's own declaration syntax | reads a large codebase's API at a fraction of the tokens, with no second format to learn |
| `glass find <qualified.name>` | definition location and all references | agents often lack an IDE, and grep misses semantics |
| `glass explain <code>` | long-form explanation with a wrong and a right example | one call to understand any error |
| `glass spec` | print the embedded language reference (`docs/LANGUAGE.md`) followed by the stdlib listing (`docs/STDLIB.md`) | version-matched docs, with the real API in context |

### 5.1 The diagnostics contract (the most important interface in the project)

Every problem uses one `Diagnostic` shape: parse errors, type errors, lints, runtime panics and test failures. Codes are `E` (error), `W` (warning), `R` (runtime) and `T` (test).

```json
{
  "code": "E0207",
  "severity": "error",
  "message": "arguments for `width` and `height` must be named: both parameters have type Int",
  "file": "src/thumbs.gls",
  "span": {"start": {"line": 14, "col": 25}, "end": {"line": 14, "col": 33}},
  "snippet": "    let t = resize(img, 640, 480)",
  "labels": [],
  "notes": [
    "signature: fn resize(img: Image, width: Int, height: Int) -> Image  (src/image.gls:3)",
    "positional arguments of the same type can be swapped without a type error"
  ],
  "fixes": [
    {"title": "name the arguments", "certain": true,
     "edits": [{"span": {"start": {"line": 14, "col": 25}, "end": {"line": 14, "col": 33}},
                "replacement": "width: 640, height: 480"}]}
  ],
  "explain": "glass explain E0207"
}
```

The rules below exist because in an agentic loop the diagnostic is the prompt for the next step, and every fact it leaves out costs a tool call or a wrong guess.
1. **Report every independent error in one pass,** and suppress cascades: an expression whose type is already an error produces no further errors. This requires a parser that recovers (§9).
2. **Say expected, found, and why it was expected,** for example "expected Int because of the return type declared at line 4".
3. **For unknown names, fields or methods,** suggest the closest matches by edit distance and list what *is* available (the struct's fields, or the type's methods, up to 10).
4. **Know other languages' names and syntax.**
   - **Names:** the compiler keeps an alias table and uses it to produce exact "did you mean" fixes. Examples: `length`/`size`/`count` → `len`; `append` → `push`; `includes` → `contains`; `toUpperCase` → `to_upper`; `sort` → `sorted`; `unwrap` → `expect`; `to_string`/`toString`/`str` → `"${x}"`; `toFixed` → `to_fixed`; `remove` on a `List` → `remove_at` or `filter`; `args()`/`argv` → the `main(args: List[String])` parameter. These are suggestions, not real aliases (P2).
   - **Syntax:** the parser recognizes common foreign forms and recovers from each with a dedicated diagnostic and a certain fix. These include `if let`; `|x| e` and `(x) => e`; `Vec<T>`, `List<T>` and `T[]`; `a::b`; `let mut`; `x++`; `c ? a : b`; `null` and `nil`; `~x`; and a statement line starting with `-`. The `{name}` and `$name` interpolation mistakes (§4.1) are handled the same way.
   - *Why:* each of these is a habit a model brings from training. A dedicated diagnostic turns it into a one-step fix instead of a confusing parse error, which protects the first-attempt parse rate (§10.1).
5. **When a call is involved, include the callee's signature in `notes`.**
6. **Fixes are marked `certain` only when they are mechanically correct.** `--fix` applies only certain fixes. Everything else goes in `notes`.
7. **Error codes are stable forever and never reused.** Every code has a `glass explain` entry and a snapshot test.
8. **Positions are 1-based,** and columns count Unicode scalar values.
9. **Without `--json`, the default is human-readable output** in the Rust style (snippet, carets, labels).
10. **Keep warnings few.** Agents and humans learn to ignore noise. In v1 the only warnings are holes, `dbg` calls, `_` on a local enum, and a missing `///` on a `pub` item.

### 5.2 Editor support

Humans write Glass too, and they expect IntelliSense. `glass lsp` implements the Language Server Protocol, so a single server works in VS Code, Neovim, Helix, Zed, Emacs and any other LSP-capable editor.

**Language server features (all required in v1):**
- **Diagnostics as you type.** These are the same `Diagnostic` objects `glass check` produces. `certain` fixes become quick fixes, and each code links to its `glass explain` text.
- **Completion:**
  - after `.`: the receiver type's fields and methods
  - in `use` paths: module names
  - in calls: argument names
  - in `match`: missing variants
  - anywhere: in-scope names and keywords
- **Hover:** the signature, effects, contracts and `///` docs in `outline` format, plus the inferred type of any expression. Hovering a `todo()` hole shows its expected type and candidates (§4.10).
- **Signature help** while typing arguments, marking which ones must be named.
- **Inlay hints** (configurable): inferred types on `let` bindings and lambda parameters.
- **Navigation:** go to definition, find references, document symbols and workspace symbols.
- **Rename.** It is always safe, because nothing is dynamic: no macros, no reflection, no string-based dispatch.
- **Formatting** with `glass fmt`, including format on save.
- **Code actions:** fill missing match arms, add a missing `uses`, name same-typed arguments, add a type annotation.
- **Code lens:** "Run test" above each `test` block. It runs on the VM, so it starts instantly.
- **Semantic tokens,** including an `effectful` modifier so themes can highlight calls that touch the network, disk or clock.

**Architecture: incremental, thanks to P3.** Function bodies depend only on the signatures of other items, never on other bodies. On each edit, the server:
1. re-parses the edited file (recovery keeps partial code usable, including a dangling `foo.` during completion);
2. rebuilds that module's signature table;
3. if the signature table is unchanged, re-checks only the edited function bodies;
4. if it changed, also re-checks the bodies in modules that import it.

There's no need for a general incremental-computation framework: explicit signatures keep the dependency graph shallow.

**Latency targets** on a 10,000-line workspace:
- completion and hover under 50 ms
- updated diagnostics under 200 ms after typing stops
- server startup under 1 s

**VS Code extension** (`editors/vscode/`):
- a TypeScript LSP client that launches `glass lsp`
- a TextMate grammar for instant highlighting (VS Code doesn't use tree-sitter)
- `language-configuration.json` for brackets, comment toggling and auto-closing pairs
- settings for the `glass` path, format on save and inlay hints
- packaged as a `.vsix` for the Marketplace and Open VSX

**Tree-sitter grammar** (`editors/tree-sitter-glass/`) for Neovim, Helix and Zed:
- `grammar.js` with `highlights.scm`, `locals.scm` and `textobjects.scm` queries
- a small external scanner for the statement-ending newline rule (§4.1), as tree-sitter-kotlin and tree-sitter-swift have

*Why tree-sitter and TextMate in addition to LSP:* highlighting must be instant and must work before the server starts or when it isn't installed. LSP supplies the semantics.

---

## 6. Standard library

The stdlib is broad. *Why:* every missing feature becomes a dependency, and dependencies are where hallucination and supply-chain risk live (§4.11).

- **Methods on built-in types** need no import: `String`, `List`, `Map`, `Set`, `Option`, `Result`, `Int`, `Float`, `Bytes`.
- **Modules:** `std.io`, `std.json` (typed encode/decode plus a dynamic `json.Value` enum), `std.fs`, `std.http` (client, plus an HTTP/1.1 server that runs each request as a task), `std.net` (TCP client and server), `std.sync` (`Atom`), `std.env`, `std.time`, `std.random`, `std.proc`, `std.regex` (RE2 syntax, linear time), `std.csv`, `std.math`, `std.cli` (argument parsing).
- **Prelude** (always in scope): `print`, `eprint`, `panic`, `todo`, `assert`, `dbg`, `Some`, `None`, `Ok`, `Err`, and the `Entry[K, V]` struct that `Map.entries()` returns. `print` and `eprint` accept any `Show` value.
- **`docs/STDLIB.md` is the normative API.** It lists every public item's signature in `glass outline` form. Implement it as written. Additions and changes go through an ADR and update the file. Once `glass_std` exists, `glass outline std --brief` generates the file, and a test fails if the checked-in copy differs.
- **The stdlib may use compiler intrinsics that user code can't.** Examples: `json`, `csv` and `cli` read a type's field names, wire names, defaults and `///` docs through its derived `Json` metadata, and `Atom.update` requires a pure function argument. This is not reflection: it's fixed, type-checked compiler support for named std functions (P4, P9).

API rules:
- **Use the name a model would guess first.** Where languages disagree, pick the Python/Rust name and add the others to the diagnostic alias table: `len`, `push`, `pop`, `contains`, `map`, `filter`, `fold`, `split`, `join`, `trim`, `starts_with`, `to_lower`.
- **Collection transforms return new values,** and their names say so: `sorted`, `sorted_by`, `reversed`, `filter`, `map`. Only the methods marked `var self` in `docs/STDLIB.md` mutate (`push`, `pop`, `insert`, `remove_at`, `update`, `clear` and a few more), plus assignment to places, and they require a `var` place (§4.3).
- **Ask for positions by name.** `List.remove_at(i)` is named for the position because Python's `list.remove(x)` removes by value, and on a `List[Int]` the two would silently differ.
- **Discarding a non-`()` value is a compile error.** Write `let _ = expr` to discard on purpose.
  *Why:* this catches the classic "called a pure function for its side effect" bug, such as `xs.sorted()` as a statement, which a model trained on Python's `xs.sort()` writes. It also catches ignored `Result`s.
- **Fallible operations return `Result`** with a specific error enum per module.
- **Map and Set iterate in insertion order, and sorting is stable.** Floats print in the shortest form that round-trips. *Why:* determinism (P8).
- **`Map` and `Set` are insertion-ordered hash tables,** the same design as Python's dict, so ordered iteration costs little speed.
- **Collection chains compile to loops.** When every lambda in a chain like `xs.map(f).filter(g).take(n)` is pure, the compiler fuses the chain into a single loop with no intermediate lists.
  *Why:* Glass keeps simple eager semantics, with no lazy-iterator concept to learn, and still runs as fast as a hand-written loop. The effect system says when fusing is safe. If a lambda has effects, fusing would change the order they happen in, so that chain isn't fused.
  - **Pure chains are defined to run element by element, in every engine, the VM included.** A fusible chain (`map`, `filter`, `flat_map`, `enumerate`, `zip`, `take`, `skip`, `any`, `all`, `find`, `first`, `fold`, `sum`, `len`) processes one element through every stage before the next, and stops when a later stage needs no more. `sorted`, `reversed`, `group_by` and `unique` end a chain segment. The only observable difference from naive eager evaluation is that a panic in an element no stage ever needed doesn't happen: `[1, 0].map(fn(x) => 100 / x).take(1)` is `[100]`. *Why:* the VM and native code must agree under differential testing, and specifying the fused order is the only choice that keeps fusion legal.
- **Every public stdlib item has a `///` doc with at least one example.** `glass outline std` shows the docs. `glass outline std --brief` is the signatures-only listing in `docs/STDLIB.md`, which must stay within about 8,000 tokens.

---

## 7. Grammar artifacts

- `grammar/glass.ebnf` is the normative grammar. The parser must conform to it, and a test checks that every code block in `docs/` parses.
- `grammar/glass.gbnf` is the same grammar in GBNF (llama.cpp format, convertible to other constrained-decoding engines), so a model can be constrained at decode time to emit only syntactically valid Glass.
  *Why:* syntax errors become impossible during generation, which is especially valuable for smaller local models. This only works because the grammar is context-free and small, which is another reason for the choices in §4.1.
- The tree-sitter grammar (§5.2) must agree with `glass.ebnf`. A conformance test parses the whole corpus with both tree-sitter and the real parser, and checks that they accept the same files and agree on top-level structure.

---

## 8. Deliberately excluded (with reasons)

| Excluded | Why |
|---|---|
| Macros, metaprogramming, compile-time code execution | The code the model reads would differ from the code that runs, and checking would no longer be safe (P9) |
| Classes and inheritance | Behavior gets spread across a hierarchy that's rarely all in context |
| User-defined interfaces/traits (v1) | Resolving which implementation applies needs global knowledge. Use enums for closed sets and function values for open ones. Revisit with benchmark evidence (§10) |
| Operator overloading, custom operators | `a + b` should always mean one thing |
| Function overloading, variadics | One name, one signature |
| Implicit conversions | Silent precision and truthiness bugs |
| Exceptions | Invisible control flow |
| Null | Use `Option` |
| async/await | Function coloring and missing-`await` bugs. Use structured concurrency (§4.12) |
| Channels, mutexes, shared mutable references (v1) | They bring back aliasing and races. Tasks communicate through arguments, results and `Atom`, the one sanctioned shared cell (§4.12). Revisit with benchmark evidence |
| Ownership, borrowing, lifetimes | A frequent failure mode for models. Perceus reference counting gets most of the benefit automatically (§9.1) |
| `unsafe`, raw pointers, manual memory, inline or optimization hints | P10: speed comes from the compiler |
| Lazy iterators | Forgetting `.collect()` is a common model error in Rust. The compiler fuses eager chains instead (§6) |
| Fixed-width integers (`i32`, `u8`, ...) beyond `Int` and `Bytes` (v1) | More types means more conversions to get wrong. Revisit if the performance suite shows a memory-bandwidth gap |
| Reflection, `eval` | Defeats static analysis and the sandbox |
| Global mutable state | Action at a distance |
| Significant whitespace, required semicolons, block comments | §4.1 (a stray `;` is tolerated and removed by the formatter) |
| `if let`, ternary, `unwrap`, `assert_eq` | One way to do each thing (P2) |
| Attributes/annotations (`#[...]`, `@...`) | An unbounded metadata sub-language |
| FFI (v1) | Unbounded capability hole |
| Central package registry (v1) | Slopsquatting and supply-chain risk |

---

## 9. Implementation plan

**Implementation language: Rust (stable).**
*Why:* (1) one static binary holds the compiler, VM, LLVM backend, language server and runtime, and drops into any agent sandbox; (2) LLVM has mature Rust bindings (`inkwell`); (3) the runtime enforces the sandbox, so its own memory safety matters; (4) ADTs and exhaustive `match` suit compiler work; (5) good libraries for the job (`serde_json` for diagnostics, `insta` for snapshot tests).
*Trade-off:* slower iteration than TypeScript, and LLVM is a heavy build dependency. Keep it behind a cargo feature (`llvm`) so contributors can build the front end and VM without it. Distributed binaries enable it.

```
Cargo.toml                 (workspace)
crates/
  glass_syntax/   lexer, hand-written parser (recursive descent + Pratt), AST with spans, comments kept as trivia
  glass_diag/     Diagnostic type, code registry, JSON + human renderers, `explain` texts
  glass_check/    name resolution, type checking, exhaustiveness, effect checking, named-arg and unused-value rules, lints, holes
  glass_ir/       typed mid-level IR: monomorphized, explicit control flow, explicit reference-count operations
  glass_opt/      Perceus (borrow inference, drop specialization, reuse), lambda specialization, chain fusion, inlining
  glass_vm/       register-based bytecode VM over the IR: reference engine, instant start, portable fallback
  glass_lsp/      language server (§5.2)
  glass_pkg/      glass.toml, git fetching, cache, glass.lock, dependency effect limits
  glass_codegen/  LLVM backend (cargo feature `llvm`)
  glass_runtime/  Rust runtime linked into every binary: allocator (mimalloc), strings, collections, panics, capability checks, OS sandbox setup, task scheduler, I/O reactor
  glass_std/      stdlib modules written in Glass, on top of glass_runtime
  glass_fmt/      formatter
  glass_cli/      the `glass` binary
docs/  grammar/  schemas/  examples/  tests/  bench/  spike/  editors/vscode/  editors/tree-sitter-glass/
```

Key implementation decisions:
- **Hand-written parser with error recovery.** It synchronizes at `}`, at statement-ending newlines and at top-level keywords. *Why:* parser generators give poor diagnostics and poor recovery, and recovery is what lets the toolchain report every error in one pass and handle files in the middle of an edit.
- **Bidirectional type checking, with unification variables scoped to a single function body.** Signatures are never inferred. *Why:* inference stays local, so errors are local ("expected X here because Y"). Global Hindley-Milner reports errors far from their cause. Exhaustiveness checking uses the standard usefulness algorithm (Maranget).
- **One typed IR with two consumers.** The checker lowers code to a monomorphized mid-level IR (`glass_ir`), which the bytecode VM and the LLVM backend both consume. Design the IR for codegen from day one, with concrete types, explicit control flow, and room for explicit reference-count operations.
- **The bytecode VM (`glass_vm`) has three jobs.**
  1. It's the reference engine. It provides correct semantics early, before codegen exists (Phases 4–9), and stays on as the oracle for differential testing.
  2. It's the inner-loop engine. `glass run`, `glass test` and LSP code lenses run on it by default, so an agent iteration never waits for native compilation (objective 2).
  3. It runs anywhere the `glass` binary runs, including builds without the `llvm` feature.

  *Design:* register-based (as in Lua 5), with type-specialized instructions (`add_int` with an overflow check, `add_float`). Static types mean no runtime type tags and no dynamic dispatch. Glass calls must not recurse on the Rust stack, so that a task can be suspended at any effect call (§4.12). *Why register-based:* it executes fewer instructions per operation than a stack VM, and simple instructions keep it trustworthy as an oracle. *Trade-off:* it is much slower than native code. It's not the performance tier, so make it fast enough that a typical AI-benchmark task's tests finish in seconds.
- **One native backend: LLVM.** `glass build` emits an object file and links it with the system linker or a bundled `lld`. `run --native` and `test --native` compile the same way and run the result in a child process that locks itself down (§4.7) before user code runs. *Why only LLVM:* the VM already gives the inner loop instant starts, so a second, fast-compiling native backend (Cranelift) would be a third execution engine to keep in agreement for little gain. *Why not emit C:* every machine would need a C compiler, which breaks the single-binary rule.
- **Capabilities are enforced in `glass_runtime` and by the OS sandbox** (§4.7). With no FFI, the runtime is the only path to the OS. Test both layers.
- **One `Diagnostic` type everywhere,** so agents parse a single schema.

### 9.1 Performance model

This is how Glass reaches objective 5 without new language features (P10). Implement all of it before judging performance.

1. **Native ahead-of-time compilation.** Shipped binaries have no interpreter overhead and no JIT warm-up. They are static and start in milliseconds.
2. **Monomorphized generics.** Each generic function is compiled separately for every concrete type, as in Rust and C++. *Why:* Go shares one compiled body across types with the same memory shape and passes a runtime dictionary, which is one reason generic Go code is slower. *Trade-off:* bigger binaries and slower release builds.
3. **Unboxed, inline data.** `Int`, `Float`, `Bool` and `Char` live in registers. Structs and enums are stored inline, so a `List[Point]` is one contiguous array of points. Only recursive fields and collection contents go on the heap. Large structs are passed by hidden reference when the callee doesn't mutate them. *Why this is allowed:* values have no identity (§4.3), so the compiler chooses the representation.
4. **Perceus reference counting** (Reinking, Xie, de Moura and Leijen, PLDI 2021; used by Koka and Lean 4). The compiler inserts reference-count operations precisely and skips them for parameters that are only read (borrow inference). It specializes drops, and when nothing else holds a value it reuses that value's memory in place ("functional but in-place"). `xs.push(x)` on a list nothing else holds doesn't allocate, and neither does `map` over a list that is about to be dropped. Since cycles are impossible, this is the whole memory manager: no GC, no pauses, and deterministic freeing.
   *Risk:* allocation-heavy code with many short-lived small objects is where a tracing GC like Go's can win. Reuse analysis and the allocator are the mitigation, and the performance suite must include such workloads. `glass_runtime` always links a thread-caching size-class allocator (mimalloc or equivalent) and never falls back to the system allocator: the Phase 0 spike measured glibc malloc alone making binary-trees 1.75× slower than Go (ADR-206).
5. **Cross-task reference counting without a graph walk.** Counts are non-atomic by default. Lean 4's approach (mark everything reachable from a value before sharing it, and keep it atomic forever) costs a walk over the whole graph, so a 1 GB index captured by 8 tasks would be walked, and every later count change on it would be atomic. Instead, use the scoping (§4.12):
   - **Captures are scope-borrowed.** A `scope` takes one reference to each captured value and holds it until the scope ends. Tasks that only read a capture do no reference counting on it, and the parent's own writes during the scope copy, because the count is above one.
   - **Mark only what a task keeps.** When a task retains a value derived from a capture (stores it in its result or in a longer-lived value), the compiler emits a "share" operation on that one object: mark it shared, then increment atomically. Its children are marked lazily, if a task later retains them.
   - **Task-local data stays non-atomic.** If the runtime uses biased reference counting for shared objects, bias to the task, not the OS thread, because work stealing moves tasks between threads.
   - The performance suite includes a parallel read-only scan of one large shared map (§10.2) to keep this honest.
6. **In-place updates through places.** Assignment and `var self` calls on a place (§4.3) such as `groups[k].push(row)` or `state.users[i].name = n` mutate in place, with a uniqueness check at each level and no copy-out (Swift's `modify` accessors and Hylo's projections are the precedents). `Map.update` moves the value out of its slot before calling `f`, so `fn(g) => g + [row]` reuses the buffer.
7. **Strings with O(1) `len` and `slice`.** A string header stores the byte length, the character count and an "all ASCII" flag. ASCII strings index directly. Non-ASCII strings build a sparse character-to-byte index (one entry per 64 characters) the first time they're indexed, so `slice` is O(1) amortized (PyPy's UTF-8 strings work this way). A slice may share its parent's buffer, but copies when it's much smaller than the parent, so a small slice doesn't keep a large buffer alive. Strings short enough to fit in the value itself (at least 15 bytes) are stored inline, with no heap object and no count (ADR-207). A slice used only as a borrowed argument, such as a map lookup key, `==` or `starts_with`, compiles to a view of the parent and allocates nothing; `Map.update` and `Set.insert` build the key only if they insert (ADR-208).
8. **`noalias` everywhere.** Two variables never share mutable memory (§4.3), and the backend tells LLVM so. That enables vectorization and load/store optimizations that C compilers often must skip because pointers might alias. Rust's edge over C comes from the same guarantee.
9. **Static dispatch.** With no traits, overloading or reflection, every call target is known at compile time, except calls through function values. Those are specialized when the function is a known lambda, the way Rust handles closures, so `xs.map(fn(x) => x * 2)` compiles to a tight loop.
10. **Chain fusion** for pure lambdas, with the element-by-element semantics defined in §6.
11. **No exceptions.** There are no unwinding tables or landing pads in hot code. Release builds abort on panic after printing the report. Test builds unwind, so one failing test doesn't stop the whole run.
12. **Safety checks stay on, and the optimizer removes what it can prove.** Overflow checks, bounds checks and copy-on-write uniqueness checks are always emitted. *Why keep them:* objective 1 outranks objective 5. The typical cost is a few percent, with outliers in tight numeric loops. Make the outliers rare:
    - LLVM removes most bounds checks in loops: `for x in xs` has none, and neither does `for i in 0..xs.len()` once the range is proven.
    - **Hoist uniqueness checks out of loops** (Swift's COWArrayOpt): check once that a `var` list is unique before a loop that writes to it, not on every store. Without this, fannkuch-style kernels pay a check per store and don't vectorize.
    - **Defer overflow checks in pure reductions:** accumulate an overflow flag without branching and test it after the loop, so `sum()` and similar folds vectorize. The panic still happens, at the end of the loop instead of mid-way, which is unobservable in pure code.
13. **Other required optimizations:**
    - **Unique append:** `s = s + piece` and `xs = xs + [x]` reuse the left side's buffer when it is unique, so building a string or list in a loop is linear (CPython does the same for `s += t`).
    - **Hash once:** `m[k] = m.get(k).unwrap_or(0) + 1` and similar get-then-set pairs on the same key hash the key once.
    - **No deep recursion in the runtime:** drop, `==`, hashing and `Show` on recursive types are iterative, so a 1,000,000-node chain can't overflow a task's stack. Task stacks are large but committed lazily.

### 9.2 Phases and acceptance criteria (don't start a phase until the previous one passes)

Two phases exist only to test the riskiest assumptions early. Phase 0 checks whether the memory model can beat Go before a compiler depends on it. Phase 3 measures whether models can write the syntax while it is still cheap to change.

| Phase | Build | Done when |
|---|---|---|
| 0. Skeleton and memory-model spike | workspace, CLI stubs, `Diagnostic` + JSON schema, `docs/DESIGN.md` seeded from this prompt, `grammar/glass.ebnf`, a review of the drafted `docs/LANGUAGE.md`, `docs/STDLIB.md` and `docs/guide/`. **Spike** (`spike/`): binary-trees, k-nucleotide, CSV group-by, JSON decode into structs, and a parallel read-only scan of one large shared map, written in Rust with exactly Glass's semantics (`Rc`/`Arc` plus `make_mut` copy-on-write, overflow and bounds checks, in-place updates through places, the §9.1 string representation), next to idiomatic Go | `cargo test` passes; schema validates a sample diagnostic; conflicts between the docs and this prompt are listed; `spike/REPORT.md` compares the spike with Go. If any spike program is more than 1.5× slower than Go, stop and report with a proposed ADR before Phase 1 |
| 1. Syntax | lexer, parser with recovery (including the foreign-syntax diagnostics of §5.1 rule 4), formatter, tree-sitter grammar, TextMate grammar | all doc and example code parses; `fmt` is idempotent on the corpus; `parse(fmt(x)) == parse(x)` ignoring spans; a file with 3 independent syntax errors reports all 3; the tree-sitter conformance test (§7) passes |
| 2. Checking | resolution, types, exhaustiveness, effects, named-arg rule, unused-value rule, naming rule, places, holes, `outline`, `find`, `explain`, `--fix` with effect propagation; signature tables built separately from bodies (§5.2) | one snapshot test per error code (bad program → expected JSON); applying every `certain` fix makes the program check clean |
| 3. Early AI check | the §10.1 harness in check-only mode: parse and type-check results only, nothing runs | `bench/ai/REPORT-early.md` reports first-attempt parse and type-check rates and classifies the recurring failures (§10.1); fixes for (a) and (b) are made, and each (c) has a proposed ADR. *Why now:* syntax is cheapest to change before an IR, VM and backend depend on it |
| 4. IR and VM | lowering to `glass_ir` with monomorphization, the bytecode VM, core stdlib (string, list, map, set, option, result, json, math, io), `run` and `test` on the VM, property tests with shrinking and ranges, contracts and invariants with blame, power-assert, panic traces | both §3 examples run, with `std.http` stubbed by a local mock; a seeded property failure reproduces exactly with `--seed` |
| 5. Capabilities | fs, http client, net, env, time, random, proc, regex, csv, cli; `--allow` parsing; deterministic test environment | a test suite proves each effect is denied without a grant and allowed with exactly the granted scope (host, path, read/write) |
| 6. Editor support | `glass lsp` with every §5.2 feature, the VS Code extension, tree-sitter queries | an LSP integration suite exercises each feature; the §5.2 latency targets are met; the `.vsix` installs and shows completions, hover and diagnostics on the §3 examples |
| 7. Concurrency | `scope`/`spawn` in the checker and VM, `par_map`, `Atom`, the scheduler and I/O reactor in `glass_runtime`, the deterministic test scheduler, the `std.http` server | escape-rule snapshot tests pass (including a function value that spawns); a panicking task cancels its siblings; leaving a scope early cancels its tasks; a concurrent test replays exactly from its seed; 10,000 tasks blocked on sleep or I/O run in under 200 MB |
| 8. Packages | `glass new`, `glass add`, `glass fetch`, git+hash dependencies, `glass.lock`, dependency effect limits | builds work offline from the cache; a tampered cache entry fails its hash check; a dependency that exceeds its `effects` fails the build; `glass add` writes a correct entry for a tagged test repository |
| 9. AI evaluation | the full §10.1 harness, then one round of fixes driven by its results | `bench/ai/REPORT.md` exists with real numbers. A missed §10.1 target blocks Phase 10 unless an ADR explains it. *Why before codegen:* the language is cheapest to change before a backend depends on it |
| 10. Native backend | Perceus pass, LLVM backend, the rest of `glass_runtime`, OS sandbox, `build`, `--native`, every §9.1 optimization, the §10.2 performance suite | every test passes on the VM and natively with identical output; the §10.2 required targets are met, or an ADR explains each miss and the plan to close it |

**After v1** (each candidate needs an ADR with evidence): a self-hosted front end (lexer, parser, checker and formatter in Glass, matching the Rust front end's output byte for byte), database drivers, a debugger (DAP), a REPL, a browser playground (the VM compiled to WASM), channels, user-defined interfaces, static contract verification.

Engineering rules:
- **Write the test first** for each error code and feature. Use snapshot tests for diagnostics and formatter output.
- **Use differential testing.** From Phase 10 on, every test runs on both the VM and native code, and their outputs must match.
- **Extract every code block tagged `glass` in `docs/` and check that it parses,** so the docs can't drift from the implementation.
  - A snippet's items (functions, types, tests, `use` lines) stay top-level. Its remaining statements are wrapped in a synthetic function.
  - Blocks only need to parse. A line that is meant to fail type-checking carries a `// error` comment.
  - Blocks tagged `glass-outline` (as in `docs/STDLIB.md`) are parsed in declaration-only mode, the format `glass outline` prints.
  - Programs in `examples/` must also check, run, and pass their tests.
- **Keep `docs/LANGUAGE.md` at or under 4,500 words (about 6,000 tokens) and `docs/STDLIB.md` within about 8,000 tokens, enforced by tests.**
  *Why:* `glass spec` puts both into every agent's context on every request. A feature that can't be explained within the budget is too complex for v1.

---

## 10. Validation: measure it

The design rests on two hypotheses: AI models write Glass well, and Glass runs fast. Each one gets its own benchmark.

### 10.1 AI authoring

The language exists for AI authors, so measure it with AI authors.

- **`bench/ai/tasks/`** has at least 30 tasks across these categories: data transformation, string parsing, JSON APIs (against a local mock server), file processing, algorithms, CLI tools, **concurrency** tasks (parallel fetches and processing), **bug-fix** tasks (given broken Glass code), and **extension** tasks (add a feature or enum variant to an existing multi-file program, which tests locality and exhaustiveness feedback).
- **Each task** contains `task.md` (natural-language spec plus the signature to implement), hidden tests, and an equivalent **Python baseline** (same spec, pytest tests).
- **`bench/ai/run --model-cmd "<cmd>"`** is a provider-agnostic harness. `<cmd>` reads a prompt on stdin and writes a completion to stdout. For Glass, the system prompt is the output of `glass spec` (the core reference plus the stdlib listing) and nothing else. The agent gets up to 5 iterations of `glass check --json` / `glass test --json` feedback. The Python baseline runs the same loop with pytest output. `--check-only` stops after `glass check`, for Phase 3.
- **The model command comes from the user.** If none has been provided when a phase needs the harness (Phases 3 and 9), stop and ask for one. Don't substitute a fake model or skip the measurement.
- **Metrics,** per language and per task category:
  - first-attempt parse rate
  - first-attempt type-check rate
  - first-attempt test pass rate
  - pass rate within 5 iterations
  - mean iterations to green
  - total tokens
  - for Glass, attempted uses of ungranted capabilities
- **v1 targets** (report honestly against them, don't tune the tests): first-attempt parse rate ≥ 98%, and pass rate within 5 iterations at least equal to the Python baseline.
- **Feedback loop:** classify every recurring failure in `bench/ai/REPORT.md` as one of:
  - (a) *spec unclear*, so fix `LANGUAGE.md`
  - (b) *diagnostic unhelpful*, so fix the diagnostic
  - (c) *the language invites the mistake*, so write an ADR proposing a language change, with the evidence

### 10.2 Performance

- **`bench/perf/`** holds each program in Glass, Rust, C and Go. Each version is written the way a competent developer would normally write it in that language: safe Rust using only std, idiomatic Go, plain C without intrinsics. No language's version gets hand-tuned.
- **Programs:**
  - *CPU kernels:* n-body, spectral-norm, mandelbrot, fannkuch-redux.
  - *Allocation and data structures:* binary-trees, k-nucleotide (hash maps), building and sorting 10M records by key.
  - *Target workloads:* decoding and encoding a 100 MB JSON file into typed structs, CSV group-by aggregation (written the way a model writes it, with `groups[k].push(row)` or `group_by`), regex log scanning, a string-heavy tokenizer (character by character with `slice`), JSON HTTP handler throughput over loopback.
  - *Parallel:* a read-only scan of one large shared map by one task per core, and a `par_map` over CPU-bound work.
- **Method:** release builds on one machine. Report the median wall time over at least 10 runs (`hyperfine`) and the peak memory. Run the suite on every merge to catch regressions.
- **Required targets:**
  - geometric-mean runtime faster than Go
  - no single program more than 1.5× slower than Go
  - geometric-mean peak memory no higher than Go's
- **Stretch targets:** geometric mean within 1.5× of Rust and C, with no program worse than 3×.
- **Compile-speed targets** (objective 2), measured on a 10,000-line project:
  - `glass check` in under 0.5 s
  - `glass test` (on the VM) starts running tests in under 1 s
- **`bench/perf/REPORT.md`** holds the results table. Classify every miss:
  - (a) *codegen or optimizer gap*: fix the compiler.
  - (b) *runtime gap* (allocator, hash map, strings): fix the runtime.
  - (c) *the language blocks the optimization*: write an ADR. Under P10, a fix can't add a speed-only feature unless the benchmark shows a gap the compiler can't close.

---

## 11. Deliverables

```
docs/LANGUAGE.md      core reference, ≤ 4,500 words, embedded in the binary (`glass spec`); a draft exists
docs/STDLIB.md        stdlib signature listing, ≤ ~8,000 tokens, printed by `glass spec` after LANGUAGE.md; a draft exists
docs/guide/           the human guide; a draft exists; keep it in sync with the implementation
tools/build_docs.py   builds the docs website into site/ (Python stdlib only); fails on broken links.
                      Keep its Glass highlighter's keyword list in sync with the grammar.
docs/DESIGN.md        every decision as an ADR (below), starting with all decisions in this prompt
docs/DIAGNOSTICS.md   every diagnostic code, generated from the registry
grammar/glass.ebnf    normative grammar
grammar/glass.gbnf    constrained-decoding grammar
schemas/*.json        JSON Schemas for every --json output
examples/             ≥ 10 programs: the two from §3, CSV report, CLI tool, enum state machine, file walker, property-tested library, ...
bench/ai/             AI-authoring tasks, harness, REPORT.md
bench/perf/           performance suite in Glass, Rust, C and Go, REPORT.md
spike/                Phase 0 memory-model spike in Rust and Go, REPORT.md
editors/vscode/       VS Code extension: LSP client and TextMate grammar, packaged as .vsix
editors/tree-sitter-glass/  tree-sitter grammar, external scanner and queries
crates/               the implementation
```

ADR format, one per decision:

```
## ADR-NNN: <title>
Status: accepted | proposed | superseded by ADR-MMM
Context: <the problem>
Decision: <what Glass does>
Why: <reasoning, citing objectives (§1) and principles (P1–P10)>
Trade-offs: <what we gave up>
Revisit if: <a measurable condition, e.g. "bench shows E0207 fires on >10% of calls with no swap risk">
```

*Why "Revisit if":* it makes each decision falsifiable, so the benchmark can overturn it instead of opinions.

---

## 12. How to work

1. **Before writing any code,** read this whole document, then produce `docs/DESIGN.md` (with ADRs for every decision here), `grammar/glass.ebnf`, and a short list of any contradictions or gaps you found. Ask me only about real contradictions. For gaps, decide using §1 and record an ADR. `docs/LANGUAGE.md`, `docs/STDLIB.md` and `docs/guide/` were drafted before implementation and are part of the spec. A fact stated only in those docs is binding unless it conflicts with this prompt; record each such fact as an ADR. Where they conflict with this prompt, the prompt wins: fix the docs and mention the fix in your report.
2. **Work phase by phase (§9).** At the end of each phase, report:
   - what you built
   - the acceptance results, with actual command output
   - deviations from this spec, linked to their ADRs
   - open questions
3. **If a decision here turns out to be wrong** (unimplementable, or harmful by §1's measure), don't silently change it. Write a `proposed` ADR with the evidence, and keep the original unless it blocks you.
4. **No features beyond this document.** Every addition costs learnability budget (objective 6) and has to earn its place with benchmark evidence.
