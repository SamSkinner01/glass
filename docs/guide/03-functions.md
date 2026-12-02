# 3. Functions

## Defining functions

```glass
fn area(width: Float, height: Float) -> Float {
    width * height
}
```

- **Types on parameters and the return type are required.** Leave out `-> T` when the function returns nothing.
- **The last expression is the return value.** `return` is for leaving early:

```glass
fn first_negative(xs: List[Int]) -> Option[Int] {
    for x in xs {
        if x < 0 {
            return Some(x)
        }
    }
    None
}
```

*Why annotate signatures but not local variables?* A signature is the contract other code relies on. Hover and `glass outline` show it without the body, so it has to be complete. Inside a body everything is visible, so the compiler can work types out.

## Named arguments

When a call passes two or more arguments to parameters of the same type, you have to name every one of them, including the first:

```glass
let a = area(width: 3.0, height: 4.0)   // required: both parameters are Float
let b = area(3.0, 4.0)                  // error E0207, with a fix that adds the names
```

*Why:* with `area(4.0, 3.0)` swapped by accident, the program would still compile and quietly compute the wrong thing. Requiring names makes that mistake impossible. It's one of the most common bugs in any language.

For parameters whose types differ, naming is optional. Sometimes it still reads better:

```glass
fn repeat_word(word: String, times: Int) -> String {
    word.repeat(times)
}

let x = repeat_word("ha", 3)
let y = repeat_word("ha", times: 3)
```

A few details:
- **The receiver doesn't count.** That's why symmetric operations are methods: `a.max(b)` needs no names.
- **Named means all of them.** `json.decode` takes a `text` and a `tag`, both `String`, so passing both is `json.decode(text: t, tag: "kind")`. Naming only the second isn't enough.
- **Generic parameters count as the same type as everything else.** `insert(at: Int, value: T)` could receive two `Int`s for a `List[Int]`, so you write `xs.insert(at: 0, value: 5)`.
- **Calls through a function value are exempt.** A type like `fn(Int, Int) -> Int` has no parameter names to use.

## Default values

```glass
fn connect(host: String, port: Int = 443, timeout_ms: Int = 5000) -> Connection uses net {
    todo()
}

let c1 = connect("example.com")
let c2 = connect("example.com", port: 8443, timeout_ms: 1000)
```

- **Defaults must be literal constants**, such as numbers, strings, `true`, `[]` or `[:]`. That way the signature shows exactly what you get.
- **Named arguments still apply.** `port` and `timeout_ms` are both `Int`, so when you pass both, you have to name them.

(`todo()` is a placeholder for code you haven't written yet. See [Chapter 8](08-testing-contracts-and-holes.md).)

## Lambdas and function values

```glass
let double = fn(x: Int) => x * 2
let evens = numbers.filter(fn(n) => n % 2 == 0)
let lengths = words.map(fn(w) => w.len())
let total = prices.fold(0.0, fn(sum, p) => sum + p)
```

- **Inference.** When a lambda is passed to a function, its parameter types are inferred. A standalone lambda like `double` needs annotations.
- **Block bodies.** A lambda's body can be a block:

```glass
let describe = fn(n: Int) => {
    let kind = if n % 2 == 0 { "even" } else { "odd" }
    "${n} is ${kind}"
}
```

- **Early exits stay inside.** `return` and `?` in a lambda leave only the lambda, as in Rust and JavaScript. `break` and `continue` can't reach through a lambda to an outer loop.
- **Capture by value.** Lambdas capture variables by value. A lambda sees each value as it was when the lambda was created, and it can't change the caller's variables.
- **Functions are values.** Named functions can be passed around too: `numbers.map(double)`.
- **Function types** look like `fn(Int) -> Int`:

```glass
fn apply_twice(f: fn(Int) -> Int, x: Int) -> Int {
    f(f(x))
}
```

## Methods

```glass
/// Counts up from zero.
pub struct Counter {
    count: Int,
}

impl Counter {
    /// A counter at zero.
    pub fn new() -> Self {
        Counter { count: 0 }
    }

    /// The current count.
    pub fn value(self) -> Int {
        self.count
    }

    /// Adds `by` to the count.
    pub fn increment(var self, by: Int = 1) {
        self.count += by
    }
}

fn main() uses io {
    var c = Counter.new()
    c.increment()
    c.increment(by: 5)
    print(c.value())       // 6
}
```

- **`self` methods** read the value.
- **`var self` methods** change it, and they can return a value too, the way `pop` does. You can only call them on a `var` variable, or on part of one, such as `counters[i].increment()` ([Chapter 5](05-collections-and-strings.md)).
- **Static functions** have no `self`. Call them on the type: `Counter.new()`.
- **`Self`** is another name for the type inside its `impl`.
- **One `impl` location.** An `impl` must be in the same file as its type, so all of a type's methods are in one place.

## Generics

```glass
fn first[T](xs: List[T]) -> Option[T] {
    xs.get(0)
}

fn most_common[T: Hash](xs: List[T]) -> Option[T] {
    var counts: Map[T, Int] = [:]
    for x in xs {
        counts[x] = counts.get(x).unwrap_or(0) + 1
    }
    counts.entries()
        .sorted_by(fn(e) => -e.value)
        .first()
        .map(fn(e) => e.key)
}
```

- **Type parameters** go in square brackets.
- **Bounds:** `Eq`, `Hash`, `Ord`, `Show` and `Json`.
- **Call sites never take type arguments.** If the compiler can't work out a type, annotate the variable: `let ids: List[Int] = json.decode(text)?`.

## What Glass leaves out

- **No overloading.** Each function name has exactly one signature.
- **No variadic functions.** Pass a list instead.
- **No traits or interfaces in v1.** Use an enum when you know all the cases, or pass functions when you don't.

Next, [structs, enums and pattern matching](04-structs-enums-and-matching.md).
