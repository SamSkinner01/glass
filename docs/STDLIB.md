# Glass Standard Library (v0.1)

> `glass spec` prints this file right after the [language reference](LANGUAGE.md), so a model writing Glass always has the real API in context. The checker reads its signatures from this file, and `glass outline std --brief` prints it. `glass outline std` adds a doc and a tested example for every item (`docs/std/`).

**Reading the listings.** They use `glass outline` syntax with `pub` and bodies left out.
- **Effects:** a function without `uses` is pure.
- **Naming:** when a call passes two or more arguments of the same type, name every one of them, the first included: `s.replace(old: "a", new: "b")`. The receiver doesn't count. A type parameter like `T` counts as the same type as any other non-function parameter.
- **Mutation:** methods marked `var self` change a `var` place and return `()`, except `pop`.
- **Errors:** every error enum supports `Show`, and `"${e}"` prints the variant as written, e.g. `FsError.NotFound(path: "a.csv")`.
- **Strings:** positions count characters, not bytes. `len` and `slice` are O(1).

## Prelude (always in scope)

```glass-outline
fn print[T: Show](value: T) uses io        // stdout, then a newline
fn eprint[T: Show](value: T) uses io       // stderr, then a newline
fn panic[T](message: String) -> T          // never returns; fits any type
fn todo[T](note: String = "") -> T         // a typed hole (warning); panics if reached
fn assert(condition: Bool)                 // shows every subexpression on failure
fn dbg[T: Show](value: T) -> T             // prints `file:line: expr = value` to stderr
// Constructors: Some(x), None, Ok(x), Err(e). Also in scope: Entry[K, V] (see Map).
```

`dbg` needs no effect, so you can use it inside pure code. `glass check` warns about every call, and `--strict`, release builds and dependencies reject it.

## String, Char, Int, Float, Bytes

```glass-outline
impl String {
    fn len(self) -> Int                              // characters
    fn is_empty(self) -> Bool
    fn chars(self) -> List[Char]                     // walk by index: `let cs = s.chars()`, then `cs[i]`
    fn bytes(self) -> Bytes                          // UTF-8
    fn slice(self, start: Int, end: Int) -> String   // end excluded; panics out of range
    fn contains(self, part: String) -> Bool
    fn starts_with(self, prefix: String) -> Bool
    fn ends_with(self, suffix: String) -> Bool
    fn index_of(self, part: String) -> Option[Int]
    fn split(self, sep: String) -> List[String]
    fn split_whitespace(self) -> List[String]
    fn lines(self) -> List[String]                   // splits on \n and drops a trailing \r
    fn trim(self) -> String
    fn trim_start(self) -> String
    fn trim_end(self) -> String
    fn to_upper(self) -> String
    fn to_lower(self) -> String
    fn replace(self, old: String, new: String) -> String   // every occurrence
    fn repeat(self, times: Int) -> String
    fn pad_left(self, width: Int, fill: Char = ' ') -> String
    fn pad_right(self, width: Int, fill: Char = ' ') -> String
    fn parse_int(self) -> Option[Int]                // optional leading + or -; no whitespace; None on overflow
    fn parse_float(self) -> Option[Float]            // same rules; None if out of range
}
// There's no to_string: write "${x}". `+` joins two Strings.

impl Char {
    fn is_digit(self) -> Bool                        // ASCII 0-9 only
    fn is_alpha(self) -> Bool
    fn is_alphanumeric(self) -> Bool
    fn is_whitespace(self) -> Bool
    fn is_upper(self) -> Bool
    fn is_lower(self) -> Bool
    fn to_upper(self) -> Char
    fn to_lower(self) -> Char
    fn to_digit(self) -> Option[Int]                 // '7' gives Some(7)
    fn code(self) -> Int
    fn from_code(code: Int) -> Option[Char]          // Char.from_code(65)
}

impl Int {
    const MIN: Int
    const MAX: Int
    fn abs(self) -> Int                              // panics on Int.MIN
    fn min(self, other: Int) -> Int
    fn max(self, other: Int) -> Int
    fn clamp(self, low: Int, high: Int) -> Int
    fn pow(self, exp: Int) -> Int                    // panics on overflow or a negative exp
    fn to_float(self) -> Float
    fn wrapping_add(self, other: Int) -> Int         // wraps instead of panicking on overflow
    fn wrapping_sub(self, other: Int) -> Int
    fn wrapping_mul(self, other: Int) -> Int
}

impl Float {
    const INFINITY: Float
    const NAN: Float
    fn abs(self) -> Float
    fn sqrt(self) -> Float
    fn floor(self) -> Float
    fn ceil(self) -> Float
    fn round(self) -> Float                          // half away from zero
    fn pow(self, exp: Float) -> Float
    fn min(self, other: Float) -> Float
    fn max(self, other: Float) -> Float
    fn clamp(self, low: Float, high: Float) -> Float
    fn sin(self) -> Float                            // also cos, tan, exp, ln, log10
    fn atan2(self, x: Float) -> Float
    fn to_int(self) -> Int                           // truncates; panics on NaN or out of range
    fn to_fixed(self, digits: Int) -> String         // 3.14159.to_fixed(2) is "3.14"; rounds half away from zero
    fn is_nan(self) -> Bool
    fn is_finite(self) -> Bool
}

impl Bytes {
    fn from(list: List[Int]) -> Bytes                // panics on values outside 0..=255
    fn len(self) -> Int
    fn is_empty(self) -> Bool
    fn get(self, i: Int) -> Option[Int]              // b[i] panics out of range
    fn slice(self, start: Int, end: Int) -> Bytes
    fn to_list(self) -> List[Int]
    fn decode_utf8(self) -> Option[String]
    fn push(var self, byte: Int)
}
// `+` joins two Bytes.
```

