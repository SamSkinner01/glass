# Glass Language Reference (v0.1)

> `glass spec` prints this file followed by the [standard library listing](STDLIB.md). The test suite parses and type-checks these examples. For a gentler introduction, see [the guide](guide/README.md).

Glass is a statically typed, compiled language for AI and human authors. A function's signature shows everything it can do, and the mistakes that usually slip through in other languages are compile errors here.

## 1. Rules that differ from other languages

1. **Braces, not indentation, and a newline ends a statement.** A statement continues onto the next line when:
   - the line is inside an unclosed `(`, `[` or struct-literal `{`;
   - the line ends with a binary operator (not `?`), `,`, `=`, `=>` or `->`;
   - the next line starts with `.`, `else`, or a binary operator other than `-`. Comment-only lines are skipped.

   Newlines don't matter in an item header, from `fn`, `struct`, `enum`, `impl` or `test` up to its `{`. A `;` is accepted, and `glass fmt` removes it.
2. **Lists use commas, statements use newlines.** Trailing commas are always allowed.
3. **`.` is the only path separator:** `std.json`, `Shape.Circle`, `Point.origin()`.
4. **Generics use square brackets:** `List[Int]`, `fn first[T](xs: List[T])`. Call sites never pass type arguments. Annotate the binding instead: `let repos: List[Repo] = json.decode(text)?`.
5. **Interpolation is `"${expr}"`** and works in every double-quoted string. Plain `{` and `}` are ordinary characters, but `"{name}"` or `"$name"` with `name` in scope is an error, because it's almost always a mistaken interpolation. Write `\{` for a literal brace there.
6. **Name same-typed arguments.** When a call passes two or more arguments to parameters of the same type, every one of them must be named, the first included: `resize(img, width: 640, height: 480)`, `json.decode(text: t, tag: "kind")`.
   - The receiver never counts, so `a.max(b)` needs no name.
   - A type parameter such as `T` counts as the same type as any other non-function parameter, so you write `xs.insert(at: 0, value: x)`.
   - Calls through function values are exempt.
7. **Values are copied, never shared.** A function affects its caller only through its return value. A `var self` method affects only its receiver. The one shared thing is an `Atom` (§13).
8. **Discarding a non-`()` value is an error.** Write `let _ = expr` to discard on purpose.
9. **Transforms return new values:** `xs.sorted()`, `xs.reversed()`, `xs.map(f)`. There is no in-place `sort`.
10. **Absent features:** no `null`, exceptions, `unwrap`, `if let`, ternary operator, `++`, overloading, inheritance, traits, macros, wildcard imports or implicit conversions.
11. **I/O is declared in the signature:** `fn load(path: String) -> Result[String, fs.FsError] uses fs`.
12. **Naming is enforced:** `snake_case` for values, functions and modules; `PascalCase` for types and variants; `SCREAMING_SNAKE_CASE` for constants.

**Habits from other languages.** The compiler recognizes each of these and offers the fix.

| Instead of | Write |
|---|---|
| `x.to_string()`, `str(x)`, `String(x)` | `"${x}"` |
| `"{name}"`, `f"{name}"`, `"$name"` | `"${name}"` |
| `\|x\| x + 1`, `(x) => x + 1`, `lambda x: x + 1` | `fn(x) => x + 1` |
| `if let Some(x) = opt` | `match opt { Some(x) => ..., None => ... }` |
| `Vec<T>`, `T[]`, `a::b`, `let mut` | `List[T]`, `List[T]`, `a.b`, `var` |
| `x++`, `c ? a : b`, `~x` | `x += 1`, `if c { a } else { b }`, `!x` |
| `null`, `nil` | `None` (an `Option`) |
| `xs.sort()`, `.unwrap()` | `xs = xs.sorted()`, `.expect("why this can't fail")` |
| `sys.argv`, `os.Args` | `fn main(args: List[String])` (§7) |
| a line starting with `-` | end the previous line with `-` instead |

These are fine in Glass: shadowing (`let line = line.trim()`), `Self` inside an `impl`, and struct field shorthand (`Point { x, y }`).

