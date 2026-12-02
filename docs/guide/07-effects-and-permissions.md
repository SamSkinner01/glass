# 7. Effects and permissions

## What's an effect?

An effect is anything a function does besides compute its return value. Glass has eight:

| Effect | Covers |
|---|---|
| `io` | printing, reading standard input |
| `fs` | files and directories |
| `net` | network connections, including HTTP |
| `env` | environment variables |
| `clock` | the current time, sleeping |
| `random` | random numbers |
| `proc` | running other programs |
| `state` | reading or changing a shared `Atom` ([Chapter 11](11-concurrency.md#shared-state-with-atom)) |

Functions declare their effects with `uses`:

```glass
use std.fs
use std.time

fn log_line(path: String, message: String) -> Result[(), fs.FsError] uses fs, clock {
    let stamp = time.now()
    fs.append_text(path: path, text: "${stamp} ${message}\n")
}
```

A function without `uses` is **pure**: the same inputs always give the same output, and nothing else happens. Most of your code should be pure, with effects pushed out to the edges.

## The compiler checks

```glass
use std.fs

fn show_file(path: String) -> Result[(), fs.FsError] {   // error: no `uses`
    let text = fs.read_text(path)?
    print(text)
    Ok(())
}
```

```
error[E0601]: `show_file` performs effects it doesn't declare: fs, io
 --> src/main.gls:4:16
  |
4 |     let text = fs.read_text(path)?
  |                ^^^^^^^^^^^^^^^^^^ `fs.read_text` uses fs
5 |     print(text)
  |     ----------- `print` uses io
  |
  = fix: add `uses fs, io`
```

**Effects are transitive.** If `a` calls `b` and `b` uses `net`, then `a` must declare `net` too. That's the point: a function's signature tells you everything it might do, however deep the call goes.

You don't have to fix each caller by hand. `glass check --fix` adds the missing effect to every function in your package that needs it, in one pass.

## Debugging pure code

Adding a `print` to a pure function would make it use `io`, and then every caller too. For a quick look, use `dbg` instead. It needs no effect, prints the expression and its value to stderr, and returns the value:

```glass
fn score(word: String) -> Int {
    let base = dbg(word.len()) * 10      // prints: src/main.gls:2: word.len() = 5
    base + 1
}
```

`dbg` is only for debugging: `glass check` warns about every call, and release builds refuse to compile it.

## Effects pass through function arguments

```glass
use std.http

fn statuses(urls: List[String]) -> List[Int] uses net {
    urls.map(fn(u) => match http.get(u) {
        Ok(resp) => resp.status,
        Err(_) => 0,
    })
}
```

`map` itself is pure. A call to `map` simply has the effects of the function you pass in. Your own higher-order functions work the same way, with no extra syntax.

A function that returns a function works too. The returned function keeps the effects of the functions you passed in, plus any it lists:

```glass
use std.http

fn logged(handler: fn(http.Request) -> http.Response) -> (fn(http.Request) -> http.Response uses io) {
    fn(req) => {
        print("${req.method} ${req.path}")
        handler(req)
    }
}
```

The parentheses around the returned type matter. Without them, `uses io` would describe `logged` itself.

The exception is functions stored inside data. A field that holds a function must state its effects:

```glass
/// Callbacks for the editor.
pub struct Hooks {
    on_save: fn(String) -> () uses io,
}
```

If your function stores one of its function parameters in a field like this, the parameter takes on the field's effects. Hover shows this, and the compiler names the field if a caller passes something that doesn't fit.

## Permissions at run time

Declaring effects is half the story. Whoever runs the program also has to grant permission:
- `io`, `clock`, `random` and `state` are allowed by default.
- Everything else must be granted with `--allow`.

```sh
glass run fetch.gls --allow net=api.example.com
glass run sync.gls --allow fs=./data:read --allow fs=./out:write
glass run tool.gls --allow env=HOME --allow proc=git
glass run server.gls --allow net=listen:8080
```

| Grant | Allows |
|---|---|
| `net=HOST` or `net=HOST:PORT` | outgoing connections to that host |
| `net=listen:PORT` | accepting connections on that port |
| `net=*` | any host (use sparingly) |
| `fs=PATH:read` | reading anything under PATH |
| `fs=PATH:write` | reading and writing under PATH |
| `env=NAME` | reading that environment variable |
| `proc=PROGRAM` | running that program |

If a program tries something you didn't grant, it stops and tells you exactly which flag would allow it:

```
panic: capability net:tracker.example.net not granted
  rerun with --allow net=tracker.example.net
```

To see what a program might do before you run it, use `glass check --json`. Its output lists the program's effects. Add the `--allow` flags you plan to use, and it lists those too, marking any that are *unbounded* (see below).

**Careful with `proc`.** Glass's runtime doesn't check what a program you allow with `proc=PROGRAM` does. Only the operating system's sandbox limits it, and that can't check hostnames. With any network grant, `--allow proc=curl` can reach any host on the granted ports. `glass check` warns about such grants:

```sh
glass check --allow proc=curl --allow net=api.example.com:443
```

```
warning: --allow proc=curl is unbounded: the OS sandbox can't check host names, so with net=api.example.com:443 a child process can connect to any host on port 443
```

A `proc` grant is also unbounded when an `fs` grant names a path that doesn't exist yet (the sandbox then covers its parent directory), or on a system where the sandbox isn't enforced. And whatever your `env` grants say, a program you run sees all your environment variables.

## Built binaries

```sh
glass build --release --allow net=api.example.com -o fetcher
```

The grants are baked into the binary, so `fetcher` can reach `api.example.com` and nothing else, with no flags needed when you run it.

Two layers enforce this:
- Glass's runtime checks every call.
- The operating system sandbox acts as a backstop.

## The operating system sandbox

When a program starts, it also locks itself down with the operating system's sandbox, using the same grants. The runtime's checks come first and give the helpful errors. The sandbox only matters if something gets past them, such as a bug in the compiler. Then the call simply fails with "permission denied".

On Linux, the sandbox uses Landlock and seccomp:
- **Files:** the program can read only under `fs=PATH:read` grants and write only under `fs=PATH:write` grants. A few system files stay readable so it keeps working: shared libraries, `/dev/null`, `/dev/urandom` and its own `/proc/self`, plus the DNS settings and TLS certificates when it has a network grant.
- **Network:** TCP connections go only to granted ports, and listening only to `net=listen` ports. Without a `net` grant, the program can't open an internet socket at all, so UDP is blocked too.
- **Programs:** only the `proc=PROGRAM` programs can run, as found on `PATH` when the program starts. Without a `proc` grant, nothing can.
- **Always off:** debugging other processes, loading kernel modules, mounting file systems and a few other things no Glass program needs.

The sandbox is coarser than the runtime:
- It checks ports, not hostnames. For the program itself the runtime still checks hosts, but a `proc` child can reach any host on the granted ports.
- The operating system can only protect paths that exist. A grant for a path that doesn't exist yet covers the nearest parent directory that does.
- Removing or renaming a granted path itself, rather than something inside it, is refused.

Older Linux kernels support less of this, and the program then runs with whatever the kernel offers. Landlock needs Linux 5.13, and its network rules need Linux 6.7. Where Landlock can't limit which UNIX sockets a program connects to, it can't use UNIX sockets at all.

On macOS the sandbox isn't enforced yet, so only the runtime's checks apply. `glass check --allow` therefore marks every `proc` grant there as unbounded.

## Effects in tests

A `test` block needs no `uses`, so it can call any function. What it can actually touch is limited by the controlled environment it runs in:
- the clock is frozen
- randomness is seeded
- files go to a fresh temporary directory
- `net`, `env` and `proc` are off unless you pass `glass test --allow ...`

## Why bother?

- **Reviewing code,** especially code an AI wrote: the signature tells you what it can touch.
- **Running code you don't fully trust:** it can't exceed what you granted.
- **Testing:** pure functions need no mocks, and effectful ones run in a sandbox.

Next, [testing, contracts and holes](08-testing-contracts-and-holes.md).
