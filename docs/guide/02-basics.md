# 2. The basics

## Variables

```glass
let name = "Ada"          // immutable
var visits = 0            // mutable
visits += 1
let ratio: Float = 0.5    // optional type annotation
```

You can't reassign a `let` binding, but you can reassign a `var`. A new `let` can reuse a name, which hides the old binding: `let name = name.trim()`. A `var` can do the same, even with a function's parameter: `var items = items` gives you a copy you can change. Inside functions, types are inferred. On function signatures you write them out ([Chapter 3](03-functions.md)).

Constants live at the top level and need a type:

```glass
const MAX_USERS: Int = 100
```

## Numbers

`Int` is a 64-bit integer. `Float` is a 64-bit floating-point number.

**Overflow stops the program.** It never wraps around silently:

```glass
let big = Int.MAX
let boom = big + 1        // panics: integer overflow
```

**Int and Float never mix implicitly.** Convert explicitly:

```glass
let count = 3
let average = 10.0 / count.to_float()   // `10.0 / count` would not compile
let whole = 7.9.to_int()                 // 7: truncates toward zero
```

**Integer division truncates toward zero**, as in Rust, Go, C and JavaScript:

```glass
let a = 7 / 2       // 3
let b = -7 / 2      // -3 (Python would give -4)
let c = 7 % 3       // 1
let d = -7 % 3      // -1
let e = 7.0 / 2.0   // 3.5
```

Integer division by zero panics. Float division by zero gives infinity, as IEEE floats do everywhere.

**Bit operations** work on `Int`: `&`, `|`, `^`, `<<` and `>>`, and `!x` flips every bit. Hash functions and checksums usually want arithmetic that wraps around instead of panicking, so `Int` has `wrapping_add`, `wrapping_sub` and `wrapping_mul`:

```glass
var hash = 0xcbf29ce484222325
for b in text.bytes().to_list() {
    hash = (hash ^ b).wrapping_mul(0x100000001b3)
}
```

**Literals:**
- Underscores group digits: `1_000_000`.
- Hex and binary: `0xFF`, `0b1010`.
- Floats need digits on both sides of the point: `0.5`, not `.5`.

## Booleans and comparisons

- **Logic:** `&&`, `||` and `!`. `&&` and `||` short-circuit: the right side runs only when it's needed.
- **Comparisons:** `==`, `!=`, `<`, `<=`, `>` and `>=`.
- **`==` compares by value.** Two lists with the same elements are equal, and so are two structs with the same fields.
- **No chained comparisons.** `a < b < c` is a compile error (Python and C disagree about what it means). Write `a < b && b < c`.

## Strings

```glass
let user = "Ada"
let greeting = "Hello, ${user}! You have ${3 + 4} new messages."
let json_text = "{\"id\": 1}"          // braces are ordinary characters
let price = "$5"                        // `$` alone is ordinary too
let literal = "\${user}"                // \$ stops interpolation: prints ${user}
```

**Interpolation** is `${...}` in any double-quoted string, with any expression inside. There's no `f` prefix and no backticks.

**Habits from other languages are caught.** `"Hello {user}"` (Python, Rust, C#) and `"Hello $user"` (Kotlin) would print the braces or the dollar sign literally, so when `user` is a variable in scope, both are compile errors with a fix to `${user}`. For a literal brace in that spot, write `\{`.

**Numbers in text.** Interpolation shows a `Float` in the shortest form that reads back exactly, such as `0.1` or `2.0`. For a fixed number of decimals, use `to_fixed`: `"${price.to_fixed(2)}"` gives `"19.90"`.

**Joining strings.** `+` joins two strings. To add a number, interpolate it: `"total: ${n}"`. The expression `"total: " + n` doesn't compile.

**Multi-line strings** use triple quotes. The text starts on the line after the opening `"""` and ends before the line with the closing `"""`. That closing line's indentation is removed from every line, and you don't need to escape `"` inside:

```glass
let html = """
    <ul>
      <li>${user}</li>
    </ul>
    """
```

**Raw strings** have no escapes and no interpolation. They're handy for regexes and Windows paths:

```glass
let pattern = r"\d{3}-\d{4}"
let path = r"C:\temp\new"
```

**Characters** use single quotes: `'a'`, `'\n'`, `'é'`. You can't index a string with `s[i]`. [Chapter 5](05-collections-and-strings.md) explains why and shows what to use instead.

## Control flow

`if` is an expression, so it produces a value:

```glass
let size = if n < 10 { "small" } else if n < 100 { "medium" } else { "large" }
```

Conditions need no parentheses, but braces are required.

Loops:

```glass
for i in 0..5 {
    print(i)              // 0 1 2 3 4
}
for i in 1..=5 {
    print(i)              // 1 2 3 4 5
}
for name in ["Ada", "Grace"] {
    print(name)
}
for (i, name) in ["Ada", "Grace"].enumerate() {
    print("${i}: ${name}")
}

var n = 10
while n > 0 {
    n -= 3
}
```

- **`break` and `continue`** work as usual.
- **What Glass doesn't have:**
  - `loop {}`: use `while true`
  - labeled breaks
  - the ternary `?:`: use `if`
  - `++`: use `+= 1`

## Newlines and commas

A newline ends a statement. A statement continues onto the next line when:
- you're inside an unclosed `(`, `[` or struct literal's `{`;
- the line ends with a binary operator such as `+` or `&&` (`?` doesn't count), or with `,`, `=`, `=>` or `->`;
- the next line starts with `.` (a method chain), with `else`, or with a binary operator such as `+`, `&&` or `||`. Comment lines in between are skipped.

Newlines also don't matter in a declaration's header, between `fn` (or `struct`, `enum`, `impl`, `test`) and its `{`. That's how contracts get their own lines ([Chapter 8](08-testing-contracts-and-holes.md)).

```glass
let total = price * quantity +
    shipping                       // continues: the line above ends with +

let ok = user.active
    && user.verified               // continues: the line starts with &&

let names = users
    .filter(fn(u) => u.active)
    .map(fn(u) => u.name)          // continues: these lines start with .
```

One exception: a line can't start with `-`, because that reads as a negative number. End the line above with `-` instead. The compiler explains this and offers the fix.

You never need semicolons. If one slips in out of habit, it's accepted, and `glass fmt` removes it.

Anything that's a list uses commas, and a trailing comma is always allowed. That covers:
- arguments and parameters
- struct fields and enum variants
- match arms
- list and map literals

## Comments

```glass
// An ordinary comment.

/// A doc comment. It attaches to the next item and appears on hover and in `glass outline`.
pub fn area(width: Float, height: Float) -> Float {
    width * height
}
```

There are no `/* block comments */`.

## Naming

The compiler enforces naming, and offers an automatic fix:
- **`snake_case`** for variables, functions and modules
- **`PascalCase`** for types and enum variants
- **`SCREAMING_SNAKE_CASE`** for constants

Because of this rule, you can tell what a name refers to just by looking at it.

Next, [functions](03-functions.md).