## 2. Lexical structure

- **Comments:** `//` starts a comment, and `///` starts a doc comment that attaches to the next item. There are no block comments.
- **Identifiers** are ASCII: `[A-Za-z_][A-Za-z0-9_]*`.
- **Keywords:** `fn let var const if else match for in while break continue return struct enum impl pub use as test requires ensures uses scope spawn self true false`. Inside `ensures`, `result` and `old` have special meanings (§9).
- **Integers:** `42`, `1_000_000`, `0xFF`, `0b1010`.
- **Floats** need digits on both sides of the point: `1.5`, `2.0e9`.
- **Characters:** `'a'`, `'\n'`, `'\u{1F600}'`.
- **Strings:**
  - `"Hi ${name}\n"`, with the escapes `\n \r \t \\ \" \' \$ \{ \u{...}`, which also work in chars.
  - `"""` strings span lines and interpolate, and `"` needs no escape in them. The text runs from the line after the opening `"""` to the end of the line before the closing `"""`, whose indentation is stripped from every line.
  - Raw strings like `r"\d+"` have no escapes and no interpolation.

## 3. Types

| Type | Notes |
|---|---|
| `Int` | 64-bit signed; overflow panics; `Int.MIN`, `Int.MAX` |
| `Float` | IEEE-754 64-bit |
| `Bool` | `true`, `false` |
| `Char` | a Unicode scalar value |
| `String` | immutable UTF-8; `len` and `slice` count characters and are O(1); no `s[i]`: loop with `s.slice(start: i, end: i + 1)` while `i < s.len()`, or index `s.chars()` once |
| `Bytes` | binary data; `b[i]` is an `Int` from 0 to 255 |
| `()` | unit: the type of statements and of functions without a return type |
| `(A, B)` | tuple; fields `.0`, `.1` |
| `List[T]` | `[1, 2, 3]`, `[]` |
| `Map[K, V]` | `["a": 1]`, `[:]`; insertion-ordered; `K` needs `Hash` |
| `Set[T]` | `Set.from([1, 2])`, `Set.new()`; insertion-ordered |
| `Option[T]` | `Some(x)` or `None` |
| `Result[T, E]` | `Ok(x)` or `Err(e)` |
| `fn(A, B) -> R` | function type; may end with `uses ...` |
| `Task[T]` | returned by `spawn` (§13) |
| `Atom[T]` | a shared, mutable cell from `std.sync` (§13) |

- **No implicit conversions.** Convert explicitly with `n.to_float()`, or `x.to_int()`, which truncates toward zero and panics on NaN or out-of-range values.
- **Automatic traits.** Every struct and enum automatically supports `==` (structural), hashing, `Show` (printing and interpolation) and JSON, as long as its fields do. Function values support none of them, and `Float` isn't hashable, so a struct with a `Float` field can't be a map key.
- **Printing.** In `print` and `"${...}"`, a top-level `String` or `Char` prints as itself. Every other value, error enums included, prints as written, quoting strings and chars inside it: `Point { x: 1.0, y: 2.0 }`, `FsError.NotFound(path: "a.csv")`, `["a": 1]`, `['a']`. Floats use the shortest form that reads back exactly (`0.1`, `2.0`); for fixed decimals, use `x.to_fixed(2)`.
- **Ordering** (`<`, `sorted()`) exists only for `Int`, `Float`, `String`, `Char`, `Bool`, and for tuples and lists of those. Sort other types by key.
- **Floats follow IEEE.** `==` and `<` follow IEEE rules, so NaN equals nothing. `sorted`, `min` and `max` use IEEE total order, with NaN last.
- **Generic bounds** can only be `Eq`, `Hash`, `Ord`, `Show` and `Json`, as in `fn dedupe[T: Hash](xs: List[T]) -> List[T]`. You can't define new bounds.

## 4. Declarations

