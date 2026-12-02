# 11. Concurrency

Glass runs work in parallel with two keywords, `scope` and `spawn`:
- There is no `async`/`await`, so functions don't come in two colors.
- There are no locks to manage, and data races are impossible.

## `scope` and `spawn`

```glass
use std.http

fn status_of(url: String) -> Int uses net {
    match http.get(url) {
        Ok(resp) => resp.status,
        Err(_) => 0,
    }
}

fn two_statuses(a: String, b: String) -> (Int, Int) uses net {
    scope {
        let first = spawn status_of(a)
        let second = spawn status_of(b)
        (first.join(), second.join())
    }
}
```

- **`spawn` starts a task.** `spawn expr` starts computing `expr` in a new task and gives you a `Task[T]`.
- **`.join()` waits.** It waits for the task and gives you its `T`.
- **A scope waits for its tasks.** When the `scope` block ends, it waits for any task still running. Nothing outlives the scope, so by the time `two_statuses` returns, all of its work is done.
- **Task code is ordinary code.** A blocking call like `http.get` pauses only that task, while other tasks keep running across all your CPU cores.

## Many tasks

```glass
fn all_statuses(urls: List[String]) -> List[Int] uses net {
    scope {
        let tasks = urls.map(fn(url) => spawn status_of(url))
        tasks.map(fn(t) => t.join())
    }
}
```

Tasks are cheap, so tens of thousands at once is fine for Glass. The server on the other end may disagree. `par_map` runs a function over a list with a limit on how many calls run at once, keeps the results in order, and needs no `scope`:

```glass
fn polite_statuses(urls: List[String]) -> List[Int] uses net {
    urls.par_map(fn(url) => status_of(url), max_tasks: 16)
}
```

Leave out `max_tasks` and it runs one task per CPU core, which suits pure CPU work.

Pure CPU work runs in parallel too:

```glass
fn count_primes(from: Int, to: Int) -> Int {
    (from..to).to_list().filter(fn(n) => is_prime(n)).len()
}

fn total_primes(limit: Int, chunks: Int) -> Int {
    let size = limit / chunks + 1
    scope {
        let tasks = (0..chunks).to_list()
            .map(fn(i) => spawn count_primes(from: i * size, to: (i * size + size).min(limit)))
        tasks.map(fn(t) => t.join()).sum()
    }
}
```

## The rules

1. **`spawn` only appears inside a `scope`** in the same function. Lambdas passed to calls inside the scope are fine, as in the examples above.
2. **A task can't leave its scope.** You can't return it, store it in a struct field, assign it to a variable from outside the scope, or mention `Task` in a signature. Local variables and lists are fine. The same goes for a function that calls `spawn`.
3. **Leaving early cancels.** If `return`, `?` or `break` leaves the scope early, its unfinished tasks are cancelled, and the scope waits for them to stop.
4. **Tasks share nothing mutable, except an `Atom`.** Each task works on its own copies and hands back a result. That's why there are no data races. Copies are cheap: a value is shared until someone changes it (copy-on-write), so a thousand tasks can read one large `Map` without copying it. Channels aren't in v1.
5. **Effects add up.** Whatever spawned code does counts toward your function's `uses`.
6. **Unused tasks are errors, like any unused value.** To start one and ignore its result, write `let _ = spawn log_event(e)`. The scope still waits for it.

## When things fail

- **Expected failures** should come back as values. Have the task return a `Result`, and `join()` gives you that `Result`.
- **A panic in a task** cancels the other tasks in the scope, and the panic propagates out of the scope. Cancelled tasks stop at their next effect or `join`.

## Shared state with Atom

Sometimes tasks really do need to share something, like a counter or a cache. An `Atom` is a cell whose copies all point at the same value:

```glass
use std.fs
use std.sync.{Atom}

fn count_words(files: List[String]) -> Int uses fs, state {
    let total = Atom.new(0)
    let _ = files.par_map(fn(path) => {
        let words = match fs.read_text(path) {
            Ok(text) => text.split_whitespace().len(),
            Err(_) => 0,
        }
        total.update(fn(n) => n + words)
    })
    total.get()
}
```

- **`update` is atomic.** It applies a function to the current value while no other task can change it. The function must be pure, so it can't wait on anything.
- **`get` returns a snapshot,** which later updates don't change.
- **Using an Atom is the `state` effect.** It's allowed by default, but it shows in the signature, so a pure function never secretly depends on shared state.
- **Prefer results.** Returning values from tasks is still simpler to test. Here, `files.par_map(...).sum()` would do the same job without an Atom.

## Determinism in tests

- **Under `glass run`,** output from different tasks may interleave differently from run to run.
- **Under `glass test`,** tasks are scheduled deterministically from the test's seed. If a test fails because of ordering, `--seed` reproduces it exactly. Network and file calls run one at a time on the test's thread, so they take part in that schedule. The exception is a test that binds a server with `http.listen` or `net.listen`: its tasks can be that server's clients ([below](#testing-against-a-running-server)), and the network's timing then decides when replies arrive. A test that waits forever fails with T0004 after 10 s (`--timeout-ms` changes the limit).

## A web server

```glass
use std.http
use std.json

struct Greeting {
    message: String,
}

fn handle(req: http.Request) -> http.Response {
    match req.path {
        "/health" => http.Response { status: 200, body: "ok" },
        "/hello" => {
            let name = req.query.get("name").unwrap_or("world")
            let body = json.encode(Greeting { message: "Hello, ${name}!" })
            http.Response { status: 200, headers: ["content-type": "application/json"], body: body }
        },
        _ => http.Response { status: 404, body: "not found" },
    }
}

fn main() -> Result[(), http.HttpError] uses net, io {
    let server = http.listen(8080)?
    print("listening on http://localhost:${server.port()}")
    server.serve(handle)
}
```

```sh
glass run --allow net=listen:8080
curl "localhost:8080/hello?name=Ada"     # {"message":"Hello, Ada!"}
```

- **`http.listen` binds the port, and `serve` answers requests.** Every request runs in its own task, and `serve` runs until its task is cancelled.
- **Only this machine can connect by default:** `listen` binds 127.0.0.1. `http.listen(8080, host: "0.0.0.0")` accepts connections from other machines too.
- **`req.path` doesn't include the query string.** `/hello?name=Ada` has the path `/hello`, and `name` is in `req.query`.
- **Handlers share state through an `Atom`,** such as a request counter: create it in `main` and use it inside the handler lambda. Durable data belongs in files or a database service.
- **`handle` is pure,** so you can test it without a network:

```glass
test "unknown paths are 404" {
    let req = http.Request { method: "GET", path: "/nope" }
    assert(handle(req).status == 404)
}
```

### Testing against a running server

To test the server as a client sees it, bind port 0 so the OS picks a free port, and serve in a task. The socket is bound when `listen` returns, so the client can connect straight away, with no sleeping or retrying. Leaving the scope with `return` cancels `serve`:

```glass
test "the server answers /health" {
    let server = http.listen(0).expect("bound")
    scope {
        let _ = spawn server.serve(handle)
        let resp = http.get("http://127.0.0.1:${server.port()}/health").expect("reachable")
        assert(resp.body == "ok")
        return
    }
}
```

```sh
glass test --allow net=listen:0 --allow net=127.0.0.1
```

Without the `return`, the scope would wait for `serve`, which never ends, and the test would fail with T0004. `std.net` works the same way: `net.listen(0)` returns a `Listener`, and `listener.serve(handler)` runs `handler` for each connection.

Next, [tools and editor setup](12-tools-and-editors.md).