## List, Map, Set

```glass-outline
impl List[T] {
    fn len(self) -> Int
    fn is_empty(self) -> Bool
    fn get(self, i: Int) -> Option[T]                // xs[i] panics out of range
    fn first(self) -> Option[T]
    fn last(self) -> Option[T]
    fn slice(self, start: Int, end: Int) -> List[T]
    fn contains(self, x: T) -> Bool                  // T: Eq
    fn index_of(self, x: T) -> Option[Int]           // T: Eq
    fn map[U](self, f: fn(T) -> U) -> List[U]
    fn filter(self, keep: fn(T) -> Bool) -> List[T]
    fn flat_map[U](self, f: fn(T) -> List[U]) -> List[U]
    fn fold[A](self, init: A, f: fn(A, T) -> A) -> A
    fn any(self, f: fn(T) -> Bool) -> Bool
    fn all(self, f: fn(T) -> Bool) -> Bool
    fn find(self, f: fn(T) -> Bool) -> Option[T]
    fn sorted(self) -> List[T]                       // T: Ord; stable
    fn sorted_by[K: Ord](self, key: fn(T) -> K) -> List[T]   // stable; descending: negate a number key
    fn is_sorted(self) -> Bool                       // T: Ord
    fn reversed(self) -> List[T]
    fn take(self, n: Int) -> List[T]
    fn skip(self, n: Int) -> List[T]
    fn enumerate(self) -> List[(Int, T)]
    fn zip[U](self, other: List[U]) -> List[(T, U)]  // stops at the shorter list
    fn join(self, sep: String) -> String             // T: Show
    fn sum(self) -> T                                // Int or Float; 0 when empty
    fn min(self) -> Option[T]                        // T: Ord
    fn max(self) -> Option[T]
    fn min_by[K: Ord](self, key: fn(T) -> K) -> Option[T]
    fn max_by[K: Ord](self, key: fn(T) -> K) -> Option[T]
    fn group_by[K: Hash](self, key: fn(T) -> K) -> Map[K, List[T]]   // keys in first-seen order
    fn unique(self) -> List[T]                       // T: Hash; keeps first occurrences
    fn par_map[U](self, f: fn(T) -> U, max_tasks: Int = 0) -> List[U]
        // runs f in parallel, at most max_tasks at once (0: one per CPU core); results keep their order
    fn push(var self, x: T)
    fn pop(var self) -> Option[T]
    fn insert(var self, at: Int, value: T)           // xs.insert(at: 0, value: x)
    fn remove_at(var self, i: Int)                   // to remove by value, use filter
    fn clear(var self)
}
// `+` joins two Lists. Ranges: `for i in 0..n`, `(0..n).to_list()`.

struct Entry[K, V] { key: K, value: V }              // in the prelude; returned by Map.entries()

impl Map[K, V] {                                     // K: Hash; iterates in insertion order; == ignores order
    fn from(pairs: List[(K, V)]) -> Map[K, V]
    fn len(self) -> Int
    fn is_empty(self) -> Bool
    fn get(self, key: K) -> Option[V]                // m[k] panics if missing
    fn contains_key(self, key: K) -> Bool
    fn keys(self) -> List[K]
    fn values(self) -> List[V]
    fn entries(self) -> List[Entry[K, V]]            // to loop over a map: for e in m.entries()
    fn update(var self, key: K, default: V, f: fn(V) -> V)
        // inserts default if key is missing, then replaces the value with f(value), in place:
        // counts.update(key: w, default: 0, fn(n) => n + 1)
    fn remove(var self, key: K)
    fn clear(var self)
}
// Set an entry with m[k] = v. Change one in place with m[k].push(x) or m[k] += 1.

impl Set[T] {                                        // T: Hash; iterates in insertion order; == ignores order
    fn new() -> Set[T]
    fn from(list: List[T]) -> Set[T]
    fn len(self) -> Int
    fn is_empty(self) -> Bool
    fn contains(self, x: T) -> Bool
    fn union(self, other: Set[T]) -> Set[T]
    fn intersection(self, other: Set[T]) -> Set[T]
    fn difference(self, other: Set[T]) -> Set[T]
    fn to_list(self) -> List[T]
    fn insert(var self, x: T)
    fn remove(var self, x: T)
    fn clear(var self)
}
```

