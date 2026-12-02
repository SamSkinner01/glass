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
    out: list[Interval] = []
    for iv in sorted(intervals, key=lambda i: (i.start, i.end)):
        if out and iv.start <= out[-1].end + 1:
            prev = out.pop()
            out.append(Interval(start=prev.start, end=max(prev.end, iv.end)))
        else:
            out.append(iv)
    return out
