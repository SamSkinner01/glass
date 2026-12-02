```python path=solution.py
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
    if not intervals:
        return []
    items = sorted(intervals, key=lambda iv: (iv.start, iv.end))
    result = []
    cur_start, cur_end = items[0].start, items[0].end
    for iv in items[1:]:
        if iv.start <= cur_end + 1:
            cur_end = max(cur_end, iv.end)
        else:
            result.append(Interval(start=cur_start, end=cur_end))
            cur_start, cur_end = iv.start, iv.end
    result.append(Interval(start=cur_start, end=cur_end))
    return result
```
