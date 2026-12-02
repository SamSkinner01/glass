# Parse a duration

Write the Glass module `src/solution.gls`. It parses durations such as `"90s"`, `"1h30m"` or `"2d 4h"` into a number of seconds.

## What to implement

```glass
/// Why a duration couldn't be parsed.
pub enum DurationError {
    Empty,
    Invalid(position: Int),
    Repeated(unit: String),
    OutOfOrder(unit: String),
}

/// Parses `text` into whole seconds.
pub fn parse_duration(text: String) -> Result[Int, DurationError]
```

## Rules

- A duration is one or more **parts**. A part is one or more ASCII digits immediately followed by a unit: `d` (86400 seconds), `h` (3600), `m` (60) or `s` (1). Units are lowercase. Leading zeros are allowed (`"007s"` is 7).
- Parts may be written together (`"1h30m"`) or separated by whitespace (`"1h 30m"`). Whitespace before the first part and after the last part is ignored. There is no whitespace between a number and its unit.
- Each unit may appear at most once, and units must appear from largest to smallest: d, then h, then m, then s. Any of them may be left out.
- The result is the sum of every part's seconds. Inputs in the tests never exceed 10^12 seconds.

## Errors

Scan from left to right and report the first problem found:

- `Empty`: the text is empty or only whitespace.
- `Invalid(position)`: a digit was expected but something else was found, or a unit was expected but something else was found or the text ended. `position` is the 0-based **character** index (not byte index) in the original `text` where the digit or unit was expected; at the end of the text it is the text's length in characters. Examples: `"1h30x"` → `Invalid(position: 4)`, `"1h30"` → `Invalid(position: 4)`, `"5 m"` → `Invalid(position: 1)`.
- `Repeated(unit)`: a unit that already appeared appears again, e.g. `"1h1h"` → `Repeated(unit: "h")`.
- `OutOfOrder(unit)`: a unit appears after a smaller one and hasn't appeared before, e.g. `"30m1h"` → `OutOfOrder(unit: "h")`.

No capabilities are needed: the function is pure.
