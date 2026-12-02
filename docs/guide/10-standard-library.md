# 10. A tour of the standard library

These are always available without importing anything:
- `print` and `eprint`
- `panic`, `todo`, `assert` and `dbg`
- `Some`, `None`, `Ok` and `Err`

Everything else comes in through `use`. The standard library is broad on purpose, so you rarely need dependencies.

Every function's exact signature is in the [standard library listing](../STDLIB.md). You can also run `glass outline std.json` (or any other module) or hover in your editor.

## JSON

```glass
use std.json

/// A repository from the API.
pub struct Repo {
    name: String,
    stars: Int,
    topics: List[String],
    homepage: Option[String],
}

fn parse_repos(text: String) -> Result[List[Repo], json.JsonError] {
    json.decode(text)
}

fn to_text(repos: List[Repo]) -> String {
    json.encode(repos)
}
```

- **The target type is inferred.** `json.decode` works out what to decode from the expected type, here the function's return type. Elsewhere, annotate the variable: `let repos: List[Repo] = json.decode(text)?`. That still works with a `map_err` in between: `let repos: List[Repo] = json.decode(text).map_err(fn(e) => "${e}")?`.
- **Fields map to JSON keys by name.** `Option` fields may be missing or `null`.
- **Numbers must fit.** A JSON number fills an `Int` field only if it's whole and in range: `8` and `8.0` work, and `8.5` is a `JsonError.Shape`.
- **Output is compact:** no spaces, struct keys in field order, map keys in insertion order. `json.encode_pretty` indents.
- **Enums have a type tag.** They encode as objects with a `"type"` key: `{"type": "Circle", "radius": 1.0}`.
- **Different key names?** Give the field its JSON name with `as`:

```glass
/// A user record from a JavaScript API.
pub struct Account {
    login: String,
    created_at: String as "createdAt",
    is_admin: Bool as "isAdmin" = false,
}
```

  The same works on enum variants (`Circle(radius: Float) as "circle"`), and `json.decode(text: text, tag: "kind")` changes the tag key. Both arguments are `String`s, so both are named.
- **Unknown shapes** can use `json.Value`, whose variants are `Null`, `Bool`, `Number`, `Text`, `Array` and `Object`.

## Files

```glass
use std.fs

fn copy_upper(from: String, to: String) -> Result[(), fs.FsError] uses fs {
    let text = fs.read_text(from)?
    fs.write_text(path: to, text: text.to_upper())
}
```

Also available:
- `fs.append_text(path:, text:)` and `fs.write_bytes`
- `fs.read_bytes`
- `fs.exists` and `fs.is_dir`
- `fs.list_dir` (names in one directory) and `fs.walk` (every file below a directory)
- `fs.make_dir`, which creates parent directories too
- `fs.copy(from:, to:)`, `fs.rename(from:, to:)` and `fs.remove`

## HTTP client

```glass
use std.http

fn first_line(url: String) -> Result[String, http.HttpError] uses net {
    let resp = http.get(url)?
    Ok(resp.body.lines().first().unwrap_or(""))
}
```

- **Responses** have `status`, `headers` and `body`.
- **POST:** `http.post(url: u, body: b)`.
- **Timeouts:** `http.get(url, timeout_ms: 2000)`.

