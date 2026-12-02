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
    result: list[Interval] = []
    if not intervals:
        return result
    ordered = sorted(intervals, key=lambda iv: (iv.start, iv.end))
    cur_start, cur_end = ordered[0].start, ordered[0].end
    for iv in ordered[1:]:
        if iv.start <= cur_end + 1:
            if iv.end > cur_end:
                cur_end = iv.end
        else:
            result.append(Interval(cur_start, cur_end))
            cur_start, cur_end = iv.start, iv.end
    result.append(Interval(cur_start, cur_end))
    return result
```
