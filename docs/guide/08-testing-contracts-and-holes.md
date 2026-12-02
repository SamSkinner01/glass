# 8. Testing, contracts and holes

## Tests

```glass
fn slugify(title: String) -> String {
    title.to_lower()
        .split_whitespace()
        .join("-")
}

test "slugify joins words with dashes" {
    assert(slugify("Hello Big World") == "hello-big-world")
}
```

- **Tests live next to the code** they test, in the same file.
- **`glass test`** runs them all, and `glass test --filter slugify` runs only the tests whose names match.
- **Tests aren't part of your program.** `glass run` and `glass build` ignore them.

## `assert` shows its work

`assert` is the only assertion. When it fails, it shows the value of every part of the expression. Suppose `slugify` had split on single spaces:

```
FAIL "slugify joins words with dashes"  src/text.gls:7

  assert(slugify("Hello  Big World") == "hello-big-world")
         |                           |
         "hello--big-world"          false
```

There's no `assert_eq`, and no need to remember which argument is "expected".

## Property tests

Instead of picking examples yourself, state something that should always be true and let Glass generate the inputs:

```glass
test "slugify never produces spaces" for title: String {
    assert(!slugify(title).contains(" "))
}
```

- **Inputs come from the parameter types.** That works for any type, including your own structs and enums.
- **Edge cases come first:** `0`, `±1`, `Int.MIN`, `Int.MAX`, empty strings and lists, unusual Unicode.
- **Then inputs grow.** Random values start small and get larger over the run.
- **100 cases by default.** A failing input is shrunk to the smallest one that still fails, and printed with a seed.
- **`requires` filters inputs.** If it throws away 1,000 inputs, the test fails and suggests a range instead (below).

Here's a classic surprise:

```glass
test "division and remainder fit together" for a: Int, b: Int requires b != 0 {
    assert((a / b) * b + a % b == a)
}
```

```
FAIL "division and remainder fit together"  src/arith.gls:1
  panic: integer overflow in `a / b`
  smallest failing input: a = -9223372036854775808, b = -1
  replay: glass test --seed 81237645
```

`Int.MIN / -1` doesn't fit in 64 bits. An example-based test would almost never find that.

**Bounding inputs.** Often you only care about ordinary numbers. Give an `Int` or `Float` input a range with `in`. As in loops, `in a..b` excludes `b` and `in a..=b` includes it. The edge cases then become the lowest and highest values in the range, plus 0 if it's inside:

```glass
test "addition commutes" for a: Int in -1000..1000, b: Int in -1000..1000 {
    assert(a + b == b + a)
}
```

Without the ranges, an early edge case, `Int.MAX + 1`, would overflow. (Guarding with `requires a.abs() < 1000` doesn't work either: `Int.MIN.abs()` overflows too.)

## Contracts

```glass
/// Splits `total` cents into `parts` shares that differ by at most one cent.
pub fn split_cents(total: Int, parts: Int) -> List[Int]
    requires total >= 0, parts > 0
    ensures result.len() == parts, result.sum() == total
{
    let base = total / parts
    let extra = total % parts
    (0..parts).to_list().map(fn(i) => if i < extra { base + 1 } else { base })
}
```

- **`requires`** is what callers must guarantee.
- **`ensures`** is what the function promises. Separate several clauses with commas, as above. Inside it, `result` is the return value, and `old(expr)` is the value `expr` had when the function started. That's how a `var self` method describes its change: `ensures self.items.len() == old(self.items.len()) + 1`.
- **Contracts are checked at run time, and the report blames the right party:**

```
panic: precondition failed: parts > 0
  in call: split_cents(total: 100, parts: 0)
  at src/report.gls:42:15  (the caller broke the contract)
```

- **When contracts are checked:**
  - Dev and test builds check all of them.
  - Release builds check only `requires` and struct invariants.
  - `--contracts=all|requires|none` overrides either default.
- **Contracts are documentation.** They show up on hover and in `glass outline`, and they can't go out of date.
- **They pair well with property tests.** A property test that calls `split_cents` checks its `ensures` on every generated input.

## Struct invariants

A struct can state a rule that all of its values follow, using the same `requires` syntax:

```glass
/// A range of days, start first.
pub struct DateRange
    requires start <= end
{
    start: Int,
    end: Int,
}
```

- **Checked whenever a value is made or changed:** by a struct literal, by `json.decode` (which returns an `Err` for bad data), after a direct field assignment like `r.end = 3`, and whenever a `var self` method returns, including an early `return`. Inside a method, the rule may be broken temporarily.
- **Property tests respect it.** A test that takes a `DateRange` input only ever gets valid ranges.
- **The report blames the code** that built or changed the value.

## Holes: sketch first, fill in later

`todo()` stands in for any expression. Code with holes still type-checks, so you can write the outline and the tests first:

```glass
/// Parses "90s", "5m" or "2h" into seconds.
pub fn parse_duration(text: String) -> Result[Int, String] {
    if text.is_empty() {
        return Err("empty duration")
    }
    todo()
}

test "parses minutes" {
    assert(parse_duration("5m") == Ok(300))
}
```

`glass check` reports each hole with what it needs:

```
warning[W0101]: unfilled hole
  --> src/duration.gls:6:5
   |
 6 |     todo()
   |     ^^^^^^ expected Result[Int, String]
   |
   = in scope: text: String
```

In VS Code, hovering over the `todo()` shows the same information. Running code that reaches a hole panics with "not implemented", so a test that hits one fails clearly.

Next, [modules and packages](09-modules-and-packages.md).
