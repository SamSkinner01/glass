# 4. Structs, enums and pattern matching

## Structs

```glass
/// Someone who can sign in.
pub struct User {
    name: String,
    email: String,
    admin: Bool = false,
}

let ada = User { name: "Ada", email: "ada@example.com" }
print(ada.name)
```

You have to give every field that doesn't have a default. When a variable already has the field's name, the name alone is enough: `User { name, email }`.

Two more things a struct can declare, covered later:
- **Rules its values must follow**, such as `requires start <= end` ([Chapter 8](08-testing-contracts-and-holes.md#struct-invariants)).
- **Different names in JSON**, such as `created_at: String as "createdAt"` ([Chapter 10](10-standard-library.md#json)).

## Values are copied

```glass
var a = User { name: "Ada", email: "ada@example.com" }
var b = a
b.name = "Grace"
print(a.name)     // Ada: changing b didn't touch a
```

This applies to everything (lists, maps, structs) and to function arguments as well. **A function can't modify what you pass it.** To change something, a function returns the new value:

```glass
fn promote(user: User) -> User {
    var u = user
    u.admin = true
    u
}

let boss = promote(ada)
```

*Why:* in Python or JavaScript, any function you call might quietly change your list. In Glass, a function's effect on your data is always its return value.

*Isn't copying slow?* No. A copy shares memory until one side actually changes it. When nothing else holds a value, Glass updates it in place.

**Changing part of a value.** Assign through any chain of fields and indexes that starts at a `var` variable, and Glass changes that part in place:

```glass
var team = load_team()
team.members[0].admin = true
team.scores["ada"] += 10
```

## Enums

An enum is a value that is exactly one of several variants, and each variant can carry data:

```glass
/// A shape to draw.
pub enum Shape {
    Circle(radius: Float),
    Rect(width: Float, height: Float),
    Empty,
}

let c = Shape.Circle(radius: 2.0)
let r = Shape.Rect(width: 3.0, height: 4.0)
```

- **Variants are always written with their type name:** `Shape.Circle`, never just `Circle`.
- **Payload fields always have names**, which makes data self-describing.

## match

```glass
use std.math

fn area(shape: Shape) -> Float {
    match shape {
        Shape.Circle(radius) => math.PI * radius * radius,
        Shape.Rect(width, height) => width * height,
        Shape.Empty => 0.0,
    }
}
```

**`match` must cover every case.** Delete the `Shape.Empty` arm and you get:

```
error[E0410]: match is missing a case: Shape.Empty
  = fix: add `Shape.Empty => todo(),`
```

**Patterns:**

| Pattern | Matches |
|---|---|
| `42`, `"GET"`, `'a'`, `true` | that exact value |
| `x` | anything, and names it `x` |
| `_` | anything, without naming it |
| `(a, b)` | tuples |
| `Some(x)`, `None`, `Ok(v)`, `Err(e)` | options and results |
| `Shape.Circle(radius)` | a circle, binding its `radius` field |
| `Shape.Rect(width: w, ..)` | a rectangle, binding `width` as `w` and ignoring the rest |
| `Shape.Rect(..)` | any rectangle, ignoring its fields |
| `p \| q` | either pattern |

**Fields are matched by name, not position.** `Shape.Circle(r)` is an error because the field is called `radius`, and there's no positional `Shape.Circle(_)`: write `Shape.Circle(..)`. A variant from another module is written in full, such as `Err(http.HttpError.Timeout)`.

**Guards** add a condition to an arm:

```glass
fn classify(n: Int) -> String {
    match n {
        0 => "zero",
        x if x < 0 => "negative",
        _ => "positive",
    }
}
```

**An arm can update a variable.** An arm's body can be an assignment, which is handy for parsing flags:

```glass
fn parse_flags(args: List[String]) -> (Bool, Bool) {
    var verbose = false
    var dry_run = false
    for a in args {
        match a {
            "-v" => verbose = true,
            "-n" => dry_run = true,
            _ => {},
        }
    }
    (verbose, dry_run)
}
```

**Avoid `_` on your own enums.** It works, but it produces a warning. If you add a `Shape.Triangle` later, the compiler can only point you to every `match` that needs updating if the variants are listed explicitly.

## Option and Result

Glass has no `null`. A value that might be absent is an `Option[T]`, which is either `Some(value)` or `None`:

```glass
match users.get(0) {
    Some(user) => print("first user: ${user.name}"),
    None => print("no users yet"),
}
```

`Result[T, E]` is either `Ok(value)` or `Err(error)`. [Chapter 6](06-error-handling.md) is all about it.

## Tuples

```glass
let pair = ("Ada", 36)
print(pair.0)                  // Ada
let (name, age) = pair

fn min_max(xs: List[Int]) -> Option[(Int, Int)] {
    Some((xs.min()?, xs.max()?))
}
```

## Recursive types

Enums can contain themselves. No `Box` is needed:

```glass
/// An arithmetic expression.
pub enum Expr {
    Num(value: Int),
    Add(left: Expr, right: Expr),
    Mul(left: Expr, right: Expr),
}

fn eval(e: Expr) -> Int {
    match e {
        Expr.Num(value) => value,
        Expr.Add(left, right) => eval(left) + eval(right),
        Expr.Mul(left, right) => eval(left) * eval(right),
    }
}

fn main() uses io {
    // (2 + 3) * 4
    let e = Expr.Mul(
        left: Expr.Add(left: Expr.Num(value: 2), right: Expr.Num(value: 3)),
        right: Expr.Num(value: 4),
    )
    print(eval(e))       // 20
}
```

## What you get for free

Every struct and enum automatically supports:
- **`==`** (structural equality) and use as a `Map` key or `Set` member
- **printing**: `print(ada)` shows `User { name: "Ada", email: "ada@example.com", admin: false }`
- **JSON**: `json.encode(ada)` and `json.decode(text)` ([Chapter 10](10-standard-library.md))

The exceptions: a type with a function in one of its fields gets none of these, and a type with a `Float` field can't be a `Map` key or `Set` member. Floats can't be hashed reliably, because `NaN` never equals itself.

Ordering isn't automatic, because sorting structs by field order would be an invisible rule. Sort by a key instead: `users.sorted_by(fn(u) => u.name)`.

Next, [collections and strings](05-collections-and-strings.md).
