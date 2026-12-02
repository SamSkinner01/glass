# 5. Collections and strings

## Lists

```glass
var xs = [3, 1, 2]
xs.push(4)
let last = xs.pop()           // Some(4)
let first = xs[0]             // 3; panics if the index is out of range
let maybe = xs.get(10)        // None
xs[0] = 30
xs.insert(at: 0, value: 7)    // names required: both could be Int
xs.remove_at(1)
```

Transforms return a **new** list and leave the original alone:

```glass
let sorted = xs.sorted()
let words = ["pear", "fig", "banana"]
let by_length = words.sorted_by(fn(w) => w.len())
let shouting = words.map(fn(w) => w.to_upper())
let long_words = words.filter(fn(w) => w.len() > 3)
let total = [1, 2, 3].sum()
let pairs = words.zip([1, 2, 3])          // [("pear", 1), ("fig", 2), ("banana", 3)]
```

**Calling a transform and ignoring the result is a compile error:**

```glass
xs.sorted()       // error: the result of `sorted` is unused. Did you mean `xs = xs.sorted()`?
```

This catches a classic mistake: in Python, `xs.sort()` sorts in place, so it's easy to expect the same here.

**Sorting.** Sort by several keys with a tuple, and sort numbers in descending order with `-`:

```glass
let ranked = players.sorted_by(fn(p) => (-p.score, p.name))
```

Sorting is stable, so equal items keep their original order.

**Chains are fast.** When the lambdas are pure, the compiler fuses a chain like `.filter(...).map(...).take(10)` into a single loop, with no intermediate lists.

**Mutating methods** need a `var` variable, or part of one:
- `push`, `insert`, `remove_at` and `clear` return `()`
- `pop` returns `Option[T]`
- to remove items by value, use `filter`: `xs = xs.filter(fn(x) => x != 3)`

They also work on a list inside another value, and change it in place: `teams[i].members.push(ada)`.

## Maps

```glass
var ages: Map[String, Int] = [:]
ages["Ada"] = 36
ages["Grace"] = 45
let a = ages["Ada"]                  // panics if the key is missing
let g = ages.get("Linus")            // None
let known = ages.contains_key("Grace")
ages.remove("Ada")

for e in ages.entries() {
    print("${e.key} is ${e.value}")
}

let ports = ["http": 80, "https": 443]
```

- **Looping.** `for` can't loop over a map directly. Loop over `entries()`, whose items have `.key` and `.value`. There's also `keys()` and `values()`.
- **Order is deterministic.** Maps remember insertion order, so iteration always gives the same order. Equality ignores order, though: two maps with the same entries are `==`. Sets work the same way.
- **Map literals** use `[key: value]`. The empty map is `[:]`.

Counting things is a common pattern. `update` inserts a starting value if the key is missing, then changes the value in place:

```glass
fn word_counts(text: String) -> Map[String, Int] {
    var counts: Map[String, Int] = [:]
    for word in text.to_lower().split_whitespace() {
        counts.update(key: word, default: 0, fn(n) => n + 1)
    }
    counts
}
```

Grouping works the same way, and `group_by` does it in one call:

```glass
fn orders_by_customer(orders: List[Order]) -> Map[String, List[Order]] {
    var groups: Map[String, List[Order]] = [:]
    for o in orders {
        groups.update(key: o.customer, default: [], fn(g) => g + [o])
    }
    groups
}

let same_thing = orders.group_by(fn(o) => o.customer)
```

Once a key exists, you can change its value in place directly: `groups["ada"].push(order)` or `counts["the"] += 1`. Like reading `m[k]`, this panics if the key is missing.

## Sets

```glass
var seen: Set[String] = Set.new()
seen.insert("a")
let has_a = seen.contains("a")       // true

let a = Set.from([1, 2, 3])
let b = Set.from([2, 3, 4])
let both = a.intersection(b)         // {2, 3}
let either = a.union(b)              // {1, 2, 3, 4}
```

## Strings in depth

Strings are immutable UTF-8 text.

```glass
let s = "Hello, wörld"
let n = s.len()                                    // 12 characters
let hello = s.slice(start: 0, end: 5)              // "Hello"
let parts = "a,b,c".split(",")                     // ["a", "b", "c"]
let words = "  two   words ".split_whitespace()    // ["two", "words"]
let clean = "  hi  ".trim()                        // "hi"
let loud = s.to_upper()
let fixed = s.replace(old: "wörld", new: "world")
let starts = s.starts_with("Hell")                 // true
let pos = s.index_of("w")                          // Some(7)
let num = "42".parse_int()                         // Some(42)
let line = ["a", "b"].join(",")                    // "a,b"
```

**Why no `s[i]`?** Depending on the language, `s[i]` means a byte, a Unicode code point or a visible character. Glass makes you choose:
- `s.chars()` gives a `List[Char]`
- `s.bytes()` gives `Bytes`

**Positions are cheap.** `len` and `slice` take constant time, even for non-ASCII text, so a loop that reads one character at a time is fine:

```glass
fn first_word(text: String) -> String {
    var i = 0
    while i < text.len() && text.slice(start: i, end: i + 1) != " " {
        i += 1
    }
    text.slice(start: 0, end: i)
}
```

When you don't need positions, `for c in text.chars()` is simpler.

## Ranges

Use `0..n` (excludes `n`) and `0..=n` (includes `n`) in `for` loops. Turn a range into a list with `.to_list()`:

```glass
let squares = (1..=5).to_list().map(fn(i) => i * i)    // [1, 4, 9, 16, 25]
```

Next, [error handling](06-error-handling.md).