## Option, Result, Task

```glass-outline
impl Option[T] {
    fn is_some(self) -> Bool
    fn is_none(self) -> Bool
    fn unwrap_or(self, default: T) -> T
    fn map[U](self, f: fn(T) -> U) -> Option[U]
    fn and_then[U](self, f: fn(T) -> Option[U]) -> Option[U]
    fn ok_or[E](self, err: E) -> Result[T, E]
    fn expect(self, why: String) -> T                // panics on None
}

impl Result[T, E] {
    fn is_ok(self) -> Bool
    fn is_err(self) -> Bool
    fn unwrap_or(self, default: T) -> T
    fn map[U](self, f: fn(T) -> U) -> Result[U, E]
    fn map_err[F](self, f: fn(E) -> F) -> Result[T, F]
    fn and_then[U](self, f: fn(T) -> Result[U, E]) -> Result[U, E]
    fn ok(self) -> Option[T]
    fn expect(self, why: String) -> T                // panics on Err
}

impl Task[T] {
    fn join(self) -> T
}
```

## std.io, std.fs, std.env, std.proc

```glass-outline
// std.io
fn read_line() -> Option[String] uses io             // None at end of input; no trailing newline
fn read_all() -> String uses io

// std.fs. Paths are Strings: "${dir}/${name}".
enum FsError {
    NotFound(path: String),
    PermissionDenied(path: String),
    AlreadyExists(path: String),
    Other(path: String, detail: String),
}
fn read_text(path: String) -> Result[String, FsError] uses fs
fn read_bytes(path: String) -> Result[Bytes, FsError] uses fs
fn write_text(path: String, text: String) -> Result[(), FsError] uses fs    // creates or replaces
fn append_text(path: String, text: String) -> Result[(), FsError] uses fs
fn write_bytes(path: String, data: Bytes) -> Result[(), FsError] uses fs
fn exists(path: String) -> Bool uses fs
fn is_dir(path: String) -> Bool uses fs
fn size(path: String) -> Result[Int, FsError] uses fs                     // a file's length in bytes
fn list_dir(path: String) -> Result[List[String], FsError] uses fs         // names, sorted
fn walk(path: String) -> Result[List[String], FsError] uses fs             // every file below, sorted
fn make_dir(path: String) -> Result[(), FsError] uses fs                   // creates parents too
fn copy(from: String, to: String) -> Result[(), FsError] uses fs
fn rename(from: String, to: String) -> Result[(), FsError] uses fs
fn remove(path: String) -> Result[(), FsError] uses fs                     // a file or an empty directory

// std.env
fn get(name: String) -> Option[String] uses env

// std.proc. A non-zero exit status isn't an error: check `status`.
struct Output { status: Int, stdout: String, stderr: String }
enum ProcError { NotFound(program: String), Failed(detail: String) }
fn run(program: String, args: List[String] = []) -> Result[Output, ProcError] uses proc
```