```glass
const MAX_RETRIES: Int = 3

/// A point in 2D.
pub struct Point {
    x: Float,
    y: Float,
}

/// Settings decoded from JSON.
pub struct Config {
    retries: Int = 3,
    tags: List[String] = [],
    created_at: String as "createdAt",
}

/// A range of days, start first.
pub struct DateRange
    requires start <= end
{
    start: Int,
    end: Int,
}

/// A shape to draw.
pub enum Shape {
    Circle(radius: Float),
    Rect(width: Float, height: Float),
    Empty,
}

/// An arithmetic expression.
pub enum Expr {
    Num(value: Int),
    Add(left: Expr, right: Expr),
}

impl Point {
    /// The point (0, 0).
    pub fn origin() -> Self {
        Point { x: 0.0, y: 0.0 }
    }

    /// The straight-line distance to `other`.
    pub fn distance(self, other: Point) -> Float {
        let dx = self.x - other.x
        let dy = self.y - other.y
        (dx * dx + dy * dy).sqrt()
    }

    /// Moves the point by `dx` and `dy`.
    pub fn translate(var self, dx: Float, dy: Float) {
        self.x += dx
        self.y += dy
    }
}
```

- **Visibility.** `pub` exports an item from its module, and a `pub struct` has public fields. Everything else is private to the module. A `pub` item without a `///` doc comment gets a warning.
- **Ordering and globals.** Top-level items can appear in any order. There are no global variables, only `const` with a literal value, which may be a list, map or tuple of literals.
- **Function shape:** `fn name[T: Bound](param: Type, ...) -> Return uses effects requires ... ensures ... { body }`.
  - Everything except the name, parameters and body is optional.
  - Omit the return type for `()`.
- **Default values**, for parameters and struct fields, must be literals, such as `timeout_ms: Int = 5000`, `[]` and `[:]`.
- **Wire names.** `as "createdAt"` on a field or variant sets the name used by JSON, CSV and command-line flags. It goes right after a field's type, `is_admin: Bool as "isAdmin" = false`, or a variant's payload, `Circle(radius: Float) as "circle"`.
- **Invariants.** A struct's `requires` clause is checked whenever a value is built or decoded, after each direct field assignment, and whenever a `var self` method returns, early returns included. Decoding invalid data returns `Err`, and property tests only generate valid values.
- **Recursive types** need no annotation. The compiler boxes them.
- **`impl` blocks** must be in the same file as their type.
  - A `self` method reads the receiver.
  - A `var self` method changes the receiver and may also return a value. It can only be called on a `var` place (§5).
  - A function with no `self` is called on the type: `Point.origin()`.
  - `Self` names the type inside its `impl`.
- **Struct literals** must name every field that has no default: `Point { x: 1.0, y: 2.0 }`.
  - Use shorthand when a variable has the field's name: `Point { x, y }`.
  - A struct literal can't appear directly in an `if`, `while`, `for` or `match` head. Wrap it in parentheses.
- **Variant constructors are always qualified:** `Shape.Circle(radius: 1.0)`. Only `Some`, `None`, `Ok` and `Err` are unqualified. Constructor arguments follow the call-naming rule, so `Shape.Rect(width: 2.0, height: 1.0)` needs names.

## 5. Statements and expressions

```glass
let name = "Ada"
var count = 0
count += 1
let ratio: Float = 0.5
let (q, r) = (7 / 2, 7 % 2)
let _ = cache.len()
let name = name.to_upper()
```

- **Bindings.** `let` bindings are immutable and `var` bindings are mutable. A new `let` or `var` may shadow an earlier binding, even a parameter: `var m = m` makes a mutable copy.
- **Places.** A place is a `var` binding followed by any chain of `.field` and `[index]`, such as `p.x`, `state.users[i].name` or `groups[key]`.
  - Assignment, compound assignment and `var self` methods work on any place and change it in place: `groups[key].push(row)`, `totals[region] += amount`.
  - Like reading, `m[k]` as a place panics when `k` is missing. Use `m[k] = v` to insert, or `m.update(key: k, default: [], fn(g) => g + [row])`.
- **Expressions.** Blocks, `if` and `match` are expressions, and a block's value is its last expression. `if` without `else` has type `()`.
- **Control transfer.** `return`, `break` and `continue` can appear anywhere an expression can, such as in a `match` arm.
  - Inside a lambda, `return` and `?` leave only the lambda.
  - `break` and `continue` can't cross a lambda.

