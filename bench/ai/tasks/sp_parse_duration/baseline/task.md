# Parse a duration

Write the Python module `solution.py`. It parses durations such as `"90s"`, `"1h30m"` or `"2d 4h"` into a number of seconds.

## What to implement

```python
class DurationError(Exception):
    """Why a duration couldn't be parsed.

    kind is "empty", "invalid", "repeated" or "out_of_order".
    position is set for "invalid"; unit is set for "repeated" and "out_of_order".
    """

    def __init__(self, kind: str, position: int | None = None, unit: str | None = None):
        super().__init__(kind, position, unit)
        self.kind = kind
        self.position = position
        self.unit = unit


def parse_duration(text: str) -> int:
    """Parses `text` into whole seconds; raises DurationError."""
```

Include the `DurationError` class exactly as shown.

## Rules

- A duration is one or more **parts**. A part is one or more ASCII digits immediately followed by a unit: `d` (86400 seconds), `h` (3600), `m` (60) or `s` (1). Units are lowercase. Leading zeros are allowed (`"007s"` is 7).
- Parts may be written together (`"1h30m"`) or separated by whitespace (`"1h 30m"`). Whitespace before the first part and after the last part is ignored. There is no whitespace between a number and its unit.
- Each unit may appear at most once, and units must appear from largest to smallest: d, then h, then m, then s. Any of them may be left out.
- The result is the sum of every part's seconds. Inputs in the tests never exceed 10^12 seconds.

## Errors

Scan from left to right and raise for the first problem found:

- `DurationError("empty")`: the text is empty or only whitespace.
- `DurationError("invalid", position=...)`: a digit was expected but something else was found, or a unit was expected but something else was found or the text ended. `position` is the 0-based character index in the original `text` where the digit or unit was expected; at the end of the text it is `len(text)`. Examples: `"1h30x"` → position 4, `"1h30"` → position 4, `"5 m"` → position 1.
- `DurationError("repeated", unit=...)`: a unit that already appeared appears again, e.g. `"1h1h"` → unit `"h"`.
- `DurationError("out_of_order", unit=...)`: a unit appears after a smaller one and hasn't appeared before, e.g. `"30m1h"` → unit `"h"`.
