# 13. Coming from other languages

Glass borrows most of its syntax, so these tables cover only the differences that will catch you out. The compiler knows most of these habits too: write the other language's form by mistake and the error offers the Glass version as a fix.

## From Python

| Python | Glass |
|---|---|
| indentation | braces `{ }` |
| `f"Hi {name}"` | `"Hi ${name}"` (every string interpolates) |
| `x = 1` | `let x = 1`, or `var x = 1` if it changes |
| `len(xs)` | `xs.len()` |
| `sorted(xs)`, `xs.sort()` | `xs.sorted()` (returns a new list) |
| `{"a": 1}`, `{}` | `["a": 1]`, `[:]` |
| `for i in range(n)` | `for i in 0..n` |
| `and`, `or`, `not` | `&&`, `\|\|`, `!` |
| `-7 // 2 == -4` | `-7 / 2 == -3` (truncates toward zero) |
| `1 < x < 5` | `1 < x && x < 5` |
| `None` | `Option`: `Some(x)` or `None` |
| `raise` / `try` | return `Result`, propagate with `?` |
| `"n=" + str(5)` | `"n=${5}"` |
| `f"{x:.2f}"` | `"${x.to_fixed(2)}"` |
| `lambda x: x + 1` | `fn(x) => x + 1` |
| `xs.remove(value)` | `xs = xs.filter(fn(x) => x != value)` (`remove_at(i)` removes by position) |
| `for k, v in d.items()` | `for e in m.entries()`, then `e.key` and `e.value` |
| `counts[k] += 1` with a `defaultdict` | `counts.update(key: k, default: 0, fn(n) => n + 1)` |
| `sys.argv` | `fn main(args: List[String])` |
| a function changes the list you passed it | can't happen: arguments are copies |
| `print(x)` | `print(x)`, but the function needs `uses io` |

## From JavaScript and TypeScript

| JS/TS | Glass |
|---|---|
| `const`, `let` | `let`, `var` |
| `` `Hi ${name}` `` | `"Hi ${name}"` |
| `===` | `==`, which compares structurally (two equal objects are equal) |
| `null`, `undefined` | `Option` |
| `x => x + 1` | `fn(x) => x + 1` |
| `arr.length` | `arr.len()` |
| `x.toString()`, `x.toFixed(2)` | `"${x}"`, `x.to_fixed(2)` |
| `async`/`await`, `Promise.all` | `scope` and `spawn` ([Chapter 11](11-concurrency.md)) |
| objects are shared references | values are copied |
| `{ key: 1 }` as a dictionary | `["key": 1]` |
| `throw` / `try` | `Result` and `?` |
| `npm install anything` | git dependencies pinned to a commit, with effect limits |

## From Rust

| Rust | Glass |
|---|---|
| `::` | `.` everywhere |
| `let mut` | `var` |
| `loop { ... }` | `while true { ... }` |
| `Vec<T>`, `HashMap<K, V>` | `List[T]`, `Map[K, V]` (square brackets) |
| `&`, `&mut`, lifetimes, `Box` | none: values are copied and recursion is boxed for you |
| `#[derive(...)]` | automatic: `==`, hashing, printing, JSON |
| traits | not in v1: use enums or pass functions |
| `.unwrap()` | `.expect("why it can't fail")` |
| `?` with `From` conversion | `?` with exact types; convert with `.map_err` |
| `.iter().map(f).collect()` | `.map(f)` |
| `v.sort()` | `v = v.sorted()` |
| `if let Some(x) = y` | `match y { Some(x) => ..., None => ... }` |
| `println!("{}", x)` | `print(x)` or `print("${x}")` |
| `vec![1, 2]`, `format!("n={}", n)`, `assert_eq!(a, b)` | `[1, 2]`, `"n=${n}"`, `assert(a == b)`: Glass has no macros |
| `x.to_string()` | `"${x}"` |
| `\|x\| x + 1` | `fn(x) => x + 1` |
| semicolons | newlines (a stray `;` is accepted, and `glass fmt` removes it) |
| shadowing, `Self`, `Point { x, y }` | the same: all three work in Glass |
| `unsafe` | doesn't exist |

## From Go

| Go | Glass |
|---|---|
| `x := 1` | `let x = 1` |
| `if err != nil { return err }` | `?` |
| `nil` | `Option` |
| goroutines and channels | `scope` and `spawn`, structured; no channels in v1 |
| a worker pool | `xs.par_map(f, max_tasks: 8)` |
| `sync.Mutex` around shared data | `Atom` ([Chapter 11](11-concurrency.md#shared-state-with-atom)) |
| `func f[T any]` | `fn f[T]` (familiar brackets) |
| capitalized names export | `pub` |
| `for i := 0; i < n; i++` | `for i in 0..n` |
| `fmt.Println(x)` | `print(x)` |
| interfaces | not in v1: use enums or pass functions |
| `go.mod` versions | git commits plus content hashes in `glass.lock` |