```glass
let label = if n > 0 { "positive" } else if n < 0 { "negative" } else { "zero" }

for i in 0..10 {
    print(i)
}
for (i, name) in names.enumerate() {
    print("${i}: ${name}")
}
while queue.len() > 0 {
    let _ = queue.pop()
}
```

- **Loops.** `for` iterates a `List`, `Set` or range. For a `Map`, iterate `m.entries()`, whose items have `.key` and `.value`. `0..n` excludes `n` and `0..=n` includes it. `break` and `continue` work in `for` and `while`. There's no `loop` keyword and no labels.

**Operators**, from highest precedence to lowest (Rust's order):

| Kind | Operators |
|---|---|
| postfix | `.f`, `f()`, `[i]`, `?` |
| prefix | `-x`, `!x` (`!` on an `Int` flips its bits) |
| multiplicative | `* / %` |
| additive | `+ -` |
| shift | `<< >>` |
| bitwise | `&`, then `^`, then `\|` |
| range | `..` `..=` |
| comparison | `== != < <= > >=` |
| logical | `&&`, then `\|\|`; both short-circuit |
| compound assignment | `+= -= *= /= %= &= \|= ^= <<= >>=` |

- **Integer arithmetic.** `Int / Int` truncates toward zero, and `%` takes the sign of the dividend. Integer division by zero panics.
  - Overflow panics. For hashes and checksums, use `a.wrapping_add(b)`, `wrapping_sub` or `wrapping_mul`.
  - A shift amount must be from 0 to 63, and `>>` keeps the sign.
- **No mixed numbers.** Mixing `Int` and `Float` in one operation is a compile error.
- **`+` concatenates** `String + String`, `List + List` and `Bytes + Bytes`.
- **No chained comparisons.** `a < b < c` is a compile error.
- **`==` compares structurally.** `Map` and `Set` equality ignores insertion order.

**Calls**
- Arguments may be positional or named: `top_words(text, limit: 2)`.
- When a call passes two or more same-typed arguments, they must be named (rule 6 in §1).
- There's no overloading and no variadics.

**Lambdas**

```glass
let double = fn(x: Int) => x * 2
let evens = xs.filter(fn(x) => x % 2 == 0)
let labels = xs.map(fn(x) => {
    let kind = if x % 2 == 0 { "even" } else { "odd" }
    "${x} is ${kind}"
})
```

- Parameter types are inferred from context. Annotate them when there's no context.
- Use `_` for a parameter you don't need.
- Lambdas capture variables by value.
- Named functions are values too: `xs.map(double)`.

**Indexing**
- `xs[i]` panics when `i` is out of range, and `m[k]` panics when `k` is missing.
- `xs.get(i)` and `m.get(k)` return an `Option` instead.

## 6. Patterns

```glass
use std.math

fn area(shape: Shape) -> Float {
    match shape {
        Shape.Circle(radius) => math.PI * radius * radius,
        Shape.Rect(width: w, height: h) => w * h,
        Shape.Empty => 0.0,
    }
}
```

| Pattern | Matches |
|---|---|
| `42`, `"GET"`, `'a'`, `true` | that literal |
| `x` | anything, and binds it to `x` |
| `_` | anything |
| `(a, _)` | a tuple |
| `Some(p)`, `None`, `Ok(p)`, `Err(p)` | options and results |
| `Type.Variant(field)` | binds `field` to a variable with the same name |
| `Type.Variant(field: p)` | matches `field` against the pattern `p` |
| `Type.Variant(field, ..)` | `..` ignores the remaining fields; without it, every field must be listed |
| `Type.Variant(..)` | that variant, whatever its payload |
| `p \| q` | either pattern; both must bind the same names |
| `p if cond` | `p`, but only when `cond` holds (a guard) |

- **Payload fields match by name.** `Shape.Circle(r)` is an error unless the field is named `r`, and positional patterns like `Shape.Circle(_)` don't exist. A variant from another module is written in full: `Err(http.HttpError.Timeout) => ...`.
- **`match` must be exhaustive.** A missing case is an error that lists what's missing, with a fix that inserts the missing arms.
- **`_` on your own enums warns.** A `_` arm on an enum defined in your own package produces a warning, because it would hide variants added later.
- **Arms are separated by commas.** After an arm whose body is a block, the comma is optional. A body may be an assignment: `"-v" => verbose = true,`.

## 7. Errors, panics and `main`

```glass
use std.fs

/// Why a config file couldn't be loaded.
pub enum ConfigError {
    Missing(path: String),
    Invalid(line: Int, reason: String),
}

fn load(path: String) -> Result[Config, ConfigError] uses fs {
    let text = fs.read_text(path).map_err(fn(_) => ConfigError.Missing(path: path))?
    parse_config(text)
}
```

- **`?` propagates.** On a `Result`, `expr?` unwraps `Ok` or returns the `Err`. The function must return a `Result` with the same error type. On an `Option`, `expr?` unwraps `Some` or returns `None`, and the function must return an `Option`. Convert between them with `ok_or` and `ok`.
- **No automatic error conversion.** Convert with `.map_err(...)`.
- **Error types** are usually enums, so callers can match on them. Any type works, and `String` is fine for scripts.
- **Panics are for bugs.** Call `panic("message")` for those. Glass code can't catch a panic.
- **What panics:**
  - a failed contract or invariant
  - integer overflow, and integer division by zero
  - an out-of-range index or a missing key
  - `todo()`
  - `.expect(msg)` on `None` or `Err`
  - an explicit `panic`
- **There's no `unwrap()`.** Write `.expect("why this can't fail")`.
- **`main`** is `fn main()` or `fn main(args: List[String])`, where `args` excludes the program name. It may return `Result[(), E]`.

```glass
use std.fs

fn main(args: List[String]) -> Result[(), String] uses fs, io {
    let path = args.get(0).ok_or("usage: count <file>")?
    let text = fs.read_text(path).map_err(fn(e) => "${e}")?
    print(text.lines().len())
    Ok(())
}
```

- **Exit status.** A normal finish exits with status 0. `Err(e)` prints `error: ` followed by `e` to stderr and exits with status 1. A panic prints its report and exits with status 101.

## 8. Effects and permissions

| Effect | Covers | Allowed by default |
|---|---|---|
| `io` | stdin, stdout, stderr | yes |
| `clock` | current time, sleeping | yes |
| `random` | random numbers | yes |
| `state` | reading or updating an `Atom` | yes |
| `fs` | files and directories | no |
| `net` | network connections | no |
| `env` | environment variables | no |
| `proc` | running other programs | no |

```glass
use std.http

fn fetch_status(url: String) -> Result[Int, http.HttpError] uses net {
    Ok(http.get(url)?.status)
}
```

- **Effects are declared and checked.** A function without `uses` is pure, and several effects are listed with commas: `uses fs, io`. The compiler checks every effect a function performs, including through the functions it calls. Its fix adds a missing effect to every caller that needs it in one pass.
- **Higher-order calls inherit effects.** A call like `urls.map(fetch_status)` takes on the effects of the function passed in, so this expression uses `net`. A returned function type carries the effects it lists plus those of the function-typed parameters. `fn logged(h: fn(Request) -> Response) -> (fn(Request) -> Response uses io)` returns a function with `h`'s effects and `io`. The parentheses are needed: without them, `uses` belongs to the function being declared.
- **Stored functions declare their effects.** Function types stored in data must say what they do: `on_save: fn(String) -> () uses io`.
- **`dbg(x)` is for debugging.** It prints `x` and returns it, and it needs no effect. `glass check` warns about it, and `--strict`, release builds and dependencies reject it.
- **Permissions are granted at run time:**
  - Grant effects that aren't allowed by default with `--allow` flags, one per grant: `--allow fs=./data:read --allow net=api.example.com`.
  - Grant forms: `net=HOST[:PORT]`, `net=listen:PORT`, `net=*`, `fs=PATH:read`, `fs=PATH:write` (which includes read), `env=NAME` and `proc=PROGRAM`.
  - Only the OS sandbox limits a `proc` program, and it can't check hostnames: with a network grant, `--allow proc=curl` reaches any host.
- **Missing permissions panic helpfully.** Using an effect that wasn't granted panics, and the message names the flag to add.
- **Binaries keep their grants.** `glass build --allow ...` bakes the grants into the binary.

## 9. Contracts

```glass
/// Takes `amount` out of `balance`.
pub fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0, amount <= balance
    ensures result == balance - amount, result >= 0
{
    balance - amount
}
```

- **Contracts are pure expressions.**
  - Inside `ensures`, `result` is the return value.
  - `old(expr)` is the value of `expr` when the function started, as in `ensures self.len() == old(self.len()) + 1` on a `var self` method.
- **Struct invariants** use the same `requires` syntax (§4).
- **When they're checked:**
  - Dev and test builds check every contract.
  - Release builds check only `requires` and invariants.
  - `--contracts=all|requires|none` overrides either default.
- **Blame goes to the right side.** A failed `requires` blames the caller, and a failed `ensures` blames the function.

## 10. Tests

```glass
test "withdraw reduces the balance" {
    assert(withdraw(balance: 100, amount: 30) == 70)
}

test "reversing twice gives the original" for xs: List[Int] {
    assert(xs.reversed().reversed() == xs)
}

test "addition commutes" for a: Int in -1000..1000, b: Int in -1000..1000 {
    assert(a + b == b + a)
}
```

- **One assertion.** `assert(cond)` is the only assertion. When it fails, it prints the value of every subexpression.
- **Property tests.** A test with `for` declares inputs, and Glass generates them from their types.
  - **Cases.** It runs 100 cases. Edge cases come first: 0, ±1, `Int.MIN`, `Int.MAX`, empty and unusual Unicode. Random values follow, growing from small to large.
  - **Ranges.** Unbounded `Int` inputs include `Int.MIN` and `Int.MAX`, so arithmetic on them can overflow. Bound an `Int` or `Float` input with `in a..b` (excluding `b`) or `in a..=b`, as in loops. Its edge cases become the lowest and highest values in the range, plus 0 if inside.
  - **Filtering.** `requires` filters inputs: `test "t" for a: Int, b: Int requires b != 0 { ... }`. If it rejects 1,000 inputs, the test fails and suggests a range.
  - **Valid values.** Struct inputs always satisfy the struct's invariant.
  - **Failures.** A failure is shrunk to a minimal input and printed with its seed. `glass test --seed N` replays it.
- **Tests need no `uses`.** A test may use any effect, but its environment limits what it can touch:
  - the clock is frozen
  - randomness is seeded
  - `fs` points at a fresh temporary directory
  - `net`, `env` and `proc` are unavailable unless allowed with `glass test --allow ...`

## 11. Holes

`todo()` (or `todo("note")`) is an expression that fits any type. `glass check` accepts it and warns with:
- the expected type
- the variables in scope
- the functions that could fill it

Reaching a hole at run time panics.

## 12. Modules and packages

- **Files are modules.** `src/export/csv.gls` is the module `export.csv`.
- **Imports:**
  - `use std.json` makes the module available, so you call `json.decode(...)`.
  - `use std.json.{decode, encode}` imports specific items.
  - There are no wildcard imports, and `as` is allowed only to resolve a name clash: `use std.json.{decode as decode_json}`.
  - Imports can't form a cycle.

```toml
[package]
name = "report_tool"
language = "0.1"

[dependencies]
shared = { path = "../shared" }
textkit = { git = "https://github.com/example/textkit", rev = "<full 40-character commit hash>", effects = [] }
```

- **The key is the import name**, so this file allows `use textkit.wrap`.
- **`rev` must be a full commit hash.** `glass add https://github.com/example/textkit@v1.2` looks up the hash and the effects the dependency uses, and writes the entry for you.
- **`effects` limits the dependency.** It is required for git dependencies and lists what the dependency's own code may do. A function you pass to the dependency can still do whatever your code allows.
- **Only `glass add` and `glass fetch` use the network.** `fetch` downloads dependencies and writes `glass.lock`. Every other command works offline.

## 13. Concurrency

```glass
use std.http

fn fetch_all(urls: List[String]) -> List[Result[http.Response, http.HttpError]] uses net {
    scope {
        let tasks = urls.map(fn(url) => spawn http.get(url))
        tasks.map(fn(t) => t.join())
    }
}
```

- **Spawning and joining.** `spawn expr` starts a task inside the enclosing `scope` and returns `Task[T]`. `t.join()` waits for the task and returns `T`. The scope waits for all of its tasks before it finishes.
- **Where `spawn` can appear.** It must be inside a `scope` in the same function, though a lambda passed to a call there is fine.
- **Nothing escapes the scope.** A `Task`, or a function that calls `spawn`, can't be returned from the scope, stored in a struct field, assigned to a variable declared outside it, or named in a signature.
- **Leaving early cancels.** When `return`, `?` or `break` leaves a scope early, its unfinished tasks are cancelled, and the scope waits for them to stop.
- **Simple parallel maps.** `urls.par_map(fn(url) => http.get(url), max_tasks: 16)` does the same as `fetch_all` with at most 16 requests at once, and needs no `scope`.
- **Failures.** A panic in one task cancels its sibling tasks and propagates. For expected failures, return `Err`.
- **Deterministic tests.** `glass test` schedules tasks deterministically from the seed.
- **Shared state uses `Atom`.** Tasks otherwise share nothing mutable and communicate through arguments and results. An `Atom` is a cell whose copies all refer to the same value. `update` changes it atomically with a pure function.

```glass
use std.http
use std.sync.{Atom}

fn serve_counter(port: Int) -> Result[(), http.HttpError] uses net, state {
    let hits = Atom.new(0)
    let server = http.listen(port)?    // on 127.0.0.1
    server.serve(fn(_) => {
        let n = hits.update_and_get(fn(n) => n + 1)
        http.Response { status: 200, body: "request ${n}" }
    })
}
```

## 14. Prelude and standard library

- **The prelude** is always in scope:
  - `print(x)` and `eprint(x)` take any `Show` value and use the `io` effect.
  - `panic(msg)`, `todo()`, `assert(cond)` and `dbg(x)`.
  - `Some`, `None`, `Ok`, `Err`, and `Entry` (from `Map.entries()`).
- **Methods on built-in types** (`String`, `List`, `Map`, `Int` and the others) need no import.
- **Standard modules:** `std.io`, `std.fs`, `std.env`, `std.proc`, `std.json`, `std.csv`, `std.cli`, `std.http`, `std.net`, `std.sync`, `std.time`, `std.random`, `std.regex`, `std.math`.
- **Every signature** is in the standard library listing that `glass spec` prints after this reference ([STDLIB.md](STDLIB.md)). `glass outline std.MODULE` shows one module with its docs.

## 15. Toolchain

| Command | What it does |
|---|---|
| `glass new NAME` | create a package |
| `glass check [PATH] [--fix] [--strict] [--allow ...]` | type-check; `--fix` applies certain fixes; `--strict` makes warnings errors; `--allow` flags unbounded grants |
| `glass run [FILE] [--allow ...] [--seed N] [--native] [-- ARGS]` | run on the VM, which starts instantly; `--native` compiles first |
| `glass test [PATH] [--filter TEXT] [--seed N] [--timeout-ms N] [--allow ...] [--native]` | run tests; a test over 10 s fails (T0004) |
| `glass fmt [--check]` | format code |
| `glass build [--release] [--allow ...] [-o OUT]` | build a native binary |
| `glass add URL@REF` | add a git dependency, pinned to the full commit hash |
| `glass fetch` | download dependencies |
| `glass outline PATH` | show signatures and docs without bodies |
| `glass find NAME` | find a definition and its references |
| `glass explain CODE` | explain an error code |
| `glass lsp` | run the language server |
| `glass spec` | print this reference and the standard library listing |

Add `--json` to any command for machine-readable output.