For the HTTP server, see [Chapter 11](11-concurrency.md#a-web-server).

## Command-line arguments

Describe your options as a struct, and `cli.parse` fills it in:

```glass
use std.cli
use std.fs

/// Counts lines in a file.
struct Options {
    /// File to read.
    path: String,
    /// Don't count blank lines.
    skip_blank: Bool = false,
}

fn main(args: List[String]) -> Result[(), String] uses fs, io {
    let opts: Options = cli.parse(args).map_err(fn(e) => "${e}")?
    let text = fs.read_text(opts.path).map_err(fn(e) => "${e}")?
    let lines = text.lines()
    let counted = if opts.skip_blank {
        lines.filter(fn(l) => !l.trim().is_empty()).len()
    } else {
        lines.len()
    }
    print(counted)
    Ok(())
}
```

```sh
glass run --allow fs=.:read -- --path notes.txt --skip-blank
```

- **Flags come from field names** in kebab-case, so `skip_blank` becomes `--skip-blank`.
- **`Bool` fields are switches.**
- **Optional flags:** fields with defaults or `Option` types are optional.
- **Positional arguments:** a `List[String]` field named `rest` collects them.
- **Help text:** `--help` prints help generated from the doc comments and exits. That's why `cli.parse` uses `io`.

## CSV

```glass
use std.csv

struct Sale {
    region: String,
    amount_cents: Int,
}

fn totals_by_region(text: String) -> Result[Map[String, Int], csv.CsvError] {
    let sales: List[Sale] = csv.decode(text)?
    var totals: Map[String, Int] = [:]
    for s in sales {
        totals.update(key: s.region, default: 0, fn(t) => t + s.amount_cents)
    }
    Ok(totals)
}
```

- **Headers match field names exactly.** Nothing is trimmed or case-folded. For a header like `Order ID`, name the field with `as`: `order_id: String as "Order ID"`.
- **Quoting follows RFC 4180,** the format spreadsheets export.
- **There's no decimal type.** Store money as `Int` cents, as above, or read a `Float` and format it with `to_fixed(2)`.
- **Raw rows:** `csv.parse(text)` gives you a `List[List[String]]`.

## Regular expressions

```glass
use std.regex

fn find_numbers(text: String) -> List[String] {
    let digits = regex.new(r"\d+").expect("the pattern is a valid literal")
    digits.find_all(text)
}
```

`find_numbers("a1b22c333")` returns `["1", "22", "333"]`. Use `is_match(text)` for a yes-or-no check, and `replace_all(text:, with:)` to substitute. The syntax is RE2's, which always runs in linear time, so there are no backreferences.

## Time, randomness, environment and processes

```glass
use std.time
use std.random
use std.env
use std.proc

fn demo() -> Result[(), proc.ProcError] uses clock, random, env, proc, io {
    let start = time.now()
    let roll = random.int(min: 1, max: 6)
    let home = env.get("HOME").unwrap_or("?")
    let out = proc.run("git", args: ["status", "--short"])?
    print("rolled ${roll}; home is ${home}; git says:\n${out.stdout}")
    print("took ${start.elapsed_ms()} ms")
    Ok(())
}
```

`time.sleep(ms: 100)` pauses the current task.

## Reading input

```glass
use std.io

fn main() uses io {
    while true {
        match io.read_line() {
            Some(line) => print(line.to_upper()),
            None => break,
        }
    }
}
```

`io.read_all()` reads all of standard input at once.

## TCP

For protocols other than HTTP, `std.net` has plain TCP connections:

```glass
use std.net

fn redis_ping(host: String) -> Result[String, net.NetError] uses net {
    let conn = net.connect(host, port: 6379)?
    conn.write_text("PING\r\n")?
    let reply = conn.read_line()?.unwrap_or("")
    conn.close()
    Ok(reply)
}
```

Run it with `--allow net=HOST:6379`. On the other side, `net.listen(port)` binds a `Listener` (on 127.0.0.1 unless you pass `host:`), and `listener.serve(f)` runs `f` for each connection in its own task. Shared state between tasks uses `std.sync` ([Chapter 11](11-concurrency.md#shared-state-with-atom)).

## Math

`use std.math` gives you constants like `math.PI` and `math.E`. Most math functions are methods on numbers:
- `x.sqrt()`
- `x.pow(2.0)`
- `x.abs()`
- `x.round()`
- `n.max(m)`
- `x.sin()`, `x.cos()`, `y.atan2(x)`, `x.ln()`
- `x.to_fixed(2)` for text with two decimals

Next, [concurrency](11-concurrency.md).