## std.json, std.csv, std.cli

```glass-outline
// std.json
// Keys are field names, or the name given with `as "..."` (LANGUAGE.md §4). Option fields may be
// missing or null, fields with defaults may be missing, and unknown keys are ignored. An enum value
// is an object whose tag key (default "type") holds the variant name: {"type": "Circle", "radius": 1.0}.
// Decoding checks struct invariants. Map[String, V] is an object; tuples are arrays. A number decodes
// into an Int only if it is integral and in range: 8 and 8.0 work, 8.5 is a Shape error.
enum Value {
    Null,
    Bool(value: Bool),
    Number(value: Float),
    Text(value: String),
    Array(items: List[Value]),
    Object(fields: Map[String, Value]),
}
enum JsonError {
    Syntax(line: Int, col: Int, detail: String),
    Shape(path: String, expected: String, found: String),     // path like "$.repos[2].name"
    Invariant(path: String, detail: String),
}
fn encode[T: Json](value: T, tag: String = "type") -> String
    // compact (no spaces); struct keys in field order, map keys in insertion order
fn encode_pretty[T: Json](value: T, tag: String = "type") -> String
fn decode[T: Json](text: String, tag: String = "type") -> Result[T, JsonError]
    // the target type comes from context, through map_err too:
    // let repos: List[Repo] = json.decode(text).map_err(fn(e) => "${e}")?

// std.csv (RFC 4180). T is a struct whose fields are String, Int, Float, Bool or Options of those.
// Header names match the field names (or their `as` names) exactly, and nothing is trimmed. There's
// no decimal type: use Int cents, or Float and to_fixed when writing.
enum CsvError { Syntax(line: Int, detail: String), Field(line: Int, column: String, detail: String) }
fn decode[T: Json](text: String) -> Result[List[T], CsvError]
fn encode[T: Json](rows: List[T]) -> String
fn parse(text: String) -> Result[List[List[String]], CsvError]   // raw rows, header included

// std.cli. Fields become flags in kebab-case (skip_blank is --skip-blank), Bool fields are switches,
// and fields with defaults or Option types are optional. A List[String] field named `rest` collects
// positional arguments. --help prints help built from the `///` docs and exits with status 0.
enum CliError { Unknown(flag: String), Missing(flag: String), Invalid(flag: String, detail: String) }
fn parse[T: Json](args: List[String]) -> Result[T, CliError] uses io
```

## std.http, std.net

```glass-outline
// std.http. A response with any status is Ok; check `status`. Header names are lowercase.
struct Request {
    method: String = "GET",
    path: String = "/",                              // without the query string
    query: Map[String, String] = [:],
    headers: Map[String, String] = [:],
    body: String = "",
}
struct Response { status: Int, headers: Map[String, String] = [:], body: String = "" }
enum HttpError {
    InvalidUrl(url: String),
    Connect(detail: String),
    Timeout,
    Tls(detail: String),
    Protocol(detail: String),
}
fn get(url: String, headers: Map[String, String] = [:], timeout_ms: Int = 30000) -> Result[Response, HttpError] uses net
fn post(url: String, body: String, headers: Map[String, String] = [:], timeout_ms: Int = 30000) -> Result[Response, HttpError] uses net
fn send(method: String, url: String, body: String = "", headers: Map[String, String] = [:], timeout_ms: Int = 30000) -> Result[Response, HttpError] uses net
fn listen(port: Int, host: String = "127.0.0.1") -> Result[Server, HttpError] uses net
    // binds now; port 0: the OS picks one; host "0.0.0.0": reachable from other machines
