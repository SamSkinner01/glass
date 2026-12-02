# 6. Error handling

Glass has no exceptions and no null:
- A function that can fail returns `Result[T, E]`.
- A value that might be missing is an `Option[T]`.

Both show up in the signature, so you always know what can go wrong.

## Result and `?`

```glass
use std.fs

fn read_number(path: String) -> Result[Int, String] uses fs {
    let text = fs.read_text(path).map_err(fn(e) => "can't read ${path}: ${e}")?
    text.trim().parse_int().ok_or("${path} doesn't contain a number")
}
```

- **`?` unwraps or returns.** Put `?` after a `Result`. If the result is `Ok(v)`, you get `v`. If it's `Err(e)`, the function returns `Err(e)` immediately.
- **Error types must match exactly.** The error type has to be the function's own error type. Convert with `.map_err(...)`, because Glass never converts errors automatically.
- **`ok_or` turns an `Option` into a `Result`.**
- **`?` needs a matching return type.** On a `Result`, the function must return a `Result`. On an `Option`, it must return an `Option`.

## Defining your own errors

`String` errors are fine for small scripts. In larger code, use an enum so callers can react to each case:

```glass
use std.fs

/// Why a config file couldn't be loaded.
pub enum ConfigError {
    Unreadable(path: String, detail: String),
    MissingKey(key: String),
    BadValue(key: String, value: String),
}

/// Server settings.
pub struct Config {
    host: String,
    port: Int,
}

/// Reads `key = value` lines from the file at `path`.
pub fn load_config(path: String) -> Result[Config, ConfigError] uses fs {
    let text = fs.read_text(path)
        .map_err(fn(e) => ConfigError.Unreadable(path: path, detail: "${e}"))?
    var values: Map[String, String] = [:]
    for line in text.lines() {
        let parts = line.split("=")
        if parts.len() == 2 {
            values[parts[0].trim()] = parts[1].trim()
        }
    }
    let host = values.get("host").ok_or(ConfigError.MissingKey(key: "host"))?
    let port_text = values.get("port").ok_or(ConfigError.MissingKey(key: "port"))?
    let port = port_text.parse_int()
        .ok_or(ConfigError.BadValue(key: "port", value: port_text))?
    Ok(Config { host, port })
}
```

Callers decide what each failure means:

```glass
match load_config("app.conf") {
    Ok(config) => print("listening on ${config.host}:${config.port}"),
    Err(ConfigError.MissingKey(key)) => eprint("add `${key}` to app.conf"),
    Err(e) => eprint("config problem: ${e}"),
}
```

Printing an error shows the variant as you'd write it, so the last arm prints something like `config problem: ConfigError.BadValue(key: "port", value: "80a")`.

## Option and `?`

Inside a function that returns an `Option`, `?` works on `Option` values:

```glass
fn initials(full_name: String) -> Option[String] {
    let parts = full_name.split_whitespace()
    let first = parts.first()?.chars().first()?
    let last = parts.last()?.chars().first()?
    Some("${first}${last}")
}
```

## Handy methods

| Method | What it does |
|---|---|
| `x.unwrap_or(default)` | the value, or `default` |
| `x.map(f)` | transforms the success value |
| `r.map_err(f)` | transforms the error |
| `x.and_then(f)` | chains another step that can fail |
| `o.ok_or(err)` | turns an `Option` into a `Result` |
| `r.ok()` | turns a `Result` into an `Option` |
| `x.expect("reason")` | the value, or a panic with your reason |

## Panics are for bugs

A panic stops the program with a report: the message, the location, and a stack trace. In dev builds, the trace includes argument values.

Glass code can't catch panics. So never use them for things that can legitimately go wrong, like a missing file or bad user input. Those are `Result`s.

**What causes a panic:**
- failed contracts and struct invariants
- integer overflow
- integer division by zero
- out-of-range indexes and missing map keys
- `todo()`
- `expect` on `None` or `Err`
- an explicit `panic("...")`

**There's no `unwrap()`.** When you know something can't fail, say why:

```glass
use std.regex

fn digits() -> regex.Regex {
    regex.new(r"\d+").expect("the pattern is a valid literal")
}
```

The reason shows up in the panic message, and it tells anyone reading the code what you were assuming.

## main can return a Result

```glass
fn main(args: List[String]) -> Result[(), ConfigError] uses fs, io {
    let path = args.get(0).unwrap_or("app.conf")
    let config = load_config(path)?
    print("port ${config.port}")
    Ok(())
}
```

- **Arguments.** `main` can take `args: List[String]`, the command-line arguments without the program name, or nothing at all.
- **Exit status.** A normal finish exits with 0. If `main` returns `Err(e)`, the program prints `error: ` and `e` to stderr and exits with 1. A panic exits with 101, so scripts can tell a bug from an expected failure.
- **Bad input is an `Err`, not a panic.** For a missing argument, write `args.get(0).ok_or("usage: tool <file>")?` with a `String` error type.

Next, [effects and permissions](07-effects-and-permissions.md).
