# Merge intervals

Write the Python module `solution.py`. It merges ranges of integers into the fewest ranges that cover exactly the same integers.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Interval:
    """The integers from `start` to `end`, both included."""
    start: int
    end: int

    def __post_init__(self):
        if self.start > self.end:
            raise ValueError(f"start {self.start} is after end {self.end}")


def merge(intervals: list[Interval]) -> list[Interval]:
    """The fewest intervals covering exactly the same integers, sorted by start."""
```

Include `Interval` exactly as shown.

## Rules

- Intervals are closed: `Interval(start=2, end=4)` covers 2, 3 and 4. A single point has `start == end`.
- Two intervals merge when they overlap **or are adjacent**, that is, when no integer lies between them: `[2, 4]` and `[4, 6]` share 4, and `[2, 4]` and `[5, 6]` are adjacent, so both pairs become `[2, 6]`. `[2, 4]` and `[6, 7]` stay apart, because 5 is in neither.
- The input may be in any order and may be empty. The result is sorted by `start`, and no two of its intervals overlap or are adjacent, so it is the unique shortest list covering the same integers.
- Values in the tests stay between -10^9 and 10^9.