impl Server {
    fn port(self) -> Int
    fn serve(self, handler: fn(Request) -> Response) -> Result[(), HttpError] uses net
        // HTTP/1.1; a task per request; runs until its scope is cancelled
}

// std.net (TCP). A Conn, Listener or http.Server is a handle: copies refer to the same socket, which
// closes when the last copy is dropped (a Conn also on close()).
enum NetError { Refused, Timeout, Closed, Dns(host: String), Io(detail: String) }
fn connect(host: String, port: Int, timeout_ms: Int = 30000) -> Result[Conn, NetError] uses net
fn listen(port: Int, host: String = "127.0.0.1") -> Result[Listener, NetError] uses net
impl Listener {
    fn port(self) -> Int
    fn serve(self, handler: fn(Conn) -> ()) -> Result[(), NetError] uses net   // a task per connection
}
impl Conn {
    fn read(self, max: Int) -> Result[Bytes, NetError] uses net      // empty Bytes: the peer closed
    fn read_line(self) -> Result[Option[String], NetError] uses net
    fn write(self, data: Bytes) -> Result[(), NetError] uses net
    fn write_text(self, text: String) -> Result[(), NetError] uses net
    fn close(self) uses net
}
```

## std.sync

```glass-outline
// Atom[T] is the one shared, mutable thing in Glass: copies of an Atom refer to the same cell.
// Use it for state that tasks or HTTP handlers share: counters, caches. T can't contain an Atom
// or a function value. Import it with `use std.sync.{Atom}`.
impl Atom[T] {
    fn new(value: T) -> Atom[T]
    fn get(self) -> T uses state                     // a snapshot; later updates don't change it
    fn set(self, value: T) uses state
    fn update(self, f: fn(T) -> T) uses state        // atomic; f must be pure
    fn update_and_get(self, f: fn(T) -> T) -> T uses state
}
```

## std.time, std.random, std.regex, std.math

```glass-outline
// std.time
fn now() -> Instant uses clock
fn unix_ms() -> Int uses clock
fn sleep(ms: Int) uses clock                         // pauses only the current task
fn format_iso(unix_ms: Int) -> String                // "2026-12-01T09:30:00.000Z"
fn parse_iso(text: String) -> Option[Int]            // unix milliseconds
impl Instant {
    fn elapsed_ms(self) -> Int uses clock
}

// std.random (seeded and reproducible under `glass test`)
fn int(min: Int, max: Int) -> Int uses random        // both ends included
fn float() -> Float uses random                      // from 0.0 up to, not including, 1.0
fn choice[T](items: List[T]) -> Option[T] uses random
fn shuffled[T](items: List[T]) -> List[T] uses random

// std.regex. RE2 syntax: linear time, no backreferences. Use raw strings: regex.new(r"\d+").
struct Match { text: String, start: Int, end: Int }   // character positions
enum RegexError { Invalid(pattern: String, detail: String) }
fn new(pattern: String) -> Result[Regex, RegexError]
impl Regex {
    fn is_match(self, text: String) -> Bool
    fn find(self, text: String) -> Option[Match]
    fn find_all(self, text: String) -> List[String]
    fn captures(self, text: String) -> Option[List[String]]   // [0] is the whole match; "" for an unmatched group
    fn replace_all(self, text: String, with: String) -> String   // `$1` in `with` is group 1
    fn split(self, text: String) -> List[String]
}

// std.math
const PI: Float
const E: Float
```
